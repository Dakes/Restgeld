//! [`Bank`] over the `FinTS` library (add-fints-sync, design D2, D3 and D5).
//!
//! The library runs the dialog; this module keeps it between steps, maps its types to ours,
//! takes the raw CAMT documents from the wire and cross-checks what the library returned
//! against what the bank really sent.

use std::{sync::Arc, time::Duration};

use chrono::{Datelike, NaiveDate};
use fints_client::{
    AccountBalance, BankConfig, Blz, Category, FinTSError, Pin as LibraryPin, ProductId, SecurityFunction,
    SessionState, TanMedia, Transaction, TransportKind, UserId,
    jiff::{Timestamp, civil::Date},
    jobs::{
        self, AccountInfo, BankClient, Credentials, Dialog, JobKind, Opened, Phase, Range, Resume, Statement, Support,
        TanChallenge, TanKind,
    },
    return_code::Credentials as CredentialsProblem,
};
use restgeld_core::{Money, TransactionData};

use crate::{
    ProductNumber,
    bank::{
        Access, Approval, Balance, Bank, BankAccount, BankError, Ended, Fetched, Format, Method, Outcome, Period,
        Picture, Step, WrongTan,
    },
    block_on, directory,
    transport::BankTransport,
    wire,
};

/// Connects to the bank of `access`. Sends nothing yet.
pub fn connect(access: &Access) -> Result<Box<dyn Bank>, BankError> {
    let number = ProductNumber::built_in().ok_or(BankError::NoRegistration)?;
    let bank = directory::lookup(&access.blz).ok_or(BankError::UnknownBank)?;
    // The library's entry carries the bank's quirk profile; its address is the directory's.
    let config = fints_client::bank_by_blz(&access.blz).filter(|config| config.url.as_str() == bank.url);
    let transport = BankTransport::new(&bank.url).map_err(|_| BankError::Refused)?;
    // Segment names and return code numbers only: the error log needs them after a failure.
    transport.trace();
    Ok(Box::new(FintsBank::new(access, &number, config.ok_or(BankError::UnknownBank)?, Arc::new(transport))))
}

/// The job that waits for an approval, with the library's ticket to go on.
enum Waiting {
    Open(Resume<Opened>),
    Fetch(Resume<Statement>, Format),
    Balance(Resume<Option<AccountBalance>>),
}

struct FintsBank {
    client: BankClient,
    credentials: Credentials,
    state: SessionState,
    transport: Arc<BankTransport>,
    dialog: Option<Dialog>,
    accounts: Vec<AccountInfo>,
    waiting: Option<Waiting>,
    /// The failure after which the library ended the dialog; every later job fails with it.
    ended: Option<BankError>,
}

impl FintsBank {
    fn new(access: &Access, number: &ProductNumber, config: BankConfig, transport: Arc<BankTransport>) -> Self {
        let user = UserId::new(access.login_name.as_str());
        // A stored session that cannot be read is dropped; the next dialog builds a new one.
        let state = access
            .session
            .as_deref()
            .and_then(|json| SessionState::from_json(json).ok())
            .unwrap_or_else(|| SessionState::new(&Blz::new(access.blz.as_str()), &user));
        let client = BankClient::new(config, ProductId::new(number.expose())).with_transport(transport.clone());
        let credentials = Credentials::new(user, LibraryPin::new(access.pin.expose()));
        Self { client, credentials, state, transport, dialog: None, accounts: Vec::new(), waiting: None, ended: None }
    }

    fn dialog(&mut self) -> Result<&mut Dialog, BankError> {
        self.dialog.as_mut().ok_or(BankError::Internal)
    }

    /// Fails a job in a dialog the library has ended with the failure that ended it, where the
    /// library would only say that the dialog is over.
    fn still_open(&self) -> Result<(), BankError> {
        self.ended.clone().map_or(Ok(()), Err)
    }

    /// Keeps a failure after which the library ended the dialog (a transport failure, an answer
    /// over the job's budget, the bank's 9800) for the jobs after it.
    fn settled(&mut self, result: Result<Step, BankError>) -> Result<Step, BankError> {
        if let Err(error) = &result
            && self.ended.is_none()
            && self.dialog.as_ref().is_some_and(|dialog| matches!(dialog.phase(), Phase::Ended))
        {
            self.ended = Some(error.clone());
        }
        result
    }

    fn account(&self, account: &BankAccount) -> Result<fints_client::Account, BankError> {
        let info = self.accounts.iter().find(|info| identifier(info) == account.identifier);
        info.ok_or(BankError::Internal)?.account().map_err(|_| BankError::FormatNotOffered)
    }

    fn opened(&mut self, step: jobs::Step<Opened>) -> Result<Step, BankError> {
        match step {
            jobs::Step::Done(done) => {
                self.accounts = done.value.accounts;
                let capabilities = self.dialog()?.capabilities(&[]);
                let accounts = self.accounts.iter().map(|info| {
                    let support = capabilities
                        .accounts
                        .iter()
                        .find(|account| account.key == info.key)
                        .and_then(|account| account.job(JobKind::Transactions))
                        .map(|job| &job.support);
                    let (format, days_kept) = match support {
                        Some(Support::Available { code: "HKCAZ", days_stored, .. }) => {
                            (Some(Format::Camt), *days_stored)
                        }
                        Some(Support::Available { code: "HKKAZ", days_stored, .. }) => {
                            (Some(Format::Mt940), *days_stored)
                        }
                        _ => (None, None),
                    };
                    BankAccount {
                        identifier: identifier(info),
                        product_name: info.product_name.clone().filter(|name| !name.trim().is_empty()),
                        format,
                        days_kept,
                    }
                });
                Ok(Step::Done(Outcome::Opened(accounts.collect())))
            }
            jobs::Step::NeedTan(challenge, resume) => {
                self.waiting = Some(Waiting::Open(resume));
                Ok(Step::Approval(approval(&challenge)))
            }
            _ => Err(BankError::Internal),
        }
    }

