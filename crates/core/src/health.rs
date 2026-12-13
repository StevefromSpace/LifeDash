//! Health: one daily log row per date plus targets. Weight in grams, sleep in minutes,
//! water in ml; never floats.

use jiff::{ToSpan, civil::Date};
use rusqlite::{OptionalExtension, Row, params};

use crate::{
    gym::{Card, Due, Summary},
    store::{Store, StoreError},
};

/// Every measurement is optional; a row exists once anything is logged for the date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HealthLog {
    pub date: Date,
    pub weight_g: Option<i64>,
    pub sleep_min: Option<i64>,
    pub water_ml: Option<i64>,
    pub steps: Option<i64>,
    /// 1 (low) to 5 (great).
    pub mood: Option<i64>,
    pub note: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Targets {
    pub water_ml: i64,
    pub steps: i64,
    pub sleep_min: i64,
}

impl Default for Targets {
    fn default() -> Self {
        Targets {
            water_ml: 2500,
            steps: 8000,
            sleep_min: 480,
        }
    }
}

const MAX_WATER_ML: i64 = 20_000;

fn within(v: Option<i64>, max: i64) -> bool {
    v.is_none_or(|x| (0..=max).contains(&x))
}

impl HealthLog {
    pub fn validate(&self) -> Result<(), &'static str> {
        let ok = within(self.weight_g, 1_000_000)
            && within(self.sleep_min, 1_440)
            && within(self.water_ml, MAX_WATER_ML)
            && within(self.steps, 200_000)
            && self.mood.is_none_or(|m| (1..=5).contains(&m))
            && self.note.len() <= 500;
        if ok {
            Ok(())
        } else {
            Err("value out of range")
        }
    }
}

