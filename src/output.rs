use crate::types::*;

/// Format a diff report as JSON.
pub fn format_json(report: &DiffReport) -> String {
    serde_json::to_string_pretty(report).unwrap_or_else(|e| format!("{{\"error\": \"{e}\"}}"))
}

/// Format a diff report as human-readable text.
pub fn format_human(report: &DiffReport) -> String {
    let mut out = String::new();

    out.push_str(&format!(
        "Comparing: {} vs {}\n\n",
        report.base_path, report.other_path
    ));

    // Tables only in one database
    if !report.base_only_tables.is_empty() {
        out.push_str("Tables only in base:\n");
        for t in &report.base_only_tables {
            out.push_str(&format!("  - {t}\n"));
        }
        out.push('\n');
    }
    if !report.other_only_tables.is_empty() {
        out.push_str("Tables only in other:\n");
        for t in &report.other_only_tables {
            out.push_str(&format!("  + {t}\n"));
        }
        out.push('\n');
    }

    // Per-table diffs
    for table_diff in &report.tables {
        if table_diff.summary.total_changes() == 0 {
            continue;
        }

        out.push_str(&format!("=== Table: {} ===\n", table_diff.table));

        match &table_diff.key_strategy {
            KeyStrategy::PrimaryKey(cols) => {
                out.push_str(&format!("Key: {} (PRIMARY KEY)\n", cols.join(", ")));
            }
            KeyStrategy::ExplicitKey(cols) => {
                out.push_str(&format!("Key: {} (user-specified)\n", cols.join(", ")));
            }
            KeyStrategy::FullRowHash => {
                out.push_str("Key: (none — full row comparison)\n");
            }
        }

        out.push('\n');

        if table_diff.summary.added_count > 0 {
            out.push_str(&format!(
                "  + {} row{} added\n",
                table_diff.summary.added_count,
                plural(table_diff.summary.added_count)
            ));
        }
        if table_diff.summary.removed_count > 0 {
            out.push_str(&format!(
                "  - {} row{} removed\n",
                table_diff.summary.removed_count,
                plural(table_diff.summary.removed_count)
            ));
        }
        if table_diff.summary.modified_count > 0 {
            out.push_str(&format!(
                "  ~ {} row{} modified\n",
                table_diff.summary.modified_count,
                plural(table_diff.summary.modified_count)
            ));
        }

        // Show added rows
        if !table_diff.added.is_empty() {
            out.push_str("\n  Added rows:\n");
            for row in &table_diff.added {
                out.push_str(&format!("    + {}\n", format_row(row)));
            }
        }

        // Show removed rows
        if !table_diff.removed.is_empty() {
            out.push_str("\n  Removed rows:\n");
            for row in &table_diff.removed {
                out.push_str(&format!("    - {}\n", format_row(row)));
            }
        }

        // Show modified rows
        if !table_diff.modified.is_empty() {
            out.push_str("\n  Modified rows:\n");
            for modified in &table_diff.modified {
                out.push_str(&format!("    ~ Key: {}\n", format_row(&modified.key)));
                for change in &modified.changes {
                    out.push_str(&format!(
                        "      {}: {} -> {}\n",
                        change.column,
                        format_value(&change.base_value),
                        format_value(&change.other_value),
                    ));
                }
            }
        }

        out.push('\n');
    }

    // Summary
    out.push_str(&format!(
        "Summary: {} table{} compared, {} with changes\n",
        report.summary.tables_compared,
        plural(report.summary.tables_compared),
        report.summary.tables_with_changes,
    ));
    out.push_str(&format!(
        "  +{} added, -{} removed, ~{} modified\n",
        report.summary.total_added,
        report.summary.total_removed,
        report.summary.total_modified,
    ));

    out
}

/// Format a merge result as human-readable text.
pub fn format_merge_human(result: &MergeResult) -> String {
    let mut out = String::new();

    for table_result in &result.tables {
        out.push_str(&format!("Table: {}\n", table_result.table));
        if table_result.rows_inserted > 0 {
            out.push_str(&format!(
                "  +{} inserted\n",
                table_result.rows_inserted
            ));
        }
        if table_result.rows_deleted > 0 {
            out.push_str(&format!(
                "  -{} deleted\n",
                table_result.rows_deleted
            ));
        }
        if table_result.rows_updated > 0 {
            out.push_str(&format!(
                "  ~{} updated\n",
                table_result.rows_updated
            ));
        }
    }

    out.push_str(&format!(
        "\nTotal: {} change{} applied\n",
        result.total_applied,
        plural(result.total_applied),
    ));

    out
}

fn format_row(row: &Row) -> String {
    row.iter()
        .map(|(k, v)| format!("{k}={}", format_value(v)))
        .collect::<Vec<_>>()
        .join(", ")
}

fn format_value(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Null => "NULL".to_string(),
        serde_json::Value::String(s) => format!("\"{s}\""),
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::Bool(b) => b.to_string(),
        _ => v.to_string(),
    }
}

// ============================================================
// Three-way diff/merge output
// ============================================================

/// Format a three-way diff report as JSON.
pub fn format_diff3_json(report: &Diff3Report) -> String {
    serde_json::to_string_pretty(report).unwrap_or_else(|e| format!("{{\"error\": \"{e}\"}}"))
}

