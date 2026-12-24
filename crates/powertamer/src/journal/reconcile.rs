//! Dead-session lineage migration and ADR 0005 startup/resume reconciliation planner.

use crate::events::DisplayState;
use crate::journal::codec::parse_journal;
use crate::journal::model::{Confidence, EntryPhase, JournalEntry, resource_hash};
use crate::journal::store::{
    JournalWriter, SessionFileEntry, quarantine_path_for, read_journal, temp_path_for,
};
use crate::log::{FieldValue, Logger};
use crate::monitors::VCP_POWER_ON;
use crate::monitors::identity::MonitorPresence;
use crate::monitors::policy::{ControlMode, SessionAuth, YieldCause};
use std::collections::{HashMap, HashSet};

/// Context for evaluating ADR 0005 Section 3's exhaustive startup/resume matrix for one entry.
#[derive(Debug, Clone)]
pub struct ReconcileContext<'a> {
    pub auth: &'a SessionAuth,
    pub locked: Option<bool>,
    pub display_state: Option<DisplayState>,
    pub control_mode: ControlMode,
    pub display_yielded: bool,
    pub monitor_presence: &'a MonitorPresence,
    pub is_opted_in: bool,
    pub readback_0xd6: Option<u32>,
    pub is_startup: bool,
}

/// Planned reconciliation action for one persisted [`JournalEntry`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReconcileAction {
    HoldYielded,
    Relinquish { cause: YieldCause },
    NoOp,
    KeepAmbiguous,
    MarkMissing { increment_unseen_startups: bool },
    DropConfirmedOn,
    ReAdopt { observed_state: Option<u32> },
    RetainRecoveryOnly { observed_state: Option<u32> },
    Restore { best_effort_usability: bool },
}

/// Evaluates ADR 0005 Section 3's exhaustive matrix top-to-bottom for a single entry.
pub fn plan_reconciliation_action(
    entry: &JournalEntry,
    ctx: &ReconcileContext<'_>,
) -> ReconcileAction {
    if ctx.display_yielded {
        return ReconcileAction::HoldYielded;
    }

    if !ctx.auth.holds_physical_console() {
        if entry.phase.authorizes_automatic_restore() {
            return ReconcileAction::Relinquish {
                cause: YieldCause::OtherSessionActive,
            };
        }
        return ReconcileAction::NoOp;
    }

    if entry.phase == EntryPhase::Relinquished {
        return ReconcileAction::NoOp;
    }

    if entry.phase == EntryPhase::RestoreUnverified {
        return match ctx.monitor_presence {
            MonitorPresence::Present(_) if ctx.readback_0xd6 == Some(VCP_POWER_ON) => {
                ReconcileAction::DropConfirmedOn
            }
            MonitorPresence::Present(_) => ReconcileAction::NoOp,
            MonitorPresence::Missing => ReconcileAction::MarkMissing {
                increment_unseen_startups: ctx.is_startup,
            },
            MonitorPresence::Ambiguous => ReconcileAction::KeepAmbiguous,
        };
    }

    match ctx.monitor_presence {
        MonitorPresence::Ambiguous => return ReconcileAction::KeepAmbiguous,
        MonitorPresence::Missing => {
            return ReconcileAction::MarkMissing {
                increment_unseen_startups: ctx.is_startup,
            };
        }
        MonitorPresence::Present(_) => {}
    }

    let unsuitable_for_wake = ctx.locked == Some(true)
        || ctx.auth.remote_or_disconnected
        || !matches!(
            ctx.display_state,
            Some(DisplayState::On | DisplayState::Dimmed)
        );

    if unsuitable_for_wake {
        if ctx.readback_0xd6 == Some(VCP_POWER_ON) {
            return ReconcileAction::DropConfirmedOn;
        }
        if ctx.is_opted_in && ctx.control_mode == ControlMode::Active {
            return ReconcileAction::ReAdopt {
                observed_state: ctx.readback_0xd6,
            };
        }
        return ReconcileAction::RetainRecoveryOnly {
            observed_state: ctx.readback_0xd6,
        };
    }

    // Unlocked or Unknown lock on authorized local console with GUID_CONSOLE_DISPLAY_STATE != Off.
    if ctx.readback_0xd6 == Some(VCP_POWER_ON) {
        return ReconcileAction::DropConfirmedOn;
    }

    let best_effort_usability = entry.confidence != Confidence::Confirmed;
    ReconcileAction::Restore {
        best_effort_usability,
    }
}

