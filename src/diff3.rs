use std::collections::{HashMap, HashSet};

use crate::connection::TriDatabase;
use crate::diff;
use crate::error::Result;
use crate::types::*;

/// Compute a three-way diff between an ancestor and two diverged databases.
///
/// Runs diff(ancestor, a) and diff(ancestor, b), then correlates the results
/// to classify each change as OnlyA, OnlyB, BothSame, or Conflict.
/// Also handles tables not present in the ancestor.
pub fn diff3(tri: &TriDatabase, options: &DiffOptions) -> Result<Diff3Report> {
    let conn = tri.conn();

    let diff_a = diff::diff_with_aliases(
        conn,
        TriDatabase::ANCESTOR_ALIAS,
        TriDatabase::A_ALIAS,
        options,
    )?;
    let diff_b = diff::diff_with_aliases(
        conn,
        TriDatabase::ANCESTOR_ALIAS,
        TriDatabase::B_ALIAS,
        options,
    )?;

    // Discover tables not in ancestor
    let a_new: HashSet<&TableRef> = diff_a.other_only_tables.iter().collect();
    let b_new: HashSet<&TableRef> = diff_b.other_only_tables.iter().collect();

    let mut new_tables = Vec::new();

    // Tables only in A (not in ancestor, not in B)
    for table_ref in &a_new {
        if !b_new.contains(table_ref) {
            let info = crate::schema::discover_table_info(conn, TriDatabase::A_ALIAS, table_ref)?;
            new_tables.push(NewTable {
                table: (*table_ref).clone(),
                source: NewTableSource::OnlyA,
                diff: None,
                columns: info.columns,
                key_strategy: info.key_strategy,
            });
        }
    }

    // Tables only in B (not in ancestor, not in A)
    for table_ref in &b_new {
        if !a_new.contains(table_ref) {
            let info = crate::schema::discover_table_info(conn, TriDatabase::B_ALIAS, table_ref)?;
            new_tables.push(NewTable {
                table: (*table_ref).clone(),
                source: NewTableSource::OnlyB,
                diff: None,
                columns: info.columns,
                key_strategy: info.key_strategy,
            });
        }
    }

    // Tables in both A and B but not ancestor — run two-way diff(A, B)
    for table_ref in &a_new {
        if b_new.contains(table_ref) {
            let diff_ab = diff::diff_with_aliases(
                conn,
                TriDatabase::A_ALIAS,
                TriDatabase::B_ALIAS,
                options,
            )?;
            // Find the specific table diff
            let table_diff = diff_ab.tables.iter().find(|t| &t.table == *table_ref).cloned();
            let info = crate::schema::discover_table_info(conn, TriDatabase::A_ALIAS, table_ref)?;
            new_tables.push(NewTable {
                table: (*table_ref).clone(),
                source: NewTableSource::BothAB,
                diff: table_diff,
                columns: info.columns,
                key_strategy: info.key_strategy,
            });
        }
    }

    // Discover tables dropped from ancestor
    // diff_a.base_only_tables = in ancestor but not A (A dropped them)
    // diff_b.base_only_tables = in ancestor but not B (B dropped them)
    let a_dropped: HashSet<&TableRef> = diff_a.base_only_tables.iter().collect();
    let b_dropped: HashSet<&TableRef> = diff_b.base_only_tables.iter().collect();

    let mut dropped_tables = Vec::new();

    for table_ref in &a_dropped {
        if b_dropped.contains(table_ref) {
            // Both sides dropped it — no conflict
            dropped_tables.push(DroppedTable {
                table: (*table_ref).clone(),
                dropped_by: DroppedBy::Both,
                is_conflict: false,
                modifications: None,
            });
        } else {
            // A dropped, B still has it — check if B modified any rows
            let b_diff = diff_b.tables.iter().find(|t| &t.table == *table_ref);
            let has_changes = b_diff.map_or(false, |d| d.summary.total_changes() > 0);
            dropped_tables.push(DroppedTable {
                table: (*table_ref).clone(),
                dropped_by: DroppedBy::OnlyA,
                is_conflict: has_changes,
                modifications: if has_changes { b_diff.cloned() } else { None },
            });
        }
    }

    for table_ref in &b_dropped {
        if !a_dropped.contains(table_ref) {
            // B dropped, A still has it — check if A modified any rows
            let a_diff = diff_a.tables.iter().find(|t| &t.table == *table_ref);
            let has_changes = a_diff.map_or(false, |d| d.summary.total_changes() > 0);
            dropped_tables.push(DroppedTable {
                table: (*table_ref).clone(),
                dropped_by: DroppedBy::OnlyB,
                is_conflict: has_changes,
                modifications: if has_changes { a_diff.cloned() } else { None },
            });
        }
    }

    correlate_diffs(&diff_a, &diff_b, new_tables, dropped_tables)
}

