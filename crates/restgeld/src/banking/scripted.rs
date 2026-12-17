//! A bank that answers from a script, for the tests and `--demo` (add-fints-sync, design D12). It
//! opens no network connection; everything it says is invented.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use restgeld_fints::{
    Access, Approval, Balance, Bank, BankAccount, BankError, Ended, Fetched, Format, Method, Outcome, Period, Picture,
    Step, WrongTan, directory,
};

use super::BankService;

/// What the scripted bank asks before it goes on.
#[derive(Clone, Debug)]
pub enum ApprovalScript {
    /// Approval in the banking app, given at the `polls`-th poll.
    App { message: String, automatic: bool, wait: Duration, polls: usize },
    /// Approval in the app that the bank reports as not given in time at the first poll.
    AppTimeout { message: String, wait: Duration },
    /// A typed TAN; `tan` is the right one (empty: any is), and the bank refuses after `attempts`
    /// wrong ones.
    Tan { message: String, tan: String, picture: Option<Picture>, flicker: Option<String>, attempts: u32 },
}

impl ApprovalScript {
    fn approval(&self, wrong: Option<WrongTan>) -> Approval {
        match self {
            Self::App { message, automatic, wait, .. } => {
                Approval::App { message: message.clone(), wait: *wait, automatic: *automatic }
            }
            Self::AppTimeout { message, wait } => {
                Approval::App { message: message.clone(), wait: *wait, automatic: true }
            }
            Self::Tan { message, picture, flicker, .. } => {
                Approval::Tan { message: message.clone(), picture: picture.clone(), flicker: flicker.clone(), wrong }
            }
        }
    }
}

/// One account of a scripted bank and what fetching it gives.
#[derive(Clone, Debug)]
pub struct ScriptedAccount {
    pub account: BankAccount,
    pub fetched: Result<Fetched, BankError>,
    pub balance: Result<Option<Balance>, BankError>,
}

/// The script of one bank.
#[derive(Clone, Debug, Default)]
pub struct Script {
    pub methods: Vec<Method>,
    /// The approval each method asks for when the dialog opens, by method id; without an entry
    /// for the chosen method (or the first one, before a choice) the dialog opens at once.
    pub approvals: Vec<(String, ApprovalScript)>,
    /// Every fetch asks for the same approval as the opening.
    pub approve_fetch: bool,
    pub accounts: Vec<ScriptedAccount>,
    /// The PIN the bank accepts; any non-empty one when `None`.
    pub pin: Option<String>,
    pub methods_error: Option<BankError>,
    pub open_error: Option<BankError>,
    /// The login name the bank assigns anew during the dialog.
    pub new_login_name: Option<String>,
    /// How long each answer takes: the demo's, so its steps can be seen; none in tests.
    pub delay: Duration,
}

/// What the app asked a scripted bank, for the tests' assertions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Call {
    Connect { blz: String, login_name: String, with_session: bool },
    Methods,
    Choose(String),
    Open,
    Fetch { identifier: String, format: Format, period: Period },
    Balance(String),
    Poll,
    Tan(String),
    Cancel,
    End,
}

/// Banks from scripts instead of the directory and the network.
#[derive(Clone, Debug)]
pub struct ScriptedService {
    banks: Vec<directory::Bank>,
    scripts: HashMap<String, Script>,
    calls: Arc<Mutex<Vec<Call>>>,
    registered: bool,
}

impl ScriptedService {
    pub fn new() -> Self {
        Self { banks: Vec::new(), scripts: HashMap::new(), calls: Arc::default(), registered: true }
    }

    /// Adds a bank to the directory, with its script.
    pub fn bank(mut self, blz: &str, name: &str, script: Script) -> Self {
        self.banks.push(directory::Bank {
            blz: blz.to_owned(),
            name: name.to_owned(),
            url: format!("https://fints.invalid/{blz}"),
        });
        self.banks.sort_by(|a, b| a.blz.cmp(&b.blz));
        self.scripts.insert(blz.to_owned(), script);
        self
    }

    /// A build without a `FinTS` registration.
    pub fn unregistered(mut self) -> Self {
        self.registered = false;
        self
    }

    /// Everything asked so far.
    pub fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The session a scripted bank stores: its bank code and the chosen method.
    pub fn session(blz: &str, method: &str) -> String {
        format!("scripted:{blz}:{method}")
    }

    fn parse_session(session: &str) -> Option<(&str, &str)> {
        let rest = session.strip_prefix("scripted:")?;
        rest.split_once(':')
    }
}

impl Default for ScriptedService {
    fn default() -> Self {
        Self::new()
    }
}

impl BankService for ScriptedService {
    fn registered(&self) -> bool {
        self.registered
    }