/// Merges `incoming` entries into `target` using ADR 0005 lineage-based deduplication:
///
/// - Same `record_id`: keep the higher `generation` (tie-breaking on `updated_at_utc`).
/// - Distinct `record_id` (even for the same `resource_id`): NEVER discard either entry.
pub fn merge_entries_by_lineage(
    target: &mut Vec<JournalEntry>,
    incoming: Vec<JournalEntry>,
) -> bool {
    let mut changed = false;
    let mut by_record: HashMap<String, usize> = target
        .iter()
        .enumerate()
        .map(|(i, e)| (e.record_id.clone(), i))
        .collect();

    for cand in incoming {
        if let Some(&idx) = by_record.get(&cand.record_id) {
            let cur = &target[idx];
            let newer = cand.generation > cur.generation
                || (cand.generation == cur.generation && cand.updated_at_utc > cur.updated_at_utc);
            if newer {
                target[idx] = cand;
                changed = true;
            }
        } else {
            let idx = target.len();
            by_record.insert(cand.record_id.clone(), idx);
            target.push(cand);
            changed = true;
        }
    }
    changed
}

/// Migrates confirmed-inactive foreign `session-*.json` journals into `writer` under the held gate.
///
/// Always flushes `writer`'s own session file **first** before deleting any migrated source file.
pub fn migrate_inactive_sessions(
    writer: &JournalWriter,
    own_session_id: Option<u32>,
    live_sessions: Option<&HashSet<u32>>,
    include_unknown_even_if_own_known: bool,
    logger: &Logger,
) -> usize {
    if !writer.holds_gate() || writer.is_degraded() {
        return 0;
    }

    let files = match writer.fs().list_session_files(writer.journal_dir()) {
        Ok(list) => list,
        Err(err) => {
            logger.error(
                "dead_session_list_failed",
                &[(
                    "os_error",
                    FieldValue::I64(i64::from(err.raw_os_error().unwrap_or(-1))),
                )],
            );
            writer.mark_degraded();
            return 0;
        }
    };

    if live_sessions.is_none() {
        logger.warn("dead_session_migration_skipped_wts_unavailable", &[]);
    }

    // Track orphan .tmp files belonging to inactive sessions for cleanup after main migration.
    let mut inactive_temps: Vec<SessionFileEntry> = Vec::new();
    let mut main_files: Vec<SessionFileEntry> = Vec::new();

    for file in files {
        if is_own_session_file(&file, own_session_id) {
            continue;
        }

        let eligible = if file.is_unknown_session {
            own_session_id.is_none() || include_unknown_even_if_own_known
        } else if let (Some(sid), Some(live)) = (file.session_id, live_sessions) {
            !live.contains(&sid)
        } else {
            false
        };

        if !eligible {
            continue;
        }

        if file.is_temp {
            inactive_temps.push(file);
        } else {
            main_files.push(file);
        }
    }

    let mut migrated_files = 0usize;
    for src in main_files {
        let parsed = match read_journal(&**writer.fs(), &src.path) {
            Ok(Some(parsed)) => parsed,
            Ok(None) => continue,
            Err(err) => {
                logger.error(
                    "dead_session_read_failed",
                    &[(
                        "os_error",
                        FieldValue::I64(i64::from(err.raw_os_error().unwrap_or(-1))),
                    )],
                );
                writer.mark_degraded();
                return migrated_files;
            }
        };

        let parsed = match parsed {
            Ok(doc) => doc,
            Err(codec_err) => {
                let ts = writer.clock().now_utc_compact();
                let qpath = quarantine_path_for(&src.path, &codec_err, &ts);
                if let Err(qerr) = writer.fs().quarantine_file(&src.path, &qpath) {
                    logger.error(
                        "dead_session_quarantine_failed",
                        &[
                            ("reason", FieldValue::Str(codec_err.as_str())),
                            (
                                "os_error",
                                FieldValue::I64(i64::from(qerr.raw_os_error().unwrap_or(-1))),
                            ),
                        ],
                    );
                    writer.mark_degraded();
                    return migrated_files;
                }
                logger.error(
                    "journal_quarantined",
                    &[
                        ("reason", FieldValue::Str(codec_err.as_str())),
                        ("foreign_session", FieldValue::Bool(true)),
                    ],
                );
                continue;
            }
        };

        let incoming_count = parsed.entries.len();
        let incoming = parsed.entries;
        if let Err(_err) = writer.mutate_batch(
            |entries| merge_entries_by_lineage(entries, incoming),
            logger,
        ) {
            // Destination flush failed: do NOT delete the source file!
            return migrated_files;
        }

        // Flush of destination succeeded (or no entries needed merging); now delete source.
        if let Err(err) = writer.fs().remove_file_if_exists(&src.path) {
            logger.warn(
                "dead_session_remove_failed",
                &[(
                    "os_error",
                    FieldValue::I64(i64::from(err.raw_os_error().unwrap_or(-1))),
                )],
            );
        } else {
            let src_tmp = temp_path_for(&src.path);
            let _ = writer.fs().remove_file_if_exists(&src_tmp);
            migrated_files += 1;
            logger.info(
                "dead_session_migrated",
                &[
                    ("entries", FieldValue::U64(incoming_count as u64)),
                    ("from_unknown", FieldValue::Bool(src.is_unknown_session)),
                ],
            );
        }
    }

    for tmp in inactive_temps {
        if writer.fs().remove_file_if_exists(&tmp.path).is_ok() {
            logger.warn("orphan_temp_removed", &[]);
        }
    }

    migrated_files
}

