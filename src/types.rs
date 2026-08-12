use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;

/// A row represented as an ordered map of column name -> JSON value.
pub type Row = IndexMap<String, serde_json::Value>;

/// Fully qualified table identifier.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TableRef {
    pub schema: String,
    pub name: String,
}

impl TableRef {
    pub fn new(schema: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            schema: schema.into(),
            name: name.into(),
        }
    }

    /// Returns `schema.name` for use in SQL.
    pub fn qualified(&self, db_alias: &str) -> String {
        format!(
            "{}.{}.{}",
            quote_ident(db_alias),
            quote_ident(&self.schema),
            quote_ident(&self.name)
        )
    }
}

impl fmt::Display for TableRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.schema, self.name)
    }
}

/// How a table's rows are keyed for diffing.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum KeyStrategy {
    /// Columns from a PRIMARY KEY constraint.
    PrimaryKey(Vec<String>),
    /// User-provided key columns.
    ExplicitKey(Vec<String>),
    /// No key — use full-row comparison (EXCEPT). Cannot detect modifications.
    FullRowHash,
}

impl KeyStrategy {
    pub fn key_columns(&self) -> Option<&[String]> {
        match self {
            KeyStrategy::PrimaryKey(cols) | KeyStrategy::ExplicitKey(cols) => Some(cols),
            KeyStrategy::FullRowHash => None,
        }
    }
}

/// Column metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColumnInfo {
    pub name: String,
    pub data_type: String,
    pub is_nullable: bool,
    pub ordinal_position: usize,
}

/// Discovered table metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableInfo {
    pub table_ref: TableRef,
    pub columns: Vec<ColumnInfo>,
    pub key_strategy: KeyStrategy,
    pub row_count: Option<u64>,
}

/// The diff result for a single table.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableDiff {
    pub table: TableRef,
    pub key_strategy: KeyStrategy,
    pub columns: Vec<String>,
    pub added: Vec<Row>,
    pub removed: Vec<Row>,
    pub modified: Vec<ModifiedRow>,
    pub summary: TableDiffSummary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableDiffSummary {
    pub added_count: usize,
    pub removed_count: usize,
    pub modified_count: usize,
}

impl TableDiffSummary {
    pub fn total_changes(&self) -> usize {
        self.added_count + self.removed_count + self.modified_count
    }
}

/// A row that exists in both databases but with different column values.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModifiedRow {
    pub key: Row,
    pub changes: Vec<ColumnChange>,
}

/// A single column that changed between base and other.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColumnChange {
    pub column: String,
    pub base_value: serde_json::Value,
    pub other_value: serde_json::Value,
}

/// Full diff report across all tables.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiffReport {
    pub base_path: String,
    pub other_path: String,
    pub tables: Vec<TableDiff>,
    pub base_only_tables: Vec<TableRef>,
    pub other_only_tables: Vec<TableRef>,
    pub summary: DiffSummary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiffSummary {
    pub tables_compared: usize,
    pub tables_with_changes: usize,
    pub total_added: usize,
    pub total_removed: usize,
    pub total_modified: usize,
}

/// Options for controlling diff behavior.
#[derive(Debug, Clone, Default)]
pub struct DiffOptions {
    /// Override primary key columns for specific tables (table_name -> key columns).
    pub key_overrides: HashMap<String, Vec<String>>,
    /// Only diff these tables.
    pub include_tables: Option<Vec<String>>,
    /// Skip these tables.
    pub exclude_tables: Option<Vec<String>>,
    /// Only diff tables in these schemas.
    pub include_schemas: Option<Vec<String>>,
    /// Skip tables in these schemas.
    pub exclude_schemas: Option<Vec<String>>,
    /// Limit rows reported per table.
    pub max_rows_per_table: Option<usize>,
    /// Show counts only, skip row details.
    pub summary_only: bool,
}

/// Which changes to apply during a merge.
#[derive(Debug, Clone)]
pub enum MergeStrategy {
    /// Apply all changes from other onto base.
    AcceptAll,
    /// Apply all changes from specific tables.
    AcceptTables(Vec<String>),
}

/// Result of a merge operation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MergeResult {
    pub tables: Vec<TableMergeResult>,
    pub total_applied: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableMergeResult {
    pub table: TableRef,
    pub rows_inserted: usize,
    pub rows_deleted: usize,
    pub rows_updated: usize,
}

// ============================================================
// Three-way diff/merge types
// ============================================================

/// One of the two non-ancestor sides of a three-way diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Diff3Side {
    A,
    B,
}

/// Classification of a three-way change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Diff3ChangeOrigin {
    /// Changed only in side A (relative to ancestor).
    OnlyA,
    /// Changed only in side B (relative to ancestor).
    OnlyB,
    /// Changed on both sides to the same result.
    BothSame,
    /// Changed on both sides to different results.
    Conflict,
}

/// A row-level change in a three-way diff.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Diff3RowChange {
    Added {
        row: Row,
        origin: Diff3ChangeOrigin,
        /// When both sides added the same key with different values.
        other_row: Option<Row>,
    },
    Removed {
        row: Row,
        origin: Diff3ChangeOrigin,
        /// When one side removed and the other modified.
        modified_row: Option<Row>,
        /// Which side removed the row. `Some` on removals (including
        /// remove-vs-modify conflicts, where the *other* side modified);
        /// `None` when both sides removed it.
        #[serde(default)]
        removed_by: Option<Diff3Side>,
    },
    Modified {
        key: Row,
        column_changes: Vec<Diff3ColumnChange>,
    },
}

/// A column-level change with three-way origin tracking.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Diff3ColumnChange {
    pub column: String,
    pub ancestor_value: serde_json::Value,
    pub a_value: serde_json::Value,
    pub b_value: serde_json::Value,
    pub origin: Diff3ChangeOrigin,
}

