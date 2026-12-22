//! On-disk SQLite store for transactions. Plain file: no key, so any backup or copy just opens.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use jiff::civil::Date;
use rusqlite::{Connection, Row, params};

use crate::money::{Direction, Source, Status, Txn};

macro_rules! txn_params {
    ($t:expr) => {
        params![
            $t.id,
            $t.account,
            $t.date.to_string(),
            $t.amount_minor,
            $t.currency,
            direction_str($t.direction),
            source_str($t.source),
            status_str($t.status),
            $t.narration,
            $t.rrn,
            $t.category,
            $t.notes,
            $t.line_key
        ]
    };
}

// Migrations are additive-only and never edited after release: to change the schema, append a
// new file. `PRAGMA user_version` = number of migrations applied, so order here is the version.
pub(crate) static MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_txn.sql"),
    include_str!("../migrations/0002_money.sql"),
    include_str!("../migrations/0003_bills.sql"),
    include_str!("../migrations/0004_invest.sql"),
    include_str!("../migrations/0005_gym_health.sql"),
    include_str!("../migrations/0006_goals_tasks.sql"),
    include_str!("../migrations/0007_rules.sql"),
    include_str!("../migrations/0008_pots.sql"),
    include_str!("../migrations/0009_plan.sql"),
    include_str!("../migrations/0010_saved_pct_zero.sql"),
    include_str!("../migrations/0011_saved_fixed.sql"),
    include_str!("../migrations/0012_account_savings.sql"),
    include_str!("../migrations/0013_no_default_accounts.sql"),
    include_str!("../migrations/0014_invest_nav.sql"),
    include_str!("../migrations/0015_invest_value_from_nav.sql"),
];

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("not a LifeDash database")]
    NotADatabase,
    #[error("file error: {0}")]
    Io(#[from] std::io::Error),
    #[error("database schema v{found} is newer than this app supports (v{supported})")]
    TooNew { found: usize, supported: usize },
    #[error("corrupt value in database: {0}")]
    Corrupt(String),
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("clock error: {0}")]
    Clock(#[from] std::time::SystemTimeError),
}

pub struct Store {
    pub(crate) conn: Connection,
    pub(crate) path: std::path::PathBuf,
}

impl Store {
    pub fn open(path: &Path) -> Result<Store, StoreError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut conn = Connection::open(path)?;
        conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| {
            r.get::<_, i64>(0)
        })
        .map_err(|_| StoreError::NotADatabase)?;
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        // The daily backup uses a second connection; wait instead of failing with "database is locked".
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        migrate(&mut conn, path, MIGRATIONS)?;
        Ok(Store {
            conn,
            path: path.to_path_buf(),
        })
    }

    pub fn insert_txn(&self, t: &Txn) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO txn (id, account, date, amount_minor, currency, direction, source, \
             status, narration, rrn, category, notes, line_key) \
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
            txn_params!(t),
        )?;
        Ok(())
    }

    /// Insert or update by id in one transaction. Sync columns are left untouched.
    pub fn upsert_many(&mut self, txns: &[Txn]) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO txn (id, account, date, amount_minor, currency, direction, source, \
                 status, narration, rrn, category, notes, line_key) \
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13) \
                 ON CONFLICT(id) DO UPDATE SET account=excluded.account, date=excluded.date, \
                 amount_minor=excluded.amount_minor, currency=excluded.currency, \
                 direction=excluded.direction, source=excluded.source, status=excluded.status, \
                 narration=excluded.narration, rrn=excluded.rrn, category=excluded.category, \
                 notes=excluded.notes, line_key=excluded.line_key",
            )?;
            for t in txns {
                stmt.execute(txn_params!(t))?;
            }
        }
        Ok(tx.commit()?)
    }

    /// Insert rows whose id is new; existing ids (and any edits made to them) are kept.
    /// Returns how many were added, so re-importing the same file reports 0.
    pub fn insert_new(&mut self, txns: &[Txn]) -> Result<usize, StoreError> {
        let tx = self.conn.transaction()?;
        let mut added = 0;
        {
            let mut stmt = tx.prepare(
                "INSERT OR IGNORE INTO txn (id, account, date, amount_minor, currency, direction, \
                 source, status, narration, rrn, category, notes, line_key) \
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
            )?;
            for t in txns {
                added += stmt.execute(txn_params!(t))?;
            }
        }
        tx.commit()?;
        Ok(added)
    }

    /// Live txns of every account with `from <= date <= to`, oldest first.
    pub fn list_between(&self, from: Date, to: Date) -> Result<Vec<Txn>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, account, date, amount_minor, currency, direction, source, status, \
             narration, rrn, category, notes, line_key FROM txn \
             WHERE date BETWEEN ?1 AND ?2 AND deleted = 0 ORDER BY date, id",
        )?;
        let rows = stmt.query_map([from.to_string(), to.to_string()], |r| Ok(read_txn(r)))?;
        rows.map(|r| r?).collect()
    }

    /// Soft delete (row kept as a tombstone for sync). Returns false if no live row had that id.
    pub fn delete_txn(&self, id: &str) -> Result<bool, StoreError> {
        Ok(self.conn.execute(
            "UPDATE txn SET deleted = 1 WHERE id = ?1 AND deleted = 0",
            [id],
        )? == 1)
    }

    /// Live (not soft-deleted) txns of an account, oldest first.
    pub fn list_txns(&self, account: &str) -> Result<Vec<Txn>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, account, date, amount_minor, currency, direction, source, status, \
             narration, rrn, category, notes, line_key FROM txn \
             WHERE account = ?1 AND deleted = 0 ORDER BY date, id",
        )?;
        let rows = stmt.query_map([account], |r| Ok(read_txn(r)))?;
        rows.map(|r| r?).collect()
    }
}

