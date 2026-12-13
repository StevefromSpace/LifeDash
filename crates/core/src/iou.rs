//! IOUs: money lent to / borrowed from people, with a running balance per person.
//! Deliberately separate from the money ledger: lending creates no `txn` (so spending totals stay
//! honest) and forgiving a debt closes the balance without creating income.

use jiff::civil::Date;

use crate::{
    bills::{BillError, Card, invalid, rupees},
    store::{Store, StoreError},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// I gave them money: they owe me more.
    Lent,
    /// They gave me money: I owe them more.
    Borrowed,
    /// They paid me back.
    RepaidIn,
    /// I paid them back.
    RepaidOut,
    /// I wrote off what they owe me.
    Forgave,
    /// They wrote off what I owe them.
    Forgiven,
}

impl Kind {
    pub fn parse(s: &str) -> Result<Kind, BillError> {
        Ok(match s {
            "lent" => Kind::Lent,
            "borrowed" => Kind::Borrowed,
            "repaid_in" => Kind::RepaidIn,
            "repaid_out" => Kind::RepaidOut,
            "forgave" => Kind::Forgave,
            "forgiven" => Kind::Forgiven,
            _ => return invalid("unknown kind"),
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Lent => "lent",
            Kind::Borrowed => "borrowed",
            Kind::RepaidIn => "repaid_in",
            Kind::RepaidOut => "repaid_out",
            Kind::Forgave => "forgave",
            Kind::Forgiven => "forgiven",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub id: String,
    pub name: String,
    /// Positive: they owe me. Negative: I owe them.
    pub balance_minor: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IouEntry {
    pub id: String,
    pub person_id: String,
    pub date: Date,
    pub kind: Kind,
    pub amount_minor: i64,
    pub note: Option<String>,
}

const SIGNED: &str = "CASE WHEN e.kind IN ('lent','repaid_out','forgiven') \
                      THEN e.amount_minor ELSE -e.amount_minor END";

impl Store {
    /// Add a person, or return the existing one with the same name (case-insensitive).
    pub fn add_person(&self, name: &str) -> Result<Person, BillError> {
        let name = name.trim();
        if name.is_empty() || name.len() > 60 {
            return invalid("name must be 1-60 characters");
        }
        self.conn.execute(
            "INSERT OR IGNORE INTO iou_person (id, name) VALUES (?1, ?2)",
            rusqlite::params![uuid::Uuid::now_v7().to_string(), name],
        )?;
        self.conn
            .execute("UPDATE iou_person SET deleted=0 WHERE name=?1", [name])?;
        self.people()?
            .into_iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
            .ok_or(BillError::NotFound)
    }

    /// Everyone, largest absolute balance first.
    pub fn people(&self) -> Result<Vec<Person>, BillError> {
        let sql = format!(
            "SELECT p.id, p.name, COALESCE(SUM({SIGNED}), 0) FROM iou_person p \
             LEFT JOIN iou_entry e ON e.person_id = p.id AND e.deleted = 0 \
             WHERE p.deleted = 0 GROUP BY p.id ORDER BY ABS(SUM({SIGNED})) DESC, p.name"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], |r| {
            Ok(Person {
                id: r.get(0)?,
                name: r.get(1)?,
                balance_minor: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn person_balance(&self, person_id: &str) -> Result<i64, BillError> {
        let sql = format!(
            "SELECT COALESCE(SUM({SIGNED}), 0) FROM iou_entry e WHERE e.person_id=?1 AND e.deleted=0"
        );
        Ok(self.conn.query_row(&sql, [person_id], |r| r.get(0))?)
    }

    /// Record an entry. For `forgave`/`forgiven`, `amount_minor == 0` means "the whole balance".
    pub fn add_iou_entry(
        &self,
        person_id: &str,
        date: Date,
        kind: Kind,
        amount_minor: i64,
        note: Option<String>,
    ) -> Result<IouEntry, BillError> {
        let known: i64 = self.conn.query_row(
            "SELECT count(*) FROM iou_person WHERE id=?1 AND deleted=0",
            [person_id],
            |r| r.get(0),
        )?;
        if known == 0 {
            return Err(BillError::NotFound);
        }
        let balance = self.person_balance(person_id)?;
        let amount = match (kind, amount_minor) {
            (Kind::Forgave, 0) if balance > 0 => balance,
            (Kind::Forgiven, 0) if balance < 0 => -balance,
            (Kind::Forgave | Kind::Forgiven, 0) => return invalid("nothing to forgive"),
            (_, a) if (1..=1_000_000_000_000).contains(&a) => a,
            _ => return invalid("amount must be positive"),
        };
        let note = note.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
        if note.as_ref().is_some_and(|n| n.len() > 500) {
            return invalid("note too long");
        }
        let id = uuid::Uuid::now_v7().to_string();
        self.conn.execute(
            "INSERT INTO iou_entry (id, person_id, date, kind, amount_minor, note) \
             VALUES (?1,?2,?3,?4,?5,?6)",
            rusqlite::params![id, person_id, date.to_string(), kind.as_str(), amount, note],
        )?;
        Ok(IouEntry {
            id,
            person_id: person_id.into(),
            date,
            kind,
            amount_minor: amount,
            note,
        })
    }

    /// Soft delete (kept as a tombstone for sync).
    pub fn delete_iou_entry(&self, id: &str) -> Result<(), BillError> {
        let n = self.conn.execute(
            "UPDATE iou_entry SET deleted=1 WHERE id=?1 AND deleted=0",
            [id],
        )?;
        if n == 0 {
            Err(BillError::NotFound)
        } else {
            Ok(())
        }
    }

    /// Entries of one person, newest first.
    pub fn iou_entries(&self, person_id: &str) -> Result<Vec<IouEntry>, BillError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, person_id, date, kind, amount_minor, note FROM iou_entry \
             WHERE person_id=?1 AND deleted=0 ORDER BY date DESC, id DESC",
        )?;
        let rows = stmt.query_map([person_id], |r| {
            Ok((r.get::<_, String>(2)?, r.get::<_, String>(3)?, r))
                .and_then(|(d, k, r)| Ok((d, k, r.get(0)?, r.get(1)?, r.get(4)?, r.get(5)?)))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (d, k, id, person_id, amount_minor, note): (String, String, _, _, _, _) = row?;
            out.push(IouEntry {
                id,
                person_id,
                date: d
                    .parse()
                    .map_err(|_| StoreError::Corrupt(format!("date {d}")))?,
                kind: Kind::parse(&k).map_err(|e| StoreError::Corrupt(e.to_string()))?,
                amount_minor,
                note,
            });
        }
        Ok(out)
    }

    /// One dashboard card, or None when nobody owes anybody.
    pub(crate) fn iou_card(&self) -> Result<Option<Card>, BillError> {
        let people = self.people()?;
        let owed: i64 = people
            .iter()
            .map(|p| p.balance_minor)
            .filter(|b| *b > 0)
            .sum();
        let owe: i64 = -people
            .iter()
            .map(|p| p.balance_minor)
            .filter(|b| *b < 0)
            .sum::<i64>();
        if owed == 0 && owe == 0 {
            return Ok(None);
        }
        Ok(Some(Card {
            title: "IOUs".into(),
            value: format!("{} owed to you", rupees(owed)),
            detail: format!("You owe {}", rupees(owe)),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn balances_repayment_and_forgiveness() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open_keyed(&dir.path().join("t.db")).unwrap();
        let d = date(2026, 12, 13);
        let papa = s.add_person("Papa").unwrap();
        assert_eq!(s.add_person("  papa ").unwrap().id, papa.id);
        let ravi = s.add_person("Ravi").unwrap();

        s.add_iou_entry(&papa.id, d, Kind::Lent, 100_000, None)
            .unwrap();
        s.add_iou_entry(&papa.id, d, Kind::RepaidIn, 30_000, None)
            .unwrap();
        assert_eq!(s.person_balance(&papa.id).unwrap(), 70_000);
        s.add_iou_entry(&ravi.id, d, Kind::Borrowed, 50_000, None)
            .unwrap();
        s.add_iou_entry(&ravi.id, d, Kind::RepaidOut, 20_000, None)
            .unwrap();
        assert_eq!(s.person_balance(&ravi.id).unwrap(), -30_000);
        let card = s.iou_card().unwrap().unwrap();
        assert_eq!(
            (card.value.as_str(), card.detail.as_str()),
            ("\u{20B9}700 owed to you", "You owe \u{20B9}300")
        );

        // forgiving closes the balance; it never touches the money ledger
        s.add_iou_entry(&papa.id, d, Kind::Forgave, 0, None)
            .unwrap();
        s.add_iou_entry(&ravi.id, d, Kind::Forgiven, 0, None)
            .unwrap();
        assert!(s.people().unwrap().iter().all(|p| p.balance_minor == 0));
        assert!(s.iou_card().unwrap().is_none());
        assert!(
            s.add_iou_entry(&papa.id, d, Kind::Forgave, 0, None)
                .is_err()
        );
        assert!(
            s.list_between(date(2026, 1, 1), date(2026, 12, 31))
                .unwrap()
                .is_empty()
        );

        // deleting an entry changes the balance and entries list
        let e = s
            .add_iou_entry(&papa.id, d, Kind::Lent, 5_000, None)
            .unwrap();
        assert_eq!(s.person_balance(&papa.id).unwrap(), 5_000);
        s.delete_iou_entry(&e.id).unwrap();
        assert_eq!(s.person_balance(&papa.id).unwrap(), 0);
        assert_eq!(s.iou_entries(&papa.id).unwrap().len(), 3);
        assert!(s.add_iou_entry(&papa.id, d, Kind::Lent, -1, None).is_err());
        assert!(matches!(
            s.add_iou_entry("nope", d, Kind::Lent, 1, None),
            Err(BillError::NotFound)
        ));
    }
}
