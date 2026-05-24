use std::{fs, path::PathBuf};

use flambe::{
    cargo_cmd::{CargoOptions, resolve_workload},
    cli::ProfileOptions,
    workload::WorkloadSource,
};
use tempfile::TempDir;

fn profile_options(output: PathBuf) -> ProfileOptions {
    ProfileOptions {
        output,
        top: 30,
        max_stacks: 50,
        min_percent: 0.5,
        time_limit: None,
        frequency: None,
        event: None,
        no_inline: false,
        keep_raw: false,
        verbose: false,
        post_process: None,
    }
}

fn fixture_crate() -> TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    fs::write(
        dir.path().join("Cargo.toml"),
        r#"
[package]
name = "fixture-bin"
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
    println!("{:?}", std::env::args().collect::<Vec<_>>());
}
"#,
    )
    .expect("main");
    dir
}

#[test]
fn resolves_binary_workload_from_manifest_path() {
    let dir = fixture_crate();
    let mut options = CargoOptions {
        dev: true,
        profile: None,
        package: None,
        bin: Some("fixture-bin".to_string()),
        target: None,
        example: None,
        test: None,
        unit_test: None,
        unit_test_kind: None,
        unit_bench: None,
        bench: None,
        manifest_path: Some(dir.path().join("Cargo.toml")),
        features: None,
        no_default_features: false,
        release: false,
        profile_options: profile_options(dir.path().join("profile.txt")),
        trailing_arguments: vec!["--demo".to_string()],
    };

    let workload = resolve_workload(&mut options).expect("workload");
    assert_eq!(workload.metadata.source, WorkloadSource::Cargo);
    assert!(workload.metadata.command_display.contains("fixture-bin"));
    assert!(workload.metadata.command_display.contains("--demo"));
    assert_eq!(workload.command.last().map(String::as_str), Some("--demo"));
    assert_eq!(
        workload
            .metadata
            .cargo
            .as_ref()
            .map(|cargo| cargo.target.as_str()),
        Some("fixture-bin")
    );
}

#[cfg(unix)]
#[test]
fn resolves_binary_workload_from_symlinked_manifest_path() {
    let dir = fixture_crate();
    let link_dir = tempfile::tempdir().expect("link tempdir");
    let link_path = link_dir.path().join("linked-fixture");
    std::os::unix::fs::symlink(dir.path(), &link_path).expect("symlink fixture");

    let mut options = CargoOptions {
        dev: true,
        profile: None,
        package: None,
        bin: Some("fixture-bin".to_string()),
        target: None,
        example: None,
        test: None,
        unit_test: None,
        unit_test_kind: None,
        unit_bench: None,
        bench: None,
        manifest_path: Some(link_path.join("Cargo.toml")),
        features: None,
        no_default_features: false,
        release: false,
        profile_options: profile_options(dir.path().join("profile.txt")),
        trailing_arguments: Vec::new(),
    };

    let workload = resolve_workload(&mut options).expect("workload");
    assert_eq!(workload.metadata.source, WorkloadSource::Cargo);
    assert_eq!(
        workload
            .metadata
            .cargo
            .as_ref()
            .map(|cargo| cargo.target.as_str()),
        Some("fixture-bin")
    );
}
