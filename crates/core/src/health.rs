//! Health: weight only (owner's choice). One row per date in `health_log`; weight in grams.
//! The table also has sleep/water/steps/mood columns from an earlier version: left untouched.

use jiff::{ToSpan, civil::Date};
use rusqlite::{OptionalExtension, Row, params};

use crate::{
    gym::{Card, Due, Summary},
    store::{Store, StoreError},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthLog {
    pub date: Date,
    pub weight_g: Option<i64>,
    pub note: String,
}

impl HealthLog {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.weight_g.is_none_or(|w| (1..=1_000_000).contains(&w)) && self.note.len() <= 500 {
            Ok(())
        } else {
            Err("value out of range")
        }
    }
}

/// "72.5 kg" (rounded down to 100 g), optionally signed for changes.
pub fn fmt_kg(g: i64, signed: bool) -> String {
    let sign = match (g < 0, signed) {
        (true, _) => "-",
        (false, true) => "+",
        _ => "",
    };
    let a = g.abs();
    format!("{sign}{}.{} kg", a / 1000, a % 1000 / 100)
}

const LOG_COLS: &str = "date, weight_g, note";

fn read_log(r: &Row) -> rusqlite::Result<Result<HealthLog, StoreError>> {
    let date: String = r.get(0)?;
    let log = HealthLog {
        date: match date.parse() {
            Ok(d) => d,
            Err(e) => return Ok(Err(StoreError::Corrupt(format!("health date: {e}")))),
        },
        weight_g: r.get(1)?,
        note: r.get(2)?,
    };
    Ok(Ok(log))
}

impl Store {
    /// Insert or replace weight and note for `log.date`.
    pub fn upsert_health_log(&self, log: &HealthLog) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO health_log (date, weight_g, note) VALUES (?1,?2,?3) \
             ON CONFLICT(date) DO UPDATE SET weight_g = excluded.weight_g, note = excluded.note",
            params![log.date.to_string(), log.weight_g, log.note],
        )?;
        Ok(())
    }

    pub fn get_health_log(&self, date: Date) -> Result<Option<HealthLog>, StoreError> {
        self.conn
            .query_row(
                &format!("SELECT {LOG_COLS} FROM health_log WHERE date = ?1"),
                [date.to_string()],
                read_log,
            )
            .optional()?
            .transpose()
    }

    /// Logs in `[from, to]`, oldest first.
    pub fn list_health_logs(&self, from: Date, to: Date) -> Result<Vec<HealthLog>, StoreError> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {LOG_COLS} FROM health_log WHERE date BETWEEN ?1 AND ?2 ORDER BY date"
        ))?;
        let rows = stmt.query_map([from.to_string(), to.to_string()], read_log)?;
        rows.map(|r| r?).collect()
    }

    /// Latest log on or before `date` that has a weight.
    fn latest_weight(&self, date: Date) -> Result<Option<(Date, i64)>, StoreError> {
        let row: Option<(String, i64)> = self
            .conn
            .query_row(
                "SELECT date, weight_g FROM health_log WHERE weight_g IS NOT NULL \
                 AND date <= ?1 ORDER BY date DESC LIMIT 1",
                [date.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        row.map(|(d, w)| {
            d.parse()
                .map(|d| (d, w))
                .map_err(|e| StoreError::Corrupt(format!("health date: {e}")))
        })
        .transpose()
    }

    /// Weight card; asks for a weigh-in when the last one is over a week old.
    pub fn health_summary(&self, date: Date) -> Result<Summary, StoreError> {
        let latest = self.latest_weight(date)?;
        let (value, detail) = match latest {
            None => ("Not logged".into(), String::new()),
            Some((d, w)) => {
                let detail = match self.latest_weight(d.saturating_sub(7.days()))? {
                    Some((_, b)) => format!("{} vs 7 days earlier", fmt_kg(w - b, true)),
                    None => "no reading from a week earlier".into(),
                };
                (fmt_kg(w, false), detail)
            }
        };
        let mut due = Vec::new();
        if latest.is_none_or(|(d, _)| d < date.saturating_sub(7.days())) {
            due.push(Due {
                date,
                title: "Log your weight".into(),
                kind: "health",
            });
        }
        Ok(Summary {
            cards: vec![Card {
                title: "Weight".into(),
                value,
                detail,
            }],
            due,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open_keyed(&dir.path().join("t.db")).unwrap();
        (dir, s)
    }

    fn weigh(s: &Store, d: Date, g: i64) {
        let log = HealthLog {
            date: d,
            weight_g: Some(g),
            note: String::new(),
        };
        s.upsert_health_log(&log).unwrap();
    }

    #[test]
    fn upsert_replaces_same_date_only() {
        let (_d, s) = store();
        weigh(&s, date(2026, 12, 13), 70_000);
        weigh(&s, date(2026, 12, 13), 69_500);
        weigh(&s, date(2026, 12, 12), 70_100);
        let got = s.get_health_log(date(2026, 12, 13)).unwrap().unwrap();
        assert_eq!(got.weight_g, Some(69_500));
        let all = s.list_health_logs(date(2026, 12, 1), date(2026, 12, 31));
        assert_eq!(all.unwrap().len(), 2);
    }

    #[test]
    fn validation_rejects_bad_values() {
        let mut l = HealthLog {
            date: date(2026, 12, 13),
            weight_g: Some(0),
            note: String::new(),
        };
        assert!(l.validate().is_err());
        l.weight_g = Some(70_000);
        assert!(l.validate().is_ok());
        l.weight_g = None;
        assert!(l.validate().is_ok());
    }

    #[test]
    fn summary_weight_change_and_weekly_reminder() {
        let (_d, s) = store();
        let today = date(2026, 12, 13);
        let sum = s.health_summary(today).unwrap();
        assert_eq!(
            (sum.cards.len(), sum.cards[0].value.as_str()),
            (1, "Not logged")
        );
        assert_eq!(sum.due.len(), 1);

        weigh(&s, date(2026, 12, 3), 71_000);
        assert_eq!(s.health_summary(today).unwrap().due.len(), 1, "10 days old");
        weigh(&s, date(2026, 12, 10), 70_400);
        let sum = s.health_summary(today).unwrap();
        assert_eq!(sum.cards[0].value, "70.4 kg");
        assert_eq!(sum.cards[0].detail, "-0.6 kg vs 7 days earlier");
        assert!(sum.due.is_empty());
    }
}