/// Correlate two two-way diffs into a three-way diff report.
fn correlate_diffs(
    diff_a: &DiffReport,
    diff_b: &DiffReport,
    new_tables: Vec<NewTable>,
    dropped_tables: Vec<DroppedTable>,
) -> Result<Diff3Report> {
    // Build lookup maps for table diffs by TableRef
    let a_by_table: HashMap<&TableRef, &TableDiff> =
        diff_a.tables.iter().map(|t| (&t.table, t)).collect();
    let b_by_table: HashMap<&TableRef, &TableDiff> =
        diff_b.tables.iter().map(|t| (&t.table, t)).collect();

    // All table refs from both diffs
    let all_tables: HashSet<&TableRef> = a_by_table
        .keys()
        .chain(b_by_table.keys())
        .copied()
        .collect();

    let mut table_diffs = Vec::new();
    let mut total_conflicts = 0;
    let mut total_non_conflicting = 0;

    for table_ref in all_tables {
        let a_diff = a_by_table.get(table_ref).copied();
        let b_diff = b_by_table.get(table_ref).copied();

        let table_diff3 = match (a_diff, b_diff) {
            (Some(a), Some(b)) => correlate_table(a, b)?,
            (Some(a), None) => one_side_only_table(a, true),
            (None, Some(b)) => one_side_only_table(b, false),
            (None, None) => continue,
        };

        total_conflicts += table_diff3.summary.conflicts;
        total_non_conflicting += table_diff3.summary.total_changes() - table_diff3.summary.conflicts;
        table_diffs.push(table_diff3);
    }

    // Count conflicts from new tables (BothAB with diffs)
    for nt in &new_tables {
        if let Some(ref td) = nt.diff {
            total_conflicts += td.summary.modified_count; // same-key different values = conflicts
            total_non_conflicting += td.summary.added_count + td.summary.removed_count;
        }
    }

    // Count conflicts from dropped tables
    let drop_conflicts = dropped_tables.iter().filter(|dt| dt.is_conflict).count();
    total_conflicts += drop_conflicts;
    let non_conflict_drops = dropped_tables.len() - drop_conflicts;
    total_non_conflicting += non_conflict_drops;

    let tables_with_changes = table_diffs
        .iter()
        .filter(|t| t.summary.total_changes() > 0)
        .count();

    // a_only/b_only now only contains tables that are truly exclusive (not in new_tables)
    let new_table_refs: HashSet<&TableRef> = new_tables.iter().map(|nt| &nt.table).collect();
    let a_only: Vec<TableRef> = diff_a
        .other_only_tables
        .iter()
        .filter(|t| !new_table_refs.contains(t))
        .cloned()
        .collect();
    let b_only: Vec<TableRef> = diff_b
        .other_only_tables
        .iter()
        .filter(|t| !new_table_refs.contains(t))
        .cloned()
        .collect();

    // ancestor_only: tables in ancestor dropped by BOTH sides (not just one)
    let dropped_refs: HashSet<&TableRef> = dropped_tables.iter().map(|dt| &dt.table).collect();
    let ancestor_only: Vec<TableRef> = diff_a
        .base_only_tables
        .iter()
        .chain(diff_b.base_only_tables.iter())
        .filter(|t| !dropped_refs.contains(t))
        .cloned()
        .collect();

    let new_table_count = new_tables.len();
    let dropped_count = dropped_tables.len();
    let tables_compared = table_diffs.len() + new_table_count + dropped_count;

    Ok(Diff3Report {
        ancestor_path: String::new(),
        a_path: String::new(),
        b_path: String::new(),
        tables: table_diffs,
        new_tables,
        dropped_tables,
        ancestor_only_tables: ancestor_only,
        a_only_tables: a_only,
        b_only_tables: b_only,
        summary: Diff3Summary {
            tables_compared,
            tables_with_changes: tables_with_changes + new_table_count + dropped_count,
            total_conflicts,
            total_non_conflicting,
        },
    })
}

