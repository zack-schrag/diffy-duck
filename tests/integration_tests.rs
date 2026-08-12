#![allow(unused_variables)]

use duckdb::Connection;
use diffy_duck::*;
use std::path::PathBuf;

/// Helper: create a temporary DuckDB file, run setup SQL, return the path.
fn create_db(name: &str, sql: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("diffy_duck_tests");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.duckdb"));
    // Remove if exists
    let _ = std::fs::remove_file(&path);
    let conn = Connection::open(&path).unwrap();
    conn.execute_batch(sql).unwrap();
    drop(conn);
    path
}

fn db_config(path: &PathBuf) -> DatabaseConfig {
    DatabaseConfig::new(path.to_str().unwrap())
}

fn default_opts() -> DiffOptions {
    DiffOptions::default()
}

// ============================================================
// 1. EMPTY AND TRIVIAL DATABASES
// ============================================================

#[test]
fn empty_vs_empty() {
    let base = create_db("empty_base", "SELECT 1;");
    let other = create_db("empty_other", "SELECT 1;");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.summary.tables_compared, 0);
    assert!(report.tables.is_empty());
    assert!(report.base_only_tables.is_empty());
    assert!(report.other_only_tables.is_empty());
}

#[test]
fn empty_vs_has_tables() {
    let base = create_db("empty_base2", "SELECT 1;");
    let other = create_db("has_tables", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.summary.tables_compared, 0);
    assert!(report.base_only_tables.is_empty());
    assert_eq!(report.other_only_tables.len(), 1);
    assert_eq!(report.other_only_tables[0].name, "t");
}

#[test]
fn has_tables_vs_empty() {
    let base = create_db("has_tables2", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);");
    let other = create_db("empty_other2", "SELECT 1;");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.summary.tables_compared, 0);
    assert_eq!(report.base_only_tables.len(), 1);
    assert!(report.other_only_tables.is_empty());
}

#[test]
fn empty_table_vs_empty_table() {
    let sql = "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);";
    let base = create_db("empty_table_base", sql);
    let other = create_db("empty_table_other", sql);
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.summary.tables_compared, 1);
    assert_eq!(report.summary.tables_with_changes, 0);
}

#[test]
fn empty_table_vs_populated() {
    let base = create_db("empty_pop_base", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);");
    let other = create_db("empty_pop_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'hello');
         INSERT INTO t VALUES (2, 'world');");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.added_count, 2);
    assert_eq!(report.tables[0].summary.removed_count, 0);
}

#[test]
fn populated_vs_empty_table() {
    let base = create_db("pop_empty_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'hello');
         INSERT INTO t VALUES (2, 'world');");
    let other = create_db("pop_empty_other", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.added_count, 0);
    assert_eq!(report.tables[0].summary.removed_count, 2);
}

#[test]
fn single_row_identical() {
    let sql = "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
               INSERT INTO t VALUES (1, 'hello');";
    let base = create_db("single_id_base", sql);
    let other = create_db("single_id_other", sql);
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.total_changes(), 0);
}

#[test]
fn single_row_modified() {
    let base = create_db("single_mod_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'hello');");
    let other = create_db("single_mod_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'world');");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);
    assert_eq!(report.tables[0].modified[0].changes[0].column, "val");
}

// ============================================================
// 2. IDENTICAL DATABASES
// ============================================================

#[test]
fn identical_multiple_tables() {
    let sql = "CREATE TABLE users (id INTEGER PRIMARY KEY, name VARCHAR);
               INSERT INTO users VALUES (1, 'Alice');
               CREATE TABLE orders (id INTEGER PRIMARY KEY, amount DECIMAL(10,2));
               INSERT INTO orders VALUES (1, 99.99);";
    let base = create_db("identical_multi_base", sql);
    let other = create_db("identical_multi_other", sql);
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.summary.tables_compared, 2);
    assert_eq!(report.summary.tables_with_changes, 0);
}

#[test]
fn identical_with_nulls() {
    let sql = "CREATE TABLE t (id INTEGER PRIMARY KEY, a VARCHAR, b INTEGER);
               INSERT INTO t VALUES (1, NULL, NULL);
               INSERT INTO t VALUES (2, 'hello', NULL);
               INSERT INTO t VALUES (3, NULL, 42);";
    let base = create_db("identical_nulls_base", sql);
    let other = create_db("identical_nulls_other", sql);
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.summary.tables_with_changes, 0);
}

// ============================================================
// 3. COMPLETELY DIFFERENT DATABASES
// ============================================================

#[test]
fn no_shared_tables() {
    let base = create_db("no_shared_base", "CREATE TABLE a (id INTEGER PRIMARY KEY);");
    let other = create_db("no_shared_other", "CREATE TABLE b (id INTEGER PRIMARY KEY);");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.summary.tables_compared, 0);
    assert_eq!(report.base_only_tables.len(), 1);
    assert_eq!(report.other_only_tables.len(), 1);
}

