use std::collections::HashMap;

use duckdb::Connection;

use crate::error::Result;
use crate::types::*;

/// Discover all user tables in a database.
pub fn discover_tables(conn: &Connection, db_alias: &str) -> Result<Vec<TableInfo>> {
    let mut tables = Vec::new();

    let mut stmt = conn.prepare(&format!(
        "SELECT schema_name, table_name, estimated_size
         FROM duckdb_tables()
         WHERE database_name = '{db_alias}'
           AND NOT internal
         ORDER BY schema_name, table_name"
    ))?;

    let table_refs: Vec<(String, String, Option<u64>)> = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<u64>>(2).unwrap_or(None),
            ))
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;

    let pks = discover_primary_keys(conn, db_alias)?;

    for (schema, name, row_count) in table_refs {
        let table_ref = TableRef::new(&schema, &name);
        let columns = discover_columns(conn, db_alias, &schema, &name)?;
        let key_strategy = pks
            .get(&table_ref)
            .cloned()
            .map(KeyStrategy::PrimaryKey)
            .unwrap_or(KeyStrategy::FullRowHash);

        tables.push(TableInfo {
            table_ref,
            columns,
            key_strategy,
            row_count,
        });
    }

    Ok(tables)
}

/// Discover columns for a specific table.
fn discover_columns(
    conn: &Connection,
    db_alias: &str,
    schema: &str,
    table: &str,
) -> Result<Vec<ColumnInfo>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT column_name, data_type, is_nullable, column_index
         FROM duckdb_columns()
         WHERE database_name = '{db_alias}'
           AND schema_name = '{schema}'
           AND table_name = '{table}'
         ORDER BY column_index"
    ))?;

    let columns = stmt
        .query_map([], |row| {
            Ok(ColumnInfo {
                name: row.get(0)?,
                data_type: row.get(1)?,
                is_nullable: row.get::<_, String>(2).map(|s| s == "YES").unwrap_or(true),
                ordinal_position: row.get::<_, u32>(3)? as usize,
            })
        })?
        .collect::<std::result::Result<Vec<_>, _>>()?;

    Ok(columns)
}

/// Discover info for a single known table (columns + key strategy).
pub fn discover_table_info(
    conn: &Connection,
    db_alias: &str,
    table_ref: &TableRef,
) -> Result<TableInfo> {
    let columns = discover_columns(conn, db_alias, &table_ref.schema, &table_ref.name)?;
    let pks = discover_primary_keys(conn, db_alias)?;
    let key_strategy = pks
        .get(table_ref)
        .cloned()
        .map(KeyStrategy::PrimaryKey)
        .unwrap_or(KeyStrategy::FullRowHash);
    Ok(TableInfo {
        table_ref: table_ref.clone(),
        columns,
        key_strategy,
        row_count: None,
    })
}

/// Discover primary keys for all tables in a database.
fn discover_primary_keys(
    conn: &Connection,
    db_alias: &str,
) -> Result<HashMap<TableRef, Vec<String>>> {
    let mut pks = HashMap::new();

    let mut stmt = conn.prepare(&format!(
        "SELECT schema_name, table_name, constraint_column_names::VARCHAR
         FROM duckdb_constraints()
         WHERE database_name = '{db_alias}'
           AND constraint_type = 'PRIMARY KEY'"
    ))?;

    let mut duckdb_rows = stmt.query([])?;
    while let Some(row) = duckdb_rows.next()? {
        let schema: String = row.get(0)?;
        let table: String = row.get(1)?;
        let col_names_str: String = row.get(2)?;
        let cols = parse_column_list(&col_names_str);
        if !cols.is_empty() {
            pks.insert(TableRef::new(schema, table), cols);
        }
    }

    Ok(pks)
}

/// Parse DuckDB's constraint_column_names format: [col1, col2, ...]
fn parse_column_list(s: &str) -> Vec<String> {
    let trimmed = s.trim().trim_start_matches('[').trim_end_matches(']');
    if trimmed.is_empty() {
        return Vec::new();
    }
    trimmed.split(',').map(|c| c.trim().to_string()).collect()
}

/// Compare schemas between two databases and categorize tables.
pub struct SchemaComparison {
    /// Tables present in both databases.
    pub shared: Vec<(TableInfo, TableInfo)>,
    /// Tables only in base.
    pub base_only: Vec<TableRef>,
    /// Tables only in other.
    pub other_only: Vec<TableRef>,
}

