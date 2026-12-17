//! Accounts, imported transactions, balances and transfer links (add-camt-import design D2–D6).

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use restgeld_core::{
    Account, AccountId, AccountKind, Balance, BalanceKind, Currency, Money, Transaction, TransactionData, TransactionId,
};
use rusqlite::{OptionalExtension, Row, params};
use sha2::{Digest, Sha256};

use crate::{ConnectionId, Store, StoreError};

/// Days within which a transfer's counterpart must be booked.
pub const TRANSFER_WINDOW_DAYS: i64 = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewAccount {
    pub identifier: String,
    pub name: String,
    pub kind: AccountKind,
    pub settlement_account: Option<AccountId>,
    pub currency: Currency,
}

/// One file's worth of data for one account.
#[derive(Clone, Debug, Default)]
pub struct ImportBatch<'a> {
    pub file_name: &'a str,
    pub archive_name: Option<&'a str>,
    pub file_sha256: &'a str,
    /// When the bank created the export (`YYYY-MM-DDTHH:MM:SS`): a balance of the same date and
    /// kind from an older export does not replace one from a newer export.
    pub created_at: Option<&'a str>,
    pub balances: &'a [Balance],
    pub transactions: &'a [TransactionData],
    pub pending_skipped: usize,
}

/// The format an account is fetched in from the bank.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FetchFormat {
    Camt,
    Mt940,
}

impl FetchFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Camt => "camt",
            Self::Mt940 => "mt940",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "camt" => Some(Self::Camt),
            "mt940" => Some(Self::Mt940),
            _ => None,
        }
    }
}

/// `imports.file_name` of a fetch starts with this, which no file name can: `fints://camt`.
pub const FETCH_MARKER: &str = "fints://";

/// One account's fetch from the bank, for [`Store::import_fetch`].
#[derive(Clone, Copy, Debug)]
pub struct AccountFetch<'a> {
    pub format: FetchFormat,
    pub connection: ConnectionId,
    /// The account as the connection lists it.
    pub identifier: &'a str,
    /// When it was fetched (`YYYY-MM-DDTHH:MM:SS`, the app's date): the next fetch of the account
    /// starts 14 days before.
    pub at: &'a str,
}

/// The latest import of an account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LastImport {
    /// `YYYY-MM-DDTHH:MM:SS`, local time.
    pub at: String,
    /// A fetch from the bank, not an export file.
    pub from_bank: bool,
}

/// The SHA-256 over the parts of a fetch in hexadecimal, for `imports.file_sha256`: each part is
/// followed by a separator, so moving bytes between parts changes it.
pub fn digest<'a>(parts: impl IntoIterator<Item = &'a [u8]>) -> String {
    let mut h = Sha256::new();
    for part in parts {
        h.update(part);
        h.update([0x1e]);
    }
    h.finalize().iter().fold(String::with_capacity(64), |mut s, b| {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn has_file_bookings(conn: &rusqlite::Connection, account: AccountId) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM imports WHERE account_id = ?1 AND file_name NOT LIKE ?2)",
        params![account.0, format!("{FETCH_MARKER}%")],
        |r| r.get(0),
    )
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImportCounts {
    pub read: usize,
    pub new: usize,
    pub duplicate: usize,
    pub pending_skipped: usize,
}

/// A possible credit-card settlement waiting for the user's confirmation (accounts spec).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettlementCandidate {
    pub card_account: AccountId,
    /// Debit on the settlement (checking) account.
    pub debit: Transaction,
    /// Credit on the card account.
    pub credit: Transaction,
}

pub(crate) fn fmt_date(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

pub(crate) fn parse_date(s: &str) -> rusqlite::Result<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e)))
}

