use std::{
    collections::BTreeMap,
    io::{self, Write as _},
};

use anyhow::{Context, Result};

use crate::{
    cli::{DiffOptions, OutputFormat},
    folded::FoldedStacks,
    report::{
        json::render_diff_json,
        model::{ProfileModel, percent, self_by_name},
        render::push_line,
    },
};

/// Per-symbol samples and percent-of-profile for one side of a diff.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct FrameStat {
    pub(crate) self_samples: u64,
    pub(crate) inclusive_samples: u64,
    pub(crate) self_percent: f64,
    pub(crate) inclusive_percent: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DiffRow {
    pub(crate) name: String,
    pub(crate) baseline: FrameStat,
    pub(crate) current: FrameStat,
    pub(crate) self_percent_delta: f64,
    pub(crate) inclusive_percent_delta: f64,
}

impl DiffRow {
    /// Ranking metric: a symbol matters if either its self or inclusive
    /// share moved, whichever moved more.
    pub(crate) fn max_abs_delta(&self) -> f64 {
        self.self_percent_delta
            .abs()
            .max(self.inclusive_percent_delta.abs())
    }
}

#[derive(Debug)]
pub(crate) struct ProfileDiff {
    pub(crate) baseline_total: u64,
    pub(crate) current_total: u64,
    /// Rows sorted by [`DiffRow::max_abs_delta`] descending, then by name.
    pub(crate) rows: Vec<DiffRow>,
}

/// Compare two profiles symbol by symbol. Sample counts are normalized to
/// percent of each profile's own total, so captures of different lengths
/// remain comparable; deltas are in percentage points.
pub(crate) fn compute_diff(baseline: &FoldedStacks, current: &FoldedStacks) -> ProfileDiff {
    let baseline_model = ProfileModel::from_stacks(baseline);
    let current_model = ProfileModel::from_stacks(current);
    let baseline_stats = frame_stats(&baseline_model);
    let current_stats = frame_stats(&current_model);

    let names = baseline_stats
        .keys()
        .chain(current_stats.keys())
        .cloned()
        .collect::<std::collections::BTreeSet<_>>();

    let mut rows = names
        .into_iter()
        .map(|name| {
            let baseline = baseline_stats.get(&name).copied().unwrap_or_default();
            let current = current_stats.get(&name).copied().unwrap_or_default();
            DiffRow {
                self_percent_delta: current.self_percent - baseline.self_percent,
                inclusive_percent_delta: current.inclusive_percent - baseline.inclusive_percent,
                name,
                baseline,
                current,
            }
        })
        .collect::<Vec<_>>();

    rows.sort_by(|left, right| {
        right
            .max_abs_delta()
            .partial_cmp(&left.max_abs_delta())
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| left.name.cmp(&right.name))
    });

    ProfileDiff {
        baseline_total: baseline_model.total_samples,
        current_total: current_model.total_samples,
        rows,
    }
}

fn frame_stats(model: &ProfileModel) -> BTreeMap<String, FrameStat> {
    let self_by_name = self_by_name(model);
    model
        .inclusive_frames
        .iter()
        .map(|frame| {
            let self_samples = self_by_name.get(&frame.name).copied().unwrap_or_default();
            (
                frame.name.clone(),
                FrameStat {
                    self_samples,
                    inclusive_samples: frame.inclusive_samples,
                    self_percent: percent(self_samples, model.total_samples),
                    inclusive_percent: percent(frame.inclusive_samples, model.total_samples),
                },
            )
        })
        .collect()
}

#[must_use]
pub fn render_diff(
    baseline: &FoldedStacks,
    current: &FoldedStacks,
    options: &DiffOptions,
) -> String {
    match options.format {
        OutputFormat::Text => render_diff_text(baseline, current, options),
        OutputFormat::Json => render_diff_json(baseline, current, options),
    }
}

fn render_diff_text(
    baseline: &FoldedStacks,
    current: &FoldedStacks,
    options: &DiffOptions,
) -> String {
    let diff = compute_diff(baseline, current);
    let mut out = String::new();

    push_line(&mut out, "# flambe diff");
    push_line(&mut out, "");
    push_line(
        &mut out,
        &format!(
            "baseline: {} ({} samples)",
            options.baseline.display(),
            diff.baseline_total
        ),
    );
    push_line(
        &mut out,
        &format!(
            "current: {} ({} samples)",
            options.current.display(),
            diff.current_total
        ),
    );
    push_line(&mut out, "");
    push_line(
        &mut out,
        "self_delta  incl_delta  self_base%  self_cur%  incl_base%  incl_cur%  function",
    );

    let mut shown = 0usize;
    for row in diff
        .rows
        .iter()
        .filter(|row| row.max_abs_delta() >= options.min_percent)
        .take(options.top)
    {
        push_line(
            &mut out,
            &format!(
                "{:+.2}%  {:+.2}%  {:.2}%  {:.2}%  {:.2}%  {:.2}%  {}",
                row.self_percent_delta,
                row.inclusive_percent_delta,
                row.baseline.self_percent,
                row.current.self_percent,
                row.baseline.inclusive_percent,
                row.current.inclusive_percent,
                row.name
            ),
        );
        shown += 1;
    }

    if shown == 0 {
        push_line(&mut out, "none");
    }
    out
}

