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

/// Quote a SQL identifier.
pub fn quote_ident(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}
