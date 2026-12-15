//! Opening, creating, encrypting and migrating the database (design D6, D12).

use std::{
    fmt,
    path::{Path, PathBuf},
};

use rusqlite::{Connection, ErrorCode, OptionalExtension, params};
use rusqlite_migration::{M, Migrations};

use crate::paths::DB_FILE;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("cannot create data directory {path}: {source}")]
    CreateDir { path: PathBuf, source: std::io::Error },
    #[error("wrong password")]
    WrongPassphrase,
    #[error("a database already exists in {0}")]
    AlreadyExists(PathBuf),
    #[error("no database in {0}")]
    Missing(PathBuf),
    #[error("the database is not encrypted")]
    NotEncrypted,
    #[error("the database is already encrypted")]
    AlreadyEncrypted,
    #[error("this bank access is already connected")]
    AlreadyConnected,
    #[error("a PIN can only be remembered in an encrypted database")]
    PinNeedsEncryption,
    #[error("the account is fetched in another format")]
    FormatFixed,
    #[error("the account is filled from the bank as MT940 and cannot take export files")]
    FilledFromBank,
    #[error("the account holds bookings from export files and cannot be fetched as MT940")]
    HasFileBookings,
    #[error("file error: {0}")]
    Io(#[from] std::io::Error),
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("database migration failed: {0}")]
    Migration(#[from] rusqlite_migration::Error),
}

/// A database password. Never printed.
#[derive(Clone, PartialEq, Eq)]
pub struct Passphrase(String);

impl Passphrase {
    pub fn new(s: impl Into<String>) -> Self {
        Self(s.into())
    }

    fn as_str(&self) -> &str {
        &self.0
    }
}

impl Drop for Passphrase {
    /// Overwrites the text before its memory is freed. The store keeps one copy while the
    /// database is open (to reopen it after a failed re-encryption), as `SQLCipher` keeps the key.
    fn drop(&mut self) {
        let mut bytes = std::mem::take(&mut self.0).into_bytes();
        bytes.fill(0);
        std::hint::black_box(&bytes);
    }
}

impl fmt::Debug for Passphrase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Passphrase(…)")
    }
}

/// What is in a data directory, found out without a password.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DbState {
    NoDatabase,
    Plain,
    Encrypted,
}

/// Schema migrations, oldest first: (file name, SQL). The schema version of a database is the
/// number of migrations applied. A released migration is never edited, since databases out there
/// already ran it: every schema change is a new file appended here (the test
/// `released_migrations_are_unchanged` pins the released ones).
const MIGRATIONS: &[(&str, &str)] = &[
    ("001_schema.sql", include_str!("migrations/001_schema.sql")),
    ("002_bank_connections.sql", include_str!("migrations/002_bank_connections.sql")),
    ("003_bank_account_formats.sql", include_str!("migrations/003_bank_account_formats.sql")),
];

fn migrations() -> Migrations<'static> {
    Migrations::new(MIGRATIONS.iter().map(|(_, sql)| M::up(sql)).collect())
}

#[cfg(test)]
fn migration_count() -> i64 {
    MIGRATIONS.len() as i64
}

fn is_not_a_database(e: &rusqlite::Error) -> bool {
    matches!(e, rusqlite::Error::SqliteFailure(f, _) if f.code == ErrorCode::NotADatabase)
}

/// Opens a connection, applies the key (if any) and checks that the key fits.
fn connect(path: &Path, key: Option<&Passphrase>) -> Result<Connection, StoreError> {
    let conn = Connection::open(path)?;
    // A wrong password is an expected outcome; keep SQLCipher from logging it to stderr.
    let _ = conn.pragma_update(None, "cipher_log_level", "NONE");
    if let Some(key) = key {
        conn.pragma_update(None, "key", key.as_str())?;
    }
    match conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get::<_, i64>(0)) {
        Ok(_) => Ok(conn),
        Err(e) if is_not_a_database(&e) => Err(StoreError::WrongPassphrase),
        Err(e) => Err(e.into()),
    }
}

fn prepare(mut conn: Connection) -> Result<Connection, StoreError> {
    // A second connection (an import on a background thread) may hold the write lock briefly.
    conn.busy_timeout(std::time::Duration::from_secs(10))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    migrations().to_latest(&mut conn)?;
    Ok(conn)
}

fn sql_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

