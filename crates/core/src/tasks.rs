//! Tasks with optional due date, priority and recurrence (done -> next occurrence is created).

use jiff::{ToSpan, civil::Date};
use rusqlite::{Row, params};

use crate::{
    goals::{Card, Due, Summary, pdate},
    store::{Store, StoreError},
};

pub const PRIORITIES: &[&str] = &["low", "normal", "high"];
pub const RECURRENCES: &[&str] = &["daily", "weekly", "monthly"];
const UPCOMING_DAYS: i32 = 14;
const DONE_LIST_LIMIT: i64 = 100;

#[derive(Debug, Clone, PartialEq)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub due: Option<Date>,
    pub priority: String,
    pub done: bool,
    pub recur: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskFilter {
    /// Open and due today or overdue.
    Today,
    /// Open and due later, or with no date.
    Upcoming,
    /// Every open task.
    All,
    /// Completed, newest first.
    Done,
}

impl TaskFilter {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "today" => Some(Self::Today),
            "upcoming" => Some(Self::Upcoming),
            "all" => Some(Self::All),
            "done" => Some(Self::Done),
            _ => None,
        }
    }
}

const TASK_COLS: &str = "id, title, due, priority, done, recur";

fn read_task(r: &Row) -> Result<Task, StoreError> {
    let due: Option<String> = r.get(2)?;
    Ok(Task {
        id: r.get(0)?,
        title: r.get(1)?,
        due: due.map(pdate).transpose()?,
        priority: r.get(3)?,
        done: r.get::<_, i64>(4)? != 0,
        recur: r.get(5)?,
    })
}

/// Next due date after `from`, strictly after `today`.
/// shortcut: monthly uses jiff's end-of-month clamping, so Jan 31 -> Feb 28 -> Mar 28 drifts;
/// upgrade by storing the original day-of-month if that ever matters.
fn next_due(recur: &str, from: Date, today: Date) -> Option<Date> {
    let step = |d: Date| match recur {
        "daily" => d.checked_add(1.day()).ok(),
        "weekly" => d.checked_add(1.week()).ok(),
        "monthly" => d.checked_add(1.month()).ok(),
        _ => None,
    };
    let mut next = step(from)?;
    while next <= today {
        next = step(next)?;
    }
    Some(next)
}

