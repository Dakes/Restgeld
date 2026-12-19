//! statement-import spec scenarios for the parser and input handling.

use std::io::Write as _;

use chrono::NaiveDate;
use restgeld_camt::{CamtError, InputError, Inputs, OtherFormat, Skipped, add_bytes, decode_xml, parse_document};
use restgeld_core::{BalanceKind, Currency, Money};

const GLS: &str = include_str!("fixtures/gls_like_v08.xml");
const BATCH: &str = include_str!("fixtures/statement_v02_batch.xml");
const MT940: &str = include_str!("fixtures/invented.sta");

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

#[test]
fn reads_every_field_of_a_direct_debit() {
    let st = &parse_document(GLS).unwrap()[0];
    assert_eq!(st.account_identifier, "DE00430609670000000001");
    assert_eq!(st.owner_name.as_deref(), Some("Erika Mustermann"));
    let t = &st.transactions[0];
    assert_eq!(t.amount, Money::from_cents(-8500));
    assert_eq!(t.booking_date, d(2026, 12, 1));
    assert_eq!(t.value_date, Some(d(2026, 12, 1)));
    assert_eq!(t.counterparty_name.as_deref(), Some("Stadtwerke Musterstadt"));
    assert_eq!(t.counterparty_iban.as_deref(), Some("DE11500105170000000002"));
    assert_eq!(t.creditor_id.as_deref(), Some("DE98ZZZ09999999999"));
    assert_eq!(t.mandate_ref.as_deref(), Some("M-123"));
    assert_eq!(t.end_to_end_id.as_deref(), Some("E2E-1"));
    assert_eq!(t.bank_ref.as_deref(), Some("REF-0001"));
    assert_eq!(t.remittance.as_deref(), Some("Abschlag Strom Dezember Vertrag 4711   Zähler 0815"));
    assert_eq!(t.entry_info.as_deref(), Some("Lastschrift"));
    assert_eq!(t.bank_tx_code.as_deref(), Some("NDDT+105"));
    assert_eq!(t.purpose_code.as_deref(), Some("OTHR"));
}

#[test]
fn credits_take_the_debtor_as_counterparty_and_drop_notprovided() {
    let t = &parse_document(GLS).unwrap()[0].transactions[1];
    assert_eq!(t.amount, Money::from_cents(362_000));
    assert_eq!(t.counterparty_name.as_deref(), Some("Beispiel Arbeitgeber GmbH"));
    assert_eq!(t.end_to_end_id, None);
    assert_eq!(t.purpose_code.as_deref(), Some("SALA"));
}

#[test]
fn keeps_the_ultimate_creditor() {
    let t = &parse_document(GLS).unwrap()[0].transactions[2];
    assert_eq!(t.counterparty_name.as_deref(), Some("PayPal Europe"));
    assert_eq!(t.ultimate_counterparty.as_deref(), Some("Fahrradladen am Markt"));
}

#[test]
fn skips_pending_entries_and_counts_them() {
    let st = &parse_document(GLS).unwrap()[0];
    assert_eq!(st.transactions.len(), 3);
    assert_eq!(st.skipped_pending, 1);
}

#[test]
fn ignores_intermediate_page_balances_and_reconciles() {
    let st = &parse_document(GLS).unwrap()[0];
    assert_eq!(st.created.as_deref(), Some("2026-12-09T08:00:00"));
    let kinds: Vec<_> = st.balances.iter().map(|b| (b.kind, b.amount)).collect();
    assert_eq!(
        kinds,
        [(BalanceKind::Opening, Money::from_cents(100_000)), (BalanceKind::ClosingBooked, Money::from_cents(425_050))]
    );
    let sum: Money = st.transactions.iter().map(|t| t.amount).sum();
    assert_eq!(st.balances[0].amount + sum, st.balances[1].amount);
}

#[test]
fn reads_camt053_v02_with_batch_and_other_id() {
    let st = &parse_document(BATCH).unwrap()[0];
    assert_eq!(st.account_identifier, "CARD-4821");
    assert_eq!(st.transactions.len(), 3, "batch split into its details");
    assert!(st.transactions.iter().all(|t| t.amount == Money::from_cents(-10_000)));
    assert_eq!(st.transactions[1].counterparty_name.as_deref(), Some("Verein B"));
    assert_eq!(st.transactions[0].booking_date, d(2026, 1, 15), "date part of DtTm");
    assert_eq!(st.balances[1].kind, BalanceKind::InterimBooked);
    assert_eq!(st.balances[1].amount, Money::from_cents(-30_000));
}

