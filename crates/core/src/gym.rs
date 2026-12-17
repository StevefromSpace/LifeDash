//! Gym: exercise library, routines, weekly plan, logged sessions, records and progress.
//! Weight is grams, distance metres, duration seconds; never floats.

use std::collections::BTreeSet;

use jiff::{ToSpan, civil::Date};
use rusqlite::{OptionalExtension, Row, params};

use crate::store::{Store, StoreError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Weight,
    Bodyweight,
    Cardio,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Weight => "weight",
            Kind::Bodyweight => "bodyweight",
            Kind::Cardio => "cardio",
        }
    }

    pub fn parse(s: &str) -> Option<Kind> {
        match s {
            "weight" => Some(Kind::Weight),
            "bodyweight" => Some(Kind::Bodyweight),
            "cardio" => Some(Kind::Cardio),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exercise {
    pub id: String,
    pub name: String,
    pub muscle: String,
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateItem {
    pub exercise_id: String,
    pub sets: i64,
    pub reps: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template {
    pub id: String,
    pub name: String,
    pub items: Vec<TemplateItem>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SetRow {
    pub exercise_id: String,
    pub reps: i64,
    pub weight_g: i64,
    pub duration_s: i64,
    pub distance_m: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub id: String,
    pub date: Date,
    pub template_id: Option<String>,
    pub note: String,
    pub sets: Vec<SetRow>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Records {
    pub max_weight_g: i64,
    /// Best estimated one-rep max (Epley), grams.
    pub best_1rm_g: i64,
    pub max_reps: i64,
    pub max_distance_m: i64,
    pub max_duration_s: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Card {
    pub title: String,
    pub value: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Due {
    pub date: Date,
    pub title: String,
    pub kind: &'static str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub cards: Vec<Card>,
    pub due: Vec<Due>,
}

const MAX_SETS: usize = 300;
const MAX_REPS: i64 = 10_000;
const MAX_WEIGHT_G: i64 = 2_000_000;
const MAX_DURATION_S: i64 = 86_400;
const MAX_DISTANCE_M: i64 = 1_000_000;

/// Epley estimated one-rep max in integer math: w * (1 + reps/30). 0 for empty sets.
pub fn epley_1rm(weight_g: i64, reps: i64) -> i64 {
    if weight_g <= 0 || reps <= 0 {
        return 0;
    }
    weight_g * (30 + reps) / 30
}

impl Session {
    /// Boundary check for client-supplied sessions.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.sets.len() > MAX_SETS {
            return Err("too many sets");
        }
        let ok = self.sets.iter().all(|s| {
            (0..=MAX_REPS).contains(&s.reps)
                && (0..=MAX_WEIGHT_G).contains(&s.weight_g)
                && (0..=MAX_DURATION_S).contains(&s.duration_s)
                && (0..=MAX_DISTANCE_M).contains(&s.distance_m)
        });
        if ok {
            Ok(())
        } else {
            Err("set value out of range")
        }
    }
}

impl Template {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.name.trim().is_empty() || self.name.len() > 60 {
            return Err("routine needs a name (max 60 characters)");
        }
        if self.items.len() > 50
            || self
                .items
                .iter()
                .any(|i| !(1..=100).contains(&i.sets) || !(0..=MAX_REPS).contains(&i.reps))
        {
            return Err("sets/reps out of range");
        }
        Ok(())
    }
}

fn corrupt(e: impl ToString) -> StoreError {
    StoreError::Corrupt(e.to_string())
}

fn parse_date(s: String) -> Result<Date, StoreError> {
    s.parse().map_err(corrupt)
}

fn read_exercise(r: &Row) -> rusqlite::Result<Result<Exercise, StoreError>> {
    let kind: String = r.get(3)?;
    Ok(Kind::parse(&kind)
        .map(|kind| Exercise {
            id: r.get(0).unwrap_or_default(),
            name: r.get(1).unwrap_or_default(),
            muscle: r.get(2).unwrap_or_default(),
            kind,
        })
        .ok_or_else(|| corrupt(format!("exercise kind {kind}"))))
}

fn read_set(r: &Row) -> rusqlite::Result<SetRow> {
    Ok(SetRow {
        exercise_id: r.get(0)?,
        reps: r.get(1)?,
        weight_g: r.get(2)?,
        duration_s: r.get(3)?,
        distance_m: r.get(4)?,
    })
}

const SET_COLS: &str = "exercise_id, reps, weight_g, duration_s, distance_m";

/// Monday of the week containing `d`.
fn monday(d: Date) -> Date {
    d.saturating_sub(i64::from(d.weekday().to_monday_zero_offset()).days())
}

impl Store {
    pub fn list_exercises(&self) -> Result<Vec<Exercise>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, muscle, kind FROM gym_exercise WHERE deleted = 0 \
             ORDER BY muscle, name",
        )?;
        let rows = stmt.query_map([], read_exercise)?;
        rows.map(|r| r?).collect()
    }

    pub fn get_exercise(&self, id: &str) -> Result<Option<Exercise>, StoreError> {
        let row = self
            .conn
            .query_row(
                "SELECT id, name, muscle, kind FROM gym_exercise WHERE id = ?1 AND deleted = 0",
                [id],
                read_exercise,
            )
            .optional()?;
        row.transpose()
    }

    /// Adds an exercise; `None` when the name already exists (case-insensitive).
    pub fn add_exercise(
        &self,
        name: &str,
        muscle: &str,
        kind: Kind,
    ) -> Result<Option<Exercise>, StoreError> {
        let id = uuid::Uuid::now_v7().to_string();
        let n = self.conn.execute(
            "INSERT OR IGNORE INTO gym_exercise (id, name, muscle, kind) VALUES (?1,?2,?3,?4)",
            params![id, name.trim(), muscle.trim(), kind.as_str()],
        )?;
        if n == 0 {
            return Ok(None);
        }
        self.get_exercise(&id)
    }

    fn template_items(&self, id: &str) -> Result<Vec<TemplateItem>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT exercise_id, sets, reps FROM gym_template_item WHERE template_id = ?1 \
             ORDER BY pos",
        )?;
        let rows = stmt.query_map([id], |r| {
            Ok(TemplateItem {
                exercise_id: r.get(0)?,
                sets: r.get(1)?,
                reps: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn get_template(&self, id: &str) -> Result<Option<Template>, StoreError> {
        let name: Option<String> = self
            .conn
            .query_row(
                "SELECT name FROM gym_template WHERE id = ?1 AND deleted = 0",
                [id],
                |r| r.get(0),
            )
            .optional()?;
        let Some(name) = name else { return Ok(None) };
        Ok(Some(Template {
            id: id.into(),
            name,
            items: self.template_items(id)?,
        }))
    }

    pub fn list_templates(&self) -> Result<Vec<Template>, StoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT id FROM gym_template WHERE deleted = 0 ORDER BY name")?;
        let ids: Vec<String> = stmt
            .query_map([], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        let mut out = Vec::new();
        for id in ids {
            out.extend(self.get_template(&id)?);
        }
        Ok(out)
    }

    /// Create or replace a routine (items are replaced wholesale). Unknown exercise ids fail
    /// on the foreign key.
    pub fn save_template(&mut self, t: &Template) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO gym_template (id, name) VALUES (?1, ?2) \
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, deleted = 0",
            params![t.id, t.name.trim()],
        )?;
        tx.execute(
            "DELETE FROM gym_template_item WHERE template_id = ?1",
            [&t.id],
        )?;
        for (pos, i) in t.items.iter().enumerate() {
            tx.execute(
                "INSERT INTO gym_template_item (template_id, pos, exercise_id, sets, reps) \
                 VALUES (?1,?2,?3,?4,?5)",
                params![t.id, pos as i64, i.exercise_id, i.sets, i.reps],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Soft delete; also clears it from the weekly plan. False if no such live routine.
    pub fn delete_template(&mut self, id: &str) -> Result<bool, StoreError> {
        let tx = self.conn.transaction()?;
        let n = tx.execute(
            "UPDATE gym_template SET deleted = 1 WHERE id = ?1 AND deleted = 0",
            [id],
        )?;
        tx.execute(
            "UPDATE gym_plan SET template_id = NULL WHERE template_id = ?1",
            [id],
        )?;
        tx.commit()?;
        Ok(n == 1)
    }

    /// Routine id per weekday, Monday first; `None` = rest.
    pub fn plan(&self) -> Result<[Option<String>; 7], StoreError> {
        let mut out: [Option<String>; 7] = Default::default();
        let mut stmt = self
            .conn
            .prepare("SELECT weekday, template_id FROM gym_plan")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get(1)?)))?;
        for row in rows {
            let (day, tid) = row?;
            if let Some(slot) = out.get_mut(usize::try_from(day).unwrap_or(usize::MAX)) {
                *slot = tid;
            }
        }
        Ok(out)
    }

    /// `weekday` 0 = Monday .. 6 = Sunday (caller validates), `None` = rest day.
    pub fn set_plan_day(&self, weekday: u8, template_id: Option<&str>) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO gym_plan (weekday, template_id) VALUES (?1, ?2) \
             ON CONFLICT(weekday) DO UPDATE SET template_id = excluded.template_id",
            params![weekday, template_id],
        )?;
        Ok(())
    }

    /// The routine the weekly plan assigns to `date`'s weekday.
    pub fn plan_template_for(&self, date: Date) -> Result<Option<Template>, StoreError> {
        let tid: Option<String> = self
            .conn
            .query_row(
                "SELECT template_id FROM gym_plan WHERE weekday = ?1",
                [date.weekday().to_monday_zero_offset()],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        match tid {
            Some(id) => self.get_template(&id),
            None => Ok(None),
        }
    }

    /// Create or replace a session (sets replaced wholesale).
    pub fn save_session(&mut self, s: &Session) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO gym_session (id, date, template_id, note) VALUES (?1,?2,?3,?4) \
             ON CONFLICT(id) DO UPDATE SET date = excluded.date, \
             template_id = excluded.template_id, note = excluded.note",
            params![s.id, s.date.to_string(), s.template_id, s.note],
        )?;
        tx.execute("DELETE FROM gym_set WHERE session_id = ?1", [&s.id])?;
        for (pos, r) in s.sets.iter().enumerate() {
            tx.execute(
                "INSERT INTO gym_set (session_id, pos, exercise_id, reps, weight_g, duration_s, \
                 distance_m) VALUES (?1,?2,?3,?4,?5,?6,?7)",
                params![
                    s.id,
                    pos as i64,
                    r.exercise_id,
                    r.reps,
                    r.weight_g,
                    r.duration_s,
                    r.distance_m
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn delete_session(&self, id: &str) -> Result<bool, StoreError> {
        Ok(self.conn.execute(
            "UPDATE gym_session SET deleted = 1 WHERE id = ?1 AND deleted = 0",
            [id],
        )? == 1)
    }

    fn session_sets(&self, id: &str) -> Result<Vec<SetRow>, StoreError> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {SET_COLS} FROM gym_set WHERE session_id = ?1 ORDER BY pos"
        ))?;
        let rows = stmt.query_map([id], read_set)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn read_sessions(
        &self,
        sql: &str,
        args: impl rusqlite::Params,
    ) -> Result<Vec<Session>, StoreError> {
        let mut stmt = self.conn.prepare(sql)?;
        let rows: Vec<(String, String, Option<String>, String)> = stmt
            .query_map(args, |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<Result<_, _>>()?;
        rows.into_iter()
            .map(|(id, date, template_id, note)| {
                Ok(Session {
                    sets: self.session_sets(&id)?,
                    id,
                    date: parse_date(date)?,
                    template_id,
                    note,
                })
            })
            .collect()
    }

    pub fn get_session(&self, id: &str) -> Result<Option<Session>, StoreError> {
        Ok(self
            .read_sessions(
                "SELECT id, date, template_id, note FROM gym_session WHERE id = ?1 AND deleted = 0",
                [id],
            )?
            .pop())
    }

    /// Sessions in `[from, to]`, newest first.
    pub fn list_sessions(&self, from: Date, to: Date) -> Result<Vec<Session>, StoreError> {
        self.read_sessions(
            "SELECT id, date, template_id, note FROM gym_session \
             WHERE date BETWEEN ?1 AND ?2 AND deleted = 0 ORDER BY date DESC, id DESC",
            [from.to_string(), to.to_string()],
        )
    }

    /// Sets of `exercise_id` from the most recent session strictly before `before`.
    pub fn last_sets(&self, exercise_id: &str, before: Date) -> Result<Vec<SetRow>, StoreError> {
        let sid: Option<String> = self
            .conn
            .query_row(
                "SELECT s.id FROM gym_session s JOIN gym_set g ON g.session_id = s.id \
                 WHERE g.exercise_id = ?1 AND s.date < ?2 AND s.deleted = 0 \
                 ORDER BY s.date DESC, s.id DESC LIMIT 1",
                params![exercise_id, before.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        let Some(sid) = sid else {
            return Ok(Vec::new());
        };
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {SET_COLS} FROM gym_set WHERE session_id = ?1 AND exercise_id = ?2 ORDER BY pos"
        ))?;
        let rows = stmt.query_map(params![sid, exercise_id], read_set)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn history(&self, exercise_id: &str) -> Result<Vec<(Date, SetRow)>, StoreError> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT s.date, g.{} FROM gym_set g JOIN gym_session s ON s.id = g.session_id \
             WHERE g.exercise_id = ?1 AND s.deleted = 0 ORDER BY s.date, s.id, g.pos",
            SET_COLS.replace(", ", ", g.")
        ))?;
        let rows = stmt.query_map([exercise_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                SetRow {
                    exercise_id: r.get(1)?,
                    reps: r.get(2)?,
                    weight_g: r.get(3)?,
                    duration_s: r.get(4)?,
                    distance_m: r.get(5)?,
                },
            ))
        })?;
        rows.map(|r| {
            let (d, s) = r?;
            Ok((parse_date(d)?, s))
        })
        .collect()
    }

    pub fn records(&self, exercise_id: &str) -> Result<Records, StoreError> {
        Ok(self
            .history(exercise_id)?
            .iter()
            .fold(Records::default(), |a, (_, s)| Records {
                max_weight_g: a.max_weight_g.max(s.weight_g),
                best_1rm_g: a.best_1rm_g.max(epley_1rm(s.weight_g, s.reps)),
                max_reps: a.max_reps.max(s.reps),
                max_distance_m: a.max_distance_m.max(s.distance_m),
                max_duration_s: a.max_duration_s.max(s.duration_s),
            }))
    }

    /// Best set per session day, oldest first: est. 1RM (g) for weighted lifts, reps for
    /// bodyweight, distance (m) for cardio, falling back to seconds when no distance.
    pub fn progress(&self, exercise_id: &str) -> Result<Vec<(Date, i64)>, StoreError> {
        let Some(ex) = self.get_exercise(exercise_id)? else {
            return Ok(Vec::new());
        };
        let mut out: Vec<(Date, i64)> = Vec::new();
        for (date, s) in self.history(exercise_id)? {
            let v = match ex.kind {
                Kind::Weight => epley_1rm(s.weight_g, s.reps),
                Kind::Bodyweight => s.reps,
                Kind::Cardio if s.distance_m > 0 => s.distance_m,
                Kind::Cardio => s.duration_s,
            };
            match out.last_mut() {
                Some((d, best)) if *d == date => *best = (*best).max(v),
                _ => out.push((date, v)),
            }
        }
        Ok(out)
    }

    /// Consecutive weeks (Mon-Sun) with at least one session, counting back from this week
    /// (or last week if this one is still empty).
    fn week_streak(&self, date: Date) -> Result<i64, StoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT DISTINCT date FROM gym_session WHERE deleted = 0 AND date <= ?1")?;
        let days: Vec<String> = stmt
            .query_map([date.to_string()], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        let weeks: BTreeSet<Date> = days
            .into_iter()
            .map(|d| parse_date(d).map(monday))
            .collect::<Result<_, _>>()?;
        let mut w = monday(date);
        if !weeks.contains(&w) {
            w = w.saturating_sub(7.days());
        }
        let mut n = 0;
        while weeks.contains(&w) {
            n += 1;
            w = w.saturating_sub(7.days());
        }
        Ok(n)
    }

    pub fn gym_summary(&self, date: Date) -> Result<Summary, StoreError> {
        let card = |title: &str, value: String, detail: String| Card {
            title: title.into(),
            value,
            detail,
        };
        let today_sessions = self.list_sessions(date, date)?;
        let planned = self.plan_template_for(date)?;
        let plan_set = self.plan()?.iter().any(Option::is_some);
        let mut due = Vec::new();
        let today = match (&planned, today_sessions.is_empty()) {
            (Some(t), true) => {
                due.push(Due {
                    date,
                    title: format!("Workout: {}", t.name),
                    kind: "gym",
                });
                card(
                    "Today",
                    t.name.clone(),
                    format!("{} exercises planned", t.items.len()),
                )
            }
            (Some(t), false) => card("Today", t.name.clone(), "Done".into()),
            (None, _) if plan_set => card("Today", "Rest day".into(), String::new()),
            (None, _) => card("Today", "No plan yet".into(), "Set a weekly plan".into()),
        };
        let last = self
            .list_sessions(date.saturating_sub(365.days()), date)?
            .into_iter()
            .next();
        let last_card = match last {
            Some(s) => card(
                "Last session",
                s.date.to_string(),
                format!("{} sets", s.sets.len()),
            ),
            None => card("Last session", "None yet".into(), String::new()),
        };
        let this_week = self.list_sessions(monday(date), date)?.len();
        let week_card = card(
            "This week",
            format!(
                "{this_week} session{}",
                if this_week == 1 { "" } else { "s" }
            ),
            format!("{}-week streak", self.week_streak(date)?),
        );
        Ok(Summary {
            cards: vec![today, last_card, week_card],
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

    fn sess(id: &str, d: Date, sets: &[(&str, i64, i64)]) -> Session {
        Session {
            id: id.into(),
            date: d,
            template_id: None,
            note: String::new(),
            sets: sets
                .iter()
                .map(|&(ex, reps, w)| SetRow {
                    exercise_id: ex.into(),
                    reps,
                    weight_g: w,
                    ..Default::default()
                })
                .collect(),
        }
    }

    #[test]
    fn epley_integer_math() {
        assert_eq!(epley_1rm(100_000, 5), 116_666); // 100kg x5 ~ 116.7kg
        assert_eq!(epley_1rm(100_000, 30), 200_000);
        assert_eq!((epley_1rm(0, 5), epley_1rm(80_000, 0)), (0, 0));
    }

    #[test]
    fn seeded_library_and_duplicate_names() {
        let (_d, s) = store();
        assert!(s.list_exercises().unwrap().len() >= 20);
        assert!(
            s.add_exercise("bench PRESS", "Chest", Kind::Weight)
                .unwrap()
                .is_none()
        );
        let e = s
            .add_exercise("Cable fly", "Chest", Kind::Weight)
            .unwrap()
            .unwrap();
        assert_eq!(e.name, "Cable fly");
    }

    #[test]
    fn records_and_progress() {
        let (_d, mut s) = store();
        s.save_session(&sess(
            "a",
            date(2026, 12, 1),
            &[("ex-bench-press", 5, 60_000), ("ex-bench-press", 8, 50_000)],
        ))
        .unwrap();
        s.save_session(&sess(
            "b",
            date(2026, 12, 8),
            &[("ex-bench-press", 3, 70_000)],
        ))
        .unwrap();
        let r = s.records("ex-bench-press").unwrap();
        assert_eq!(r.max_weight_g, 70_000);
        assert_eq!(r.max_reps, 8);
        assert_eq!(r.best_1rm_g, 77_000); // 70kg x3: 70000*33/30
        let p = s.progress("ex-bench-press").unwrap();
        // day 1: max(60000*35/30=70000, 50000*38/30=63333)
        assert_eq!(
            p,
            vec![(date(2026, 12, 1), 70_000), (date(2026, 12, 8), 77_000)]
        );
        s.delete_session("b").unwrap();
        assert_eq!(s.progress("ex-bench-press").unwrap().len(), 1);
    }

    #[test]
    fn last_sets_and_edit_replaces_sets() {
        let (_d, mut s) = store();
        s.save_session(&sess("a", date(2026, 12, 1), &[("ex-squat", 5, 80_000)]))
            .unwrap();
        s.save_session(&sess("b", date(2026, 12, 8), &[("ex-squat", 5, 90_000)]))
            .unwrap();
        let last = s.last_sets("ex-squat", date(2026, 12, 8)).unwrap();
        assert_eq!(last[0].weight_g, 80_000);
        s.save_session(&sess(
            "a",
            date(2026, 12, 1),
            &[("ex-squat", 6, 82_000), ("ex-squat", 6, 82_000)],
        ))
        .unwrap();
        assert_eq!(s.get_session("a").unwrap().unwrap().sets.len(), 2);
        assert!(
            s.last_sets("ex-squat", date(2026, 12, 1))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn weekly_plan_maps_weekday_to_template() {
        let (_d, mut s) = store();
        let t = Template {
            id: "t1".into(),
            name: "Push".into(),
            items: vec![TemplateItem {
                exercise_id: "ex-bench-press".into(),
                sets: 3,
                reps: 8,
            }],
        };
        s.save_template(&t).unwrap();
        s.set_plan_day(0, Some("t1")).unwrap(); // Monday
        // 2026-12-14 is a Monday, 2026-12-15 a Tuesday
        assert_eq!(
            s.plan_template_for(date(2026, 12, 14)).unwrap(),
            Some(t.clone())
        );
        assert_eq!(s.plan_template_for(date(2026, 12, 15)).unwrap(), None);
        assert!(s.delete_template("t1").unwrap());
        assert_eq!(s.plan_template_for(date(2026, 12, 14)).unwrap(), None);
        assert!(s.list_templates().unwrap().is_empty());
    }

    #[test]
    fn summary_today_week_and_streak() {
        let (_d, mut s) = store();
        let t = Template {
            id: "t1".into(),
            name: "Push".into(),
            items: vec![],
        };
        s.save_template(&t).unwrap();
        s.set_plan_day(0, Some("t1")).unwrap();
        let mon = date(2026, 12, 14);
        let sum = s.gym_summary(mon).unwrap();
        assert_eq!(sum.cards[0].value, "Push");
        assert_eq!(sum.due.len(), 1);
        s.save_session(&sess("a", date(2026, 12, 7), &[("ex-squat", 5, 80_000)]))
            .unwrap();
        s.save_session(&sess("b", mon, &[("ex-squat", 5, 80_000)]))
            .unwrap();
        let sum = s.gym_summary(date(2026, 12, 16)).unwrap();
        assert!(sum.due.is_empty());
        assert_eq!(sum.cards[1].value, "2026-12-14");
        assert_eq!(sum.cards[2].value, "1 session");
        assert_eq!(sum.cards[2].detail, "2-week streak");
    }
}
