//! Goals: a target value with optional deadline, progress from manual log entries or an
//! automatic source (see [`GoalSource`]), milestones, and the dashboard summary.
//! Values are i64 in the goal's own unit; for money goals that unit is paise.

use jiff::civil::Date;
use rusqlite::{Row, params};

use crate::store::{Store, StoreError};

pub const AREAS: &[&str] = &["money", "fitness", "health", "study", "career", "personal"];
pub const STATUSES: &[&str] = &["active", "done", "dropped"];
const SUMMARY_GOALS: usize = 3;
const DUE_WINDOW_DAYS: i32 = 60;

/// Where a goal's current value comes from. Add variants (gym PR, weight, ...) here and in
/// [`Store::current_value`]; `as_str` is what is stored in `goal_goal.source`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoalSource {
    /// Latest entry in `goal_progress`.
    Manual,
    /// Income minus spending (investments count as saved) for the current calendar year, paise.
    SavingsYear,
}

impl GoalSource {
    pub fn as_str(self) -> &'static str {
        match self {
            GoalSource::Manual => "manual",
            GoalSource::SavingsYear => "savings_year",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "manual" => Some(GoalSource::Manual),
            "savings_year" => Some(GoalSource::SavingsYear),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Goal {
    pub id: String,
    pub title: String,
    pub area: String,
    pub unit: String,
    pub start_value: i64,
    pub target_value: i64,
    pub start_date: Date,
    pub deadline: Option<Date>,
    pub status: String,
    pub why: String,
    pub source: GoalSource,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Milestone {
    pub id: String,
    pub title: String,
    pub done: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pace {
    OnTrack,
    Behind,
}

#[derive(Debug, Clone)]
pub struct GoalView {
    pub goal: Goal,
    pub current: i64,
    pub pct: i64,
    pub pace: Option<Pace>,
    pub progress: Vec<(Date, i64)>,
    pub milestones: Vec<Milestone>,
}

pub struct Card {
    pub title: String,
    pub value: String,
    pub detail: String,
}

pub struct Due {
    pub date: Date,
    pub title: String,
    pub kind: &'static str,
}

/// Shape shared by the goals and tasks dashboard summaries.
#[derive(Default)]
pub struct Summary {
    pub cards: Vec<Card>,
    pub due: Vec<Due>,
}

/// Percent complete, 0..=100. Works for goals that go down (start 80 kg, target 70 kg).
pub fn pct(start: i64, target: i64, current: i64) -> i64 {
    let span = i128::from(target) - i128::from(start);
    if span == 0 {
        return if current == target { 100 } else { 0 };
    }
    let done = i128::from(current) - i128::from(start);
    (done * 100 / span).clamp(0, 100) as i64
}

/// On track = percent done is at least the linear share of time elapsed between start and deadline.
pub fn pace(g: &Goal, pct: i64, today: Date) -> Option<Pace> {
    let total = i64::from((g.deadline? - g.start_date).get_days());
    let elapsed = i64::from((today - g.start_date).get_days()).max(0);
    let expected = if total <= 0 {
        100
    } else {
        (elapsed * 100 / total).min(100)
    };
    Some(if pct >= expected || pct >= 100 {
        Pace::OnTrack
    } else {
        Pace::Behind
    })
}

pub(crate) fn pdate(s: String) -> Result<Date, StoreError> {
    s.parse::<Date>()
        .map_err(|_| StoreError::Corrupt(format!("date {s}")))
}

fn read_goal(r: &Row) -> Result<Goal, StoreError> {
    let source: String = r.get(10)?;
    let deadline: Option<String> = r.get(7)?;
    Ok(Goal {
        id: r.get(0)?,
        title: r.get(1)?,
        area: r.get(2)?,
        unit: r.get(3)?,
        start_value: r.get(4)?,
        target_value: r.get(5)?,
        start_date: pdate(r.get(6)?)?,
        deadline: deadline.map(pdate).transpose()?,
        status: r.get(8)?,
        why: r.get(9)?,
        source: GoalSource::parse(&source)
            .ok_or_else(|| StoreError::Corrupt(format!("goal source {source}")))?,
    })
}

const GOAL_COLS: &str =
    "id, title, area, unit, start_value, target_value, start_date, deadline, status, why, source";

impl Store {
    pub fn add_goal(&self, g: &Goal) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO goal_goal (id, title, area, unit, start_value, target_value, start_date, \
             deadline, status, why, source) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![
                g.id,
                g.title,
                g.area,
                g.unit,
                g.start_value,
                g.target_value,
                g.start_date.to_string(),
                g.deadline.map(|d| d.to_string()),
                g.status,
                g.why,
                g.source.as_str()
            ],
        )?;
        Ok(())
    }

    pub fn set_goal_status(&self, id: &str, status: &str) -> Result<bool, StoreError> {
        Ok(self.conn.execute(
            "UPDATE goal_goal SET status = ?2 WHERE id = ?1 AND deleted = 0",
            params![id, status],
        )? == 1)
    }

    /// Soft delete; the goal's log and milestones stay as tombstones.
    pub fn delete_goal(&self, id: &str) -> Result<bool, StoreError> {
        Ok(self.conn.execute(
            "UPDATE goal_goal SET deleted = 1 WHERE id = ?1 AND deleted = 0",
            [id],
        )? == 1)
    }

    /// Log a reading for a manual goal. False if the goal does not exist.
    pub fn add_progress(&self, goal_id: &str, date: Date, value: i64) -> Result<bool, StoreError> {
        if !self.goal_exists(goal_id)? {
            return Ok(false);
        }
        self.conn.execute(
            "INSERT INTO goal_progress (id, goal_id, date, value) VALUES (?1,?2,?3,?4)",
            params![
                uuid::Uuid::now_v7().to_string(),
                goal_id,
                date.to_string(),
                value
            ],
        )?;
        Ok(true)
    }

    pub fn add_milestone(&self, goal_id: &str, title: &str) -> Result<bool, StoreError> {
        if !self.goal_exists(goal_id)? {
            return Ok(false);
        }
        self.conn.execute(
            "INSERT INTO goal_milestone (id, goal_id, title) VALUES (?1,?2,?3)",
            params![uuid::Uuid::now_v7().to_string(), goal_id, title],
        )?;
        Ok(true)
    }

    pub fn set_milestone_done(&self, id: &str, done: bool) -> Result<bool, StoreError> {
        Ok(self.conn.execute(
            "UPDATE goal_milestone SET done = ?2 WHERE id = ?1 AND deleted = 0",
            params![id, done],
        )? == 1)
    }

    pub fn delete_milestone(&self, id: &str) -> Result<bool, StoreError> {
        Ok(self.conn.execute(
            "UPDATE goal_milestone SET deleted = 1 WHERE id = ?1 AND deleted = 0",
            [id],
        )? == 1)
    }

    fn goal_exists(&self, id: &str) -> Result<bool, StoreError> {
        Ok(self.conn.query_row(
            "SELECT count(*) FROM goal_goal WHERE id = ?1 AND deleted = 0",
            [id],
            |r| r.get::<_, i64>(0),
        )? > 0)
    }

    /// Saved in `year` = credits minus debits, where "Investment" debits are saved, not spent.
    /// Transfers between own accounts are neither income nor spend, so they are left out.
    pub fn savings_year(&self, year: i16) -> Result<i64, StoreError> {
        Ok(self.conn.query_row(
            "SELECT COALESCE(SUM(CASE WHEN direction = 'credit' THEN amount_minor \
             WHEN COALESCE(category, '') <> 'Investment' COLLATE NOCASE THEN -amount_minor \
             ELSE 0 END), 0) FROM txn WHERE deleted = 0 AND date BETWEEN ?1 AND ?2 \
             AND lower(COALESCE(category, '')) <> 'transfer'",
            [format!("{year:04}-01-01"), format!("{year:04}-12-31")],
            |r| r.get(0),
        )?)
    }

    fn current_value(&self, g: &Goal, today: Date) -> Result<i64, StoreError> {
        match g.source {
            GoalSource::SavingsYear => self.savings_year(today.year()),
            GoalSource::Manual => {
                let latest = self.conn.query_row(
                    "SELECT value FROM goal_progress WHERE goal_id = ?1 AND deleted = 0 \
                     ORDER BY date DESC, id DESC LIMIT 1",
                    [&g.id],
                    |r| r.get::<_, i64>(0),
                );
                match latest {
                    Ok(v) => Ok(v),
                    Err(rusqlite::Error::QueryReturnedNoRows) => Ok(g.start_value),
                    Err(e) => Err(e.into()),
                }
            }
        }
    }

    fn progress_series(&self, goal_id: &str) -> Result<Vec<(Date, i64)>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT date, value FROM goal_progress WHERE goal_id = ?1 AND deleted = 0 \
             ORDER BY date, id",
        )?;
        let rows = stmt.query_map([goal_id], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)))?;
        rows.map(|r| {
            let (d, v) = r?;
            Ok((pdate(d)?, v))
        })
        .collect()
    }

    fn milestones(&self, goal_id: &str) -> Result<Vec<Milestone>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, done FROM goal_milestone WHERE goal_id = ?1 AND deleted = 0 \
             ORDER BY rowid",
        )?;
        let rows = stmt.query_map([goal_id], |r| {
            Ok(Milestone {
                id: r.get(0)?,
                title: r.get(1)?,
                done: r.get::<_, i64>(2)? != 0,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Every live goal, active first then by deadline, with progress computed as of `today`.
    pub fn list_goals(&self, today: Date) -> Result<Vec<GoalView>, StoreError> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {GOAL_COLS} FROM goal_goal WHERE deleted = 0 \
             ORDER BY status <> 'active', deadline IS NULL, deadline, rowid"
        ))?;
        let goals: Vec<Goal> = stmt
            .query_map([], |r| Ok(read_goal(r)))?
            .map(|r| r?)
            .collect::<Result<_, _>>()?;
        goals
            .into_iter()
            .map(|goal| {
                let current = self.current_value(&goal, today)?;
                let pct = pct(goal.start_value, goal.target_value, current);
                Ok(GoalView {
                    pace: pace(&goal, pct, today),
                    progress: self.progress_series(&goal.id)?,
                    milestones: self.milestones(&goal.id)?,
                    current,
                    pct,
                    goal,
                })
            })
            .collect()
    }

    /// Dashboard: top active goals with percent, and active deadlines within the next 60 days.
    pub fn goals_summary(&self, today: Date) -> Result<Summary, StoreError> {
        let active: Vec<GoalView> = self
            .list_goals(today)?
            .into_iter()
            .filter(|v| v.goal.status == "active")
            .collect();
        let cards = active
            .iter()
            .take(SUMMARY_GOALS)
            .map(|v| Card {
                title: v.goal.title.clone(),
                value: format!("{}%", v.pct),
                detail: format!(
                    "{} of {}{}",
                    fmt_value(v, v.current),
                    fmt_value(v, v.goal.target_value),
                    match v.pace {
                        Some(Pace::OnTrack) => " · on track",
                        Some(Pace::Behind) => " · behind",
                        None => "",
                    }
                ),
            })
            .collect();
        let due = active
            .iter()
            .filter_map(|v| {
                let d = v.goal.deadline?;
                let days = (d - today).get_days();
                (0..=DUE_WINDOW_DAYS).contains(&days).then(|| Due {
                    date: d,
                    title: v.goal.title.clone(),
                    kind: "goal",
                })
            })
            .collect();
        Ok(Summary { cards, due })
    }
}

