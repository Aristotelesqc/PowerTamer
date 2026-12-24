//! Monitor discovery, identity, quirks data, DDC/CI transport, and policy rules.

pub mod config;
pub mod connection;
pub mod ddc;
pub mod discovery;
pub mod edid;
pub mod facts;
pub mod identity;
#[allow(dead_code, reason = "Consumed by the learned evidence store (#463)")]
pub mod instance;
pub mod policy;
pub mod quirks;
#[allow(dead_code, reason = "Consumed by the learned evidence store (#463)")]
pub mod salt;

/// MCCS VCP code for display power mode.
pub const VCP_POWER_MODE: u8 = 0xD6;

/// MCCS VCP `0xD6` value: On.
pub const VCP_POWER_ON: u32 = 1;
/// MCCS VCP `0xD6` value: Standby.
#[allow(dead_code)]
pub const VCP_POWER_STANDBY: u32 = 2;
/// MCCS VCP `0xD6` value: Suspend.
#[allow(dead_code)]
pub const VCP_POWER_SUSPEND: u32 = 3;
/// MCCS VCP `0xD6` value: Off (DPMS).
#[allow(dead_code)]
pub const VCP_POWER_OFF: u32 = 4;
/// MCCS VCP `0xD6` value: Hard off (power off).
pub const VCP_POWER_HARD_OFF: u32 = 5;
