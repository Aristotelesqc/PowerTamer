//! The program as a caller sees it: exit codes, and nothing on standard output but a result.

use std::process::{Command, Output};

fn pt_build(args: &[&str]) -> Output {
    // A folder of its own, so a real cache is never touched.
    let data = std::env::temp_dir().join(format!("pt-build-cli-{}", std::process::id()));
    let output = Command::new(env!("CARGO_BIN_EXE_pt-build"))
        .args(args)
        .env("LOCALAPPDATA", &data)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(data);
    output
}

#[test]
fn a_wrong_call_and_a_refusal_have_their_own_exit_codes() {
    let usage = pt_build(&["prepare", "--commit", "dev"]);
    assert_eq!(usage.status.code(), Some(2));
    assert!(usage.stdout.is_empty());

    // Goes through the job object first, whose closing must not change the exit code. Then nothing is
    // prepared or, with local edits, the tool refuses itself.
    let (commit, digest) = ("0".repeat(40), "0".repeat(64));
    let refused = pt_build(&[
        "compile",
        "--commit",
        &commit,
        "--source-digest",
        &digest,
        "--recipe-digest",
        &digest,
    ]);
    let reason = String::from_utf8(refused.stderr).unwrap();
    assert_eq!(refused.status.code(), Some(1), "{reason}");
    assert!(refused.stdout.is_empty());
    assert!(
        reason.contains("Run prepare first") || reason.contains("clean checkout"),
        "{reason}"
    );
}
