//! Checks a bank outside the app (add-fints-sync, design D13). It prints return code numbers,
//! segment names and counts: no names, identifiers, amounts or texts of bookings. The bank's
//! request for an approval is shown, because the user has to act on it.
//!
//! ```sh
//! cargo run -p restgeld-fints --example check_bank -- 43060967
//! cargo run -p restgeld-fints --example check_bank -- 43060967 --login [--days 30] [--format camt|mt940]
//! ```
//!
//! Without `--login` it asks the bank anonymously whether it accepts this build's product
//! registration number. With `--login` it asks for the login name and the PIN, opens a dialog
//! through the `FinTS` library, lists what the bank offers per account and fetches the last days.
//! The bank session is kept in `data/fints/` when that folder exists, so the bank sees the same
//! installation at every run.

use std::{
    env, fs,
    io::{self, BufRead, Write},
    path::PathBuf,
    process::ExitCode,
    thread,
};

use chrono::{Days, Local};
use restgeld_camt::{CamtError, Inputs};
use restgeld_fints::{
    Access, Approval, Bank, BankAccount, BankError, Fetched, Format, Outcome, Period, Pin, Step,
    check::{self, Answer, Counts, Verdict},
};

struct Options {
    blz: String,
    login: bool,
    days: u64,
    format: Option<Format>,
}

fn options() -> Result<Options, String> {
    let mut options = Options { blz: String::new(), login: false, days: 30, format: None };
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--login" => options.login = true,
            "--days" => {
                let days = args.next().and_then(|days| days.parse().ok());
                options.days = days.ok_or("--days needs a number")?;
            }
            "--format" => {
                options.format = Some(match args.next().as_deref() {
                    Some("camt") => Format::Camt,
                    Some("mt940") => Format::Mt940,
                    _ => return Err("--format needs camt or mt940".to_owned()),
                });
            }
            blz if options.blz.is_empty() && !blz.starts_with('-') => blz.clone_into(&mut options.blz),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    if options.blz.is_empty() {
        return Err("usage: check_bank <bank code> [--login] [--days N] [--format camt|mt940]".to_owned());
    }
    Ok(options)
}

fn line(label: &str, answer: &Answer) {
    let state = if answer.parameters { "dialog opened" } else { "no dialog" };
    println!("{label:<38}return codes {} ({state})", answer.codes.join(" "));
}

fn days(days: Option<u32>) -> String {
    days.map_or_else(|| "not offered or not told".to_owned(), |days| format!("{days} days kept"))
}

fn anonymous(blz: &str) -> Result<(), String> {
    let registration = check::registration(blz).map_err(|error| error.to_string())?;
    println!("{} ({})", registration.bank.name, registration.bank.blz);
    println!("The bank's return codes, not the numbers themselves (9078 = product not registered):");
    line("answer to our product number:", &registration.ours);
    line("answer to an invented number:", &registration.invented);
    let verdict = match registration.verdict {
        Verdict::Accepted => "accepted: the bank opens a dialog for our number and refuses the invented one",
        Verdict::NotRegistered => "not registered (9078): the bank does not know our number yet",
        Verdict::Untold => "this bank does not tell without a login (it treats both numbers alike)",
    };
    println!("verdict: {verdict}");
    // The parameters come only with an opened dialog; either answer may carry them.
    let told = if registration.ours.parameters { &registration.ours } else { &registration.invented };
    if told.parameters {
        println!("CAMT:            {}", days(told.camt_days));
        println!("MT940:           {}", days(told.mt940_days));
    }
    Ok(())
}

fn ask(question: &str) -> String {
    print!("{question}");
    let _ = io::stdout().flush();
    let mut answer = String::new();
    let _ = io::stdin().lock().read_line(&mut answer);
    answer.trim().to_owned()
}

/// A failure as the tool reports it: the kind and the bank's code, never the bank's text.
fn failure(error: &BankError) -> String {
    error.to_string()
}

fn show(lines: Vec<String>) {
    for line in lines {
        println!("  {line}");
    }
}

/// Runs a job to its end, asking the user for whatever approval the bank wants.
fn finish(bank: &mut dyn Bank, mut step: Result<Step, BankError>) -> Result<Outcome, String> {
    loop {
        show(bank.trace());
        match step.map_err(|error| failure(&error))? {
            Step::Done(outcome) => return Ok(outcome),
            Step::Approval(Approval::App { message, wait, automatic }) => {
                println!("The bank asks for approval in its app: {message}");
                if automatic {
                    thread::sleep(wait);
                } else {
                    ask("Press Enter when you have approved. ");
                }
                step = bank.poll();
            }
            Step::Approval(Approval::Tan { message, picture, flicker, wrong }) => {
                if let Some(wrong) = wrong {
                    println!("The TAN was wrong; attempts left: {:?}", wrong.attempts_left);
                }
                println!("The bank asks for a TAN: {message}");
                if let Some(picture) = picture {
                    println!(
                        "(with a picture of {} bytes, {}; this tool cannot show it)",
                        picture.data.len(),
                        picture.mime
                    );
                }
                if flicker.is_some() {
                    println!("(with a flicker code; this tool cannot show it)");
                }
                step = bank.submit_tan(&ask("TAN: "));
            }
        }
    }
}

