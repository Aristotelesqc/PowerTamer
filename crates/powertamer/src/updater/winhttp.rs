//! The Windows transport for updater fetches: one WinHTTP `GET` per call (ADR 0009 Â§3).
//!
//! TLS 1.2 or later only, certificate chain, name and expiry checks left to Windows (WinHTTP
//! checks no revocation by default; the signed manifest is the trust anchor), the system proxy,
//! no cookies, no credentials and no automatic redirects: [`super::net::fetch_into`] decides each
//! redirect.

use std::ffi::c_void;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, GetLastError};
use windows_sys::Win32::Networking::WinHttp::{
    INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    WINHTTP_DISABLE_AUTHENTICATION, WINHTTP_DISABLE_COOKIES, WINHTTP_FLAG_SECURE,
    WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3,
    WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_OPTION_REDIRECT_POLICY,
    WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_OPTION_SECURE_PROTOCOLS,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE,
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption,
    WinHttpSetTimeouts,
};

use super::net::{HttpsUrl, NetError, Reply, Sink, Transport};

const CHUNK_BYTES: usize = 64 * 1024;
/// Name resolution, connection and sending each give up after 30 s; a stalled read after 60 s.
const RESOLVE_CONNECT_SEND_MS: i32 = 30_000;
const RECEIVE_MS: i32 = 60_000;

/// A WinHTTP handle, closed when dropped.
struct Handle(*mut c_void);

impl Handle {
    fn new(raw: *mut c_void) -> Result<Self, NetError> {
        if raw.is_null() {
            Err(last_error())
        } else {
            Ok(Self(raw))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: `self.0` is a live handle returned by WinHTTP and is closed exactly once.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn last_error() -> NetError {
    // SAFETY: GetLastError has no preconditions.
    NetError::Transport(unsafe { GetLastError() })
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn check(ok: i32) -> Result<(), NetError> {
    if ok == 0 { Err(last_error()) } else { Ok(()) }
}

fn set_u32_option(handle: &Handle, option: u32, value: u32) -> Result<(), NetError> {
    // SAFETY: `handle` is live and the buffer is a `u32` of the stated size.
    check(unsafe {
        WinHttpSetOption(
            handle.0,
            option,
            (&raw const value).cast(),
            size_of::<u32>() as u32,
        )
    })
}

/// A WinHTTP session for the updater, with its TLS, proxy and timeout settings.
pub(crate) struct WinHttpTransport {
    session: Handle,
}

impl WinHttpTransport {
    pub(crate) fn new() -> Result<Self, NetError> {
        let agent = wide(concat!("PowerTamer/", env!("CARGO_PKG_VERSION")));
        // SAFETY: `agent` is NUL-terminated and outlives the call; null proxy strings are allowed
        // with the automatic proxy access type.
        let session = Handle::new(unsafe {
            WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                null(),
                null(),
                0,
            )
        })?;
        // TLS 1.3 is unknown to older Windows 10 builds, which refuse the combined flags; TLS 1.2
        // alone is the floor either way.
        set_u32_option(
            &session,
            WINHTTP_OPTION_SECURE_PROTOCOLS,
            WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3,
        )
        .or_else(|_| {
            set_u32_option(
                &session,
                WINHTTP_OPTION_SECURE_PROTOCOLS,
                WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2,
            )
        })?;
        set_u32_option(
            &session,
            WINHTTP_OPTION_REDIRECT_POLICY,
            WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
        )?;
        // SAFETY: `session` is a live session handle.
        check(unsafe {
            WinHttpSetTimeouts(
                session.0,
                RESOLVE_CONNECT_SEND_MS,
                RESOLVE_CONNECT_SEND_MS,
                RESOLVE_CONNECT_SEND_MS,
                RECEIVE_MS,
            )
        })?;
        Ok(Self { session })
    }
}

impl Transport for WinHttpTransport {
    fn get(&mut self, url: &HttpsUrl, limit: u64, sink: &mut Sink<'_>) -> Result<Reply, NetError> {
        let host = wide(url.host());
        // SAFETY: the session is live and `host` is NUL-terminated and outlives the call.
        let connection = Handle::new(unsafe {
            WinHttpConnect(
                self.session.0,
                host.as_ptr(),
                INTERNET_DEFAULT_HTTPS_PORT,
                0,
            )
        })?;
        let verb = wide("GET");
        let target = wide(url.path_and_query());
        // SAFETY: the connection is live, the strings are NUL-terminated and outlive the call,
        // and null version, referrer and accept types are allowed.
        let request = Handle::new(unsafe {
            WinHttpOpenRequest(
                connection.0,
                verb.as_ptr(),
                target.as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            )
        })?;
        set_u32_option(
            &request,
            WINHTTP_OPTION_DISABLE_FEATURE,
            WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION,
        )?;
        // SAFETY: the request is live and sends no extra headers or body.
        check(unsafe { WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0) })?;
        // SAFETY: the request was sent; the reserved argument must be null.
        check(unsafe { WinHttpReceiveResponse(request.0, null_mut()) })?;

        let status = query_status(&request)?;
        match status {
            200 => {
                read_body(&request, limit, sink)?;
                Ok(Reply::Body)
            }
            300..=399 => Ok(Reply::Redirect {
                status,
                location: query_location(&request),
            }),
            other => Err(NetError::Status(other)),
        }
    }
}

fn query_status(request: &Handle) -> Result<u16, NetError> {
    let mut status: u32 = 0;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: the buffer is a `u32` of the stated size; a null name and index are allowed.
    check(unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut status).cast(),
            &mut size,
            null_mut(),
        )
    })?;
    u16::try_from(status).map_err(|_| NetError::Status(0))
}