#[test]
fn rejects_other_xml() {
    let pain = r#"<?xml version="1.0"?><Document xmlns="urn:iso:std:iso:20022:tech:xsd:pain.001.001.09"><CstmrCdtTrfInitn/></Document>"#;
    assert!(matches!(parse_document(pain), Err(CamtError::Unsupported(ns)) if ns.contains("pain.001")));
    assert!(matches!(parse_document("not xml"), Err(CamtError::NotXml(_))));
}

/// A camt.053 document with one statement holding `entries`; `account_ccy` empty leaves out
/// the account's currency.
fn statement(account_ccy: &str, entries: &str) -> String {
    let ccy = if account_ccy.is_empty() { String::new() } else { format!("<Ccy>{account_ccy}</Ccy>") };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.053.001.02"><BkToCstmrStmt><Stmt>
<Acct><Id><IBAN>DE00430609670000000001</IBAN></Id>{ccy}</Acct>{entries}</Stmt></BkToCstmrStmt></Document>"#
    )
}

fn with_entries(entries: &str) -> String {
    statement("EUR", entries)
}

fn debit(ccy: &str, amount: &str) -> String {
    format!(
        r#"<Ntry><Amt Ccy="{ccy}">{amount}</Amt><CdtDbtInd>DBIT</CdtDbtInd><BookgDt><Dt>2026-12-01</Dt></BookgDt></Ntry>"#
    )
}

// currency: Import in the app's currency (the parser reads every known currency)
#[test]
fn reads_every_known_currency_with_its_decimals() {
    let only = |xml: &str| parse_document(xml).unwrap().remove(0);
    let chf = only(&statement("CHF", &debit("CHF", "85.50")));
    assert_eq!(chf.currency.map(Currency::code), Some("CHF"));
    assert_eq!((chf.transactions[0].amount, chf.transactions[0].currency.as_str()), (Money::from_cents(-8550), "CHF"));
    let yen = only(&statement("JPY", &debit("JPY", "1500")));
    assert_eq!(yen.transactions[0].amount, Money::from_cents(-1500), "Yen file: 1,500 yen");
    let dinar = only(&statement("KWD", &debit("KWD", "1.234")));
    assert_eq!(dinar.transactions[0].amount, Money::from_cents(-1234), "three decimals");
    assert!(matches!(parse_document(&statement("JPY", &debit("JPY", "12.5"))), Err(CamtError::Malformed(_))));
}

#[test]
fn takes_the_currency_of_the_amounts_without_an_account_currency() {
    let st = parse_document(&statement("", &debit("SEK", "99.00"))).unwrap().remove(0);
    assert_eq!(st.currency.map(Currency::code), Some("SEK"));
    let empty = parse_document(&statement("", "")).unwrap().remove(0);
    assert_eq!(empty.currency, None, "nothing to read: no currency");
    let bare =
        statement("", "<Ntry><Amt>1.00</Amt><CdtDbtInd>DBIT</CdtDbtInd><BookgDt><Dt>2026-12-01</Dt></BookgDt></Ntry>");
    assert!(matches!(parse_document(&bare), Err(CamtError::Malformed(_))), "amounts need a currency");
}

// currency: Import in the app's currency / Unknown code
#[test]
fn rejects_unknown_and_mixed_currencies() {
    assert_eq!(parse_document(&statement("XAU", "")), Err(CamtError::UnknownCurrency("XAU".into())));
    let usd_on_eur = GLS.replace("<Ccy>EUR</Ccy>", "<Ccy>USD</Ccy>");
    assert_eq!(
        parse_document(&usd_on_eur),
        Err(CamtError::MixedCurrency { account: "USD".into(), amount: "EUR".into() })
    );
}

