//! Deciding conflicts one by one, before merging.

use std::collections::BTreeMap;
use std::path::PathBuf;

use diffy_duck::*;
use duckdb::Connection;

const TABLE: &str =
    "CREATE TABLE t (id INTEGER PRIMARY KEY, name VARCHAR, seen INTEGER, tags VARCHAR[]);";

fn create_db(name: &str, sql: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("diffy_duck_resolve_tests");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.duckdb"));
    let _ = std::fs::remove_file(&path);
    let conn = Connection::open(&path).unwrap();
    conn.execute_batch(&format!("{TABLE} {sql}")).unwrap();
    path
}

fn config(path: &PathBuf) -> DatabaseConfig {
    DatabaseConfig::new(path.to_str().unwrap())
}

fn rows(path: &PathBuf) -> Vec<String> {
    let conn = Connection::open(path).unwrap();
    let mut stmt = conn
        .prepare("SELECT concat_ws(' ', id, name, seen, tags::VARCHAR) FROM t ORDER BY id")
        .unwrap();
    let rows = stmt.query_map([], |r| r.get(0)).unwrap();
    rows.map(|r| r.unwrap()).collect()
}

struct Case {
    ancestor: PathBuf,
    a: PathBuf,
    b: PathBuf,
}

impl Case {
    fn new(name: &str, ancestor: &str, a: &str, b: &str) -> Self {
        Self {
            ancestor: create_db(&format!("{name}_ancestor"), ancestor),
            a: create_db(&format!("{name}_a"), a),
            b: create_db(&format!("{name}_b"), b),
        }
    }

    fn compare(&self) -> Diff3Report {
        let (ancestor, a, b) = (config(&self.ancestor), config(&self.a), config(&self.b));
        diff3(&ancestor, &a, &b, &DiffOptions::default()).unwrap()
    }

    fn merge(&self, report: &Diff3Report, strategy: &Merge3Strategy) -> Result<Vec<String>> {
        let (ancestor, a, b) = (config(&self.ancestor), config(&self.a), config(&self.b));
        merge3_report(&ancestor, &a, &b, report, strategy)?;
        Ok(rows(&self.ancestor))
    }
}

/// The newest `seen` wins, everything else stays a conflict.
fn newest(_: &TableRef, conflict: Diff3Conflict) -> Option<Diff3Side> {
    let newer = |a: &serde_json::Value, b: &serde_json::Value| {
        if a.as_i64() > b.as_i64() {
            Diff3Side::A
        } else {
            Diff3Side::B
        }
    };
    match conflict {
        Diff3Conflict::Column { change, .. } if change.column == "seen" => {
            Some(newer(&change.a_value, &change.b_value))
        }
        _ => None,
    }
}

const ONE: &str = "INSERT INTO t VALUES (1, 'x', 10, ['old']);";

#[test]
fn a_decided_column_no_longer_blocks_the_merge() {
    // A changed the name, B the tags. Only the time is in conflict.
    let case = Case::new(
        "column",
        ONE,
        "INSERT INTO t VALUES (1, 'from a', 20, ['old']);",
        "INSERT INTO t VALUES (1, 'x', 30, ['old', 'from b']);",
    );
    let mut report = case.compare();
    assert_eq!(report.summary.total_conflicts, 1);
    case.merge(&report, &Merge3Strategy::FailOnConflict)
        .unwrap_err();

    report.resolve(newest);
    assert_eq!(report.summary.total_conflicts, 0);
    assert_eq!(report.summary.total_non_conflicting, 1);
    assert_eq!(report.tables[0].summary.modified_both, 1);
    assert_eq!(
        case.merge(&report, &Merge3Strategy::FailOnConflict)
            .unwrap(),
        ["1 from a 30 [old, from b]"]
    );
}

#[test]
fn what_isnt_decided_stays_a_conflict() {
    let sides = (
        "INSERT INTO t VALUES (1, 'from a', 30, ['old']);",
        "INSERT INTO t VALUES (1, 'from b', 20, ['old']);",
    );
    for (strategy, expected) in [
        (Merge3Strategy::FailOnConflict, None),
        (Merge3Strategy::AcceptA, Some("1 from a 30 [old]")),
        // The time is decided, so it's A's although B wins the rest
        (Merge3Strategy::AcceptB, Some("1 from b 30 [old]")),
    ] {
        let case = Case::new("undecided", ONE, sides.0, sides.1);
        let mut report = case.compare();
        report.resolve(newest);
        assert_eq!(report.summary.total_conflicts, 1);
        let merged = case.merge(&report, &strategy).ok();
        assert_eq!(merged, expected.map(|row| vec![row.to_string()]));
    }
}

