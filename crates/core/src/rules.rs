//! Auto-categorising imported rows: own-account transfers first, then payee rules
//! (`money_rule`, migration 0007). Only uncategorised rows are touched.

use rusqlite::params;

use crate::ledger::LedgerError;
use crate::store::Store;

pub const TRANSFER: &str = "Transfer";
/// Days a transfer's credit may land after (or before) its debit.
const TRANSFER_DAYS: i64 = 2;
const MIN_PATTERN: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rule {
    pub pattern: String,
    pub category: String,
}

impl Store {
    pub fn rules(&self) -> Result<Vec<Rule>, LedgerError> {
        let mut stmt = self
            .conn
            .prepare("SELECT pattern, category FROM money_rule ORDER BY pattern")?;
        let rows = stmt.query_map([], |r| {
            Ok(Rule {
                pattern: r.get(0)?,
                category: r.get(1)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Save "narration containing `pattern` → `category`" and apply it to uncategorised rows.
    pub fn add_rule(&self, pattern: &str, category: &str) -> Result<usize, LedgerError> {
        let pattern = pattern.trim();
        if pattern.chars().count() < MIN_PATTERN {
            return Err(LedgerError::Bad(format!(
                "payee text must be at least {MIN_PATTERN} characters"
            )));
        }
        let category = self.canonical(category)?;
        if !self.categories()?.iter().any(|c| c.name == category) {
            return Err(LedgerError::Bad("unknown category".into()));
        }
        self.conn.execute(
            "INSERT OR REPLACE INTO money_rule (pattern, category) VALUES (?1, ?2)",
            params![pattern, category],
        )?;
        self.auto_categorise()
    }

    pub fn delete_rule(&self, pattern: &str) -> Result<bool, LedgerError> {
        Ok(self.conn.execute(
            "DELETE FROM money_rule WHERE pattern = ?1",
            [pattern.trim()],
        )? == 1)
    }

    /// Mark own-account transfers, then apply payee rules. Returns rows changed.
    pub fn auto_categorise(&self) -> Result<usize, LedgerError> {
        Ok(self.mark_transfers()? + self.apply_rules()?)
    }

    /// Uncategorised debit in one account + equal uncategorised credit in another of the
    /// owner's accounts within `TRANSFER_DAYS` → both become Transfer. Balances don't change.
    fn mark_transfers(&self) -> Result<usize, LedgerError> {
        let mut stmt = self.conn.prepare(
            "SELECT d.id, c.id FROM txn d JOIN txn c \
             ON c.amount_minor = d.amount_minor AND c.account <> d.account \
             AND abs(julianday(c.date) - julianday(d.date)) <= ?1 \
             WHERE d.deleted = 0 AND c.deleted = 0 AND d.direction = 'debit' \
             AND c.direction = 'credit' AND d.category IS NULL AND c.category IS NULL \
             AND d.account IN (SELECT name FROM money_account) \
             AND c.account IN (SELECT name FROM money_account) \
             ORDER BY d.date, d.id, abs(julianday(c.date) - julianday(d.date)), c.id",
        )?;
        let pairs = stmt
            .query_map([TRANSFER_DAYS], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut used = std::collections::HashSet::new();
        let mut n = 0;
        for (d, c) in pairs {
            // Each row pairs at most once, so two equal transfers stay two pairs.
            if used.contains(&d) || used.contains(&c) {
                continue;
            }
            for id in [&d, &c] {
                n += self.conn.execute(
                    "UPDATE txn SET category = ?2 WHERE id = ?1",
                    params![id, TRANSFER],
                )?;
            }
            used.insert(d);
            used.insert(c);
        }
        Ok(n)
    }

    fn apply_rules(&self) -> Result<usize, LedgerError> {
        // Longest pattern wins: "sbi mutual" beats a shorter rule that also matches.
        Ok(self.conn.execute(
            "UPDATE txn SET category = (SELECT r.category FROM money_rule r \
               WHERE instr(lower(txn.narration), lower(r.pattern)) > 0 \
               ORDER BY length(r.pattern) DESC LIMIT 1) \
             WHERE deleted = 0 AND category IS NULL AND EXISTS (SELECT 1 FROM money_rule r \
               WHERE instr(lower(txn.narration), lower(r.pattern)) > 0)",
            [],
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::money::{Direction, Source, Status, Txn};
    use jiff::civil::date;

    fn tx(id: &str, account: &str, day: i8, amt: i64, dir: Direction, narr: &str) -> Txn {
        Txn {
            id: id.into(),
            account: account.into(),
            date: date(2026, 12, day),
            amount_minor: amt,
            currency: "INR".into(),
            direction: dir,
            rrn: None,
            narration: narr.into(),
            category: None,
            notes: None,
            source: Source::Statement,
            status: Status::Confirmed,
            line_key: None,
        }
    }

    fn cat(s: &Store, id: &str) -> Option<String> {
        s.list_between(date(2026, 1, 1), date(2026, 12, 31))
            .unwrap()
            .into_iter()
            .find(|t| t.id == id)
            .and_then(|t| t.category)
    }

    #[test]
    fn transfers_rules_and_manual_choices() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::open(&dir.path().join("t.db")).unwrap();
        s.seed_test_accounts();
        s.upsert_many(&[
            tx("d1", "SBI", 2, 900_000, Direction::Debit, "UPI/JOHAN/KLGB"),
            tx(
                "c1",
                "Kerala Gramin Bank",
                3,
                900_000,
                Direction::Credit,
                "UPI/JOHAN/SBIN",
            ),
            tx(
                "x",
                "Bank of Baroda",
                9,
                900_000,
                Direction::Credit,
                "salary",
            ),
            tx(
                "sip",
                "SBI",
                5,
                100_000,
                Direction::Debit,
                "ACH/Groww Invest Tech",
            ),
            tx(
                "swg",
                "SBI",
                6,
                19_800,
                Direction::Debit,
                "UPI/SWIGGY LTD/x",
            ),
            tx("mine", "SBI", 6, 5_000, Direction::Debit, "UPI/SWIGGY/y"),
        ])
        .unwrap();
        s.conn
            .execute("UPDATE txn SET category='Snacks' WHERE id='mine'", [])
            .unwrap();
        s.auto_categorise().unwrap();
        assert_eq!(cat(&s, "d1").as_deref(), Some(TRANSFER));
        assert_eq!(cat(&s, "c1").as_deref(), Some(TRANSFER));
        assert_eq!(cat(&s, "x"), None, "too far apart and already paired");
        assert_eq!(cat(&s, "sip").as_deref(), Some("Investment"));
        assert_eq!(cat(&s, "swg"), None);
        assert_eq!(s.add_rule("swiggy", "Food").unwrap(), 1);
        assert_eq!(cat(&s, "swg").as_deref(), Some("Food"));
        assert_eq!(
            cat(&s, "mine").as_deref(),
            Some("Snacks"),
            "owner's choice kept"
        );
        assert!(s.add_rule("ab", "Food").is_err());
        assert!(s.add_rule("abc", "Nope").is_err());
        // Transfers are neither spend nor income; the SIP is invested.
        let m = s.month_totals(2026, 12).unwrap();
        assert_eq!(m.income_minor, 900_000);
        assert_eq!(m.spend_minor, 19_800 + 5_000);
        assert_eq!(m.invested_minor, 100_000);
    }
}
