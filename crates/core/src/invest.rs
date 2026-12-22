//! Investments: holdings, contributions (mirrored into `txn`), manual values, plan reminders.
//! Money is paise (i64); units are milli-units (thousandths) as i64. No floats anywhere.

use std::collections::HashMap;

use jiff::{ToSpan, civil::Date};
use rusqlite::{Connection, OptionalExtension, params};

use crate::invest_nav::revalue;
use crate::store::{Store, StoreError};

pub const KINDS: &[&str] = &["mutual_fund", "stock", "fd", "rd", "gold", "other"];
pub const STATUSES: &[&str] = &["active", "paused", "stopped"];
/// Days ahead in which upcoming SIP dates / plan reminders show up in the summary.
const SIP_WINDOW_DAYS: i32 = 35;
const PLAN_WINDOW_DAYS: i32 = 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Holding {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub note: String,
    pub sip_minor: i64,
    pub sip_day: u8,
    pub status: String,
    pub account: String,
    /// AMFI scheme code when linked to a daily NAV, else empty.
    pub amfi_code: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contribution {
    pub id: String,
    pub holding_id: String,
    pub date: Date,
    pub amount_minor: i64,
    pub units_milli: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub id: String,
    pub holding_id: String,
    pub holding_name: String,
    pub date: Date,
    pub note: String,
    pub done: bool,
}

/// One holding with its totals. `value` is the latest manual (date, paise) if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Position {
    pub holding: Holding,
    pub invested_minor: i64,
    pub units_milli: i64,
    /// Some contribution has no units, so a linked fund can't be valued from then on.
    pub units_missing: bool,
    pub value: Option<(Date, i64)>,
    /// Contributions dated on or before the value's date: the baseline the value is compared with,
    /// so a SIP paid after the value was entered doesn't show up as a loss.
    pub invested_at_value_minor: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Totals {
    pub invested_minor: i64,
    /// Invested amount (up to each value's date) of only those holdings that have a value entry: the gain baseline.
    pub valued_invested_minor: i64,
    pub value_minor: i64,
    pub gain_minor: i64,
    /// Gain in basis points of `valued_invested_minor` (1234 = 12.34%); None when no baseline.
    pub gain_bp: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Due {
    pub date: Date,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    /// (title, value, detail)
    pub cards: Vec<(String, String, String)>,
    pub due: Vec<Due>,
}

/// Deterministic id of the `txn` row mirroring a contribution.
pub fn txn_id(contribution_id: &str) -> String {
    format!("invest:{contribution_id}")
}

pub fn gain_bp(gain: i64, base: i64) -> Option<i64> {
    // i128 so a huge portfolio can't overflow the x10000 step.
    (base > 0).then(|| (i128::from(gain) * 10_000 / i128::from(base)) as i64)
}

/// "₹1,000" / "₹1,000.50" (Indian grouping is the UI's job; this is for server-made text).
pub fn fmt_rupees(minor: i64) -> String {
    let (r, p) = (minor / 100, (minor % 100).abs());
    if p == 0 {
        format!("\u{20B9}{r}")
    } else {
        format!("\u{20B9}{r}.{p:02}")
    }
}

fn read_holding(r: &rusqlite::Row) -> rusqlite::Result<Holding> {
    Ok(Holding {
        id: r.get(0)?,
        name: r.get(1)?,
        kind: r.get(2)?,
        note: r.get(3)?,
        sip_minor: r.get(4)?,
        sip_day: r.get::<_, i64>(5)?.clamp(1, 31) as u8,
        status: r.get(6)?,
        account: r.get(7)?,
        amfi_code: r.get(8)?,
    })
}

const HOLDING_COLS: &str = "id, name, kind, note, sip_minor, sip_day, status, account, amfi_code";

fn parse_date(s: String) -> Result<Date, StoreError> {
    s.parse::<Date>()
        .map_err(|_| StoreError::Corrupt(format!("date {s}")))
}

fn get_holding(conn: &Connection, id: &str) -> Result<Option<Holding>, StoreError> {
    Ok(conn
        .query_row(
            &format!("SELECT {HOLDING_COLS} FROM invest_holding WHERE id=?1 AND deleted=0"),
            [id],
            read_holding,
        )
        .optional()?)
}

/// Insert a contribution and its mirrored debit txn. Caller owns the transaction.
fn insert_contribution(
    conn: &Connection,
    h: &Holding,
    date: Date,
    amount_minor: i64,
    units_milli: Option<i64>,
    sip_month: Option<&str>,
) -> Result<String, StoreError> {
    let id = uuid::Uuid::now_v7().to_string();
    conn.execute(
        "INSERT INTO invest_contrib (id, holding_id, date, amount_minor, units_milli, sip_month) \
         VALUES (?1,?2,?3,?4,?5,?6)",
        params![
            id,
            h.id,
            date.to_string(),
            amount_minor,
            units_milli,
            sip_month
        ],
    )?;
    let account = if h.account.is_empty() {
        "manual"
    } else {
        &h.account
    };
    conn.execute(
        "INSERT INTO txn (id, account, date, amount_minor, currency, direction, source, status, \
         narration, category) VALUES (?1,?2,?3,?4,'INR','debit','manual','confirmed',?5,'Investment')",
        params![txn_id(&id), account, date.to_string(), amount_minor, h.name],
    )?;
    revalue(conn, &h.id)?;
    Ok(id)
}

/// Date of the SIP in `date`'s month (day clamped to the month length).
fn sip_date_in_month(year: i16, month: i8, day: u8) -> Option<Date> {
    let first = Date::new(year, month, 1).ok()?;
    Date::new(year, month, (day as i8).min(first.days_in_month())).ok()
}

impl Store {
    pub fn add_holding(&self, h: &Holding) -> Result<String, StoreError> {
        let id = uuid::Uuid::now_v7().to_string();
        self.conn.execute(
            &format!(
                "INSERT INTO invest_holding ({HOLDING_COLS}) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)"
            ),
            params![
                id,
                h.name,
                h.kind,
                h.note,
                h.sip_minor,
                h.sip_day,
                h.status,
                h.account,
                h.amfi_code
            ],
        )?;
        Ok(id)
    }

    /// Replace all editable fields. False if no such holding.
    pub fn update_holding(&self, h: &Holding) -> Result<bool, StoreError> {
        Ok(self.conn.execute(
            "UPDATE invest_holding SET name=?2, kind=?3, note=?4, sip_minor=?5, sip_day=?6, \
             status=?7, account=?8, amfi_code=?9 WHERE id=?1 AND deleted=0",
            params![
                h.id,
                h.name,
                h.kind,
                h.note,
                h.sip_minor,
                h.sip_day,
                h.status,
                h.account,
                h.amfi_code
            ],
        )? == 1)
    }

    /// Soft-delete a holding with its contributions, values, plans and the mirrored txns,
    /// atomically. False if not found.
    pub fn delete_holding(&mut self, id: &str) -> Result<bool, StoreError> {
        let tx = self.conn.transaction()?;
        let n = tx.execute(
            "UPDATE invest_holding SET deleted=1 WHERE id=?1 AND deleted=0",
            [id],
        )?;
        if n == 1 {
            tx.execute(
                "UPDATE txn SET deleted=1 WHERE id IN \
                 (SELECT 'invest:' || id FROM invest_contrib WHERE holding_id=?1)",
                [id],
            )?;
            for table in ["invest_contrib", "invest_value", "invest_plan"] {
                tx.execute(
                    &format!("UPDATE {table} SET deleted=1 WHERE holding_id=?1"),
                    [id],
                )?;
            }
        }
        tx.commit()?;
        Ok(n == 1)
    }

    pub fn list_holdings(&self) -> Result<Vec<Holding>, StoreError> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {HOLDING_COLS} FROM invest_holding WHERE deleted=0 ORDER BY name, id"
        ))?;
        let rows = stmt.query_map([], read_holding)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Log a contribution and mirror it into `txn` atomically. None if the holding is unknown.
    pub fn add_contribution(
        &mut self,
        holding_id: &str,
        date: Date,
        amount_minor: i64,
        units_milli: Option<i64>,
    ) -> Result<Option<String>, StoreError> {
        let tx = self.conn.transaction()?;
        let Some(h) = get_holding(&tx, holding_id)? else {
            return Ok(None);
        };
        let id = insert_contribution(&tx, &h, date, amount_minor, units_milli, None)?;
        tx.commit()?;
        Ok(Some(id))
    }

    /// Soft-delete a contribution and its mirrored txn atomically. False if not found.
    pub fn delete_contribution(&mut self, id: &str) -> Result<bool, StoreError> {
        let tx = self.conn.transaction()?;
        let n = tx.execute(
            "UPDATE invest_contrib SET deleted=1 WHERE id=?1 AND deleted=0",
            [id],
        )?;
        if n == 1 {
            tx.execute("UPDATE txn SET deleted=1 WHERE id=?1", [txn_id(id)])?;
            let holding: String = tx.query_row(
                "SELECT holding_id FROM invest_contrib WHERE id=?1",
                [id],
                |r| r.get(0),
            )?;
            revalue(&tx, &holding)?;
        }
        tx.commit()?;
        Ok(n == 1)
    }

    pub fn list_contributions(&self, holding_id: &str) -> Result<Vec<Contribution>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, holding_id, date, amount_minor, units_milli FROM invest_contrib \
             WHERE holding_id=?1 AND deleted=0 ORDER BY date DESC, id DESC",
        )?;
        let rows = stmt.query_map([holding_id], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get::<_, String>(2)?,
                r.get(3)?,
                r.get(4)?,
            ))
        })?;
        rows.map(|r| {
            let (id, holding_id, d, amount_minor, units_milli) = r?;
            Ok(Contribution {
                id,
                holding_id,
                date: parse_date(d)?,
                amount_minor,
                units_milli,
            })
        })
        .collect()
    }

    /// For every active SIP fund without a SIP contribution in `today`'s month, record one on
    /// its SIP day (clamped to month length). Returns how many were added; re-running adds 0.
    /// A SIP the owner deleted stays deleted: any row for the month, even a deleted one, counts.
    pub fn record_month_sips(&mut self, today: Date) -> Result<usize, StoreError> {
        let month = format!("{:04}-{:02}", today.year(), today.month());
        let funds = self.list_holdings()?;
        let tx = self.conn.transaction()?;
        let mut added = 0;
        for h in funds
            .iter()
            .filter(|h| h.status == "active" && h.sip_minor > 0)
        {
            let done: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM invest_contrib WHERE holding_id=?1 AND sip_month=?2)",
                params![h.id, month],
                |r| r.get(0),
            )?;
            if done {
                continue;
            }
            let date = sip_date_in_month(today.year(), today.month(), h.sip_day).unwrap_or(today);
            if date > today {
                continue; // not due yet: recorded on its day, never in the future
            }
            insert_contribution(&tx, h, date, h.sip_minor, None, Some(&month))?;
            added += 1;
        }
        tx.commit()?;
        Ok(added)
    }

    pub fn add_value(
        &self,
        holding_id: &str,
        date: Date,
        value_minor: i64,
    ) -> Result<Option<String>, StoreError> {
        if get_holding(&self.conn, holding_id)?.is_none() {
            return Ok(None);
        }
        let id = uuid::Uuid::now_v7().to_string();
        self.conn.execute(
            "INSERT INTO invest_value (id, holding_id, date, value_minor) VALUES (?1,?2,?3,?4)",
            params![id, holding_id, date.to_string(), value_minor],
        )?;
        Ok(Some(id))
    }

    pub fn add_plan(
        &self,
        holding_id: &str,
        date: Date,
        note: &str,
    ) -> Result<Option<String>, StoreError> {
        if get_holding(&self.conn, holding_id)?.is_none() {
            return Ok(None);
        }
        let id = uuid::Uuid::now_v7().to_string();
        self.conn.execute(
            "INSERT INTO invest_plan (id, holding_id, date, note) VALUES (?1,?2,?3,?4)",
            params![id, holding_id, date.to_string(), note],
        )?;
        Ok(Some(id))
    }

    pub fn set_plan_done(&self, id: &str, done: bool) -> Result<bool, StoreError> {
        Ok(self.conn.execute(
            "UPDATE invest_plan SET done=?2 WHERE id=?1 AND deleted=0",
            params![id, done],
        )? == 1)
    }

    pub fn delete_plan(&self, id: &str) -> Result<bool, StoreError> {
        Ok(self.conn.execute(
            "UPDATE invest_plan SET deleted=1 WHERE id=?1 AND deleted=0",
            [id],
        )? == 1)
    }

    /// Plans of live holdings, soonest first (done ones last).
    pub fn list_plans(&self) -> Result<Vec<Plan>, StoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT p.id, p.holding_id, h.name, p.date, p.note, p.done FROM invest_plan p \
             JOIN invest_holding h ON h.id = p.holding_id \
             WHERE p.deleted=0 AND h.deleted=0 ORDER BY p.done, p.date, p.id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get::<_, String>(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })?;
        rows.map(|r| {
            let (id, holding_id, holding_name, d, note, done) = r?;
            Ok(Plan {
                id,
                holding_id,
                holding_name,
                date: parse_date(d)?,
                note,
                done,
            })
        })
        .collect()
    }

    /// Every holding with invested total, units and latest value.
    pub fn positions(&self) -> Result<Vec<Position>, StoreError> {
        let mut sums: HashMap<String, (i64, i64, bool)> = HashMap::new();
        let mut stmt = self.conn.prepare(
            "SELECT holding_id, SUM(amount_minor), SUM(COALESCE(units_milli,0)), \
             COUNT(units_milli) < COUNT(*) FROM invest_contrib \
             WHERE deleted=0 GROUP BY holding_id",
        )?;
        for r in stmt.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?))))? {
            let (k, v) = r?;
            sums.insert(k, v);
        }
        // Latest by date; a later-entered row wins a same-day tie (UUID v7 ids sort by time).
        let mut latest: HashMap<String, (Date, i64)> = HashMap::new();
        let mut stmt = self.conn.prepare(
            "SELECT holding_id, date, value_minor FROM invest_value WHERE deleted=0 ORDER BY date, id",
        )?;
        for r in stmt.query_map([], |r| Ok((r.get(0)?, r.get::<_, String>(1)?, r.get(2)?)))? {
            let (k, d, v) = r?;
            latest.insert(k, (parse_date(d)?, v));
        }
        let mut by_date: HashMap<String, Vec<(String, i64)>> = HashMap::new();
        let mut stmt = self
            .conn
            .prepare("SELECT holding_id, date, amount_minor FROM invest_contrib WHERE deleted=0")?;
        for r in stmt.query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))? {
            let (k, v): (String, (String, i64)) = r?;
            by_date.entry(k).or_default().push(v);
        }
        Ok(self
            .list_holdings()?
            .into_iter()
            .map(|h| {
                let (invested_minor, units_milli, units_missing) =
                    sums.get(&h.id).copied().unwrap_or((0, 0, false));
                let value = latest.get(&h.id).copied();
                let invested_at_value_minor = value.map_or(0, |(vd, _)| {
                    let cutoff = vd.to_string(); // ISO dates compare correctly as text
                    by_date.get(&h.id).map_or(0, |v| {
                        v.iter().filter(|(d, _)| *d <= cutoff).map(|(_, a)| a).sum()
                    })
                });
                Position {
                    holding: h,
                    invested_minor,
                    units_milli,
                    units_missing,
                    value,
                    invested_at_value_minor,
                }
            })
            .collect())
    }

    pub fn totals(&self) -> Result<Totals, StoreError> {
        Ok(totals_of(&self.positions()?))
    }

    /// Dashboard cards plus due items: SIP dates in the next 35 days, plan reminders in the next
    /// 60 days (overdue ones included, done ones not).
    pub fn invest_summary(&self, today: Date) -> Result<Summary, StoreError> {
        let positions = self.positions()?;
        let t = totals_of(&positions);
        let sips: Vec<&Holding> = positions
            .iter()
            .map(|p| &p.holding)
            .filter(|h| h.status == "active" && h.sip_minor > 0)
            .collect();
        let monthly: i64 = sips.iter().map(|h| h.sip_minor).sum();

        let mut cards = vec![(
            "Invested".to_string(),
            fmt_rupees(t.invested_minor),
            format!(
                "{} active SIP(s), {}/month",
                sips.len(),
                fmt_rupees(monthly)
            ),
        )];
        if t.valued_invested_minor > 0 || t.value_minor > 0 {
            let sign = if t.gain_minor < 0 { "-" } else { "+" };
            let pct = t.gain_bp.map_or(String::new(), |bp| {
                format!(" ({sign}{}.{:02}%)", bp.abs() / 100, bp.abs() % 100)
            });
            cards.push((
                "Value".into(),
                fmt_rupees(t.value_minor),
                format!("{sign}{}{pct}", fmt_rupees(t.gain_minor.abs())),
            ));
        }

        let mut due = Vec::new();
        let end = today.checked_add(SIP_WINDOW_DAYS.days()).unwrap_or(today);
        let mut m = today.first_of_month();
        while m <= end {
            for h in &sips {
                if let Some(d) = sip_date_in_month(m.year(), m.month(), h.sip_day)
                    && d >= today
                    && d <= end
                {
                    due.push(Due {
                        date: d,
                        title: format!("SIP {} {}", fmt_rupees(h.sip_minor), h.name),
                    });
                }
            }
            m = m
                .checked_add(1.month())
                .unwrap_or(end.checked_add(1.day()).unwrap_or(end));
            if m == end {
                break;
            }
        }
        let plan_end = today.checked_add(PLAN_WINDOW_DAYS.days()).unwrap_or(today);
        for p in self
            .list_plans()?
            .into_iter()
            .filter(|p| !p.done && p.date <= plan_end)
        {
            due.push(Due {
                date: p.date,
                title: format!("{}: {}", p.holding_name, p.note),
            });
        }
        due.sort_by(|a, b| a.date.cmp(&b.date).then_with(|| a.title.cmp(&b.title)));
        Ok(Summary { cards, due })
    }
}

