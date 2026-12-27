//! Minimal OpenRGB SDK client restricted to profile packets (ADR 0032 section 1).
//!
//! Only these packets are ever sent: protocol version, client name, get profile list, load
//! profile, get active profile and (user action only) save profile. The address is always the
//! IPv4 loopback address.

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream};
use std::time::{Duration, Instant};

pub const DEFAULT_PORT: u16 = 6742;
const MAGIC: &[u8; 4] = b"ORGB";
const HEADER_LEN: usize = 16;
const CLIENT_PROTOCOL_VERSION: u32 = 6;
/// Profile packets exist from SDK protocol 2.
const PROFILE_MIN_VERSION: u32 = 2;
/// The active profile query is treated as available from protocol 6 (to verify, ADR 0032).
const ACTIVE_PROFILE_MIN_VERSION: u32 = 6;
const MAX_PAYLOAD: u32 = 1 << 20;
const MAX_VERSION_PAYLOAD: u32 = 4;
const MAX_ACTIVE_PROFILE_PAYLOAD: u32 = 512;
const MAX_SKIPPED_PACKETS: usize = 16;
const MAX_PROFILES: usize = 1024;
pub const MAX_NAME_BYTES: usize = 255;

/// The closed allowlist of SDK packets (ADR 0032 §1). `send` takes only these, so widening the
/// list is a visible change to this enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Packet {
    ProtocolVersion,
    SetClientName,
    GetProfileList,
    SaveProfile,
    LoadProfile,
    GetActiveProfile,
}

impl Packet {
    const fn id(self) -> u32 {
        match self {
            Self::ProtocolVersion => 40,
            Self::SetClientName => 50,
            Self::GetProfileList => 150,
            Self::SaveProfile => 151,
            Self::LoadProfile => 152,
            Self::GetActiveProfile => 156,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Timeouts {
    pub connect: Duration,
    pub io: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            connect: Duration::from_secs(1),
            io: Duration::from_secs(2),
        }
    }
}

#[derive(Debug)]
pub enum ClientError {
    Connect(io::Error),
    Io(io::Error),
    Protocol(&'static str),
    /// The server's protocol version has no profile support.
    Unsupported,
    UnknownProfile,
    InvalidName,
    NameExists,
}

impl std::fmt::Display for ClientError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Connect(err) | Self::Io(err) => write!(f, "{}: {:?}", self.code(), err.kind()),
            Self::Protocol(why) => write!(f, "{}: {why}", self.code()),
            _ => f.write_str(self.code()),
        }
    }
}

impl ClientError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Connect(_) => "unreachable",
            Self::Io(_) => "io_error",
            Self::Protocol(_) => "protocol_error",
            Self::Unsupported => "unsupported_version",
            Self::UnknownProfile => "unknown_profile",
            Self::InvalidName => "invalid_name",
            Self::NameExists => "name_exists",
        }
    }
}

/// What PowerTamer can claim after a load (ADR 0032 section 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadOutcome {
    /// Sent, but OpenRGB gives no reply and offers no way to confirm.
    RequestedUnverified,
    /// The active profile query named the requested profile.
    Verified,
    /// The active profile query named another profile.
    Mismatch(String),
}

pub struct Client {
    stream: TcpStream,
    version: u32,
    io: Duration,
}

/// Returns whether `name` is a usable profile name: non-empty, bounded, no control characters.
pub fn valid_profile_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= MAX_NAME_BYTES && !name.chars().any(char::is_control)
}

/// Returns whether PowerTamer may ask OpenRGB to save a profile under `name`. OpenRGB writes the
/// profile to a file named after it in its profile folder, so the name must be a plain Windows
/// file name: no path separators or reserved characters, no reserved device name, no leading or
/// trailing space, no trailing dot, and no invisible formatting characters such as the bidi
/// isolation marks a translation can insert. Names OpenRGB lists are checked with
/// [`valid_profile_name`] only.
pub fn valid_capture_name(name: &str) -> bool {
    // Compared as whole strings, never sliced by bytes: a name may hold multibyte characters.
    // Device names per Microsoft's file naming rules, with an extension too ("nul.txt").
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix).is_some_and(|rest| {
                matches!(
                    rest,
                    "0" | "1"
                        | "2"
                        | "3"
                        | "4"
                        | "5"
                        | "6"
                        | "7"
                        | "8"
                        | "9"
                        | "\u{B9}"
                        | "\u{B2}"
                        | "\u{B3}"
                )
            })
        });
    valid_profile_name(name)
        && name.trim() == name
        && !name.ends_with('.')
        && !device
        && !name.chars().any(|c| {
            matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
                || matches!(
                    c,
                    '\u{00AD}'
                        | '\u{061C}'
                        | '\u{180E}'
                        | '\u{200B}'..='\u{200F}'
                        | '\u{2028}'..='\u{202E}'
                        | '\u{2060}'..='\u{2064}'
                        | '\u{2066}'..='\u{2069}'
                        | '\u{FEFF}'
                )
        })
}