    fn search(&self, query: &str) -> Vec<directory::Bank> {
        directory::search_in(&self.banks, query).into_iter().cloned().collect()
    }

    fn lookup(&self, blz: &str) -> Option<directory::Bank> {
        self.banks.iter().find(|bank| bank.blz == blz).cloned()
    }

    fn connect(&self, access: &Access) -> Result<Box<dyn Bank>, BankError> {
        let log = |call| self.calls.lock().unwrap_or_else(PoisonError::into_inner).push(call);
        log(Call::Connect {
            blz: access.blz.clone(),
            login_name: access.login_name.clone(),
            with_session: access.session.is_some(),
        });
        if !self.registered {
            return Err(BankError::NoRegistration);
        }
        let script = self.scripts.get(&access.blz).ok_or(BankError::UnknownBank)?.clone();
        let pin_ok = match &script.pin {
            Some(pin) => access.pin.matches(pin),
            None => !access.pin.is_empty(),
        };
        let method = access
            .session
            .as_deref()
            .and_then(Self::parse_session)
            .map(|(_, method)| method.to_owned())
            .filter(|method| !method.is_empty());
        Ok(Box::new(ScriptedBank {
            blz: access.blz.clone(),
            login_name: access.login_name.clone(),
            script,
            calls: self.calls.clone(),
            method,
            pin_ok,
            opened: false,
            waiting: None,
            trace: Vec::new(),
        }))
    }

    fn session_methods(&self, session: &str) -> Option<(Vec<Method>, Option<String>)> {
        let (blz, method) = Self::parse_session(session)?;
        let script = self.scripts.get(blz)?;
        Some((script.methods.clone(), Some(method.to_owned()).filter(|m| !m.is_empty())))
    }

    fn session_with_method(&self, session: &str, id: &str) -> Option<String> {
        let (blz, _) = Self::parse_session(session)?;
        Some(Self::session(blz, id))
    }
}

/// The job a scripted bank holds back until it is approved.
#[derive(Clone, Debug)]
enum Job {
    Open,
    Fetch(String, Format),
}

#[derive(Clone, Debug)]
struct Waiting {
    job: Job,
    script: ApprovalScript,
    polls_left: usize,
    attempts_left: u32,
}

struct ScriptedBank {
    blz: String,
    login_name: String,
    script: Script,
    calls: Arc<Mutex<Vec<Call>>>,
    method: Option<String>,
    pin_ok: bool,
    opened: bool,
    waiting: Option<Waiting>,
    /// One line per call, as a real bank's messages would leave in the error log.
    trace: Vec<String>,
}

impl ScriptedBank {
    fn log(&mut self, call: Call) {
        // The kind of call only: its login name, identifier or TAN must not reach the error log.
        let kind = match &call {
            Call::Connect { .. } => "connect",
            Call::Methods => "methods",
            Call::Choose(_) => "choose",
            Call::Open => "open",
            Call::Fetch { .. } => "fetch",
            Call::Balance(_) => "balance",
            Call::Poll => "poll",
            Call::Tan(_) => "tan",
            Call::Cancel => "cancel",
            Call::End => "end",
        };
        self.trace.push(format!("sent: scripted {kind}"));
        self.calls.lock().unwrap_or_else(PoisonError::into_inner).push(call);
    }

    /// Takes as long as the script says, as a bank's answer would.
    fn answer(&self) {
        if !self.script.delay.is_zero() {
            std::thread::sleep(self.script.delay);
        }
    }

    fn approval_script(&self) -> Option<ApprovalScript> {
        let method = self.method.clone().or_else(|| self.script.methods.first().map(|m| m.id.clone()))?;
        self.script.approvals.iter().find(|(id, _)| *id == method).map(|(_, script)| script.clone())
    }

    /// The job, after the approval its method asks for.
    fn ask(&mut self, job: Job) -> Result<Step, BankError> {
        let Some(script) = self.approval_script() else { return self.complete(job) };
        let (polls_left, attempts_left) = match &script {
            ApprovalScript::App { polls, .. } => (*polls, 0),
            ApprovalScript::AppTimeout { .. } => (1, 0),
            ApprovalScript::Tan { attempts, .. } => (0, *attempts),
        };
        let approval = script.approval(None);
        self.waiting = Some(Waiting { job, script, polls_left, attempts_left });
        Ok(Step::Approval(approval))
    }

    fn account(&self, identifier: &str) -> Result<&ScriptedAccount, BankError> {
        self.script.accounts.iter().find(|a| a.account.identifier == identifier).ok_or(BankError::Internal)
    }

