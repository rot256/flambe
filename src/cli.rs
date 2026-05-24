use std::path::PathBuf;

use clap::Args;

#[derive(Args, Debug, Clone)]
pub struct ProfileOptions {
    /// Output report path.
    #[clap(short, long, default_value = "flambe.txt")]
    pub output: PathBuf,

    /// Number of rows in each top section.
    #[clap(long, default_value_t = 30)]
    pub top: usize,

    /// Number of raw folded stacks to include.
    #[clap(long, default_value_t = 50)]
    pub max_stacks: usize,

    /// Minimum percentage shown in top sections.
    #[clap(long, default_value_t = 0.5)]
    pub min_percent: f64,

    /// Maximum xctrace capture duration, such as 10s or 1m.
    #[clap(long)]
    pub time_limit: Option<String>,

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
