//! statement-import and accounts spec scenarios at the storage level.

use chrono::NaiveDate;
use restgeld_core::{AccountId, AccountKind, Balance, BalanceKind, Currency, Money, TransactionData};
use restgeld_store::{ImportBatch, NewAccount, Store};

fn d(m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, m, day).unwrap()
}

fn tx(m: u32, day: u32, cents: i64, name: &str) -> TransactionData {
    TransactionData {
        booking_date: d(m, day),
        value_date: Some(d(m, day)),
        amount: Money::from_cents(cents),
        currency: "EUR".into(),
        counterparty_name: Some(name.into()),
        remittance: Some(format!("{name} {m}/{day}")),
        ..TransactionData::default()
    }
}

fn store() -> Store {
    Store::open_in_memory().unwrap()
}

fn account(s: &Store, iban: &str, kind: AccountKind, settle: Option<AccountId>) -> AccountId {
    account_in(s, iban, kind, settle, Currency::EUR)
}

fn account_in(s: &Store, iban: &str, kind: AccountKind, settle: Option<AccountId>, currency: Currency) -> AccountId {
    let new = NewAccount { identifier: iban.into(), name: iban.into(), kind, settlement_account: settle, currency };
    s.create_account(&new).unwrap().id
}

// currency: Account currency / New account
#[test]
fn an_account_keeps_the_currency_of_its_file() {
    let s = store();
    let chf = Currency::from_code("CHF").unwrap();
    let a = account_in(&s, "CH9300762011623852957", AccountKind::Checking, None, chf);
    assert_eq!(s.account(a).unwrap().unwrap().currency, "CHF");
    assert_eq!(s.accounts().unwrap()[0].currency, "CHF");
}

// currency: Transfers within one currency / Same number, other currency
#[test]
fn transfers_pair_only_bookings_of_one_currency() {
    let mut s = store();
    let chf = Currency::from_code("CHF").unwrap();
    let euro = account(&s, "DE01", AccountKind::Checking, None);
    let franc = account_in(&s, "CH01", AccountKind::Other, None, chf);
    let mut out = tx(12, 1, -50_000, "Umbuchung");
    out.counterparty_iban = Some("CH01".into());
    let mut came_in = tx(12, 2, 50_000, "Umbuchung");
    came_in.currency = "CHF".into();
    import(&mut s, euro, &[out], &[]);
    import(&mut s, franc, &[came_in], &[]);
    s.link_transfers().unwrap();
    assert!(s.transactions(Some(franc)).unwrap().iter().all(|t| t.transfer_peer.is_none()));
    // The money leaves the euro accounts: spending, not a transfer between counted accounts.
    let paid = s.transactions(Some(euro)).unwrap().remove(0);
    assert_eq!((paid.transfer_peer, paid.is_transfer), (None, false));
}

fn import(
    s: &mut Store,
    acc: AccountId,
    txs: &[TransactionData],
    balances: &[Balance],
) -> restgeld_store::ImportCounts {
    s.import_batch(
        acc,
        &ImportBatch { file_name: "f.xml", file_sha256: "x", transactions: txs, balances, ..ImportBatch::default() },
    )
    .unwrap()
}

#[test]
fn reimport_adds_nothing() {
    let mut s = store();
    let a = account(&s, "DE01", AccountKind::Checking, None);
    let file = [tx(12, 1, -8500, "Stadtwerke"), tx(12, 2, -1099, "Spotify")];
    assert_eq!(import(&mut s, a, &file, &[]).new, 2);
    let again = import(&mut s, a, &file, &[]);
    assert_eq!((again.new, again.duplicate), (0, 2));
}

#[test]
fn overlapping_exports_add_only_new_days() {
    let mut s = store();
    let a = account(&s, "DE01", AccountKind::Checking, None);
    import(&mut s, a, &[tx(1, 5, -100, "A"), tx(2, 5, -200, "B"), tx(3, 5, -300, "C")], &[]);
    let c = import(&mut s, a, &[tx(3, 5, -300, "C"), tx(4, 5, -400, "D"), tx(5, 5, -500, "E")], &[]);
    assert_eq!((c.new, c.duplicate), (2, 1));
    assert_eq!(s.transactions(Some(a)).unwrap().len(), 5);
}

