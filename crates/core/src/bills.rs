//! Bills and subscriptions: recurring or one-time payments with a due date and optional expiry.
//! "Mark paid" writes a normal money `txn` and moves the due date on.

use jiff::{ToSpan, civil::Date};
use rusqlite::Row;

use crate::{
    money::{Direction, Source, Status, Txn},
    store::{Store, StoreError},
};

const MAX_AMOUNT_MINOR: i64 = 1_000_000_000_000;
/// How far ahead the Today screen / calendar look for due dates and expiries.
pub const DUE_WINDOW_DAYS: i64 = 60;

#[derive(Debug, thiserror::Error)]
pub enum BillError {
    #[error("{0}")]
    Invalid(String),
    #[error("not found")]
    NotFound,
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl From<rusqlite::Error> for BillError {
    fn from(e: rusqlite::Error) -> Self {
        BillError::Store(e.into())
    }
}

pub(crate) fn invalid<T>(msg: &str) -> Result<T, BillError> {
    Err(BillError::Invalid(msg.into()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cycle {
    Monthly,
    Yearly,
    EveryDays(u32),
    Once,
}

impl Cycle {
    /// From the stored/API pair (`kind`, `n`); `n` only matters for "days".
    pub fn parse(kind: &str, n: i64) -> Result<Cycle, BillError> {
        match kind {
            "monthly" => Ok(Cycle::Monthly),
            "yearly" => Ok(Cycle::Yearly),
            "once" => Ok(Cycle::Once),
            "days" if (1..=3650).contains(&n) => Ok(Cycle::EveryDays(n as u32)),
            "days" => invalid("days must be between 1 and 3650"),
            _ => invalid("cycle must be monthly, yearly, days or once"),
        }
    }

    pub fn kind(self) -> &'static str {
        match self {
            Cycle::Monthly => "monthly",
            Cycle::Yearly => "yearly",
            Cycle::EveryDays(_) => "days",
            Cycle::Once => "once",
        }
    }

    pub fn n(self) -> i64 {
        match self {
            Cycle::EveryDays(n) => n as i64,
            _ => 1,
        }
    }

    /// Cost per month in paise (months averaged at 30.4375 days); one-time bills count as 0.
    pub fn monthly_minor(self, amount_minor: i64) -> i64 {
        let a = amount_minor as i128;
        let v = match self {
            Cycle::Monthly => a,
            Cycle::Yearly => a / 12,
            Cycle::EveryDays(n) => a * 304_375 / (n as i128 * 10_000),
            Cycle::Once => 0,
        };
        v as i64
    }
}

fn add_months(d: Date, months: i32, anchor: i8) -> Result<Date, BillError> {
    let total = d.year() as i32 * 12 + (d.month() as i32 - 1) + months;
    let (y, m) = ((total / 12) as i16, (total % 12 + 1) as i8);
    let dim = Date::new(y, m, 1)
        .map_err(|e| BillError::Invalid(e.to_string()))?
        .days_in_month();
    Date::new(y, m, anchor.min(dim)).map_err(|e| BillError::Invalid(e.to_string()))
}

/// The due date after `due`, or None for one-time bills. `anchor` is the original day-of-month so
/// Jan 31 -> Feb 28 -> Mar 31 instead of drifting to the 28th.
pub fn next_due_after(cycle: Cycle, due: Date, anchor: i8) -> Result<Option<Date>, BillError> {
    Ok(match cycle {
        Cycle::Once => None,
        Cycle::Monthly => Some(add_months(due, 1, anchor)?),
        Cycle::Yearly => Some(add_months(due, 12, anchor)?),
        Cycle::EveryDays(n) => Some(
            due.checked_add((n as i64).days())
                .map_err(|e| BillError::Invalid(e.to_string()))?,
        ),
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bill {
    pub id: String,
    pub name: String,
    pub amount_minor: i64,
    pub category: String,
    pub account: String,
    pub cycle: Cycle,
    pub next_due: Date,
    pub anchor_day: i8,
    pub end_date: Option<Date>,
    pub remind_days: i64,
    pub active: bool,
    pub note: Option<String>,
}

/// Fields the owner edits (create and update).
#[derive(Debug, Clone)]
pub struct BillInput {
    pub name: String,
    pub amount_minor: i64,
    pub category: String,
    pub account: String,
    pub cycle: Cycle,
    pub next_due: Date,
    pub end_date: Option<Date>,
    pub remind_days: i64,
    pub active: bool,
    pub note: Option<String>,
}

impl BillInput {
    fn checked(mut self) -> Result<Self, BillError> {
        self.name = self.name.trim().into();
        self.category = self.category.trim().into();
        self.account = self.account.trim().into();
        if self.category.is_empty() {
            self.category = "Subscriptions".into();
        }
        if self.name.is_empty() || self.name.len() > 100 {
            return invalid("name must be 1-100 characters");
        }
        if self.account.is_empty() {
            return invalid("pick the account this bill is paid from");
        }
        if self.category.len() > 50 || self.account.len() > 50 {
            return invalid("category/account too long");
        }
        if !(1..=MAX_AMOUNT_MINOR).contains(&self.amount_minor) {
            return invalid("amount must be positive");
        }
        if !(0..=365).contains(&self.remind_days) {
            return invalid("remind days must be 0-365");
        }
        if self.end_date.is_some_and(|e| e < self.next_due) {
            return invalid("end date is before the next due date");
        }
        self.note = self
            .note
            .map(|n| n.trim().into())
            .filter(|n: &String| !n.is_empty());
        if self.note.as_ref().is_some_and(|n| n.len() > 500) {
            return invalid("note too long");
        }
        Ok(self)
    }
}

const COLS: &str = "id, name, amount_minor, category, account, cycle, cycle_n, next_due, \
                    anchor_day, end_date, remind_days, active, note";

fn parse_date(s: &str) -> Result<Date, StoreError> {
    s.parse()
        .map_err(|_| StoreError::Corrupt(format!("date {s}")))
}

fn read_bill(r: &Row) -> Result<Bill, BillError> {
    let end: Option<String> = r.get(9)?;
    Ok(Bill {
        id: r.get(0)?,
        name: r.get(1)?,
        amount_minor: r.get(2)?,
        category: r.get(3)?,
        account: r.get(4)?,
        cycle: Cycle::parse(&r.get::<_, String>(5)?, r.get(6)?)
            .map_err(|e| StoreError::Corrupt(e.to_string()))?,
        next_due: parse_date(&r.get::<_, String>(7)?)?,
        anchor_day: r.get(8)?,
        end_date: end.map(|s| parse_date(&s)).transpose()?,
        remind_days: r.get(10)?,
        active: r.get::<_, i64>(11)? != 0,
        note: r.get(12)?,
    })
}

/// Result of [`Store::mark_bill_paid`].
#[derive(Debug, PartialEq, Eq)]
pub struct Paid {
    /// False when this due date had already been paid (nothing new was recorded).
    pub recorded: bool,
    pub next_due: Date,
    pub active: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct DueItem {
    pub date: Date,
    pub title: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Card {
    pub title: String,
    pub value: String,
    pub detail: String,
}

/// "₹4,499" / "₹1,23,456.50" (Indian digit grouping).
pub fn rupees(paise: i64) -> String {
    let neg = paise < 0;
    let p = paise.unsigned_abs();
    let digits = (p / 100).to_string();
    let (head, last3) = digits.split_at(digits.len().saturating_sub(3));
    let mut grouped = String::new();
    for (i, c) in head.chars().enumerate() {
        if i > 0 && (head.len() - i) % 2 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    if !grouped.is_empty() {
        grouped.push(',');
    }
    let frac = if p.is_multiple_of(100) {
        String::new()
    } else {
        format!(".{:02}", p % 100)
    };
    format!(
        "{}\u{20B9}{grouped}{last3}{frac}",
        if neg { "-" } else { "" }
    )
}

impl Store {
    pub fn add_bill(&self, input: BillInput) -> Result<Bill, BillError> {
        let i = input.checked()?;
        let id = uuid::Uuid::now_v7().to_string();
        self.conn.execute(
            "INSERT INTO bill_item (id, name, amount_minor, category, account, cycle, cycle_n, \
             next_due, anchor_day, end_date, remind_days, active, note) \
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
            rusqlite::params![
                id,
                i.name,
                i.amount_minor,
                i.category,
                i.account,
                i.cycle.kind(),
                i.cycle.n(),
                i.next_due.to_string(),
                i.next_due.day(),
                i.end_date.map(|d| d.to_string()),
                i.remind_days,
                i.active,
                i.note
            ],
        )?;
        self.bill(&id)
    }

    pub fn update_bill(&self, id: &str, input: BillInput) -> Result<Bill, BillError> {
        let i = input.checked()?;
        // Keep the original anchor (e.g. 31) when the due date is just that anchor clamped to a short month.
        let anchor = match self.bill(id) {
            Ok(old) if i.next_due.day() == old.anchor_day.min(i.next_due.days_in_month()) => {
                old.anchor_day
            }
            _ => i.next_due.day(),
        };
        let n = self.conn.execute(
            "UPDATE bill_item SET name=?2, amount_minor=?3, category=?4, account=?5, cycle=?6, \
             cycle_n=?7, next_due=?8, anchor_day=?9, end_date=?10, remind_days=?11, active=?12, \
             note=?13 WHERE id=?1 AND deleted=0",
            rusqlite::params![
                id,
                i.name,
                i.amount_minor,
                i.category,
                i.account,
                i.cycle.kind(),
                i.cycle.n(),
                i.next_due.to_string(),
                anchor,
                i.end_date.map(|d| d.to_string()),
                i.remind_days,
                i.active,
                i.note
            ],
        )?;
        if n == 0 {
            return Err(BillError::NotFound);
        }
        self.bill(id)
    }

    /// Soft delete; past payments stay in the money ledger.
    pub fn delete_bill(&self, id: &str) -> Result<(), BillError> {
        let n = self.conn.execute(
            "UPDATE bill_item SET deleted=1 WHERE id=?1 AND deleted=0",
            [id],
        )?;
        if n == 0 {
            Err(BillError::NotFound)
        } else {
            Ok(())
        }
    }

    pub fn bill(&self, id: &str) -> Result<Bill, BillError> {
        let sql = format!("SELECT {COLS} FROM bill_item WHERE id=?1 AND deleted=0");
        match self.conn.query_row(&sql, [id], |r| Ok(read_bill(r))) {
            Ok(b) => b,
            Err(rusqlite::Error::QueryReturnedNoRows) => Err(BillError::NotFound),
            Err(e) => Err(e.into()),
        }
    }

    /// Every live bill, soonest due first; inactive ones last.
    pub fn list_bills(&self) -> Result<Vec<Bill>, BillError> {
        let sql = format!(
            "SELECT {COLS} FROM bill_item WHERE deleted=0 ORDER BY active DESC, next_due, name"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], |r| Ok(read_bill(r)))?;
        rows.map(|r| r?).collect()
    }

    /// Record payment of the instalment due on `due` (paid on `paid_on`) and advance the bill.
    /// Idempotent per (bill, due): the txn id is derived from both, so repeats add nothing.
    pub fn mark_bill_paid(
        &mut self,
        id: &str,
        due: Date,
        paid_on: Date,
    ) -> Result<Paid, BillError> {
        let bill = self.bill(id)?;
        let txn_id = format!("bill-{}-{due}", bill.id);
        // Some(true) = payment was soft-deleted: re-paying revives it instead of silently skipping.
        let was_deleted: Option<bool> = self
            .conn
            .query_row("SELECT deleted FROM txn WHERE id=?1", [&txn_id], |r| {
                r.get(0)
            })
            .ok();
        let exists = was_deleted == Some(false);
        if !exists {
            if !bill.active {
                return invalid("this bill is no longer active");
            }
            if due != bill.next_due {
                return invalid("that due date is not the current one; reload the list");
            }
            let prefix = format!("bill-{}-%", bill.id);
            let paid_today = self
                .conn
                .query_row(
                    "SELECT 1 FROM txn WHERE id LIKE ?1 AND date=?2 AND deleted=0",
                    rusqlite::params![prefix, paid_on.to_string()],
                    |_| Ok(()),
                )
                .is_ok();
            if paid_today && due > paid_on {
                return invalid("already marked paid today");
            }
            if was_deleted == Some(true) {
                self.conn.execute(
                    "UPDATE txn SET deleted=0, date=?2, amount_minor=?3 WHERE id=?1",
                    rusqlite::params![txn_id, paid_on.to_string(), bill.amount_minor],
                )?;
            } else {
                self.insert_new(&[Txn {
                    id: txn_id,
                    account: bill.account.clone(),
                    date: paid_on,
                    amount_minor: bill.amount_minor,
                    currency: "INR".into(),
                    direction: Direction::Debit,
                    rrn: None,
                    narration: bill.name.clone(),
                    category: Some(bill.category.clone()),
                    notes: None,
                    source: Source::Manual,
                    status: Status::Confirmed,
                    line_key: None,
                }])?;
            }
        }
        // Advance only the instalment that is current; a repeat for an older due date is a no-op.
        if due != bill.next_due {
            return Ok(Paid {
                recorded: false,
                next_due: bill.next_due,
                active: bill.active,
            });
        }
        let next = next_due_after(bill.cycle, due, bill.anchor_day)?;
        let (next_due, active) = match next {
            None => (due, false),
            Some(n) => (n, !bill.end_date.is_some_and(|e| n > e)),
        };
        self.conn.execute(
            "UPDATE bill_item SET next_due=?2, active=?3 WHERE id=?1",
            rusqlite::params![id, next_due.to_string(), active],
        )?;
        Ok(Paid {
            recorded: !exists,
            next_due,
            active,
        })
    }

    /// Sum of `monthly_minor` over active recurring bills.
    pub fn monthly_bill_cost(&self) -> Result<i64, BillError> {
        Ok(self
            .list_bills()?
            .iter()
            .filter(|b| b.active)
            .map(|b| b.cycle.monthly_minor(b.amount_minor))
            .sum())
    }

    /// Bills overdue or due, and expiries, within [`DUE_WINDOW_DAYS`] of `today`, soonest first.
    pub fn bill_due_items(&self, today: Date) -> Result<Vec<DueItem>, BillError> {
        let limit = today
            .checked_add(DUE_WINDOW_DAYS.days())
            .map_err(|e| BillError::Invalid(e.to_string()))?;
        let mut out = Vec::new();
        for b in self.list_bills()?.into_iter().filter(|b| b.active) {
            if b.next_due <= limit {
                let late = if b.next_due < today { " (overdue)" } else { "" };
                out.push(DueItem {
                    date: b.next_due,
                    title: format!("{} {}{late}", b.name, rupees(b.amount_minor)),
                });
            }
            if let Some(e) = b.end_date.filter(|e| (today..=limit).contains(e)) {
                out.push(DueItem {
                    date: e,
                    title: format!("{} ends", b.name),
                });
            }
        }
        out.sort_by(|a, b| a.date.cmp(&b.date).then_with(|| a.title.cmp(&b.title)));
        Ok(out)
    }

    /// Dashboard cards for the Today screen.
    pub fn bill_cards(&self, today: Date) -> Result<Vec<Card>, BillError> {
        let bills: Vec<_> = self
            .list_bills()?
            .into_iter()
            .filter(|b| b.active)
            .collect();
        let week = today
            .checked_add(7.days())
            .map_err(|e| BillError::Invalid(e.to_string()))?;
        let soon: Vec<_> = bills.iter().filter(|b| b.next_due <= week).collect();
        let overdue = soon.iter().filter(|b| b.next_due < today).count();
        let soon_sum: i64 = soon.iter().map(|b| b.amount_minor).sum();
        let mut cards = vec![
            Card {
                title: "Subscriptions".into(),
                value: format!("{} / month", rupees(self.monthly_bill_cost()?)),
                detail: format!("{} active", bills.len()),
            },
            Card {
                title: "Bills due".into(),
                value: rupees(soon_sum),
                detail: format!("{} within 7 days, {overdue} overdue", soon.len()),
            },
        ];
        cards.extend(self.iou_card()?);
        Ok(cards)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(&dir.path().join("t.db")).unwrap();
        s.seed_test_accounts();
        (dir, s)
    }

    fn input(name: &str, cycle: Cycle, due: Date) -> BillInput {
        BillInput {
            name: name.into(),
            amount_minor: 44_900,
            category: String::new(),
            account: "SBI".into(),
            cycle,
            next_due: due,
            end_date: None,
            remind_days: 3,
            active: true,
            note: None,
        }
    }

    #[test]
    fn a_bill_can_be_paid_well_before_its_due_date() {
        let (_d, mut s) = store();
        let b = s
            .add_bill(input("Rent", Cycle::Monthly, date(2027, 1, 20)))
            .unwrap();
        let p = s
            .mark_bill_paid(&b.id, date(2027, 1, 20), date(2027, 1, 15))
            .unwrap();
        assert_eq!(p.next_due, date(2027, 2, 20));
        assert_eq!(s.bill(&b.id).unwrap().next_due, date(2027, 2, 20));
    }

    #[test]
    fn a_bill_needs_an_account() {
        let (_d, s) = store();
        let mut i = input("Rent", Cycle::Monthly, date(2027, 1, 5));
        i.account = "  ".into();
        assert!(matches!(s.add_bill(i), Err(BillError::Invalid(_))));
        let ok = s
            .add_bill(input("Rent", Cycle::Monthly, date(2027, 1, 5)))
            .unwrap();
        let mut u = input("Rent", Cycle::Monthly, date(2027, 1, 5));
        u.account = String::new();
        assert!(matches!(
            s.update_bill(&ok.id, u),
            Err(BillError::Invalid(_))
        ));
    }

    #[test]
    fn month_end_does_not_drift() {
        let a = 31;
        let feb = next_due_after(Cycle::Monthly, date(2027, 1, 31), a)
            .unwrap()
            .unwrap();
        assert_eq!(feb, date(2027, 2, 28));
        let mar = next_due_after(Cycle::Monthly, feb, a).unwrap().unwrap();
        assert_eq!(mar, date(2027, 3, 31));
        let leap = next_due_after(Cycle::Monthly, date(2028, 1, 31), a)
            .unwrap()
            .unwrap();
        assert_eq!(leap, date(2028, 2, 29));
        let dec = next_due_after(Cycle::Monthly, date(2026, 12, 15), 15)
            .unwrap()
            .unwrap();
        assert_eq!(dec, date(2027, 1, 15));
    }

    #[test]
    fn yearly_and_every_n_days() {
        let y = next_due_after(Cycle::Yearly, date(2028, 2, 29), 29)
            .unwrap()
            .unwrap();
        assert_eq!(y, date(2029, 2, 28));
        let d = next_due_after(Cycle::EveryDays(28), date(2026, 12, 20), 20)
            .unwrap()
            .unwrap();
        assert_eq!(d, date(2027, 1, 17));
        assert_eq!(
            next_due_after(Cycle::Once, date(2026, 1, 1), 1).unwrap(),
            None
        );
    }

    #[test]
    fn monthly_equivalents() {
        assert_eq!(Cycle::Yearly.monthly_minor(120_000), 10_000);
        assert_eq!(Cycle::EveryDays(30).monthly_minor(100_000), 101_458);
        assert_eq!(Cycle::Once.monthly_minor(5), 0);
        assert_eq!(rupees(449_900), "\u{20B9}4,499");
        assert_eq!(rupees(12_345_050), "\u{20B9}1,23,450.50");
        assert_eq!(rupees(500), "\u{20B9}5");
    }

    #[test]
    fn mark_paid_is_idempotent_and_advances() {
        let (_d, mut s) = store();
        let b = s
            .add_bill(input("YouTube", Cycle::Monthly, date(2026, 12, 31)))
            .unwrap();
        assert_eq!(b.category, "Subscriptions");
        let today = date(2026, 12, 31);
        let p = s.mark_bill_paid(&b.id, b.next_due, today).unwrap();
        assert_eq!(
            (p.recorded, p.next_due, p.active),
            (true, date(2027, 1, 31), true)
        );
        let again = s.mark_bill_paid(&b.id, date(2026, 12, 31), today).unwrap();
        assert!(!again.recorded);
        assert_eq!(again.next_due, date(2027, 1, 31));
        let txns = s
            .list_between(date(2026, 12, 1), date(2026, 12, 31))
            .unwrap();
        assert_eq!(txns.len(), 1);
        let t = &txns[0];
        assert_eq!((t.amount_minor, t.narration.as_str()), (44_900, "YouTube"));
        assert_eq!(t.category.as_deref(), Some("Subscriptions"));
        assert_eq!(
            (t.direction, t.source, t.status),
            (Direction::Debit, Source::Manual, Status::Confirmed)
        );
        // a made-up due date is refused and records nothing
        assert!(s.mark_bill_paid(&b.id, date(2027, 5, 5), today).is_err());
    }

    #[test]
    fn repaying_after_deleting_the_payment_revives_it() {
        let (_d, mut s) = store();
        let b = s
            .add_bill(input("Rent", Cycle::Monthly, date(2026, 12, 5)))
            .unwrap();
        let today = date(2026, 12, 5);
        s.mark_bill_paid(&b.id, b.next_due, today).unwrap();
        assert!(s.delete_txn(&format!("bill-{}-2026-12-05", b.id)).unwrap());
        s.conn
            .execute(
                "UPDATE bill_item SET next_due='2026-12-05' WHERE id=?1",
                [&b.id],
            )
            .unwrap();
        let p = s.mark_bill_paid(&b.id, date(2026, 12, 5), today).unwrap();
        assert!(p.recorded);
        let txns = s
            .list_between(date(2026, 12, 1), date(2026, 12, 31))
            .unwrap();
        assert_eq!(txns.len(), 1);
        assert_eq!(s.bill(&b.id).unwrap().next_due, date(2027, 1, 5));
    }

    #[test]
    fn editing_a_clamped_bill_keeps_its_anchor_day() {
        let (_d, mut s) = store();
        let b = s
            .add_bill(input("Loan", Cycle::Monthly, date(2027, 1, 31)))
            .unwrap();
        let p = s
            .mark_bill_paid(&b.id, b.next_due, date(2027, 1, 31))
            .unwrap();
        assert_eq!(p.next_due, date(2027, 2, 28));
        let mut inp = input("Loan", Cycle::Monthly, date(2027, 2, 28));
        inp.note = Some("edited".into());
        s.update_bill(&b.id, inp).unwrap();
        let p = s
            .mark_bill_paid(&b.id, date(2027, 2, 28), date(2027, 2, 28))
            .unwrap();
        assert_eq!(p.next_due, date(2027, 3, 31));
    }

    #[test]
    fn one_time_and_end_date_close_the_bill() {
        let (_d, mut s) = store();
        let once = s
            .add_bill(input("Fee", Cycle::Once, date(2026, 12, 20)))
            .unwrap();
        let p = s
            .mark_bill_paid(&once.id, once.next_due, date(2026, 12, 20))
            .unwrap();
        assert!(!p.active);
        assert!(
            !s.mark_bill_paid(&once.id, once.next_due, date(2026, 12, 21))
                .unwrap()
                .recorded
        );

        let mut gym = input("Gym", Cycle::Monthly, date(2026, 11, 30));
        gym.end_date = Some(date(2026, 11, 30));
        let gym = s.add_bill(gym).unwrap();
        let p = s
            .mark_bill_paid(&gym.id, gym.next_due, date(2026, 11, 30))
            .unwrap();
        assert!(!p.active);
        assert_eq!(
            s.list_bills().unwrap().iter().filter(|b| b.active).count(),
            0
        );
    }

    #[test]
    fn due_window_includes_overdue_and_expiry() {
        let (_d, s) = store();
        let today = date(2026, 12, 13);
        s.add_bill(input("Late", Cycle::Monthly, date(2026, 12, 1)))
            .unwrap();
        s.add_bill(input("Soon", Cycle::Monthly, date(2026, 12, 20)))
            .unwrap();
        s.add_bill(input("Far", Cycle::Yearly, date(2027, 6, 1)))
            .unwrap();
        let mut gym = input("Gym", Cycle::Monthly, date(2027, 1, 5));
        gym.end_date = Some(date(2027, 1, 5));
        s.add_bill(gym).unwrap();
        let items = s.bill_due_items(today).unwrap();
        let titles: Vec<_> = items.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Late \u{20B9}449 (overdue)",
                "Soon \u{20B9}449",
                "Gym ends",
                "Gym \u{20B9}449"
            ]
        );
        let cards = s.bill_cards(today).unwrap();
        assert_eq!(cards[1].detail, "2 within 7 days, 1 overdue");
    }

    #[test]
    fn rejects_bad_input() {
        let (_d, s) = store();
        let mut i = input("", Cycle::Monthly, date(2026, 12, 1));
        assert!(s.add_bill(i.clone()).is_err());
        i.name = "x".into();
        i.amount_minor = 0;
        assert!(s.add_bill(i.clone()).is_err());
        i.amount_minor = 5;
        i.end_date = Some(date(2026, 11, 1));
        assert!(s.add_bill(i).is_err());
        assert!(Cycle::parse("days", 0).is_err());
    }

    #[test]
    fn rejects_future_repeat_paid_same_day() {
        let (_d, mut s) = store();
        let b = s
            .add_bill(input("Netflix", Cycle::Monthly, date(2026, 12, 15)))
            .unwrap();
        let p = s
            .mark_bill_paid(&b.id, b.next_due, date(2026, 12, 15))
            .unwrap();
        assert!(p.recorded);
        assert_eq!(p.next_due, date(2027, 1, 15));
        // Clicking Mark paid again on the same day for the next month's due date is rejected.
        assert!(
            s.mark_bill_paid(&b.id, p.next_due, date(2026, 12, 15))
                .is_err()
        );
    }
}
