//! Bank connections in the app (add-fints-sync, design D5 and D8): connecting a bank, fetching
//! its accounts, approvals, cancel, and handing what was fetched to the import.
//!
//! Every exchange with a bank is one step on the background executor: the bank moves there for
//! the step and comes back with its answer, so the window never waits. One fetch runs at a time;
//! further ones queue ("Fetch all", or "Fetch now" on another card). Cancel takes effect between
//! steps. What a fetch got goes through the same import queue as export files, after the dialog
//! with the bank has ended.

pub mod error_log;
pub mod scripted;

use std::{
    collections::{HashMap, VecDeque},
    ops::Range,
    sync::Arc,
    time::Duration,
};

use error_log::ErrorLog;

use chrono::{Days, NaiveDate};
use gpui::{AppContext as _, Context, Entity, RenderImage, SharedString, Subscription};
use restgeld_camt::{Inputs, Statement};
use restgeld_core::{AccountId, Balance, BalanceKind, Currency, Money};
use restgeld_fints::{
    Access, Approval, Bank, BankAccount, BankError, Ended, Fetched, Format, Method, Outcome, Period, Picture, Pin,
    Step, directory, flicker,
};
use restgeld_store::{BankConnection, ConnectionAccount, ConnectionId, FetchFormat, ReportedAccount, Store};
use rust_i18n::t;

use crate::{
    app::{FocusTarget, RestgeldApp},
    errors,
    scrollbar::ScrollArea,
    text_input::{TextInput, TextInputEvent},
};

/// How the app reaches banks: the `FinTS` library over the network, or a scripted bank in the
/// tests and the demo.
pub trait BankService: Send + Sync + std::fmt::Debug {
    /// Whether this build may talk to banks at all (a `FinTS` registration is compiled in).
    fn registered(&self) -> bool;
    /// Banks by name or bank code, as [`directory::search`].
    fn search(&self, query: &str) -> Vec<directory::Bank>;
    fn lookup(&self, blz: &str) -> Option<directory::Bank>;
    /// A connection to the bank of `access`; sends nothing yet.
    fn connect(&self, access: &Access) -> Result<Box<dyn Bank>, BankError>;
    /// The approval methods a stored session allows and the chosen one.
    fn session_methods(&self, session: &str) -> Option<(Vec<Method>, Option<String>)>;
    /// The stored session with another approval method.
    fn session_with_method(&self, session: &str, id: &str) -> Option<String>;
}

/// The real banks: the directory compiled into the `FinTS` library, and the network.
#[derive(Debug, Default)]
pub struct Fints;

impl BankService for Fints {
    fn registered(&self) -> bool {
        restgeld_fints::ProductNumber::built_in().is_some()
    }

    fn search(&self, query: &str) -> Vec<directory::Bank> {
        directory::search(query).into_iter().cloned().collect()
    }

    fn lookup(&self, blz: &str) -> Option<directory::Bank> {
        directory::lookup(blz).cloned()
    }

    fn connect(&self, access: &Access) -> Result<Box<dyn Bank>, BankError> {
        restgeld_fints::connect(access)
    }

    fn session_methods(&self, session: &str) -> Option<(Vec<Method>, Option<String>)> {
        restgeld_fints::session_methods(session)
    }

    fn session_with_method(&self, session: &str, id: &str) -> Option<String> {
        restgeld_fints::session_with_method(session, id)
    }
}

// ---------------------------------------------------------------------------- plain rules

/// Why a connect, a fetch or one account of a fetch failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Bank(BankError),
    /// The bank sent a statement of another account than the one asked for.
    OtherAccount,
    /// The bank no longer reports a ticked account.
    AccountGone,
    /// Only MT940 is offered for an account that holds bookings from files.
    FileBookings,
}

impl From<BankError> for Failure {
    fn from(error: BankError) -> Self {
        Self::Bank(error)
    }
}

impl Failure {
    /// What the connection stores as its last outcome: a key, never the bank's text.
    pub fn key(&self) -> String {
        let key = match self {
            Self::OtherAccount => "other_account",
            Self::AccountGone => "account_gone",
            Self::FileBookings => "file_bookings",
            Self::Bank(error) => match error {
                BankError::NoRegistration => "no_registration",
                BankError::UnknownBank => "unknown_bank",
                BankError::NotRegistered => "not_registered",
                BankError::PinRejected => "pin_rejected",
                BankError::Locked => "locked",
                BankError::ApprovalRejected { .. } => "approval_rejected",
                BankError::ApprovalTimeout => "approval_timeout",
                BankError::Unreachable => "unreachable",
                BankError::Certificate => "certificate",
                BankError::Unexpected => "unexpected",
                BankError::FormatNotOffered => "format_not_offered",
                BankError::Incomplete => "incomplete",
                BankError::Refused => "refused",
                BankError::Bank { code, .. } => return format!("bank:{code}"),
                BankError::NothingPending | BankError::Internal | BankError::Library(_) => "internal",
            },
        };
        key.to_owned()
    }

    /// After this the bank will not answer the dialog's next request either.
    pub fn ends_dialog(&self) -> bool {
        matches!(
            self,
            Self::Bank(
                BankError::NoRegistration
                    | BankError::UnknownBank
                    | BankError::NotRegistered
                    | BankError::PinRejected
                    | BankError::Locked
                    | BankError::Unreachable
                    | BankError::Certificate
                    | BankError::Unexpected
                    | BankError::Refused
                    | BankError::Internal
                    | BankError::Library(_)
                    | BankError::NothingPending
            )
        )
    }
}

/// Whether a connection's account can be fetched, and as what (bank-connection: Accounts of a
/// connection; bank-sync: Statement format, Either fetch or files for MT940 accounts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    /// Fetched in this format; MT940 means filled from the bank only.
    Fetch(FetchFormat),
    /// The bank offers its statements neither as CAMT nor as MT940.
    NoFormat,
    /// The bank offers only MT940, and the account holds bookings from files.
    FileBookings,
    /// The account was first fetched as CAMT and the bank offers only MT940 now.
    FormatDropped,
}

impl Availability {
    /// `offered`: the bank's format for it, CAMT preferred; `fixed`: the format of its first fetch.
    pub fn of(offered: Option<FetchFormat>, fixed: Option<FetchFormat>, file_bookings: bool) -> Self {
        match (fixed, offered) {
            (_, None) => Self::NoFormat,
            // MT940 stays MT940, also when the bank adds CAMT.
            (Some(FetchFormat::Mt940), Some(_)) => Self::Fetch(FetchFormat::Mt940),
            (Some(FetchFormat::Camt), Some(FetchFormat::Camt)) => Self::Fetch(FetchFormat::Camt),
            (Some(FetchFormat::Camt), Some(FetchFormat::Mt940)) => Self::FormatDropped,
            (None, Some(FetchFormat::Mt940)) if file_bookings => Self::FileBookings,
            (None, Some(format)) => Self::Fetch(format),
        }
    }

    pub fn format(self) -> Option<FetchFormat> {
        match self {
            Self::Fetch(format) => Some(format),
            _ => None,
        }
    }

    fn failure(self) -> Option<Failure> {
        match self {
            Self::Fetch(_) => None,
            Self::NoFormat | Self::FormatDropped => Some(Failure::Bank(BankError::FormatNotOffered)),
            Self::FileBookings => Some(Failure::FileBookings),
        }
    }
}

pub fn fetch_format(format: Format) -> FetchFormat {
    match format {
        Format::Camt => FetchFormat::Camt,
        Format::Mt940 => FetchFormat::Mt940,
    }
}

fn bank_format(format: FetchFormat) -> Format {
    match format {
        FetchFormat::Camt => Format::Camt,
        FetchFormat::Mt940 => Format::Mt940,
    }
}

/// The days to fetch (bank-sync: Fetch period): everything the bank keeps the first time, then
/// from 14 days before the last successful fetch, so bookings the bank adds late are caught.
pub fn fetch_period(last_fetch_at: Option<&str>, today: NaiveDate) -> Period {
    let last = last_fetch_at.and_then(|at| NaiveDate::parse_from_str(at.get(..10)?, "%Y-%m-%d").ok());
    let from = last.and_then(|day| day.checked_sub_days(Days::new(14))).map(|from| from.min(today));
    Period { from, to: today }
}

/// The login name with its middle hidden, whatever its length: `mu••••••nn`.
pub fn mask_login(login: &str) -> String {
    let chars: Vec<char> = login.chars().collect();
    match chars.len() {
        0 => String::new(),
        1..=4 => format!("{}•••", chars[0]),
        n => format!("{}{}••••••{}{}", chars[0], chars[1], chars[n - 2], chars[n - 1]),
    }
}

fn same_identifier(a: &str, b: &str) -> bool {
    let compact = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_uppercase();
    compact(a) == compact(b)
}

/// One account's CAMT documents as one statement (bank-sync: No duplicates across fetch and
/// file): every document must parse and be for `identifier`; the entries of the pending documents
/// all count as pending, whatever status they carry.
pub fn camt_statement(identifier: &str, booked: &[Vec<u8>], pending: &[Vec<u8>]) -> Result<Statement, Failure> {
    let mut inputs = Inputs::default();
    for (i, document) in booked.iter().enumerate() {
        restgeld_camt::add_bytes(&mut inputs, format!("booked-{i}"), document);
    }
    let booked_documents = inputs.documents.len();
    for (i, document) in pending.iter().enumerate() {
        restgeld_camt::add_bytes(&mut inputs, format!("pending-{i}"), document);
    }
    if !inputs.failures.is_empty() || inputs.documents.len() != booked.len() + pending.len() {
        return Err(Failure::Bank(BankError::Incomplete));
    }
    let mut merged: Option<Statement> = None;
    let mut pending_entries = 0;
    for (index, document) in inputs.documents.into_iter().enumerate() {
        let statements = document.result.map_err(|_| Failure::Bank(BankError::Incomplete))?;
        for statement in statements {
            if !same_identifier(&statement.account_identifier, identifier) {
                return Err(Failure::OtherAccount);
            }
            if index >= booked_documents {
                pending_entries += statement.transactions.len() + statement.skipped_pending;
                continue;
            }
            match &mut merged {
                None => merged = Some(statement),
                Some(all) => {
                    if statement.currency.is_some() && all.currency.is_some() && statement.currency != all.currency {
                        return Err(Failure::Bank(BankError::Unexpected));
                    }
                    all.currency = all.currency.or(statement.currency);
                    all.transactions.extend(statement.transactions);
                    all.balances.extend(statement.balances);
                    all.skipped_pending += statement.skipped_pending;
                    all.created = all.created.take().max(statement.created);
                }
            }
        }
    }
    let mut statement = merged.unwrap_or_else(|| empty_statement(identifier));
    identifier.clone_into(&mut statement.account_identifier);
    statement.skipped_pending += pending_entries;
    Ok(statement)
}

