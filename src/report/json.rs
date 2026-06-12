use serde::Serialize;

use crate::{
    cli::{DiffOptions, QueryCommand, QueryOptions, SummaryOptions},
    folded::FoldedStacks,
    report::{
        diff::compute_diff,
        model::{
            CallTreeNode, ProfileModel, matches_text, matching_function_totals, percent,
            self_by_name, sort_frame_totals,
        },
        query::collect_matching_nodes,
        render::{model_warnings, self_frame_totals},
    },
};

pub(crate) const SCHEMA_VERSION: u32 = 1;

/// Round to two decimals so serialized percents are stable and free of
/// float noise like 60.000000000000004.
fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn to_json_string(value: &impl Serialize) -> String {
    let mut out = serde_json::to_string_pretty(value)
        .expect("report JSON structs serialize without fallible types");
    out.push('\n');
    out
}

#[derive(Serialize)]
struct FrameEntryJson {
    name: String,
    samples: u64,
    percent: f64,
}

#[derive(Serialize)]
struct StackJson {
    samples: u64,
    percent: f64,
    frames: Vec<String>,
}

#[derive(Serialize)]
struct RawStackJson {
    samples: u64,
    frames: Vec<String>,
}

#[derive(Serialize)]
struct SummaryJson {
    schema_version: u32,
    total_samples: u64,
    unique_stacks: usize,
    max_stack_depth: usize,
    unknown_frame_occurrences: usize,
    warnings: Vec<&'static str>,
    top_self_frames: Vec<FrameEntryJson>,
    top_inclusive_frames: Vec<FrameEntryJson>,
    top_stacks: Vec<StackJson>,
    stacks: Vec<RawStackJson>,
    truncated_stacks: usize,
}

pub(crate) fn render_summary_json(stacks: &FoldedStacks, options: &SummaryOptions) -> String {
    let model = ProfileModel::from_stacks(stacks);
    let total = model.total_samples;

    let top_frames = |frames: &[crate::report::model::FrameTotal], self_metric: bool| {
        frames
            .iter()
            .map(|frame| {
                let samples = if self_metric {
                    frame.self_samples
                } else {
                    frame.inclusive_samples
                };
                (frame.name.clone(), samples)
            })
            .filter(|(_, samples)| percent(*samples, total) >= options.min_percent)
            .take(options.top)
            .map(|(name, samples)| FrameEntryJson {
                name,
                samples,
                percent: round2(percent(samples, total)),
            })
            .collect::<Vec<_>>()
    };

    let summary = SummaryJson {
        schema_version: SCHEMA_VERSION,
        total_samples: total,
        unique_stacks: model.unique_stacks,
        max_stack_depth: model.max_depth,
        unknown_frame_occurrences: model.unknown_frames,
        warnings: model_warnings(&model),
        top_self_frames: top_frames(&self_frame_totals(&model), true),
        top_inclusive_frames: top_frames(&model.inclusive_frames, false),
        top_stacks: model
            .sorted_stacks
            .iter()
            .filter(|stack| percent(stack.samples, total) >= options.min_percent)
            .take(options.top)
            .map(|stack| StackJson {
                samples: stack.samples,
                percent: round2(percent(stack.samples, total)),
                frames: stack.frames.clone(),
            })
            .collect(),
        stacks: model
            .sorted_stacks
            .iter()
            .take(options.max_stacks)
            .map(|stack| RawStackJson {
                samples: stack.samples,
                frames: stack.frames.clone(),
            })
            .collect(),
        truncated_stacks: model.sorted_stacks.len().saturating_sub(options.max_stacks),
    };
    to_json_string(&summary)
}

#[derive(Serialize)]
struct FunctionJson {
    name: String,
    inclusive_samples: u64,
    inclusive_percent: f64,
    self_samples: u64,
    self_percent: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    paths: Option<usize>,
}

#[derive(Serialize)]
struct FunctionsJson {
    schema_version: u32,
    total_samples: u64,
    functions: Vec<FunctionJson>,
}

#[derive(Serialize)]
struct PathsJson {
    schema_version: u32,
    total_samples: u64,
    paths: Vec<StackJson>,
}

#[derive(Serialize)]
struct TreeNodeJson {
    frame: String,
    samples: u64,
    percent: f64,
    self_samples: u64,
    self_percent: f64,
    children: Vec<TreeNodeJson>,
}

#[derive(Serialize)]
struct TreeMatchJson {
    path: Vec<String>,
    tree: TreeNodeJson,
}

#[derive(Serialize)]
struct TreeJson {
    schema_version: u32,
    total_samples: u64,
    matches: Vec<TreeMatchJson>,
}

