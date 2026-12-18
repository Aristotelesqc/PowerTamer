//! HTTPS fetch rules for the updater (ADR 0009 §3), independent of the transport.
//!
//! A fetch starts at a GitHub Releases address of this repository and follows only HTTP `302`
//! redirects, either to another release address of the repository (`releases/latest/download`
//! redirects to the tagged release) or to one of GitHub's release-asset hosts. Any other status,
//! host, scheme, port or redirect count fails the fetch. The body is capped before it is read
//! into memory or written anywhere.
//!
//! The Windows transport lives in `winhttp`; tests drive [`fetch`] with a scripted transport.

/// An `https://` address reduced to what the updater may connect to: a lowercase host on the
/// default port and an absolute path, with an optional query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HttpsUrl {
    host: String,
    path_and_query: String,
}

impl HttpsUrl {
    /// Accepts `https://host/path[?query]` only: no user name, password, port or fragment, a host
    /// of ASCII letters, digits, dots and hyphens, and printable ASCII without spaces or
    /// backslashes in the path.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let rest = text.strip_prefix("https://")?;
        let slash = rest.find('/')?;
        let (host, path_and_query) = rest.split_at(slash);
        let host_ok = !host.is_empty()
            && host.len() <= 253
            && !host.starts_with(['.', '-'])
            && !host.ends_with(['.', '-'])
            && !host.contains("..")
            && host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'));
        let path_ok = path_and_query
            .bytes()
            .all(|b| b.is_ascii_graphic() && !matches!(b, b'\\' | b'#'));
        (host_ok && path_ok).then(|| Self {
            host: host.to_ascii_lowercase(),
            path_and_query: path_and_query.to_owned(),
        })
    }

    pub(crate) fn host(&self) -> &str {
        &self.host
    }

    /// The request target, such as `/owner/repo/releases/download/v1.0.0/stable.json`.
    pub(crate) fn path_and_query(&self) -> &str {
        &self.path_and_query
    }

    /// The path without its query.
    pub(crate) fn path(&self) -> &str {
        self.path_and_query
            .split_once('?')
            .map_or(&self.path_and_query, |(path, _)| path)
    }
}

/// Where a fetch may start and where its redirects may lead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Policy {
    /// The host every fetch starts on.
    pub(crate) origin_host: &'static str,
    /// Every address on `origin_host` must have a path under this prefix.
    pub(crate) origin_path_prefix: &'static str,
    /// Hosts a `302` from the origin may lead to. A redirect from one of them is refused.
    pub(crate) asset_hosts: &'static [&'static str],
    pub(crate) max_redirects: usize,
}

/// This repository's GitHub Releases and GitHub's release-asset hosts (ADR 0009 §3).
pub(crate) const RELEASES: Policy = Policy {
    origin_host: "github.com",
    origin_path_prefix: "/Aristotelesqc/PowerTamer/releases/",
    asset_hosts: &[
        "objects.githubusercontent.com",
        "release-assets.githubusercontent.com",
    ],
    max_redirects: 3,
};

impl Policy {
    /// Whether `url` is an address of the origin under the allowed path prefix.
    pub(crate) fn is_origin(&self, url: &HttpsUrl) -> bool {
        url.host == self.origin_host
            && url.path().starts_with(self.origin_path_prefix)
            && !url
                .path()
                .split('/')
                .any(|part| part == "." || part == "..")
    }

    fn is_asset_host(&self, url: &HttpsUrl) -> bool {
        self.asset_hosts.contains(&url.host.as_str())
    }

    fn allows_redirect(&self, from: &HttpsUrl, to: &HttpsUrl) -> bool {
        self.is_origin(from) && (self.is_origin(to) || self.is_asset_host(to))
    }
}

/// Why a fetch failed. Each one maps to an ADR 0009 §3 error code in `check`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NetError {
    /// The address is not an allowed `https://` address of the origin.
    Url,
    /// DNS, proxy, TLS, timeout or connection failure, with the platform's error number.
    Transport(u32),
    /// The server answered with a status other than `200` or `302`.
    Status(u16),
    /// A redirect with a status other than `302`, without a valid `Location`, to a host or path
    /// the policy does not allow, or one too many.
    Redirect,
    /// The body is larger than the caller's limit.
    TooLarge,
}

/// What one request returned, before any redirect is followed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Reply {
    /// Status `200`; the body went to the sink.
    Body,
    /// A `3xx` status with its `Location` header, if any. No body was read.
    Redirect {
        status: u16,
        location: Option<String>,
    },
}

/// A body consumer. Returning an error stops the transfer.
pub(crate) type Sink<'a> = dyn FnMut(&[u8]) -> Result<(), NetError> + 'a;

