use std::{
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

use anyhow::{Context, Result, anyhow};
use cargo_metadata::{Artifact, ArtifactDebuginfo, Message, MetadataCommand, Package, TargetKind};
use clap::Args;

use crate::{
    cli::ProfileOptions,
    workload::{CargoWorkloadMetadata, Workload, WorkloadMetadata, WorkloadSource},
};

#[derive(Debug, Clone, Copy, clap::ValueEnum)]
#[clap(rename_all = "snake_case")]
pub enum UnitTestTargetKind {
    Bin,
    Lib,
}

#[derive(Args, Debug, Clone)]
pub struct CargoOptions {
    /// Build with the dev profile.
    #[clap(long)]
    pub dev: bool,

    /// Build with the specified profile.
    #[clap(long)]
    pub profile: Option<String>,

    /// Package with the binary to run.
    #[clap(short, long)]
    pub package: Option<String>,

    /// Binary to run.
    #[clap(short, long, group = "exec-args")]
    pub bin: Option<String>,

    /// Build for the target triple.
    #[clap(long, group = "exec-args")]
    pub target: Option<String>,

    /// Example to run.
    #[clap(long, group = "exec-args")]
    pub example: Option<String>,

    /// Test binary to run.
    #[clap(long, group = "exec-args")]
    pub test: Option<String>,

    /// Crate target to unit test.
    #[clap(long, group = "exec-args")]
    pub unit_test: Option<Option<String>>,

    /// Kind of target when unit test or unit bench target names are ambiguous.
    #[clap(long)]
    pub unit_test_kind: Option<UnitTestTargetKind>,

    /// Crate target to unit benchmark.
    #[clap(long, group = "exec-args")]
    pub unit_bench: Option<Option<String>>,

    /// Benchmark to run.
    #[clap(long, group = "exec-args")]
    pub bench: Option<String>,

    /// Path to Cargo.toml.
    #[clap(long)]
    pub manifest_path: Option<PathBuf>,

    /// Build features to enable.
    #[clap(short, long)]
    pub features: Option<String>,

    /// Disable default features.
    #[clap(long)]
    pub no_default_features: bool,

    /// No-op. For compatibility with cargo run --release.
    #[clap(short, long)]
    pub release: bool,

    #[clap(flatten)]
    pub profile_options: ProfileOptions,

    /// Trailing arguments passed to the binary being profiled.
    #[clap(last = true)]
    pub trailing_arguments: Vec<String>,
}

#[derive(Clone, Debug)]
struct BinaryTarget {
    package: String,
    target: String,
    kind: Vec<TargetKind>,
}

impl std::fmt::Display for BinaryTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "target {} in package {}", self.target, self.package)
    }
}

pub fn resolve_workload(opt: &mut CargoOptions) -> Result<Workload> {
    let kind = resolve_implicit_target(opt)?;
    let artifacts = build(opt, kind)?;
    workload(opt, &artifacts)
}

fn resolve_implicit_target(opt: &mut CargoOptions) -> Result<Vec<TargetKind>> {
    if opt.bin.is_none()
        && opt.bench.is_none()
        && opt.example.is_none()
        && opt.test.is_none()
        && opt.unit_test.is_none()
        && opt.unit_bench.is_none()
    {
        let target = find_unique_target(
            &[TargetKind::Bin],
            opt.package.as_deref(),
            opt.manifest_path.as_deref(),
            None,
        )?;
        opt.bin = Some(target.target);
        opt.package = Some(target.package);
        return Ok(target.kind);
    }

    if let Some(unit_test) = opt.unit_test.take() {
        let kinds = unit_target_kinds(opt.unit_test_kind);
        let target = find_unique_target(
            kinds,
            opt.package.as_deref(),
            opt.manifest_path.as_deref(),
            unit_test.as_deref(),
        )?;
        opt.unit_test = Some(Some(target.target));
        opt.package = Some(target.package);
        return Ok(target.kind);
    }

    if let Some(unit_bench) = opt.unit_bench.take() {
        let kinds = unit_target_kinds(opt.unit_test_kind);
        let target = find_unique_target(
            kinds,
            opt.package.as_deref(),
            opt.manifest_path.as_deref(),
            unit_bench.as_deref(),
        )?;
        opt.unit_bench = Some(Some(target.target));
        opt.package = Some(target.package);
        return Ok(target.kind);
    }

    Ok(Vec::new())
}

fn unit_target_kinds(kind: Option<UnitTestTargetKind>) -> &'static [TargetKind] {
    match kind {
        Some(UnitTestTargetKind::Bin) => &[TargetKind::Bin],
        Some(UnitTestTargetKind::Lib) => &[TargetKind::Lib, TargetKind::RLib],
        None => &[TargetKind::Bin, TargetKind::Lib, TargetKind::RLib],
    }
}