impl Client {
    /// Connects to `127.0.0.1:port`, names the client and negotiates the protocol version.
    pub fn connect(port: u16, timeouts: Timeouts) -> Result<Self, ClientError> {
        let addr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port));
        let stream =
            TcpStream::connect_timeout(&addr, timeouts.connect).map_err(ClientError::Connect)?;
        stream
            .set_read_timeout(Some(timeouts.io))
            .and_then(|()| stream.set_write_timeout(Some(timeouts.io)))
            .and_then(|()| stream.set_nodelay(true))
            .map_err(ClientError::Io)?;
        let mut client = Self {
            stream,
            version: 0,
            io: timeouts.io,
        };
        client.send(Packet::SetClientName, b"PowerTamer\0")?;
        client.send(
            Packet::ProtocolVersion,
            &CLIENT_PROTOCOL_VERSION.to_le_bytes(),
        )?;
        let payload = client.expect(Packet::ProtocolVersion, MAX_VERSION_PAYLOAD)?;
        let server: [u8; 4] = payload
            .as_slice()
            .try_into()
            .map_err(|_| ClientError::Protocol("bad_version_reply"))?;
        client.version = u32::from_le_bytes(server).min(CLIENT_PROTOCOL_VERSION);
        if client.version < PROFILE_MIN_VERSION {
            return Err(ClientError::Unsupported);
        }
        Ok(client)
    }

    pub const fn version(&self) -> u32 {
        self.version
    }

    pub const fn supports_active_profile(&self) -> bool {
        self.version >= ACTIVE_PROFILE_MIN_VERSION
    }

    fn send(&mut self, packet_kind: Packet, payload: &[u8]) -> Result<(), ClientError> {
        let mut packet = Vec::with_capacity(HEADER_LEN + payload.len());
        packet.extend_from_slice(MAGIC);
        packet.extend_from_slice(&0u32.to_le_bytes());
        packet.extend_from_slice(&packet_kind.id().to_le_bytes());
        packet.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        packet.extend_from_slice(payload);
        self.stream.write_all(&packet).map_err(ClientError::Io)
    }

    /// Fills `buf` before `deadline`, resetting the socket timeout to the time left before each
    /// read, so a server that trickles bytes cannot hold the worker past the deadline.
    fn read_exact_by(&mut self, buf: &mut [u8], deadline: Instant) -> Result<(), ClientError> {
        let mut filled = 0;
        while filled < buf.len() {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(ClientError::Protocol("reply_timeout"));
            }
            self.stream
                .set_read_timeout(Some(left))
                .map_err(ClientError::Io)?;
            match self.stream.read(&mut buf[filled..]) {
                Ok(0) => return Err(ClientError::Io(io::ErrorKind::UnexpectedEof.into())),
                Ok(read) => filled += read,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(err)
                    if matches!(
                        err.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    return Err(ClientError::Protocol("reply_timeout"));
                }
                Err(err) => return Err(ClientError::Io(err)),
            }
        }
        Ok(())
    }

    /// Reads packets until one has `id`, skipping a bounded number of unrelated notifications.
    fn expect(&mut self, packet_kind: Packet, max_payload: u32) -> Result<Vec<u8>, ClientError> {
        let id = packet_kind.id();
        // One deadline for the whole reply: a server that trickles notifications cannot hold
        // the worker for longer than one io timeout.
        let deadline = Instant::now() + self.io;
        for _ in 0..=MAX_SKIPPED_PACKETS {
            let mut header = [0u8; HEADER_LEN];
            self.read_exact_by(&mut header, deadline)?;
            if &header[0..4] != MAGIC {
                return Err(ClientError::Protocol("bad_magic"));
            }
            let packet_id = u32::from_le_bytes(header[8..12].try_into().unwrap_or_default());
            let size = u32::from_le_bytes(header[12..16].try_into().unwrap_or_default());
            if packet_id != id {
                if size > MAX_PAYLOAD {
                    return Err(ClientError::Protocol("payload_too_large"));
                }
                let mut remaining = size as usize;
                let mut discard = [0u8; 1024];
                while remaining > 0 {
                    let take = remaining.min(discard.len());
                    self.read_exact_by(&mut discard[..take], deadline)?;
                    remaining -= take;
                }
                continue;
            }
            if size > max_payload {
                return Err(ClientError::Protocol("payload_too_large"));
            }
            let mut payload = vec![0u8; size as usize];
            self.read_exact_by(&mut payload, deadline)?;
            return Ok(payload);
        }
        Err(ClientError::Protocol("reply_not_found"))
    }

    /// Returns the profile names the server offers.
    pub fn profile_list(&mut self) -> Result<Vec<String>, ClientError> {
        self.send(Packet::GetProfileList, &[])?;
        parse_profile_list(&self.expect(Packet::GetProfileList, MAX_PAYLOAD)?)
    }

    /// Returns the active profile name when the server can say.
    pub fn active_profile(&mut self) -> Result<Option<String>, ClientError> {
        if !self.supports_active_profile() {
            return Ok(None);
        }
        self.send(Packet::GetActiveProfile, &[])?;
        let payload = self.expect(Packet::GetActiveProfile, MAX_ACTIVE_PROFILE_PAYLOAD)?;
        let text = payload.split(|byte| *byte == 0).next().unwrap_or_default();
        if text.is_empty() {
            return Ok(None);
        }
        let name =
            std::str::from_utf8(text).map_err(|_| ClientError::Protocol("bad_active_profile"))?;
        if !valid_profile_name(name) {
            return Err(ClientError::Protocol("bad_active_profile"));
        }
        Ok(Some(name.to_owned()))
    }

    /// Loads `name` after checking that the server lists it. OpenRGB replies to nothing here.
    pub fn load_profile(&mut self, name: &str) -> Result<LoadOutcome, ClientError> {
        if !valid_profile_name(name) {
            return Err(ClientError::InvalidName);
        }
        if !self.profile_list()?.iter().any(|known| known == name) {
            return Err(ClientError::UnknownProfile);
        }
        let mut payload = name.as_bytes().to_vec();
        payload.push(0);
        self.send(Packet::LoadProfile, &payload)?;
        if !self.supports_active_profile() {
            return Ok(LoadOutcome::RequestedUnverified);
        }
        // The profile queue is ordered, so this answer reflects the load above. A server that
        // can answer and does not may have dropped the load: that is an error, so that a
        // restore debt is never cleared on it.
        match self.active_profile() {
            Ok(Some(active)) if active == name => Ok(LoadOutcome::Verified),
            Ok(Some(active)) => Ok(LoadOutcome::Mismatch(active)),
            Ok(None) => Ok(LoadOutcome::RequestedUnverified),
            Err(err) => Err(err),
        }
    }

    /// Saves the current lighting as a new profile. Explicit user action only; refuses a name
    /// that already exists or that is not a plain file name ([`valid_capture_name`]).
    pub fn save_profile(&mut self, name: &str) -> Result<(), ClientError> {
        if !valid_capture_name(name) {
            return Err(ClientError::InvalidName);
        }
        if self.profile_list()?.iter().any(|known| known == name) {
            return Err(ClientError::NameExists);
        }
        let mut payload = name.as_bytes().to_vec();
        payload.push(0);
        self.send(Packet::SaveProfile, &payload)
    }
}

