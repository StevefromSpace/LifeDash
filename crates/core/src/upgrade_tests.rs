//! Safety net: data and backups from every released version must survive the current build.
//! All data here is synthetic. When a release adds a schema version, add it to `RELEASES`.

use std::collections::BTreeMap;
use std::path::Path;

use jiff::civil::date;
use rusqlite::{Connection, types::Value};

use crate::store::{MIGRATIONS, Store, migrate};
use crate::workbook::SHEETS;

const BASE: &str = include_str!("../tests/fixtures/seed_base.sql");
const V15: &str = include_str!("../tests/fixtures/seed_v15.sql");

/// (schema version, number of backup sheets that release wrote, releases)
const RELEASES: &[(usize, usize, &str)] = &[
    (12, 14, "v0.0.1-v0.0.2"),
    (13, 14, "v0.0.3-v0.0.4"),
    (13, 34, "v0.0.5-v0.0.8"),
    (15, 35, "v0.0.9"),
];

fn old_db(path: &Path, version: usize) -> Connection {
    let mut conn = Connection::open(path).unwrap();
    migrate(&mut conn, path, &MIGRATIONS[..version]).unwrap();
    conn.execute_batch(BASE).unwrap();
    if version >= 15 {
        conn.execute_batch(V15).unwrap();
    }
    conn
}

fn strings(conn: &Connection, sql: &str) -> Vec<String> {
    let mut st = conn.prepare(sql).unwrap();
    let rows = st.query_map([], |r| r.get(0)).unwrap();
    rows.map(Result::unwrap).collect()
}

fn tables(conn: &Connection) -> Vec<String> {
    strings(
        conn,
        "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'",
    )
}

fn columns(conn: &Connection, table: &str) -> Vec<String> {
    strings(
        conn,
        &format!("SELECT name FROM pragma_table_info('{table}')"),
    )
}

/// Every row as text that keeps the SQLite type (1, '1' and 1.0 differ), sorted.
fn rows(conn: &Connection, table: &str, cols: &[String], filter: &str) -> Vec<String> {
    let sql = format!("SELECT {} FROM {table} {filter}", cols.join(","));
    let mut st = conn.prepare(&sql).unwrap();
    let mut out: Vec<String> = st
        .query_map([], |r| {
            (0..cols.len())
                .map(|i| r.get::<_, Value>(i))
                .collect::<Result<Vec<_>, _>>()
        })
        .unwrap()
        .map(|r| format!("{:?}", r.unwrap()))
        .collect();
    out.sort();
    out
}

type Snapshot = BTreeMap<String, (Vec<String>, Vec<String>)>;

fn snapshot(conn: &Connection) -> Snapshot {
    tables(conn)
        .into_iter()
        .map(|t| {
            let cols = columns(conn, &t);
            // Schema 13 removes exactly these: seeded accounts the user never touched.
            let filter = if t == "money_account" {
                "WHERE name NOT IN ('UPI Lite','Bank of Baroda','Kerala Gramin Bank')"
            } else {
                ""
            };
            let data = rows(conn, &t, &cols, filter);
            (t, (cols, data))
        })
        .collect()
}

#[test]
fn every_released_database_upgrades_with_every_row_unchanged() {
    for &(version, _, release) in RELEASES {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lifedash.db");
        let old = old_db(&path, version);
        for t in tables(&old) {
            let n: i64 = old
                .query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0))
                .unwrap();
            assert!(n > 0, "{release}: table {t} has no sample row");
        }
        let before = snapshot(&old);
        drop(old);

        let store = Store::open(&path).unwrap();
        for (t, (cols, data)) in &before {
            assert_eq!(
                &rows(&store.conn, t, cols, ""),
                data,
                "{release}: {t} changed"
            );
        }
        check_figures(&store, release);
        let mut store = store;
        store
            .rename_account("Amma's बैंक 100% & Co-op", "Federal Bank #2")
            .unwrap();
        let renamed = store.accounts().unwrap();
        let fed = renamed
            .iter()
            .find(|a| a.name == "Federal Bank #2")
            .unwrap();
        assert_eq!(fed.balance_minor, 20_000, "{release}");
        // 0013 removes the seeded accounts nothing refers to.
        let accounts = store.accounts().unwrap();
        assert!(!accounts.iter().any(|a| a.name == "UPI Lite"), "{release}");

        if version < MIGRATIONS.len() {
            let backup = std::fs::read_dir(dir.path())
                .unwrap()
                .map(|e| e.unwrap().path())
                .find(|p| p.to_string_lossy().contains(&format!(".bak-v{version}-")))
                .expect("no backup taken before upgrading");
            let b = Connection::open(backup).unwrap();
            let v: i64 = b
                .pragma_query_value(None, "user_version", |r| r.get(0))
                .unwrap();
            assert_eq!(v, version as i64);
        }
    }
}

