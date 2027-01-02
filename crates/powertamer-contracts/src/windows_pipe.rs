//! Local byte-stream transport shared by the core and its clients.

use std::ffi::c_void;
use std::future::{Future, poll_fn};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::task::Poll;

use serde::Serialize;
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::windows::named_pipe::{NamedPipeClient, NamedPipeServer, ServerOptions};
use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, HANDLE, INVALID_HANDLE_VALUE, LocalFree,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    EqualSid, GetTokenInformation, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_CREATE_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, FILE_GENERIC_READ,
    FILE_GENERIC_WRITE, OPEN_EXISTING, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
};
use windows_sys::Win32::System::Com::CoCreateGuid;
use windows_sys::Win32::System::Pipes::{
    GetNamedPipeClientProcessId, GetNamedPipeClientSessionId, GetNamedPipeServerProcessId,
    GetNamedPipeServerSessionId,
};
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, OpenProcess, OpenProcessToken,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};

pub use crate::{DEFAULT_MOCK_TAG, MockPipeTag, MockProfile};
use crate::{
    FrameError, MAX_CONCURRENT_CLIENTS, Mode, decode_payload, encode_frame, payload_length,
};

// FILE_APPEND_DATA is also FILE_CREATE_PIPE_INSTANCE for a pipe. The DACL
// includes it for the owner to create follow-on instances. Clients request
// only data access and do not open handles with this overlapping right.
const CLIENT_ACCESS: u32 = FILE_GENERIC_READ | (FILE_GENERIC_WRITE & !FILE_CREATE_PIPE_INSTANCE);

pub fn session_id() -> Option<u32> {
    let mut id = 0;
    // SAFETY: The destination is writable and the current PID is a valid input.
    (unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut id) } != 0).then_some(id)
}

