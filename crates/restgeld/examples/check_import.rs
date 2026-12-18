//! Runs the real import path (parse → store → transfer linking) on bank exports in an in-memory
//! database and prints ONLY counts. Safe for private data: no names, amounts, dates or texts.
//!
//! `cargo run -p restgeld --example check_import -- <xml-or-zip>...`
//!
//! Without files (or with `--db [<data-dir>]`) it reads an existing database instead, by default
//! the app's own, filled by files and by fetches, and compares the bookings of both sources. It
//! opens the database read-only and never migrates it; a database of another schema version is
//! refused.

use std::{collections::HashMap, path::Path};

use restgeld_core::{AccountKind, Transaction, TransactionData, detect::Party};
use restgeld_store::{ImportBatch, NewAccount, Passphrase, Store};

fn main() {
    let paths: Vec<String> = std::env::args().skip(1).collect();
    match paths.as_slice() {
        [flag, dir] if flag == "--db" => return check_database(Path::new(dir)),
        // No files: the app's own database, where the app looks for it (read-only).
        [] => return check_database(&default_data_dir()),
        [flag] if flag == "--db" => return check_database(&default_data_dir()),
        _ if paths.iter().any(|p| p.starts_with("--")) => {
            eprintln!("usage: check_import [--db [<data-dir>]]   or   check_import <xml-or-zip>...");
            std::process::exit(2);
        }
        _ => {}
    }
    let mut store = Store::open_in_memory().expect("in-memory store");
    for round in 1..=2 {
        let inputs = restgeld_camt::read_paths(&paths);
        let (mut read, mut new, mut dup) = (0, 0, 0);
        for doc in &inputs.documents {
            let Ok(statements) = &doc.result else {
                println!("round {round}: a document failed to parse");
                continue;
            };
            for st in statements {
                let account = if let Some(a) = store.account_by_identifier(&st.account_identifier).unwrap() {
                    a
                } else {
                    // Guess the kind like a user would: the account with few credits is the card.
                    let credits = st.transactions.iter().filter(|t| !t.amount.is_negative()).count();
                    let kind = if credits * 4 < st.transactions.len()
                        && st.transactions.iter().all(|t| t.counterparty_iban.is_none())
                    {
                        AccountKind::CreditCard
                    } else {
                        AccountKind::Checking
                    };
                    store
                        .create_account(&NewAccount {
                            identifier: st.account_identifier.clone(),
                            name: format!("{kind:?}"),
                            kind,
                            settlement_account: None,
                            // A statement without amounts names no currency; it adds nothing anyway.
                            currency: st.currency.unwrap_or_default(),
                        })
                        .unwrap()
                };
                let c = store
                    .import_batch(
                        account.id,
                        &ImportBatch {
                            file_name: &doc.file_name,
                            archive_name: doc.archive_name.as_deref(),
                            file_sha256: &doc.sha256,
                            created_at: st.created.as_deref(),
                            balances: &st.balances,
                            transactions: &st.transactions,
                            pending_skipped: st.skipped_pending,
                        },
                    )
                    .unwrap();
                read += c.read;
                new += c.new;
                dup += c.duplicate;
            }
        }
        println!("round {round}: {read} read, {new} new, {dup} duplicates");
    }
    let accounts = store.accounts().unwrap();
    let checking = accounts.iter().find(|a| a.kind == AccountKind::Checking).map(|a| a.id);
    for a in accounts.iter().filter(|a| a.kind == AccountKind::CreditCard) {
        store.set_settlement_account(a.id, checking).unwrap();
    }
    println!(
        "accounts: {} ({} card)",
        accounts.len(),
        accounts.iter().filter(|a| a.kind == AccountKind::CreditCard).count()
    );
    for a in &accounts {
        println!(
            "  {:?}: {} transactions, balance known: {}",
            a.kind,
            store.transaction_count(a.id).unwrap(),
            store.current_balance(a.id).unwrap().is_some()
        );
    }
    let cands = store.settlement_candidates().unwrap();
    println!("settlement candidates offered: {}", cands.len());
    if let Some(first) = cands.first() {
        store.confirm_settlement(first).unwrap();
        let linked = store.transactions(None).unwrap().iter().filter(|t| t.transfer_peer.is_some()).count() / 2;
        println!(
            "after confirming the first: {linked} settlement pairs linked, {} still offered",
            store.settlement_candidates().unwrap().len()
        );
    }
    analysis_counts(&store, &accounts);
}