fn empty_statement(identifier: &str) -> Statement {
    Statement {
        account_identifier: identifier.to_owned(),
        currency: None,
        owner_name: None,
        servicer_name: None,
        balances: Vec::new(),
        transactions: Vec::new(),
        skipped_pending: 0,
        created: None,
    }
}

/// Whether the statements carry a booked balance, so the bank need not be asked for one.
fn has_booked_balance(statement: &Statement) -> bool {
    statement.balances.iter().any(|b| matches!(b.kind, BalanceKind::ClosingBooked | BalanceKind::InterimBooked))
}

/// The balance the bank reports on request, as an interim balance of its day (design D9).
fn requested_balance(
    statement: &mut Statement,
    balance: &restgeld_fints::Balance,
    today: NaiveDate,
) -> Result<(), Failure> {
    let currency = Currency::from_code(&balance.currency).ok_or(Failure::Bank(BankError::Unexpected))?;
    if statement.currency.is_some_and(|c| c != currency) {
        return Err(Failure::Bank(BankError::Unexpected));
    }
    statement.currency = Some(currency);
    statement.balances.push(Balance {
        date: balance.date.unwrap_or(today),
        amount: Money::from_cents(balance.cents),
        kind: BalanceKind::InterimBooked,
    });
    Ok(())
}

// ---------------------------------------------------------------------------- app state

/// A connection as the "Accounts" screen shows it.
#[derive(Clone, Debug)]
pub struct ConnectionView {
    pub connection: BankConnection,
    pub accounts: Vec<AccountView>,
    /// The bank is still in the directory.
    pub listed: bool,
    /// The approval methods of the stored session, and the chosen one.
    pub methods: Vec<Method>,
    pub method: Option<String>,
}

impl ConnectionView {
    /// Local time of the last successful fetch of any of its accounts.
    pub fn last_success(&self) -> Option<&str> {
        self.accounts.iter().filter_map(|a| a.account.last_fetch_at.as_deref()).max()
    }
}

/// An account of a connection, with what restgeld knows about it.
#[derive(Clone, Debug)]
pub struct AccountView {
    pub account: ConnectionAccount,
    pub availability: Availability,
    /// The restgeld account with this identifier, if there is one.
    pub name: Option<String>,
}

impl AccountView {
    /// The restgeld account's name, else the bank's product name, else the masked identifier.
    pub fn label(&self) -> String {
        self.name
            .clone()
            .or_else(|| self.account.product_name.clone())
            .unwrap_or_else(|| restgeld_core::account::mask_identifier(&self.account.identifier))
    }
}

/// The steps of the connect dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectStep {
    Bank,
    Login,
    Method,
    Approval,
    Accounts,
}

/// The connect dialog (bank-connection: Bank search, Login, Approval method choice, Accounts of
/// a connection).
#[allow(missing_debug_implementations)] // holds GPUI handles and the bank
pub struct ConnectDialog {
    /// Tells this dialog from one opened after it, for the bank's answers still on their way.
    pub serial: u64,
    pub step: ConnectStep,
    pub search: Entity<TextInput>,
    /// The banks the search field lists, found again when its text changes, not on every frame.
    pub results: Vec<directory::Bank>,
    pub list_scroll: ScrollArea,
    pub scroll: ScrollArea,
    pub bank: Option<directory::Bank>,
    pub login: Entity<TextInput>,
    pub pin: Entity<TextInput>,
    pub remember: bool,
    pub error: Option<SharedString>,
    /// A step with the bank runs.
    pub busy: bool,
    pub methods: Vec<Method>,
    pub method: usize,
    pub approval: Option<ApprovalView>,
    pub accounts: Vec<AccountView>,
    pub connection: Option<ConnectionId>,
    /// What this connect asked the bank and got (bank-sync: Error log).
    pub log: ErrorLog,
    handle: Option<Box<dyn Bank>>,
    /// The accounts as the bank reported them, for a fetch right away.
    reported: Vec<BankAccount>,
    _subscriptions: Vec<Subscription>,
}

/// What a running fetch does now (bank-sync: Progress and cancel).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Connecting,
    /// The stored session was lost and the bank allows several methods: the user picks one.
    ChooseMethod,
    Approval,
    Fetching {
        n: usize,
        of: usize,
    },
    Ending,
    Storing,
}

/// An account a fetch asks the bank for.
#[derive(Clone, Debug)]
struct Planned {
    /// Its place among the ticked accounts, for the order of the result lines.
    order: usize,
    /// The account as the connection lists it, where its fetch is noted.
    listed: String,
    account: BankAccount,
    format: Format,
    period: Period,
    label: String,
    product_name: Option<String>,
}

/// An account a fetch got completely: statements and balance.
#[derive(Clone, Debug)]
pub struct FetchedAccount {
    pub order: usize,
    pub connection: ConnectionId,
    /// The account as the connection lists it.
    pub listed: String,
    pub label: String,
    pub product_name: Option<String>,
    pub format: FetchFormat,
    pub statement: Statement,
    pub sha256: String,
}

/// An account a fetch could not get: its place, its label and why.
pub type FailedAccount = (usize, String, Failure);

/// The fetch of one connection.
#[allow(missing_debug_implementations)] // holds the bank
// Four independent facts about one fetch; an enum of their combinations would hide that.
#[allow(clippy::struct_excessive_bools)]
pub struct Run {
    pub connection: ConnectionId,
    pub bank_name: String,
    pub phase: Phase,
    pub approval: Option<ApprovalView>,
    /// The approval dialog is open; a fetch at start waits for the user's click on the notice.
    pub show_dialog: bool,
    pub at_start: bool,
    pub cancel: bool,
    pub methods: Vec<Method>,
    pub method: usize,
    handle: Option<Box<dyn Bank>>,
    todo: VecDeque<Planned>,
    current: Option<(Planned, Option<Statement>)>,
    total: usize,
    fetched: Vec<FetchedAccount>,
    failures: Vec<FailedAccount>,
    fatal: Option<Failure>,
    pin_remembered: bool,
    /// The digest of the account in progress while its balance is asked.
    pending_sha: Option<String>,
    /// What this fetch asked the bank and got (bank-sync: Error log).
    log: ErrorLog,
    /// The import result rows of this fetch's accounts.
    rows: Range<usize>,
}

impl Run {
    /// Notes why an account could not be fetched, for the import results and the log.
    fn fail(&mut self, order: usize, label: String, failure: Failure) {
        self.log.account_failed(order, &failure);
        self.failures.push((order, label, failure));
    }

    /// The bank rejected the PIN in any step of this fetch.
    fn pin_rejected(&self) -> bool {
        let rejected = Failure::Bank(BankError::PinRejected);
        self.fatal.as_ref() == Some(&rejected) || self.failures.iter().any(|(_, _, failure)| *failure == rejected)
    }
}

/// A fetch waiting for its turn.
#[derive(Debug)]
pub struct QueuedFetch {
    pub connection: ConnectionId,
    pin: Option<Pin>,
    at_start: bool,
}

/// What the PIN question is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinPurpose {
    /// "Fetch now": the fetch queues behind any running one.
    Fetch,
    /// A queued fetch ("Fetch all") whose turn has come: it runs next.
    Turn,
    /// "Remember PIN" ticked on a card.
    Remember,
}

/// The PIN question of a fetch (bank-connection: PIN for one fetch).
#[allow(missing_debug_implementations)] // holds GPUI handles
pub struct PinPrompt {
    pub connection: ConnectionId,
    pub bank_name: String,
    pub purpose: PinPurpose,
    pub input: Entity<TextInput>,
    _subscription: Subscription,
}

/// Where the explanation of a disabled "Remember PIN" is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinInfo {
    Connect,
    Card(ConnectionId),
}

/// A picture to scan, ready to show (bank-connection: Picture to scan).
#[derive(Clone, Debug)]
pub enum PictureView {
    /// Enlarged by a whole factor; the size in logical pixels.
    Shown { image: Arc<RenderImage>, width: f32, height: f32 },
    /// A format restgeld cannot show.
    Unknown,
}

/// The approval the bank waits for, as the dialog shows it.
#[allow(missing_debug_implementations)] // holds GPUI handles
pub struct ApprovalView {
    pub approval: Approval,
    /// Tells this approval from the next one, for timers that outlive it.
    pub serial: u64,
    /// A poll or a TAN is on its way to the bank.
    pub busy: bool,
    pub tan: Option<Entity<TextInput>>,
    pub picture: Option<PictureView>,
    pub flicker: Option<Vec<flicker::Frame>>,
    /// The flicker frame shown now.
    pub frame: usize,
    _subscription: Option<Subscription>,
}

/// One exchange with a bank, run on the background executor.
type BankWork = Box<dyn FnOnce(&mut dyn Bank) -> Result<Step, BankError> + Send>;

/// Which exchange with a bank a step belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Job {
    /// The connect dialog with this serial.
    Connect(u64),
    Fetch(ConnectionId),
}

/// Where an error log is copied from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogSource {
    Connect,
    Card(ConnectionId),
}

