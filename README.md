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

### Schema inspection

```bash
diffy-duck schema mydata.duckdb
```

## Features

- **Auto-discovery** — finds all tables, columns, and primary keys automatically
- **Primary key diffing** — uses JOINs to detect added, removed, and modified rows
- **Keyless table support** — falls back to EXCEPT (set comparison) for tables without primary keys
- **Schema/namespace support** — handles `schema.table` (e.g., DuckDB schemas for plugin isolation)
- **Schema mismatch handling** — gracefully diffs only shared columns when schemas differ
- **Encrypted databases** — supports DuckDB's AES-256 encryption with per-file keys
- **Structured output** — JSON output for building tools on top (GUIs, sync engines, etc.)
- **Selective merge** — choose which tables to merge, not all-or-nothing
- **Transactional merge** — atomic apply with rollback on failure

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
```

## Use as a Rust library

```rust
use diffy_duck::{DatabaseConfig, DiffOptions, MergeStrategy};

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
