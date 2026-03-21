use duckdb::Connection;

use crate::connection::DualDatabase;
use crate::error::Result;
use crate::schema::{self, SchemaComparison};
use crate::types::*;

/// Compute a diff between two databases.
pub fn diff(dual: &DualDatabase, options: &DiffOptions) -> Result<DiffReport> {
    let conn = dual.conn();
    diff_with_aliases(conn, DualDatabase::BASE_ALIAS, DualDatabase::OTHER_ALIAS, options)
}

/// Compute a diff using arbitrary alias names. Used by diff3 to reuse diff logic.
pub(crate) fn diff_with_aliases(
    conn: &Connection,
    base_alias: &str,
    other_alias: &str,
    options: &DiffOptions,
) -> Result<DiffReport> {
    let base_tables = schema::discover_tables(conn, base_alias)?;
    let other_tables = schema::discover_tables(conn, other_alias)?;

    let comparison = schema::compare_schemas(base_tables, other_tables, &options.key_overrides);

    diff_from_comparison(conn, base_alias, other_alias, &comparison, options)
}

fn diff_from_comparison(
    conn: &Connection,
    base_alias: &str,
    other_alias: &str,
    comparison: &SchemaComparison,
    options: &DiffOptions,
) -> Result<DiffReport> {
    let mut table_diffs = Vec::new();

    for (base_info, other_info) in &comparison.shared {
        if !schema::filter_table(&base_info.table_ref, options) {
            continue;
        }

        // Use only columns present in both databases to handle schema mismatches
        let effective_info = intersect_columns(base_info, other_info);
        let table_diff = diff_table(conn, base_alias, other_alias, &effective_info, options)?;
        table_diffs.push(table_diff);
    }

    let tables_with_changes = table_diffs
        .iter()
        .filter(|d| d.summary.total_changes() > 0)
        .count();

    let tables_compared = table_diffs.len();
    let total_added: usize = table_diffs.iter().map(|d| d.summary.added_count).sum();
    let total_removed: usize = table_diffs.iter().map(|d| d.summary.removed_count).sum();
    let total_modified: usize = table_diffs.iter().map(|d| d.summary.modified_count).sum();

    Ok(DiffReport {
        base_path: String::new(), // filled in by caller
        other_path: String::new(),
        tables: table_diffs,
        base_only_tables: comparison.base_only.clone(),
        other_only_tables: comparison.other_only.clone(),
        summary: DiffSummary {
            tables_compared,
            tables_with_changes,
            total_added,
            total_removed,
            total_modified,
        },
    })
}

/// When base and other have different columns, use only the intersection.
fn intersect_columns(base: &TableInfo, other: &TableInfo) -> TableInfo {
    let other_col_names: std::collections::HashSet<&str> = other
        .columns
        .iter()
        .map(|c| c.name.as_str())
        .collect();

    let shared_columns: Vec<ColumnInfo> = base
        .columns
        .iter()
        .filter(|c| other_col_names.contains(c.name.as_str()))
        .cloned()
        .collect();

    TableInfo {
        table_ref: base.table_ref.clone(),
        columns: shared_columns,
        key_strategy: base.key_strategy.clone(),
        row_count: base.row_count,
    }
}

fn diff_table(
    conn: &Connection,
    base_alias: &str,
    other_alias: &str,
    table_info: &TableInfo,
    options: &DiffOptions,
) -> Result<TableDiff> {
    let table_ref = &table_info.table_ref;
    let columns: Vec<String> = table_info.columns.iter().map(|c| c.name.clone()).collect();

    let key_strategy = &table_info.key_strategy;

    let limit_clause = options
        .max_rows_per_table
        .map(|n| format!(" LIMIT {n}"))
        .unwrap_or_default();

    let (added, removed, modified) = if options.summary_only {
        let added_count = count_added(conn, table_ref, key_strategy, &columns, base_alias, other_alias)?;
        let removed_count = count_removed(conn, table_ref, key_strategy, &columns, base_alias, other_alias)?;
        let modified_count = if key_strategy.key_columns().is_some() {
            count_modified(conn, table_ref, key_strategy, &columns, base_alias, other_alias)?
        } else {
            0
        };

        return Ok(TableDiff {
            table: table_ref.clone(),
            key_strategy: key_strategy.clone(),
            columns,
            added: Vec::new(),
            removed: Vec::new(),
            modified: Vec::new(),
            summary: TableDiffSummary {
                added_count,
                removed_count,
                modified_count,
            },
        });
    } else {
        match key_strategy.key_columns() {
            Some(key_cols) => diff_with_keys(conn, table_ref, key_cols, &columns, &limit_clause, base_alias, other_alias)?,
            None => diff_without_keys(conn, table_ref, &columns, &limit_clause, base_alias, other_alias)?,
        }
    };

    Ok(TableDiff {
        table: table_ref.clone(),
        key_strategy: key_strategy.clone(),
        columns,
        summary: TableDiffSummary {
            added_count: added.len(),
            removed_count: removed.len(),
            modified_count: modified.len(),
        },
        added,
        removed,
        modified,
    })
}

