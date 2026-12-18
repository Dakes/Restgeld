//! Demo data (`restgeld --demo`, screen tests): 14 months of a made-up household on a checking
//! account and a credit card settled from it, in euros, matching the mockup story. Deterministic
//! for a given `today`. Bank, names and IBANs are invented (bank code 12345678).
//!
//! Series in it: salary (raise 4 months ago), rent, Stadtwerke, o2, Sportverein (quarterly),
//! Spotify on the card, a weekly supermarket group on the card, fuel on the card, a gym membership
//! that ended, monthly card settlements, plus scattered one-off spending. Planned entries: a
//! Nebenkosten range, a holiday and a yearly insurance.

use chrono::{Datelike, Days, Months, NaiveDate, Weekday};
use restgeld_core::{
    AccountId, AccountKind, Balance, BalanceKind, Currency, Money, TransactionData,
    forecast::{Cadence, PlannedEntry, PlannedId, PlannedKind, PlannedStatus},
};
use restgeld_fints::{BankAccount, BankError, Fetched, Format, Method, Picture};
use restgeld_store::{ImportBatch, NewAccount, Store, StoreError};

use crate::{
    banking::scripted::{ApprovalScript, Script, ScriptedAccount, ScriptedService},
    i18n::Language,
};

pub const GIRO_IBAN: &str = "DE92123456781234567800";
pub const CARD_ID: &str = "DE65123456781234567801";
/// Counterparty on every card entry and on the settlement debit: some banks' card exports name
/// the card itself and put the merchant into the remittance text.
const CARD_PARTY: &str = "Musterbank Kreditkarte";

/// Small deterministic generator (no extra dependency).
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }

    /// `lo..=hi` cents.
    fn cents(&mut self, lo: i64, hi: i64) -> i64 {
        lo + i64::try_from(self.next() % u64::try_from(hi - lo + 1).unwrap_or(1)).unwrap_or(0)
    }
}

fn tx(date: NaiveDate, cents: i64, party: &str, remittance: &str) -> TransactionData {
    TransactionData {
        booking_date: date,
        value_date: Some(date),
        amount: Money::from_cents(cents),
        currency: "EUR".into(),
        counterparty_name: Some(party.into()),
        remittance: Some(remittance.into()),
        entry_info: Some(if cents < 0 { "Lastschrift" } else { "Gutschrift" }.into()),
        ..TransactionData::default()
    }
}

fn with_iban(mut t: TransactionData, iban: &str) -> TransactionData {
    t.counterparty_iban = Some(iban.into());
    t.entry_info = Some(if t.amount.is_negative() { "Dauerauftrag" } else { "Lohn, Gehalt, Rente" }.into());
    t
}

fn with_mandate(mut t: TransactionData, creditor: &str, mandate: &str) -> TransactionData {
    t.creditor_id = Some(creditor.into());
    t.mandate_ref = Some(mandate.into());
    t.entry_info = Some("SEPA-Basislastschrift".into());
    t
}

/// A card entry: constant party, merchant in the remittance text.
fn card(date: NaiveDate, cents: i64, merchant: &str) -> TransactionData {
    let mut t = tx(date, cents, CARD_PARTY, &format!("{merchant}//Kartenzahlung"));
    t.entry_info = Some("Kartenumsatz".into());
    t
}

/// Weekend days move to the previous Friday (salary) or next Monday (debits).
fn bank_day(d: NaiveDate, earlier: bool) -> NaiveDate {
    match (d.weekday(), earlier) {
        (Weekday::Sat, true) => d - Days::new(1),
        (Weekday::Sun, true) => d - Days::new(2),
        (Weekday::Sat, false) => d + Days::new(2),
        (Weekday::Sun, false) => d + Days::new(1),
        _ => d,
    }
}

fn day_in(month: NaiveDate, day: u32) -> NaiveDate {
    let last = (month + Months::new(1)).pred_opt().expect("valid date").day();
    month.with_day(day.min(last)).expect("valid day")
}

