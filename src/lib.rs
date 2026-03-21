pub mod connection;
pub mod diff;
pub mod error;
pub mod merge;
pub mod output;
pub mod schema;
pub mod types;

pub use connection::DatabaseConfig;
pub use error::{DiffError, Result};
pub use types::*;

/// Compute a diff between two DuckDB databases.
pub fn diff(
    base: &DatabaseConfig,
    other: &DatabaseConfig,
    options: &DiffOptions,
) -> Result<DiffReport> {
    let dual = connection::DualDatabase::open_read_only(base, other)?;
    let mut report = diff::diff(&dual, options)?;
    report.base_path = base.path.clone();
    report.other_path = other.path.clone();
    Ok(report)
}

/// Apply changes from other onto base.
///
/// First computes a diff, then applies the selected changes.
/// The base database is opened read-write; the other is read-only.
pub fn merge(
    base: &DatabaseConfig,
    other: &DatabaseConfig,
    strategy: &MergeStrategy,
) -> Result<MergeResult> {
    let dual = connection::DualDatabase::open(base, other, false)?;
    let options = DiffOptions::default();
    let report = diff::diff(&dual, &options)?;
    merge::merge(&dual, &report, strategy)
}

/// Inspect the schema of a single database.
pub fn inspect_schema(config: &DatabaseConfig) -> Result<Vec<TableInfo>> {
    let single = connection::SingleDatabase::open(config, true)?;
    schema::discover_tables(single.conn(), connection::SingleDatabase::ALIAS)
}
