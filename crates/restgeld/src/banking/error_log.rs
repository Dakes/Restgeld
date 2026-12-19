//! The error log of a connect or a fetch (bank-sync: Error log): what restgeld asked the bank,
//! the bank's messages as segment names and return code numbers, and how each step ended.
//!
//! It is built from kinds, counts, numbers and dates only, never from a text: no login name, PIN,
//! TAN, name, IBAN, account number, amount or text of the bank can get in. Accounts appear by
//! their place in the fetch. After a failure it goes to the terminal as a warning, and the
//! screen offers to copy it, so a user can pass it on.

use restgeld_fints::{Approval, BankError, Fetched, Format, Method, Outcome, Period, Step};

use super::Failure;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ErrorLog {
    lines: Vec<String>,
}

impl ErrorLog {
    /// A new log of `what` ("connect", "fetch") with the bank of this bank code.
    pub fn new(what: &str, blz: &str) -> Self {
        let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        let (version, os, arch) = (env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
        let build = if cfg!(feature = "debug-log") { ", debug-log build" } else { "" };
        Self {
            lines: vec![
                format!("restgeld {version} ({os} {arch}{build}), {what}, bank code {}, {now}", digits(blz)),
                "This log holds no names, account numbers, amounts, texts of the bank or login data.".to_owned(),
            ],
        }
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    pub fn note(&mut self, line: impl Into<String>) {
        self.lines.push(line.into());
    }

    /// One exchange with the bank: what was asked, its messages, and how it ended.
    pub fn step(&mut self, what: &str, trace: Vec<String>, result: &Result<Step, BankError>) {
        self.exchange(what, trace);
        self.lines.push(format!("  -> {}", step_result(result)));
    }

    /// The setup of the bank session, which names the approval methods.
    pub fn methods(&mut self, trace: Vec<String>, result: &Result<Vec<Method>, BankError>) {
        self.exchange("set up the bank session", trace);
        let result = match result {
            Ok(methods) => {
                let listed: Vec<String> = methods
                    .iter()
                    .map(|m| format!("{} ({})", digits(&m.id), if m.app_approval { "app" } else { "typed TAN" }))
                    .collect();
                format!("approval methods: {}", if listed.is_empty() { "none".to_owned() } else { listed.join(", ") })
            }
            Err(error) => format!("failed: {}", error_line(error)),
        };
        self.lines.push(format!("  -> {result}"));
    }

    /// The messages of an exchange without a result of its own, such as the dialog's end.
    pub fn exchange(&mut self, what: &str, trace: Vec<String>) {
        self.lines.push(what.to_owned());
        self.lines.extend(trace.into_iter().map(|line| format!("  {line}")));
    }

    /// Why the account at `order` (counted from 0) could not be fetched.
    pub fn account_failed(&mut self, order: usize, failure: &Failure) {
        self.lines.push(format!("account {}: {}", order + 1, failure_line(failure)));
    }

    pub fn text(&self) -> String {
        self.lines.join("\n")
    }
}

/// Opening the dialog, with the approval method chosen for it.
pub fn open_line(method: Option<&str>) -> String {
    match method {
        Some(id) => format!("open the dialog with approval method {}", digits(id)),
        None => "open the dialog".to_owned(),
    }
}

/// What a fetch step asks for, for the log.
pub fn fetch_line(account: usize, format: Format, period: Period) -> String {
    let format = match format {
        Format::Camt => "CAMT",
        Format::Mt940 => "MT940",
    };
    let from = period.from.map_or_else(|| "everything the bank keeps".to_owned(), |from| format!("from {from}"));
    format!("fetch account {account} as {format}, {from} to {}", period.to)
}

fn step_result(result: &Result<Step, BankError>) -> String {
    match result {
        Err(error) => format!("failed: {}", error_line(error)),
        Ok(Step::Approval(Approval::App { automatic, .. })) => {
            let asked = if *automatic { "restgeld asks again by itself" } else { "the user says when" };
            format!("the bank waits for the approval in the app ({asked})")
        }
        Ok(Step::Approval(Approval::Tan { picture, flicker, wrong, .. })) => {
            let with = match (picture, flicker) {
                (Some(_), _) => " with a picture",
                (None, Some(_)) => " with a flicker code",
                (None, None) => "",
            };
            let wrong = wrong.map_or_else(String::new, |w| match w.attempts_left {
                Some(left) => format!(", the TAN before was wrong, {left} attempts left"),
                None => ", the TAN before was wrong".to_owned(),
            });
            format!("the bank asks for a TAN{with}{wrong}")
        }
        Ok(Step::Done(Outcome::Opened(accounts))) => {
            let count = |format| accounts.iter().filter(|a| a.format == format).count();
            format!(
                "dialog open, {} accounts: {} CAMT, {} MT940, {} neither",
                accounts.len(),
                count(Some(Format::Camt)),
                count(Some(Format::Mt940)),
                count(None)
            )
        }
        Ok(Step::Done(Outcome::Fetched(Fetched::Camt { booked, pending }))) => {
            format!("{} booked and {} pending CAMT documents", booked.len(), pending.len())
        }
        Ok(Step::Done(Outcome::Fetched(Fetched::Mt940 { booked, pending }))) => {
            format!("{} booked MT940 bookings, {pending} pending", booked.len())
        }
        Ok(Step::Done(Outcome::Balance(balance))) => {
            if balance.is_some() {
                "a balance".to_owned()
            } else {
                "no balance".to_owned()
            }
        }
    }
}

/// A failure of the bank connection: its kind, and the bank's code where there is one, never
/// the bank's text.
fn error_line(error: &BankError) -> String {
    match error {
        BankError::Bank { code, .. } => format!("the bank refused ({})", digits(code)),
        BankError::ApprovalRejected { code, .. } => {
            format!("the approval was rejected or the TAN not accepted ({})", digits(code))
        }
        other => other.to_string(),
    }
}

pub fn failure_line(failure: &Failure) -> String {
    match failure {
        Failure::Bank(error) => error_line(error),
        Failure::OtherAccount => "the bank sent the statement of another account".to_owned(),
        Failure::AccountGone => "the bank no longer reports this account".to_owned(),
        Failure::FileBookings => "only MT940 is offered, and the account holds bookings from files".to_owned(),
    }
}

/// What restgeld's own parser says about each fetched CAMT document, its texts masked (feature
/// `debug-log`).
#[cfg(feature = "debug-log")]
pub fn camt_detail(booked: &[Vec<u8>], pending: &[Vec<u8>]) -> Vec<String> {
    use restgeld_fints::debug::masked;
    let mut lines = Vec::new();
    for (kind, documents) in [("booked", booked), ("pending", pending)] {
        for (index, document) in documents.iter().enumerate() {
            let mut inputs = restgeld_camt::Inputs::default();
            restgeld_camt::add_bytes(&mut inputs, format!("{kind}-{index}"), document);
            let said = match (inputs.failures.first(), inputs.documents.first()) {
                (Some(failure), _) => format!("not read: {}", masked(&failure.error.to_string())),
                (None, Some(read)) => match &read.result {
                    Ok(statements) => format!(
                        "{} statements, {} bookings, {} pending left out",
                        statements.len(),
                        statements.iter().map(|s| s.transactions.len()).sum::<usize>(),
                        statements.iter().map(|s| s.skipped_pending).sum::<usize>()
                    ),
                    Err(error) => format!("does not parse: {}", masked(&error.to_string())),
                },
                (None, None) => "nothing read".to_owned(),
            };
            lines.push(format!("  {kind} CAMT document {}: {said}", index + 1));
        }
    }
    lines
}

/// Digits only: a bank code, return code or method number as the bank sent it can hold anything.
fn digits(text: &str) -> String {
    if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) { text.to_owned() } else { "?".to_owned() }
}

#[cfg(test)]
mod tests {
    use restgeld_fints::{Approval, BankError, Method, Step};