/// What the user would have typed (account names, planned entries) in one language. Bank data
/// (counterparties, remittance texts) stays German, as in the exports of a German bank.
struct Words {
    giro: &'static str,
    card: &'static str,
    utilities: &'static str,
    utilities_note: &'static str,
    holiday: &'static str,
    car_insurance: &'static str,
}

const DE: Words = Words {
    giro: "Girokonto",
    card: "Kreditkarte",
    utilities: "Nebenkosten-Nachzahlung",
    utilities_note: "Abrechnung 2026, Betrag noch offen",
    holiday: "Urlaub",
    car_insurance: "Kfz-Versicherung",
};

const EN: Words = Words {
    giro: "Checking",
    card: "Credit card",
    utilities: "Utilities back payment",
    utilities_note: "2026 statement, amount not known yet",
    holiday: "Holiday",
    car_insurance: "Car insurance",
};

/// [`seed_in`] German.
pub fn seed(store: &mut Store, today: NaiveDate) -> Result<(AccountId, AccountId), StoreError> {
    seed_in(store, today, Language::De)
}

/// Fills an empty store and returns (checking account, credit card). The newest booking is two days
/// before `today`.
pub fn seed_in(store: &mut Store, today: NaiveDate, language: Language) -> Result<(AccountId, AccountId), StoreError> {
    let words = match language {
        Language::De => &DE,
        Language::En => &EN,
    };
    let giro = store
        .create_account(&NewAccount {
            identifier: GIRO_IBAN.into(),
            name: words.giro.into(),
            kind: AccountKind::Checking,
            settlement_account: None,
            currency: Currency::EUR,
        })?
        .id;
    let card_acc = store
        .create_account(&NewAccount {
            identifier: CARD_ID.into(),
            name: words.card.into(),
            kind: AccountKind::CreditCard,
            settlement_account: Some(giro),
            currency: Currency::EUR,
        })?
        .id;

    let end = today - Days::new(2);
    let first_month = (today.with_day(1).expect("day 1") - Months::new(14)).with_day(1).expect("day 1");
    let mut rng = Lcg(u64::try_from(today.num_days_from_ce()).unwrap_or(7));
    let (mut g, mut c): (Vec<TransactionData>, Vec<TransactionData>) = (vec![], vec![]);
    let mut card_month_total = 0i64;

    let mut month = first_month;
    let mut index = 0u32;
    while month <= end {
        let months_left = (end.year() - month.year()) * 12 + i32::try_from(end.month()).unwrap_or(1)
            - i32::try_from(month.month()).unwrap_or(1);
        let push_g = |g: &mut Vec<TransactionData>, t: TransactionData| {
            if t.booking_date <= end && t.booking_date >= first_month {
                g.push(t);
            }
        };

        // Card settlement of last month's card spending on the 2nd.
        if card_month_total != 0 {
            let d = bank_day(day_in(month, 2), false);
            push_g(&mut g, tx(d, -card_month_total, CARD_PARTY, "Abrechnung Kreditkarte"));
            let mut credit = tx(d, card_month_total, CARD_PARTY, "Ausgleich Abrechnung");
            credit.entry_info = Some("Ausgleich".into());
            if d <= end {
                c.push(credit);
            }
            card_month_total = 0;
        }

        let salary = if months_left < 4 { 362_000 } else { 345_000 };
        let s = with_iban(
            tx(bank_day(day_in(month, 28), true), salary, "Muster Software GmbH", "Gehalt"),
            "DE89370400440532013000",
        );
        push_g(&mut g, s);
        push_g(
            &mut g,
            with_iban(
                tx(day_in(month, 1), -115_000, "Hausverwaltung Berger", "Miete Wohnung 3 OG"),
                "DE12500105170648489890",
            ),
        );
        // A savings plan into a depot elsewhere: what the household already invests.
        push_g(
            &mut g,
            with_iban(
                tx(bank_day(day_in(month, 3), false), -120_000, "Musterbank Depot", "Sparplan ETF"),
                "DE44100100100123456789",
            ),
        );
        push_g(
            &mut g,
            with_mandate(
                tx(bank_day(day_in(month, 15), false), -8_500, "Stadtwerke Musterstadt GmbH", "Abschlag Strom/Gas"),
                "DE98ZZZ09999999999",
                "SW-4711",
            ),
        );
        push_g(
            &mut g,
            with_mandate(
                tx(bank_day(day_in(month, 20), false), -2_999, "Telefonica Germany GmbH & Co. OHG", "o2 Mobilfunk"),
                "DE11ZZZ00000012345",
                "O2-88123",
            ),
        );
        if index.is_multiple_of(3) {
            push_g(
                &mut g,
                with_mandate(
                    tx(bank_day(day_in(month, 3), false), -4_500, "TSV Musterstadt e.V.", "Beitrag Quartal"),
                    "DE55ZZZ00000077777",
                    "TSV-12",
                ),
            );
        }
        if months_left > 4 {
            push_g(
                &mut g,
                with_mandate(
                    tx(bank_day(day_in(month, 1), false), -3_490, "FitX Deutschland GmbH", "Mitgliedsbeitrag"),
                    "DE77ZZZ00000055555",
                    "FX-998",
                ),
            );
        }
        // One-offs on the checking account.
        for _ in 0..rng.cents(1, 3) {
            let d = day_in(month, u32::try_from(rng.cents(1, 28)).unwrap_or(10));
            let (party, what) = match rng.next() % 4 {
                0 => ("Buchhandlung Lesezeichen", "Einkauf"),
                1 => ("DB Vertrieb GmbH", "Fahrkarte"),
                2 => ("Apotheke am Markt", "Einkauf"),
                _ => ("Restaurant Olivo", "Rechnung"),
            };
            push_g(&mut g, tx(d, -rng.cents(1_500, 9_000), party, what));
        }

        // Card: Spotify, supermarket every Saturday, fuel every ~18 days, some one-offs.
        let mut card_push = |c: &mut Vec<TransactionData>, t: TransactionData| {
            if t.booking_date <= end && t.booking_date >= first_month {
                card_month_total -= t.amount.cents();
                c.push(t);
            }
        };
        card_push(&mut c, card(day_in(month, 5), -1_099, "SPOTIFY AB"));
        let mut d = month;
        while d.month() == month.month() {
            if d.weekday() == Weekday::Sat {
                let shop = if rng.next().is_multiple_of(3) { "EDEKA Center 0815" } else { "REWE Markt 4711" };
                card_push(&mut c, card(d, -rng.cents(4_500, 11_000), shop));
            }
            d = d.succ_opt().expect("valid date");
        }
        // The usual station twice a month, now and then another one on the way.
        for day in [4, 22] {
            card_push(&mut c, card(day_in(month, day), -rng.cents(5_500, 7_500), "Shell Station"));
        }
        if index.is_multiple_of(2) {
            card_push(&mut c, card(day_in(month, 13), -rng.cents(4_000, 6_500), "ARAL Station"));
        }
        if rng.next().is_multiple_of(2) {
            card_push(&mut c, card(day_in(month, 12), -rng.cents(2_000, 12_000), "AMAZON EU S.A R.L."));
        }

        month = month + Months::new(1);
        index += 1;
    }

    // Closing balances on the last day so the forecast starts from real numbers.
    let giro_balance =
        Balance { date: end, amount: Money::euros(6_820) + Money::from_cents(37), kind: BalanceKind::ClosingBooked };
    let card_balance =
        Balance { date: end, amount: Money::from_cents(-card_month_total), kind: BalanceKind::ClosingBooked };
    store.import_batch(
        giro,
        &ImportBatch {
            file_name: "demo-girokonto.xml",
            file_sha256: "demo-giro",
            balances: &[giro_balance],
            transactions: &g,
            ..ImportBatch::default()
        },
    )?;
    store.import_batch(
        card_acc,
        &ImportBatch {
            file_name: "demo-kreditkarte.xml",
            file_sha256: "demo-card",
            balances: &[card_balance],
            transactions: &c,
            ..ImportBatch::default()
        },
    )?;
    store.link_transfers()?;
    if let Some(first) = store.settlement_candidates()?.first().cloned() {
        store.confirm_settlement(&first)?;
    }

    let next_month = |n: u32| (today.with_day(1).expect("day 1") + Months::new(n)).with_day(1).expect("day 1");
    let entries = [
        PlannedEntry {
            id: PlannedId(0),
            name: words.utilities.into(),
            note: words.utilities_note.into(),
            account: giro,
            kind: PlannedKind::Range {
                min: Money::euros(-200),
                max: Money::euros(-600),
                from: next_month(3),
                to: next_month(6).pred_opt().expect("valid date"),
            },
            status: PlannedStatus::Open,
            matched_tx: None,
        },
        PlannedEntry {
            id: PlannedId(0),
            name: words.holiday.into(),
            note: String::new(),
            account: card_acc,
            kind: PlannedKind::Once { amount: Money::euros(-1_200), date: day_in(next_month(7), 10) },
            status: PlannedStatus::Open,
            matched_tx: None,
        },
        PlannedEntry {
            id: PlannedId(0),
            name: words.car_insurance.into(),
            note: String::new(),
            account: giro,
            kind: PlannedKind::Recurring {
                amount: Money::from_cents(-48_000),
                cadence: Cadence::Yearly,
                first: day_in(next_month(2), 15),
                end: None,
            },
            status: PlannedStatus::Open,
            matched_tx: None,
        },
    ];
    for e in &entries {
        store.insert_planned(e, today)?;
    }
    Ok((giro, card_acc))
}

