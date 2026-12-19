//! Import flow (statement-import, accounts): read files in the background, ask for unknown
//! accounts, store each file atomically, link transfers, refresh the cached ledger.

pub(crate) mod report;

use std::{collections::VecDeque, path::PathBuf};

use gpui::{AppContext as _, Context, Entity, SharedString};
use restgeld_camt::{InputError, Inputs, Statement};
use restgeld_core::{Account, AccountId, AccountKind, Balance, Currency, Transaction};
use restgeld_store::{
    ConnectionId, FetchFormat, ImportBatch, LastImport, NewAccount, SettlementCandidate, Store, StoreError,
    ledger::AccountFetch,
};
use rust_i18n::t;

use crate::{
    app::{FocusTarget, RestgeldApp},
    errors,
    text_input::TextInput,
};

/// Everything the screens show from the database, reloaded after each change. Every field but
/// `foreign` holds only accounts in the app's currency and their data, so nothing can add an
/// amount of another currency (currency: Accounts in another currency).
#[derive(Debug, Default, Clone)]
pub struct Ledger {
    pub accounts: Vec<Account>,
    pub balances: Vec<(AccountId, Option<Balance>)>,
    pub last_imports: Vec<(AccountId, Option<LastImport>)>,
    /// Accounts first fetched as MT940: filled from the bank only.
    pub bank_only: Vec<AccountId>,
    pub transactions: Vec<Transaction>,
    pub settlement_candidates: Vec<SettlementCandidate>,
    /// Accounts in another currency: shown on "Accounts" only.
    pub foreign: Vec<ForeignAccount>,
}

/// An account whose currency is not the app's, with what its card shows.
#[derive(Debug, Clone)]
pub struct ForeignAccount {
    pub account: Account,
    pub balance: Option<Balance>,
    pub transactions: usize,
    /// Planned entries that would go with it when it is deleted.
    pub planned: usize,
}

impl Ledger {
    pub fn load(store: &Store, currency: Currency) -> Result<Self, StoreError> {
        let (accounts, other): (Vec<Account>, Vec<Account>) =
            store.accounts()?.into_iter().partition(|a| a.currency == currency.code());
        let counted = |id: AccountId| accounts.iter().any(|a| a.id == id);
        let balances =
            accounts.iter().map(|a| Ok((a.id, store.current_balance(a.id)?))).collect::<Result<_, StoreError>>()?;
        let last_imports =
            accounts.iter().map(|a| Ok((a.id, store.last_import(a.id)?))).collect::<Result<_, StoreError>>()?;
        let mut bank_only = Vec::new();
        for account in &accounts {
            if store.fetched_as(account.id)? == Some(FetchFormat::Mt940) {
                bank_only.push(account.id);
            }
        }
        let planned = if other.is_empty() { vec![] } else { store.planned_entries()? };
        let foreign = other
            .into_iter()
            .map(|account| {
                Ok(ForeignAccount {
                    balance: store.current_balance(account.id)?,
                    transactions: store.transaction_count(account.id)?,
                    planned: planned.iter().filter(|r| r.entry.account == account.id).count(),
                    account,
                })
            })
            .collect::<Result<_, StoreError>>()?;
        let mut transactions = store.transactions(None)?;
        transactions.retain(|t| counted(t.account_id));
        let mut settlement_candidates = store.settlement_candidates()?;
        settlement_candidates.retain(|c| counted(c.card_account));
        Ok(Self { accounts, balances, last_imports, bank_only, transactions, settlement_candidates, foreign })
    }

    pub fn account(&self, id: AccountId) -> Option<&Account> {
        self.accounts.iter().find(|a| a.id == id)
    }

    pub fn balance(&self, id: AccountId) -> Option<Balance> {
        self.balances.iter().find(|(a, _)| *a == id).and_then(|(_, b)| *b)
    }

    pub fn last_import(&self, id: AccountId) -> Option<&LastImport> {
        self.last_imports.iter().find(|(a, _)| *a == id).and_then(|(_, d)| d.as_ref())
    }
}

