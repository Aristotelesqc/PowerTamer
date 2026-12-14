//! Data model for the v0.1 per-session mutation journal (ADR 0005, schema version 1).

/// Current journal JSON schema version.
pub const JOURNAL_SCHEMA_VERSION: u64 = 1;

/// Persistent resource kind recorded in the journal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MutationKind {
    MonitorDdcPower,
}

impl MutationKind {
    /// Returns the canonical wire string.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MonitorDdcPower => "monitor_ddc_power",
        }
    }

    /// Parses a wire string.
    pub fn from_wire(s: &str) -> Option<Self> {
        match s {
            "monitor_ddc_power" => Some(Self::MonitorDdcPower),
            _ => None,
        }
    }
}

/// Policy layer tag (ADR 0004 section 8 / ADR 0005).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyLayer {
    TierPolicy,
}

impl PolicyLayer {
    /// Returns the canonical wire string.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TierPolicy => "tier_policy",
        }
    }

    /// Parses a wire string.
    pub fn from_wire(s: &str) -> Option<Self> {
        match s {
            "tier_policy" => Some(Self::TierPolicy),
            _ => None,
        }
    }
}

/// Intended mutation operation for a journal record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Off,
    Restore,
}

impl Operation {
    /// Returns the canonical wire string.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Restore => "restore",
        }
    }

    /// Parses a wire string.
    pub fn from_wire(s: &str) -> Option<Self> {
        match s {
            "off" => Some(Self::Off),
            "restore" => Some(Self::Restore),
            _ => None,
        }
    }
}

/// Lifecycle phase of a durable journal record (ADR 0005 section 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryPhase {
    Intent,
    Applied,
    Verified,
    Failed,
    RecoveryOnly,
    RestoreUnverified,
    Relinquished,
}

impl EntryPhase {
    /// Returns the canonical wire string.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Intent => "intent",
            Self::Applied => "applied",
            Self::Verified => "verified",
            Self::Failed => "failed",
            Self::RecoveryOnly => "recovery_only",
            Self::RestoreUnverified => "restore_unverified",
            Self::Relinquished => "relinquished",
        }
    }

    /// Parses a wire string.
    pub fn from_wire(s: &str) -> Option<Self> {
        match s {
            "intent" => Some(Self::Intent),
            "applied" => Some(Self::Applied),
            "verified" => Some(Self::Verified),
            "failed" => Some(Self::Failed),
            "recovery_only" => Some(Self::RecoveryOnly),
            "restore_unverified" => Some(Self::RestoreUnverified),
            "relinquished" => Some(Self::Relinquished),
            _ => None,
        }
    }

    /// Whether automatic runtime/startup recovery is permitted to write `0xD6 = 1` for this record.
    ///
    /// `relinquished` and `restore_unverified` never authorize automatic writes.
    pub const fn authorizes_automatic_restore(self) -> bool {
        matches!(
            self,
            Self::Intent | Self::Applied | Self::Verified | Self::Failed | Self::RecoveryOnly
        )
    }

    /// Whether this lineage still needs resolution and blocks a new Off.
    pub const fn has_unresolved_restore(self) -> bool {
        !matches!(self, Self::Relinquished)
    }

    /// Whether this record represents an active automatic owned-off obligation
    /// (excluding `recovery_only`, `restore_unverified`, and `relinquished`).
    pub const fn is_active_owned(self) -> bool {
        matches!(
            self,
            Self::Intent | Self::Applied | Self::Verified | Self::Failed
        )
    }
}

/// Causation confidence of a journal record (ADR 0005 section 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confidence {
    Confirmed,
    Presumed,
    Uncertain,
}

impl Confidence {
    /// Returns the canonical wire string.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Confirmed => "confirmed",
            Self::Presumed => "presumed",
            Self::Uncertain => "uncertain",
        }
    }

    /// Parses a wire string.
    pub fn from_wire(s: &str) -> Option<Self> {
        match s {
            "confirmed" => Some(Self::Confirmed),
            "presumed" => Some(Self::Presumed),
            "uncertain" => Some(Self::Uncertain),
            _ => None,
        }
    }
}

/// Single durable mutation entry in `session-<id>.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalEntry {
    pub record_id: String,
    pub resource_id: String,
    pub kind: MutationKind,
    pub policy_layer: PolicyLayer,
    pub operation: Operation,
    pub command_sent: u32,
    pub value_before: Option<u32>,
    pub observed_state: Option<u32>,
    pub phase: EntryPhase,
    pub confidence: Confidence,
    pub generation: u64,
    pub updated_at_utc: String,
    pub missing_since_utc: Option<String>,
    pub unseen_startups: u32,
    pub connection: Option<crate::monitors::connection::ConnectionEvidence>,
}

/// Root document of a per-session journal file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalFile {
    pub schema_version: u64,
    pub entries: Vec<JournalEntry>,
}

impl JournalFile {
    /// Creates an empty v1 journal document.
    #[cfg(test)]
    pub fn empty() -> Self {
        Self {
            schema_version: JOURNAL_SCHEMA_VERSION,
            entries: Vec::new(),
        }
    }
}

/// Computes a redacted 16-hex-character FNV-1a hash of `resource_id` for diagnostic logs.
///
/// Case-folds ASCII letters so equivalent Windows device paths hash identically without
/// emitting raw machine/instance strings into `core.log`.
pub fn resource_hash(resource_id: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in resource_id.bytes() {
        hash ^= u64::from(byte.to_ascii_uppercase());
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}