/// Per-table three-way diff result.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableDiff3 {
    pub table: TableRef,
    pub key_strategy: KeyStrategy,
    pub columns: Vec<String>,
    pub changes: Vec<Diff3RowChange>,
    pub summary: TableDiff3Summary,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TableDiff3Summary {
    pub added_a: usize,
    pub added_b: usize,
    pub added_both: usize,
    pub removed_a: usize,
    pub removed_b: usize,
    pub removed_both: usize,
    pub modified_a: usize,
    pub modified_b: usize,
    pub modified_both: usize,
    pub conflicts: usize,
}

impl TableDiff3Summary {
    pub fn total_changes(&self) -> usize {
        self.added_a + self.added_b + self.added_both
            + self.removed_a + self.removed_b + self.removed_both
            + self.modified_a + self.modified_b + self.modified_both
            + self.conflicts
    }
}

/// A table that doesn't exist in the ancestor and needs to be created during merge.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewTable {
    pub table: TableRef,
    /// Which side(s) have this table.
    pub source: NewTableSource,
    /// If both sides have the table: the two-way diff between A and B.
    /// Used to detect conflicts when both sides created the same table with different rows.
    pub diff: Option<TableDiff>,
    /// Column definitions for creating the table.
    pub columns: Vec<ColumnInfo>,
    pub key_strategy: KeyStrategy,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum NewTableSource {
    /// Table only exists in A — copy it wholesale.
    OnlyA,
    /// Table only exists in B — copy it wholesale.
    OnlyB,
    /// Table exists in both A and B but not ancestor — needs two-way merge.
    BothAB,
}

/// A table in the ancestor that was dropped by one or both sides.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DroppedTable {
    pub table: TableRef,
    pub dropped_by: DroppedBy,
    /// True if this is a conflict (one side dropped, the other modified rows).
    pub is_conflict: bool,
    /// The diff from the side that modified (if conflict).
    pub modifications: Option<TableDiff>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DroppedBy {
    /// Both sides dropped the table.
    Both,
    /// Only A dropped it.
    OnlyA,
    /// Only B dropped it.
    OnlyB,
}

/// Full three-way diff report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Diff3Report {
    pub ancestor_path: String,
    pub a_path: String,
    pub b_path: String,
    pub tables: Vec<TableDiff3>,
    /// Tables not in ancestor that need to be created during merge.
    pub new_tables: Vec<NewTable>,
    /// Tables in ancestor that were dropped by one or both sides.
    pub dropped_tables: Vec<DroppedTable>,
    pub ancestor_only_tables: Vec<TableRef>,
    pub a_only_tables: Vec<TableRef>,
    pub b_only_tables: Vec<TableRef>,
    pub summary: Diff3Summary,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Diff3Summary {
    pub tables_compared: usize,
    pub tables_with_changes: usize,
    pub total_conflicts: usize,
    pub total_non_conflicting: usize,
}

/// Strategy for resolving conflicts in a three-way merge.
#[derive(Debug, Clone)]
pub enum Merge3Strategy {
    /// Accept side A's value for all conflicts.
    AcceptA,
    /// Accept side B's value for all conflicts.
    AcceptB,
    /// Fail on any conflict.
    FailOnConflict,
}

/// Result of a three-way merge.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Merge3Result {
    pub tables: Vec<TableMerge3Result>,
    pub total_applied: usize,
    pub conflicts_resolved: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableMerge3Result {
    pub table: TableRef,
    pub rows_inserted: usize,
    pub rows_deleted: usize,
    pub rows_updated: usize,
    pub conflicts_resolved: usize,
}

// ============================================================
// Schema mismatch details
// ============================================================

/// Structured details about a schema mismatch between two databases.
///
/// Returned as part of `DiffError::SchemaMismatch` so callers can
/// programmatically inspect what differs and fix schemas before retrying.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchemaMismatchDetails {
    /// Columns present in the base/left database but not the other/right.
    pub base_only_columns: Vec<ColumnInfo>,
    /// Columns present in the other/right database but not the base/left.
    pub other_only_columns: Vec<ColumnInfo>,
    /// Columns present in both but with different data types.
    pub type_mismatches: Vec<ColumnTypeMismatch>,
}

impl SchemaMismatchDetails {
    /// Returns true if there are no differences.
    pub fn is_empty(&self) -> bool {
        self.base_only_columns.is_empty()
            && self.other_only_columns.is_empty()
            && self.type_mismatches.is_empty()
    }

    /// Human-readable description of the mismatch.
    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        if !self.base_only_columns.is_empty() {
            let names: Vec<&str> = self.base_only_columns.iter().map(|c| c.name.as_str()).collect();
            parts.push(format!("base has extra columns [{}]", names.join(", ")));
        }
        if !self.other_only_columns.is_empty() {
            let names: Vec<&str> = self.other_only_columns.iter().map(|c| c.name.as_str()).collect();
            parts.push(format!("other has extra columns [{}]", names.join(", ")));
        }
        if !self.type_mismatches.is_empty() {
            let descs: Vec<String> = self.type_mismatches.iter()
                .map(|m| format!("{} ({} vs {})", m.column, m.base_type, m.other_type))
                .collect();
            parts.push(format!("type mismatches: {}", descs.join(", ")));
        }
        parts.join("; ")
    }
}

impl fmt::Display for SchemaMismatchDetails {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.describe())
    }
}

/// A column that exists in both databases but with different types.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColumnTypeMismatch {
    pub column: String,
    pub base_type: String,
    pub other_type: String,
}

/// Quote a SQL identifier.
pub fn quote_ident(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}