/// One HTTPS `GET` that never follows redirects by itself.
pub(crate) trait Transport {
    /// Requests `url`. On `200`, passes the body to `sink` in order, in chunks, and returns
    /// [`Reply::Body`]. On `3xx`, reads no body and returns [`Reply::Redirect`]. Any other status
    /// is [`NetError::Status`]. `limit` is the most body bytes the caller accepts; a transport may
    /// refuse a larger declared length early with [`NetError::TooLarge`].
    fn get(&mut self, url: &HttpsUrl, limit: u64, sink: &mut Sink<'_>) -> Result<Reply, NetError>;
}

/// Fetches `url` under `policy`, passing at most `limit` body bytes to `sink`.
///
/// Returns the last address on the origin, such as the tagged release a
/// `releases/latest/download` address led to.
pub(crate) fn fetch_into(
    transport: &mut dyn Transport,
    policy: &Policy,
    url: &str,
    limit: u64,
    sink: &mut Sink<'_>,
) -> Result<HttpsUrl, NetError> {
    let mut current = HttpsUrl::parse(url).ok_or(NetError::Url)?;
    if !policy.is_origin(&current) {
        return Err(NetError::Url);
    }
    let mut last_origin = current.clone();
    let mut redirects = 0;
    loop {
        let mut received: u64 = 0;
        let mut counted = |chunk: &[u8]| {
            received = received.saturating_add(chunk.len() as u64);
            if received > limit {
                return Err(NetError::TooLarge);
            }
            sink(chunk)
        };
        match transport.get(&current, limit, &mut counted)? {
            Reply::Body => return Ok(last_origin),
            Reply::Redirect { status, location } => {
                redirects += 1;
                let next = location
                    .as_deref()
                    .and_then(HttpsUrl::parse)
                    .filter(|_| status == 302 && redirects <= policy.max_redirects)
                    .filter(|next| policy.allows_redirect(&current, next))
                    .ok_or(NetError::Redirect)?;
                if policy.is_origin(&next) {
                    last_origin = next.clone();
                }
                current = next;
            }
        }
    }
}

/// Fetches `url` under `policy` into memory, refusing a body larger than `limit` bytes. Returns
/// the body and the last address on the origin (see [`fetch_into`]).
pub(crate) fn fetch(
    transport: &mut dyn Transport,
    policy: &Policy,
    url: &str,
    limit: u64,
) -> Result<(Vec<u8>, HttpsUrl), NetError> {
    let mut body = Vec::new();
    let resolved = fetch_into(transport, policy, url, limit, &mut |chunk| {
        body.extend_from_slice(chunk);
        Ok(())
    })?;
    Ok((body, resolved))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Serves scripted replies by address and records every request.
    #[derive(Default)]
    pub(crate) struct Scripted {
        pub(crate) replies: HashMap<String, Result<ScriptedReply, NetError>>,
        pub(crate) requested: Vec<String>,
    }

    #[derive(Clone)]
    pub(crate) enum ScriptedReply {
        Body(Vec<u8>),
        Redirect(u16, Option<String>),
    }

    impl Scripted {
        pub(crate) fn body(mut self, url: &str, body: &[u8]) -> Self {
            self.replies
                .insert(url.into(), Ok(ScriptedReply::Body(body.to_vec())));
            self
        }

        pub(crate) fn redirect(mut self, url: &str, status: u16, location: Option<&str>) -> Self {
            self.replies.insert(
                url.into(),
                Ok(ScriptedReply::Redirect(status, location.map(Into::into))),
            );
            self
        }

        pub(crate) fn error(mut self, url: &str, error: NetError) -> Self {
            self.replies.insert(url.into(), Err(error));
            self
        }
    }

    impl Transport for Scripted {
        fn get(
            &mut self,
            url: &HttpsUrl,
            _limit: u64,
            sink: &mut Sink<'_>,
        ) -> Result<Reply, NetError> {
            let key = format!("https://{}{}", url.host(), url.path_and_query());
            self.requested.push(key.clone());
            match self.replies.get(&key).cloned() {
                None => Err(NetError::Status(404)),
                Some(Err(error)) => Err(error),
                Some(Ok(ScriptedReply::Redirect(status, location))) => {
                    Ok(Reply::Redirect { status, location })
                }
                Some(Ok(ScriptedReply::Body(body))) => {
                    // Two chunks, so the size cap is checked across chunk boundaries.
                    let (first, second) = body.split_at(body.len() / 2);
                    sink(first)?;
                    sink(second)?;
                    Ok(Reply::Body)
                }
            }
        }
    }

    const LATEST: &str =
        "https://github.com/Aristotelesqc/PowerTamer/releases/latest/download/stable.json";
    const TAGGED: &str =
        "https://github.com/Aristotelesqc/PowerTamer/releases/download/v0.3.0/stable.json";
    fn body(transport: &mut Scripted, url: &str, limit: u64) -> Result<Vec<u8>, NetError> {
        fetch(transport, &RELEASES, url, limit).map(|(body, _)| body)
    }

    const ASSET: &str = "https://release-assets.githubusercontent.com/github-production-release-asset/1/2?sp=r&sig=x";

    #[test]
    fn parse_accepts_only_plain_https_addresses() {
        let url = HttpsUrl::parse("https://GitHub.com/a/b?x=1").unwrap();
        assert_eq!(url.host(), "github.com");
        assert_eq!(url.path_and_query(), "/a/b?x=1");
        for bad in [
            "http://github.com/a",
            "https://github.com",
            "https://github.com:443/a",
            "https://user@github.com/a",
            "https://github.com/a#frag",
            "https://github.com/a b",
            "https://github.com/a\\b",
            "https:///a",
            "https://.github.com/a",
            "https://github..com/a",
            "https://gith\u{fc}b.com/a",
            "HTTPS://github.com/a",
        ] {
            assert_eq!(HttpsUrl::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn origin_requires_the_repository_releases_path() {
        let ok = HttpsUrl::parse(TAGGED).unwrap();
        assert!(RELEASES.is_origin(&ok));
        for bad in [
            "https://github.com/Aristotelesqc/PowerTamer/raw/dev/LICENSE",
            "https://github.com/someone/PowerTamer/releases/download/v1/stable.json",
            "https://github.com/Aristotelesqc/PowerTamer/releases/../raw/dev/LICENSE",
            "https://github.com.evil.example/Aristotelesqc/PowerTamer/releases/x",
            "https://objects.githubusercontent.com/Aristotelesqc/PowerTamer/releases/x",
        ] {
            assert!(!RELEASES.is_origin(&HttpsUrl::parse(bad).unwrap()), "{bad}");
        }
    }

    #[test]
    fn follows_release_and_asset_redirects() {
        let mut transport = Scripted::default()
            .redirect(LATEST, 302, Some(TAGGED))
            .redirect(TAGGED, 302, Some(ASSET))
            .body(ASSET, b"manifest");
        assert_eq!(body(&mut transport, LATEST, 100), Ok(b"manifest".to_vec()));
        assert_eq!(transport.requested, [LATEST, TAGGED, ASSET]);
    }

    #[test]
    fn follows_exactly_the_maximum_number_of_redirects() {
        const TAGGED_AGAIN: &str = "https://github.com/Aristotelesqc/PowerTamer/releases/download/v0.3.0/stable.json?again";
        let mut transport = Scripted::default()
            .redirect(LATEST, 302, Some(TAGGED))
            .redirect(TAGGED, 302, Some(TAGGED_AGAIN))
            .redirect(TAGGED_AGAIN, 302, Some(ASSET))
            .body(ASSET, b"manifest");
        assert_eq!(
            fetch(&mut transport, &RELEASES, LATEST, 100),
            Ok((b"manifest".to_vec(), HttpsUrl::parse(TAGGED_AGAIN).unwrap()))
        );
    }

    #[test]
    fn refuses_a_start_outside_the_origin() {
        let mut transport = Scripted::default();
        for url in [
            "https://example.com/Aristotelesqc/PowerTamer/releases/x",
            "http://github.com/Aristotelesqc/PowerTamer/releases/x",
            ASSET,
        ] {
            assert_eq!(body(&mut transport, url, 100), Err(NetError::Url));
        }
        assert!(transport.requested.is_empty());
    }

    #[test]
    fn refuses_unexpected_redirects() {
        let cases = [
            (301, Some(TAGGED)),
            (307, Some(ASSET)),
            (302, None),
            (302, Some("http://release-assets.githubusercontent.com/x")),
            (302, Some("https://example.com/x")),
            (302, Some("https://raw.githubusercontent.com/a/b")),
            (302, Some("/relative/path")),
        ];
        for (status, location) in cases {
            let mut transport = Scripted::default().redirect(LATEST, status, location);
            assert_eq!(
                body(&mut transport, LATEST, 100),
                Err(NetError::Redirect),
                "{status} {location:?}"
            );
        }
    }

    #[test]
    fn refuses_a_redirect_from_an_asset_host() {
        let mut transport = Scripted::default()
            .redirect(TAGGED, 302, Some(ASSET))
            .redirect(ASSET, 302, Some(TAGGED));
        assert_eq!(body(&mut transport, TAGGED, 100), Err(NetError::Redirect));
    }

    #[test]
    fn refuses_too_many_redirects() {
        let mut transport = Scripted::default().redirect(TAGGED, 302, Some(TAGGED));
        assert_eq!(body(&mut transport, TAGGED, 100), Err(NetError::Redirect));
        assert_eq!(transport.requested.len(), RELEASES.max_redirects + 1);
    }

    #[test]
    fn caps_the_body_and_passes_statuses_and_transport_errors_through() {
        let mut transport = Scripted::default().body(TAGGED, b"0123456789");
        assert_eq!(body(&mut transport, TAGGED, 10), Ok(b"0123456789".to_vec()));
        assert_eq!(body(&mut transport, TAGGED, 9), Err(NetError::TooLarge));
        let mut transport = Scripted::default().error(TAGGED, NetError::Transport(12029));
        assert_eq!(
            body(&mut transport, TAGGED, 10),
            Err(NetError::Transport(12029))
        );
        let mut transport = Scripted::default();
        assert_eq!(body(&mut transport, TAGGED, 10), Err(NetError::Status(404)));
    }
}
