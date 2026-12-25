//! A manifest check: fetch the channel's signed manifest, verify it and decide (ADR 0009 §3).
//!
//! A check reads nothing but the manifest and its signature, and changes nothing on disk: the
//! high-water marks rise only once a build is verified and staged (ADR 0036 §1), never here.

use super::machine::{BuildRef, CheckOutcome, UpdaterState};
use super::manifest::{self, Channel, Manifest, State, UpdateError};
use super::net::{self, HttpsUrl, NetError, Policy, Transport};
use super::semver::SemVer;
use std::time::Duration;

/// A manifest is a few kilobytes; anything near this size is not one of ours.
pub(crate) const MANIFEST_MAX_BYTES: u64 = 256 * 1024;
/// A Minisign signature file is about 300 bytes.
pub(crate) const SIGNATURE_MAX_BYTES: u64 = 4 * 1024;

/// The public Minisign keys a manifest must be signed with, `[active_key, next_key]`.
///
/// Empty until the owner creates the release key (#355, `scripts/new-update-signing-key.ps1`), so
/// every check fails closed with `update_signature_invalid`.
pub(crate) const TRUSTED_KEYS: &[&str] = &[];

/// The manifest and signature addresses of a channel. The check reads the signature from the
/// release the manifest address resolved to, which for Stable is the tagged release `latest`
/// led to: the latest Stable release, or the rolling
/// `dev-channel` pre-release (ADR 0009 §3).
pub(crate) fn manifest_urls(channel: Channel) -> (&'static str, &'static str) {
    match channel {
        Channel::Stable => (
            "https://github.com/Aristotelesqc/PowerTamer/releases/latest/download/stable.json",
            "https://github.com/Aristotelesqc/PowerTamer/releases/latest/download/stable.json.minisig",
        ),
        Channel::Dev => (
            "https://github.com/Aristotelesqc/PowerTamer/releases/download/dev-channel/dev.json",
            "https://github.com/Aristotelesqc/PowerTamer/releases/download/dev-channel/dev.json.minisig",
        ),
    }
}

pub(crate) fn channel_name(channel: Channel) -> &'static str {
    match channel {
        Channel::Stable => "stable",
        Channel::Dev => "dev",
    }
}

/// What a check needs besides the network.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CheckInputs<'a> {
    pub(crate) channel: Channel,
    pub(crate) running: &'a SemVer,
    /// The channel's persisted high-water marks.
    pub(crate) state: &'a State,
    pub(crate) stable_base_floor: &'a SemVer,
    /// The config and journal schema versions of the data on disk ([`super::schemas::on_disk`]).
    pub(crate) on_disk_schemas: (u32, u32),
    /// An explicit, user-confirmed `Dev -> Stable` switch (ADR 0025 §3).
    pub(crate) confirmed_channel_switch: bool,
    pub(crate) trusted_keys: &'a [&'a str],
}

/// A manifest paired with the exact signed JSON bytes and detached Minisign signature that
/// verified it, so staging and pre-install re-verification keep the authentic proof on disk.
#[derive(Debug)]
pub(crate) struct VerifiedManifest {
    pub(crate) manifest: Manifest,
    pub(crate) raw_json: Vec<u8>,
    pub(crate) signature: String,
}

/// The result of a successful check.
#[derive(Debug)]
pub(crate) enum Found {
    UpToDate,
    /// A verified manifest for a newer build. The archive is not fetched yet.
    Available(Box<VerifiedManifest>),
}

/// How long to wait before each new attempt when a manifest and its signature do not match. The
/// `dev` pair is replaced as two separate files, so a check can fall between the two (ADR 0009 §2).
const PAIR_RETRY_DELAYS: [Duration; 2] = if cfg!(test) {
    [Duration::ZERO; 2]
} else {
    [Duration::from_secs(1), Duration::from_secs(3)]
};