fn diff_with_keys(
    conn: &Connection,
    table_ref: &TableRef,
    key_cols: &[String],
    all_cols: &[String],
    limit_clause: &str,
    base_alias: &str,
    other_alias: &str,
) -> Result<(Vec<Row>, Vec<Row>, Vec<ModifiedRow>)> {
    let base_table = table_ref.qualified(base_alias);
    let other_table = table_ref.qualified(other_alias);

    let join_on = key_cols
        .iter()
        .map(|k| format!("o.{} = b.{}", quote_ident(k), quote_ident(k)))
        .collect::<Vec<_>>()
        .join(" AND ");

    let null_check = format!("b.{} IS NULL", quote_ident(&key_cols[0]));
    let null_check_other = format!("o.{} IS NULL", quote_ident(&key_cols[0]));

    // Build a SELECT list that casts all columns to VARCHAR for reliable reading
    let select_cols_o = all_cols
        .iter()
        .map(|c| format!("o.{}::VARCHAR AS {}", quote_ident(c), quote_ident(c)))
        .collect::<Vec<_>>()
        .join(", ");
    let select_cols_b = all_cols
        .iter()
        .map(|c| format!("b.{}::VARCHAR AS {}", quote_ident(c), quote_ident(c)))
        .collect::<Vec<_>>()
        .join(", ");

    // Added rows: in other but not in base
    let added_sql = format!(
        "SELECT {select_cols_o} FROM {other_table} o LEFT JOIN {base_table} b ON {join_on} WHERE {null_check}{limit_clause}"
    );
    let added = query_rows(conn, &added_sql, all_cols)?;

    // Removed rows: in base but not in other
    let removed_sql = format!(
        "SELECT {select_cols_b} FROM {base_table} b LEFT JOIN {other_table} o ON {join_on} WHERE {null_check_other}{limit_clause}"
    );
    let removed = query_rows(conn, &removed_sql, all_cols)?;

    // Modified rows: same key, different content
    let non_key_cols: Vec<&String> = all_cols.iter().filter(|c| !key_cols.contains(c)).collect();

    // Build the column comparison for detecting changes
    let change_conditions = non_key_cols
        .iter()
        .map(|c| {
            let qi = quote_ident(c);
            format!("(b.{qi} IS DISTINCT FROM o.{qi})")
        })
        .collect::<Vec<_>>()
        .join(" OR ");

    if change_conditions.is_empty() {
        return Ok((added, removed, Vec::new()));
    }

    // Select key columns + both base and other values for changed columns
    // Cast all values to VARCHAR for reliable reading
    let mut select_parts = Vec::new();
    for k in key_cols {
        select_parts.push(format!("b.{}::VARCHAR AS {}", quote_ident(k), quote_ident(k)));
    }
    for c in &non_key_cols {
        select_parts.push(format!(
            "b.{qi}::VARCHAR AS {base_alias}, o.{qi}::VARCHAR AS {other_alias}",
            qi = quote_ident(c),
            base_alias = quote_ident(&format!("base_{c}")),
            other_alias = quote_ident(&format!("other_{c}")),
        ));
    }

    let modified_sql = format!(
        "SELECT {select} FROM {base_table} b JOIN {other_table} o ON {join_on} WHERE {change_conditions}{limit_clause}",
        select = select_parts.join(", "),
    );

    let modified = query_modified_rows(conn, &modified_sql, key_cols, &non_key_cols)?;

    Ok((added, removed, modified))
}

