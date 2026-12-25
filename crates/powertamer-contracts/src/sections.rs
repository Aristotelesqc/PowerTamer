use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Section {
    Status,
    Monitors,
    Tiers,
    KeepAwake,
    General,
    Lighting,
    Cpu,
    Gpu,
    Profiles,
}

impl Section {
    pub const ACTIVE: [Self; 6] = [
        Self::Status,
        Self::Monitors,
        Self::Tiers,
        Self::KeepAwake,
        Self::General,
        Self::Lighting,
    ];
    pub const RESERVED: [Self; 3] = [Self::Cpu, Self::Gpu, Self::Profiles];

    /// The section that takes this action. Most actions carry its name in front.
    pub fn of_action(action_id: &str) -> Option<Self> {
        match action_id.split_once('.')?.0 {
            "core" => Some(Self::Status),
            "lease" => Some(Self::Tiers),
            "updates" => Some(Self::General),
            name => serde_json::from_value(Value::String(name.into())).ok(),
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Session,
    Machine,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WriteRole {
    AuthorizedWriter,
    ReadOnlyYielding,
    Unsupported,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Capability {
    pub scope: Scope,
    pub write_role: WriteRole,
    pub unavailable_reason: Option<String>,
    pub owner_hint: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub simulated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Action {
    pub action_id: String,
    pub allowed: bool,
    pub unavailable_reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Active,
    Away,
    Drowsy,
    Unavailable,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlMode {
    Automatic,
    Disabled,
    Paused,
    ManualOverride,
    RemoteStreamLease,
    Shutdown,
    Unavailable,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TierControl {
    pub effective_tier: Tier,
    pub control_mode: ControlMode,
    pub tiers_enabled: bool,
    pub passive_yielded: bool,
    pub cause_code: String,
    pub manual_override: Option<ManualOverride>,
    pub remote_stream_leases: Vec<StreamLease>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub simulated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManualOverride {
    pub target_tier: Tier,
    pub remaining_ttl_sec: u64,
    pub throttles_live_lease: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StreamLease {
    pub lease_id: String,
    pub owner_label: String,
    pub source: String,
    pub kind: LeaseKind,
    pub age_sec: u64,
    pub remaining_ttl_sec: Option<u64>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeaseKind {
    Bound,
    Unbound,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicyLayer {
    HardwareBaseline,
    PerProcessPolicy,
    TierPolicy,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesiredSettings {
    pub profile_id: String,
    pub revision: u64,
    pub values: BTreeMap<String, ResolvedValue>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedValue {
    pub value: Value,
    pub source_profile_id: String,
    pub source_revision: u64,
    pub policy_layer: PolicyLayer,
    pub conflict_or_skip_reason: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResourceState {
    Pending,
    Applied,
    Verified,
    Failed,
    RecoveryOnly,
    RestoreUnverified,
    Relinquished,
    StreamLease,
    Degraded,
}

impl ResourceState {
    /// Expose display yield without hiding an unresolved fault or loss of ownership.
    pub fn with_stream_yield(self) -> Self {
        match self {
            Self::Failed | Self::Degraded | Self::RestoreUnverified | Self::Relinquished => self,
            _ => Self::StreamLease,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    Presumed,
    Confirmed,
    Uncertain,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppliedSetting {
    pub resource_id: String,
    pub capability: Capability,
    pub policy_layer: PolicyLayer,
    pub resource_state: ResourceState,
    pub confidence: Confidence,
    pub command_sent: Option<Value>,
    pub observed_value: Option<Value>,
    pub updated_at_utc: Option<String>,
    pub yield_cause: Option<String>,
    pub error_code: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub simulated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SectionSnapshot {
    pub section: Section,
    pub revision: u64,
    pub capability: Capability,
    pub observed_context: serde_json::Map<String, Value>,
    pub effective_tier_and_control: TierControl,
    pub desired_settings: DesiredSettings,
    pub verified_applied_settings: Vec<AppliedSetting>,
    pub actions: Vec<Action>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GetParams {
    pub section: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sections: Option<Vec<String>>,
    #[serde(default)]
    pub include_reserved: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SectionList {
    pub sections: Vec<SectionSnapshot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PatchParams {
    pub section: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_revision: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_id: Option<String>,
    pub patches: BTreeMap<String, Patch>,
}

// Unit variants reject an explicit value, including JSON null.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Patch {
    Inherit {},
    Override { value: Value },
    Release {},
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionParams {
    pub section: String,
    pub action_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_revision: Option<u64>,
    pub params: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SectionChanged {
    pub section: Section,
    pub revision: u64,
    pub snapshot: SectionSnapshot,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub coalesced: bool,
}
