//! Database key management. No password: a random 256-bit key lives in `<db>.key` next to the DB.
//! Back up both files together; the DB is unreadable without its key file.

use std::{
    ffi::OsString,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

use crate::store::{Store, StoreError};

/// `<db path>.key`, e.g. `lifedash.db.key`.
pub fn key_path(db: &Path) -> PathBuf {
    let mut s: OsString = db.as_os_str().to_owned();
    s.push(".key");
    PathBuf::from(s)
}

fn new_key() -> Result<String, StoreError> {
    let mut buf = [0u8; 32];
    getrandom::fill(&mut buf).map_err(|e| StoreError::Key(format!("no secure randomness: {e}")))?;
    Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
}

fn load_or_create_key(db: &Path) -> Result<String, StoreError> {
    let kp = key_path(db);
    if kp.exists() {
        let key = fs::read_to_string(&kp)?.trim().to_string();
        if key.is_empty() {
            return Err(StoreError::Key(format!(
                "key file {} is empty",
                kp.display()
            )));
        }
        return Ok(key);
    }
    if db.exists() {
        // Never create a fresh DB over existing data.
        return Err(StoreError::KeyMissing {
            db: db.to_path_buf(),
            key: kp,
        });
    }
    if let Some(dir) = db.parent() {
        fs::create_dir_all(dir)?;
    }
    let key = new_key()?;
    // create_new: fails rather than overwrite a key that appeared meanwhile.
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&kp)?
        .write_all(key.as_bytes())?;
    Ok(key)
}

impl Store {
    /// Open the DB at `db` using its key file, creating both on first run.
    pub fn open_keyed(db: &Path) -> Result<Store, StoreError> {
        let key = load_or_create_key(db)?;
        Store::open(db, &key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_once_and_reuses_key() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("sub").join("t.db");
        drop(Store::open_keyed(&db).unwrap());
        let key = fs::read_to_string(key_path(&db)).unwrap();
        assert_eq!(key.len(), 64);
        assert!(key.chars().all(|c| c.is_ascii_hexdigit()));
        drop(Store::open_keyed(&db).unwrap());
        assert_eq!(fs::read_to_string(key_path(&db)).unwrap(), key);
    }

    #[test]
    fn refuses_existing_db_without_key() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("t.db");
        drop(Store::open(&db, "old-password").unwrap());
        let err = Store::open_keyed(&db).err().unwrap();
        assert!(matches!(err, StoreError::KeyMissing { .. }));
        assert!(err.to_string().contains("t.db.key"));
        assert!(!key_path(&db).exists(), "must not create a key");
    }

    #[test]
    fn wrong_key_file_does_not_open() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("t.db");
        drop(Store::open_keyed(&db).unwrap());
        fs::write(key_path(&db), "deadbeef").unwrap();
        assert!(matches!(Store::open_keyed(&db), Err(StoreError::WrongKey)));
    }
}
