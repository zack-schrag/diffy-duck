use anyhow::Result;
use clap::Args;

use diffy_duck::{DatabaseConfig, Merge3Strategy};

#[derive(Args)]
pub struct Merge3Args {
    /// Path to the ancestor DuckDB file (will be modified with merge result).
    pub ancestor: String,

    /// Path to side A DuckDB file.
    pub a: String,

    /// Path to side B DuckDB file.
    pub b: String,

    /// Conflict resolution strategy.
    #[arg(long = "on-conflict", default_value = "fail")]
    pub on_conflict: ConflictStrategy,

    /// Show what would be merged without applying.
    #[arg(long)]
    pub dry_run: bool,

    /// Encryption key for the ancestor database.
    #[arg(long = "ancestor-key")]
    pub ancestor_key: Option<String>,

    /// Encryption key for side A database.
    #[arg(long = "a-key")]
    pub a_key: Option<String>,

    /// Encryption key for side B database.
    #[arg(long = "b-key")]
    pub b_key: Option<String>,

    /// Environment variable containing the ancestor encryption key.
    #[arg(long = "ancestor-key-env")]
    pub ancestor_key_env: Option<String>,

    /// Environment variable containing the A encryption key.
    #[arg(long = "a-key-env")]
    pub a_key_env: Option<String>,

    /// Environment variable containing the B encryption key.
    #[arg(long = "b-key-env")]
    pub b_key_env: Option<String>,
}

#[derive(Clone, Debug, clap::ValueEnum)]
pub enum ConflictStrategy {
    /// Accept side A's value for all conflicts.
    AcceptA,
    /// Accept side B's value for all conflicts.
    AcceptB,
    /// Fail if any conflicts exist.
    Fail,
}

pub fn run(args: &Merge3Args) -> Result<()> {
    let ancestor = build_config(&args.ancestor, &args.ancestor_key, &args.ancestor_key_env)?;
    let a = build_config(&args.a, &args.a_key, &args.a_key_env)?;
    let b = build_config(&args.b, &args.b_key, &args.b_key_env)?;

    let strategy = match args.on_conflict {
        ConflictStrategy::AcceptA => Merge3Strategy::AcceptA,
        ConflictStrategy::AcceptB => Merge3Strategy::AcceptB,
        ConflictStrategy::Fail => Merge3Strategy::FailOnConflict,
    };

    if args.dry_run {
        let options = diffy_duck::DiffOptions::default();
        let report = diffy_duck::diff3(&ancestor, &a, &b, &options)?;
        print!("{}", diffy_duck::output::format_diff3_human(&report));
        println!("(dry run — no changes applied)");
        return Ok(());
    }

    let result = diffy_duck::merge3(&ancestor, &a, &b, &strategy)?;
    print!("{}", diffy_duck::output::format_merge3_human(&result));

    Ok(())
}

fn build_config(
    path: &str,
    key: &Option<String>,
    key_env: &Option<String>,
) -> Result<DatabaseConfig> {
    let mut config = DatabaseConfig::new(path);

    if let Some(k) = key {
        config.encryption_key = Some(k.clone());
    } else if let Some(env_var) = key_env {
        config.encryption_key = Some(
            std::env::var(env_var)
                .map_err(|_| anyhow::anyhow!("Environment variable '{env_var}' not set"))?,
        );
    }

    Ok(config)
}
