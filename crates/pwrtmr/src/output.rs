use serde_json::{Value, json};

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
        _ => (5, "refused"),
    };
    let mut response = json!({"status":status,"reason":reason});
    if !details.is_null() {
        response["details"] = details.clone();
    }
    Output(exit, response)
}

pub fn response(frame: Value, quit: bool) -> Output {
    let invalid = || failure("invalid_frame", &Value::Null);
    if frame["ok"] == false {
        let err = &frame["error"];
        return err["error_code"]
            .as_str()
            .map_or_else(invalid, |code| failure(code, &err["details"]));
    }
    let mut result = frame["result"].clone();
    if frame["ok"] != true || !result.is_object() {
        return invalid();
    }
    if !quit {
        if result["section"] != "status" {
            return invalid();
        }
        result["running"] = json!(true);
        return Output(0, json!({"status":"ok","result":result}));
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
    pub fn render(&self, json: bool) -> String {
        let Self(code, data) = self;
        if json {
            return data.to_string();
        }
        if let Some(text) = data["result"]["text"].as_str() {
            return text.to_owned();
        }
        let mut line = format!("status={}", kv(&data["status"]));
        let result = &data["result"];
        for (key, value) in [
            ("reason", &data["reason"]),
            ("stage", &data["details"]["stage"]),
            ("running", &result["running"]),
            ("source", &result["source"]),
            ("restoration", &result["restoration"]),
            ("restoration", &data["details"]["restoration"]),
        ] {
            if !value.is_null() {
                line.push_str(&format!(" {key}={}", kv(value)))
            }
        }
        if *code == 4 {
            line.push_str(&format!(
                " unresolved={} workers_in_flight={} ui_exited={}",
                result["unresolved_records"], result["workers_in_flight"], result["ui_exited"]
            ));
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
            assert_eq!(response(frame.clone(), true).0, code);
            frame["result"]["workers_in_flight"] = json!(1);
            if code != 1 {
                assert_eq!(response(frame, true).0, 4);
            }
        }
        assert_eq!(
            response(json!({"ok":true,"result":{"restoration":"complete"}}), true).0,
            1
        );
    }
    #[test]
    fn keeps_refusal_details_and_quotes_machine_values() {
        let details = json!({"unavailable_reason":"restoration_not_clean","restoration":"incomplete","unresolved_records":3});
        let out = response(
            json!({"ok":false,"error":{"error_code":"action_unavailable","details":details}}),
            true,
        );
        assert_eq!(out.0, 5);
        assert_eq!(
            out.render(false),
            "status=refused reason=restoration_not_clean restoration=incomplete"
        );
        assert_eq!(out.1["details"], details);
        assert_eq!(
            failure("x y=z", &Value::Null).render(false),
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
            assert_eq!(out.render(false), format!("status=error reason={reason}"));
        }
        let saved = Output(
            0,
            json!({"status":"ok","result":{"running":true,"source":"saved"}}),
        );
        assert_eq!(saved.render(false), "status=ok running=true source=saved");
        let live = Output(0, json!({"status":"ok","result":{"running":true}}));
        assert_eq!(live.render(false), "status=ok running=true");
    }
}