/// When only one side has changes for a table.
fn one_side_only_table(side_diff: &TableDiff, is_a: bool) -> TableDiff3 {
    let mut summary = TableDiff3Summary::default();
    let mut changes = Vec::new();

    for row in &side_diff.added {
        let origin = if is_a {
            summary.added_a += 1;
            Diff3ChangeOrigin::OnlyA
        } else {
            summary.added_b += 1;
            Diff3ChangeOrigin::OnlyB
        };
        changes.push(Diff3RowChange::Added {
            row: row.clone(),
            origin,
            other_row: None,
        });
    }

    for row in &side_diff.removed {
        let origin = if is_a {
            summary.removed_a += 1;
            Diff3ChangeOrigin::OnlyA
        } else {
            summary.removed_b += 1;
            Diff3ChangeOrigin::OnlyB
        };
        changes.push(Diff3RowChange::Removed {
            row: row.clone(),
            origin,
            modified_row: None,
            removed_by: Some(if is_a { Diff3Side::A } else { Diff3Side::B }),
        });
    }

    for m in &side_diff.modified {
        if is_a {
            summary.modified_a += 1;
        } else {
            summary.modified_b += 1;
        }
        let column_changes = m
            .changes
            .iter()
            .map(|c| Diff3ColumnChange {
                column: c.column.clone(),
                ancestor_value: c.base_value.clone(),
                a_value: if is_a {
                    c.other_value.clone()
                } else {
                    c.base_value.clone()
                },
                b_value: if is_a {
                    c.base_value.clone()
                } else {
                    c.other_value.clone()
                },
                origin: if is_a {
                    Diff3ChangeOrigin::OnlyA
                } else {
                    Diff3ChangeOrigin::OnlyB
                },
            })
            .collect();
        changes.push(Diff3RowChange::Modified {
            key: m.key.clone(),
            column_changes,
        });
    }

    TableDiff3 {
        table: side_diff.table.clone(),
        key_strategy: side_diff.key_strategy.clone(),
        columns: side_diff.columns.clone(),
        changes,
        summary,
    }
}

/// Serialize a row's key columns into a string for use as a HashMap key.
fn row_key_string(row: &Row, key_cols: &[String]) -> String {
    key_cols
        .iter()
        .map(|k| format!("{}={}", k, row.get(k).map(|v| v.to_string()).unwrap_or_default()))
        .collect::<Vec<_>>()
        .join(",")
}

/// Correlate two table diffs into a three-way table diff.
fn correlate_table(a_diff: &TableDiff, b_diff: &TableDiff) -> Result<TableDiff3> {
    let key_cols = a_diff.key_strategy.key_columns();

    match key_cols {
        Some(key_cols) => correlate_keyed_table(a_diff, b_diff, key_cols),
        None => correlate_keyless_table(a_diff, b_diff),
    }
}

