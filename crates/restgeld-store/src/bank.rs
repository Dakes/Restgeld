//! Bank connections over `FinTS`: which banks are connected, the optional remembered PIN, the
//! bank session, and which of a bank's accounts are fetched (add-fints-sync, design D7).

use rusqlite::{ErrorCode, OptionalExtension as _, params};

use crate::{FetchFormat, Store, StoreError};

/// Row id of a bank connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ConnectionId(pub i64);

/// One connected access to a bank. The PIN itself is read with [`Store::pin`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankConnection {
    pub id: ConnectionId,
    /// The bank code; the server address comes from the bank directory.
    pub blz: String,
    pub bank_name: String,
    pub login_name: String,
    pub pin_remembered: bool,
    /// Local time of the last fetch that ended, successful or not (`YYYY-MM-DDTHH:MM:SS`).
    pub last_fetch_at: Option<String>,
    /// Empty for a successful fetch, otherwise the failure's key.
    pub last_fetch_outcome: Option<String>,
}

/// An account a bank reports for a connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectionAccount {
    pub identifier: String,
    pub product_name: Option<String>,
    /// The format the bank offered for it in its last dialog, CAMT preferred; `None`: neither.
    pub format: Option<FetchFormat>,
    /// The user wants it fetched.
    pub selected: bool,
    /// Local time of its last successful fetch.
    pub last_fetch_at: Option<String>,
}

/// An account as a bank reports it in a dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportedAccount {
    pub identifier: String,
    pub product_name: Option<String>,
    pub format: Option<FetchFormat>,
}

fn is_unique_violation(error: &rusqlite::Error) -> bool {
    matches!(error, rusqlite::Error::SqliteFailure(failure, _) if failure.code == ErrorCode::ConstraintViolation)
}

impl Store {
    /// Saves a new connection. The same bank code with the same login name is refused.
    pub fn add_connection(&self, blz: &str, bank_name: &str, login_name: &str) -> Result<ConnectionId, StoreError> {
        let inserted = self.conn().execute(
            "INSERT INTO bank_connections (blz, bank_name, login_name) VALUES (?1, ?2, ?3)",
            params![blz, bank_name, login_name],
        );
        match inserted {
            Ok(_) => Ok(ConnectionId(self.conn().last_insert_rowid())),
            Err(error) if is_unique_violation(&error) => Err(StoreError::AlreadyConnected),
            Err(error) => Err(error.into()),
        }
    }

    /// Whether this access is connected already.
    pub fn is_connected(&self, blz: &str, login_name: &str) -> Result<bool, StoreError> {
        let found: Option<i64> = self
            .conn()
            .query_row(
                "SELECT id FROM bank_connections WHERE blz = ?1 AND login_name = ?2",
                params![blz, login_name],
                |row| row.get(0),
            )
            .optional()?;
        Ok(found.is_some())
    }

