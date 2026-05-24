use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Write as _},
    path::Path,
};

use anyhow::{Context, Result};

use crate::{
    cli::{
        FunctionsQuery, PathsQuery, QueryCommand, QueryOptions, SummaryOptions, TimeQuery,
        TreeQuery,
    },
    folded::{FoldedStack, FoldedStacks},
};

#[derive(Debug)]
struct ProfileModel {
    total_samples: u64,
    unique_stacks: usize,
    max_depth: usize,
    unknown_frames: usize,
    root: CallTreeNode,
    self_frames: Vec<FrameTotal>,
    inclusive_frames: Vec<FrameTotal>,
    sorted_stacks: Vec<FoldedStack>,
}

impl ProfileModel {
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

        let mut root = CallTreeNode::root();
        let mut self_frames = BTreeMap::<String, u64>::new();
        let mut inclusive_frames = BTreeMap::<String, u64>::new();

        for stack in &stacks.stacks {
            root.add_stack(stack);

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
            root,
            self_frames: sorted_frame_totals(self_frames),
            inclusive_frames: sorted_frame_totals(inclusive_frames),
            sorted_stacks,
        }
    }
}

#[derive(Debug, Clone)]
struct CallTreeNode {
    frame: Option<String>,
    samples: u64,
    self_samples: u64,
    children: BTreeMap<String, CallTreeNode>,
}

impl CallTreeNode {
    fn root() -> Self {
        Self {
            frame: None,
            samples: 0,
            self_samples: 0,
            children: BTreeMap::new(),
        }
    }

    fn child(frame: String) -> Self {
        Self {
            frame: Some(frame),
            samples: 0,
            self_samples: 0,
            children: BTreeMap::new(),
        }
    }

    fn add_stack(&mut self, stack: &FoldedStack) {
        self.samples += stack.samples;
        let mut node = self;
        for frame in &stack.frames {
            node = node
                .children
                .entry(frame.clone())
                .or_insert_with(|| Self::child(frame.clone()));
            node.samples += stack.samples;
        }
        node.self_samples += stack.samples;
    }