/// Stable identity of a booked transaction across exports (design D2). The bank reference is left
/// out on purpose: some banks change it between exports.
pub fn fingerprint(account: AccountId, t: &TransactionData) -> String {
    let mut h = Sha256::new();
    let mut put = |s: &str| {
        h.update(s.as_bytes());
        h.update([0x1f]);
    };
    put(&account.0.to_string());
    put(&fmt_date(t.booking_date));
    put(&t.value_date.map_or_else(String::new, fmt_date));
    put(&t.amount.cents().to_string());
    put(t.counterparty_iban.as_deref().unwrap_or(""));
    put(t.counterparty_name.as_deref().unwrap_or(""));
    put(t.end_to_end_id.as_deref().unwrap_or(""));
    put(t.mandate_ref.as_deref().unwrap_or(""));
    put(&t.normalised_remittance());
    h.finalize().iter().fold(String::with_capacity(64), |mut s, b| {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// Lowercased, whitespace-collapsed name used to remember a settlement counterparty.
pub fn normalise_party(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

const ACCOUNT_COLS: &str = "id, identifier, name, kind, settlement_account_id, settlement_counterparty, currency";

fn account_from_row(r: &Row) -> rusqlite::Result<Account> {
    let kind: String = r.get(3)?;
    Ok(Account {
        id: AccountId(r.get(0)?),
        identifier: r.get(1)?,
        name: r.get(2)?,
        kind: AccountKind::parse(&kind).unwrap_or(AccountKind::Other),
        settlement_account: r.get::<_, Option<i64>>(4)?.map(AccountId),
        settlement_counterparty: r.get(5)?,
        currency: r.get(6)?,
    })
}

const TX_COLS: &str = "t.id, t.account_id, t.booking_date, t.value_date, t.amount_cents, t.currency, \
    t.counterparty_name, t.counterparty_iban, t.ultimate_counterparty, t.creditor_id, t.mandate_ref, \
    t.end_to_end_id, t.bank_ref, t.remittance, t.entry_info, t.bank_tx_code, t.purpose_code, t.is_transfer, \
    (SELECT CASE WHEN l.tx_a = t.id THEN l.tx_b ELSE l.tx_a END FROM transfer_links l WHERE l.tx_a = t.id OR l.tx_b = t.id)";

fn tx_from_row(r: &Row) -> rusqlite::Result<Transaction> {
    let value_date: Option<String> = r.get(3)?;
    Ok(Transaction {
        id: TransactionId(r.get(0)?),
        account_id: AccountId(r.get(1)?),
        data: TransactionData {
            booking_date: parse_date(&r.get::<_, String>(2)?)?,
            value_date: value_date.as_deref().map(parse_date).transpose()?,
            amount: Money::from_cents(r.get(4)?),
            currency: r.get(5)?,
            counterparty_name: r.get(6)?,
            counterparty_iban: r.get(7)?,
            ultimate_counterparty: r.get(8)?,
            creditor_id: r.get(9)?,
            mandate_ref: r.get(10)?,
            end_to_end_id: r.get(11)?,
            bank_ref: r.get(12)?,
            remittance: r.get(13)?,
            entry_info: r.get(14)?,
            bank_tx_code: r.get(15)?,
            purpose_code: r.get(16)?,
        },
        is_transfer: r.get::<_, i64>(17)? != 0,
        transfer_peer: r.get::<_, Option<i64>>(18)?.map(TransactionId),
    })
}

impl Store {
    // ------------------------------------------------------------------ accounts

    pub fn accounts(&self) -> Result<Vec<Account>, StoreError> {
        let mut st = self.conn().prepare(&format!("SELECT {ACCOUNT_COLS} FROM accounts ORDER BY id"))?;
        Ok(st.query_map([], account_from_row)?.collect::<Result<_, _>>()?)
    }

    pub fn account(&self, id: AccountId) -> Result<Option<Account>, StoreError> {
        Ok(self
            .conn()
            .query_row(&format!("SELECT {ACCOUNT_COLS} FROM accounts WHERE id = ?1"), [id.0], account_from_row)
            .optional()?)
    }

    pub fn account_by_identifier(&self, identifier: &str) -> Result<Option<Account>, StoreError> {
        let compact: String = identifier.split_whitespace().collect();
        Ok(self
            .conn()
            .query_row(
                &format!("SELECT {ACCOUNT_COLS} FROM accounts WHERE identifier = ?1"),
                [compact],
                account_from_row,
            )
            .optional()?)
    }

    pub fn create_account(&self, new: &NewAccount) -> Result<Account, StoreError> {
        let compact: String = new.identifier.split_whitespace().collect();
        self.conn().execute(
            "INSERT INTO accounts (identifier, name, kind, settlement_account_id, currency) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![compact, new.name, new.kind.as_str(), new.settlement_account.map(|a| a.0), new.currency.code()],
        )?;
        let id = AccountId(self.conn().last_insert_rowid());
        Ok(self.account(id)?.expect("just inserted"))
    }

    pub fn rename_account(&self, id: AccountId, name: &str) -> Result<(), StoreError> {
        self.conn().execute("UPDATE accounts SET name = ?2 WHERE id = ?1", params![id.0, name])?;
        Ok(())
    }

    pub fn set_settlement_account(&self, card: AccountId, settlement: Option<AccountId>) -> Result<(), StoreError> {
        self.conn().execute(
            "UPDATE accounts SET settlement_account_id = ?2 WHERE id = ?1",
            params![card.0, settlement.map(|a| a.0)],
        )?;
        Ok(())
    }

    /// Number of transactions that deleting the account would remove.
    pub fn transaction_count(&self, id: AccountId) -> Result<usize, StoreError> {
        let n: i64 =
            self.conn().query_row("SELECT count(*) FROM transactions WHERE account_id = ?1", [id.0], |r| r.get(0))?;
        Ok(n as usize)
    }

    /// Deletes the account with its transactions, balances and links; linked counterparts on
    /// other accounts are no longer transfers. Bank connections untick it and forget its fetches,
    /// so ticked again it is fetched as at first (bank-sync: Start over from the bank).
    pub fn delete_account(&mut self, id: AccountId) -> Result<(), StoreError> {
        let tx = self.conn_mut().transaction()?;
        let identifier: Option<String> =
            tx.query_row("SELECT identifier FROM accounts WHERE id = ?1", [id.0], |r| r.get(0)).optional()?;
        if let Some(identifier) = identifier {
            crate::bank::forget_account(&tx, &identifier)?;
        }
        // Peers on other accounts of links that touch this account stop being transfers.
        tx.execute(
            "UPDATE transactions SET is_transfer = 0
             WHERE account_id != ?1 AND id IN (
                SELECT tx_a FROM transfer_links WHERE tx_b IN (SELECT id FROM transactions WHERE account_id = ?1)
                UNION
                SELECT tx_b FROM transfer_links WHERE tx_a IN (SELECT id FROM transactions WHERE account_id = ?1))",
            [id.0],
        )?;
        // So do bookings marked by their counterparty IBAN alone: it is no own account any more.
        tx.execute(
            "UPDATE transactions SET is_transfer = 0
             WHERE account_id != ?1 AND counterparty_iban = (SELECT identifier FROM accounts WHERE id = ?1)",
            [id.0],
        )?;
        // Cascades to transactions, balances, imports and their links.
        tx.execute("DELETE FROM accounts WHERE id = ?1", [id.0])?;
        tx.commit()?;
        Ok(())
    }

    // ------------------------------------------------------------------ import

    /// Imports one file's data for one account in a single database transaction
    /// (statement-import: Atomic per file, No duplicates). An account that is fetched as MT940
    /// takes no files (bank-sync: Either fetch or files for MT940 accounts).
    pub fn import_batch(&mut self, account: AccountId, batch: &ImportBatch) -> Result<ImportCounts, StoreError> {
        self.import(account, batch, None)
    }

    /// Imports one fetch of one account from the bank, all its parts as one statement, and notes
    /// the fetch at the connection, in a single database transaction (bank-sync: No duplicates
    /// across fetch and file, Atomic per account, Fetch period). The format of the first fetch
    /// stays the account's format; `batch.file_name` is replaced by the fetch marker.
    pub fn import_fetch(
        &mut self,
        account: AccountId,
        fetch: &AccountFetch,
        batch: &ImportBatch,
    ) -> Result<ImportCounts, StoreError> {
        self.import(account, batch, Some(fetch))
    }

    /// The format the account is fetched in, once it was fetched.
    pub fn fetched_as(&self, account: AccountId) -> Result<Option<FetchFormat>, StoreError> {
        let format: Option<Option<String>> = self
            .conn()
            .query_row("SELECT fetched_as FROM accounts WHERE id = ?1", [account.0], |r| r.get(0))
            .optional()?;
        Ok(format.flatten().as_deref().and_then(FetchFormat::parse))
    }

    /// Whether the account holds bookings that came from export files.
    pub fn has_file_bookings(&self, account: AccountId) -> Result<bool, StoreError> {
        Ok(has_file_bookings(self.conn(), account)?)
    }

    fn import(
        &mut self,
        account: AccountId,
        batch: &ImportBatch,
        fetch: Option<&AccountFetch>,
    ) -> Result<ImportCounts, StoreError> {
        let now = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string();
        let tx = self.conn_mut().transaction()?;
        let fetched_as: Option<String> =
            tx.query_row("SELECT fetched_as FROM accounts WHERE id = ?1", [account.0], |r| r.get(0))?;
        let fetched_as = fetched_as.as_deref().and_then(FetchFormat::parse);
        let file_name = match fetch.map(|f| f.format) {
            // The same booking reads differently in MT940 and in a CAMT file, so the fingerprint
            // cannot tell that it is one booking: such an account has one source only.
            None if fetched_as == Some(FetchFormat::Mt940) => return Err(StoreError::FilledFromBank),
            None => batch.file_name.to_owned(),
            Some(format) => {
                if fetched_as.is_some_and(|fixed| fixed != format) {
                    return Err(StoreError::FormatFixed);
                }
                if format == FetchFormat::Mt940 && has_file_bookings(&tx, account)? {
                    return Err(StoreError::HasFileBookings);
                }
                tx.execute("UPDATE accounts SET fetched_as = ?2 WHERE id = ?1", params![account.0, format.as_str()])?;
                format!("{FETCH_MARKER}{}", format.as_str())
            }
        };
        tx.execute(
            "INSERT INTO imports (account_id, file_name, archive_name, file_sha256, imported_at, read, new, duplicate, pending_skipped)
             VALUES (?1, ?2, ?3, ?4, ?5, 0, 0, 0, ?6)",
            params![account.0, file_name, batch.archive_name, batch.file_sha256, now, batch.pending_skipped as i64],
        )?;
        let import_id = tx.last_insert_rowid();
        let mut counts = ImportCounts {
            read: batch.transactions.len(),
            pending_skipped: batch.pending_skipped,
            ..ImportCounts::default()
        };
        let mut seen: HashMap<String, i64> = HashMap::new();
        {
            let mut insert = tx.prepare(
                "INSERT OR IGNORE INTO transactions (account_id, booking_date, value_date, amount_cents, currency,
                    counterparty_name, counterparty_iban, ultimate_counterparty, creditor_id, mandate_ref,
                    end_to_end_id, bank_ref, remittance, entry_info, bank_tx_code, purpose_code,
                    fingerprint, ordinal, import_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)",
            )?;
            for t in batch.transactions {
                let fp = fingerprint(account, t);
                let ordinal = seen.entry(fp.clone()).and_modify(|n| *n += 1).or_insert(0);
                let inserted = insert.execute(params![
                    account.0,
                    fmt_date(t.booking_date),
                    t.value_date.map(fmt_date),
                    t.amount.cents(),
                    t.currency,
                    t.counterparty_name,
                    t.counterparty_iban,
                    t.ultimate_counterparty,
                    t.creditor_id,
                    t.mandate_ref,
                    t.end_to_end_id,
                    t.bank_ref,
                    t.remittance,
                    t.entry_info,
                    t.bank_tx_code,
                    t.purpose_code,
                    fp,
                    *ordinal,
                    import_id,
                ])?;
                if inserted == 1 { counts.new += 1 } else { counts.duplicate += 1 }
            }
            let mut bal = tx.prepare(
                "INSERT INTO balances (account_id, date, amount_cents, kind, created_at) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(account_id, date, kind) DO UPDATE
                 SET amount_cents = excluded.amount_cents, created_at = excluded.created_at
                 WHERE balances.created_at IS NULL OR excluded.created_at IS NULL
                    OR excluded.created_at >= balances.created_at",
            )?;
            for b in batch.balances {
                bal.execute(params![account.0, fmt_date(b.date), b.amount.cents(), b.kind.as_str(), batch.created_at])?;
            }
        }
        tx.execute(
            "UPDATE imports SET read = ?2, new = ?3, duplicate = ?4 WHERE id = ?1",
            params![import_id, counts.read as i64, counts.new as i64, counts.duplicate as i64],
        )?;
        if let Some(fetch) = fetch {
            crate::bank::note_account_fetch(&tx, fetch.connection, fetch.identifier, fetch.at)?;
        }
        tx.commit()?;
        Ok(counts)
    }

    /// When the latest import of an account ran, and whether it was a fetch from the bank.
    pub fn last_import(&self, account: AccountId) -> Result<Option<LastImport>, StoreError> {
        Ok(self
            .conn()
            .query_row(
                "SELECT imported_at, file_name FROM imports WHERE account_id = ?1
                 ORDER BY imported_at DESC, id DESC LIMIT 1",
                [account.0],
                |r| {
                    let file_name: String = r.get(1)?;
                    Ok(LastImport { at: r.get(0)?, from_bank: file_name.starts_with(FETCH_MARKER) })
                },
            )
            .optional()?)
    }

    // ------------------------------------------------------------------ balances

    pub fn set_manual_balance(&self, account: AccountId, date: NaiveDate, amount: Money) -> Result<(), StoreError> {
        self.conn().execute(
            "INSERT INTO balances (account_id, date, amount_cents, kind) VALUES (?1, ?2, ?3, 'manual')
             ON CONFLICT(account_id, date, kind) DO UPDATE SET amount_cents = excluded.amount_cents",
            params![account.0, fmt_date(date), amount.cents()],
        )?;
        Ok(())
    }

    /// The newest end-of-day balance (accounts: Account balance). On the same date a closing
    /// balance beats an interim one, and both beat a manual one.
    pub fn current_balance(&self, account: AccountId) -> Result<Option<Balance>, StoreError> {
        Ok(self
            .conn()
            .query_row(
                "SELECT date, amount_cents, kind FROM balances WHERE account_id = ?1 AND kind != 'opening'
                 ORDER BY date DESC, CASE kind WHEN 'closing' THEN 0 WHEN 'interim' THEN 1 ELSE 2 END LIMIT 1",
                [account.0],
                |r| {
                    let kind: String = r.get(2)?;
                    Ok(Balance {
                        date: parse_date(&r.get::<_, String>(0)?)?,
                        amount: Money::from_cents(r.get(1)?),
                        kind: BalanceKind::parse(&kind).unwrap_or(BalanceKind::Manual),
                    })
                },
            )
            .optional()?)
    }

    /// End-of-day balances from `from` to the anchor date, reconstructed backwards from the
    /// current balance by subtracting booked transactions (design D4).
    pub fn daily_history(&self, account: AccountId, from: NaiveDate) -> Result<Vec<(NaiveDate, Money)>, StoreError> {
        let Some(anchor) = self.current_balance(account)? else { return Ok(vec![]) };
        let mut per_day: HashMap<NaiveDate, Money> = HashMap::new();
        let mut st = self.conn().prepare(
            "SELECT booking_date, sum(amount_cents) FROM transactions WHERE account_id = ?1 AND booking_date > ?2
             AND booking_date <= ?3 GROUP BY booking_date",
        )?;
        let rows = st.query_map(params![account.0, fmt_date(from), fmt_date(anchor.date)], |r| {
            Ok((parse_date(&r.get::<_, String>(0)?)?, Money::from_cents(r.get(1)?)))
        })?;
        for row in rows {
            let (d, m) = row?;
            per_day.insert(d, m);
        }
        let mut out = vec![];
        let mut balance = anchor.amount;
        let mut day = anchor.date;
        while day >= from {
            out.push((day, balance));
            balance -= per_day.get(&day).copied().unwrap_or(Money::ZERO);
            day = day.pred_opt().expect("date in range");
        }
        out.reverse();
        Ok(out)
    }

    // ------------------------------------------------------------------ transactions

    /// Transactions newest first, optionally of one account.
    pub fn transactions(&self, account: Option<AccountId>) -> Result<Vec<Transaction>, StoreError> {
        let sql = format!(
            "SELECT {TX_COLS} FROM transactions t WHERE ?1 IS NULL OR t.account_id = ?1 ORDER BY t.booking_date DESC, t.id DESC"
        );
        let mut st = self.conn().prepare(&sql)?;
        Ok(st.query_map([account.map(|a| a.0)], tx_from_row)?.collect::<Result<_, _>>()?)
    }

    /// The transactions a bank fetch stored, as opposed to export files; for the check tools.
    pub fn fetched_transactions(&self) -> Result<HashSet<TransactionId>, StoreError> {
        let mut st = self.conn().prepare(
            "SELECT t.id FROM transactions t JOIN imports i ON i.id = t.import_id WHERE i.file_name LIKE ?1",
        )?;
        let ids = st.query_map([format!("{FETCH_MARKER}%")], |r| r.get(0).map(TransactionId))?;
        Ok(ids.collect::<Result<_, _>>()?)
    }

    pub fn transaction(&self, id: TransactionId) -> Result<Option<Transaction>, StoreError> {
        Ok(self
            .conn()
            .query_row(&format!("SELECT {TX_COLS} FROM transactions t WHERE t.id = ?1"), [id.0], tx_from_row)
            .optional()?)
    }

    // ------------------------------------------------------------------ transfers

    fn overridden(&self, id: TransactionId) -> Result<bool, StoreError> {
        Ok(self
            .conn()
            .query_row("SELECT count(*) FROM transfer_overrides WHERE tx_id = ?1", [id.0], |r| r.get::<_, i64>(0))?
            > 0)
    }

    fn linked(&self, id: TransactionId) -> Result<bool, StoreError> {
        Ok(self.conn().query_row("SELECT count(*) FROM transfer_links WHERE tx_a = ?1 OR tx_b = ?1", [id.0], |r| {
            r.get::<_, i64>(0)
        })? > 0)
    }

    fn link(&self, a: TransactionId, b: TransactionId, origin: &str) -> Result<(), StoreError> {
        self.conn().execute(
            "INSERT INTO transfer_links (tx_a, tx_b, origin) VALUES (?1, ?2, ?3)",
            params![a.0, b.0, origin],
        )?;
        self.conn().execute("UPDATE transactions SET is_transfer = 1 WHERE id IN (?1, ?2)", params![a.0, b.0])?;
        Ok(())
    }

    /// Unlinked transactions of exactly `-amount` in `t`'s currency on `account` within the
    /// transfer window, nearest date first. With `back_to` (the identifier of `t`'s account) a
    /// candidate whose counterparty IBAN names another account is no peer, and one that names
    /// `back_to` comes first.
    fn counterparts(
        &self,
        account: AccountId,
        t: &Transaction,
        back_to: Option<&str>,
    ) -> Result<Vec<Transaction>, StoreError> {
        let mut found = self.counterparts_by_amount(account, t)?;
        if let Some(back) = back_to {
            found.retain(|c| c.data.counterparty_iban.as_deref().is_none_or(|iban| iban == back));
            found.sort_by_key(|c| c.data.counterparty_iban.as_deref() != Some(back));
        }
        Ok(found)
    }

    fn counterparts_by_amount(&self, account: AccountId, t: &Transaction) -> Result<Vec<Transaction>, StoreError> {
        let lo = t.data.booking_date - chrono::Days::new(TRANSFER_WINDOW_DAYS as u64);
        let hi = t.data.booking_date + chrono::Days::new(TRANSFER_WINDOW_DAYS as u64);
        let sql = format!(
            "SELECT {TX_COLS} FROM transactions t WHERE t.account_id = ?1 AND t.amount_cents = ?2
             AND t.booking_date BETWEEN ?3 AND ?4 AND t.currency = ?6
             AND NOT EXISTS (SELECT 1 FROM transfer_links l WHERE l.tx_a = t.id OR l.tx_b = t.id)
             AND NOT EXISTS (SELECT 1 FROM transfer_overrides o WHERE o.tx_id = t.id)
             ORDER BY abs(julianday(t.booking_date) - julianday(?5))"
        );
        let mut st = self.conn().prepare(&sql)?;
        let rows = st.query_map(
            params![
                account.0,
                -t.data.amount.cents(),
                fmt_date(lo),
                fmt_date(hi),
                fmt_date(t.data.booking_date),
                t.data.currency
            ],
            tx_from_row,
        )?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Links transfers after an import (accounts: Transfer linking by IBAN, Credit-card
    /// settlement linking) in one savepoint. Returns the number of new links.
    pub fn link_transfers(&mut self) -> Result<usize, StoreError> {
        self.conn().execute_batch("SAVEPOINT link_transfers")?;
        match self.link_transfers_in_savepoint() {
            Ok(n) => {
                self.conn().execute_batch("RELEASE link_transfers")?;
                Ok(n)
            }
            Err(e) => {
                let _ = self.conn().execute_batch("ROLLBACK TO link_transfers; RELEASE link_transfers");
                Err(e)
            }
        }
    }

    fn link_transfers_in_savepoint(&mut self) -> Result<usize, StoreError> {
        let accounts = self.accounts()?;
        let by_iban: HashMap<&str, &Account> = accounts.iter().map(|a| (a.identifier.as_str(), a)).collect();
        let identifier: HashMap<AccountId, &str> = accounts.iter().map(|a| (a.id, a.identifier.as_str())).collect();
        let mut new_links = 0;

        // Own-IBAN transfers. Links made earlier in this loop are not in the snapshot: ask the
        // database, or a peer would be linked a second time.
        for t in self.transactions(None)? {
            let Some(iban) = t.data.counterparty_iban.as_deref() else { continue };
            let Some(other) = by_iban.get(iban) else { continue };
            // Money to an own account in another currency leaves the counted accounts: spending.
            if other.currency != t.data.currency {
                continue;
            }
            let other = other.id;
            if other == t.account_id || self.linked(t.id)? || self.overridden(t.id)? {
                continue;
            }
            let back = identifier.get(&t.account_id).copied();
            if let Some(peer) = self.counterparts(other, &t, back)?.into_iter().next() {
                self.link(t.id, peer.id, "auto")?;
                new_links += 1;
            } else if !t.is_transfer {
                self.conn().execute("UPDATE transactions SET is_transfer = 1 WHERE id = ?1", [t.id.0])?;
            }
        }

        // Credit-card settlements with a remembered counterparty.
        for card in accounts.iter().filter(|a| a.kind == AccountKind::CreditCard) {
            let (Some(settle), Some(remembered)) = (card.settlement_account, card.settlement_counterparty.as_deref())
            else {
                continue;
            };
            for credit in self.transactions(Some(card.id))? {
                if !credit.data.amount.is_negative() && !self.linked(credit.id)? && !self.overridden(credit.id)? {
                    let matching = self
                        .counterparts(settle, &credit, None)?
                        .into_iter()
                        .find(|d| settlement_key(d).is_some_and(|k| k == remembered));
                    if let Some(debit) = matching {
                        self.link(debit.id, credit.id, "auto")?;
                        new_links += 1;
                    }
                }
            }
        }
        Ok(new_links)
    }

    /// Settlement pairs to confirm on "Accounts": only for cards without a remembered counterparty.
    pub fn settlement_candidates(&self) -> Result<Vec<SettlementCandidate>, StoreError> {
        let mut out = vec![];
        for card in self.accounts()?.into_iter().filter(|a| a.kind == AccountKind::CreditCard) {
            let Some(settle) = card.settlement_account else { continue };
            if card.settlement_counterparty.is_some() {
                continue;
            }
            for credit in self.transactions(Some(card.id))? {
                if credit.data.amount.is_negative() || credit.transfer_peer.is_some() || self.overridden(credit.id)? {
                    continue;
                }
                if let Some(debit) =
                    self.counterparts(settle, &credit, None)?.into_iter().find(|d| settlement_key(d).is_some())
                {
                    out.push(SettlementCandidate { card_account: card.id, debit, credit });
                }
            }
        }
        Ok(out)
    }

    /// The user confirmed a settlement pair: link it, remember the counterparty, link the rest.
    pub fn confirm_settlement(&mut self, c: &SettlementCandidate) -> Result<usize, StoreError> {
        let key = settlement_key(&c.debit).ok_or(StoreError::Sqlite(rusqlite::Error::InvalidQuery))?;
        self.conn().execute(
            "UPDATE accounts SET settlement_counterparty = ?2 WHERE id = ?1",
            params![c.card_account.0, key],
        )?;
        let linked_now = !self.linked(c.debit.id)? && !self.linked(c.credit.id)?;
        if linked_now {
            self.link(c.debit.id, c.credit.id, "manual")?;
        }
        Ok(usize::from(linked_now) + self.link_transfers()?)
    }

    /// Removes a transfer link (or transfer mark) for good (accounts: Manual link and unlink).
    pub fn unlink_transfer(&mut self, id: TransactionId) -> Result<(), StoreError> {
        let peer = self.transaction(id)?.and_then(|t| t.transfer_peer);
        let tx = self.conn_mut().transaction()?;
        tx.execute("DELETE FROM transfer_links WHERE tx_a = ?1 OR tx_b = ?1", [id.0])?;
        for t in std::iter::once(id).chain(peer) {
            tx.execute("UPDATE transactions SET is_transfer = 0 WHERE id = ?1", [t.0])?;
            tx.execute("INSERT OR REPLACE INTO transfer_overrides (tx_id, state) VALUES (?1, 'not_transfer')", [t.0])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Links two opposite transactions of own accounts by hand. Former peers of either stop being
    /// transfers, unless their counterparty IBAN still names an own account of their currency.
    pub fn link_transfer_manually(&mut self, a: TransactionId, b: TransactionId) -> Result<(), StoreError> {
        let tx = self.conn_mut().transaction()?;
        tx.execute("DELETE FROM transfer_overrides WHERE tx_id IN (?1, ?2)", params![a.0, b.0])?;
        tx.execute(
            "UPDATE transactions SET is_transfer = 0
             WHERE id NOT IN (?1, ?2)
               AND id IN (SELECT tx_a FROM transfer_links WHERE tx_b IN (?1, ?2)
                          UNION SELECT tx_b FROM transfer_links WHERE tx_a IN (?1, ?2))
               AND (counterparty_iban IS NULL OR counterparty_iban NOT IN (
                   SELECT a.identifier FROM accounts a WHERE a.currency = transactions.currency))",
            params![a.0, b.0],
        )?;
        tx.execute("DELETE FROM transfer_links WHERE tx_a IN (?1, ?2) OR tx_b IN (?1, ?2)", params![a.0, b.0])?;
        tx.execute("INSERT INTO transfer_links (tx_a, tx_b, origin) VALUES (?1, ?2, 'manual')", params![a.0, b.0])?;
        tx.execute("UPDATE transactions SET is_transfer = 1 WHERE id IN (?1, ?2)", params![a.0, b.0])?;
        tx.commit()?;
        Ok(())
    }
}

/// What identifies a settlement debit's counterparty: IBAN, else the normalised name.
pub fn settlement_key(debit: &Transaction) -> Option<String> {
    if !debit.data.amount.is_negative() {
        return None;
    }
    debit
        .data
        .counterparty_iban
        .clone()
        .or_else(|| debit.data.counterparty_name.as_deref().map(normalise_party))
        .or_else(|| debit.data.remittance.as_deref().map(normalise_party))
}