fn diff_without_keys(
    conn: &Connection,
    table_ref: &TableRef,
    all_cols: &[String],
    limit_clause: &str,
    base_alias: &str,
    other_alias: &str,
) -> Result<(Vec<Row>, Vec<Row>, Vec<ModifiedRow>)> {
    let base_table = table_ref.qualified(base_alias);
    let other_table = table_ref.qualified(other_alias);

    let cast_cols = all_cols
        .iter()
        .map(|c| format!("{}::VARCHAR AS {}", quote_ident(c), quote_ident(c)))
        .collect::<Vec<_>>()
        .join(", ");

    // Added: in other but not in base
    let added_sql = format!(
        "SELECT {cast_cols} FROM (SELECT * FROM {other_table} EXCEPT SELECT * FROM {base_table}){limit_clause}"
    );
    let added = query_rows(conn, &added_sql, all_cols)?;

    // Removed: in base but not in other
    let removed_sql = format!(
        "SELECT {cast_cols} FROM (SELECT * FROM {base_table} EXCEPT SELECT * FROM {other_table}){limit_clause}"
    );
    let removed = query_rows(conn, &removed_sql, all_cols)?;

    // No modified detection without keys
    Ok((added, removed, Vec::new()))
}

fn count_added(
    conn: &Connection,
    table_ref: &TableRef,
    key_strategy: &KeyStrategy,
    all_cols: &[String],
    base_alias: &str,
    other_alias: &str,
) -> Result<usize> {
    let base_table = table_ref.qualified(base_alias);
    let other_table = table_ref.qualified(other_alias);

    let sql = match key_strategy.key_columns() {
        Some(key_cols) => {
            let join_on = key_cols
                .iter()
                .map(|k| format!("o.{} = b.{}", quote_ident(k), quote_ident(k)))
                .collect::<Vec<_>>()
                .join(" AND ");
            let null_check = format!("b.{} IS NULL", quote_ident(&key_cols[0]));
            format!("SELECT COUNT(*) FROM {other_table} o LEFT JOIN {base_table} b ON {join_on} WHERE {null_check}")
        }
        None => {
            let _ = all_cols;
            format!("SELECT COUNT(*) FROM (SELECT * FROM {other_table} EXCEPT SELECT * FROM {base_table})")
        }
    };

    let count: u64 = conn.query_row(&sql, [], |row| row.get(0))?;
    Ok(count as usize)
}

fn count_removed(
    conn: &Connection,
    table_ref: &TableRef,
    key_strategy: &KeyStrategy,
    all_cols: &[String],
    base_alias: &str,
    other_alias: &str,
) -> Result<usize> {
    let base_table = table_ref.qualified(base_alias);
    let other_table = table_ref.qualified(other_alias);

    let sql = match key_strategy.key_columns() {
        Some(key_cols) => {
            let join_on = key_cols
                .iter()
                .map(|k| format!("o.{} = b.{}", quote_ident(k), quote_ident(k)))
                .collect::<Vec<_>>()
                .join(" AND ");
            let null_check = format!("o.{} IS NULL", quote_ident(&key_cols[0]));
            format!("SELECT COUNT(*) FROM {base_table} b LEFT JOIN {other_table} o ON {join_on} WHERE {null_check}")
        }
        None => {
            let _ = all_cols;
            format!("SELECT COUNT(*) FROM (SELECT * FROM {base_table} EXCEPT SELECT * FROM {other_table})")
        }
    };

    let count: u64 = conn.query_row(&sql, [], |row| row.get(0))?;
    Ok(count as usize)
}

fn count_modified(
    conn: &Connection,
    table_ref: &TableRef,
    key_strategy: &KeyStrategy,
    all_cols: &[String],
    base_alias: &str,
    other_alias: &str,
) -> Result<usize> {
    let key_cols = match key_strategy.key_columns() {
        Some(cols) => cols,
        None => return Ok(0),
    };

    let base_table = table_ref.qualified(base_alias);
    let other_table = table_ref.qualified(other_alias);

    let join_on = key_cols
        .iter()
        .map(|k| format!("o.{} = b.{}", quote_ident(k), quote_ident(k)))
        .collect::<Vec<_>>()
        .join(" AND ");

    let non_key_cols: Vec<&String> = all_cols.iter().filter(|c| !key_cols.contains(c)).collect();
    let change_conditions = non_key_cols
        .iter()
        .map(|c| {
            let qi = quote_ident(c);
            format!("(b.{qi} IS DISTINCT FROM o.{qi})")
        })
        .collect::<Vec<_>>()
        .join(" OR ");

    if change_conditions.is_empty() {
        return Ok(0);
    }

    let sql = format!(
        "SELECT COUNT(*) FROM {base_table} b JOIN {other_table} o ON {join_on} WHERE {change_conditions}"
    );

    let count: u64 = conn.query_row(&sql, [], |row| row.get(0))?;
    Ok(count as usize)
}