    fn sorted_children(&self) -> Vec<&CallTreeNode> {
        let mut children = self.children.values().collect::<Vec<_>>();
        children.sort_by(|left, right| {
            right
                .samples
                .cmp(&left.samples)
                .then_with(|| left.frame.cmp(&right.frame))
        });
        children
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FrameTotal {
    name: String,
    inclusive_samples: u64,
    self_samples: u64,
    path_count: usize,
}

fn sorted_frame_totals(frames: BTreeMap<String, u64>) -> Vec<FrameTotal> {
    let mut totals = frames
        .into_iter()
        .map(|(name, inclusive_samples)| FrameTotal {
            name,
            inclusive_samples,
            self_samples: 0,
            path_count: 0,
        })
        .collect::<Vec<_>>();
    sort_frame_totals(&mut totals);
    totals
}

fn sort_frame_totals(totals: &mut [FrameTotal]) {
    totals.sort_by(|left, right| {
        right
            .inclusive_samples
            .cmp(&left.inclusive_samples)
            .then_with(|| right.self_samples.cmp(&left.self_samples))
            .then_with(|| left.name.cmp(&right.name))
    });
}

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

#[must_use]
pub fn render_query(stacks: &FoldedStacks, options: &QueryOptions) -> String {
    match &options.command {
        QueryCommand::Time(query) => render_time_query(stacks, query),
        QueryCommand::Tree(query) => render_tree_query(stacks, query),
        QueryCommand::Paths(query) => render_paths_query(stacks, query),
        QueryCommand::Functions(query) => render_functions_query(stacks, query),
    }
}

pub fn write_query(stacks: &FoldedStacks, options: &QueryOptions) -> Result<()> {
    io::stdout()
        .write_all(render_query(stacks, options).as_bytes())
        .context("unable to write query output to stdout")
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
    let mut warnings = Vec::new();
    if model.total_samples < 20 {
        warnings.push("low sample count; profile may be too short to rank hot paths reliably");
    }
    if model.unknown_frames > 0 {
        warnings.push("unknown frames were present; symbolication may be incomplete");
    }

    if warnings.is_empty() {
        return;
    }

    push_line(out, "## Warnings");
    for warning in warnings {
        push_line(out, &format!("- {warning}"));
    }
    push_line(out, "");
}

fn push_tree_node(out: &mut String, node: &CallTreeNode, total_samples: u64, depth: usize) {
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

fn self_frame_totals(model: &ProfileModel) -> Vec<FrameTotal> {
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

fn render_time_query(stacks: &FoldedStacks, query: &TimeQuery) -> String {
    let model = ProfileModel::from_stacks(stacks);
    let mut matches = matching_function_totals(stacks, &query.symbol, query.exact);
    sort_frame_totals(&mut matches);

    let mut out = String::new();
    push_line(&mut out, "function time");
    push_line(
        &mut out,
        "inclusive  inclusive_percent  self  self_percent  paths  function",
    );
    for frame in matches {
        push_line(
            &mut out,
            &format!(
                "{}  {:.2}%  {}  {:.2}%  {}  {}",
                frame.inclusive_samples,
                percent(frame.inclusive_samples, model.total_samples),
                frame.self_samples,
                percent(frame.self_samples, model.total_samples),
                frame.path_count,
                frame.name
            ),
        );
    }
    if out.lines().count() == 2 {
        push_line(&mut out, "none");
    }
    out
}

fn render_tree_query(stacks: &FoldedStacks, query: &TreeQuery) -> String {
    let model = ProfileModel::from_stacks(stacks);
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

    let mut out = String::new();
    if matches.is_empty() {
        push_line(&mut out, "none");
        return out;
    }

    for (path, node) in matches {
        push_line(&mut out, &format!("path: {}", path.join(" -> ")));
        push_line(&mut out, "samples  percent  self  self_percent  frame");
        push_tree_node(&mut out, node, model.total_samples, 0);
        push_line(&mut out, "");
    }
    out
}

fn render_paths_query(stacks: &FoldedStacks, query: &PathsQuery) -> String {
    let model = ProfileModel::from_stacks(stacks);
    let mut out = String::new();
    push_line(&mut out, "samples  percent  stack");

    let mut count = 0usize;
    for stack in model.sorted_stacks.iter().filter(|stack| {
        stack
            .frames
            .iter()
            .any(|frame| matches_text(frame, &query.containing, query.exact))
    }) {
        push_line(
            &mut out,
            &format!(
                "{}  {:.2}%  {}",
                stack.samples,
                percent(stack.samples, model.total_samples),
                stack.frames.join(" -> ")
            ),
        );
        count += 1;
    }

    if count == 0 {
        push_line(&mut out, "none");
    }
    out
}

fn render_functions_query(stacks: &FoldedStacks, query: &FunctionsQuery) -> String {
    let model = ProfileModel::from_stacks(stacks);
    let self_by_name = self_by_name(&model);
    let mut functions = model
        .inclusive_frames
        .iter()
        .map(|frame| FrameTotal {
            name: frame.name.clone(),
            inclusive_samples: frame.inclusive_samples,
            self_samples: self_by_name.get(&frame.name).copied().unwrap_or_default(),
            path_count: 0,
        })
        .collect::<Vec<_>>();
    sort_frame_totals(&mut functions);

    let mut out = String::new();
    push_line(
        &mut out,
        "rank  inclusive  inclusive_percent  self  self_percent  function",
    );
    let mut rank = 1usize;
    for frame in functions
        .iter()
        .filter(|frame| percent(frame.inclusive_samples, model.total_samples) >= query.min_percent)
        .take(query.top)
    {
        push_line(
            &mut out,
            &format!(
                "{rank}  {}  {:.2}%  {}  {:.2}%  {}",
                frame.inclusive_samples,
                percent(frame.inclusive_samples, model.total_samples),
                frame.self_samples,
                percent(frame.self_samples, model.total_samples),
                frame.name
            ),
        );
        rank += 1;
    }
    if rank == 1 {
        push_line(&mut out, "none");
    }
    out
}

fn matching_function_totals(stacks: &FoldedStacks, pattern: &str, exact: bool) -> Vec<FrameTotal> {
    let mut inclusive = BTreeMap::<String, u64>::new();
    let mut self_samples = BTreeMap::<String, u64>::new();
    let mut path_counts = BTreeMap::<String, usize>::new();

    for stack in &stacks.stacks {
        let matching_frames = stack
            .frames
            .iter()
            .filter(|frame| matches_text(frame, pattern, exact))
            .collect::<BTreeSet<_>>();
        for frame in matching_frames {
            *inclusive.entry(frame.clone()).or_default() += stack.samples;
            *path_counts.entry(frame.clone()).or_default() += 1;
        }

        if let Some(leaf) = stack.frames.last()
            && matches_text(leaf, pattern, exact)
        {
            *self_samples.entry(leaf.clone()).or_default() += stack.samples;
        }
    }

    inclusive
        .into_iter()
        .map(|(name, inclusive_samples)| FrameTotal {
            self_samples: self_samples.get(&name).copied().unwrap_or_default(),
            path_count: path_counts.get(&name).copied().unwrap_or_default(),
            name,
            inclusive_samples,
        })
        .collect()
}

fn collect_matching_nodes<'a>(
    node: &'a CallTreeNode,
    path: &mut Vec<String>,
    pattern: &str,
    exact: bool,
    match_path: bool,
    matches: &mut Vec<(Vec<String>, &'a CallTreeNode)>,
) {
    if let Some(frame) = &node.frame {
        path.push(frame.clone());
        let joined = path.join(" -> ");
        if matches_text(frame, pattern, exact)
            || (match_path && matches_text(&joined, pattern, exact))
        {
            matches.push((path.clone(), node));
        }
    }

    for child in node.sorted_children() {
        collect_matching_nodes(child, path, pattern, exact, match_path, matches);
    }

    if node.frame.is_some() {
        path.pop();
    }
}

fn self_by_name(model: &ProfileModel) -> BTreeMap<String, u64> {
    model
        .self_frames
        .iter()
        .map(|frame| (frame.name.clone(), frame.inclusive_samples))
        .collect()
}

fn matches_text(value: &str, pattern: &str, exact: bool) -> bool {
    if exact {
        value == pattern
    } else {
        value.contains(pattern)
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

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::{
        cli::{
            FunctionsQuery, PathsQuery, QueryCommand, QueryOptions, SummaryOptions, TimeQuery,
            TreeQuery,
        },
        folded::FoldedStacks,
        report::{render_query, render_summary, render_text_flamegraph},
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
    fn query_functions_reports_time_per_function() {
        let query = QueryOptions {
            input: PathBuf::from("flambe.folded"),
            command: QueryCommand::Functions(FunctionsQuery {
                top: 10,
                min_percent: 0.0,
            }),
        };
        let report = render_query(&stacks(), &query);

        assert!(
            report.contains("rank  inclusive  inclusive_percent  self  self_percent  function")
        );
        assert!(report.contains("1  50  100.00%  0  0.00%  main"));
        assert!(report.contains("2  40  80.00%  0  0.00%  parse"));
        assert!(report.contains("3  30  60.00%  30  60.00%  hash"));
    }

    #[test]
    fn query_time_reports_matching_symbol() {
        let query = QueryOptions {
            input: PathBuf::from("flambe.folded"),
            command: QueryCommand::Time(TimeQuery {
                symbol: "parse".to_string(),
                exact: true,
            }),
        };
        let report = render_query(&stacks(), &query);

        assert!(report.contains("40  80.00%  0  0.00%  2  parse"));
    }

    #[test]
    fn query_tree_reports_matching_subtree() {
        let query = QueryOptions {
            input: PathBuf::from("flambe.folded"),
            command: QueryCommand::Tree(TreeQuery {
                root: "parse".to_string(),
                exact: false,
            }),
        };
        let report = render_query(&stacks(), &query);

        assert!(report.contains("path: main -> parse"));
        assert!(report.contains("40  80.00%  0  0.00%  parse"));
        assert!(report.contains("  30  60.00%  30  60.00%  hash"));
        assert_eq!(report.matches("path:").count(), 1);
    }

    #[test]
    fn query_paths_reports_matching_stacks() {
        let query = QueryOptions {
            input: PathBuf::from("flambe.folded"),
            command: QueryCommand::Paths(PathsQuery {
                containing: "parse".to_string(),
                exact: true,
            }),
        };
        let report = render_query(&stacks(), &query);

        assert!(report.contains("30  60.00%  main -> parse -> hash"));
        assert!(report.contains("10  20.00%  main -> parse -> alloc"));
        assert!(!report.contains("main -> write"));
    }

    #[test]
    fn warns_on_low_samples_and_unknown_frames() {
        let stacks = FoldedStacks::from_folded_text("main;?? 1\n");
        let report = render_text_flamegraph(&stacks);

        assert!(report.contains("low sample count"));
        assert!(report.contains("unknown frames were present"));
    }
}
