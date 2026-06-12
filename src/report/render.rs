use std::{
    fs,
    io::{self, Write as _},
    path::Path,
};

use anyhow::{Context, Result};

use crate::{
    cli::{OutputFormat, SummaryOptions},
    folded::{FoldedStack, FoldedStacks},
    report::{
        json::render_summary_json,
        model::{FrameTotal, ProfileModel, percent, sort_frame_totals},
    },
};

#[must_use]
pub fn render_text_flamegraph(stacks: &FoldedStacks) -> String {
    let model = ProfileModel::from_stacks(stacks);
    let mut out = String::new();

    push_line(&mut out, "# flambe text flamegraph");
    push_line(&mut out, "");
    push_counters(&mut out, &model);
    push_warnings(&mut out, &model);
    push_line(&mut out, "samples  percent  self  self_percent  frame");
    for child in model.root.sorted_children() {
        push_tree_node(&mut out, child, model.total_samples, 0);
    }

    out
}

pub fn write_text_flamegraph(stacks: &FoldedStacks, output: impl AsRef<Path>) -> Result<()> {
    let output = output.as_ref();
    fs::write(output, render_text_flamegraph(stacks))
        .with_context(|| format!("unable to write {}", output.display()))
}

#[must_use]
pub fn render_summary(stacks: &FoldedStacks, options: &SummaryOptions) -> String {
    match options.format {
        OutputFormat::Text => render_summary_text(stacks, options),
        OutputFormat::Json => render_summary_json(stacks, options),
    }
}

fn render_summary_text(stacks: &FoldedStacks, options: &SummaryOptions) -> String {
    let model = ProfileModel::from_stacks(stacks);
    let mut out = String::new();

    push_line(&mut out, "# flambe summary");
    push_line(&mut out, "");
    push_counters(&mut out, &model);
    push_warnings(&mut out, &model);
    push_top_frames(
        &mut out,
        "## Top leaf frames (self samples)",
        &self_frame_totals(&model),
        model.total_samples,
        options,
        FrameMetric::SelfSamples,
    );
    push_top_frames(
        &mut out,
        "## Top symbols (inclusive samples)",
        &model.inclusive_frames,
        model.total_samples,
        options,
        FrameMetric::InclusiveSamples,
    );
    push_top_stacks(
        &mut out,
        "## Top exact call paths",
        &model.sorted_stacks,
        options,
    );
    push_raw_stacks(&mut out, &model.sorted_stacks, options);

    out
}

pub fn write_summary(stacks: &FoldedStacks, options: &SummaryOptions) -> Result<()> {
    let summary = render_summary(stacks, options);
    if let Some(output) = &options.output {
        fs::write(output, summary).with_context(|| format!("unable to write {}", output.display()))
    } else {
        io::stdout()
            .write_all(summary.as_bytes())
            .context("unable to write summary to stdout")
    }
}

fn push_counters(out: &mut String, model: &ProfileModel) {
    push_line(out, &format!("total_samples: {}", model.total_samples));
    push_line(out, &format!("unique_stacks: {}", model.unique_stacks));
    push_line(out, &format!("max_stack_depth: {}", model.max_depth));
    push_line(
        out,
        &format!("unknown_frame_occurrences: {}", model.unknown_frames),
    );
    push_line(out, "");
}

fn push_warnings(out: &mut String, model: &ProfileModel) {
    let warnings = model_warnings(model);
    if warnings.is_empty() {
        return;
    }

    push_line(out, "## Warnings");
    for warning in warnings {
        push_line(out, &format!("- {warning}"));
    }
    push_line(out, "");
}

pub(crate) fn model_warnings(model: &ProfileModel) -> Vec<&'static str> {
    let mut warnings = Vec::new();
    if model.total_samples < 20 {
        warnings.push("low sample count; profile may be too short to rank hot paths reliably");
    }
    if model.unknown_frames > 0 {
        warnings.push("unknown frames were present; symbolication may be incomplete");
    }
    warnings
}

pub(crate) fn push_tree_node(
    out: &mut String,
    node: &crate::report::model::CallTreeNode,
    total_samples: u64,
    depth: usize,
) {
    let Some(frame) = &node.frame else {
        return;
    };
    let indent = "  ".repeat(depth);
    push_line(
        out,
        &format!(
            "{}{}  {:.2}%  {}  {:.2}%  {}",
            indent,
            node.samples,
            percent(node.samples, total_samples),
            node.self_samples,
            percent(node.self_samples, total_samples),
            frame
        ),
    );
    for child in node.sorted_children() {
        push_tree_node(out, child, total_samples, depth + 1);
    }
}