#[test]
fn two_identical_coffees_stay_two() {
    let mut s = store();
    let a = account(&s, "DE01", AccountKind::Checking, None);
    let coffee = tx(12, 3, -320, "Café am Eck");
    let file = [coffee.clone(), coffee];
    assert_eq!(import(&mut s, a, &file, &[]).new, 2);
    assert_eq!(import(&mut s, a, &file, &[]).new, 0);
    assert_eq!(s.transactions(Some(a)).unwrap().len(), 2);
}

#[test]
fn current_balance_prefers_newest_and_closing_over_interim_and_manual() {
    let mut s = store();
    let a = account(&s, "DE01", AccountKind::Checking, None);
    s.set_manual_balance(a, d(12, 1), Money::euros(500)).unwrap();
    assert_eq!(s.current_balance(a).unwrap().unwrap().kind, BalanceKind::Manual);
    let bal = [
        Balance { date: d(12, 9), amount: Money::from_cents(197_700), kind: BalanceKind::InterimBooked },
        Balance { date: d(12, 9), amount: Money::from_cents(197_743), kind: BalanceKind::ClosingBooked },
        Balance { date: d(11, 30), amount: Money::euros(1), kind: BalanceKind::Opening },
    ];
    import(&mut s, a, &[], &bal);
    let cur = s.current_balance(a).unwrap().unwrap();
    assert_eq!((cur.date, cur.amount, cur.kind), (d(12, 9), Money::from_cents(197_743), BalanceKind::ClosingBooked));
}

/// Two exports of the same day imported in the wrong order: the later export's balance stays.
#[test]
fn an_older_export_does_not_overwrite_a_newer_balance() {
    let mut s = store();
    let a = account(&s, "DE01", AccountKind::Checking, None);
    let at = |cents| [Balance { date: d(12, 9), amount: Money::from_cents(cents), kind: BalanceKind::InterimBooked }];
    let import_at = |s: &mut Store, created: &str, balances: &[Balance]| {
        let batch = ImportBatch {
            file_name: created,
            file_sha256: created,
            balances,
            created_at: Some(created),
            ..ImportBatch::default()
        };
        s.import_batch(a, &batch).unwrap();
    };
    import_at(&mut s, "2026-12-09T18:00:00", &at(20_000));
    import_at(&mut s, "2026-12-09T12:00:00", &at(10_000));
    assert_eq!(s.current_balance(a).unwrap().unwrap().amount, Money::from_cents(20_000));
    import_at(&mut s, "2026-12-09T19:30:00", &at(15_000));
    assert_eq!(s.current_balance(a).unwrap().unwrap().amount, Money::from_cents(15_000));
}

#[test]
fn history_runs_backwards_from_the_anchor() {
    let mut s = store();
    let a = account(&s, "DE01", AccountKind::Checking, None);
    let bal = [Balance { date: d(12, 5), amount: Money::euros(1000), kind: BalanceKind::ClosingBooked }];
    import(&mut s, a, &[tx(12, 3, -10_000, "A"), tx(12, 5, 5_000, "B")], &bal);
    let h = s.daily_history(a, d(12, 1)).unwrap();
    let get = |day| h.iter().find(|(dd, _)| *dd == d(12, day)).unwrap().1;
    assert_eq!(get(5), Money::euros(1000));
    assert_eq!(get(4), Money::euros(950));
    assert_eq!(get(3), Money::euros(950));
    assert_eq!(get(2), Money::euros(1050));
    assert_eq!(h.first().unwrap().0, d(12, 1));
}

#[test]
fn own_iban_transfer_is_linked() {
    let mut s = store();
    let checking = account(&s, "DE01", AccountKind::Checking, None);
    let savings = account(&s, "DE02", AccountKind::Other, None);
    let mut out = tx(12, 1, -50_000, "Erika");
    out.counterparty_iban = Some("DE02".into());
    import(&mut s, checking, &[out], &[]);
    import(&mut s, savings, &[tx(12, 2, 50_000, "Erika")], &[]);
    assert_eq!(s.link_transfers().unwrap(), 1);
    let t = &s.transactions(Some(checking)).unwrap()[0];
    assert!(t.is_transfer && t.transfer_peer.is_some());
}