/// Fetches and verifies the channel's manifest, then decides whether it offers an upgrade.
pub(crate) fn check(
    transport: &mut dyn Transport,
    policy: &Policy,
    inputs: CheckInputs<'_>,
) -> Result<Found, UpdateError> {
    // No compiled-in key yet (#355): nothing can verify, so do not touch the network.
    if inputs.trusted_keys.is_empty() {
        return Err(UpdateError::SignatureInvalid);
    }
    let mut delays = PAIR_RETRY_DELAYS.iter();
    let verified = loop {
        match fetch_pair(transport, policy, inputs) {
            Err(UpdateError::SignatureInvalid) => match delays.next() {
                Some(delay) => std::thread::sleep(*delay),
                None => return Err(UpdateError::SignatureInvalid),
            },
            result => break result?,
        }
    };
    // The archive must come from this repository's releases too, so a signed manifest cannot
    // point the download anywhere else.
    if !HttpsUrl::parse(&verified.manifest.archive.url).is_some_and(|url| policy.is_origin(&url)) {
        return Err(UpdateError::ArchiveInvalid);
    }
    let decision = manifest::decide(
        &verified.manifest,
        inputs.running,
        inputs.state,
        inputs.stable_base_floor,
        inputs.on_disk_schemas,
        inputs.confirmed_channel_switch,
    )?;
    Ok(match decision {
        manifest::Decision::UpToDate => Found::UpToDate,
        manifest::Decision::Available => Found::Available(Box::new(verified)),
    })
}

/// Fetches a manifest and its signature, and verifies one against the other.
fn fetch_pair(
    transport: &mut dyn Transport,
    policy: &Policy,
    inputs: CheckInputs<'_>,
) -> Result<VerifiedManifest, UpdateError> {
    let (manifest_url, _) = manifest_urls(inputs.channel);
    let (manifest_bytes, resolved) =
        net::fetch(transport, policy, manifest_url, MANIFEST_MAX_BYTES)
            .map_err(|error| fetch_error(error, UpdateError::ArchiveInvalid))?;
    // The signature of the same release, even if `latest` moved between the two requests.
    let signature_url = format!("https://{}{}.minisig", resolved.host(), resolved.path());
    let (signature_bytes, _) =
        net::fetch(transport, policy, &signature_url, SIGNATURE_MAX_BYTES)
            .map_err(|error| fetch_error(error, UpdateError::SignatureInvalid))?;
    let signature =
        std::str::from_utf8(&signature_bytes).map_err(|_| UpdateError::SignatureInvalid)?;
    let manifest = manifest::parse_verified(
        &manifest_bytes,
        signature,
        inputs.trusted_keys,
        inputs.channel,
    )?;
    Ok(VerifiedManifest {
        manifest,
        raw_json: manifest_bytes,
        signature: signature.to_owned(),
    })
}

/// A body over its limit is not a file we published; anything else is a network failure.
fn fetch_error(error: NetError, too_large: UpdateError) -> UpdateError {
    match error {
        NetError::TooLarge => too_large,
        NetError::Url | NetError::Transport(_) | NetError::Status(_) | NetError::Redirect => {
            UpdateError::NetworkError
        }
    }
}

/// The build a verified manifest offers, as the contract reports it.
pub(crate) fn build_ref(manifest: &Manifest) -> BuildRef {
    BuildRef {
        version: manifest.version.clone(),
        label: manifest.label.clone(),
        channel: channel_name(manifest.channel).into(),
    }
}