// ---------------------------------------------------------------------------- the demo's bank

/// The bank code of the demo's "Musterbank eG", and its savings account, fetched as MT940.
pub const BANK_BLZ: &str = "12345678";
pub const SAVINGS_IBAN: &str = "DE47123456781234567802";
const BANK_NAME: &str = "Musterbank eG";
const LOGIN: &str = "erika.mustermann";
/// A bank that does not take restgeld's registration yet, to show that answer.
const WAITING_BLZ: &str = "87654321";

/// Connects the Musterbank in a seeded demo database: the checking account ticked, the card not
/// offered by the bank, the savings account (MT940 only) not ticked yet (design D12).
pub fn seed_bank(store: &mut Store) -> Result<(), StoreError> {
    use restgeld_store::{FetchFormat, ReportedAccount};
    let id = store.add_connection(BANK_BLZ, BANK_NAME, LOGIN)?;
    let reported = |identifier: &str, product: &str, format| ReportedAccount {
        identifier: identifier.to_owned(),
        product_name: Some(product.to_owned()),
        format,
    };
    store.report_accounts(
        id,
        &[
            reported(GIRO_IBAN, "Girokonto", Some(FetchFormat::Camt)),
            reported(CARD_ID, "Mastercard Gold", None),
            reported(SAVINGS_IBAN, "Tagesgeld", Some(FetchFormat::Mt940)),
        ],
    )?;
    store.select_account(id, GIRO_IBAN, true)?;
    store.set_session(id, Some(&ScriptedService::session(BANK_BLZ, "921")))?;
    Ok(())
}