fn correlate_keyed_table(
    a_diff: &TableDiff,
    b_diff: &TableDiff,
    key_cols: &[String],
) -> Result<TableDiff3> {
    let mut summary = TableDiff3Summary::default();
    let mut changes = Vec::new();

    // Index A's changes by key
    let a_added: HashMap<String, &Row> = a_diff
        .added
        .iter()
        .map(|r| (row_key_string(r, key_cols), r))
        .collect();
    let a_removed: HashMap<String, &Row> = a_diff
        .removed
        .iter()
        .map(|r| (row_key_string(r, key_cols), r))
        .collect();
    let a_modified: HashMap<String, &ModifiedRow> = a_diff
        .modified
        .iter()
        .map(|m| (row_key_string(&m.key, key_cols), m))
        .collect();

    // Index B's changes by key
    let b_added: HashMap<String, &Row> = b_diff
        .added
        .iter()
        .map(|r| (row_key_string(r, key_cols), r))
        .collect();
    let b_removed: HashMap<String, &Row> = b_diff
        .removed
        .iter()
        .map(|r| (row_key_string(r, key_cols), r))
        .collect();
    let b_modified: HashMap<String, &ModifiedRow> = b_diff
        .modified
        .iter()
        .map(|m| (row_key_string(&m.key, key_cols), m))
        .collect();

    // All keys that had any change
    let all_keys: HashSet<&String> = a_added
        .keys()
        .chain(a_removed.keys())
        .chain(a_modified.keys())
        .chain(b_added.keys())
        .chain(b_removed.keys())
        .chain(b_modified.keys())
        .collect();

    for key_str in all_keys {
        let in_a_added = a_added.get(key_str);
        let in_a_removed = a_removed.get(key_str);
        let in_a_modified = a_modified.get(key_str);
        let in_b_added = b_added.get(key_str);
        let in_b_removed = b_removed.get(key_str);
        let in_b_modified = b_modified.get(key_str);

        match (
            in_a_added,
            in_a_removed,
            in_a_modified,
            in_b_added,
            in_b_removed,
            in_b_modified,
        ) {
            // Added in A only
            (Some(row), _, _, None, None, None) => {
                summary.added_a += 1;
                changes.push(Diff3RowChange::Added {
                    row: (*row).clone(),
                    origin: Diff3ChangeOrigin::OnlyA,
                    other_row: None,
                });
            }
            // Added in B only
            (None, None, None, Some(row), _, _) => {
                summary.added_b += 1;
                changes.push(Diff3RowChange::Added {
                    row: (*row).clone(),
                    origin: Diff3ChangeOrigin::OnlyB,
                    other_row: None,
                });
            }
            // Added in both — check if same values
            (Some(a_row), _, _, Some(b_row), _, _) => {
                if rows_equal(a_row, b_row) {
                    summary.added_both += 1;
                    changes.push(Diff3RowChange::Added {
                        row: (*a_row).clone(),
                        origin: Diff3ChangeOrigin::BothSame,
                        other_row: None,
                    });
                } else {
                    summary.conflicts += 1;
                    changes.push(Diff3RowChange::Added {
                        row: (*a_row).clone(),
                        origin: Diff3ChangeOrigin::Conflict,
                        other_row: Some((*b_row).clone()),
                    });
                }
            }
            // Removed in A only
            (_, Some(row), _, None, None, None) => {
                summary.removed_a += 1;
                changes.push(Diff3RowChange::Removed {
                    row: (*row).clone(),
                    origin: Diff3ChangeOrigin::OnlyA,
                    modified_row: None,
                    removed_by: Some(Diff3Side::A),
                });
            }
            // Removed in B only
            (None, None, None, _, Some(row), _) => {
                summary.removed_b += 1;
                changes.push(Diff3RowChange::Removed {
                    row: (*row).clone(),
                    origin: Diff3ChangeOrigin::OnlyB,
                    modified_row: None,
                    removed_by: Some(Diff3Side::B),
                });
            }
            // Removed in both
            (_, Some(a_row), _, _, Some(_), _) => {
                summary.removed_both += 1;
                changes.push(Diff3RowChange::Removed {
                    row: (*a_row).clone(),
                    origin: Diff3ChangeOrigin::BothSame,
                    modified_row: None,
                    removed_by: None,
                });
            }
            // Removed in A, modified in B — conflict
            (_, Some(row), _, _, _, Some(b_mod)) => {
                summary.conflicts += 1;
                // Reconstruct B's version of the row from ancestor + changes
                let modified_row = reconstruct_modified_row(row, &b_mod.changes);
                changes.push(Diff3RowChange::Removed {
                    row: (*row).clone(),
                    origin: Diff3ChangeOrigin::Conflict,
                    modified_row: Some(modified_row),
                    removed_by: Some(Diff3Side::A),
                });
            }
            // Modified in A, removed in B — conflict
            (_, _, Some(a_mod), _, Some(row), _) => {
                summary.conflicts += 1;
                let modified_row = reconstruct_modified_row(row, &a_mod.changes);
                changes.push(Diff3RowChange::Removed {
                    row: (*row).clone(),
                    origin: Diff3ChangeOrigin::Conflict,
                    modified_row: Some(modified_row),
                    removed_by: Some(Diff3Side::B),
                });
            }
            // Modified in A only
            (_, _, Some(a_mod), None, None, None) => {
                summary.modified_a += 1;
                let column_changes = a_mod
                    .changes
                    .iter()
                    .map(|c| Diff3ColumnChange {
                        column: c.column.clone(),
                        ancestor_value: c.base_value.clone(),
                        a_value: c.other_value.clone(),
                        b_value: c.base_value.clone(),
                        origin: Diff3ChangeOrigin::OnlyA,
                    })
                    .collect();
                changes.push(Diff3RowChange::Modified {
                    key: a_mod.key.clone(),
                    column_changes,
                });
            }
            // Modified in B only
            (None, None, None, _, _, Some(b_mod)) => {
                summary.modified_b += 1;
                let column_changes = b_mod
                    .changes
                    .iter()
                    .map(|c| Diff3ColumnChange {
                        column: c.column.clone(),
                        ancestor_value: c.base_value.clone(),
                        a_value: c.base_value.clone(),
                        b_value: c.other_value.clone(),
                        origin: Diff3ChangeOrigin::OnlyB,
                    })
                    .collect();
                changes.push(Diff3RowChange::Modified {
                    key: b_mod.key.clone(),
                    column_changes,
                });
            }
            // Modified in both — compare per-column
            (_, _, Some(a_mod), _, _, Some(b_mod)) => {
                let (col_changes, has_conflict) =
                    correlate_modifications(a_mod, b_mod);
                if has_conflict {
                    summary.conflicts += 1;
                } else {
                    summary.modified_both += 1;
                }
                changes.push(Diff3RowChange::Modified {
                    key: a_mod.key.clone(),
                    column_changes: col_changes,
                });
            }
            // Fallthrough (shouldn't happen)
            _ => {}
        }
    }

    Ok(TableDiff3 {
        table: a_diff.table.clone(),
        key_strategy: a_diff.key_strategy.clone(),
        columns: a_diff.columns.clone(),
        changes,
        summary,
    })
}

