//! Hand-written RFC 8259 JSON serializer and strict parser for the v1 mutation journal.

use crate::journal::model::{
    Confidence, EntryPhase, JOURNAL_SCHEMA_VERSION, JournalEntry, JournalFile, MutationKind,
    Operation, PolicyLayer,
};
use crate::log::push_json_string;
use crate::monitors::connection::{ConnectionEvidence, EdidSerial};
use std::collections::HashMap;
use std::fmt::Write as _;

/// Error returned when parsing a persisted journal file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodecError {
    Corrupt(&'static str),
    UnsupportedVersion(u64),
}

impl CodecError {
    /// Returns a snake_case diagnostic identifier.
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Corrupt(reason) => reason,
            Self::UnsupportedVersion(_) => "unsupported_schema_version",
        }
    }
}

/// Serializes `journal` into deterministic compact JSON.
pub fn serialize_journal(journal: &JournalFile) -> String {
    let mut out = String::with_capacity(64 + journal.entries.len() * 256);
    out.push_str("{\"schema_version\":");
    let _ = write!(out, "{}", journal.schema_version);
    out.push_str(",\"entries\":[");

    for (idx, entry) in journal.entries.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        serialize_entry(&mut out, entry);
    }

    out.push_str("]}");
    out
}

fn serialize_entry(out: &mut String, entry: &JournalEntry) {
    out.push_str("{\"record_id\":");
    push_json_string(out, &entry.record_id);
    out.push_str(",\"resource_id\":");
    push_json_string(out, &entry.resource_id);
    out.push_str(",\"kind\":");
    push_json_string(out, entry.kind.as_str());
    out.push_str(",\"policy_layer\":");
    push_json_string(out, entry.policy_layer.as_str());
    out.push_str(",\"operation\":");
    push_json_string(out, entry.operation.as_str());
    out.push_str(",\"command_sent\":");
    let _ = write!(out, "{}", entry.command_sent);
    out.push_str(",\"value_before\":");
    push_opt_u32(out, entry.value_before);
    out.push_str(",\"observed_state\":");
    push_opt_u32(out, entry.observed_state);
    out.push_str(",\"phase\":");
    push_json_string(out, entry.phase.as_str());
    out.push_str(",\"confidence\":");
    push_json_string(out, entry.confidence.as_str());
    out.push_str(",\"generation\":");
    let _ = write!(out, "{}", entry.generation);
    out.push_str(",\"updated_at_utc\":");
    push_json_string(out, &entry.updated_at_utc);
    out.push_str(",\"missing_since_utc\":");
    match &entry.missing_since_utc {
        Some(ts) => push_json_string(out, ts),
        None => out.push_str("null"),
    }
    out.push_str(",\"unseen_startups\":");
    let _ = write!(out, "{}", entry.unseen_startups);
    if let Some(connection) = &entry.connection {
        out.push_str(",\"connection\":{\"adapter_path\":");
        push_json_string(out, &connection.adapter_path);
        let _ = write!(
            out,
            ",\"target_id\":{},\"output_technology\":{},\"edid_model\":{},\"edid_serial_numeric\":",
            connection.target_id, connection.output_technology, connection.edid_model
        );
        push_opt_u32(out, connection.serial.numeric);
        out.push_str(",\"edid_serial_text\":");
        match &connection.serial.text {
            Some(text) => push_json_string(out, text),
            None => out.push_str("null"),
        }
        out.push('}');
    }
    out.push('}');
}

fn push_opt_u32(out: &mut String, val: Option<u32>) {
    match val {
        Some(n) => {
            let _ = write!(out, "{n}");
        }
        None => out.push_str("null"),
    }
}

/// Parses and validates a persisted journal JSON document.
pub fn parse_journal(input: &str) -> Result<JournalFile, CodecError> {
    let root = parse_json_document(input)?;
    let JsonValue::Object(obj) = root else {
        return Err(CodecError::Corrupt("root_not_object"));
    };

    let schema_version = match obj.get("schema_version") {
        Some(JsonValue::Uint(v)) => *v,
        Some(_) => return Err(CodecError::Corrupt("invalid_schema_version")),
        None => return Err(CodecError::Corrupt("missing_schema_version")),
    };
    if schema_version != JOURNAL_SCHEMA_VERSION {
        return Err(CodecError::UnsupportedVersion(schema_version));
    }

    let raw_entries = match obj.get("entries") {
        Some(JsonValue::Array(arr)) => arr,
        Some(_) => return Err(CodecError::Corrupt("entries_not_array")),
        None => return Err(CodecError::Corrupt("missing_entries")),
    };

    let mut entries = Vec::with_capacity(raw_entries.len());
    for item in raw_entries {
        entries.push(decode_entry(item)?);
    }

    Ok(JournalFile {
        schema_version,
        entries,
    })
}

