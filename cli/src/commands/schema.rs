use anyhow::Result;
use clap::Args;

use diffy_duck::DatabaseConfig;

#[derive(Args)]
pub struct SchemaArgs {
    /// Path to the DuckDB file.
    pub file: String,

    /// Output format.
    #[arg(long, default_value = "table")]
    pub format: SchemaFormat,

    /// Encryption key for the database.
    #[arg(long = "key")]
    pub key: Option<String>,

    /// Environment variable containing the encryption key.
    #[arg(long = "key-env")]
    pub key_env: Option<String>,
}

#[derive(Clone, Debug, clap::ValueEnum)]
pub enum SchemaFormat {
    Table,
    Json,
}

pub fn run(args: &SchemaArgs) -> Result<()> {
    let mut config = DatabaseConfig::new(&args.file);

    if let Some(k) = &args.key {
        config.encryption_key = Some(k.clone());
    } else if let Some(env_var) = &args.key_env {
        config.encryption_key = Some(
            std::env::var(env_var)
                .map_err(|_| anyhow::anyhow!("Environment variable '{env_var}' not set"))?,
        );
    }

    let tables = diffy_duck::inspect_schema(&config)?;

    match args.format {
        SchemaFormat::Json => {
            println!("{}", serde_json::to_string_pretty(&tables)?);
        }
        SchemaFormat::Table => {
            if tables.is_empty() {
                println!("No tables found.");
                return Ok(());
            }
            for table in &tables {
                println!("Table: {}", table.table_ref);
                match &table.key_strategy {
                    diffy_duck::KeyStrategy::PrimaryKey(cols) => {
                        println!("  Primary Key: {}", cols.join(", "));
                    }
                    _ => {
                        println!("  Primary Key: (none)");
                    }
                }
                if let Some(count) = table.row_count {
                    println!("  Rows: ~{count}");
                }
                println!("  Columns:");
                for col in &table.columns {
                    println!(
                        "    {} {} {}",
                        col.name,
                        col.data_type,
                        if col.is_nullable { "NULL" } else { "NOT NULL" }
                    );
                }
                println!();
            }
        }
    }

    Ok(())
}
