use anyhow::Result;
use clap::{Parser, Subcommand};

mod commands;

#[derive(Parser)]
#[command(name = "diffy-duck", version, about = "Row-level diffing and merging for DuckDB files")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Compare two DuckDB databases row by row.
    Diff(commands::diff::DiffArgs),

    /// Three-way diff between an ancestor and two diverged databases.
    Diff3(commands::diff3::Diff3Args),

    /// Merge changes from one DuckDB database into another.
    Merge(commands::merge::MergeArgs),

    /// Three-way merge: apply non-conflicting changes from both sides onto ancestor.
    Merge3(commands::merge3::Merge3Args),

    /// Inspect the schema of a DuckDB database.
    Schema(commands::schema::SchemaArgs),
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    match &cli.command {
        Command::Diff(args) => commands::diff::run(args),
        Command::Diff3(args) => commands::diff3::run(args),
        Command::Merge(args) => commands::merge::run(args),
        Command::Merge3(args) => commands::merge3::run(args),
        Command::Schema(args) => commands::schema::run(args),
    }
}