fn fmt_value(v: &GoalView, n: i64) -> String {
    if v.goal.source == GoalSource::SavingsYear || v.goal.unit == "\u{20b9}" {
        fmt_inr(n)
    } else {
        format!("{n} {}", v.goal.unit)
    }
}

/// Paise to "₹1,23,456" (whole rupees, Indian digit grouping).
fn fmt_inr(paise: i64) -> String {
    let rupees = (paise / 100).unsigned_abs().to_string();
    let (head, tail) = rupees.split_at(rupees.len().saturating_sub(3));
    let mut groups: Vec<&str> = Vec::new();
    let mut h = head;
    while h.len() > 2 {
        let (a, b) = h.split_at(h.len() - 2);
        groups.push(b);
        h = a;
    }
    if !h.is_empty() {
        groups.push(h);
    }
    groups.reverse();
    groups.push(tail);
    format!(
        "{}\u{20b9}{}",
        if paise < 0 { "-" } else { "" },
        groups.join(",")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::money::{Direction, Source, Status, Txn};

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open_keyed(&dir.path().join("t.db")).unwrap();
        (dir, s)
    }

    fn d(s: &str) -> Date {
        s.parse().unwrap()
    }

    fn txn(id: &str, date: &str, minor: i64, dir: Direction, cat: Option<&str>) -> Txn {
        Txn {
            id: id.into(),
            account: "cash".into(),
            date: d(date),
            amount_minor: minor,
            currency: "INR".into(),
            direction: dir,
            rrn: None,
            narration: id.into(),
            category: cat.map(Into::into),
            notes: None,
            source: Source::Manual,
            status: Status::Confirmed,
            line_key: None,
        }
    }

    fn goal(id: &str, source: GoalSource, start: i64, target: i64, deadline: Option<&str>) -> Goal {
        Goal {
            id: id.into(),
            title: format!("goal {id}"),
            area: "money".into(),
            unit: "kg".into(),
            start_value: start,
            target_value: target,
            start_date: d("2026-01-01"),
            deadline: deadline.map(d),
            status: "active".into(),
            why: String::new(),
            source,
        }
    }

    #[test]
    fn savings_year_counts_investment_as_saved() {
        let (_d, s) = store();
        use Direction::{Credit, Debit};
        s.insert_txn(&txn("a", "2026-03-01", 100_000, Credit, Some("Income")))
            .unwrap();
        s.insert_txn(&txn("b", "2026-03-02", 30_000, Debit, Some("Food")))
            .unwrap();
        s.insert_txn(&txn("c", "2026-03-03", 20_000, Debit, Some("Investment")))
            .unwrap();
        s.insert_txn(&txn("d", "2026-03-04", 5_000, Debit, None))
            .unwrap();
        s.insert_txn(&txn("e", "2025-12-31", 999_999, Credit, None))
            .unwrap();
        s.insert_txn(&txn("f", "2026-04-01", 7_000, Debit, Some("Food")))
            .unwrap();
        s.delete_txn("f").unwrap();
        // Moving money between own accounts is one debit + one credit: it must not change the total.
        s.insert_txn(&txn("g", "2026-03-05", 80_000, Credit, Some("Transfer")))
            .unwrap();
        s.insert_txn(&txn("h", "2026-03-05", 80_000, Debit, Some("Transfer")))
            .unwrap();
        s.insert_txn(&txn("i", "2026-03-06", 50_000, Credit, Some("Transfer")))
            .unwrap();
        assert_eq!(s.savings_year(2026).unwrap(), 100_000 - 30_000 - 5_000);
        assert_eq!(s.savings_year(2025).unwrap(), 999_999);
    }

    #[test]
    fn savings_goal_pct_and_pace() {
        let (_d, s) = store();
        s.insert_txn(&txn("a", "2026-03-01", 50_000, Direction::Credit, None))
            .unwrap();
        let mut g = goal(
            "g1",
            GoalSource::SavingsYear,
            0,
            200_000,
            Some("2026-12-31"),
        );
        g.unit = "\u{20b9}".into();
        s.add_goal(&g).unwrap();
        let v = &s.list_goals(d("2026-07-01")).unwrap()[0];
        assert_eq!((v.current, v.pct), (50_000, 25));
        assert_eq!(v.pace, Some(Pace::Behind)); // ~50% of the year gone
        let v = &s.list_goals(d("2026-02-01")).unwrap()[0];
        assert_eq!(v.pace, Some(Pace::OnTrack));
        let sum = s.goals_summary(d("2026-12-01")).unwrap();
        assert_eq!(sum.cards[0].value, "25%");
        assert!(
            sum.cards[0]
                .detail
                .starts_with("\u{20b9}500 of \u{20b9}2,000")
        );
        assert_eq!(sum.due.len(), 1);
    }

    #[test]
    fn manual_goal_uses_latest_entry_and_handles_decreasing() {
        let (_d, s) = store();
        s.add_goal(&goal("g", GoalSource::Manual, 80, 70, None))
            .unwrap();
        assert_eq!(s.list_goals(d("2026-02-01")).unwrap()[0].pct, 0);
        assert!(s.add_progress("g", d("2026-02-01"), 77).unwrap());
        assert!(s.add_progress("g", d("2026-03-01"), 75).unwrap());
        assert!(s.add_progress("g", d("2026-01-15"), 79).unwrap());
        let v = &s.list_goals(d("2026-03-02")).unwrap()[0];
        assert_eq!((v.current, v.pct, v.pace), (75, 50, None));
        assert_eq!(v.progress.len(), 3);
        assert!(!s.add_progress("nope", d("2026-03-01"), 1).unwrap());
        assert_eq!(pct(0, 0, 0), 100);
        assert_eq!(pct(0, 10, 99), 100);
        assert_eq!(fmt_inr(12_345_600), "\u{20b9}1,23,456");
    }

    #[test]
    fn milestones_and_status() {
        let (_d, s) = store();
        s.add_goal(&goal("g", GoalSource::Manual, 0, 10, None))
            .unwrap();
        assert!(s.add_milestone("g", "first").unwrap());
        let m = s.list_goals(d("2026-02-01")).unwrap()[0].milestones[0]
            .id
            .clone();
        assert!(s.set_milestone_done(&m, true).unwrap());
        assert!(s.list_goals(d("2026-02-01")).unwrap()[0].milestones[0].done);
        assert!(s.set_goal_status("g", "done").unwrap());
        assert!(s.goals_summary(d("2026-02-01")).unwrap().cards.is_empty());
        assert!(s.delete_goal("g").unwrap());
        assert!(s.list_goals(d("2026-02-01")).unwrap().is_empty());
    }
}