/// One line of the import result list: a loose XML file, a whole ZIP, or one account fetched
/// from a bank.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportResultRow {
    pub name: String,
    pub inner_files: usize,
    pub accounts: Vec<String>,
    pub read: usize,
    pub new: usize,
    pub duplicate: usize,
    pub pending_skipped: usize,
    pub skipped: usize,
    pub errors: Vec<String>,
    /// What kind of file it is, for the problem report ([`report::ZIP`], [`report::FILE`]).
    pub what: &'static str,
    /// The errors as the problem report tells them: kinds only, no file data.
    pub problems: Vec<String>,
    /// Fetched from the bank named in `name` (bank-sync: Fetch result).
    pub fetched: bool,
    /// A new account of this connection's fetch: it waits for the new-account dialog, or after a
    /// fetch at start for the user to add it, until its statement is stored, refused or skipped.
    pub waiting: Option<ConnectionId>,
}

/// What a fetch at start got for accounts restgeld does not know yet. It waits apart from the
/// import, in memory only, until the user adds it or the connection's next fetch brings it again
/// (bank-sync: Fetch at start).
#[derive(Debug)]
pub struct Parked {
    pub connection: ConnectionId,
    pub bank: String,
    /// Each with the label of its result line.
    statements: Vec<(String, Queued)>,
}

#[derive(Debug)]
struct Queued {
    row: usize,
    file_name: String,
    archive_name: Option<String>,
    sha256: String,
    statement: Statement,
    /// Fetched from a bank: stored as a fetch, in its format (bank-sync: Same import as files).
    fetch: Option<FetchSource>,
}

/// One account of a fetch for the result list, by its place among the connection's accounts:
/// what was fetched, or its label and why it failed.
type FetchLine = (usize, Result<crate::banking::FetchedAccount, (String, String)>);

#[derive(Clone, Debug)]
struct FetchSource {
    connection: ConnectionId,
    /// The account as the connection lists it, and when it was fetched: noted with its bookings.
    listed: String,
    at: String,
    format: FetchFormat,
    /// The bank's name for the account, for the new-account dialog.
    product_name: Option<String>,
}

