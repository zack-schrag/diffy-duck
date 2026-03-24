# diffy-duck

Row-level diffing and merging for DuckDB database files. Like `sqldiff` for SQLite, but for DuckDB.

Takes two `.duckdb` files and tells you exactly what rows were added, removed, or modified in each table — then optionally merges the changes.

## Install

```bash
cargo install diffy-duck-cli
```

Or build from source:

```bash
git clone https://github.com/zack-schrag/diffy-duck.git
cd diffy-duck
cargo build --release
# Binary at target/release/diffy-duck
```

## Usage

### Diff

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

Compare an ancestor with two diverged databases to identify conflicts:

```bash
diffy-duck diff3 ancestor.duckdb a.duckdb b.duckdb
```

```
Three-way diff: ancestor.duckdb vs a.duckdb vs b.duckdb

=== Table: main.users ===
Key: id (PRIMARY KEY)

  Changes from A:
    ~ Key: id=2  name: "Bob" -> "Robert" (OnlyA)

  Changes from B:
    + id=4, name="Diana" (OnlyB)

  Conflicts:
    ~ Key: id=1  email: A="alice@new.com" vs B="alice@work.com"

Summary: 1 table compared, 1 conflict, 2 non-conflicting changes
```

### Three-way merge

Merge changes from both sides onto the ancestor:

```bash
# Fail if any conflicts exist
diffy-duck merge3 ancestor.duckdb a.duckdb b.duckdb --on-conflict fail

# Accept A's values for all conflicts
diffy-duck merge3 ancestor.duckdb a.duckdb b.duckdb --on-conflict accept-a

# Accept B's values for all conflicts
diffy-duck merge3 ancestor.duckdb a.duckdb b.duckdb --on-conflict accept-b

# Preview without applying
diffy-duck merge3 ancestor.duckdb a.duckdb b.duckdb --on-conflict accept-a --dry-run
```

Non-conflicting changes from both sides are always applied. The `--on-conflict` strategy only affects rows/columns where A and B disagree.

Merge3 modifies the ancestor file in place (within a transaction). The typical pattern is to copy the ancestor first, then merge onto the copy.

### Schema inspection

```bash
diffy-duck schema mydata.duckdb
```

## Features

- **Auto-discovery** — finds all tables, columns, and primary keys automatically
- **Primary key diffing** — uses JOINs to detect added, removed, and modified rows
- **Keyless table support** — falls back to EXCEPT (set comparison) for tables without primary keys
- **Schema/namespace support** — handles `schema.table` (e.g., DuckDB schemas for plugin isolation)
- **Schema mismatch detection** — returns a structured error when tables have different columns across databases, telling you exactly which columns are missing or have type differences, so you can fix schemas before retrying
- **Three-way diff & merge** — detects conflicts when two copies diverge from a common ancestor, with configurable resolution strategies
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

diffy-duck diff3 <ancestor> <a> <b> [OPTIONS]
    --format <json|table>        Output format (default: table)
    --key <table:col1,col2>      Override primary key for a table (repeatable)
    --base-key <key>             Encryption key for ancestor database
    --a-key <key>                Encryption key for A database
    --b-key <key>                Encryption key for B database

diffy-duck merge3 <ancestor> <a> <b> [OPTIONS]
    --on-conflict <strategy>     accept-a | accept-b | fail (required)
    --dry-run                    Preview without applying changes
    --format <json|table>        Output format (default: table)
    --base-key <key>             Encryption key for ancestor database
    --a-key <key>                Encryption key for A database
    --b-key <key>                Encryption key for B database
```

## Use as a Rust library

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

The library bundles DuckDB by default. To use your own DuckDB installation:

```toml
[dependencies]
diffy-duck = { version = "0.1", default-features = false }
```

## Performance

All diffing happens inside DuckDB's SQL engine — tables are never loaded into Rust memory. DuckDB handles the JOINs with parallel hash joins on its columnar engine.

| Scale | Diff | Merge |
|---|---|---|
| 1M rows, 300 changes | 1s | 2s |
| 10M rows, 20K changes | 2s | 5s |

Merge is row-by-row (one SQL statement per change), so it's optimized for the sync use case (small number of changes between copies) rather than bulk data migration.

## How it works

1. Opens an in-memory DuckDB connection
2. ATTACHes both database files simultaneously
3. Discovers tables, columns, and primary keys via DuckDB's catalog (`duckdb_tables()`, `duckdb_constraints()`)
4. For tables with primary keys: `LEFT JOIN` finds added/removed rows, `JOIN` with `IS DISTINCT FROM` finds modifications
5. For keyless tables: `EXCEPT` detects additions and removals (cannot detect modifications without a row identity)
6. Merge applies changes via `INSERT`/`DELETE`/`UPDATE` within a transaction

## Limitations

- **DuckDB files only** — operates on `.duckdb` database files, not parquet/CSV directly. You can import those into DuckDB first (`CREATE TABLE t AS SELECT * FROM 'data.parquet'`).
- **Keyless tables** — without a primary key, modifications appear as a removal + addition. Use `--key` to specify one.
- **Type inference from VARCHAR** — all values pass through `VARCHAR` casting for reliable cross-type reading. This means a VARCHAR column containing `"42"` will appear as a number in JSON output.

## License

MIT