fn decode_entry(val: &JsonValue) -> Result<JournalEntry, CodecError> {
    let JsonValue::Object(map) = val else {
        return Err(CodecError::Corrupt("entry_not_object"));
    };

    let record_id = req_non_empty_str(map, "record_id")?;
    let resource_id = req_non_empty_str(map, "resource_id")?;

    let kind_str = req_str(map, "kind")?;
    let kind = MutationKind::from_wire(kind_str).ok_or(CodecError::Corrupt("invalid_kind"))?;

    let layer_str = req_str(map, "policy_layer")?;
    let policy_layer =
        PolicyLayer::from_wire(layer_str).ok_or(CodecError::Corrupt("invalid_policy_layer"))?;

    let op_str = req_str(map, "operation")?;
    let operation = Operation::from_wire(op_str).ok_or(CodecError::Corrupt("invalid_operation"))?;

    let command_sent = req_u32(map, "command_sent")?;
    if !matches!(command_sent, 1 | 4 | 5) {
        return Err(CodecError::Corrupt("invalid_command_sent"));
    }

    let value_before = opt_u32(map, "value_before")?;
    let observed_state = opt_u32(map, "observed_state")?;

    let phase_str = req_str(map, "phase")?;
    let phase = EntryPhase::from_wire(phase_str).ok_or(CodecError::Corrupt("invalid_phase"))?;

    let conf_str = req_str(map, "confidence")?;
    let confidence =
        Confidence::from_wire(conf_str).ok_or(CodecError::Corrupt("invalid_confidence"))?;

    let generation = req_u64(map, "generation")?;
    if generation == 0 {
        return Err(CodecError::Corrupt("zero_generation"));
    }

    let updated_at_utc = req_non_empty_str(map, "updated_at_utc")?;
    let missing_since_utc = opt_str(map, "missing_since_utc")?;
    let unseen_startups = match map.get("unseen_startups") {
        None | Some(JsonValue::Null) => 0,
        Some(JsonValue::Uint(v)) => {
            u32::try_from(*v).map_err(|_| CodecError::Corrupt("unseen_startups_overflow"))?
        }
        Some(_) => return Err(CodecError::Corrupt("invalid_unseen_startups")),
    };

    Ok(JournalEntry {
        record_id,
        resource_id,
        kind,
        policy_layer,
        operation,
        command_sent,
        value_before,
        observed_state,
        phase,
        confidence,
        generation,
        updated_at_utc,
        missing_since_utc,
        unseen_startups,
        connection: decode_connection(map.get("connection"))?,
    })
}

fn decode_connection(value: Option<&JsonValue>) -> Result<Option<ConnectionEvidence>, CodecError> {
    let map = match value {
        None | Some(JsonValue::Null) => return Ok(None),
        Some(JsonValue::Object(map)) => map,
        Some(_) => return Err(CodecError::Corrupt("invalid_connection")),
    };
    Ok(Some(ConnectionEvidence {
        adapter_path: req_non_empty_str(map, "adapter_path")?,
        target_id: req_u32(map, "target_id")?,
        output_technology: req_u32(map, "output_technology")?,
        edid_model: req_u32(map, "edid_model")?,
        serial: EdidSerial {
            numeric: opt_u32(map, "edid_serial_numeric")?,
            text: opt_str(map, "edid_serial_text")?,
        },
    }))
}

pub(crate) fn parse_json_document(input: &str) -> Result<JsonValue, CodecError> {
    let mut parser = JsonParser::new(input);
    parser.parse_document()
}

pub(crate) struct JsonMember {
    pub name: String,
    pub span: std::ops::Range<usize>,
}

/// Validate the document and retain the byte spans of members of its root object.
pub(crate) fn parse_json_with_members(
    input: &str,
) -> Result<(JsonValue, Vec<JsonMember>), CodecError> {
    let mut parser = JsonParser::new(input);
    parser.members = Some(Vec::new());
    let document = parser.parse_document()?;
    Ok((document, parser.members.unwrap()))
}

pub(crate) fn req_str<'a>(
    map: &'a HashMap<String, JsonValue>,
    key: &str,
) -> Result<&'a str, CodecError> {
    match map.get(key) {
        Some(JsonValue::Str(s)) => Ok(s.as_str()),
        Some(_) => Err(CodecError::Corrupt("expected_string")),
        None => Err(CodecError::Corrupt("missing_field")),
    }
}