/// Everything about bank connections the app holds.
#[derive(Default)]
#[allow(missing_debug_implementations)] // holds GPUI handles and banks
pub struct BankUi {
    pub connections: Vec<ConnectionView>,
    pub connect: Option<ConnectDialog>,
    pub run: Option<Run>,
    pub queue: VecDeque<QueuedFetch>,
    pub pin_prompt: Option<PinPrompt>,
    pub confirm_remove: Option<ConnectionId>,
    /// The card whose account list is open.
    pub open_accounts: Option<ConnectionId>,
    /// The card whose method choice is open.
    pub open_methods: Option<ConnectionId>,
    pub pin_info: Option<PinInfo>,
    /// The full text of each connection's last failure in this session; it can hold the bank's
    /// message, which is never stored.
    pub last_failure: HashMap<ConnectionId, String>,
    /// The error log of each connection's last fetch in this session.
    pub logs: HashMap<ConnectionId, ErrorLog>,
    /// New accounts of a fetch at start, per connection, until the user adds them.
    pub parked: Vec<crate::import::Parked>,
    /// The error log just copied, for the button's answer.
    pub copied: Option<LogSource>,
    /// Scroll positions of the approval dialog of a fetch and of the PIN question.
    pub dialog_scroll: ScrollArea,
    pub pin_scroll: ScrollArea,
    /// The import results still show the files or fetches before; the next fetch clears them.
    clear_results: bool,
    next_serial: u64,
}

impl BankUi {
    pub fn view(&self, id: ConnectionId) -> Option<&ConnectionView> {
        self.connections.iter().find(|c| c.connection.id == id)
    }

    /// Whether a fetch of this connection runs or waits.
    pub fn busy(&self, id: ConnectionId) -> bool {
        self.run.as_ref().is_some_and(|r| r.connection == id) || self.queue.iter().any(|q| q.connection == id)
    }

    /// The approval a dialog should show now, with the job it belongs to.
    pub fn approval(&self) -> Option<(Job, &ApprovalView)> {
        if let Some(d) = &self.connect
            && d.step == ConnectStep::Approval
        {
            return d.approval.as_ref().map(|a| (Job::Connect(d.serial), a));
        }
        let run = self.run.as_ref()?;
        run.approval.as_ref().map(|a| (Job::Fetch(run.connection), a))
    }

    /// The connect dialog with this serial, if it is still open.
    fn connect_dialog(&mut self, serial: u64) -> Option<&mut ConnectDialog> {
        self.connect.as_mut().filter(|d| d.serial == serial)
    }

    fn approval_mut(&mut self, job: Job) -> Option<&mut ApprovalView> {
        match job {
            Job::Connect(serial) => self.connect_dialog(serial)?.approval.as_mut(),
            Job::Fetch(id) => self.run.as_mut().filter(|r| r.connection == id)?.approval.as_mut(),
        }
    }
}

/// The picture of a TAN request, enlarged by the largest whole factor that keeps it within
/// `max` logical pixels (photoTAN and QR codes need sharp edges).
pub fn picture_view(picture: &Picture, max: f32) -> PictureView {
    let format = match picture.mime.to_ascii_lowercase().as_str() {
        "image/png" => image::ImageFormat::Png,
        "image/jpeg" | "image/jpg" => image::ImageFormat::Jpeg,
        "image/gif" => image::ImageFormat::Gif,
        _ => return PictureView::Unknown,
    };
    let Ok(decoded) = image::load_from_memory_with_format(&picture.data, format) else {
        return PictureView::Unknown;
    };
    let rgba = decoded.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w == 0 || h == 0 || w > 2048 || h > 2048 {
        return PictureView::Unknown;
    }
    let factor = ((max / w.max(h) as f32).floor() as u32).max(1);
    let mut scaled = image::imageops::resize(&rgba, w * factor, h * factor, image::imageops::FilterType::Nearest);
    // GPUI paints BGRA.
    for pixel in scaled.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    let image = Arc::new(RenderImage::new(vec![image::Frame::new(scaled)]));
    PictureView::Shown { image, width: (w * factor) as f32, height: (h * factor) as f32 }
}

/// Logical size up to which a picture is enlarged.
pub const PICTURE_MAX: f32 = 320.;

// ---------------------------------------------------------------------------- the app's part

impl RestgeldApp {
    /// Reads the connections and what the store knows about their accounts.
    pub fn reload_banks(&mut self) {
        let Some(store) = &self.store else {
            self.banks.connections.clear();
            return;
        };
        match load_connections(store, self.banking.as_ref()) {
            Ok(connections) => self.banks.connections = connections,
            Err(e) => return self.report_store_error("cannot load bank connections", &e),
        }
        // Fetching at start needs a remembered PIN. With the last one gone it is off, so that it
        // does not come back by itself with the next remembered PIN (bank-sync: Fetch at start).
        if self.settings.fetch_at_start && !self.banks.connections.iter().any(|c| c.connection.pin_remembered) {
            self.settings.fetch_at_start = false;
            self.save_settings();
        }
    }

    fn next_serial(&mut self) -> u64 {
        self.banks.next_serial += 1;
        self.banks.next_serial
    }

    // ------------------------------------------------------------------ connect dialog

    /// "Connect a bank".
    pub fn open_connect(&mut self, cx: &mut Context<Self>) {
        if !self.banking.registered() || self.banks.connect.is_some() {
            return;
        }
        let search = cx.new(|cx| TextInput::plain(t!("connect.search").to_string(), "connect-search", cx));
        let login = cx.new(|cx| TextInput::plain(t!("connect.login").to_string(), "connect-login", cx));
        let pin = cx.new(|cx| TextInput::password(t!("connect.pin").to_string(), "connect-pin", cx));
        let subscriptions = vec![
            cx.subscribe(&search, |this, input, ev: &TextInputEvent, cx| {
                let query = input.read(cx).text().trim().to_owned();
                match ev {
                    TextInputEvent::Changed => {
                        let results = this.banking.search(&query);
                        if let Some(d) = &mut this.banks.connect {
                            d.results = results;
                            d.list_scroll.to_top();
                        }
                    }
                    // Enter takes the first match, but not the first bank of the whole list.
                    TextInputEvent::Submit if !query.is_empty() => {
                        let first = this.banks.connect.as_ref().and_then(|d| d.results.first().cloned());
                        if let Some(first) = first {
                            this.choose_bank(first, cx);
                        }
                    }
                    TextInputEvent::Submit => {}
                }
                cx.notify();
            }),
            cx.subscribe(&login, |this, _, ev: &TextInputEvent, cx| match ev {
                TextInputEvent::Submit => {
                    this.focus_request = Some(FocusTarget::ConnectPin);
                    cx.notify();
                }
                TextInputEvent::Changed => this.clear_connect_error(cx),
            }),
            cx.subscribe(&pin, |this, _, ev: &TextInputEvent, cx| match ev {
                TextInputEvent::Submit => this.submit_login(cx),
                TextInputEvent::Changed => this.clear_connect_error(cx),
            }),
        ];
        let serial = self.next_serial();
        self.banks.connect = Some(ConnectDialog {
            serial,
            step: ConnectStep::Bank,
            search,
            results: self.banking.search(""),
            list_scroll: ScrollArea::uniform_list(),
            scroll: ScrollArea::default(),
            bank: None,
            login,
            pin,
            remember: false,
            error: None,
            busy: false,
            methods: Vec::new(),
            method: 0,
            approval: None,
            accounts: Vec::new(),
            connection: None,
            handle: None,
            reported: Vec::new(),
            log: ErrorLog::default(),
            _subscriptions: subscriptions,
        });
        self.banks.pin_info = None;
        self.focus_request = Some(FocusTarget::ConnectSearch);
        cx.notify();
    }

    fn clear_connect_error(&mut self, cx: &mut Context<Self>) {
        if let Some(d) = &mut self.banks.connect
            && d.error.take().is_some()
        {
            cx.notify();
        }
    }

    /// A bank picked from the search.
    pub fn choose_bank(&mut self, bank: directory::Bank, cx: &mut Context<Self>) {
        let Some(d) = &mut self.banks.connect else { return };
        // Login name and PIN belong to the bank they were typed for; so does the error log.
        if d.bank.as_ref().is_some_and(|b| b.blz != bank.blz) {
            d.login.update(cx, TextInput::clear);
            d.pin.update(cx, TextInput::clear);
            d.log = ErrorLog::default();
            self.banks.copied = None;
        }
        d.bank = Some(bank);
        d.step = ConnectStep::Login;
        d.error = None;
        d.scroll.to_top();
        self.focus_request = Some(FocusTarget::ConnectLogin);
        cx.notify();
    }

    /// "Other bank": back to the search, keeping what was typed.
    pub fn connect_back_to_search(&mut self, cx: &mut Context<Self>) {
        let Some(d) = &mut self.banks.connect else { return };
        if d.busy {
            return;
        }
        d.step = ConnectStep::Bank;
        d.error = None;
        // The search starts over with every bank; clearing the field sends no change event.
        d.search.update(cx, TextInput::clear);
        d.results = self.banking.search("");
        d.list_scroll.to_top();
        self.focus_request = Some(FocusTarget::ConnectSearch);
        cx.notify();
    }

    pub fn toggle_connect_remember(&mut self, cx: &mut Context<Self>) {
        let encrypted = self.store.as_ref().is_some_and(Store::is_encrypted);
        if let Some(d) = &mut self.banks.connect
            && encrypted
        {
            d.remember = !d.remember;
            cx.notify();
        }
    }

    pub fn toggle_pin_info(&mut self, at: PinInfo, cx: &mut Context<Self>) {
        self.banks.pin_info = if self.banks.pin_info == Some(at) { None } else { Some(at) };
        cx.notify();
    }