    /// The library's answer to a fetch step, or what restgeld still makes of its failure.
    fn fetch_step(
        &mut self,
        step: Result<jobs::Step<Statement>, FinTSError>,
        format: Format,
    ) -> Result<Step, BankError> {
        match step {
            Ok(step) => self.fetched(step, format),
            Err(error) => {
                let answers = self.transport.take_answers();
                match camt_despite(&error, format, &answers) {
                    Some(fetched) => {
                        note_library_text(&self.transport, &error);
                        self.transport.remark("the library could not read the CAMT documents; restgeld reads them");
                        Ok(Step::Done(Outcome::Fetched(fetched?)))
                    }
                    None => Err(failed(&self.transport, error)),
                }
            }
        }
    }

    fn fetched(&mut self, step: jobs::Step<Statement>, format: Format) -> Result<Step, BankError> {
        match step {
            jobs::Step::Done(done) => {
                let pending = done.value.pending.reported().map_or(0, <[Transaction]>::len);
                let fetched = settle_fetch(format, &self.transport.take_answers(), &done.value.booked, pending)?;
                Ok(Step::Done(Outcome::Fetched(fetched)))
            }
            jobs::Step::NeedTan(challenge, resume) => {
                self.waiting = Some(Waiting::Fetch(resume, format));
                Ok(Step::Approval(approval(&challenge)))
            }
            _ => Err(BankError::Internal),
        }
    }

    fn balanced(&mut self, step: jobs::Step<Option<AccountBalance>>) -> Result<Step, BankError> {
        match step {
            jobs::Step::Done(done) => {
                let balance = done.value.as_ref().map(booked_balance).transpose()?;
                let balance = settle_balance(&self.transport.take_answers(), balance)?;
                Ok(Step::Done(Outcome::Balance(balance)))
            }
            jobs::Step::NeedTan(challenge, resume) => {
                self.waiting = Some(Waiting::Balance(resume));
                Ok(Step::Approval(approval(&challenge)))
            }
            _ => Err(BankError::Internal),
        }
    }

    /// Goes on with the waiting job: asks for the outcome of an app approval, or hands in a TAN.
    fn resume(&mut self, tan: Option<&str>) -> Result<Step, BankError> {
        let waiting = self.waiting.take().ok_or(BankError::NothingPending)?;
        let dialog = self.dialog.as_mut().ok_or(BankError::Internal)?;
        macro_rules! go_on {
            ($resume:expr) => {
                match tan {
                    Some(tan) => block_on(dialog.submit_tan($resume, tan)),
                    None => block_on(dialog.poll($resume)),
                }
            };
        }
        match waiting {
            Waiting::Open(resume) => {
                let step = go_on!(resume).map_err(|error| failed(&self.transport, error))?;
                self.opened(step)
            }
            Waiting::Fetch(resume, format) => {
                let step = go_on!(resume);
                self.fetch_step(step, format)
            }
            Waiting::Balance(resume) => {
                let step = go_on!(resume).map_err(|error| failed(&self.transport, error))?;
                self.balanced(step)
            }
        }
    }
}

/// The approval methods the bank allows for the user, as the session knows them.
fn allowed_methods(state: &SessionState) -> Vec<Method> {
    let allowed = &state.allowed_security_functions;
    let methods = state.tan_methods().into_iter().filter(|method| allowed.contains(&method.security_function));
    methods
        .map(|method| Method {
            id: method.security_function.as_str().to_owned(),
            name: method.name.trim().to_owned(),
            app_approval: method.is_decoupled,
        })
        .collect()
}

/// The approval methods a stored bank session allows and the chosen one, without asking the bank;
/// `None` when the session cannot be read.
pub fn session_methods(session: &str) -> Option<(Vec<Method>, Option<String>)> {
    let state = SessionState::from_json(session).ok()?;
    let chosen = state.tan_method.as_ref().map(|function| function.as_str().to_owned());
    Some((allowed_methods(&state), chosen))
}

/// The stored bank session with another approval method chosen; `None` when it cannot be read.
pub fn session_with_method(session: &str, id: &str) -> Option<String> {
    let state = SessionState::from_json(session).ok()?;
    state.with_tan_method(&SecurityFunction::new(id)).to_json().ok()
}

impl Bank for FintsBank {
    fn methods(&mut self) -> Result<Vec<Method>, BankError> {
        self.transport.begin_job();
        let done = block_on(jobs::synchronise(&self.client, &self.credentials, &self.state))
            .map_err(|error| failed(&self.transport, error))?;
        self.state = done.value;
        Ok(allowed_methods(&self.state))
    }

    fn choose_method(&mut self, id: &str) {
        self.state = self.state.clone().with_tan_method(&SecurityFunction::new(id));
    }

    fn open(&mut self) -> Result<Step, BankError> {
        self.transport.begin_job();
        let (dialog, step) = block_on(jobs::open(&self.client, &self.credentials, &self.state))
            .map_err(|error| failed(&self.transport, error))?;
        self.dialog = Some(dialog);
        self.opened(step)
    }

    fn fetch(&mut self, account: &BankAccount, format: Format, period: Period) -> Result<Step, BankError> {
        self.still_open()?;
        let target = self.account(account)?;
        // Older than any bank keeps: the library moves the start to the bank's storage period.
        let from = period.from.and_then(civil).unwrap_or(Date::constant(2000, 1, 1));
        let range = Range::new(from, civil(period.to).ok_or(BankError::Internal)?);
        let wanted = match format {
            Format::Camt => jobs::Format::Camt,
            Format::Mt940 => jobs::Format::Mt940,
        };
        self.transport.begin_job();
        let step = block_on(jobs::transactions(self.dialog()?, &target, range, wanted));
        let result = self.fetch_step(step, format);
        self.settled(result)
    }

    fn balance(&mut self, account: &BankAccount) -> Result<Step, BankError> {
        self.still_open()?;
        let target = self.account(account)?;
        self.transport.begin_job();
        let transport = self.transport.clone();
        let step = block_on(jobs::balance(self.dialog()?, &target)).map_err(|error| failed(&transport, error));
        let result = step.and_then(|step| self.balanced(step));
        self.settled(result)
    }

    fn poll(&mut self) -> Result<Step, BankError> {
        let result = self.resume(None);
        self.settled(result)
    }

    fn submit_tan(&mut self, tan: &str) -> Result<Step, BankError> {
        let result = self.resume(Some(tan));
        self.settled(result)
    }

