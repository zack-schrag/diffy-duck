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

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}
