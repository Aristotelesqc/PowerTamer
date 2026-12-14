use super::*;
use crate::monitors::connection::evidence_for_instance;

fn assert_fallback_rejected(h: &Harness, reason: &str) {
    assert_eq!(h.ddc.write_count(), 1);
    let entries = h.journal.entries();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].operation, Operation::Off);
    let log = restore_log(h);
    assert!(log.lines().any(|line| {
        line.contains(r#""event":"ddc_restore_fallback_rejected""#)
            && line.contains(&format!(r#""reason":"{reason}""#))
    }));
    assert!(log.contains(r#""reason":"missing_after_retries""#));
}

#[test]
fn restore_prefers_exact_identity_over_connector_candidate() {
    let h = restore_fallback_harness("restore_prefers_exact");
    h.discovery.set_outputs(vec![
        raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0),
        raw_output(r"\\.\DISPLAY3", 1, MON_A, 1),
    ]);
    h.ddc.set_monitor(
        REAPPEARED,
        FakeMonitorBehavior {
            vcp_0xd6: 5,
            ..FakeMonitorBehavior::default()
        },
    );
    h.pool.request_restore_owned(false);
    h.pool.wait_idle_for_test();

    assert_eq!(h.ddc.write_count(), 2);
    assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
    assert_eq!(h.ddc.current_vcp_0xd6(REAPPEARED), Some(5));
    let log = restore_log(&h);
    assert!(log.contains(r#""restore_path":"exact""#));
    assert!(!log.contains("ddc_restore_fallback_"));
}

#[test]
fn restore_wakes_unique_connector_match_even_when_gdi_child_is_inactive() {
    let h = restore_fallback_harness("restore_inactive_fallback");
    let record_id = h.journal.entries()[0].record_id.clone();
    let candidate = r"display#aus2700#new_test_interface";
    let mut target = connector_target(r"\\.\DISPLAY2", &candidate.to_ascii_uppercase());
    target.adapter_path = TEST_ADAPTER.to_ascii_uppercase();
    h.discovery.set_connection_targets(vec![target]);
    h.discovery
        .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, candidate, 0)]);
    h.ddc.set_monitor(
        candidate,
        FakeMonitorBehavior {
            vcp_0xd6: 5,
            ..FakeMonitorBehavior::default()
        },
    );
    h.pool.request_restore_owned(true);
    h.pool.wait_idle_for_test();

    assert_eq!(h.ddc.write_count(), 2);
    assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(5));
    assert_eq!(h.ddc.current_vcp_0xd6(candidate), Some(1));
    assert!(h.journal.entries().is_empty());
    let log = restore_log(&h);
    let line = log
        .lines()
        .find(|line| line.contains(r#""event":"ddc_restore_fallback_connector_match""#))
        .expect("fallback event");
    for fields in [
        format!(r#""record_id":"{record_id}""#),
        format!(r#""resource_hash":"{}""#, resource_hash(MON_A)),
        format!(r#""device_hash":"{}""#, resource_hash(candidate)),
        r#""display_name":"\\\\.\\DISPLAY2""#.to_string(),
        r#""state_flags":0"#.to_string(),
        r#""physical_monitor_count":1"#.to_string(),
        r#""restore_path":"connector""#.to_string(),
        r#""same_physical_unit_verified":false"#.to_string(),
    ] {
        assert!(line.contains(&fields), "{line}");
    }
    assert!(!log.contains(candidate));
}

#[test]
fn restore_rejects_same_model_on_another_target_or_adapter() {
    let h = restore_fallback_harness("restore_wrong_connector");
    expose_off_candidate(&h);
    for (adapter, target_id) in [(TEST_ADAPTER, 18), (r"\\?\adapter#other-test", 17)] {
        let mut target = connector_target(r"\\.\DISPLAY2", REAPPEARED);
        target.target_id = target_id;
        target.adapter_path = adapter.to_string();
        h.discovery.set_connection_targets(vec![target]);
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();
        assert_fallback_rejected(&h, "connector_missing");
    }
}

#[test]
fn restore_rejects_different_model_or_output_technology_on_recorded_connector() {
    for (name, model, technology, reason) in [
        ("wrong_model", Some(0x1234_5679), 10, "contradictory_model"),
        (
            "wrong_technology",
            Some(TEST_MODEL),
            5,
            "contradictory_output_technology",
        ),
        ("missing_model", None, 10, "model_unavailable"),
    ] {
        let h = restore_fallback_harness(name);
        expose_off_candidate(&h);
        let mut target = connector_target(r"\\.\DISPLAY2", REAPPEARED);
        target.edid_model = model;
        target.output_technology = technology;
        h.discovery.set_connection_targets(vec![target]);
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();
        assert_fallback_rejected(&h, reason);
    }
}

#[test]
fn restore_rejects_contradictory_numeric_or_text_serial_on_recorded_connector() {
    for (name, serial) in [
        (
            "wrong_numeric_serial",
            EdidSerial {
                numeric: Some(0x1234_4322),
                text: None,
            },
        ),
        (
            "wrong_text_serial",
            EdidSerial {
                numeric: Some(0x0101_0101),
                text: Some("other-serial".to_string()),
            },
        ),
    ] {
        let h = restore_fallback_harness(name);
        expose_off_candidate(&h);
        let mut target = connector_target(r"\\.\DISPLAY2", REAPPEARED);
        target.serial = serial;
        h.discovery.set_connection_targets(vec![target]);
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();
        assert_fallback_rejected(&h, "contradictory_serial");
    }
}

#[test]
fn restore_accepts_missing_and_placeholder_serial_evidence() {
    for (name, numeric, text) in [
        ("missing_serial", None, None),
        ("zero_serial", Some(0), Some("  ")),
        ("one_serial", Some(0x0101_0101), Some("0x01010101")),
        ("repeated_serial", Some(0xabab_abab), Some("ABABABAB")),
    ] {
        let h = restore_fallback_harness(name);
        expose_off_candidate(&h);
        let mut target = connector_target(r"\\.\DISPLAY2", REAPPEARED);
        target.serial = EdidSerial {
            numeric,
            text: text.map(str::to_string),
        };
        h.discovery.set_connection_targets(vec![target]);
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();
        assert_eq!(h.ddc.current_vcp_0xd6(REAPPEARED), Some(1));
        assert!(h.journal.entries().is_empty());
    }
}

#[test]
fn old_record_without_connection_evidence_can_only_restore_exactly() {
    let h = restore_fallback_harness("restore_old_record");
    h.journal
        .mutate_batch(
            |entries| {
                entries[0].connection = None;
                true
            },
            &h.logger,
        )
        .unwrap();
    expose_off_candidate(&h);
    h.pool.request_restore_with_followups(false);
    h.pool.wait_idle_for_test();
    assert_fallback_rejected(&h, "missing_connection_evidence");
    assert!(h.journal.entries()[0].connection.is_none());
    assert_eq!(h.pool.next_restore_followup_delay(), Some(2_000));

    h.discovery
        .set_outputs(vec![raw_output(r"\\.\DISPLAY1", 1, MON_A, 1)]);
    h.pool.shared.clock.sleep_ms(2_000);
    h.pool.run_due_restore_followups();
    h.pool.wait_idle_for_test();
    assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
    assert_eq!(h.ddc.current_vcp_0xd6(REAPPEARED), Some(5));
    assert!(h.journal.entries().is_empty());
}

#[test]
fn restore_rejects_connector_without_hmonitor() {
    let h = restore_fallback_harness("restore_no_hmonitor");
    expose_off_candidate(&h);
    h.discovery.set_outputs(Vec::new());
    h.pool.request_restore_owned(false);
    h.pool.wait_idle_for_test();
    assert_fallback_rejected(&h, "no_hmonitor");
    assert!(
        h.ddc
            .calls()
            .iter()
            .all(|call| call.resource_id != REAPPEARED)
    );
}

#[test]
fn topology_change_between_connector_selection_and_native_open_prevents_write_ahead_intent() {
    let h = restore_fallback_harness("restore_topology_changed_at_open");
    expose_off_candidate(&h);
    let discovery = h.discovery.clone();
    h.ddc.set_before_connector_open(Arc::new(move || {
        let mut target = connector_target(r"\\.\DISPLAY2", REAPPEARED);
        target.target_id += 1;
        discovery.set_connection_targets(vec![target]);
    }));
    let ops_before = h.fs.ops().len();
    h.pool.request_restore_owned(false);
    h.pool.wait_idle_for_test();
    assert_fallback_rejected(&h, "connector_missing");
    assert_eq!(h.fs.ops().len(), ops_before + 1);
    assert!(
        h.ddc
            .calls()
            .iter()
            .all(|call| call.resource_id != REAPPEARED)
    );
}

#[test]
fn writes_off_intent_with_connector_evidence_before_hpd_loss() {
    let h = make_harness(
        "off_connection_evidence",
        &[(r"\\.\DISPLAY1", MON_A)],
        QUIRKS_TABLE,
    );
    let original = connector_target(r"\\.\DISPLAY1", MON_A);
    let expected = evidence_for_instance(std::slice::from_ref(&original), MON_A).unwrap();
    h.discovery.set_connection_targets(vec![original]);
    let writer = h.journal.clone();
    let discovery = h.discovery.clone();
    h.ddc.set_on_write(Arc::new(move |id, value| {
        assert_eq!(id, MON_A);
        assert_eq!(value, 5);
        let entries = writer.entries();
        assert_eq!(entries[0].phase, EntryPhase::Intent);
        assert_eq!(entries[0].connection.as_ref(), Some(&expected));
        discovery.set_connection_targets(Vec::new());
    }));
    opt_in(&h.pool, MON_A);
    h.pool.request_off_managed(OffTrigger::LockDeadline);
    h.pool.wait_idle_for_test();
    assert_eq!(h.journal.entries()[0].phase, EntryPhase::Applied);
    assert!(h.journal.entries()[0].connection.is_some());
}

#[test]
fn already_on_unseen_twin_does_not_resolve_owned_restore() {
    let h = restore_fallback_harness("restore_already_on_twin");
    h.discovery
        .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 1)]);
    h.ddc
        .set_monitor(REAPPEARED, FakeMonitorBehavior::default());
    h.pool.request_restore_owned(false);
    h.pool.wait_idle_for_test();

    assert_fallback_rejected(&h, "fallback_ambiguous");
    assert!(restore_log(&h).contains(r#""outcome":"incomplete""#));
    assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(5));
    assert_eq!(h.ddc.current_vcp_0xd6(REAPPEARED), Some(1));
}

#[test]
fn fallback_requires_a_successful_pre_write_read() {
    let h = restore_fallback_harness("restore_unreadable_before_wake");
    h.discovery
        .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0)]);
    h.ddc.set_monitor(
        REAPPEARED,
        FakeMonitorBehavior {
            vcp_0xd6: 5,
            read_result_override: Some(Err(DdcError::ApiError {
                op: "GetVCPFeatureAndVCPFeatureReply",
                code: 31,
            })),
            ..FakeMonitorBehavior::default()
        },
    );
    h.pool.request_restore_owned(false);
    h.pool.wait_idle_for_test();

    assert_fallback_rejected(&h, "fallback_pre_read_unavailable");
    assert_eq!(h.ddc.current_vcp_0xd6(REAPPEARED), Some(5));
}

#[test]
fn fallback_off_to_on_resolves_without_exact_instance_evidence() {
    let h = restore_fallback_harness("restore_fallback_transition");
    h.discovery
        .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 1)]);
    h.ddc.set_monitor(
        REAPPEARED,
        FakeMonitorBehavior {
            vcp_0xd6: 4,
            ..FakeMonitorBehavior::default()
        },
    );
    h.pool.request_restore_owned(false);
    h.pool.wait_idle_for_test();

    let calls: Vec<_> = h
        .ddc
        .calls()
        .into_iter()
        .filter(|call| call.resource_id == REAPPEARED)
        .map(|call| call.kind)
        .collect();
    assert_eq!(calls, ["get", "set", "get"]);
    assert!(h.journal.entries().is_empty());
    assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(5));
    let log = restore_log(&h);
    assert!(log.contains(r#""outcome":"verified_fallback_transition""#));
    assert!(!log.contains(r#""outcome":"verified_on""#));
}

#[test]
fn fallback_verifies_on_the_second_post_write_read() {
    let h = restore_fallback_harness("restore_slow_fallback_transition");
    h.discovery
        .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0)]);
    h.ddc.set_monitor(
        REAPPEARED,
        FakeMonitorBehavior {
            vcp_0xd6: 5,
            scripted_reads: [Ok(5), Ok(5), Ok(1)].into(),
            ..FakeMonitorBehavior::default()
        },
    );
    let started = h.pool.shared.clock.now_monotonic_ms();
    h.pool.request_restore_owned(false);
    h.pool.wait_idle_for_test();

    let calls: Vec<_> = h
        .ddc
        .calls()
        .into_iter()
        .filter(|call| call.resource_id == REAPPEARED)
        .map(|call| call.kind)
        .collect();
    assert_eq!(calls, ["get", "set", "get", "get"]);
    assert_eq!(h.pool.shared.clock.now_monotonic_ms() - started, 1_000);
    assert!(h.journal.entries().is_empty());
    assert!(restore_log(&h).contains(r#""outcome":"verified_fallback_transition""#));
}

#[test]
fn fallback_without_post_write_proof_preserves_original_evidence() {
    for (name, readback) in [
        ("restore_fallback_still_off", Ok(4)),
        ("restore_fallback_unreadable", Err(DdcError::DeviceNotFound)),
    ] {
        let h = restore_fallback_harness(name);
        let prior = h.journal.entries();
        h.discovery
            .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0)]);
        h.ddc.set_monitor(
            REAPPEARED,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                post_write_readback_override: Some(readback),
                ..FakeMonitorBehavior::default()
            },
        );
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();

        assert_eq!(h.ddc.write_count(), 2);
        let mut prior = prior;
        prior[0].missing_since_utc = Some(prior[0].updated_at_utc.clone());
        assert_eq!(h.journal.entries(), prior);
        assert!(restore_log(&h).contains(r#""outcome":"fallback_incomplete""#));
    }
}

