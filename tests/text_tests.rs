//! Text that looks like a number is still text.

use std::path::{Path, PathBuf};

use diffy_duck::*;
use duckdb::Connection;

const LONG: &str = "12345678901234567890123";

fn create_db(name: &str, sql: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("diffy_duck_text_tests");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.duckdb"));
    let _ = std::fs::remove_file(&path);
    let conn = Connection::open(&path).unwrap();
    let rows = format!("('0042', '1.5', 1.50), ('{LONG}', 'b', 2), ('x', 'c', 3)");
    conn.execute_batch(&format!(
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, note VARCHAR, amount DECIMAL(15,2));
         INSERT INTO t VALUES {rows}; {sql}"
    ))
    .unwrap();
    path
}

fn config(path: &Path) -> DatabaseConfig {
    DatabaseConfig::new(path.to_str().unwrap())
}

#[test]
fn text_that_looks_like_a_number_stays_as_it_is() {
    let ancestor = create_db("ancestor", "");
    let a = create_db(
        "a",
        &format!(
            "UPDATE t SET note = '1.50' WHERE id = '0042';
             UPDATE t SET note = '007' WHERE id = '{LONG}';"
        ),
    );
    let b = create_db(
        "b",
        "UPDATE t SET amount = 9.99 WHERE id = '0042'; DELETE FROM t WHERE id = 'x';
         INSERT INTO t VALUES ('42', 'true', 4);",
    );
    let options = DiffOptions::default();
    let report = diff3(&config(&ancestor), &config(&a), &config(&b), &options).unwrap();
    assert_eq!(report.summary.total_conflicts, 0);
    let strategy = Merge3Strategy::FailOnConflict;
    merge3_report(&config(&ancestor), &config(&a), &config(&b), &report, &strategy).unwrap();

    let conn = Connection::open(&ancestor).unwrap();
    let mut stmt = conn
        .prepare("SELECT concat_ws(' ', id, note, amount) FROM t ORDER BY id")
        .unwrap();
    let rows: Vec<String> = stmt
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    let long = format!("{LONG} 007 2.00");
    assert_eq!(rows, ["0042 1.50 9.99", &long, "42 true 4.00"]);
}

#[test]
fn numbers_are_still_numbers() {
    let base = create_db("base", "");
    let other = create_db("other", "UPDATE t SET amount = 2.50 WHERE id = '0042'");
    let report = diff(&config(&base), &config(&other), &DiffOptions::default()).unwrap();
    let change = &report.tables[0].modified[0];
    assert_eq!(change.key["id"], "0042");
    assert_eq!(change.changes[0].base_value, 1.5);
    assert_eq!(change.changes[0].other_value, 2.5);
}
