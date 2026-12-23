use std::io;

use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};

use crate::Section;

pub const VERSION: u32 = 1;
pub const MAX_FRAME_BYTES: usize = 262_144;
pub const MAX_CONCURRENT_CLIENTS: usize = 8;
pub const REQUEST_CAPACITY: usize = 32;
pub const EVENT_CAPACITY: usize = 64;
pub const CONTROL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidFrame,
    InvalidUtf8,
    InvalidJson,
    VersionMismatch,
    HandshakeRequired,
    UnknownMethod,
    InvalidParams,
    OutOfBounds,
    InvariantViolation,
    RevisionConflict,
    UnknownSection,
    ActionUnavailable,
    UnauthorizedWriter,
    LeaseNotFound,
    LeaseConflict,
    QueueFull,
    SlowClient,
    Timeout,
    Cancelled,
    Degraded,
    InternalError,
}

/// Outcome of a failed section mutation when the server can return a response.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WriteOutcome {
    NotPersisted,
    PersistedApplyFailed,
    Uncertain,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RpcError {
    pub error_code: ErrorCode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
}

impl RpcError {
    pub fn new(error_code: ErrorCode) -> Self {
        Self {
            error_code,
            details: None,
        }
    }

    pub fn with_details(error_code: ErrorCode, details: Value) -> Self {
        Self {
            error_code,
            details: Some(details),
        }
    }