    /// "Connect": checks login name and PIN with the bank before anything is saved
    /// (bank-connection: Login).
    pub fn submit_login(&mut self, cx: &mut Context<Self>) {
        let Some(d) = &mut self.banks.connect else { return };
        if d.busy || d.step != ConnectStep::Login {
            return;
        }
        let Some(bank) = d.bank.clone() else { return };
        // Each attempt has its own error log; one refused before asking the bank has none.
        d.log = ErrorLog::default();
        self.banks.copied = None;
        let login = d.login.read(cx).text().trim().to_owned();
        // Straight into the wrapper that overwrites it when dropped.
        let pin = Pin::new(d.pin.read(cx).text());
        if login.is_empty() || pin.is_empty() {
            d.error = Some(t!("connect.missing").to_string().into());
            cx.notify();
            return;
        }
        let taken = self.store.as_ref().map(|s| s.is_connected(&bank.blz, &login));
        if let Some(Ok(true)) = taken {
            d.error = Some(t!("error.store.already_connected").to_string().into());
            cx.notify();
            return;
        }
        d.busy = true;
        d.error = None;
        d.log = ErrorLog::new("connect", &bank.blz);
        cx.notify();
        let access = Access { blz: bank.blz.clone(), login_name: login, pin, session: None };
        let service = self.banking.clone();
        let serial = d.serial;
        let task = cx.background_spawn(async move { session_setup(&*service, &access, true) });
        cx.spawn(async move |this, cx| {
            let (result, trace) = task.await;
            let _ = this.update(cx, |this, cx| this.connect_methods(serial, result, trace, cx));
        })
        .detach();
    }

    fn connect_methods(&mut self, serial: u64, result: Connected, trace: Vec<String>, cx: &mut Context<Self>) {
        let Some(d) = self.banks.connect_dialog(serial) else {
            // Closed meanwhile, and a dialog opened since then did not ask: the answer is ended,
            // which sends nothing as the synchronisation left no dialog open.
            if let Ok((handle, _)) = result {
                Self::end_quietly(handle, None, cx);
            }
            return;
        };
        d.log.methods(trace, &methods_of(&result));
        d.busy = false;
        match result {
            Err(e) => self.connect_failed(&Failure::Bank(e), None, cx),
            Ok((handle, methods)) => {
                d.handle = Some(handle);
                d.method = methods.iter().position(|m| m.app_approval).unwrap_or(0);
                if methods.len() > 1 {
                    d.methods = methods;
                    d.step = ConnectStep::Method;
                    self.focus_request = Some(FocusTarget::Root);
                    cx.notify();
                } else {
                    let id = methods.first().map(|m| m.id.clone());
                    d.methods = methods;
                    self.connect_open(id.as_deref(), cx);
                }
            }
        }
    }

    pub fn choose_connect_method(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(d) = &mut self.banks.connect {
            d.method = index.min(d.methods.len().saturating_sub(1));
            cx.notify();
        }
    }

    /// "Continue" after the method choice.
    pub fn confirm_connect_method(&mut self, cx: &mut Context<Self>) {
        let Some(d) = &self.banks.connect else { return };
        if d.busy {
            return;
        }
        let id = d.methods.get(d.method).map(|m| m.id.clone());
        self.connect_open(id.as_deref(), cx);
    }

    fn connect_open(&mut self, method: Option<&str>, cx: &mut Context<Self>) {
        let Some(d) = &mut self.banks.connect else { return };
        let Some(mut handle) = d.handle.take() else { return };
        if let Some(id) = method {
            handle.choose_method(id);
        }
        d.handle = Some(handle);
        d.busy = true;
        let job = Job::Connect(d.serial);
        cx.notify();
        self.bank_step(job, error_log::open_line(method), Box::new(|bank| bank.open()), cx);
    }

    /// The connect failed: nothing is saved, the dialog keeps the login name and says why.
    fn connect_failed(&mut self, failure: &Failure, handle: Option<Box<dyn Bank>>, cx: &mut Context<Self>) {
        if let Some(handle) = handle {
            Self::end_quietly(handle, None, cx);
        }
        let Some(d) = &mut self.banks.connect else { return };
        d.log.note(format!("connect failed: {}", error_log::failure_line(failure)));
        log::warn!("connecting a bank failed; the error log:\n{}", d.log.text());
        if *failure == Failure::Bank(BankError::PinRejected) {
            d.pin.update(cx, TextInput::clear);
        }
        d.error = Some(errors::bank_failure(failure).into());
        d.busy = false;
        d.approval = None;
        d.methods.clear();
        d.step = ConnectStep::Login;
        self.focus_request = Some(FocusTarget::ConnectPin);
        cx.notify();
    }

    /// The bank opened the dialog: save the connection and continue with its accounts.
    fn connect_opened(&mut self, accounts: Vec<BankAccount>, handle: Box<dyn Bank>, cx: &mut Context<Self>) {
        let Some(d) = &mut self.banks.connect else { return Self::end_quietly(handle, None, cx) };
        let (Some(bank), Some(store)) = (d.bank.clone(), self.store.as_mut()) else { return };
        let login = d.login.read(cx).text().trim().to_owned();
        // Read in place: a copy of the PIN would linger in freed memory.
        let (pin, remember) = (d.pin.clone(), d.remember);
        let saved = store.add_connection(&bank.blz, &bank.name, &login).and_then(|id| {
            if remember {
                store.set_pin(id, pin.read(cx).text())?;
            }
            store.report_accounts(id, &reported(&accounts))?;
            Ok(id)
        });
        let id = match saved {
            Ok(id) => id,
            Err(e) => {
                log::error!("cannot save the bank connection: {e}");
                let text = errors::store_error(&e);
                self.connect_failed(&Failure::Bank(BankError::Internal), Some(handle), cx);
                if let Some(d) = &mut self.banks.connect {
                    d.error = Some(text.into());
                }
                return;
            }
        };
        d.pin.update(cx, TextInput::clear);
        d.connection = Some(id);
        d.handle = Some(handle);
        d.reported = accounts;
        d.approval = None;
        d.busy = false;
        d.step = ConnectStep::Accounts;
        d.scroll.to_top();
        self.focus_request = Some(FocusTarget::Root);
        self.reload_banks();
        let accounts = self.banks.view(id).map_or_default(|v| v.accounts.clone());
        if let Some(d) = &mut self.banks.connect {
            d.accounts = accounts;
        }
        cx.notify();
    }

    /// Ticks or unticks an account, in the connect dialog or on a card.
    pub fn select_bank_account(&mut self, id: ConnectionId, identifier: &str, selected: bool, cx: &mut Context<Self>) {
        if let Some(Err(e)) = self.store.as_ref().map(|s| s.select_account(id, identifier, selected)) {
            self.report_store_error("cannot save the account selection", &e);
        }
        self.reload_banks();
        let accounts = self.banks.view(id).map_or_default(|v| v.accounts.clone());
        if let Some(d) = &mut self.banks.connect
            && d.connection == Some(id)
        {
            d.accounts = accounts;
        }
        cx.notify();
    }

    /// Closes the connect dialog. Before the connection is saved this is "Cancel"; after it, the
    /// connection stays and only the dialog with the bank ends.
    pub fn close_connect(&mut self, cx: &mut Context<Self>) {
        let Some(mut d) = self.banks.connect.take() else { return };
        if let Some(handle) = d.handle.take() {
            Self::end_quietly(handle, d.connection, cx);
        }
        // A step still on its way finds no dialog of its serial and ends the bank's dialog itself.
        self.banks.pin_info = None;
        self.focus_request = Some(FocusTarget::Root);
        cx.notify();
    }

    /// "Fetch now" in the connect dialog: the same dialog with the bank goes on with the fetch.
    pub fn connect_and_fetch(&mut self, cx: &mut Context<Self>) {
        let Some(d) = &mut self.banks.connect else { return };
        let (Some(id), Some(handle)) = (d.connection, d.handle.take()) else { return };
        let reported = std::mem::take(&mut d.reported);
        self.banks.connect = None;
        self.banks.pin_info = None;
        self.focus_request = Some(FocusTarget::Root);
        if self.banks.run.is_some() {
            // Another fetch runs: this one starts over in turn.
            Self::end_quietly(handle, Some(id), cx);
            self.queue_fetch(id, None, false, cx);
            return;
        }
        let (bank_name, remembered) =
            self.banks.view(id).map_or_default(|v| (v.connection.bank_name.clone(), v.connection.pin_remembered));
        self.prepare_results();
        self.drop_parked(id);
        let mut run = Run::new(id, bank_name, false, remembered);
        run.handle = Some(handle);
        self.banks.run = Some(run);
        self.run_opened(&reported, cx);
    }

    // ------------------------------------------------------------------ fetching

    /// "Fetch now" on a card (bank-sync: Fetch now).
    pub fn fetch_now(&mut self, id: ConnectionId, cx: &mut Context<Self>) {
        if !self.banking.registered() || self.banks.busy(id) {
            return;
        }
        let Some(view) = self.banks.view(id) else { return };
        if !view.listed {
            return;
        }
        if view.connection.pin_remembered {
            self.prepare_results();
            self.queue_fetch(id, None, false, cx);
        } else {
            self.ask_pin(id, PinPurpose::Fetch, cx);
        }
    }

    /// "Fetch all": every listed connection, one after another.
    pub fn fetch_all(&mut self, cx: &mut Context<Self>) {
        if !self.banking.registered() {
            return;
        }
        self.prepare_results();
        let ids: Vec<ConnectionId> =
            self.banks.connections.iter().filter(|c| c.listed).map(|c| c.connection.id).collect();
        for id in ids {
            if !self.banks.busy(id) {
                self.banks.queue.push_back(QueuedFetch { connection: id, pin: None, at_start: false });
            }
        }
        self.start_next_fetch(cx);
    }

    /// After unlocking: every connection with a remembered PIN, without any dialog
    /// (bank-sync: Fetch at start).
    pub fn fetch_at_start(&mut self, cx: &mut Context<Self>) {
        if !self.settings.fetch_at_start || !self.banking.registered() {
            return;
        }
        let ids: Vec<ConnectionId> = self
            .banks
            .connections
            .iter()
            .filter(|c| c.listed && c.connection.pin_remembered)
            .map(|c| c.connection.id)
            .collect();
        if ids.is_empty() {
            return;
        }
        self.prepare_results();
        for id in ids {
            self.banks.queue.push_back(QueuedFetch { connection: id, pin: None, at_start: true });
        }
        self.start_next_fetch(cx);
    }

