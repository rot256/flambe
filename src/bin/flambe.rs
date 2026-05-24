use anyhow::{Result, anyhow};
use clap::Parser;
use flambe::{
    backend::{ProfilerBackend, default_backend},
    cli::ProfileOptions,
    report::write_report,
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

    let command_display = Workload::command_for_display(&opt.trailing_arguments);
    let workload = Workload {
        command: opt.trailing_arguments,
        metadata: WorkloadMetadata {
            source: WorkloadSource::Command,
            command_display,
            cargo: None,
            warnings: Vec::new(),
        },
    };

    let backend = default_backend();
    let stacks = backend.profile(workload.clone(), &opt.profile)?;
    write_report(&stacks, &workload.metadata, &opt.profile)?;
    println!("writing report to {:?}", opt.profile.output);
    Ok(())
}