pub(crate) fn render_query_json(stacks: &FoldedStacks, options: &QueryOptions) -> String {
    let model = ProfileModel::from_stacks(stacks);
    let total = model.total_samples;

    match &options.command {
        QueryCommand::Time(query) => {
            let mut matches = matching_function_totals(stacks, &query.symbol, query.exact);
            sort_frame_totals(&mut matches);
            let functions = matches
                .into_iter()
                .map(|frame| FunctionJson {
                    inclusive_percent: round2(percent(frame.inclusive_samples, total)),
                    self_percent: round2(percent(frame.self_samples, total)),
                    inclusive_samples: frame.inclusive_samples,
                    self_samples: frame.self_samples,
                    paths: Some(frame.path_count),
                    name: frame.name,
                })
                .collect();
            to_json_string(&FunctionsJson {
                schema_version: SCHEMA_VERSION,
                total_samples: total,
                functions,
            })
        }
        QueryCommand::Functions(query) => {
            let self_by_name = self_by_name(&model);
            let mut functions = model
                .inclusive_frames
                .iter()
                .map(|frame| crate::report::model::FrameTotal {
                    name: frame.name.clone(),
                    inclusive_samples: frame.inclusive_samples,
                    self_samples: self_by_name.get(&frame.name).copied().unwrap_or_default(),
                    path_count: 0,
                })
                .collect::<Vec<_>>();
            sort_frame_totals(&mut functions);
            let functions = functions
                .into_iter()
                .filter(|frame| percent(frame.inclusive_samples, total) >= query.min_percent)
                .take(query.top)
                .map(|frame| FunctionJson {
                    inclusive_percent: round2(percent(frame.inclusive_samples, total)),
                    self_percent: round2(percent(frame.self_samples, total)),
                    inclusive_samples: frame.inclusive_samples,
                    self_samples: frame.self_samples,
                    paths: None,
                    name: frame.name,
                })
                .collect();
            to_json_string(&FunctionsJson {
                schema_version: SCHEMA_VERSION,
                total_samples: total,
                functions,
            })
        }
        QueryCommand::Paths(query) => {
            let paths = model
                .sorted_stacks
                .iter()
                .filter(|stack| {
                    stack
                        .frames
                        .iter()
                        .any(|frame| matches_text(frame, &query.containing, query.exact))
                })
                .map(|stack| StackJson {
                    samples: stack.samples,
                    percent: round2(percent(stack.samples, total)),
                    frames: stack.frames.clone(),
                })
                .collect();
            to_json_string(&PathsJson {
                schema_version: SCHEMA_VERSION,
                total_samples: total,
                paths,
            })
        }
        QueryCommand::Tree(query) => {
            let mut matches = Vec::new();
            let pattern = query.root.replace(';', " -> ");
            let match_path = pattern.contains("->");
            collect_matching_nodes(
                &model.root,
                &mut Vec::new(),
                &pattern,
                query.exact,
                match_path,
                &mut matches,
            );
            let matches = matches
                .into_iter()
                .filter_map(|(path, node)| {
                    tree_to_json(node, total).map(|tree| TreeMatchJson { path, tree })
                })
                .collect();
            to_json_string(&TreeJson {
                schema_version: SCHEMA_VERSION,
                total_samples: total,
                matches,
            })
        }
    }
}

/// Returns `None` only for the synthetic root node, which has no frame.
fn tree_to_json(node: &CallTreeNode, total: u64) -> Option<TreeNodeJson> {
    let frame = node.frame.clone()?;
    Some(TreeNodeJson {
        frame,
        samples: node.samples,
        percent: round2(percent(node.samples, total)),
        self_samples: node.self_samples,
        self_percent: round2(percent(node.self_samples, total)),
        children: node
            .sorted_children()
            .into_iter()
            .filter_map(|child| tree_to_json(child, total))
            .collect(),
    })
}

#[derive(Serialize)]
struct DiffSideJson {
    path: String,
    total_samples: u64,
}

#[derive(Serialize)]
struct DiffStatJson {
    self_samples: u64,
    self_percent: f64,
    inclusive_samples: u64,
    inclusive_percent: f64,
}

#[derive(Serialize)]
struct DiffRowJson {
    name: String,
    baseline: DiffStatJson,
    current: DiffStatJson,
    self_percent_delta: f64,
    inclusive_percent_delta: f64,
}

#[derive(Serialize)]
struct DiffJson {
    schema_version: u32,
    baseline: DiffSideJson,
    current: DiffSideJson,
    rows: Vec<DiffRowJson>,
}

impl From<crate::report::diff::FrameStat> for DiffStatJson {
    fn from(stat: crate::report::diff::FrameStat) -> Self {
        Self {
            self_samples: stat.self_samples,
            self_percent: round2(stat.self_percent),
            inclusive_samples: stat.inclusive_samples,
            inclusive_percent: round2(stat.inclusive_percent),
        }
    }
}