#[allow(clippy::wildcard_enum_match_arm)]
fn build(opt: &CargoOptions, kind: Vec<TargetKind>) -> Result<Vec<Artifact>> {
    let mut cmd = Command::new("cargo");

    if !opt.dev && (opt.bench.is_some() || opt.unit_bench.is_some()) {
        cmd.args(["bench", "--no-run"]);
    } else if opt.unit_test.is_some() {
        cmd.args(["test", "--no-run"]);
    } else {
        cmd.arg("build");
    }

    if let Some(profile) = &opt.profile {
        cmd.arg("--profile").arg(profile);
    } else if !opt.dev && opt.bench.is_none() && opt.unit_bench.is_none() {
        cmd.arg("--release");
    }

    append_build_target_args(&mut cmd, opt, &kind);
    cmd.arg("--message-format=json-render-diagnostics");

    if opt.profile_options.verbose {
        eprintln!("build command: {cmd:?}");
    }

    let Output { status, stdout, .. } = cmd
        .stderr(Stdio::inherit())
        .output()
        .context("failed to execute cargo build command")?;

    if !status.success() {
        return Err(anyhow!("cargo build failed"));
    }

    Message::parse_stream(&*stdout)
        .filter_map(|message| match message {
            Ok(Message::CompilerArtifact(artifact)) => Some(Ok(artifact)),
            Ok(
                Message::CompilerMessage(_)
                | Message::BuildScriptExecuted(_)
                | Message::BuildFinished(_)
                | Message::TextLine(_),
            ) => None,
            Ok(_) => None,
            Err(err) => Some(Err(err).context("failed to parse cargo build output")),
        })
        .collect()
}

fn append_build_target_args(cmd: &mut Command, opt: &CargoOptions, kind: &[TargetKind]) {
    if let Some(package) = &opt.package {
        cmd.arg("--package").arg(package);
    }

    if let Some(bin) = &opt.bin {
        cmd.arg("--bin").arg(bin);
    }

    if let Some(target) = &opt.target {
        cmd.arg("--target").arg(target);
    }

    if let Some(example) = &opt.example {
        cmd.arg("--example").arg(example);
    }

    if let Some(test) = &opt.test {
        cmd.arg("--test").arg(test);
    }

    if let Some(bench) = &opt.bench {
        cmd.arg("--bench").arg(bench);
    }

    if let Some(Some(unit_test)) = &opt.unit_test {
        append_unit_target(cmd, kind, unit_test);
    }

    if let Some(Some(unit_bench)) = &opt.unit_bench {
        append_unit_target(cmd, kind, unit_bench);
    }

    if let Some(manifest_path) = &opt.manifest_path {
        cmd.arg("--manifest-path").arg(manifest_path);
    }

    if let Some(features) = &opt.features {
        cmd.arg("--features").arg(features);
    }

    if opt.no_default_features {
        cmd.arg("--no-default-features");
    }
}

fn append_unit_target(cmd: &mut Command, kind: &[TargetKind], target: &str) {
    if kind
        .iter()
        .any(|target_kind| matches!(target_kind, TargetKind::Lib | TargetKind::RLib))
    {
        cmd.arg("--lib");
    } else {
        cmd.args(["--bin", target]);
    }
}

fn workload(opt: &CargoOptions, artifacts: &[Artifact]) -> Result<Workload> {
    let mut trailing_arguments = opt.trailing_arguments.clone();

    if artifacts
        .iter()
        .all(|artifact| artifact.executable.is_none())
    {
        return Err(anyhow!(
            "build artifacts do not contain any executable to profile"
        ));
    }

    let (kinds, target): (&[TargetKind], &str) = if let Some(target) = &opt.bin {
        (&[TargetKind::Bin], target)
    } else if let Some(target) = &opt.example {
        (&[TargetKind::Example], target)
    } else if let Some(target) = &opt.test {
        (&[TargetKind::Test], target)
    } else if let Some(target) = &opt.bench {
        (&[TargetKind::Bench], target)
    } else if let Some(Some(target)) = &opt.unit_test {
        (
            &[TargetKind::Lib, TargetKind::RLib, TargetKind::Bin],
            target,
        )
    } else if let Some(Some(target)) = &opt.unit_bench {
        trailing_arguments.push("--bench".to_string());
        (
            &[TargetKind::Lib, TargetKind::RLib, TargetKind::Bin],
            target,
        )
    } else {
        return Err(anyhow!("no target for profiling"));
    };

    let selected = artifacts
        .iter()
        .find_map(|artifact| {
            artifact
                .executable
                .as_deref()
                .filter(|_| {
                    artifact.target.name == target
                        && artifact.target.kind.iter().any(|kind| kinds.contains(kind))
                })
                .map(|executable| (artifact, executable))
        })
        .ok_or_else(|| {
            let targets: Vec<_> = artifacts
                .iter()
                .map(|artifact| (&artifact.target.kind, &artifact.target.name))
                .collect();
            anyhow!(
                "could not find desired target {:?} in the targets for this crate: {:?}",
                (kinds, target),
                targets
            )
        })?;

    let (artifact, binary_path) = selected;
    let mut command = Vec::with_capacity(1 + trailing_arguments.len());
    command.push(binary_path.to_string());
    command.extend(trailing_arguments);

    let mut warnings = Vec::new();
    if !opt.dev && artifact.profile.debuginfo == ArtifactDebuginfo::None {
        warnings.push(debug_info_warning(opt));
    }

    Ok(Workload {
        metadata: WorkloadMetadata {
            source: WorkloadSource::Cargo,
            command_display: Workload::command_for_display(&command),
            cargo: Some(CargoWorkloadMetadata {
                package: opt
                    .package
                    .clone()
                    .unwrap_or_else(|| artifact.package_id.to_string()),
                target: artifact.target.name.clone(),
                kind: artifact
                    .target
                    .kind
                    .iter()
                    .map(ToString::to_string)
                    .collect(),
                profile: selected_profile(opt),
                features: opt.features.clone(),
                no_default_features: opt.no_default_features,
                manifest_path: opt
                    .manifest_path
                    .as_ref()
                    .map(|path| path.display().to_string()),
                target_triple: opt.target.clone(),
            }),
            warnings,
        },
        command,
    })
}