    fn cancel(&mut self) {
        let (Some(waiting), Some(dialog)) = (self.waiting.take(), self.dialog.as_mut()) else { return };
        // Sends nothing; the dialog is ended by `end`.
        let _ = match waiting {
            Waiting::Open(resume) => dialog.cancel(resume),
            Waiting::Fetch(resume, _) => dialog.cancel(resume),
            Waiting::Balance(resume) => dialog.cancel(resume),
        };
    }

    fn trace(&mut self) -> Vec<String> {
        self.transport.take_trace()
    }

    fn end(mut self: Box<Self>) -> Ended {
        self.cancel();
        // The end is a job of its own: the last job may have used up its budget.
        self.transport.begin_job();
        let state = match self.dialog.take() {
            Some(dialog) => block_on(dialog.end()).unwrap_or(self.state),
            None => self.state,
        };
        Ended {
            session: state.to_json().ok(),
            login_name: state.user_id.as_str().to_owned(),
            trace: self.transport.take_trace(),
        }
    }
}

/// One account's statements from the answers of its job and the library's result. The library
/// drops a statement part it cannot read with only a log line, so what it returned is checked
/// against what the bank sent (design D3).
fn settle_fetch(
    format: Format,
    answers: &[Vec<u8>],
    booked: &[Transaction],
    pending: usize,
) -> Result<Fetched, BankError> {
    let mut sent = wire::Statements::default();
    for answer in answers {
        let part = wire::statements(answer).map_err(|_| BankError::Incomplete)?;
        sent.camt_booked.extend(part.camt_booked);
        sent.camt_pending.extend(part.camt_pending);
        sent.mt940_booked_lines += part.mt940_booked_lines;
    }
    match format {
        // The raw documents go to restgeld's own parser, which fails loudly on a bad one.
        Format::Camt => Ok(Fetched::Camt { booked: sent.camt_booked, pending: sent.camt_pending }),
        Format::Mt940 if sent.mt940_booked_lines != booked.len() => Err(BankError::Incomplete),
        Format::Mt940 => Ok(Fetched::Mt940 { booked: booked.iter().map(booking).collect::<Result<_, _>>()?, pending }),
    }
}

/// What a fetch whose step failed still yields. The library reads CAMT documents only for
/// itself, after the last page, and more strictly than restgeld (live at GLS on 2026-12-17), so
/// when that read fails the documents on the wire go to restgeld's parser all the same (design
/// D3). `None`: the failure stands.
fn camt_despite(error: &FinTSError, format: Format, answers: &[Vec<u8>]) -> Option<Result<Fetched, BankError>> {
    (matches!(error, FinTSError::Camt(_)) && format == Format::Camt).then(|| settle_fetch(format, answers, &[], 0))
}

/// The bank's booked balance in cents; one that is no whole number of cents fails the account
/// (design D9).
fn booked_balance(balance: &AccountBalance) -> Result<Balance, BankError> {
    Ok(Balance {
        cents: balance.currency.to_minor(balance.amount).ok_or(BankError::Incomplete)?,
        currency: balance.currency.as_str().to_owned(),
        date: balance.date.and_then(naive),
    })
}

/// The library reports a balance segment it cannot read like no balance at all.
fn settle_balance(answers: &[Vec<u8>], balance: Option<Balance>) -> Result<Option<Balance>, BankError> {
    if balance.is_some() {
        return Ok(balance);
    }
    for answer in answers {
        if wire::statements(answer).map_err(|_| BankError::Incomplete)?.balance {
            return Err(BankError::Incomplete);
        }
    }
    Ok(None)
}

/// The IBAN, or the account number where the bank reports no IBAN.
fn identifier(info: &AccountInfo) -> String {
    match (&info.iban, &info.number) {
        (Some(iban), _) => iban.as_str().to_owned(),
        (None, Some(number)) => number.clone(),
        (None, None) => String::new(),
    }
}

fn civil(date: NaiveDate) -> Option<Date> {
    Date::new(i16::try_from(date.year()).ok()?, i8::try_from(date.month()).ok()?, i8::try_from(date.day()).ok()?).ok()
}

fn naive(date: Date) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(i32::from(date.year()), u32::try_from(date.month()).ok()?, u32::try_from(date.day()).ok()?)
}

fn filled(text: Option<&String>) -> Option<String> {
    text.map(|text| text.trim()).filter(|text| !text.is_empty()).map(str::to_owned)
}

/// Maps one MT940 booking of the library to restgeld's transaction (design D3).
fn booking(transaction: &Transaction) -> Result<TransactionData, BankError> {
    // A fraction of a cent or a date out of range is no booking we may store.
    let cents = transaction.currency.to_minor(transaction.amount).ok_or(BankError::Incomplete)?;
    let ultimate = if cents < 0 { &transaction.ultimate_creditor } else { &transaction.ultimate_debtor };
    Ok(TransactionData {
        booking_date: naive(transaction.date).ok_or(BankError::Incomplete)?,
        value_date: transaction.valuta_date.and_then(naive),
        amount: Money::from_cents(cents),
        currency: transaction.currency.as_str().to_owned(),
        counterparty_name: filled(transaction.applicant_name.as_ref()),
        counterparty_iban: transaction.applicant_iban.as_ref().map(|iban| iban.as_str().to_owned()),
        ultimate_counterparty: filled(ultimate.as_ref()),
        creditor_id: filled(transaction.creditor_id.as_ref()),
        mandate_ref: filled(transaction.mandate_id.as_ref()),
        end_to_end_id: filled(transaction.end_to_end_id.as_ref()),
        bank_ref: filled(transaction.bank_reference.as_ref()),
        remittance: filled(transaction.purpose.as_ref()),
        entry_info: filled(transaction.posting_text.as_ref()),
        bank_tx_code: filled(transaction.gvc.as_ref()),
        purpose_code: filled(transaction.purpose_code.as_ref()),
    })
}