pub(crate) fn render_diff_json(
    baseline: &FoldedStacks,
    current: &FoldedStacks,
    options: &DiffOptions,
) -> String {
    let diff = compute_diff(baseline, current);
    let rows = diff
        .rows
        .iter()
        .filter(|row| row.max_abs_delta() >= options.min_percent)
        .take(options.top)
        .map(|row| DiffRowJson {
            name: row.name.clone(),
            baseline: row.baseline.into(),
            current: row.current.into(),
            self_percent_delta: round2(row.self_percent_delta),
            inclusive_percent_delta: round2(row.inclusive_percent_delta),
        })
        .collect();
    to_json_string(&DiffJson {
        schema_version: SCHEMA_VERSION,
        baseline: DiffSideJson {
            path: options.baseline.display().to_string(),
            total_samples: diff.baseline_total,
        },
        current: DiffSideJson {
            path: options.current.display().to_string(),
            total_samples: diff.current_total,
        },
        rows,
    })
}

#[cfg(test)]
// Indexing into serde_json::Value is the idiomatic way to assert on JSON in
// tests; an out-of-bounds panic is a test failure.
#[allow(clippy::indexing_slicing)]
mod tests {
    use std::path::PathBuf;

    use serde_json::Value;

    use crate::{
        cli::{
            DiffOptions, FunctionsQuery, OutputFormat, QueryCommand, QueryOptions, SummaryOptions,
            TreeQuery,
        },
        folded::FoldedStacks,
        report::{render_diff, render_query, render_summary},
    };

    fn stacks() -> FoldedStacks {
        FoldedStacks::from_folded_text("main;parse;hash 30\nmain;parse;alloc 10\nmain;write 10\n")
    }

    #[test]
    fn summary_json_is_well_formed() {
        let options = SummaryOptions {
            input: PathBuf::from("flambe.folded"),
            output: None,
            top: 3,
            max_stacks: 2,
            min_percent: 1.0,
            format: OutputFormat::Json,
        };
        let report = render_summary(&stacks(), &options);
        let value: Value = serde_json::from_str(&report).expect("valid JSON");

        assert_eq!(value["schema_version"], 1);
        assert_eq!(value["total_samples"], 50);
        assert_eq!(value["unique_stacks"], 3);
        assert_eq!(value["top_self_frames"][0]["name"], "hash");
        assert_eq!(value["top_self_frames"][0]["percent"], 60.0);
        assert_eq!(value["top_inclusive_frames"][0]["name"], "main");
        assert_eq!(value["stacks"].as_array().expect("stacks").len(), 2);
        assert_eq!(value["truncated_stacks"], 1);
    }

    #[test]
    fn functions_query_json_respects_top() {
        let query = QueryOptions {
            input: PathBuf::from("flambe.folded"),
            format: OutputFormat::Json,
            command: QueryCommand::Functions(FunctionsQuery {
                top: 2,
                min_percent: 0.0,
            }),
        };
        let report = render_query(&stacks(), &query);
        let value: Value = serde_json::from_str(&report).expect("valid JSON");

        let functions = value["functions"].as_array().expect("functions");
        assert_eq!(functions.len(), 2);
        assert_eq!(functions[0]["name"], "main");
        assert_eq!(functions[0]["inclusive_percent"], 100.0);
    }

    #[test]
    fn tree_query_json_nests_children() {
        let query = QueryOptions {
            input: PathBuf::from("flambe.folded"),
            format: OutputFormat::Json,
            command: QueryCommand::Tree(TreeQuery {
                root: "parse".to_string(),
                exact: false,
            }),
        };
        let report = render_query(&stacks(), &query);
        let value: Value = serde_json::from_str(&report).expect("valid JSON");

        let tree = &value["matches"][0]["tree"];
        assert_eq!(tree["frame"], "parse");
        assert_eq!(tree["samples"], 40);
        assert_eq!(tree["children"][0]["frame"], "hash");
    }

    #[test]
    fn diff_json_reports_deltas() {
        let baseline = FoldedStacks::from_folded_text("main;hash 30\nmain;other 20\n");
        let current = FoldedStacks::from_folded_text("main;hash 90\nmain;other 10\n");
        let options = DiffOptions {
            baseline: PathBuf::from("baseline.folded"),
            current: PathBuf::from("flambe.folded"),
            top: 30,
            min_percent: 0.5,
            format: OutputFormat::Json,
        };
        let report = render_diff(&baseline, &current, &options);
        let value: Value = serde_json::from_str(&report).expect("valid JSON");

        assert_eq!(value["schema_version"], 1);
        assert_eq!(value["baseline"]["total_samples"], 50);
        assert_eq!(value["current"]["total_samples"], 100);
        let hash = value["rows"]
            .as_array()
            .expect("rows")
            .iter()
            .find(|row| row["name"] == "hash")
            .expect("hash row");
        assert_eq!(hash["self_percent_delta"], 30.0);
    }
}
