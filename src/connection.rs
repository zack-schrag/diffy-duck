use std::path::Path;

use duckdb::{Config, Connection};

use crate::error::{DiffError, Result};

/// Configuration for opening a DuckDB database.
#[derive(Debug, Clone)]
pub struct DatabaseConfig {
    pub path: String,
    pub encryption_key: Option<String>,
}

impl DatabaseConfig {
    pub fn new(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            encryption_key: None,
        }
    }

    pub fn with_key(mut self, key: impl Into<String>) -> Self {
        self.encryption_key = Some(key.into());
        self
    }
}

/// An in-memory DuckDB connection with two databases ATTACHed for cross-database queries.
pub struct DualDatabase {
    conn: Connection,
}

/// A single ATTACHed DuckDB connection for schema inspection.
pub struct SingleDatabase {
    conn: Connection,
}

impl DualDatabase {
    pub const BASE_ALIAS: &'static str = "base_db";
    pub const OTHER_ALIAS: &'static str = "other_db";

    /// Open both databases. Base is read-write for merge; other is always read-only.
    pub fn open(base: &DatabaseConfig, other: &DatabaseConfig, base_read_only: bool) -> Result<Self> {
        let config = Config::default();
        let conn = Connection::open_in_memory_with_flags(config)
            .map_err(|e| DiffError::OpenFailed {
                path: ":memory:".into(),
                reason: e.to_string(),
            })?;

        // If either database is encrypted, load the encryption extension
        if base.encryption_key.is_some() || other.encryption_key.is_some() {
            load_encryption(&conn)?;
        }

        attach(&conn, &base.path, Self::BASE_ALIAS, &base.encryption_key, base_read_only)?;
        attach(&conn, &other.path, Self::OTHER_ALIAS, &other.encryption_key, true)?;

        Ok(Self { conn })
    }

    /// Open both databases read-only (for diff).
    pub fn open_read_only(base: &DatabaseConfig, other: &DatabaseConfig) -> Result<Self> {
        Self::open(base, other, true)
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }
}

impl SingleDatabase {
    pub const ALIAS: &'static str = "target_db";

    pub fn open(config: &DatabaseConfig, read_only: bool) -> Result<Self> {
        let db_config = Config::default();
        let conn = Connection::open_in_memory_with_flags(db_config)
            .map_err(|e| DiffError::OpenFailed {
                path: ":memory:".into(),
                reason: e.to_string(),
            })?;

        if config.encryption_key.is_some() {
            load_encryption(&conn)?;
        }

        attach(&conn, &config.path, Self::ALIAS, &config.encryption_key, read_only)?;

        Ok(Self { conn })
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }
}

/// An in-memory DuckDB connection with three databases ATTACHed for three-way diff/merge.
pub struct TriDatabase {
    conn: Connection,
}

impl TriDatabase {
    pub const ANCESTOR_ALIAS: &'static str = "ancestor_db";
    pub const A_ALIAS: &'static str = "a_db";
    pub const B_ALIAS: &'static str = "b_db";

    /// Open all three databases. Ancestor may be read-write (for merge3).
    pub fn open(
        ancestor: &DatabaseConfig,
        a: &DatabaseConfig,
        b: &DatabaseConfig,
        ancestor_read_only: bool,
    ) -> Result<Self> {
        let config = Config::default();
        let conn = Connection::open_in_memory_with_flags(config)
            .map_err(|e| DiffError::OpenFailed {
                path: ":memory:".into(),
                reason: e.to_string(),
            })?;

        if ancestor.encryption_key.is_some()
            || a.encryption_key.is_some()
            || b.encryption_key.is_some()
        {
            load_encryption(&conn)?;
        }

        attach(&conn, &ancestor.path, Self::ANCESTOR_ALIAS, &ancestor.encryption_key, ancestor_read_only)?;
        attach(&conn, &a.path, Self::A_ALIAS, &a.encryption_key, true)?;
        attach(&conn, &b.path, Self::B_ALIAS, &b.encryption_key, true)?;

        Ok(Self { conn })
    }

    /// Open all three databases read-only (for diff3).
    pub fn open_read_only(
        ancestor: &DatabaseConfig,
        a: &DatabaseConfig,
        b: &DatabaseConfig,
    ) -> Result<Self> {
        Self::open(ancestor, a, b, true)
    }

    pub fn conn(&self) -> &Connection {
        &self.conn
    }
}

fn load_encryption(conn: &Connection) -> Result<()> {
    // DuckDB's built-in encryption support
    conn.execute_batch("INSTALL httpfs; LOAD httpfs;")
        .or_else(|_| {
            // httpfs may already be loaded or not needed — try to proceed
            Ok(())
        })
}

fn attach(
    conn: &Connection,
    path: &str,
    alias: &str,
    encryption_key: &Option<String>,
    read_only: bool,
) -> Result<()> {
    if !Path::new(path).exists() {
        return Err(DiffError::OpenFailed {
            path: path.to_string(),
            reason: "file does not exist".into(),
        });
    }

    let mut sql = format!("ATTACH '{}' AS {}", path.replace('\'', "''"), alias);

    let mut options = Vec::new();
    if read_only {
        options.push("READ_ONLY".to_string());
    }
    if let Some(key) = encryption_key {
        options.push(format!("ENCRYPTION_KEY '{}'", key.replace('\'', "''")));
    }
    if !options.is_empty() {
        sql.push_str(&format!(" ({})", options.join(", ")));
    }

    conn.execute_batch(&sql).map_err(|e| {
        if e.to_string().contains("encrypt") || e.to_string().contains("cipher") {
            DiffError::EncryptionRequired {
                path: path.to_string(),
            }
        } else {
            DiffError::OpenFailed {
                path: path.to_string(),
                reason: e.to_string(),
            }
        }
    })
}