fn batch_entry(total: &str, details: &[(&str, &str)]) -> String {
    let details = details.iter().fold(String::new(), |mut s, (ccy, amt)| {
        use std::fmt::Write as _;
        let _ = write!(s, r#"<TxDtls><AmtDtls><TxAmt><Amt Ccy="{ccy}">{amt}</Amt></TxAmt></AmtDtls></TxDtls>"#);
        s
    });
    format!(
        r#"<Ntry><Amt Ccy="EUR">{total}</Amt><CdtDbtInd>DBIT</CdtDbtInd><BookgDt><Dt>2026-01-15</Dt></BookgDt><NtryDtls>{details}</NtryDtls></Ntry>"#
    )
}

/// Some banks split one account's report into several `Rpt`/`Stmt` pages. Two identical coffees,
/// one on each page, are two bookings: the pages become one statement, so the duplicate check
/// (which counts equal bookings within one import) sees both.
#[test]
fn pages_of_one_account_become_one_statement() {
    let coffee =
        r#"<Ntry><Amt Ccy="EUR">3.20</Amt><CdtDbtInd>DBIT</CdtDbtInd><BookgDt><Dt>2026-12-03</Dt></BookgDt></Ntry>"#;
    let page = |iban: &str| format!("<Stmt><Acct><Id><IBAN>{iban}</IBAN></Id><Ccy>EUR</Ccy></Acct>{coffee}</Stmt>");
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><Document xmlns="urn:iso:std:iso:20022:tech:xsd:camt.053.001.02"><BkToCstmrStmt>{}{}{}</BkToCstmrStmt></Document>"#,
        page("DE00430609670000000001"),
        page("DE00430609670000000002"),
        page("DE00430609670000000001"),
    );
    let statements = parse_document(&xml).unwrap();
    let shape: Vec<_> = statements.iter().map(|s| (s.account_identifier.as_str(), s.transactions.len())).collect();
    assert_eq!(shape, [("DE00430609670000000001", 2), ("DE00430609670000000002", 1)]);
}

#[test]
fn batch_details_split_only_when_they_add_up_in_the_account_currency() {
    let even = with_entries(&batch_entry("300.00", &[("EUR", "100.00"), ("EUR", "200.00")]));
    let amounts: Vec<_> = parse_document(&even).unwrap()[0].transactions.iter().map(|t| t.amount).collect();
    assert_eq!(amounts, [Money::from_cents(-10_000), Money::from_cents(-20_000)]);
    let foreign = with_entries(&batch_entry("300.00", &[("USD", "110.00"), ("USD", "215.00")]));
    let amounts: Vec<_> = parse_document(&foreign).unwrap()[0].transactions.iter().map(|t| t.amount).collect();
    assert_eq!(amounts, [Money::from_cents(-30_000)], "details in another currency: one booking");
    let short = with_entries(&batch_entry("300.00", &[("EUR", "100.00"), ("EUR", "150.00")]));
    let amounts: Vec<_> = parse_document(&short).unwrap()[0].transactions.iter().map(|t| t.amount).collect();
    assert_eq!(amounts, [Money::from_cents(-30_000)], "details that miss the total: one booking");
}

#[test]
fn non_ascii_dates_and_huge_amounts_are_malformed_not_panics() {
    let date = with_entries(
        r#"<Ntry><Amt Ccy="EUR">1.00</Amt><CdtDbtInd>DBIT</CdtDbtInd><BookgDt><Dt>2026-12-0é</Dt></BookgDt></Ntry>"#,
    );
    assert!(matches!(parse_document(&date), Err(CamtError::Malformed(_))));
    let huge = with_entries(
        r#"<Ntry><Amt Ccy="EUR">92233720368547758.07</Amt><CdtDbtInd>CRDT</CdtDbtInd><BookgDt><Dt>2026-12-01</Dt></BookgDt></Ntry>"#,
    );
    assert!(matches!(parse_document(&huge), Err(CamtError::Malformed(_))));
}

#[test]
fn decodes_iso_8859_1_like_gls_exports() {
    let latin = GLS.replacen("encoding=\"UTF-8\"", "encoding=\"ISO-8859-1\"", 1);
    let (bytes, _, _) = encoding_rs::WINDOWS_1252.encode(&latin);
    assert!(std::str::from_utf8(&bytes).is_err(), "really not UTF-8");
    let text = decode_xml(&bytes).unwrap();
    let st = &parse_document(&text).unwrap()[0];
    assert!(st.transactions[0].remittance.as_deref().unwrap().contains("Zähler"));
}

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut buf = std::io::Cursor::new(Vec::new());
    let mut z = zip::ZipWriter::new(&mut buf);
    for (name, data) in entries {
        z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(data).unwrap();
    }
    z.finish().unwrap();
    buf.into_inner()
}

