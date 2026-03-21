use crate::connection::DualDatabase;
use crate::error::{DiffError, Result};
use crate::types::*;

/// Apply changes from a diff report onto the base database.
pub fn merge(dual: &DualDatabase, report: &DiffReport, strategy: &MergeStrategy) -> Result<MergeResult> {
    let conn = dual.conn();

    if report.summary.total_added + report.summary.total_removed + report.summary.total_modified == 0 {
        return Err(DiffError::NothingToMerge);
    }

    conn.execute_batch("BEGIN TRANSACTION")?;

    let result = (|| -> Result<MergeResult> {
        let mut table_results = Vec::new();
        let mut total_applied = 0;

        for table_diff in &report.tables {
            if !should_merge_table(&table_diff.table, strategy) {
                continue;
            }
            if table_diff.summary.total_changes() == 0 {
                continue;
            }

            let table_result = merge_table(conn, table_diff)?;
            total_applied += table_result.rows_inserted + table_result.rows_deleted + table_result.rows_updated;
            table_results.push(table_result);
        }

        Ok(MergeResult {
            tables: table_results,
            total_applied,
        })
    })();

    match result {
        Ok(r) => {
            conn.execute_batch("COMMIT")?;
            Ok(r)
        }
        Err(e) => {
            let _ = conn.execute_batch("ROLLBACK");
            Err(e)
        }
    }
}

fn should_merge_table(table_ref: &TableRef, strategy: &MergeStrategy) -> bool {
    match strategy {
        MergeStrategy::AcceptAll => true,
        MergeStrategy::AcceptTables(tables) => tables.iter().any(|t| t == &table_ref.name),
    }
}

fn merge_table(conn: &duckdb::Connection, table_diff: &TableDiff) -> Result<TableMergeResult> {
    let base_table = table_diff.table.qualified(DualDatabase::BASE_ALIAS);
    let other_table = table_diff.table.qualified(DualDatabase::OTHER_ALIAS);

    let mut rows_inserted = 0;
    let mut rows_deleted = 0;
    let mut rows_updated = 0;

    let key_cols = table_diff.key_strategy.key_columns();

    // Build explicit column list for INSERT ... SELECT to avoid column order issues
    let col_list = table_diff
        .columns
        .iter()
        .map(|c| quote_ident(c))
        .collect::<Vec<_>>()
        .join(", ");

    // Apply additions
    if !table_diff.added.is_empty() {
        if let Some(key_cols) = key_cols {
            // Use INSERT ... SELECT with explicit columns and key matching
            for row in &table_diff.added {
                let where_clause = key_cols
                    .iter()
                    .map(|k| {
                        let val = &row[k];
                        format!("{} = {}", quote_ident(k), value_to_sql(val))
                    })
                    .collect::<Vec<_>>()
                    .join(" AND ");

                let sql = format!(
                    "INSERT INTO {base_table} ({col_list}) SELECT {col_list} FROM {other_table} WHERE {where_clause}"
                );
                conn.execute_batch(&sql)?;
                rows_inserted += 1;
            }
        } else {
            // No primary key — insert row by row using VALUES
            for row in &table_diff.added {
                let cols = row
                    .keys()
                    .map(|k| quote_ident(k))
                    .collect::<Vec<_>>()
                    .join(", ");
                let vals = row
                    .values()
                    .map(value_to_sql)
                    .collect::<Vec<_>>()
                    .join(", ");
                let sql = format!("INSERT INTO {base_table} ({cols}) VALUES ({vals})");
                conn.execute_batch(&sql)?;
                rows_inserted += 1;
            }
        }
    }

    // Apply removals
    if !table_diff.removed.is_empty() {
        if let Some(key_cols) = key_cols {
            for row in &table_diff.removed {
                let where_clause = key_cols
                    .iter()
                    .map(|k| {
                        let val = &row[k];
                        format!("{} = {}", quote_ident(k), value_to_sql(val))
                    })
                    .collect::<Vec<_>>()
                    .join(" AND ");

                let sql = format!("DELETE FROM {base_table} WHERE {where_clause}");
                conn.execute_batch(&sql)?;
                rows_deleted += 1;
            }
        } else {
            // No primary key — match on all columns
            for row in &table_diff.removed {
                let where_clause = row
                    .iter()
                    .map(|(k, v)| {
                        if v.is_null() {
                            format!("{} IS NULL", quote_ident(k))
                        } else {
                            format!("{} = {}", quote_ident(k), value_to_sql(v))
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(" AND ");

                let sql = format!("DELETE FROM {base_table} WHERE {where_clause}");
                conn.execute_batch(&sql)?;
                rows_deleted += 1;
            }
        }
    }

    // Apply modifications (only possible with keys)
    if let Some(key_cols) = key_cols {
        for modified_row in &table_diff.modified {
            let set_clause = modified_row
                .changes
                .iter()
                .map(|c| format!("{} = {}", quote_ident(&c.column), value_to_sql(&c.other_value)))
                .collect::<Vec<_>>()
                .join(", ");

            let where_clause = key_cols
                .iter()
                .map(|k| {
                    let val = &modified_row.key[k];
                    format!("{} = {}", quote_ident(k), value_to_sql(val))
                })
                .collect::<Vec<_>>()
                .join(" AND ");

            let sql = format!("UPDATE {base_table} SET {set_clause} WHERE {where_clause}");
            conn.execute_batch(&sql)?;
            rows_updated += 1;
        }
    }

    Ok(TableMergeResult {
        table: table_diff.table.clone(),
        rows_inserted,
        rows_deleted,
        rows_updated,
    })
}

/// Convert a JSON value to a SQL literal.
pub(crate) fn value_to_sql(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Null => "NULL".to_string(),
        serde_json::Value::Bool(b) => b.to_string(),
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::String(s) => format!("'{}'", s.replace('\'', "''")),
        serde_json::Value::Array(_) | serde_json::Value::Object(_) => {
            format!("'{}'", v.to_string().replace('\'', "''"))
        }
    }
}
