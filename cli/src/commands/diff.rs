use std::collections::HashMap;

use anyhow::Result;
use clap::Args;

use diffy_duck::{DatabaseConfig, DiffOptions};

#[derive(Args)]
pub struct DiffArgs {
    /// Path to the base DuckDB file.
    pub base: String,

    /// Path to the other DuckDB file to compare against.
    pub other: String,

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

    /// Show counts only, not row details.
    #[arg(long)]
    pub summary: bool,

    /// Limit rows shown per table.
    #[arg(long = "max-rows")]
    pub max_rows: Option<usize>,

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

#[derive(Clone, Debug, clap::ValueEnum)]
pub enum OutputFormat {
    Table,
    Json,
}

pub fn run(args: &DiffArgs) -> Result<()> {
    let base = build_config(&args.base, &args.base_key, &args.base_key_env)?;
    let other = build_config(&args.other, &args.other_key, &args.other_key_env)?;

    let options = DiffOptions {
        key_overrides: parse_key_overrides(&args.keys)?,
        include_tables: non_empty(args.include_tables.clone()),
        exclude_tables: non_empty(args.exclude_tables.clone()),
        include_schemas: non_empty(args.include_schemas.clone()),
        exclude_schemas: non_empty(args.exclude_schemas.clone()),
        max_rows_per_table: args.max_rows,
        summary_only: args.summary,
    };

    let report = diffy_duck::diff(&base, &other, &options)?;

    match args.format {
        OutputFormat::Json => {
            println!("{}", diffy_duck::output::format_json(&report));
        }
        OutputFormat::Table => {
            print!("{}", diffy_duck::output::format_human(&report));
        }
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
