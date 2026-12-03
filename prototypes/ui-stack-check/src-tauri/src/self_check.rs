use crate::accent::AccentRamp;
use crate::i18n::CatalogChecks;
use crate::webview_check::WebViewStatus;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, WebviewWindow};

const DEADLINE: Duration = Duration::from_secs(20);
const MIN_SAMPLES: u32 = 3;

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Status {
    Pass,
    Fail,
    NeedsHuman,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Check {
    point: u8,
    id: &'static str,
    status: Status,
    evidence: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    manual_check: Option<&'static str>,
}

impl Check {
    fn measured(
        point: u8,
        id: &'static str,
        passed: bool,
        evidence: Value,
        manual_check: Option<&'static str>,
    ) -> Self {
        let status = match (passed, manual_check) {
            (false, _) => Status::Fail,
            (true, None) => Status::Pass,
            (true, Some(_)) => Status::NeedsHuman,
        };
        Self {
            point,
            id,
            status,
            evidence,
            manual_check,
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    schema_version: u8,
    issue: u8,
    outcome: &'static str,
    detail: Option<String>,
    elapsed_ms: u128,
    deadline_ms: u128,
    checks: Vec<Check>,
}

impl Report {
    fn exit_code(&self) -> i32 {
        i32::from(
            self.outcome != "completed" || self.checks.iter().any(|c| c.status == Status::Fail),
        )
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Violation {
    directive: String,
    blocked_uri: String,
    sample: String,
    disposition: String,
}

impl Violation {
    fn expected_probe(&self) -> bool {
        self.disposition == "enforce"
            && match (self.directive.as_str(), self.blocked_uri.as_str()) {
                ("require-trusted-types-for", "trusted-types-sink") => {
                    self.sample == "Element innerHTML|pt-self-check-sink"
                }
                ("trusted-types", "trusted-types-policy") => self.sample == "proto-probe",
                // Chromium can report a cross-origin URL as just its origin.
                (
                    "script-src-elem",
                    "https://pt-self-check-script.invalid"
                    | "https://pt-self-check-script.invalid/",
                )
                | (
                    "connect-src",
                    "https://pt-self-check-connect.invalid"
                    | "https://pt-self-check-connect.invalid/",
                ) => self.sample.is_empty(),
                _ => false,
            }
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    observer_installed: bool,
    forbidden_sink_threw: bool,
    policy_creation_blocked: bool,
    global_tauri_hidden: bool,
    prototype_frozen: bool,
    text_scale_meta: Option<String>,
    root_font_size: String,
    forced_colors: bool,
    fluent: CatalogChecks,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Mount {
    found_nodes: Vec<String>,
    missing_nodes: Vec<String>,
    computed_accent: String,
    applied_accent: String,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Telemetry {
    samples_received: u32,
    canvas_width: u32,
    canvas_height: u32,
    observation_ms: u32,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Window {
    pub initially_visible: Option<bool>,
    pub native_title_bar: Option<bool>,
    pub mica_applied: Option<bool>,
    pub mica_error: Option<String>,
    #[serde(skip)]
    created_at: Option<Instant>,
    pub creation_ms: Option<u128>,
    mount_confirmed_before_show: Option<bool>,
    creation_to_show_ms: Option<u128>,
    visible_after_show: Option<bool>,
    show_error: Option<String>,
}

#[derive(Default)]
pub struct Measurements {
    page: Option<Page>,
    mount: Option<Mount>,
    telemetry: Option<Telemetry>,
    violations: Vec<Violation>,
    pub accent: Option<Result<AccentRamp, String>>,
    pub accent_watcher_registered: Option<bool>,
    pub window: Window,
    pub fluent: CatalogChecks,
    pub webview: Option<WebViewStatus>,
}

impl Measurements {
    fn report(&self, outcome: &'static str, detail: Option<String>, elapsed: Duration) -> Report {
        let page = self.page.as_ref();
        let mount = self.mount.as_ref();
        let trace = self.telemetry.as_ref();
        let window = &self.window;
        let webview = self.webview.as_ref();
        let invoke_returned = mount.is_some();
        let channel_arrived = trace.is_some_and(|t| t.samples_received > 0);
        let unexpected_violations = self
            .violations
            .iter()
            .filter(|v| !v.expected_probe())
            .count();
        let observed_probe = |directive| {
            self.violations
                .iter()
                .any(|v| v.directive == directive && v.expected_probe())
        };
        let script_probe_blocked = observed_probe("script-src-elem");
        let connect_probe_blocked = observed_probe("connect-src");
        let accent = self.accent.as_ref().and_then(|result| result.as_ref().ok());
        let accent_error = self
            .accent
            .as_ref()
            .and_then(|result| result.as_ref().err());
        let accent_matches = accent
            .zip(mount)
            .is_some_and(|(ramp, m)| ramp.accent.eq_ignore_ascii_case(&m.computed_accent));
        // Only applyAccentRamp writes the inline property. The computed value
        // alone can match UISettings through the stylesheet default.
        let accent_applied = accent
            .zip(mount)
            .is_some_and(|(ramp, m)| ramp.accent.eq_ignore_ascii_case(&m.applied_accent));
        let catalogs_match = page.is_some_and(|p| {
            self.fluent == p.fluent
                && self.fluent.len() == 2
                && self
                    .fluent
                    .values()
                    .all(|c| c.errors.is_empty() && !c.resolved.is_empty())
        });

        let checks = vec![
            Check::measured(
                1,
                "csp_trusted_types",
                page.is_some_and(|p| {
                    p.observer_installed
                        && p.forbidden_sink_threw
                        && p.policy_creation_blocked
                        && p.global_tauri_hidden
                        && p.prototype_frozen
                }) && invoke_returned
                    && channel_arrived
                    && observed_probe("require-trusted-types-for")
                    && observed_probe("trusted-types")
                    && script_probe_blocked
                    && connect_probe_blocked
                    && unexpected_violations == 0,
                json!({
                    "observerInstalled": page.map(|p| p.observer_installed),
                    "forbiddenSinkThrew": page.map(|p| p.forbidden_sink_threw),
                    "policyCreationBlocked": page.map(|p| p.policy_creation_blocked),
                    "scriptProbeBlocked": script_probe_blocked,
                    "connectProbeBlocked": connect_probe_blocked,
                    "globalTauriHidden": page.map(|p| p.global_tauri_hidden),
                    "prototypeFrozen": page.map(|p| p.prototype_frozen),
                    "bootstrapInvokeReturned": invoke_returned,
                    "channelMessageArrived": channel_arrived,
                    "unexpectedViolations": unexpected_violations,
                    "violations": self.violations.iter().map(|violation| json!({
                        "directive": violation.directive,
                        "blockedUri": violation.blocked_uri,
                        "sample": violation.sample,
                        "disposition": violation.disposition,
                        "expectedProbe": violation.expected_probe(),
                    })).collect::<Vec<_>>(),
                }),
                None,
            ),
            Check::measured(
                2,
                "svelte_tree",
                mount.is_some_and(|m| m.missing_nodes.is_empty() && !m.found_nodes.is_empty()),
                json!({ "mounted": invoke_returned,
                    "foundNodes": mount.map(|m| &m.found_nodes),
                    "missingNodes": mount.map(|m| &m.missing_nodes) }),
                None,
            ),
            Check::measured(
                3,
                "windows_accent",
                accent_matches && accent_applied && self.accent_watcher_registered == Some(true),
                json!({ "uiSettings": accent, "uiSettingsError": accent_error,
                    "appliedWinAccent": mount.map(|m| &m.applied_accent),
                    "watcherRegistered": self.accent_watcher_registered,
                    "computedWinAccent": mount.map(|m| &m.computed_accent), "matches": accent_matches }),
                Some("live_accent_change"),
            ),
            Check::measured(
                4,
                "uplot_channel",
                trace.is_some_and(|t| {
                    t.samples_received >= MIN_SAMPLES && t.canvas_width > 0 && t.canvas_height > 0
                }),
                json!({ "minimumSamples": MIN_SAMPLES, "observed": trace }),
                None,
            ),
            Check::measured(
                5,
                "mica_window",
                window.mica_applied == Some(true)
                    && window.native_title_bar == Some(true)
                    && window.initially_visible == Some(false)
                    && window.mount_confirmed_before_show == Some(true)
                    && window.visible_after_show == Some(true)
                    && window.creation_to_show_ms.is_some(),
                json!(window),
                Some("mica_and_white_flash"),
            ),
            Check::measured(
                6,
                "text_scale",
                page.is_some_and(|p| {
                    p.text_scale_meta.as_deref() == Some("scale")
                        && p.root_font_size
                            .strip_suffix("px")
                            .and_then(|size| size.parse::<f64>().ok())
                            .is_some_and(|size| size.is_finite() && size > 0.0)
                }),
                json!({ "metaContent": page.and_then(|p| p.text_scale_meta.as_deref()),
                    "rootFontSize": page.map(|p| &p.root_font_size) }),
                Some("windows_text_size_150"),
            ),
            Check::measured(
                6,
                "forced_colors",
                page.is_some(),
                json!({ "active": page.map(|p| p.forced_colors) }),
                Some("contrast_theme"),
            ),
            Check::measured(
                10,
                "fluent",
                catalogs_match,
                json!({ "rust": self.fluent, "typescript": page.map(|p| &p.fluent) }),
                None,
            ),
            Check::measured(
                11,
                "webview2",
                webview.is_some_and(|w| w.supported),
                json!({ "current": webview.map(|w| &w.current),
                    "minimum": crate::webview_check::MIN_WEBVIEW2_VERSION,
                    "supported": webview.map(|w| w.supported) }),
                None,
            ),
        ];
        Report {
            schema_version: 1,
            issue: 29,
            outcome,
            detail,
            elapsed_ms: elapsed.as_millis(),
            deadline_ms: DEADLINE.as_millis(),
            checks,
        }
    }
}

#[derive(Clone)]
pub struct SelfCheck {
    path: PathBuf,
    started_at: Instant,
    state: Arc<Mutex<(Measurements, Option<i32>)>>,
}

impl SelfCheck {
    pub fn new(path: PathBuf) -> Self {
        let check = Self {
            path,
            started_at: Instant::now(),
            state: Arc::default(),
        };
        let watchdog = check.clone();
        std::thread::spawn(move || {
            std::thread::sleep(DEADLINE.saturating_sub(watchdog.started_at.elapsed()));
            std::process::exit(watchdog.finish("timed_out", None));
        });
        check
    }

    pub fn update<R>(&self, update: impl FnOnce(&mut Measurements) -> R) -> R {
        update(&mut self.state.lock().unwrap_or_else(PoisonError::into_inner).0)
    }

    pub fn window_created(&self, window: &WebviewWindow, started: Instant, created: Instant) {
        let initially_visible = window.is_visible().ok();
        let native_title_bar = window.is_decorated().ok();
        self.update(|m| {
            m.window.created_at = Some(created);
            m.window.creation_ms = Some(created.duration_since(started).as_millis());
            m.window.initially_visible = initially_visible;
            m.window.native_title_bar = native_title_bar;
        });
    }

    pub fn finish(&self, outcome: &'static str, detail: Option<String>) -> i32 {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(code) = state.1 {
            return code;
        }
        let report = state.0.report(outcome, detail, self.started_at.elapsed());
        let code = match serde_json::to_vec_pretty(&report)
            .map_err(std::io::Error::other)
            .and_then(|bytes| std::fs::write(&self.path, bytes))
        {
            Ok(()) => report.exit_code(),
            Err(error) => {
                eprintln!("Could not write self-check report: {error}");
                1
            }
        };
        state.1 = Some(code);
        code
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "snake_case")]
pub enum Observation {
    Page(Page),
    Mount(Mount),
    Telemetry(Telemetry),
    Violation(Violation),
    Complete,
}

#[tauri::command]
pub fn record_self_check(app: AppHandle, observation: Observation) -> Result<(), &'static str> {
    let check = app.try_state::<SelfCheck>().ok_or("self-check inactive")?;
    match observation {
        Observation::Page(page) => check.update(|m| m.page = Some(page)),
        Observation::Mount(mount) => check.update(|m| m.mount = Some(mount)),
        Observation::Telemetry(telemetry) => check.update(|m| {
            if m.telemetry
                .as_ref()
                .is_none_or(|previous| telemetry.observation_ms >= previous.observation_ms)
            {
                m.telemetry = Some(telemetry);
            }
        }),
        Observation::Violation(violation) => check.update(|m| m.violations.push(violation)),
        Observation::Complete => app.exit(check.finish("completed", None)),
    }
    Ok(())
}

#[tauri::command]
pub fn show_self_check_window(app: AppHandle, window: WebviewWindow) -> Result<(), String> {
    let check = app.try_state::<SelfCheck>().ok_or("self-check inactive")?;
    check.update(|m| {
        m.window.mount_confirmed_before_show = Some(
            m.mount
                .as_ref()
                .is_some_and(|mount| mount.missing_nodes.is_empty()),
        );
        m.window.creation_to_show_ms = m.window.created_at.map(|t| t.elapsed().as_millis());
    });
    let result = window.show().and_then(|()| window.is_visible());
    check.update(|m| match result {
        Ok(visible) => m.window.visible_after_show = Some(visible),
        Err(ref error) => m.window.show_error = Some(error.to_string()),
    });
    result.map(|_| ()).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_report_has_stable_keys_and_unobserved_evidence() {
        let report = Measurements::default().report("timed_out", None, DEADLINE);
        let json = serde_json::to_value(report).unwrap();
        assert_eq!(json["schemaVersion"], 1);
        assert_eq!(json["issue"], 29);
        assert_eq!(json["deadlineMs"], 20_000);
        assert_eq!(json["outcome"], "timed_out");
        let checks = json["checks"].as_array().unwrap();
        assert_eq!(
            checks
                .iter()
                .map(|c| c["id"].as_str().unwrap())
                .collect::<Vec<_>>(),
            [
                "csp_trusted_types",
                "svelte_tree",
                "windows_accent",
                "uplot_channel",
                "mica_window",
                "text_scale",
                "forced_colors",
                "fluent",
                "webview2",
            ]
        );
        assert!(checks.iter().all(|c| c["status"] == "fail"));
        assert_eq!(checks[0]["evidence"]["violations"], json!([]));
        assert!(checks[5]["evidence"]["rootFontSize"].is_null());
    }

    #[test]
    fn only_completed_reports_with_all_automated_checks_passing_exit_zero() {
        let mut report = Measurements::default().report("completed", None, Duration::ZERO);
        assert_eq!(report.exit_code(), 1);
        for check in &mut report.checks {
            check.status = if check.manual_check.is_some() {
                Status::NeedsHuman
            } else {
                Status::Pass
            };
        }
        assert_eq!(report.exit_code(), 0);
        assert!(
            serde_json::to_string(&report)
                .unwrap()
                .contains("\"needs_human\"")
        );
        for outcome in ["timed_out", "startup_error", "window_closed"] {
            report.outcome = outcome;
            assert_eq!(report.exit_code(), 1);
        }
    }

    fn evaluated_check(measurements: &Measurements, id: &str) -> Check {
        measurements
            .report("completed", None, Duration::ZERO)
            .checks
            .into_iter()
            .find(|check| check.id == id)
            .unwrap()
    }

    #[test]
    fn stylesheet_default_cannot_pass_without_the_applied_accent() {
        let ramp = AccentRamp::default();
        let mut measurements = Measurements {
            mount: Some(Mount {
                computed_accent: ramp.accent.clone(),
                ..Mount::default()
            }),
            accent: Some(Ok(ramp.clone())),
            accent_watcher_registered: Some(true),
            ..Measurements::default()
        };

        let check = evaluated_check(&measurements, "windows_accent");
        assert_eq!(check.evidence["matches"], true);
        assert_eq!(check.evidence["appliedWinAccent"], "");
        assert_eq!(check.status, Status::Fail);

        measurements.mount.as_mut().unwrap().applied_accent = ramp.accent;
        let check = evaluated_check(&measurements, "windows_accent");
        assert_eq!(check.status, Status::NeedsHuman);
    }

    #[test]
    fn matching_applied_accent_requires_successful_watcher_registration() {
        let ramp = AccentRamp::default();
        let mut measurements = Measurements {
            mount: Some(Mount {
                computed_accent: ramp.accent.clone(),
                applied_accent: ramp.accent.clone(),
                ..Mount::default()
            }),
            accent: Some(Ok(ramp)),
            ..Measurements::default()
        };

        for registered in [None, Some(false), Some(true)] {
            measurements.accent_watcher_registered = registered;
            let check = evaluated_check(&measurements, "windows_accent");
            assert_eq!(check.evidence["watcherRegistered"], json!(registered));
            assert_eq!(
                check.status,
                if registered == Some(true) {
                    Status::NeedsHuman
                } else {
                    Status::Fail
                }
            );
        }
    }

    fn violation(directive: &str, blocked_uri: &str, sample: &str, disposition: &str) -> Violation {
        Violation {
            directive: directive.into(),
            blocked_uri: blocked_uri.into(),
            sample: sample.into(),
            disposition: disposition.into(),
        }
    }

    #[test]
    fn csp_check_requires_both_enforced_source_probes() {
        let mut measurements = Measurements {
            page: Some(Page {
                observer_installed: true,
                forbidden_sink_threw: true,
                policy_creation_blocked: true,
                global_tauri_hidden: true,
                prototype_frozen: true,
                ..Page::default()
            }),
            mount: Some(Mount::default()),
            telemetry: Some(Telemetry {
                samples_received: 1,
                ..Telemetry::default()
            }),
            violations: vec![
                violation(
                    "require-trusted-types-for",
                    "trusted-types-sink",
                    "Element innerHTML|pt-self-check-sink",
                    "enforce",
                ),
                violation(
                    "trusted-types",
                    "trusted-types-policy",
                    "proto-probe",
                    "enforce",
                ),
                violation(
                    "script-src-elem",
                    "https://pt-self-check-script.invalid",
                    "",
                    "enforce",
                ),
                violation(
                    "connect-src",
                    "https://pt-self-check-connect.invalid/",
                    "",
                    "enforce",
                ),
            ],
            ..Measurements::default()
        };

        let check = evaluated_check(&measurements, "csp_trusted_types");
        assert_eq!(check.status, Status::Pass);
        assert_eq!(check.evidence["scriptProbeBlocked"], true);
        assert_eq!(check.evidence["connectProbeBlocked"], true);

        for (index, evidence) in [(2, "scriptProbeBlocked"), (3, "connectProbeBlocked")] {
            let removed = measurements.violations.remove(index);
            let check = evaluated_check(&measurements, "csp_trusted_types");
            assert_eq!(check.status, Status::Fail);
            assert_eq!(check.evidence[evidence], false);
            measurements.violations.insert(index, removed);
        }
    }

    #[test]
    fn unrelated_and_report_only_source_violations_are_unexpected() {
        for violation in [
            violation(
                "script-src-elem",
                "https://pt-self-check-script.invalid/other",
                "",
                "enforce",
            ),
            violation(
                "connect-src",
                "https://pt-self-check-script.invalid/",
                "",
                "enforce",
            ),
            violation(
                "connect-src",
                "https://pt-self-check-connect.invalid",
                "",
                "report",
            ),
        ] {
            assert!(!violation.expected_probe(), "{violation:?}");
        }
    }

    #[test]
    fn watchdog_can_finish_after_an_update_panics() {
        let path = std::env::temp_dir().join(format!(
            "powertamer-self-check-poison-{}.json",
            std::process::id()
        ));
        let check = SelfCheck {
            path,
            started_at: Instant::now(),
            state: Arc::default(),
        };

        let result = std::panic::catch_unwind(|| check.update(|_| panic!("poison the lock")));
        assert!(result.is_err());
        assert!(check.state.is_poisoned());
        check.update(|m| m.accent_watcher_registered = Some(false));
        assert_eq!(check.finish("timed_out", None), 1);

        let bytes = std::fs::read(&check.path).unwrap();
        std::fs::remove_file(&check.path).unwrap();
        let report: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(report["outcome"], "timed_out");
        assert_eq!(report["checks"][2]["evidence"]["watcherRegistered"], false);
    }
}