pub fn compare_schemas(
    base_tables: Vec<TableInfo>,
    other_tables: Vec<TableInfo>,
    key_overrides: &HashMap<String, Vec<String>>,
) -> SchemaComparison {
    let mut base_map: HashMap<TableRef, TableInfo> = base_tables
        .into_iter()
        .map(|t| (t.table_ref.clone(), t))
        .collect();

    let mut other_map: HashMap<TableRef, TableInfo> = other_tables
        .into_iter()
        .map(|t| (t.table_ref.clone(), t))
        .collect();

    let mut shared = Vec::new();
    let mut base_only = Vec::new();
    let mut other_only = Vec::new();

    // Find shared and base-only tables
    let base_refs: Vec<TableRef> = base_map.keys().cloned().collect();
    for table_ref in base_refs {
        if let Some(other_info) = other_map.remove(&table_ref) {
            let mut base_info = base_map.remove(&table_ref).unwrap();

            // Apply key overrides
            if let Some(override_cols) = key_overrides.get(&table_ref.name) {
                base_info.key_strategy = KeyStrategy::ExplicitKey(override_cols.clone());
            }

            shared.push((base_info, other_info));
        } else {
            base_only.push(table_ref);
        }
    }

    // Remaining other tables are other-only
    for table_ref in other_map.into_keys() {
        other_only.push(table_ref);
    }

    SchemaComparison {
        shared,
        base_only,
        other_only,
    }
}

/// Filter tables based on include/exclude options.
pub fn filter_table(table_ref: &TableRef, options: &DiffOptions) -> bool {
    if let Some(ref include) = options.include_schemas {
        if !include.iter().any(|s| s == &table_ref.schema) {
            return false;
        }
    }
    if let Some(ref exclude) = options.exclude_schemas {
        if exclude.iter().any(|s| s == &table_ref.schema) {
            return false;
        }
    }
    if let Some(ref include) = options.include_tables {
        if !include.iter().any(|t| t == &table_ref.name) {
            return false;
        }
    }
    if let Some(ref exclude) = options.exclude_tables {
        if exclude.iter().any(|t| t == &table_ref.name) {
            return false;
        }
    }
    true
}

use crate::error::DiffError;
use crate::types::{ColumnTypeMismatch, DiffOptions, SchemaMismatchDetails};

/// Check that two tables have compatible column schemas.
///
/// Returns `Ok(())` if all columns match by name and type.
/// Returns `Err(DiffError::SchemaMismatch)` with structured details if not.
pub fn check_column_compatibility(
    base: &TableInfo,
    other: &TableInfo,
) -> std::result::Result<(), DiffError> {
    let base_by_name: HashMap<&str, &ColumnInfo> = base
        .columns
        .iter()
        .map(|c| (c.name.as_str(), c))
        .collect();
    let other_by_name: HashMap<&str, &ColumnInfo> = other
        .columns
        .iter()
        .map(|c| (c.name.as_str(), c))
        .collect();

    let base_only_columns: Vec<ColumnInfo> = base
        .columns
        .iter()
        .filter(|c| !other_by_name.contains_key(c.name.as_str()))
        .cloned()
        .collect();

    let other_only_columns: Vec<ColumnInfo> = other
        .columns
        .iter()
        .filter(|c| !base_by_name.contains_key(c.name.as_str()))
        .cloned()
        .collect();

    let type_mismatches: Vec<ColumnTypeMismatch> = base
        .columns
        .iter()
        .filter_map(|bc| {
            other_by_name.get(bc.name.as_str()).and_then(|oc| {
                if bc.data_type != oc.data_type {
                    Some(ColumnTypeMismatch {
                        column: bc.name.clone(),
                        base_type: bc.data_type.clone(),
                        other_type: oc.data_type.clone(),
                    })
                } else {
                    None
                }
            })
        })
        .collect();

    let details = SchemaMismatchDetails {
        base_only_columns,
        other_only_columns,
        type_mismatches,
    };

    if details.is_empty() {
        Ok(())
    } else {
        Err(DiffError::SchemaMismatch {
            table: base.table_ref.to_string(),
            details,
        })
    }
}