fn parse_profile_list(payload: &[u8]) -> Result<Vec<String>, ClientError> {
    const BAD: ClientError = ClientError::Protocol("bad_profile_list");
    let total = u32::from_le_bytes(payload.get(0..4).ok_or(BAD)?.try_into().map_err(|_| BAD)?);
    if total as usize != payload.len() {
        return Err(BAD);
    }
    let count = u16::from_le_bytes(payload.get(4..6).ok_or(BAD)?.try_into().map_err(|_| BAD)?);
    if usize::from(count) > MAX_PROFILES {
        return Err(BAD);
    }
    let mut pos = 6usize;
    let mut names = Vec::with_capacity(usize::from(count));
    for _ in 0..count {
        let len = u16::from_le_bytes(
            payload
                .get(pos..pos + 2)
                .ok_or(BAD)?
                .try_into()
                .map_err(|_| BAD)?,
        );
        pos += 2;
        let raw = payload.get(pos..pos + usize::from(len)).ok_or(BAD)?;
        pos += usize::from(len);
        let text = raw.split(|byte| *byte == 0).next().unwrap_or_default();
        if let Ok(name) = std::str::from_utf8(text)
            && valid_profile_name(name)
        {
            names.push(name.to_owned());
        }
    }
    Ok(names)
}