impl Targets {
    pub fn validate(&self) -> Result<(), &'static str> {
        let ok = (1..=MAX_WATER_ML).contains(&self.water_ml)
            && (1..=200_000).contains(&self.steps)
            && (1..=1_440).contains(&self.sleep_min);
        if ok {
            Ok(())
        } else {
            Err("target out of range")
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

pub fn fmt_hm(min: i64) -> String {
    format!("{}h {:02}m", min / 60, min % 60)
}

const LOG_COLS: &str = "date, weight_g, sleep_min, water_ml, steps, mood, note";

fn read_log(r: &Row) -> rusqlite::Result<Result<HealthLog, StoreError>> {
    let date: String = r.get(0)?;
    let log = HealthLog {
        date: match date.parse() {
            Ok(d) => d,
            Err(e) => return Ok(Err(StoreError::Corrupt(format!("health date: {e}")))),
        },
        weight_g: r.get(1)?,
        sleep_min: r.get(2)?,
        water_ml: r.get(3)?,
        steps: r.get(4)?,
        mood: r.get(5)?,
        note: r.get(6)?,
    };
    Ok(Ok(log))
}

impl Store {
    /// Insert or fully replace the log for `log.date`.
    pub fn upsert_health_log(&self, log: &HealthLog) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO health_log (date, weight_g, sleep_min, water_ml, steps, mood, note) \
             VALUES (?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(date) DO UPDATE SET \
             weight_g = excluded.weight_g, sleep_min = excluded.sleep_min, \
             water_ml = excluded.water_ml, steps = excluded.steps, mood = excluded.mood, \
             note = excluded.note",
            params![
                log.date.to_string(),
                log.weight_g,
                log.sleep_min,
                log.water_ml,
                log.steps,
                log.mood,
                log.note
            ],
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

    /// Add water to the day's total (capped); returns the new total.
    pub fn add_water(&self, date: Date, ml: i64) -> Result<i64, StoreError> {
        Ok(self.conn.query_row(
            "INSERT INTO health_log (date, water_ml) VALUES (?1, MIN(?2, ?3)) \
             ON CONFLICT(date) DO UPDATE SET \
             water_ml = MIN(COALESCE(water_ml, 0) + ?2, ?3) RETURNING water_ml",
            params![date.to_string(), ml, MAX_WATER_ML],
            |r| r.get(0),
        )?)
    }

    pub fn targets(&self) -> Result<Targets, StoreError> {
        let mut t = Targets::default();
        let mut stmt = self.conn.prepare("SELECT key, value FROM health_target")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        for row in rows {
            match row? {
                (k, v) if k == "water_ml" => t.water_ml = v,
                (k, v) if k == "steps" => t.steps = v,
                (k, v) if k == "sleep_min" => t.sleep_min = v,
                _ => {}
            }
        }
        Ok(t)
    }

    pub fn set_targets(&self, t: &Targets) -> Result<(), StoreError> {
        for (k, v) in [
            ("water_ml", t.water_ml),
            ("steps", t.steps),
            ("sleep_min", t.sleep_min),
        ] {
            self.conn.execute(
                "INSERT INTO health_target (key, value) VALUES (?1, ?2) \
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![k, v],
            )?;
        }
        Ok(())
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

    pub fn health_summary(&self, date: Date) -> Result<Summary, StoreError> {
        let card = |title: &str, value: String, detail: String| Card {
            title: title.into(),
            value,
            detail,
        };
        let targets = self.targets()?;
        let today = self.get_health_log(date)?;

        let weight = match self.latest_weight(date)? {
            None => card("Weight", "Not logged".into(), String::new()),
            Some((d, w)) => {
                let base = self.latest_weight(d.saturating_sub(7.days()))?;
                let detail = match base {
                    Some((_, b)) => format!("{} vs 7 days earlier", fmt_kg(w - b, true)),
                    None => "no reading from a week earlier".into(),
                };
                card("Weight", fmt_kg(w, false), detail)
            }
        };
        let sleep_min = match today.as_ref().and_then(|l| l.sleep_min) {
            Some(m) => Some(m),
            None => self
                .get_health_log(date.saturating_sub(1.days()))?
                .and_then(|l| l.sleep_min),
        };
        let sleep = match sleep_min {
            Some(m) => card(
                "Sleep",
                fmt_hm(m),
                format!("target {}", fmt_hm(targets.sleep_min)),
            ),
            None => card("Sleep", "Not logged".into(), String::new()),
        };
        let water = today.as_ref().and_then(|l| l.water_ml).unwrap_or(0);
        let steps = today.as_ref().and_then(|l| l.steps).unwrap_or(0);
        let mut due = Vec::new();
        if today.is_none() {
            due.push(Due {
                date,
                title: "Log today's health".into(),
                kind: "health",
            });
        }
        Ok(Summary {
            cards: vec![
                weight,
                sleep,
                card(
                    "Water",
                    format!("{water} ml"),
                    format!("of {} ml", targets.water_ml),
                ),
                card("Steps", steps.to_string(), format!("of {}", targets.steps)),
            ],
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

    fn log(d: Date) -> HealthLog {
        HealthLog {
            date: d,
            weight_g: None,
            sleep_min: None,
            water_ml: None,
            steps: None,
            mood: None,
            note: String::new(),
        }
    }

    #[test]
    fn upsert_replaces_same_date_only() {
        let (_d, s) = store();
        let d = date(2026, 12, 13);
        s.upsert_health_log(&HealthLog {
            weight_g: Some(70_000),
            steps: Some(1000),
            ..log(d)
        })
        .unwrap();
        s.upsert_health_log(&HealthLog {
            weight_g: Some(69_500),
            mood: Some(4),
            ..log(d)
        })
        .unwrap();
        s.upsert_health_log(&log(date(2026, 12, 12))).unwrap();
        let got = s.get_health_log(d).unwrap().unwrap();
        assert_eq!(
            (got.weight_g, got.steps, got.mood),
            (Some(69_500), None, Some(4))
        );
        assert_eq!(
            s.list_health_logs(date(2026, 12, 1), date(2026, 12, 31))
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn water_adds_and_caps() {
        let (_d, s) = store();
        let d = date(2026, 12, 13);
        assert_eq!(s.add_water(d, 250).unwrap(), 250);
        assert_eq!(s.add_water(d, 250).unwrap(), 500);
        assert_eq!(s.add_water(d, 50_000).unwrap(), MAX_WATER_ML);
    }

    #[test]
    fn targets_default_then_saved() {
        let (_d, s) = store();
        assert_eq!(s.targets().unwrap(), Targets::default());
        let t = Targets {
            water_ml: 3000,
            steps: 10_000,
            sleep_min: 450,
        };
        s.set_targets(&t).unwrap();
        assert_eq!(s.targets().unwrap(), t);
    }

    #[test]
    fn validation_rejects_bad_values() {
        let d = date(2026, 12, 13);
        assert!(
            HealthLog {
                mood: Some(6),
                ..log(d)
            }
            .validate()
            .is_err()
        );
        assert!(
            HealthLog {
                water_ml: Some(-1),
                ..log(d)
            }
            .validate()
            .is_err()
        );
        assert!(
            HealthLog {
                mood: Some(5),
                sleep_min: Some(480),
                ..log(d)
            }
            .validate()
            .is_ok()
        );
    }

    #[test]
    fn summary_weight_change_sleep_and_progress() {
        let (_d, s) = store();
        let today = date(2026, 12, 13);
        let sum = s.health_summary(today).unwrap();
        assert_eq!(sum.cards[0].value, "Not logged");
        assert_eq!(sum.due.len(), 1);

        s.upsert_health_log(&HealthLog {
            weight_g: Some(71_000),
            ..log(date(2026, 12, 5))
        })
        .unwrap();
        s.upsert_health_log(&HealthLog {
            sleep_min: Some(450),
            ..log(date(2026, 12, 12))
        })
        .unwrap();
        s.upsert_health_log(&HealthLog {
            weight_g: Some(70_400),
            water_ml: Some(1750),
            steps: Some(6000),
            ..log(today)
        })
        .unwrap();
        let sum = s.health_summary(today).unwrap();
        assert_eq!(sum.cards[0].value, "70.4 kg");
        assert_eq!(sum.cards[0].detail, "-0.6 kg vs 7 days earlier");
        assert_eq!(sum.cards[1].value, "7h 30m");
        assert_eq!(sum.cards[2].value, "1750 ml");
        assert_eq!(sum.cards[3].detail, "of 8000");
        assert!(sum.due.is_empty());
    }
}
