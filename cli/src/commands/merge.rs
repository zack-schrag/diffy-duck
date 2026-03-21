use anyhow::Result;
use clap::Args;

use diffy_duck::{DatabaseConfig, MergeStrategy};

#[derive(Args)]
pub struct MergeArgs {
    /// Path to the base DuckDB file (will be modified).
    pub base: String,

    /// Path to the other DuckDB file to merge from.
    pub other: String,

    /// Accept all changes from other.
    #[arg(long)]
    pub all: bool,

    /// Accept all changes from specific tables (comma-separated).
    #[arg(long, value_delimiter = ',')]
    pub tables: Vec<String>,

    /// Show what would be merged without applying.
    #[arg(long)]
    pub dry_run: bool,

    /// Encryption key for the base database.
    #[arg(long = "base-key")]
    pub base_key: Option<String>,

    /// Encryption key for the other database.
    #[arg(long = "other-key")]
    pub other_key: Option<String>,

    /// Environment variable containing the base encryption key.
    #[arg(long = "base-key-env")]
    pub base_key_env: Option<String>,

    /// Environment variable containing the other encryption key.
    #[arg(long = "other-key-env")]
    pub other_key_env: Option<String>,
}

pub fn run(args: &MergeArgs) -> Result<()> {
    if !args.all && args.tables.is_empty() {
        anyhow::bail!("Specify --all or --tables to choose which changes to merge");
    }

    let base = build_config(&args.base, &args.base_key, &args.base_key_env)?;
    let other = build_config(&args.other, &args.other_key, &args.other_key_env)?;

    let strategy = if args.all {
        MergeStrategy::AcceptAll
    } else {
        MergeStrategy::AcceptTables(args.tables.clone())
    };

    if args.dry_run {
        // In dry-run mode, just show the diff
        let options = diffy_duck::DiffOptions::default();
        let report = diffy_duck::diff(&base, &other, &options)?;
        print!("{}", diffy_duck::output::format_human(&report));
        println!("(dry run — no changes applied)");
        return Ok(());
    }

    let result = diffy_duck::merge(&base, &other, &strategy)?;
    print!("{}", diffy_duck::output::format_merge_human(&result));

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
