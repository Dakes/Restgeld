//! Asking a bank, without any login, whether it accepts this build's product registration
//! number (add-fints-sync, design D13). For `examples/check_bank.rs`.
//!
//! It opens an anonymous dialog built by hand, without the `FinTS` library, so it tells "the
//! bank does not know our number yet" apart from "the library or our code is wrong". Only some
//! banks check the number in an anonymous dialog, so the same question is asked once more with
//! an invented number: where both are accepted, the answer says nothing.

use fints_client::transport::Transport;

use crate::{
    ProductNumber,
    bank::{BankAccount, Format},
    block_on, directory,
    transport::BankTransport,
    wire,
};

/// An invented number of the real shape, which no bank can know.
const INVENTED: &str = "0123456789ABCDEF012345678";

/// The bank's answer to one anonymous dialog initialisation. Return codes only, no texts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    /// Return code numbers such as `0020` or `9078`, in the order sent.
    pub codes: Vec<String>,
    /// The bank sent its parameters: the dialog was opened.
    pub parameters: bool,
    /// Days of bookings the bank keeps as CAMT, when it offers CAMT.
    pub camt_days: Option<u32>,
    /// Days of bookings the bank keeps as MT940, when it offers MT940.
    pub mt940_days: Option<u32>,
    dialog: Option<String>,
}

/// What the two answers say about our number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The bank opened the dialog for our number and refused the invented one.
    Accepted,
    /// The bank answered 9078: it does not know our number (yet).
    NotRegistered,
    /// The bank treats both numbers alike, or allows no anonymous dialog.
    Untold,
}

/// Both answers of one bank.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Registration {
    pub bank: &'static directory::Bank,
    pub ours: Answer,
    pub invented: Answer,
    pub verdict: Verdict,
}

#[derive(Debug, thiserror::Error)]
pub enum CheckError {
    #[error("this build has no FinTS product registration number")]
    NoNumber,
    #[error("the bank directory has no bank code {0}")]
    UnknownBank(String),
    #[error("{0}")]
    Bank(String),
}

const NOT_REGISTERED: &str = "9078";
const VERSION: &str = concat!(env!("CARGO_PKG_VERSION_MAJOR"), ".", env!("CARGO_PKG_VERSION_MINOR"));

/// Decides from the two answers.
pub fn verdict(ours: &Answer, invented: &Answer) -> Verdict {
    let refused = |answer: &Answer| answer.codes.iter().any(|code| code == NOT_REGISTERED);
    if refused(ours) {
        Verdict::NotRegistered
    } else if ours.parameters && refused(invented) {
        Verdict::Accepted
    } else {
        Verdict::Untold
    }
}

/// A message: header with the total size, the segments, the end.
pub(crate) fn message(dialog: &str, number: u32, segments: &[String]) -> Vec<u8> {
    let body = format!("{}HNHBS:{}:1+{number}'", segments.concat(), segments.len() + 2);
    let head = |size: usize| format!("HNHBK:1:3+{size:012}+300+{dialog}+{number}'");
    let size = head(0).len() + body.len();
    format!("{}{body}", head(size)).into_bytes()
}

fn text(bytes: &[u8]) -> String {
    // Return codes, versions and identifiers are ASCII; texts are not read here.
    String::from_utf8_lossy(bytes).into_owned()
}

fn read(answer: &[u8]) -> Result<Answer, wire::Malformed> {
    let mut read = Answer::default();
    for segment in wire::segments(answer)? {
        let elements = segment.elements()?;
        match segment.name() {
            "HNHBK" => read.dialog = elements.get(3).map(|id| text(id)).filter(|id| id != "0"),
            "HIRMG" | "HIRMS" => {
                for element in &elements[1..] {
                    if let Some(code) = wire::members(element)?.first() {
                        read.codes.push(text(code));
                    }
                }
            }
            "HIBPA" => read.parameters = true,
            name @ ("HICAZS" | "HIKAZS") => {
                // The last element holds the job's parameters; its first member is the period.
                let days = elements.last().map(|last| wire::members(last)).transpose()?;
                let days = days.and_then(|members| members.first().and_then(|d| text(d).parse().ok()));
                let slot = if name == "HICAZS" { &mut read.camt_days } else { &mut read.mt940_days };
                *slot = (*slot).max(days);
            }
            _ => {}
        }
    }
    Ok(read)
}