fn read_txn(r: &Row) -> Result<Txn, StoreError> {
    let date: String = r.get(2)?;
    Ok(Txn {
        id: r.get(0)?,
        account: r.get(1)?,
        date: date
            .parse::<Date>()
            .map_err(|_| StoreError::Corrupt(format!("date {date}")))?,
        amount_minor: r.get(3)?,
        currency: r.get(4)?,
        direction: parse_direction(&r.get::<_, String>(5)?)?,
        source: parse_source(&r.get::<_, String>(6)?)?,
        status: parse_status(&r.get::<_, String>(7)?)?,
        narration: r.get(8)?,
        rrn: r.get(9)?,
        category: r.get(10)?,
        notes: r.get(11)?,
        line_key: r.get(12)?,
    })
}

fn direction_str(d: Direction) -> &'static str {
    match d {
        Direction::Debit => "debit",
        Direction::Credit => "credit",
    }
}

fn parse_direction(s: &str) -> Result<Direction, StoreError> {
    match s {
        "debit" => Ok(Direction::Debit),
        "credit" => Ok(Direction::Credit),
        _ => Err(StoreError::Corrupt(format!("direction {s}"))),
    }
}

fn source_str(s: Source) -> &'static str {
    match s {
        Source::Sms => "sms",
        Source::Statement => "statement",
        Source::Manual => "manual",
        Source::Sheet => "sheet",
    }
}

fn parse_source(s: &str) -> Result<Source, StoreError> {
    match s {
        "sms" => Ok(Source::Sms),
        "statement" => Ok(Source::Statement),
        "manual" => Ok(Source::Manual),
        "sheet" => Ok(Source::Sheet),
        _ => Err(StoreError::Corrupt(format!("source {s}"))),
    }
}

fn status_str(s: Status) -> &'static str {
    match s {
        Status::Provisional => "provisional",
        Status::Confirmed => "confirmed",
        Status::NeedsReview => "needs_review",
    }
}

fn parse_status(s: &str) -> Result<Status, StoreError> {
    match s {
        "provisional" => Ok(Status::Provisional),
        "confirmed" => Ok(Status::Confirmed),
        "needs_review" => Ok(Status::NeedsReview),
        _ => Err(StoreError::Corrupt(format!("status {s}"))),
    }
}

impl Store {
    /// Consistent copy of the whole DB at `dest`, `dest` must not exist.
    pub fn backup_into(&self, dest: &Path) -> Result<(), StoreError> {
        self.conn
            .execute("VACUUM INTO ?1", [dest.to_string_lossy()])?;
        Ok(())
    }

    /// Copy of the DB to `backups/pre-restore.db` (replaced each time) before a restore overwrites rows.
    pub fn backup_before_restore(&self) -> Result<(), StoreError> {
        let dir = self.path.with_file_name("backups");
        std::fs::create_dir_all(&dir)?;
        let tmp = dir.join("pre-restore.db.tmp");
        let _ = std::fs::remove_file(&tmp);
        self.backup_into(&tmp)?;
        std::fs::rename(&tmp, dir.join("pre-restore.db"))?;
        Ok(())
    }

    /// Opens the DB file at `path` read-only and runs SQLite's integrity check on it.
    pub fn check_file(path: &Path) -> Result<(), StoreError> {
        let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let res: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        if res == "ok" {
            Ok(())
        } else {
            Err(StoreError::Corrupt(format!("integrity check: {res}")))
        }
    }
}

