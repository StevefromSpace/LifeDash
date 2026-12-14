//! Pots budgeting (migration 0008): money already in the accounts is split into pots, and
//! spends drain the pot their category maps to. Invariant: Σ pots + to_fill == Σ account balances.

use rusqlite::params;

use crate::ledger::LedgerError;
use crate::store::Store;

pub const BUFFER: &str = "Buffer";
pub const INVEST: &str = "Invest";
/// Unsorted spends below this go to Snacks, bigger ones to Buffer (₹200).
const SMALL_SPEND: i64 = 20_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pot {
    pub name: String,
    pub plan_minor: i64,
    /// After Buffer's automatic cover; negative only when Buffer ran dry.
    pub balance_minor: i64,
    pub spent_minor: i64,
    /// Amount Buffer covered for this pot (read-time, not stored).
    pub covered_minor: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pots {
    pub pots: Vec<Pot>,
    pub to_fill_minor: i64,
    /// Σ positive balances of spending pots (all but Invest and Buffer).
    pub safe_minor: i64,
}

const SPEND_POT: &str = "COALESCE(pc.pot, CASE WHEN t.category IS NULL THEN \
     CASE WHEN t.amount_minor < 20000 THEN 'Snacks' ELSE 'Buffer' END END)";

impl Store {
    /// Pot balances now, with spends of `month` (YYYY-MM).
    pub fn pots(&self, month: &str) -> Result<Pots, LedgerError> {
        debug_assert_eq!(SMALL_SPEND, 20_000, "keep SPEND_POT in sync");
        let sql = "SELECT p.name, p.plan_minor, \
               COALESCE((SELECT SUM(amount_minor) FROM money_pot_move WHERE to_pot = p.name), 0) \
             - COALESCE((SELECT SUM(amount_minor) FROM money_pot_move WHERE from_pot = p.name), 0) \
             - COALESCE((SELECT SUM(s.amount_minor) FROM spend s WHERE s.pot = p.name), 0), \
               COALESCE((SELECT SUM(s.amount_minor) FROM spend s WHERE s.pot = p.name AND substr(s.date, 1, 7) = ?1), 0) \
             FROM money_pot p ORDER BY p.sort";
        let with = format!(
            "WITH spend AS (SELECT t.amount_minor, t.date, {SPEND_POT} AS pot FROM txn t \
               JOIN money_account a ON t.account = a.name COLLATE NOCASE \
               LEFT JOIN money_pot_cat pc ON pc.category = t.category \
               WHERE t.deleted = 0 AND t.direction = 'debit' AND t.date >= a.opening_date) {sql}"
        );
        let mut stmt = self.conn.prepare(&with)?;
        let mut pots: Vec<Pot> = stmt
            .query_map([month], |r| {
                Ok(Pot {
                    name: r.get(0)?,
                    plan_minor: r.get(1)?,
                    balance_minor: r.get(2)?,
                    spent_minor: r.get(3)?,
                    covered_minor: 0,
                })
            })?
            .collect::<Result<_, _>>()?;
        let in_pots: i64 = pots.iter().map(|p| p.balance_minor).sum();
        let total: i64 = self.accounts()?.iter().map(|a| a.balance_minor).sum();
        cover_from_buffer(&mut pots);
        let safe_minor = pots
            .iter()
            .filter(|p| p.name != INVEST && p.name != BUFFER)
            .map(|p| p.balance_minor.max(0))
            .sum();
        Ok(Pots {
            pots,
            to_fill_minor: total - in_pots,
            safe_minor,
        })
    }

    /// Fill pots from "to fill" money; each amount also becomes that pot's plan for next time.
    pub fn fill_pots(&self, items: &[(String, i64)], date: &str) -> Result<(), LedgerError> {
        let total: i64 = items.iter().map(|(_, a)| *a).sum();
        if items.iter().any(|(_, a)| *a < 0) {
            return Err(LedgerError::Bad("amounts can't be negative".into()));
        }
        if total > self.pots(&date[..7])?.to_fill_minor {
            return Err(LedgerError::Bad(
                "that's more than the money you have to fill".into(),
            ));
        }
        let tx = self.conn.unchecked_transaction()?;
        for (pot, amount) in items {
            let pot = self.pot_name(pot)?;
            tx.execute(
                "UPDATE money_pot SET plan_minor = ?1 WHERE name = ?2",
                params![amount, pot],
            )?;
            if *amount > 0 {
                tx.execute(
                    "INSERT INTO money_pot_move (date, to_pot, amount_minor, kind) VALUES (?1, ?2, ?3, 'fill')",
                    params![date, pot, amount],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Move money between pots. `None` = the "to fill" pool. Kind: cover, sweep or move.
    pub fn move_pot(
        &self,
        from: Option<&str>,
        to: Option<&str>,
        amount: i64,
        kind: &str,
        date: &str,
    ) -> Result<(), LedgerError> {
        if amount <= 0 {
            return Err(LedgerError::Bad("amount must be more than 0".into()));
        }
        if !matches!(kind, "cover" | "sweep" | "move") {
            return Err(LedgerError::Bad("kind must be cover, sweep or move".into()));
        }
        let view = self.pots(&date[..7])?;
        let from = from.map(|f| self.pot_name(f)).transpose()?;
        let to = to.map(|t| self.pot_name(t)).transpose()?;
        if from == to {
            return Err(LedgerError::Bad("pick two different pots".into()));
        }
        let have = match &from {
            Some(f) => view
                .pots
                .iter()
                .find(|p| &p.name == f)
                .map_or(0, |p| p.balance_minor),
            None => view.to_fill_minor,
        };
        if amount > have {
            return Err(LedgerError::Bad("not enough money in that pot".into()));
        }
        self.conn.execute(
            "INSERT INTO money_pot_move (date, from_pot, to_pot, amount_minor, kind) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![date, from, to, amount, kind],
        )?;
        Ok(())
    }

    fn pot_name(&self, name: &str) -> Result<String, LedgerError> {
        use rusqlite::OptionalExtension;
        self.conn
            .query_row(
                "SELECT name FROM money_pot WHERE name = ?1",
                [name.trim()],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| LedgerError::Bad(format!("no pot called {name}")))
    }
}

/// Buffer pays for overspent spending pots as far as it can.
fn cover_from_buffer(pots: &mut [Pot]) {
    let Some(bi) = pots.iter().position(|p| p.name == BUFFER) else {
        return;
    };
    for i in 0..pots.len() {
        if i == bi || pots[i].name == INVEST || pots[i].balance_minor >= 0 {
            continue;
        }
        let c = (-pots[i].balance_minor).min(pots[bi].balance_minor.max(0));
        pots[i].balance_minor += c;
        pots[i].covered_minor = c;
        pots[bi].balance_minor -= c;
    }
}

#[cfg(test)]
mod tests {
    use crate::money::{Direction, Source, Status, Txn};
    use crate::store::Store;

    fn spend(id: &str, amount: i64, cat: Option<&str>) -> Txn {
        Txn {
            id: id.into(),
            account: "SBI".into(),
            date: "2027-01-05".parse().unwrap(),
            amount_minor: amount,
            currency: "INR".into(),
            direction: Direction::Debit,
            rrn: None,
            narration: id.into(),
            category: cat.map(Into::into),
            notes: None,
            source: Source::Statement,
            status: Status::Confirmed,
            line_key: None,
        }
    }

    #[test]
    fn fill_spend_cover_and_invariant() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::open(&dir.path().join("t.db"), "pw").unwrap();
        s.set_opening("SBI", 1_000_000, "2027-01-01".parse().unwrap())
            .unwrap();
        let p = s.pots("2027-01").unwrap();
        assert_eq!(p.to_fill_minor, 1_000_000);

        s.fill_pots(
            &[("Food".into(), 300_000), ("Buffer".into(), 100_000)],
            "2027-01-02",
        )
        .unwrap();
        assert!(
            s.fill_pots(&[("Food".into(), 700_000)], "2027-01-02")
                .is_err()
        );

        // Food overspent by ₹500 → Buffer covers; small unsorted spend → Snacks (goes red).
        s.upsert_many(&[spend("a", 350_000, Some("Food")), spend("b", 5_000, None)])
            .unwrap();
        let p = s.pots("2027-01").unwrap();
        let get = |n: &str| p.pots.iter().find(|x| x.name == n).unwrap().clone();
        assert_eq!(get("Food").balance_minor, 0);
        assert_eq!(get("Food").covered_minor, 50_000);
        assert_eq!(get("Food").spent_minor, 350_000);
        assert_eq!(get("Snacks").balance_minor, 0);
        assert_eq!(get("Buffer").balance_minor, 45_000);
        assert_eq!(p.to_fill_minor, 600_000);
        let sum: i64 = p.pots.iter().map(|x| x.balance_minor).sum::<i64>() + p.to_fill_minor;
        assert_eq!(sum, 1_000_000 - 355_000, "pots + to fill == bank balance");

        s.move_pot(Some("Buffer"), Some("Snacks"), 10_000, "move", "2027-01-06")
            .unwrap();
        assert!(
            s.move_pot(Some("Snacks"), None, 99_000_000, "sweep", "2027-01-06")
                .is_err()
        );
    }
}