pub(crate) fn self_frame_totals(model: &ProfileModel) -> Vec<FrameTotal> {
    let mut totals = model
        .self_frames
        .iter()
        .map(|frame| FrameTotal {
            name: frame.name.clone(),
            inclusive_samples: frame.inclusive_samples,
            self_samples: frame.inclusive_samples,
            path_count: 0,
        })
        .collect::<Vec<_>>();
    sort_frame_totals(&mut totals);
    totals
}

#[derive(Clone, Copy)]
enum FrameMetric {
    InclusiveSamples,
    SelfSamples,
}

fn push_top_frames(
    out: &mut String,
    title: &str,
    frames: &[FrameTotal],
    total_samples: u64,
    options: &SummaryOptions,
    metric: FrameMetric,
) {
    push_line(out, title);
    push_line(out, "rank  samples  percent  frame");

    let mut rank = 1usize;
    for frame in frames
        .iter()
        .filter(|frame| percent(frame_samples(frame, metric), total_samples) >= options.min_percent)
        .take(options.top)
    {
        let samples = frame_samples(frame, metric);
        push_line(
            out,
            &format!(
                "{rank}  {}  {:.2}%  {}",
                samples,
                percent(samples, total_samples),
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

fn frame_samples(frame: &FrameTotal, metric: FrameMetric) -> u64 {
    match metric {
        FrameMetric::InclusiveSamples => frame.inclusive_samples,
        FrameMetric::SelfSamples => frame.self_samples,
    }
}

fn push_top_stacks(
    out: &mut String,
    title: &str,
    stacks: &[FoldedStack],
    options: &SummaryOptions,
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

fn push_raw_stacks(out: &mut String, stacks: &[FoldedStack], options: &SummaryOptions) {
    push_line(out, "## Folded stacks");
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
                "... truncated {} stacks; rerun with --max-stacks N for complete folded stacks",
                stacks.len().saturating_sub(options.max_stacks)
            ),
        );
    }
}

pub(crate) fn push_line(out: &mut String, line: &str) {
    out.push_str(line);
    out.push('\n');
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::{
        cli::{OutputFormat, SummaryOptions},
        folded::FoldedStacks,
        report::{render_summary, render_text_flamegraph},
    };

    fn stacks() -> FoldedStacks {
        FoldedStacks::from_folded_text("main;parse;hash 30\nmain;parse;alloc 10\nmain;write 10\n")
    }

    fn summary_options() -> SummaryOptions {
        SummaryOptions {
            input: PathBuf::from("flambe.folded"),
            output: None,
            top: 3,
            max_stacks: 2,
            min_percent: 1.0,
            format: OutputFormat::Text,
        }
    }

    #[test]
    fn renders_full_text_flamegraph_tree() {
        let report = render_text_flamegraph(&stacks());

        assert!(report.contains("# flambe text flamegraph"));
        assert!(report.contains("total_samples: 50"));
        assert!(report.contains("50  100.00%  0  0.00%  main"));
        assert!(report.contains("  40  80.00%  0  0.00%  parse"));
        assert!(report.contains("    30  60.00%  30  60.00%  hash"));
        assert!(!report.contains("## Metadata"));
        assert!(!report.contains("## Top leaf frames"));
    }

    #[test]
    fn repeated_frame_names_under_different_parents_stay_separate() {
        let stacks = FoldedStacks::from_folded_text("root;a;same 3\nroot;b;same 2\n");
        let report = render_text_flamegraph(&stacks);

        assert!(report.contains("  3  60.00%  0  0.00%  a"));
        assert!(report.contains("    3  60.00%  3  60.00%  same"));
        assert!(report.contains("  2  40.00%  0  0.00%  b"));
        assert!(report.contains("    2  40.00%  2  40.00%  same"));
    }

    #[test]
    fn renders_summary_tables() {
        let report = render_summary(&stacks(), &summary_options());

        assert!(report.contains("# flambe summary"));
        assert!(report.contains("## Top leaf frames (self samples)"));
        assert!(report.contains("1  30  60.00%  hash"));
        assert!(report.contains("## Top symbols (inclusive samples)"));
        assert!(report.contains("1  50  100.00%  main"));
        assert!(report.contains("## Top exact call paths"));
        assert!(report.contains("... truncated 1 stacks"));
    }

    #[test]
    fn warns_on_low_samples_and_unknown_frames() {
        let stacks = FoldedStacks::from_folded_text("main;?? 1\n");
        let report = render_text_flamegraph(&stacks);

        assert!(report.contains("low sample count"));
        assert!(report.contains("unknown frames were present"));
    }
}
