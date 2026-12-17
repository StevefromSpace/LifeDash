//! Reading list: books, articles and courses with page progress and a rating.

use rusqlite::params;

use crate::store::{Store, StoreError};

pub const KINDS: &[&str] = &["book", "article", "course"];
pub const READING_STATUSES: &[&str] = &["want", "reading", "done"];

#[derive(Debug, Clone, PartialEq)]
pub struct ReadingItem {
    pub id: String,
    pub title: String,
    pub author: String,
    pub kind: String,
    pub status: String,
    /// For courses/articles use 100 and treat `pages_read` as percent.
    pub pages_total: i64,
    pub pages_read: i64,
    /// 1..=5, only kept when status is done.
    pub rating: Option<i64>,
    pub notes: String,
}

impl ReadingItem {
    /// Make fields consistent: read <= total, done means finished, rating only when done.
    fn normalized(&self) -> ReadingItem {
        let mut r = self.clone();
        r.pages_total = r.pages_total.max(0);
        r.pages_read = r.pages_read.max(0);
        if r.pages_total > 0 {
            r.pages_read = r.pages_read.min(r.pages_total);
        }
        if r.status == "done" && r.pages_total > 0 {
            r.pages_read = r.pages_total;
        }
        if r.status != "done" {
            r.rating = None;
        }
        r
    }
}

const COLS: &str = "id, title, author, kind, status, pages_total, pages_read, rating, notes";

impl Store {
    pub fn add_reading(&self, item: &ReadingItem) -> Result<(), StoreError> {
        let i = item.normalized();
        self.conn.execute(
            &format!("INSERT INTO reading_item ({COLS}) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)"),
            params![
                i.id,
                i.title,
                i.author,
                i.kind,
                i.status,
                i.pages_total,
                i.pages_read,
                i.rating,
                i.notes
            ],
        )?;
        Ok(())
    }

    /// Replace all fields of an item. False if no live item has that id.
    pub fn update_reading(&self, item: &ReadingItem) -> Result<bool, StoreError> {
        let i = item.normalized();
        Ok(self.conn.execute(
            "UPDATE reading_item SET title=?2, author=?3, kind=?4, status=?5, pages_total=?6, \
             pages_read=?7, rating=?8, notes=?9 WHERE id = ?1 AND deleted = 0",
            params![
                i.id,
                i.title,
                i.author,
                i.kind,
                i.status,
                i.pages_total,
                i.pages_read,
                i.rating,
                i.notes
            ],
        )? == 1)
    }

    pub fn delete_reading(&self, id: &str) -> Result<bool, StoreError> {
        Ok(self.conn.execute(
            "UPDATE reading_item SET deleted = 1 WHERE id = ?1 AND deleted = 0",
            [id],
        )? == 1)
    }

    /// Reading first, then want, then done.
    pub fn list_reading(&self) -> Result<Vec<ReadingItem>, StoreError> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLS} FROM reading_item WHERE deleted = 0 ORDER BY \
             CASE status WHEN 'reading' THEN 0 WHEN 'want' THEN 1 ELSE 2 END, rowid"
        ))?;
        let rows = stmt.query_map([], |r| {
            Ok(ReadingItem {
                id: r.get(0)?,
                title: r.get(1)?,
                author: r.get(2)?,
                kind: r.get(3)?,
                status: r.get(4)?,
                pages_total: r.get(5)?,
                pages_read: r.get(6)?,
                rating: r.get(7)?,
                notes: r.get(8)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub(crate) fn count_reading(&self, status: &str) -> Result<i64, StoreError> {
        Ok(self.conn.query_row(
            "SELECT count(*) FROM reading_item WHERE deleted = 0 AND status = ?1",
            [status],
            |r| r.get(0),
        )?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, status: &str, total: i64, read: i64, rating: Option<i64>) -> ReadingItem {
        ReadingItem {
            id: id.into(),
            title: id.into(),
            author: "a".into(),
            kind: "book".into(),
            status: status.into(),
            pages_total: total,
            pages_read: read,
            rating,
            notes: String::new(),
        }
    }

    #[test]
    fn progress_rating_and_count() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::open_keyed(&dir.path().join("t.db")).unwrap();
        s.add_reading(&item("a", "reading", 200, 500, Some(4)))
            .unwrap();
        s.add_reading(&item("b", "want", 0, 0, None)).unwrap();
        let l = s.list_reading().unwrap();
        assert_eq!((l[0].pages_read, l[0].rating), (200, None)); // clamped, rating dropped
        assert_eq!(s.count_reading("reading").unwrap(), 1);
        assert!(
            s.update_reading(&item("a", "done", 200, 10, Some(5)))
                .unwrap()
        );
        let l = s.list_reading().unwrap();
        assert_eq!((l[1].pages_read, l[1].rating), (200, Some(5)));
        assert_eq!(s.count_reading("reading").unwrap(), 0);
        assert!(s.delete_reading("b").unwrap());
        assert_eq!(s.list_reading().unwrap().len(), 1);
    }
}