/// The `Location` header, or `None` when it is missing or not valid UTF-16.
fn query_location(request: &Handle) -> Option<String> {
    let mut size: u32 = 0;
    // SAFETY: a null buffer asks for the required size in bytes.
    let ok = unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_LOCATION,
            null(),
            null_mut(),
            &mut size,
            null_mut(),
        )
    };
    // SAFETY: GetLastError has no preconditions.
    if ok != 0 || unsafe { GetLastError() } != ERROR_INSUFFICIENT_BUFFER || size > 16 * 1024 {
        return None;
    }
    let mut buffer = vec![0u16; (size as usize).div_ceil(2)];
    // SAFETY: `buffer` holds at least `size` bytes.
    let ok = unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_LOCATION,
            null(),
            buffer.as_mut_ptr().cast(),
            &mut size,
            null_mut(),
        )
    };
    if ok == 0 {
        return None;
    }
    buffer.truncate(size as usize / 2);
    String::from_utf16(&buffer).ok()
}

fn read_body(request: &Handle, limit: u64, sink: &mut Sink<'_>) -> Result<(), NetError> {
    let mut buffer = vec![0u8; CHUNK_BYTES];
    let mut total: u64 = 0;
    loop {
        let mut read: u32 = 0;
        // SAFETY: `buffer` holds `CHUNK_BYTES` writable bytes.
        check(unsafe {
            WinHttpReadData(
                request.0,
                buffer.as_mut_ptr().cast(),
                CHUNK_BYTES as u32,
                &mut read,
            )
        })?;
        if read == 0 {
            return Ok(());
        }
        total += u64::from(read);
        if total > limit {
            return Err(NetError::TooLarge);
        }
        sink(&buffer[..read as usize])?;
    }
}

#[cfg(test)]
mod tests {
    use super::super::net::{Policy, RELEASES, fetch};
    use super::*;

    /// A GitHub address that redirects to `raw.githubusercontent.com`, standing in for a release
    /// asset until a release exists.
    const RAW_LICENSE: &str = "https://github.com/Aristotelesqc/PowerTamer/raw/dev/LICENSE";
    const RAW: Policy = Policy {
        origin_host: "github.com",
        origin_path_prefix: "/Aristotelesqc/PowerTamer/raw/",
        asset_hosts: &["raw.githubusercontent.com"],
        max_redirects: 3,
    };