fn ask(transport: &BankTransport, bank: &directory::Bank, product: &str) -> Result<Answer, CheckError> {
    let failed = |error: &dyn std::fmt::Display| CheckError::Bank(error.to_string());
    let init = message(
        "0",
        1,
        &[
            // Customer 9999999999 is the anonymous one.
            format!("HKIDN:2:2+280:{}+9999999999+0+0'", bank.blz),
            // The product version field holds five characters at most: major and minor.
            format!("HKVVB:3:3+0+0+0+{product}+{VERSION}'"),
        ],
    );
    transport.begin_job();
    let raw = block_on(transport.send(&bank.url, &init)).map_err(|error| failed(&error))?;
    let answer = read(&raw).map_err(|error| failed(&error))?;
    if let Some(dialog) = &answer.dialog {
        // The end is a courtesy; the verdict does not depend on it.
        let _ = block_on(transport.send(&bank.url, &message(dialog, 2, &[format!("HKEND:2:1+{dialog}'")])));
    }
    Ok(answer)
}

/// Asks the bank with this bank code twice: with our number and with an invented one.
pub fn registration(blz: &str) -> Result<Registration, CheckError> {
    let number = ProductNumber::built_in().ok_or(CheckError::NoNumber)?;
    let bank = directory::lookup(blz).ok_or_else(|| CheckError::UnknownBank(blz.to_owned()))?;
    let transport = BankTransport::new(&bank.url).map_err(|refusal| CheckError::Bank(refusal.to_string()))?;
    let ours = ask(&transport, bank, number.expose())?;
    let invented = ask(&transport, bank, INVENTED)?;
    let verdict = verdict(&ours, &invented);
    Ok(Registration { bank, ours, invented, verdict })
}

/// What a fetch of one account brought, as counts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// CAMT documents, or 0 for MT940.
    pub documents: usize,
    pub booked: usize,
    pub pending: usize,
    /// The statements themselves carried a balance.
    pub balance_in_statements: bool,
    /// The bank reported a balance on request; `None` when it was not asked.
    pub balance_on_request: Option<bool>,
}

/// One account of the report: its position, what the bank offers and the counts. Nothing that
/// identifies the account or its holder.
pub fn account_line(position: usize, account: &BankAccount, format: Option<Format>, counts: Option<&Counts>) -> String {
    let name = |format: Format| match format {
        Format::Camt => "CAMT",
        Format::Mt940 => "MT940",
    };
    let offered = account.format.map_or("no statements over FinTS", name);
    let kept = account.days_kept.map_or(String::new(), |days| format!(", {days} days kept"));
    let line = format!("account {position}: bank offers {offered}{kept}");
    if let (Some(format), Some(counts)) = (format, counts) {
        let yes_no = |value: bool| if value { "yes" } else { "no" };
        let documents =
            if format == Format::Camt { format!("{} documents, ", counts.documents) } else { String::new() };
        let on_request = counts.balance_on_request.map_or("not asked", yes_no);
        let (fetched, in_statements) = (name(format), yes_no(counts.balance_in_statements));
        let (booked, pending) = (counts.booked, counts.pending);
        return format!(
            "{line}; fetched as {fetched}: {documents}{booked} booked, {pending} pending, \
             balance in statements: {in_statements}, balance on request: {on_request}"
        );
    }
    line
}

#[cfg(test)]
mod tests {
    use super::{Answer, Counts, Verdict, account_line, message, read, verdict};
    use crate::bank::{BankAccount, Format};

