use anyhow::Result;
use clap::Parser;
use flambe::cargo_cmd::{CargoOptions, resolve_workload};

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

    anyhow::bail!("profiling backend is not wired yet")
}
