//! bank-sync scenarios at the storage level: a fetch as one statement, no duplicates across
//! fetch and file, and the one-source rule for accounts fetched as MT940.

use chrono::NaiveDate;
use restgeld_core::{AccountId, AccountKind, Currency, Money, TransactionData};
use restgeld_store::{FETCH_MARKER, FetchFormat, ImportBatch, ImportCounts, NewAccount, Store, StoreError};

fn tx(month: u32, day: u32, cents: i64, name: &str) -> TransactionData {
    let date = NaiveDate::from_ymd_opt(2026, month, day).unwrap();
    TransactionData {
        booking_date: date,
        value_date: Some(date),
        amount: Money::from_cents(cents),
        currency: "EUR".into(),
        counterparty_name: Some(name.into()),
        remittance: Some(format!("{name} {month}/{day}")),
        ..TransactionData::default()
    }
}

fn store() -> (Store, AccountId) {
    let store = Store::open_in_memory().unwrap();
    let new = NewAccount {
        identifier: "DE00123456780000000001".into(),
        name: "Giro".into(),
        kind: AccountKind::Checking,
        settlement_account: None,
        currency: Currency::EUR,
    };
    let account = store.create_account(&new).unwrap().id;
    (store, account)
}

fn batch(transactions: &[TransactionData]) -> ImportBatch<'_> {
    ImportBatch { file_name: "export.xml", file_sha256: "x", transactions, ..ImportBatch::default() }
}

fn file(store: &mut Store, account: AccountId, transactions: &[TransactionData]) -> ImportCounts {
    store.import_batch(account, &batch(transactions)).unwrap()
}

fn fetch(store: &mut Store, account: AccountId, format: FetchFormat, transactions: &[TransactionData]) -> ImportCounts {
    store.import_fetch(account, format, &batch(transactions)).unwrap()
}

// bank-sync: No duplicates across fetch and file / Two identical coffees in two parts.
#[test]
fn two_identical_bookings_in_two_documents_are_both_kept() {
    let (mut store, account) = store();
    let coffee = tx(12, 3, -320, "Café am Eck");
    // The bank's answer came in two parts with one coffee each; the fetch is one statement.
    let answer = [tx(12, 2, -8500, "Stadtwerke"), coffee.clone(), coffee, tx(12, 4, -1099, "Spotify")];
    assert_eq!(fetch(&mut store, account, FetchFormat::Camt, &answer).new, 4);
    assert_eq!(store.transactions(Some(account)).unwrap().len(), 4);
}

#[test]
fn refetch_adds_none() {
    let (mut store, account) = store();
    let coffee = tx(12, 3, -320, "Café am Eck");
    let answer = [coffee.clone(), coffee];
    fetch(&mut store, account, FetchFormat::Camt, &answer);
    let again = fetch(&mut store, account, FetchFormat::Camt, &answer);
    assert_eq!((again.new, again.duplicate), (0, 2));
}

// bank-sync: File first, then fetch / Fetch first, then file.
#[test]
fn file_then_fetch_and_fetch_then_file_store_once() {
    let march = [tx(3, 5, -300, "C"), tx(3, 20, -400, "D")];
    let march_to_april = [tx(3, 5, -300, "C"), tx(3, 20, -400, "D"), tx(4, 2, -500, "E")];

    let (mut store, account) = store();
    file(&mut store, account, &march);
    let fetched = fetch(&mut store, account, FetchFormat::Camt, &march_to_april);
    assert_eq!((fetched.new, fetched.duplicate), (1, 2));

    let (mut store, account) = self::store();
    fetch(&mut store, account, FetchFormat::Camt, &march_to_april);
    let imported = file(&mut store, account, &march);
    assert_eq!((imported.new, imported.duplicate), (0, 2));
    assert_eq!(store.transactions(Some(account)).unwrap().len(), 3);
}

#[test]
fn fetched_transactions_are_told_from_file_ones() {
    let (mut store, account) = store();
    file(&mut store, account, &[tx(3, 5, -300, "C")]);
    // The file's booking comes again: it stays the file's.
    fetch(&mut store, account, FetchFormat::Camt, &[tx(3, 5, -300, "C"), tx(4, 2, -500, "E")]);
    let fetched = store.fetched_transactions().unwrap();
    let names: Vec<_> = store
        .transactions(Some(account))
        .unwrap()
        .into_iter()
        .filter(|t| fetched.contains(&t.id))
        .map(|t| t.data.counterparty_name.unwrap())
        .collect();
    assert_eq!(names, ["E"]);
}

// bank-sync: Overlapping MT940 fetches.
#[test]
fn overlapping_mt940_fetches_store_once() {
    let (mut store, account) = store();
    fetch(&mut store, account, FetchFormat::Mt940, &[tx(3, 1, -100, "A"), tx(3, 10, -200, "B"), tx(3, 20, -300, "C")]);
    let second = fetch(
        &mut store,
        account,
        FetchFormat::Mt940,
        &[tx(3, 10, -200, "B"), tx(3, 20, -300, "C"), tx(3, 31, -400, "D")],
    );
    assert_eq!((second.new, second.duplicate), (1, 2));
}