    #[test]
    fn account_line_holds_counts_and_nothing_of_the_account() {
        let account = BankAccount {
            identifier: "DE00123456780000000001".to_owned(),
            product_name: Some("Girokonto Erika Mustermann".to_owned()),
            format: Some(Format::Camt),
            days_kept: Some(450),
        };
        let counts = Counts {
            documents: 3,
            booked: 214,
            pending: 2,
            balance_in_statements: true,
            balance_on_request: Some(false),
        };
        let line = account_line(1, &account, Some(Format::Camt), Some(&counts));
        assert_eq!(
            line,
            "account 1: bank offers CAMT, 450 days kept; fetched as CAMT: 3 documents, 214 booked, 2 pending, \
             balance in statements: yes, balance on request: no"
        );
        for secret in ["DE00", "123456780000000001", "Girokonto", "Erika", "Mustermann"] {
            assert!(!line.contains(secret), "{secret}");
        }
        let unavailable = BankAccount { format: None, days_kept: None, ..account };
        assert_eq!(account_line(2, &unavailable, None, None), "account 2: bank offers no statements over FinTS");
    }

    fn answer(codes: &[&str], parameters: bool) -> Answer {
        Answer { codes: codes.iter().map(|&c| c.to_owned()).collect(), parameters, ..Answer::default() }
    }

    #[test]
    fn verdict_for_the_three_answer_shapes() {
        let refused = answer(&["9050", "9800", "9078"], false);
        let opened = answer(&["0020", "0010", "3060"], true);
        let no_anonymous = answer(&["9800", "9400"], false);
        // A bank that checks: ours opens, the invented one is refused.
        assert_eq!(verdict(&opened, &refused), Verdict::Accepted);
        // A bank that checks and does not know us.
        assert_eq!(verdict(&refused, &refused), Verdict::NotRegistered);
        // A bank that accepts any number anonymously, and one without anonymous dialogs.
        assert_eq!(verdict(&opened, &opened), Verdict::Untold);
        assert_eq!(verdict(&no_anonymous, &no_anonymous), Verdict::Untold);
    }

    #[test]
    fn message_states_its_own_size() {
        let init = message("0", 1, &["HKIDN:2:2+280:12345678+9999999999+0+0'".to_owned()]);
        let text = String::from_utf8(init.clone()).unwrap();
        assert!(text.starts_with(&format!("HNHBK:1:3+{:012}+300+0+1'HKIDN:2:2+", init.len())));
        assert!(text.ends_with("HNHBS:3:1+1'"));
    }

    #[test]
    fn answer_is_read_for_codes_parameters_and_periods() {
        let raw = b"HNHBK:1:3+000000000300+300+dialog7+1+dialog7:1'\
            HIRMG:2:2+0020::Dialog er?:?+ffnet+3060::Hinweise'\
            HIRMS:3:2:3+1040::BPD nicht aktuell'\
            HIBPA:4:3:3+80+280:12345678+Musterbank+1+1+300+500'\
            HIKAZS:5:5:3+1+1+360:N:N'\
            HIKAZS:6:6:3+1+1+1+540:N:N'\
            HICAZS:7:1:3+1+1+1+450:N:N:urn?:iso?:std?:iso?:20022?:tech?:xsd?:camt.052.001.02'\
            HNHBS:8:1+1'";
        let read = read(raw).unwrap();
        assert_eq!(read.codes, ["0020", "3060", "1040"]);
        assert!(read.parameters);
        assert_eq!(read.camt_days, Some(450));
        assert_eq!(read.mt940_days, Some(540));
        assert_eq!(read.dialog.as_deref(), Some("dialog7"));
    }

    #[test]
    fn refused_answer_has_no_dialog_to_end() {
        let raw = b"HNHBK:1:3+000000000120+300+0+1+0:1'HIRMG:2:2+9050::Fehler+9800::Abbruch+9078::Nicht registriert'HNHBS:3:1+1'";
        let read = read(raw).unwrap();
        assert_eq!(read.codes, ["9050", "9800", "9078"]);
        assert!(!read.parameters);
        assert_eq!(read.dialog, None);
    }
}