    /// All connections, oldest first.
    pub fn connections(&self) -> Result<Vec<BankConnection>, StoreError> {
        let mut statement = self.conn().prepare(
            "SELECT id, blz, bank_name, login_name, pin IS NOT NULL, last_fetch_at, last_fetch_outcome
             FROM bank_connections ORDER BY id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(BankConnection {
                id: ConnectionId(row.get(0)?),
                blz: row.get(1)?,
                bank_name: row.get(2)?,
                login_name: row.get(3)?,
                pin_remembered: row.get(4)?,
                last_fetch_at: row.get(5)?,
                last_fetch_outcome: row.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Removes the connection with its PIN, session and account selection. The accounts
    /// themselves and their transactions stay.
    pub fn delete_connection(&self, id: ConnectionId) -> Result<(), StoreError> {
        self.conn().execute("DELETE FROM bank_connections WHERE id = ?1", [id.0])?;
        Ok(())
    }

    /// Stores the login name a bank assigned anew during a dialog.
    pub fn set_login_name(&self, id: ConnectionId, login_name: &str) -> Result<(), StoreError> {
        self.conn().execute("UPDATE bank_connections SET login_name = ?2 WHERE id = ?1", params![id.0, login_name])?;
        Ok(())
    }

    /// Remembers the PIN. Only a password-encrypted database may hold one.
    pub fn set_pin(&self, id: ConnectionId, pin: &str) -> Result<(), StoreError> {
        if !self.is_encrypted() {
            return Err(StoreError::PinNeedsEncryption);
        }
        self.conn().execute("UPDATE bank_connections SET pin = ?2 WHERE id = ?1", params![id.0, pin])?;
        Ok(())
    }

    /// Forgets the PIN of one connection; the connection stays.
    pub fn forget_pin(&self, id: ConnectionId) -> Result<(), StoreError> {
        self.conn().execute("UPDATE bank_connections SET pin = NULL WHERE id = ?1", [id.0])?;
        Ok(())
    }

    /// The remembered PIN, if any.
    pub fn pin(&self, id: ConnectionId) -> Result<Option<String>, StoreError> {
        let pin = self.conn().query_row("SELECT pin FROM bank_connections WHERE id = ?1", [id.0], |row| row.get(0));
        Ok(pin.optional()?.flatten())
    }

    /// How many connections have a remembered PIN: what turning encryption off will delete.
    pub fn remembered_pins(&self) -> Result<usize, StoreError> {
        let count: i64 =
            self.conn()
                .query_row("SELECT count(*) FROM bank_connections WHERE pin IS NOT NULL", [], |row| row.get(0))?;
        Ok(count as usize)
    }

    /// The stored bank session.
    pub fn session(&self, id: ConnectionId) -> Result<Option<String>, StoreError> {
        let session =
            self.conn().query_row("SELECT session FROM bank_connections WHERE id = ?1", [id.0], |row| row.get(0));
        Ok(session.optional()?.flatten())
    }

    /// Stores the bank session, or discards it with `None` (one that cannot be read any more).
    pub fn set_session(&self, id: ConnectionId, session: Option<&str>) -> Result<(), StoreError> {
        self.conn().execute("UPDATE bank_connections SET session = ?2 WHERE id = ?1", params![id.0, session])?;
        Ok(())
    }

    /// Notes when a fetch ended and how: an empty outcome for success, else the failure's key.
    pub fn record_fetch(&self, id: ConnectionId, at: &str, outcome: &str) -> Result<(), StoreError> {
        self.conn().execute(
            "UPDATE bank_connections SET last_fetch_at = ?2, last_fetch_outcome = ?3 WHERE id = ?1",
            params![id.0, at, outcome],
        )?;
        Ok(())
    }

    /// Takes over the accounts the bank reports: new ones appear unticked, known ones keep
    /// their tick and get the current product name and format. Accounts the bank no longer
    /// reports stay.
    pub fn report_accounts(&mut self, id: ConnectionId, reported: &[ReportedAccount]) -> Result<(), StoreError> {
        let tx = self.conn_mut().transaction()?;
        for account in reported {
            tx.execute(
                "INSERT INTO bank_connection_accounts (connection_id, identifier, product_name, format)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(connection_id, identifier)
                 DO UPDATE SET product_name = excluded.product_name, format = excluded.format",
                params![id.0, account.identifier, account.product_name, account.format.map(FetchFormat::as_str)],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The accounts of a connection, in the order the bank first reported them.
    pub fn connection_accounts(&self, id: ConnectionId) -> Result<Vec<ConnectionAccount>, StoreError> {
        let mut statement = self.conn().prepare(
            "SELECT identifier, product_name, format, selected, last_fetch_at FROM bank_connection_accounts
             WHERE connection_id = ?1 ORDER BY rowid",
        )?;
        let rows = statement.query_map([id.0], |row| {
            let format: Option<String> = row.get(2)?;
            Ok(ConnectionAccount {
                identifier: row.get(0)?,
                product_name: row.get(1)?,
                format: format.as_deref().and_then(FetchFormat::parse),
                selected: row.get(3)?,
                last_fetch_at: row.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Ticks or unticks an account of a connection.
    pub fn select_account(&self, id: ConnectionId, identifier: &str, selected: bool) -> Result<(), StoreError> {
        self.conn().execute(
            "UPDATE bank_connection_accounts SET selected = ?3 WHERE connection_id = ?1 AND identifier = ?2",
            params![id.0, identifier, selected],
        )?;
        Ok(())
    }
}

/// Notes the successful fetch of one account, in the transaction that stores its bookings
/// ([`Store::import_fetch`]); the next fetch starts from there.
pub(crate) fn note_account_fetch(
    conn: &rusqlite::Connection,
    id: ConnectionId,
    identifier: &str,
    at: &str,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE bank_connection_accounts SET last_fetch_at = ?3 WHERE connection_id = ?1 AND identifier = ?2",
        params![id.0, identifier, at],
    )?;
    Ok(())
}

/// Unticks a deleted account in every connection and forgets its fetches, in the transaction of
/// [`Store::delete_account`]. `identifier` is the account's, without spaces, which is how the
/// import finds an account for a connection's one.
pub(crate) fn forget_account(conn: &rusqlite::Connection, identifier: &str) -> rusqlite::Result<()> {
    let mut statement = conn.prepare("SELECT connection_id, identifier FROM bank_connection_accounts")?;
    let listed = statement
        .query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (connection, listed) in listed {
        if listed.split_whitespace().collect::<String>() == identifier {
            conn.execute(
                "UPDATE bank_connection_accounts SET selected = 0, last_fetch_at = NULL
                 WHERE connection_id = ?1 AND identifier = ?2",
                params![connection, listed],
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use restgeld_core::{AccountKind, Currency};

    use super::{ConnectionId, ReportedAccount};
    use crate::{FetchFormat, NewAccount, Passphrase, Store, StoreError};

    fn store() -> Store {
        Store::open_in_memory().unwrap()
    }

    fn encrypted() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::create(dir.path(), Some(Passphrase::new("geheim"))).unwrap();
        (dir, store)
    }

    #[test]
    fn connection_crud() {
        let store = store();
        assert_eq!(store.connections().unwrap(), []);
        let id = store.add_connection("12345678", "Musterbank eG", "mustermann").unwrap();
        let other = store.add_connection("87654321", "Zweite Musterbank", "mustermann").unwrap();
        let connections = store.connections().unwrap();
        assert_eq!(connections.iter().map(|c| c.id).collect::<Vec<_>>(), [id, other]);
        assert_eq!(connections[0].bank_name, "Musterbank eG");
        assert_eq!((connections[0].pin_remembered, connections[0].last_fetch_at.clone()), (false, None));

        store.record_fetch(id, "2026-12-15T10:00:00", "").unwrap();
        store.set_login_name(id, "mustermann2").unwrap();
        let first = store.connections().unwrap().remove(0);
        assert_eq!(first.login_name, "mustermann2");
        assert_eq!(first.last_fetch_at.as_deref(), Some("2026-12-15T10:00:00"));
        assert_eq!(first.last_fetch_outcome.as_deref(), Some(""));

        store.delete_connection(id).unwrap();
        assert_eq!(store.connections().unwrap().iter().map(|c| c.id).collect::<Vec<_>>(), [other]);
    }

    #[test]
    fn same_access_twice_is_refused() {
        let store = store();
        store.add_connection("12345678", "Musterbank eG", "mustermann").unwrap();
        assert!(store.is_connected("12345678", "mustermann").unwrap());
        assert!(!store.is_connected("12345678", "musterfrau").unwrap());
        let again = store.add_connection("12345678", "Musterbank eG", "mustermann");
        assert!(matches!(again, Err(StoreError::AlreadyConnected)));
        // The same bank with another login name, and the same login name at another bank, are fine.
        store.add_connection("12345678", "Musterbank eG", "musterfrau").unwrap();
        store.add_connection("87654321", "Zweite Musterbank", "mustermann").unwrap();
        assert_eq!(store.connections().unwrap().len(), 3);
    }

    fn reported(identifier: &str, product_name: Option<&str>, format: Option<FetchFormat>) -> ReportedAccount {
        ReportedAccount { identifier: identifier.to_owned(), product_name: product_name.map(str::to_owned), format }
    }

    #[test]
    fn new_bank_account_appears_unticked() {
        let mut store = store();
        let id = store.add_connection("12345678", "Musterbank eG", "mustermann").unwrap();
        let giro = reported("DE00123456780000000001", Some("Girokonto"), Some(FetchFormat::Camt));
        store.report_accounts(id, std::slice::from_ref(&giro)).unwrap();
        assert!(!store.connection_accounts(id).unwrap()[0].selected);
        store.select_account(id, &giro.identifier, true).unwrap();
        super::note_account_fetch(store.conn(), id, &giro.identifier, "2026-12-01T08:00:00").unwrap();

        // Later the bank reports a second account, and a new name and only MT940 for the first.
        let renamed = reported(&giro.identifier, Some("Girokonto Plus"), Some(FetchFormat::Mt940));
        let savings = reported("DE00123456780000000002", None, None);
        store.report_accounts(id, &[renamed, savings]).unwrap();
        let accounts = store.connection_accounts(id).unwrap();
        assert_eq!(accounts.len(), 2);
        assert_eq!(accounts[0].product_name.as_deref(), Some("Girokonto Plus"));
        assert_eq!(accounts[0].format, Some(FetchFormat::Mt940));
        assert!(accounts[0].selected, "the tick survives");
        assert_eq!(accounts[0].last_fetch_at.as_deref(), Some("2026-12-01T08:00:00"));
        assert!(!accounts[1].selected, "a new account is not fetched until the user ticks it");
        assert_eq!(accounts[1].format, None);
    }

    #[test]
    fn deleting_a_connection_keeps_accounts_and_transactions() {
        let mut store = store();
        let id = store.add_connection("12345678", "Musterbank eG", "mustermann").unwrap();
        let identifier = "DE00123456780000000001";
        store.report_accounts(id, &[reported(identifier, None, Some(FetchFormat::Camt))]).unwrap();
        let account = store
            .create_account(&NewAccount {
                identifier: identifier.to_owned(),
                name: "Giro".to_owned(),
                kind: AccountKind::Checking,
                settlement_account: None,
                currency: Currency::EUR,
            })
            .unwrap();
        store.delete_connection(id).unwrap();
        assert_eq!(store.connection_accounts(id).unwrap(), []);
        assert_eq!(store.accounts().unwrap().len(), 1);
        assert_eq!(store.account(account.id).unwrap().unwrap().identifier, identifier);
    }

    #[test]
    fn pin_needs_encryption() {
        let store = store();
        let id = store.add_connection("12345678", "Musterbank eG", "mustermann").unwrap();
        assert!(matches!(store.set_pin(id, "12345"), Err(StoreError::PinNeedsEncryption)));
        assert_eq!(store.pin(id).unwrap(), None);

        let (_dir, encrypted) = encrypted();
        let id = encrypted.add_connection("12345678", "Musterbank eG", "mustermann").unwrap();
        encrypted.set_pin(id, "12345").unwrap();
        assert_eq!(encrypted.pin(id).unwrap().as_deref(), Some("12345"));
        assert!(encrypted.connections().unwrap()[0].pin_remembered);
        assert_eq!(encrypted.remembered_pins().unwrap(), 1);
    }

    #[test]
    fn forgetting_a_pin_keeps_the_connection() {
        let (_dir, store) = encrypted();
        let id = store.add_connection("12345678", "Musterbank eG", "mustermann").unwrap();
        store.set_pin(id, "12345").unwrap();
        store.forget_pin(id).unwrap();
        assert_eq!(store.pin(id).unwrap(), None);
        assert_eq!(store.connections().unwrap().len(), 1);
        assert_eq!(store.pin(ConnectionId(99)).unwrap(), None);
    }

    #[test]
    fn turning_encryption_off_deletes_pins() {
        let (_dir, mut store) = encrypted();
        let first = store.add_connection("12345678", "Musterbank eG", "mustermann").unwrap();
        let second = store.add_connection("87654321", "Zweite Musterbank", "mustermann").unwrap();
        // Unlike the bank codes above, so that finding them in the file means a PIN.
        store.set_pin(first, "pin-eins-4711").unwrap();
        store.set_pin(second, "pin-zwei-0815").unwrap();
        store.set_session(first, Some("{}")).unwrap();
        assert_eq!(store.remembered_pins().unwrap(), 2);

        store.decrypt().unwrap();
        assert!(!store.is_encrypted());
        assert_eq!(store.remembered_pins().unwrap(), 0);
        // Everything else of the connections is still there.
        assert_eq!(store.connections().unwrap().len(), 2);
        assert_eq!(store.session(first).unwrap().as_deref(), Some("{}"));
        // And the plain file on disk holds neither PIN.
        let bytes = std::fs::read(store.db_path()).unwrap();
        assert!(bytes.windows(8).any(|window| window == b"12345678"), "the file is plain");
        for pin in [b"pin-eins-4711".as_slice(), b"pin-zwei-0815"] {
            assert!(!bytes.windows(pin.len()).any(|window| window == pin));
        }
    }

    #[test]
    fn failed_decryption_keeps_pins() {
        let (_dir, mut store) = encrypted();
        let id = store.add_connection("12345678", "Musterbank eG", "mustermann").unwrap();
        store.set_pin(id, "12345").unwrap();
        crate::db::fail_next_swap(true);
        assert!(store.decrypt().is_err());
        crate::db::fail_next_swap(false);
        assert!(store.is_encrypted());
        assert_eq!(store.pin(id).unwrap().as_deref(), Some("12345"));
    }

    #[test]
    fn session_round_trip() {
        let store = store();
        let id = store.add_connection("12345678", "Musterbank eG", "mustermann").unwrap();
        assert_eq!(store.session(id).unwrap(), None);
        store.set_session(id, Some(r#"{"format":"x"}"#)).unwrap();
        assert_eq!(store.session(id).unwrap().as_deref(), Some(r#"{"format":"x"}"#));
    }

    #[test]
    fn unreadable_session_is_discarded() {
        let mut store = store();
        let id = store.add_connection("12345678", "Musterbank eG", "mustermann").unwrap();
        store.report_accounts(id, &[reported("DE00123456780000000001", None, None)]).unwrap();
        store.set_session(id, Some("not json any more")).unwrap();
        // The app found it unreadable and drops it; the connection and its accounts stay.
        store.set_session(id, None).unwrap();
        assert_eq!(store.session(id).unwrap(), None);
        assert_eq!(store.connections().unwrap().len(), 1);
        assert_eq!(store.connection_accounts(id).unwrap().len(), 1);
    }
}
