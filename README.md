# diffy-duck

Row-level diffing and merging for DuckDB database files. Like `sqldiff` for SQLite, but for DuckDB — with three-way merge support.

Takes two (or three) `.duckdb` files and tells you exactly what rows were added, removed, or modified in each table — then optionally merges the changes.

## Install

Build from source:

```bash
git clone https://github.com/zack-schrag/diffy-duck.git
cd diffy-duck
cargo build --release
# Binary at target/release/diffy-duck
```

## Usage

### Diff

Compare two databases row by row:

```bash
diffy-duck diff base.duckdb other.duckdb
```

```
Comparing: base.duckdb vs other.duckdb

=== Table: main.users ===
Key: id (PRIMARY KEY)

  + 1 row added
  - 1 row removed
  ~ 1 row modified

  Added rows:
    + id=4, name="Diana", email="diana@example.com", age=22

  Removed rows:
    - id=3, name="Charlie", email="charlie@example.com", age=35

  Modified rows:
    ~ Key: id=2
      age: 25 -> 28

Summary: 1 table compared, 1 with changes
  +1 added, -1 removed, ~1 modified
```

JSON output for programmatic consumption:

```bash
diffy-duck diff base.duckdb other.duckdb --format json
```

### Merge

Apply changes from one database onto another:

```bash
# Accept all changes
diffy-duck merge base.duckdb other.duckdb --all

# Only specific tables
diffy-duck merge base.duckdb other.duckdb --tables users,orders

# Preview without applying
diffy-duck merge base.duckdb other.duckdb --all --dry-run
```

Merges are transactional — if anything fails, the base file is left untouched.

### Three-way diff

Given a common ancestor and two diverged copies, identify which changes came from which side and whether they conflict:

```bash
diffy-duck diff3 ancestor.duckdb side_a.duckdb side_b.duckdb
```

```
Three-way diff: ancestor=ancestor.duckdb, A=side_a.duckdb, B=side_b.duckdb

=== Table: main.transactions ===
Key: id (PRIMARY KEY)

  +2 added (A only)
  +2 added (B only)
  !1 conflict
    + [A] id=7, account_id=1, description="Netflix", amount=-15.99
    + [B] id=9, account_id=3, description="Uber", amount=-18.50
    ~ [CONFLICT] Key: id=2
      description: ancestor="Whole Foods", A="Whole Foods Market", B="Whole Foods #123" [CONFLICT]

Summary: 3 tables compared, 3 with changes, 1 conflict
```

Exits with code 1 if conflicts exist, making it easy to use in scripts.

### Three-way merge

Apply non-conflicting changes from both sides onto the ancestor:

```bash
# Fail if any conflicts exist
diffy-duck merge3 ancestor.duckdb side_a.duckdb side_b.duckdb

# Accept side A's version of conflicts
diffy-duck merge3 ancestor.duckdb side_a.duckdb side_b.duckdb --on-conflict accept-a

# Accept side B's version of conflicts
diffy-duck merge3 ancestor.duckdb side_a.duckdb side_b.duckdb --on-conflict accept-b

# Preview without applying
diffy-duck merge3 ancestor.duckdb side_a.duckdb side_b.duckdb --dry-run
```

Non-conflicting changes from both sides are always applied. The `--on-conflict` strategy only affects rows/columns where A and B disagree. The ancestor database is modified in place; the other two are read-only.

### Schema inspection

```bash
diffy-duck schema mydata.duckdb
```

## Features

- **Auto-discovery** — finds all tables, columns, and primary keys automatically
- **Primary key diffing** — uses JOINs to detect added, removed, and modified rows
- **Keyless table support** — falls back to EXCEPT (set comparison) for tables without primary keys
- **Three-way diff** — given a common ancestor, identifies which side made each change and detects conflicts
- **Three-way merge** — applies non-conflicting changes from both sides, with configurable conflict resolution (`accept-a`, `accept-b`, or `fail`)
- **New and dropped table handling** — detects tables created or removed on either side during three-way operations
- **Schema/namespace support** — handles `schema.table` (e.g., DuckDB schemas for plugin isolation)
- **Schema mismatch detection** — returns a structured error when tables have different columns across databases, telling you exactly which columns are missing or have type differences, so you can fix schemas before retrying
- **Encrypted databases** — supports DuckDB's AES-256 encryption with per-file keys
- **Structured output** — JSON output for building tools on top (GUIs, sync engines, etc.)
- **Selective merge** — choose which tables to merge, not all-or-nothing
- **Transactional merge** — atomic apply with rollback on failure

## Schema mismatches

When two databases have the same table with different columns (added, removed, or type-changed), diffy-duck returns a `SchemaMismatch` error instead of silently ignoring the differences. The error includes:

- **Table name** — which table has the mismatch
- **Base-only columns** — columns in the first database but not the second
- **Other-only columns** — columns in the second database but not the first
- **Type mismatches** — columns in both but with different data types

This applies to `diff`, `merge`, `diff3`, and `merge3`. The caller is responsible for fixing schemas (e.g., `ALTER TABLE ADD COLUMN`) before retrying.

```
Error: Schema mismatch for table 'main.users': other has extra columns [email, phone]
```

Library users can match on `DiffError::SchemaMismatch { table, details }` to programmatically inspect the `SchemaMismatchDetails` struct.

## Options

### diff

