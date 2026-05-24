use std::fs;

use assert_cmd::Command;
use predicates::prelude::*;

#[test]
fn standalone_requires_subcommand() {
    let mut cmd = Command::cargo_bin("flambe").expect("binary exists");
    cmd.assert()
        .failure()
        .stderr(predicate::str::contains("Usage:"));
}

#[test]
fn capture_requires_workload() {
    let mut cmd = Command::cargo_bin("flambe").expect("binary exists");
    cmd.arg("capture")
        .assert()
        .failure()
        .stderr(predicate::str::contains("no workload given to capture"));
}

#[test]
fn help_mentions_split_commands() {
    let mut cmd = Command::cargo_bin("flambe").expect("binary exists");
    cmd.arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("capture"))
        .stdout(predicate::str::contains("render"))
        .stdout(predicate::str::contains("summary"))
        .stdout(predicate::str::contains("query"));
}

#[test]
fn render_summary_and_query_use_folded_input() {
    let dir = tempfile::tempdir().expect("tempdir");
    let folded = dir.path().join("flambe.folded");
    let rendered = dir.path().join("flambe.txt");
    fs::write(
        &folded,
        "main;parse;hash 30\nmain;parse;alloc 10\nmain;write 10\n",
    )
    .expect("folded");

    Command::cargo_bin("flambe")
        .expect("binary exists")
        .arg("render")
        .arg("-i")
        .arg(&folded)
        .arg("-o")
        .arg(&rendered)
        .assert()
        .success()
        .stdout(predicate::str::contains("writing text flamegraph"));
    let rendered_text = fs::read_to_string(&rendered).expect("rendered");
    assert!(rendered_text.contains("# flambe text flamegraph"));
    assert!(rendered_text.contains("50  100.00%  0  0.00%  main"));

    Command::cargo_bin("flambe")
        .expect("binary exists")
        .arg("summary")
        .arg("-i")
        .arg(&folded)
        .assert()
        .success()
        .stdout(predicate::str::contains("## Top symbols"));

    Command::cargo_bin("flambe")
        .expect("binary exists")
        .arg("query")
        .arg("-i")
        .arg(&folded)
        .arg("functions")
        .assert()
        .success()
        .stdout(predicate::str::contains("parse"));
}