pub fn pipe_name(session: Option<u32>) -> String {
    let suffix = session.map_or_else(|| "-unknown".into(), |id| id.to_string());
    format!(r"\\.\pipe\PowerTamer.Core.v1.s{suffix}")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PipeTarget {
    Real,
    Mock(MockPipeTag, MockProfile),
}

impl PipeTarget {
    pub fn expected_mode(&self) -> Mode {
        match self {
            Self::Real => Mode::Real,
            Self::Mock(..) => Mode::Mock,
        }
    }

    /// The profile a client must send and the server must report. Real targets have none.
    pub fn expected_profile(&self) -> Option<MockProfile> {
        match self {
            Self::Real => None,
            Self::Mock(_, profile) => Some(*profile),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MissingSessionId;

pub fn mock_pipe_name(session: Option<u32>, tag: &MockPipeTag) -> Result<String, MissingSessionId> {
    let session = session.ok_or(MissingSessionId)?;
    Ok(format!(
        r"\\.\pipe\PowerTamer.Mock.v1.s{session}.{}",
        tag.as_str()
    ))
}

pub fn resolve_pipe_name(
    target: &PipeTarget,
    session: Option<u32>,
) -> Result<String, MissingSessionId> {
    match target {
        PipeTarget::Real => Ok(pipe_name(session)),
        PipeTarget::Mock(tag, _) => mock_pipe_name(session, tag),
    }
}

pub fn ui_instance_key(
    target: &PipeTarget,
    session: Option<u32>,
) -> Result<String, MissingSessionId> {
    match target {
        PipeTarget::Real => {
            let suffix = session.map_or_else(|| "unknown".into(), |id| id.to_string());
            Ok(format!("PowerTamer.UI.Real.s{suffix}"))
        }
        PipeTarget::Mock(tag, profile) => {
            let session = session.ok_or(MissingSessionId)?;
            Ok(format!(
                "PowerTamer.UI.Mock.s{session}.{}.{}",
                tag.as_str(),
                profile.as_str()
            ))
        }
    }
}

struct LocalAllocation(*mut c_void);

impl Drop for LocalAllocation {
    fn drop(&mut self) {
        // SAFETY: The pointer was allocated by a Win32 API documented to use LocalFree.
        unsafe { LocalFree(self.0) };
    }
}

struct TokenUserBuffer(Vec<usize>);

impl TokenUserBuffer {
    fn read(process: HANDLE) -> io::Result<Self> {
        let mut token = null_mut();
        // SAFETY: process is a live handle or current process pseudo-handle.
        check(unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) })?;
        // SAFETY: OpenProcessToken transferred ownership of a valid token handle.
        let token = unsafe { OwnedHandle::from_raw_handle(token) };
        let mut size = 0;
        // SAFETY: The null/zero-size form queries the required size.
        unsafe { GetTokenInformation(token.as_raw_handle(), TokenUser, null_mut(), 0, &mut size) };
        if size < size_of::<TOKEN_USER>() as u32 {
            return Err(io::Error::last_os_error());
        }
        let mut buffer = vec![0usize; (size as usize).div_ceil(size_of::<usize>())];
        // SAFETY: The aligned buffer is writable and holds at least size bytes.
        check(unsafe {
            GetTokenInformation(
                token.as_raw_handle(),
                TokenUser,
                buffer.as_mut_ptr().cast(),
                size,
                &mut size,
            )
        })?;
        Ok(Self(buffer))
    }

    fn current() -> io::Result<Self> {
        // SAFETY: GetCurrentProcess returns the current process pseudo-handle.
        Self::read(unsafe { GetCurrentProcess() })
    }

    fn sid(&self) -> *mut c_void {
        // SAFETY: A successful TokenUser query initialized the aligned TOKEN_USER and its SID.
        unsafe { (*self.0.as_ptr().cast::<TOKEN_USER>()).User.Sid }
    }
}

fn check(success: i32) -> io::Result<()> {
    if success == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Create an overlapped listener with a protected DACL and a non-inheritable handle.
pub fn listen(name: &str, first: bool) -> io::Result<NamedPipeServer> {
    let user = TokenUserBuffer::current()?;
    let mut sid_text = null_mut();
    // SAFETY: user owns a valid SID. ConvertSidToStringSidW supplies a terminated string.
    check(unsafe { ConvertSidToStringSidW(user.sid(), &mut sid_text) })?;
    let _sid_allocation = LocalAllocation(sid_text.cast());
    // SAFETY: ConvertSidToStringSidW returned a terminated string in a live allocation.
    let sid = unsafe {
        let len = (0..).find(|&index| *sid_text.add(index) == 0).unwrap();
        String::from_utf16_lossy(std::slice::from_raw_parts(sid_text, len))
    };
    let access = CLIENT_ACCESS | FILE_CREATE_PIPE_INSTANCE;
    let descriptor = wide(&format!("D:P(A;;0x{access:x};;;{sid})"));
    let mut raw = null_mut();
    // SAFETY: descriptor is NUL-terminated; raw receives an owned descriptor on success.
    check(unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            descriptor.as_ptr(),
            SDDL_REVISION_1,
            &mut raw,
            null_mut(),
        )
    })?;
    let _descriptor_allocation = LocalAllocation(raw);
    let mut attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: raw,
        bInheritHandle: 0,
    };
    // SAFETY: The attributes and descriptor remain valid for CreateNamedPipeW.
    unsafe {
        ServerOptions::new()
            .first_pipe_instance(first)
            .reject_remote_clients(true)
            .max_instances(MAX_CONCURRENT_CLIENTS)
            .create_with_security_attributes_raw(
                name,
                (&mut attributes as *mut SECURITY_ATTRIBUTES).cast(),
            )
    }
}