fn totals_of(positions: &[Position]) -> Totals {
    let invested_minor = positions.iter().map(|p| p.invested_minor).sum();
    let valued: Vec<_> = positions.iter().filter(|p| p.value.is_some()).collect();
    let valued_invested_minor: i64 = valued.iter().map(|p| p.invested_at_value_minor).sum();
    let value_minor: i64 = valued.iter().filter_map(|p| p.value.map(|v| v.1)).sum();
    let gain_minor = value_minor - valued_invested_minor;
    Totals {
        invested_minor,
        valued_invested_minor,
        value_minor,
        gain_minor,
        gain_bp: gain_bp(gain_minor, valued_invested_minor),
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

    fn fund(name: &str, sip: i64, day: u8, status: &str) -> Holding {
        Holding {
            id: String::new(),
            name: name.into(),
            kind: "mutual_fund".into(),
            note: String::new(),
            sip_minor: sip,
            sip_day: day,
            status: status.into(),
            account: "SBI".into(),
            amfi_code: String::new(),
        }
    }

    fn live_txns(s: &Store) -> Vec<crate::money::Txn> {
        s.list_between(date(2000, 1, 1), date(2100, 1, 1)).unwrap()
    }

    #[test]
    fn deleting_a_holding_removes_it_its_history_and_money_entries() {
        let (_d, mut s) = store();
        let h = s
            .add_holding(&fund("HDFC Mid Cap", 100_000, 5, "active"))
            .unwrap();
        let keep = s.add_holding(&fund("Nifty 50", 0, 1, "active")).unwrap();
        s.add_contribution(&h, date(2026, 12, 5), 100_000, None)
            .unwrap();
        s.add_contribution(&keep, date(2026, 12, 6), 50_000, None)
            .unwrap();
        s.add_value(&h, date(2026, 12, 7), 120_000).unwrap();

        assert!(s.delete_holding(&h).unwrap());
        assert!(!s.delete_holding(&h).unwrap());
        assert!(!s.delete_holding("nope").unwrap());
        let ids: Vec<_> = s
            .list_holdings()
            .unwrap()
            .into_iter()
            .map(|x| x.id)
            .collect();
        assert_eq!(ids, vec![keep.clone()]);
        assert_eq!(live_txns(&s).len(), 1);
        assert_eq!(s.totals().unwrap().invested_minor, 50_000);
        // a deleted fund is not revived by the monthly SIP run
        assert_eq!(s.record_month_sips(date(2026, 12, 28)).unwrap(), 0);
    }

    #[test]
    fn contribution_creates_and_removes_txn_atomically() {
        let (_d, mut s) = store();
        let h = s
            .add_holding(&fund("HDFC Mid Cap", 100_000, 5, "active"))
            .unwrap();
        let c = s
            .add_contribution(&h, date(2026, 12, 5), 100_000, Some(1_234))
            .unwrap()
            .unwrap();
        let txns = live_txns(&s);
        assert_eq!(txns.len(), 1);
        assert_eq!(txns[0].id, txn_id(&c));
        assert_eq!(txns[0].amount_minor, 100_000);
        assert_eq!(txns[0].category.as_deref(), Some("Investment"));
        assert_eq!(txns[0].narration, "HDFC Mid Cap");
        assert_eq!(txns[0].account, "SBI");
        assert_eq!(s.positions().unwrap()[0].units_milli, 1_234);

        assert!(s.delete_contribution(&c).unwrap());
        assert!(!s.delete_contribution(&c).unwrap());
        assert!(live_txns(&s).is_empty());
        assert!(s.list_contributions(&h).unwrap().is_empty());
        // unknown holding adds nothing
        assert!(
            s.add_contribution("nope", date(2026, 12, 5), 1, None)
                .unwrap()
                .is_none()
        );
        assert!(live_txns(&s).is_empty());
    }

    #[test]
    fn monthly_sips_are_idempotent_and_skip_inactive() {
        let (_d, mut s) = store();
        let a = s.add_holding(&fund("A", 100_000, 31, "active")).unwrap();
        s.add_holding(&fund("B", 50_000, 5, "paused")).unwrap();
        s.add_holding(&fund("C", 0, 5, "active")).unwrap();
        assert_eq!(s.record_month_sips(date(2026, 2, 28)).unwrap(), 1);
        assert_eq!(s.record_month_sips(date(2026, 2, 28)).unwrap(), 0);
        let cs = s.list_contributions(&a).unwrap();
        assert_eq!(cs[0].date, date(2026, 2, 28)); // day 31 clamped
        assert_eq!(s.record_month_sips(date(2026, 3, 31)).unwrap(), 1);
        // a SIP the owner deleted stays deleted: Record SIPs must not bring it back
        s.delete_contribution(&s.list_contributions(&a).unwrap()[0].id.clone())
            .unwrap();
        assert_eq!(s.record_month_sips(date(2026, 3, 31)).unwrap(), 0);
        assert_eq!(live_txns(&s).len(), 1);
    }

    #[test]
    fn sips_are_not_recorded_before_their_day() {
        let (_d, mut s) = store();
        s.add_holding(&fund("A", 100_000, 25, "active")).unwrap();
        assert_eq!(s.record_month_sips(date(2026, 12, 5)).unwrap(), 0);
        assert_eq!(live_txns(&s).len(), 0);
        assert_eq!(s.record_month_sips(date(2026, 12, 25)).unwrap(), 1);
    }

    #[test]
    fn later_sip_does_not_count_against_an_earlier_value() {
        let (_d, mut s) = store();
        let a = s.add_holding(&fund("A", 0, 1, "active")).unwrap();
        s.add_contribution(&a, date(2026, 11, 1), 1_000_000, None)
            .unwrap();
        s.add_value(&a, date(2026, 12, 1), 1_000_000).unwrap();
        s.add_contribution(&a, date(2026, 12, 15), 500_000, None)
            .unwrap();
        let t = s.totals().unwrap();
        assert_eq!(t.invested_minor, 1_500_000);
        assert_eq!((t.valued_invested_minor, t.gain_minor), (1_000_000, 0));
    }

    #[test]
    fn value_and_gain_use_integers_on_valued_funds_only() {
        let (_d, mut s) = store();
        let a = s.add_holding(&fund("A", 0, 1, "active")).unwrap();
        let b = s.add_holding(&fund("B", 0, 1, "active")).unwrap();
        s.add_contribution(&a, date(2026, 1, 1), 300_000, None)
            .unwrap();
        s.add_contribution(&a, date(2026, 2, 1), 300_000, None)
            .unwrap();
        s.add_contribution(&b, date(2026, 1, 1), 999_999, None)
            .unwrap(); // no value yet
        s.add_value(&a, date(2026, 3, 1), 500_000).unwrap();
        s.add_value(&a, date(2026, 4, 1), 650_000).unwrap();
        s.add_value(&a, date(2026, 3, 15), 1).unwrap(); // older date never wins
        let t = s.totals().unwrap();
        assert_eq!(t.invested_minor, 1_599_999);
        assert_eq!(t.valued_invested_minor, 600_000);
        assert_eq!(t.gain_minor, 50_000);
        assert_eq!(t.gain_bp, Some(833)); // 8.33%, truncated
        assert_eq!(gain_bp(-1, 0), None);
        assert!(s.add_value("nope", date(2026, 1, 1), 1).unwrap().is_none());
    }

    #[test]
    fn summary_due_window() {
        let (_d, s) = store();
        let a = s.add_holding(&fund("A", 100_000, 10, "active")).unwrap();
        s.add_holding(&fund("Stopped", 100_000, 10, "stopped"))
            .unwrap();
        let today = date(2026, 12, 13);
        s.add_plan(&a, date(2026, 12, 1), "overdue").unwrap(); // overdue: shown
        let soon = s
            .add_plan(&a, date(2027, 2, 11), "in window")
            .unwrap()
            .unwrap(); // day 60: shown
        s.add_plan(&a, date(2027, 2, 12), "too far").unwrap();
        let done = s
            .add_plan(&a, date(2026, 12, 20), "done one")
            .unwrap()
            .unwrap();
        s.set_plan_done(&done, true).unwrap();
        let due = s.invest_summary(today).unwrap().due;
        let titles: Vec<_> = due
            .iter()
            .map(|d| (d.date.to_string(), d.title.clone()))
            .collect();
        assert_eq!(
            titles,
            vec![
                ("2026-12-01".into(), "A: overdue".into()),
                ("2027-01-10".into(), "SIP \u{20B9}1000 A".into()),
                ("2027-02-11".into(), "A: in window".into()),
            ]
        );
        // Dec 10 already passed, Jan 10 is day 28 (in), Feb 10 is day 59 (out of 35)
        s.delete_plan(&soon).unwrap();
        assert_eq!(s.invest_summary(today).unwrap().due.len(), 2);
    }

    #[test]
    fn summary_cards_show_gain() {
        let (_d, mut s) = store();
        let a = s.add_holding(&fund("A", 50_000, 1, "active")).unwrap();
        s.add_contribution(&a, date(2026, 1, 1), 200_000, None)
            .unwrap();
        assert_eq!(s.invest_summary(date(2026, 1, 1)).unwrap().cards.len(), 1);
        s.add_value(&a, date(2026, 2, 1), 150_000).unwrap();
        let cards = s.invest_summary(date(2026, 2, 1)).unwrap().cards;
        assert_eq!(cards[1].1, "\u{20B9}1500");
        assert_eq!(cards[1].2, "-\u{20B9}500 (-25.00%)");
    }
}
