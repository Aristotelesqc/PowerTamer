//! Signed update manifest verification and update decisions (ADR 0009 §3).
//!
//! `manifest`, `semver` and `machine` are pure: they perform no network, file or registry
//! access. `store` reads and writes `updates\state.json`, and `lock` takes `updates\update.lock`.
//! The service that fetches manifests, stages archives and swaps binaries calls them and acts
//! only on `Ok` results.

pub(crate) mod lock;
pub(crate) mod machine;
pub(crate) mod manifest;
pub(crate) mod semver;
pub(crate) mod store;
