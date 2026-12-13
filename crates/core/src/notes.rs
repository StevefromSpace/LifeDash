//! Plain-text notes with tags, pinning and substring search.

use rusqlite::params;

use crate::store::{Store, StoreError};

#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    pub id: String,
    pub title: String,
    pub body: String,
    /// Comma-separated.
    pub tags: String,
    pub pinned: bool,
    /// RFC 3339 UTC timestamp of the last save.
    pub updated: String,
}

fn now() -> String {
    jiff::Timestamp::now().to_string()
}

/// Escape LIKE wildcards so user text matches literally (used with `ESCAPE '\'`).
fn like_pattern(q: &str) -> String {
    let esc = q
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{esc}%")
}

impl Store {
    pub fn add_note(&self, n: &Note) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO note_note (id, title, body, tags, pinned, updated) VALUES (?1,?2,?3,?4,?5,?6)",
            params![n.id, n.title, n.body, n.tags, n.pinned, now()],
        )?;
        Ok(())
    }

    /// Replace title/body/tags/pinned. False if no live note has that id.
    pub fn update_note(&self, n: &Note) -> Result<bool, StoreError> {
        Ok(self.conn.execute(
            "UPDATE note_note SET title=?2, body=?3, tags=?4, pinned=?5, updated=?6 \
             WHERE id = ?1 AND deleted = 0",
            params![n.id, n.title, n.body, n.tags, n.pinned, now()],
        )? == 1)
    }

    pub fn delete_note(&self, id: &str) -> Result<bool, StoreError> {
        Ok(self.conn.execute(
            "UPDATE note_note SET deleted = 1 WHERE id = ?1 AND deleted = 0",
            [id],
        )? == 1)
    }

    /// Pinned first, then most recently updated. `query` matches title, body or tags.
    pub fn list_notes(&self, query: Option<&str>) -> Result<Vec<Note>, StoreError> {
        let pat = like_pattern(query.unwrap_or("").trim());
        let mut stmt = self.conn.prepare(
            "SELECT id, title, body, tags, pinned, updated FROM note_note WHERE deleted = 0 \
             AND (title LIKE ?1 ESCAPE '\\' OR body LIKE ?1 ESCAPE '\\' OR tags LIKE ?1 ESCAPE '\\') \
             ORDER BY pinned DESC, updated DESC, rowid DESC",
        )?;
        let rows = stmt.query_map([pat], |r| {
            Ok(Note {
                id: r.get(0)?,
                title: r.get(1)?,
                body: r.get(2)?,
                tags: r.get(3)?,
                pinned: r.get::<_, i64>(4)? != 0,
                updated: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: &str, title: &str, body: &str, tags: &str, pinned: bool) -> Note {
        Note {
            id: id.into(),
            title: title.into(),
            body: body.into(),
            tags: tags.into(),
            pinned,
            updated: String::new(),
        }
    }

    #[test]
    fn search_matches_title_body_tags_literally_and_pins_first() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open_keyed(&dir.path().join("t.db")).unwrap();
        s.add_note(&note("1", "Exam plan", "revise osmosis", "study", false))
            .unwrap();
        s.add_note(&note("2", "Gym", "100% effort_day", "fitness,health", true))
            .unwrap();
        s.add_note(&note("3", "Ideas", "nothing", "misc", false))
            .unwrap();
        let ids = |q| {
            s.list_notes(q)
                .unwrap()
                .into_iter()
                .map(|n| n.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(None)[0], "2"); // pinned first
        assert_eq!(ids(Some("OSMOSIS")), ["1"]);
        assert_eq!(ids(Some("health")), ["2"]);
        assert_eq!(ids(Some("%")), ["2"]); // wildcard is literal
        assert_eq!(ids(Some("_")), ["2"]);
        assert!(ids(Some("zzz")).is_empty());
        let mut n = note("3", "Ideas", "now mentions osmosis", "misc", false);
        assert!(s.update_note(&n).unwrap());
        assert_eq!(ids(Some("osmosis")).len(), 2);
        assert!(s.delete_note("3").unwrap());
        n.id = "3".into();
        assert!(!s.update_note(&n).unwrap());
        assert_eq!(ids(Some("osmosis")), ["1"]);
    }
}
