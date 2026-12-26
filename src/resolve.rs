use crate::types::*;

/// One disagreement between the two sides of a three-way comparison: they made
/// different changes to the same row.
#[derive(Debug, Clone, Copy)]
pub enum Diff3Conflict<'a> {
    /// Both sides added a row with this key, with different values.
    Added { a: &'a Row, b: &'a Row },
    /// Both sides changed this column of a row, to different values.
    Column {
        /// The row's key columns
        key: &'a Row,
        change: &'a Diff3ColumnChange,
        /// Everything either side changed in this row
        row_changes: &'a [Diff3ColumnChange],
    },
    /// One side removed a row that the other changed.
    Removed {
        /// The row before either change
        row: &'a Row,
        removed_by: Diff3Side,
        /// The row as the other side left it
        modified: &'a Row,
    },
}

impl Diff3Report {
    /// Decide conflicts one by one. `decide` gets each conflict and returns the
    /// side that wins, or `None` to leave it as a conflict. Changes that aren't in
    /// conflict stay, whichever side they're from.
    ///
    /// Conflicts in tables the ancestor doesn't have, and tables one side dropped,
    /// aren't offered. The merge strategy decides those.
    pub fn resolve(&mut self, decide: impl Fn(&TableRef, Diff3Conflict) -> Option<Diff3Side>) {
        for table in &mut self.tables {
            let before = table.summary.conflicts;
            for change in &mut table.changes {
                resolve_change(&table.table, &mut table.summary, change, &decide);
            }
            let decided = before - table.summary.conflicts;
            self.summary.total_conflicts -= decided;
            self.summary.total_non_conflicting += decided;
        }
    }
}

fn origin(side: Diff3Side) -> Diff3ChangeOrigin {
    match side {
        Diff3Side::A => Diff3ChangeOrigin::OnlyA,
        Diff3Side::B => Diff3ChangeOrigin::OnlyB,
    }
}

fn resolve_change(
    table: &TableRef,
    summary: &mut TableDiff3Summary,
    change: &mut Diff3RowChange,
    decide: &impl Fn(&TableRef, Diff3Conflict) -> Option<Diff3Side>,
) {
    match change {
        Diff3RowChange::Added {
            row,
            origin: Diff3ChangeOrigin::Conflict,
            other_row: Some(b),
        } => {
            let Some(side) = decide(table, Diff3Conflict::Added { a: row, b }) else {
                return;
            };
            let row = match side {
                Diff3Side::A => row.clone(),
                Diff3Side::B => b.clone(),
            };
            summary.conflicts -= 1;
            summary.added_both += 1;
            *change = Diff3RowChange::Added {
                row,
                origin: origin(side),
                other_row: None,
            };
        }
        Diff3RowChange::Modified {
            key,
            column_changes,
        } if column_changes.iter().any(is_conflict) => {
            let decisions: Vec<Option<Diff3Side>> = column_changes
                .iter()
                .map(|change| {
                    let conflict = Diff3Conflict::Column {
                        key,
                        change,
                        row_changes: column_changes,
                    };
                    is_conflict(change).then(|| decide(table, conflict)).flatten()
                })
                .collect();
            for (change, decision) in column_changes.iter_mut().zip(decisions) {
                if let Some(side) = decision {
                    change.origin = origin(side);
                }
            }
            if !column_changes.iter().any(is_conflict) {
                summary.conflicts -= 1;
                summary.modified_both += 1;
            }
        }
        Diff3RowChange::Removed {
            row,
            origin: Diff3ChangeOrigin::Conflict,
            modified_row: Some(modified),
            removed_by: Some(removed_by),
        } => {
            let removed_by = *removed_by;
            let conflict = Diff3Conflict::Removed {
                row,
                removed_by,
                modified,
            };
            let Some(side) = decide(table, conflict) else {
                return;
            };
            summary.conflicts -= 1;
            if side == removed_by {
                summary.removed_both += 1;
                *change = Diff3RowChange::Removed {
                    row: row.clone(),
                    origin: origin(side),
                    modified_row: None,
                    removed_by: Some(side),
                };
            } else {
                summary.modified_both += 1;
                *change = Diff3RowChange::Modified {
                    key: row.clone(),
                    column_changes: changed_columns(row, modified, side),
                };
            }
        }
        _ => {}
    }
}

fn is_conflict(change: &Diff3ColumnChange) -> bool {
    change.origin == Diff3ChangeOrigin::Conflict
}

/// What a side changed in a row, without the columns that stayed the same.
fn changed_columns(before: &Row, after: &Row, side: Diff3Side) -> Vec<Diff3ColumnChange> {
    after
        .iter()
        .filter(|(column, value)| before.get(*column) != Some(value))
        .map(|(column, value)| Diff3ColumnChange {
            column: column.clone(),
            ancestor_value: before.get(column).cloned().unwrap_or_default(),
            a_value: value.clone(),
            b_value: value.clone(),
            origin: origin(side),
        })
        .collect()
}