#[test]
fn fallback_vetoes_block_even_an_off_candidate() {
    for (name, reason, known_config) in [
        ("fallback_opted_out_twin", "known_other_instance", true),
        (
            "fallback_unknown_configuration",
            "config_unavailable",
            false,
        ),
    ] {
        let h = restore_fallback_harness(name);
        h.pool.set_fallback_config_known(known_config);
        if known_config {
            h.pool
                .set_instance_settings(REAPPEARED, MonitorInstanceSettings::default());
        }
        h.discovery
            .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0)]);
        h.ddc.set_monitor(
            REAPPEARED,
            FakeMonitorBehavior {
                vcp_0xd6: 5,
                ..FakeMonitorBehavior::default()
            },
        );
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();

        assert_fallback_rejected(&h, reason);
        assert_eq!(h.ddc.current_vcp_0xd6(REAPPEARED), Some(5));
        assert!(
            h.ddc
                .calls()
                .iter()
                .all(|call| call.resource_id != REAPPEARED)
        );
    }
}

#[test]
fn failed_restore_open_leaves_only_the_missing_metadata_update() {
    for (name, target) in [
        ("open_exact_missing", MON_A),
        ("open_fallback_missing", REAPPEARED),
    ] {
        let h = restore_fallback_harness(name);
        h.discovery
            .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, target, 0)]);
        h.ddc.set_monitor(
            target,
            FakeMonitorBehavior {
                missing: true,
                ..FakeMonitorBehavior::default()
            },
        );
        let before = h.fs.ops().len();
        h.pool.request_restore_owned(false);
        h.pool.wait_idle_for_test();

        assert_eq!(h.ddc.write_count(), 1);
        let left_device_list = target != MON_A;
        assert_eq!(h.fs.ops().len(), before + usize::from(left_device_list));
        let entries = h.journal.entries();
        assert_eq!(entries[0].operation, Operation::Off);
        assert_eq!(entries[0].missing_since_utc.is_some(), left_device_list);
        assert!(restore_log(&h).contains(r#""reason":"missing_after_retries""#));
    }
}