    /// The next fetch's results replace those shown before.
    fn prepare_results(&mut self) {
        if self.banks.run.is_none() && self.banks.queue.is_empty() {
            self.banks.clear_results = true;
        }
    }

    fn queue_fetch(&mut self, id: ConnectionId, pin: Option<Pin>, at_start: bool, cx: &mut Context<Self>) {
        self.banks.queue.push_back(QueuedFetch { connection: id, pin, at_start });
        self.start_next_fetch(cx);
    }

    /// Asks for the PIN of a connection without a remembered one.
    pub fn ask_pin(&mut self, id: ConnectionId, purpose: PinPurpose, cx: &mut Context<Self>) {
        let Some(view) = self.banks.view(id) else { return };
        let bank_name = view.connection.bank_name.clone();
        let input = cx.new(|cx| TextInput::password(t!("connect.pin").to_string(), "pin-prompt-input", cx));
        let subscription = cx.subscribe(&input, |this, _, ev: &TextInputEvent, cx| {
            if *ev == TextInputEvent::Submit {
                this.submit_pin(cx);
            }
        });
        self.banks.pin_prompt =
            Some(PinPrompt { connection: id, bank_name, purpose, input, _subscription: subscription });
        self.focus_request = Some(FocusTarget::PinPrompt);
        cx.notify();
    }

    pub fn submit_pin(&mut self, cx: &mut Context<Self>) {
        let Some(prompt) = &self.banks.pin_prompt else { return };
        if prompt.input.read(cx).text().is_empty() {
            return;
        }
        let Some(prompt) = self.banks.pin_prompt.take() else { return };
        // Taken from the field without a plain copy; the field is cleared below.
        let pin = Pin::new(prompt.input.read(cx).text());
        self.focus_request = Some(FocusTarget::Root);
        match prompt.purpose {
            PinPurpose::Fetch => {
                self.prepare_results();
                self.queue_fetch(prompt.connection, Some(pin), false, cx);
            }
            PinPurpose::Turn => {
                let queued = QueuedFetch { connection: prompt.connection, pin: Some(pin), at_start: false };
                self.banks.queue.push_front(queued);
                self.start_next_fetch(cx);
            }
            PinPurpose::Remember => {
                let typed = prompt.input.read(cx).text();
                if let Some(Err(e)) = self.store.as_ref().map(|s| s.set_pin(prompt.connection, typed)) {
                    self.report_store_error("cannot remember the PIN", &e);
                }
                self.reload_banks();
            }
        }
        prompt.input.update(cx, TextInput::clear);
        cx.notify();
    }

    /// Cancelling the PIN question cancels the fetch (bank-connection: PIN for one fetch).
    pub fn cancel_pin(&mut self, cx: &mut Context<Self>) {
        if let Some(prompt) = self.banks.pin_prompt.take() {
            prompt.input.update(cx, TextInput::clear);
        }
        self.focus_request = Some(FocusTarget::Root);
        self.start_next_fetch(cx);
        cx.notify();
    }

    /// "Remember PIN" on a card: ticking asks for the PIN, unticking forgets it.
    pub fn toggle_remembered_pin(&mut self, id: ConnectionId, cx: &mut Context<Self>) {
        let Some(view) = self.banks.view(id) else { return };
        if view.connection.pin_remembered {
            if let Some(Err(e)) = self.store.as_ref().map(|s| s.forget_pin(id)) {
                self.report_store_error("cannot forget the PIN", &e);
            }
            self.reload_banks();
            cx.notify();
        } else if self.store.as_ref().is_some_and(Store::is_encrypted) {
            self.ask_pin(id, PinPurpose::Remember, cx);
        }
    }

    /// Starts the next queued fetch when none runs. A queued fetch without a PIN asks for it now.
    fn start_next_fetch(&mut self, cx: &mut Context<Self>) {
        if self.banks.run.is_some() || self.banks.pin_prompt.is_some() {
            return;
        }
        while let Some(next) = self.banks.queue.pop_front() {
            let Some(view) = self.banks.view(next.connection).cloned() else { continue };
            let pin = match next.pin {
                Some(pin) => pin,
                None => match self.store.as_ref().map(|s| s.pin(next.connection)) {
                    Some(Ok(Some(pin))) => Pin::new(pin),
                    Some(Err(e)) => {
                        self.report_store_error("cannot read the PIN", &e);
                        continue;
                    }
                    // A fetch at start skips connections without a PIN; others ask for it.
                    _ if next.at_start => continue,
                    _ => {
                        self.ask_pin(next.connection, PinPurpose::Turn, cx);
                        return;
                    }
                },
            };
            let session = match self.store.as_ref().map(|s| s.session(next.connection)) {
                Some(Ok(session)) => session,
                Some(Err(e)) => {
                    self.report_store_error("cannot read the bank session", &e);
                    None
                }
                None => None,
            };
            self.start_run(&view, pin, session, next.at_start, cx);
            return;
        }
    }

    fn start_run(
        &mut self,
        view: &ConnectionView,
        pin: Pin,
        session: Option<String>,
        at_start: bool,
        cx: &mut Context<Self>,
    ) {
        let c = &view.connection;
        let mut run = Run::new(c.id, c.bank_name.clone(), at_start, view.connection.pin_remembered);
        run.phase = Phase::Connecting;
        run.log = ErrorLog::new("fetch", &c.blz);
        // This fetch brings the connection's new accounts again.
        self.drop_parked(c.id);
        self.banks.run = Some(run);
        self.banks.last_failure.remove(&c.id);
        self.banks.copied = None;
        cx.notify();
        // Without a stored session the bank sets one up first, and names the methods anew.
        let fresh = session.is_none();
        let access = Access { blz: c.blz.clone(), login_name: c.login_name.clone(), pin, session };
        let service = self.banking.clone();
        let task = cx.background_spawn(async move { session_setup(&*service, &access, fresh) });
        let id = c.id;
        cx.spawn(async move |this, cx| {
            let (result, trace) = task.await;
            let _ = this.update(cx, |this, cx| this.run_connected(id, result, fresh.then_some(trace), cx));
        })
        .detach();
    }

    /// `trace` holds the setup of a new bank session, if there was one.
    fn run_connected(
        &mut self,
        id: ConnectionId,
        result: Connected,
        trace: Option<Vec<String>>,
        cx: &mut Context<Self>,
    ) {
        let Some(run) = self.banks.run.as_mut().filter(|r| r.connection == id) else { return };
        match (&result, trace) {
            (_, Some(trace)) => run.log.methods(trace, &methods_of(&result)),
            (Err(error), None) => {
                run.log.note(format!("connect failed: {}", error_log::failure_line(&error.clone().into())));
            }
            (Ok(_), None) => run.log.note("the stored bank session is used"),
        }
        match result {
            Err(e) => {
                run.fatal = Some(Failure::Bank(e));
                self.run_finish_dialog(cx);
            }
            Ok((handle, methods)) => {
                run.handle = Some(handle);
                if run.cancel {
                    return self.run_finish_dialog(cx);
                }
                if methods.len() > 1 {
                    run.method = methods.iter().position(|m| m.app_approval).unwrap_or(0);
                    run.methods = methods;
                    run.phase = Phase::ChooseMethod;
                    run.show_dialog = !run.at_start;
                    cx.notify();
                } else {
                    let id = methods.first().map(|m| m.id.clone());
                    self.run_open(id.as_deref(), cx);
                }
            }
        }
    }

    pub fn choose_run_method(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(run) = &mut self.banks.run {
            run.method = index.min(run.methods.len().saturating_sub(1));
            cx.notify();
        }
    }

    pub fn confirm_run_method(&mut self, cx: &mut Context<Self>) {
        let Some(run) = &self.banks.run else { return };
        if run.phase != Phase::ChooseMethod {
            return;
        }
        let id = run.methods.get(run.method).map(|m| m.id.clone());
        self.run_open(id.as_deref(), cx);
    }

    fn run_open(&mut self, method: Option<&str>, cx: &mut Context<Self>) {
        let Some(run) = &mut self.banks.run else { return };
        let Some(handle) = run.handle.as_mut() else { return };
        if let Some(id) = method {
            handle.choose_method(id);
        }
        run.phase = Phase::Connecting;
        cx.notify();
        let job = Job::Fetch(run.connection);
        self.bank_step(job, error_log::open_line(method), Box::new(|bank| bank.open()), cx);
    }

    /// The dialog is open: take over the accounts the bank reports and plan the fetches.
    fn run_opened(&mut self, accounts: &[BankAccount], cx: &mut Context<Self>) {
        let today = self.today();
        let Some(run) = &mut self.banks.run else { return };
        let id = run.connection;
        if let Some(store) = self.store.as_mut()
            && let Err(e) = store.report_accounts(id, &reported(accounts))
        {
            log::error!("cannot store the accounts of bank connection {}: {e}", id.0);
        }
        self.reload_banks();
        let Some(view) = self.banks.view(id).cloned() else { return };
        let Some(run) = &mut self.banks.run else { return };
        for (order, account) in view.accounts.iter().filter(|a| a.account.selected).enumerate() {
            let label = account.label();
            let Some(bank_account) =
                accounts.iter().find(|b| same_identifier(&b.identifier, &account.account.identifier))
            else {
                run.fail(order, label, Failure::AccountGone);
                continue;
            };
            if let Some(failure) = account.availability.failure() {
                run.fail(order, label, failure);
                continue;
            }
            let Some(format) = account.availability.format() else { continue };
            run.todo.push_back(Planned {
                order,
                listed: account.account.identifier.clone(),
                account: bank_account.clone(),
                format: bank_format(format),
                period: fetch_period(account.account.last_fetch_at.as_deref(), today),
                label,
                product_name: account.account.product_name.clone(),
            });
        }
        run.total = run.todo.len();
        let ticked = view.accounts.iter().filter(|a| a.account.selected).count();
        run.log.note(format!("{ticked} accounts ticked, {} to fetch", run.total));
        self.run_next_account(cx);
    }