pub(crate) fn migrate(
    conn: &mut Connection,
    path: &Path,
    migrations: &[&str],
) -> Result<(), StoreError> {
    let current = conn.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? as usize;
    let known = migrations.len();
    if current > known {
        return Err(StoreError::TooNew {
            found: current,
            supported: known,
        });
    }
    if current == known {
        return Ok(());
    }
    if current > 0 {
        let ts = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        let backup = format!("{}.bak-v{current}-{ts}", path.display());
        conn.execute("VACUUM INTO ?1", [backup])?;
        prune_migration_backups(path);
    }
    for (i, sql) in migrations.iter().enumerate().skip(current) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
    }
    Ok(())
}

const KEEP_MIGRATION_BACKUPS: usize = 3;

/// Each migrating start leaves a full copy `<db>.bak-v<n>-<unix secs>`; keep only the newest few.
/// Best effort: failing to prune must never block a start.
fn prune_migration_backups(db: &Path) {
    let (Some(dir), Some(name)) = (db.parent(), db.file_name().and_then(|n| n.to_str())) else {
        return;
    };
    let prefix = format!("{name}.bak-v");
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut found: Vec<(u64, std::path::PathBuf)> = rd
        .flatten()
        .filter_map(|e| {
            let f = e.file_name().into_string().ok()?;
            let ts = f.strip_prefix(&prefix)?.split('-').nth(1)?.parse().ok()?;
            Some((ts, e.path()))
        })
        .collect();
    found.sort_by_key(|(ts, _)| std::cmp::Reverse(*ts));
    for (_, p) in found.into_iter().skip(KEEP_MIGRATION_BACKUPS) {
        let _ = std::fs::remove_file(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migration_backups_keep_only_the_newest() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("lifedash.db");
        for ts in 100..106 {
            std::fs::write(dir.path().join(format!("lifedash.db.bak-v1-{ts}")), "x").unwrap();
        }
        std::fs::write(&db, "keep").unwrap();
        prune_migration_backups(&db);
        let mut left: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort();
        assert_eq!(
            left,
            [
                "lifedash.db",
                "lifedash.db.bak-v1-103",
                "lifedash.db.bak-v1-104",
                "lifedash.db.bak-v1-105"
            ]
        );
    }

    fn txn(id: &str) -> Txn {
        Txn {
            id: id.into(),
            account: "SBI-1234".into(),
            date: jiff::civil::date(2026, 11, 5),
            amount_minor: 12_345,
            currency: "INR".into(),
            direction: Direction::Credit,
            rrn: Some("R1".into()),
            narration: "it's \"quoted\"".into(),
            category: None,
            notes: Some("n".into()),
            source: Source::Statement,
            status: Status::NeedsReview,
            line_key: Some("k".into()),
        }
    }

    #[test]
    fn roundtrip_across_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        let t = txn("a");
        Store::open(&path).unwrap().insert_txn(&t).unwrap();
        let s = Store::open(&path).unwrap();
        assert_eq!(s.list_txns("SBI-1234").unwrap(), vec![t]);
        assert!(s.list_txns("other").unwrap().is_empty());
    }

    #[test]
    fn upsert_inserts_then_updates() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::open(&dir.path().join("t.db")).unwrap();
        let mut t = txn("a");
        s.upsert_many(&[t.clone(), txn("b")]).unwrap();
        t.status = Status::Confirmed;
        s.upsert_many(std::slice::from_ref(&t)).unwrap();
        let got = s.list_txns("SBI-1234").unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0], t);
    }

    #[test]
    fn insert_new_is_idempotent_and_keeps_edits() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::open(&dir.path().join("t.db")).unwrap();
        assert_eq!(s.insert_new(&[txn("a"), txn("b")]).unwrap(), 2);
        let mut edited = txn("a");
        edited.category = Some("Food".into());
        s.upsert_many(std::slice::from_ref(&edited)).unwrap();
        assert_eq!(s.insert_new(&[txn("a"), txn("b")]).unwrap(), 0);
        assert_eq!(s.list_txns("SBI-1234").unwrap()[0], edited);
    }

    #[test]
    fn delete_hides_row_once() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(&dir.path().join("t.db")).unwrap();
        s.insert_txn(&txn("a")).unwrap();
        assert!(s.delete_txn("a").unwrap());
        assert!(!s.delete_txn("a").unwrap());
        assert!(s.list_txns("SBI-1234").unwrap().is_empty());
    }

    #[test]
    fn list_between_is_inclusive_across_accounts() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(&dir.path().join("t.db")).unwrap();
        let mut other = txn("b");
        other.account = "BOB".into();
        other.date = jiff::civil::date(2026, 11, 30);
        s.insert_txn(&txn("a")).unwrap();
        s.insert_txn(&other).unwrap();
        let d = jiff::civil::date;
        assert_eq!(
            s.list_between(d(2026, 11, 5), d(2026, 11, 30))
                .unwrap()
                .len(),
            2
        );
        assert_eq!(
            s.list_between(d(2026, 11, 6), d(2026, 11, 29))
                .unwrap()
                .len(),
            0
        );
    }

    #[test]
    fn pending_migration_on_existing_data_makes_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        Store::open(&path).unwrap().insert_txn(&txn("a")).unwrap();
        let mut conn = Connection::open(&path).unwrap();
        let mut next = MIGRATIONS.to_vec();
        next.push("CREATE TABLE extra (x INTEGER);");
        migrate(&mut conn, &path, &next).unwrap();
        let from = format!(".bak-v{}-", MIGRATIONS.len());
        let baks: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.to_string_lossy().contains(&from))
            .collect();
        assert_eq!(baks.len(), 1);
        Store::open(&baks[0]).unwrap();
        let v: i64 = conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(v, MIGRATIONS.len() as i64 + 1);
    }

    #[test]
    fn every_past_schema_version_upgrades_and_keeps_its_data() {
        // CI guard for "updates never lose data": a db left at ANY earlier version must open
        // with the newest code, keep its rows, and end at the latest version.
        for k in 1..MIGRATIONS.len() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("t.db");
            let mut conn = Connection::open(&path).unwrap();
            migrate(&mut conn, &path, &MIGRATIONS[..k]).unwrap();
            conn.execute(
                "INSERT INTO txn (id, account, date, amount_minor, currency, direction, source, \
                 status, narration) VALUES ('old','SBI','2027-01-02',500,'INR','debit','manual','confirmed','keep me')",
                [],
            )
            .unwrap();
            let has_invest = k >= 4; // 0004 created the invest tables
            if has_invest {
                conn.execute_batch(
                    "INSERT INTO invest_holding (id, name, kind, status) VALUES ('h','Fund','mutual_fund','active');
                     INSERT INTO invest_contrib (id, holding_id, date, amount_minor, units_milli) VALUES ('c','h','2027-01-01',100,5);
                     INSERT INTO invest_value (id, holding_id, date, value_minor) VALUES ('v','h','2027-01-02',777);",
                )
                .unwrap();
            }
            drop(conn);
            let s = Store::open(&path).unwrap_or_else(|e| panic!("upgrade from v{k}: {e}"));
            if has_invest {
                // Unlinked fund, value still counted as typed by the user.
                let kept: i64 = s
                    .conn
                    .query_row(
                        "SELECT count(*) FROM invest_value v JOIN invest_holding h ON h.id=v.holding_id \
                         JOIN invest_contrib c ON c.holding_id=h.id WHERE v.value_minor=777 AND v.from_nav=0 \
                         AND h.amfi_code='' AND c.amount_minor=100 AND c.units_milli=5",
                        [],
                        |r| r.get(0),
                    )
                    .unwrap();
                assert_eq!(kept, 1, "invest rows changed upgrading from v{k}");
            }
            let n: i64 = s
                .conn
                .query_row(
                    "SELECT count(*) FROM txn WHERE id='old' AND narration='keep me'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(n, 1, "row lost upgrading from v{k}");
            let v: i64 = s
                .conn
                .pragma_query_value(None, "user_version", |r| r.get(0))
                .unwrap();
            assert_eq!(v, MIGRATIONS.len() as i64);
        }
    }

    #[test]
    fn fresh_db_makes_no_backup() {
        let dir = tempfile::tempdir().unwrap();
        Store::open(&dir.path().join("t.db")).unwrap();
        let n = std::fs::read_dir(dir.path()).unwrap().count();
        assert!(
            std::fs::read_dir(dir.path())
                .unwrap()
                .all(|e| { !e.unwrap().file_name().to_string_lossy().contains(".bak-") }),
            "{n} files"
        );
    }

    #[test]
    fn too_new_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.db");
        Store::open(&path).unwrap();
        let conn = Connection::open(&path).unwrap();
        conn.pragma_update(None, "user_version", 99).unwrap();
        drop(conn);
        assert!(matches!(
            Store::open(&path),
            Err(StoreError::TooNew { found: 99, supported }) if supported == MIGRATIONS.len()
        ));
    }
}
