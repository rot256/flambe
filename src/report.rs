use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{BufWriter, Write},
    process::Command,
};

use anyhow::{Context, Result};

use crate::{
    cli::ProfileOptions,
    folded::{FoldedStack, FoldedStacks},
    workload::{WorkloadMetadata, WorkloadSource},
};

pub fn write_report(
    stacks: &FoldedStacks,
    metadata: &WorkloadMetadata,
    options: &ProfileOptions,
) -> Result<()> {
    let system = SystemMetadata::collect();
    let report = render_report(stacks, metadata, options, &system);
    let file = File::create(&options.output)
        .with_context(|| format!("unable to create {}", options.output.display()))?;
    let mut writer = BufWriter::new(file);
    writer
        .write_all(report.as_bytes())
        .with_context(|| format!("unable to write {}", options.output.display()))
}

#[must_use]
pub fn render_report(
    stacks: &FoldedStacks,
    metadata: &WorkloadMetadata,
    options: &ProfileOptions,
    system: &SystemMetadata,
) -> String {
    let model = ReportModel::from_stacks(stacks);
    let mut out = String::new();

    push_line(&mut out, "# flambe profile report");
    push_line(&mut out, "");
    push_metadata(&mut out, metadata, system);
    push_summary(&mut out, &model);
    push_warnings(&mut out, metadata, &model);
    push_top_frames(
        &mut out,
        "## Top leaf frames (self samples)",
        &model.self_frames,
        model.total_samples,
        options,
    );
    push_top_frames(
        &mut out,
        "## Top frames (inclusive samples)",
        &model.inclusive_frames,
        model.total_samples,
        options,
    );
    push_top_stacks(&mut out, "## Top call paths", &model.sorted_stacks, options);
    push_raw_stacks(&mut out, &model.sorted_stacks, options);

    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemMetadata {
    pub os: String,
    pub arch: String,
    pub rustc: Option<String>,
    pub git_commit: Option<String>,
    pub git_dirty: Option<bool>,
}

impl SystemMetadata {
    #[must_use]
    pub fn collect() -> Self {
        Self {
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            rustc: command_stdout("rustc", &["--version"]),
            git_commit: command_stdout("git", &["rev-parse", "--short", "HEAD"]),
            git_dirty: git_dirty(),
        }
    }
}

#[derive(Debug)]
struct ReportModel {
    total_samples: u64,
    unique_stacks: usize,
    max_depth: usize,
    unknown_frames: usize,
    self_frames: Vec<FrameTotal>,
    inclusive_frames: Vec<FrameTotal>,
    sorted_stacks: Vec<FoldedStack>,
}

impl ReportModel {
    fn from_stacks(stacks: &FoldedStacks) -> Self {
        let total_samples = stacks.stacks.iter().map(|stack| stack.samples).sum();
        let unique_stacks = stacks.stacks.len();
        let max_depth = stacks
            .stacks
            .iter()
            .map(|stack| stack.frames.len())
            .max()
            .unwrap_or_default();
        let unknown_frames = stacks
            .stacks
            .iter()
            .flat_map(|stack| stack.frames.iter())
            .filter(|frame| is_unknown_frame(frame))
            .count();

        let mut self_frames = BTreeMap::<String, u64>::new();
        let mut inclusive_frames = BTreeMap::<String, u64>::new();

        for stack in &stacks.stacks {
            if let Some(leaf) = stack.frames.last() {
                *self_frames.entry(leaf.clone()).or_default() += stack.samples;
            }

            let unique_frames = stack.frames.iter().collect::<BTreeSet<_>>();
            for frame in unique_frames {
                *inclusive_frames.entry(frame.clone()).or_default() += stack.samples;
            }
        }

        let mut sorted_stacks = stacks.stacks.clone();
        sorted_stacks.sort_by(|left, right| {
            right
                .samples
                .cmp(&left.samples)
                .then_with(|| left.frames.cmp(&right.frames))
        });

        Self {
            total_samples,
            unique_stacks,
            max_depth,
            unknown_frames,
            self_frames: sorted_frame_totals(self_frames),
            inclusive_frames: sorted_frame_totals(inclusive_frames),
            sorted_stacks,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FrameTotal {
    name: String,
    samples: u64,
}

fn sorted_frame_totals(frames: BTreeMap<String, u64>) -> Vec<FrameTotal> {
    let mut totals = frames
        .into_iter()
        .map(|(name, samples)| FrameTotal { name, samples })
        .collect::<Vec<_>>();
    totals.sort_by(|left, right| {
        right
            .samples
            .cmp(&left.samples)
            .then_with(|| left.name.cmp(&right.name))
    });
    totals
}

fn push_metadata(out: &mut String, metadata: &WorkloadMetadata, system: &SystemMetadata) {
    push_line(out, "## Metadata");
    push_line(out, &format!("source: {}", source_name(&metadata.source)));
    push_line(out, &format!("command: {}", metadata.command_display));
    push_line(out, &format!("os: {}", system.os));
    push_line(out, &format!("arch: {}", system.arch));
    if let Some(rustc) = &system.rustc {
        push_line(out, &format!("rustc: {rustc}"));
    }
    if let Some(commit) = &system.git_commit {
        push_line(out, &format!("git_commit: {commit}"));
    }
    if let Some(dirty) = system.git_dirty {
        push_line(out, &format!("git_dirty: {dirty}"));
    }

    if let Some(cargo) = &metadata.cargo {
        push_line(out, &format!("cargo_package: {}", cargo.package));
        push_line(out, &format!("cargo_target: {}", cargo.target));
        push_line(out, &format!("cargo_kind: {}", cargo.kind.join(",")));
        push_line(out, &format!("cargo_profile: {}", cargo.profile));
        if let Some(features) = &cargo.features {
            push_line(out, &format!("cargo_features: {features}"));
        }
        push_line(
            out,
            &format!("cargo_no_default_features: {}", cargo.no_default_features),
        );
        if let Some(manifest_path) = &cargo.manifest_path {
            push_line(out, &format!("cargo_manifest_path: {manifest_path}"));
        }
        if let Some(target_triple) = &cargo.target_triple {
            push_line(out, &format!("cargo_target_triple: {target_triple}"));
        }
    }
    push_line(out, "");
}

fn push_summary(out: &mut String, model: &ReportModel) {
    push_line(out, "## Sample summary");
    push_line(out, &format!("total_samples: {}", model.total_samples));
    push_line(out, &format!("unique_stacks: {}", model.unique_stacks));
    push_line(out, &format!("max_stack_depth: {}", model.max_depth));
    push_line(
        out,
        &format!("unknown_frame_occurrences: {}", model.unknown_frames),
    );
    push_line(out, "");
}

fn push_warnings(out: &mut String, metadata: &WorkloadMetadata, model: &ReportModel) {
    push_line(out, "## Warnings");
    let mut warnings = metadata.warnings.clone();
    if model.total_samples < 20 {
        warnings.push(
            "low sample count; profile may be too short to rank hot paths reliably".to_string(),
        );
    }
    if model.unknown_frames > 0 {
        warnings.push("unknown frames were present; symbolication may be incomplete".to_string());
    }

    if warnings.is_empty() {
        push_line(out, "none");
    } else {
        for warning in warnings {
            push_line(out, &format!("- {warning}"));
        }
    }
    push_line(out, "");
}

fn push_top_frames(
    out: &mut String,
    title: &str,
    frames: &[FrameTotal],
    total_samples: u64,
    options: &ProfileOptions,
) {
    push_line(out, title);
    push_line(out, "rank  samples  percent  frame");

    let mut rank = 1usize;
    for frame in frames
        .iter()
        .filter(|frame| percent(frame.samples, total_samples) >= options.min_percent)
        .take(options.top)
    {
        push_line(
            out,
            &format!(
                "{rank}  {}  {:.2}%  {}",
                frame.samples,
                percent(frame.samples, total_samples),
                frame.name
            ),
        );
        rank += 1;
    }

    if rank == 1 {
        push_line(out, "none");
    }
    push_line(out, "");
}

fn push_top_stacks(
    out: &mut String,
    title: &str,
    stacks: &[FoldedStack],
    options: &ProfileOptions,
) {
    let total_samples = stacks.iter().map(|stack| stack.samples).sum();
    push_line(out, title);
    push_line(out, "rank  samples  percent  stack");

    let mut rank = 1usize;
    for stack in stacks
        .iter()
        .filter(|stack| percent(stack.samples, total_samples) >= options.min_percent)
        .take(options.top)
    {
        push_line(
            out,
            &format!(
                "{rank}  {}  {:.2}%  {}",
                stack.samples,
                percent(stack.samples, total_samples),
                stack.frames.join(" -> ")
            ),
        );
        rank += 1;
    }

    if rank == 1 {
        push_line(out, "none");
    }
    push_line(out, "");
}

fn push_raw_stacks(out: &mut String, stacks: &[FoldedStack], options: &ProfileOptions) {
    push_line(out, "## Raw folded stacks");
    for stack in stacks.iter().take(options.max_stacks) {
        push_line(
            out,
            &format!("{} {}", stack.frames.join(";"), stack.samples),
        );
    }
    if stacks.len() > options.max_stacks {
        push_line(
            out,
            &format!(
                "... truncated {} stacks",
                stacks.len().saturating_sub(options.max_stacks)
            ),
        );
    }
}

fn source_name(source: &WorkloadSource) -> &'static str {
    match source {
        WorkloadSource::Cargo => "cargo",
        WorkloadSource::Command => "command",
    }
}

fn percent(samples: u64, total_samples: u64) -> f64 {
    if total_samples == 0 {
        return 0.0;
    }
    samples as f64 * 100.0 / total_samples as f64
}

fn is_unknown_frame(frame: &str) -> bool {
    let lower = frame.to_ascii_lowercase();
    frame == "??" || lower.contains("unknown")
}

fn push_line(out: &mut String, line: &str) {
    out.push_str(line);
    out.push('\n');
}

fn command_stdout(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8(output.stdout).ok()?;
    let trimmed = stdout.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn git_dirty() -> Option<bool> {
    let output = Command::new("git")
        .args(["status", "--porcelain"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(!output.stdout.is_empty())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::{
        cli::ProfileOptions,
        folded::FoldedStacks,
        report::{SystemMetadata, render_report},
        workload::{WorkloadMetadata, WorkloadSource},
    };

    fn options() -> ProfileOptions {
        ProfileOptions {
            output: PathBuf::from("flambe.txt"),
            top: 3,
            max_stacks: 2,
            min_percent: 1.0,
            time_limit: None,
            frequency: None,
            event: None,
            no_inline: false,
            keep_raw: false,
            verbose: false,
            post_process: None,
        }
    }

    fn metadata() -> WorkloadMetadata {
        WorkloadMetadata {
            source: WorkloadSource::Command,
            command_display: "./demo".to_string(),
            cargo: None,
            warnings: Vec::new(),
        }
    }

    fn system() -> SystemMetadata {
        SystemMetadata {
            os: "test-os".to_string(),
            arch: "test-arch".to_string(),
            rustc: Some("rustc test".to_string()),
            git_commit: Some("abc123".to_string()),
            git_dirty: Some(false),
        }
    }

    #[test]
    fn renders_top_self_inclusive_and_raw_stacks() {
        let stacks = FoldedStacks::from_folded_text(
            "main;parse;hash 30\nmain;parse;alloc 10\nmain;write 10\n",
        );
        let report = render_report(&stacks, &metadata(), &options(), &system());

        assert!(report.contains("total_samples: 50"));
        assert!(report.contains("1  30  60.00%  hash"));
        assert!(report.contains("1  50  100.00%  main"));
        assert!(report.contains("main;parse;hash 30"));
        assert!(report.contains("... truncated 1 stacks"));
    }

    #[test]
    fn warns_on_low_samples_and_unknown_frames() {
        let stacks = FoldedStacks::from_folded_text("main;?? 1\n");
        let report = render_report(&stacks, &metadata(), &options(), &system());

        assert!(report.contains("low sample count"));
        assert!(report.contains("unknown frames were present"));
    }
}