/// The demo's invented banks, answering from what the seeded database holds: the last weeks of the
/// checking account as CAMT plus a few new bookings, and a savings account as MT940.
pub fn bank_service(
    store: &Store,
    today: NaiveDate,
    delay: std::time::Duration,
) -> Result<ScriptedService, StoreError> {
    let giro = store.account_by_identifier(GIRO_IBAN)?;
    let mut booked: Vec<TransactionData> = match &giro {
        Some(giro) => store
            .transactions(Some(giro.id))?
            .into_iter()
            .map(|t| t.data)
            .filter(|t| t.booking_date + Days::new(30) >= today)
            .collect(),
        None => Vec::new(),
    };
    let yesterday = today - Days::new(1);
    let new = [
        tx(yesterday, -2_345, "Biomarkt am Platz", "Kartenzahlung Biomarkt"),
        with_iban(tx(yesterday, -20_000, "Erika Mustermann", "Umbuchung Tagesgeld"), SAVINGS_IBAN),
        tx(today, -480, "Bäckerei Krume", "Kartenzahlung Bäckerei"),
    ];
    let start = match &giro {
        Some(giro) => store.current_balance(giro.id)?.map_or(0, |b| b.amount.cents()),
        None => 0,
    };
    let closing = start + new.iter().map(|t| t.amount.cents()).sum::<i64>();
    booked.extend(new);
    let pending = tx(today, -1_290, "Buchhandlung Seitenweise", "Kartenzahlung, vorgemerkt");
    let camt = Fetched::Camt {
        booked: vec![camt_document(GIRO_IBAN, &booked, Some((today, closing)), "BOOK")],
        pending: vec![camt_document(GIRO_IBAN, &[pending], None, "PDNG")],
    };

    let month = |n: u32| (today.with_day(1).expect("day 1") - Months::new(n)).pred_opt().expect("valid date");
    let mut interest = tx(month(2), 410, "Musterbank eG", "Zinsen");
    interest.entry_info = Some("Zinsgutschrift".into());
    let savings = vec![
        tx(today - Months::new(3), 500_000, "Erika Mustermann", "Einzahlung"),
        interest.clone(),
        TransactionData {
            booking_date: month(1),
            value_date: Some(month(1)),
            amount: Money::from_cents(425),
            ..interest.clone()
        },
        TransactionData {
            booking_date: month(0),
            value_date: Some(month(0)),
            amount: Money::from_cents(440),
            ..interest
        },
        with_iban(tx(yesterday, 20_000, "Erika Mustermann", "Umbuchung Tagesgeld"), GIRO_IBAN),
    ];
    let savings_balance = savings.iter().map(|t| t.amount.cents()).sum::<i64>();

    let account = |identifier: &str, product: &str, format, days| BankAccount {
        identifier: identifier.to_owned(),
        product_name: Some(product.to_owned()),
        format,
        days_kept: days,
    };
    let methods = vec![
        Method { id: "921".into(), name: "Musterbank-App".into(), app_approval: true },
        Method { id: "911".into(), name: "chipTAN optisch".into(), app_approval: false },
        Method { id: "902".into(), name: "photoTAN".into(), app_approval: false },
    ];
    let approvals = vec![
        (
            "921".to_owned(),
            ApprovalScript::App {
                message: "Bitte bestätigen Sie den Zugriff in Ihrer Musterbank-App.".into(),
                automatic: true,
                wait: crate::motion::DEMO_APPROVAL_WAIT,
                polls: 2,
            },
        ),
        (
            "911".to_owned(),
            ApprovalScript::Tan {
                message: "Stecken Sie Ihre Karte in den TAN-Generator und halten Sie ihn an die Grafik.".into(),
                // The example of the HHD specification.
                flicker: Some("0248A0120452019980812345678".into()),
                picture: None,
                tan: String::new(),
                attempts: 3,
            },
        ),
        (
            "902".to_owned(),
            ApprovalScript::Tan {
                message: "Scannen Sie die Grafik mit Ihrer photoTAN-App.".into(),
                flicker: None,
                picture: Some(Picture { mime: "image/png".into(), data: mosaic_png(today) }),
                tan: String::new(),
                attempts: 3,
            },
        ),
    ];
    let musterbank = Script {
        methods: methods.clone(),
        approvals,
        approve_fetch: false,
        accounts: vec![
            ScriptedAccount {
                account: account(GIRO_IBAN, "Girokonto", Some(Format::Camt), Some(365)),
                fetched: Ok(camt),
                balance: Ok(None),
            },
            ScriptedAccount {
                account: account(CARD_ID, "Mastercard Gold", None, None),
                fetched: Err(BankError::FormatNotOffered),
                balance: Ok(None),
            },
            ScriptedAccount {
                account: account(SAVINGS_IBAN, "Tagesgeld", Some(Format::Mt940), Some(400)),
                fetched: Ok(Fetched::Mt940 { booked: savings, pending: 0 }),
                balance: Ok(Some(restgeld_fints::Balance {
                    cents: savings_balance,
                    currency: "EUR".into(),
                    date: Some(today),
                })),
            },
        ],
        delay,
        ..Script::default()
    };
    let waiting = Script { methods, open_error: Some(BankError::NotRegistered), delay, ..Script::default() };
    Ok(ScriptedService::new().bank(BANK_BLZ, BANK_NAME, musterbank).bank(WAITING_BLZ, "Sparkasse Musterstadt", waiting))
}