    fn run_next_account(&mut self, cx: &mut Context<Self>) {
        let Some(run) = &mut self.banks.run else { return };
        if run.cancel || run.fatal.is_some() {
            return self.run_finish_dialog(cx);
        }
        let Some(planned) = run.todo.pop_front() else { return self.run_finish_dialog(cx) };
        run.phase = Phase::Fetching { n: run.total - run.todo.len(), of: run.total };
        run.approval = None;
        let (account, format, period) = (planned.account.clone(), planned.format, planned.period);
        let what = error_log::fetch_line(planned.order + 1, format, period);
        run.current = Some((planned, None));
        cx.notify();
        let job = Job::Fetch(run.connection);
        self.bank_step(job, what, Box::new(move |bank| bank.fetch(&account, format, period)), cx);
    }

    /// One account's statements arrived; CAMT is read on the background executor.
    fn run_fetched(&mut self, fetched: Fetched, cx: &mut Context<Self>) {
        let today = self.today();
        let Some(run) = &mut self.banks.run else { return };
        let Some((planned, _)) = &run.current else { return };
        let identifier = planned.account.identifier.clone();
        let task = cx.background_spawn(async move {
            match fetched {
                Fetched::Camt { booked, pending } => {
                    let sha = restgeld_store::digest(booked.iter().chain(&pending).map(Vec::as_slice));
                    let read = camt_statement(&identifier, &booked, &pending).map(|s| (s, sha));
                    #[cfg(feature = "debug-log")]
                    let detail = if read.is_err() { error_log::camt_detail(&booked, &pending) } else { Vec::new() };
                    #[cfg(not(feature = "debug-log"))]
                    let detail = Vec::new();
                    (read, detail)
                }
                Fetched::Mt940 { booked, pending } => {
                    let prints: Vec<String> =
                        booked.iter().map(|t| restgeld_store::ledger::fingerprint(AccountId(0), t)).collect();
                    let sha = restgeld_store::digest(prints.iter().map(String::as_bytes));
                    let mut statement = empty_statement(&identifier);
                    statement.currency = booked.first().and_then(|t| Currency::from_code(&t.currency));
                    statement.created = Some(format!("{today}T00:00:00"));
                    statement.transactions = booked;
                    statement.skipped_pending = pending;
                    (Ok((statement, sha)), Vec::new())
                }
            }
        });
        let id = run.connection;
        cx.spawn(async move |this, cx| {
            let (result, detail) = task.await;
            let _ = this.update(cx, |this, cx| this.run_read(id, result, detail, cx));
        })
        .detach();
    }

    /// `detail`: what the detailed error log (feature `debug-log`) says about a failed read.
    fn run_read(
        &mut self,
        id: ConnectionId,
        result: Result<(Statement, String), Failure>,
        detail: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(run) = self.banks.run.as_mut().filter(|r| r.connection == id) else { return };
        let Some((planned, _)) = run.current.take() else { return };
        match result {
            Err(failure) => {
                run.log.note(format!("account {}: the statements could not be read", planned.order + 1));
                for line in detail {
                    run.log.note(line);
                }
                run.fail(planned.order, planned.label, failure);
                self.run_next_account(cx);
            }
            Ok((statement, sha)) => {
                let balance = has_booked_balance(&statement);
                run.log.note(format!(
                    "account {}: read {} bookings, {} pending left out, {}",
                    planned.order + 1,
                    statement.transactions.len(),
                    statement.skipped_pending,
                    if balance { "with a balance" } else { "no balance in the statements" }
                ));
                if balance {
                    run.current = Some((planned, Some(statement)));
                    return self.run_account_done(sha, cx);
                }
                // No balance in the statements, and none ever in MT940: ask the bank.
                let account = planned.account.clone();
                let what = format!("ask the balance of account {}", planned.order + 1);
                run.current = Some((planned, Some(statement)));
                run.pending_sha = Some(sha);
                cx.notify();
                let job = Job::Fetch(id);
                self.bank_step(job, what, Box::new(move |bank| bank.balance(&account)), cx);
            }
        }
    }

    fn run_balance(&mut self, balance: Option<restgeld_fints::Balance>, cx: &mut Context<Self>) {
        let (today, now) = (self.today(), self.now());
        let Some(run) = &mut self.banks.run else { return };
        let Some((planned, Some(statement))) = &mut run.current else { return };
        if let Some(balance) = balance
            && let Err(failure) = requested_balance(statement, &balance, today)
        {
            let (order, label) = (planned.order, planned.label.clone());
            run.current = None;
            run.log.note(format!("account {}: the balance does not fit the statements", order + 1));
            run.fail(order, label, failure);
            return self.run_next_account(cx);
        }
        // The balance was asked just now: newer than any stored before.
        statement.created = Some(now);
        let sha = run.pending_sha.take().unwrap_or_default();
        self.run_account_done(sha, cx);
    }

    fn run_account_done(&mut self, sha: String, cx: &mut Context<Self>) {
        let Some(run) = &mut self.banks.run else { return };
        let Some((planned, Some(statement))) = run.current.take() else { return };
        run.fetched.push(FetchedAccount {
            order: planned.order,
            connection: run.connection,
            listed: planned.listed,
            label: planned.label,
            product_name: planned.product_name,
            format: fetch_format(planned.format),
            statement,
            sha256: sha,
        });
        self.run_next_account(cx);
    }

    /// Ends the dialog with the bank, then stores what was fetched (bank-sync: Dialogs are ended).
    fn run_finish_dialog(&mut self, cx: &mut Context<Self>) {
        let Some(run) = &mut self.banks.run else { return };
        run.phase = Phase::Ending;
        run.approval = None;
        run.show_dialog = false;
        // The account in progress is given up and stored nowhere.
        run.current = None;
        let id = run.connection;
        cx.notify();
        let Some(mut handle) = run.handle.take() else {
            return self.run_ended(id, None, cx);
        };
        let task = cx.background_spawn(async move {
            handle.cancel();
            handle.end()
        });
        cx.spawn(async move |this, cx| {
            let ended = task.await;
            let _ = this.update(cx, |this, cx| this.run_ended(id, Some(&ended), cx));
        })
        .detach();
    }

    fn run_ended(&mut self, id: ConnectionId, ended: Option<&Ended>, cx: &mut Context<Self>) {
        if let Some(ended) = ended {
            self.keep_session(id, ended);
        }
        let Some(run) = self.banks.run.as_mut().filter(|r| r.connection == id) else { return };
        if let Some(ended) = ended {
            run.log.exchange("end the dialog", ended.trace.clone());
        }
        // A wrong PIN must not lock the access: the remembered one goes (bank-connection: PIN rejected).
        if run.pin_rejected()
            && let Some(Err(e)) = self.store.as_ref().map(|s| s.forget_pin(id))
        {
            log::error!("cannot forget the rejected PIN: {e}");
        }
        run.phase = Phase::Storing;
        cx.notify();
        self.store_next_fetch(cx);
    }

    /// The session and the login name the bank assigned, for the next time.
    fn keep_session(&self, id: ConnectionId, ended: &Ended) {
        let Some(store) = &self.store else { return };
        let mut saved = store.set_session(id, ended.session.as_deref());
        let current = self.banks.view(id).map(|v| v.connection.login_name.clone());
        if !ended.login_name.is_empty() && current.as_deref() != Some(ended.login_name.as_str()) {
            saved = saved.and_then(|()| store.set_login_name(id, &ended.login_name));
        }
        if let Err(e) = saved {
            log::error!("cannot keep the bank session of connection {}: {e}", id.0);
        }
    }

    /// Hands a finished run's accounts to the import, once no file import runs.
    pub(crate) fn store_next_fetch(&mut self, cx: &mut Context<Self>) {
        if self.import.running || self.import.asking.is_some() {
            return;
        }
        let Some(run) = &mut self.banks.run else { return };
        if run.phase != Phase::Storing {
            return;
        }
        let fetched = std::mem::take(&mut run.fetched);
        let failures = std::mem::take(&mut run.failures);
        let (bank_name, at_start) = (run.bank_name.clone(), run.at_start);
        let clear = std::mem::take(&mut self.banks.clear_results);
        let rows = self.import_fetched(&bank_name, fetched, &failures, clear, at_start, cx);
        if let Some(run) = &mut self.banks.run {
            run.rows = rows;
        }
    }

    /// The import of a run's accounts is done: note the outcome and start the next fetch.
    pub(crate) fn fetch_stored(&mut self, cx: &mut Context<Self>) {
        let Some(mut run) = self.banks.run.take() else { return };
        let id = run.connection;
        let (outcome, text) = match (&run.fatal, run.cancel) {
            (Some(failure), _) => (failure.key(), Some(errors::bank_failure_after_fetch(failure, run.pin_remembered))),
            (None, true) => ("cancelled".to_owned(), None),
            (None, false) if self.import.failed_accounts > 0 => ("partial".to_owned(), None),
            (None, false) => (String::new(), None),
        };
        for row in self.import.rows.get(run.rows.clone()).unwrap_or_default() {
            run.log.note(if row.waiting.is_some() {
                "a new account waits to be added".to_owned()
            } else if row.errors.is_empty() {
                format!(
                    "imported an account: {} read, {} new, {} already there, {} pending left out",
                    row.read, row.new, row.duplicate, row.pending_skipped
                )
            } else {
                format!("an account was not imported ({} problems)", row.errors.len())
            });
        }
        let result = if outcome.is_empty() { "done" } else { outcome.as_str() };
        run.log.note(format!("result: {result}, accounts failed: {}", self.import.failed_accounts));
        if outcome.is_empty() || outcome == "cancelled" {
            log::info!("bank fetch; the error log:\n{}", run.log.text());
        } else {
            log::warn!("bank fetch failed; the error log:\n{}", run.log.text());
        }
        self.banks.logs.insert(id, run.log.clone());
        let now = self.now();
        if let Some(Err(e)) = self.store.as_ref().map(|s| s.record_fetch(id, &now, &outcome)) {
            self.report_store_error("cannot note the fetch", &e);
        }
        match text {
            Some(text) => {
                self.banks.last_failure.insert(id, text);
            }
            None => {
                self.banks.last_failure.remove(&id);
            }
        }
        self.reload_banks();
        cx.notify();
        self.start_next_fetch(cx);
    }