/// Compare two modifications of the same row, per-column.
fn correlate_modifications(
    a_mod: &ModifiedRow,
    b_mod: &ModifiedRow,
) -> (Vec<Diff3ColumnChange>, bool) {
    let a_changes: HashMap<&str, &ColumnChange> = a_mod
        .changes
        .iter()
        .map(|c| (c.column.as_str(), c))
        .collect();
    let b_changes: HashMap<&str, &ColumnChange> = b_mod
        .changes
        .iter()
        .map(|c| (c.column.as_str(), c))
        .collect();

    let all_cols: HashSet<&str> = a_changes.keys().chain(b_changes.keys()).copied().collect();

    let mut column_changes = Vec::new();
    let mut has_conflict = false;

    for col in all_cols {
        let a_change = a_changes.get(col);
        let b_change = b_changes.get(col);

        let (ancestor_value, a_value, b_value, origin) = match (a_change, b_change) {
            (Some(a), None) => (
                a.base_value.clone(),
                a.other_value.clone(),
                a.base_value.clone(),
                Diff3ChangeOrigin::OnlyA,
            ),
            (None, Some(b)) => (
                b.base_value.clone(),
                b.base_value.clone(),
                b.other_value.clone(),
                Diff3ChangeOrigin::OnlyB,
            ),
            (Some(a), Some(b)) => {
                if a.other_value == b.other_value {
                    (
                        a.base_value.clone(),
                        a.other_value.clone(),
                        b.other_value.clone(),
                        Diff3ChangeOrigin::BothSame,
                    )
                } else {
                    has_conflict = true;
                    (
                        a.base_value.clone(),
                        a.other_value.clone(),
                        b.other_value.clone(),
                        Diff3ChangeOrigin::Conflict,
                    )
                }
            }
            (None, None) => unreachable!(),
        };

        column_changes.push(Diff3ColumnChange {
            column: col.to_string(),
            ancestor_value,
            a_value,
            b_value,
            origin,
        });
    }

    (column_changes, has_conflict)
}