/// Execute a query and return rows as Vec<Row>.
fn query_rows(conn: &Connection, sql: &str, columns: &[String]) -> Result<Vec<Row>> {
    let mut stmt = conn.prepare(sql)?;
    let mut rows_out = Vec::new();

    let mut duckdb_rows = stmt.query([])?;
    while let Some(row) = duckdb_rows.next()? {
        let mut map = Row::new();
        for (i, col) in columns.iter().enumerate() {
            let value = get_value(row, i)?;
            map.insert(col.clone(), value);
        }
        rows_out.push(map);
    }

    Ok(rows_out)
}

/// Execute a modified-rows query and parse into ModifiedRow structs.
fn query_modified_rows(
    conn: &Connection,
    sql: &str,
    key_cols: &[String],
    non_key_cols: &[&String],
) -> Result<Vec<ModifiedRow>> {
    let mut stmt = conn.prepare(sql)?;
    let mut modified = Vec::new();

    let mut duckdb_rows = stmt.query([])?;
    while let Some(row) = duckdb_rows.next()? {
        let mut key = Row::new();
        for (i, col) in key_cols.iter().enumerate() {
            let value = get_value(row, i)?;
            key.insert(col.clone(), value);
        }

        let mut changes = Vec::new();
        let offset = key_cols.len();
        for (i, col) in non_key_cols.iter().enumerate() {
            let base_val = get_value(row, offset + i * 2)?;
            let other_val = get_value(row, offset + i * 2 + 1)?;
            if base_val != other_val {
                changes.push(ColumnChange {
                    column: col.to_string(),
                    base_value: base_val,
                    other_value: other_val,
                });
            }
        }

        if !changes.is_empty() {
            modified.push(ModifiedRow { key, changes });
        }
    }

    Ok(modified)
}

/// Extract a value from a DuckDB row as a serde_json::Value.
///
/// We cast to VARCHAR in the query for maximum compatibility, but when reading
/// directly from DuckDB rows, we try String→parse for precision (DECIMAL types
/// get truncated if read as i64).
fn get_value(row: &duckdb::Row, idx: usize) -> Result<serde_json::Value> {
    // Try string first — this handles VARCHAR, DECIMAL, DATE, TIMESTAMP, UUID,
    // and also works for INTEGER/BIGINT without truncation issues.
    if let Ok(v) = row.get::<_, Option<String>>(idx) {
        return Ok(match v {
            Some(s) => parse_string_value(s),
            None => serde_json::Value::Null,
        });
    }
    // Fallback for types that don't convert to string
    if let Ok(v) = row.get::<_, Option<i64>>(idx) {
        return Ok(match v {
            Some(n) => serde_json::Value::Number(n.into()),
            None => serde_json::Value::Null,
        });
    }
    if let Ok(v) = row.get::<_, Option<f64>>(idx) {
        return Ok(match v {
            Some(n) => serde_json::Number::from_f64(n)
                .map(serde_json::Value::Number)
                .unwrap_or(serde_json::Value::Null),
            None => serde_json::Value::Null,
        });
    }
    Ok(serde_json::Value::Null)
}

/// Parse a string value into the most appropriate JSON type.
fn parse_string_value(s: String) -> serde_json::Value {
    // Check for boolean literals
    if s == "true" {
        return serde_json::Value::Bool(true);
    }
    if s == "false" {
        return serde_json::Value::Bool(false);
    }
    // Try integer
    if let Ok(n) = s.parse::<i64>() {
        return serde_json::Value::Number(n.into());
    }
    // Try float (handles decimals like "9.99")
    if let Ok(n) = s.parse::<f64>() {
        if let Some(num) = serde_json::Number::from_f64(n) {
            return serde_json::Value::Number(num);
        }
    }
    serde_json::Value::String(s)
}