/// Same amount, nearby dates: only the booking that points back to the other own account is its
/// transfer peer, and every booking is linked at most once.
#[test]
fn transfers_link_the_booking_that_points_back_and_only_once() {
    let mut s = store();
    let checking = account(&s, "DE01", AccountKind::Checking, None);
    let savings = account(&s, "DE02", AccountKind::Other, None);
    let with_iban = |mut t: TransactionData, iban: &str| {
        t.counterparty_iban = Some(iban.into());
        t
    };
    let to_savings = with_iban(tx(12, 1, -50_000, "Erika"), "DE02");
    let rent = with_iban(tx(12, 2, -50_000, "Hausverwaltung"), "DE99000000000000000099");
    import(&mut s, checking, &[to_savings, rent], &[]);
    let incoming = with_iban(tx(12, 2, 50_000, "Erika"), "DE01");
    let gift = with_iban(tx(12, 3, 50_000, "Oma"), "DE77000000000000000077");
    import(&mut s, savings, &[incoming, gift], &[]);
    assert_eq!(s.link_transfers().unwrap(), 1);
    let by_name = |acc, name: &str| {
        s.transactions(Some(acc))
            .unwrap()
            .into_iter()
            .find(|t| t.data.counterparty_name.as_deref() == Some(name))
            .unwrap()
    };
    let (out, rent, inc, gift) = (
        by_name(checking, "Erika"),
        by_name(checking, "Hausverwaltung"),
        by_name(savings, "Erika"),
        by_name(savings, "Oma"),
    );
    assert_eq!(out.transfer_peer, Some(inc.id));
    assert_eq!(inc.transfer_peer, Some(out.id));
    assert!(!rent.is_transfer && rent.transfer_peer.is_none(), "the rent is no transfer");
    assert!(!gift.is_transfer && gift.transfer_peer.is_none(), "the gift is no transfer");
    assert_eq!(s.link_transfers().unwrap(), 0, "nothing more on a second run");
}

#[test]
fn deleting_an_account_clears_the_transfer_marks_that_pointed_to_it() {
    let mut s = store();
    let checking = account(&s, "DE01", AccountKind::Checking, None);
    let savings = account(&s, "DE02", AccountKind::Other, None);
    let mut out = tx(12, 1, -50_000, "Erika");
    out.counterparty_iban = Some("DE02".into());
    import(&mut s, checking, &[out], &[]);
    s.link_transfers().unwrap();
    assert!(s.transactions(Some(checking)).unwrap()[0].is_transfer, "own IBAN, no peer yet");
    s.delete_account(savings).unwrap();
    assert!(!s.transactions(Some(checking)).unwrap()[0].is_transfer, "no own account behind that IBAN any more");
}

#[test]
fn relinking_by_hand_clears_the_former_peer() {
    let mut s = store();
    let (checking, card) = card_setup(&mut s);
    import(&mut s, checking, &[tx(12, 2, -74_218, "GLS Kreditkarte")], &[]);
    import(&mut s, card, &[tx(12, 3, 74_218, "Ausgleich"), tx(12, 4, 74_218, "Gutschrift")], &[]);
    let debit = s.transactions(Some(checking)).unwrap()[0].id;
    let card_txs = s.transactions(Some(card)).unwrap();
    let (credit, other) = (card_txs[1].id, card_txs[0].id);
    s.link_transfer_manually(debit, credit).unwrap();
    s.link_transfer_manually(debit, other).unwrap();
    let former = s.transaction(credit).unwrap().unwrap();
    assert!(!former.is_transfer && former.transfer_peer.is_none(), "{former:?}");
    assert_eq!(s.transaction(debit).unwrap().unwrap().transfer_peer, Some(other));
}

fn card_setup(s: &mut Store) -> (AccountId, AccountId) {
    let checking = account(s, "DE01", AccountKind::Checking, None);
    let card = account(s, "DE09", AccountKind::CreditCard, Some(checking));
    (checking, card)
}