pub fn open(name: &str) -> io::Result<NamedPipeClient> {
    let name = wide(name);
    // SAFETY: The local path is terminated and the optional arguments are null.
    let handle = unsafe {
        CreateFileW(
            name.as_ptr(),
            CLIENT_ACCESS,
            0,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
            null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: The handle was just opened for overlapped I/O; Tokio takes ownership.
    unsafe { NamedPipeClient::from_raw_handle(handle) }
}

#[derive(Clone, Copy)]
pub enum Peer<'a> {
    Client,
    Server { expected_image: &'a Path },
}

/// Reads the process ID of the peer connected to a named pipe handle.
pub fn peer_process_id(pipe: &impl AsRawHandle, peer: Peer<'_>) -> io::Result<u32> {
    let pipe = pipe.as_raw_handle();
    let mut pid = 0;
    // SAFETY: The connected pipe handle remains live and `pid` is writable.
    unsafe {
        check(match peer {
            Peer::Client => GetNamedPipeClientProcessId(pipe, &mut pid),
            Peer::Server { .. } => GetNamedPipeServerProcessId(pipe, &mut pid),
        })?;
    }
    Ok(pid)
}

/// Failure returned by [`verify_peer_detailed`].
#[derive(Debug)]
pub enum PeerError {
    /// Same session and account SID, basename `powertamer.exe`, different canonical path.
    OtherFolder(io::Error),
    /// Any other session, account, image, or OS query failure.
    Other(io::Error),
}

impl PeerError {
    pub fn into_io_error(self) -> io::Error {
        match self {
            Self::OtherFolder(err) | Self::Other(err) => err,
        }
    }
}

/// Check the account and session of a peer on the ordinary PowerTamer pipe.
///
/// The DACL and session check isolate other accounts and sessions. A basename
/// is only an image sanity check: when the genuine listener is absent, a
/// same-user executable named `powertamer.exe` can impersonate a server that
/// clients check by basename alone. The client supplies its own expected path
/// as defense in depth. Code running as the same user can still tamper with a
/// writable portable installation. Never reuse this check for the elevated
/// helper (#47).
pub fn verify_peer(pipe: &impl AsRawHandle, peer: Peer<'_>) -> io::Result<()> {
    verify_peer_detailed(pipe, peer).map_err(PeerError::into_io_error)
}

/// Like [`verify_peer`], distinguishing a same-session, same-user `powertamer.exe`
/// located in another folder from other verification failures.
pub fn verify_peer_detailed(pipe: &impl AsRawHandle, peer: Peer<'_>) -> Result<(), PeerError> {
    let pipe = pipe.as_raw_handle();
    let mut pid = 0;
    let mut client_session = 0;
    let mut server_session = 0;
    // SAFETY: The connected pipe handle remains live and all outputs are writable.
    unsafe {
        check(match peer {
            Peer::Client => GetNamedPipeClientProcessId(pipe, &mut pid),
            Peer::Server { .. } => GetNamedPipeServerProcessId(pipe, &mut pid),
        })
        .map_err(PeerError::Other)?;
        check(GetNamedPipeClientSessionId(pipe, &mut client_session)).map_err(PeerError::Other)?;
        check(GetNamedPipeServerSessionId(pipe, &mut server_session)).map_err(PeerError::Other)?;
    }
    verify_session(client_session, server_session).map_err(PeerError::Other)?;
    // SAFETY: pid was obtained from the connected pipe. OpenProcess returns an owned handle.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return Err(PeerError::Other(io::Error::last_os_error()));
    }
    // SAFETY: OpenProcess succeeded and the handle has not been transferred elsewhere.
    let process = unsafe { OwnedHandle::from_raw_handle(process) };
    let mut image = vec![0; 32_768];
    let mut len = image.len() as u32;
    // SAFETY: image has room for len UTF-16 units; process is open for query.
    check(unsafe {
        QueryFullProcessImageNameW(process.as_raw_handle(), 0, image.as_mut_ptr(), &mut len)
    })
    .map_err(PeerError::Other)?;
    let image = std::ffi::OsString::from_wide(&image[..len as usize]);
    match TokenUserBuffer::read(process.as_raw_handle()) {
        Ok(peer) => {
            let user = TokenUserBuffer::current().map_err(PeerError::Other)?;
            // SAFETY: Both token buffers own valid SIDs for the duration of the call.
            unsafe { verify_user(peer.sid(), user.sid()) }.map_err(PeerError::Other)?;
        }
        // An elevated same-user process may deny token query. The DACL,
        // session checks and accessible process image still apply.
        Err(error)
            if error.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32)
                && matches!(peer, Peer::Client) => {}
        Err(error) => return Err(PeerError::Other(error)),
    }
    verify_image_detailed(Path::new(&image), peer, Path::canonicalize)
}