    /// "Cancel" on a card or in the approval dialog (bank-sync: Progress and cancel).
    pub fn cancel_fetch(&mut self, id: ConnectionId, cx: &mut Context<Self>) {
        if let Some(pos) = self.banks.queue.iter().position(|q| q.connection == id) {
            self.banks.queue.remove(pos);
            cx.notify();
            return;
        }
        let Some(run) = self.banks.run.as_mut().filter(|r| r.connection == id) else { return };
        if run.cancel || matches!(run.phase, Phase::Ending | Phase::Storing) {
            return;
        }
        run.cancel = true;
        run.show_dialog = false;
        self.focus_request = Some(FocusTarget::Root);
        // Between steps (waiting for the user) it ends at once; else when the step returns.
        if run.handle.is_some() {
            self.run_finish_dialog(cx);
        }
        cx.notify();
    }

    /// "Approve" on the notice of a fetch at start.
    pub fn show_run_dialog(&mut self, cx: &mut Context<Self>) {
        if let Some(run) = &mut self.banks.run {
            run.show_dialog = true;
            if let Some(view) = &run.approval
                && view.tan.is_some()
            {
                self.focus_request = Some(FocusTarget::Tan);
            }
            cx.notify();
        }
    }

    // ------------------------------------------------------------------ steps and approvals

    /// Runs one exchange with the bank on the background executor (design D5).
    /// Runs `work` with the job's bank on the background executor; `what` names it in the error log.
    fn bank_step(&mut self, job: Job, what: String, work: BankWork, cx: &mut Context<Self>) {
        let handle = match job {
            Job::Connect(serial) => self.banks.connect_dialog(serial).and_then(|d| d.handle.take()),
            Job::Fetch(id) => self.banks.run.as_mut().filter(|r| r.connection == id).and_then(|r| r.handle.take()),
        };
        let Some(mut handle) = handle else { return };
        let task = cx.background_spawn(async move {
            let result = work(handle.as_mut());
            let trace = handle.trace();
            (handle, result, trace)
        });
        cx.spawn(async move |this, cx| {
            let (handle, result, trace) = task.await;
            let _ = this.update(cx, |this, cx| {
                let log = match job {
                    Job::Connect(serial) => this.banks.connect_dialog(serial).map(|d| &mut d.log),
                    Job::Fetch(id) => this.banks.run.as_mut().filter(|r| r.connection == id).map(|r| &mut r.log),
                };
                if let Some(log) = log {
                    log.step(&what, trace, &result);
                }
                this.step_done(job, handle, result, cx);
            });
        })
        .detach();
    }

    fn step_done(&mut self, job: Job, handle: Box<dyn Bank>, result: Result<Step, BankError>, cx: &mut Context<Self>) {
        match job {
            Job::Connect(serial) => self.connect_step_done(serial, handle, result, cx),
            Job::Fetch(id) => self.run_step_done(id, handle, result, cx),
        }
    }

    fn connect_step_done(
        &mut self,
        dialog: u64,
        handle: Box<dyn Bank>,
        result: Result<Step, BankError>,
        cx: &mut Context<Self>,
    ) {
        // Only the dialog that sent the step waits for it: one closed meanwhile, or a new one, does not.
        if self.banks.connect_dialog(dialog).is_none() {
            return Self::end_quietly(handle, None, cx);
        }
        match result {
            Err(e) => self.connect_failed(&Failure::Bank(e), Some(handle), cx),
            Ok(Step::Approval(approval)) => {
                let serial = self.next_serial();
                let view = Self::approval_view(Job::Connect(dialog), &approval, serial, cx);
                if let Some(d) = self.banks.connect_dialog(dialog) {
                    d.handle = Some(handle);
                    d.busy = false;
                    d.step = ConnectStep::Approval;
                    d.approval = Some(view);
                }
                self.after_approval(Job::Connect(dialog), cx);
            }
            Ok(Step::Done(Outcome::Opened(accounts))) => self.connect_opened(accounts, handle, cx),
            Ok(Step::Done(_)) => self.connect_failed(&Failure::Bank(BankError::Internal), Some(handle), cx),
        }
    }

    fn run_step_done(
        &mut self,
        id: ConnectionId,
        handle: Box<dyn Bank>,
        result: Result<Step, BankError>,
        cx: &mut Context<Self>,
    ) {
        let Some(run) = self.banks.run.as_mut().filter(|r| r.connection == id) else {
            return Self::end_quietly(handle, Some(id), cx);
        };
        run.handle = Some(handle);
        if run.cancel {
            return self.run_finish_dialog(cx);
        }
        let in_account = run.current.is_some();
        match result {
            Err(e) => {
                let failure = Failure::Bank(e);
                let ends = failure.ends_dialog();
                if let Some((planned, _)) = run.current.take() {
                    run.fail(planned.order, planned.label, failure.clone());
                }
                run.approval = None;
                if !in_account || ends {
                    // The rest cannot be fetched in this dialog either.
                    let rest: Vec<(usize, String)> = run.todo.drain(..).map(|p| (p.order, p.label)).collect();
                    for (order, label) in rest {
                        run.fail(order, label, failure.clone());
                    }
                    // A rejected PIN fails the whole access, whichever step the bank refused.
                    if !in_account || failure == Failure::Bank(BankError::PinRejected) {
                        run.fatal = Some(failure);
                    }
                    return self.run_finish_dialog(cx);
                }
                self.run_next_account(cx);
            }
            Ok(Step::Approval(approval)) => {
                let serial = self.next_serial();
                let view = Self::approval_view(Job::Fetch(id), &approval, serial, cx);
                if let Some(run) = &mut self.banks.run {
                    run.approval = Some(view);
                    run.phase = Phase::Approval;
                    run.show_dialog = run.show_dialog || !run.at_start;
                }
                self.after_approval(Job::Fetch(id), cx);
            }
            Ok(Step::Done(Outcome::Opened(accounts))) => {
                run.approval = None;
                self.run_opened(&accounts, cx);
            }
            Ok(Step::Done(Outcome::Fetched(fetched))) => {
                run.approval = None;
                self.run_fetched(fetched, cx);
            }
            Ok(Step::Done(Outcome::Balance(balance))) => {
                run.approval = None;
                self.run_balance(balance, cx);
            }
        }
    }

    /// The approval as the dialog shows it: the TAN field, the picture or the flicker frames.
    fn approval_view(job: Job, approval: &Approval, serial: u64, cx: &mut Context<Self>) -> ApprovalView {
        let Approval::Tan { picture, flicker, .. } = approval else {
            return ApprovalView {
                approval: approval.clone(),
                serial,
                busy: false,
                tan: None,
                picture: None,
                flicker: None,
                frame: 0,
                _subscription: None,
            };
        };
        let input = cx.new(|cx| TextInput::plain(t!("approval.tan").to_string(), "approval-tan", cx));
        let subscription = cx.subscribe(&input, move |this, _, ev: &TextInputEvent, cx| {
            if *ev == TextInputEvent::Submit {
                this.submit_tan(job, cx);
            }
        });
        ApprovalView {
            approval: approval.clone(),
            serial,
            busy: false,
            tan: Some(input),
            picture: picture.as_ref().map(|p| picture_view(p, PICTURE_MAX)),
            flicker: flicker.as_deref().and_then(flicker::frames),
            frame: 0,
            _subscription: Some(subscription),
        }
    }

    /// What follows a new approval: the first poll's timer, the flicker, the focus.
    fn after_approval(&mut self, job: Job, cx: &mut Context<Self>) {
        let Some(view) = self.banks.approval_mut(job) else { return };
        let (serial, approval, flickers) = (view.serial, view.approval.clone(), view.flicker.is_some());
        match approval {
            Approval::App { wait, automatic: true, .. } => Self::schedule_poll(job, serial, wait, cx),
            Approval::App { .. } => {}
            Approval::Tan { .. } => {
                if flickers {
                    Self::animate_flicker(job, serial, cx);
                }
                let shown = match job {
                    Job::Connect(_) => true,
                    Job::Fetch(_) => self.banks.run.as_ref().is_some_and(|r| r.show_dialog),
                };
                if shown {
                    self.focus_request = Some(FocusTarget::Tan);
                }
            }
        }
        cx.notify();
    }

