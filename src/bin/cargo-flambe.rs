use anyhow::Result;
use clap::Parser;
use flambe::{
    backend::{ProfilerBackend, default_backend},
    cargo_cmd::{CargoOptions, resolve_workload},
    report::write_report,
};

#[derive(Debug, Parser)]
#[clap(bin_name = "cargo")]
enum Cli {
    /// Generate text profiler reports for agents and humans.
    #[clap(version)]
    Flambe(CargoOptions),
}

fn main() -> Result<()> {
    let Cli::Flambe(mut opt) = Cli::parse();
    let workload = resolve_workload(&mut opt)?;
    if opt.profile_options.verbose {
        eprintln!("workload: {:?}", workload.command);
    }

    let backend = default_backend();
    let stacks = backend.profile(workload.clone(), &opt.profile_options)?;
    write_report(&stacks, &workload.metadata, &opt.profile_options)?;
    println!("writing report to {:?}", opt.profile_options.output);
    Ok(())
}
