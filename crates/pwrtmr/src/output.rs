use crate::args::Command;
use serde_json::{Value, json};

#[derive(Debug)]
pub struct Output(pub u8, pub Value);

pub fn failure(reason: &str, details: &Value) -> Output {
    let reason = if reason == "action_unavailable" {
        details["unavailable_reason"].as_str().unwrap_or(reason)
    } else {
        reason
    };
    let (exit, status) = match reason {
        "missing_arg" | "invalid_arg" | "unknown_arg" | "conflicting_args" => (2, "error"),
        "internal_error" | "invalid_frame" | "invalid_utf8" | "invalid_json"
        | "handshake_required" | "slow_client" | "os_error" => (1, "error"),
        "version_mismatch"
        | "protocol_mismatch"
        | "peer_check_failed"
        | "unknown_method"
        | "module_unimplemented" => (13, "unsupported"),
        "not_running" | "core_not_answering" | "requires_core" => (10, "refused"),
        "unknown_action"
        | "invalid_params"
        | "out_of_bounds"
        | "invariant_violation"
        | "unknown_section" => (11, "rejected"),
        "timeout" | "cancelled" => (12, "timeout"),
        // The write went wrong: before it, after it, or nobody knows (ADR 0035 §8).
        "degraded" => match details["write_outcome"].as_str() {
            Some("not_persisted") => (1, "error"),
            Some("persisted_apply_failed") => (4, "degraded"),
            _ => (3, "degraded"),
        },
        _ => (5, "refused"),
    };
    let mut response = json!({"status":status,"reason":reason});
    if !details.is_null() {
        response["details"] = details.clone();
    }
    Output(exit, response)
}

pub fn error(error: &Value) -> Output {
    failure(
        error["error_code"].as_str().unwrap_or("invalid_frame"),
        &error["details"],
    )
}

pub fn response(frame: Value, command: &Command) -> Output {
    let invalid = || failure("invalid_frame", &Value::Null);
    if frame["ok"] == false {
        return error(&frame["error"]);
    }
    if frame["ok"] != true || !frame["result"].is_object() {
        return invalid();
    }
    answer(frame["result"].clone(), command)
}

/// The output of a command that the core, or `powertamer.exe` without one, accepted.
pub fn answer(mut result: Value, command: &Command) -> Output {
    let invalid = || failure("invalid_frame", &Value::Null);
    match command {
        Command::Quit => {}
        Command::Get(words) => {
            if result["section"] != words[0] {
                return invalid();
            }
            let Some(values) = result["desired_settings"]["values"].as_object_mut() else {
                return invalid();
            };
            let fields = &words[1..];
            if let Some(unknown) = fields.iter().find(|field| !values.contains_key(*field)) {
                return failure("invalid_params", &json!({"field":unknown}));
            }
            values.retain(|field, _| fields.is_empty() || fields.contains(field));
            return Output(0, json!({"status":"ok","result":result}));
        }
        Command::Action(_) => return Output(0, json!({"status":"ok","result":result})),
        _ => {
            if result["section"] != "status" {
                return invalid();
            }
            result["running"] = json!(true);
            return Output(0, json!({"status":"ok","result":result}));
        }
    }
    let (Some(restoration), Some(unresolved), Some(workers), Some(ui)) = (
        result["restoration"].as_str(),
        result["unresolved_records"].as_u64(),
        result["workers_in_flight"].as_u64(),
        result["ui_exited"].as_bool(),
    ) else {
        return invalid();
    };
    let exit = match restoration {
        "incomplete" => 4,
        "complete" | "none_owned" | "restored_unverified" | "unavailable" if workers > 0 || !ui => {
            4
        }
        "restored_unverified" | "unavailable" => 3,
        "complete" | "none_owned" if unresolved == 0 => 0,
        "complete" | "none_owned" => 4,
        _ => return invalid(),
    };
    Output(exit, json!({"status":"stopped","result":result}))
}

fn kv(value: &Value) -> String {
    if let Some(s) = value.as_str()
        && !s.contains(|c: char| {
            c.is_whitespace() || c.is_control() || matches!(c, '=' | '"' | '\\')
        })
    {
        s.to_owned()
    } else {
        value.to_string()
    }
}