fn verify_session(client: u32, server: u32) -> io::Result<()> {
    (client == server)
        .then_some(())
        .ok_or_else(|| io::ErrorKind::PermissionDenied.into())
}

// Both pointers must refer to live, valid SIDs for the call.
unsafe fn verify_user(peer: *mut c_void, current: *mut c_void) -> io::Result<()> {
    // SAFETY: The caller guarantees valid SID pointers.
    (unsafe { EqualSid(peer, current) } != 0)
        .then_some(())
        .ok_or_else(|| io::ErrorKind::PermissionDenied.into())
}

#[cfg(test)]
fn verify_image(
    image: &Path,
    peer: Peer<'_>,
    canonicalize: impl Fn(&Path) -> io::Result<PathBuf>,
) -> io::Result<()> {
    verify_image_detailed(image, peer, canonicalize).map_err(PeerError::into_io_error)
}

fn verify_image_detailed(
    image: &Path,
    peer: Peer<'_>,
    canonicalize: impl Fn(&Path) -> io::Result<PathBuf>,
) -> Result<(), PeerError> {
    let Some(basename) = image.file_name() else {
        return Err(PeerError::Other(io::ErrorKind::PermissionDenied.into()));
    };
    if let Peer::Server { expected_image } = peer {
        if !basename.eq_ignore_ascii_case("powertamer.exe") {
            return Err(PeerError::Other(io::ErrorKind::PermissionDenied.into()));
        }
        let actual = canonicalize(image).map_err(PeerError::Other)?;
        let expected = canonicalize(expected_image).map_err(PeerError::Other)?;
        if actual != expected {
            return Err(PeerError::OtherFolder(
                io::ErrorKind::PermissionDenied.into(),
            ));
        }
    }
    Ok(())
}

pub fn new_instance_id() -> io::Result<String> {
    let mut id = windows_sys::core::GUID::from_u128(0);
    // SAFETY: id is a writable GUID. CoCreateGuid requires no COM apartment.
    let result = unsafe { CoCreateGuid(&mut id) };
    if result < 0 {
        return Err(io::Error::from_raw_os_error(result));
    }
    let [a, b, c, d, e, f, g, h] = id.data4;
    Ok(format!(
        "{:08x}-{:04x}-{:04x}-{a:02x}{b:02x}-{c:02x}{d:02x}{e:02x}{f:02x}{g:02x}{h:02x}",
        id.data1, id.data2, id.data3
    ))
}

pub async fn receive(reader: &mut (impl AsyncRead + Unpin)) -> Result<Value, FrameError> {
    let mut header = [0; 4];
    reader.read_exact(&mut header).await?;
    let mut payload = vec![0; payload_length(header)?];
    reader.read_exact(&mut payload).await?;
    decode_payload(&payload)
}

pub async fn send(
    writer: &mut (impl AsyncWrite + Unpin),
    message: &impl Serialize,
) -> Result<(), FrameError> {
    writer.write_all(&encode_frame(message)?).await?;
    Ok(())
}

pub enum First<A, B> {
    Left(A),
    Right(B),
}