/// A camt.052 document of the account `iban` with these entries, all with status `status`.
pub fn camt_document(
    iban: &str,
    entries: &[TransactionData],
    closing: Option<(NaiveDate, i64)>,
    status: &str,
) -> Vec<u8> {
    use std::fmt::Write as _;
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let amount = |cents: i64| format!("{}.{:02}", cents.unsigned_abs() / 100, cents.unsigned_abs() % 100);
    let side = |cents: i64| if cents < 0 { "DBIT" } else { "CRDT" };
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <Document xmlns=\"urn:iso:std:iso:20022:tech:xsd:camt.052.001.08\"><BkToCstmrAcctRpt>\
         <GrpHdr><MsgId>DEMO</MsgId><CreDtTm>2026-01-01T00:00:00</CreDtTm></GrpHdr><Rpt><Id>DEMO</Id>",
    );
    let _ = write!(xml, "<Acct><Id><IBAN>{iban}</IBAN></Id><Ccy>EUR</Ccy></Acct>");
    if let Some((date, cents)) = closing {
        let _ = write!(
            xml,
            "<Bal><Tp><CdOrPrtry><Cd>CLBD</Cd></CdOrPrtry></Tp><Amt Ccy=\"EUR\">{}</Amt><CdtDbtInd>{}</CdtDbtInd><Dt><Dt>{date}</Dt></Dt></Bal>",
            amount(cents),
            side(cents)
        );
    }
    for t in entries {
        let cents = t.amount.cents();
        let (party, account) = if cents < 0 { ("Cdtr", "CdtrAcct") } else { ("Dbtr", "DbtrAcct") };
        let _ = write!(
            xml,
            "<Ntry><Amt Ccy=\"EUR\">{}</Amt><CdtDbtInd>{}</CdtDbtInd><Sts><Cd>{status}</Cd></Sts><BookgDt><Dt>{}</Dt></BookgDt>",
            amount(cents),
            side(cents),
            t.booking_date
        );
        if let Some(value) = t.value_date {
            let _ = write!(xml, "<ValDt><Dt>{value}</Dt></ValDt>");
        }
        xml.push_str("<NtryDtls><TxDtls>");
        if t.end_to_end_id.is_some() || t.mandate_ref.is_some() {
            xml.push_str("<Refs>");
            if let Some(e2e) = &t.end_to_end_id {
                let _ = write!(xml, "<EndToEndId>{}</EndToEndId>", esc(e2e));
            }
            if let Some(mandate) = &t.mandate_ref {
                let _ = write!(xml, "<MndtId>{}</MndtId>", esc(mandate));
            }
            xml.push_str("</Refs>");
        }
        xml.push_str("<RltdPties>");
        if let Some(name) = &t.counterparty_name {
            let _ = write!(xml, "<{party}><Pty><Nm>{}</Nm>", esc(name));
            if let Some(creditor) = t.creditor_id.as_ref().filter(|_| cents < 0) {
                let _ = write!(xml, "<Id><PrvtId><Othr><Id>{}</Id></Othr></PrvtId></Id>", esc(creditor));
            }
            let _ = write!(xml, "</Pty></{party}>");
        }
        if let Some(iban) = &t.counterparty_iban {
            let _ = write!(xml, "<{account}><Id><IBAN>{}</IBAN></Id></{account}>", esc(iban));
        }
        xml.push_str("</RltdPties>");
        if let Some(remittance) = &t.remittance {
            let _ = write!(xml, "<RmtInf><Ustrd>{}</Ustrd></RmtInf>", esc(remittance));
        }
        xml.push_str("</TxDtls></NtryDtls>");
        if let Some(info) = &t.entry_info {
            let _ = write!(xml, "<AddtlNtryInf>{}</AddtlNtryInf>", esc(info));
        }
        xml.push_str("</Ntry>");
    }
    xml.push_str("</Rpt></BkToCstmrAcctRpt></Document>\n");
    xml.into_bytes()
}

