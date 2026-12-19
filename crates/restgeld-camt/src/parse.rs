//! camt.052 / camt.053 documents → statements (design D1). Matches local element names only,
//! so every message version (001.02 … 001.13) is read by the same code.

use chrono::NaiveDate;
use restgeld_core::{Balance, BalanceKind, Currency, Money, TransactionData};
use roxmltree::{Document, Node};

use crate::OtherFormat;

/// One report (camt.052 `Rpt`) or statement (camt.053 `Stmt`) for one account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Statement {
    /// IBAN, or the bank's other account id.
    pub account_identifier: String,
    /// The account's currency, else that of its amounts; `None` only when it has no amounts.
    pub currency: Option<Currency>,
    pub owner_name: Option<String>,
    pub servicer_name: Option<String>,
    /// Final balances (intermediate page balances with a sub-type are dropped).
    pub balances: Vec<Balance>,
    pub transactions: Vec<TransactionData>,
    /// Entries with a status other than booked (pending, informational).
    pub skipped_pending: usize,
    /// When the bank created the report (`YYYY-MM-DDTHH:MM:SS`, its local time), from the
    /// statement or the group header.
    pub created: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CamtError {
    #[error("not XML: {0}")]
    NotXml(String),
    #[error("not a supported statement format ({0})")]
    Unsupported(String),
    #[error("malformed statement: {0}")]
    Malformed(String),
    #[error("unknown currency {0}")]
    UnknownCurrency(String),
    /// An amount in another currency than its account.
    #[error("amount in {amount} on an account in {account}")]
    MixedCurrency { account: String, amount: String },
    /// A statement in a format restgeld recognises but does not read.
    #[error("{0} statement, not CAMT")]
    OtherFormat(OtherFormat),
}

impl CamtError {
    /// What went wrong, without the details: those can quote a value of the document.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::NotXml(_) => "not XML",
            Self::Unsupported(_) => "not a supported statement format",
            Self::Malformed(_) => "malformed statement",
            Self::UnknownCurrency(_) => "unknown currency",
            Self::MixedCurrency { .. } => "amount in another currency than its account",
            Self::OtherFormat(OtherFormat::Mt940) => "MT940 statement",
            Self::OtherFormat(OtherFormat::Pdf) => "PDF statement",
        }
    }
}

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.is_element() && c.tag_name().name() == name)
}

fn children<'a, 'i: 'a>(n: Node<'a, 'i>, name: &'a str) -> impl Iterator<Item = Node<'a, 'i>> + 'a {
    n.children().filter(move |c| c.is_element() && c.tag_name().name() == name)
}

/// Follows a `/`-separated path of local names.
fn path<'a, 'i>(n: Node<'a, 'i>, p: &str) -> Option<Node<'a, 'i>> {
    p.split('/').try_fold(n, child)
}

fn text(n: Node, p: &str) -> Option<String> {
    path(n, p).and_then(|e| e.text()).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
}

/// First of several alternative paths that has text.
fn text_any(n: Node, paths: &[&str]) -> Option<String> {
    paths.iter().find_map(|p| text(n, p))
}

fn date(n: Node, p: &str) -> Option<NaiveDate> {
    // `Dt` or the date part of `DtTm`.
    let s = text_any(n, &[&format!("{p}/Dt"), &format!("{p}/DtTm")])?;
    // `get` instead of slicing: a non-ASCII character there would not be a char boundary.
    NaiveDate::parse_from_str(s.get(..10).unwrap_or(&s), "%Y-%m-%d").ok()
}

/// Larger amounts are no bank booking; the cap keeps sums of many bookings far from overflowing.
const MAX_AMOUNT_CENTS: i64 = 100_000_000_000_000;

/// A creation timestamp cut to `YYYY-MM-DDTHH:MM:SS`, so timestamps compare as text.
fn created_at(n: Node, p: &str) -> Option<String> {
    let s = text(n, p)?;
    let head = s.get(..19)?;
    chrono::NaiveDateTime::parse_from_str(head, "%Y-%m-%dT%H:%M:%S").ok().map(|_| head.to_owned())
}

/// The `Amt` of `n` in the statement's currency, read with its decimals. An amount that names
/// another currency is an error (banks book foreign payments in the account's currency).
fn amount(n: Node, currency: Currency, ctx: &str) -> Result<Money, CamtError> {
    let amt = child(n, "Amt").ok_or_else(|| CamtError::Malformed(format!("{ctx}: missing Amt")))?;
    if let Some(c) = amt.attribute("Ccy").filter(|c| Currency::from_code(c) != Some(currency)) {
        return Err(CamtError::MixedCurrency { account: currency.code().to_owned(), amount: c.to_owned() });
    }
    let value =
        currency.parse_decimal(amt.text().unwrap_or("")).map_err(|e| CamtError::Malformed(format!("{ctx}: {e}")))?;
    if value.cents().abs() > MAX_AMOUNT_CENTS {
        return Err(CamtError::Malformed(format!("{ctx}: amount out of range")));
    }
    Ok(value)
}