/// Runs a check through `updater`: `checking`, then `up_to_date`, `available` or `error`.
///
/// Returns the verified manifest when a build is available, for the download step. A check that
/// cannot start (another step runs) is refused with `update_in_progress` and changes nothing.
pub(crate) fn run_check(
    lock: &super::lock::UpdateLock,
    updater: &mut UpdaterState,
    transport: &mut dyn Transport,
    policy: &Policy,
    inputs: CheckInputs<'_>,
    now_utc: impl FnOnce() -> String,
) -> Result<Option<Box<VerifiedManifest>>, UpdateError> {
    // Serialize against the exclusive installer even for a user-initiated check.
    let _lease = lock.acquire_shared().map_err(|err| err.update_error())?;
    if updater
        .pending_channel()
        .is_some_and(|old| old != channel_name(inputs.channel))
    {
        // The service must discard the previous channel's pending build first.
        return Err(UpdateError::InProgress);
    }
    updater
        .begin_check()
        .map_err(|refused| refused.update_error().unwrap_or(UpdateError::InProgress))?;
    match check(transport, policy, inputs) {
        Ok(found) => {
            let (outcome, manifest) = match found {
                Found::UpToDate => (CheckOutcome::UpToDate, None),
                Found::Available(verified) => (
                    CheckOutcome::Available(build_ref(&verified.manifest)),
                    Some(verified),
                ),
            };
            updater
                .finish_check(outcome, now_utc())
                .expect("the updater is checking");
            // A manifest newer than the running build may match the already staged one.
            Ok(manifest.filter(|_| updater.phase() == super::machine::Phase::Available))
        }
        Err(error) => {
            updater.fail(error).expect("the updater is checking");
            Err(error)
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::machine::Phase;
    use super::super::net::RELEASES;
    use super::super::net::tests::Scripted;
    use super::*;

    // Test-only Minisign key and prehashed signatures, made with a throwaway key whose secret is
    // not kept. They sign the exact manifest strings below.
    const KEY: &str = "RWR1mbkJ1i/DfC+g8lQ2Z6C9IjKrmr4pTj6g2NvZ7xmCF8sT006tJWHs";

    const STABLE: &str = r#"{"schema_version":1,"channel":"stable","arch":"x64","version":"0.3.0","label":"v0.3.0","published_at_utc":"2026-12-18T00:00:00Z","archive":{"filename":"powertamer-0.3.0-windows-x64.zip","url":"https://github.com/Aristotelesqc/PowerTamer/releases/download/v0.3.0/powertamer-0.3.0-windows-x64.zip","size_bytes":10,"sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},"files":[{"path":"powertamer.exe","size_bytes":5,"sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}],"min_supported_upgrade_from":"0.1.0","elevated_helper_protocol_version":1,"schema_ceilings":{"config":1,"journal":1}}"#;
    const STABLE_SIG: &str = "untrusted comment: test signature
RUR1mbkJ1i/DfGOX6q15T1vsNv6PrO6zVjtuRZLQmCiVce5dbwj+lo6N32tfwuxjp82/wg3MXavgrjaWYqoZVC2O6ezhhoq7RQ0=
trusted comment: timestamp:1766016000\tfile:stable.json\tprehashed
6s9bOUQSjGiMczVXmu3QR8cuXJmF+K+JxwF7NLujiy/1zWuLusaPpBCziJ36MzlkkBSOWC9AYJYz+2ize06QAw==";

    const DEV: &str = r#"{"schema_version":1,"channel":"dev","arch":"x64","version":"0.3.0-dev.7","label":"v0.3.0-dev.7","published_at_utc":"2026-12-18T00:00:00Z","archive":{"filename":"powertamer-0.3.0-dev.7-windows-x64.zip","url":"https://github.com/Aristotelesqc/PowerTamer/releases/download/dev-channel/powertamer-0.3.0-dev.7-windows-x64.zip","size_bytes":10,"sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},"files":[{"path":"powertamer.exe","size_bytes":5,"sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}],"min_supported_upgrade_from":"0.1.0","elevated_helper_protocol_version":1,"schema_ceilings":{"config":1,"journal":1}}"#;
    const DEV_SIG: &str = "untrusted comment: test signature
RUR1mbkJ1i/DfPnn84F+C0Rns1L3pT+EsezzOFIeHZXcXtaAj+uItd+p6mAe2avJX/Mr7ppMyeBbE7bf+nclu/RfHmDu5c95jQo=
trusted comment: timestamp:1766016000\tfile:dev.json\tprehashed
AkFhV/qmkQXud93c4THSFWtoKEdbyejmrvQ+XfMrVuw16KvBNKq66Hj2jWOBUHtGNmvM0TOyej4bhUS+WiQ8AA==";

    /// Signed, but its archive points outside this repository's releases.
    const FOREIGN: &str = r#"{"schema_version":1,"channel":"stable","arch":"x64","version":"0.3.0","label":"v0.3.0","published_at_utc":"2026-12-18T00:00:00Z","archive":{"filename":"powertamer-0.3.0-windows-x64.zip","url":"https://example.com/powertamer-0.3.0-windows-x64.zip","size_bytes":10,"sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},"files":[{"path":"powertamer.exe","size_bytes":5,"sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}],"min_supported_upgrade_from":"0.1.0","elevated_helper_protocol_version":1,"schema_ceilings":{"config":1,"journal":1}}"#;
    const FOREIGN_SIG: &str = "untrusted comment: test signature
RUR1mbkJ1i/DfKh1Y977sWQvlrUX3+P1haq+5ieMeFdhibo2K2PW1/pWkr8Yo6dnLzlGj2C0Z6wELxdZ/5z9XmotS8nxBUWg9Q0=
trusted comment: timestamp:1766016000\tfile:foreign.json\tprehashed
nnXtY6khJeoV03phT49IIYD3ne5JDMb/oOtkWX5muVHQPlQZrIS76bG+1CcdG4yL/zspaUNbsU+sU5gL2mqqAw==";

    const NOW: &str = "2026-12-18T12:00:00Z";

    fn lock() -> super::super::lock::UpdateLock {
        super::super::lock::UpdateLock::new(Box::new(
            crate::gate::test_support::FakeConfigLock::new(),
        ))
    }

    #[cfg(windows)]
    pub(in crate::updater) fn signed_fixture() -> (Scripted, &'static str) {
        (serve(Channel::Stable, STABLE, STABLE_SIG), KEY)
    }

    fn serve(channel: Channel, manifest: &str, signature: &str) -> Scripted {
        let (manifest_url, signature_url) = manifest_urls(channel);
        Scripted::default()
            .body(manifest_url, manifest.as_bytes())
            .body(signature_url, signature.as_bytes())
    }

    fn run(
        transport: &mut Scripted,
        channel: Channel,
        running: &str,
        state: &State,
        keys: &[&str],
    ) -> Result<Found, UpdateError> {
        let running = SemVer::parse(running).unwrap();
        let floor = SemVer::parse("0.1.0").unwrap();
        check(
            transport,
            &RELEASES,
            CheckInputs {
                channel,
                running: &running,
                state,
                stable_base_floor: &floor,
                on_disk_schemas: (1, 1),
                confirmed_channel_switch: false,
                trusted_keys: keys,
            },
        )
    }

    #[test]
    fn channels_read_their_own_release_addresses() {
        for channel in [Channel::Stable, Channel::Dev] {
            let (manifest, signature) = manifest_urls(channel);
            assert_eq!(signature, format!("{manifest}.minisig"));
            assert!(RELEASES.is_origin(&HttpsUrl::parse(manifest).unwrap()));
        }
    }

    #[test]
    fn a_newer_signed_build_is_available() {
        let mut transport = serve(Channel::Stable, STABLE, STABLE_SIG);
        let found = run(
            &mut transport,
            Channel::Stable,
            "0.2.0",
            &State::default(),
            &[KEY],
        );
        let Ok(Found::Available(verified)) = found else {
            panic!("expected an available build, got {found:?}");
        };
        assert_eq!(verified.manifest.version, "0.3.0");
        assert_eq!(verified.raw_json, STABLE.as_bytes());
        assert_eq!(verified.signature, STABLE_SIG);
        let mut transport = serve(Channel::Dev, DEV, DEV_SIG);
        assert!(matches!(
            run(
                &mut transport,
                Channel::Dev,
                "0.3.0-dev.6",
                &State::default(),
                &[KEY]
            ),
            Ok(Found::Available(_))
        ));
    }

    #[test]
    fn the_running_build_is_up_to_date() {
        let mut transport = serve(Channel::Stable, STABLE, STABLE_SIG);
        assert!(matches!(
            run(
                &mut transport,
                Channel::Stable,
                "0.3.0",
                &State::default(),
                &[KEY]
            ),
            Ok(Found::UpToDate)
        ));
    }

    #[test]
    fn without_a_trusted_key_every_check_fails_closed() {
        assert!(TRUSTED_KEYS.is_empty());
        let mut transport = serve(Channel::Stable, STABLE, STABLE_SIG);
        assert_eq!(
            run(
                &mut transport,
                Channel::Stable,
                "0.2.0",
                &State::default(),
                TRUSTED_KEYS
            )
            .unwrap_err(),
            UpdateError::SignatureInvalid
        );
        assert!(transport.requested.is_empty());
    }

    #[test]
    fn the_signature_comes_from_the_release_the_manifest_resolved_to() {
        let (latest, latest_sig) = manifest_urls(Channel::Stable);
        let tagged =
            "https://github.com/Aristotelesqc/PowerTamer/releases/download/v0.3.0/stable.json";
        let mut transport = Scripted::default()
            .redirect(latest, 302, Some(tagged))
            .body(tagged, STABLE.as_bytes())
            .body(&format!("{tagged}.minisig"), STABLE_SIG.as_bytes())
            // A newer release published between the two requests.
            .body(latest_sig, DEV_SIG.as_bytes());
        assert!(matches!(
            run(
                &mut transport,
                Channel::Stable,
                "0.2.0",
                &State::default(),
                &[KEY]
            ),
            Ok(Found::Available(_))
        ));
        assert_eq!(
            transport.requested,
            [latest, tagged, &format!("{tagged}.minisig")]
        );
    }

    #[test]
    fn a_manifest_signed_for_the_other_channel_or_tampered_is_refused() {
        // The Dev manifest served at the Stable address: signed, but for the wrong channel.
        let mut transport = serve(Channel::Stable, DEV, DEV_SIG);
        assert_eq!(
            run(
                &mut transport,
                Channel::Stable,
                "0.2.0",
                &State::default(),
                &[KEY]
            )
            .unwrap_err(),
            UpdateError::ArchiveInvalid
        );
        let tampered = STABLE.replace("0.3.0", "0.4.0");
        let mut transport = serve(Channel::Stable, &tampered, STABLE_SIG);
        assert_eq!(
            run(
                &mut transport,
                Channel::Stable,
                "0.2.0",
                &State::default(),
                &[KEY]
            )
            .unwrap_err(),
            UpdateError::SignatureInvalid
        );
    }

    /// Serves the signature of the previous manifest for the first requests, as a check that falls
    /// between the two uploads of a new `dev` build sees it.
    struct Replacing {
        old: Scripted,
        new: Scripted,
        old_signatures: usize,
        requests: usize,
    }

    impl Transport for Replacing {
        fn get(
            &mut self,
            url: &HttpsUrl,
            limit: u64,
            sink: &mut net::Sink<'_>,
        ) -> Result<net::Reply, NetError> {
            self.requests += 1;
            if url.path().ends_with(".minisig") && self.old_signatures > 0 {
                self.old_signatures -= 1;
                return self.old.get(url, limit, sink);
            }
            self.new.get(url, limit, sink)
        }
    }

    #[test]
    fn a_pair_caught_between_two_uploads_is_fetched_again_a_few_times() {
        let running = SemVer::parse("0.3.0-dev.6").unwrap();
        let floor = SemVer::parse("0.1.0").unwrap();
        let state = State::default();
        let run = |old_signatures| {
            let mut transport = Replacing {
                old: serve(Channel::Dev, DEV, STABLE_SIG),
                new: serve(Channel::Dev, DEV, DEV_SIG),
                old_signatures,
                requests: 0,
            };
            let found = check(
                &mut transport,
                &RELEASES,
                CheckInputs {
                    channel: Channel::Dev,
                    running: &running,
                    state: &state,
                    stable_base_floor: &floor,
                    on_disk_schemas: (1, 1),
                    confirmed_channel_switch: false,
                    trusted_keys: &[KEY],
                },
            );
            (found.map(|_| ()), transport.requests)
        };
        assert_eq!(run(0), (Ok(()), 2));
        assert_eq!(run(2), (Ok(()), 6));
        // A mismatch that lasts is refused, after a bounded number of attempts.
        assert_eq!(run(9), (Err(UpdateError::SignatureInvalid), 6));
    }

    #[test]
    fn an_archive_outside_the_repository_releases_is_refused() {
        let mut transport = serve(Channel::Stable, FOREIGN, FOREIGN_SIG);
        assert_eq!(
            run(
                &mut transport,
                Channel::Stable,
                "0.2.0",
                &State::default(),
                &[KEY]
            )
            .unwrap_err(),
            UpdateError::ArchiveInvalid
        );
    }

    #[test]
    fn a_replayed_older_manifest_is_refused() {
        let state = State {
            highest_accepted_version: Some("0.4.0".into()),
            highest_published_at_utc: None,
        };
        let mut transport = serve(Channel::Stable, STABLE, STABLE_SIG);
        assert_eq!(
            run(&mut transport, Channel::Stable, "0.2.0", &state, &[KEY]).unwrap_err(),
            UpdateError::RollbackBlocked
        );
    }

    #[test]
    fn network_failures_and_oversized_files_map_to_their_codes() {
        let (manifest_url, signature_url) = manifest_urls(Channel::Stable);
        let mut missing = Scripted::default();
        assert_eq!(
            run(
                &mut missing,
                Channel::Stable,
                "0.2.0",
                &State::default(),
                &[KEY]
            )
            .unwrap_err(),
            UpdateError::NetworkError
        );
        let mut redirected =
            Scripted::default().redirect(manifest_url, 302, Some("https://example.com/x"));
        assert_eq!(
            run(
                &mut redirected,
                Channel::Stable,
                "0.2.0",
                &State::default(),
                &[KEY]
            )
            .unwrap_err(),
            UpdateError::NetworkError
        );
        let huge = vec![b' '; MANIFEST_MAX_BYTES as usize + 1];
        let mut big_manifest = Scripted::default()
            .body(manifest_url, &huge)
            .body(signature_url, STABLE_SIG.as_bytes());
        assert_eq!(
            run(
                &mut big_manifest,
                Channel::Stable,
                "0.2.0",
                &State::default(),
                &[KEY]
            )
            .unwrap_err(),
            UpdateError::ArchiveInvalid
        );
        let mut big_signature = Scripted::default()
            .body(manifest_url, STABLE.as_bytes())
            .body(signature_url, &huge[..SIGNATURE_MAX_BYTES as usize + 1]);
        assert_eq!(
            run(
                &mut big_signature,
                Channel::Stable,
                "0.2.0",
                &State::default(),
                &[KEY]
            )
            .unwrap_err(),
            UpdateError::SignatureInvalid
        );
    }

    fn inputs<'a>(running: &'a SemVer, state: &'a State, keys: &'a [&'a str]) -> CheckInputs<'a> {
        CheckInputs {
            channel: Channel::Stable,
            running,
            state,
            stable_base_floor: running,
            on_disk_schemas: (1, 1),
            confirmed_channel_switch: false,
            trusted_keys: keys,
        }
    }

    #[test]
    fn run_check_moves_the_updater_through_its_phases() {
        let running = SemVer::parse("0.2.0").unwrap();
        let state = State::default();
        let mut updater = UpdaterState::new(None);
        let mut transport = serve(Channel::Stable, STABLE, STABLE_SIG);
        let verified = run_check(
            &lock(),
            &mut updater,
            &mut transport,
            &RELEASES,
            inputs(&running, &state, &[KEY]),
            || NOW.into(),
        )
        .unwrap()
        .unwrap();
        assert_eq!(verified.manifest.version, "0.3.0");
        assert_eq!(updater.phase(), Phase::Available);
        assert_eq!(
            updater.target(),
            Some(&BuildRef {
                version: "0.3.0".into(),
                label: "v0.3.0".into(),
                channel: "stable".into(),
            })
        );
        assert_eq!(updater.last_checked_at_utc(), Some(NOW));
    }

    #[test]
    fn checking_during_install_does_not_touch_the_network_or_state() {
        let lock = lock();
        let install = lock.acquire_exclusive().unwrap();
        let mut state = UpdaterState::default();
        let running = SemVer::parse("0.2.0").unwrap();
        let mut transport = serve(Channel::Stable, STABLE, STABLE_SIG);
        assert_eq!(
            run_check(
                &lock,
                &mut state,
                &mut transport,
                &RELEASES,
                inputs(&running, &State::default(), &[KEY]),
                || NOW.into()
            )
            .unwrap_err(),
            UpdateError::InProgress
        );
        assert_eq!(state, UpdaterState::default());
        drop(install);
        let offer = run_check(
            &lock,
            &mut state,
            &mut transport,
            &RELEASES,
            inputs(&running, &State::default(), &[KEY]),
            || NOW.into(),
        )
        .unwrap()
        .unwrap();
        state
            .begin_download(offer.manifest.archive.size_bytes)
            .unwrap();
        state
            .record_progress(offer.manifest.archive.size_bytes)
            .unwrap();
        state.finish_download().unwrap();
        state.finish_verification().unwrap();
        let mut transport = serve(Channel::Stable, STABLE, STABLE_SIG);
        assert!(
            run_check(
                &lock,
                &mut state,
                &mut transport,
                &RELEASES,
                inputs(&running, &State::default(), &[KEY]),
                || NOW.into()
            )
            .unwrap()
            .is_none()
        );
        assert_eq!(state.phase(), Phase::Staged);
    }

    #[test]
    fn run_check_reports_failures_and_keeps_the_last_check_time() {
        let running = SemVer::parse("0.2.0").unwrap();
        let state = State::default();
        let mut updater = UpdaterState::new(Some("2026-12-17T00:00:00Z".into()));
        let mut transport = Scripted::default();
        assert_eq!(
            run_check(
                &lock(),
                &mut updater,
                &mut transport,
                &RELEASES,
                inputs(&running, &state, &[KEY]),
                || NOW.into(),
            )
            .unwrap_err(),
            UpdateError::NetworkError
        );
        assert_eq!(updater.phase(), Phase::Error);
        assert_eq!(updater.last_checked_at_utc(), Some("2026-12-17T00:00:00Z"));
    }

    #[test]
    fn a_failed_check_while_staged_changes_nothing() {
        let lock = lock();
        let running = SemVer::parse("0.2.0").unwrap();
        let state = State::default();
        let mut updater = UpdaterState::new(Some("2026-12-17T00:00:00Z".into()));
        let mut transport = serve(Channel::Stable, STABLE, STABLE_SIG);
        let offer = run_check(
            &lock,
            &mut updater,
            &mut transport,
            &RELEASES,
            inputs(&running, &state, &[KEY]),
            || NOW.into(),
        )
        .unwrap()
        .unwrap();
        updater
            .begin_download(offer.manifest.archive.size_bytes)
            .unwrap();
        updater
            .record_progress(offer.manifest.archive.size_bytes)
            .unwrap();
        updater.finish_download().unwrap();
        updater.finish_verification().unwrap();
        let staged_target = updater.target().unwrap().clone();

        let mut offline = Scripted::default();
        assert_eq!(
            run_check(
                &lock,
                &mut updater,
                &mut offline,
                &RELEASES,
                inputs(&running, &state, &[KEY]),
                || "2026-12-19T00:00:00Z".into(),
            )
            .unwrap_err(),
            UpdateError::NetworkError
        );
        assert_eq!(updater.phase(), Phase::Staged);
        assert_eq!(updater.target(), Some(&staged_target));
        assert_eq!(updater.last_checked_at_utc(), Some(NOW));
    }

    #[test]
    fn run_check_is_refused_while_a_check_runs() {
        let running = SemVer::parse("0.2.0").unwrap();
        let state = State::default();
        let mut updater = UpdaterState::new(None);
        updater.begin_check().unwrap();
        let mut transport = Scripted::default();
        assert_eq!(
            run_check(
                &lock(),
                &mut updater,
                &mut transport,
                &RELEASES,
                inputs(&running, &state, &[KEY]),
                || NOW.into(),
            )
            .unwrap_err(),
            UpdateError::InProgress
        );
        assert!(transport.requested.is_empty());
        assert_eq!(updater.phase(), Phase::Checking);
    }
}