/// Race independent operations. Callers close the connection if either operation
/// may have consumed part of a frame before cancellation.
pub async fn race<A, B>(
    left: impl Future<Output = A>,
    right: impl Future<Output = B>,
) -> First<A, B> {
    let mut left = std::pin::pin!(left);
    let mut right = std::pin::pin!(right);
    poll_fn(|cx| {
        if let Poll::Ready(value) = left.as_mut().poll(cx) {
            return Poll::Ready(First::Left(value));
        }
        right.as_mut().poll(cx).map(First::Right)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSidToSidW, GetSecurityInfo, SE_KERNEL_OBJECT,
    };
    use windows_sys::Win32::Security::{
        ACCESS_ALLOWED_ACE, DACL_SECURITY_INFORMATION, GetAce, GetSecurityDescriptorControl,
        SE_DACL_PROTECTED,
    };

    #[test]
    fn pipe_names_include_decimal_session_or_explicit_unknown() {
        assert_eq!(pipe_name(Some(42)), r"\\.\pipe\PowerTamer.Core.v1.s42");
        assert_eq!(pipe_name(None), r"\\.\pipe\PowerTamer.Core.v1.s-unknown");
    }

    #[test]
    fn validates_and_canonicalizes_the_entire_mock_tag() {
        assert_eq!(MockPipeTag::default().as_str(), DEFAULT_MOCK_TAG);
        assert_eq!(MockPipeTag::parse("TAG-A"), MockPipeTag::parse("tag-a"));
        assert_eq!(MockPipeTag::parse("A").unwrap().as_str(), "a");
        assert_eq!(MockPipeTag::parse("TAG_09").unwrap().as_str(), "tag_09");
        assert!(MockPipeTag::parse(&"A".repeat(32)).is_ok());
        assert!(MockPipeTag::parse(&"A".repeat(33)).is_err());
        for invalid in [
            "", " tag", "tag ", "a\tb", "a\n", "a\0", "ä", "Ｔ", "a/b", "a\\b", "a.b", "..", "a:b",
        ] {
            assert_eq!(
                MockPipeTag::parse(invalid),
                Err(crate::InvalidMockPipeTag),
                "{invalid:?}"
            );
        }
    }

    #[test]
    fn pipe_targets_select_the_namespace_and_expected_mode() {
        let real = PipeTarget::Real;
        let tag = MockPipeTag::parse("TAG-A").unwrap();
        let mock = PipeTarget::Mock(tag.clone(), MockProfile::Exploratory);
        assert_eq!(real.expected_mode(), Mode::Real);
        assert_eq!(mock.expected_mode(), Mode::Mock);
        assert_eq!(real.expected_profile(), None);
        assert_eq!(mock.expected_profile(), Some(MockProfile::Exploratory));
        assert_eq!(
            resolve_pipe_name(&real, Some(42)).unwrap(),
            pipe_name(Some(42))
        );
        assert_eq!(resolve_pipe_name(&real, None).unwrap(), pipe_name(None));
        assert_eq!(
            resolve_pipe_name(&mock, Some(42)).unwrap(),
            r"\\.\pipe\PowerTamer.Mock.v1.s42.tag-a"
        );
        assert_eq!(mock_pipe_name(None, &tag), Err(MissingSessionId));
        assert_eq!(resolve_pipe_name(&mock, None), Err(MissingSessionId));
        assert_eq!(
            ui_instance_key(&real, Some(42)).unwrap(),
            "PowerTamer.UI.Real.s42"
        );
        assert_eq!(
            ui_instance_key(&real, None).unwrap(),
            "PowerTamer.UI.Real.sunknown"
        );
        assert_eq!(
            ui_instance_key(&mock, Some(42)).unwrap(),
            "PowerTamer.UI.Mock.s42.tag-a.exploratory"
        );
        assert_eq!(ui_instance_key(&mock, None), Err(MissingSessionId));
    }

    #[test]
    fn rejects_other_sessions() {
        assert!(verify_session(42, 42).is_ok());
        assert_eq!(
            verify_session(42, 43).unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
    }

    #[test]
    fn rejects_a_different_account_sid() {
        let current = TokenUserBuffer::current().unwrap();
        let mut other = null_mut();
        // SAFETY: The string is terminated and the output receives an owned SID.
        check(unsafe { ConvertStringSidToSidW(wide("S-1-5-7").as_ptr(), &mut other) }).unwrap();
        let _allocation = LocalAllocation(other);
        // SAFETY: The current token buffer and the allocated SID are both live.
        unsafe {
            assert!(verify_user(current.sid(), current.sid()).is_ok());
            assert_eq!(
                verify_user(other, current.sid()).unwrap_err().kind(),
                io::ErrorKind::PermissionDenied
            );
        }
    }

    #[test]
    fn requires_the_expected_server_image_even_with_the_same_basename() {
        let expected_image = Path::new(r"install\powertamer.exe");
        let peer = Peer::Server { expected_image };
        let normalized = |path: &Path| Ok(path.to_owned());
        assert!(verify_image(expected_image, peer, normalized).is_ok());
        assert_eq!(
            verify_image(Path::new(r"other\powertamer.exe"), peer, normalized)
                .unwrap_err()
                .kind(),
            io::ErrorKind::PermissionDenied
        );
        assert!(matches!(
            verify_image_detailed(Path::new(r"other\powertamer.exe"), peer, normalized),
            Err(PeerError::OtherFolder(_))
        ));
        assert!(matches!(
            verify_image_detailed(Path::new(r"other\impostor.exe"), peer, normalized),
            Err(PeerError::Other(_))
        ));
        assert!(matches!(
            verify_image_detailed(Path::new(r"other\powertamer.exe"), peer, |_| Err(
                io::ErrorKind::NotFound.into()
            )),
            Err(PeerError::Other(_))
        ));
    }

    #[test]
    fn listener_dacl_contains_only_the_current_user_sid() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_io()
            .build()
            .unwrap();
        let _entered = runtime.enter();
        let test_name = format!(
            "{}.Test.{}",
            pipe_name(session_id()),
            new_instance_id().unwrap()
        );
        let pipe = listen(&test_name, true).unwrap();
        let mut acl = null_mut();
        let mut descriptor = null_mut();
        // SAFETY: The pipe is live and both output pointers are writable.
        let status = unsafe {
            GetSecurityInfo(
                pipe.as_raw_handle(),
                SE_KERNEL_OBJECT,
                DACL_SECURITY_INFORMATION,
                null_mut(),
                null_mut(),
                &mut acl,
                null_mut(),
                &mut descriptor,
            )
        };
        assert_eq!(status, 0);
        let _descriptor = LocalAllocation(descriptor);
        assert!(!acl.is_null());
        let mut control = 0;
        let mut revision = 0;
        // SAFETY: GetSecurityInfo initialized the descriptor and DACL in its allocation.
        check(unsafe { GetSecurityDescriptorControl(descriptor, &mut control, &mut revision) })
            .unwrap();
        assert_ne!(control & SE_DACL_PROTECTED, 0);
        // SAFETY: The DACL pointer stays live for the duration of the test.
        assert_eq!(unsafe { (*acl).AceCount }, 1);
        let mut ace = null_mut();
        // SAFETY: The DACL is live and its first ACE exists.
        check(unsafe { GetAce(acl, 0, &mut ace) }).unwrap();
        // SAFETY: The descriptor was created with a single ACCESS_ALLOWED_ACE.
        let ace = unsafe { &*ace.cast::<ACCESS_ALLOWED_ACE>() };
        assert_eq!(ace.Header.AceType, 0);
        assert_eq!(ace.Mask, CLIENT_ACCESS | FILE_CREATE_PIPE_INSTANCE);
        let user = TokenUserBuffer::current().unwrap();
        let sid = (&raw const ace.SidStart).cast_mut().cast();
        // SAFETY: The ACE and the token buffer each contain a complete SID.
        assert_ne!(unsafe { EqualSid(sid, user.sid()) }, 0);
    }
}