#[cfg(test)]
pub(crate) mod fake {
    //! A scripted fake SDK server for tests.
    use super::*;
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::thread;

    pub type Received = Arc<Mutex<Vec<(u32, Vec<u8>)>>>;

    pub struct FakeServer {
        pub port: u16,
        pub received: Received,
        pub active: Arc<Mutex<String>>,
    }

    /// `version` is the server's protocol version; `profiles` its profile list.
    pub fn spawn(version: u32, profiles: &[&str]) -> FakeServer {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let received = Arc::new(Mutex::new(Vec::new()));
        let active = Arc::new(Mutex::new(String::new()));
        let profiles: Vec<String> = profiles.iter().map(|s| (*s).to_owned()).collect();
        let (rx, ac) = (Arc::clone(&received), Arc::clone(&active));
        thread::spawn(move || {
            while let Ok((mut stream, _)) = listener.accept() {
                loop {
                    let mut header = [0u8; HEADER_LEN];
                    if stream.read_exact(&mut header).is_err() {
                        break;
                    }
                    let id = u32::from_le_bytes(header[8..12].try_into().unwrap());
                    let size = u32::from_le_bytes(header[12..16].try_into().unwrap());
                    let mut payload = vec![0u8; size as usize];
                    if stream.read_exact(&mut payload).is_err() {
                        break;
                    }
                    rx.lock().unwrap().push((id, payload.clone()));
                    let reply = match id {
                        40 => Some(version.to_le_bytes().to_vec()),
                        150 => {
                            let mut body = vec![0u8; 4];
                            body.extend((profiles.len() as u16).to_le_bytes());
                            for name in &profiles {
                                body.extend(((name.len() + 1) as u16).to_le_bytes());
                                body.extend(name.as_bytes());
                                body.push(0);
                            }
                            let total = body.len() as u32;
                            body[0..4].copy_from_slice(&total.to_le_bytes());
                            Some(body)
                        }
                        152 => {
                            let text = payload.split(|b| *b == 0).next().unwrap().to_vec();
                            *ac.lock().unwrap() = String::from_utf8(text).unwrap();
                            None
                        }
                        156 => {
                            let mut body = ac.lock().unwrap().clone().into_bytes();
                            body.push(0);
                            Some(body)
                        }
                        _ => None,
                    };
                    if let Some(body) = reply {
                        let mut packet = MAGIC.to_vec();
                        packet.extend(0u32.to_le_bytes());
                        packet.extend(id.to_le_bytes());
                        packet.extend((body.len() as u32).to_le_bytes());
                        packet.extend(body);
                        if stream.write_all(&packet).is_err() {
                            break;
                        }
                    }
                }
            }
        });
        FakeServer {
            port,
            received,
            active,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::spawn;
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn loads_listed_profile_and_verifies_on_v6() {
        let server = spawn(6, &["Normal", "Night"]);
        let mut client = Client::connect(server.port, Timeouts::default()).unwrap();
        assert_eq!(client.version(), 6);
        assert_eq!(client.load_profile("Night").unwrap(), LoadOutcome::Verified);
        assert_eq!(*server.active.lock().unwrap(), "Night");
    }

    #[test]
    fn old_server_is_unverified() {
        let server = spawn(3, &["Normal"]);
        let mut client = Client::connect(server.port, Timeouts::default()).unwrap();
        assert_eq!(
            client.load_profile("Normal").unwrap(),
            LoadOutcome::RequestedUnverified
        );
    }

    #[test]
    fn unknown_profile_sends_no_load() {
        let server = spawn(6, &["Normal"]);
        let mut client = Client::connect(server.port, Timeouts::default()).unwrap();
        assert!(matches!(
            client.load_profile("Missing"),
            Err(ClientError::UnknownProfile)
        ));
        assert!(
            server
                .received
                .lock()
                .unwrap()
                .iter()
                .all(|(id, _)| *id != 152)
        );
    }

    #[test]
    fn only_allowlisted_packets_are_sent() {
        let server = spawn(6, &["A"]);
        let mut client = Client::connect(server.port, Timeouts::default()).unwrap();
        client.load_profile("A").unwrap();
        let ids: Vec<u32> = server
            .received
            .lock()
            .unwrap()
            .iter()
            .map(|p| p.0)
            .collect();
        for id in ids {
            assert!(
                // Wire IDs written out so the test does not trust the enum it checks.
                [50, 40, 150, 152, 156].contains(&id),
                "unexpected packet {id}"
            );
        }
    }

    #[test]
    fn a_server_that_trickles_its_reply_cannot_outlast_the_deadline() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut reply = MAGIC.to_vec();
                reply.extend(0u32.to_le_bytes());
                reply.extend(40u32.to_le_bytes());
                reply.extend(4u32.to_le_bytes());
                reply.extend(6u32.to_le_bytes());
                // One byte every 150 ms: each read succeeds before a per-read timeout would fire.
                for byte in reply {
                    thread::sleep(Duration::from_millis(150));
                    if stream.write_all(&[byte]).is_err() {
                        return;
                    }
                }
            }
        });
        let timeouts = Timeouts {
            connect: Duration::from_secs(1),
            io: Duration::from_millis(600),
        };
        let started = Instant::now();
        let result = Client::connect(port, timeouts);
        assert!(matches!(
            result,
            Err(ClientError::Protocol("reply_timeout"))
        ));
        assert!(started.elapsed() < Duration::from_millis(1500));
    }

    #[test]
    fn save_refuses_existing_name() {
        let server = spawn(6, &["A"]);
        let mut client = Client::connect(server.port, Timeouts::default()).unwrap();
        assert!(matches!(
            client.save_profile("A"),
            Err(ClientError::NameExists)
        ));
        client.save_profile("B").unwrap();
    }

    #[test]
    fn unreachable_server_fails_fast() {
        let port = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().port()
        };
        assert!(matches!(
            Client::connect(port, Timeouts::default()),
            Err(ClientError::Connect(_))
        ));
    }

    #[test]
    fn rejects_malformed_profile_list() {
        assert!(parse_profile_list(&[1, 2]).is_err());
        let mut bad = vec![0u8; 6];
        bad[0..4].copy_from_slice(&6u32.to_le_bytes());
        bad[4..6].copy_from_slice(&5u16.to_le_bytes());
        assert!(parse_profile_list(&bad).is_err());
    }

    #[test]
    fn rejects_bad_names() {
        assert!(!valid_profile_name(""));
        assert!(!valid_profile_name("a\0b"));
        assert!(!valid_profile_name(&"x".repeat(300)));
        assert!(valid_profile_name("Nuit éteint"));
    }

    #[test]
    fn capture_names_are_plain_file_names() {
        for name in [
            "PowerTamer capture 1",
            "Nuit éteint",
            "a.b",
            "COM10",
            "CONSOLE",
            "a€",
            "a€.txt",
            "€abc",
        ] {
            assert!(valid_capture_name(name), "{name}");
        }
        for name in [
            "PowerTamer capture \u{2068}1\u{2069}",
            "..\\x",
            "a/b",
            "c:d",
            "CON",
            "nul.txt",
            "Com1",
            "lpt9",
            "COM0",
            "lpt0",
            "COM\u{B9}",
            "x\u{061C}y",
            "x\u{2028}y",
            "name.",
            " name",
            "name ",
            "a\u{200B}b",
            "",
        ] {
            assert!(!valid_capture_name(name), "{name:?}");
        }
    }

    fn write_packet(stream: &mut TcpStream, id: u32, body: &[u8]) {
        let mut packet = MAGIC.to_vec();
        packet.extend(0u32.to_le_bytes());
        packet.extend(id.to_le_bytes());
        packet.extend((body.len() as u32).to_le_bytes());
        packet.extend(body);
        let _ = stream.write_all(&packet);
    }

    #[test]
    fn protocol_version_rejects_oversized_payload_before_reading_body() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                // Read both requests first: closing a socket with unread bytes resets it on
                // Windows, and the client would then see that instead of the reply.
                for _ in 0..2 {
                    let mut request = [0u8; HEADER_LEN];
                    stream.read_exact(&mut request).expect("request header");
                    let size = u32::from_le_bytes(request[12..16].try_into().unwrap());
                    let mut body = vec![0u8; size as usize];
                    stream.read_exact(&mut body).expect("request body");
                }
                // Header claims 5 bytes (> MAX_VERSION_PAYLOAD = 4) without sending a body.
                let mut header = MAGIC.to_vec();
                header.extend(0u32.to_le_bytes());
                header.extend(Packet::ProtocolVersion.id().to_le_bytes());
                header.extend(5u32.to_le_bytes());
                let _ = stream.write_all(&header);
            }
        });
        assert!(matches!(
            Client::connect(port, Timeouts::default()),
            Err(ClientError::Protocol("payload_too_large"))
        ));
    }

    #[test]
    fn active_profile_rejects_oversized_and_invalid_replies() {
        let spawn_active_reply = |body: Vec<u8>, header_only_len: Option<u32>| -> u16 {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            thread::spawn(move || {
                if let Ok((mut stream, _)) = listener.accept() {
                    for _ in 0..3 {
                        let mut header = [0u8; HEADER_LEN];
                        if stream.read_exact(&mut header).is_err() {
                            return;
                        }
                        let id = u32::from_le_bytes(header[8..12].try_into().unwrap());
                        let size = u32::from_le_bytes(header[12..16].try_into().unwrap());
                        let mut req = vec![0u8; size as usize];
                        if stream.read_exact(&mut req).is_err() {
                            return;
                        }
                        match id {
                            40 => write_packet(&mut stream, 40, &6u32.to_le_bytes()),
                            156 => {
                                if let Some(len) = header_only_len {
                                    let mut hdr = MAGIC.to_vec();
                                    hdr.extend(0u32.to_le_bytes());
                                    hdr.extend(156u32.to_le_bytes());
                                    hdr.extend(len.to_le_bytes());
                                    let _ = stream.write_all(&hdr);
                                } else {
                                    write_packet(&mut stream, 156, &body);
                                }
                            }
                            _ => {}
                        }
                    }
                }
            });
            port
        };

        // Header claims > 512 B: rejected before allocating/reading body.
        let port = spawn_active_reply(Vec::new(), Some(MAX_ACTIVE_PROFILE_PAYLOAD + 1));
        let mut client = Client::connect(port, Timeouts::default()).unwrap();
        assert!(matches!(
            client.active_profile(),
            Err(ClientError::Protocol("payload_too_large"))
        ));

        // Control character in profile name.
        let port = spawn_active_reply(b"bad\nname\0".to_vec(), None);
        let mut client = Client::connect(port, Timeouts::default()).unwrap();
        assert!(matches!(
            client.active_profile(),
            Err(ClientError::Protocol("bad_active_profile"))
        ));

        // Name longer than MAX_NAME_BYTES inside the 512 B packet cap.
        let mut long_name = vec![b'x'; MAX_NAME_BYTES + 1];
        long_name.push(0);
        let port = spawn_active_reply(long_name, None);
        let mut client = Client::connect(port, Timeouts::default()).unwrap();
        assert!(matches!(
            client.active_profile(),
            Err(ClientError::Protocol("bad_active_profile"))
        ));

        // Invalid UTF-8 bytes.
        let port = spawn_active_reply(b"\xff\xfe\0".to_vec(), None);
        let mut client = Client::connect(port, Timeouts::default()).unwrap();
        assert!(matches!(
            client.active_profile(),
            Err(ClientError::Protocol("bad_active_profile"))
        ));

        // Empty string stays Ok(None).
        let port = spawn_active_reply(b"\0".to_vec(), None);
        let mut client = Client::connect(port, Timeouts::default()).unwrap();
        assert_eq!(client.active_profile().unwrap(), None);
    }
}
