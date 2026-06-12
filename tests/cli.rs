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
fn diff_compares_two_folded_captures() {
    let dir = tempfile::tempdir().expect("tempdir");
    let baseline = dir.path().join("baseline.folded");
    let current = dir.path().join("current.folded");
    fs::write(&baseline, "main;hash 30\nmain;other 20\n").expect("baseline");
    fs::write(&current, "main;hash 90\nmain;other 10\n").expect("current");

    Command::cargo_bin("flambe")
        .expect("binary exists")
        .arg("diff")
        .arg(&baseline)
        .arg(&current)
        .assert()
        .success()
        .stdout(predicate::str::contains("# flambe diff"))
        .stdout(predicate::str::contains(
            "+30.00%  +30.00%  60.00%  90.00%  60.00%  90.00%  hash",
        ));

    Command::cargo_bin("flambe")
        .expect("binary exists")
        .arg("diff")
        .arg(&baseline)
        .arg(&current)
        .arg("--min-percent")
        .arg("99")
        .assert()
        .success()
        .stdout(predicate::str::contains("none"));
}

#[test]
// Indexing into serde_json::Value is the idiomatic way to assert on JSON in
// tests; an out-of-bounds panic is a test failure.
#[allow(clippy::indexing_slicing)]
fn json_format_emits_parseable_output() {
    let dir = tempfile::tempdir().expect("tempdir");
    let folded = dir.path().join("flambe.folded");
    fs::write(&folded, "main;parse;hash 30\nmain;write 20\n").expect("folded");

    let summary = Command::cargo_bin("flambe")
        .expect("binary exists")
        .arg("summary")
        .arg("-i")
        .arg(&folded)
        .arg("--format")
        .arg("json")
        .assert()
        .success();
    let stdout = String::from_utf8(summary.get_output().stdout.clone()).expect("utf8");
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("valid JSON");
    assert_eq!(value["total_samples"], 50);
    assert_eq!(value["schema_version"], 1);

    // --format is a global flag on query: works both before and after the subcommand.
    for args in [
        ["--format", "json", "functions"],
        ["functions", "--format", "json"],
    ] {
        let query = Command::cargo_bin("flambe")
            .expect("binary exists")
            .arg("query")
            .arg("-i")
            .arg(&folded)
            .args(args)
            .assert()
            .success();
        let stdout = String::from_utf8(query.get_output().stdout.clone()).expect("utf8");
        let value: serde_json::Value = serde_json::from_str(&stdout).expect("valid JSON");
        assert!(value["functions"].as_array().expect("functions").len() >= 2);
    }

    let diff = Command::cargo_bin("flambe")
        .expect("binary exists")
        .arg("diff")
        .arg(&folded)
        .arg(&folded)
        .arg("--format")
        .arg("json")
        .assert()
        .success();
    let stdout = String::from_utf8(diff.get_output().stdout.clone()).expect("utf8");
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("valid JSON");
    assert_eq!(value["baseline"]["total_samples"], 50);
}

#[test]
fn warns_on_malformed_folded_lines() {
    let dir = tempfile::tempdir().expect("tempdir");
    let folded = dir.path().join("flambe.folded");
    fs::write(&folded, "main;hot 30\nthis line is not folded\n").expect("folded");

    Command::cargo_bin("flambe")
        .expect("binary exists")
        .arg("summary")
        .arg("-i")
        .arg(&folded)
        .assert()
        .success()
        .stderr(predicate::str::contains("dropped 1 malformed line"));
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
