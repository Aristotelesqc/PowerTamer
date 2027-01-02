//! Signed update manifest verification and update decisions (ADR 0009 §3).
//!
//! `manifest`, `semver`, `machine` and `net` are pure: they perform no network, file or registry
//! access. `store` reads and writes `updates\state.json`, and `lock` takes `updates\update.lock`.
//! `check` fetches and verifies a channel's manifest through a `net::Transport`, which `winhttp`
//! implements on Windows. `stage` downloads, verifies and extracts the archive into
//! `updates\staged\`, hashing with `sha256` (BCrypt on Windows).
//! The service that fetches manifests, stages archives and swaps binaries calls them and acts
//! only on `Ok` results.

pub(crate) mod check;
#[cfg(windows)]
pub(crate) mod detached_source;
#[cfg(windows)]
pub(crate) mod handoff;
pub(crate) mod install;
pub(crate) mod install_env;
pub(crate) mod lock;
pub(crate) mod machine;
pub(crate) mod manifest;
pub(crate) mod net;
#[cfg(windows)]
pub(crate) mod readiness;
pub(crate) mod schemas;
pub(crate) mod semver;
#[cfg(windows)]
pub(crate) mod service;
pub(crate) mod sha256;
pub(crate) mod source_package;
pub(crate) mod stage;
#[cfg(windows)]
pub(crate) mod startup;
pub(crate) mod store;
pub(crate) mod tx;
pub(crate) mod virtualization;
#[cfg(windows)]
pub(crate) mod winhttp;
