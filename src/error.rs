use thiserror::Error;

use crate::types::SchemaMismatchDetails;

#[derive(Error, Debug)]
pub enum DiffError {
    #[error("Database error: {0}")]
    Database(#[from] duckdb::Error),

    #[error("Cannot open database '{path}': {reason}")]
    OpenFailed { path: String, reason: String },

    #[error("Encryption key required for '{path}'")]
    EncryptionRequired { path: String },

    #[error("Schema mismatch for table '{table}': {details}")]
    SchemaMismatch {
        table: String,
        details: SchemaMismatchDetails,
    },

    #[error("Table not found: '{table}' in {database}")]
    TableNotFound { table: String, database: String },

    #[error("No changes to merge")]
    NothingToMerge,

    #[error("Three-way merge has {count} unresolved conflict(s)")]
    Merge3Conflict { count: usize, details: Vec<String> },

    #[error("Failed to merge table '{table}': {source}")]
    MergeTableFailed {
        table: String,
        #[source]
        source: Box<DiffError>,
    },

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, DiffError>;
