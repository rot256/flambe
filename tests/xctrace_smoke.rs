use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

use assert_cmd::Command as AssertCommand;
use predicates::prelude::*;

#[test]
fn standalone_xctrace_smoke_capture_render_summary_query() {
    if !require_xctrace_smoke() {
        return;
    }

    let dir = tempfile::tempdir().expect("tempdir");
    let folded = dir.path().join("flambe.folded");
    let report = dir.path().join("flambe.txt");
    let mut cmd = AssertCommand::cargo_bin("flambe").expect("binary exists");
    cmd.arg("capture")
        .arg("--time-limit")
        .arg("3s")
        .arg("-o")
        .arg(&folded)
        .arg("--")
        .arg("/bin/sh")
        .arg("-c")
        .arg("i=0; while [ $i -lt 1000000 ]; do i=$((i + 1)); done");

    cmd.assert()
        .success()
        .stdout(predicate::str::contains("writing folded stacks"));

    assert!(folded.exists());

    AssertCommand::cargo_bin("flambe")
        .expect("binary exists")
        .arg("render")
        .arg("-i")
        .arg(&folded)
        .arg("-o")
        .arg(&report)
        .assert()
        .success()
        .stdout(predicate::str::contains("writing text flamegraph"));

    AssertCommand::cargo_bin("flambe")
        .expect("binary exists")
        .arg("summary")
        .arg("-i")
        .arg(&folded)
        .assert()
        .success()
        .stdout(predicate::str::contains("## Top symbols"));

    AssertCommand::cargo_bin("flambe")
        .expect("binary exists")
        .arg("query")
        .arg("-i")
        .arg(&folded)
        .arg("functions")
        .assert()
        .success()
        .stdout(predicate::str::contains("function"));

    assert_render_sections(&report);
}

#[test]
fn cargo_xctrace_smoke_capture_render_summary_query() {
    if !require_xctrace_smoke() {
        return;
    }

    let dir = fixture_crate();
    let folded = dir.path().join("flambe.folded");
    let report = dir.path().join("flambe.txt");
    let cargo_flambe = assert_cmd::cargo::cargo_bin("cargo-flambe");
    let bin_dir = cargo_flambe.parent().expect("cargo-flambe has parent dir");
    let path = path_with_prefix(bin_dir);

    let mut cmd = AssertCommand::new("cargo");
    cmd.current_dir(dir.path())
        .env("PATH", path)
        .arg("flambe")
        .arg("capture")
        .arg("--dev")
        .arg("--time-limit")
        .arg("3s")
        .arg("-o")
        .arg(&folded);

    cmd.assert()
        .success()
        .stdout(predicate::str::contains("writing folded stacks"));

    assert!(folded.exists());

    AssertCommand::cargo_bin("flambe")
        .expect("binary exists")
        .current_dir(dir.path())
        .arg("render")
        .assert()
        .success();
    AssertCommand::cargo_bin("flambe")
        .expect("binary exists")
        .current_dir(dir.path())
        .arg("summary")
        .assert()
        .success()
        .stdout(predicate::str::contains("## Top symbols"));
    AssertCommand::cargo_bin("flambe")
        .expect("binary exists")
        .current_dir(dir.path())
        .arg("query")
        .arg("functions")
        .assert()
        .success()
        .stdout(predicate::str::contains("function"));

    assert_render_sections(&report);
}

fn require_xctrace_smoke() -> bool {
    if std::env::var("FLAMBE_RUN_XCTRACE_SMOKE").as_deref() != Ok("1") {
        eprintln!("skipping xctrace smoke test; FLAMBE_RUN_XCTRACE_SMOKE is not set");
        return false;
    }

    if !cfg!(target_os = "macos") {
        panic!("xctrace smoke test was requested on a non-macOS runner");
    }

    let xctrace_available = Command::new("xcrun")
        .args(["xctrace", "list", "templates"])
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false);
    if !xctrace_available {
        panic!("xctrace smoke test was requested, but xctrace is unavailable");
    }

    true
}

fn fixture_crate() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    fs::write(
        dir.path().join("Cargo.toml"),
        r#"
[package]
name = "flambe-smoke"
version = "0.1.0"
edition = "2024"
"#,
    )
    .expect("manifest");
    fs::create_dir(dir.path().join("src")).expect("src dir");
    fs::write(
        dir.path().join("src/main.rs"),
        r#"
fn main() {
    let mut value = 0_u64;
    for i in 0..5_000_000 {
        value = value.wrapping_add(i);
    }
    println!("{value}");
}
"#,
    )
    .expect("main");
    dir
}

fn path_with_prefix(prefix: &Path) -> String {
    let mut paths = vec![PathBuf::from(prefix)];
    paths.extend(env::split_paths(&env::var_os("PATH").unwrap_or_default()));
    env::join_paths(paths)
        .expect("valid PATH")
        .to_string_lossy()
        .into_owned()
}

fn assert_render_sections(report: &Path) {
    let contents = fs::read_to_string(report).expect("report");
    assert!(contents.contains("# flambe text flamegraph"));
    assert!(contents.contains("total_samples:"));
    assert!(contents.contains("samples  percent  self  self_percent  frame"));
}