    pub fn with_write_outcome(mut self, outcome: WriteOutcome) -> Self {
        let details = self.details.get_or_insert_with(|| json!({}));
        details["write_outcome"] = json!(outcome);
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HelloType {
    Hello,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hello {
    #[serde(rename = "type")]
    pub kind: HelloType,
    pub protocol_version: u32,
    pub supported_versions: Vec<u32>,
    pub client_name: String,
    pub client_version: String,
    pub client_instance_id: String,
    /// Mock handshakes only (ADR 0022): the profile the client expects. Real handshakes omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mock_profile: Option<MockProfile>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WelcomeType {
    Welcome,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Real,
    Mock,
}

/// Purpose of a mock instance (ADR 0022). Selected at launch and verified in the handshake.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MockProfile {
    /// Integrated features only, with the shared contract fixtures.
    #[default]
    Conformance,
    /// Conformance plus unpromoted experiments for owner review.
    Exploratory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidMockProfile;

impl MockProfile {
    pub fn parse(raw: &str) -> Result<Self, InvalidMockProfile> {
        match raw {
            "conformance" => Ok(Self::Conformance),
            "exploratory" => Ok(Self::Exploratory),
            _ => Err(InvalidMockProfile),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Conformance => "conformance",
            Self::Exploratory => "exploratory",
        }
    }
}

/// Server side of the profile check. A real server accepts no profile. A mock server requires
/// the client's expected profile to be present and equal to its fixed launch profile, so an
/// old client (field missing) and a wrong-profile client are both rejected.
pub fn check_hello_profile(
    hello: &Hello,
    server_mode: Mode,
    server_profile: Option<MockProfile>,
) -> Result<(), Box<Response>> {
    let accepted = match (server_mode, server_profile) {
        (Mode::Real, _) => hello.mock_profile.is_none(),
        (Mode::Mock, Some(profile)) => hello.mock_profile == Some(profile),
        (Mode::Mock, None) => false,
    };
    if accepted {
        Ok(())
    } else {
        Err(Box::new(Response::new(
            None,
            None,
            Err(RpcError::new(ErrorCode::VersionMismatch)),
        )))
    }
}

/// Client side of the profile check on `welcome`. A real target must report no profile. A mock
/// target must report exactly the profile that the client launched for.
pub fn welcome_profile_matches(welcome: &Welcome, expected: Option<MockProfile>) -> bool {
    welcome.mock_profile == expected
}

pub const DEFAULT_MOCK_TAG: &str = "default";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MockPipeTag(String);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidMockPipeTag;

impl MockPipeTag {
    pub fn parse(raw: &str) -> Result<Self, InvalidMockPipeTag> {
        if !(1..=32).contains(&raw.len())
            || !raw
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        {
            return Err(InvalidMockPipeTag);
        }
        Ok(Self(raw.to_ascii_lowercase()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for MockPipeTag {
    fn default() -> Self {
        Self(DEFAULT_MOCK_TAG.into())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Welcome {
    #[serde(rename = "type")]
    pub kind: WelcomeType,
    pub protocol_version: u32,
    pub supported_versions: Vec<u32>,
    pub core_version: String,
    pub mode: Mode,
    pub session_id: Option<u32>,
    pub capabilities: WelcomeCapabilities,
    /// Mock servers only (ADR 0022): the server's fixed launch profile. Real servers omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mock_profile: Option<MockProfile>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WelcomeCapabilities {
    pub max_frame_bytes: usize,
    pub sections: Vec<Section>,
    pub supports_leases: bool,
    pub supports_telemetry: bool,
    /// ADR 0037 §3: the signals this core serves on this machine. Empty (and omitted) while
    /// `supports_telemetry` is false.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub telemetry_signals: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub simulated: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestType {
    Request,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub envelope: RequestType,
    pub id: String,
    pub correlation_id: String,
    pub method: String,
    pub params: Value,
}

impl Request {
    pub fn response(&self, result: Result<Value, RpcError>) -> Response {
        Response::new(
            Some(self.id.clone()),
            Some(self.correlation_id.clone()),
            result,
        )
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResponseType {
    Response,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Response {
    pub envelope: ResponseType,
    pub id: Option<String>,
    pub correlation_id: Option<String>,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

impl Response {
    pub fn new(
        id: Option<String>,
        correlation_id: Option<String>,
        result: Result<Value, RpcError>,
    ) -> Self {
        let (result, error) = match result {
            Ok(value) => (Some(value), None),
            Err(error) => (None, Some(error)),
        };
        Self {
            envelope: ResponseType::Response,
            id,
            correlation_id,
            ok: error.is_none(),
            result,
            error,
        }
    }

    pub fn reject(frame: &Value, error: RpcError) -> Self {
        let string = |key| frame.get(key).and_then(Value::as_str).map(str::to_owned);
        Self::new(string("id"), string("correlation_id"), Err(error))
    }

    pub fn into_result(self) -> Result<Value, RpcError> {
        match (self.ok, self.result, self.error) {
            (true, Some(result), None) => Ok(result),
            (false, None, Some(error)) => Err(error),
            _ => Err(RpcError::new(ErrorCode::InvalidFrame)),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventType {
    Event,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Real,
    Mock,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Core,
    MockCore,
    UiBridge,
    Cli,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Topic {
    #[serde(rename = "section.changed")]
    SectionChanged,
    #[serde(rename = "tray.changed")]
    TrayChanged,
    #[serde(rename = "leases.changed")]
    LeasesChanged,
    #[serde(rename = "telemetry.sample")]
    TelemetrySample,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Event<T = Value> {
    pub envelope: EventType,
    pub schema_version: u32,
    pub seq: u64,
    pub ts: String,
    pub mono_ms: u64,
    pub correlation_id: Option<String>,
    pub origin: Origin,
    pub source: Source,
    pub topic: Topic,
    pub payload: T,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SubscribeParams {
    pub topics: Vec<Topic>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_interval_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub include_per_core: Option<bool>,
    /// ADR 0037 §3: signals for `telemetry.sample`, as the client wrote them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signals: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, Serialize)]
pub struct Subscription {
    pub subscription_id: String,
    pub topics: Vec<Topic>,
    /// ADR 0037 §3: present when the subscription has telemetry signals.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepted_interval_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub signals: Vec<crate::telemetry::SignalAdmission>,
}

pub fn negotiate(frame: &Value) -> Result<Hello, Box<Response>> {
    if frame.get("type").and_then(Value::as_str) != Some("hello") {
        return Err(Box::new(Response::reject(
            frame,
            RpcError::new(ErrorCode::HandshakeRequired),
        )));
    }
    let hello: Hello = serde_json::from_value(frame.clone()).map_err(|_| {
        Box::new(Response::new(
            None,
            None,
            Err(RpcError::new(ErrorCode::InvalidParams)),
        ))
    })?;
    if !hello.supported_versions.contains(&VERSION) {
        return Err(Box::new(Response::new(
            None,
            None,
            Err(RpcError::with_details(
                ErrorCode::VersionMismatch,
                json!({"supported_versions": [VERSION], "requested_versions": hello.supported_versions}),
            )),
        )));
    }
    if !hello.supported_versions.contains(&hello.protocol_version)
        || [
            &hello.client_name,
            &hello.client_version,
            &hello.client_instance_id,
        ]
        .into_iter()
        .any(|field| field.is_empty() || field.len() > 128 || field.chars().any(char::is_control))
    {
        return Err(Box::new(Response::new(
            None,
            None,
            Err(RpcError::new(ErrorCode::InvalidParams)),
        )));
    }
    Ok(hello)
}

#[derive(Debug)]
pub enum FrameError {
    Io(io::Error),
    Length,
    Utf8,
    Json,
}

impl From<io::Error> for FrameError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

pub fn payload_length(header: [u8; 4]) -> Result<usize, FrameError> {
    let len = u32::from_le_bytes(header) as usize;
    if (1..=MAX_FRAME_BYTES).contains(&len) {
        Ok(len)
    } else {
        Err(FrameError::Length)
    }
}

pub fn decode_payload(payload: &[u8]) -> Result<Value, FrameError> {
    let payload = std::str::from_utf8(payload).map_err(|_| FrameError::Utf8)?;
    serde_json::from_str::<UniqueValue>(payload)
        .map(|value| value.0)
        .map_err(|_| FrameError::Json)
}

/// Avoid last-key-wins interpretation of envelopes, parameters and patch maps.
struct UniqueValue(Value);

impl<'de> Deserialize<'de> for UniqueValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct UniqueValueVisitor;

        impl<'de> Visitor<'de> for UniqueValueVisitor {
            type Value = UniqueValue;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("a JSON value with unique object keys")
            }

            fn visit_map<M: MapAccess<'de>>(self, mut input: M) -> Result<Self::Value, M::Error> {
                let mut object = serde_json::Map::new();
                while let Some((key, UniqueValue(value))) =
                    input.next_entry::<String, UniqueValue>()?
                {
                    if object.insert(key, value).is_some() {
                        return Err(de::Error::custom("duplicate object key"));
                    }
                }
                Ok(UniqueValue(Value::Object(object)))
            }

            fn visit_seq<S: SeqAccess<'de>>(self, mut input: S) -> Result<Self::Value, S::Error> {
                let mut items = Vec::new();
                while let Some(UniqueValue(value)) = input.next_element()? {
                    items.push(value);
                }
                Ok(UniqueValue(Value::Array(items)))
            }

            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(UniqueValue(Value::Null))
            }
            fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
                Ok(UniqueValue(value.into()))
            }
            fn visit_string<E: de::Error>(self, value: String) -> Result<Self::Value, E> {
                Ok(UniqueValue(value.into()))
            }
            fn visit_bool<E: de::Error>(self, value: bool) -> Result<Self::Value, E> {
                Ok(UniqueValue(value.into()))
            }
            fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
                Ok(UniqueValue(value.into()))
            }
            fn visit_i64<E: de::Error>(self, value: i64) -> Result<Self::Value, E> {
                Ok(UniqueValue(value.into()))
            }
            fn visit_f64<E: de::Error>(self, value: f64) -> Result<Self::Value, E> {
                serde_json::Number::from_f64(value)
                    .map(|number| UniqueValue(Value::Number(number)))
                    .ok_or_else(|| E::custom("non-finite number"))
            }
        }

        deserializer.deserialize_any(UniqueValueVisitor)
    }
}

pub fn encode_frame(message: &impl Serialize) -> Result<Vec<u8>, FrameError> {
    let mut frame = vec![0; 4];
    serde_json::to_writer(&mut frame, message).map_err(|_| FrameError::Json)?;
    let len = u32::try_from(frame.len() - 4).map_err(|_| FrameError::Length)?;
    let header = len.to_le_bytes();
    payload_length(header)?;
    frame[..4].copy_from_slice(&header);
    Ok(frame)
}

pub fn read_frame(reader: &mut impl io::Read) -> Result<Value, FrameError> {
    let mut header = [0; 4];
    reader.read_exact(&mut header)?;
    let mut payload = vec![0; payload_length(header)?];
    reader.read_exact(&mut payload)?;
    decode_payload(&payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_bytes_use_length_prefix_and_utf8() {
        let frame = encode_frame(&json!({"value":"é"})).unwrap();
        assert_eq!(&frame[..4], &14u32.to_le_bytes());
        assert_eq!(&frame[4..], r#"{"value":"é"}"#.as_bytes());
        assert_eq!(
            read_frame(&mut frame.as_slice()).unwrap(),
            json!({"value":"é"})
        );
    }

    fn hello(profile: Option<MockProfile>) -> Hello {
        Hello {
            kind: HelloType::Hello,
            protocol_version: VERSION,
            supported_versions: vec![VERSION],
            client_name: "test".into(),
            client_version: "0.1.0".into(),
            client_instance_id: "id".into(),
            mock_profile: profile,
        }
    }

    #[test]
    fn mock_profiles_parse_only_their_two_names() {
        assert_eq!(
            MockProfile::parse("conformance"),
            Ok(MockProfile::Conformance)
        );
        assert_eq!(
            MockProfile::parse("exploratory"),
            Ok(MockProfile::Exploratory)
        );
        for raw in ["", "Conformance", "explore", "real", "conformance "] {
            assert_eq!(MockProfile::parse(raw), Err(InvalidMockProfile));
        }
        assert_eq!(MockProfile::default(), MockProfile::Conformance);
    }

    #[test]
    fn a_mock_server_requires_the_exact_expected_profile() {
        for server in [MockProfile::Conformance, MockProfile::Exploratory] {
            for client in [
                None,
                Some(MockProfile::Conformance),
                Some(MockProfile::Exploratory),
            ] {
                let result = check_hello_profile(&hello(client), Mode::Mock, Some(server));
                assert_eq!(
                    result.is_ok(),
                    client == Some(server),
                    "{server:?} {client:?}"
                );
            }
        }
        // A mock server without a profile never accepts a client.
        assert!(check_hello_profile(&hello(None), Mode::Mock, None).is_err());
    }

    #[test]
    fn a_real_server_accepts_no_profile() {
        assert!(check_hello_profile(&hello(None), Mode::Real, None).is_ok());
        assert!(
            check_hello_profile(&hello(Some(MockProfile::Conformance)), Mode::Real, None).is_err()
        );
    }

    #[test]
    fn profile_field_is_omitted_when_absent_and_unknown_names_are_rejected() {
        let real = serde_json::to_value(hello(None)).unwrap();
        assert!(real.get("mock_profile").is_none());
        let mock = serde_json::to_value(hello(Some(MockProfile::Exploratory))).unwrap();
        assert_eq!(mock["mock_profile"], "exploratory");
        // A pre-profile client sends no field, which a profile-aware mock server rejects above.
        // Unknown profile names fail to decode, so negotiation rejects them.
        let mut bad = mock;
        bad["mock_profile"] = json!("other");
        assert!(negotiate(&bad).is_err());
    }

    #[test]
    fn welcome_profile_must_match_the_launch_target() {
        let frame = |profile: Option<&str>| {
            let mut value = json!({
                "type": "welcome", "protocol_version": VERSION, "supported_versions": [VERSION],
                "core_version": "0.1.0", "mode": "mock", "session_id": 1,
                "capabilities": {
                    "max_frame_bytes": MAX_FRAME_BYTES, "sections": [],
                    "supports_leases": false, "supports_telemetry": false
                }
            });
            if let Some(profile) = profile {
                value["mock_profile"] = json!(profile);
            }
            serde_json::from_value::<Welcome>(value).unwrap()
        };
        let exploratory = Some(MockProfile::Exploratory);
        assert!(welcome_profile_matches(
            &frame(Some("exploratory")),
            exploratory
        ));
        assert!(!welcome_profile_matches(
            &frame(Some("conformance")),
            exploratory
        ));
        assert!(!welcome_profile_matches(&frame(None), exploratory));
        assert!(!welcome_profile_matches(&frame(Some("exploratory")), None));
        assert!(welcome_profile_matches(&frame(None), None));
    }

    #[test]
    fn bad_lengths_require_only_the_header() {
        for length in [0, MAX_FRAME_BYTES as u32 + 1, u32::MAX] {
            assert!(matches!(
                read_frame(&mut length.to_le_bytes().as_slice()),
                Err(FrameError::Length)
            ));
        }
    }

    #[test]
    fn malformed_payloads_and_duplicate_nested_fields_are_rejected() {
        assert!(matches!(decode_payload(&[255]), Err(FrameError::Utf8)));
        for payload in [r#"{"#, r#"{"a":{"b":true,"b":false}}"#, r#"[1] []"#] {
            assert!(matches!(
                decode_payload(payload.as_bytes()),
                Err(FrameError::Json)
            ));
        }
    }
}