/// The account's currency, else the one named by its first balance or entry amount.
fn statement_currency(st: Node, acct: Node) -> Result<Option<Currency>, CamtError> {
    let code = text(acct, "Ccy").or_else(|| {
        children(st, "Bal")
            .chain(children(st, "Ntry"))
            .find_map(|n| child(n, "Amt")?.attribute("Ccy").map(str::to_owned))
    });
    code.map(|c| Currency::from_code(&c).ok_or(CamtError::UnknownCurrency(c))).transpose()
}

fn signed(n: Node, value: Money, ctx: &str) -> Result<Money, CamtError> {
    match text(n, "CdtDbtInd").as_deref() {
        Some("CRDT") => Ok(value),
        Some("DBIT") => Ok(-value),
        other => Err(CamtError::Malformed(format!("{ctx}: CdtDbtInd {other:?}"))),
    }
}

fn party_name(n: Node, party: &str) -> Option<String> {
    text_any(n, &[&format!("RltdPties/{party}/Pty/Nm"), &format!("RltdPties/{party}/Nm")])
}

fn non_placeholder(v: Option<String>) -> Option<String> {
    v.filter(|s| s != "NOTPROVIDED")
}

/// Parses one XML document into its statements.
pub fn parse_document(xml: &str) -> Result<Vec<Statement>, CamtError> {
    let doc = Document::parse(xml).map_err(|e| CamtError::NotXml(e.to_string()))?;
    let root = doc.root_element();
    let ns = root.tag_name().namespace().unwrap_or("").to_owned();
    let (container, item) = match root.first_element_child().map(|c| c.tag_name().name()) {
        Some("BkToCstmrAcctRpt") if ns.contains("camt.052") || ns.is_empty() => ("BkToCstmrAcctRpt", "Rpt"),
        Some("BkToCstmrStmt") if ns.contains("camt.053") || ns.is_empty() => ("BkToCstmrStmt", "Stmt"),
        _ => return Err(CamtError::Unsupported(if ns.is_empty() { root.tag_name().name().to_owned() } else { ns })),
    };
    let container = child(root, container).expect("checked above");
    let group_created = created_at(container, "GrpHdr/CreDtTm");
    // Pages of one account's report are one statement: equal bookings on two pages are two
    // bookings, and the duplicate check counts them within one import.
    let mut statements: Vec<Statement> = Vec::new();
    for page in children(container, item) {
        let mut page = parse_statement(page)?;
        page.created = page.created.or_else(|| group_created.clone());
        match statements.iter_mut().find(|s| s.account_identifier == page.account_identifier) {
            Some(s) => {
                match (s.currency, page.currency) {
                    (Some(a), Some(b)) if a != b => {
                        return Err(CamtError::MixedCurrency { account: a.code().into(), amount: b.code().into() });
                    }
                    (None, c) => s.currency = c,
                    _ => {}
                }
                s.balances.extend(page.balances);
                s.transactions.extend(page.transactions);
                s.skipped_pending += page.skipped_pending;
            }
            None => statements.push(page),
        }
    }
    Ok(statements)
}

fn parse_statement(st: Node) -> Result<Statement, CamtError> {
    let acct = child(st, "Acct").ok_or_else(|| CamtError::Malformed("statement without Acct".into()))?;
    let account_identifier = text_any(acct, &["Id/IBAN", "Id/Othr/Id"])
        .map(|s| s.split_whitespace().collect::<String>())
        .ok_or_else(|| CamtError::Malformed("account without IBAN or other id".into()))?;
    let currency = statement_currency(st, acct)?;
    let base = Statement {
        account_identifier,
        currency,
        owner_name: text_any(acct, &["Ownr/Nm", "Ownr/Pty/Nm"]),
        servicer_name: text(acct, "Svcr/FinInstnId/Nm"),
        balances: vec![],
        transactions: vec![],
        skipped_pending: 0,
        created: created_at(st, "CreDtTm"),
    };
    let Some(currency) = currency else {
        if children(st, "Bal").chain(children(st, "Ntry")).next().is_some() {
            return Err(CamtError::Malformed("amounts without a currency".into()));
        }
        return Ok(base);
    };

    let mut balances = vec![];
    for bal in children(st, "Bal") {
        if path(bal, "Tp/SubTp").is_some() {
            continue; // intermediate page balance of a paginated report
        }
        let kind = match text_any(bal, &["Tp/CdOrPrtry/Cd", "Tp/CdOrPrtry/Prtry"]).as_deref() {
            Some("CLBD") => BalanceKind::ClosingBooked,
            Some("ITBD") => BalanceKind::InterimBooked,
            Some("OPBD" | "PRCD") => BalanceKind::Opening,
            _ => continue,
        };
        let value = amount(bal, currency, "balance")?;
        let amount = signed(bal, value, "balance")?;
        let date = date(bal, "Dt").ok_or_else(|| CamtError::Malformed("balance without date".into()))?;
        balances.push(Balance { date, amount, kind });
    }

    let mut transactions = vec![];
    let mut skipped_pending = 0;
    for (i, ntry) in children(st, "Ntry").enumerate() {
        let ctx = format!("entry {}", i + 1);
        // A missing status on a booking report counts as booked (design: tolerant parser).
        let status = text_any(ntry, &["Sts/Cd", "Sts/Prtry", "Sts"]);
        if status.as_deref().is_some_and(|s| s != "BOOK") {
            skipped_pending += 1;
            continue;
        }
        transactions.extend(parse_entry(ntry, currency, &ctx)?);
    }

    Ok(Statement { balances, transactions, skipped_pending, ..base })
}