#[test]
fn rows_both_sides_added_are_decided_whole() {
    for (side, expected) in [(Diff3Side::A, "2 a 1 [a]"), (Diff3Side::B, "2 b 2 [b]")] {
        let case = Case::new(
            "added",
            ONE,
            &format!("{ONE} INSERT INTO t VALUES (2, 'a', 1, ['a']);"),
            &format!("{ONE} INSERT INTO t VALUES (2, 'b', 2, ['b']);"),
        );
        let mut report = case.compare();
        report.resolve(|table, conflict| {
            assert_eq!(table.name, "t");
            let Diff3Conflict::Added { a, b } = conflict else {
                panic!("{conflict:?}")
            };
            assert_eq!((&a["name"], &b["name"]), (&"a".into(), &"b".into()));
            Some(side)
        });
        assert_eq!(report.summary.total_conflicts, 0);
        assert_eq!(
            case.merge(&report, &Merge3Strategy::FailOnConflict)
                .unwrap(),
            ["1 x 10 [old]", expected]
        );
    }
}

#[test]
fn a_removed_row_can_stay_or_go() {
    let changed = "INSERT INTO t VALUES (1, 'changed', 10, ['old']);";
    for (a, b, removed_by) in [("", changed, Diff3Side::A), (changed, "", Diff3Side::B)] {
        for side in [Diff3Side::A, Diff3Side::B] {
            let case = Case::new("removed", ONE, a, b);
            let mut report = case.compare();
            report.resolve(|_, conflict| {
                let Diff3Conflict::Removed {
                    row,
                    removed_by: by,
                    modified,
                } = conflict
                else {
                    panic!("{conflict:?}")
                };
                assert_eq!(by, removed_by);
                assert_eq!(
                    (&row["name"], &modified["name"]),
                    (&"x".into(), &"changed".into())
                );
                Some(side)
            });
            assert_eq!(report.summary.total_conflicts, 0);
            let merged = case
                .merge(&report, &Merge3Strategy::FailOnConflict)
                .unwrap();
            if side == removed_by {
                assert!(merged.is_empty(), "{merged:?}");
            } else {
                assert_eq!(merged, ["1 changed 10 [old]"]);
            }
        }
    }
}

/// Numbers that look random but are the same every time
struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 33) % n
    }
}

type Table = BTreeMap<u64, (u64, u64)>;

fn sql(table: &Table) -> String {
    let rows = table.iter();
    rows.map(|(id, (name, at))| format!("INSERT INTO t VALUES ({id}, 'n{name}', {at}, []);"))
        .collect()
}

fn changed(from: &Table, random: &mut Random) -> Table {
    let mut table = from.clone();
    for id in 0..6 {
        match random.below(5) {
            0 => _ = table.remove(&id),
            1 | 2 => _ = table.insert(id, (random.below(4), random.below(4))),
            _ => {}
        }
    }
    table
}

/// Every row on its own: what's changed on one side is taken over, and what's
/// changed on both is A's if the row's id is even, else B's.
fn expected(ancestor: &Table, a: &Table, b: &Table) -> Vec<String> {
    let pick = |id: u64, was, a, b| match (a == was, b == was) {
        (true, _) => b,
        (_, true) => a,
        _ if id % 2 == 0 => a,
        _ => b,
    };
    let mut rows = Vec::new();
    for id in 0..6 {
        let (was, a, b) = (ancestor.get(&id), a.get(&id), b.get(&id));
        let row = match (was, a, b) {
            (Some(was), Some(a), Some(b)) => Some((
                pick(id, Some(was.0), Some(a.0), Some(b.0)),
                pick(id, Some(was.1), Some(a.1), Some(b.1)),
            )),
            _ if a == was => b.map(|r| (Some(r.0), Some(r.1))),
            _ if b == was => a.map(|r| (Some(r.0), Some(r.1))),
            _ => if id % 2 == 0 { a } else { b }.map(|r| (Some(r.0), Some(r.1))),
        };
        rows.extend(row.map(|(name, at)| format!("{id} n{} {} []", name.unwrap(), at.unwrap())));
    }
    rows
}

#[test]
fn random_changes_end_up_as_expected() {
    let mut conflicts = 0;
    for seed in 0..150 {
        let random = &mut Random(seed);
        let ancestor = changed(&Table::new(), random);
        let (a, b) = (changed(&ancestor, random), changed(&ancestor, random));
        let case = Case::new("random", &sql(&ancestor), &sql(&a), &sql(&b));
        let mut report = case.compare();
        conflicts += report.summary.total_conflicts;
        report.resolve(|_, conflict| {
            let row = match conflict {
                Diff3Conflict::Added { a: row, .. }
                | Diff3Conflict::Column { key: row, .. }
                | Diff3Conflict::Removed { row, .. } => row,
            };
            let even = row["id"].as_i64().unwrap() % 2 == 0;
            Some(if even { Diff3Side::A } else { Diff3Side::B })
        });
        assert_eq!(report.summary.total_conflicts, 0, "seed {seed}");
        match case.merge(&report, &Merge3Strategy::FailOnConflict) {
            Err(DiffError::NothingToMerge) => assert_eq!((&a, &b), (&ancestor, &ancestor)),
            merged => assert_eq!(merged.unwrap(), expected(&ancestor, &a, &b), "seed {seed}"),
        }
    }
    assert!(conflicts > 100, "only {conflicts} conflicts tried");
}
