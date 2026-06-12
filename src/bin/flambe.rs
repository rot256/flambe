use anyhow::{Result, anyhow};
use clap::{Args, Parser, Subcommand};
use flambe::{
    backend::{ProfilerBackend, default_backend},
    cli::{CaptureOptions, DiffOptions, QueryOptions, RenderOptions, SummaryOptions},
    folded::FoldedStacks,
    report::{write_diff, write_query, write_summary, write_text_flamegraph},
    workload::{Workload, WorkloadMetadata, WorkloadSource},
};

#[derive(Debug, Parser)]
#[clap(version, about = "Capture and explore text flamegraphs")]
struct Opt {
    #[clap(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Capture folded stacks from a command.
    Capture(CaptureCommand),

    /// Render the full text flamegraph from folded stacks.
    Render(RenderOptions),

    /// Render compact hotspot summary tables.
    Summary(SummaryOptions),

    /// Explore captured samples.
    Query(QueryOptions),

    /// Compare two folded-stack captures symbol by symbol.
    Diff(DiffOptions),
}

#[derive(Debug, Args)]
struct CaptureCommand {
    #[clap(flatten)]
    options: CaptureOptions,

    #[clap(last = true)]
    trailing_arguments: Vec<String>,
}

fn main() -> Result<()> {
    let opt = Opt::parse();
    match opt.command {
        Command::Capture(capture) => capture_command(capture),
        Command::Render(render) => render_command(render),
        Command::Summary(summary) => summary_command(summary),
        Command::Query(query) => query_command(query),
        Command::Diff(diff) => diff_command(diff),
    }
}

fn capture_command(capture: CaptureCommand) -> Result<()> {
    if capture.trailing_arguments.is_empty() {
        return Err(anyhow!("no workload given to capture"));
    }

    let command_display = Workload::command_for_display(&capture.trailing_arguments);
    let workload = Workload {
        command: capture.trailing_arguments,
        metadata: WorkloadMetadata {
            source: WorkloadSource::Command,
            command_display,
            cargo: None,
            warnings: Vec::new(),
        },
    };

    let backend = default_backend();
    let stacks = backend.profile(workload, &capture.options)?;
    stacks.write_to_path(&capture.options.output)?;
    println!(
        "writing folded stacks to {}",
        capture.options.output.display()
    );
    Ok(())
}

fn render_command(render: RenderOptions) -> Result<()> {
    let stacks = FoldedStacks::from_path(&render.input)?;
    write_text_flamegraph(&stacks, &render.output)?;
    println!("writing text flamegraph to {}", render.output.display());
    Ok(())
}

fn summary_command(summary: SummaryOptions) -> Result<()> {
    let stacks = FoldedStacks::from_path(&summary.input)?;
    write_summary(&stacks, &summary)
}

fn query_command(query: QueryOptions) -> Result<()> {
    let stacks = FoldedStacks::from_path(&query.input)?;
    write_query(&stacks, &query)
}

fn diff_command(diff: DiffOptions) -> Result<()> {
    let baseline = FoldedStacks::from_path(&diff.baseline)?;
    let current = FoldedStacks::from_path(&diff.current)?;
    write_diff(&baseline, &current, &diff)
}
