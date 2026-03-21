use std::collections::HashMap;

use anyhow::Result;
use clap::Args;

use diffy_duck::{DatabaseConfig, DiffOptions};

use super::diff::OutputFormat;

#[derive(Args)]
pub struct Diff3Args {
    /// Path to the ancestor (common base) DuckDB file.
    pub ancestor: String,

    /// Path to side A DuckDB file.
    pub a: String,

    /// Path to side B DuckDB file.
    pub b: String,

    /// Output format.
    #[arg(long, default_value = "table")]
    pub format: OutputFormat,

    /// Override primary key for a table (format: table:col1,col2). Repeatable.
    #[arg(long = "key", value_name = "TABLE:COLS")]
    pub keys: Vec<String>,

    /// Only diff these tables. Repeatable.
    #[arg(long = "include-table")]
    pub include_tables: Vec<String>,

    /// Skip these tables. Repeatable.
    #[arg(long = "exclude-table")]
    pub exclude_tables: Vec<String>,

    /// Only diff tables in these schemas. Repeatable.
    #[arg(long = "include-schema")]
    pub include_schemas: Vec<String>,

    /// Skip tables in these schemas. Repeatable.
    #[arg(long = "exclude-schema")]
    pub exclude_schemas: Vec<String>,

    /// Limit rows shown per table.
    #[arg(long = "max-rows")]
    pub max_rows: Option<usize>,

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

pub fn run(args: &Diff3Args) -> Result<()> {
    let ancestor = build_config(&args.ancestor, &args.ancestor_key, &args.ancestor_key_env)?;
    let a = build_config(&args.a, &args.a_key, &args.a_key_env)?;
    let b = build_config(&args.b, &args.b_key, &args.b_key_env)?;

    let options = DiffOptions {
        key_overrides: parse_key_overrides(&args.keys)?,
        include_tables: non_empty(args.include_tables.clone()),
        exclude_tables: non_empty(args.exclude_tables.clone()),
        include_schemas: non_empty(args.include_schemas.clone()),
        exclude_schemas: non_empty(args.exclude_schemas.clone()),
        max_rows_per_table: args.max_rows,
        summary_only: false,
    };

    let report = diffy_duck::diff3(&ancestor, &a, &b, &options)?;

    match args.format {
        OutputFormat::Json => {
            println!("{}", diffy_duck::output::format_diff3_json(&report));
        }
        OutputFormat::Table => {
            print!("{}", diffy_duck::output::format_diff3_human(&report));
        }
    }

    // Exit with code 1 if there are conflicts
    if report.summary.total_conflicts > 0 {
        std::process::exit(1);
    }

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

fn parse_key_overrides(keys: &[String]) -> Result<HashMap<String, Vec<String>>> {
    let mut overrides = HashMap::new();

    for entry in keys {
        let (table, cols) = entry
            .split_once(':')
            .ok_or_else(|| anyhow::anyhow!("Invalid key format '{entry}', expected table:col1,col2"))?;

        let columns: Vec<String> = cols.split(',').map(|s| s.trim().to_string()).collect();
        overrides.insert(table.to_string(), columns);
    }

    Ok(overrides)
}

fn non_empty(v: Vec<String>) -> Option<Vec<String>> {
    if v.is_empty() { None } else { Some(v) }
}
