//! Excel backup: every money table is one sheet (`SELECT *`), and import reads the sheets back.
//! Restore on a fresh database reproduces balances exactly because rows keep their ids.

use std::io::Cursor;

use calamine::{Data, Reader, Xlsx};
use rusqlite::types::Value;
use std::io::Read;

use rust_xlsxwriter::Workbook;

use crate::store::{Store, StoreError};

/// (sheet/table, replace on conflict). Ledger rows are never overwritten (so an import can't undo
/// edits); settings-like tables are, so a fresh database ends up exactly as exported.
pub(crate) const SHEETS: &[(&str, bool)] = &[
    ("money_category", true),
    ("money_alias", true),
    ("money_account", true),
    ("money_budget", true),
    ("money_year", true),
    ("money_rule", true),
    ("money_pot", true),
    ("money_pot_cat", true),
    ("money_plan", true),
    ("money_goal", true),
    ("txn", false),
    ("money_transfer", false),
    ("money_income_source", false),
    ("money_pot_move", false),
    ("bill_item", false),
    ("iou_person", false),
    ("iou_entry", false),
    ("invest_holding", true),
    ("invest_contrib", false),
    ("invest_value", false),
    ("invest_nav", false),
    ("invest_plan", true),
    ("gym_exercise", true),
    ("gym_template", true),
    ("gym_template_item", true),
    ("gym_plan", true),
    ("gym_session", false),
    ("gym_set", false),
    ("health_log", false),
    ("goal_goal", false),
    ("goal_progress", false),
    ("goal_milestone", false),
    ("task_task", false),
    ("note_note", false),
    ("reading_item", false),
];

/// Tables deliberately left out of the backup (no feature writes them). A test fails if a table
/// is in neither list, so a new feature can't silently miss the backup.
#[cfg(test)]
const NOT_BACKED_UP: &[&str] = &["health_target", "invest_scheme"];

#[derive(Debug, thiserror::Error)]
pub enum WorkbookError {
    #[error("not a valid LifeDash workbook: {0}")]
    Bad(String),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl From<rusqlite::Error> for WorkbookError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Store(e.into())
    }
}

fn bad(e: impl std::fmt::Display) -> WorkbookError {
    WorkbookError::Bad(e.to_string())
}

impl Store {
    /// Every feature table as `.xlsx` bytes.
    pub fn export_workbook(&self) -> Result<Vec<u8>, WorkbookError> {
        let tables: Vec<&str> = SHEETS.iter().map(|s| s.0).collect();
        self.export_sheets(&tables)
    }

    /// Split out so tests can write the sheet list an older release wrote.
    pub(crate) fn export_sheets(&self, tables: &[&str]) -> Result<Vec<u8>, WorkbookError> {
        let mut wb = Workbook::new();
        for table in tables {
            let ws = wb.add_worksheet().set_name(*table).map_err(bad)?;
            let mut st = self.conn.prepare(&format!("SELECT * FROM {table}"))?;
            let cols: Vec<String> = st.column_names().map(String::from).collect();
            for (c, name) in cols.iter().enumerate() {
                ws.write_string(0, c as u16, name).map_err(bad)?;
            }
            let mut rows = st.query([])?;
            let mut r = 1u32;
            while let Some(row) = rows.next()? {
                for c in 0..cols.len() {
                    match row.get::<_, Value>(c)? {
                        Value::Null | Value::Blob(_) => None,
                        Value::Integer(i) => Some(ws.write_number(r, c as u16, i as f64)),
                        Value::Real(f) => Some(ws.write_number(r, c as u16, f)),
                        Value::Text(t) => Some(ws.write_string(r, c as u16, &t)),
                    }
                    .transpose()
                    .map_err(bad)?;
                }
                r += 1;
            }
        }
        wb.save_to_buffer().map_err(bad)
    }

    /// Adds what is in `bytes` (an exported workbook). Returns rows added per sheet.
    /// All-or-nothing: a bad file changes nothing.
    pub fn import_workbook(&mut self, bytes: &[u8]) -> Result<Vec<(String, usize)>, WorkbookError> {
        check_unzipped_size(bytes)?;
        let mut xl: Xlsx<_> = Xlsx::new(Cursor::new(bytes)).map_err(bad)?;
        // Restore overwrites settings-like rows, so keep a copy of what's there first.
        self.backup_before_restore()?;
        // Manual transaction: the row readers below are Store methods on this same connection.
        self.conn.execute_batch("BEGIN")?;
        let done = self
            .import_rows(&mut xl)
            .and_then(|report| self.validate_imported().map(|()| report))
            .and_then(|report| {
                crate::invest_nav::revalue_all(&self.conn)?;
                self.conn.execute_batch("COMMIT")?;
                Ok(report)
            });
        if done.is_err() {
            // Ignore the result: if COMMIT already ended the transaction there is nothing to undo.
            let _ = self.conn.execute_batch("ROLLBACK");
        }
        done
    }