fn parse_entry(ntry: Node, currency: Currency, ctx: &str) -> Result<Vec<TransactionData>, CamtError> {
    let value = amount(ntry, currency, ctx)?;
    let entry_amount = signed(ntry, value, ctx)?;
    let booking_date = date(ntry, "BookgDt").ok_or_else(|| CamtError::Malformed(format!("{ctx}: missing BookgDt")))?;
    let value_date = date(ntry, "ValDt");
    let entry_info = text(ntry, "AddtlNtryInf");
    let entry_ref = text(ntry, "AcctSvcrRef");
    let entry_code = text_any(ntry, &["BkTxCd/Prtry/Cd"]).or_else(|| domain_code(ntry));

    let details: Vec<Node> = path(ntry, "NtryDtls").map_or_else(Vec::new, |d| children(d, "TxDtls").collect());
    // Split batch entries only when every detail has its own amount in the account's currency and
    // together they make the entry (statement-import: Batch entries); else it is one booking.
    let split: Option<Vec<(Node, Money)>> = if details.len() > 1 {
        details
            .iter()
            .map(|d| {
                let amt_node = if child(*d, "Amt").is_some() { *d } else { path(*d, "AmtDtls/TxAmt")? };
                let v = amount(amt_node, currency, ctx).ok()?;
                // Details carry their own CdtDbtInd in newer versions; fall back to the entry's.
                let sign_node = if child(*d, "CdtDbtInd").is_some() { *d } else { ntry };
                Some((*d, signed(sign_node, v, ctx).ok()?))
            })
            .collect()
    } else {
        None
    };
    let split = split.filter(|s| s.iter().map(|(_, m)| m.cents()).sum::<i64>() == entry_amount.cents());

    let build = |d: Option<Node>, amount: Money| -> TransactionData {
        let debit = amount.is_negative();
        let (party, party_acct, ultimate) =
            if debit { ("Cdtr", "CdtrAcct", "UltmtCdtr") } else { ("Dbtr", "DbtrAcct", "UltmtDbtr") };
        let get = |p: &str| d.and_then(|d| text(d, p));
        let remittance: Option<String> = d
            .and_then(|d| path(d, "RmtInf"))
            .map(|r| children(r, "Ustrd").filter_map(|u| u.text()).map(str::trim).collect::<Vec<_>>().join(" "));
        TransactionData {
            booking_date,
            value_date,
            amount,
            currency: currency.code().to_owned(),
            counterparty_name: d.and_then(|d| party_name(d, party)),
            counterparty_iban: get(&format!("RltdPties/{party_acct}/Id/IBAN")).map(|s| s.split_whitespace().collect()),
            ultimate_counterparty: d.and_then(|d| party_name(d, ultimate)),
            creditor_id: d.and_then(|d| {
                text_any(d, &["RltdPties/Cdtr/Pty/Id/PrvtId/Othr/Id", "RltdPties/Cdtr/Id/PrvtId/Othr/Id"])
            }),
            mandate_ref: non_placeholder(get("Refs/MndtId")),
            end_to_end_id: non_placeholder(get("Refs/EndToEndId")),
            bank_ref: entry_ref.clone().or_else(|| get("Refs/AcctSvcrRef")),
            remittance: remittance.filter(|r| !r.is_empty()),
            entry_info: entry_info.clone(),
            bank_tx_code: get("BkTxCd/Prtry/Cd").or_else(|| entry_code.clone()),
            purpose_code: get("Purp/Cd"),
        }
    };

    Ok(match split {
        Some(split) => split.into_iter().map(|(d, amount)| build(Some(d), amount)).collect(),
        None => vec![build(details.first().copied(), entry_amount)],
    })
}

fn domain_code(n: Node) -> Option<String> {
    let d = text(n, "BkTxCd/Domn/Cd")?;
    let f = text(n, "BkTxCd/Domn/Fmly/Cd").unwrap_or_default();
    let s = text(n, "BkTxCd/Domn/Fmly/SubFmlyCd").unwrap_or_default();
    Some(format!("{d}/{f}/{s}"))
}