/// The fields a booking can carry, by name.
type Field = (&'static str, fn(&TransactionData) -> Option<String>);

const FIELDS: [Field; 12] = [
    ("counterparty name", |d| d.counterparty_name.clone()),
    ("counterparty IBAN", |d| d.counterparty_iban.clone()),
    ("ultimate party", |d| d.ultimate_counterparty.clone()),
    ("creditor id", |d| d.creditor_id.clone()),
    ("mandate", |d| d.mandate_ref.clone()),
    ("end-to-end id", |d| d.end_to_end_id.clone()),
    ("bank reference", |d| d.bank_ref.clone()),
    ("remittance", |d| d.remittance.clone()),
    ("entry info", |d| d.entry_info.clone()),
    ("bank transaction code", |d| d.bank_tx_code.clone()),
    ("purpose code", |d| d.purpose_code.clone()),
    ("value date", |d| d.value_date.map(|d| d.to_string())),
];

/// `--db`: the bookings of an existing database by source (export files or bank fetch), which
/// fields each source fills, and how the bookings of both sources on the same day with the same
/// amount differ. Then the same analysis as for files. Counts only.
fn fail(message: &str) -> ! {
    eprintln!("check_import: {message}");
    std::process::exit(1)
}

/// The data directory the app uses: `RESTGELD_DATA_DIR`, else the platform's.
fn default_data_dir() -> std::path::PathBuf {
    use restgeld_store::paths::{DATA_DIR_ENV, resolve_data_dir};
    resolve_data_dir(None, std::env::var_os(DATA_DIR_ENV)).expect("a home directory for the default data directory")
}

fn check_database(dir: &Path) {
    println!("database: {}", dir.display());
    // Read-only and not migrated: the app's own database can be checked in place.
    let key = match Store::probe(dir) {
        Ok(restgeld_store::DbState::Encrypted) => Some(Passphrase::new(
            rpassword::prompt_password("database passphrase (not shown): ").expect("a passphrase"),
        )),
        Ok(restgeld_store::DbState::Plain) => None,
        Ok(restgeld_store::DbState::NoDatabase) => fail(&format!("no restgeld database in {}", dir.display())),
        Err(e) => fail(&e.to_string()),
    };
    let store = Store::open_read_only(dir, key).unwrap_or_else(|e| fail(&e.to_string()));
    let accounts = store.accounts().unwrap();
    let fetched = store.fetched_transactions().unwrap();
    for (n, account) in accounts.iter().enumerate() {
        let txs = store.transactions(Some(account.id)).unwrap();
        let (bank, files): (Vec<&Transaction>, Vec<&Transaction>) = txs.iter().partition(|t| fetched.contains(&t.id));
        let card = account.kind == AccountKind::CreditCard;
        println!(
            "account {} ({:?}): {} bookings, {} from files, {} from the bank",
            n + 1,
            account.kind,
            txs.len(),
            files.len(),
            bank.len()
        );
        // Detection judges a series as of the newest booking of its account.
        let today = chrono::Local::now().date_naive();
        if let Some(newest) = txs.iter().map(|t| t.data.booking_date).max() {
            println!(
                "  newest booking: {:+} days from today; {} bookings dated after today",
                (newest - today).num_days(),
                txs.iter().filter(|t| t.data.booking_date > today).count()
            );
        }
        println!("  fields filled, files | bank:");
        for (name, get) in FIELDS {
            let share =
                |set: &[&Transaction]| set.iter().filter(|t| get(&t.data).is_some()).count() * 100 / set.len().max(1);
            println!("    {name:<22} {:>3} % | {:>3} %", share(&files), share(&bank));
        }
        let kinds = |set: &[&Transaction]| {
            let mut counts = [0usize; 4];
            for t in set.iter().filter(|t| t.data.amount.cents() > 0) {
                counts[match restgeld_core::detect::key_for(t, card).map(|k| k.party) {
                    Some(Party::Mandate { .. }) => 0,
                    Some(Party::Iban { .. }) => 1,
                    Some(Party::Name(_)) => 2,
                    None => 3,
                }] += 1;
            }
            counts
        };
        let (f, b) = (kinds(&files), kinds(&bank));
        println!(
            "  credits keyed by mandate {} | {}, IBAN {} | {}, name {} | {}, nothing {} | {}",
            f[0], b[0], f[1], b[1], f[2], b[2], f[3], b[3]
        );
        compare_sources(&files, &bank, card);
    }
    analysis_counts(&store, &accounts);
}

/// The bank's bookings inside the period the files cover, and how those with a file booking of
/// the same day and amount differ from it: such pairs are one booking stored twice.
fn compare_sources(files: &[&Transaction], bank: &[&Transaction], card: bool) {
    let (Some(first), Some(last)) =
        (files.iter().map(|t| t.data.booking_date).min(), files.iter().map(|t| t.data.booking_date).max())
    else {
        return;
    };
    let inside: Vec<&&Transaction> = bank.iter().filter(|t| (first..=last).contains(&t.data.booking_date)).collect();
    let mut by_day: HashMap<(chrono::NaiveDate, i64), Vec<&Transaction>> = HashMap::new();
    for t in files {
        by_day.entry((t.data.booking_date, t.data.amount.cents())).or_default().push(t);
    }
    let pairs: Vec<(&Transaction, &Transaction)> = inside
        .iter()
        .filter_map(|b| by_day.get_mut(&(b.data.booking_date, b.data.amount.cents()))?.pop().map(|f| (f, **b)))
        .collect();
    println!(
        "  bank bookings inside the files' period: {}, of them {} with a file booking of the same day and amount",
        inside.len(),
        pairs.len()
    );
    if pairs.is_empty() {
        return;
    }
    let credits = pairs.iter().filter(|(f, _)| f.data.amount.cents() > 0).count();
    let other_key = pairs
        .iter()
        .filter(|(f, b)| restgeld_core::detect::key_for(f, card) != restgeld_core::detect::key_for(b, card))
        .count();
    println!("  those pairs: {credits} credits; {other_key} with another series key");
    println!("  fields that differ in those pairs (raw / still after spaces and case; one holds the other):");
    let plain = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    for (name, get) in FIELDS {
        let (mut raw, mut normalised, mut contained) = (0, 0, 0);
        for (f, b) in &pairs {
            let (x, y) = (get(&f.data), get(&b.data));
            if x == y {
                continue;
            }
            raw += 1;
            let (x, y) = (plain(x.as_deref().unwrap_or("")), plain(y.as_deref().unwrap_or("")));
            if x != y {
                normalised += 1;
                if !x.is_empty() && !y.is_empty() && (x.contains(&y) || y.contains(&x)) {
                    contained += 1;
                }
            }
        }
        if raw > 0 {
            println!("    {name:<22} {raw:>4} / {normalised:>4}; {contained:>4}");
        }
    }
}

/// Detection and forecast over the imported data: counts, confidences and timings only.
fn analysis_counts(store: &Store, accounts: &[restgeld_core::Account]) {
    use restgeld::analysis::{Analysis, AnalysisInput, ForecastPrefs, Section};
    // Like the app set to the currency of the first account: accounts in another one do not count.
    let currency = accounts.first().and_then(|a| restgeld_core::Currency::from_code(&a.currency)).unwrap_or_default();
    let ledger = restgeld::import::Ledger::load(store, currency).unwrap();
    let txs = ledger.transactions.clone();
    let today = chrono::Local::now().date_naive();
    let input = AnalysisInput::load(
        store,
        &ledger.accounts,
        &ledger.balances,
        &ledger.transactions,
        ForecastPrefs::default(),
        currency,
        today,
    )
    .unwrap();
    let started = std::time::Instant::now();
    let a = Analysis::compute(&input);
    let took = started.elapsed();
    let count = |s: Section| a.series.iter().filter(|x| x.section == s).count();
    println!(
        "series: {} (review {}, sure {}, ended {}), groups {}, certain {}, counting {}, compute {took:?}",
        a.series.len(),
        count(Section::Review),
        count(Section::Sure),
        count(Section::Ended),
        a.series.iter().filter(|s| s.is_group()).count(),
        a.series.iter().filter(|s| s.detected.certain).count(),
        a.series.iter().filter(|s| s.counts).count(),
    );
    let mut hist = [0usize; 5];
    for s in &a.series {
        hist[usize::from(s.detected.confidence.min(99) / 20)] += 1;
    }
    println!("confidence buckets 0-19/20-39/40-59/60-79/80-100: {hist:?}");
    let assigned = a.tx_series.len();
    println!("transactions in a series: {assigned} of {}", txs.len());
    // Series behind payment processors (merchant known): kind, rhythm, size, section. No names.
    for s in a.series.iter().filter(|s| {
        s.detected.members.iter().any(|id| {
            txs.iter().any(|t| {
                t.id == *id
                    && t.data.counterparty_name.as_deref().is_some_and(restgeld_core::detect::is_payment_processor)
            })
        })
    }) {
        let via = matches!(
            &s.detected.key.party,
            restgeld_core::detect::Party::Mandate { via: Some(_), .. }
                | restgeld_core::detect::Party::Iban { via: Some(_), .. }
        );
        // Bookings of the same counterparty outside this series, and the days of month (no names).
        let base = s.detected.key.base();
        let same: Vec<_> = txs
            .iter()
            .filter(|t| !t.is_transfer && restgeld_core::detect::key_for(t, false).is_some_and(|k| k == base))
            .collect();
        let days: Vec<_> = s
            .detected
            .members
            .iter()
            .filter_map(|id| txs.iter().find(|t| t.id == *id))
            .map(|t| t.data.booking_date.format("d%d").to_string())
            .collect();
        println!(
            "  processor series: {} {:?}, {} bookings, confidence {}, {:?}, merchant known {via}, part {}, {} other bookings of the counterparty, days of month {days:?}",
            if s.is_group() { "group" } else { "fixed" },
            s.detected.cadence,
            s.detected.members.len(),
            s.detected.confidence,
            s.section,
            s.detected.key.part.is_some(),
            same.len().saturating_sub(s.detected.members.len()),
        );
    }
    mixed_series(&a, &txs);
    // Every counting series' monthly amount as % of the average monthly debits of the last
    // 6 months (no names or euros), to spot a series that inflates the forecast.
    let six_months_debits: i64 = txs
        .iter()
        .filter(|t| !t.is_transfer && t.data.amount.is_negative() && (today - t.data.booking_date).num_days() <= 183)
        .map(|t| -t.data.amount.cents())
        .sum();
    let per_month_debits = (six_months_debits / 6).max(1);
    for s in a.series.iter().filter(|s| s.counts && s.amount.is_negative()) {
        let per_month = match s.detected.cadence {
            restgeld_core::detect::Cadence::Weekly => s.amount.cents() * 52 / 12,
            restgeld_core::detect::Cadence::Biweekly => s.amount.cents() * 26 / 12,
            restgeld_core::detect::Cadence::Monthly => s.amount.cents(),
            restgeld_core::detect::Cadence::Quarterly => s.amount.cents() / 3,
            restgeld_core::detect::Cadence::HalfYearly => s.amount.cents() / 6,
            restgeld_core::detect::Cadence::Yearly => s.amount.cents() / 12,
        };
        let group = match s.detected.kind {
            restgeld_core::detect::SeriesKind::Group { average, cautious, optimistic } => format!(
                " (avg {} %, cautious {} %, optimistic {} %)",
                -average.cents() * 100 / per_month_debits,
                -cautious.cents() * 100 / per_month_debits,
                -optimistic.cents() * 100 / per_month_debits
            ),
            restgeld_core::detect::SeriesKind::Fixed { .. } => String::new(),
        };
        println!(
            "  counting spending: {:?} {} bookings, {} % of monthly debits{group}",
            s.detected.cadence,
            s.detected.members.len(),
            -per_month * 100 / per_month_debits
        );
        if s.is_group() {
            let mut cents: Vec<i64> = s
                .detected
                .members
                .iter()
                .filter_map(|id| txs.iter().find(|t| t.id == *id).map(|t| -t.data.amount.cents()))
                .collect();
            cents.sort_unstable();
            let median = cents[cents.len() / 2].max(1);
            #[allow(clippy::cast_precision_loss)]
            let ratios: Vec<String> = cents.iter().map(|c| format!("x{:.1}", *c as f64 / median as f64)).collect();
            println!("    purchases / median purchase: {}", ratios.join(" "));
        }
    }
    if let Some(f) = &a.forecast {
        println!(
            "forecast: {} days, {} events in the next 30 days ({} settlements), stale {}, tight {}",
            f.days.len(),
            f.next_events.len(),
            f.next_events.iter().filter(|e| e.is_settlement()).count(),
            f.stale,
            f.tight.is_some()
        );
        // Plausibility as ratios only: monthly flows of the forecast vs. the past six months.
        let past_debits: i64 = txs
            .iter()
            .filter(|t| {
                !t.is_transfer && t.data.amount.is_negative() && (today - t.data.booking_date).num_days() <= 183
            })
            .map(|t| -t.data.amount.cents())
            .sum();
        let past_credits: i64 = txs
            .iter()
            .filter(|t| {
                !t.is_transfer && !t.data.amount.is_negative() && (today - t.data.booking_date).num_days() <= 183
            })
            .map(|t| t.data.amount.cents())
            .sum();
        let unassigned = a.unassigned.as_ref().map_or(0, |u| -u.per_month.expected.cents()) * 6;
        #[allow(clippy::cast_precision_loss)]
        let pct = |x: i64, of: i64| if of == 0 { 0.0 } else { x as f64 * 100.0 / of as f64 };
        println!("unassigned estimate x6 as % of past-6-month debits: {:.0} %", pct(unassigned, past_debits));
        println!("past-6-month credits as % of debits: {:.0} %", pct(past_credits, past_debits));
        let first = f.days.iter().find(|d| d.date == f.today).map_or(0, |d| d.total[0].cents());
        let after_6m = f.days.iter().find(|d| (d.date - f.today).num_days() == 182).map_or(0, |d| d.total[0].cents());
        let mut flows = (0i64, 0i64);
        for s in a.series.iter().filter(|s| s.counts) {
            let per_month = match s.detected.cadence {
                restgeld_core::detect::Cadence::Weekly => s.amount.cents() * 52 / 12,
                restgeld_core::detect::Cadence::Biweekly => s.amount.cents() * 26 / 12,
                restgeld_core::detect::Cadence::Monthly => s.amount.cents(),
                restgeld_core::detect::Cadence::Quarterly => s.amount.cents() / 3,
                restgeld_core::detect::Cadence::HalfYearly => s.amount.cents() / 6,
                restgeld_core::detect::Cadence::Yearly => s.amount.cents() / 12,
            };
            if per_month < 0 { flows.1 -= per_month } else { flows.0 += per_month }
        }
        println!(
            "series per month: income as % of past monthly credits {:.0} %, spending as % of past monthly debits {:.0} %",
            pct(flows.0 * 6, past_credits),
            pct(flows.1 * 6, past_debits)
        );
        println!(
            "expected total change over the next 6 months as % of past-6-month debits: {:+.0} %",
            pct(after_6m - first, past_debits)
        );
        let largest = credit_shapes(&txs, &ledger.accounts, past_credits);
        detection_of(&a, &input, &largest);
    }
}

/// What detection made of the largest credit source (usually the salary): the series that hold
/// its bookings, their state and the user's decision on them, and how many hold none. No amounts
/// or names.
fn detection_of(
    a: &restgeld::analysis::Analysis,
    input: &restgeld::analysis::AnalysisInput,
    source: &[restgeld_core::TransactionId],
) {
    use std::collections::HashSet;
    let ids: HashSet<_> = source.iter().copied().collect();
    let excluded = ids.iter().filter(|id| input.overrides.excluded.contains(id)).count();
    println!(
        "largest credit source in detection: {} bookings, {excluded} excluded by the user, {} planned entries in the database",
        ids.len(),
        input.planned.len()
    );
    let mut placed = HashSet::new();
    for s in &a.series {
        let d = &s.detected;
        let members = d.members.iter().filter(|id| ids.contains(id)).count();
        let outliers = d.outliers.iter().filter(|id| ids.contains(id)).count();
        if members + outliers == 0 {
            continue;
        }
        placed.extend(d.members.iter().chain(&d.outliers).filter(|id| ids.contains(id)).copied());
        println!(
            "  series: {} {:?}, {} members ({members} of the source), {outliers} outliers of the source, part {}, \
             confidence {}, certain {}, ended {}, section {:?}, counts {}, decision {:?}, manual {}",
            if s.is_group() { "group" } else { "fixed" },
            d.cadence,
            d.members.len(),
            d.key.part.is_some(),
            d.confidence,
            d.certain,
            d.ended,
            s.section,
            s.counts,
            s.decision.decision,
            s.manual,
        );
    }
    println!("  bookings of the source in no series: {}", ids.len() - placed.len());

    // Detection on the source's bookings alone, over its whole history and over the last months
    // only, to tell a cause in the bookings from one in the rest of the data.
    let own: Vec<restgeld_core::Transaction> =
        input.transactions.iter().filter(|t| ids.contains(&t.id)).cloned().collect();
    let Some(account) = own.first().map(|t| t.account_id) else { return };
    let Some(data_date) =
        input.transactions.iter().filter(|t| t.account_id == account).map(|t| t.data.booking_date).max()
    else {
        return;
    };
    for months in [None, Some(18), Some(12), Some(6)] {
        let from = months.and_then(|m| data_date.checked_sub_months(chrono::Months::new(m)));
        let window: Vec<_> =
            own.iter().filter(|t| from.is_none_or(|from| t.data.booking_date >= from)).cloned().collect();
        let found = restgeld_core::detect::detect(&window, &restgeld_core::detect::DetectOptions::default(), data_date);
        let label = months.map_or_else(|| "all months".to_owned(), |m| format!("last {m} months"));
        let described: Vec<String> = found
            .iter()
            .map(|d| {
                format!(
                    "{} {:?} {} members {} outliers, part {}, confidence {}, ended {}",
                    if matches!(d.kind, restgeld_core::detect::SeriesKind::Group { .. }) { "group" } else { "fixed" },
                    d.cadence,
                    d.members.len(),
                    d.outliers.len(),
                    d.key.part.is_some(),
                    d.confidence,
                    d.ended
                )
            })
            .collect();
        let described = if described.is_empty() { "no series".to_owned() } else { described.join("; ") };
        println!("  alone, {label} ({} bookings): {described}", window.len());
    }
}

/// Masks a text: letters become `a`/`A`, digits `9`; spaces and punctuation stay. A few known
/// payment-processor phrases stay readable, so their position in the text shows.
/// Series whose bookings name two or more counterparties: what their key is made of and which
/// fields the bookings share, to find an IBAN, creditor or name that bundles different shops
/// (a card clearing account). Counts and kinds only, no names, IBANs or texts.
fn mixed_series(a: &restgeld::analysis::Analysis, txs: &[Transaction]) {
    use std::collections::HashSet;

    use restgeld_core::detect::{is_payment_processor, normalise_name, remittance_merchant};

    fn distinct<'t>(
        members: &[&'t Transaction],
        field: impl Fn(&'t TransactionData) -> Option<&'t str>,
    ) -> (usize, usize) {
        let values: Vec<&str> =
            members.iter().filter_map(|t| field(&t.data)).map(str::trim).filter(|s| !s.is_empty()).collect();
        let missing = members.len() - values.len();
        (values.into_iter().collect::<HashSet<_>>().len(), missing)
    }

    for s in &a.series {
        let members: Vec<&Transaction> =
            s.detected.members.iter().filter_map(|id| txs.iter().find(|t| t.id == *id)).collect();
        let names: HashSet<String> =
            members.iter().filter_map(|t| t.data.counterparty_name.as_deref()).map(normalise_name).collect();
        // The name the app shows: the ultimate party, else the counterparty, else the merchant
        // of the remittance text.
        let shown: HashSet<String> = members
            .iter()
            .filter_map(|t| {
                [t.data.ultimate_counterparty.as_deref(), t.data.counterparty_name.as_deref()]
                    .into_iter()
                    .flatten()
                    .chain(t.data.remittance.as_deref().map(remittance_merchant))
                    .map(normalise_name)
                    .find(|n| !n.is_empty())
            })
            .collect();
        if names.len() < 2 && shown.len() < 2 && !s.is_group() {
            continue;
        }
        let no_name = members.iter().filter(|t| t.data.counterparty_name.as_deref().is_none_or(str::is_empty)).count();
        let merchants: HashSet<String> = members
            .iter()
            .filter_map(|t| t.data.remittance.as_deref())
            .map(|r| normalise_name(remittance_merchant(r)))
            .collect();
        let key = match &s.detected.key.party {
            Party::Mandate { mandate_ref, via, .. } => format!(
                "mandate (reference {}, merchant via {})",
                if mandate_ref.is_empty() { "dropped as single-use" } else { "kept" },
                via.is_some()
            ),
            Party::Iban { via, .. } => format!("IBAN (merchant via {})", via.is_some()),
            Party::Name(_) => "name".to_owned(),
        };
        let (ibans, no_iban) = distinct(&members, |d| d.counterparty_iban.as_deref());
        let (creditors, no_creditor) = distinct(&members, |d| d.creditor_id.as_deref());
        let (mandates, no_mandate) = distinct(&members, |d| d.mandate_ref.as_deref());
        let (ultimates, _) = distinct(&members, |d| d.ultimate_counterparty.as_deref());
        let slashes = members.iter().filter(|t| t.data.remittance.as_deref().is_some_and(|r| r.contains("//"))).count();
        let processors =
            members.iter().filter(|t| t.data.counterparty_name.as_deref().is_some_and(is_payment_processor)).count();
        println!(
            "  mixed series: {} {:?}, {} bookings, {:?}, counts {}, key {key}, shown names {}, counterparty names {} (missing {no_name}), remittance merchants {}, IBANs {ibans} (missing {no_iban}), creditor IDs {creditors} (missing {no_creditor}), mandates {mandates} (missing {no_mandate}), ultimate parties {ultimates}, '//' in remittance {slashes}, processor names {processors}",
            if s.is_group() { "group" } else { "fixed" },
            s.detected.cadence,
            members.len(),
            s.section,
            s.counts,
            shown.len(),
            names.len(),
            merchants.len(),
        );
    }
}

fn mask(text: &str) -> String {
    const KEEP: [&str; 8] =
        ["Ihr Einkauf bei", "Ihre Bestellung bei", "Einkauf bei", "Bestellung bei", "PP.", ".PP", "Klarna", "PayPal"];
    let mut out = String::new();
    let mut rest = text;
    'outer: while let Some(c) = rest.chars().next() {
        for k in KEEP {
            if rest.starts_with(k) {
                out.push_str(k);
                rest = &rest[k.len()..];
                continue 'outer;
            }
        }
        out.push(if c.is_ascii_digit() {
            '9'
        } else if c.is_alphabetic() {
            if c.is_uppercase() { 'A' } else { 'a' }
        } else {
            c
        });
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// Debits of payment processors (`PayPal`, Klarna, ...): counts, which fields are filled, and the
/// masked structure of a few remittance texts.
fn processor_shapes(txs: &[restgeld_core::Transaction]) {
    for name in ["paypal", "klarna", "amazon payments", "stripe", "adyen", "mollie", "sofort", "unzer"] {
        let matches: Vec<_> = txs
            .iter()
            .filter(|t| t.data.amount.is_negative())
            .filter(|t| t.data.counterparty_name.as_deref().is_some_and(|n| n.to_lowercase().contains(name)))
            .collect();
        if matches.is_empty() {
            continue;
        }
        let count = |f: &dyn Fn(&restgeld_core::Transaction) -> bool| matches.iter().filter(|t| f(t)).count();
        let mut mandates: Vec<_> = matches.iter().filter_map(|t| t.data.mandate_ref.as_deref()).collect();
        mandates.sort_unstable();
        mandates.dedup();
        println!(
            "processor {name:?}: {} debits, ultimate creditor {}, creditor id {}, {} distinct mandates, \"Einkauf bei\" {}, \"Bestellung bei\" {}",
            matches.len(),
            count(&|t| t.data.ultimate_counterparty.is_some()),
            count(&|t| t.data.creditor_id.is_some()),
            mandates.len(),
            count(&|t| t.data.remittance.as_deref().is_some_and(|r| r.contains("Einkauf bei"))),
            count(&|t| t.data.remittance.as_deref().is_some_and(|r| r.contains("Bestellung bei"))),
        );
        let mut shapes: Vec<String> = matches.iter().filter_map(|t| t.data.remittance.as_deref()).map(mask).collect();
        shapes.sort_unstable();
        shapes.dedup_by(|a, b| {
            a.replace('a', "").len() == b.replace('a', "").len() && a[..a.len().min(12)] == b[..b.len().min(12)]
        });
        for s in shapes.iter().take(6) {
            println!("    {s}");
        }
    }
}

/// Supermarket debits of the chains listed in the code: which keys they fall into, how often they
/// occur and whether detection keeps them. Names masked except the chain word.
fn habit_shapes(txs: &[restgeld_core::Transaction], accounts: &[restgeld_core::Account]) {
    use std::collections::BTreeMap;

    use chrono::{Datelike, Months};
    use restgeld_core::detect::{DetectOptions, Party, detect, key_for};
    let card: Vec<_> = accounts.iter().filter(|a| a.kind == AccountKind::CreditCard).map(|a| a.id).collect();
    let data_date = txs.iter().map(|t| t.data.booking_date).max().unwrap_or_default();
    let options = DetectOptions { card_accounts: card.iter().copied().collect(), ..DetectOptions::default() };
    let detected = detect(txs, &options, data_date);
    for chain in ["edeka", "netto"] {
        let hits: Vec<_> = txs
            .iter()
            .filter(|t| t.data.amount.is_negative() && !t.is_transfer)
            .filter(|t| {
                [&t.data.counterparty_name, &t.data.remittance, &t.data.ultimate_counterparty]
                    .iter()
                    .any(|f| f.as_deref().is_some_and(|s| s.to_lowercase().contains(chain)))
            })
            .collect();
        let mut by_key: BTreeMap<String, Vec<&restgeld_core::Transaction>> = BTreeMap::new();
        for t in &hits {
            let k = key_for(t, card.contains(&t.account_id));
            let label = match &k {
                Some(k) => {
                    let (kind, name) = match &k.party {
                        Party::Mandate { via, .. } => ("mandate", via.clone().unwrap_or_default()),
                        Party::Iban { via, .. } => ("iban", via.clone().unwrap_or_default()),
                        Party::Name(n) => ("name", n.clone()),
                    };
                    let masked: String = name
                        .split(' ')
                        .map(|w| if w.contains(chain) { w.to_owned() } else { mask(w) })
                        .collect::<Vec<_>>()
                        .join(" ");
                    format!("{kind} \"{masked}\"")
                }
                None => "no key".into(),
            };
            by_key.entry(label).or_default().push(t);
        }
        println!("{chain}: {} debits in {} keys", hits.len(), by_key.len());
        let per_month: Vec<usize> = (0..12u32)
            .rev()
            .map(|k| {
                let end = data_date - Months::new(k);
                let start = data_date - Months::new(k + 1);
                hits.iter().filter(|t| t.data.booking_date > start && t.data.booking_date <= end).count()
            })
            .collect();
        println!("  purchases per rolling month, oldest first (last 12): {per_month:?}");
        let distinct = |f: &dyn Fn(&restgeld_core::Transaction) -> Option<String>| {
            let mut v: Vec<String> = hits.iter().filter_map(|t| f(t)).collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        let masked_name = |s: &str| {
            restgeld_core::detect::normalise_name(s)
                .split(' ')
                .map(|w| if w.contains(chain) { w.to_owned() } else { mask(w) })
                .collect::<Vec<_>>()
                .join(" ")
        };
        println!(
            "  creditor ids {}, mandates {}, counterparty names {:?}, ultimate names {:?}",
            distinct(&|t| t.data.creditor_id.clone()).len(),
            distinct(&|t| t.data.mandate_ref.clone()).len(),
            distinct(&|t| t.data.counterparty_name.as_deref().map(masked_name)),
            distinct(&|t| t.data.ultimate_counterparty.as_deref().map(masked_name)),
        );
        for (label, v) in &by_key {
            let recent = v.iter().filter(|t| (data_date - t.data.booking_date).num_days() < 90).count();
            let months_with: usize = (0..3)
                .filter(|&k| {
                    let end = data_date - Months::new(k);
                    let start = data_date - Months::new(k + 1);
                    v.iter().any(|t| t.data.booking_date > start && t.data.booking_date <= end)
                })
                .count();
            let on_card = v.iter().filter(|t| card.contains(&t.account_id)).count();
            let mut months: Vec<_> =
                v.iter().map(|t| (t.data.booking_date.year(), t.data.booking_date.month())).collect();
            months.sort_unstable();
            months.dedup();
            let in_series = v.iter().filter(|t| detected.iter().any(|s| s.members.contains(&t.id))).count();
            println!(
                "  {label}: {} debits ({on_card} on card) over {} months, {recent} in last 90 days, {months_with}/3 recent months, {in_series} in a series",
                v.len(),
                months.len(),
            );
        }
    }
}

/// Keys with several debits in most months (one merchant, several subscriptions: creators on one
/// platform, app stores): how the amounts cluster (±5 %), each cluster's days of month, and what
/// detection made of them. No names or euros; only a known platform's name is shown.
fn split_shapes(txs: &[restgeld_core::Transaction], accounts: &[restgeld_core::Account]) {
    const PLATFORMS: [&str; 8] = ["patreon", "steady", "ko-fi", "substack", "apple", "google", "steam", "spotify"];
    use std::collections::{BTreeMap, BTreeSet};

    use chrono::Datelike;
    use restgeld_core::detect::{DetectOptions, SeriesKind, detect, key_for};
    let card: Vec<_> = accounts.iter().filter(|a| a.kind == AccountKind::CreditCard).map(|a| a.id).collect();
    let data_date = txs.iter().map(|t| t.data.booking_date).max().unwrap_or_default();
    let options = DetectOptions { card_accounts: card.iter().copied().collect(), ..DetectOptions::default() };
    let detected = detect(txs, &options, data_date);
    let mut by_key: BTreeMap<String, Vec<&restgeld_core::Transaction>> = BTreeMap::new();
    for t in txs.iter().filter(|t| t.data.amount.is_negative() && !t.is_transfer) {
        if let Some(k) = key_for(t, card.contains(&t.account_id)) {
            by_key.entry(restgeld_store::series::key_to_text(&k)).or_default().push(t);
        }
    }
    println!("keys with 2+ debits in at least half of their months (several subscriptions?):");
    for (key, v) in &by_key {
        let mut per_month: BTreeMap<(i32, u32), usize> = BTreeMap::new();
        for t in v {
            *per_month.entry((t.data.booking_date.year(), t.data.booking_date.month())).or_default() += 1;
        }
        let multi = per_month.values().filter(|&&n| n >= 2).count();
        if per_month.len() < 3 || multi * 2 < per_month.len() {
            continue;
        }
        let platform = PLATFORMS.iter().find(|p| {
            key.to_lowercase().contains(*p)
                || v.iter().any(|t| {
                    [&t.data.counterparty_name, &t.data.remittance, &t.data.ultimate_counterparty]
                        .iter()
                        .any(|f| f.as_deref().is_some_and(|s| s.to_lowercase().contains(*p)))
                })
        });
        // Greedy amount clusters: sorted by amount, a new cluster when > 5 % above the cluster start.
        let mut cents: Vec<(i64, &restgeld_core::Transaction)> =
            v.iter().map(|t| (-t.data.amount.cents(), *t)).collect();
        cents.sort_by_key(|&(c, _)| c);
        let mut clusters: Vec<Vec<&restgeld_core::Transaction>> = Vec::new();
        let mut start = i64::MIN;
        for (c, t) in cents {
            if clusters.is_empty() || c * 100 > start * 105 {
                clusters.push(Vec::new());
                start = c;
            }
            clusters.last_mut().unwrap().push(t);
        }
        let series_of = |t: &restgeld_core::Transaction| {
            detected.iter().find(|s| s.members.contains(&t.id)).map(|s| match s.kind {
                SeriesKind::Fixed { .. } => format!("fixed {:?}", s.cadence),
                SeriesKind::Group { .. } => format!("group {:?}", s.cadence),
            })
        };
        let kinds: BTreeSet<String> = v.iter().filter_map(|t| series_of(t)).collect();
        println!(
            "  key{}: {} debits over {} months ({multi} with 2+), {} amount clusters, in a series: {} ({kinds:?})",
            platform.map_or_default(|p| format!(" [{p}]")),
            v.len(),
            per_month.len(),
            clusters.len(),
            v.iter().filter(|t| series_of(t).is_some()).count(),
        );
        for c in clusters.iter().filter(|c| c.len() >= 3) {
            let mut months: Vec<_> =
                c.iter().map(|t| (t.data.booking_date.year(), t.data.booking_date.month())).collect();
            months.sort_unstable();
            let n_months = {
                let mut m = months.clone();
                m.dedup();
                m.len()
            };
            let mut days: Vec<u32> = c.iter().map(|t| t.data.booking_date.day()).collect();
            days.sort_unstable();
            println!(
                "    cluster: {} debits in {n_months} months, days of month {days:?}, in a series {}",
                c.len(),
                c.iter().filter(|t| series_of(t).is_some()).count()
            );
        }
    }
}

/// Debits of one counterparty that come rarely (median gap of 60 days or more): gaps in days,
/// amounts relative to their median, key kind and whether detection finds them. Names masked
/// except a few category words.
fn sparse_shapes(txs: &[restgeld_core::Transaction], accounts: &[restgeld_core::Account]) {
    use std::collections::BTreeMap;

    use restgeld_core::detect::{DetectOptions, Party, detect, key_for};
    const READABLE: [&str; 10] =
        ["rundfunk", "beitragsservice", "ard", "zdf", "versicherung", "kfz", "steuer", "finanzamt", "kirche", "verein"];
    let card: Vec<_> = accounts.iter().filter(|a| a.kind == AccountKind::CreditCard).map(|a| a.id).collect();
    let data_date = txs.iter().map(|t| t.data.booking_date).max().unwrap_or_default();
    let options = DetectOptions { card_accounts: card.iter().copied().collect(), ..DetectOptions::default() };
    let detected = detect(txs, &options, data_date);
    let mut by_key: BTreeMap<String, Vec<&restgeld_core::Transaction>> = BTreeMap::new();
    for t in txs.iter().filter(|t| t.data.amount.is_negative() && !t.is_transfer) {
        let Some(k) = key_for(t, card.contains(&t.account_id)) else { continue };
        let kind = match k.party {
            Party::Mandate { .. } => "mandate",
            Party::Iban { .. } => "iban",
            Party::Name(_) => "name",
        };
        let name = restgeld_core::detect::normalise_name(t.data.counterparty_name.as_deref().unwrap_or_default());
        let readable: String = name
            .split(' ')
            .map(|w| if READABLE.iter().any(|r| w.contains(r)) { w.to_owned() } else { mask(w) })
            .collect::<Vec<_>>()
            .join(" ");
        by_key.entry(format!("{kind} {readable} #{:x}", fxhash(&format!("{k:?}")) % 4096)).or_default().push(t);
    }
    println!("rare debit sources (median gap >= 60 days):");
    for (label, mut v) in by_key {
        if v.len() < 2 {
            continue;
        }
        v.sort_by_key(|t| t.data.booking_date);
        let mut gaps: Vec<i64> =
            v.windows(2).map(|w| (w[1].data.booking_date - w[0].data.booking_date).num_days()).collect();
        let mut sorted = gaps.clone();
        sorted.sort_unstable();
        if sorted[sorted.len() / 2] < 60 {
            continue;
        }
        let mut cents: Vec<i64> = v.iter().map(|t| -t.data.amount.cents()).collect();
        let mut sorted_c = cents.clone();
        sorted_c.sort_unstable();
        let median = sorted_c[sorted_c.len() / 2].max(1);
        #[allow(clippy::cast_precision_loss)]
        let ratios: Vec<String> = cents.drain(..).map(|c| format!("x{:.2}", c as f64 / median as f64)).collect();
        let found = v.iter().filter(|t| detected.iter().any(|s| s.members.contains(&t.id))).count();
        let since_last = (data_date - v.last().map_or(data_date, |t| t.data.booking_date)).num_days();
        gaps.truncate(8);
        println!(
            "  {label}: {} debits, gaps {gaps:?} days, amounts {}, last {since_last} days before data date, {found} in a series",
            v.len(),
            ratios.join(" ")
        );
    }
}

/// Small stable hash to tell keys apart in the output without showing them.
fn fxhash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// Credits grouped by series key, anonymised: share of credits, count, distinct months, spread of
/// the day of month, amount spread, key kind, and whether detection kept it. Returns the bookings
/// of the largest source.
fn credit_shapes(
    txs: &[restgeld_core::Transaction],
    accounts: &[restgeld_core::Account],
    total: i64,
) -> Vec<restgeld_core::TransactionId> {
    use std::collections::HashMap;

    use chrono::Datelike;
    use restgeld_core::detect::{Party, key_for};
    let card: Vec<_> = accounts.iter().filter(|a| a.kind == AccountKind::CreditCard).map(|a| a.id).collect();
    let mut by_key: HashMap<_, Vec<&restgeld_core::Transaction>> = HashMap::new();
    let mut no_key = 0;
    for t in txs.iter().filter(|t| !t.is_transfer && !t.data.amount.is_negative()) {
        match key_for(t, card.contains(&t.account_id)) {
            Some(k) => by_key.entry(k).or_default().push(t),
            None => no_key += 1,
        }
    }
    let mut rows: Vec<_> = by_key.into_iter().collect();
    rows.sort_by_key(|(_, v)| -v.iter().map(|t| t.data.amount.cents()).sum::<i64>());
    println!("credit keys: {} (+{no_key} credits without key); top 6 by sum:", rows.len());
    for (k, v) in rows.iter().take(6) {
        let sum: i64 = v.iter().map(|t| t.data.amount.cents()).sum();
        let mut months: Vec<_> = v.iter().map(|t| (t.data.booking_date.year(), t.data.booking_date.month())).collect();
        months.sort_unstable();
        months.dedup();
        let days: Vec<u32> = v.iter().map(|t| t.data.booking_date.day()).collect();
        #[allow(clippy::cast_precision_loss)]
        let amounts: Vec<f64> = v.iter().map(|t| t.data.amount.cents() as f64).collect();
        #[allow(clippy::cast_precision_loss)]
        let mean = amounts.iter().sum::<f64>() / amounts.len() as f64;
        #[allow(clippy::cast_precision_loss)]
        let cv = (amounts.iter().map(|a| (a - mean).powi(2)).sum::<f64>() / amounts.len() as f64).sqrt() / mean;
        let kind = match k.party {
            Party::Mandate { .. } => "mandate",
            Party::Iban { .. } => "iban",
            Party::Name(_) => "name",
        };
        #[allow(clippy::cast_precision_loss)]
        let share = sum as f64 * 100.0 / total.max(1) as f64;
        println!(
            "  {share:>4.0} % of 6m credits, n={:>2}, months={:>2}, days {:?}..{:?}, amount cv {cv:.2}, key {kind}",
            v.len(),
            months.len(),
            days.iter().min(),
            days.iter().max(),
        );
    }
    processor_shapes(txs);
    habit_shapes(txs, accounts);
    sparse_shapes(txs, accounts);
    split_shapes(txs, accounts);
    // Shape of the largest credit source only: months counted from its first booking, day of
    // month and amount relative to its median (no euros, names or texts).
    if let Some((_, v)) = rows.first() {
        let mut v = v.clone();
        v.sort_by_key(|t| t.data.booking_date);
        let mut cents: Vec<i64> = v.iter().map(|t| t.data.amount.cents()).collect();
        cents.sort_unstable();
        let median = cents[cents.len() / 2].max(1);
        let first = v[0].data.booking_date;
        println!("largest credit source, oldest first (month offset, day, amount / median, weekday):");
        for t in &v {
            let d = t.data.booking_date;
            let offset = (d.year() - first.year()) * 12 + i32::try_from(d.month()).unwrap_or(0)
                - i32::try_from(first.month()).unwrap_or(0);
            #[allow(clippy::cast_precision_loss)]
            let ratio = t.data.amount.cents() as f64 / median as f64;
            println!("  m+{offset:<2} day {:>2}  x{ratio:.4}  {:?}", d.day(), d.weekday());
        }
    }
    rows.first().map_or_else(Vec::new, |(_, v)| v.iter().map(|t| t.id).collect())
}