    /// Read every restored row back through the real readers so a value they can't parse
    /// (bad date, cycle, direction...) fails the import instead of breaking the app later.
    fn validate_imported(&self) -> Result<(), WorkbookError> {
        let all = (
            jiff::civil::Date::constant(1, 1, 1),
            jiff::civil::Date::constant(9999, 12, 31),
        );
        self.list_between(all.0, all.1).map_err(bad)?;
        self.accounts().map_err(bad)?;
        self.list_holdings().map_err(bad)?;
        self.list_plans().map_err(bad)?;
        self.people().map_err(bad)?;
        if self
            .list_bills()
            .map_err(bad)?
            .iter()
            .any(|b| b.amount_minor <= 0)
        {
            return Err(bad("a bill amount must be more than zero"));
        }
        Ok(())
    }

    fn import_rows(
        &self,
        xl: &mut Xlsx<Cursor<&[u8]>>,
    ) -> Result<Vec<(String, usize)>, WorkbookError> {
        let tx = &self.conn;
        let mut report = Vec::new();
        for (table, replace) in SHEETS {
            let Ok(range) = xl.worksheet_range(table) else {
                continue;
            };
            let known: Vec<String> = tx
                .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))?
                .query_map([], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            let mut rows = range.rows();
            let Some(head) = rows.next() else { continue };
            let cols: Vec<String> = head.iter().map(|c| c.to_string()).collect();
            if let Some(c) = cols.iter().find(|c| !known.contains(c)) {
                return Err(bad(format!("sheet {table} has unknown column {c}")));
            }
            let verb = if *replace {
                "INSERT OR REPLACE"
            } else {
                "INSERT OR IGNORE"
            };
            let mut n = 0;
            for row in rows {
                // Empty cells are left out so column defaults apply (NULL would break NOT NULL).
                let (names, vals): (Vec<&str>, Vec<Value>) = cols
                    .iter()
                    .zip(row)
                    .map(|(c, d)| (c.as_str(), cell(d)))
                    .filter(|(_, v)| *v != Value::Null)
                    .unzip();
                // Money is whole paise; a fractional or text amount means a damaged or hand-edited file.
                if let Some(c) = names.iter().zip(&vals).find_map(|(c, v)| {
                    (c.ends_with("_minor") && !matches!(v, Value::Integer(_))).then_some(c)
                }) {
                    return Err(bad(format!("sheet {table}: {c} must be a whole number")));
                }
                if names.is_empty() {
                    continue;
                }
                let sql = format!(
                    "{verb} INTO {table} ({}) VALUES ({})",
                    names.join(","),
                    vec!["?"; names.len()].join(",")
                );
                n += tx.execute(&sql, rusqlite::params_from_iter(vals))?;
            }
            report.push((table.to_string(), n));
        }
        Ok(report)
    }
}

fn cell(d: &Data) -> Value {
    match d {
        Data::Int(i) => Value::Integer(*i),
        Data::Float(f) if f.fract() == 0.0 && f.abs() < 9.0e15 => Value::Integer(*f as i64),
        Data::Float(f) => Value::Real(*f),
        Data::String(s) => Value::Text(s.clone()),
        Data::Bool(b) => Value::Integer(*b as i64),
        _ => Value::Null,
    }
}

/// An xlsx is a zip; a few KB can claim gigabytes once unpacked, so check before reading it.
const MAX_UNZIPPED: u64 = 256 * 1024 * 1024;