/// What the bank wants, in our terms.
fn approval(challenge: &TanChallenge) -> Approval {
    let message = challenge.challenge.as_str().trim().to_owned();
    match &challenge.kind {
        TanKind::Decoupled { auto_polling_allowed, .. } => {
            // The bank says when it may be asked first; never sooner than a second.
            let wait = challenge
                .not_before
                .and_then(|at| Duration::try_from(at.duration_since(Timestamp::now())).ok())
                .unwrap_or_default()
                .max(Duration::from_secs(1));
            Approval::App { message, wait, automatic: *auto_polling_allowed != Some(false) }
        }
        TanKind::Typed { media } => {
            let (picture, flicker) = match media {
                Some(TanMedia::Image { mime_type, data }) => {
                    (Some(Picture { mime: mime_type.clone(), data: data.clone() }), None)
                }
                Some(TanMedia::Flicker(code)) => (None, Some(code.clone())),
                None => (None, None),
            };
            let wrong = challenge.rejected.as_ref().map(|rejected| WrongTan { attempts_left: rejected.attempts_left });
            Approval::Tan { message, picture, flicker, wrong }
        }
    }
}

/// [`bank_error`], with the library's own text, masked, in the detailed error log. A job its
/// budget stopped did not get the bank's whole answer (bank-sync: Complete or failed).
fn failed(transport: &BankTransport, error: FinTSError) -> BankError {
    note_library_text(transport, &error);
    if transport.over_budget() {
        return BankError::Incomplete;
    }
    bank_error(error)
}

/// Notes the library's own error text in the detailed error log, masked. A bank's refusal is
/// left out: its text can name the account holder, and its codes are in the messages already.
#[cfg(feature = "debug-log")]
fn note_library_text(transport: &BankTransport, error: &FinTSError) {
    let text = match error {
        FinTSError::Parse(text)
        | FinTSError::Serialize(text)
        | FinTSError::Dialog(text)
        | FinTSError::Internal(text)
        | FinTSError::InvalidResponse(text)
        | FinTSError::Mt940(text)
        | FinTSError::Camt(text)
        | FinTSError::Pain002(text)
        | FinTSError::Pain001(text) => text.as_str(),
        FinTSError::Transport { message, .. } | FinTSError::Http { message, .. } => message.as_str(),
        _ => return,
    };
    transport.remark_masked(&format!("library error ({})", library_error_kind(error)), text);
}

#[cfg(not(feature = "debug-log"))]
fn note_library_text(_: &BankTransport, _: &FinTSError) {}

/// The library's error in our terms. Only `Bank::message` and `ApprovalRejected::message` carry
/// text from the bank, for the UI.
#[allow(clippy::needless_pass_by_value)] // the signature `map_err` wants
fn bank_error(error: FinTSError) -> BankError {
    if let Some(bank) = error.bank_error() {
        if bank.codes().iter().any(|code| code.code.as_str() == "9078") {
            return BankError::NotRegistered;
        }
        let (code, message) = (bank.code().code.as_str().to_owned(), bank.code().text.trim().to_owned());
        return match bank.category() {
            Category::Credentials(CredentialsProblem::Locked) => BankError::Locked,
            Category::Credentials(_) => BankError::PinRejected,
            Category::Tan => BankError::ApprovalRejected { code, message },
            _ => BankError::Bank { code, message },
        };
    }
    match error {
        FinTSError::DecoupledMaxPolls(_) => BankError::ApprovalTimeout,
        FinTSError::Timeout => BankError::Unreachable,
        FinTSError::Transport { kind, .. } => match kind {
            TransportKind::Tls => BankError::Certificate,
            TransportKind::Config => BankError::Refused,
            TransportKind::Decode => BankError::Unexpected,
            _ => BankError::Unreachable,
        },
        FinTSError::Http { .. } | FinTSError::InvalidResponse(_) | FinTSError::Parse(_) => BankError::Unexpected,
        FinTSError::VersionMismatch(_) | FinTSError::NoBpd { .. } | FinTSError::AccountNotAddressable { .. } => {
            BankError::FormatNotOffered
        }
        other => BankError::Library(library_error_kind(&other)),
    }
}

