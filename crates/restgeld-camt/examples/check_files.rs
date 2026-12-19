//! Checks real bank exports WITHOUT printing their contents: only counts and pass/fail.
//!
//! `cargo run -p restgeld-camt --example check_files -- <xml-or-zip>...`
//!
//! For each statement it verifies that the opening balance plus all booked transactions equals the
//! closing balance (when the file carries both). Safe to run on private data: no names, IBANs,
//! amounts, dates or texts are printed.

use restgeld_core::{BalanceKind, Money};

fn main() {
    let paths: Vec<String> = std::env::args().skip(1).collect();
    let inputs = restgeld_camt::read_paths(&paths);
    for f in &inputs.failures {
        // The kind only: the system's and the ZIP library's messages are not ours to print.
        let what = match &f.error {
            restgeld_camt::InputError::Unreadable { kind, .. } => format!("not readable ({kind:?})"),
            restgeld_camt::InputError::TooLarge { limit_mib } => format!("larger than {limit_mib} MiB"),
            restgeld_camt::InputError::BrokenArchive(_) => "broken archive".to_owned(),
            restgeld_camt::InputError::NoStatements(skipped) => {
                let entries: Vec<String> =
                    skipped.by_extension.iter().map(|(ext, n)| format!("{n} x .{ext}")).collect();
                let formats: Vec<String> = skipped.formats.iter().map(ToString::to_string).collect();
                format!("archive without XML: {} (recognised: {})", entries.join(", "), formats.join(", "))
            }
        };
        println!("FAILED to open a file: {what}");
    }
    let mut accounts = std::collections::BTreeMap::<String, usize>::new();
    for (i, doc) in inputs.documents.iter().enumerate() {
        let from = if doc.archive_name.is_some() { "zip entry" } else { "file" };
        match &doc.result {
            Err(e) => println!("document {i} ({from}): ERROR {}", e.kind()),
            Ok(statements) => {
                for st in statements {
                    let n = accounts.len();
                    let acc = *accounts.entry(st.account_identifier.clone()).or_insert(n);
                    let sum: Money = st.transactions.iter().map(|t| t.amount).sum();
                    let opening = st.balances.iter().find(|b| b.kind == BalanceKind::Opening);
                    let closing = st.balances.iter().find(|b| b.kind == BalanceKind::ClosingBooked);
                    let check = match (opening, closing) {
                        (Some(o), Some(c)) => {
                            if o.amount + sum == c.amount {
                                "balance check OK"
                            } else {
                                "balance check MISMATCH"
                            }
                        }
                        _ => "balance check n/a (no opening+closing pair)",
                    };
                    let with = |f: fn(&restgeld_core::TransactionData) -> bool| {
                        st.transactions.iter().filter(|t| f(t)).count()
                    };
                    println!(
                        "document {i} ({from}): account #{acc}, {} transactions ({} debits), {} pending skipped, {} final balances, {check}",
                        st.transactions.len(),
                        with(|t| t.amount.is_negative()),
                        st.skipped_pending,
                        st.balances.len(),
                    );
                    println!(
                        "    fields present: counterparty {}, iban {}, ultimate {}, creditor-id {}, mandate {}, e2e {}, remittance {}, entry-info {}, purpose {}",
                        with(|t| t.counterparty_name.is_some()),
                        with(|t| t.counterparty_iban.is_some()),
                        with(|t| t.ultimate_counterparty.is_some()),
                        with(|t| t.creditor_id.is_some()),
                        with(|t| t.mandate_ref.is_some()),
                        with(|t| t.end_to_end_id.is_some()),
                        with(|t| t.remittance.is_some()),
                        with(|t| t.entry_info.is_some()),
                        with(|t| t.purpose_code.is_some()),
                    );
                }
            }
        }
    }
    // Paginated reports: opening balance on the first page, closing on the last. Check the
    // account as a whole (assumes the selection holds each account's pages exactly once).
    for (id, acc) in &accounts {
        let statements: Vec<_> = inputs
            .documents
            .iter()
            .filter_map(|d| d.result.as_ref().ok())
            .flatten()
            .filter(|s| &s.account_identifier == id)
            .collect();
        let sum: Money = statements.iter().flat_map(|s| &s.transactions).map(|t| t.amount).sum();
        let balances: Vec<_> = statements.iter().flat_map(|s| &s.balances).collect();
        let opening = balances.iter().filter(|b| b.kind == BalanceKind::Opening).min_by_key(|b| b.date);
        let closing = balances.iter().filter(|b| b.kind == BalanceKind::ClosingBooked).max_by_key(|b| b.date);
        let check = match (opening, closing) {
            (Some(o), Some(c)) if o.amount + sum == c.amount => "OK",
            (Some(_), Some(_)) => "MISMATCH",
            _ => "n/a",
        };
        let n: usize = statements.iter().map(|s| s.transactions.len()).sum();
        println!(
            "account #{acc}: {} statements, {n} transactions, whole-account balance check {check}",
            statements.len()
        );
    }
    println!("{} documents, {} distinct accounts", inputs.documents.len(), accounts.len());
}