```
diffy-duck diff <base> <other> [OPTIONS]
    --format <json|table>        Output format (default: table)
    --key <table:col1,col2>      Override primary key for a table (repeatable)
    --include-table <name>       Only diff these tables (repeatable)
    --exclude-table <name>       Skip these tables (repeatable)
    --include-schema <name>      Only diff tables in these schemas
    --exclude-schema <name>      Skip tables in these schemas
    --summary                    Show counts only, not row details
    --max-rows <N>               Limit rows shown per table
    --base-key <key>             Encryption key for base database
    --other-key <key>            Encryption key for other database
    --base-key-env <VAR>         Read base encryption key from env var
    --other-key-env <VAR>        Read other encryption key from env var
```

### diff3

```
diffy-duck diff3 <ancestor> <a> <b> [OPTIONS]
    --format <json|table>        Output format (default: table)
    --key <table:col1,col2>      Override primary key for a table (repeatable)
    --include-table <name>       Only diff these tables (repeatable)
    --exclude-table <name>       Skip these tables (repeatable)
    --include-schema <name>      Only diff tables in these schemas
    --exclude-schema <name>      Skip tables in these schemas
    --summary                    Show counts only, not row details
    --max-rows <N>               Limit rows shown per table
    --ancestor-key <key>         Encryption key for ancestor database
    --a-key <key>                Encryption key for A database
    --b-key <key>                Encryption key for B database
    --ancestor-key-env <VAR>     Read ancestor encryption key from env var
    --a-key-env <VAR>            Read A encryption key from env var
    --b-key-env <VAR>            Read B encryption key from env var
```

### merge

```
diffy-duck merge <base> <other> [OPTIONS]
    --all                        Accept all changes from other
    --tables <names>             Accept changes only from these tables (comma-separated)
    --dry-run                    Preview without applying
    --base-key <key>             Encryption key for base database
    --other-key <key>            Encryption key for other database
    --base-key-env <VAR>         Read base encryption key from env var
    --other-key-env <VAR>        Read other encryption key from env var
```

### merge3

```
diffy-duck merge3 <ancestor> <a> <b> [OPTIONS]
    --on-conflict <strategy>     accept-a | accept-b | fail (default: fail)
    --dry-run                    Preview without applying
    --ancestor-key <key>         Encryption key for ancestor database
    --a-key <key>                Encryption key for A database
    --b-key <key>                Encryption key for B database
    --ancestor-key-env <VAR>     Read ancestor encryption key from env var
    --a-key-env <VAR>            Read A encryption key from env var
    --b-key-env <VAR>            Read B encryption key from env var
```

## Use as a Rust library

Add to your `Cargo.toml`:

```toml
[dependencies]
diffy-duck = { git = "https://github.com/zack-schrag/diffy-duck.git" }
```

```rust
use diffy_duck::{DatabaseConfig, DiffOptions, DiffError, MergeStrategy, Merge3Strategy};

let base = DatabaseConfig::new("base.duckdb");
let other = DatabaseConfig::new("other.duckdb");

// Diff
let report = diffy_duck::diff(&base, &other, &DiffOptions::default())?;
for table in &report.tables {
    println!("{}: +{} -{} ~{}",
        table.table,
        table.summary.added_count,
        table.summary.removed_count,
        table.summary.modified_count);
}

// Merge
diffy_duck::merge(&base, &other, &MergeStrategy::AcceptAll)?;

// Three-way diff
let ancestor = DatabaseConfig::new("ancestor.duckdb");
let a = DatabaseConfig::new("a.duckdb");
let b = DatabaseConfig::new("b.duckdb");

match diffy_duck::diff3(&ancestor, &a, &b, &DiffOptions::default()) {
    Ok(report) => println!("{} conflicts", report.summary.total_conflicts),
    Err(DiffError::SchemaMismatch { table, details }) => {
        eprintln!("Fix schemas first: {details}");
        // Inspect details.base_only_columns, details.other_only_columns,
        // details.type_mismatches to decide what ALTER TABLEs to run
    }
    Err(e) => return Err(e.into()),
}

// Three-way merge
diffy_duck::merge3(&ancestor, &a, &b, &Merge3Strategy::AcceptA)?;
```

The library bundles DuckDB by default. To link against your own DuckDB installation:

```toml
[dependencies]
diffy-duck = { git = "https://github.com/zack-schrag/diffy-duck.git", default-features = false }
```

## How it works

1. Opens an in-memory DuckDB connection
2. ATTACHes the database files simultaneously (two for diff/merge, three for diff3/merge3)
3. Discovers tables, columns, and primary keys via DuckDB's catalog (`duckdb_tables()`, `duckdb_constraints()`)
4. For tables with primary keys: `LEFT JOIN` finds added/removed rows, `JOIN` with `IS DISTINCT FROM` finds modifications
5. For keyless tables: `EXCEPT` detects additions and removals (cannot detect modifications without a row identity)
6. For three-way operations: diffs each side against the ancestor, then cross-references to classify changes by origin and detect conflicts
7. Merge applies changes via `INSERT`/`DELETE`/`UPDATE` within a transaction

## Limitations

- **DuckDB files only** — operates on `.duckdb` database files, not parquet/CSV directly. You can import those into DuckDB first (`CREATE TABLE t AS SELECT * FROM 'data.parquet'`).
- **Keyless tables** — without a primary key, modifications appear as a removal + addition. Use `--key` to specify one.
- **Row-by-row merge** — merge applies one SQL statement per changed row, optimized for the sync use case (small number of changes between copies) rather than bulk data migration.

## License

MIT