/// Figures worked out by hand from the sample data (rules in docs/NUMBERS.md).
fn check_figures(s: &Store, release: &str) {
    let balance = |name: &str| {
        let all = s.accounts().unwrap();
        all.iter().find(|a| a.name == name).unwrap().balance_minor
    };
    assert_eq!(balance("SBI"), 5_630_050, "{release}");
    assert_eq!(balance("Cash"), 147_000, "{release}");

    let y = s.year_summary(2027).unwrap();
    assert_eq!(y.carry_minor, 123_400, "{release}");
    let t = y.total;
    assert_eq!(
        (t.income_minor, t.own_minor, t.spend_minor, t.invested_minor),
        (5_005_000, 5_000_000, 77_950, 200_000),
        "{release}"
    );

    let food = &s.month_budgets("2027-01").unwrap()[0];
    assert_eq!(
        (food.budget_minor, food.spent_minor),
        (300_000, 20_050),
        "{release}"
    );
    assert_eq!(s.monthly_bill_cost().unwrap(), 108_600, "{release}");
    assert_eq!(s.people().unwrap()[0].balance_minor, 30_000, "{release}");

    let positions = s.positions().unwrap();
    let h1 = positions.iter().find(|p| p.holding.id == "h1").unwrap();
    assert_eq!(h1.invested_minor, 300_000, "{release}");
    assert_eq!(h1.invested_at_value_minor, 200_000, "{release}");
    assert_eq!(h1.value, Some((date(2027, 1, 10), 210_000)), "{release}");
}

fn backup_from(dir: &Path, version: usize, sheets: usize) -> (Store, Vec<u8>) {
    let path = dir.join("old.db");
    let old = Store {
        conn: old_db(&path, version),
        path,
    };
    let names: Vec<&str> = SHEETS
        .iter()
        .map(|s| s.0)
        // invest_nav arrived with v0.0.9; older releases never wrote it.
        .filter(|t| *t != "invest_nav" || version >= 15)
        .take(sheets)
        .collect();
    let bytes = old.export_sheets(&names).unwrap();
    (old, bytes)
}

#[test]
fn every_released_backup_restores_every_row() {
    for &(version, sheets, release) in RELEASES {
        let dir = tempfile::tempdir().unwrap();
        let (old, bytes) = backup_from(dir.path(), version, sheets);
        let mut new = Store::open(&dir.path().join("new.db")).unwrap();
        new.import_workbook(&bytes).unwrap();

        for (t, _) in SHEETS.iter().filter(|(t, _)| {
            let backed_up: Vec<&str> = SHEETS
                .iter()
                .map(|s| s.0)
                .filter(|t| *t != "invest_nav" || version >= 15)
                .take(sheets)
                .collect();
            backed_up.contains(t)
        }) {
            let cols = columns(&old.conn, t);
            // NAV-built values are recalculated after a restore, so only typed ones must match.
            let filter = if *t == "invest_value" && version >= 15 {
                "WHERE from_nav = 0"
            } else {
                ""
            };
            // Excel has no empty string, so '' comes back as NULL (or the column default).
            let blank = |r: String| r.replace("Text(\"\")", "Null");
            let restored: Vec<String> = rows(&new.conn, t, &cols, "")
                .into_iter()
                .map(blank)
                .collect();
            for row in rows(&old.conn, t, &cols, filter).into_iter().map(blank) {
                assert!(restored.contains(&row), "{release}: {t} lost {row}");
            }
        }
    }
}

#[test]
#[ignore = "Phase 1: restore uses INSERT OR REPLACE, which resets amfi_code on old backups"]
fn restoring_an_old_backup_keeps_fund_links() {
    let dir = tempfile::tempdir().unwrap();
    let (_old, bytes) = backup_from(dir.path(), 13, 34);
    let mut new = Store::open(&dir.path().join("new.db")).unwrap();
    new.import_workbook(&bytes).unwrap();
    new.conn
        .execute(
            "UPDATE invest_holding SET amfi_code='100001' WHERE id='h1'",
            [],
        )
        .unwrap();
    new.import_workbook(&bytes).unwrap();
    let code: String = new
        .conn
        .query_row(
            "SELECT amfi_code FROM invest_holding WHERE id='h1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(code, "100001");
}

/// FNV-1a 64 of each released migration, line endings normalised. A released file is never
/// edited; a new migration adds its own line here.
#[test]
fn released_migrations_are_never_edited() {
    const PINNED: &[u64] = &[
        0x4d77_0116_0e1e_a1ac, // 0001_txn.sql
        0x0879_a1bf_09b0_0eaa, // 0002_money.sql
        0x282e_aefd_74b5_e1c4, // 0003_bills.sql
        0x38d0_adfb_016f_90fb, // 0004_invest.sql
        0x6f06_ecaa_2961_5d56, // 0005_gym_health.sql
        0x11ff_5de4_cec4_6939, // 0006_goals_tasks.sql
        0x0238_e72a_f9ac_789f, // 0007_rules.sql
        0xcbda_5440_5623_6ca1, // 0008_pots.sql
        0x8934_4ede_4850_14ec, // 0009_plan.sql
        0x5f2e_a53b_ee56_d4d1, // 0010_saved_pct_zero.sql
        0xe9c8_5c28_fbe0_62a8, // 0011_saved_fixed.sql
        0x8c4e_7a3b_b496_edc4, // 0012_account_savings.sql
        0x97ed_469f_16d1_6bd1, // 0013_no_default_accounts.sql
        0xfe7e_37d4_e37f_8050, // 0014_invest_nav.sql
        0x5cdb_722d_834d_24d1, // 0015_invest_value_from_nav.sql
    ];
    let actual: Vec<u64> = MIGRATIONS
        .iter()
        .map(|sql| {
            sql.replace("\r\n", "\n")
                .bytes()
                .fold(0xcbf2_9ce4_8422_2325, |h, b| {
                    (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
                })
        })
        .collect();
    assert_eq!(actual, PINNED);
}