    fn complete(&mut self, job: Job) -> Result<Step, BankError> {
        match job {
            Job::Open => {
                self.opened = true;
                let accounts = self.script.accounts.iter().map(|a| a.account.clone()).collect();
                Ok(Step::Done(Outcome::Opened(accounts)))
            }
            Job::Fetch(identifier, format) => {
                let fetched = self.account(&identifier)?.fetched.clone()?;
                let offered = match fetched {
                    Fetched::Camt { .. } => Format::Camt,
                    Fetched::Mt940 { .. } => Format::Mt940,
                };
                if offered != format {
                    return Err(BankError::FormatNotOffered);
                }
                Ok(Step::Done(Outcome::Fetched(fetched)))
            }
        }
    }
}

impl Bank for ScriptedBank {
    fn methods(&mut self) -> Result<Vec<Method>, BankError> {
        self.log(Call::Methods);
        self.answer();
        if let Some(error) = &self.script.methods_error {
            return Err(error.clone());
        }
        if !self.pin_ok {
            return Err(BankError::PinRejected);
        }
        Ok(self.script.methods.clone())
    }

    fn choose_method(&mut self, id: &str) {
        self.log(Call::Choose(id.to_owned()));
        self.method = Some(id.to_owned());
    }

    fn open(&mut self) -> Result<Step, BankError> {
        self.log(Call::Open);
        self.answer();
        if !self.pin_ok {
            return Err(BankError::PinRejected);
        }
        if let Some(error) = &self.script.open_error {
            return Err(error.clone());
        }
        self.ask(Job::Open)
    }

    fn fetch(&mut self, account: &BankAccount, format: Format, period: Period) -> Result<Step, BankError> {
        self.log(Call::Fetch { identifier: account.identifier.clone(), format, period });
        self.answer();
        if !self.opened {
            return Err(BankError::Internal);
        }
        let job = Job::Fetch(account.identifier.clone(), format);
        if self.script.approve_fetch { self.ask(job) } else { self.complete(job) }
    }

    fn balance(&mut self, account: &BankAccount) -> Result<Step, BankError> {
        self.log(Call::Balance(account.identifier.clone()));
        self.answer();
        let balance = self.account(&account.identifier)?.balance.clone()?;
        Ok(Step::Done(Outcome::Balance(balance)))
    }

    fn poll(&mut self) -> Result<Step, BankError> {
        self.log(Call::Poll);
        self.answer();
        let mut waiting = self.waiting.take().ok_or(BankError::NothingPending)?;
        match &waiting.script {
            ApprovalScript::App { .. } if waiting.polls_left <= 1 => self.complete(waiting.job),
            ApprovalScript::App { .. } => {
                waiting.polls_left -= 1;
                let approval = waiting.script.approval(None);
                self.waiting = Some(waiting);
                Ok(Step::Approval(approval))
            }
            ApprovalScript::AppTimeout { .. } => Err(BankError::ApprovalTimeout),
            ApprovalScript::Tan { .. } => {
                self.waiting = Some(waiting);
                Err(BankError::Internal)
            }
        }
    }

    fn submit_tan(&mut self, tan: &str) -> Result<Step, BankError> {
        self.log(Call::Tan(tan.to_owned()));
        self.answer();
        let mut waiting = self.waiting.take().ok_or(BankError::NothingPending)?;
        let ApprovalScript::Tan { tan: right, .. } = &waiting.script else {
            self.waiting = Some(waiting);
            return Err(BankError::Internal);
        };
        if right.is_empty() || tan == right {
            return self.complete(waiting.job);
        }
        waiting.attempts_left = waiting.attempts_left.saturating_sub(1);
        if waiting.attempts_left == 0 {
            return Err(BankError::ApprovalRejected {
                code: "9942".to_owned(),
                message: "TAN ungültig, Auftrag abgelehnt.".to_owned(),
            });
        }
        let approval = waiting.script.approval(Some(WrongTan { attempts_left: Some(waiting.attempts_left) }));
        self.waiting = Some(waiting);
        Ok(Step::Approval(approval))
    }

    fn cancel(&mut self) {
        self.log(Call::Cancel);
        self.waiting = None;
    }

    fn trace(&mut self) -> Vec<String> {
        std::mem::take(&mut self.trace)
    }

    fn end(mut self: Box<Self>) -> Ended {
        self.log(Call::End);
        let method = self.method.clone().or_else(|| self.script.methods.first().map(|m| m.id.clone()));
        Ended {
            session: Some(ScriptedService::session(&self.blz, method.as_deref().unwrap_or(""))),
            trace: std::mem::take(&mut self.trace),
            login_name: self.script.new_login_name.clone().unwrap_or(self.login_name),
        }
    }
}
