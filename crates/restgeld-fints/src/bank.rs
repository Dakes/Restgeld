//! What restgeld needs from a bank, in its own plain types (add-fints-sync, design D1).
//!
//! The app talks to a [`Bank`] and never to the `FinTS` library. The real implementation is in
//! `adapter`; a scripted one serves the tests and `--demo`. Every call blocks until the bank has
//! answered, so callers run each step on a background thread (design D5).

use std::{fmt, time::Duration};

use chrono::NaiveDate;
use restgeld_core::TransactionData;

/// An online banking PIN. Never printed; overwritten when dropped.
#[derive(Clone, PartialEq, Eq)]
pub struct Pin(String);

impl Pin {
    pub fn new(pin: impl Into<String>) -> Self {
        Self(pin.into())
    }

    pub(crate) fn expose(&self) -> &str {
        &self.0
    }

    /// Whether this is `pin`: for the scripted bank of the app's tests and demo.
    pub fn matches(&self, pin: &str) -> bool {
        self.0 == pin
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Drop for Pin {
    fn drop(&mut self) {
        let mut bytes = std::mem::take(&mut self.0).into_bytes();
        bytes.fill(0);
        std::hint::black_box(&bytes);
    }
}

impl fmt::Debug for Pin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Pin(…)")
    }
}

/// One access to a bank: which bank, who, and what the bank assigned to this installation.
#[derive(Clone, Debug)]
pub struct Access {
    /// The bank code; the server address comes from the directory.
    pub blz: String,
    pub login_name: String,
    pub pin: Pin,
    /// The stored bank session (system ID, bank parameters, approval method), if any.
    pub session: Option<String>,
}

/// An approval method the bank allows for this user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Method {
    /// The bank's number of the method; pass it to [`Bank::choose_method`].
    pub id: String,
    /// The bank's name for it.
    pub name: String,
    /// Approval in the banking app, without typing a TAN.
    pub app_approval: bool,
}

/// The formats a statement can be fetched in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    Camt,
    Mt940,
}

/// An account the bank reports for the access.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BankAccount {
    /// The IBAN, or the bank's account number where it reports no IBAN.
    pub identifier: String,
    pub product_name: Option<String>,
    /// The format the bank offers for it, CAMT preferred; `None` when it offers neither.
    pub format: Option<Format>,
    /// How many days of bookings the bank keeps in that format, when it says so.
    pub days_kept: Option<u32>,
}

/// A picture to scan (photoTAN, QR code).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub mime: String,
    pub data: Vec<u8>,
}

/// What the bank wants before it goes on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Approval {
    /// Approve in the banking app. Ask the bank again with [`Bank::poll`], not before `wait`
    /// has passed; where `automatic` is false, only when the user says so.
    App { message: String, wait: Duration, automatic: bool },
    /// Type a TAN and hand it to [`Bank::submit_tan`].
    Tan {
        message: String,
        picture: Option<Picture>,
        /// The flicker code as the bank sent it.
        flicker: Option<String>,
        /// Set when the TAN typed before was wrong.
        wrong: Option<WrongTan>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WrongTan {
    pub attempts_left: Option<u32>,
}

/// One account's statements as fetched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fetched {
    /// The raw CAMT documents, for the same parser that reads export files.
    Camt { booked: Vec<Vec<u8>>, pending: Vec<Vec<u8>> },
    /// MT940 bookings, already mapped; `pending` only counts the entries not yet booked.
    Mt940 { booked: Vec<TransactionData>, pending: usize },
}

/// The booked balance the bank reports on request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Balance {
    pub cents: i64,
    pub currency: String,
    pub date: Option<NaiveDate>,
}

/// The result of a finished job.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Opened(Vec<BankAccount>),
    Fetched(Fetched),
    Balance(Option<Balance>),
}

/// Where a job stands after one exchange with the bank.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Done(Outcome),
    /// The job waits; go on with [`Bank::poll`] or [`Bank::submit_tan`].
    Approval(Approval),
}

/// The days to fetch, both inclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Period {
    /// `None`: everything the bank keeps.
    pub from: Option<NaiveDate>,
    pub to: NaiveDate,
}

/// What to keep after the dialog ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ended {
    /// The bank session to store for the next time.
    pub session: Option<String>,
    /// The login name, which a bank can assign anew during a dialog.
    pub login_name: String,
    /// The messages since the last [`Bank::trace`], the end of the dialog included.
    pub trace: Vec<String>,
}

/// Why a connect or fetch failed. `Display` is English for logs of counts and codes only; the
/// app has its own texts per kind. `Bank::message` is the bank's own text and never logged.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BankError {
    #[error("this build has no FinTS product registration number")]
    NoRegistration,
    #[error("the bank directory does not list this bank code")]
    UnknownBank,
    #[error("the bank does not know restgeld's registration yet (9078)")]
    NotRegistered,
    #[error("the bank did not accept the PIN")]
    PinRejected,
    #[error("the bank has locked this access")]
    Locked,
    #[error("the approval was rejected or the TAN was not accepted ({code})")]
    ApprovalRejected { code: String, message: String },
    #[error("the approval was not given in time")]
    ApprovalTimeout,
    #[error("the bank could not be reached")]
    Unreachable,
    #[error("the bank's certificate is not trusted")]
    Certificate,
    #[error("the bank's server answered unexpectedly")]
    Unexpected,
    #[error("the bank does not offer this account's statements in this format")]
    FormatNotOffered,
    #[error("the bank's answer could not be read completely")]
    Incomplete,
    #[error("restgeld refused to send a message")]
    Refused,
    #[error("the bank refused ({code})")]
    Bank { code: String, message: String },
    #[error("no job waits for an approval")]
    NothingPending,
    #[error("an internal error in the bank connection")]
    Internal,
    /// The `FinTS` library failed in a way restgeld has no other kind for; the name of its error
    /// kind, without its text, which can quote the bank's data.
    #[error("the FinTS library failed ({0})")]
    Library(&'static str),
}

impl BankError {
    /// Whether trying the same again later can help without the user changing anything.
    pub fn retry_makes_sense(&self) -> bool {
        matches!(self, Self::Unreachable | Self::Unexpected | Self::ApprovalTimeout | Self::Incomplete)
    }
}

/// A connection to one bank for one access. Calls block; see the module text.
pub trait Bank: Send {
    /// The approval methods the bank allows for the user. Needs no approval itself.
    fn methods(&mut self) -> Result<Vec<Method>, BankError>;

    /// Uses this method from now on; it is kept in the session.
    fn choose_method(&mut self, id: &str);

    /// Opens the dialog; done, it yields the accounts.
    fn open(&mut self) -> Result<Step, BankError>;

    /// Fetches one account's statements.
    fn fetch(&mut self, account: &BankAccount, format: Format, period: Period) -> Result<Step, BankError>;

    /// Asks for one account's booked balance.
    fn balance(&mut self, account: &BankAccount) -> Result<Step, BankError>;

    /// Asks whether the user approved in the banking app, and goes on with the waiting job.
    fn poll(&mut self) -> Result<Step, BankError>;

    /// Hands in a typed TAN, and goes on with the waiting job.
    fn submit_tan(&mut self, tan: &str) -> Result<Step, BankError>;

    /// Gives up the waiting job, if any. Sends nothing.
    fn cancel(&mut self);

    /// The messages exchanged since the last call, one line each: direction, segment names and
    /// return code numbers. Never a text or a value, so the lines may go into the error log.
    fn trace(&mut self) -> Vec<String>;

    /// Ends the dialog with the bank as far as it still answers.
    fn end(self: Box<Self>) -> Ended;
}