// bank-sync: Atomic per account.
#[test]
fn failing_document_stores_nothing_of_the_account() {
    let (mut store, account) = store();
    fetch(&mut store, account, FetchFormat::Camt, &[tx(3, 1, -100, "A")]);
    // A fetch in another format is refused as a whole: neither bookings nor the format change.
    let refused = store.import_fetch(account, FetchFormat::Mt940, &batch(&[tx(3, 2, -200, "B")]));
    assert!(matches!(refused, Err(StoreError::FormatFixed)));
    assert_eq!(store.transactions(Some(account)).unwrap().len(), 1);
    assert_eq!(store.fetched_as(account).unwrap(), Some(FetchFormat::Camt));
}

// bank-sync: Statement format.
#[test]
fn format_is_fixed_at_first_fetch() {
    let (mut store, account) = store();
    assert_eq!(store.fetched_as(account).unwrap(), None);
    fetch(&mut store, account, FetchFormat::Mt940, &[tx(3, 1, -100, "A")]);
    assert_eq!(store.fetched_as(account).unwrap(), Some(FetchFormat::Mt940));
    // Later the bank offers CAMT as well: the account stays MT940.
    let camt = store.import_fetch(account, FetchFormat::Camt, &batch(&[tx(3, 2, -200, "B")]));
    assert!(matches!(camt, Err(StoreError::FormatFixed)));
    fetch(&mut store, account, FetchFormat::Mt940, &[tx(3, 2, -200, "B")]);
    assert_eq!(store.fetched_as(account).unwrap(), Some(FetchFormat::Mt940));
}

// bank-sync: Fetch result (the account card says where its last import came from)
#[test]
fn last_import_tells_a_fetch_from_a_file() {
    let (mut store, account) = store();
    assert_eq!(store.last_import(account).unwrap(), None);
    file(&mut store, account, &[tx(3, 1, -100, "A")]);
    assert!(!store.last_import(account).unwrap().unwrap().from_bank);
    fetch(&mut store, account, FetchFormat::Camt, &[tx(3, 2, -200, "B")]);
    assert!(store.last_import(account).unwrap().unwrap().from_bank);
    file(&mut store, account, &[tx(3, 3, -300, "C")]);
    assert!(!store.last_import(account).unwrap().unwrap().from_bank, "the newest one counts");
}

#[test]
fn digest_tells_parts_apart() {
    let one = restgeld_store::digest([b"ab".as_slice(), b"c"]);
    assert_eq!(one.len(), 64);
    assert_ne!(one, restgeld_store::digest([b"a".as_slice(), b"bc"]));
    assert_eq!(one, restgeld_store::digest([b"ab".as_slice(), b"c"]));
}

// bank-sync: Either fetch or files for MT940 accounts / File for an MT940 account.
#[test]
fn file_for_mt940_account_is_skipped_with_reason() {
    let (mut store, account) = store();
    fetch(&mut store, account, FetchFormat::Mt940, &[tx(3, 1, -100, "A")]);
    let refused = store.import_batch(account, &batch(&[tx(3, 1, -100, "A"), tx(3, 2, -200, "B")]));
    assert!(matches!(refused, Err(StoreError::FilledFromBank)));
    assert_eq!(store.transactions(Some(account)).unwrap().len(), 1, "nothing of the file is stored");
}

// bank-sync: MT940 for an account with files / Start over from the bank.
#[test]
fn account_with_file_bookings_is_unavailable_for_mt940() {
    let (mut store, account) = store();
    assert!(!store.has_file_bookings(account).unwrap());
    file(&mut store, account, &[tx(3, 1, -100, "A")]);
    assert!(store.has_file_bookings(account).unwrap());
    let refused = store.import_fetch(account, FetchFormat::Mt940, &batch(&[tx(3, 1, -100, "A")]));
    assert!(matches!(refused, Err(StoreError::HasFileBookings)));
    assert_eq!(store.fetched_as(account).unwrap(), None, "the refused fetch fixed no format");

    // Deleting the account and creating it anew clears the way.
    store.delete_account(account).unwrap();
    let (mut store, account) = self::store();
    fetch(&mut store, account, FetchFormat::Mt940, &[tx(3, 1, -100, "A")]);
    assert!(!store.has_file_bookings(account).unwrap(), "a fetch is no file");
}

#[test]
fn camt_account_still_takes_files() {
    let (mut store, account) = store();
    fetch(&mut store, account, FetchFormat::Camt, &[tx(3, 1, -100, "A")]);
    assert_eq!(file(&mut store, account, &[tx(3, 2, -200, "B")]).new, 1);
    fetch(&mut store, account, FetchFormat::Camt, &[tx(3, 3, -300, "C")]);
    assert_eq!(store.transactions(Some(account)).unwrap().len(), 3);
    assert!(store.has_file_bookings(account).unwrap());
}

#[test]
fn a_file_cannot_pose_as_a_fetch() {
    let (mut store, account) = store();
    // Whatever a file is called, it counts as a file.
    let named = ImportBatch { file_name: "fints://camt", ..batch(&[]) };
    store.import_batch(account, &named).unwrap();
    assert!(FETCH_MARKER.contains('/'), "no file name holds a slash");
    assert_eq!(store.fetched_as(account).unwrap(), None, "a file fixes no fetch format");
}