    use super::{ErrorLog, Failure};

    // bank-sync: Error log / Nothing personal in the log
    #[test]
    fn the_log_keeps_codes_and_kinds_but_no_text_of_the_bank() {
        let mut log = ErrorLog::new("fetch", "12345678");
        let methods = vec![Method { id: "922".to_owned(), name: "pushTAN Erika".to_owned(), app_approval: true }];
        log.methods(vec!["sent: HNHBK, HKIDN".to_owned()], &Ok(methods));
        let approval = Approval::App {
            message: "Bitte geben Sie den Auftrag für Erika Mustermann frei".to_owned(),
            wait: std::time::Duration::ZERO,
            automatic: true,
        };
        log.step("open the dialog", vec!["got: HIRMG 3060".to_owned()], &Ok(Step::Approval(approval)));
        let refused =
            BankError::Bank { code: "9010".to_owned(), message: "Konto von Erika Mustermann gesperrt".to_owned() };
        log.step("fetch account 1 of 1", Vec::new(), &Err(refused.clone()));
        log.account_failed(0, &Failure::Bank(refused));
        let rejected = BankError::ApprovalRejected { code: "Erika".to_owned(), message: "TAN falsch".to_owned() };
        log.account_failed(1, &Failure::Bank(rejected));

        let text = log.text();
        for wanted in ["bank code 12345678", "922 (app)", "HIRMG 3060", "the bank refused (9010)", "account 1:", "(?)"]
        {
            assert!(text.contains(wanted), "{wanted:?} missing in\n{text}");
        }
        for secret in ["Erika", "Mustermann", "pushTAN", "gesperrt", "falsch", "freigeben"] {
            assert!(!text.contains(secret), "{secret:?} in\n{text}");
        }
    }

    // bank-sync: Error log / Nothing personal in the log (the detailed log of development builds)
    #[cfg(feature = "debug-log")]
    #[test]
    fn the_detailed_log_names_the_parsers_complaint_without_values() {
        let good = crate::demo::camt_document(
            "DE00123456780000000001",
            &[restgeld_core::TransactionData {
                booking_date: chrono::NaiveDate::from_ymd_opt(2026, 12, 10).unwrap(),
                amount: restgeld_core::Money::from_cents(-8_500),
                currency: "EUR".into(),
                counterparty_name: Some("Erika Mustermann".into()),
                ..restgeld_core::TransactionData::default()
            }],
            None,
            "BOOK",
        );
        let text = String::from_utf8(good.clone()).unwrap();
        let bad_amount = text.replacen("85.00", "85,00 Erika", 1).into_bytes();
        let not_xml = text.replacen("</Document>", "<Nm>Erika Mustermann", 1).into_bytes();
        let lines = super::camt_detail(&[good, bad_amount, not_xml], &[]);
        assert_eq!(lines.len(), 3, "{lines:?}");
        assert_eq!(lines[0], "  booked CAMT document 1: 1 statements, 1 bookings, 0 pending left out");
        assert!(
            lines[1].ends_with("document 2: does not parse: malformed statement: entry 1: invalid amount \"9+,9+_a+\"")
        );
        assert!(lines[2].contains("document 3: does not parse: not XML"), "{lines:?}");
        for line in &lines {
            for secret in ["Erika", "Mustermann", "85", "DE00"] {
                assert!(!line.contains(secret), "{secret:?} in {line}");
            }
        }
    }
}