#[test]
fn first_settlement_is_offered_then_remembered() {
    let mut s = store();
    let (checking, card) = card_setup(&mut s);
    import(&mut s, checking, &[tx(12, 2, -74_218, "GLS Kreditkarte")], &[]);
    import(&mut s, card, &[tx(12, 3, 74_218, "Ausgleich"), tx(12, 4, -1_000, "Shop")], &[]);
    assert_eq!(s.link_transfers().unwrap(), 0, "not linked before confirmation");
    let cands = s.settlement_candidates().unwrap();
    assert_eq!(cands.len(), 1);
    s.confirm_settlement(&cands[0]).unwrap();
    assert!(s.transactions(Some(checking)).unwrap()[0].is_transfer);
    assert_eq!(s.account(card).unwrap().unwrap().settlement_counterparty.as_deref(), Some("gls kreditkarte"));

    // Next month links automatically.
    import(&mut s, checking, &[tx(1, 2, -50_000, "GLS  Kreditkarte")], &[]);
    import(&mut s, card, &[tx(1, 3, 50_000, "Ausgleich")], &[]);
    assert_eq!(s.link_transfers().unwrap(), 1);
    assert_eq!(s.settlement_candidates().unwrap().len(), 0);
}

#[test]
fn unrelated_equal_amounts_are_neither_linked_nor_offered() {
    let mut s = store();
    let (checking, card) = card_setup(&mut s);
    import(&mut s, checking, &[tx(12, 2, -74_218, "GLS Kreditkarte")], &[]);
    import(&mut s, card, &[tx(12, 3, 74_218, "Ausgleich")], &[]);
    let c = s.settlement_candidates().unwrap();
    s.confirm_settlement(&c[0]).unwrap();
    import(&mut s, checking, &[tx(12, 10, -5_000, "Freund")], &[]);
    import(&mut s, card, &[tx(12, 10, 5_000, "Erstattung")], &[]);
    assert_eq!(s.link_transfers().unwrap(), 0);
    assert_eq!(s.settlement_candidates().unwrap().len(), 0);
}

#[test]
fn unlink_survives_reimport_and_transfers_are_neutral() {
    let mut s = store();
    let checking = account(&s, "DE01", AccountKind::Checking, None);
    let savings = account(&s, "DE02", AccountKind::Other, None);
    let mut out = tx(12, 1, -50_000, "Erika");
    out.counterparty_iban = Some("DE02".into());
    import(&mut s, checking, std::slice::from_ref(&out), &[]);
    import(&mut s, savings, &[tx(12, 2, 50_000, "Erika")], &[]);
    s.link_transfers().unwrap();
    let total: Money = s.transactions(None).unwrap().iter().map(|t| t.data.amount).sum();
    assert_eq!(total, Money::ZERO, "the pair leaves the combined balance unchanged");

    let id = s.transactions(Some(checking)).unwrap()[0].id;
    s.unlink_transfer(id).unwrap();
    import(&mut s, checking, &[out], &[]);
    s.link_transfers().unwrap();
    assert!(s.transactions(None).unwrap().iter().all(|t| !t.is_transfer));
}

#[test]
fn deleting_an_account_frees_its_counterparts() {
    let mut s = store();
    let (checking, card) = card_setup(&mut s);
    import(&mut s, checking, &[tx(12, 2, -74_218, "GLS Kreditkarte")], &[]);
    import(&mut s, card, &[tx(12, 3, 74_218, "Ausgleich"), tx(12, 1, -100, "x")], &[]);
    let c = s.settlement_candidates().unwrap();
    s.confirm_settlement(&c[0]).unwrap();
    assert_eq!(s.transaction_count(card).unwrap(), 2);
    s.delete_account(card).unwrap();
    assert!(s.account(card).unwrap().is_none());
    assert_eq!(s.transactions(None).unwrap().len(), 1);
    assert!(!s.transactions(Some(checking)).unwrap()[0].is_transfer);
}

#[test]
fn identifiers_are_compacted() {
    let s = store();
    account(&s, "DE00 4306 0967 0000 0000 01", AccountKind::Checking, None);
    assert!(s.account_by_identifier("DE00430609670000000001").unwrap().is_some());
}
