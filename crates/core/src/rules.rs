//! Auto-categorising imported rows: own-account transfers first, then payee rules
//! (`money_rule`, migration 0007). Only uncategorised rows are touched.

use rusqlite::params;

use crate::ledger::LedgerError;
use crate::store::Store;

pub const TRANSFER: &str = "Transfer";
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

    /// Apply payee rules to uncategorised rows. Returns rows changed. Own-account moves are
    /// recorded as explicit transfers, never guessed from equal amounts (that hid real money).
    pub fn auto_categorise(&self) -> Result<usize, LedgerError> {
        self.apply_rules()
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
        // Equal amounts across own accounts are never guessed to be a transfer.
        assert_eq!(cat(&s, "d1"), None);
        assert_eq!(cat(&s, "c1"), None);
        assert_eq!(cat(&s, "x"), None);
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
        // Unpaired equal amounts count as real spend/income; the SIP is invested.
        let m = s.month_totals(2026, 12).unwrap();
        assert_eq!(m.income_minor, 1_800_000);
        assert_eq!(m.spend_minor, 900_000 + 19_800 + 5_000);
        assert_eq!(m.invested_minor, 100_000);
    }
}