/// The name of the library's error kind for the error log. Its text stays out: a CAMT or MT940
/// error can quote an amount or a name from the bank's answer.
fn library_error_kind(error: &FinTSError) -> &'static str {
    match error {
        FinTSError::Parse(_) => "Parse",
        FinTSError::Serialize(_) => "Serialize",
        FinTSError::Transport { .. } => "Transport",
        FinTSError::Timeout => "Timeout",
        FinTSError::Http { .. } => "Http",
        FinTSError::Dialog(_) => "Dialog",
        FinTSError::Bank(_) => "Bank",
        FinTSError::VersionMismatch(_) => "VersionMismatch",
        FinTSError::StateFormat { .. } => "StateFormat",
        FinTSError::PausedDialogMismatch { .. } => "PausedDialogMismatch",
        FinTSError::NoBpd { .. } => "NoBpd",
        FinTSError::AccountNotAddressable { .. } => "AccountNotAddressable",
        FinTSError::Internal(_) => "Internal",
        FinTSError::InvalidResponse(_) => "InvalidResponse",
        FinTSError::SegmentUnreadable(_) => "SegmentUnreadable",
        FinTSError::Mt940(_) => "Mt940",
        FinTSError::Camt(_) => "Camt",
        FinTSError::Pain002(_) => "Pain002",
        FinTSError::Pain001(_) => "Pain001",
        FinTSError::InvalidTransfer(_) => "InvalidTransfer",
        FinTSError::PaymentOutcomeUnknown { .. } => "PaymentOutcomeUnknown",
        FinTSError::OrderOutcomeUnknown { .. } => "OrderOutcomeUnknown",
        FinTSError::DecoupledMaxPolls(_) => "DecoupledMaxPolls",
        FinTSError::DialogPaused => "DialogPaused",
        FinTSError::WrongResume => "WrongResume",
        FinTSError::DialogEnded => "DialogEnded",
        FinTSError::Io(_) => "Io",
        #[allow(unreachable_patterns)] // the library may add kinds
        _ => "other",
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::{Arc, atomic::Ordering},
        time::Duration,
    };

    use chrono::NaiveDate;
    use fints_client::{
        BankConfig, ChallengeText, Currency, FinTSError, Iban, TanMedia, Transaction, TransactionStatus, TransportKind,
        jiff::civil::Date,
        jobs::{TanChallenge, TanKind},
    };

    use super::{FintsBank, approval, bank_error, booking, settle_balance, settle_fetch};
    use crate::{
        ProductNumber,
        bank::{Access, Approval, Balance, Bank, BankError, Fetched, Format, Outcome, Period, Pin, Step},
        check::message,
        transport::{
            Limits,
            tests::{Reply, bank, trusting},
        },
    };

    /// An invented MT940 booking as the library hands it over.
    fn transaction(amount: &str) -> Transaction {
        Transaction {
            date: Date::constant(2026, 12, 15),
            valuta_date: Some(Date::constant(2026, 12, 14)),
            amount: amount.parse().unwrap(),
            currency: Currency::new("EUR"),
            applicant_name: Some(" Stadtwerke Musterstadt ".to_owned()),
            applicant_iban: Some(Iban::new("DE00123456780000000001")),
            applicant_bic: None,
            purpose: Some("Abschlag Dezember".to_owned()),
            posting_text: Some("Lastschrift".to_owned()),
            customer_reference: None,
            bank_reference: Some("REF-1".to_owned()),
            booking_id: None,
            gvc: Some("105".to_owned()),
            prima_nota: None,
            purpose_code: Some("  ".to_owned()),
            mandate_id: Some("M-123".to_owned()),
            end_to_end_id: Some("E2E-1".to_owned()),
            creditor_id: Some("DE98ZZZ09999999999".to_owned()),
            debtor_id: None,
            ultimate_debtor: Some("Zahler".to_owned()),
            ultimate_creditor: Some("Empfänger".to_owned()),
            reversal: false,
            original_amount: None,
            fees: None,
            return_reason: None,
            sequence_type: None,
            raw: serde_json::Value::Null,
            status: TransactionStatus::Booked,
        }
    }

    #[test]
    fn mt940_booking_maps_all_fields() {
        let data = booking(&transaction("-85.00")).unwrap();
        assert_eq!(data.booking_date, NaiveDate::from_ymd_opt(2026, 12, 15).unwrap());
        assert_eq!(data.value_date, NaiveDate::from_ymd_opt(2026, 12, 14));
        assert_eq!(data.amount.cents(), -8500);
        assert_eq!(data.currency, "EUR");
        assert_eq!(data.counterparty_name.as_deref(), Some("Stadtwerke Musterstadt"));
        assert_eq!(data.counterparty_iban.as_deref(), Some("DE00123456780000000001"));
        // A debit names who was paid in the end, a credit who paid.
        assert_eq!(data.ultimate_counterparty.as_deref(), Some("Empfänger"));
        assert_eq!(booking(&transaction("12.5")).unwrap().ultimate_counterparty.as_deref(), Some("Zahler"));
        assert_eq!(data.creditor_id.as_deref(), Some("DE98ZZZ09999999999"));
        assert_eq!(data.mandate_ref.as_deref(), Some("M-123"));
        assert_eq!(data.end_to_end_id.as_deref(), Some("E2E-1"));
        assert_eq!(data.bank_ref.as_deref(), Some("REF-1"));
        assert_eq!(data.remittance.as_deref(), Some("Abschlag Dezember"));
        assert_eq!(data.entry_info.as_deref(), Some("Lastschrift"));
        assert_eq!(data.bank_tx_code.as_deref(), Some("105"));
        // A blank field is an empty field.
        assert_eq!(data.purpose_code, None);
    }

    /// An answer of the bank with one `HIKAZ` holding this many booking lines.
    fn hikaz(lines: usize) -> Vec<u8> {
        let booked = format!("\r\n:20:X{}\r\n-", "\r\n:61:2612150115DR85,00NDDTNONREF".repeat(lines));
        format!("HNHBK:1:3+1'HIKAZ:2:7:3+@{}@{booked}'HNHBS:3:1+1'", booked.len()).into_bytes()
    }

    #[test]
    fn mt940_booking_count_mismatch_fails_the_account() {
        let two = [transaction("-85.00"), transaction("-85.00")];
        // Two parts with three bookings on the wire, two from the library: one part was dropped.
        let answers = [hikaz(2), hikaz(1)];
        assert_eq!(settle_fetch(Format::Mt940, &answers, &two, 0), Err(BankError::Incomplete));
        // All there: mapped and counted.
        let Ok(Fetched::Mt940 { booked, pending }) = settle_fetch(Format::Mt940, &[hikaz(1), hikaz(1)], &two, 4) else {
            panic!("expected the two bookings");
        };
        assert_eq!((booked.len(), pending), (2, 4));
        // An answer that cannot be read at all fails as well.
        assert_eq!(settle_fetch(Format::Mt940, &[b"HIKAZ:2:7:3+@99@x'".to_vec()], &[], 0), Err(BankError::Incomplete));
    }

    #[test]
    fn camt_documents_come_from_the_wire_whatever_the_library_parsed() {
        let (one, two, pending) = ("<Document>1</Document>", "<Document>2</Document>", "<Document>p</Document>");
        let part = |booked: &str, rest: &str| {
            format!("HNHBK:1:3+1'HICAZ:2:1:3+DE00:X+camt+@{}@{booked}{rest}'HNHBS:3:1+1'", booked.len()).into_bytes()
        };
        let answers = [part(one, ""), part(two, &format!("+@{}@{pending}", pending.len()))];
        let fetched = settle_fetch(Format::Camt, &answers, &[], 0).unwrap();
        let expected = Fetched::Camt {
            booked: vec![one.as_bytes().to_vec(), two.as_bytes().to_vec()],
            pending: vec![pending.as_bytes().to_vec()],
        };
        assert_eq!(fetched, expected);
    }

    // bank-sync: Complete or failed / One part unreadable
    #[test]
    fn camt_the_library_cannot_read_still_goes_to_restgelds_parser() {
        let document = "<Document><BkToCstmrAcctRpt>…</BkToCstmrAcctRpt></Document>";
        let answer =
            format!("HNHBK:1:3+1'HICAZ:2:1:3+DE00:X+camt+@{}@{document}'HNHBS:3:1+1'", document.len()).into_bytes();
        let library = FinTSError::Camt("entry 1: bad amount '12,34'".to_owned());
        let Some(Ok(Fetched::Camt { booked, pending })) =
            super::camt_despite(&library, Format::Camt, std::slice::from_ref(&answer))
        else {
            panic!("expected the documents from the wire");
        };
        assert_eq!((booked, pending), (vec![document.as_bytes().to_vec()], vec![]));
        // An answer that cannot be read stays a failure of the account.
        assert_eq!(
            super::camt_despite(&library, Format::Camt, &[b"HICAZ:2:1:3+@99@x'".to_vec()]),
            Some(Err(BankError::Incomplete))
        );
        // Only the library's CAMT reading is passed over, nothing else and not for MT940.
        assert_eq!(super::camt_despite(&library, Format::Mt940, std::slice::from_ref(&answer)), None);
        let other = FinTSError::Dialog("x".to_owned());
        assert_eq!(super::camt_despite(&other, Format::Camt, &[answer]), None);
    }

    #[test]
    fn unread_balance_segment_fails_the_account() {
        let with = b"HNHBK:1:3+1'HISAL:2:7:3+x'HNHBS:3:1+1'".to_vec();
        let without = b"HNHBK:1:3+1'HIRMS:2:2:3+3010::keine Daten'HNHBS:3:1+1'".to_vec();
        assert_eq!(settle_balance(std::slice::from_ref(&with), None), Err(BankError::Incomplete));
        assert_eq!(settle_balance(&[without], None), Ok(None));
        let balance = Balance { cents: 197_743, currency: "EUR".to_owned(), date: None };
        assert_eq!(settle_balance(&[with], Some(balance.clone())), Ok(Some(balance)));
    }

    #[test]
    fn mt940_amount_with_fraction_of_a_cent_fails() {
        assert_eq!(booking(&transaction("3.205")), Err(BankError::Incomplete));
        assert_eq!(booking(&transaction("3.20")).unwrap().amount.cents(), 320);
        assert_eq!(booking(&transaction("3.2000")).unwrap().amount.cents(), 320);
    }

    fn challenge(kind: TanKind) -> TanChallenge {
        TanChallenge {
            challenge: ChallengeText::new(" Bitte freigeben "),
            challenge_markup: false,
            kind,
            valid_until: None,
            not_before: None,
            payee_check: None,
            rejected: None,
        }
    }

    #[test]
    fn app_approval_keeps_the_banks_rule_on_automatic_asking() {
        let decoupled = |auto| TanKind::Decoupled {
            first_wait: None,
            next_wait: None,
            max_polls: None,
            polls_done: 0,
            auto_polling_allowed: auto,
        };
        let expect = |automatic| Approval::App {
            message: "Bitte freigeben".to_owned(),
            wait: Duration::from_secs(1),
            automatic,
        };
        assert_eq!(approval(&challenge(decoupled(None))), expect(true));
        assert_eq!(approval(&challenge(decoupled(Some(true)))), expect(true));
        assert_eq!(approval(&challenge(decoupled(Some(false)))), expect(false));
    }

    #[test]
    fn typed_tan_carries_picture_or_flicker() {
        let plain = approval(&challenge(TanKind::Typed { media: None }));
        assert_eq!(
            plain,
            Approval::Tan { message: "Bitte freigeben".into(), picture: None, flicker: None, wrong: None }
        );

        let image = TanMedia::Image { mime_type: "image/png".to_owned(), data: vec![1, 2, 3] };
        let Approval::Tan { picture: Some(picture), flicker: None, .. } =
            approval(&challenge(TanKind::Typed { media: Some(image) }))
        else {
            panic!("expected a picture");
        };
        assert_eq!((picture.mime.as_str(), picture.data.as_slice()), ("image/png", [1, 2, 3].as_slice()));

        let flicker = approval(&challenge(TanKind::Typed { media: Some(TanMedia::Flicker("0FA1".to_owned())) }));
        assert!(matches!(flicker, Approval::Tan { flicker: Some(code), picture: None, .. } if code == "0FA1"));
    }

    #[test]
    fn transport_failures_are_told_apart() {
        assert_eq!(bank_error(FinTSError::Timeout), BankError::Unreachable);
        assert_eq!(bank_error(FinTSError::transport(TransportKind::Connect, "")), BankError::Unreachable);
        assert_eq!(bank_error(FinTSError::transport(TransportKind::Tls, "")), BankError::Certificate);
        assert_eq!(bank_error(FinTSError::transport(TransportKind::Config, "")), BankError::Refused);
        assert_eq!(bank_error(FinTSError::Http { status: 302, message: String::new() }), BankError::Unexpected);
        assert_eq!(bank_error(FinTSError::DecoupledMaxPolls(3)), BankError::ApprovalTimeout);
        // Any other failure keeps the name of the library's kind, never its text, which can
        // quote the bank's answer.
        let camt = bank_error(FinTSError::Camt("entry 3: bad amount '1234,56'".to_owned()));
        assert_eq!(camt, BankError::Library("Camt"));
        assert!(!camt.to_string().contains("1234"), "{camt}");
        assert_eq!(bank_error(FinTSError::Dialog("x".to_owned())), BankError::Library("Dialog"));
        assert!(BankError::Unreachable.retry_makes_sense());
        assert!(!BankError::PinRejected.retry_makes_sense());
        assert!(!BankError::NotRegistered.retry_makes_sense());
    }

    /// A bank that answers every message with these return codes, and the requests it saw.
    fn refusing(codes: &[(&str, &str)]) -> (Box<dyn Bank>, Arc<std::sync::atomic::AtomicUsize>) {
        let codes: Vec<String> = codes.iter().map(|(code, text)| format!("{code}::{text}")).collect();
        let answer = message("0", 1, &[format!("HIRMG:2:2+{}'", codes.join("+"))]);
        let (url, certificate, requests) = bank(Reply::Answer(answer));
        let access = Access {
            blz: "12345678".to_owned(),
            login_name: "mustermann".to_owned(),
            pin: Pin::new("geheim-4711"),
            session: None,
        };
        let config = BankConfig::new("Musterbank", "12345678", "MUSTDEXXXXX", url.as_str());
        let transport = Arc::new(trusting(&url, &certificate, Limits::default()));
        (Box::new(FintsBank::new(&access, &ProductNumber::invented(), config, transport)), requests)
    }

    #[test]
    fn unknown_registration_is_reported_as_such() {
        let (mut bank, _) =
            refusing(&[("9050", "Fehler"), ("9800", "Dialog abgebrochen"), ("9078", "Nicht registriert")]);
        assert_eq!(bank.open().unwrap_err(), BankError::NotRegistered);
        let (mut bank, _) = refusing(&[("9800", "Dialog abgebrochen"), ("9078", "Nicht registriert")]);
        assert_eq!(bank.methods().unwrap_err(), BankError::NotRegistered);
    }

    #[test]
    fn wrong_pin_is_one_attempt() {
        let (mut bank, requests) = refusing(&[("9800", "Dialog abgebrochen"), ("9942", "PIN falsch")]);
        assert_eq!(bank.open().unwrap_err(), BankError::PinRejected);
        // One message with the PIN, and no second try.
        assert_eq!(requests.load(Ordering::SeqCst), 1);
        bank.end();
        assert_eq!(requests.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn locked_access_is_told_apart_from_a_wrong_pin() {
        let (mut bank, requests) = refusing(&[("9800", "Dialog abgebrochen"), ("9930", "Zugang gesperrt")]);
        assert_eq!(bank.open().unwrap_err(), BankError::Locked);
        assert_eq!(requests.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn other_refusals_keep_the_banks_code_and_text() {
        let (mut bank, _) = refusing(&[("9800", "Dialog abgebrochen"), ("9010", "Wartungsarbeiten")]);
        let BankError::Bank { code, message } = bank.open().unwrap_err() else { panic!("expected the bank's refusal") };
        assert!(code == "9010" || code == "9800", "{code}");
        assert_ne!(message, "");
    }

    /// Keeps every log record of the test process: target and text.
    struct Capture(std::sync::Mutex<Vec<(String, String)>>);

    impl log::Log for Capture {
        fn enabled(&self, _: &log::Metadata<'_>) -> bool {
            true
        }

        fn log(&self, record: &log::Record<'_>) {
            let entry = (record.target().to_owned(), record.args().to_string());
            self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push(entry);
        }

        fn flush(&self) {}
    }

    static CAPTURE: Capture = Capture(std::sync::Mutex::new(Vec::new()));

    #[test]
    fn only_the_library_logs_what_the_bank_says() {
        // Other tests may have installed nothing; a second install is refused and harmless.
        let _ = log::set_logger(&CAPTURE);
        log::set_max_level(log::LevelFilter::Trace);
        let (mut bank, _) = refusing(&[("9800", "Dialog abgebrochen"), ("9942", "PIN falsch, Frau Mustermann")]);
        assert_eq!(bank.open().unwrap_err(), BankError::PinRejected);

        let records = CAPTURE.0.lock().unwrap().clone();
        let (library, others): (Vec<_>, Vec<_>) =
            records.into_iter().partition(|(target, _)| target.starts_with(crate::LIBRARY_LOG_TARGET));
        // The library logs through `log` and repeats the bank's text: this is why the app drops
        // its target. Should this fail after a library bump, the drop may no longer be needed.
        assert!(library.iter().any(|(_, text)| text.contains("Frau Mustermann")), "{} records", library.len());
        // Nothing else (our code, the HTTP client, TLS) logs the bank's text, the login or the PIN.
        for (target, text) in &others {
            for secret in ["Frau Mustermann", "mustermann", "geheim-4711", "0123456789ABCDEF012345678"] {
                assert!(!text.contains(secret), "{target} logs {secret:?}");
            }
        }
    }

    /// A stored session of an invented bank: system ID, parameters with MT940 statements that need
    /// no TAN and an approval in the app, and two accounts.
    fn stored_session() -> String {
        let state = fints_client::SessionState::new(
            &fints_client::Blz::new("12345678"),
            &fints_client::UserId::new("mustermann"),
        )
        .with_system_id(&fints_client::SystemId::new("SYS-0042"))
        .with_tan_method(&fints_client::SecurityFunction::new("902"));
        let mut json: serde_json::Value = serde_json::from_str(&state.to_json().unwrap()).unwrap();
        json["bpd_version"] = 12.into();
        json["bpd"] = "HIBPA:5:3:4+12+280:12345678+Musterbank+3+1+300'\
            HITANS:6:7:4+1+1+1+J:N:0:902:2:TEST902:Decoupled:1.0:Muster-App:::Freigabe:0:N:1:N:0:0:N:N:00:0:N:0:0:0:0:N:J'\
            HIPINS:7:1:4+1+1+0+5:20:6:Benutzerkennung:Kunden-ID:HKKAZ:N:HKSAL:N'\
            HIKAZS:8:7:4+1+1+0+360:N:N'"
            .into();
        json["upd_version"] = 4.into();
        json["upd"] = "HIUPA:9:4:4+mustermann+4+0'\
            HIUPD:10:6:4+4711::280:12345678+DE00123456780000004711+mustermann++EUR+Erika Mustermann++Girokonto++HKKAZ:1'\
            HIUPD:11:6:4+4712::280:12345678+DE00123456780000004712+mustermann++EUR+Erika Mustermann++Tagesgeld++HKKAZ:1'"
            .into();
        json["allowed_security_functions"] = serde_json::json!(["902"]);
        json.to_string()
    }

    /// A bank behind [`stored_session`] that opens the dialog without an approval and answers a
    /// statement request with the segments `page` makes of it and the number of requests before.
    /// Also returns what the bank was asked, in order: `open`, `statements` or `end`.
    fn statements_bank(
        limits: Limits,
        page: impl Fn(&[u8], usize) -> Vec<String> + Send + Sync + 'static,
    ) -> (Box<dyn Bank>, Arc<std::sync::Mutex<Vec<&'static str>>>) {
        let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = Arc::clone(&asked);
        let script = move |request: &[u8], before: usize| {
            let has = |name: &[u8]| request.windows(name.len()).any(|window| window == name);
            let (kind, segments) = if has(b"HKIDN:") {
                ("open", vec!["HIRMG:2:2+0010::Nachricht entgegengenommen'".to_owned()])
            } else if has(b"HKKAZ:") {
                ("statements", page(request, before))
            } else if has(b"HKEND:") {
                ("end", vec!["HIRMG:2:2+0100::Dialog beendet'".to_owned()])
            } else {
                ("other", vec!["HIRMG:2:2+9010::Unerwartet'".to_owned()])
            };
            log.lock().unwrap().push(kind);
            message("DIALOG0001", u32::try_from(before).unwrap() + 1, &segments)
        };
        let (url, certificate, _) = bank(Reply::Script(Arc::new(script)));
        let access = Access {
            blz: "12345678".to_owned(),
            login_name: "mustermann".to_owned(),
            pin: Pin::new("geheim-4711"),
            session: Some(stored_session()),
        };
        let config = BankConfig::new("Musterbank", "12345678", "MUSTDEXXXXX", url.as_str());
        let transport = Arc::new(trusting(&url, &certificate, limits));
        transport.trace();
        (Box::new(FintsBank::new(&access, &ProductNumber::invented(), config, transport)), asked)
    }

    fn opened(bank: &mut dyn Bank) -> Vec<crate::BankAccount> {
        match bank.open() {
            Ok(Step::Done(Outcome::Opened(accounts))) => accounts,
            other => panic!("expected the accounts, got {other:?}"),
        }
    }

    fn period() -> Period {
        Period { from: None, to: NaiveDate::from_ymd_opt(2026, 12, 15).unwrap() }
    }

    // bank-sync: Complete or failed / Answer without end
    #[test]
    fn answer_without_end_fails_as_incomplete() {
        // Each page announces another with a new touchdown point, without end.
        let endless = |_: &[u8], before: usize| {
            vec![
                "HIRMG:2:2+3060::Bitte beachten Sie die Hinweise'".to_owned(),
                format!("HIRMS:3:2:3+3040::Es liegen weitere Informationen vor:T{before}'"),
            ]
        };
        let by_messages = Limits { messages: 4, answer_bytes: 1024 * 1024 };
        let by_bytes = Limits { messages: 500, answer_bytes: 600 };
        for limits in [by_messages, by_bytes] {
            let (mut bank, asked) = statements_bank(limits, endless);
            let accounts = opened(bank.as_mut());
            assert_eq!(accounts.len(), 2);
            bank.trace();
            assert_eq!(bank.fetch(&accounts[0], Format::Mt940, period()), Err(BankError::Incomplete), "{limits:?}");
            let trace = bank.trace();
            assert!(trace.iter().any(|line| line.starts_with("note: the bank's answer")), "{trace:#?}");
            let pages = asked.lock().unwrap().len() - 1;
            if limits.messages == 4 {
                assert_eq!(pages, 4, "the fifth request is never sent");
            }
            // The library ends the dialog on the refusal and forgets it, so the other account
            // fails for the same reason, and the end sends nothing.
            assert_eq!(bank.fetch(&accounts[1], Format::Mt940, period()), Err(BankError::Incomplete));
            assert_eq!(bank.balance(&accounts[1]), Err(BankError::Incomplete));
            let ended = bank.end();
            assert!(ended.session.is_some());
            let asked = asked.lock().unwrap().clone();
            assert_eq!(asked.len(), 1 + pages, "{asked:?}");
        }
    }

    #[test]
    fn dialog_ends_after_a_job_that_used_up_its_budget() {
        let mt940 = ":20:STARTUMS\r\n:25:12345678/4711\r\n:28C:1\r\n:60F:C261201EUR100,00\r\n\
            :61:2612151215D85,00NDDTNONREF\r\n:86:105?00Lastschrift\r\n:62F:C261215EUR15,00\r\n-";
        // Two pages: the first announces the second, which ends the answer.
        let two_pages = move |request: &[u8], _: usize| {
            if request.windows(6).any(|window| window == b"+MORE'") {
                vec![
                    "HIRMG:2:2+0010::Nachricht entgegengenommen'".to_owned(),
                    format!("HIKAZ:3:7:3+@{}@{mt940}'", mt940.len()),
                ]
            } else {
                vec![
                    "HIRMG:2:2+3060::Bitte beachten Sie die Hinweise'".to_owned(),
                    "HIRMS:3:2:3+3040::Es liegen weitere Informationen vor:MORE'".to_owned(),
                ]
            }
        };
        let (mut bank, asked) = statements_bank(Limits { messages: 2, answer_bytes: 1024 * 1024 }, two_pages);
        let accounts = opened(bank.as_mut());
        let Ok(Step::Done(Outcome::Fetched(Fetched::Mt940 { booked, .. }))) =
            bank.fetch(&accounts[0], Format::Mt940, period())
        else {
            panic!("expected the booking");
        };
        assert_eq!(booked.len(), 1);
        // The end is a job of its own: the budget the fetch used up does not hold it back.
        bank.end();
        assert_eq!(*asked.lock().unwrap(), ["open", "statements", "statements", "end"]);
    }

    #[test]
    fn approval_without_a_waiting_job_is_an_error() {
        let (mut bank, requests) = refusing(&[("9800", "Dialog abgebrochen")]);
        assert_eq!(bank.poll().unwrap_err(), BankError::NothingPending);
        assert_eq!(bank.submit_tan("123456").unwrap_err(), BankError::NothingPending);
        bank.cancel();
        assert_eq!(requests.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn balance_with_a_fraction_of_a_cent_is_refused() {
        let balance = |amount: &str| fints_client::AccountBalance {
            amount: amount.parse().unwrap(),
            date: Some(Date::constant(2026, 12, 14)),
            currency: Currency::new("EUR"),
            credit_line: None,
            available: None,
            pending_amount: None,
            pending_date: None,
        };
        let booked = super::booked_balance(&balance("1977.43")).unwrap();
        assert_eq!((booked.cents, booked.date), (197_743, NaiveDate::from_ymd_opt(2026, 12, 14)));
        assert_eq!(super::booked_balance(&balance("-0.5")).unwrap().cents, -50);
        assert_eq!(super::booked_balance(&balance("1977.435")), Err(BankError::Incomplete));
    }

    #[test]
    fn approval_method_is_changed_in_the_stored_session() {
        let fresh = fints_client::SessionState::new(
            &fints_client::Blz::new("12345678"),
            &fints_client::UserId::new("mustermann"),
        );
        let session = fresh.to_json().unwrap();
        // No bank parameters yet: no methods, none chosen.
        assert_eq!(super::session_methods(&session), Some((vec![], None)));
        let changed = super::session_with_method(&session, "921").unwrap();
        assert_eq!(super::session_methods(&changed).unwrap().1.as_deref(), Some("921"));
        assert_eq!(super::session_methods("not a session"), None);
        assert_eq!(super::session_with_method("{}", "921"), None);
    }
}