/// Why a statement was not stored: the text for the screen and the line for the problem report.
type Refusal = (String, &'static str);

/// What a run of stored statements gives back to the UI thread.
struct Stored {
    /// Per statement: result row, account name, counts or why it was refused.
    files: Vec<(usize, String, Result<restgeld_store::ImportCounts, Refusal>)>,
    linked: usize,
    /// Linking after the last statement failed.
    failed: Option<StoreError>,
    /// The ledger read after the last statement.
    ledger: Option<Ledger>,
}

impl Stored {
    /// The second connection could not be opened: every statement of the run says why.
    fn not_opened(run: Vec<(Account, Queued)>, e: &StoreError) -> Self {
        let files = run
            .into_iter()
            .map(|(account, q)| {
                let text = format!("{}: {}", q.file_name, errors::store_error(e));
                (q.row, account.name, Err((text, report::store_error(e))))
            })
            .collect();
        Self { files, linked: 0, failed: None, ledger: None }
    }
}

/// Stores each statement of `run` as one batch. After the last statement of the import
/// (`finish`) a card without settlement account gets the only checking account of its currency,
/// transfers are linked and the ledger is read.
fn store_run(store: &mut Store, run: Vec<(Account, Queued)>, finish: bool, currency: Currency) -> Stored {
    let files = run
        .into_iter()
        .map(|(account, q)| {
            let batch = ImportBatch {
                file_name: &q.file_name,
                archive_name: q.archive_name.as_deref(),
                file_sha256: &q.sha256,
                created_at: q.statement.created.as_deref(),
                balances: &q.statement.balances,
                transactions: &q.statement.transactions,
                pending_skipped: q.statement.skipped_pending,
            };
            let result = match &q.fetch {
                None => store
                    .import_batch(account.id, &batch)
                    .map_err(|e| (format!("{}: {}", q.file_name, errors::store_error(&e)), report::store_error(&e))),
                // One account's whole fetch as one statement, in one database transaction.
                Some(source) => {
                    let fetch = AccountFetch {
                        format: source.format,
                        connection: source.connection,
                        identifier: &source.listed,
                        at: &source.at,
                    };
                    store
                        .import_fetch(account.id, &fetch, &batch)
                        .map_err(|e| (errors::store_error(&e), report::store_error(&e)))
                }
            };
            (q.row, account.name, result)
        })
        .collect();
    let mut stored = Stored { files, linked: 0, failed: None, ledger: None };
    if !finish {
        return stored;
    }
    let settled = store.accounts().and_then(|accounts| {
        for card in accounts.iter().filter(|a| a.kind == AccountKind::CreditCard && a.settlement_account.is_none()) {
            let checking: Vec<AccountId> = accounts
                .iter()
                .filter(|a| a.kind == AccountKind::Checking && a.currency == card.currency)
                .map(|a| a.id)
                .collect();
            if let [only] = checking[..] {
                store.set_settlement_account(card.id, Some(only))?;
            }
        }
        Ok(())
    });
    match settled.and_then(|()| store.link_transfers()) {
        Ok(n) => stored.linked = n,
        Err(e) => stored.failed = Some(e),
    }
    stored.ledger = Ledger::load(store, currency).ok();
    stored
}

/// Inline "Rename" form on an account card.
#[allow(missing_debug_implementations)] // holds a GPUI subscription
pub struct RenameForm {
    pub account: AccountId,
    pub input: Entity<TextInput>,
    _sub: gpui::Subscription,
}

/// The "new account" dialog (accounts: New account dialog).
#[derive(Debug)]
pub struct NewAccountDraft {
    pub identifier: String,
    pub name: Entity<TextInput>,
    pub kind: AccountKind,
    pub settlement: Option<AccountId>,
    /// The generated name; while the field still holds it, a kind change renames too.
    pub default_name: String,
    /// Names of the existing accounts (for numbering).
    pub taken: Vec<String>,
    /// Checking accounts that can settle a card, including ones created earlier in this import.
    pub checking: Vec<(AccountId, String)>,
    /// More unknown accounts follow in this import (one of them may be the checking account).
    pub more_unknown: bool,
    /// From the file (currency: Account currency).
    pub currency: Currency,
}

#[derive(Debug, Default)]
pub struct ImportSession {
    queue: VecDeque<Queued>,
    pub rows: Vec<ImportResultRow>,
    pub transfers_linked: usize,
    pub running: bool,
    pub asking: Option<NewAccountDraft>,
    /// The statements come from a fetch, not from files.
    pub fetching: bool,
    /// Fetched accounts that could not be stored, or failed before.
    pub failed_accounts: usize,
}

impl ImportSession {
    /// A statement could not be stored; a fetched account counts as failed. `problem` is the
    /// line for the problem report.
    fn fail_row(&mut self, row: usize, message: String, problem: &str) {
        if self.rows[row].fetched {
            self.failed_accounts += 1;
        }
        self.rows[row].waiting = None;
        self.rows[row].errors.push(message);
        self.rows[row].problems.push(problem.to_owned());
    }

    fn row_for(&mut self, name: &str, what: &'static str) -> usize {
        if let Some(i) = self.rows.iter().position(|r| r.name == name && !r.fetched) {
            return i;
        }
        self.rows.push(ImportResultRow { name: name.to_owned(), what, ..ImportResultRow::default() });
        self.rows.len() - 1
    }

    /// The problem report of this import's files, if one failed (statement-import: Problem report).
    pub fn report(&self) -> Option<String> {
        report::report(&self.rows)
    }

    /// A row of its own for one fetched account.
    fn fetch_row(&mut self, bank: &str, account: &str) -> usize {
        self.rows.push(ImportResultRow {
            name: bank.to_owned(),
            accounts: vec![account.to_owned()],
            fetched: true,
            ..ImportResultRow::default()
        });
        self.rows.len() - 1
    }

    /// Checking accounts before cards, so a new card can pick its settlement account right
    /// away. The sort is stable: the order stays otherwise.
    fn sort_queue(&mut self) {
        self.queue.make_contiguous().sort_by_key(|q| guess_kind(&q.statement.transactions) == AccountKind::CreditCard);
    }

    /// Queues the statements in the app's `currency`; one in another currency is reported and
    /// left out (currency: Import in the app's currency).
    fn fill(&mut self, inputs: Inputs, currency: Currency) {
        for f in inputs.failures {
            let archive = matches!(f.error, InputError::BrokenArchive(_) | InputError::NoStatements(_));
            let i = self.row_for(&f.file_name, if archive { report::ZIP } else { report::FILE });
            self.rows[i].errors.extend(errors::input_error(&f.error));
            self.rows[i].problems.push(report::input_error(&f.error));
        }
        for doc in inputs.documents {
            let label = doc.archive_name.clone().unwrap_or_else(|| doc.file_name.clone());
            let i = self.row_for(&label, if doc.archive_name.is_some() { report::ZIP } else { report::FILE });
            if doc.archive_name.is_some() {
                self.rows[i].inner_files += 1;
            }
            match doc.result {
                Err(e) => {
                    self.rows[i].errors.push(format!("{}: {}", doc.file_name, errors::camt_error(&e)));
                    self.rows[i].problems.push(report::camt_error(&e));
                }
                Ok(statements) => {
                    for statement in statements {
                        if let Some(other) = statement.currency.filter(|c| *c != currency) {
                            let text = t!(
                                "import.other_currency",
                                file = doc.file_name,
                                currency = other.code(),
                                setting = currency.code()
                            );
                            self.rows[i].errors.push(text.into_owned());
                            self.rows[i].problems.push(report::OTHER_CURRENCY.to_owned());
                            continue;
                        }
                        self.queue.push_back(Queued {
                            row: i,
                            file_name: doc.file_name.clone(),
                            archive_name: doc.archive_name.clone(),
                            sha256: doc.sha256.clone(),
                            statement,
                            fetch: None,
                        });
                    }
                }
            }
        }
        self.sort_queue();
    }
}

/// Kind a new account most likely has: GLS card exports carry no counterparty IBANs and hardly
/// any credits (only the monthly settlement).
pub fn guess_kind(transactions: &[restgeld_core::TransactionData]) -> AccountKind {
    let n = transactions.len();
    let credits = transactions.iter().filter(|t| !t.amount.is_negative()).count();
    if n >= 3 && credits * 4 < n && transactions.iter().all(|t| t.counterparty_iban.is_none()) {
        AccountKind::CreditCard
    } else {
        AccountKind::Checking
    }
}

/// The kind's name in the UI language ("Checking", "Credit card", "Other"), numbered from 2
/// when the name is taken.
pub fn default_account_name(kind: AccountKind, taken: &[String]) -> String {
    let base = crate::screens::accounts::kind_label(kind);
    if !taken.contains(&base) {
        return base;
    }
    // At most `taken.len()` names can be in the way.
    (2..=taken.len() + 2)
        .map(|n| format!("{base} {n}"))
        .find(|name| !taken.contains(name))
        .expect("one of len + 1 numbers is free")
}

impl RestgeldApp {
    /// Reloads everything the screens show from the database. On an error the screens keep what
    /// they showed, with a notice, instead of an empty ledger that looks like lost data.
    pub fn reload_ledger(&mut self) {
        if let Some(store) = &self.store {
            match Ledger::load(store, self.settings.currency) {
                Ok(ledger) => self.ledger = ledger,
                Err(e) => self.report_store_error("cannot load data", &e),
            }
        }
        // Which bank accounts can be fetched depends on the accounts and their imports.
        self.reload_banks();
        self.after_data_change();
    }

    /// Starts an import of the given files (dialog selection or drop).
    pub fn import_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() || self.import.running {
            return;
        }
        self.import = ImportSession { running: true, ..ImportSession::default() };
        cx.notify();
        let task = cx.background_spawn(async move { restgeld_camt::read_paths(&paths) });
        cx.spawn(async move |this, cx| {
            let inputs = task.await;
            let _ = this.update(cx, |this, cx| this.import_inputs(inputs, cx));
        })
        .detach();
    }

    /// Continues an import with files already read: queue their statements and store them,
    /// asking for unknown accounts on the way.
    pub fn import_inputs(&mut self, inputs: Inputs, cx: &mut Context<Self>) {
        self.import.running = true;
        self.import.fill(inputs, self.currency());
        self.process_import_queue(cx);
    }

    /// Stores what a fetch got, one statement per account, through the same queue as files
    /// (bank-sync: Same import as files, Fetch result). `failures` get a result line each. After
    /// a fetch `at_start` accounts restgeld does not know are parked for a notice, since that
    /// fetch opens no dialog. Returns the result rows of the fetch's accounts.
    pub(crate) fn import_fetched(
        &mut self,
        bank: &str,
        fetched: Vec<crate::banking::FetchedAccount>,
        failures: &[crate::banking::FailedAccount],
        clear: bool,
        at_start: bool,
        cx: &mut Context<Self>,
    ) -> std::ops::Range<usize> {
        if clear {
            self.import = ImportSession::default();
        }
        let first_row = self.import.rows.len();
        let currency = self.currency();
        let at = self.now();
        self.import.running = true;
        self.import.fetching = true;
        self.import.failed_accounts = failures.len();
        // One line per account, in the order of the connection's accounts.
        let mut lines: Vec<FetchLine> = failures
            .iter()
            .map(|(order, label, failure)| (*order, Err((label.clone(), errors::bank_failure(failure)))))
            .chain(fetched.into_iter().map(|account| (account.order, Ok(account))))
            .collect();
        lines.sort_by_key(|(order, _)| *order);
        let mut parked: Option<Parked> = None;
        for (_, line) in lines {
            let account = match line {
                Ok(account) => account,
                Err((label, reason)) => {
                    let row = self.import.fetch_row(bank, &label);
                    self.import.rows[row].errors.push(reason);
                    continue;
                }
            };
            let row = self.import.fetch_row(bank, &account.label);
            // As for files: nothing of another currency than the app's (currency: Import in the
            // app's currency).
            if let Some(other) = account.statement.currency.filter(|c| *c != currency) {
                let text = t!("import.fetch_currency", currency = other.code(), setting = currency.code());
                self.import.fail_row(row, text.into_owned(), report::OTHER_CURRENCY);
                continue;
            }
            let unknown = matches!(
                self.store.as_ref().map(|s| s.account_by_identifier(&account.statement.account_identifier)),
                Some(Ok(None))
            );
            let (connection, label) = (account.connection, account.label);
            let queued = Queued {
                row,
                file_name: String::new(),
                archive_name: None,
                sha256: account.sha256,
                statement: account.statement,
                fetch: Some(FetchSource {
                    connection,
                    listed: account.listed,
                    at: at.clone(),
                    format: account.format,
                    product_name: account.product_name,
                }),
            };
            // A new account waits for the new-account dialog, or after a fetch at start for the notice.
            if unknown {
                self.import.rows[row].waiting = Some(connection);
            }
            if at_start && unknown {
                let waiting =
                    parked.get_or_insert_with(|| Parked { connection, bank: bank.to_owned(), statements: Vec::new() });
                waiting.statements.push((label, queued));
            } else {
                self.import.queue.push_back(queued);
            }
        }
        if let Some(parked) = parked {
            self.banks.parked.retain(|p| p.connection != parked.connection);
            self.banks.parked.push(parked);
        }
        self.import.sort_queue();
        let rows = first_row..self.import.rows.len();
        cx.notify();
        self.process_import_queue(cx);
        rows
    }

    /// Opens the system file dialog (multi-select).
    pub fn pick_files(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(t!("accounts.pick").to_string().into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = this.update(cx, |this, cx| this.import_paths(paths, cx));
            }
        })
        .detach();
    }

    /// Imports queued statements until one needs a new-account answer. The questions stay on
    /// this thread; statements of known accounts are stored, transfers linked and the ledger
    /// read on the background executor with a second connection, so a large export does not
    /// freeze the window.
    pub fn process_import_queue(&mut self, cx: &mut Context<Self>) {
        let currency = self.currency();
        let Some(store) = self.store.as_ref() else { return };
        let mut run: Vec<(Account, Queued)> = Vec::new();
        while let Some(q) = self.import.queue.front() {
            match store.account_by_identifier(&q.statement.account_identifier) {
                // The account was made in another currency: its statement would mix two.
                Ok(Some(account)) if q.statement.currency.is_some_and(|c| c.code() != account.currency) => {
                    let q = self.import.queue.pop_front().expect("front exists");
                    let (name, account_currency, currency) = (account.name, account.currency, currency.code());
                    let text = if q.fetch.is_some() {
                        t!(
                            "import.fetch_account_currency",
                            account = name,
                            account_currency = account_currency,
                            currency = currency
                        )
                    } else {
                        let file = q.file_name.as_str();
                        t!(
                            "import.account_currency",
                            file = file,
                            account = name,
                            account_currency = account_currency,
                            currency = currency
                        )
                    };
                    self.import.fail_row(q.row, text.into_owned(), report::ACCOUNT_CURRENCY);
                }
                Ok(Some(account)) => {
                    let q = self.import.queue.pop_front().expect("front exists");
                    run.push((account, q));
                }
                // Store what is known first; the question comes when that is done.
                Ok(None) if !run.is_empty() => break,
                Ok(None) => {
                    if self.import.asking.is_none() {
                        let ident = q.statement.account_identifier.clone();
                        let kind = guess_kind(&q.statement.transactions);
                        // Without amounts a statement names no currency; then it is the app's.
                        let account_currency = q.statement.currency.unwrap_or(currency);
                        let accounts = store.accounts().unwrap_or_default();
                        let taken: Vec<String> = accounts.iter().map(|a| a.name.clone()).collect();
                        // A fetched account has the bank's name for it, which a change of the kind
                        // keeps; only the kind's own name follows the kind.
                        let product = q.fetch.as_ref().and_then(|f| f.product_name.clone());
                        let product = product
                            .map(|name| name.trim().to_owned())
                            .filter(|name| !name.is_empty() && !taken.contains(name));
                        let default_name = default_account_name(kind, &taken);
                        let prefill = product.clone().unwrap_or_else(|| default_name.clone());
                        let default_name = if product.is_some() { String::new() } else { default_name };
                        // Read from the store, not the cached ledger: accounts created earlier in
                        // this import must be offered right away.
                        let checking: Vec<(AccountId, String)> = accounts
                            .iter()
                            .filter(|a| a.kind == AccountKind::Checking && a.currency == account_currency.code())
                            .map(|a| (a.id, a.name.clone()))
                            .collect();
                        let settlement = checking.first().map(|(id, _)| *id);
                        // Another unknown account still waiting in this import may be the
                        // checking account: then "none yet" is not worth a word.
                        let more_unknown = self.import.queue.iter().any(|o| {
                            o.statement.account_identifier != ident
                                && matches!(store.account_by_identifier(&o.statement.account_identifier), Ok(None))
                        });
                        let name = cx.new(|cx| {
                            let mut input =
                                TextInput::plain(t!("accounts.new.name").to_string(), "new-account-name", cx);
                            input.set_text(prefill.clone(), cx);
                            input
                        });
                        self.import.asking = Some(NewAccountDraft {
                            identifier: ident,
                            name,
                            kind,
                            settlement,
                            default_name,
                            taken,
                            checking,
                            more_unknown,
                            currency: account_currency,
                        });
                        self.focus_new_account = true;
                    }
                    cx.notify();
                    return;
                }
                Err(e) => {
                    let q = self.import.queue.pop_front().expect("front exists");
                    self.import.fail_row(q.row, errors::store_error(&e), report::store_error(&e));
                }
            }
        }
        let finish = self.import.queue.is_empty();
        let Some(opener) = store.opener() else {
            // An in-memory database has no second connection.
            let Some(store) = self.store.as_mut() else { return };
            let stored = store_run(store, run, finish, currency);
            self.after_stored(stored, finish, cx);
            return;
        };
        let task = cx.background_spawn(async move {
            match opener.open() {
                Ok(mut worker) => store_run(&mut worker, run, finish, currency),
                Err(e) => Stored::not_opened(run, &e),
            }
        });
        cx.spawn(async move |this, cx| {
            let stored = task.await;
            let _ = this.update(cx, |this, cx| this.after_stored(stored, finish, cx));
        })
        .detach();
    }

    /// Takes over what the background run stored, then asks the next question or finishes.
    fn after_stored(&mut self, stored: Stored, finish: bool, cx: &mut Context<Self>) {
        for (index, account, result) in stored.files {
            match result {
                Ok(c) => {
                    let row = &mut self.import.rows[index];
                    row.waiting = None;
                    row.read += c.read;
                    row.new += c.new;
                    row.duplicate += c.duplicate;
                    row.pending_skipped += c.pending_skipped;
                    if row.fetched {
                        // The account's name now, instead of the bank's.
                        row.accounts = vec![account];
                    } else if !row.accounts.contains(&account) {
                        row.accounts.push(account);
                    }
                }
                Err((message, problem)) => self.import.fail_row(index, message, problem),
            }
        }
        self.import.transfers_linked += stored.linked;
        if let Some(e) = stored.failed {
            self.report_store_error("linking accounts after the import failed", &e);
        }
        if !finish {
            self.process_import_queue(cx);
            return;
        }
        self.import.running = false;
        match stored.ledger {
            Some(ledger) => {
                self.ledger = ledger;
                self.reload_banks();
                self.after_data_change();
            }
            None => self.reload_ledger(),
        }
        cx.notify();
        // A fetch's import is done, or a fetch waited for a file import to end.
        if std::mem::take(&mut self.import.fetching) {
            self.fetch_stored(cx);
        } else {
            self.store_next_fetch(cx);
        }
    }

    /// "Add" on the notice of a fetch at start: the connection's parked statements go into the
    /// import, which asks for each new account (bank-sync: Fetch at start).
    pub fn add_new_accounts(&mut self, connection: ConnectionId, cx: &mut Context<Self>) {
        // The button waits while an import runs: a running import takes nothing into its queue.
        if self.import.running {
            return;
        }
        let Some(index) = self.banks.parked.iter().position(|p| p.connection == connection) else { return };
        let parked = self.banks.parked.remove(index);
        self.import.running = true;
        let mut taken = Vec::new();
        for (label, mut q) in parked.statements {
            // Its result line while the results still show that fetch, else a new one; it waits
            // until the dialog is answered.
            let shown = self.import.rows.iter().enumerate().position(|(i, r)| {
                r.waiting == Some(connection) && r.accounts == std::slice::from_ref(&label) && !taken.contains(&i)
            });
            q.row = shown.unwrap_or_else(|| self.import.fetch_row(&parked.bank, &label));
            self.import.rows[q.row].waiting = Some(connection);
            taken.push(q.row);
            self.import.queue.push_back(q);
        }
        self.import.sort_queue();
        cx.notify();
        self.process_import_queue(cx);
    }

    /// The connection's next fetch brings its new accounts again: the parked statements go, and
    /// with them the notice; their result lines say that nothing was stored.
    pub(crate) fn drop_parked(&mut self, connection: ConnectionId) {
        let before = self.banks.parked.len();
        self.banks.parked.retain(|p| p.connection != connection);
        // Rows of added accounts wait for their dialog, not for this.
        if self.banks.parked.len() == before {
            return;
        }
        for row in self.import.rows.iter_mut().filter(|r| r.waiting == Some(connection)) {
            row.waiting = None;
            row.skipped += 1;
        }
    }

    /// The new-account dialog was confirmed.
    pub fn confirm_new_account(&mut self, cx: &mut Context<Self>) {
        let (Some(draft), Some(store)) = (self.import.asking.take(), self.store.as_ref()) else { return };
        self.focus_request = Some(FocusTarget::Root);
        let name = draft.name.read(cx).text().trim().to_owned();
        let name = if name.is_empty() { draft.identifier.clone() } else { name };
        let new = NewAccount {
            identifier: draft.identifier,
            name,
            kind: draft.kind,
            settlement_account: if draft.kind == AccountKind::CreditCard { draft.settlement } else { None },
            currency: draft.currency,
        };
        if let Err(e) = store.create_account(&new) {
            // Without the account its statements cannot be stored: skip them, say why.
            self.report_store_error("cannot create account", &e);
            self.import.asking = None;
            let mut keep = VecDeque::new();
            while let Some(q) = self.import.queue.pop_front() {
                if q.statement.account_identifier == new.identifier {
                    self.import.fail_row(q.row, errors::store_error(&e), report::store_error(&e));
                } else {
                    keep.push_back(q);
                }
            }
            self.import.queue = keep;
        }
        self.process_import_queue(cx);
    }

    /// Cancelling skips every queued statement of that account (statement reported as skipped).
    pub fn cancel_new_account(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = self.import.asking.take() else { return };
        self.focus_request = Some(FocusTarget::Root);
        let mut keep = VecDeque::new();
        while let Some(q) = self.import.queue.pop_front() {
            if q.statement.account_identifier == draft.identifier {
                self.import.rows[q.row].skipped += 1;
                self.import.rows[q.row].waiting = None;
            } else {
                keep.push_back(q);
            }
        }
        self.import.queue = keep;
        self.process_import_queue(cx);
    }

    pub fn set_draft_kind(&mut self, kind: AccountKind, cx: &mut Context<Self>) {
        if let Some(d) = &mut self.import.asking {
            d.kind = kind;
            if d.name.read(cx).text().trim() == d.default_name {
                d.default_name = default_account_name(kind, &d.taken);
                let name = d.default_name.clone();
                d.name.update(cx, |i, cx| i.set_text(name, cx));
            }
            cx.notify();
        }
    }

    /// "Rename" on an account card.
    pub fn open_rename(&mut self, account: AccountId, cx: &mut Context<Self>) {
        let current = self
            .ledger
            .account(account)
            .or_else(|| self.ledger.foreign.iter().map(|f| &f.account).find(|a| a.id == account))
            .map_or_else(String::new, |a| a.name.clone());
        let input = cx.new(|cx| {
            let mut i = TextInput::plain(t!("accounts.new.name").to_string(), "rename-input", cx);
            i.set_text(current, cx);
            i
        });
        let sub = cx.subscribe(&input, |this, _, ev: &crate::text_input::TextInputEvent, cx| {
            if *ev == crate::text_input::TextInputEvent::Submit {
                this.save_rename(cx);
            }
        });
        self.rename = Some(RenameForm { account, input, _sub: sub });
        self.focus_rename = true;
        cx.notify();
    }

    pub fn save_rename(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.rename.take() else { return };
        let name = form.input.read(cx).text().trim().to_owned();
        if !name.is_empty()
            && let Some(Err(e)) = self.store.as_ref().map(|s| s.rename_account(form.account, &name))
        {
            self.report_store_error("cannot rename account", &e);
        }
        self.focus_request = Some(FocusTarget::Root);
        self.reload_ledger();
        cx.notify();
    }

    pub fn cancel_rename(&mut self, cx: &mut Context<Self>) {
        self.rename = None;
        self.focus_request = Some(FocusTarget::Root);
        cx.notify();
    }

    /// Chooses the account that settles a card, also after the card was created.
    pub fn set_card_settlement(&mut self, card: AccountId, settlement: AccountId, cx: &mut Context<Self>) {
        if let Some(store) = self.store.as_mut()
            && let Err(e) = store.set_settlement_account(card, Some(settlement)).and_then(|()| store.link_transfers())
        {
            self.report_store_error("cannot set the settlement account", &e);
        }
        self.reload_ledger();
        cx.notify();
    }

    pub fn set_draft_settlement(&mut self, account: AccountId, cx: &mut Context<Self>) {
        if let Some(d) = &mut self.import.asking {
            d.settlement = Some(account);
            cx.notify();
        }
    }

    pub fn confirm_settlement_candidate(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(c) = self.ledger.settlement_candidates.get(index).cloned() else { return };
        if let Some(store) = self.store.as_mut()
            && let Err(e) = store.confirm_settlement(&c)
        {
            self.report_store_error("cannot confirm settlement", &e);
        }
        self.reload_ledger();
        cx.notify();
    }

    pub fn reject_settlement_candidate(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(c) = self.ledger.settlement_candidates.get(index).cloned() else { return };
        if let Some(store) = self.store.as_mut()
            && let Err(e) = store.unlink_transfer(c.debit.id)
        {
            self.report_store_error("cannot dismiss settlement", &e);
        }
        self.reload_ledger();
        cx.notify();
    }

    pub fn delete_account(&mut self, id: AccountId, cx: &mut Context<Self>) {
        if let Some(store) = self.store.as_mut()
            && let Err(e) = store.delete_account(id)
        {
            self.report_store_error("cannot delete account", &e);
        }
        self.confirm_delete = None;
        self.reload_ledger();
        cx.notify();
    }

    /// Result line text, e.g. "214 transactions, 12 new, 202 already present".
    pub fn result_summary(row: &ImportResultRow) -> SharedString {
        if row.waiting.is_some() {
            return t!("import.fetch_waiting").to_string().into();
        }
        if row.fetched && row.skipped > 0 {
            return t!("import.fetch_skipped").to_string().into();
        }
        if row.fetched && !row.errors.is_empty() {
            return SharedString::default();
        }
        let mut parts = vec![t!("import.result", read = row.read, new = row.new, dup = row.duplicate).to_string()];
        if row.pending_skipped > 0 {
            parts.push(t!("import.pending", n = row.pending_skipped).to_string());
        }
        if row.skipped > 0 {
            parts.push(t!("import.skipped", n = row.skipped).to_string());
        }
        parts.join(", ").into()
    }
}