pub fn write_diff(
    baseline: &FoldedStacks,
    current: &FoldedStacks,
    options: &DiffOptions,
) -> Result<()> {
    io::stdout()
        .write_all(render_diff(baseline, current, options).as_bytes())
        .context("unable to write diff output to stdout")
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::{
        cli::{DiffOptions, OutputFormat},
        folded::FoldedStacks,
    };

    use super::{compute_diff, render_diff};

    fn options() -> DiffOptions {
        DiffOptions {
            baseline: PathBuf::from("baseline.folded"),
            current: PathBuf::from("flambe.folded"),
            top: 30,
            min_percent: 0.5,
            format: OutputFormat::Text,
        }
    }

    #[test]
    fn normalizes_deltas_across_different_totals() {
        // hash: 30/50 = 60% self in baseline, 90/100 = 90% self in current.
        let baseline = FoldedStacks::from_folded_text("main;hash 30\nmain;other 20\n");
        let current = FoldedStacks::from_folded_text("main;hash 90\nmain;other 10\n");
        let diff = compute_diff(&baseline, &current);

        assert_eq!(diff.baseline_total, 50);
        assert_eq!(diff.current_total, 100);
        let hash = diff
            .rows
            .iter()
            .find(|row| row.name == "hash")
            .expect("hash row");
        assert!((hash.self_percent_delta - 30.0).abs() < 1e-9);
        assert!((hash.inclusive_percent_delta - 30.0).abs() < 1e-9);
    }

    #[test]
    fn symbols_missing_from_one_side_diff_against_zero() {
        let baseline = FoldedStacks::from_folded_text("main;gone 5\nmain;stays 5\n");
        let current = FoldedStacks::from_folded_text("main;fresh 5\nmain;stays 5\n");
        let diff = compute_diff(&baseline, &current);

        let gone = diff
            .rows
            .iter()
            .find(|row| row.name == "gone")
            .expect("gone row");
        assert!((gone.self_percent_delta - (-50.0)).abs() < 1e-9);
        assert_eq!(gone.current.self_samples, 0);

        let fresh = diff
            .rows
            .iter()
            .find(|row| row.name == "fresh")
            .expect("fresh row");
        assert!((fresh.self_percent_delta - 50.0).abs() < 1e-9);
        assert_eq!(fresh.baseline.self_samples, 0);
    }

    #[test]
    fn rows_sort_by_largest_absolute_delta() {
        let baseline = FoldedStacks::from_folded_text("main;big 10\nmain;small 40\n");
        let current = FoldedStacks::from_folded_text("main;big 40\nmain;small 35\n");
        let diff = compute_diff(&baseline, &current);

        let names = diff
            .rows
            .iter()
            .map(|row| row.name.as_str())
            .collect::<Vec<_>>();
        let big_pos = names.iter().position(|name| *name == "big").expect("big");
        let small_pos = names
            .iter()
            .position(|name| *name == "small")
            .expect("small");
        assert!(big_pos < small_pos);
    }

    #[test]
    fn renders_diff_table_with_filter_and_top() {
        let baseline = FoldedStacks::from_folded_text("main;hash 30\nmain;other 20\n");
        let current = FoldedStacks::from_folded_text("main;hash 90\nmain;other 10\n");
        let report = render_diff(&baseline, &current, &options());

        assert!(report.contains("# flambe diff"));
        assert!(report.contains("baseline: baseline.folded (50 samples)"));
        assert!(report.contains("current: flambe.folded (100 samples)"));
        assert!(report.contains("+30.00%  +30.00%  60.00%  90.00%  60.00%  90.00%  hash"));

        let strict = DiffOptions {
            min_percent: 99.0,
            ..options()
        };
        let report = render_diff(&baseline, &current, &strict);
        assert!(report.contains("none"));

        let top_one = DiffOptions {
            top: 1,
            min_percent: 0.0,
            ..options()
        };
        let report = render_diff(&baseline, &current, &top_one);
        let rows = report
            .lines()
            .filter(|line| line.contains('%') && !line.starts_with("self_delta"))
            .count();
        assert_eq!(rows, 1);
    }

    #[test]
    fn empty_profiles_do_not_panic() {
        let empty = FoldedStacks::from_folded_text("");
        let report = render_diff(&empty, &empty, &options());
        assert!(report.contains("none"));
    }
}