/// The kind of a parser error. Its text stays out: it can quote a value of the document.
fn camt_error_kind(error: &CamtError) -> &'static str {
    match error {
        CamtError::NotXml(_) => "not XML",
        CamtError::Unsupported(_) => "not a supported statement format",
        CamtError::Malformed(_) => "malformed statement",
        CamtError::UnknownCurrency(_) => "unknown currency",
        CamtError::MixedCurrency { .. } => "amount in another currency than its account",
    }
}

/// Counts what `restgeld-camt` reads from the documents.
fn count_camt(booked: &[Vec<u8>], pending: &[Vec<u8>]) -> Result<Counts, String> {
    let mut inputs = Inputs::default();
    for (index, document) in booked.iter().enumerate() {
        restgeld_camt::add_bytes(&mut inputs, format!("document {index}"), document);
    }
    if !inputs.failures.is_empty() {
        // Too large or a broken archive; the text of an archive's error is not ours to print.
        return Err("a document could not be opened".to_owned());
    }
    let mut counts = Counts { documents: booked.len() + pending.len(), ..Counts::default() };
    for document in &inputs.documents {
        let statements = document
            .result
            .as_ref()
            .map_err(|error| format!("a document does not parse: {}", camt_error_kind(error)))?;
        for statement in statements {
            counts.booked += statement.transactions.len();
            counts.pending += statement.skipped_pending;
            counts.balance_in_statements |= !statement.balances.is_empty();
        }
    }
    Ok(counts)
}

fn fetch(bank: &mut dyn Bank, account: &BankAccount, format: Format, days: u64) -> Result<Counts, String> {
    let today = Local::now().date_naive();
    let period = Period { from: today.checked_sub_days(Days::new(days)), to: today };
    let step = bank.fetch(account, format, period);
    let mut counts = match finish(bank, step)? {
        Outcome::Fetched(Fetched::Camt { booked, pending }) => count_camt(&booked, &pending)?,
        Outcome::Fetched(Fetched::Mt940 { booked, pending }) => {
            Counts { booked: booked.len(), pending, ..Counts::default() }
        }
        _ => return Err("the bank connection answered with something else than statements".to_owned()),
    };
    let step = bank.balance(account);
    counts.balance_on_request = match finish(bank, step)? {
        Outcome::Balance(balance) => Some(balance.is_some()),
        _ => None,
    };
    Ok(counts)
}

fn session_file(blz: &str) -> Option<PathBuf> {
    let folder = PathBuf::from("data/fints");
    folder.is_dir().then(|| folder.join(format!("check-session-{blz}.json")))
}

fn login(options: &Options) -> Result<(), String> {
    println!("This opens a real dialog with your bank. Nothing is changed there; statements are only read.");
    let login_name = ask("Login name: ");
    let pin = rpassword::prompt_password("PIN (not shown): ").map_err(|error| error.to_string())?;
    let file = session_file(&options.blz);
    let session = file.as_ref().and_then(|file| fs::read_to_string(file).ok());
    let known = session.is_some();
    let access = Access { blz: options.blz.clone(), login_name, pin: Pin::new(pin), session };
    let mut bank = restgeld_fints::connect(&access).map_err(|error| failure(&error))?;

    if !known {
        let methods = bank.methods();
        show(bank.trace());
        let methods = methods.map_err(|error| failure(&error))?;
        for method in &methods {
            let kind = if method.app_approval { "approval in the app" } else { "typed TAN" };
            println!("approval method {}: {} ({kind})", method.id, method.name);
        }
        // Approval in the app where offered, as the app will preselect it.
        if let Some(method) = methods.iter().find(|method| method.app_approval).or(methods.first()) {
            println!("using method {}", method.id);
            bank.choose_method(&method.id);
        }
    }

    let step = bank.open();
    let result = finish(bank.as_mut(), step).and_then(|outcome| {
        let Outcome::Opened(accounts) = outcome else { return Err("the dialog did not open".to_owned()) };
        println!("{} accounts", accounts.len());
        for (index, account) in accounts.iter().enumerate() {
            let Some(format) = options.format.or(account.format) else {
                println!("{}", check::account_line(index + 1, account, None, None));
                continue;
            };
            match fetch(bank.as_mut(), account, format, options.days) {
                Ok(counts) => println!("{}", check::account_line(index + 1, account, Some(format), Some(&counts))),
                Err(error) => println!("{}; failed: {error}", check::account_line(index + 1, account, None, None)),
            }
        }
        Ok(())
    });

    let ended = bank.end();
    show(ended.trace);
    if let (Some(file), Some(session)) = (file, ended.session) {
        match fs::write(&file, session) {
            Ok(()) => println!("bank session kept in {}", file.display()),
            Err(error) => println!("the bank session could not be kept: {error}"),
        }
    }
    result
}

fn main() -> ExitCode {
    let result = options().and_then(|options| if options.login { login(&options) } else { anonymous(&options.blz) });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("check_bank: {error}");
            ExitCode::FAILURE
        }
    }
}