#[test]
fn restore_rejects_ambiguous_connector_and_non_single_physical_counts() {
    let h = restore_fallback_harness("restore_ambiguous_outputs");
    h.discovery.set_connection_targets(vec![
        connector_target(r"\\.\DISPLAY2", REAPPEARED),
        connector_target(r"\\.\DISPLAY3", OTHER_REAPPEARED),
    ]);
    h.discovery.set_outputs(vec![
        raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0),
        raw_output(r"\\.\DISPLAY3", 0, OTHER_REAPPEARED, 0),
    ]);
    h.pool.request_restore_owned(false);
    h.pool.wait_idle_for_test();
    assert_fallback_rejected(&h, "multiple_candidates");

    h.discovery
        .set_connection_targets(vec![connector_target(r"\\.\DISPLAY2", REAPPEARED)]);
    h.discovery
        .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 2, REAPPEARED, 0)]);
    h.pool.request_restore_owned(false);
    h.pool.wait_idle_for_test();
    assert_fallback_rejected(&h, "physical_count");

    let mut output = raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0);
    output
        .devices
        .push(crate::monitors::identity::RawMonitorDevice {
            device_interface_id: "DISPLAY#ABC1234#other_child".to_string(),
            state_flags: 1,
        });
    h.discovery.set_outputs(vec![output]);
    h.pool.request_restore_owned(false);
    h.pool.wait_idle_for_test();
    assert_fallback_rejected(&h, "conflicting_child");
}

