use std::io::{self, Write as _};

use anyhow::{Context, Result};

use crate::{
    cli::{
        FunctionsQuery, OutputFormat, PathsQuery, QueryCommand, QueryOptions, TimeQuery, TreeQuery,
    },
    folded::FoldedStacks,
    report::{
        json::render_query_json,
        model::{
            CallTreeNode, FrameTotal, ProfileModel, matches_text, matching_function_totals,
            percent, self_by_name, sort_frame_totals,
        },
        render::{push_line, push_tree_node},
    },
};

#[must_use]
pub fn render_query(stacks: &FoldedStacks, options: &QueryOptions) -> String {
    match options.format {
        OutputFormat::Text => render_query_text(stacks, options),
        OutputFormat::Json => render_query_json(stacks, options),
    }
}

fn render_query_text(stacks: &FoldedStacks, options: &QueryOptions) -> String {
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

pub(crate) fn collect_matching_nodes<'a>(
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

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::{
        cli::{
            FunctionsQuery, OutputFormat, PathsQuery, QueryCommand, QueryOptions, TimeQuery,
            TreeQuery,
        },
        folded::FoldedStacks,
        report::render_query,
    };

    fn stacks() -> FoldedStacks {
        FoldedStacks::from_folded_text("main;parse;hash 30\nmain;parse;alloc 10\nmain;write 10\n")
    }

    #[test]
    fn query_functions_reports_time_per_function() {
        let query = QueryOptions {
            input: PathBuf::from("flambe.folded"),
            format: OutputFormat::Text,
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
            format: OutputFormat::Text,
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
            format: OutputFormat::Text,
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
            format: OutputFormat::Text,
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
}