impl Output {
    /// `settings` adds a line for each setting of the section.
    pub fn render(&self, json: bool, settings: bool) -> String {
        let Self(code, data) = self;
        if json {
            return data.to_string();
        }
        if let Some(text) = data["result"]["text"].as_str() {
            return text.to_owned();
        }
        let mut line = format!("status={}", kv(&data["status"]));
        let (result, details) = (&data["result"], &data["details"]);
        // `status` also gets a section, which its line has never named.
        let section = if result["running"].is_null() {
            result
        } else {
            &Value::Null
        };
        for (key, value) in [
            ("reason", &data["reason"]),
            ("stage", &details["stage"]),
            ("field", &details["field"]),
            ("write_outcome", &details["write_outcome"]),
            ("core_version", &result["core_version"]),
            ("section", &section["section"]),
            ("revision", &section["revision"]),
            ("running", &result["running"]),
            ("source", &result["source"]),
            ("restoration", &result["restoration"]),
            ("restoration", &details["restoration"]),
            ("commit", &result["commit"]),
        ] {
            if !value.is_null() {
                line.push_str(&format!(" {key}={}", kv(value)))
            }
        }
        if *code == 4 && !result["restoration"].is_null() {
            line.push_str(&format!(
                " unresolved={} workers_in_flight={} ui_exited={}",
                result["unresolved_records"], result["workers_in_flight"], result["ui_exited"]
            ));
        }
        if settings && let Some(values) = result["desired_settings"]["values"].as_object() {
            for (field, setting) in values {
                line.push_str(&format!("\nfield={field} value={}", kv(&setting["value"])));
            }
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quit_outcomes() {
        for (name, code) in [
            ("complete", 0),
            ("none_owned", 0),
            ("restored_unverified", 3),
            ("unavailable", 3),
            ("incomplete", 4),
            ("unexpected", 1),
        ] {
            let mut frame = json!({"ok":true,"result":{"restoration":name,"unresolved_records":0,"workers_in_flight":0,"ui_exited":true}});
            assert_eq!(response(frame.clone(), &Command::Quit).0, code);
            frame["result"]["workers_in_flight"] = json!(1);
            if code != 1 {
                assert_eq!(response(frame, &Command::Quit).0, 4);
            }
        }
        assert_eq!(
            response(
                json!({"ok":true,"result":{"restoration":"complete"}}),
                &Command::Quit
            )
            .0,
            1
        );
    }
    #[test]
    fn keeps_refusal_details_and_quotes_machine_values() {
        let details = json!({"unavailable_reason":"restoration_not_clean","restoration":"incomplete","unresolved_records":3});
        let out = response(
            json!({"ok":false,"error":{"error_code":"action_unavailable","details":details}}),
            &Command::Quit,
        );
        assert_eq!(out.0, 5);
        assert_eq!(
            out.render(false, false),
            "status=refused reason=restoration_not_clean restoration=incomplete"
        );
        assert_eq!(out.1["details"], details);
        assert_eq!(
            failure("x y=z", &Value::Null).render(false, false),
            r#"status=refused reason="x y=z""#
        );
    }
    #[test]
    fn maps_all_usage_codes_and_renders_source_when_present() {
        for reason in [
            "missing_arg",
            "invalid_arg",
            "unknown_arg",
            "conflicting_args",
        ] {
            let out = failure(reason, &Value::Null);
            assert_eq!(out.0, 2, "{reason}");
            assert_eq!(
                out.render(false, false),
                format!("status=error reason={reason}")
            );
        }
        let saved = Output(
            0,
            json!({"status":"ok","result":{"running":true,"source":"saved"}}),
        );
        assert_eq!(
            saved.render(false, false),
            "status=ok running=true source=saved"
        );
        let live = Output(0, json!({"status":"ok","result":{"running":true}}));
        assert_eq!(live.render(false, false), "status=ok running=true");
    }

    fn general() -> Value {
        json!({"ok":true,"result":{
            "section":"general",
            "revision":3,
            "source":"saved",
            "desired_settings":{"values":{
                "locale":{"value":"fr-CA"},
                "theme":{"value":null}
            }}
        }})
    }
    fn get(words: &[&str]) -> Output {
        let words = words.iter().map(|word| (*word).to_owned()).collect();
        response(general(), &Command::Get(words))
    }
    #[test]
    fn get_lists_the_settings_it_was_asked_for() {
        assert_eq!(
            get(&["general"]).render(false, true),
            "status=ok section=general revision=3 source=saved\nfield=locale value=fr-CA\nfield=theme value=null"
        );
        let one = get(&["general", "locale"]);
        assert_eq!(
            one.render(false, true),
            "status=ok section=general revision=3 source=saved\nfield=locale value=fr-CA"
        );
        assert_eq!(
            one.1["result"]["desired_settings"]["values"],
            json!({"locale":{"value":"fr-CA"}})
        );
        let unknown = get(&["general", "nothing"]);
        assert_eq!(unknown.0, 11);
        assert_eq!(
            unknown.render(false, true),
            "status=rejected reason=invalid_params field=nothing"
        );
        assert_eq!(get(&["tiers"]).0, 1);
    }
    #[test]
    fn an_action_says_what_became_of_its_write() {
        let action = Command::Action(vec!["general.set_theme".to_owned()]);
        assert_eq!(
            response(general(), &action).render(false, false),
            "status=ok section=general revision=3 source=saved"
        );
        for (outcome, code, line) in [
            ("not_persisted", 1, "status=error"),
            ("persisted_apply_failed", 4, "status=degraded"),
            ("uncertain", 3, "status=degraded"),
        ] {
            let frame = json!({"ok":false,"error":{"error_code":"degraded","details":{"write_outcome":outcome}}});
            let out = response(frame, &action);
            assert_eq!(out.0, code);
            assert_eq!(
                out.render(false, false),
                format!("{line} reason=degraded write_outcome={outcome}")
            );
        }
    }
}