#[test]
fn same_table_no_shared_keys() {
    let base = create_db("no_keys_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'a');
         INSERT INTO t VALUES (2, 'b');");
    let other = create_db("no_keys_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (3, 'c');
         INSERT INTO t VALUES (4, 'd');");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.added_count, 2);
    assert_eq!(report.tables[0].summary.removed_count, 2);
    assert_eq!(report.tables[0].summary.modified_count, 0);
}

// ============================================================
// 4. PRIMARY KEY EDGE CASES
// ============================================================

#[test]
fn composite_pk_three_cols() {
    let base = create_db("comp3_base",
        "CREATE TABLE t (a INTEGER, b INTEGER, c INTEGER, val VARCHAR, PRIMARY KEY (a, b, c));
         INSERT INTO t VALUES (1, 1, 1, 'old');
         INSERT INTO t VALUES (1, 1, 2, 'keep');");
    let other = create_db("comp3_other",
        "CREATE TABLE t (a INTEGER, b INTEGER, c INTEGER, val VARCHAR, PRIMARY KEY (a, b, c));
         INSERT INTO t VALUES (1, 1, 1, 'new');
         INSERT INTO t VALUES (1, 1, 2, 'keep');
         INSERT INTO t VALUES (2, 2, 2, 'added');");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);
    assert_eq!(report.tables[0].summary.added_count, 1);
    assert_eq!(report.tables[0].summary.removed_count, 0);
}

#[test]
fn string_primary_key() {
    let base = create_db("str_pk_base",
        "CREATE TABLE t (code VARCHAR PRIMARY KEY, name VARCHAR);
         INSERT INTO t VALUES ('US', 'United States');
         INSERT INTO t VALUES ('UK', 'United Kingdom');");
    let other = create_db("str_pk_other",
        "CREATE TABLE t (code VARCHAR PRIMARY KEY, name VARCHAR);
         INSERT INTO t VALUES ('US', 'United States of America');
         INSERT INTO t VALUES ('DE', 'Germany');");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);  // US name changed
    assert_eq!(report.tables[0].summary.added_count, 1);     // DE added
    assert_eq!(report.tables[0].summary.removed_count, 1);   // UK removed
}

#[test]
fn no_pk_with_except_fallback() {
    let base = create_db("nopk_base",
        "CREATE TABLE t (a VARCHAR, b INTEGER);
         INSERT INTO t VALUES ('hello', 1);
         INSERT INTO t VALUES ('world', 2);");
    let other = create_db("nopk_other",
        "CREATE TABLE t (a VARCHAR, b INTEGER);
         INSERT INTO t VALUES ('hello', 1);
         INSERT INTO t VALUES ('changed', 3);");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    // EXCEPT treats entire rows as identity, so:
    // added: ('changed', 3), removed: ('world', 2)
    assert_eq!(report.tables[0].summary.added_count, 1);
    assert_eq!(report.tables[0].summary.removed_count, 1);
    assert_eq!(report.tables[0].summary.modified_count, 0); // no modification detection without PK
}

#[test]
fn all_columns_are_pk() {
    let base = create_db("allpk_base",
        "CREATE TABLE t (a INTEGER, b INTEGER, PRIMARY KEY (a, b));
         INSERT INTO t VALUES (1, 1);
         INSERT INTO t VALUES (2, 2);");
    let other = create_db("allpk_other",
        "CREATE TABLE t (a INTEGER, b INTEGER, PRIMARY KEY (a, b));
         INSERT INTO t VALUES (1, 1);
         INSERT INTO t VALUES (3, 3);");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    // No non-key columns, so no modifications possible
    assert_eq!(report.tables[0].summary.modified_count, 0);
    assert_eq!(report.tables[0].summary.added_count, 1);   // (3,3)
    assert_eq!(report.tables[0].summary.removed_count, 1); // (2,2)
}

#[test]
fn pk_override_on_keyless_table() {
    let base = create_db("pk_override_base",
        "CREATE TABLE t (user_id INTEGER, ts VARCHAR, val INTEGER);
         INSERT INTO t VALUES (1, '2024-01-01', 100);
         INSERT INTO t VALUES (2, '2024-01-01', 200);");
    let other = create_db("pk_override_other",
        "CREATE TABLE t (user_id INTEGER, ts VARCHAR, val INTEGER);
         INSERT INTO t VALUES (1, '2024-01-01', 150);
         INSERT INTO t VALUES (2, '2024-01-01', 200);");
    let mut opts = default_opts();
    opts.key_overrides.insert("t".to_string(), vec!["user_id".to_string(), "ts".to_string()]);
    let report = diff(&db_config(&base), &db_config(&other), &opts).unwrap();
    // With explicit key, should detect user_id=1 as modified
    assert_eq!(report.tables[0].summary.modified_count, 1);
    assert_eq!(report.tables[0].modified[0].changes[0].column, "val");
}

#[test]
fn bigint_pk_large_values() {
    let base = create_db("bigint_pk_base",
        "CREATE TABLE t (id BIGINT PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (9223372036854775806, 'near_max');
         INSERT INTO t VALUES (-9223372036854775807, 'near_min');");
    let other = create_db("bigint_pk_other",
        "CREATE TABLE t (id BIGINT PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (9223372036854775806, 'changed');
         INSERT INTO t VALUES (-9223372036854775807, 'near_min');");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);
}

// ============================================================
// 5. DATA TYPE EDGE CASES
// ============================================================

#[test]
fn decimal_precision_preserved() {
    let base = create_db("decimal_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, amount DECIMAL(18,6));
         INSERT INTO t VALUES (1, 123456.789012);");
    let other = create_db("decimal_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, amount DECIMAL(18,6));
         INSERT INTO t VALUES (1, 123456.789013);");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);
    let change = &report.tables[0].modified[0].changes[0];
    // Verify the values are distinguishable
    assert_ne!(change.base_value, change.other_value);
}

#[test]
fn float_values() {
    let base = create_db("float_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val DOUBLE);
         INSERT INTO t VALUES (1, 3.141592653589793);");
    let other = create_db("float_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val DOUBLE);
         INSERT INTO t VALUES (1, 3.141592653589794);");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);
}

#[test]
fn boolean_values() {
    let base = create_db("bool_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, flag BOOLEAN);
         INSERT INTO t VALUES (1, true);
         INSERT INTO t VALUES (2, false);
         INSERT INTO t VALUES (3, NULL);");
    let other = create_db("bool_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, flag BOOLEAN);
         INSERT INTO t VALUES (1, false);
         INSERT INTO t VALUES (2, false);
         INSERT INTO t VALUES (3, true);");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 2); // id=1 and id=3
}

#[test]
fn date_and_timestamp() {
    let base = create_db("date_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, d DATE, ts TIMESTAMP);
         INSERT INTO t VALUES (1, '2024-01-15', '2024-01-15 10:30:00');");
    let other = create_db("date_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, d DATE, ts TIMESTAMP);
         INSERT INTO t VALUES (1, '2024-01-16', '2024-01-15 10:30:01');");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);
    assert_eq!(report.tables[0].modified[0].changes.len(), 2); // both d and ts changed
}

#[test]
fn empty_string_vs_null() {
    let base = create_db("empty_str_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, '');
         INSERT INTO t VALUES (2, NULL);");
    let other = create_db("empty_str_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, NULL);
         INSERT INTO t VALUES (2, '');");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 2);
}

#[test]
fn unicode_values() {
    let base = create_db("unicode_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'café');
         INSERT INTO t VALUES (2, '日本語');
         INSERT INTO t VALUES (3, '🎉🎊');");
    let other = create_db("unicode_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'café');
         INSERT INTO t VALUES (2, '中文');
         INSERT INTO t VALUES (3, '🎉🎊');");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1); // id=2 changed
    assert_eq!(report.tables[0].summary.total_changes(), 1);
}

#[test]
fn string_with_special_chars() {
    let base = create_db("special_base",
        r#"CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
           INSERT INTO t VALUES (1, 'hello''s world');
           INSERT INTO t VALUES (2, 'line1
line2');
           INSERT INTO t VALUES (3, 'tab	here');"#);
    let other = create_db("special_other",
        r#"CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
           INSERT INTO t VALUES (1, 'hello''s world');
           INSERT INTO t VALUES (2, 'line1
line2');
           INSERT INTO t VALUES (3, 'tab	changed');"#);
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1); // id=3
    assert_eq!(report.tables[0].summary.total_changes(), 1);
}

#[test]
fn blob_values() {
    let base = create_db("blob_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, data BLOB);
         INSERT INTO t VALUES (1, '\\x48454C4C4F'::BLOB);
         INSERT INTO t VALUES (2, '\\x00FF'::BLOB);");
    let other = create_db("blob_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, data BLOB);
         INSERT INTO t VALUES (1, '\\x48454C4C4F'::BLOB);
         INSERT INTO t VALUES (2, '\\x00FE'::BLOB);");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1); // id=2
}

#[test]
fn list_column() {
    let base = create_db("list_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, tags VARCHAR[]);
         INSERT INTO t VALUES (1, ['a', 'b', 'c']);");
    let other = create_db("list_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, tags VARCHAR[]);
         INSERT INTO t VALUES (1, ['a', 'b', 'd']);");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);
}

#[test]
fn integer_types_variety() {
    let base = create_db("int_types_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY,
            ti TINYINT, si SMALLINT, bi BIGINT);
         INSERT INTO t VALUES (1, 127, 32767, 9223372036854775807);");
    let other = create_db("int_types_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY,
            ti TINYINT, si SMALLINT, bi BIGINT);
         INSERT INTO t VALUES (1, -128, -32768, -9223372036854775808);");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);
    assert_eq!(report.tables[0].modified[0].changes.len(), 3);
}

// ============================================================
// 6. NULL HANDLING
// ============================================================

#[test]
fn null_to_non_null() {
    let base = create_db("null_nn_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, NULL);");
    let other = create_db("null_nn_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'now_set');");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);
    let change = &report.tables[0].modified[0].changes[0];
    assert!(change.base_value.is_null());
    assert_eq!(change.other_value, serde_json::Value::String("now_set".into()));
}

#[test]
fn non_null_to_null() {
    let base = create_db("nn_null_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'was_set');");
    let other = create_db("nn_null_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, NULL);");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);
    let change = &report.tables[0].modified[0].changes[0];
    assert_eq!(change.base_value, serde_json::Value::String("was_set".into()));
    assert!(change.other_value.is_null());
}

#[test]
fn null_to_null_unchanged() {
    let sql = "CREATE TABLE t (id INTEGER PRIMARY KEY, a VARCHAR, b INTEGER);
               INSERT INTO t VALUES (1, NULL, NULL);";
    let base = create_db("null_null_base", sql);
    let other = create_db("null_null_other", sql);
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.total_changes(), 0);
}

#[test]
fn all_nulls_row() {
    let base = create_db("allnull_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, a VARCHAR, b INTEGER, c DOUBLE);
         INSERT INTO t VALUES (1, NULL, NULL, NULL);");
    let other = create_db("allnull_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, a VARCHAR, b INTEGER, c DOUBLE);
         INSERT INTO t VALUES (1, 'x', 42, 3.14);");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);
    assert_eq!(report.tables[0].modified[0].changes.len(), 3);
}

// ============================================================
// 7. SCHEMA MISMATCH EDGE CASES
// ============================================================

#[test]
fn extra_column_in_other() {
    let base = create_db("extra_col_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, name VARCHAR);
         INSERT INTO t VALUES (1, 'Alice');");
    let other = create_db("extra_col_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, name VARCHAR, email VARCHAR);
         INSERT INTO t VALUES (1, 'Alice', 'alice@test.com');");
    // Should return a schema mismatch error (not silently ignore the extra column)
    let err = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap_err();
    match err {
        DiffError::SchemaMismatch { table, details } => {
            assert_eq!(table, "main.t");
            assert!(details.base_only_columns.is_empty());
            assert_eq!(details.other_only_columns.len(), 1);
            assert_eq!(details.other_only_columns[0].name, "email");
            assert!(details.type_mismatches.is_empty());
        }
        other => panic!("Expected SchemaMismatch, got: {other:?}"),
    }
}

#[test]
fn extra_column_in_base() {
    let base = create_db("extra_col_base2",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, name VARCHAR, age INTEGER);
         INSERT INTO t VALUES (1, 'Alice', 30);");
    let other = create_db("extra_col_other2",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, name VARCHAR);
         INSERT INTO t VALUES (1, 'Bob');");
    // Should return a schema mismatch error
    let err = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap_err();
    match err {
        DiffError::SchemaMismatch { table, details } => {
            assert_eq!(table, "main.t");
            assert_eq!(details.base_only_columns.len(), 1);
            assert_eq!(details.base_only_columns[0].name, "age");
            assert!(details.other_only_columns.is_empty());
        }
        other => panic!("Expected SchemaMismatch, got: {other:?}"),
    }
}

// ============================================================
// 8. SCHEMA/NAMESPACE EDGE CASES
// ============================================================

#[test]
fn multiple_schemas() {
    let sql_base = "
        CREATE SCHEMA analytics;
        CREATE TABLE main.users (id INTEGER PRIMARY KEY, name VARCHAR);
        INSERT INTO main.users VALUES (1, 'Alice');
        CREATE TABLE analytics.events (id INTEGER PRIMARY KEY, event VARCHAR);
        INSERT INTO analytics.events VALUES (1, 'click');";
    let sql_other = "
        CREATE SCHEMA analytics;
        CREATE TABLE main.users (id INTEGER PRIMARY KEY, name VARCHAR);
        INSERT INTO main.users VALUES (1, 'Bob');
        CREATE TABLE analytics.events (id INTEGER PRIMARY KEY, event VARCHAR);
        INSERT INTO analytics.events VALUES (1, 'scroll');";
    let base = create_db("multi_schema_base", sql_base);
    let other = create_db("multi_schema_other", sql_other);
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.summary.tables_compared, 2);
    assert_eq!(report.summary.tables_with_changes, 2);
}

#[test]
fn same_table_name_different_schemas() {
    let base = create_db("diff_schema_base",
        "CREATE SCHEMA s1;
         CREATE TABLE s1.t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO s1.t VALUES (1, 'a');");
    let other = create_db("diff_schema_other",
        "CREATE SCHEMA s2;
         CREATE TABLE s2.t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO s2.t VALUES (1, 'b');");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    // s1.t only in base, s2.t only in other — no shared tables
    assert_eq!(report.summary.tables_compared, 0);
    assert_eq!(report.base_only_tables.len(), 1);
    assert_eq!(report.other_only_tables.len(), 1);
}

#[test]
fn include_schema_filter() {
    let sql = "
        CREATE SCHEMA analytics;
        CREATE TABLE main.users (id INTEGER PRIMARY KEY, name VARCHAR);
        INSERT INTO main.users VALUES (1, 'Alice');
        CREATE TABLE analytics.events (id INTEGER PRIMARY KEY, event VARCHAR);
        INSERT INTO analytics.events VALUES (1, 'click');";
    let base = create_db("inc_schema_base", sql);
    let other = create_db("inc_schema_other",
        "CREATE SCHEMA analytics;
         CREATE TABLE main.users (id INTEGER PRIMARY KEY, name VARCHAR);
         INSERT INTO main.users VALUES (1, 'Bob');
         CREATE TABLE analytics.events (id INTEGER PRIMARY KEY, event VARCHAR);
         INSERT INTO analytics.events VALUES (1, 'click');");
    let mut opts = default_opts();
    opts.include_schemas = Some(vec!["main".to_string()]);
    let report = diff(&db_config(&base), &db_config(&other), &opts).unwrap();
    assert_eq!(report.summary.tables_compared, 1);
    assert_eq!(report.summary.tables_with_changes, 1);
}

// ============================================================
// 9. SQL IDENTIFIER EDGE CASES
// ============================================================

#[test]
fn table_name_is_sql_keyword() {
    let base = create_db("keyword_base",
        r#"CREATE TABLE "select" (id INTEGER PRIMARY KEY, "from" VARCHAR);
           INSERT INTO "select" VALUES (1, 'old');"#);
    let other = create_db("keyword_other",
        r#"CREATE TABLE "select" (id INTEGER PRIMARY KEY, "from" VARCHAR);
           INSERT INTO "select" VALUES (1, 'new');"#);
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);
}

#[test]
fn column_name_with_spaces() {
    let base = create_db("spaces_base",
        r#"CREATE TABLE t (id INTEGER PRIMARY KEY, "first name" VARCHAR, "last name" VARCHAR);
           INSERT INTO t VALUES (1, 'John', 'Doe');"#);
    let other = create_db("spaces_other",
        r#"CREATE TABLE t (id INTEGER PRIMARY KEY, "first name" VARCHAR, "last name" VARCHAR);
           INSERT INTO t VALUES (1, 'Jane', 'Doe');"#);
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);
    assert_eq!(report.tables[0].modified[0].changes[0].column, "first name");
}

#[test]
fn table_name_with_double_quotes() {
    let base = create_db("dquote_base",
        r#"CREATE TABLE "my""table" (id INTEGER PRIMARY KEY, val VARCHAR);
           INSERT INTO "my""table" VALUES (1, 'old');"#);
    let other = create_db("dquote_other",
        r#"CREATE TABLE "my""table" (id INTEGER PRIMARY KEY, val VARCHAR);
           INSERT INTO "my""table" VALUES (1, 'new');"#);
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);
}

// ============================================================
// 10. SQL INJECTION / SECURITY
// ============================================================

#[test]
fn sql_injection_in_value() {
    let base = create_db("sqli_val_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'safe');");
    let other = create_db("sqli_val_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'safe''; DROP TABLE t; --');");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);

    // Now merge and verify it doesn't execute injected SQL
    let base_merge = create_db("sqli_val_merge",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'safe');");
    let result = merge(
        &db_config(&base_merge),
        &db_config(&other),
        &MergeStrategy::AcceptAll,
    ).unwrap();
    assert_eq!(result.total_applied, 1);
    // Verify table still exists and has the injected string as a value
    let conn = Connection::open(&base_merge).unwrap();
    let val: String = conn.query_row("SELECT val FROM t WHERE id = 1", [], |r| r.get(0)).unwrap();
    assert!(val.contains("DROP TABLE"));
}

#[test]
fn string_with_single_quotes_roundtrip() {
    let base = create_db("quotes_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'it''s fine');");
    let other = create_db("quotes_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'it''s great');");
    let base_merge = create_db("quotes_merge",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'it''s fine');");
    let result = merge(
        &db_config(&base_merge),
        &db_config(&other),
        &MergeStrategy::AcceptAll,
    ).unwrap();
    assert_eq!(result.total_applied, 1);
    let conn = Connection::open(&base_merge).unwrap();
    let val: String = conn.query_row("SELECT val FROM t WHERE id = 1", [], |r| r.get(0)).unwrap();
    assert_eq!(val, "it's great");
}

// ============================================================
// 11. MERGE EDGE CASES
// ============================================================

#[test]
fn merge_additions_only() {
    let base = create_db("merge_add_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'existing');");
    let other = create_db("merge_add_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'existing');
         INSERT INTO t VALUES (2, 'new');");
    let base_copy = create_db("merge_add_copy",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'existing');");
    let result = merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll).unwrap();
    assert_eq!(result.tables[0].rows_inserted, 1);
    assert_eq!(result.tables[0].rows_deleted, 0);
    assert_eq!(result.tables[0].rows_updated, 0);
}

#[test]
fn merge_removals_only() {
    let base = create_db("merge_rm_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'keep');
         INSERT INTO t VALUES (2, 'remove');");
    let other = create_db("merge_rm_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'keep');");
    let base_copy = create_db("merge_rm_copy",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'keep');
         INSERT INTO t VALUES (2, 'remove');");
    let result = merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll).unwrap();
    assert_eq!(result.tables[0].rows_deleted, 1);
    assert_eq!(result.tables[0].rows_inserted, 0);
}

#[test]
fn merge_modifications_only() {
    let base = create_db("merge_mod_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'old');");
    let other = create_db("merge_mod_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'new');");
    let base_copy = create_db("merge_mod_copy",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'old');");
    let result = merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll).unwrap();
    assert_eq!(result.tables[0].rows_updated, 1);
}

#[test]
fn merge_idempotent() {
    let base_sql = "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
                    INSERT INTO t VALUES (1, 'old');";
    let other_sql = "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
                     INSERT INTO t VALUES (1, 'new');
                     INSERT INTO t VALUES (2, 'added');";
    let base_copy = create_db("merge_idem_copy", base_sql);
    let other = create_db("merge_idem_other", other_sql);

    // First merge
    merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll).unwrap();

    // Second merge should find nothing
    let result = merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll);
    assert!(matches!(result, Err(DiffError::NothingToMerge)));
}

#[test]
fn merge_selective_tables() {
    let base = create_db("merge_sel_base",
        "CREATE TABLE t1 (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t1 VALUES (1, 'old1');
         CREATE TABLE t2 (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t2 VALUES (1, 'old2');");
    let other = create_db("merge_sel_other",
        "CREATE TABLE t1 (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t1 VALUES (1, 'new1');
         CREATE TABLE t2 (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t2 VALUES (1, 'new2');");
    let base_copy = create_db("merge_sel_copy",
        "CREATE TABLE t1 (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t1 VALUES (1, 'old1');
         CREATE TABLE t2 (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t2 VALUES (1, 'old2');");

    let result = merge(
        &db_config(&base_copy),
        &db_config(&other),
        &MergeStrategy::AcceptTables(vec!["t1".to_string()]),
    ).unwrap();
    assert_eq!(result.tables.len(), 1);
    assert_eq!(result.tables[0].table.name, "t1");

    // Verify t2 was not merged
    let conn = Connection::open(&base_copy).unwrap();
    let val: String = conn.query_row("SELECT val FROM t2 WHERE id = 1", [], |r| r.get(0)).unwrap();
    assert_eq!(val, "old2");
}

#[test]
fn merge_nothing_to_merge() {
    let sql = "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
               INSERT INTO t VALUES (1, 'same');";
    let base = create_db("merge_nothing_base", sql);
    let other = create_db("merge_nothing_other", sql);
    let result = merge(&db_config(&base), &db_config(&other), &MergeStrategy::AcceptAll);
    assert!(matches!(result, Err(DiffError::NothingToMerge)));
}

#[test]
fn merge_date_roundtrip() {
    let base = create_db("merge_date_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, d DATE);
         INSERT INTO t VALUES (1, '2024-01-01');");
    let other = create_db("merge_date_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, d DATE);
         INSERT INTO t VALUES (1, '2024-06-15');");
    let base_copy = create_db("merge_date_copy",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, d DATE);
         INSERT INTO t VALUES (1, '2024-01-01');");
    let result = merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll).unwrap();
    assert_eq!(result.tables[0].rows_updated, 1);
    // Verify the date was correctly applied
    let conn = Connection::open(&base_copy).unwrap();
    let d: String = conn.query_row("SELECT d::VARCHAR FROM t WHERE id = 1", [], |r| r.get(0)).unwrap();
    assert_eq!(d, "2024-06-15");
}

#[test]
fn merge_boolean_roundtrip() {
    let base = create_db("merge_bool_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, flag BOOLEAN);
         INSERT INTO t VALUES (1, true);");
    let other = create_db("merge_bool_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, flag BOOLEAN);
         INSERT INTO t VALUES (1, false);");
    let base_copy = create_db("merge_bool_copy",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, flag BOOLEAN);
         INSERT INTO t VALUES (1, true);");
    let result = merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll).unwrap();
    assert_eq!(result.tables[0].rows_updated, 1);
    let conn = Connection::open(&base_copy).unwrap();
    let flag: bool = conn.query_row("SELECT flag FROM t WHERE id = 1", [], |r| r.get(0)).unwrap();
    assert!(!flag);
}

#[test]
fn merge_null_roundtrip() {
    let base = create_db("merge_null_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'something');");
    let other = create_db("merge_null_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, NULL);");
    let base_copy = create_db("merge_null_copy",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'something');");
    merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll).unwrap();
    let conn = Connection::open(&base_copy).unwrap();
    let val: Option<String> = conn.query_row("SELECT val FROM t WHERE id = 1", [], |r| r.get(0)).unwrap();
    assert!(val.is_none());
}

#[test]
fn merge_decimal_roundtrip() {
    let base = create_db("merge_dec_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, amount DECIMAL(10,2));
         INSERT INTO t VALUES (1, 99.99);");
    let other = create_db("merge_dec_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, amount DECIMAL(10,2));
         INSERT INTO t VALUES (1, 150.75);");
    let base_copy = create_db("merge_dec_copy",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, amount DECIMAL(10,2));
         INSERT INTO t VALUES (1, 99.99);");
    merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll).unwrap();
    let conn = Connection::open(&base_copy).unwrap();
    let amount: String = conn.query_row("SELECT amount::VARCHAR FROM t WHERE id = 1", [], |r| r.get(0)).unwrap();
    assert_eq!(amount, "150.75");
}

#[test]
fn merge_keyless_table() {
    let base = create_db("merge_keyless_base",
        "CREATE TABLE t (a VARCHAR, b INTEGER);
         INSERT INTO t VALUES ('keep', 1);
         INSERT INTO t VALUES ('remove', 2);");
    let other = create_db("merge_keyless_other",
        "CREATE TABLE t (a VARCHAR, b INTEGER);
         INSERT INTO t VALUES ('keep', 1);
         INSERT INTO t VALUES ('added', 3);");
    let base_copy = create_db("merge_keyless_copy",
        "CREATE TABLE t (a VARCHAR, b INTEGER);
         INSERT INTO t VALUES ('keep', 1);
         INSERT INTO t VALUES ('remove', 2);");
    let result = merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll).unwrap();
    assert_eq!(result.tables[0].rows_inserted, 1);
    assert_eq!(result.tables[0].rows_deleted, 1);
    // Verify final state
    let conn = Connection::open(&base_copy).unwrap();
    let count: u64 = conn.query_row("SELECT COUNT(*) FROM t", [], |r| r.get(0)).unwrap();
    assert_eq!(count, 2);
}

// ============================================================
// 12. DIFF-THEN-MERGE CONSISTENCY
// ============================================================

#[test]
fn diff_then_merge_produces_identical() {
    let base = create_db("dtm_base",
        "CREATE TABLE users (id INTEGER PRIMARY KEY, name VARCHAR, score INTEGER);
         INSERT INTO users VALUES (1, 'Alice', 100);
         INSERT INTO users VALUES (2, 'Bob', 200);
         INSERT INTO users VALUES (3, 'Charlie', 300);
         CREATE TABLE logs (ts VARCHAR, msg VARCHAR);
         INSERT INTO logs VALUES ('t1', 'm1');
         INSERT INTO logs VALUES ('t2', 'm2');");
    let other = create_db("dtm_other",
        "CREATE TABLE users (id INTEGER PRIMARY KEY, name VARCHAR, score INTEGER);
         INSERT INTO users VALUES (1, 'Alice', 150);
         INSERT INTO users VALUES (2, 'Bob', 200);
         INSERT INTO users VALUES (4, 'Diana', 400);
         CREATE TABLE logs (ts VARCHAR, msg VARCHAR);
         INSERT INTO logs VALUES ('t1', 'm1');
         INSERT INTO logs VALUES ('t3', 'm3');");

    let base_copy = create_db("dtm_copy",
        "CREATE TABLE users (id INTEGER PRIMARY KEY, name VARCHAR, score INTEGER);
         INSERT INTO users VALUES (1, 'Alice', 100);
         INSERT INTO users VALUES (2, 'Bob', 200);
         INSERT INTO users VALUES (3, 'Charlie', 300);
         CREATE TABLE logs (ts VARCHAR, msg VARCHAR);
         INSERT INTO logs VALUES ('t1', 'm1');
         INSERT INTO logs VALUES ('t2', 'm2');");

    // Merge all changes
    merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll).unwrap();

    // Diff again — should show 0 changes
    let report = diff(&db_config(&base_copy), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.summary.total_added, 0);
    assert_eq!(report.summary.total_removed, 0);
    assert_eq!(report.summary.total_modified, 0);
}

#[test]
fn merge_preserves_unrelated_tables() {
    let base = create_db("merge_pres_base",
        "CREATE TABLE t1 (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t1 VALUES (1, 'old');
         CREATE TABLE t2 (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t2 VALUES (1, 'untouched');");
    let other = create_db("merge_pres_other",
        "CREATE TABLE t1 (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t1 VALUES (1, 'new');
         CREATE TABLE t2 (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t2 VALUES (1, 'untouched');");
    let base_copy = create_db("merge_pres_copy",
        "CREATE TABLE t1 (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t1 VALUES (1, 'old');
         CREATE TABLE t2 (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t2 VALUES (1, 'untouched');");

    merge(
        &db_config(&base_copy),
        &db_config(&other),
        &MergeStrategy::AcceptTables(vec!["t1".to_string()]),
    ).unwrap();

    let conn = Connection::open(&base_copy).unwrap();
    let val: String = conn.query_row("SELECT val FROM t2 WHERE id = 1", [], |r| r.get(0)).unwrap();
    assert_eq!(val, "untouched");
}

// ============================================================
// 13. OUTPUT FORMAT EDGE CASES
// ============================================================

#[test]
fn json_output_is_valid() {
    let base = create_db("json_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'hello');");
    let other = create_db("json_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'world');
         INSERT INTO t VALUES (2, 'new');");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    let json_str = output::format_json(&report);
    // Verify it's valid JSON
    let parsed: serde_json::Value = serde_json::from_str(&json_str).unwrap();
    assert!(parsed.is_object());
    assert!(parsed["tables"].is_array());
}

#[test]
fn json_with_null_values() {
    let base = create_db("json_null_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, NULL);");
    let other = create_db("json_null_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'set');");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    let json_str = output::format_json(&report);
    let parsed: serde_json::Value = serde_json::from_str(&json_str).unwrap();
    // base_value should be null in JSON
    let base_val = &parsed["tables"][0]["modified"][0]["changes"][0]["base_value"];
    assert!(base_val.is_null());
}

#[test]
fn json_with_special_chars_in_values() {
    let base = create_db("json_special_base",
        r#"CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
           INSERT INTO t VALUES (1, 'line1
line2');
           INSERT INTO t VALUES (2, 'has "quotes" and \ backslash');"#);
    let other = create_db("json_special_other",
        r#"CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
           INSERT INTO t VALUES (1, 'changed');
           INSERT INTO t VALUES (2, 'changed');"#);
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    let json_str = output::format_json(&report);
    // Must be valid JSON despite special characters
    let _parsed: serde_json::Value = serde_json::from_str(&json_str).unwrap();
}

#[test]
fn json_empty_diff() {
    let sql = "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
               INSERT INTO t VALUES (1, 'same');";
    let base = create_db("json_empty_base", sql);
    let other = create_db("json_empty_other", sql);
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    let json_str = output::format_json(&report);
    let parsed: serde_json::Value = serde_json::from_str(&json_str).unwrap();
    assert_eq!(parsed["summary"]["total_added"], 0);
    assert_eq!(parsed["summary"]["total_removed"], 0);
    assert_eq!(parsed["summary"]["total_modified"], 0);
}

// ============================================================
// 14. PERFORMANCE / SCALE
// ============================================================

#[test]
fn large_table_10k_rows_small_diff() {
    // Build SQL to insert 10k rows
    let mut base_sql = String::from("CREATE TABLE t (id INTEGER PRIMARY KEY, val INTEGER, name VARCHAR);\n");
    let mut other_sql = base_sql.clone();
    for i in 0..10_000 {
        base_sql.push_str(&format!("INSERT INTO t VALUES ({i}, {i}, 'name_{i}');\n"));
        if i == 5000 {
            // Modified row
            other_sql.push_str(&format!("INSERT INTO t VALUES ({i}, 99999, 'changed');\n"));
        } else if i == 9999 {
            // Skip last row (removed)
            continue;
        } else {
            other_sql.push_str(&format!("INSERT INTO t VALUES ({i}, {i}, 'name_{i}');\n"));
        }
    }
    // Add one new row
    other_sql.push_str("INSERT INTO t VALUES (10000, 10000, 'new_row');\n");

    let base = create_db("large_10k_base", &base_sql);
    let other = create_db("large_10k_other", &other_sql);

    let start = std::time::Instant::now();
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    let elapsed = start.elapsed();

    assert_eq!(report.tables[0].summary.added_count, 1);
    assert_eq!(report.tables[0].summary.removed_count, 1);
    assert_eq!(report.tables[0].summary.modified_count, 1);
    assert!(elapsed.as_secs() < 30, "Diff took too long: {elapsed:?}");
}

#[test]
fn wide_table_50_columns() {
    let mut create_base = String::from("CREATE TABLE t (id INTEGER PRIMARY KEY");
    let mut create_other = create_base.clone();
    for i in 0..50 {
        create_base.push_str(&format!(", col_{i} VARCHAR"));
        create_other.push_str(&format!(", col_{i} VARCHAR"));
    }
    create_base.push_str(");\n");
    create_other.push_str(");\n");

    let mut insert_base = String::from("INSERT INTO t VALUES (1");
    let mut insert_other = String::from("INSERT INTO t VALUES (1");
    for i in 0..50 {
        insert_base.push_str(&format!(", 'val_{i}'"));
        if i == 25 {
            insert_other.push_str(", 'changed'");
        } else {
            insert_other.push_str(&format!(", 'val_{i}'"));
        }
    }
    insert_base.push_str(");\n");
    insert_other.push_str(");\n");

    let base = create_db("wide_base", &format!("{create_base}{insert_base}"));
    let other = create_db("wide_other", &format!("{create_other}{insert_other}"));
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);
    assert_eq!(report.tables[0].modified[0].changes.len(), 1);
    assert_eq!(report.tables[0].modified[0].changes[0].column, "col_25");
}

#[test]
fn many_tables() {
    let mut sql = String::new();
    for i in 0..50 {
        sql.push_str(&format!(
            "CREATE TABLE t_{i} (id INTEGER PRIMARY KEY, val INTEGER);
             INSERT INTO t_{i} VALUES (1, {i});\n"
        ));
    }
    let base = create_db("many_tables_base", &sql);

    let mut other_sql = String::new();
    for i in 0..50 {
        let val = if i % 10 == 0 { i + 100 } else { i };
        other_sql.push_str(&format!(
            "CREATE TABLE t_{i} (id INTEGER PRIMARY KEY, val INTEGER);
             INSERT INTO t_{i} VALUES (1, {val});\n"
        ));
    }
    let other = create_db("many_tables_other", &other_sql);
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.summary.tables_compared, 50);
    assert_eq!(report.summary.tables_with_changes, 5); // i=0,10,20,30,40
}

// ============================================================
// 15. FILE SYSTEM EDGE CASES
// ============================================================

#[test]
fn file_not_found() {
    let existing = create_db("exists_fs", "SELECT 1;");
    let result = diff(
        &db_config(&existing),
        &DatabaseConfig::new("/tmp/nonexistent_diffy_duck_test.duckdb"),
        &default_opts(),
    );
    assert!(result.is_err());
    let err = result.unwrap_err();
    assert!(matches!(err, DiffError::OpenFailed { .. }));
}

#[test]
fn diff_same_file_as_both() {
    let db = create_db("same_file",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'hello');");
    let report = diff(&db_config(&db), &db_config(&db), &default_opts()).unwrap();
    assert_eq!(report.summary.total_added, 0);
    assert_eq!(report.summary.total_removed, 0);
    assert_eq!(report.summary.total_modified, 0);
}

// ============================================================
// 16. DIFF OPTIONS
// ============================================================

#[test]
fn summary_only_mode() {
    let base = create_db("summary_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'a');
         INSERT INTO t VALUES (2, 'b');");
    let other = create_db("summary_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'changed');
         INSERT INTO t VALUES (3, 'new');");
    let mut opts = default_opts();
    opts.summary_only = true;
    let report = diff(&db_config(&base), &db_config(&other), &opts).unwrap();
    assert_eq!(report.tables[0].summary.added_count, 1);
    assert_eq!(report.tables[0].summary.removed_count, 1);
    assert_eq!(report.tables[0].summary.modified_count, 1);
    // But no row details
    assert!(report.tables[0].added.is_empty());
    assert!(report.tables[0].removed.is_empty());
    assert!(report.tables[0].modified.is_empty());
}

#[test]
fn max_rows_limit() {
    let mut base_sql = String::from("CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);\n");
    let mut other_sql = base_sql.clone();
    for i in 0..100 {
        base_sql.push_str(&format!("INSERT INTO t VALUES ({i}, 'base');\n"));
        other_sql.push_str(&format!("INSERT INTO t VALUES ({i}, 'other');\n"));
    }
    let base = create_db("maxrows_base", &base_sql);
    let other = create_db("maxrows_other", &other_sql);

    let mut opts = default_opts();
    opts.max_rows_per_table = Some(5);
    let report = diff(&db_config(&base), &db_config(&other), &opts).unwrap();
    // Should limit to 5 modified rows shown
    assert!(report.tables[0].modified.len() <= 5);
}

#[test]
fn include_and_exclude_table() {
    let sql = "
        CREATE TABLE t1 (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t1 VALUES (1, 'a');
        CREATE TABLE t2 (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t2 VALUES (1, 'b');
        CREATE TABLE t3 (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t3 VALUES (1, 'c');";
    let base = create_db("inc_exc_base", sql);
    let other = create_db("inc_exc_other",
        "CREATE TABLE t1 (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t1 VALUES (1, 'x');
         CREATE TABLE t2 (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t2 VALUES (1, 'y');
         CREATE TABLE t3 (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t3 VALUES (1, 'z');");

    let mut opts = default_opts();
    opts.include_tables = Some(vec!["t1".to_string(), "t2".to_string()]);
    opts.exclude_tables = Some(vec!["t2".to_string()]);
    let report = diff(&db_config(&base), &db_config(&other), &opts).unwrap();
    // Only t1 should be compared (t2 excluded, t3 not included)
    assert_eq!(report.summary.tables_compared, 1);
    assert_eq!(report.tables[0].table.name, "t1");
}

// ============================================================
// 17. SCHEMA INSPECTION
// ============================================================

#[test]
fn inspect_schema_basic() {
    let db = create_db("inspect",
        "CREATE TABLE users (id INTEGER PRIMARY KEY, name VARCHAR NOT NULL, email VARCHAR);
         INSERT INTO users VALUES (1, 'Alice', 'a@b.com');");
    let tables = inspect_schema(&db_config(&db)).unwrap();
    assert_eq!(tables.len(), 1);
    assert_eq!(tables[0].table_ref.name, "users");
    assert_eq!(tables[0].columns.len(), 3);
    assert!(matches!(tables[0].key_strategy, KeyStrategy::PrimaryKey(ref cols) if cols == &["id"]));
}

#[test]
fn inspect_schema_multiple_tables() {
    let db = create_db("inspect_multi",
        "CREATE TABLE t1 (id INTEGER PRIMARY KEY);
         CREATE TABLE t2 (a VARCHAR, b VARCHAR);");
    let tables = inspect_schema(&db_config(&db)).unwrap();
    assert_eq!(tables.len(), 2);
}

// ============================================================
// 18. MERGE WITH MULTIPLE CHANGE TYPES IN ONE TABLE
// ============================================================

#[test]
fn merge_all_change_types_one_table() {
    let base = create_db("merge_all_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR, score INTEGER);
         INSERT INTO t VALUES (1, 'keep', 100);
         INSERT INTO t VALUES (2, 'modify', 200);
         INSERT INTO t VALUES (3, 'remove', 300);");
    let other = create_db("merge_all_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR, score INTEGER);
         INSERT INTO t VALUES (1, 'keep', 100);
         INSERT INTO t VALUES (2, 'modified', 250);
         INSERT INTO t VALUES (4, 'added', 400);");
    let base_copy = create_db("merge_all_copy",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR, score INTEGER);
         INSERT INTO t VALUES (1, 'keep', 100);
         INSERT INTO t VALUES (2, 'modify', 200);
         INSERT INTO t VALUES (3, 'remove', 300);");

    let result = merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll).unwrap();
    assert_eq!(result.tables[0].rows_inserted, 1);
    assert_eq!(result.tables[0].rows_deleted, 1);
    assert_eq!(result.tables[0].rows_updated, 1);

    // Verify final state matches other
    let report = diff(&db_config(&base_copy), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.summary.total_added, 0);
    assert_eq!(report.summary.total_removed, 0);
    assert_eq!(report.summary.total_modified, 0);
}

// ============================================================
// 19. TIMESTAMP AND INTERVAL EDGE CASES
// ============================================================

#[test]
fn timestamp_microsecond_diff() {
    let base = create_db("ts_micro_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, ts TIMESTAMP);
         INSERT INTO t VALUES (1, '2024-01-15 10:30:00.000001');");
    let other = create_db("ts_micro_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, ts TIMESTAMP);
         INSERT INTO t VALUES (1, '2024-01-15 10:30:00.000002');");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);
}

// ============================================================
// 20. MERGE MULTIPLE TABLES
// ============================================================

#[test]
fn merge_multiple_tables_simultaneously() {
    let base = create_db("merge_multi_base",
        "CREATE TABLE users (id INTEGER PRIMARY KEY, name VARCHAR);
         INSERT INTO users VALUES (1, 'Alice');
         CREATE TABLE products (id INTEGER PRIMARY KEY, name VARCHAR, price DECIMAL(10,2));
         INSERT INTO products VALUES (1, 'Widget', 9.99);
         INSERT INTO products VALUES (2, 'Gadget', 24.99);");
    let other = create_db("merge_multi_other",
        "CREATE TABLE users (id INTEGER PRIMARY KEY, name VARCHAR);
         INSERT INTO users VALUES (1, 'Alice');
         INSERT INTO users VALUES (2, 'Bob');
         CREATE TABLE products (id INTEGER PRIMARY KEY, name VARCHAR, price DECIMAL(10,2));
         INSERT INTO products VALUES (1, 'Widget', 12.99);
         INSERT INTO products VALUES (2, 'Gadget', 24.99);");
    let base_copy = create_db("merge_multi_copy",
        "CREATE TABLE users (id INTEGER PRIMARY KEY, name VARCHAR);
         INSERT INTO users VALUES (1, 'Alice');
         CREATE TABLE products (id INTEGER PRIMARY KEY, name VARCHAR, price DECIMAL(10,2));
         INSERT INTO products VALUES (1, 'Widget', 9.99);
         INSERT INTO products VALUES (2, 'Gadget', 24.99);");

    let result = merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll).unwrap();
    assert_eq!(result.tables.len(), 2);
    assert_eq!(result.total_applied, 2); // 1 user added + 1 product updated

    // Verify
    let report = diff(&db_config(&base_copy), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.summary.total_added + report.summary.total_removed + report.summary.total_modified, 0);
}

// ============================================================
// 21. QUOTE_IDENT EDGE CASES (via integration)
// ============================================================

#[test]
fn column_name_value_as_keyword() {
    let base = create_db("col_kw_base",
        r#"CREATE TABLE t (id INTEGER PRIMARY KEY, "order" INTEGER, "group" VARCHAR);
           INSERT INTO t VALUES (1, 10, 'a');"#);
    let other = create_db("col_kw_other",
        r#"CREATE TABLE t (id INTEGER PRIMARY KEY, "order" INTEGER, "group" VARCHAR);
           INSERT INTO t VALUES (1, 20, 'b');"#);
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);
    assert_eq!(report.tables[0].modified[0].changes.len(), 2);

    // Also test merge
    let base_copy = create_db("col_kw_copy",
        r#"CREATE TABLE t (id INTEGER PRIMARY KEY, "order" INTEGER, "group" VARCHAR);
           INSERT INTO t VALUES (1, 10, 'a');"#);
    let result = merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll).unwrap();
    assert_eq!(result.tables[0].rows_updated, 1);
}

// ============================================================
// 22. LARGE MERGE
// ============================================================

#[test]
fn large_merge_many_additions() {
    let base_sql = "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);\n";
    let mut other_sql = String::from(base_sql);
    for i in 0..500 {
        other_sql.push_str(&format!("INSERT INTO t VALUES ({i}, 'val_{i}');\n"));
    }
    let base = create_db("large_merge_base", base_sql);
    let other = create_db("large_merge_other", &other_sql);
    let base_copy = create_db("large_merge_copy", base_sql);

    let start = std::time::Instant::now();
    let result = merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll).unwrap();
    let elapsed = start.elapsed();

    assert_eq!(result.tables[0].rows_inserted, 500);
    assert!(elapsed.as_secs() < 30, "Merge took too long: {elapsed:?}");

    // Verify
    let conn = Connection::open(&base_copy).unwrap();
    let count: u64 = conn.query_row("SELECT COUNT(*) FROM t", [], |r| r.get(0)).unwrap();
    assert_eq!(count, 500);
}

// ============================================================
// 23. EDGE CASES IN DIFF REPORT STRUCTURE
// ============================================================

#[test]
fn diff_only_additions() {
    let base = create_db("only_add_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'a');");
    let other = create_db("only_add_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'a');
         INSERT INTO t VALUES (2, 'b');
         INSERT INTO t VALUES (3, 'c');");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.added_count, 2);
    assert_eq!(report.tables[0].summary.removed_count, 0);
    assert_eq!(report.tables[0].summary.modified_count, 0);
}

#[test]
fn diff_only_removals() {
    let base = create_db("only_rm_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'a');
         INSERT INTO t VALUES (2, 'b');
         INSERT INTO t VALUES (3, 'c');");
    let other = create_db("only_rm_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'a');");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.added_count, 0);
    assert_eq!(report.tables[0].summary.removed_count, 2);
    assert_eq!(report.tables[0].summary.modified_count, 0);
}

#[test]
fn diff_only_modifications() {
    let base = create_db("only_mod_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR, num INTEGER);
         INSERT INTO t VALUES (1, 'a', 1);
         INSERT INTO t VALUES (2, 'b', 2);");
    let other = create_db("only_mod_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR, num INTEGER);
         INSERT INTO t VALUES (1, 'x', 10);
         INSERT INTO t VALUES (2, 'y', 20);");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.added_count, 0);
    assert_eq!(report.tables[0].summary.removed_count, 0);
    assert_eq!(report.tables[0].summary.modified_count, 2);
    // Each modified row should have 2 changes (val + num)
    for m in &report.tables[0].modified {
        assert_eq!(m.changes.len(), 2);
    }
}

// ============================================================
// 24. UUID PRIMARY KEY
// ============================================================

#[test]
fn uuid_primary_key() {
    let base = create_db("uuid_pk_base",
        "CREATE TABLE t (id UUID PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES ('550e8400-e29b-41d4-a716-446655440000', 'old');
         INSERT INTO t VALUES ('6ba7b810-9dad-11d1-80b4-00c04fd430c8', 'keep');");
    let other = create_db("uuid_pk_other",
        "CREATE TABLE t (id UUID PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES ('550e8400-e29b-41d4-a716-446655440000', 'new');
         INSERT INTO t VALUES ('6ba7b810-9dad-11d1-80b4-00c04fd430c8', 'keep');");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);
}

// ============================================================
// 25. KEYLESS TABLE DUPLICATE ROWS
// ============================================================

#[test]
fn keyless_duplicate_rows_identical() {
    // Both have the same duplicate rows — EXCEPT should show no diff
    let sql = "CREATE TABLE t (val VARCHAR);
               INSERT INTO t VALUES ('dup');
               INSERT INTO t VALUES ('dup');
               INSERT INTO t VALUES ('unique');";
    let base = create_db("dup_id_base", sql);
    let other = create_db("dup_id_other", sql);
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    // EXCEPT is set-based, so duplicates don't matter for comparison
    assert_eq!(report.tables[0].summary.total_changes(), 0);
}

// ============================================================
// 26. MULTIPLE COLUMN MODIFICATIONS
// ============================================================

#[test]
fn multiple_columns_changed_per_row() {
    let base = create_db("multi_col_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, a VARCHAR, b INTEGER, c DOUBLE, d BOOLEAN);
         INSERT INTO t VALUES (1, 'old_a', 100, 1.1, true);");
    let other = create_db("multi_col_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, a VARCHAR, b INTEGER, c DOUBLE, d BOOLEAN);
         INSERT INTO t VALUES (1, 'new_a', 200, 2.2, false);");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);
    assert_eq!(report.tables[0].modified[0].changes.len(), 4);
}

// ============================================================
// 27. PARTIAL COLUMN CHANGE
// ============================================================

#[test]
fn only_one_of_many_columns_changed() {
    let base = create_db("partial_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, a VARCHAR, b VARCHAR, c VARCHAR, d VARCHAR, e VARCHAR);
         INSERT INTO t VALUES (1, 'same', 'same', 'same', 'same', 'same');");
    let other = create_db("partial_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, a VARCHAR, b VARCHAR, c VARCHAR, d VARCHAR, e VARCHAR);
         INSERT INTO t VALUES (1, 'same', 'same', 'CHANGED', 'same', 'same');");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);
    assert_eq!(report.tables[0].modified[0].changes.len(), 1);
    assert_eq!(report.tables[0].modified[0].changes[0].column, "c");
}

// ============================================================
// 28. MERGE WITH TIMESTAMP ROUNDTRIP
// ============================================================

#[test]
fn merge_timestamp_roundtrip() {
    let base = create_db("merge_ts_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, ts TIMESTAMP);
         INSERT INTO t VALUES (1, '2024-01-15 10:30:00');");
    let other = create_db("merge_ts_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, ts TIMESTAMP);
         INSERT INTO t VALUES (1, '2024-06-20 14:45:30');");
    let base_copy = create_db("merge_ts_copy",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, ts TIMESTAMP);
         INSERT INTO t VALUES (1, '2024-01-15 10:30:00');");
    merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll).unwrap();
    let conn = Connection::open(&base_copy).unwrap();
    let ts: String = conn.query_row("SELECT ts::VARCHAR FROM t WHERE id = 1", [], |r| r.get(0)).unwrap();
    assert!(ts.contains("2024-06-20"), "Expected 2024-06-20 but got: {ts}");
}

// ============================================================
// 29. MERGE ADDITION WITH COMPOSITE KEY
// ============================================================

#[test]
fn merge_addition_composite_key() {
    let base = create_db("merge_comp_base",
        "CREATE TABLE t (a INTEGER, b INTEGER, val VARCHAR, PRIMARY KEY (a, b));
         INSERT INTO t VALUES (1, 1, 'existing');");
    let other = create_db("merge_comp_other",
        "CREATE TABLE t (a INTEGER, b INTEGER, val VARCHAR, PRIMARY KEY (a, b));
         INSERT INTO t VALUES (1, 1, 'existing');
         INSERT INTO t VALUES (1, 2, 'new');");
    let base_copy = create_db("merge_comp_copy",
        "CREATE TABLE t (a INTEGER, b INTEGER, val VARCHAR, PRIMARY KEY (a, b));
         INSERT INTO t VALUES (1, 1, 'existing');");
    let result = merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll).unwrap();
    assert_eq!(result.tables[0].rows_inserted, 1);
    let conn = Connection::open(&base_copy).unwrap();
    let count: u64 = conn.query_row("SELECT COUNT(*) FROM t", [], |r| r.get(0)).unwrap();
    assert_eq!(count, 2);
}

// ============================================================
// 30. JSON COLUMN EDGE CASES
// ============================================================

#[test]
fn json_column_diff_and_merge() {
    let base = create_db("json_col_base",
        r#"CREATE TABLE t (id VARCHAR PRIMARY KEY, settings JSON NOT NULL);
           INSERT INTO t VALUES ('s1', '{"url": "https://example.com", "count": 42}');"#);
    let other = create_db("json_col_other",
        r#"CREATE TABLE t (id VARCHAR PRIMARY KEY, settings JSON NOT NULL);
           INSERT INTO t VALUES ('s1', '{"url": "https://example.com/v2", "count": 99, "nested": {"a": [1,2,3]}}');"#);
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);

    let base_copy = create_db("json_col_copy",
        r#"CREATE TABLE t (id VARCHAR PRIMARY KEY, settings JSON NOT NULL);
           INSERT INTO t VALUES ('s1', '{"url": "https://example.com", "count": 42}');"#);
    merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll).unwrap();
    let conn = Connection::open(&base_copy).unwrap();
    let settings: String = conn.query_row(
        "SELECT settings->>'url' FROM t WHERE id = 's1'", [], |r| r.get(0)
    ).unwrap();
    assert_eq!(settings, "https://example.com/v2");
}

#[test]
fn json_with_single_quotes_in_values() {
    let base = create_db("json_sq_base",
        r#"CREATE TABLE t (id VARCHAR PRIMARY KEY, data JSON);
           INSERT INTO t VALUES ('r1', '{"note": "it''s fine"}');"#);
    let other = create_db("json_sq_other",
        r#"CREATE TABLE t (id VARCHAR PRIMARY KEY, data JSON);
           INSERT INTO t VALUES ('r1', '{"note": "it''s updated"}');"#);
    let base_copy = create_db("json_sq_copy",
        r#"CREATE TABLE t (id VARCHAR PRIMARY KEY, data JSON);
           INSERT INTO t VALUES ('r1', '{"note": "it''s fine"}');"#);
    merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll).unwrap();
    let conn = Connection::open(&base_copy).unwrap();
    let note: String = conn.query_row(
        "SELECT data->>'note' FROM t WHERE id = 'r1'", [], |r| r.get(0)
    ).unwrap();
    assert_eq!(note, "it's updated");
}

#[test]
fn json_null_vs_empty_object() {
    let base = create_db("json_ne_base",
        r#"CREATE TABLE t (id VARCHAR PRIMARY KEY, data JSON);
           INSERT INTO t VALUES ('r1', NULL);
           INSERT INTO t VALUES ('r2', '{}');
           INSERT INTO t VALUES ('r3', '[]');"#);
    let other = create_db("json_ne_other",
        r#"CREATE TABLE t (id VARCHAR PRIMARY KEY, data JSON);
           INSERT INTO t VALUES ('r1', '{"key": "val"}');
           INSERT INTO t VALUES ('r2', '{"key": "val"}');
           INSERT INTO t VALUES ('r3', '[1, 2, 3]');"#);
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 3);
}

// ============================================================
// 31. VARCHAR[] ARRAY COLUMN EDGE CASES
// ============================================================

#[test]
fn varchar_array_diff_and_merge() {
    let base = create_db("arr_dm_base",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, tags VARCHAR[]);
         INSERT INTO t VALUES ('r1', ['tag1', 'tag2']);
         INSERT INTO t VALUES ('r2', []);
         INSERT INTO t VALUES ('r3', NULL);");
    let other = create_db("arr_dm_other",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, tags VARCHAR[]);
         INSERT INTO t VALUES ('r1', ['tag1', 'tag2', 'tag3']);
         INSERT INTO t VALUES ('r2', ['new_tag']);
         INSERT INTO t VALUES ('r3', ['was_null']);");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 3);

    let base_copy = create_db("arr_dm_copy",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, tags VARCHAR[]);
         INSERT INTO t VALUES ('r1', ['tag1', 'tag2']);
         INSERT INTO t VALUES ('r2', []);
         INSERT INTO t VALUES ('r3', NULL);");
    merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll).unwrap();
    // Verify arrays survived
    let conn = Connection::open(&base_copy).unwrap();
    let tags: String = conn.query_row(
        "SELECT tags::VARCHAR FROM t WHERE id = 'r1'", [], |r| r.get(0)
    ).unwrap();
    assert!(tags.contains("tag3"), "Expected tag3 in {tags}");
}

#[test]
fn integer_array_merge() {
    let base = create_db("intarr_base",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, nums INTEGER[]);
         INSERT INTO t VALUES ('r1', [1, 2, 3]);");
    let other = create_db("intarr_other",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, nums INTEGER[]);
         INSERT INTO t VALUES ('r1', [1, 2, 3, 4]);");
    let base_copy = create_db("intarr_copy",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, nums INTEGER[]);
         INSERT INTO t VALUES ('r1', [1, 2, 3]);");
    merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll).unwrap();
    let conn = Connection::open(&base_copy).unwrap();
    let nums: String = conn.query_row(
        "SELECT nums::VARCHAR FROM t WHERE id = 'r1'", [], |r| r.get(0)
    ).unwrap();
    assert!(nums.contains("4"), "Expected 4 in {nums}");
}

// ============================================================
// 32. SCHEMA EVOLUTION (MIGRATION MISMATCH)
// ============================================================

#[test]
fn schema_evolution_extra_cols_in_other() {
    let base = create_db("evo_base",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, name VARCHAR, amount DECIMAL(15,2));
         INSERT INTO t VALUES ('r1', 'Alice', 100.00);
         INSERT INTO t VALUES ('r2', 'Bob', 200.00);");
    let other = create_db("evo_other",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, name VARCHAR, amount DECIMAL(15,2), new_col BOOLEAN DEFAULT FALSE);
         INSERT INTO t VALUES ('r1', 'Alice', 150.00, TRUE);
         INSERT INTO t VALUES ('r2', 'Bob', 200.00, FALSE);
         INSERT INTO t VALUES ('r3', 'Charlie', 300.00, FALSE);");
    // Should return a schema mismatch error
    let err = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap_err();
    match err {
        DiffError::SchemaMismatch { table, details } => {
            assert_eq!(table, "main.t");
            assert_eq!(details.other_only_columns.len(), 1);
            assert_eq!(details.other_only_columns[0].name, "new_col");
        }
        other => panic!("Expected SchemaMismatch, got: {other:?}"),
    }
}

#[test]
fn schema_evolution_extra_cols_in_base() {
    let base = create_db("evo_base2",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, name VARCHAR, old_col VARCHAR);
         INSERT INTO t VALUES ('r1', 'Alice', 'legacy');
         INSERT INTO t VALUES ('r2', 'Bob', 'legacy');");
    let other = create_db("evo_other2",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, name VARCHAR);
         INSERT INTO t VALUES ('r1', 'Alice');
         INSERT INTO t VALUES ('r2', 'Charlie');");
    // Should return a schema mismatch error
    let err = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap_err();
    match err {
        DiffError::SchemaMismatch { table, details } => {
            assert_eq!(table, "main.t");
            assert_eq!(details.base_only_columns.len(), 1);
            assert_eq!(details.base_only_columns[0].name, "old_col");
        }
        other => panic!("Expected SchemaMismatch, got: {other:?}"),
    }
}

// ============================================================
// 33. WIDE TABLE WITH MANY NULLS (like sys_transactions)
// ============================================================

#[test]
fn wide_table_mostly_nulls() {
    // Simulates sys_transactions where provider columns are mostly NULL
    let base = create_db("wide_null_base",
        "CREATE TABLE t (
            id VARCHAR PRIMARY KEY,
            amount DECIMAL(15,2) NOT NULL,
            description VARCHAR,
            tags VARCHAR[],
            external_ids JSON DEFAULT '{}',
            deleted_at TIMESTAMP,
            parent_id VARCHAR,
            auto_tagged BOOLEAN DEFAULT FALSE,
            csv_fp VARCHAR,
            sf_id VARCHAR,
            sf_posted BIGINT,
            sf_amount VARCHAR,
            sf_desc VARCHAR,
            sf_pending BOOLEAN,
            sf_extra JSON,
            lf_id VARCHAR,
            lf_amount DECIMAL(15,2),
            lf_date DATE,
            is_manual BOOLEAN DEFAULT FALSE
         );
         INSERT INTO t VALUES ('t1', -42.50, 'Grocery', ['food'], '{}', NULL, NULL, FALSE,
            NULL, 'sf-1', 1710000000, '-42.50', 'GROCERY', FALSE, NULL, NULL, NULL, NULL, FALSE);
         INSERT INTO t VALUES ('t2', -15.99, 'Netflix', ['subs'], '{}', NULL, NULL, TRUE,
            NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, FALSE);
         INSERT INTO t VALUES ('t3', -89.99, 'Amazon', ['shop'], '{}', NULL, NULL, FALSE,
            NULL, NULL, NULL, NULL, NULL, NULL, NULL, 'lf-3', -89.99, '2024-03-05', FALSE);");
    let other = create_db("wide_null_other",
        "CREATE TABLE t (
            id VARCHAR PRIMARY KEY,
            amount DECIMAL(15,2) NOT NULL,
            description VARCHAR,
            tags VARCHAR[],
            external_ids JSON DEFAULT '{}',
            deleted_at TIMESTAMP,
            parent_id VARCHAR,
            auto_tagged BOOLEAN DEFAULT FALSE,
            csv_fp VARCHAR,
            sf_id VARCHAR,
            sf_posted BIGINT,
            sf_amount VARCHAR,
            sf_desc VARCHAR,
            sf_pending BOOLEAN,
            sf_extra JSON,
            lf_id VARCHAR,
            lf_amount DECIMAL(15,2),
            lf_date DATE,
            is_manual BOOLEAN DEFAULT FALSE
         );
         INSERT INTO t VALUES ('t1', -42.50, 'Grocery', ['food', 'weekly'], '{}', NULL, NULL, FALSE,
            NULL, 'sf-1', 1710000000, '-42.50', 'GROCERY', FALSE, NULL, NULL, NULL, NULL, FALSE);
         INSERT INTO t VALUES ('t2', -15.99, 'Netflix', ['subs'], '{}', NULL, NULL, TRUE,
            NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, FALSE);
         INSERT INTO t VALUES ('t3', -89.99, 'Amazon', ['shop'], '{}', '2024-03-17 10:00:00', NULL, FALSE,
            NULL, NULL, NULL, NULL, NULL, NULL, NULL, 'lf-3', -89.99, '2024-03-05', FALSE);
         INSERT INTO t VALUES ('t4', -35.00, 'Gas', ['transport'], '{}', NULL, NULL, FALSE,
            NULL, 'sf-4', 1710600000, '-35.00', 'SHELL', FALSE, '{\"cat\": \"gas\"}', NULL, NULL, NULL, FALSE);");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.added_count, 1);    // t4
    assert_eq!(report.tables[0].summary.modified_count, 2); // t1 (tags), t3 (soft-deleted)
    // Verify t1 only changed tags
    let t1_mod = report.tables[0].modified.iter().find(|m| m.key["id"] == "t1").unwrap();
    assert!(t1_mod.changes.iter().any(|c| c.column == "tags"));
    // Verify t3 changed deleted_at
    let t3_mod = report.tables[0].modified.iter().find(|m| m.key["id"] == "t3").unwrap();
    assert!(t3_mod.changes.iter().any(|c| c.column == "deleted_at"));
}

// ============================================================
// 34. SOFT DELETE PATTERN
// ============================================================

#[test]
fn soft_delete_detected_as_modification() {
    let base = create_db("softdel_base",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, val VARCHAR, deleted_at TIMESTAMP);
         INSERT INTO t VALUES ('r1', 'active', NULL);
         INSERT INTO t VALUES ('r2', 'active', NULL);");
    let other = create_db("softdel_other",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, val VARCHAR, deleted_at TIMESTAMP);
         INSERT INTO t VALUES ('r1', 'active', NULL);
         INSERT INTO t VALUES ('r2', 'active', '2024-03-17 10:00:00');");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);
    let change = &report.tables[0].modified[0].changes[0];
    assert_eq!(change.column, "deleted_at");
    assert!(change.base_value.is_null());
    assert!(change.other_value.is_string());
}

#[test]
fn soft_delete_merge_roundtrip() {
    let base_copy = create_db("softdel_merge",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, val VARCHAR, deleted_at TIMESTAMP);
         INSERT INTO t VALUES ('r1', 'active', NULL);");
    let other = create_db("softdel_merge_other",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, val VARCHAR, deleted_at TIMESTAMP);
         INSERT INTO t VALUES ('r1', 'active', '2024-03-17 10:00:00');");
    merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll).unwrap();
    let conn = Connection::open(&base_copy).unwrap();
    let deleted: Option<String> = conn.query_row(
        "SELECT deleted_at::VARCHAR FROM t WHERE id = 'r1'", [], |r| r.get(0)
    ).unwrap();
    assert!(deleted.is_some());
    assert!(deleted.unwrap().contains("2024-03-17"));
}

// ============================================================
// 35. PARENT-CHILD RELATIONSHIPS (split transactions)
// ============================================================

#[test]
fn parent_child_rows() {
    let base = create_db("parent_base",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, parent_id VARCHAR, amount DECIMAL(15,2));
         INSERT INTO t VALUES ('p1', NULL, -100.00);
         INSERT INTO t VALUES ('p1-a', 'p1', -60.00);
         INSERT INTO t VALUES ('p1-b', 'p1', -40.00);");
    let other = create_db("parent_other",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, parent_id VARCHAR, amount DECIMAL(15,2));
         INSERT INTO t VALUES ('p1', NULL, -100.00);
         INSERT INTO t VALUES ('p1-a', 'p1', -70.00);
         INSERT INTO t VALUES ('p1-b', 'p1', -30.00);");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 2); // both children changed
    assert_eq!(report.tables[0].summary.added_count, 0);
    assert_eq!(report.tables[0].summary.removed_count, 0);
}

// ============================================================
// 36. VIEWS EXCLUDED FROM DIFF
// ============================================================

#[test]
fn views_excluded_from_diff() {
    let base = create_db("views_base",
        "CREATE TABLE raw (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO raw VALUES (1, 'hello');
         CREATE VIEW computed AS SELECT id, upper(val) AS val_upper FROM raw;");
    let other = create_db("views_other",
        "CREATE TABLE raw (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO raw VALUES (1, 'world');
         CREATE VIEW computed AS SELECT id, upper(val) AS val_upper FROM raw;");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    // Only 'raw' should be compared, not 'computed' view
    assert_eq!(report.summary.tables_compared, 1);
    assert_eq!(report.tables[0].table.name, "raw");
}

// ============================================================
// 37. MULTIPLE PLUGIN SCHEMAS SIMULTANEOUSLY
// ============================================================

#[test]
fn multi_schema_diff_and_merge() {
    let schema_sql = "
        CREATE SCHEMA plugin_a;
        CREATE SCHEMA plugin_b;
        CREATE TABLE main.core (id INTEGER PRIMARY KEY, val VARCHAR);
        CREATE TABLE plugin_a.data (id INTEGER PRIMARY KEY, setting VARCHAR);
        CREATE TABLE plugin_b.data (id INTEGER PRIMARY KEY, config JSON);";
    let base = create_db("multi_plug_base",
        &format!("{schema_sql}
         INSERT INTO main.core VALUES (1, 'original');
         INSERT INTO plugin_a.data VALUES (1, 'a_val');
         INSERT INTO plugin_b.data VALUES (1, '{{\"key\": \"b_val\"}}');"));
    let other = create_db("multi_plug_other",
        &format!("{schema_sql}
         INSERT INTO main.core VALUES (1, 'changed');
         INSERT INTO plugin_a.data VALUES (1, 'a_new');
         INSERT INTO plugin_a.data VALUES (2, 'a_added');
         INSERT INTO plugin_b.data VALUES (1, '{{\"key\": \"b_new\"}}');"));
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.summary.tables_compared, 3);
    assert_eq!(report.summary.tables_with_changes, 3);

    // Merge
    let base_copy = create_db("multi_plug_copy",
        &format!("{schema_sql}
         INSERT INTO main.core VALUES (1, 'original');
         INSERT INTO plugin_a.data VALUES (1, 'a_val');
         INSERT INTO plugin_b.data VALUES (1, '{{\"key\": \"b_val\"}}');"));
    merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll).unwrap();

    let verify = diff(&db_config(&base_copy), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(verify.summary.total_added + verify.summary.total_removed + verify.summary.total_modified, 0);
}

// ============================================================
// 38. PLUGIN ONLY IN ONE DATABASE
// ============================================================

#[test]
fn plugin_schema_only_in_other() {
    let base = create_db("plugin_only_base",
        "CREATE TABLE core (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO core VALUES (1, 'data');");
    let other = create_db("plugin_only_other",
        "CREATE TABLE core (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO core VALUES (1, 'data');
         CREATE SCHEMA plugin_goals;
         CREATE TABLE plugin_goals.goals (id VARCHAR PRIMARY KEY, name VARCHAR);
         INSERT INTO plugin_goals.goals VALUES ('g1', 'Save Money');");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.summary.tables_compared, 1); // only core
    assert_eq!(report.other_only_tables.len(), 1);
    assert_eq!(report.other_only_tables[0].schema, "plugin_goals");
}

// ============================================================
// 39. DECIMAL FINANCIAL PRECISION
// ============================================================

#[test]
fn decimal_financial_amounts() {
    let base = create_db("fin_base",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, amount DECIMAL(15,2), expected DECIMAL(12,2));
         INSERT INTO t VALUES ('r1', 1234567890.12, 500.00);
         INSERT INTO t VALUES ('r2', -0.01, 0.01);
         INSERT INTO t VALUES ('r3', 0.00, 0.00);");
    let other = create_db("fin_other",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, amount DECIMAL(15,2), expected DECIMAL(12,2));
         INSERT INTO t VALUES ('r1', 1234567890.13, 550.00);
         INSERT INTO t VALUES ('r2', -0.02, 0.01);
         INSERT INTO t VALUES ('r3', 0.00, 0.00);");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 2);
    // Verify penny differences detected
    let r2_mod = report.tables[0].modified.iter().find(|m| m.key["id"] == "r2").unwrap();
    assert_eq!(r2_mod.changes.len(), 1);
    assert_eq!(r2_mod.changes[0].column, "amount");
}

#[test]
fn decimal_merge_preserves_cents() {
    let base_copy = create_db("fin_merge",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, amount DECIMAL(15,2));
         INSERT INTO t VALUES ('r1', 99.99);");
    let other = create_db("fin_merge_other",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, amount DECIMAL(15,2));
         INSERT INTO t VALUES ('r1', 100.01);");
    merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll).unwrap();
    let conn = Connection::open(&base_copy).unwrap();
    let amount: String = conn.query_row(
        "SELECT amount::VARCHAR FROM t WHERE id = 'r1'", [], |r| r.get(0)
    ).unwrap();
    assert_eq!(amount, "100.01");
}

// ============================================================
// 40. NEGATIVE DECIMAL AND BIGINT
// ============================================================

#[test]
fn negative_decimal_balance() {
    let base = create_db("neg_dec_base",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, balance DECIMAL(15,2));
         INSERT INTO t VALUES ('credit', -1250.75);");
    let other = create_db("neg_dec_other",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, balance DECIMAL(15,2));
         INSERT INTO t VALUES ('credit', -890.25);");
    let base_copy = create_db("neg_dec_copy",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, balance DECIMAL(15,2));
         INSERT INTO t VALUES ('credit', -1250.75);");
    merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll).unwrap();
    let conn = Connection::open(&base_copy).unwrap();
    let bal: String = conn.query_row(
        "SELECT balance::VARCHAR FROM t WHERE id = 'credit'", [], |r| r.get(0)
    ).unwrap();
    assert_eq!(bal, "-890.25");
}

#[test]
fn bigint_unix_timestamp() {
    let base = create_db("bigint_ts_base",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, sf_balance_date BIGINT);
         INSERT INTO t VALUES ('acc1', 1710000000);");
    let other = create_db("bigint_ts_other",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, sf_balance_date BIGINT);
         INSERT INTO t VALUES ('acc1', 1710900000);");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);
    let change = &report.tables[0].modified[0].changes[0];
    assert_eq!(change.base_value, serde_json::json!(1710000000));
    assert_eq!(change.other_value, serde_json::json!(1710900000));
}

// ============================================================
// 41. EMPTY ARRAY VS NULL ARRAY
// ============================================================

#[test]
fn empty_array_vs_null() {
    let base = create_db("arr_null_base",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, tags VARCHAR[]);
         INSERT INTO t VALUES ('r1', []);
         INSERT INTO t VALUES ('r2', NULL);");
    let other = create_db("arr_null_other",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, tags VARCHAR[]);
         INSERT INTO t VALUES ('r1', NULL);
         INSERT INTO t VALUES ('r2', []);");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 2);
}

// ============================================================
// 42. TIMESTAMP PRECISION
// ============================================================

#[test]
fn timestamp_with_microseconds() {
    let base = create_db("ts_us_base",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, ts TIMESTAMP);
         INSERT INTO t VALUES ('r1', '2024-03-15 10:30:45.123456');");
    let other = create_db("ts_us_other",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, ts TIMESTAMP);
         INSERT INTO t VALUES ('r1', '2024-03-15 10:30:45.123457');");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);
}

// ============================================================
// 43. EMOJI AND SPECIAL UNICODE IN VALUES
// ============================================================

#[test]
fn emoji_column_values() {
    let base = create_db("emoji_base",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, icon VARCHAR, color VARCHAR);
         INSERT INTO t VALUES ('g1', '🏦', '#10b981');
         INSERT INTO t VALUES ('g2', '✈️', '#f59e0b');");
    let other = create_db("emoji_other",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, icon VARCHAR, color VARCHAR);
         INSERT INTO t VALUES ('g1', '🏦', '#10b981');
         INSERT INTO t VALUES ('g2', '🎯', '#3b82f6');");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);
    let changes = &report.tables[0].modified[0].changes;
    assert_eq!(changes.len(), 2); // icon + color
}

#[test]
fn emoji_merge_roundtrip() {
    let base_copy = create_db("emoji_merge",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, icon VARCHAR);
         INSERT INTO t VALUES ('g1', '🏦');");
    let other = create_db("emoji_merge_other",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, icon VARCHAR);
         INSERT INTO t VALUES ('g1', '🎯');");
    merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll).unwrap();
    let conn = Connection::open(&base_copy).unwrap();
    let icon: String = conn.query_row(
        "SELECT icon FROM t WHERE id = 'g1'", [], |r| r.get(0)
    ).unwrap();
    assert_eq!(icon, "🎯");
}

// ============================================================
// 44. FULL MULTI-TABLE SYNC SCENARIO
// ============================================================

#[test]
fn full_sync_scenario() {
    // Simulates two devices that diverged:
    // - Device A: edited a transaction, added a budget category
    // - Device B: added a transaction, completed a goal
    let schema = "
        CREATE TABLE accounts (id VARCHAR PRIMARY KEY, balance DECIMAL(15,2));
        CREATE TABLE transactions (id VARCHAR PRIMARY KEY, account_id VARCHAR, amount DECIMAL(15,2),
            description VARCHAR, tags VARCHAR[], deleted_at TIMESTAMP);
        CREATE SCHEMA plugin_budget;
        CREATE TABLE plugin_budget.categories (id VARCHAR PRIMARY KEY, month TEXT, name TEXT, expected DECIMAL(12,2));
        CREATE SCHEMA plugin_goals;
        CREATE TABLE plugin_goals.goals (id VARCHAR PRIMARY KEY, name VARCHAR, target DECIMAL(15,2),
            active BOOLEAN, completed BOOLEAN, completed_at TIMESTAMP);";

    let base = create_db("sync_base", &format!("{schema}
        INSERT INTO accounts VALUES ('acc1', 5000.00);
        INSERT INTO transactions VALUES ('t1', 'acc1', -42.50, 'Grocery', ['food'], NULL);
        INSERT INTO transactions VALUES ('t2', 'acc1', -15.99, 'Netflix', ['subs'], NULL);
        INSERT INTO plugin_budget.categories VALUES ('c1', '2024-03', 'Groceries', 500.00);
        INSERT INTO plugin_goals.goals VALUES ('g1', 'Emergency Fund', 30000.00, TRUE, FALSE, NULL);
    "));

    let other = create_db("sync_other", &format!("{schema}
        INSERT INTO accounts VALUES ('acc1', 4942.01);
        INSERT INTO transactions VALUES ('t1', 'acc1', -42.50, 'Grocery Store', ['food', 'weekly'], NULL);
        INSERT INTO transactions VALUES ('t2', 'acc1', -15.99, 'Netflix', ['subs'], NULL);
        INSERT INTO transactions VALUES ('t3', 'acc1', -35.00, 'Gas Station', ['transport'], NULL);
        INSERT INTO plugin_budget.categories VALUES ('c1', '2024-03', 'Groceries', 500.00);
        INSERT INTO plugin_budget.categories VALUES ('c2', '2024-04', 'Groceries', 550.00);
        INSERT INTO plugin_goals.goals VALUES ('g1', 'Emergency Fund', 30000.00, FALSE, TRUE, '2024-03-18 10:00:00');
    "));

    let base_copy = create_db("sync_copy", &format!("{schema}
        INSERT INTO accounts VALUES ('acc1', 5000.00);
        INSERT INTO transactions VALUES ('t1', 'acc1', -42.50, 'Grocery', ['food'], NULL);
        INSERT INTO transactions VALUES ('t2', 'acc1', -15.99, 'Netflix', ['subs'], NULL);
        INSERT INTO plugin_budget.categories VALUES ('c1', '2024-03', 'Groceries', 500.00);
        INSERT INTO plugin_goals.goals VALUES ('g1', 'Emergency Fund', 30000.00, TRUE, FALSE, NULL);
    "));

    // Merge
    let result = merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll).unwrap();
    assert!(result.total_applied > 0);

    // Verify complete sync
    let verify = diff(&db_config(&base_copy), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(verify.summary.total_added, 0);
    assert_eq!(verify.summary.total_removed, 0);
    assert_eq!(verify.summary.total_modified, 0);

    // Verify specific data
    let conn = Connection::open(&base_copy).unwrap();
    let completed: bool = conn.query_row(
        "SELECT completed FROM plugin_goals.goals WHERE id = 'g1'", [], |r| r.get(0)
    ).unwrap();
    assert!(completed);
    let count: u64 = conn.query_row(
        "SELECT COUNT(*) FROM transactions", [], |r| r.get(0)
    ).unwrap();
    assert_eq!(count, 3);
}

// ============================================================
// 45. UNIQUE CONSTRAINT DURING MERGE
// ============================================================

#[test]
fn unique_constraint_addition() {
    let base = create_db("uniq_base",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, date DATE NOT NULL UNIQUE, val DECIMAL(15,2));
         INSERT INTO t VALUES ('s1', '2024-03-01', 1000.00);");
    let other = create_db("uniq_other",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, date DATE NOT NULL UNIQUE, val DECIMAL(15,2));
         INSERT INTO t VALUES ('s1', '2024-03-01', 1000.00);
         INSERT INTO t VALUES ('s2', '2024-03-15', 1500.00);");
    let base_copy = create_db("uniq_copy",
        "CREATE TABLE t (id VARCHAR PRIMARY KEY, date DATE NOT NULL UNIQUE, val DECIMAL(15,2));
         INSERT INTO t VALUES ('s1', '2024-03-01', 1000.00);");
    let result = merge(&db_config(&base_copy), &db_config(&other), &MergeStrategy::AcceptAll).unwrap();
    assert_eq!(result.tables[0].rows_inserted, 1);
}

// ============================================================
// 46. MULTIPLE CHANGES IN SINGLE ROW ACROSS MANY COLUMNS
// ============================================================

#[test]
fn many_columns_few_changes() {
    // 20-column table where only 2 columns changed — verifies we only report actual changes
    let mut cols = "id VARCHAR PRIMARY KEY".to_string();
    let mut base_vals = "'r1'".to_string();
    let mut other_vals = "'r1'".to_string();
    for i in 0..20 {
        cols.push_str(&format!(", c{i} VARCHAR"));
        if i == 7 {
            base_vals.push_str(", 'old_7'");
            other_vals.push_str(", 'new_7'");
        } else if i == 15 {
            base_vals.push_str(", 'old_15'");
            other_vals.push_str(", 'new_15'");
        } else {
            base_vals.push_str(&format!(", 'same_{i}'"));
            other_vals.push_str(&format!(", 'same_{i}'"));
        }
    }
    let base = create_db("manycol_base",
        &format!("CREATE TABLE t ({cols}); INSERT INTO t VALUES ({base_vals});"));
    let other = create_db("manycol_other",
        &format!("CREATE TABLE t ({cols}); INSERT INTO t VALUES ({other_vals});"));
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);
    assert_eq!(report.tables[0].modified[0].changes.len(), 2);
    let changed_cols: Vec<&str> = report.tables[0].modified[0].changes.iter()
        .map(|c| c.column.as_str()).collect();
    assert!(changed_cols.contains(&"c7"));
    assert!(changed_cols.contains(&"c15"));
}

// ============================================================
// THREE-WAY DIFF AND MERGE TESTS
// ============================================================

#[test]
fn diff3_no_changes() {
    let ancestor = create_db("d3_noop_anc", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t VALUES (1, 'a');");
    let a = create_db("d3_noop_a", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t VALUES (1, 'a');");
    let b = create_db("d3_noop_b", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t VALUES (1, 'a');");

    let report = diff3(&db_config(&ancestor), &db_config(&a), &db_config(&b), &default_opts()).unwrap();
    assert_eq!(report.summary.total_conflicts, 0);
    assert_eq!(report.summary.total_non_conflicting, 0);
}

#[test]
fn diff3_one_side_add() {
    let ancestor = create_db("d3_add_anc", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t VALUES (1, 'a');");
    let a = create_db("d3_add_a", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t VALUES (1, 'a');
        INSERT INTO t VALUES (2, 'b');");
    let b = create_db("d3_add_b", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t VALUES (1, 'a');");

    let report = diff3(&db_config(&ancestor), &db_config(&a), &db_config(&b), &default_opts()).unwrap();
    assert_eq!(report.summary.total_conflicts, 0);
    assert_eq!(report.tables[0].summary.added_a, 1);
    assert_eq!(report.tables[0].summary.added_b, 0);
}

#[test]
fn diff3_both_add_same() {
    let ancestor = create_db("d3_both_add_anc", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t VALUES (1, 'a');");
    let a = create_db("d3_both_add_a", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t VALUES (1, 'a');
        INSERT INTO t VALUES (2, 'b');");
    let b = create_db("d3_both_add_b", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t VALUES (1, 'a');
        INSERT INTO t VALUES (2, 'b');");

    let report = diff3(&db_config(&ancestor), &db_config(&a), &db_config(&b), &default_opts()).unwrap();
    assert_eq!(report.summary.total_conflicts, 0);
    assert_eq!(report.tables[0].summary.added_both, 1);
}

#[test]
fn diff3_both_add_conflict() {
    let ancestor = create_db("d3_add_conf_anc", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t VALUES (1, 'a');");
    let a = create_db("d3_add_conf_a", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t VALUES (1, 'a');
        INSERT INTO t VALUES (2, 'from_a');");
    let b = create_db("d3_add_conf_b", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t VALUES (1, 'a');
        INSERT INTO t VALUES (2, 'from_b');");

    let report = diff3(&db_config(&ancestor), &db_config(&a), &db_config(&b), &default_opts()).unwrap();
    assert_eq!(report.summary.total_conflicts, 1);
    assert_eq!(report.tables[0].summary.conflicts, 1);
}

#[test]
fn diff3_one_side_remove() {
    let ancestor = create_db("d3_rm_anc", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t VALUES (1, 'a');
        INSERT INTO t VALUES (2, 'b');");
    let a = create_db("d3_rm_a", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t VALUES (1, 'a');");
    let b = create_db("d3_rm_b", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t VALUES (1, 'a');
        INSERT INTO t VALUES (2, 'b');");

    let report = diff3(&db_config(&ancestor), &db_config(&a), &db_config(&b), &default_opts()).unwrap();
    assert_eq!(report.summary.total_conflicts, 0);
    assert_eq!(report.tables[0].summary.removed_a, 1);
}

#[test]
fn diff3_both_remove_same() {
    let ancestor = create_db("d3_both_rm_anc", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t VALUES (1, 'a');
        INSERT INTO t VALUES (2, 'b');");
    let a = create_db("d3_both_rm_a", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t VALUES (1, 'a');");
    let b = create_db("d3_both_rm_b", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t VALUES (1, 'a');");

    let report = diff3(&db_config(&ancestor), &db_config(&a), &db_config(&b), &default_opts()).unwrap();
    assert_eq!(report.summary.total_conflicts, 0);
    assert_eq!(report.tables[0].summary.removed_both, 1);
}

#[test]
fn diff3_one_side_modify() {
    let ancestor = create_db("d3_mod_anc", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t VALUES (1, 'old');");
    let a = create_db("d3_mod_a", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t VALUES (1, 'new_a');");
    let b = create_db("d3_mod_b", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t VALUES (1, 'old');");

    let report = diff3(&db_config(&ancestor), &db_config(&a), &db_config(&b), &default_opts()).unwrap();
    assert_eq!(report.summary.total_conflicts, 0);
    assert_eq!(report.tables[0].summary.modified_a, 1);
}

#[test]
fn diff3_both_modify_same() {
    let ancestor = create_db("d3_mod_same_anc", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t VALUES (1, 'old');");
    let a = create_db("d3_mod_same_a", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t VALUES (1, 'new');");
    let b = create_db("d3_mod_same_b", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t VALUES (1, 'new');");

    let report = diff3(&db_config(&ancestor), &db_config(&a), &db_config(&b), &default_opts()).unwrap();
    assert_eq!(report.summary.total_conflicts, 0);
    assert_eq!(report.tables[0].summary.modified_both, 1);
}

#[test]
fn diff3_both_modify_conflict() {
    let ancestor = create_db("d3_mod_conf_anc", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t VALUES (1, 'old');");
    let a = create_db("d3_mod_conf_a", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t VALUES (1, 'new_a');");
    let b = create_db("d3_mod_conf_b", "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
        INSERT INTO t VALUES (1, 'new_b');");

    let report = diff3(&db_config(&ancestor), &db_config(&a), &db_config(&b), &default_opts()).unwrap();
    assert_eq!(report.summary.total_conflicts, 1);
}

#[test]
fn diff3_modify_different_columns_no_conflict() {
    let ancestor = create_db("d3_diffcol_anc",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, name VARCHAR, age INTEGER);
         INSERT INTO t VALUES (1, 'Alice', 30);");
    let a = create_db("d3_diffcol_a",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, name VARCHAR, age INTEGER);
         INSERT INTO t VALUES (1, 'Alice Updated', 30);");
    let b = create_db("d3_diffcol_b",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, name VARCHAR, age INTEGER);
         INSERT INTO t VALUES (1, 'Alice', 31);");

    let report = diff3(&db_config(&ancestor), &db_config(&a), &db_config(&b), &default_opts()).unwrap();
    // Different columns modified — no conflict
    assert_eq!(report.summary.total_conflicts, 0);
    // The row has changes from both sides
    let table = &report.tables[0];
    assert!(table.summary.modified_both > 0 || table.summary.modified_a + table.summary.modified_b > 0);
}

#[test]
fn diff3_remove_vs_modify_conflict() {
    let ancestor = create_db("d3_rm_mod_anc",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'x');
         INSERT INTO t VALUES (2, 'y');");
    let a = create_db("d3_rm_mod_a",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'x');");
    // A removed row 2
    let b = create_db("d3_rm_mod_b",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'x');
         INSERT INTO t VALUES (2, 'y_modified');");
    // B modified row 2

    let report = diff3(&db_config(&ancestor), &db_config(&a), &db_config(&b), &default_opts()).unwrap();
    assert_eq!(report.summary.total_conflicts, 1);
}

// ============================================================
// THREE-WAY MERGE TESTS
// ============================================================

#[test]
fn merge3_no_conflicts() {
    let ancestor = create_db("m3_clean_anc",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'orig');
         INSERT INTO t VALUES (2, 'keep');");
    let a = create_db("m3_clean_a",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'from_a');
         INSERT INTO t VALUES (2, 'keep');
         INSERT INTO t VALUES (3, 'new_a');");
    let b = create_db("m3_clean_b",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'orig');
         INSERT INTO t VALUES (2, 'keep');
         INSERT INTO t VALUES (4, 'new_b');");

    // Make a copy of ancestor to merge into
    let target = create_db("m3_clean_target",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'orig');
         INSERT INTO t VALUES (2, 'keep');");

    let result = merge3(&db_config(&target), &db_config(&a), &db_config(&b), &Merge3Strategy::FailOnConflict).unwrap();
    assert!(result.total_applied > 0);

    // Verify: target should now have rows from both sides
    let verify = diff(&db_config(&target), &db_config(&a), &default_opts()).unwrap();
    // Only difference should be row 4 (from B, not in A)
    assert_eq!(verify.summary.total_modified, 0);

    // Check target has all 4 rows
    let conn = Connection::open(&target).unwrap();
    let count: u64 = conn.query_row("SELECT COUNT(*) FROM t", [], |r| r.get(0)).unwrap();
    assert_eq!(count, 4);

    let val1: String = conn.query_row("SELECT val FROM t WHERE id = 1", [], |r| r.get(0)).unwrap();
    assert_eq!(val1, "from_a");
}

#[test]
fn merge3_fail_on_conflict() {
    let ancestor = create_db("m3_fail_anc",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'orig');");
    let a = create_db("m3_fail_a",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'a_version');");
    let b = create_db("m3_fail_b",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'b_version');");

    let target = create_db("m3_fail_target",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'orig');");

    let result = merge3(&db_config(&target), &db_config(&a), &db_config(&b), &Merge3Strategy::FailOnConflict);
    assert!(result.is_err());
    match result.unwrap_err() {
        DiffError::Merge3Conflict { count, .. } => assert_eq!(count, 1),
        e => panic!("Expected Merge3Conflict, got: {e}"),
    }
}

#[test]
fn merge3_accept_a() {
    let ancestor = create_db("m3_acca_anc",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'orig');");
    let a = create_db("m3_acca_a",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'a_wins');");
    let b = create_db("m3_acca_b",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'b_loses');");

    let target = create_db("m3_acca_target",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'orig');");

    let result = merge3(&db_config(&target), &db_config(&a), &db_config(&b), &Merge3Strategy::AcceptA).unwrap();
    assert_eq!(result.conflicts_resolved, 1);

    let conn = Connection::open(&target).unwrap();
    let val: String = conn.query_row("SELECT val FROM t WHERE id = 1", [], |r| r.get(0)).unwrap();
    assert_eq!(val, "a_wins");
}

#[test]
fn merge3_accept_b() {
    let ancestor = create_db("m3_accb_anc",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'orig');");
    let a = create_db("m3_accb_a",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'a_loses');");
    let b = create_db("m3_accb_b",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'b_wins');");

    let target = create_db("m3_accb_target",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'orig');");

    let result = merge3(&db_config(&target), &db_config(&a), &db_config(&b), &Merge3Strategy::AcceptB).unwrap();
    assert_eq!(result.conflicts_resolved, 1);

    let conn = Connection::open(&target).unwrap();
    let val: String = conn.query_row("SELECT val FROM t WHERE id = 1", [], |r| r.get(0)).unwrap();
    assert_eq!(val, "b_wins");
}

#[test]
fn merge3_idempotent() {
    let ancestor = create_db("m3_idem_anc",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'a');");
    let a = create_db("m3_idem_a",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'a');
         INSERT INTO t VALUES (2, 'new');");
    let b = create_db("m3_idem_b",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'a');");

    let target = create_db("m3_idem_target",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'a');");

    // First merge
    merge3(&db_config(&target), &db_config(&a), &db_config(&b), &Merge3Strategy::FailOnConflict).unwrap();

    // Second merge (target now matches a+b, so nothing to merge against original ancestor)
    // Re-create a and b as "target" to verify it matches
    let verify = diff(&db_config(&target), &db_config(&a), &default_opts()).unwrap();
    // Target should now have row 2 from A
    assert_eq!(verify.summary.total_added, 0);
}

#[test]
fn merge3_multi_table() {
    let schema = "
        CREATE TABLE users (id INTEGER PRIMARY KEY, name VARCHAR);
        CREATE TABLE items (id INTEGER PRIMARY KEY, label VARCHAR);";

    let ancestor = create_db("m3_multi_anc", &format!("{schema}
        INSERT INTO users VALUES (1, 'Alice');
        INSERT INTO items VALUES (1, 'Widget');"));
    let a = create_db("m3_multi_a", &format!("{schema}
        INSERT INTO users VALUES (1, 'Alice');
        INSERT INTO users VALUES (2, 'Bob');
        INSERT INTO items VALUES (1, 'Widget');"));
    let b = create_db("m3_multi_b", &format!("{schema}
        INSERT INTO users VALUES (1, 'Alice');
        INSERT INTO items VALUES (1, 'Widget');
        INSERT INTO items VALUES (2, 'Gadget');"));
    let target = create_db("m3_multi_target", &format!("{schema}
        INSERT INTO users VALUES (1, 'Alice');
        INSERT INTO items VALUES (1, 'Widget');"));

    let result = merge3(&db_config(&target), &db_config(&a), &db_config(&b), &Merge3Strategy::FailOnConflict).unwrap();
    assert_eq!(result.total_applied, 2);

    let conn = Connection::open(&target).unwrap();
    let user_count: u64 = conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0)).unwrap();
    let item_count: u64 = conn.query_row("SELECT COUNT(*) FROM items", [], |r| r.get(0)).unwrap();
    assert_eq!(user_count, 2);
    assert_eq!(item_count, 2);
}

#[test]
fn merge3_mixed_operations() {
    let ancestor = create_db("m3_mix_anc",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR, num INTEGER);
         INSERT INTO t VALUES (1, 'keep', 10);
         INSERT INTO t VALUES (2, 'a_will_modify', 20);
         INSERT INTO t VALUES (3, 'b_will_delete', 30);");
    let a = create_db("m3_mix_a",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR, num INTEGER);
         INSERT INTO t VALUES (1, 'keep', 10);
         INSERT INTO t VALUES (2, 'a_modified', 20);
         INSERT INTO t VALUES (3, 'b_will_delete', 30);
         INSERT INTO t VALUES (4, 'a_added', 40);");
    let b = create_db("m3_mix_b",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR, num INTEGER);
         INSERT INTO t VALUES (1, 'keep', 10);
         INSERT INTO t VALUES (2, 'a_will_modify', 20);
         INSERT INTO t VALUES (5, 'b_added', 50);");
    // B deleted row 3

    let target = create_db("m3_mix_target",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR, num INTEGER);
         INSERT INTO t VALUES (1, 'keep', 10);
         INSERT INTO t VALUES (2, 'a_will_modify', 20);
         INSERT INTO t VALUES (3, 'b_will_delete', 30);");

    let result = merge3(&db_config(&target), &db_config(&a), &db_config(&b), &Merge3Strategy::FailOnConflict).unwrap();
    assert!(result.total_applied > 0);

    let conn = Connection::open(&target).unwrap();
    // Row 1: unchanged
    let v1: String = conn.query_row("SELECT val FROM t WHERE id = 1", [], |r| r.get(0)).unwrap();
    assert_eq!(v1, "keep");
    // Row 2: modified by A
    let v2: String = conn.query_row("SELECT val FROM t WHERE id = 2", [], |r| r.get(0)).unwrap();
    assert_eq!(v2, "a_modified");
    // Row 3: deleted by B
    let count3: u64 = conn.query_row("SELECT COUNT(*) FROM t WHERE id = 3", [], |r| r.get(0)).unwrap();
    assert_eq!(count3, 0);
    // Row 4: added by A
    let v4: String = conn.query_row("SELECT val FROM t WHERE id = 4", [], |r| r.get(0)).unwrap();
    assert_eq!(v4, "a_added");
    // Row 5: added by B
    let v5: String = conn.query_row("SELECT val FROM t WHERE id = 5", [], |r| r.get(0)).unwrap();
    assert_eq!(v5, "b_added");
}

// ============================================================
// THREE-WAY MERGE: NEW TABLE HANDLING
// ============================================================

#[test]
fn merge3_table_only_in_a() {
    let ancestor = create_db("m3_newt_a_anc",
        "CREATE TABLE shared (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO shared VALUES (1, 'x');");
    let a = create_db("m3_newt_a_a",
        "CREATE TABLE shared (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO shared VALUES (1, 'x');
         CREATE TABLE a_table (id INTEGER PRIMARY KEY, name VARCHAR);
         INSERT INTO a_table VALUES (1, 'from_a');
         INSERT INTO a_table VALUES (2, 'also_a');");
    let b = create_db("m3_newt_a_b",
        "CREATE TABLE shared (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO shared VALUES (1, 'x');");
    let target = create_db("m3_newt_a_target",
        "CREATE TABLE shared (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO shared VALUES (1, 'x');");

    let result = merge3(&db_config(&target), &db_config(&a), &db_config(&b), &Merge3Strategy::FailOnConflict).unwrap();
    assert!(result.total_applied >= 2);

    let conn = Connection::open(&target).unwrap();
    let count: u64 = conn.query_row("SELECT COUNT(*) FROM a_table", [], |r| r.get(0)).unwrap();
    assert_eq!(count, 2);
    let name: String = conn.query_row("SELECT name FROM a_table WHERE id = 1", [], |r| r.get(0)).unwrap();
    assert_eq!(name, "from_a");
}

#[test]
fn merge3_table_only_in_b() {
    let ancestor = create_db("m3_newt_b_anc",
        "CREATE TABLE shared (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO shared VALUES (1, 'x');");
    let a = create_db("m3_newt_b_a",
        "CREATE TABLE shared (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO shared VALUES (1, 'x');");
    let b = create_db("m3_newt_b_b",
        "CREATE TABLE shared (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO shared VALUES (1, 'x');
         CREATE TABLE b_table (id INTEGER PRIMARY KEY, label VARCHAR);
         INSERT INTO b_table VALUES (1, 'from_b');");
    let target = create_db("m3_newt_b_target",
        "CREATE TABLE shared (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO shared VALUES (1, 'x');");

    let result = merge3(&db_config(&target), &db_config(&a), &db_config(&b), &Merge3Strategy::FailOnConflict).unwrap();
    assert!(result.total_applied >= 1);

    let conn = Connection::open(&target).unwrap();
    let label: String = conn.query_row("SELECT label FROM b_table WHERE id = 1", [], |r| r.get(0)).unwrap();
    assert_eq!(label, "from_b");
}

#[test]
fn merge3_table_in_both_not_ancestor_no_conflict() {
    let ancestor = create_db("m3_newt_ab_anc", "SELECT 1;");
    let a = create_db("m3_newt_ab_a",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'same');
         INSERT INTO t VALUES (2, 'only_a');");
    let b = create_db("m3_newt_ab_b",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'same');
         INSERT INTO t VALUES (3, 'only_b');");
    let target = create_db("m3_newt_ab_target", "SELECT 1;");

    let result = merge3(&db_config(&target), &db_config(&a), &db_config(&b), &Merge3Strategy::FailOnConflict).unwrap();
    assert!(result.total_applied >= 3);

    let conn = Connection::open(&target).unwrap();
    let count: u64 = conn.query_row("SELECT COUNT(*) FROM t", [], |r| r.get(0)).unwrap();
    assert_eq!(count, 3); // rows 1, 2, 3
}

#[test]
fn merge3_table_in_both_not_ancestor_with_conflict_accept_b() {
    let ancestor = create_db("m3_newt_conf_anc", "SELECT 1;");
    let a = create_db("m3_newt_conf_a",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'a_version');");
    let b = create_db("m3_newt_conf_b",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'b_version');");
    let target = create_db("m3_newt_conf_target", "SELECT 1;");

    let result = merge3(&db_config(&target), &db_config(&a), &db_config(&b), &Merge3Strategy::AcceptB).unwrap();
    assert_eq!(result.conflicts_resolved, 1);

    let conn = Connection::open(&target).unwrap();
    let val: String = conn.query_row("SELECT val FROM t WHERE id = 1", [], |r| r.get(0)).unwrap();
    assert_eq!(val, "b_version");
}

#[test]
fn merge3_new_tables_from_both_sides() {
    let ancestor = create_db("m3_newt_both_anc",
        "CREATE TABLE shared (id INTEGER PRIMARY KEY);
         INSERT INTO shared VALUES (1);");
    let a = create_db("m3_newt_both_a",
        "CREATE TABLE shared (id INTEGER PRIMARY KEY);
         INSERT INTO shared VALUES (1);
         CREATE TABLE from_a (id INTEGER PRIMARY KEY, data VARCHAR);
         INSERT INTO from_a VALUES (1, 'a_data');");
    let b = create_db("m3_newt_both_b",
        "CREATE TABLE shared (id INTEGER PRIMARY KEY);
         INSERT INTO shared VALUES (1);
         CREATE TABLE from_b (id INTEGER PRIMARY KEY, data VARCHAR);
         INSERT INTO from_b VALUES (1, 'b_data');");
    let target = create_db("m3_newt_both_target",
        "CREATE TABLE shared (id INTEGER PRIMARY KEY);
         INSERT INTO shared VALUES (1);");

    let result = merge3(&db_config(&target), &db_config(&a), &db_config(&b), &Merge3Strategy::FailOnConflict).unwrap();
    assert!(result.total_applied >= 2);

    let conn = Connection::open(&target).unwrap();
    let a_data: String = conn.query_row("SELECT data FROM from_a WHERE id = 1", [], |r| r.get(0)).unwrap();
    assert_eq!(a_data, "a_data");
    let b_data: String = conn.query_row("SELECT data FROM from_b WHERE id = 1", [], |r| r.get(0)).unwrap();
    assert_eq!(b_data, "b_data");
}

// ============================================================
// THREE-WAY MERGE: DROPPED TABLE HANDLING
// ============================================================

#[test]
fn merge3_table_dropped_by_both() {
    let ancestor = create_db("m3_drop_both_anc",
        "CREATE TABLE keep_me (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO keep_me VALUES (1, 'x');
         CREATE TABLE drop_me (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO drop_me VALUES (1, 'gone');");
    let a = create_db("m3_drop_both_a",
        "CREATE TABLE keep_me (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO keep_me VALUES (1, 'x');");
    let b = create_db("m3_drop_both_b",
        "CREATE TABLE keep_me (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO keep_me VALUES (1, 'x');");
    let target = create_db("m3_drop_both_target",
        "CREATE TABLE keep_me (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO keep_me VALUES (1, 'x');
         CREATE TABLE drop_me (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO drop_me VALUES (1, 'gone');");

    let result = merge3(&db_config(&target), &db_config(&a), &db_config(&b), &Merge3Strategy::FailOnConflict).unwrap();

    let conn = Connection::open(&target).unwrap();
    // keep_me should still exist
    let count: u64 = conn.query_row("SELECT COUNT(*) FROM keep_me", [], |r| r.get(0)).unwrap();
    assert_eq!(count, 1);
    // drop_me should be gone
    let exists: bool = conn.query_row(
        "SELECT COUNT(*) > 0 FROM duckdb_tables() WHERE table_name = 'drop_me'",
        [], |r| r.get(0)
    ).unwrap();
    assert!(!exists);
}

#[test]
fn merge3_table_dropped_by_a_no_b_changes() {
    let ancestor = create_db("m3_drop_a_anc",
        "CREATE TABLE shared (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO shared VALUES (1, 'x');
         CREATE TABLE dropped (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO dropped VALUES (1, 'y');");
    let a = create_db("m3_drop_a_a",
        "CREATE TABLE shared (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO shared VALUES (1, 'x');");
    // A dropped 'dropped' table
    let b = create_db("m3_drop_a_b",
        "CREATE TABLE shared (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO shared VALUES (1, 'x');
         CREATE TABLE dropped (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO dropped VALUES (1, 'y');");
    // B kept it unchanged
    let target = create_db("m3_drop_a_target",
        "CREATE TABLE shared (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO shared VALUES (1, 'x');
         CREATE TABLE dropped (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO dropped VALUES (1, 'y');");

    let result = merge3(&db_config(&target), &db_config(&a), &db_config(&b), &Merge3Strategy::FailOnConflict).unwrap();

    let conn = Connection::open(&target).unwrap();
    let exists: bool = conn.query_row(
        "SELECT COUNT(*) > 0 FROM duckdb_tables() WHERE table_name = 'dropped'",
        [], |r| r.get(0)
    ).unwrap();
    assert!(!exists, "Table 'dropped' should have been removed");
}

#[test]
fn merge3_table_dropped_by_b_but_a_modified_conflict() {
    let ancestor = create_db("m3_drop_conf_anc",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'orig');");
    let a = create_db("m3_drop_conf_a",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'a_modified');");
    // A modified a row
    let b = create_db("m3_drop_conf_b", "SELECT 1;");
    // B dropped the table

    let target = create_db("m3_drop_conf_target",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'orig');");

    // Should fail with conflict
    let result = merge3(&db_config(&target), &db_config(&a), &db_config(&b), &Merge3Strategy::FailOnConflict);
    assert!(result.is_err());

    // Accept A should keep the table with A's modifications
    let target2 = create_db("m3_drop_conf_target2",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'orig');");
    let result = merge3(&db_config(&target2), &db_config(&a), &db_config(&b), &Merge3Strategy::AcceptA).unwrap();
    assert!(result.conflicts_resolved >= 1);

    let conn = Connection::open(&target2).unwrap();
    let exists: bool = conn.query_row(
        "SELECT COUNT(*) > 0 FROM duckdb_tables() WHERE table_name = 't'",
        [], |r| r.get(0)
    ).unwrap();
    assert!(exists, "Table should be kept (A's version wins)");

    // Accept B should drop the table
    let target3 = create_db("m3_drop_conf_target3",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'orig');");
    let result = merge3(&db_config(&target3), &db_config(&a), &db_config(&b), &Merge3Strategy::AcceptB).unwrap();
    assert!(result.conflicts_resolved >= 1);

    let conn3 = Connection::open(&target3).unwrap();
    let exists3: bool = conn3.query_row(
        "SELECT COUNT(*) > 0 FROM duckdb_tables() WHERE table_name = 't'",
        [], |r| r.get(0)
    ).unwrap();
    assert!(!exists3, "Table should be dropped (B's version wins)");
}

// ============================================================
// SCHEMA MISMATCH DETECTION
// ============================================================

#[test]
fn schema_mismatch_both_sides_extra_columns() {
    let base = create_db("sm_both_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, name VARCHAR, age INTEGER);
         INSERT INTO t VALUES (1, 'Alice', 30);");
    let other = create_db("sm_both_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, name VARCHAR, email VARCHAR);
         INSERT INTO t VALUES (1, 'Alice', 'a@test.com');");
    let err = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap_err();
    match err {
        DiffError::SchemaMismatch { table, details } => {
            assert_eq!(table, "main.t");
            assert_eq!(details.base_only_columns.len(), 1);
            assert_eq!(details.base_only_columns[0].name, "age");
            assert_eq!(details.other_only_columns.len(), 1);
            assert_eq!(details.other_only_columns[0].name, "email");
            assert!(details.type_mismatches.is_empty());
        }
        other => panic!("Expected SchemaMismatch, got: {other:?}"),
    }
}

#[test]
fn schema_mismatch_type_difference() {
    let base = create_db("sm_type_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'hello');");
    let other = create_db("sm_type_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val INTEGER);
         INSERT INTO t VALUES (1, 42);");
    let err = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap_err();
    match err {
        DiffError::SchemaMismatch { table, details } => {
            assert_eq!(table, "main.t");
            assert!(details.base_only_columns.is_empty());
            assert!(details.other_only_columns.is_empty());
            assert_eq!(details.type_mismatches.len(), 1);
            assert_eq!(details.type_mismatches[0].column, "val");
            assert_eq!(details.type_mismatches[0].base_type, "VARCHAR");
            assert_eq!(details.type_mismatches[0].other_type, "INTEGER");
        }
        other => panic!("Expected SchemaMismatch, got: {other:?}"),
    }
}

#[test]
fn schema_mismatch_combined_extra_and_type_difference() {
    let base = create_db("sm_combo_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR, extra_base BOOLEAN);
         INSERT INTO t VALUES (1, 'hi', true);");
    let other = create_db("sm_combo_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val INTEGER, extra_other DATE);
         INSERT INTO t VALUES (1, 42, '2024-01-01');");
    let err = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap_err();
    match err {
        DiffError::SchemaMismatch { table, details } => {
            assert_eq!(details.base_only_columns.len(), 1);
            assert_eq!(details.base_only_columns[0].name, "extra_base");
            assert_eq!(details.other_only_columns.len(), 1);
            assert_eq!(details.other_only_columns[0].name, "extra_other");
            assert_eq!(details.type_mismatches.len(), 1);
            assert_eq!(details.type_mismatches[0].column, "val");
        }
        other => panic!("Expected SchemaMismatch, got: {other:?}"),
    }
}

#[test]
fn schema_match_identical_columns_succeeds() {
    let base = create_db("sm_ok_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, name VARCHAR, age INTEGER);
         INSERT INTO t VALUES (1, 'Alice', 30);");
    let other = create_db("sm_ok_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, name VARCHAR, age INTEGER);
         INSERT INTO t VALUES (1, 'Alice', 31);");
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);
}

#[test]
fn schema_mismatch_error_message_is_readable() {
    let base = create_db("sm_msg_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, name VARCHAR);");
    let other = create_db("sm_msg_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, name VARCHAR, email VARCHAR);");
    let err = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap_err();
    let msg = format!("{err}");
    assert!(msg.contains("Schema mismatch"));
    assert!(msg.contains("main.t"));
    assert!(msg.contains("email"));
}

#[test]
fn schema_mismatch_details_describe() {
    let details = SchemaMismatchDetails {
        base_only_columns: vec![ColumnInfo {
            name: "age".to_string(),
            data_type: "INTEGER".to_string(),
            is_nullable: true,
            ordinal_position: 2,
        }],
        other_only_columns: vec![ColumnInfo {
            name: "email".to_string(),
            data_type: "VARCHAR".to_string(),
            is_nullable: true,
            ordinal_position: 2,
        }],
        type_mismatches: vec![ColumnTypeMismatch {
            column: "val".to_string(),
            base_type: "VARCHAR".to_string(),
            other_type: "INTEGER".to_string(),
        }],
    };
    let desc = details.describe();
    assert!(desc.contains("base has extra columns [age]"));
    assert!(desc.contains("other has extra columns [email]"));
    assert!(desc.contains("type mismatches: val (VARCHAR vs INTEGER)"));
}

#[test]
fn schema_mismatch_details_is_empty() {
    let empty = SchemaMismatchDetails {
        base_only_columns: vec![],
        other_only_columns: vec![],
        type_mismatches: vec![],
    };
    assert!(empty.is_empty());

    let not_empty = SchemaMismatchDetails {
        base_only_columns: vec![ColumnInfo {
            name: "x".to_string(),
            data_type: "INTEGER".to_string(),
            is_nullable: true,
            ordinal_position: 0,
        }],
        other_only_columns: vec![],
        type_mismatches: vec![],
    };
    assert!(!not_empty.is_empty());
}

#[test]
fn schema_mismatch_only_affects_mismatched_table() {
    // Two tables: one matches, one doesn't. The mismatch should be caught.
    let base = create_db("sm_multi_base",
        "CREATE TABLE good (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO good VALUES (1, 'ok');
         CREATE TABLE bad (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO bad VALUES (1, 'ok');");
    let other = create_db("sm_multi_other",
        "CREATE TABLE good (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO good VALUES (1, 'ok');
         CREATE TABLE bad (id INTEGER PRIMARY KEY, val VARCHAR, extra INTEGER);
         INSERT INTO bad VALUES (1, 'ok', 42);");
    let err = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap_err();
    match err {
        DiffError::SchemaMismatch { table, details } => {
            assert!(table.contains("bad"));
            assert_eq!(details.other_only_columns.len(), 1);
            assert_eq!(details.other_only_columns[0].name, "extra");
        }
        other => panic!("Expected SchemaMismatch, got: {other:?}"),
    }
}

#[test]
fn schema_mismatch_multiple_extra_columns() {
    let base = create_db("sm_multi_col_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, name VARCHAR);");
    let other = create_db("sm_multi_col_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, name VARCHAR, email VARCHAR, phone VARCHAR, age INTEGER);");
    let err = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap_err();
    match err {
        DiffError::SchemaMismatch { table, details } => {
            assert_eq!(details.other_only_columns.len(), 3);
            let names: Vec<&str> = details.other_only_columns.iter().map(|c| c.name.as_str()).collect();
            assert!(names.contains(&"email"));
            assert!(names.contains(&"phone"));
            assert!(names.contains(&"age"));
        }
        other => panic!("Expected SchemaMismatch, got: {other:?}"),
    }
}

// ============================================================
// SCHEMA MISMATCH — MERGE
// ============================================================

#[test]
fn merge_schema_mismatch_returns_error() {
    let base = create_db("sm_merge_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, name VARCHAR);
         INSERT INTO t VALUES (1, 'Alice');");
    let other = create_db("sm_merge_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, name VARCHAR, email VARCHAR);
         INSERT INTO t VALUES (1, 'Alice', 'a@test.com');
         INSERT INTO t VALUES (2, 'Bob', 'b@test.com');");
    let err = merge(&db_config(&base), &db_config(&other), &MergeStrategy::AcceptAll).unwrap_err();
    match err {
        DiffError::SchemaMismatch { table, details } => {
            assert_eq!(table, "main.t");
            assert_eq!(details.other_only_columns.len(), 1);
        }
        other => panic!("Expected SchemaMismatch, got: {other:?}"),
    }
}

#[test]
fn merge_schema_mismatch_base_untouched() {
    let base = create_db("sm_merge_untouched_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'original');");
    let other = create_db("sm_merge_untouched_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR, extra INTEGER);
         INSERT INTO t VALUES (1, 'changed', 99);");
    let _ = merge(&db_config(&base), &db_config(&other), &MergeStrategy::AcceptAll);

    // Verify base is untouched after the error
    let conn = Connection::open(&base).unwrap();
    let val: String = conn.query_row("SELECT val FROM t WHERE id = 1", [], |r| r.get(0)).unwrap();
    assert_eq!(val, "original");
}

// ============================================================
// SCHEMA MISMATCH — DIFF3
// ============================================================

#[test]
fn diff3_schema_mismatch_ancestor_vs_a() {
    let ancestor = create_db("sm_d3_anc_a_anc",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'orig');");
    let a = create_db("sm_d3_anc_a_a",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR, new_col INTEGER);
         INSERT INTO t VALUES (1, 'changed', 42);");
    let b = create_db("sm_d3_anc_a_b",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'orig');");
    let err = diff3(&db_config(&ancestor), &db_config(&a), &db_config(&b), &default_opts()).unwrap_err();
    match err {
        DiffError::SchemaMismatch { table, details } => {
            assert_eq!(table, "main.t");
            assert_eq!(details.other_only_columns.len(), 1);
            assert_eq!(details.other_only_columns[0].name, "new_col");
        }
        other => panic!("Expected SchemaMismatch, got: {other:?}"),
    }
}

#[test]
fn diff3_schema_mismatch_ancestor_vs_b() {
    let ancestor = create_db("sm_d3_anc_b_anc",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'orig');");
    let a = create_db("sm_d3_anc_b_a",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'orig');");
    let b = create_db("sm_d3_anc_b_b",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR, extra BOOLEAN);
         INSERT INTO t VALUES (1, 'orig', true);");
    let err = diff3(&db_config(&ancestor), &db_config(&a), &db_config(&b), &default_opts()).unwrap_err();
    match err {
        DiffError::SchemaMismatch { table, details } => {
            assert_eq!(table, "main.t");
            assert_eq!(details.other_only_columns.len(), 1);
            assert_eq!(details.other_only_columns[0].name, "extra");
        }
        other => panic!("Expected SchemaMismatch, got: {other:?}"),
    }
}

#[test]
fn diff3_schema_mismatch_a_vs_b_new_table() {
    // Both A and B have a new table not in ancestor, but with different columns
    let ancestor = create_db("sm_d3_ab_new_anc",
        "CREATE TABLE shared (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO shared VALUES (1, 'x');");
    let a = create_db("sm_d3_ab_new_a",
        "CREATE TABLE shared (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO shared VALUES (1, 'x');
         CREATE TABLE new_table (id INTEGER PRIMARY KEY, a_col VARCHAR);
         INSERT INTO new_table VALUES (1, 'from_a');");
    let b = create_db("sm_d3_ab_new_b",
        "CREATE TABLE shared (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO shared VALUES (1, 'x');
         CREATE TABLE new_table (id INTEGER PRIMARY KEY, b_col INTEGER);
         INSERT INTO new_table VALUES (1, 99);");
    // The diff3 code diffs A vs B for tables in both but not ancestor.
    // This should hit schema mismatch for new_table.
    let err = diff3(&db_config(&ancestor), &db_config(&a), &db_config(&b), &default_opts()).unwrap_err();
    match err {
        DiffError::SchemaMismatch { table, details } => {
            assert!(table.contains("new_table"));
            // a_col in A only, b_col in B only
            assert!(!details.base_only_columns.is_empty() || !details.other_only_columns.is_empty());
        }
        other => panic!("Expected SchemaMismatch, got: {other:?}"),
    }
}

#[test]
fn diff3_identical_schemas_succeeds() {
    let ancestor = create_db("sm_d3_ok_anc",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'orig');");
    let a = create_db("sm_d3_ok_a",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'changed_a');");
    let b = create_db("sm_d3_ok_b",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'changed_b');");
    let report = diff3(&db_config(&ancestor), &db_config(&a), &db_config(&b), &default_opts()).unwrap();
    assert_eq!(report.summary.total_conflicts, 1); // both modified same row
}

// ============================================================
// SCHEMA MISMATCH — MERGE3
// ============================================================

#[test]
fn merge3_schema_mismatch_returns_error() {
    let ancestor = create_db("sm_m3_anc",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'orig');");
    let a = create_db("sm_m3_a",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR, new_col INTEGER);
         INSERT INTO t VALUES (1, 'a_val', 42);");
    let b = create_db("sm_m3_b",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'b_val');");
    let target = create_db("sm_m3_target",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'orig');");
    let err = merge3(&db_config(&target), &db_config(&a), &db_config(&b), &Merge3Strategy::FailOnConflict).unwrap_err();
    match err {
        DiffError::SchemaMismatch { table, details } => {
            assert_eq!(table, "main.t");
            assert_eq!(details.other_only_columns.len(), 1);
        }
        other => panic!("Expected SchemaMismatch, got: {other:?}"),
    }
}

#[test]
fn merge3_schema_mismatch_ancestor_untouched() {
    let ancestor = create_db("sm_m3_untouched_anc",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'orig');");
    let a = create_db("sm_m3_untouched_a",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR, extra BOOLEAN);
         INSERT INTO t VALUES (1, 'changed', true);");
    let b = create_db("sm_m3_untouched_b",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'other');");
    let target = create_db("sm_m3_untouched_target",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'orig');");
    let _ = merge3(&db_config(&target), &db_config(&a), &db_config(&b), &Merge3Strategy::AcceptA);

    // Target should be untouched — error happens during diff phase before any writes
    let conn = Connection::open(&target).unwrap();
    let val: String = conn.query_row("SELECT val FROM t WHERE id = 1", [], |r| r.get(0)).unwrap();
    assert_eq!(val, "orig");
}

#[test]
fn merge3_both_sides_schema_mismatch() {
    // Both A and B have different schemas from ancestor
    let ancestor = create_db("sm_m3_both_anc",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'orig');");
    let a = create_db("sm_m3_both_a",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR, a_col INTEGER);
         INSERT INTO t VALUES (1, 'a', 1);");
    let b = create_db("sm_m3_both_b",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR, b_col BOOLEAN);
         INSERT INTO t VALUES (1, 'b', true);");
    let target = create_db("sm_m3_both_target",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'orig');");
    let err = merge3(&db_config(&target), &db_config(&a), &db_config(&b), &Merge3Strategy::FailOnConflict).unwrap_err();
    match err {
        DiffError::SchemaMismatch { .. } => { /* expected */ }
        other => panic!("Expected SchemaMismatch, got: {other:?}"),
    }
}

// ============================================================
// SCHEMA MISMATCH — SERIALIZATION
// ============================================================

#[test]
fn schema_mismatch_details_serializable() {
    let details = SchemaMismatchDetails {
        base_only_columns: vec![ColumnInfo {
            name: "old_col".to_string(),
            data_type: "VARCHAR".to_string(),
            is_nullable: true,
            ordinal_position: 3,
        }],
        other_only_columns: vec![],
        type_mismatches: vec![ColumnTypeMismatch {
            column: "val".to_string(),
            base_type: "VARCHAR".to_string(),
            other_type: "INTEGER".to_string(),
        }],
    };
    let json = serde_json::to_string(&details).unwrap();
    let parsed: SchemaMismatchDetails = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed.base_only_columns.len(), 1);
    assert_eq!(parsed.type_mismatches.len(), 1);
    assert_eq!(parsed.type_mismatches[0].column, "val");
}

// ============================================================
// SCHEMA MISMATCH — KEYLESS TABLE
// ============================================================

#[test]
fn schema_mismatch_keyless_table() {
    let base = create_db("sm_keyless_base",
        "CREATE TABLE t (name VARCHAR, val INTEGER);
         INSERT INTO t VALUES ('Alice', 1);");
    let other = create_db("sm_keyless_other",
        "CREATE TABLE t (name VARCHAR, val INTEGER, extra BOOLEAN);
         INSERT INTO t VALUES ('Alice', 1, true);");
    let err = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap_err();
    match err {
        DiffError::SchemaMismatch { table, details } => {
            assert_eq!(table, "main.t");
            assert_eq!(details.other_only_columns.len(), 1);
            assert_eq!(details.other_only_columns[0].name, "extra");
        }
        other => panic!("Expected SchemaMismatch, got: {other:?}"),
    }
}

// ============================================================
// SCHEMA MISMATCH — DIFFERENT SCHEMAS (NAMESPACES)
// ============================================================

#[test]
fn schema_mismatch_in_custom_namespace() {
    let base = create_db("sm_ns_base",
        "CREATE SCHEMA plugins;
         CREATE TABLE plugins.t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO plugins.t VALUES (1, 'x');");
    let other = create_db("sm_ns_other",
        "CREATE SCHEMA plugins;
         CREATE TABLE plugins.t (id INTEGER PRIMARY KEY, val VARCHAR, extra INTEGER);
         INSERT INTO plugins.t VALUES (1, 'x', 42);");
    let err = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap_err();
    match err {
        DiffError::SchemaMismatch { table, details } => {
            assert_eq!(table, "plugins.t");
            assert_eq!(details.other_only_columns.len(), 1);
        }
        other => panic!("Expected SchemaMismatch, got: {other:?}"),
    }
}

// ============================================================
// SCHEMA MISMATCH — MATCH AFTER CALLER FIXES SCHEMA
// ============================================================

#[test]
fn schema_mismatch_fixed_then_diff_succeeds() {
    // Simulate the workflow: diff fails, caller fixes schema, diff succeeds
    let base = create_db("sm_fix_base",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);
         INSERT INTO t VALUES (1, 'orig');");
    let other = create_db("sm_fix_other",
        "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR, extra INTEGER);
         INSERT INTO t VALUES (1, 'changed', 42);");

    // First attempt fails
    let err = diff(&db_config(&base), &db_config(&other), &default_opts());
    assert!(err.is_err());

    // "Fix" by adding the missing column to base
    let conn = Connection::open(&base).unwrap();
    conn.execute_batch("ALTER TABLE t ADD COLUMN extra INTEGER;").unwrap();
    drop(conn);

    // Second attempt succeeds
    let report = diff(&db_config(&base), &db_config(&other), &default_opts()).unwrap();
    assert_eq!(report.tables[0].summary.modified_count, 1);
}

#[test]
fn merge3_fk_insert_order() {
    // Child table sorts alphabetically BEFORE its parent. One side added a
    // parent row plus child rows referencing it — a single-pass merge in
    // discovery order inserts the children first and violates the FK.
    let schema = "CREATE TABLE z_parent (id INTEGER PRIMARY KEY, name VARCHAR);
         CREATE TABLE a_child (id INTEGER PRIMARY KEY, parent_id INTEGER, val VARCHAR,
                               FOREIGN KEY (parent_id) REFERENCES z_parent(id));";
    let base = format!("{schema}
         INSERT INTO z_parent VALUES (1, 'p1');
         INSERT INTO a_child VALUES (10, 1, 'c10');");
    let ancestor = create_db("m3_fki_anc", &base);
    let a = create_db("m3_fki_a", &format!("{base}
         INSERT INTO z_parent VALUES (2, 'p2');
         INSERT INTO a_child VALUES (20, 2, 'c20');
         INSERT INTO a_child VALUES (21, 2, 'c21');"));
    let b = create_db("m3_fki_b", &base);
    let target = create_db("m3_fki_target", &base);

    let result = merge3(&db_config(&target), &db_config(&a), &db_config(&b), &Merge3Strategy::FailOnConflict).unwrap();
    assert_eq!(result.total_applied, 3);

    let conn = Connection::open(&target).unwrap();
    let children: u64 = conn.query_row("SELECT COUNT(*) FROM a_child WHERE parent_id = 2", [], |r| r.get(0)).unwrap();
    assert_eq!(children, 2);
}

#[test]
fn merge3_fk_delete_order() {
    // Parent table sorts alphabetically BEFORE its child. One side deleted
    // child rows and their parent — a single-pass merge in discovery order
    // deletes the parent first while children still reference it.
    let schema = "CREATE TABLE a_parent (id INTEGER PRIMARY KEY, name VARCHAR);
         CREATE TABLE z_child (id INTEGER PRIMARY KEY, parent_id INTEGER, val VARCHAR,
                               FOREIGN KEY (parent_id) REFERENCES a_parent(id));";
    let base = format!("{schema}
         INSERT INTO a_parent VALUES (1, 'p1');
         INSERT INTO a_parent VALUES (2, 'p2');
         INSERT INTO z_child VALUES (10, 1, 'c10');
         INSERT INTO z_child VALUES (20, 2, 'c20');");
    let ancestor = create_db("m3_fkd_anc", &base);
    let a = create_db("m3_fkd_a", &format!("{schema}
         INSERT INTO a_parent VALUES (1, 'p1');
         INSERT INTO z_child VALUES (10, 1, 'c10');"));
    let b = create_db("m3_fkd_b", &base);
    let target = create_db("m3_fkd_target", &base);

    let result = merge3(&db_config(&target), &db_config(&a), &db_config(&b), &Merge3Strategy::FailOnConflict).unwrap();
    assert_eq!(result.total_applied, 2);

    let conn = Connection::open(&target).unwrap();
    let parents: u64 = conn.query_row("SELECT COUNT(*) FROM a_parent", [], |r| r.get(0)).unwrap();
    let children: u64 = conn.query_row("SELECT COUNT(*) FROM z_child", [], |r| r.get(0)).unwrap();
    assert_eq!((parents, children), (1, 1));
}

#[test]
fn merge3_delete_vs_modify_honors_strategy() {
    let schema = "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);";
    let base_sql = format!("{schema} INSERT INTO t VALUES (1, 'orig');");
    // A deleted row 1, B modified it.
    let mk = |suffix: &str| {
        (
            create_db(&format!("m3_dvm_anc_{suffix}"), &base_sql),
            create_db(&format!("m3_dvm_a_{suffix}"), schema),
            create_db(
                &format!("m3_dvm_b_{suffix}"),
                &format!("{schema} INSERT INTO t VALUES (1, 'b_version');"),
            ),
            create_db(&format!("m3_dvm_tgt_{suffix}"), &base_sql),
        )
    };

    // AcceptA: A removed it and A wins → row is deleted.
    let (_anc, a, b, target) = mk("accept_a");
    merge3(&db_config(&target), &db_config(&a), &db_config(&b), &Merge3Strategy::AcceptA).unwrap();
    let conn = Connection::open(&target).unwrap();
    let count: u64 = conn.query_row("SELECT COUNT(*) FROM t", [], |r| r.get(0)).unwrap();
    assert_eq!(count, 0, "AcceptA must honor A's deletion");

    // AcceptB: B modified it and B wins → row survives with B's value.
    let (_anc, a, b, target) = mk("accept_b");
    merge3(&db_config(&target), &db_config(&a), &db_config(&b), &Merge3Strategy::AcceptB).unwrap();
    let conn = Connection::open(&target).unwrap();
    let val: String = conn.query_row("SELECT val FROM t WHERE id = 1", [], |r| r.get(0)).unwrap();
    assert_eq!(val, "b_version", "AcceptB must keep B's modification, not delete");
}

fn create_encrypted_db(name: &str, key: &str, sql: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("diffy_duck_tests");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.duckdb"));
    let _ = std::fs::remove_file(&path);
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(&format!(
        "ATTACH '{}' AS enc (ENCRYPTION_KEY '{}');",
        path.display(),
        key
    ))
    .unwrap();
    conn.execute_batch(&sql.replace("CREATE TABLE t", "CREATE TABLE enc.t").replace("INSERT INTO t", "INSERT INTO enc.t"))
        .unwrap();
    conn.execute_batch("DETACH enc;").unwrap();
    path
}

#[test]
fn diff3_and_merge3_work_on_encrypted_databases() {
    let key = "test-key-123";
    let schema = "CREATE TABLE t (id INTEGER PRIMARY KEY, val VARCHAR);";
    let ancestor = create_encrypted_db("enc_anc", key, &format!("{schema} INSERT INTO t VALUES (1, 'orig');"));
    let a = create_encrypted_db("enc_a", key, &format!("{schema} INSERT INTO t VALUES (1, 'a_ver'); INSERT INTO t VALUES (2, 'a_new');"));
    let b = create_encrypted_db("enc_b", key, &format!("{schema} INSERT INTO t VALUES (1, 'b_ver');"));
    let target = create_encrypted_db("enc_tgt", key, &format!("{schema} INSERT INTO t VALUES (1, 'orig');"));

    let cfg = |p: &PathBuf| DatabaseConfig::new(p.to_string_lossy()).with_key(key);

    let report = diff3(&cfg(&ancestor), &cfg(&a), &cfg(&b), &default_opts()).unwrap();
    assert_eq!(report.summary.total_conflicts, 1, "val on row 1 conflicts");
    assert_eq!(report.summary.total_non_conflicting, 1, "row 2 added in A only");

    merge3(&cfg(&target), &cfg(&a), &cfg(&b), &Merge3Strategy::AcceptB).unwrap();

    // Read back through an encrypted attach to verify the merged result.
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(&format!(
        "ATTACH '{}' AS enc (ENCRYPTION_KEY '{}');",
        target.display(),
        key
    ))
    .unwrap();
    let val: String = conn.query_row("SELECT val FROM enc.t WHERE id = 1", [], |r| r.get(0)).unwrap();
    let count: u64 = conn.query_row("SELECT COUNT(*) FROM enc.t", [], |r| r.get(0)).unwrap();
    assert_eq!(val, "b_ver", "conflict resolved to B on encrypted DB");
    assert_eq!(count, 2, "A's non-conflicting add merged on encrypted DB");
}