/// Check if two rows have the same values for all columns.
fn rows_equal(a: &Row, b: &Row) -> bool {
    if a.len() != b.len() {
        return false;
    }
    for (k, v) in a {
        match b.get(k) {
            Some(bv) if bv == v => {}
            _ => return false,
        }
    }
    true
}

/// Reconstruct a full row by applying column changes to the ancestor row.
fn reconstruct_modified_row(ancestor_row: &Row, changes: &[ColumnChange]) -> Row {
    let mut row = ancestor_row.clone();
    for change in changes {
        if let Some(val) = row.get_mut(&change.column) {
            *val = change.other_value.clone();
        }
    }
    row
}

fn correlate_keyless_table(a_diff: &TableDiff, b_diff: &TableDiff) -> Result<TableDiff3> {
    let mut summary = TableDiff3Summary::default();
    let mut changes = Vec::new();

    // For keyless tables, we compare by full row serialization
    let a_added_set: HashSet<String> = a_diff.added.iter().map(|r| row_to_string(r)).collect();
    let b_added_set: HashSet<String> = b_diff.added.iter().map(|r| row_to_string(r)).collect();
    let a_removed_set: HashSet<String> = a_diff.removed.iter().map(|r| row_to_string(r)).collect();
    let b_removed_set: HashSet<String> = b_diff.removed.iter().map(|r| row_to_string(r)).collect();

    // Added rows
    for row in &a_diff.added {
        let key = row_to_string(row);
        if b_added_set.contains(&key) {
            summary.added_both += 1;
            changes.push(Diff3RowChange::Added {
                row: row.clone(),
                origin: Diff3ChangeOrigin::BothSame,
                other_row: None,
            });
        } else {
            summary.added_a += 1;
            changes.push(Diff3RowChange::Added {
                row: row.clone(),
                origin: Diff3ChangeOrigin::OnlyA,
                other_row: None,
            });
        }
    }
    for row in &b_diff.added {
        let key = row_to_string(row);
        if !a_added_set.contains(&key) {
            summary.added_b += 1;
            changes.push(Diff3RowChange::Added {
                row: row.clone(),
                origin: Diff3ChangeOrigin::OnlyB,
                other_row: None,
            });
        }
    }

    // Removed rows
    for row in &a_diff.removed {
        let key = row_to_string(row);
        if b_removed_set.contains(&key) {
            summary.removed_both += 1;
            changes.push(Diff3RowChange::Removed {
                row: row.clone(),
                origin: Diff3ChangeOrigin::BothSame,
                modified_row: None,
                removed_by: None,
            });
        } else {
            summary.removed_a += 1;
            changes.push(Diff3RowChange::Removed {
                row: row.clone(),
                origin: Diff3ChangeOrigin::OnlyA,
                modified_row: None,
                removed_by: Some(Diff3Side::A),
            });
        }
    }
    for row in &b_diff.removed {
        let key = row_to_string(row);
        if !a_removed_set.contains(&key) {
            summary.removed_b += 1;
            changes.push(Diff3RowChange::Removed {
                row: row.clone(),
                origin: Diff3ChangeOrigin::OnlyB,
                modified_row: None,
                removed_by: Some(Diff3Side::B),
            });
        }
    }

    Ok(TableDiff3 {
        table: a_diff.table.clone(),
        key_strategy: a_diff.key_strategy.clone(),
        columns: a_diff.columns.clone(),
        changes,
        summary,
    })
}

fn row_to_string(row: &Row) -> String {
    row.iter()
        .map(|(k, v)| format!("{}={}", k, v))
        .collect::<Vec<_>>()
        .join(",")
}