fn debug_info_warning(opt: &CargoOptions) -> String {
    let profile = selected_profile(opt);
    format!(
        "profiling without debuginfo; add [profile.{profile}] debug = true or set CARGO_PROFILE_{}_DEBUG=true",
        profile.to_uppercase()
    )
}

fn selected_profile(opt: &CargoOptions) -> String {
    if let Some(profile) = &opt.profile {
        return profile.clone();
    }

    if opt.dev {
        "dev".to_string()
    } else if opt.bench.is_some() || opt.unit_bench.is_some() || opt.test.is_some() {
        "bench".to_string()
    } else {
        "release".to_string()
    }
}

pub fn find_crate_root(manifest_path: Option<&Path>) -> Result<PathBuf> {
    match manifest_path {
        Some(path) => {
            let path = path.parent().ok_or_else(|| {
                anyhow!(
                    "the manifest path '{}' must point to a Cargo.toml file",
                    path.display()
                )
            })?;

            path.canonicalize().with_context(|| {
                anyhow!(
                    "failed to canonicalize manifest parent directory '{}'",
                    path.display()
                )
            })
        }
        None => {
            let cwd = std::env::current_dir().context("failed to determine working directory")?;
            for current in cwd.ancestors() {
                if current.join("Cargo.toml").exists() {
                    return Ok(current.to_path_buf());
                }
            }

            Err(anyhow!(
                "could not find Cargo.toml in '{}' or any parent directory",
                cwd.display()
            ))
        }
    }
}

fn find_unique_target(
    kind: &[TargetKind],
    pkg: Option<&str>,
    manifest_path: Option<&Path>,
    target_name: Option<&str>,
) -> Result<BinaryTarget> {
    let mut metadata_command = MetadataCommand::new();
    metadata_command.no_deps();
    if let Some(manifest_path) = manifest_path {
        metadata_command.manifest_path(manifest_path);
    }

    let crate_root = find_crate_root(manifest_path)?;
    let mut packages = metadata_command
        .exec()
        .context("failed to access crate metadata")?
        .packages
        .into_iter()
        .filter(|package| match pkg {
            Some(pkg) => package.name == pkg,
            None => package
                .manifest_path
                .parent()
                .and_then(|path| path.canonicalize().ok())
                .is_some_and(|package_root| package_root.starts_with(&crate_root)),
        })
        .peekable();

    if packages.peek().is_none() {
        return Err(match pkg {
            Some(pkg) => anyhow!("workspace has no package named {pkg}"),
            None => anyhow!(
                "failed to find any package in '{}' or below",
                crate_root.display()
            ),
        });
    }

    let mut num_packages = 0;
    let mut has_default_run = false;
    let mut targets: Vec<_> = packages
        .flat_map(|package| {
            let Package {
                targets,
                name,
                default_run,
                ..
            } = package;
            num_packages += 1;
            if default_run.is_some() {
                has_default_run = true;
            }

            targets.into_iter().filter_map(move |target| {
                if !target
                    .kind
                    .iter()
                    .any(|target_kind| kind.contains(target_kind))
                {
                    return None;
                }

                if let Some(default_run) = &default_run
                    && default_run != &target.name
                {
                    return None;
                }

                if let Some(target_name) = target_name
                    && target_name != target.name
                {
                    return None;
                }

                Some(BinaryTarget {
                    package: name.to_string(),
                    target: target.name,
                    kind: target.kind,
                })
            })
        })
        .collect();

    match targets.as_mut_slice() {
        [target] => {
            let target = target.clone();
            if num_packages != 1 || !has_default_run {
                eprintln!("automatically selected {target} as it is the only valid target");
            }
            Ok(target)
        }
        [] => Err(anyhow!(
            "crate has no automatically selectable target; pass --bin, --example, --test, or --bench"
        )),
        [_first, _second, ..] => Err(anyhow!(
            "several possible targets found: {targets:#?}, please pass an explicit target"
        )),
    }
}
