use anyhow::{Result, anyhow};
use clap::Parser;
use flambe::{
    cli::ProfileOptions,
    workload::{Workload, WorkloadMetadata, WorkloadSource},
};

#[derive(Debug, Parser)]
#[clap(
    version,
    about = "Generate text profiler reports for agents and humans"
)]
struct Opt {
    #[clap(flatten)]
    profile: ProfileOptions,

    #[clap(last = true)]
    trailing_arguments: Vec<String>,
}

fn main() -> Result<()> {
    let opt = Opt::parse();
    if opt.trailing_arguments.is_empty() {
        return Err(anyhow!("no workload given to profile"));
    }

    let command_display = opt.trailing_arguments.join(" ");
    let _workload = Workload {
        command: opt.trailing_arguments,
        metadata: WorkloadMetadata {
            source: WorkloadSource::Command,
            command_display,
            cargo: None,
            warnings: Vec::new(),
        },
    };

    Err(anyhow!("standalone profiling is not wired yet"))
}
