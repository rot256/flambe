use anyhow::Result;
use clap::Parser;

#[derive(Debug, Parser)]
#[clap(bin_name = "cargo")]
enum Cli {
    /// Generate text profiler reports for agents and humans.
    #[clap(version)]
    Flambe,
}

fn main() -> Result<()> {
    let Cli::Flambe = Cli::parse();
    anyhow::bail!("cargo workload profiling is not wired yet")
}