fn is_own_session_file(file: &SessionFileEntry, own_session_id: Option<u32>) -> bool {
    match (own_session_id, file.session_id, file.is_unknown_session) {
        (Some(own), Some(sid), false) => own == sid,
        (None, None, true) => true,
        _ => false,
    }
}

/// Logs a missing recovery device with its redacted `resource_hash` and `unseen_startups`.
pub fn log_recovery_device_missing(logger: &Logger, entry: &JournalEntry) {
    let rhash = resource_hash(&entry.resource_id);
    logger.warn(
        "recovery_device_missing",
        &[
            ("record_id", FieldValue::Str(&entry.record_id)),
            ("resource_hash", FieldValue::Str(&rhash)),
            (
                "unseen_startups",
                FieldValue::U64(u64::from(entry.unseen_startups)),
            ),
        ],
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::test_support::FakeClock;
    use crate::gate::MutationGate;
    use crate::gate::test_support::FakeGate;
    use crate::journal::codec::serialize_journal;
    use crate::journal::model::{JournalFile, MutationKind, Operation, PolicyLayer};
    use crate::journal::store::test_support::FakeJournalFs;
    use crate::monitors::discovery::test_support::FakeDiscovery;
    use std::path::PathBuf;
    use std::sync::Arc;

    fn sample_entry(record_id: &str, resource_id: &str, generation: u64) -> JournalEntry {
        JournalEntry {
            record_id: record_id.to_string(),
            resource_id: resource_id.to_string(),
            kind: MutationKind::MonitorDdcPower,
            policy_layer: PolicyLayer::TierPolicy,
            operation: Operation::Off,
            command_sent: 5,
            value_before: Some(1),
            observed_state: Some(4),
            phase: EntryPhase::Applied,
            confidence: Confidence::Presumed,
            generation,
            updated_at_utc: "2024-02-29T12:00:00.000Z".to_string(),
            missing_since_utc: None,
            unseen_startups: 0,
            connection: None,
        }
    }

    #[test]
    fn interrupted_same_lineage_migration_flushes_dest_before_deleting_source() {
        let log_dir = std::env::temp_dir().join(format!(
            "powertamer-reconcile-test-mig-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&log_dir);
        let logger = Logger::open(&log_dir).expect("logger");
        let fs = Arc::new(FakeJournalFs::new());
        let clock = Arc::new(FakeClock::new(1_709_210_096_789));
        let jdir = PathBuf::from("journal");

        let mon =
            r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0001#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
        let mut old_entry = sample_entry("rec-shared", mon, 5);
        old_entry.phase = EntryPhase::Verified;
        old_entry.confidence = Confidence::Confirmed;

        // Destination already had an older generation of the SAME record_id (interrupted migration).
        let dest_entry = sample_entry("rec-shared", mon, 2);
        fs.seed_file(
            &jdir.join("session-10.json"),
            &serialize_journal(&JournalFile {
                schema_version: 1,
                entries: vec![dest_entry],
            }),
        );
        fs.seed_file(
            &jdir.join("session-5.json"),
            &serialize_journal(&JournalFile {
                schema_version: 1,
                entries: vec![old_entry],
            }),
        );
        // Live session 7 must NEVER be touched!
        fs.seed_file(
            &jdir.join("session-7.json"),
            &serialize_journal(&JournalFile {
                schema_version: 1,
                entries: vec![sample_entry("rec-live", mon, 1)],
            }),
        );

        let gate = FakeGate::new();
        let lease = gate.try_acquire().expect("acquire fake gate");
        let writer = JournalWriter::open(lease, jdir.clone(), Some(10), fs.clone(), clock, &logger);
        let live: HashSet<u32> = [7, 10].into_iter().collect();
        let migrated = migrate_inactive_sessions(&writer, Some(10), Some(&live), false, &logger);

        assert_eq!(migrated, 1);
        let entries = writer.entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].record_id, "rec-shared");
        assert_eq!(entries[0].generation, 5);
        assert_eq!(entries[0].phase, EntryPhase::Verified);
        assert!(!fs.all_paths().contains(&jdir.join("session-5.json")));
        assert!(fs.all_paths().contains(&jdir.join("session-7.json")));

        // Verify flush of destination occurred BEFORE removal of source.
        let ops = fs.ops();
        let write_idx = ops
            .iter()
            .position(|op| op.contains("write_ok") && op.contains("session-10.json"))
            .expect("dest write");
        let rm_idx = ops
            .iter()
            .position(|op| op.contains("remove") && op.contains("session-5.json"))
            .expect("source remove");
        assert!(write_idx < rm_idx);

        drop(logger);
        let _ = std::fs::remove_dir_all(&log_dir);
    }

    #[test]
    fn distinct_record_ids_for_same_monitor_with_inverted_generations_are_both_retained() {
        let mon =
            r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0001#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
        let mut target = vec![sample_entry("rec-a", mon, 10)];
        let incoming = vec![sample_entry("rec-b", mon, 2)];

        assert!(merge_entries_by_lineage(&mut target, incoming));
        assert_eq!(target.len(), 2);
        assert!(
            target
                .iter()
                .any(|e| e.record_id == "rec-a" && e.generation == 10)
        );
        assert!(
            target
                .iter()
                .any(|e| e.record_id == "rec-b" && e.generation == 2)
        );
    }

    #[test]
    fn reconciliation_matrix_handles_recovery_only_and_restore_unverified() {
        let mon_id =
            r"\\?\DISPLAY#AUS2700#5&00000001&0&UID0001#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
        let present =
            MonitorPresence::Present(FakeDiscovery::make_monitor(r"\\.\DISPLAY1", mon_id));
        let auth_ok = SessionAuth {
            own_session_id: Some(1),
            active_console_session_id: Some(1),
            remote_or_disconnected: false,
            foreign_console_unreadable: false,
        };

        // Disabled while stopped -> locked startup retains recovery_only -> unlocked startup restores.
        let entry = sample_entry("rec-1", mon_id, 1);
        let locked_disabled = ReconcileContext {
            auth: &auth_ok,
            locked: Some(true),
            display_state: Some(DisplayState::On),
            control_mode: ControlMode::Disabled,
            display_yielded: false,
            monitor_presence: &present,
            is_opted_in: false,
            readback_0xd6: None,
            is_startup: true,
        };
        assert_eq!(
            plan_reconciliation_action(&entry, &locked_disabled),
            ReconcileAction::RetainRecoveryOnly {
                observed_state: None
            }
        );

        // Unknown display_state (None) while unlocked must not wake physical monitors.
        let unknown_display = ReconcileContext {
            locked: Some(false),
            display_state: None,
            control_mode: ControlMode::Active,
            is_opted_in: true,
            is_startup: false,
            ..locked_disabled
        };
        assert_eq!(
            plan_reconciliation_action(&entry, &unknown_display),
            ReconcileAction::ReAdopt {
                observed_state: None
            }
        );

        let mut rec_only = entry.clone();
        rec_only.phase = EntryPhase::RecoveryOnly;
        let unlocked_disabled = ReconcileContext {
            auth: &auth_ok,
            locked: Some(false),
            display_state: Some(DisplayState::On),
            control_mode: ControlMode::Disabled,
            display_yielded: false,
            monitor_presence: &present,
            is_opted_in: false,
            readback_0xd6: None,
            is_startup: true,
        };
        assert_eq!(
            plan_reconciliation_action(&rec_only, &unlocked_disabled),
            ReconcileAction::Restore {
                best_effort_usability: true
            }
        );

        // restore_unverified never retries when readback unavailable, but drops on reliable On.
        let mut unverified = entry;
        unverified.phase = EntryPhase::RestoreUnverified;
        assert_eq!(
            plan_reconciliation_action(&unverified, &unlocked_disabled),
            ReconcileAction::NoOp
        );
        let with_on = ReconcileContext {
            readback_0xd6: Some(1),
            ..unlocked_disabled
        };
        assert_eq!(
            plan_reconciliation_action(&unverified, &with_on),
            ReconcileAction::DropConfirmedOn
        );
    }
}
