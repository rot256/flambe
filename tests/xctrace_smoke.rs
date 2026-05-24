use std::{fs, process::Command};

use assert_cmd::Command as AssertCommand;
use predicates::prelude::*;

#[test]
fn xctrace_smoke_report_contains_agent_sections() {
    if std::env::var("FLAMBE_RUN_XCTRACE_SMOKE").as_deref() != Ok("1") {
        eprintln!("skipping xctrace smoke test; FLAMBE_RUN_XCTRACE_SMOKE is not set");
        return;
    }

    if !cfg!(target_os = "macos") {
        eprintln!("skipping xctrace smoke test; xctrace is only supported on macOS");
        return;
    }

    let xctrace_available = Command::new("xcrun")
        .args(["xctrace", "list", "templates"])
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false);
    if !xctrace_available {
        eprintln!("skipping xctrace smoke test; xctrace is unavailable");
        return;
    }

    let dir = tempfile::tempdir().expect("tempdir");
    let report = dir.path().join("flambe-smoke.txt");
    let mut cmd = AssertCommand::cargo_bin("flambe").expect("binary exists");
    cmd.arg("--time-limit")
        .arg("3s")
        .arg("-o")
        .arg(&report)
        .arg("--")
        .arg("/bin/sh")
        .arg("-c")
        .arg("i=0; while [ $i -lt 1000000 ]; do i=$((i + 1)); done");

    cmd.assert()
        .success()
        .stdout(predicate::str::contains("writing report"));

    let contents = fs::read_to_string(report).expect("report");
    assert!(contents.contains("## Sample summary"));
    assert!(contents.contains("## Top frames"));
    assert!(contents.contains("## Raw folded stacks"));
}
