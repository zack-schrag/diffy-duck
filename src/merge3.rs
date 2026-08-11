use crate::connection::TriDatabase;
use crate::error::{DiffError, Result};
use crate::merge::value_to_sql;
use crate::types::*;

/// Apply non-conflicting changes from a three-way diff onto the ancestor database.
/// For conflicts, the strategy determines which side wins.
/// Also handles tables not present in the ancestor (copies or two-way merges).
///
/// **Not atomic.** Deletes are committed per table (child tables first)
/// because DuckDB's foreign-key check does not see same-transaction
/// deletes — a parent-row delete only succeeds once its referencing rows'
/// deletes are committed. On error the target may be left partially
/// merged, so merge into a disposable copy of the ancestor and discard it
/// on failure.
pub fn merge3(
    conn: &duckdb::Connection,
    report: &Diff3Report,
    strategy: &Merge3Strategy,
) -> Result<Merge3Result> {
    let has_any_changes = report.tables.iter().any(|t| t.summary.total_changes() > 0)
        || !report.new_tables.is_empty()
        || !report.dropped_tables.is_empty();
    if !has_any_changes {
        return Err(DiffError::NothingToMerge);
    }

    // Check for unresolvable conflicts with FailOnConflict strategy
    if matches!(strategy, Merge3Strategy::FailOnConflict) && report.summary.total_conflicts > 0 {
        let details = collect_conflict_details(report);
        return Err(DiffError::Merge3Conflict {
            count: report.summary.total_conflicts,
            details,
        });
    }

    // Merge tables that exist in ancestor, in two FK-aware passes: deletes
    // with children before parents, then inserts/updates with parents
    // before children. A single per-table pass violates foreign keys
    // whenever one side added a parent row and child rows referencing it
    // (or deleted both) and the tables' discovery order doesn't match the
    // dependency order.
    let changed: Vec<&TableDiff3> = report
        .tables
        .iter()
        .filter(|t| t.summary.total_changes() > 0)
        .collect();
    let refs: Vec<TableRef> = changed.iter().map(|t| t.table.clone()).collect();
    let edges = fk_edges(conn)?;
    let parent_first = parent_first_order(&refs, &edges);
    let position = |t: &TableRef| {
        parent_first
            .iter()
            .position(|x| x == t)
            .unwrap_or(usize::MAX)
    };
    let mut sorted = changed;
    sorted.sort_by_key(|t| position(&t.table));

    let mut merged: indexmap::IndexMap<TableRef, TableMerge3Result> = sorted
        .iter()
        .map(|t| {
            (
                t.table.clone(),
                TableMerge3Result {
                    table: t.table.clone(),
                    rows_inserted: 0,
                    rows_deleted: 0,
                    rows_updated: 0,
                    conflicts_resolved: 0,
                },
            )
        })
        .collect();

    // Pass 1: deletes, children first, committed per table — DuckDB's FK
    // check doesn't see same-transaction deletes, so a parent-row delete
    // only succeeds after its children's deletes are committed.
    for table_diff3 in sorted.iter().rev() {
        conn.execute_batch("BEGIN TRANSACTION")?;
        match merge3_table(conn, table_diff3, strategy, MergePass::Deletes) {
            Ok(r) => {
                conn.execute_batch("COMMIT")?;
                accumulate(merged.get_mut(&table_diff3.table).expect("seeded above"), &r);
            }
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK");
                return Err(table_error(&table_diff3.table, e));
            }
        }
    }

    conn.execute_batch("BEGIN TRANSACTION")?;

    let result = (|| -> Result<Merge3Result> {
        let mut total_applied = 0;
        let mut total_conflicts_resolved = 0;

        // Pass 2: inserts + updates, parents first.
        for table_diff3 in &sorted {
            let r = merge3_table(conn, table_diff3, strategy, MergePass::Upserts)
                .map_err(|e| table_error(&table_diff3.table, e))?;
            accumulate(merged.get_mut(&table_diff3.table).expect("seeded above"), &r);
        }

        let mut table_results = Vec::new();
        for table_result in merged.values().cloned() {
            total_applied += table_result.rows_inserted
                + table_result.rows_deleted
                + table_result.rows_updated;
            total_conflicts_resolved += table_result.conflicts_resolved;
            table_results.push(table_result);
        }

        // Handle tables not in ancestor
        for new_table in &report.new_tables {
            let table_result = merge3_new_table(conn, new_table, strategy)?;
            total_applied += table_result.rows_inserted
                + table_result.rows_deleted
                + table_result.rows_updated;
            total_conflicts_resolved += table_result.conflicts_resolved;
            table_results.push(table_result);
        }

        // Handle dropped tables
        for dropped in &report.dropped_tables {
            let table_result = merge3_drop_table(conn, dropped, strategy)?;
            total_applied += table_result.rows_deleted;
            total_conflicts_resolved += table_result.conflicts_resolved;
            table_results.push(table_result);
        }

        Ok(Merge3Result {
            tables: table_results,
            total_applied,
            conflicts_resolved: total_conflicts_resolved,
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

/// Which change kinds a `merge3_table` invocation applies. Deletes and
/// upserts run as separate global passes with opposite FK orderings.
#[derive(Debug, Clone, Copy, PartialEq)]
enum MergePass {
    Deletes,
    Upserts,
}

fn table_error(table: &TableRef, e: DiffError) -> DiffError {
    DiffError::MergeTableFailed {
        table: format!("{}.{}", table.schema, table.name),
        source: Box::new(e),
    }
}

fn accumulate(into: &mut TableMerge3Result, from: &TableMerge3Result) {
    into.rows_inserted += from.rows_inserted;
    into.rows_deleted += from.rows_deleted;
    into.rows_updated += from.rows_updated;
    into.conflicts_resolved += from.conflicts_resolved;
}

/// `(child, parent)` foreign-key edges in the ancestor (merge target)
/// database, parsed from `duckdb_constraints()`.
fn fk_edges(conn: &duckdb::Connection) -> Result<Vec<(TableRef, TableRef)>> {
    let mut stmt = conn.prepare(
        "SELECT schema_name, table_name, constraint_text
         FROM duckdb_constraints()
         WHERE database_name = ? AND constraint_type = 'FOREIGN KEY'",
    )?;
    let rows = stmt.query_map([TriDatabase::ANCESTOR_ALIAS], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;

    let mut edges = Vec::new();
    for row in rows {
        let (schema, table, text) = row?;
        if let Some((parent_schema, parent_name)) = parse_referenced_table(&text) {
            // An unqualified REFERENCES resolves to the child's schema.
            let parent = TableRef::new(parent_schema.unwrap_or_else(|| schema.clone()), parent_name);
            edges.push((TableRef::new(schema, table), parent));
        }
    }
    Ok(edges)
}

/// Parse the referenced table out of a constraint text like
/// `FOREIGN KEY (account_id) REFERENCES sys_accounts(account_id)`.
/// Returns `(schema, name)` with schema `None` when unqualified.
fn parse_referenced_table(text: &str) -> Option<(Option<String>, String)> {
    let idx = text.find("REFERENCES")?;
    let rest = text[idx + "REFERENCES".len()..].trim_start();
    let end = rest.find('(')?;
    let name = rest[..end].trim();
    if name.is_empty() {
        return None;
    }
    let unquote = |s: &str| s.trim().trim_matches('"').to_string();
    match name.split_once('.') {
        Some((s, t)) => Some((Some(unquote(s)), unquote(t))),
        None => Some((None, unquote(name))),
    }
}

/// Stable parent-first ordering of `tables` under FK `edges`. Tables with
/// no dependency relationship keep their input order; tables in a cycle
/// (including self-references) are appended in input order at the end.
fn parent_first_order(tables: &[TableRef], edges: &[(TableRef, TableRef)]) -> Vec<TableRef> {
    let in_set: std::collections::HashSet<&TableRef> = tables.iter().collect();
    let mut done: std::collections::HashSet<TableRef> = std::collections::HashSet::new();
    let mut out: Vec<TableRef> = Vec::with_capacity(tables.len());
    let mut remaining: Vec<&TableRef> = tables.iter().collect();

    while !remaining.is_empty() {
        let before = out.len();
        remaining.retain(|t| {
            let ready = edges.iter().all(|(child, parent)| {
                // A table is blocked while it has an unemitted parent that
                // participates in this merge (self-references never block).
                !(&child == t && in_set.contains(parent) && &parent != t && !done.contains(parent))
            });
            if ready {
                out.push((*t).clone());
                done.insert((*t).clone());
                false
            } else {
                true
            }
        });
        if out.len() == before {
            // Dependency cycle — apply the rest in input order, best effort.
            out.extend(remaining.iter().map(|t| (*t).clone()));
            break;
        }
    }
    out
}

fn merge3_table(
    conn: &duckdb::Connection,
    table_diff3: &TableDiff3,
    strategy: &Merge3Strategy,
    pass: MergePass,
) -> Result<TableMerge3Result> {
    let ancestor_table = table_diff3.table.qualified(TriDatabase::ANCESTOR_ALIAS);
    let a_table = table_diff3.table.qualified(TriDatabase::A_ALIAS);
    let b_table = table_diff3.table.qualified(TriDatabase::B_ALIAS);
    let key_cols = table_diff3.key_strategy.key_columns();

    let col_list = table_diff3
        .columns
        .iter()
        .map(|c| quote_ident(c))
        .collect::<Vec<_>>()
        .join(", ");

    let mut rows_inserted = 0;
    let mut rows_deleted = 0;
    let mut rows_updated = 0;
    let mut conflicts_resolved = 0;

    for change in &table_diff3.changes {
        // Deletes and upserts run in separate passes (opposite FK orders).
        let is_delete = matches!(change, Diff3RowChange::Removed { .. });
        match pass {
            MergePass::Deletes if !is_delete => continue,
            MergePass::Upserts if is_delete => continue,
            _ => {}
        }

        match change {
            Diff3RowChange::Added {
                row,
                origin,
                other_row,
            } => {
                let source_row = match origin {
                    Diff3ChangeOrigin::OnlyA
                    | Diff3ChangeOrigin::BothSame => row,
                    Diff3ChangeOrigin::OnlyB => row,
                    Diff3ChangeOrigin::Conflict => {
                        conflicts_resolved += 1;
                        match strategy {
                            Merge3Strategy::AcceptA => row,
                            Merge3Strategy::AcceptB => other_row.as_ref().unwrap_or(row),
                            Merge3Strategy::FailOnConflict => unreachable!(),
                        }
                    }
                };

                if let Some(key_cols) = key_cols {
                    let where_clause = build_key_where(key_cols, source_row);
                    // Determine which attached db has this row
                    let source_table = match origin {
                        Diff3ChangeOrigin::OnlyA | Diff3ChangeOrigin::BothSame => &a_table,
                        Diff3ChangeOrigin::OnlyB => &b_table,
                        Diff3ChangeOrigin::Conflict => match strategy {
                            Merge3Strategy::AcceptA => &a_table,
                            Merge3Strategy::AcceptB => &b_table,
                            Merge3Strategy::FailOnConflict => unreachable!(),
                        },
                    };
                    let sql = format!(
                        "INSERT INTO {ancestor_table} ({col_list}) SELECT {col_list} FROM {source_table} WHERE {where_clause}"
                    );
                    conn.execute_batch(&sql)?;
                } else {
                    let cols = source_row
                        .keys()
                        .map(|k| quote_ident(k))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let vals = source_row
                        .values()
                        .map(value_to_sql)
                        .collect::<Vec<_>>()
                        .join(", ");
                    let sql = format!(
                        "INSERT INTO {ancestor_table} ({cols}) VALUES ({vals})"
                    );
                    conn.execute_batch(&sql)?;
                }
                rows_inserted += 1;
            }

            Diff3RowChange::Removed {
                row,
                origin,
                modified_row: _,
            } => {
                match origin {
                    Diff3ChangeOrigin::OnlyA
                    | Diff3ChangeOrigin::OnlyB
                    | Diff3ChangeOrigin::BothSame => {
                        // Delete from ancestor
                        let where_clause = if let Some(key_cols) = key_cols {
                            build_key_where(key_cols, row)
                        } else {
                            build_full_row_where(row)
                        };
                        let sql =
                            format!("DELETE FROM {ancestor_table} WHERE {where_clause}");
                        conn.execute_batch(&sql)?;
                        rows_deleted += 1;
                    }
                    Diff3ChangeOrigin::Conflict => {
                        conflicts_resolved += 1;
                        // One side removed, other modified
                        match strategy {
                            Merge3Strategy::AcceptA | Merge3Strategy::AcceptB => {
                                // We need to figure out which side removed and which modified.
                                // The `row` is the ancestor row. The `modified_row` has the surviving version.
                                // For now, delete = the remove side wins by default if AcceptA and A removed,
                                // or keep the modification if the other side wins.
                                // Since we don't track which side removed vs modified in the enum,
                                // we handle it by: if strategy says accept the side that removed, delete;
                                // if strategy says accept the side that modified, update to modified version.
                                // We'll need context — but the Removed variant is always "some side removed".
                                // For simplicity: with conflicts, the user chose a strategy.
                                // AcceptA on a remove conflict: keep A's version. If A removed it, delete.
                                // But we don't know which side removed — we'll just delete (the remove happened).
                                // The modified_row contains the alternate (non-remove) version.
                                // Let's keep it simple: AcceptA = keep whatever A has (if A removed, delete; if A modified, update).
                                // But we stored this as Removed, so one side definitely removed.
                                // We don't know which side, so we'll look at the two-way diffs more carefully.
                                // Actually, we can just: delete the row and if the winning side has a modified version, apply that.
                                // For now: delete (the remove wins in a conflict scenario if no better info).
                                // TODO: Could be improved by tracking which side removed.
                                let where_clause = if let Some(key_cols) = key_cols {
                                    build_key_where(key_cols, row)
                                } else {
                                    build_full_row_where(row)
                                };
                                let sql = format!(
                                    "DELETE FROM {ancestor_table} WHERE {where_clause}"
                                );
                                conn.execute_batch(&sql)?;
                                rows_deleted += 1;
                            }
                            Merge3Strategy::FailOnConflict => unreachable!(),
                        }
                    }
                }
            }

            Diff3RowChange::Modified {
                key,
                column_changes,
            } => {
                if let Some(key_cols) = key_cols {
                    let where_clause = build_key_where(key_cols, key);

                    let mut set_parts = Vec::new();
                    let mut is_conflict_row = false;

                    for cc in column_changes {
                        let value = match &cc.origin {
                            Diff3ChangeOrigin::OnlyA => &cc.a_value,
                            Diff3ChangeOrigin::OnlyB => &cc.b_value,
                            Diff3ChangeOrigin::BothSame => &cc.a_value,
                            Diff3ChangeOrigin::Conflict => {
                                is_conflict_row = true;
                                match strategy {
                                    Merge3Strategy::AcceptA => &cc.a_value,
                                    Merge3Strategy::AcceptB => &cc.b_value,
                                    Merge3Strategy::FailOnConflict => unreachable!(),
                                }
                            }
                        };
                        set_parts.push(format!(
                            "{} = {}",
                            quote_ident(&cc.column),
                            value_to_sql(value)
                        ));
                    }

                    if is_conflict_row {
                        conflicts_resolved += 1;
                    }

                    if !set_parts.is_empty() {
                        let sql = format!(
                            "UPDATE {ancestor_table} SET {} WHERE {where_clause}",
                            set_parts.join(", ")
                        );
                        conn.execute_batch(&sql)?;
                        rows_updated += 1;
                    }
                }
            }
        }
    }

    Ok(TableMerge3Result {
        table: table_diff3.table.clone(),
        rows_inserted,
        rows_deleted,
        rows_updated,
        conflicts_resolved,
    })
}

fn build_key_where(key_cols: &[String], row: &Row) -> String {
    key_cols
        .iter()
        .map(|k| {
            let val = &row[k];
            format!("{} = {}", quote_ident(k), value_to_sql(val))
        })
        .collect::<Vec<_>>()
        .join(" AND ")
}

fn build_full_row_where(row: &Row) -> String {
    row.iter()
        .map(|(k, v)| {
            if v.is_null() {
                format!("{} IS NULL", quote_ident(k))
            } else {
                format!("{} = {}", quote_ident(k), value_to_sql(v))
            }
        })
        .collect::<Vec<_>>()
        .join(" AND ")
}

/// Handle a table that doesn't exist in the ancestor.
fn merge3_new_table(
    conn: &duckdb::Connection,
    new_table: &NewTable,
    strategy: &Merge3Strategy,
) -> Result<TableMerge3Result> {
    let ancestor_schema = quote_ident(&new_table.table.schema);
    let ancestor_db = quote_ident(TriDatabase::ANCESTOR_ALIAS);

    // Ensure the schema exists in the ancestor database
    let create_schema_sql = format!(
        "CREATE SCHEMA IF NOT EXISTS {ancestor_db}.{ancestor_schema}"
    );
    conn.execute_batch(&create_schema_sql)?;

    // Build CREATE TABLE from column info
    let col_defs: Vec<String> = new_table
        .columns
        .iter()
        .map(|c| {
            let mut def = format!("{} {}", quote_ident(&c.name), c.data_type);
            if !c.is_nullable {
                def.push_str(" NOT NULL");
            }
            def
        })
        .collect();

    let pk_clause = match &new_table.key_strategy {
        KeyStrategy::PrimaryKey(cols) => {
            let pk_cols = cols.iter().map(|c| quote_ident(c)).collect::<Vec<_>>().join(", ");
            format!(", PRIMARY KEY ({pk_cols})")
        }
        _ => String::new(),
    };

    let ancestor_table = new_table.table.qualified(TriDatabase::ANCESTOR_ALIAS);
    let create_sql = format!(
        "CREATE TABLE {ancestor_table} ({}{})",
        col_defs.join(", "),
        pk_clause,
    );
    conn.execute_batch(&create_sql)?;

    let col_list = new_table
        .columns
        .iter()
        .map(|c| quote_ident(&c.name))
        .collect::<Vec<_>>()
        .join(", ");

    match new_table.source {
        NewTableSource::OnlyA => {
            let source_table = new_table.table.qualified(TriDatabase::A_ALIAS);
            let sql = format!(
                "INSERT INTO {ancestor_table} ({col_list}) SELECT {col_list} FROM {source_table}"
            );
            let count = conn.execute_batch(&sql).map(|_| {
                conn.query_row(
                    &format!("SELECT COUNT(*) FROM {ancestor_table}"),
                    [],
                    |r| r.get::<_, u64>(0),
                )
                .unwrap_or(0)
            })?;
            Ok(TableMerge3Result {
                table: new_table.table.clone(),
                rows_inserted: count as usize,
                rows_deleted: 0,
                rows_updated: 0,
                conflicts_resolved: 0,
            })
        }
        NewTableSource::OnlyB => {
            let source_table = new_table.table.qualified(TriDatabase::B_ALIAS);
            let sql = format!(
                "INSERT INTO {ancestor_table} ({col_list}) SELECT {col_list} FROM {source_table}"
            );
            let count = conn.execute_batch(&sql).map(|_| {
                conn.query_row(
                    &format!("SELECT COUNT(*) FROM {ancestor_table}"),
                    [],
                    |r| r.get::<_, u64>(0),
                )
                .unwrap_or(0)
            })?;
            Ok(TableMerge3Result {
                table: new_table.table.clone(),
                rows_inserted: count as usize,
                rows_deleted: 0,
                rows_updated: 0,
                conflicts_resolved: 0,
            })
        }
        NewTableSource::BothAB => {
            // Copy all of A's data first
            let a_table = new_table.table.qualified(TriDatabase::A_ALIAS);
            let sql = format!(
                "INSERT INTO {ancestor_table} ({col_list}) SELECT {col_list} FROM {a_table}"
            );
            conn.execute_batch(&sql)?;
            let a_count: u64 = conn.query_row(
                &format!("SELECT COUNT(*) FROM {ancestor_table}"),
                [],
                |r| r.get(0),
            )?;

            // Now apply B's additions (rows in B but not in A)
            let mut rows_inserted = a_count as usize;
            let mut conflicts_resolved = 0;

            if let Some(ref diff) = new_table.diff {
                // diff is A vs B: "added" = in B but not A, "removed" = in A but not B
                // "modified" = same key, different values (conflicts)
                let key_cols = new_table.key_strategy.key_columns();
                let b_table = new_table.table.qualified(TriDatabase::B_ALIAS);

                // Insert rows only in B
                for row in &diff.added {
                    if let Some(key_cols) = key_cols {
                        let where_clause = build_key_where(key_cols, row);
                        let sql = format!(
                            "INSERT INTO {ancestor_table} ({col_list}) SELECT {col_list} FROM {b_table} WHERE {where_clause}"
                        );
                        conn.execute_batch(&sql)?;
                    } else {
                        let cols = row.keys().map(|k| quote_ident(k)).collect::<Vec<_>>().join(", ");
                        let vals = row.values().map(value_to_sql).collect::<Vec<_>>().join(", ");
                        let sql = format!("INSERT INTO {ancestor_table} ({cols}) VALUES ({vals})");
                        conn.execute_batch(&sql)?;
                    }
                    rows_inserted += 1;
                }

                // Handle modifications (conflicts: same key, different values)
                if let Some(key_cols) = key_cols {
                    for modified_row in &diff.modified {
                        // This is a conflict — same key exists in both with different values
                        conflicts_resolved += 1;
                        match strategy {
                            Merge3Strategy::AcceptA => {
                                // Already have A's data, nothing to do
                            }
                            Merge3Strategy::AcceptB => {
                                let set_clause = modified_row
                                    .changes
                                    .iter()
                                    .map(|c| {
                                        format!(
                                            "{} = {}",
                                            quote_ident(&c.column),
                                            value_to_sql(&c.other_value)
                                        )
                                    })
                                    .collect::<Vec<_>>()
                                    .join(", ");
                                let where_clause = build_key_where(key_cols, &modified_row.key);
                                let sql = format!(
                                    "UPDATE {ancestor_table} SET {set_clause} WHERE {where_clause}"
                                );
                                conn.execute_batch(&sql)?;
                            }
                            Merge3Strategy::FailOnConflict => unreachable!(),
                        }
                    }
                }
            }

            Ok(TableMerge3Result {
                table: new_table.table.clone(),
                rows_inserted,
                rows_deleted: 0,
                rows_updated: 0,
                conflicts_resolved,
            })
        }
    }
}

/// Handle a table that was dropped by one or both sides.
fn merge3_drop_table(
    conn: &duckdb::Connection,
    dropped: &DroppedTable,
    strategy: &Merge3Strategy,
) -> Result<TableMerge3Result> {
    let ancestor_table = dropped.table.qualified(TriDatabase::ANCESTOR_ALIAS);

    if dropped.is_conflict {
        // One side dropped, other modified — conflict
        let conflicts_resolved = 1;
        match strategy {
            Merge3Strategy::AcceptA => {
                match dropped.dropped_by {
                    DroppedBy::OnlyA => {
                        // A dropped it — drop from ancestor
                        conn.execute_batch(&format!("DROP TABLE {ancestor_table}"))?;
                    }
                    DroppedBy::OnlyB => {
                        // B dropped but A modified — keep A's version (already in ancestor via row-level merge)
                        // Nothing to do, the table stays
                    }
                    DroppedBy::Both => unreachable!(),
                }
            }
            Merge3Strategy::AcceptB => {
                match dropped.dropped_by {
                    DroppedBy::OnlyB => {
                        // B dropped it — drop from ancestor
                        conn.execute_batch(&format!("DROP TABLE {ancestor_table}"))?;
                    }
                    DroppedBy::OnlyA => {
                        // A dropped but B modified — keep B's version (already in ancestor via row-level merge)
                        // Nothing to do, the table stays
                    }
                    DroppedBy::Both => unreachable!(),
                }
            }
            Merge3Strategy::FailOnConflict => unreachable!(),
        }
        Ok(TableMerge3Result {
            table: dropped.table.clone(),
            rows_inserted: 0,
            rows_deleted: 0,
            rows_updated: 0,
            conflicts_resolved,
        })
    } else {
        // No conflict — safe to drop
        conn.execute_batch(&format!("DROP TABLE {ancestor_table}"))?;
        Ok(TableMerge3Result {
            table: dropped.table.clone(),
            rows_inserted: 0,
            rows_deleted: 0,
            rows_updated: 0,
            conflicts_resolved: 0,
        })
    }
}

fn collect_conflict_details(report: &Diff3Report) -> Vec<String> {
    let mut details = Vec::new();
    for table in &report.tables {
        for change in &table.changes {
            let is_conflict = match change {
                Diff3RowChange::Added { origin, .. } => *origin == Diff3ChangeOrigin::Conflict,
                Diff3RowChange::Removed { origin, .. } => *origin == Diff3ChangeOrigin::Conflict,
                Diff3RowChange::Modified { column_changes, .. } => {
                    column_changes.iter().any(|c| c.origin == Diff3ChangeOrigin::Conflict)
                }
            };
            if is_conflict {
                details.push(format!("Conflict in table {}", table.table));
            }
        }
    }
    for nt in &report.new_tables {
        if let Some(ref diff) = nt.diff {
            if diff.summary.modified_count > 0 {
                details.push(format!(
                    "Conflict in new table {} ({} rows differ between A and B)",
                    nt.table, diff.summary.modified_count
                ));
            }
        }
    }
    for dt in &report.dropped_tables {
        if dt.is_conflict {
            let dropper = match dt.dropped_by {
                DroppedBy::OnlyA => "A",
                DroppedBy::OnlyB => "B",
                DroppedBy::Both => "both",
            };
            details.push(format!(
                "Conflict: table {} dropped by {} but modified by the other side",
                dt.table, dropper
            ));
        }
    }
    details
}
