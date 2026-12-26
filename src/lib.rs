pub mod connection;
pub mod diff;
pub mod diff3;
pub mod error;
pub mod merge;
pub mod merge3;
pub mod output;
pub mod resolve;
pub mod schema;
pub mod types;

pub use connection::DatabaseConfig;
pub use error::{DiffError, Result};
pub use resolve::Diff3Conflict;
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

/// Compute a three-way diff between an ancestor and two diverged databases.
pub fn diff3(
    ancestor: &DatabaseConfig,
    a: &DatabaseConfig,
    b: &DatabaseConfig,
    options: &DiffOptions,
) -> Result<Diff3Report> {
    let tri = connection::TriDatabase::open_read_only(ancestor, a, b)?;
    let mut report = diff3::diff3(&tri, options)?;
    report.ancestor_path = ancestor.path.clone();
    report.a_path = a.path.clone();
    report.b_path = b.path.clone();
    Ok(report)
}

/// Three-way merge: apply non-conflicting changes from both sides onto ancestor.
///
/// Opens ancestor read-write. For conflicts, the strategy decides which side wins.
pub fn merge3(
    ancestor: &DatabaseConfig,
    a: &DatabaseConfig,
    b: &DatabaseConfig,
    strategy: &Merge3Strategy,
) -> Result<Merge3Result> {
    let report = diff3(ancestor, a, b, &DiffOptions::default())?;
    merge3_report(ancestor, a, b, &report, strategy)
}

/// Like [`merge3`], but with a comparison made before by [`diff3`], in which
/// [`Diff3Report::resolve`] can have decided some of the conflicts. The strategy
/// is for the ones that are left.
///
/// The databases have to be the ones that were compared, unchanged.
pub fn merge3_report(
    ancestor: &DatabaseConfig,
    a: &DatabaseConfig,
    b: &DatabaseConfig,
    report: &Diff3Report,
    strategy: &Merge3Strategy,
) -> Result<Merge3Result> {
    let tri = connection::TriDatabase::open(ancestor, a, b, false)?;
    merge3::merge3(tri.conn(), report, strategy)
}

/// Inspect the schema of a single database.
pub fn inspect_schema(config: &DatabaseConfig) -> Result<Vec<TableInfo>> {
    let single = connection::SingleDatabase::open(config, true)?;
    schema::discover_tables(single.conn(), connection::SingleDatabase::ALIAS)
}