    /// Asks the bank again once `wait` has passed, as long as this approval still waits.
    fn schedule_poll(job: Job, serial: u64, wait: Duration, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(wait).await;
            let _ = this.update(cx, |this, cx| {
                if this.banks.approval_mut(job).is_some_and(|v| v.serial == serial && !v.busy) {
                    this.poll_approval(job, cx);
                }
            });
        })
        .detach();
    }

    /// Asks the bank whether the user approved in the app ("I have approved", or by the timer).
    pub fn poll_approval(&mut self, job: Job, cx: &mut Context<Self>) {
        let Some(view) = self.banks.approval_mut(job) else { return };
        if view.busy || !matches!(view.approval, Approval::App { .. }) {
            return;
        }
        view.busy = true;
        cx.notify();
        self.bank_step(job, "ask whether the approval was given".to_owned(), Box::new(|bank| bank.poll()), cx);
    }

    /// Hands the typed TAN to the bank (bank-connection: Typed TAN).
    pub fn submit_tan(&mut self, job: Job, cx: &mut Context<Self>) {
        let Some(view) = self.banks.approval_mut(job) else { return };
        if view.busy {
            return;
        }
        let Some(input) = view.tan.clone() else { return };
        let tan = input.read(cx).text().trim().to_owned();
        if tan.is_empty() {
            return;
        }
        view.busy = true;
        input.update(cx, TextInput::clear);
        cx.notify();
        self.bank_step(job, "hand in the typed TAN".to_owned(), Box::new(move |bank| bank.submit_tan(&tan)), cx);
    }

    /// Steps the flicker frames while this approval is shown (design D10).
    fn animate_flicker(job: Job, serial: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let speed = this.update(cx, |this, _| this.settings.flicker.clamped().speed).unwrap_or(0);
                if speed == 0 {
                    break;
                }
                cx.background_executor().timer(crate::motion::flicker_frame(speed)).await;
                let going = this
                    .update(cx, |this, cx| {
                        let Some(view) = this.banks.approval_mut(job).filter(|v| v.serial == serial) else {
                            return false;
                        };
                        let len = view.flicker.as_ref().map_or(1, Vec::len).max(1);
                        view.frame = (view.frame + 1) % len;
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !going {
                    break;
                }
            }
        })
        .detach();
    }

    /// Wider or narrower bars, faster or slower; remembered (bank-connection: Flicker code).
    pub fn change_flicker(&mut self, width: i32, speed: i32, cx: &mut Context<Self>) {
        let current = self.settings.flicker.clamped();
        let step = |value: u32, delta: i32| value.saturating_add_signed(delta);
        self.settings.flicker =
            crate::settings::FlickerPrefs { width: step(current.width, width), speed: step(current.speed, speed) }
                .clamped();
        self.save_settings();
        cx.notify();
    }

    /// Ends a bank's dialog without anyone waiting for it; keeps the session of a saved connection.
    fn end_quietly(handle: Box<dyn Bank>, connection: Option<ConnectionId>, cx: &mut Context<Self>) {
        let task = cx.background_spawn(async move {
            let mut handle = handle;
            handle.cancel();
            handle.end()
        });
        cx.spawn(async move |this, cx| {
            let ended = task.await;
            if let Some(id) = connection {
                let _ = this.update(cx, |this, cx| {
                    this.keep_session(id, &ended);
                    this.reload_banks();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    // ------------------------------------------------------------------ cards

    /// The error log a "Copy error log" button offers, if there is one (bank-sync: Error log).
    pub fn error_log(&self, source: LogSource) -> Option<&ErrorLog> {
        let log = match source {
            LogSource::Connect => self.banks.connect.as_ref().map(|d| &d.log),
            LogSource::Card(id) => self.banks.logs.get(&id),
        };
        log.filter(|log| !log.is_empty())
    }

    /// Puts the error log on the clipboard.
    pub fn copy_error_log(&mut self, source: LogSource, cx: &mut Context<Self>) {
        let Some(text) = self.error_log(source).map(ErrorLog::text) else { return };
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        self.banks.copied = Some(source);
        cx.notify();
    }

    pub fn toggle_card_accounts(&mut self, id: ConnectionId, cx: &mut Context<Self>) {
        self.banks.open_accounts = if self.banks.open_accounts == Some(id) { None } else { Some(id) };
        self.banks.open_methods = None;
        cx.notify();
    }

    pub fn toggle_card_methods(&mut self, id: ConnectionId, cx: &mut Context<Self>) {
        self.banks.open_methods = if self.banks.open_methods == Some(id) { None } else { Some(id) };
        self.banks.open_accounts = None;
        cx.notify();
    }

    /// Another approval method for the next fetches, kept in the stored session.
    pub fn set_card_method(&mut self, id: ConnectionId, method: &str, cx: &mut Context<Self>) {
        let Some(store) = &self.store else { return };
        let changed = store
            .session(id)
            .map(|session| session.and_then(|session| self.banking.session_with_method(&session, method)));
        match changed {
            Ok(Some(session)) => {
                if let Err(e) = store.set_session(id, Some(&session)) {
                    self.report_store_error("cannot change the approval method", &e);
                }
            }
            Ok(None) => {}
            Err(e) => self.report_store_error("cannot change the approval method", &e),
        }
        self.reload_banks();
        cx.notify();
    }

    pub fn ask_remove_connection(&mut self, id: Option<ConnectionId>, cx: &mut Context<Self>) {
        self.banks.confirm_remove = id;
        cx.notify();
    }

    /// Removes a connection; its accounts and transactions stay (bank-connection: Disconnect).
    pub fn remove_connection(&mut self, id: ConnectionId, cx: &mut Context<Self>) {
        if self.banks.busy(id) {
            return;
        }
        if let Some(Err(e)) = self.store.as_ref().map(|s| s.delete_connection(id)) {
            self.report_store_error("cannot remove the bank connection", &e);
        }
        self.banks.confirm_remove = None;
        self.banks.last_failure.remove(&id);
        self.drop_parked(id);
        self.reload_banks();
        cx.notify();
    }
}

impl Run {
    fn new(connection: ConnectionId, bank_name: String, at_start: bool, pin_remembered: bool) -> Self {
        Self {
            connection,
            bank_name,
            phase: Phase::Connecting,
            approval: None,
            show_dialog: false,
            at_start,
            cancel: false,
            methods: Vec::new(),
            method: 0,
            handle: None,
            todo: VecDeque::new(),
            current: None,
            total: 0,
            fetched: Vec::new(),
            failures: Vec::new(),
            fatal: None,
            pin_remembered,
            pending_sha: None,
            log: ErrorLog::default(),
            rows: 0..0,
        }
    }
}

/// A bank connected, with the approval methods its new session names.
type Connected = Result<(Box<dyn Bank>, Vec<Method>), BankError>;

/// Connects and, where `fresh`, sets up the bank session, which names the approval methods; with
/// the messages this took, for the error log.
fn session_setup(service: &dyn BankService, access: &Access, fresh: bool) -> (Connected, Vec<String>) {
    let mut handle = match service.connect(access) {
        Ok(handle) => handle,
        Err(error) => return (Err(error), Vec::new()),
    };
    let methods = if fresh { handle.methods() } else { Ok(Vec::new()) };
    let trace = handle.trace();
    (methods.map(|methods| (handle, methods)), trace)
}

fn methods_of(connected: &Connected) -> Result<Vec<Method>, BankError> {
    connected.as_ref().map(|(_, methods)| methods.clone()).map_err(Clone::clone)
}

fn reported(accounts: &[BankAccount]) -> Vec<ReportedAccount> {
    accounts
        .iter()
        .map(|a| ReportedAccount {
            identifier: a.identifier.clone(),
            product_name: a.product_name.clone(),
            format: a.format.map(fetch_format),
        })
        .collect()
}

fn load_connections(
    store: &Store,
    service: &dyn BankService,
) -> Result<Vec<ConnectionView>, restgeld_store::StoreError> {
    let mut views = Vec::new();
    for connection in store.connections()? {
        let mut accounts = Vec::new();
        for account in store.connection_accounts(connection.id)? {
            let known = store.account_by_identifier(&account.identifier)?;
            let (fixed, files) = match &known {
                Some(a) => (store.fetched_as(a.id)?, store.has_file_bookings(a.id)?),
                None => (None, false),
            };
            let availability = Availability::of(account.format, fixed, files);
            accounts.push(AccountView { availability, name: known.map(|a| a.name), account });
        }
        let (methods, method) =
            store.session(connection.id)?.and_then(|s| service.session_methods(&s)).unwrap_or_default();
        let listed = service.lookup(&connection.blz).is_some();
        views.push(ConnectionView { connection, accounts, listed, methods, method });
    }
    Ok(views)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fetch_period_first_and_later() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 15).unwrap();
        assert_eq!(fetch_period(None, today), Period { from: None, to: today });
        let later = fetch_period(Some("2026-12-01T08:30:00"), today);
        assert_eq!(later, Period { from: NaiveDate::from_ymd_opt(2026, 11, 17), to: today });
        // A fetch today asks from two weeks back as well.
        assert_eq!(fetch_period(Some("2026-12-15T07:00:00"), today).from, NaiveDate::from_ymd_opt(2026, 12, 1));
        assert_eq!(fetch_period(Some("garbage"), today).from, None);
    }

    // bank-sync: Statement format
    #[test]
    fn camt_is_preferred_and_mt940_stays_mt940() {
        use FetchFormat::{Camt, Mt940};
        assert_eq!(Availability::of(Some(Camt), None, false), Availability::Fetch(Camt));
        assert_eq!(Availability::of(Some(Camt), None, true), Availability::Fetch(Camt), "CAMT takes files too");
        assert_eq!(Availability::of(Some(Mt940), None, false), Availability::Fetch(Mt940));
        assert_eq!(Availability::of(Some(Camt), Some(Mt940), false), Availability::Fetch(Mt940));
        assert_eq!(Availability::of(Some(Mt940), None, true), Availability::FileBookings);
        assert_eq!(Availability::of(Some(Mt940), Some(Camt), false), Availability::FormatDropped);
        assert_eq!(Availability::of(None, Some(Camt), false), Availability::NoFormat);
        assert_eq!(Availability::of(None, None, false), Availability::NoFormat);
    }

    #[test]
    fn login_name_is_masked() {
        assert_eq!(mask_login("mustermann"), "mu••••••nn");
        // The length does not show either.
        assert_eq!(mask_login("erika.mustermann"), "er••••••nn");
        assert_eq!(mask_login("abcd"), "a•••");
        assert_eq!(mask_login("x"), "x•••");
        assert_eq!(mask_login(""), "");
        assert!(!mask_login("VR12345678").contains("345"));
    }

    #[test]
    fn failure_keys_hold_no_bank_text() {
        let refused = Failure::Bank(BankError::Bank { code: "9010".into(), message: "Frau Mustermann, nein".into() });
        assert_eq!(refused.key(), "bank:9010");
        assert_eq!(Failure::Bank(BankError::PinRejected).key(), "pin_rejected");
        assert!(Failure::Bank(BankError::Unreachable).ends_dialog());
        assert!(!Failure::Bank(BankError::FormatNotOffered).ends_dialog());
        assert!(!Failure::OtherAccount.ends_dialog());
    }
}