#[cfg(test)]
thread_local! {
    /// Makes the file swap of `export_to` fail, to test the recovery.
    static FAIL_SWAP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Makes the next file swap on this thread fail, or not, for tests in other modules.
#[cfg(test)]
pub(crate) fn fail_next_swap(fail: bool) {
    FAIL_SWAP.with(|flag| flag.set(fail));
}

fn remove_if_exists(p: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(p) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn side_files(db: &Path) -> [PathBuf; 2] {
    let s = db.as_os_str().to_owned();
    let mut wal = s.clone();
    wal.push("-wal");
    let mut shm = s;
    shm.push("-shm");
    [PathBuf::from(wal), PathBuf::from(shm)]
}

/// Opens further connections to an open database, for work on a background thread.
#[derive(Clone, Debug)]
pub struct StoreOpener {
    data_dir: PathBuf,
    key: Option<Passphrase>,
}

impl StoreOpener {
    pub fn open(&self) -> Result<Store, StoreError> {
        Store::open(&self.data_dir, self.key.clone())
    }
}

/// The restgeld database.
#[derive(Debug)]
pub struct Store {
    conn: Connection,
    data_dir: PathBuf,
    key: Option<Passphrase>,
}

impl Store {
    /// Looks into `data_dir` without a password.
    pub fn probe(data_dir: &Path) -> Result<DbState, StoreError> {
        let path = data_dir.join(DB_FILE);
        if !path.exists() {
            return Ok(DbState::NoDatabase);
        }
        match connect(&path, None) {
            Ok(_) => Ok(DbState::Plain),
            Err(StoreError::WrongPassphrase) => Ok(DbState::Encrypted),
            Err(e) => Err(e),
        }
    }

    /// Creates a new database, encrypted when a passphrase is given.
    pub fn create(data_dir: &Path, key: Option<Passphrase>) -> Result<Self, StoreError> {
        std::fs::create_dir_all(data_dir)
            .map_err(|source| StoreError::CreateDir { path: data_dir.to_path_buf(), source })?;
        let path = data_dir.join(DB_FILE);
        if path.exists() {
            return Err(StoreError::AlreadyExists(data_dir.to_path_buf()));
        }
        let conn = prepare(connect(&path, key.as_ref())?)?;
        Ok(Self { conn, data_dir: data_dir.to_path_buf(), key })
    }

    /// Opens an existing database. `key` must be given exactly when it is encrypted.
    pub fn open(data_dir: &Path, key: Option<Passphrase>) -> Result<Self, StoreError> {
        let path = data_dir.join(DB_FILE);
        if !path.exists() {
            return Err(StoreError::Missing(data_dir.to_path_buf()));
        }
        let conn = prepare(connect(&path, key.as_ref())?)?;
        Ok(Self { conn, data_dir: data_dir.to_path_buf(), key })
    }

    /// An unencrypted in-memory database for tests.
    pub fn open_in_memory() -> Result<Self, StoreError> {
        let mut conn = Connection::open_in_memory()?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        migrations().to_latest(&mut conn)?;
        Ok(Self { conn, data_dir: PathBuf::new(), key: None })
    }

    /// Deletes the database (with its WAL files) and the settings file: the forgotten-password
    /// reset. There is no way back.
    pub fn reset(data_dir: &Path, settings_file: &Path) -> std::io::Result<()> {
        let db = data_dir.join(DB_FILE);
        for f in side_files(&db) {
            remove_if_exists(&f)?;
        }
        remove_if_exists(&db)?;
        remove_if_exists(settings_file)
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join(DB_FILE)
    }

    pub fn is_encrypted(&self) -> bool {
        self.key.is_some()
    }

    /// Another connection to this database can be opened (`None` for an in-memory one).
    pub fn opener(&self) -> Option<StoreOpener> {
        (!self.data_dir.as_os_str().is_empty())
            .then(|| StoreOpener { data_dir: self.data_dir.clone(), key: self.key.clone() })
    }

    /// Sets a new password on an encrypted database.
    pub fn change_passphrase(&mut self, new: Passphrase) -> Result<(), StoreError> {
        if self.key.is_none() {
            return Err(StoreError::NotEncrypted);
        }
        self.conn.pragma_update(None, "rekey", new.as_str())?;
        self.key = Some(new);
        Ok(())
    }

    /// Replaces the plain database by an encrypted copy. On error nothing changes.
    pub fn encrypt(&mut self, key: Passphrase) -> Result<(), StoreError> {
        if self.key.is_some() {
            return Err(StoreError::AlreadyEncrypted);
        }
        self.export_to(Some(key))
    }

    /// Replaces the encrypted database by a plain copy. On error nothing changes.
    pub fn decrypt(&mut self) -> Result<(), StoreError> {
        if self.key.is_none() {
            return Err(StoreError::NotEncrypted);
        }
        self.export_to(None)
    }

    /// Copies everything into a new file with the target key, then swaps the files.
    /// Every step that can fail runs before the swap, so a failure leaves the old database.
    fn export_to(&mut self, key: Option<Passphrase>) -> Result<(), StoreError> {
        let db = self.db_path();
        let tmp = self.data_dir.join(format!("{DB_FILE}.export"));
        remove_if_exists(&tmp)?;
        let version: i64 = self.conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        self.conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
        let target_key = key.as_ref().map_or("", Passphrase::as_str);
        // A plain database never holds a remembered bank PIN (bank-connection: Encryption
        // turned off). Cleared in the copy, so a failed swap leaves the PINs where they were.
        let forget_pins = if key.is_none() { "UPDATE export.bank_connections SET pin = NULL;" } else { "" };
        let exported = self.conn.execute_batch(&format!(
            "ATTACH DATABASE {} AS export KEY {};
             SELECT sqlcipher_export('export');
             {forget_pins}
             PRAGMA export.user_version = {version};
             DETACH DATABASE export;",
            sql_quote(&tmp.to_string_lossy()),
            sql_quote(target_key),
        ));
        if let Err(e) = exported {
            let _ = self.conn.execute_batch("DETACH DATABASE export;");
            remove_if_exists(&tmp)?;
            return Err(e.into());
        }
        // Check the copy opens with the new key before replacing anything.
        drop(connect(&tmp, key.as_ref())?);
        let old = std::mem::replace(&mut self.conn, Connection::open_in_memory()?);
        drop(old);
        let swapped = (|| -> std::io::Result<()> {
            #[cfg(test)]
            if FAIL_SWAP.with(std::cell::Cell::get) {
                return Err(std::io::Error::other("injected"));
            }
            for f in side_files(&db) {
                remove_if_exists(&f)?;
            }
            std::fs::rename(&tmp, &db)
        })();
        let dir = self.data_dir.clone();
        match swapped {
            Ok(()) => *self = Self::open(&dir, key)?,
            Err(e) => {
                // The old file is still in place: reopen it, or the store would be an empty
                // in-memory database until the next start.
                let _ = remove_if_exists(&tmp);
                *self = Self::open(&dir, self.key.clone())?;
                return Err(e.into());
            }
        }
        Ok(())
    }

    pub fn meta(&self, key: &str) -> Result<Option<String>, StoreError> {
        Ok(self.conn.query_row("SELECT value FROM meta WHERE key = ?1", params![key], |r| r.get(0)).optional()?)
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<(), StoreError> {
        self.conn.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub(crate) fn conn(&self) -> &Connection {
        &self.conn
    }

    pub(crate) fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pw(s: &str) -> Passphrase {
        Passphrase::new(s)
    }

    #[test]
    fn migrations_are_valid() {
        migrations().validate().unwrap();
    }

    /// Released migrations, with the SHA-256 of their SQL. Append a line when a release ships a
    /// new migration; a mismatch means a released migration was edited: undo that edit and put
    /// the change into a new migration.
    const RELEASED: &[(&str, &str)] =
        &[("001_schema.sql", "e28945415167249d428ec2919979a967202f52a914b5b5c5cbe23f143bb5f6ae")];

    #[test]
    fn released_migrations_are_unchanged() {
        use sha2::{Digest, Sha256};
        assert!(RELEASED.len() <= MIGRATIONS.len(), "a released migration was removed");
        for ((name, sql), (released, hash)) in MIGRATIONS.iter().zip(RELEASED) {
            assert_eq!(name, released, "migrations were reordered");
            // Line endings as committed, also on a Windows checkout with autocrlf.
            let lf = sql.replace("\r\n", "\n");
            let now = Sha256::digest(lf.as_bytes()).iter().fold(String::new(), |mut s, b| {
                use std::fmt::Write as _;
                let _ = write!(s, "{b:02x}");
                s
            });
            assert_eq!(&now, hash, "{name} was released and must not change: add a new migration instead");
        }
    }

    /// A database of release 0.1.0 keeps its rows and gains the bank connection tables.
    #[test]
    fn migrates_0_1_0_database() {
        let mut conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        migrations().to_version(&mut conn, 1).unwrap();
        conn.execute_batch(
            "INSERT INTO accounts (id, identifier, name, kind, currency) VALUES (1, 'DE01', 'Giro', 'checking', 'EUR');
             INSERT INTO transactions (id, account_id, booking_date, amount_cents, currency, fingerprint, ordinal)
             VALUES (1, 1, '2026-12-01', -500, 'EUR', 'f1', 0);
             INSERT INTO meta (key, value) VALUES ('k', 'v');",
        )
        .unwrap();
        migrations().to_latest(&mut conn).unwrap();
        let count = |table: &str| -> i64 {
            conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0)).unwrap()
        };
        assert_eq!((count("accounts"), count("transactions"), count("meta")), (1, 1, 1));
        assert_eq!((count("bank_connections"), count("bank_connection_accounts")), (0, 0));
        let fetched_as: Option<String> =
            conn.query_row("SELECT fetched_as FROM accounts WHERE id = 1", [], |r| r.get(0)).unwrap();
        assert_eq!(fetched_as, None);
        // Only the two formats are storable.
        assert!(conn.execute("UPDATE accounts SET fetched_as = 'csv' WHERE id = 1", []).is_err());
        conn.execute("UPDATE accounts SET fetched_as = 'mt940' WHERE id = 1", []).unwrap();
        conn.execute_batch(
            "INSERT INTO bank_connections (id, blz, bank_name, login_name) VALUES (1, '12345678', 'Musterbank', 'm');
             INSERT INTO bank_connection_accounts (connection_id, identifier) VALUES (1, 'DE01');",
        )
        .unwrap();
        let format: Option<String> =
            conn.query_row("SELECT format FROM bank_connection_accounts", [], |r| r.get(0)).unwrap();
        assert_eq!(format, None);
        assert!(conn.execute("UPDATE bank_connection_accounts SET format = 'csv'", []).is_err());
    }

    /// A database of every released schema version upgrades to the current one.
    #[test]
    fn every_schema_version_upgrades_to_the_latest() {
        for version in 1..=MIGRATIONS.len() {
            let mut conn = Connection::open_in_memory().unwrap();
            conn.pragma_update(None, "foreign_keys", "ON").unwrap();
            migrations().to_version(&mut conn, version).unwrap();
            migrations().to_latest(&mut conn).unwrap();
            let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
            assert_eq!(v, migration_count(), "from version {version}");
            let problems: i64 =
                conn.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r.get(0)).unwrap();
            assert_eq!(problems, 0, "from version {version}");
        }
    }

    /// The schema refuses a second link for a booking, in either column.
    #[test]
    fn a_booking_is_linked_at_most_once() {
        let s = Store::open_in_memory().unwrap();
        s.conn()
            .execute_batch(
                "INSERT INTO accounts (id, identifier, name, kind, currency)
                 VALUES (1, 'DE01', 'a', 'checking', 'EUR'), (2, 'DE02', 'b', 'other', 'EUR');
                 INSERT INTO transactions (id, account_id, booking_date, amount_cents, currency, fingerprint, ordinal)
                 VALUES (1, 1, '2026-12-01', -500, 'EUR', 'f1', 0), (2, 2, '2026-12-02', 500, 'EUR', 'f2', 0),
                        (3, 2, '2026-12-03', 500, 'EUR', 'f3', 0);
                 INSERT INTO transfer_links (tx_a, tx_b, origin) VALUES (2, 1, 'auto');",
            )
            .unwrap();
        let link = |a: i64, b: i64| {
            s.conn().execute("INSERT INTO transfer_links (tx_a, tx_b, origin) VALUES (?1, ?2, 'manual')", [a, b])
        };
        assert!(link(1, 3).is_err(), "1 is already tx_b of a link");
        assert!(link(3, 2).is_err(), "2 is already tx_a of a link");
    }

    #[test]
    fn plain_database_migrates_and_reopens() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Store::probe(dir.path()).unwrap(), DbState::NoDatabase);
        let store = Store::create(dir.path(), None).unwrap();
        let version: i64 = store.conn().query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(version, migration_count());
        store.set_meta("probe", "a").unwrap();
        drop(store);
        assert_eq!(Store::probe(dir.path()).unwrap(), DbState::Plain);
        let again = Store::open(dir.path(), None).unwrap();
        assert_eq!(again.meta("probe").unwrap().as_deref(), Some("a"));
    }

    #[test]
    fn create_refuses_existing_database_and_makes_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("a/b");
        drop(Store::create(&nested, None).unwrap());
        assert!(matches!(Store::create(&nested, None), Err(StoreError::AlreadyExists(_))));
    }

    #[test]
    fn encrypted_database_needs_the_right_password() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::create(dir.path(), Some(pw("correct horse"))).unwrap();
        store.set_meta("secret", "x").unwrap();
        drop(store);
        assert_eq!(Store::probe(dir.path()).unwrap(), DbState::Encrypted);
        assert!(matches!(Store::open(dir.path(), None), Err(StoreError::WrongPassphrase)));
        assert!(matches!(Store::open(dir.path(), Some(pw("wrong"))), Err(StoreError::WrongPassphrase)));
        let s = Store::open(dir.path(), Some(pw("correct horse"))).unwrap();
        assert!(s.is_encrypted());
        assert_eq!(s.meta("secret").unwrap().as_deref(), Some("x"));
    }

    #[test]
    fn encrypted_file_is_not_plain_sqlite() {
        let dir = tempfile::tempdir().unwrap();
        let s = Store::create(dir.path(), Some(pw("secret pw"))).unwrap();
        s.set_meta("iban", "DE00123").unwrap();
        s.conn().execute_batch("PRAGMA wal_checkpoint(TRUNCATE);").unwrap();
        drop(s);
        let bytes = std::fs::read(dir.path().join(DB_FILE)).unwrap();
        assert!(!bytes.starts_with(b"SQLite format 3"));
        assert!(!bytes.windows(7).any(|w| w == b"DE00123"));
    }

    #[test]
    fn change_passphrase_keeps_data() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::create(dir.path(), Some(pw("old password"))).unwrap();
        s.set_meta("k", "v").unwrap();
        s.change_passphrase(pw("new password")).unwrap();
        drop(s);
        assert!(matches!(Store::open(dir.path(), Some(pw("old password"))), Err(StoreError::WrongPassphrase)));
        let s = Store::open(dir.path(), Some(pw("new password"))).unwrap();
        assert_eq!(s.meta("k").unwrap().as_deref(), Some("v"));
    }

    #[test]
    fn encrypt_and_decrypt_round_trip_keeps_data() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::create(dir.path(), None).unwrap();
        s.set_meta("k", "v").unwrap();
        s.encrypt(pw("later password")).unwrap();
        assert!(s.is_encrypted());
        assert_eq!(s.meta("k").unwrap().as_deref(), Some("v"), "usable right after encrypting");
        drop(s);
        assert_eq!(Store::probe(dir.path()).unwrap(), DbState::Encrypted);
        let mut s = Store::open(dir.path(), Some(pw("later password"))).unwrap();
        assert_eq!(s.meta("k").unwrap().as_deref(), Some("v"));
        let version: i64 = s.conn().query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(version, migration_count(), "schema version survives the export");
        s.decrypt().unwrap();
        drop(s);
        assert_eq!(Store::probe(dir.path()).unwrap(), DbState::Plain);
        assert_eq!(Store::open(dir.path(), None).unwrap().meta("k").unwrap().as_deref(), Some("v"));
        assert!(!dir.path().join(format!("{DB_FILE}.export")).exists());
    }

    /// When the file swap fails, the old database is open again and nothing is lost.
    #[test]
    fn a_failed_swap_keeps_the_old_database_usable() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = Store::create(dir.path(), Some(pw("first password"))).unwrap();
        s.set_meta("k", "v").unwrap();
        FAIL_SWAP.with(|f| f.set(true));
        let result = s.decrypt();
        FAIL_SWAP.with(|f| f.set(false));
        assert!(result.is_err());
        assert!(s.is_encrypted());
        assert_eq!(s.meta("k").unwrap().as_deref(), Some("v"), "still the real database");
        s.set_meta("k", "w").unwrap();
        drop(s);
        assert_eq!(Store::probe(dir.path()).unwrap(), DbState::Encrypted);
        let s = Store::open(dir.path(), Some(pw("first password"))).unwrap();
        assert_eq!(s.meta("k").unwrap().as_deref(), Some("w"));
        assert!(!dir.path().join(format!("{DB_FILE}.export")).exists());
    }

    #[test]
    fn reset_removes_database_and_settings() {
        let dir = tempfile::tempdir().unwrap();
        let settings = dir.path().join("settings.toml");
        std::fs::write(&settings, "theme = \"rg-dark\"").unwrap();
        drop(Store::create(dir.path(), Some(pw("forgotten pw"))).unwrap());
        Store::reset(dir.path(), &settings).unwrap();
        assert_eq!(Store::probe(dir.path()).unwrap(), DbState::NoDatabase);
        assert!(!settings.exists());
        Store::reset(dir.path(), &settings).unwrap(); // idempotent
    }

    #[test]
    fn passphrase_is_not_printed() {
        assert_eq!(format!("{:?}", pw("hunter2")), "Passphrase(…)");
    }
}
