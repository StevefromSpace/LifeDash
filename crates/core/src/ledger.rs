//! Money extensions: categories + aliases, accounts and transfers, income sources, monthly
//! budgets and the monthly/yearly summary. Tables are `money_*` (migration 0002); transactions
//! themselves stay in `txn`. Transfers live in their own table, so they are never spend/income.

use std::collections::HashMap;

use jiff::civil::Date;
use rusqlite::{OptionalExtension, params};

use crate::entry;
use crate::money::{Direction, Source, Status, Txn};
use crate::store::{Store, StoreError};

pub const INCOME: &str = "Income";
const TRANSFER: &str = "Transfer";
const TRANSFER_MSG: &str = "use the Transfer form to move money between your own accounts";
pub const INVESTMENT: &str = "Investment";
pub const SIDE_INCOME: &str = "Side income";
pub const INCOME_SOURCES: [&str; 5] = ["Family", "Allowance", SIDE_INCOME, "Refund", "Other"];
pub const ACCOUNT_KINDS: [&str; 3] = ["bank", "cash", "wallet"];
/// Longest note accepted on a quick entry, in characters.
const MAX_NOTE: usize = 500;
const MAX_NAME: usize = 40;

#[derive(Debug, thiserror::Error)]
pub enum LedgerError {
    /// The caller sent something unusable; message is safe to show the owner.
    #[error("{0}")]
    Bad(String),
    #[error("not found")]
    NotFound,
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl From<rusqlite::Error> for LedgerError {
    fn from(e: rusqlite::Error) -> Self {
        StoreError::Db(e).into()
    }
}

fn bad<T>(msg: impl Into<String>) -> Result<T, LedgerError> {
    Err(LedgerError::Bad(msg.into()))
}

fn clean_name(s: &str, what: &str) -> Result<String, LedgerError> {
    let s = s.trim();
    if s.is_empty() || s.chars().count() > MAX_NAME {
        return bad(format!("{what} must be 1-{MAX_NAME} characters"));
    }
    Ok(s.to_string())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Category {
    pub name: String,
    pub aliases: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub name: String,
    pub kind: String,
    pub opening_minor: i64,
    pub opening_date: String,
    pub balance_minor: i64,
    pub is_savings: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transfer {
    pub id: String,
    pub date: String,
    pub from: String,
    pub to: String,
    pub amount_minor: i64,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetRow {
    pub category: String,
    pub budget_minor: i64,
    pub spent_minor: i64,
}

/// Income, spend (excluding Investment and transfers) and investments of one month.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Totals {
    pub income_minor: i64,
    /// Part of income whose source is "Side income".
    pub own_minor: i64,
    pub spend_minor: i64,
    pub invested_minor: i64,
}

impl Totals {
    /// Left over = income - spend - invested. NOT "saved": it is money still sitting in the
    /// accounts, nothing was set aside. See docs/NUMBERS.md.
    pub fn left_over_minor(&self) -> i64 {
        self.income_minor - self.spend_minor - self.invested_minor
    }
    fn add(&mut self, o: &Totals) {
        self.income_minor += o.income_minor;
        self.own_minor += o.own_minor;
        self.spend_minor += o.spend_minor;
        self.invested_minor += o.invested_minor;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YearSummary {
    pub year: i32,
    pub carry_minor: i64,
    /// Always 12 entries, January first.
    pub months: Vec<Totals>,
    pub total: Totals,
}

pub struct EntryUpdate {
    pub date: Date,
    pub amount_minor: i64,
    pub category: String,
    pub account: String,
    pub note: Option<String>,
    /// Only used when the category is Income; `None` keeps the stored source.
    pub income_source: Option<String>,
}

/// Parse "-120.50" / "120" into paise (carry-over may be negative).
pub fn parse_signed_minor(s: &str) -> Option<i64> {
    let s = s.trim();
    match s.strip_prefix('-') {
        Some(rest) => entry::to_minor(rest.trim()).map(|v| -v),
        None => entry::to_minor(s),
    }
}

impl Store {
    // ---- categories ----

    /// Canonical category for something the owner typed: a category (any case), an alias, or the
    /// text as typed when unknown (never lost; the UI offers to add it).
    pub fn canonical(&self, name: &str) -> Result<String, LedgerError> {
        let name = name.trim();
        let hit = |sql: &str| -> Result<Option<String>, LedgerError> {
            Ok(self.conn.query_row(sql, [name], |r| r.get(0)).optional()?)
        };
        if let Some(c) = hit("SELECT name FROM money_category WHERE name = ?1")? {
            return Ok(c);
        }
        if let Some(c) = hit("SELECT category FROM money_alias WHERE alias = ?1")? {
            return Ok(c);
        }
        Ok(name.to_string())
    }

    pub fn categories(&self) -> Result<Vec<Category>, LedgerError> {
        let mut aliases: HashMap<String, Vec<String>> = HashMap::new();
        let mut stmt = self
            .conn
            .prepare("SELECT category, alias FROM money_alias ORDER BY alias")?;
        for row in stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (c, a) = row?;
            aliases.entry(c).or_default().push(a);
        }
        let mut stmt = self
            .conn
            .prepare("SELECT name FROM money_category ORDER BY sort, name")?;
        let names = stmt.query_map([], |r| r.get::<_, String>(0))?;
        names
            .map(|n| {
                let name = n?;
                let aliases = aliases.remove(&name).unwrap_or_default();
                Ok(Category { name, aliases })
            })
            .collect()
    }

    pub fn add_category(&self, name: &str) -> Result<(), LedgerError> {
        let name = clean_name(name, "category")?;
        if name.contains(['(', ')']) {
            return bad("category can't contain brackets");
        }
        if self.canonical(&name)? != name {
            return bad("that name is already a category or alias");
        }
        self.conn.execute(
            "INSERT OR IGNORE INTO money_category (name, sort) \
             VALUES (?1, (SELECT COALESCE(MAX(sort), 0) + 1 FROM money_category))",
            [&name],
        )?;
        Ok(())
    }

    pub fn rename_category(&mut self, old: &str, new: &str) -> Result<(), LedgerError> {
        let old = old.trim();
        if matches!(
            old.to_ascii_lowercase().as_str(),
            "income" | "transfer" | "investment"
        ) {
            return bad("built-in categories cannot be renamed");
        }
        let new = clean_name(new, "category")?;
        if new.contains(['(', ')']) {
            return bad("category can't contain brackets");
        }
        if !new.eq_ignore_ascii_case(old) && self.canonical(&new)? != new {
            return bad("that name is already a category or alias");
        }
        let exists: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM money_category WHERE name = ?1)",
            [old],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(LedgerError::NotFound);
        }
        let tx = self.conn.transaction()?;
        // alias/rule FKs lack ON UPDATE CASCADE: check them at commit, after children are renamed too
        tx.execute_batch("PRAGMA defer_foreign_keys = ON")?;
        tx.execute(
            "UPDATE money_category SET name=?2 WHERE name=?1",
            params![old, new],
        )?;
        tx.execute(
            "UPDATE txn SET category=?2 WHERE category=?1 COLLATE NOCASE",
            params![old, new],
        )?;
        tx.execute(
            "UPDATE money_alias SET category=?2 WHERE category=?1 COLLATE NOCASE",
            params![old, new],
        )?;
        tx.execute(
            "UPDATE money_rule SET category=?2 WHERE category=?1 COLLATE NOCASE",
            params![old, new],
        )?;
        tx.execute(
            "UPDATE money_budget SET category=?2 WHERE category=?1",
            params![old, new],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete_category(&mut self, name: &str) -> Result<(), LedgerError> {
        let name = name.trim();
        if matches!(
            name.to_ascii_lowercase().as_str(),
            "income" | "transfer" | "investment"
        ) {
            return bad("built-in categories cannot be deleted");
        }
        let tx = self.conn.transaction()?;
        // children (alias/rule) are removed below; check FKs at commit
        tx.execute_batch("PRAGMA defer_foreign_keys = ON")?;
        let n = tx.execute("DELETE FROM money_category WHERE name=?1", [name])?;
        if n == 0 {
            return Err(LedgerError::NotFound);
        }
        tx.execute("DELETE FROM money_alias WHERE category=?1", [name])?;
        tx.execute("DELETE FROM money_rule WHERE category=?1", [name])?;
        tx.execute("DELETE FROM money_budget WHERE category=?1", [name])?;
        tx.commit()?;
        Ok(())
    }

    pub fn add_alias(&self, alias: &str, category: &str) -> Result<(), LedgerError> {
        let alias = clean_name(alias, "alias")?;
        let known: Option<String> = self
            .conn
            .query_row(
                "SELECT name FROM money_category WHERE name = ?1",
                [category.trim()],
                |r| r.get(0),
            )
            .optional()?;
        let Some(category) = known else {
            return bad("unknown category");
        };
        let is_category: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM money_category WHERE name = ?1)",
            [&alias],
            |r| r.get(0),
        )?;
        if is_category {
            return bad("that name is already a category");
        }
        self.conn.execute(
            "INSERT OR REPLACE INTO money_alias (alias, category) VALUES (?1, ?2)",
            params![alias, category],
        )?;
        Ok(())
    }

    pub fn delete_alias(&self, alias: &str) -> Result<bool, LedgerError> {
        Ok(self
            .conn
            .execute("DELETE FROM money_alias WHERE alias = ?1", [alias.trim()])?
            == 1)
    }

    // ---- accounts and transfers ----

    /// Stored spelling of an account name, or an error if it doesn't exist.
    pub fn account_name(&self, name: &str) -> Result<String, LedgerError> {
        self.conn
            .query_row(
                "SELECT name FROM money_account WHERE name = ?1",
                [name.trim()],
                |r| r.get(0),
            )
            .optional()?
            .map_or_else(|| bad(format!("unknown account {:?}", name.trim())), Ok)
    }

    pub fn add_account(
        &self,
        name: &str,
        kind: &str,
        opening_minor: i64,
        opening_date: Date,
    ) -> Result<(), LedgerError> {
        let name = clean_name(name, "account name")?;
        if !ACCOUNT_KINDS.contains(&kind) {
            return bad("kind must be bank, cash or wallet");
        }
        if self.account_name(&name).is_ok() {
            return bad("that account already exists");
        }
        self.conn.execute(
            "INSERT INTO money_account (name, kind, opening_minor, opening_date) VALUES (?1,?2,?3,?4)",
            params![name, kind, opening_minor, opening_date.to_string()],
        )?;
        Ok(())
    }

    /// Marks an account as savings (kept apart from spendable money in the UI).
    pub fn set_account_savings(&self, name: &str, savings: bool) -> Result<(), LedgerError> {
        let name = self.account_name(name)?;
        self.conn.execute(
            "UPDATE money_account SET is_savings = ?1 WHERE name = ?2",
            params![i64::from(savings), name],
        )?;
        Ok(())
    }

    /// Sets the starting balance of an existing account. Activity before `opening_date` stops counting.
    pub fn set_opening(
        &self,
        name: &str,
        opening_minor: i64,
        opening_date: Date,
    ) -> Result<(), LedgerError> {
        let name = self.account_name(name)?;
        self.conn.execute(
            "UPDATE money_account SET opening_minor = ?1, opening_date = ?2 WHERE name = ?3",
            params![opening_minor, opening_date.to_string(), name],
        )?;
        Ok(())
    }

    /// Makes the account's balance exactly `balance_minor` by moving its opening balance, so the
    /// result is what was typed no matter which entries already exist.
    pub fn set_balance(&self, name: &str, balance_minor: i64) -> Result<(), LedgerError> {
        let name = self.account_name(name)?;
        let a = self
            .accounts()?
            .into_iter()
            .find(|a| a.name == name)
            .ok_or(LedgerError::NotFound)?;
        let Some(opening) = balance_minor
            .checked_sub(a.balance_minor)
            .and_then(|d| a.opening_minor.checked_add(d))
        else {
            return bad("amount is too large");
        };
        self.conn.execute(
            "UPDATE money_account SET opening_minor = ?1 WHERE name = ?2",
            params![opening, name],
        )?;
        Ok(())
    }

    /// Renames an account everywhere it is referenced by name.
    pub fn rename_account(&mut self, old: &str, new: &str) -> Result<(), LedgerError> {
        let old = self.account_name(old)?;
        let new = clean_name(new, "account name")?;
        if !old.eq_ignore_ascii_case(&new) && self.account_name(&new).is_ok() {
            return bad("that account already exists");
        }
        let tx = self.conn.transaction()?;
        for (table, col) in [
            ("money_account", "name"),
            ("txn", "account"),
            ("money_transfer", "from_account"),
            ("money_transfer", "to_account"),
            ("bill_item", "account"),
            ("invest_holding", "account"),
        ] {
            tx.execute(
                &format!("UPDATE {table} SET {col} = ?2 WHERE {col} = ?1 COLLATE NOCASE"),
                params![old, new],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Deletes an account that nothing uses any more (no entries, transfers, bills or holdings).
    pub fn delete_account(&self, name: &str) -> Result<(), LedgerError> {
        let name = self.account_name(name)?;
        let used: i64 = self.conn.query_row(
            "SELECT (SELECT COUNT(*) FROM txn WHERE account = ?1 COLLATE NOCASE AND deleted = 0) \
              + (SELECT COUNT(*) FROM money_transfer WHERE deleted = 0 AND \
                   (from_account = ?1 COLLATE NOCASE OR to_account = ?1 COLLATE NOCASE)) \
              + (SELECT COUNT(*) FROM bill_item WHERE account = ?1 COLLATE NOCASE AND deleted = 0) \
              + (SELECT COUNT(*) FROM invest_holding WHERE account = ?1 COLLATE NOCASE AND deleted = 0)",
            [&name],
            |r| r.get(0),
        )?;
        if used > 0 {
            return bad(
                "it still has entries, transfers, bills or investments; delete or move those first",
            );
        }
        self.conn
            .execute("DELETE FROM money_account WHERE name = ?1", [&name])?;
        Ok(())
    }

    /// Test helper: the five accounts the first owner used to get seeded with.
    #[cfg(test)]
    pub(crate) fn seed_test_accounts(&self) {
        let d = jiff::civil::date(2000, 1, 1);
        for (n, k) in [
            ("SBI", "bank"),
            ("Bank of Baroda", "bank"),
            ("Kerala Gramin Bank", "bank"),
            ("Cash", "cash"),
            ("UPI Lite", "wallet"),
        ] {
            self.add_account(n, k, 0, d).unwrap();
        }
    }

    /// Accounts with balance = opening + credits - debits + transfers in - transfers out,
    /// counting only activity on or after the opening date.
    pub fn accounts(&self) -> Result<Vec<Account>, LedgerError> {
        self.accounts_on("9999-12-31")
    }

    /// Same as `accounts`, but balances as they stood at the end of `day` (YYYY-MM-DD).
    pub fn accounts_on(&self, day: &str) -> Result<Vec<Account>, LedgerError> {
        let mut stmt = self.conn.prepare(
            "SELECT a.name, a.kind, a.opening_minor, a.opening_date, a.opening_minor \
             + COALESCE((SELECT SUM(CASE t.direction WHEN 'credit' THEN t.amount_minor ELSE -t.amount_minor END) \
                 FROM txn t WHERE t.account = a.name COLLATE NOCASE AND t.deleted = 0 AND t.date >= a.opening_date AND t.date <= ?1), 0) \
             + COALESCE((SELECT SUM(m.amount_minor) FROM money_transfer m \
                 WHERE m.to_account = a.name AND m.deleted = 0 AND m.date >= a.opening_date AND m.date <= ?1), 0) \
             - COALESCE((SELECT SUM(m.amount_minor) FROM money_transfer m \
                 WHERE m.from_account = a.name AND m.deleted = 0 AND m.date >= a.opening_date AND m.date <= ?1), 0) \
             , a.is_savings FROM money_account a ORDER BY a.rowid",
        )?;
        let rows = stmt.query_map([day], |r| {
            Ok(Account {
                name: r.get(0)?,
                kind: r.get(1)?,
                opening_minor: r.get(2)?,
                opening_date: r.get(3)?,
                balance_minor: r.get(4)?,
                is_savings: r.get::<_, i64>(5)? != 0,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn add_transfer(
        &self,
        date: Date,
        from: &str,
        to: &str,
        amount_minor: i64,
        note: &str,
    ) -> Result<String, LedgerError> {
        let (from, to) = (self.account_name(from)?, self.account_name(to)?);
        if from.eq_ignore_ascii_case(&to) {
            return bad("pick two different accounts");
        }
        if amount_minor <= 0 {
            return bad("amount must be more than zero");
        }
        let id = uuid::Uuid::now_v7().to_string();
        self.conn.execute(
            "INSERT INTO money_transfer (id, date, from_account, to_account, amount_minor, note) \
             VALUES (?1,?2,?3,?4,?5,?6)",
            params![id, date.to_string(), from, to, amount_minor, note.trim()],
        )?;
        Ok(id)
    }

    pub fn list_transfers(&self, from: Date, to: Date) -> Result<Vec<Transfer>, LedgerError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, date, from_account, to_account, amount_minor, note FROM money_transfer \
             WHERE date BETWEEN ?1 AND ?2 AND deleted = 0 ORDER BY date, id",
        )?;
        let rows = stmt.query_map([from.to_string(), to.to_string()], |r| {
            Ok(Transfer {
                id: r.get(0)?,
                date: r.get(1)?,
                from: r.get(2)?,
                to: r.get(3)?,
                amount_minor: r.get(4)?,
                note: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn delete_transfer(&self, id: &str) -> Result<bool, LedgerError> {
        Ok(self.conn.execute(
            "UPDATE money_transfer SET deleted = 1 WHERE id = ?1 AND deleted = 0",
            [id],
        )? == 1)
    }

    // ---- entries ----

    pub fn income_sources(&self) -> Result<HashMap<String, String>, LedgerError> {
        let mut stmt = self
            .conn
            .prepare("SELECT txn_id, source FROM money_income_source")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    fn set_income_source(&self, txn_id: &str, source: &str) -> Result<(), LedgerError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO money_income_source (txn_id, source) VALUES (?1, ?2)",
            [txn_id, source],
        )?;
        Ok(())
    }

    /// Quick add (`Food(198) + Travel(40)`): category names go through aliases, unknown names are
    /// kept as typed. `account` None means the legacy "manual" account. Returns rows added.
    pub fn add_quick_entry(
        &mut self,
        date: Date,
        text: &str,
        account: Option<&str>,
        income_source: Option<&str>,
        note: Option<&str>,
    ) -> Result<usize, LedgerError> {
        let account = match account {
            Some(a) => self.account_name(a)?,
            None => entry::ACCOUNT.to_string(),
        };
        let source = income_source.unwrap_or(INCOME_SOURCES[0]);
        if !INCOME_SOURCES.contains(&source) {
            return bad("unknown income source");
        }
        if note.is_some_and(|n| n.chars().count() > MAX_NOTE) {
            return bad("note is too long");
        }
        let parts = entry::parse(text).or_else(|_| bad("use the form Food(198) + Travel(40)"))?;
        let mut txns = Vec::with_capacity(parts.len());
        for p in parts {
            let category = self.canonical(&p.category)?;
            if category.eq_ignore_ascii_case(TRANSFER) {
                return bad(TRANSFER_MSG);
            }
            let credit = category.eq_ignore_ascii_case(INCOME);
            txns.push(Txn {
                id: uuid::Uuid::now_v7().to_string(),
                account: account.clone(),
                date,
                amount_minor: p.amount_minor,
                currency: "INR".into(),
                direction: if credit {
                    Direction::Credit
                } else {
                    Direction::Debit
                },
                rrn: None,
                narration: text.trim().into(),
                category: Some(category),
                notes: note
                    .map(str::trim)
                    .filter(|n| !n.is_empty())
                    .map(Into::into),
                source: Source::Manual,
                status: Status::Confirmed,
                line_key: None,
            });
        }
        // Source rows first: an orphan (crash before the insert) is harmless, a missing one isn't.
        for t in txns.iter().filter(|t| t.direction == Direction::Credit) {
            self.set_income_source(&t.id, source)?;
        }
        Ok(self.insert_new(&txns)?)
    }

    /// Edit date/amount/category/account/note (and income source) of a live entry.
    pub fn update_entry(&self, id: &str, u: &EntryUpdate) -> Result<(), LedgerError> {
        let old: Option<(String, Option<String>, String, String)> = self
            .conn
            .query_row(
                "SELECT direction, category, account, source FROM txn WHERE id = ?1 AND deleted = 0",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        let Some((old_dir, old_cat, old_account, old_source)) = old else {
            return Err(LedgerError::NotFound);
        };
        if u.amount_minor <= 0 {
            return bad("amount must be more than zero");
        }
        let category = self.canonical(&u.category)?;
        if category.is_empty() {
            return bad("category is required");
        }
        // A legacy account (e.g. "manual") may be kept as is, but can't be newly chosen.
        let account = if u.account.trim() == old_account {
            old_account
        } else {
            self.account_name(&u.account)?
        };
        let is_transfer = |c: &str| c.eq_ignore_ascii_case(TRANSFER);
        if is_transfer(&category) && !old_cat.as_deref().is_some_and(is_transfer) {
            return bad(TRANSFER_MSG);
        }
        let is_income = category.eq_ignore_ascii_case(INCOME);
        let was_income = old_cat.is_some_and(|c| c.eq_ignore_ascii_case(INCOME));
        // Only an entry the app itself logged as income (it has an income source) turns back
        // into a debit; a bank credit must never flip, or the balance moves by twice its amount.
        let app_income = was_income && self.income_sources()?.contains_key(id);
        // Bank/SMS debits keep their direction when relabelled Income (only app-logged rows flip).
        let app_logged = matches!(old_source.as_str(), "manual" | "sheet");
        let direction = match (is_income, app_income) {
            (true, _) if app_logged || old_dir == "credit" => "credit",
            (false, true) => "debit",
            _ => old_dir.as_str(),
        };
        if let Some(s) = u
            .income_source
            .as_deref()
            .filter(|s| !INCOME_SOURCES.contains(s))
        {
            return bad(format!("unknown income source {s:?}"));
        }
        let note = u.note.as_deref().map(str::trim).filter(|n| !n.is_empty());
        self.conn.execute(
            "UPDATE txn SET date=?2, amount_minor=?3, category=?4, account=?5, notes=?6, direction=?7 \
             WHERE id=?1",
            params![id, u.date.to_string(), u.amount_minor, category, account, note, direction],
        )?;
        if is_income && direction == "credit" {
            let have = self.income_sources()?.contains_key(id);
            match (&u.income_source, have) {
                (Some(s), _) => self.set_income_source(id, s)?,
                (None, false) => self.set_income_source(id, INCOME_SOURCES[0])?,
                (None, true) => {}
            }
        } else {
            self.conn
                .execute("DELETE FROM money_income_source WHERE txn_id = ?1", [id])?;
        }
        Ok(())
    }

    // ---- budgets ----

    /// Set the monthly budget of a category; 0 removes it.
    pub fn set_budget(&self, category: &str, amount_minor: i64) -> Result<(), LedgerError> {
        let category = self.canonical(category)?;
        if category.is_empty() || amount_minor < 0 {
            return bad("category and a non-negative amount are required");
        }
        let known: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM money_category WHERE name = ?1)",
            [&category],
            |r| r.get(0),
        )?;
        if !known
            || ["income", "transfer", "investment"]
                .contains(&category.to_ascii_lowercase().as_str())
        {
            return bad("budgets are only for spending categories");
        }
        if amount_minor == 0 {
            self.conn
                .execute("DELETE FROM money_budget WHERE category = ?1", [&category])?;
        } else {
            self.conn.execute(
                "INSERT OR REPLACE INTO money_budget (category, amount_minor) VALUES (?1, ?2)",
                params![category, amount_minor],
            )?;
        }
        Ok(())
    }

    /// Every budget with what was spent in `month` ("YYYY-MM") on that category, net of refunds
    /// (credits in the same category), never below zero.
    pub fn month_budgets(&self, month: &str) -> Result<Vec<BudgetRow>, LedgerError> {
        let mut stmt = self.conn.prepare(
            "SELECT b.category, b.amount_minor, MAX(0, COALESCE((SELECT SUM(CASE t.direction WHEN 'debit' THEN t.amount_minor ELSE -t.amount_minor END) \
             FROM txn t WHERE t.deleted = 0 AND t.category = b.category COLLATE NOCASE \
             AND substr(t.date, 1, 7) = ?1), 0)) FROM money_budget b ORDER BY b.category",
        )?;
        let rows = stmt.query_map([month], |r| {
            Ok(BudgetRow {
                category: r.get(0)?,
                budget_minor: r.get(1)?,
                spent_minor: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    // ---- summaries ----

    pub fn set_year_carry(&self, year: i32, carry_minor: i64) -> Result<(), LedgerError> {
        if !(1970..=9999).contains(&year) {
            return bad("year out of range");
        }
        self.conn.execute(
            "INSERT OR REPLACE INTO money_year (year, carry_minor) VALUES (?1, ?2)",
            params![year, carry_minor],
        )?;
        Ok(())
    }

    /// Per-month income / spend / invested for `year`. Transfers (table or category) are neither, and
    /// Investment debits are kept out of spend.
    pub fn year_summary(&self, year: i32) -> Result<YearSummary, LedgerError> {
        let mut stmt = self.conn.prepare(
            "SELECT CAST(substr(t.date, 6, 2) AS INTEGER), \
             SUM(CASE WHEN t.direction = 'credit' AND lower(COALESCE(t.category, '')) <> 'transfer' THEN t.amount_minor ELSE 0 END), \
             SUM(CASE WHEN t.direction = 'credit' AND s.source = ?2 THEN t.amount_minor ELSE 0 END), \
             SUM(CASE WHEN t.direction = 'debit' AND lower(COALESCE(t.category, '')) NOT IN ('investment', 'transfer') THEN t.amount_minor ELSE 0 END), \
             SUM(CASE WHEN t.direction = 'debit' AND lower(COALESCE(t.category, '')) = 'investment' THEN t.amount_minor ELSE 0 END) \
             FROM txn t LEFT JOIN money_income_source s ON s.txn_id = t.id \
             WHERE t.deleted = 0 AND substr(t.date, 1, 4) = ?1 GROUP BY 1",
        )?;
        let rows = stmt.query_map(params![format!("{year:04}"), SIDE_INCOME], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                Totals {
                    income_minor: r.get(1)?,
                    own_minor: r.get(2)?,
                    spend_minor: r.get(3)?,
                    invested_minor: r.get(4)?,
                },
            ))
        })?;
        let mut months = vec![Totals::default(); 12];
        let mut total = Totals::default();
        for row in rows {
            let (m, t) = row?;
            let slot = usize::try_from(m - 1)
                .ok()
                .and_then(|i| months.get_mut(i))
                .ok_or_else(|| StoreError::Corrupt(format!("month {m}")))?;
            total.add(&t);
            *slot = t;
        }
        let carry_minor = self
            .conn
            .query_row(
                "SELECT carry_minor FROM money_year WHERE year = ?1",
                [year],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0);
        Ok(YearSummary {
            year,
            carry_minor,
            months,
            total,
        })
    }

    /// Totals of one month ("YYYY-MM" parts).
    pub fn month_totals(&self, year: i32, month: usize) -> Result<Totals, LedgerError> {
        let y = self.year_summary(year)?;
        Ok(month
            .checked_sub(1)
            .and_then(|i| y.months.get(i).cloned())
            .unwrap_or_default())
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

    fn cats(s: &Store, day: Date) -> Vec<(String, i64, bool)> {
        s.list_between(day, day)
            .unwrap()
            .into_iter()
            .map(|t| {
                (
                    t.category.unwrap_or_default(),
                    t.amount_minor,
                    t.direction == Direction::Credit,
                )
            })
            .collect()
    }

    #[test]
    fn seeds_and_aliases_normalise_case_insensitively() {
        let (_d, s) = store();
        assert_eq!(s.categories().unwrap().len(), 19);
        assert_eq!(s.canonical("food").unwrap(), "Food");
        assert_eq!(s.canonical("SWIGGY").unwrap(), "Food");
        assert_eq!(s.canonical("Drink&Snack").unwrap(), "Snacks");
        assert_eq!(s.canonical("Snacks+Drinks").unwrap(), "Snacks");
        assert_eq!(s.canonical("drink").unwrap(), "Drinks");
        assert_eq!(s.canonical("vi_recharge").unwrap(), "Recharge");
        assert_eq!(s.canonical("Pet food").unwrap(), "Pet food");
    }

    #[test]
    fn quick_entry_uses_aliases_account_and_keeps_unknown() {
        let (_d, mut s) = store();
        let d = date(2027, 1, 5);
        let n = s
            .add_quick_entry(
                d,
                "swiggy(100) + Bus(20) + Pets(7) + Income(500)",
                Some("sbi"),
                Some("Side income"),
                None,
            )
            .unwrap();
        assert_eq!(n, 4);
        let got = cats(&s, d);
        assert!(got.contains(&("Food".into(), 10000, false)));
        assert!(got.contains(&("Travel".into(), 2000, false)));
        assert!(got.contains(&("Pets".into(), 700, false)));
        assert!(got.contains(&("Income".into(), 50000, true)));
        assert_eq!(s.list_between(d, d).unwrap()[0].account, "SBI");
        assert!(
            s.income_sources()
                .unwrap()
                .values()
                .all(|v| v == SIDE_INCOME)
        );
        assert!(matches!(
            s.add_quick_entry(d, "Food(1)", Some("Nope"), None, None),
            Err(LedgerError::Bad(_))
        ));
        assert!(matches!(
            s.add_quick_entry(d, "Food(", None, None, None),
            Err(LedgerError::Bad(_))
        ));
        s.add_quick_entry(d, "Food(198)", None, None, Some(" swiggy "))
            .unwrap();
        assert!(
            s.list_between(d, d)
                .unwrap()
                .iter()
                .any(|t| t.notes.as_deref() == Some("swiggy"))
        );
    }

    #[test]
    fn category_and_alias_crud() {
        let (_d, s) = store();
        s.add_category("Pets").unwrap();
        s.add_alias("Dog", "pets").unwrap();
        assert_eq!(s.canonical("dog").unwrap(), "Pets");
        assert!(s.add_category("Dog").is_err());
        assert!(s.add_alias("Food", "Pets").is_err());
        assert!(s.add_alias("X", "Nope").is_err());
        assert!(s.delete_alias("Dog").unwrap());
        assert_eq!(s.canonical("Dog").unwrap(), "Dog");
    }

    #[test]
    fn budget_spent_is_net_of_refunds() {
        let (_d, mut s) = store();
        s.add_category("Pets").unwrap();
        s.set_budget("Pets", 50_000).unwrap();
        let d = date(2027, 1, 5);
        s.add_quick_entry(d, "Pets(1000)", Some("Cash"), None, None)
            .unwrap();
        let refund = |id: &str, minor: i64| Txn {
            id: id.into(),
            account: "Cash".into(),
            date: d,
            amount_minor: minor,
            currency: "INR".into(),
            direction: Direction::Credit,
            rrn: None,
            narration: "refund".into(),
            category: Some("Pets".into()),
            notes: None,
            source: Source::Manual,
            status: Status::Confirmed,
            line_key: None,
        };
        s.insert_txn(&refund("r1", 30_000)).unwrap();
        assert_eq!(s.month_budgets("2027-01").unwrap()[0].spent_minor, 70_000);
        s.insert_txn(&refund("r2", 900_000)).unwrap(); // refund bigger than spend: never negative
        assert_eq!(s.month_budgets("2027-01").unwrap()[0].spent_minor, 0);
    }

    #[test]
    fn rename_and_delete_category() {
        let (_d, mut s) = store();
        s.add_category("Pets").unwrap();
        s.add_alias("Cat", "Pets").unwrap();
        s.set_budget("Pets", 50_000).unwrap();
        s.add_quick_entry(date(2027, 1, 5), "Pets(120)", Some("Cash"), None, None)
            .unwrap();

        s.rename_category("Pets", "Animals").unwrap();
        assert_eq!(s.canonical("cat").unwrap(), "Animals");
        let txns = s.list_between(date(2027, 1, 1), date(2027, 1, 31)).unwrap();
        assert_eq!(txns[0].category.as_deref(), Some("Animals"));
        let buds = s.month_budgets("2027-01").unwrap();
        assert_eq!(buds[0].category, "Animals");
        assert_eq!(buds[0].spent_minor, 12_000);

        assert!(s.rename_category("Income", "Salary").is_err());
        assert!(s.delete_category("Income").is_err());
        assert!(matches!(
            s.rename_category("Missing", "Other"),
            Err(LedgerError::NotFound)
        ));

        s.delete_category("Animals").unwrap();
        assert!(matches!(
            s.delete_category("Animals"),
            Err(LedgerError::NotFound)
        ));
    }

    #[test]
    fn balances_and_transfers_are_not_spend() {
        let (_d, mut s) = store();
        s.add_account("Wallet2", "wallet", 10_000, date(2027, 1, 1))
            .unwrap();
        assert!(s.add_account("sbi", "bank", 0, date(2027, 1, 1)).is_err());
        let d = date(2027, 2, 1);
        s.add_quick_entry(d, "Income(5000)", Some("SBI"), None, None)
            .unwrap();
        s.add_quick_entry(d, "Food(200)", Some("Cash"), None, None)
            .unwrap();
        s.add_transfer(d, "SBI", "Cash", 100_000, "ATM").unwrap();
        s.add_transfer(d, "SBI", "Wallet2", 5_000, "").unwrap();
        assert!(s.add_transfer(d, "SBI", "sbi", 5, "").is_err());
        assert!(s.add_transfer(d, "SBI", "Cash", 0, "").is_err());
        let bal: HashMap<_, _> = s
            .accounts()
            .unwrap()
            .into_iter()
            .map(|a| (a.name, a.balance_minor))
            .collect();
        assert_eq!(bal["SBI"], 500_000 - 100_000 - 5_000);
        assert_eq!(bal["Cash"], 100_000 - 20_000);
        assert_eq!(bal["Wallet2"], 15_000);
        let y = s.year_summary(2027).unwrap();
        assert_eq!(
            (y.total.income_minor, y.total.spend_minor),
            (500_000, 20_000)
        );
        let id = s.list_transfers(d, d).unwrap()[0].id.clone();
        assert!(s.delete_transfer(&id).unwrap());
        assert!(!s.delete_transfer(&id).unwrap());
    }

    #[test]
    fn savings_flag_is_kept_and_transfers_to_it_are_not_spend() {
        let (_d, mut s) = store();
        s.add_account("Savings", "bank", 2_000_000, date(2027, 1, 1))
            .unwrap();
        assert!(!s.accounts().unwrap().iter().any(|a| a.is_savings));
        s.set_account_savings("savings", true).unwrap();
        let d = date(2027, 2, 1);
        s.add_quick_entry(d, "Income(60000)", Some("SBI"), None, None)
            .unwrap();
        s.add_transfer(d, "SBI", "Savings", 1_000_000, "").unwrap();
        s.add_transfer(d, "Savings", "SBI", 10_000_000, "big purchase")
            .unwrap();
        let acc = s.accounts().unwrap();
        let sav = acc.iter().find(|a| a.name == "Savings").unwrap();
        assert!(sav.is_savings);
        assert_eq!(sav.balance_minor, 2_000_000 + 1_000_000 - 10_000_000);
        let y = s.year_summary(2027).unwrap();
        assert_eq!((y.total.income_minor, y.total.spend_minor), (6_000_000, 0));
        assert!(s.set_account_savings("nope", true).is_err());
    }

    #[test]
    fn update_entry_changes_fields_direction_and_source() {
        let (_d, mut s) = store();
        let d = date(2027, 3, 3);
        s.add_quick_entry(d, "Food(100)", Some("Cash"), None, None)
            .unwrap();
        let id = s.list_between(d, d).unwrap()[0].id.clone();
        let mut u = EntryUpdate {
            date: date(2027, 3, 4),
            amount_minor: 25_000,
            category: "refund-ish".into(),
            account: "SBI".into(),
            note: Some(" note ".into()),
            income_source: None,
        };
        s.update_entry(&id, &u).unwrap();
        let t = &s.list_between(date(2027, 3, 4), date(2027, 3, 4)).unwrap()[0];
        assert_eq!(
            (t.amount_minor, t.account.as_str(), t.notes.as_deref()),
            (25_000, "SBI", Some("note"))
        );
        assert_eq!(t.category.as_deref(), Some("refund-ish"));
        u.category = "income".into();
        u.income_source = Some("Refund".into());
        s.update_entry(&id, &u).unwrap();
        assert_eq!(s.income_sources().unwrap()[&id], "Refund");
        assert_eq!(
            s.list_between(date(2027, 3, 4), date(2027, 3, 4)).unwrap()[0].direction,
            Direction::Credit
        );
        u.category = "Food".into();
        s.update_entry(&id, &u).unwrap();
        assert!(s.income_sources().unwrap().is_empty());
        u.account = "Nope".into();
        assert!(matches!(s.update_entry(&id, &u), Err(LedgerError::Bad(_))));
        assert!(matches!(
            s.update_entry("zz", &u),
            Err(LedgerError::NotFound)
        ));
    }

    #[test]
    fn editing_a_bank_credit_category_keeps_it_a_credit() {
        let (_d, s) = store();
        let d = date(2027, 3, 3);
        s.insert_txn(&Txn {
            id: "bank-credit".into(),
            account: "SBI".into(),
            date: d,
            amount_minor: 500_000,
            currency: "INR".into(),
            direction: Direction::Credit,
            rrn: None,
            narration: "NEFT".into(),
            category: Some("Income".into()),
            notes: None,
            source: Source::Statement,
            status: Status::Confirmed,
            line_key: None,
        })
        .unwrap();
        let u = EntryUpdate {
            date: d,
            amount_minor: 500_000,
            category: "Refund".into(),
            account: "SBI".into(),
            note: None,
            income_source: None,
        };
        s.update_entry("bank-credit", &u).unwrap();
        let t = &s.list_between(d, d).unwrap()[0];
        assert_eq!(t.direction, Direction::Credit);
    }

    fn bank_txn(id: &str, dir: Direction, d: Date) -> Txn {
        Txn {
            id: id.into(),
            account: "SBI".into(),
            date: d,
            amount_minor: 500,
            currency: "INR".into(),
            direction: dir,
            rrn: None,
            narration: "bank".into(),
            category: Some("Other".into()),
            notes: None,
            source: Source::Statement,
            status: Status::Confirmed,
            line_key: None,
        }
    }

    #[test]
    fn bank_debit_edited_to_income_stays_a_debit() {
        let (_d, s) = store();
        let d = date(2027, 3, 3);
        s.insert_txn(&bank_txn("bd", Direction::Debit, d)).unwrap();
        let u = EntryUpdate {
            date: d,
            amount_minor: 500,
            category: "Income".into(),
            account: "SBI".into(),
            note: None,
            income_source: None,
        };
        s.update_entry("bd", &u).unwrap();
        assert_eq!(s.list_between(d, d).unwrap()[0].direction, Direction::Debit);
    }

    #[test]
    fn transfer_category_is_rejected_for_new_edits_but_kept_on_existing() {
        let (_d, mut s) = store();
        let d = date(2027, 3, 3);
        assert!(matches!(
            s.add_quick_entry(d, "Transfer(100)", Some("Cash"), None, None),
            Err(LedgerError::Bad(_))
        ));
        s.add_quick_entry(d, "Food(100)", Some("Cash"), None, None)
            .unwrap();
        let id = s.list_between(d, d).unwrap()[0].id.clone();
        let mut u = EntryUpdate {
            date: d,
            amount_minor: 100,
            category: "transfer".into(),
            account: "Cash".into(),
            note: None,
            income_source: None,
        };
        assert!(matches!(s.update_entry(&id, &u), Err(LedgerError::Bad(_))));
        s.insert_txn(&Txn {
            category: Some("Transfer".into()),
            ..bank_txn("tr", Direction::Debit, d)
        })
        .unwrap();
        u.category = "Transfer".into();
        u.account = "SBI".into();
        u.note = Some("edited".into());
        s.update_entry("tr", &u).unwrap();
    }

    #[test]
    fn rename_case_only_and_budget_rules() {
        let (_d, mut s) = store();
        s.add_category("Pets").unwrap();
        s.add_quick_entry(date(2027, 1, 5), "Pets(120)", Some("Cash"), None, None)
            .unwrap();
        s.rename_category("Pets", "pets").unwrap();
        let t = s.list_between(date(2027, 1, 1), date(2027, 1, 31)).unwrap();
        assert_eq!(t[0].category.as_deref(), Some("pets"));
        for bad_name in ["Income", "Transfer", "Investment", "Nonexistent"] {
            assert!(matches!(
                s.set_budget(bad_name, 1000),
                Err(LedgerError::Bad(_))
            ));
        }
        s.set_budget("pets", 1000).unwrap();
    }

    #[test]
    fn budgets_and_year_summary() {
        let (_d, mut s) = store();
        s.set_budget("swiggy", 100_000).unwrap();
        s.set_budget("Travel", 5_000).unwrap();
        s.set_budget("Travel", 0).unwrap();
        s.add_quick_entry(
            date(2027, 1, 10),
            "Food(300) + Investment(1000) + Income(5000)",
            Some("SBI"),
            None,
            None,
        )
        .unwrap();
        s.add_quick_entry(
            date(2027, 1, 11),
            "Income(700)",
            Some("SBI"),
            Some("Side income"),
            None,
        )
        .unwrap();
        s.add_quick_entry(date(2027, 2, 1), "Food(50)", None, None, None)
            .unwrap();
        let b = s.month_budgets("2027-01").unwrap();
        assert_eq!(
            b,
            vec![BudgetRow {
                category: "Food".into(),
                budget_minor: 100_000,
                spent_minor: 30_000
            }]
        );
        s.set_year_carry(2027, 1_002_700).unwrap();
        let y = s.year_summary(2027).unwrap();
        assert_eq!(y.carry_minor, 1_002_700);
        let jan = &y.months[0];
        assert_eq!(
            (
                jan.income_minor,
                jan.own_minor,
                jan.spend_minor,
                jan.invested_minor
            ),
            (570_000, 70_000, 30_000, 100_000)
        );
        assert_eq!(jan.left_over_minor(), 570_000 - 30_000 - 100_000);
        assert_eq!(y.total.spend_minor, 35_000);
        assert_eq!(s.year_summary(2026).unwrap().total, Totals::default());
        assert_eq!(s.month_totals(2027, 2).unwrap().spend_minor, 5_000);
    }

    #[test]
    fn number_meaning_income_alone_is_left_over_not_saved() {
        // docs/NUMBERS.md: income 50k, nothing spent => Left over 50k, Invested 0. Nothing is "saved".
        let (_d, mut s) = store();
        s.add_quick_entry(date(2027, 1, 3), "Income(50000)", Some("SBI"), None, None)
            .unwrap();
        let jan = s.month_totals(2027, 1).unwrap();
        assert_eq!(
            (jan.income_minor, jan.spend_minor, jan.invested_minor),
            (5_000_000, 0, 0)
        );
        assert_eq!(jan.left_over_minor(), 5_000_000);
        // Moving money to another own account changes neither income nor spend.
        let before = s.year_summary(2027).unwrap().total;
        s.add_transfer(date(2027, 1, 4), "SBI", "Cash", 10_000, "")
            .unwrap();
        assert_eq!(s.year_summary(2027).unwrap().total, before);
    }

    #[test]
    fn set_opening_moves_start_and_ignores_older_activity() {
        let (_d, mut s) = store();
        s.add_quick_entry(date(2026, 12, 30), "Food(100)", Some("SBI"), None, None)
            .unwrap();
        s.add_quick_entry(date(2027, 1, 2), "Food(40)", Some("SBI"), None, None)
            .unwrap();
        s.set_opening("sbi", 500_000, date(2027, 1, 1)).unwrap();
        let sbi = s
            .accounts()
            .unwrap()
            .into_iter()
            .find(|a| a.name == "SBI")
            .unwrap();
        assert_eq!(sbi.balance_minor, 500_000 - 4_000);
        assert!(s.set_opening("Nope", 1, date(2027, 1, 1)).is_err());
        let on = |d: &str| {
            s.accounts_on(d)
                .unwrap()
                .into_iter()
                .find(|a| a.name == "SBI")
                .unwrap()
                .balance_minor
        };
        assert_eq!(on("2027-01-01"), 500_000);
        assert_eq!(on("2027-01-02"), 496_000);
    }

    #[test]
    fn signed_amounts() {
        assert_eq!(parse_signed_minor("10027"), Some(1_002_700));
        assert_eq!(parse_signed_minor("-5.5"), Some(-550));
        assert_eq!(parse_signed_minor("--5"), None);
    }

    #[test]
    fn set_balance_hits_any_value_including_zero() {
        let (_d, mut s) = store();
        s.add_quick_entry(date(2027, 1, 5), "Food(200)", Some("Cash"), None, None)
            .unwrap();
        for want in [0, 12_345, -500] {
            s.set_balance("cash", want).unwrap();
            let got = s
                .accounts()
                .unwrap()
                .into_iter()
                .find(|a| a.name == "Cash")
                .unwrap();
            assert_eq!(got.balance_minor, want);
        }
    }

    #[test]
    fn rename_follows_entries_and_delete_refuses_used_accounts() {
        let (_d, mut s) = store();
        s.add_quick_entry(date(2027, 1, 5), "Food(200)", Some("Cash"), None, None)
            .unwrap();
        s.rename_account("cash", "Wallet").unwrap();
        assert_eq!(
            s.list_between(date(2027, 1, 5), date(2027, 1, 5)).unwrap()[0].account,
            "Wallet"
        );
        assert!(s.rename_account("Wallet", "sbi").is_err());
        assert!(s.delete_account("Wallet").is_err());
        s.delete_account("UPI Lite").unwrap();
        assert!(s.account_name("UPI Lite").is_err());
    }

    #[test]
    fn fresh_database_has_no_accounts() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open(&dir.path().join("t.db")).unwrap();
        assert!(s.accounts().unwrap().is_empty());
    }
}