    fn network_tests_enabled() -> bool {
        std::env::var_os("POWERTAMER_NETWORK_TESTS").is_some_and(|value| value == "1")
    }

    // Retry the complete test fetch once so each attempt enforces the same redirect and size limits.
    fn retry_github_503<T>(
        mut request: impl FnMut() -> Result<T, NetError>,
        wait: impl FnOnce(std::time::Duration),
    ) -> Result<T, NetError> {
        match request() {
            Err(NetError::Status(503)) => {
                eprintln!("GitHub returned HTTP 503, retrying once in 2 seconds");
                wait(std::time::Duration::from_secs(2));
                request()
            }
            result => result,
        }
    }

    #[test]
    fn retries_only_http_503_and_returns_the_second_result() {
        for result in [Ok(()), Err(NetError::Status(503)), Err(NetError::Redirect)] {
            let mut replies = [Err(NetError::Status(503)), result.clone()].into_iter();
            assert_eq!(retry_github_503(|| replies.next().unwrap(), |_| {}), result);
            assert!(replies.next().is_none());
        }
        for result in [
            Ok(()),
            Err(NetError::Status(502)),
            Err(NetError::Transport(503)),
            Err(NetError::Redirect),
            Err(NetError::TooLarge),
            Err(NetError::Url),
        ] {
            assert_eq!(
                retry_github_503(|| result.clone(), |_| panic!("unexpected retry")),
                result
            );
        }
    }

    /// Reaches GitHub over WinHTTP, follows its `302` and reads the body. Runs only with
    /// `POWERTAMER_NETWORK_TESTS=1`, which CI sets.
    #[test]
    fn fetches_through_a_github_redirect() {
        if !network_tests_enabled() {
            return;
        }
        let mut transport = WinHttpTransport::new().unwrap();
        let mut license = |limit| {
            retry_github_503(
                || fetch(&mut transport, &RAW, RAW_LICENSE, limit),
                std::thread::sleep,
            )
        };
        let (body, _) = license(64 * 1024).unwrap();
        assert!(
            String::from_utf8(body)
                .unwrap()
                .contains("GNU AFFERO GENERAL PUBLIC LICENSE")
        );
        assert_eq!(license(16).map(|(body, _)| body), Err(NetError::TooLarge));
    }

    /// The same real redirect is refused under the release policy, whose asset hosts do not
    /// include `raw.githubusercontent.com`.
    #[test]
    fn release_policy_refuses_a_real_redirect_elsewhere() {
        if !network_tests_enabled() {
            return;
        }
        let mut transport = WinHttpTransport::new().unwrap();
        let policy = Policy {
            origin_path_prefix: RAW.origin_path_prefix,
            ..RELEASES
        };
        assert_eq!(
            fetch(&mut transport, &policy, RAW_LICENSE, 64 * 1024).map(|(body, _)| body),
            Err(NetError::Redirect)
        );
    }

    /// A real release asset of another public repository: one `302` from `github.com` to
    /// `release-assets.githubusercontent.com` with its long signed query, under the release
    /// asset hosts. Stands in for our own release until one exists (#355).
    #[test]
    fn fetches_a_real_release_asset() {
        if !network_tests_enabled() {
            return;
        }
        const ASSET: &str = "https://github.com/BurntSushi/ripgrep/releases/download/14.1.1/ripgrep-14.1.1-x86_64-pc-windows-msvc.zip.sha256";
        let policy = Policy {
            origin_path_prefix: "/BurntSushi/ripgrep/releases/",
            ..RELEASES
        };
        let mut transport = WinHttpTransport::new().unwrap();
        let (body, _) = fetch(&mut transport, &policy, ASSET, 4 * 1024).unwrap();
        assert!(
            String::from_utf8(body)
                .unwrap()
                .contains("d0f534024c42afd6cb4d38907c25cd2b249b79bbe6cc1dbee8e3e37c2b6e25a1")
        );
    }
}