pub(crate) fn req_non_empty_str(
    map: &HashMap<String, JsonValue>,
    key: &str,
) -> Result<String, CodecError> {
    let s = req_str(map, key)?;
    if s.is_empty() {
        return Err(CodecError::Corrupt("empty_required_string"));
    }
    Ok(s.to_string())
}

pub(crate) fn req_bool(map: &HashMap<String, JsonValue>, key: &str) -> Result<bool, CodecError> {
    match map.get(key) {
        Some(JsonValue::Bool(b)) => Ok(*b),
        Some(_) => Err(CodecError::Corrupt("expected_bool")),
        None => Err(CodecError::Corrupt("missing_field")),
    }
}

fn opt_str(map: &HashMap<String, JsonValue>, key: &str) -> Result<Option<String>, CodecError> {
    match map.get(key) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(JsonValue::Str(s)) => Ok(Some(s.clone())),
        Some(_) => Err(CodecError::Corrupt("expected_nullable_string")),
    }
}

pub(crate) fn req_u64(map: &HashMap<String, JsonValue>, key: &str) -> Result<u64, CodecError> {
    match map.get(key) {
        Some(JsonValue::Uint(n)) => Ok(*n),
        Some(_) => Err(CodecError::Corrupt("expected_uint")),
        None => Err(CodecError::Corrupt("missing_field")),
    }
}

fn req_u32(map: &HashMap<String, JsonValue>, key: &str) -> Result<u32, CodecError> {
    let n = req_u64(map, key)?;
    u32::try_from(n).map_err(|_| CodecError::Corrupt("uint_overflow"))
}

fn opt_u32(map: &HashMap<String, JsonValue>, key: &str) -> Result<Option<u32>, CodecError> {
    match map.get(key) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(JsonValue::Uint(n)) => u32::try_from(*n)
            .map(Some)
            .map_err(|_| CodecError::Corrupt("uint_overflow")),
        Some(_) => Err(CodecError::Corrupt("expected_nullable_uint")),
    }
}

