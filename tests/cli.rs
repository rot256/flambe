use assert_cmd::Command;
use predicates::prelude::*;

#[test]
fn standalone_requires_workload() {
    let mut cmd = Command::cargo_bin("flambe").expect("binary exists");
    cmd.assert()
        .failure()
        .stderr(predicate::str::contains("no workload given to profile"));
}

#[test]
fn standalone_help_mentions_report_options() {
    let mut cmd = Command::cargo_bin("flambe").expect("binary exists");
    cmd.arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("--max-stacks"))
        .stdout(predicate::str::contains("--time-limit"));
}
