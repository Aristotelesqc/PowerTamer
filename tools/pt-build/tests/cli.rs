//! The program as a caller sees it: exit codes, and nothing on standard output but a result.

use std::process::{Command, Output};

fn pt_build_with_env(args: &[&str], env_name: &str, name: &str) -> Output {
    // A folder of its own, so a real cache is never touched.
    let data = std::env::temp_dir().join(format!("pt-build-cli-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    let output = Command::new(env!("CARGO_BIN_EXE_pt-build"))
        .args(args)
        .env(env_name, &data)
        .output()
        .unwrap();
    assert!(!data.exists(), "{} must not be created", data.display());
    output
}

#[test]
fn a_wrong_call_and_a_refusal_have_their_own_exit_codes() {
    let usage = pt_build_with_env(&["prepare", "--commit", "dev"], "LOCALAPPDATA", "usage");
    assert_eq!(usage.status.code(), Some(2));
    assert!(usage.stdout.is_empty());

    // Both commands must reject unrelated LOCALAPPDATA or APPDATA roots without opening a cache
    // or writing a probe there.
    let (commit, digest) = ("0".repeat(40), "0".repeat(64));
    let prepare_newest = ["prepare", "--newest", "dev"];
    let prepare_checkout = ["prepare", "--commit", "checkout"];
    let compile_args = [
        "compile",
        "--commit",
        &commit,
        "--source-digest",
        &digest,
        "--recipe-digest",
        &digest,
    ];
    for (env_name, label, args) in [
        ("LOCALAPPDATA", "local-newest", &prepare_newest[..]),
        ("LOCALAPPDATA", "local-checkout", &prepare_checkout[..]),
        ("LOCALAPPDATA", "local-compile", &compile_args[..]),
        ("APPDATA", "roaming-newest", &prepare_newest[..]),
        ("APPDATA", "roaming-compile", &compile_args[..]),
    ] {
        let refused = pt_build_with_env(args, env_name, label);
        let reason = String::from_utf8(refused.stderr).unwrap();
        assert_eq!(refused.status.code(), Some(4), "{label}: {reason}");
        assert!(reason.contains("AppData"), "{label}: {reason}");
        assert!(reason.contains("root_mismatch"), "{label}: {reason}");
        assert!(refused.stdout.is_empty(), "{label}");
    }
}