impl Store {
    pub fn add_task(&self, t: &Task) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO task_task (id, title, due, priority, done, recur) \
             VALUES (?1,?2,?3,?4,0,?5)",
            params![
                t.id,
                t.title,
                t.due.map(|d| d.to_string()),
                t.priority,
                t.recur
            ],
        )?;
        Ok(())
    }

    pub fn list_tasks(&self, filter: TaskFilter, today: Date) -> Result<Vec<Task>, StoreError> {
        let (cond, order) = match filter {
            TaskFilter::Today => ("done = 0 AND due IS NOT NULL AND due <= ?1", ""),
            TaskFilter::Upcoming => ("done = 0 AND (due IS NULL OR due > ?1)", ""),
            TaskFilter::All => ("done = 0 AND ?1 = ?1", ""),
            TaskFilter::Done => ("done = 1 AND ?1 = ?1", "done_on DESC, "),
        };
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {TASK_COLS} FROM task_task WHERE deleted = 0 AND {cond} \
             ORDER BY {order}due IS NULL, due, \
             CASE priority WHEN 'high' THEN 0 WHEN 'normal' THEN 1 ELSE 2 END, rowid \
             LIMIT {DONE_LIST_LIMIT}"
        ))?;
        stmt.query_map([today.to_string()], |r| Ok(read_task(r)))?
            .map(|r| r?)
            .collect()
    }

    /// Mark done. For a recurring task also inserts the next occurrence; returns its id.
    /// `Ok(None)` when nothing recurs; `Err(NotFound)`-style misses are reported by `found`.
    pub fn complete_task(
        &mut self,
        id: &str,
        today: Date,
    ) -> Result<Option<Option<String>>, StoreError> {
        let tx = self.conn.transaction()?;
        let task = {
            let mut stmt = tx.prepare(&format!(
                "SELECT {TASK_COLS} FROM task_task WHERE id = ?1 AND deleted = 0 AND done = 0"
            ))?;
            let mut rows = stmt.query_map([id], |r| Ok(read_task(r)))?;
            match rows.next() {
                Some(r) => r??,
                None => return Ok(None),
            }
        };
        tx.execute(
            "UPDATE task_task SET done = 1, done_on = ?2 WHERE id = ?1",
            params![id, today.to_string()],
        )?;
        let mut new_id = None;
        if let Some(next) = task
            .recur
            .as_deref()
            .and_then(|rc| next_due(rc, task.due.unwrap_or(today), today))
        {
            let nid = uuid::Uuid::now_v7().to_string();
            tx.execute(
                "INSERT INTO task_task (id, title, due, priority, done, recur) \
                 VALUES (?1,?2,?3,?4,0,?5)",
                params![nid, task.title, next.to_string(), task.priority, task.recur],
            )?;
            new_id = Some(nid);
        }
        tx.commit()?;
        Ok(Some(new_id))
    }

    /// Re-open a completed task (does not remove an already-created next occurrence).
    pub fn reopen_task(&self, id: &str) -> Result<bool, StoreError> {
        Ok(self.conn.execute(
            "UPDATE task_task SET done = 0, done_on = NULL WHERE id = ?1 AND deleted = 0 AND done = 1",
            [id],
        )? == 1)
    }

    pub fn delete_task(&self, id: &str) -> Result<bool, StoreError> {
        Ok(self.conn.execute(
            "UPDATE task_task SET deleted = 1 WHERE id = ?1 AND deleted = 0",
            [id],
        )? == 1)
    }

    /// Dashboard: open tasks due today/overdue/next 14 days, plus the currently-reading count.
    pub fn tasks_summary(&self, today: Date) -> Result<Summary, StoreError> {
        let open = self.list_tasks(TaskFilter::All, today)?;
        let overdue = open
            .iter()
            .filter(|t| t.due.is_some_and(|d| d < today))
            .count();
        let due_today = open.iter().filter(|t| t.due == Some(today)).count();
        let due: Vec<Due> = open
            .iter()
            .filter_map(|t| {
                let d = t.due?;
                ((d - today).get_days() <= UPCOMING_DAYS).then(|| Due {
                    date: d,
                    title: t.title.clone(),
                    kind: "task",
                })
            })
            .collect();
        let mut cards = vec![Card {
            title: "Tasks".into(),
            value: (overdue + due_today).to_string(),
            detail: format!(
                "due today or overdue ({overdue} overdue), {} open",
                open.len()
            ),
        }];
        let reading = self.count_reading("reading")?;
        cards.push(Card {
            title: "Reading".into(),
            value: reading.to_string(),
            detail: "currently reading".into(),
        });
        Ok(Summary { cards, due })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Date {
        s.parse().unwrap()
    }

    fn task(id: &str, due: Option<&str>, prio: &str, recur: Option<&str>) -> Task {
        Task {
            id: id.into(),
            title: format!("t{id}"),
            due: due.map(d),
            priority: prio.into(),
            done: false,
            recur: recur.map(Into::into),
        }
    }

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open_keyed(&dir.path().join("t.db")).unwrap();
        (dir, s)
    }

    #[test]
    fn recurring_task_rolls_over_after_today() {
        let (_d, mut s) = store();
        s.add_task(&task("w", Some("2026-12-07"), "high", Some("weekly")))
            .unwrap();
        s.add_task(&task("m", Some("2026-01-31"), "normal", Some("monthly")))
            .unwrap();
        s.add_task(&task("o", Some("2026-12-13"), "normal", None))
            .unwrap();
        let today = d("2026-12-13");
        // overdue weekly: next lands after today, not on an already-past date
        let nid = s.complete_task("w", today).unwrap().unwrap().unwrap();
        let next = s
            .list_tasks(TaskFilter::All, today)
            .unwrap()
            .into_iter()
            .find(|t| t.id == nid)
            .unwrap();
        assert_eq!(next.due, Some(d("2026-12-14")));
        assert_eq!(
            (next.priority.as_str(), next.recur.as_deref()),
            ("high", Some("weekly"))
        );
        let nid = s.complete_task("m", today).unwrap().unwrap().unwrap();
        assert!(
            s.list_tasks(TaskFilter::Upcoming, today)
                .unwrap()
                .iter()
                .any(|t| t.id == nid && t.due == Some(d("2026-12-28")))
        );
        // non-recurring: no next; double-complete is a miss
        assert_eq!(s.complete_task("o", today).unwrap(), Some(None));
        assert_eq!(s.complete_task("o", today).unwrap(), None);
        assert_eq!(s.list_tasks(TaskFilter::Done, today).unwrap().len(), 3);
    }

    #[test]
    fn filters_and_summary() {
        let (_d, mut s) = store();
        let today = d("2026-12-13");
        s.add_task(&task("a", Some("2026-12-10"), "low", None))
            .unwrap();
        s.add_task(&task("b", Some("2026-12-13"), "high", None))
            .unwrap();
        s.add_task(&task("c", Some("2026-12-20"), "normal", None))
            .unwrap();
        s.add_task(&task("e", Some("2027-03-01"), "normal", None))
            .unwrap();
        s.add_task(&task("n", None, "normal", None)).unwrap();
        let ids = |s: &Store, f| {
            s.list_tasks(f, today)
                .unwrap()
                .into_iter()
                .map(|t| t.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&s, TaskFilter::Today), ["a", "b"]);
        assert_eq!(ids(&s, TaskFilter::Upcoming), ["c", "e", "n"]);
        assert_eq!(ids(&s, TaskFilter::All).len(), 5);
        let sum = s.tasks_summary(today).unwrap();
        assert_eq!(sum.cards[0].value, "2");
        assert_eq!(sum.due.len(), 3); // a, b, c; "e" is beyond 14 days
        s.complete_task("a", today).unwrap();
        assert!(s.reopen_task("a").unwrap());
        assert!(s.delete_task("a").unwrap());
        assert_eq!(ids(&s, TaskFilter::Today), ["b"]);
    }
}
