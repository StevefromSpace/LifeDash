//! Month plan: "Left this month" derived from the ledger, bills and goals (migration 0009).
//! Nothing is stored per month, so the plan applies itself to every income and cannot drift.
//!
//! Left = income − invested − goal set-asides − unpaid bills − spent − net moved into savings
//! (a withdrawal from a savings account makes the net negative, so it raises Left).
//! Marking a bill paid moves its amount from "unpaid bills" to "spent", so Left does not move.
//! shortcut: a bill already paid in the bank but not marked paid is counted twice until marked,
//! and EveryDays bills reserve one instalment per month; upgrade when statements auto-mark bills.

use jiff::civil::Date;
use rusqlite::params;

use crate::ledger::LedgerError;
use crate::store::Store;

const MAX_MINOR: i64 = 1_000_000_000_000;

fn bad<T>(msg: &str) -> Result<T, LedgerError> {
    Err(LedgerError::Bad(msg.into()))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoneyGoal {
    pub id: String,
    pub name: String,
    pub target_minor: i64,
    pub monthly_minor: i64,
    pub start_month: String,
    /// Saved up to and including the viewed month.
    pub saved_minor: i64,
    /// Set aside in the viewed month (0 once the target is reached or before the start).
    pub this_month_minor: i64,
    /// Months still needed after the viewed month's set-aside.
    pub months_left: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanMonth {
    pub income_minor: i64,
    pub invested_minor: i64,
    pub goals_minor: i64,
    pub bills_unpaid_minor: i64,
    pub spend_minor: i64,
    /// Transfers into savings accounts minus transfers out, this month (negative = net withdrawal).
    pub savings_net_minor: i64,
    pub left_minor: i64,
    pub per_day_minor: i64,
    pub days_left: i64,
}

fn month_index(m: &str) -> Result<i64, LedgerError> {
    let (y, mo) = m
        .split_once('-')
        .ok_or(LedgerError::Bad("month must be YYYY-MM".into()))?;
    match (y.parse::<i64>(), mo.parse::<i64>()) {
        (Ok(y), Ok(mo)) if (1..=12).contains(&mo) && y > 0 && m.len() == 7 => Ok(y * 12 + mo - 1),
        _ => bad("month must be YYYY-MM"),
    }
}

impl Store {
    pub fn add_money_goal(
        &self,
        name: &str,
        target_minor: i64,
        monthly_minor: i64,
        start_month: &str,
    ) -> Result<String, LedgerError> {
        let name = name.trim();
        if name.is_empty() || name.len() > 80 {
            return bad("goal needs a name up to 80 characters");
        }
        if !(1..=MAX_MINOR).contains(&target_minor) || !(1..=MAX_MINOR).contains(&monthly_minor) {
            return bad("amounts must be positive");
        }
        month_index(start_month)?;
        let id = uuid::Uuid::now_v7().to_string();
        self.conn.execute(
            "INSERT INTO money_goal (id, name, target_minor, monthly_minor, start_month) \
             VALUES (?1,?2,?3,?4,?5)",
            params![id, name, target_minor, monthly_minor, start_month],
        )?;
        Ok(id)
    }

    pub fn delete_money_goal(&self, id: &str) -> Result<(), LedgerError> {
        let n = self.conn.execute(
            "UPDATE money_goal SET deleted=1 WHERE id=?1 AND deleted=0",
            params![id],
        )?;
        if n == 0 {
            return Err(LedgerError::NotFound);
        }
        Ok(())
    }

    /// Goals as of `month` (YYYY-MM): progress is computed from the set-aside schedule.
    pub fn money_goals(&self, month: &str) -> Result<Vec<MoneyGoal>, LedgerError> {
        let now = month_index(month)?;
        let mut stmt = self.conn.prepare(
            "SELECT id, name, target_minor, monthly_minor, start_month FROM money_goal \
             WHERE deleted=0 ORDER BY start_month, name",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, name, target, monthly, start) = row?;
            let elapsed = (now - month_index(&start)? + 1).max(0);
            let before = (monthly * (elapsed - 1).max(0)).min(target);
            let saved = (monthly * elapsed).min(target);
            out.push(MoneyGoal {
                id,
                name,
                target_minor: target,
                monthly_minor: monthly,
                start_month: start,
                saved_minor: saved,
                this_month_minor: if elapsed == 0 { 0 } else { saved - before },
                months_left: (target - saved + monthly - 1) / monthly,
            });
        }
        Ok(out)
    }

    fn savings_net(&self, year: i32, month: usize) -> Result<i64, LedgerError> {
        let from =
            Date::new(year as i16, month as i8, 1).map_err(|e| LedgerError::Bad(e.to_string()))?;
        let accounts = self.accounts()?;
        let is_sav = |n: &str| accounts.iter().any(|a| a.is_savings && a.name == n);
        let transfers: i64 = self
            .list_transfers(from, from.last_of_month())?
            .iter()
            .map(|t| match (is_sav(&t.from), is_sav(&t.to)) {
                (false, true) => t.amount_minor,
                (true, false) => -t.amount_minor,
                _ => 0,
            })
            .sum();
        // Money that lands in (or leaves) a savings account as a plain entry (income paid straight
        // into it, a spend from it) counts too; otherwise moving it out later would count twice.
        let (a, b) = (from.to_string(), from.last_of_month().to_string());
        let entries: i64 = self.conn.query_row(
            "SELECT COALESCE(SUM(CASE t.direction WHEN 'credit' THEN t.amount_minor ELSE -t.amount_minor END), 0) \
             FROM txn t JOIN money_account m ON m.name = t.account COLLATE NOCASE \
             WHERE m.is_savings = 1 AND t.deleted = 0 AND t.date >= m.opening_date AND t.date BETWEEN ?1 AND ?2",
            [&a, &b],
            |r| r.get(0),
        )?;
        Ok(transfers + entries)
    }

    /// The month's plan. `today` only sets the per-day figure (pass the month's last day for a
    /// past month, so days_left is 1).
    pub fn plan_month(
        &self,
        year: i32,
        month: usize,
        today: Date,
    ) -> Result<PlanMonth, LedgerError> {
        let t = self.month_totals(year, month)?;
        let ym = format!("{year:04}-{month:02}");
        let goals_minor: i64 = self
            .money_goals(&ym)?
            .iter()
            .map(|g| g.this_month_minor)
            .sum();
        let end = Date::new(year as i16, month as i8, 1)
            .map_err(|e| LedgerError::Bad(e.to_string()))?
            .last_of_month();
        let bills_unpaid_minor: i64 = self
            .list_bills()
            .map_err(|e| LedgerError::Bad(e.to_string()))?
            .iter()
            .filter(|b| b.active && b.next_due <= end)
            .map(|b| b.amount_minor)
            .sum();
        let savings_net_minor = self.savings_net(year, month)?;
        let left_minor = t.income_minor
            - t.invested_minor
            - goals_minor
            - bills_unpaid_minor
            - t.spend_minor
            - savings_net_minor;
        let days_left = i64::from((end.day() - today.day()).max(0)) + 1;
        Ok(PlanMonth {
            income_minor: t.income_minor,
            invested_minor: t.invested_minor,
            goals_minor,
            bills_unpaid_minor,
            spend_minor: t.spend_minor,
            savings_net_minor,
            left_minor,
            per_day_minor: left_minor.max(0) / days_left,
            days_left,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bills::{BillInput, Cycle};
    use crate::money::{Direction, Source, Status, Txn};
    use jiff::civil::date;

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(&dir.path().join("t.db")).unwrap();
        s.seed_test_accounts();
        (dir, s)
    }

    fn txn(id: &str, dir: Direction, minor: i64, cat: Option<&str>) -> Txn {
        Txn {
            id: id.into(),
            account: "SBI".into(),
            date: date(2026, 12, 5),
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

    #[test]
    fn left_applies_plan_without_any_apply_step() {
        let (_d, mut s) = store();
        s.upsert_many(&[
            txn("pay", Direction::Credit, 1_000_000, None),
            txn("food", Direction::Debit, 100_000, Some("Food")),
        ])
        .unwrap();
        s.add_money_goal("Phone", 3_000_000, 200_000, "2026-12")
            .unwrap();
        let p = s.plan_month(2026, 12, date(2026, 12, 15)).unwrap();
        // 10,000 income − 2,000 goal − 1,000 spent = 7,000 rupees.
        assert_eq!((p.goals_minor, p.left_minor), (200_000, 700_000));
        assert_eq!((p.days_left, p.per_day_minor), (17, 700_000 / 17));
    }

    #[test]
    fn income_paid_into_savings_then_withdrawn_is_not_counted_twice() {
        let (_d, mut s) = store();
        s.add_account("Savings", "bank", 0, date(2026, 12, 1))
            .unwrap();
        s.set_account_savings("Savings", true).unwrap();
        let acc = s.accounts().unwrap()[0].name.clone();
        let d = date(2026, 12, 10);
        let mut pay = txn("pay", Direction::Credit, 1_000_000, None);
        pay.account = "Savings".into();
        s.upsert_many(&[pay]).unwrap();
        assert_eq!(s.plan_month(2026, 12, d).unwrap().left_minor, 0); // all of it is saved
        s.add_transfer(d, "Savings", &acc, 1_000_000, "").unwrap();
        let p = s.plan_month(2026, 12, d).unwrap();
        assert_eq!((p.income_minor, p.left_minor), (1_000_000, 1_000_000)); // not 2_000_000
    }

    #[test]
    fn savings_transfers_move_left_both_ways() {
        let (_d, mut s) = store();
        s.upsert_many(&[txn("pay", Direction::Credit, 1_000_000, None)])
            .unwrap();
        s.add_account("Savings", "bank", 0, date(2026, 12, 1))
            .unwrap();
        s.set_account_savings("Savings", true).unwrap();
        let acc = s.accounts().unwrap()[0].name.clone();
        let d = date(2026, 12, 10);
        s.add_transfer(d, &acc, "Savings", 300_000, "").unwrap();
        let p = s.plan_month(2026, 12, d).unwrap();
        assert_eq!((p.savings_net_minor, p.left_minor), (300_000, 700_000));
        s.add_transfer(d, "Savings", &acc, 500_000, "purchase")
            .unwrap();
        let p = s.plan_month(2026, 12, d).unwrap();
        assert_eq!((p.savings_net_minor, p.left_minor), (-200_000, 1_200_000));
    }

    #[test]
    fn paying_a_bill_does_not_move_left() {
        let (_d, mut s) = store();
        s.upsert_many(&[txn("pay", Direction::Credit, 1_000_000, None)])
            .unwrap();
        let b = s
            .add_bill(BillInput {
                name: "Internet".into(),
                amount_minor: 40_000,
                category: "Subscriptions".into(),
                account: "SBI".into(),
                cycle: Cycle::Monthly,
                next_due: date(2026, 12, 24),
                end_date: None,
                remind_days: 3,
                active: true,
                note: None,
            })
            .unwrap();
        let before = s
            .plan_month(2026, 12, date(2026, 12, 15))
            .unwrap()
            .left_minor;
        s.mark_bill_paid(&b.id, b.next_due, date(2026, 12, 15))
            .unwrap();
        let after = s
            .plan_month(2026, 12, date(2026, 12, 15))
            .unwrap()
            .left_minor;
        assert_eq!(before, after);
    }

    #[test]
    fn invested_money_counts_against_the_reserve_not_on_top_of_it() {
        let (_d, mut s) = store();
        s.upsert_many(&[
            txn("pay", Direction::Credit, 1_000_000, None),
            txn("sip", Direction::Debit, 100_000, Some("Investment")),
        ])
        .unwrap();
        let p = s.plan_month(2026, 12, date(2026, 12, 15)).unwrap();
        assert_eq!(p.left_minor, 900_000);
    }

    #[test]
    fn goal_schedule_caps_at_target_and_validates() {
        let (_d, s) = store();
        s.add_money_goal("Trip", 500_000, 200_000, "2026-11")
            .unwrap();
        let g = &s.money_goals("2027-01").unwrap()[0];
        assert_eq!(
            (g.saved_minor, g.this_month_minor, g.months_left),
            (500_000, 100_000, 0)
        );
        assert!(s.money_goals("2026-10").unwrap()[0].this_month_minor == 0);
        assert!(s.add_money_goal(" ", 1, 1, "2026-12").is_err());
        assert!(s.add_money_goal("x", 0, 1, "2026-12").is_err());
        assert!(s.add_money_goal("x", 1, 1, "2026-13").is_err());
    }
}