#[derive(Debug)]
pub(crate) enum JsonValue {
    Null,
    Bool(bool),
    Uint(u64),
    NegOrFloat,
    Str(String),
    Array(Vec<JsonValue>),
    Object(HashMap<String, JsonValue>),
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
    members: Option<Vec<JsonMember>>,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
            members: None,
        }
    }

    fn parse_document(&mut self) -> Result<JsonValue, CodecError> {
        self.skip_ws();
        let val = self.parse_value(0)?;
        self.skip_ws();
        if self.pos != self.bytes.len() {
            return Err(CodecError::Corrupt("trailing_bytes"));
        }
        Ok(val)
    }

    fn skip_ws(&mut self) {
        while let Some(&b) = self.bytes.get(self.pos) {
            if matches!(b, b' ' | b'\n' | b'\r' | b'\t') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn next(&mut self) -> Result<u8, CodecError> {
        let b = self
            .bytes
            .get(self.pos)
            .copied()
            .ok_or(CodecError::Corrupt("unexpected_eof"))?;
        self.pos += 1;
        Ok(b)
    }

    fn parse_value(&mut self, depth: usize) -> Result<JsonValue, CodecError> {
        if depth > 16 {
            return Err(CodecError::Corrupt("nesting_too_deep"));
        }
        self.skip_ws();
        match self.peek().ok_or(CodecError::Corrupt("unexpected_eof"))? {
            b'{' => self.parse_object(depth + 1),
            b'[' => self.parse_array(depth + 1),
            b'"' => self.parse_string().map(JsonValue::Str),
            b't' => self.consume_literal(b"true", JsonValue::Bool(true)),
            b'f' => self.consume_literal(b"false", JsonValue::Bool(false)),
            b'n' => self.consume_literal(b"null", JsonValue::Null),
            b'-' | b'0'..=b'9' => self.parse_number(),
            _ => Err(CodecError::Corrupt("unexpected_token")),
        }
    }

    fn consume_literal(&mut self, lit: &[u8], out: JsonValue) -> Result<JsonValue, CodecError> {
        if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            Ok(out)
        } else {
            Err(CodecError::Corrupt("invalid_literal"))
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<JsonValue, CodecError> {
        self.pos += 1; // '{'
        self.skip_ws();
        let mut map = HashMap::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonValue::Object(map));
        }

        loop {
            self.skip_ws();
            let start = self.pos;
            if self.peek() != Some(b'"') {
                return Err(CodecError::Corrupt("expected_object_key"));
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if self.next()? != b':' {
                return Err(CodecError::Corrupt("expected_colon"));
            }
            let val = self.parse_value(depth)?;
            if depth == 1
                && let Some(members) = &mut self.members
            {
                members.push(JsonMember {
                    name: key.clone(),
                    span: start..self.pos,
                });
            }
            map.insert(key, val);

            self.skip_ws();
            match self.next()? {
                b',' => continue,
                b'}' => break,
                _ => return Err(CodecError::Corrupt("expected_comma_or_brace")),
            }
        }
        Ok(JsonValue::Object(map))
    }

    fn parse_array(&mut self, depth: usize) -> Result<JsonValue, CodecError> {
        self.pos += 1; // '['
        self.skip_ws();
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonValue::Array(items));
        }

        loop {
            items.push(self.parse_value(depth)?);
            self.skip_ws();
            match self.next()? {
                b',' => continue,
                b']' => break,
                _ => return Err(CodecError::Corrupt("expected_comma_or_bracket")),
            }
        }
        Ok(JsonValue::Array(items))
    }

    fn parse_string(&mut self) -> Result<String, CodecError> {
        if self.next()? != b'"' {
            return Err(CodecError::Corrupt("expected_quote"));
        }
        let mut out = String::new();
        loop {
            let b = self.next()?;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let esc = self.next()?;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000C}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let code = self.parse_hex4()?;
                            if (0xD800..=0xDBFF).contains(&code) {
                                if self.next()? != b'\\' || self.next()? != b'u' {
                                    return Err(CodecError::Corrupt("invalid_surrogate_pair"));
                                }
                                let low = self.parse_hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&low) {
                                    return Err(CodecError::Corrupt("invalid_surrogate_pair"));
                                }
                                let cp = 0x1_0000
                                    + ((u32::from(code) - 0xD800) << 10)
                                    + (u32::from(low) - 0xDC00);
                                let ch = char::from_u32(cp)
                                    .ok_or(CodecError::Corrupt("invalid_unicode"))?;
                                out.push(ch);
                            } else {
                                let ch = char::from_u32(u32::from(code))
                                    .ok_or(CodecError::Corrupt("invalid_unicode"))?;
                                out.push(ch);
                            }
                        }
                        _ => return Err(CodecError::Corrupt("invalid_escape")),
                    }
                }
                c if c < 0x20 => return Err(CodecError::Corrupt("unescaped_control_char")),
                c if c < 0x80 => out.push(char::from(c)),
                first => {
                    let start = self.pos - 1;
                    let width = if first & 0b1110_0000 == 0b1100_0000 {
                        2
                    } else if first & 0b1111_0000 == 0b1110_0000 {
                        3
                    } else if first & 0b1111_1000 == 0b1111_0000 {
                        4
                    } else {
                        return Err(CodecError::Corrupt("invalid_utf8"));
                    };
                    let end = start + width;
                    let slice = self
                        .bytes
                        .get(start..end)
                        .ok_or(CodecError::Corrupt("truncated_utf8"))?;
                    let s = std::str::from_utf8(slice)
                        .map_err(|_| CodecError::Corrupt("invalid_utf8"))?;
                    out.push_str(s);
                    self.pos = end;
                }
            }
        }
    }

    fn parse_hex4(&mut self) -> Result<u16, CodecError> {
        let mut acc: u16 = 0;
        for _ in 0..4 {
            let b = self.next()?;
            let digit = match b {
                b'0'..=b'9' => u16::from(b - b'0'),
                b'a'..=b'f' => u16::from(b - b'a' + 10),
                b'A'..=b'F' => u16::from(b - b'A' + 10),
                _ => return Err(CodecError::Corrupt("invalid_hex_escape")),
            };
            acc = (acc << 4) | digit;
        }
        Ok(acc)
    }

    fn parse_number(&mut self) -> Result<JsonValue, CodecError> {
        let start = self.pos;
        let mut is_non_uint = false;
        if self.peek() == Some(b'-') {
            is_non_uint = true;
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => {
                self.pos += 1;
                if matches!(self.peek(), Some(b'0'..=b'9')) {
                    return Err(CodecError::Corrupt("leading_zero_number"));
                }
            }
            Some(b'1'..=b'9') => {
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return Err(CodecError::Corrupt("invalid_number")),
        }
        if self.peek() == Some(b'.') {
            is_non_uint = true;
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(CodecError::Corrupt("invalid_fraction"));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            is_non_uint = true;
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(CodecError::Corrupt("invalid_exponent"));
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }

        if is_non_uint {
            return Ok(JsonValue::NegOrFloat);
        }
        let raw = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| CodecError::Corrupt("invalid_number"))?;
        let val = raw
            .parse::<u64>()
            .map_err(|_| CodecError::Corrupt("number_overflow"))?;
        Ok(JsonValue::Uint(val))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serializes_empty_journal_exactly() {
        let empty = JournalFile::empty();
        assert_eq!(
            serialize_journal(&empty),
            r#"{"schema_version":1,"entries":[]}"#
        );
        assert_eq!(
            parse_journal(r#"{"schema_version":1,"entries":[]}"#),
            Ok(empty)
        );
    }

    #[test]
    fn round_trips_populated_entries_with_windows_device_paths() {
        let file = JournalFile {
            schema_version: 1,
            entries: vec![JournalEntry {
                record_id: "rec-0001".to_string(),
                resource_id: r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0001#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}".to_string(),
                kind: MutationKind::MonitorDdcPower,
                policy_layer: PolicyLayer::TierPolicy,
                operation: Operation::Off,
                command_sent: 5,
                value_before: Some(1),
                observed_state: Some(4),
                phase: EntryPhase::Applied,
                confidence: Confidence::Presumed,
                generation: 3,
                updated_at_utc: "2026-11-30T21:00:00.000Z".to_string(),
                missing_since_utc: Some("2026-11-30T21:05:00.000Z".to_string()),
                unseen_startups: 2,
                connection: None,
            }],
        };

        let json = serialize_journal(&file);
        assert_eq!(parse_journal(&json), Ok(file));
    }

    #[test]
    fn legacy_schema_one_record_reads_without_connection_evidence() {
        let file = parse_journal(
            r#"{"schema_version":1,"entries":[{"record_id":"old","resource_id":"test-interface","kind":"monitor_ddc_power","policy_layer":"tier_policy","operation":"off","command_sent":5,"value_before":1,"observed_state":5,"phase":"verified","confidence":"confirmed","generation":1,"updated_at_utc":"2026-11-30T00:00:00Z"}]}"#,
        )
        .unwrap();
        assert!(file.entries[0].connection.is_none());
        assert!(!serialize_journal(&file).contains(r#""connection""#));
    }

    #[test]
    fn schema_one_round_trips_optional_connection_evidence() {
        let json = r#"{"schema_version":1,"entries":[{"record_id":"new","resource_id":"test-interface","kind":"monitor_ddc_power","policy_layer":"tier_policy","operation":"off","command_sent":5,"value_before":1,"observed_state":5,"phase":"verified","confidence":"confirmed","generation":1,"updated_at_utc":"2026-11-30T00:00:00Z","connection":{"adapter_path":"test\\adapter","target_id":17,"output_technology":10,"edid_model":305419896,"edid_serial_numeric":null,"edid_serial_text":"serial-test"}}]}"#;
        let file = parse_journal(json).unwrap();
        assert_eq!(
            file.entries[0].connection,
            Some(ConnectionEvidence {
                adapter_path: r"test\adapter".to_string(),
                target_id: 17,
                output_technology: 10,
                edid_model: 0x1234_5678,
                serial: EdidSerial {
                    numeric: None,
                    text: Some("serial-test".to_string())
                },
            }),
        );
        assert_eq!(parse_journal(&serialize_journal(&file)), Ok(file));
    }

    #[test]
    fn rejects_unsupported_schema_version_and_corrupt_inputs() {
        assert_eq!(
            parse_journal(r#"{"schema_version":2,"entries":[]}"#),
            Err(CodecError::UnsupportedVersion(2))
        );
        assert!(matches!(
            parse_journal("{broken"),
            Err(CodecError::Corrupt(_))
        ));
        assert!(matches!(
            parse_journal(r#"{"schema_version":1,"entries":[]} trailing"#),
            Err(CodecError::Corrupt("trailing_bytes"))
        ));
        assert!(matches!(
            parse_journal(
                r#"{"schema_version":1,"entries":[{"record_id":"r","resource_id":"id","kind":"monitor_ddc_power","policy_layer":"tier_policy","operation":"off","command_sent":9,"value_before":null,"observed_state":null,"phase":"intent","confidence":"uncertain","generation":1,"updated_at_utc":"2026-11-30T00:00:00Z"}]}"#
            ),
            Err(CodecError::Corrupt("invalid_command_sent"))
        ));
    }
}