#[test]
fn unavailable_config_blocks_the_fallback_and_allows_exact_restore() {
    let h = restore_fallback_harness("restore_unknown_config");
    h.pool.set_fallback_config_known(false);
    h.discovery
        .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0)]);
    h.ddc
        .set_monitor(REAPPEARED, FakeMonitorBehavior::default());
    h.pool.request_restore_owned(false);
    h.pool.wait_idle_for_test();
    assert_fallback_rejected(&h, "config_unavailable");

    h.discovery
        .set_outputs(vec![raw_output(r"\\.\DISPLAY3", 1, MON_A, 1)]);
    h.pool.request_restore_owned(false);
    h.pool.wait_idle_for_test();
    assert_eq!(h.ddc.current_vcp_0xd6(MON_A), Some(1));
    assert!(h.journal.entries().is_empty());
}

#[test]
fn restore_rejects_explicitly_opted_out_same_model_candidate() {
    let h = restore_fallback_harness("restore_opted_out_candidate");
    h.pool
        .set_instance_settings(REAPPEARED, MonitorInstanceSettings::default());
    h.discovery
        .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0)]);
    h.ddc.set_monitor(
        REAPPEARED,
        FakeMonitorBehavior {
            vcp_0xd6: 5,
            ..FakeMonitorBehavior::default()
        },
    );
    h.pool.request_restore_owned(false);
    h.pool.wait_idle_for_test();
    assert_fallback_rejected(&h, "known_other_instance");
    assert_eq!(h.ddc.current_vcp_0xd6(REAPPEARED), Some(5));
}

