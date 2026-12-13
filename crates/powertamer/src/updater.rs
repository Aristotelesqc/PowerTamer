//! Signed update manifest verification and update decisions (ADR 0009 §3).
//!
//! This module is pure: it performs no network, file or registry access. The service that
//! fetches manifests, stages archives and swaps binaries calls it and acts only on `Ok` results.

pub(crate) mod manifest;
pub(crate) mod semver;