fn check_unzipped_size(bytes: &[u8]) -> Result<(), WorkbookError> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(bad)?;
    let mut total = 0u64;
    for i in 0..zip.len() {
        // Count what actually unpacks: the sizes declared in the zip header can lie.
        let entry = zip.by_index(i).map_err(bad)?;
        total += std::io::copy(
            &mut entry.take(MAX_UNZIPPED + 1 - total),
            &mut std::io::sink(),
        )
        .map_err(bad)?;
        if total > MAX_UNZIPPED {
            return Err(bad("workbook is too large once unpacked"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::money::{Direction, Source, Status, Txn};
    use jiff::civil::date;

    fn store() -> (tempfile::TempDir, Store) {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(&d.path().join("t.db")).unwrap();
        s.seed_test_accounts();
        (d, s)
    }

    #[test]
    fn a_very_long_note_does_not_break_the_backup() {
        let (_d, s) = store();
        s.add_note(&crate::notes::Note {
            id: "n1".into(),
            title: "long".into(),
            body: "x".repeat(30_000), // the API limit; Excel cells hold at most 32,767 characters
            tags: String::new(),
            pinned: false,
            updated: String::new(),
        })
        .unwrap();
        let bytes = s.export_workbook().expect("export must not fail");
        let (_d2, mut fresh) = store();
        fresh.import_workbook(&bytes).unwrap();
        assert!(!fresh.list_notes(None).unwrap().is_empty());
    }

    #[test]
    fn restore_keeps_a_deleted_row_deleted() {
        let (_d, mut s) = store();
        s.add_quick_entry(date(2027, 1, 5), "Food(100)", Some("Cash"), None, None)
            .unwrap();
        let id = s.list_between(date(2027, 1, 5), date(2027, 1, 5)).unwrap()[0]
            .id
            .clone();
        s.delete_txn(&id).unwrap();
        let bytes = s.export_workbook().unwrap();
        let (_d2, mut fresh) = store();
        fresh.import_workbook(&bytes).unwrap();
        assert!(
            fresh
                .list_between(date(2027, 1, 1), date(2027, 1, 31))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn every_table_is_backed_up_or_excluded() {
        let (_d, s) = store();
        let mut st = s
            .conn
            .prepare(
                "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'",
            )
            .unwrap();
        let names: Vec<String> = st
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        for n in names {
            let known = SHEETS.iter().any(|(t, _)| *t == n) || NOT_BACKED_UP.contains(&n.as_str());
            assert!(
                known,
                "table {n} is not in the backup (add to SHEETS or NOT_BACKED_UP)"
            );
        }
    }

    #[test]
    fn import_with_unreadable_rows_rolls_back_everything() {
        let (_d, mut s) = store();
        let before: i64 = s
            .conn
            .query_row("SELECT count(*) FROM money_category", [], |r| r.get(0))
            .unwrap();
        let mut wb = rust_xlsxwriter::Workbook::new();
        let c = wb.add_worksheet().set_name("money_category").unwrap();
        c.write_string(0, 0, "name").unwrap();
        c.write_string(1, 0, "Zzz").unwrap();
        let ws = wb.add_worksheet().set_name("bill_item").unwrap();
        for (i, h) in [
            "id",
            "name",
            "amount_minor",
            "category",
            "account",
            "cycle",
            "cycle_n",
            "next_due",
            "anchor_day",
        ]
        .iter()
        .enumerate()
        {
            ws.write_string(0, i as u16, *h).unwrap();
        }
        ws.write_string(1, 0, "b1").unwrap();
        ws.write_string(1, 1, "Rent").unwrap();
        ws.write_number(1, 2, 100.0).unwrap();
        ws.write_string(1, 3, "Other").unwrap();
        ws.write_string(1, 4, "SBI").unwrap();
        ws.write_string(1, 5, "monthly").unwrap();
        ws.write_number(1, 6, 1.0).unwrap();
        ws.write_string(1, 7, "abc").unwrap();
        ws.write_number(1, 8, 1.0).unwrap();
        let bytes = wb.save_to_buffer().unwrap();
        assert!(matches!(
            s.import_workbook(&bytes),
            Err(WorkbookError::Bad(_))
        ));
        let after: i64 = s
            .conn
            .query_row("SELECT count(*) FROM money_category", [], |r| r.get(0))
            .unwrap();
        assert_eq!(before, after);
        let bills: i64 = s
            .conn
            .query_row("SELECT count(*) FROM bill_item", [], |r| r.get(0))
            .unwrap();
        assert_eq!(bills, 0);
    }

    #[test]
    fn import_rejects_fractional_money() {
        let (_d, mut s) = store();
        let mut wb = rust_xlsxwriter::Workbook::new();
        let ws = wb.add_worksheet().set_name("txn").unwrap();
        ws.write_string(0, 0, "id").unwrap();
        ws.write_string(0, 1, "amount_minor").unwrap();
        ws.write_string(1, 0, "t1").unwrap();
        ws.write_number(1, 1, 12.5).unwrap();
        let bytes = wb.save_to_buffer().unwrap();
        let err = s.import_workbook(&bytes).unwrap_err().to_string();
        assert!(err.contains("whole number"), "{err}");
    }

    #[test]
    fn wipe_then_import_restores_balances_and_is_repeatable() {
        let (_d, mut a) = store();
        a.add_account("Bank X", "bank", 500_000, date(2026, 12, 1))
            .unwrap();
        let t = Txn {
            id: "t1".into(),
            account: "Bank X".into(),
            date: date(2026, 12, 5),
            amount_minor: 12_345,
            currency: "INR".into(),
            direction: Direction::Debit,
            rrn: Some("123456789012".into()),
            narration: "007 chai".into(),
            category: Some("Food".into()),
            notes: None,
            source: Source::Manual,
            status: Status::Confirmed,
            line_key: None,
        };
        a.upsert_many(&[t]).unwrap();
        let xlsx = a.export_workbook().unwrap();
        let before = a.accounts().unwrap();

        let (_d2, mut b) = store();
        b.import_workbook(&xlsx).unwrap();
        b.import_workbook(&xlsx).unwrap(); // second import adds nothing
        let after = b.accounts().unwrap();
        let pick = |v: &[crate::ledger::Account]| {
            v.iter()
                .find(|x| x.name == "Bank X")
                .map(|x| x.balance_minor)
        };
        assert_eq!(pick(&before), Some(500_000 - 12_345));
        assert_eq!(pick(&after), pick(&before));
        let n: i64 = b
            .conn
            .query_row("SELECT count(*) FROM txn", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
        let rrn: String = b
            .conn
            .query_row("SELECT rrn FROM txn", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rrn, "123456789012"); // text stays text
        assert!(b.import_workbook(b"not a workbook").is_err());
    }
}
