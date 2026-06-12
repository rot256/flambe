use std::path::PathBuf;

use clap::{Args, Subcommand, ValueEnum};

pub const DEFAULT_FOLDED: &str = "flambe.folded";
pub const DEFAULT_TEXT_FLAMEGRAPH: &str = "flambe.txt";

#[derive(ValueEnum, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OutputFormat {
    #[default]
    Text,
    Json,
}

#[derive(Args, Debug, Clone)]
pub struct CaptureOptions {
    /// Folded-stack output path.
    #[clap(short, long, default_value = DEFAULT_FOLDED)]
    pub output: PathBuf,

    /// Maximum xctrace capture duration, such as 10s or 1m.
    #[clap(long)]
    pub time_limit: Option<String>,

    /// Sampling frequency in Hz.
    #[clap(short = 'F', long = "freq")]
    pub frequency: Option<u32>,

    /// Linux perf event to sample, such as cpu-clock or cycles.
    #[clap(long)]
    pub event: Option<String>,

    /// Disable inline expansion while running perf script.
    #[clap(long = "no-inline")]
    pub no_inline: bool,

    /// Keep raw profiler artifacts.
    #[clap(long)]
    pub keep_raw: bool,

    /// Print backend commands and resolved workload.
    #[clap(short, long)]
    pub verbose: bool,

    /// Run a command to filter folded stacks through stdin/stdout.
    #[clap(long)]
    pub post_process: Option<String>,
}

impl CaptureOptions {
    #[must_use]
    pub fn frequency(&self) -> u32 {
        self.frequency.unwrap_or(997)
    }
}

#[derive(Args, Debug, Clone)]
pub struct RenderOptions {
    /// Folded-stack input path.
    #[clap(short, long, default_value = DEFAULT_FOLDED)]
    pub input: PathBuf,

    /// Text flamegraph output path.
    #[clap(short, long, default_value = DEFAULT_TEXT_FLAMEGRAPH)]
    pub output: PathBuf,
}

#[derive(Args, Debug, Clone)]
pub struct SummaryOptions {
    /// Folded-stack input path.
    #[clap(short, long, default_value = DEFAULT_FOLDED)]
    pub input: PathBuf,

    /// Summary output path. Defaults to stdout.
    #[clap(short, long)]
    pub output: Option<PathBuf>,

    /// Number of rows in each top section.
    #[clap(long, default_value_t = 30)]
    pub top: usize,

    /// Number of folded stacks to include.
    #[clap(long, default_value_t = 50)]
    pub max_stacks: usize,

    /// Minimum percentage shown in top sections.
    #[clap(long, default_value_t = 0.5)]
    pub min_percent: f64,

    /// Output format.
    #[clap(long, value_enum, default_value_t = OutputFormat::default())]
    pub format: OutputFormat,
}

#[derive(Args, Debug, Clone)]
pub struct DiffOptions {
    /// Baseline folded-stack path.
    pub baseline: PathBuf,

    /// Current folded-stack path.
    #[clap(default_value = DEFAULT_FOLDED)]
    pub current: PathBuf,

    /// Number of rows to show.
    #[clap(long, default_value_t = 30)]
    pub top: usize,

    /// Minimum absolute percent-point delta shown.
    #[clap(long, default_value_t = 0.5)]
    pub min_percent: f64,

    /// Output format.
    #[clap(long, value_enum, default_value_t = OutputFormat::default())]
    pub format: OutputFormat,
}

#[derive(Args, Debug, Clone)]
pub struct QueryOptions {
    /// Folded-stack input path.
    #[clap(short, long, default_value = DEFAULT_FOLDED)]
    pub input: PathBuf,

    /// Output format.
    #[clap(long, value_enum, global = true, default_value_t = OutputFormat::default())]
    pub format: OutputFormat,

    #[clap(subcommand)]
    pub command: QueryCommand,
}

#[derive(Subcommand, Debug, Clone)]
pub enum QueryCommand {
    /// Show inclusive and self time for matching functions.
    Time(TimeQuery),

    /// Show subtree(s) rooted at matching functions or paths.
    Tree(TreeQuery),

    /// Show exact folded-stack paths containing a match.
    Paths(PathsQuery),

    /// Show time per function across the whole profile.
    Functions(FunctionsQuery),
}

#[derive(Args, Debug, Clone)]
pub struct TimeQuery {
    /// Function substring to match.
    #[clap(long)]
    pub symbol: String,

    /// Match function names exactly.
    #[clap(long)]
    pub exact: bool,
}

#[derive(Args, Debug, Clone)]
pub struct TreeQuery {
    /// Function or call-path substring to use as the subtree root.
    #[clap(long = "from")]
    pub root: String,

    /// Match function names or call paths exactly.
    #[clap(long)]
    pub exact: bool,
}

#[derive(Args, Debug, Clone)]
pub struct PathsQuery {
    /// Function substring that must appear in the stack.
    #[clap(long)]
    pub containing: String,

    /// Match function names exactly.
    #[clap(long)]
    pub exact: bool,
}

#[derive(Args, Debug, Clone)]
pub struct FunctionsQuery {
    /// Number of functions to show.
    #[clap(long, default_value_t = 30)]
    pub top: usize,

    /// Minimum inclusive percentage shown.
    #[clap(long, default_value_t = 0.5)]
    pub min_percent: f64,
}
