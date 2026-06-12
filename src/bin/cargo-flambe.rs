use anyhow::Result;
use clap::{Parser, Subcommand};
use flambe::{
    backend::{ProfilerBackend, default_backend},
    cargo_cmd::{CargoOptions, resolve_workload},
};

#[derive(Debug, Parser)]
#[clap(bin_name = "cargo")]
enum Cli {
    /// Capture and explore text flamegraphs.
    #[clap(version)]
    Flambe(CargoCli),
}

#[derive(Debug, Parser)]
struct CargoCli {
    #[clap(subcommand)]
    command: CargoCommand,
}

#[derive(Debug, Subcommand)]
enum CargoCommand {
    /// Build a Cargo target and capture folded stacks.
    Capture(CargoOptions),
}

fn main() -> Result<()> {
    let Cli::Flambe(opt) = Cli::parse();
    match opt.command {
        CargoCommand::Capture(mut capture) => {
            let workload = resolve_workload(&mut capture)?;
            if capture.capture_options.verbose {
                eprintln!("workload: {:?}", workload.command);
            }

            let backend = default_backend();
            let stacks = backend.profile(workload, &capture.capture_options)?;
            stacks.write_to_path(&capture.capture_options.output)?;
            println!(
                "writing folded stacks to {}",
                capture.capture_options.output.display()
            );
        }
    }
    Ok(())
}
