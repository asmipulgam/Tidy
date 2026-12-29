use std::path::PathBuf;

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};

/// Tidy: organize a messy folder safely.
#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List files and exact duplicates (no AI, no changes)
    Scan { folder: PathBuf },
    /// Propose a cleanup plan
    Plan {
        folder: PathBuf,
        /// Stop when the run costs about this much, in dollars
        #[arg(long, default_value_t = 0.10)]
        max_cost: f64,
    },
    /// Apply the plan after you approve it
    Apply {
        folder: PathBuf,
        /// Skip the approval prompt (for scripted test runs)
        #[arg(long)]
        yes: bool,
    },
    /// Reverse the last run, or a chosen run
    Undo {
        folder: PathBuf,
        /// ID of the run to reverse
        #[arg(long)]
        run_id: Option<String>,
    },
    /// Measure how well Tidy organizes a test folder
    Eval,
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Scan { folder } => tidy::scan::run(&folder),
        Command::Plan { folder, max_cost } => tidy::agent::run(&folder, max_cost),
        Command::Apply { folder, yes } => tidy::tools::apply_plan::run(&folder, yes),
        Command::Undo { folder, run_id } => tidy::journal::undo::run(&folder, run_id.as_deref()),
        Command::Eval => bail!("`tidy eval` is not built yet"),
    }
}