/// Format a three-way diff report as human-readable text.
pub fn format_diff3_human(report: &Diff3Report) -> String {
    let mut out = String::new();

    out.push_str(&format!(
        "Three-way diff: ancestor={}, A={}, B={}\n\n",
        report.ancestor_path, report.a_path, report.b_path
    ));

    for table_diff in &report.tables {
        if table_diff.summary.total_changes() == 0 {
            continue;
        }

        out.push_str(&format!("=== Table: {} ===\n", table_diff.table));

        match &table_diff.key_strategy {
            KeyStrategy::PrimaryKey(cols) => {
                out.push_str(&format!("Key: {} (PRIMARY KEY)\n", cols.join(", ")));
            }
            KeyStrategy::ExplicitKey(cols) => {
                out.push_str(&format!("Key: {} (user-specified)\n", cols.join(", ")));
            }
            KeyStrategy::FullRowHash => {
                out.push_str("Key: (none — full row comparison)\n");
            }
        }
        out.push('\n');

        let s = &table_diff.summary;
        if s.added_a > 0 { out.push_str(&format!("  +{} added (A only)\n", s.added_a)); }
        if s.added_b > 0 { out.push_str(&format!("  +{} added (B only)\n", s.added_b)); }
        if s.added_both > 0 { out.push_str(&format!("  +{} added (both)\n", s.added_both)); }
        if s.removed_a > 0 { out.push_str(&format!("  -{} removed (A only)\n", s.removed_a)); }
        if s.removed_b > 0 { out.push_str(&format!("  -{} removed (B only)\n", s.removed_b)); }
        if s.removed_both > 0 { out.push_str(&format!("  -{} removed (both)\n", s.removed_both)); }
        if s.modified_a > 0 { out.push_str(&format!("  ~{} modified (A only)\n", s.modified_a)); }
        if s.modified_b > 0 { out.push_str(&format!("  ~{} modified (B only)\n", s.modified_b)); }
        if s.modified_both > 0 { out.push_str(&format!("  ~{} modified (both, no conflict)\n", s.modified_both)); }
        if s.conflicts > 0 { out.push_str(&format!("  !{} conflict{}\n", s.conflicts, plural(s.conflicts))); }

        // Show change details
        for change in &table_diff.changes {
            match change {
                Diff3RowChange::Added { row, origin, other_row } => {
                    out.push_str(&format!("    + [{}] {}\n", origin_label(origin), format_row(row)));
                    if let Some(other) = other_row {
                        out.push_str(&format!("      vs: {}\n", format_row(other)));
                    }
                }
                Diff3RowChange::Removed { row, origin, modified_row, .. } => {
                    out.push_str(&format!("    - [{}] {}\n", origin_label(origin), format_row(row)));
                    if let Some(modified) = modified_row {
                        out.push_str(&format!("      modified version: {}\n", format_row(modified)));
                    }
                }
                Diff3RowChange::Modified { key, column_changes } => {
                    let has_conflict = column_changes.iter().any(|c| c.origin == Diff3ChangeOrigin::Conflict);
                    let label = if has_conflict { "CONFLICT" } else { "ok" };
                    out.push_str(&format!("    ~ [{}] Key: {}\n", label, format_row(key)));
                    for cc in column_changes {
                        out.push_str(&format!(
                            "      {}: ancestor={}, A={}, B={} [{}]\n",
                            cc.column,
                            format_value(&cc.ancestor_value),
                            format_value(&cc.a_value),
                            format_value(&cc.b_value),
                            origin_label(&cc.origin),
                        ));
                    }
                }
            }
        }

        out.push('\n');
    }

    // Summary
    out.push_str(&format!(
        "Summary: {} table{} compared, {} with changes, {} conflict{}\n",
        report.summary.tables_compared,
        plural(report.summary.tables_compared),
        report.summary.tables_with_changes,
        report.summary.total_conflicts,
        plural(report.summary.total_conflicts),
    ));

    out
}

/// Format a three-way merge result as human-readable text.
pub fn format_merge3_human(result: &Merge3Result) -> String {
    let mut out = String::new();

    for table_result in &result.tables {
        out.push_str(&format!("Table: {}\n", table_result.table));
        if table_result.rows_inserted > 0 {
            out.push_str(&format!("  +{} inserted\n", table_result.rows_inserted));
        }
        if table_result.rows_deleted > 0 {
            out.push_str(&format!("  -{} deleted\n", table_result.rows_deleted));
        }
        if table_result.rows_updated > 0 {
            out.push_str(&format!("  ~{} updated\n", table_result.rows_updated));
        }
        if table_result.conflicts_resolved > 0 {
            out.push_str(&format!(
                "  !{} conflict{} resolved\n",
                table_result.conflicts_resolved,
                plural(table_result.conflicts_resolved),
            ));
        }
    }

    out.push_str(&format!(
        "\nTotal: {} change{} applied",
        result.total_applied,
        plural(result.total_applied),
    ));
    if result.conflicts_resolved > 0 {
        out.push_str(&format!(", {} conflict{} resolved", result.conflicts_resolved, plural(result.conflicts_resolved)));
    }
    out.push('\n');

    out
}

fn origin_label(origin: &Diff3ChangeOrigin) -> &'static str {
    match origin {
        Diff3ChangeOrigin::OnlyA => "A",
        Diff3ChangeOrigin::OnlyB => "B",
        Diff3ChangeOrigin::BothSame => "both",
        Diff3ChangeOrigin::Conflict => "CONFLICT",
    }
}

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}