#[test]
fn restore_rejects_unknown_candidate_when_another_opted_in_instance_is_absent() {
    let h = restore_fallback_harness("restore_opted_in_other");
    opt_in(&h.pool, MON_B);
    h.discovery
        .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0)]);
    h.ddc
        .set_monitor(REAPPEARED, FakeMonitorBehavior::default());
    h.pool.request_restore_owned(false);
    h.pool.wait_idle_for_test();
    assert_fallback_rejected(&h, "multiple_known_instances");
}

#[test]
fn restore_rejects_unknown_candidate_when_another_instance_is_journaled() {
    let h = restore_fallback_harness("restore_journaled_other");
    let mut other = h.journal.entries()[0].clone();
    other.record_id.push_str("-other");
    other.resource_id = MON_B.to_string();
    other.phase = EntryPhase::Relinquished;
    h.journal.persist_outcomes(&[other], &h.logger).unwrap();
    h.discovery
        .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0)]);
    h.ddc
        .set_monitor(REAPPEARED, FakeMonitorBehavior::default());
    h.pool.request_restore_owned(false);
    h.pool.wait_idle_for_test();
    assert_eq!(h.ddc.write_count(), 1);
    assert_eq!(h.journal.entries().len(), 2);
    let log = restore_log(&h);
    assert!(log.contains(r#""reason":"multiple_known_instances""#));
    assert!(log.contains(r#""reason":"missing_after_retries""#));
}

#[test]
fn off_never_uses_same_model_fallback() {
    let h = make_harness("off_exact_only", &[(r"\\.\DISPLAY1", MON_A)], QUIRKS_TABLE);
    opt_in(&h.pool, MON_A);
    h.discovery
        .set_outputs(vec![raw_output(r"\\.\DISPLAY2", 1, REAPPEARED, 0)]);
    h.ddc.set_monitor(
        MON_A,
        FakeMonitorBehavior {
            missing: true,
            ..FakeMonitorBehavior::default()
        },
    );
    h.ddc
        .set_monitor(REAPPEARED, FakeMonitorBehavior::default());
    h.pool.request_off_managed(OffTrigger::DisplayOff);
    h.pool.wait_idle_for_test();
    // DDC may still try the cached exact identity when Windows changes topology.
    assert!(
        h.ddc
            .calls()
            .iter()
            .all(|call| resource_ids_equal(&call.resource_id, MON_A))
    );
    assert_eq!(h.ddc.current_vcp_0xd6(REAPPEARED), Some(1));
    assert!(!restore_log(&h).contains("ddc_restore_fallback_"));
}

#[test]
fn missing_restore_logs_every_raw_output_without_instance_paths() {
    let h = restore_fallback_harness("restore_missing_snapshot");
    let mut unavailable = raw_output(r"\\.\DISPLAY2", 0, "DISPLAY#ABC1234#volatile_id", 0);
    unavailable
        .devices
        .push(crate::monitors::identity::RawMonitorDevice {
            device_interface_id: "DISPLAY#DEF1234#another_id".to_string(),
            state_flags: 2,
        });
    let other = raw_output(r"\\.\DISPLAY3", 1, "DISPLAY#GHI5678#third_id", 1);
    h.discovery.set_outputs(vec![unavailable, other]);
    h.pool.request_restore_owned(false);
    h.pool.wait_idle_for_test();

    let log = restore_log(&h);
    let snapshots: Vec<_> = log
        .lines()
        .filter(|line| line.contains(r#""event":"ddc_restore_missing_snapshot""#))
        .collect();
    assert_eq!(snapshots.len(), 3);
    for line in snapshots {
        assert!(line.contains(
            r#""outputs":[{"display_name":"\\\\.\\DISPLAY2","physical_monitor_count":0"#
        ));
        assert!(line.contains(r#"{"display_name":"\\\\.\\DISPLAY3","physical_monitor_count":1"#));
        for (model, id, flags) in [
            ("ABC1234", "DISPLAY#ABC1234#volatile_id", 0),
            ("DEF1234", "DISPLAY#DEF1234#another_id", 2),
            ("GHI5678", "DISPLAY#GHI5678#third_id", 1),
        ] {
            assert!(line.contains(&format!(
                r#""edid_model_id":"{model}","device_hash":"{}","state_flags":{flags}"#,
                resource_hash(id),
            )));
            assert!(!line.contains(id));
        }
    }
}

#[test]
fn missing_restore_caps_the_snapshot_at_valid_json_boundaries() {
    let h = restore_fallback_harness("restore_bounded_snapshot");
    let mut output = raw_output(
        r#"\\.\DISPLAY"escaped"#,
        1,
        "DISPLAY#ABC1234#volatile_id",
        0,
    );
    output.devices = (0..64)
        .map(|index| crate::monitors::identity::RawMonitorDevice {
            device_interface_id: format!("DISPLAY#ABC1234#{index}"),
            state_flags: u32::MAX,
        })
        .collect();
    let outputs = vec![output; 10];
    let record_id = "\u{0001}".repeat(511) + "é";
    log_missing_restore_attempt(&h.logger, &record_id, &resource_hash(MON_A), 1, 3, &outputs);

    let log = restore_log(&h);
    let line = log
        .lines()
        .find(|line| line.contains(r#""event":"ddc_restore_missing_snapshot""#))
        .unwrap();
    assert!(line.len() < 8 * 1024);
    assert!(line.contains(r#""truncated":true"#));
    assert!(line.contains(r#""outputs":[{"display_name":"#));
    assert!(crate::journal::codec::parse_json_document(line).is_ok());
}