/// An invented black-and-white mosaic as a PNG, the shape of a photoTAN picture.
fn mosaic_png(today: NaiveDate) -> Vec<u8> {
    let mut rng = Lcg(u64::from(today.ordinal()));
    let size = 29;
    let image = image::GrayImage::from_fn(size, size, |x, y| {
        // Three finder squares in the corners, noise elsewhere.
        let finder = |fx: u32, fy: u32| {
            let (dx, dy) = (x.wrapping_sub(fx), y.wrapping_sub(fy));
            (dx < 7 && dy < 7)
                .then(|| dx == 0 || dx == 6 || dy == 0 || dy == 6 || (2..=4).contains(&dx) && (2..=4).contains(&dy))
        };
        let dark = finder(0, 0)
            .or_else(|| finder(size - 7, 0))
            .or_else(|| finder(0, size - 7))
            .unwrap_or_else(|| rng.next().is_multiple_of(2));
        image::Luma([if dark { 0 } else { 255 }])
    });
    let mut png = std::io::Cursor::new(Vec::new());
    image.write_to(&mut png, image::ImageFormat::Png).expect("an image in memory encodes");
    png.into_inner()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::{Analysis, AnalysisInput, ForecastPrefs, Section};

    #[test]
    fn demo_tells_the_mockup_story() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let mut store = Store::open_in_memory().unwrap();
        seed(&mut store, today).unwrap();
        let accounts = store.accounts().unwrap();
        let balances: Vec<_> = accounts.iter().map(|a| (a.id, store.current_balance(a.id).unwrap())).collect();
        let txs = store.transactions(None).unwrap();
        let input =
            AnalysisInput::load(&store, &accounts, &balances, &txs, ForecastPrefs::default(), Currency::EUR, today)
                .unwrap();
        let a = Analysis::compute(&input);
        let names: Vec<_> = a.series.iter().map(|s| (s.name.as_str(), s.section)).collect();
        for want in ["Muster Software", "Hausverwaltung Berger", "Stadtwerke Musterstadt"] {
            assert!(names.iter().any(|(n, _)| n.starts_with(want)), "{want} missing in {names:?}");
        }
        assert!(a.series.iter().any(crate::analysis::SeriesView::is_group), "a spending group: {names:?}");
        assert!(names.iter().any(|(_, s)| *s == Section::Ended), "the gym ended: {names:?}");
        assert!(store.settlement_candidates().unwrap().is_empty(), "settlements confirmed");
        let f = a.forecast.unwrap();
        assert!(f.free_to_spend > Money::ZERO, "free to spend {:?}, lowest {:?}", f.free_to_spend, f.lowest);
        assert!(!f.stale);
        assert_eq!(store.planned_entries().unwrap().len(), 3);
    }

    #[test]
    fn english_demo_has_english_account_and_plan_names() {
        let mut store = Store::open_in_memory().unwrap();
        seed_in(&mut store, NaiveDate::from_ymd_opt(2026, 12, 10).unwrap(), Language::En).unwrap();
        let accounts: Vec<_> = store.accounts().unwrap().into_iter().map(|a| a.name).collect();
        assert!(accounts.contains(&"Checking".to_owned()) && accounts.contains(&"Credit card".to_owned()));
        let planned: Vec<_> = store.planned_entries().unwrap().into_iter().map(|p| p.entry.name).collect();
        for name in ["Utilities back payment", "Holiday", "Car insurance"] {
            assert!(planned.contains(&name.to_owned()), "{name} missing in {planned:?}");
        }
    }
}
