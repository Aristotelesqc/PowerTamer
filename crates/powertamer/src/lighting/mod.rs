//! Optional OpenRGB lighting rules (ADR 0032, ADR 0033).
//!
//! A bounded client of the loopback OpenRGB SDK server loads user-chosen profiles when a rule
//! becomes active. PowerTamer never sends LED, colour or mode packets.

pub mod client;
pub mod config;
pub mod resolve;
pub mod runtime;