#[test]
fn zip_with_xml_files_and_a_pdf() {
    let bytes =
        zip(&[("a.xml", GLS.as_bytes()), ("b.XML", BATCH.as_bytes()), ("info.pdf", b"%PDF-1.4"), ("inner.zip", b"PK")]);
    let mut inputs = Inputs::default();
    add_bytes(&mut inputs, "export.zip".into(), &bytes);
    assert!(inputs.failures.is_empty());
    assert_eq!(inputs.documents.len(), 2, "PDF and nested ZIP skipped silently");
    assert!(inputs.documents.iter().all(|d| d.archive_name.as_deref() == Some("export.zip") && d.result.is_ok()));
    assert_eq!(inputs.documents[0].sha256.len(), 64);
}

#[test]
fn loose_files_and_a_broken_one() {
    let mut inputs = Inputs::default();
    add_bytes(&mut inputs, "good.xml".into(), GLS.as_bytes());
    add_bytes(&mut inputs, "cut.xml".into(), &GLS.as_bytes()[..400]);
    assert!(inputs.documents[0].result.is_ok());
    assert!(matches!(inputs.documents[1].result, Err(CamtError::NotXml(_))));
}

// statement-import: Supported formats / Loose MT940 file
#[test]
fn loose_mt940_file_is_named_as_mt940() {
    let mut inputs = Inputs::default();
    add_bytes(&mut inputs, "umsaetze.txt".into(), MT940.as_bytes());
    assert!(inputs.failures.is_empty());
    assert_eq!(inputs.documents[0].result, Err(CamtError::OtherFormat(OtherFormat::Mt940)));
}

// statement-import: Supported formats / PDF statement
#[test]
fn loose_pdf_is_named_as_pdf() {
    let mut inputs = Inputs::default();
    add_bytes(&mut inputs, "Kontoauszug.pdf".into(), b"%PDF-1.7\n1 0 obj\n");
    assert_eq!(inputs.documents[0].result, Err(CamtError::OtherFormat(OtherFormat::Pdf)));
}

// statement-import: Accepted inputs / ZIP without XML; Supported formats / ZIP of MT940 files
#[test]
fn zip_with_only_mt940_entries_is_reported() {
    let mut entries: Vec<(String, &[u8])> =
        (1..=12).map(|month| (format!("Umsaetze/2026-{month:02}.mt940"), MT940.as_bytes())).collect();
    entries.push(("Umsaetze/".to_owned(), b"")); // a folder: not counted
    entries.push(("LIESMICH".to_owned(), b"Umsaetze von Dezember"));
    entries.push(("Hinweis.PDF".to_owned(), b"%PDF-1.4"));
    let entries: Vec<(&str, &[u8])> = entries.iter().map(|(name, data)| (name.as_str(), *data)).collect();
    let mut inputs = Inputs::default();
    add_bytes(&mut inputs, "export.zip".into(), &zip(&entries));
    assert!(inputs.documents.is_empty());
    assert_eq!(inputs.failures.len(), 1);
    assert_eq!(inputs.failures[0].file_name, "export.zip");
    let skipped = Skipped {
        by_extension: vec![("mt940".into(), 12), (String::new(), 1), ("pdf".into(), 1)],
        formats: vec![OtherFormat::Mt940, OtherFormat::Pdf],
    };
    assert_eq!(inputs.failures[0].error, InputError::NoStatements(skipped));
    assert_eq!(
        inputs.failures[0].error.to_string(),
        "no XML entry: 12 × .mt940, 1 × no extension, 1 × .pdf, MT940, PDF"
    );
}

// statement-import: Accepted inputs / Empty ZIP
#[test]
fn empty_zip_is_reported() {
    let mut inputs = Inputs::default();
    add_bytes(&mut inputs, "leer.zip".into(), &zip(&[]));
    assert_eq!(inputs.failures.len(), 1);
    assert_eq!(inputs.failures[0].error, InputError::NoStatements(Skipped::default()));
    assert_eq!(inputs.failures[0].error.to_string(), "empty archive");
}
