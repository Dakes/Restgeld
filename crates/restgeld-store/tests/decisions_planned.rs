//! Storage of series decisions (recurrence-detection: decisions kept across re-detection) and
//! planned entries (planned-entries spec) round trips.

use chrono::NaiveDate;
use restgeld_core::{
    AccountId, AccountKind, Money, TransactionData, TransactionId,
    detect::{Anchor, Cadence as SeriesCadence, EstimateChoice, RuleAmount, SeriesKey, SeriesRule, Sign, UserDecision},
    forecast::{Cadence, PlannedEntry, PlannedId, PlannedKind, PlannedStatus},
};
use restgeld_store::{ImportBatch, NewAccount, SeriesDecision, Store, series::NewUserSeries};

fn d(m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, m, day).unwrap()
}

fn account(s: &Store, iban: &str) -> AccountId {
    s.create_account(&NewAccount {
        identifier: iban.into(),
        name: iban.into(),
        kind: AccountKind::Checking,
        settlement_account: None,
        currency: restgeld_core::Currency::EUR,
    })
    .unwrap()
    .id
}

fn one_tx(s: &mut Store, acc: AccountId) -> TransactionId {
    let data = TransactionData {
        booking_date: d(3, 1),
        amount: Money::from_cents(-41250),
        currency: "EUR".into(),
        counterparty_name: Some("Stadtwerke".into()),
        ..TransactionData::default()
    };
    s.import_batch(
        acc,
        &ImportBatch { file_name: "f.xml", file_sha256: "x", transactions: &[data], ..ImportBatch::default() },
    )
    .unwrap();
    s.transactions(Some(acc)).unwrap()[0].id
}

fn entry(acc: AccountId, kind: PlannedKind) -> PlannedEntry {
    PlannedEntry {
        id: PlannedId(0),
        name: "Nebenkosten-Nachzahlung".into(),
        note: "Abrechnung 2026".into(),
        account: acc,
        kind,
        status: PlannedStatus::Open,
        matched_tx: None,
    }
}

#[test]
fn decision_round_trip_and_default_removes_row() {
    let s = Store::open_in_memory().unwrap();
    let key = SeriesKey::name("rewe", Sign::Debit);
    assert_eq!(s.series_decision(&key).unwrap(), SeriesDecision::default());

    let full = SeriesDecision {
        decision: UserDecision::Confirmed,
        estimate: EstimateChoice::Average,
        user_name: Some("Supermarkt".into()),
        user_amount: Some(Money::euros(-370)),
        user_cadence: Some(SeriesCadence::Monthly),
        user_anchor: Some(Anchor::EndOfMonth),
        restored_at: Some(d(5, 1)),
    };
    s.set_series_decision(&key, &full).unwrap();
    assert_eq!(s.series_decision(&key).unwrap(), full);
    assert!(full.is_edited());

    let rejected = SeriesDecision { decision: UserDecision::Rejected, ..SeriesDecision::default() };
    s.set_series_decision(&key, &rejected).unwrap();
    assert_eq!(s.series_decisions().unwrap().get(&key), Some(&rejected));

    s.set_series_decision(&key, &SeriesDecision::default()).unwrap();
    assert_eq!(s.series_decisions().unwrap().len(), 0);
}

#[test]
fn merges_follow_their_target() {
    let mut s = Store::open_in_memory().unwrap();
    let (aral, shell, tanken) = (
        SeriesKey::name("aral", Sign::Debit),
        SeriesKey::name("shell", Sign::Debit),
        SeriesKey::name("esso", Sign::Debit),
    );
    s.merge_series(&aral, &shell).unwrap();
    s.merge_series(&shell, &tanken).unwrap();
    let merges = s.series_merges().unwrap();
    assert_eq!(merges.get(&aral), Some(&tanken), "no chains: aral follows shell to esso");
    assert_eq!(merges.get(&shell), Some(&tanken));

    s.merge_series(&tanken, &aral).unwrap();
    let merges = s.series_merges().unwrap();
    assert!(merges.values().all(|t| *t == aral) && !merges.contains_key(&aral), "self-merge removed");

    s.unmerge_series(&shell).unwrap();
    assert!(!s.series_merges().unwrap().contains_key(&shell));
}

fn rule(cadence: SeriesCadence) -> SeriesRule {
    SeriesRule {
        cadence,
        auto: true,
        min_cents: 3_794,
        max_cents: 6_209,
        purpose: Some("Festnetz Vertragskonto 4711".into()),
        amount: RuleAmount::Highest,
    }
}

fn save(s: &mut Store, key: &SeriesKey, rule: &SeriesRule, members: (&[TransactionId], &[TransactionId])) {
    let (include, exclude) = members;
    s.save_user_series(&NewUserSeries { key, rule, include, exclude, replaces: &[] }).unwrap();
}

#[test]
fn user_series_rules_are_confirmed_and_deleted_with_their_decision() {
    let mut s = Store::open_in_memory().unwrap();
    let key = SeriesKey::name("patreon", Sign::Debit).with_part(238);
    save(&mut s, &key, &rule(SeriesCadence::Monthly), (&[], &[]));
    assert_eq!(s.series_rules().unwrap().get(&key), Some(&rule(SeriesCadence::Monthly)));
    assert_eq!(s.series_decision(&key).unwrap().decision, UserDecision::Confirmed);
    // A rename survives a change of the rule.
    let renamed = SeriesDecision { user_name: Some("Creator A".into()), ..s.series_decision(&key).unwrap() };
    s.set_series_decision(&key, &renamed).unwrap();
    let plain = SeriesRule { purpose: None, amount: RuleAmount::Mean, auto: false, ..rule(SeriesCadence::Yearly) };
    save(&mut s, &key, &plain, (&[], &[]));
    assert_eq!(s.series_rules().unwrap().get(&key), Some(&plain));
    assert_eq!(s.series_decision(&key).unwrap(), renamed);
    s.delete_series_rule(&key).unwrap();
    assert!(s.series_rules().unwrap().is_empty());
    assert_eq!(s.series_decision(&key).unwrap(), SeriesDecision::default());
    // The part does not change the key's text for whole counterparties.
    assert!(!restgeld_store::series::key_to_text(&key.base()).contains("\"part\""));
}

#[test]
fn saving_a_user_series_sets_members_and_replaces_older_ones() {
    let mut s = Store::open_in_memory().unwrap();
    let acc = account(&s, "DE02120300000000202051");
    let tx = one_tx(&mut s, acc);
    let (old, new) = (
        SeriesKey::name("telefon", Sign::Debit).with_part(5_335),
        SeriesKey::name("telefon", Sign::Debit).with_part(5_065),
    );
    save(&mut s, &old, &rule(SeriesCadence::Monthly), (&[], &[]));
    // A booking left out is taken out of every series; selected, it comes back.
    s.save_user_series(&NewUserSeries {
        key: &new,
        rule: &rule(SeriesCadence::Monthly),
        include: &[],
        exclude: &[tx],
        replaces: std::slice::from_ref(&old),
    })
    .unwrap();
    assert!(s.member_overrides().unwrap().excluded.contains(&tx));
    let rules = s.series_rules().unwrap();
    assert!(rules.contains_key(&new) && !rules.contains_key(&old), "the old series is replaced");
    assert_eq!(s.series_decision(&old).unwrap(), SeriesDecision::default());
    save(&mut s, &new, &rule(SeriesCadence::Monthly), (&[tx], &[]));
    assert!(s.member_overrides().unwrap().excluded.is_empty());
    // A booking moved to another series stays there.
    s.set_member_override(tx, Some(&old)).unwrap();
    save(&mut s, &new, &rule(SeriesCadence::Monthly), (&[tx], &[]));
    assert_eq!(s.member_overrides().unwrap().reassigned.get(&tx), Some(&old));
    // Deleting a user series releases the bookings moved into it.
    s.set_member_override(tx, Some(&new)).unwrap();
    s.delete_series_rule(&new).unwrap();
    assert_eq!(s.member_overrides().unwrap().reassigned.get(&tx), None);
}

/// Decisions are stored under the JSON text of the series key. A change of that text orphans
/// every stored decision, so it needs a migration; this pins it.
#[test]
fn stored_series_keys_keep_their_text() {
    use restgeld_core::detect::Party;
    let keys = [
        SeriesKey::name("stadtwerke", Sign::Debit).in_currency("EUR"),
        SeriesKey::name("telefon", Sign::Debit).with_part(5_065).in_currency("EUR"),
        SeriesKey {
            party: Party::Mandate { creditor_id: "DE98ZZZ09999999999".into(), mandate_ref: "M-1".into(), via: None },
            sign: Sign::Debit,
            part: None,
            currency: Some("EUR".into()),
        },
        SeriesKey {
            party: Party::Iban { iban: "DE02".into(), via: Some("shop".into()) },
            sign: Sign::Credit,
            part: None,
            currency: Some("CHF".into()),
        },
    ];
    let texts: Vec<String> = keys.iter().map(restgeld_store::series::key_to_text).collect();
    assert_eq!(
        texts,
        [
            r#"{"party":{"name":"stadtwerke"},"sign":"debit","currency":"EUR"}"#,
            r#"{"party":{"name":"telefon"},"sign":"debit","part":5065,"currency":"EUR"}"#,
            r#"{"party":{"mandate":{"creditor_id":"DE98ZZZ09999999999","mandate_ref":"M-1","via":null}},"sign":"debit","currency":"EUR"}"#,
            r#"{"party":{"iban":{"iban":"DE02","via":"shop"}},"sign":"credit","currency":"CHF"}"#,
        ]
    );
}

#[test]
fn member_overrides_round_trip() {
    let mut s = Store::open_in_memory().unwrap();
    let acc = account(&s, "DE01");
    let tx = one_tx(&mut s, acc);
    let key = SeriesKey::name("stadtwerke", Sign::Debit);

    s.set_member_override(tx, None).unwrap();
    assert!(s.member_overrides().unwrap().excluded.contains(&tx));
    s.set_member_override(tx, Some(&key)).unwrap();
    let o = s.member_overrides().unwrap();
    assert_eq!(o.excluded.len(), 0);
    assert_eq!(o.reassigned.get(&tx), Some(&key));
    s.clear_member_override(tx).unwrap();
    assert_eq!(s.member_overrides().unwrap(), restgeld_store::MemberOverrides::default());
}

#[test]
fn planned_entries_round_trip_every_kind() {
    let s = Store::open_in_memory().unwrap();
    let acc = account(&s, "DE01");
    let kinds = [
        PlannedKind::Once { amount: Money::euros(-1200), date: d(8, 15) },
        PlannedKind::Recurring {
            amount: Money::euros(-50),
            cadence: Cadence::Yearly,
            first: d(12, 1),
            end: Some(NaiveDate::from_ymd_opt(2030, 12, 1).unwrap()),
        },
        PlannedKind::Recurring { amount: Money::euros(25), cadence: Cadence::Weekly, first: d(1, 2), end: None },
        PlannedKind::Range { min: Money::euros(-200), max: Money::euros(-600), from: d(3, 1), to: d(5, 31) },
    ];
    for kind in kinds {
        let e = entry(acc, kind);
        let id = s.insert_planned(&e, d(2, 1)).unwrap();
        let stored = s.planned_entries().unwrap().into_iter().find(|r| r.entry.id == id).unwrap();
        assert_eq!(stored.entry, PlannedEntry { id, ..e });
        assert_eq!(stored.created_at, d(2, 1));
    }
}

#[test]
fn planned_update_status_rejections_and_delete() {
    let mut s = Store::open_in_memory().unwrap();
    let acc = account(&s, "DE01");
    let tx = one_tx(&mut s, acc);
    let range = PlannedKind::Range { min: Money::euros(-200), max: Money::euros(-600), from: d(3, 1), to: d(5, 31) };
    let id = s.insert_planned(&entry(acc, range), d(2, 1)).unwrap();

    let mut e = s.planned_entries().unwrap()[0].entry.clone();
    e.name = "Nachzahlung".into();
    e.kind = PlannedKind::Once { amount: Money::from_cents(-41250), date: d(4, 1) };
    s.update_planned(&e).unwrap();
    assert_eq!(s.planned_entries().unwrap()[0].entry, e);

    s.reject_planned_match(id, tx).unwrap();
    s.reject_planned_match(id, tx).unwrap();
    assert_eq!(s.planned_rejections().unwrap().into_iter().collect::<Vec<_>>(), vec![(id, tx)]);

    s.set_planned_status(id, PlannedStatus::Done, Some(tx)).unwrap();
    let done = &s.planned_entries().unwrap()[0].entry;
    assert_eq!((done.status, done.matched_tx), (PlannedStatus::Done, Some(tx)));

    s.delete_planned(id).unwrap();
    assert_eq!(s.planned_entries().unwrap(), vec![]);
    assert_eq!(s.planned_rejections().unwrap().len(), 0, "rejections go with their entry");
}

#[test]
fn deleting_an_account_removes_its_planned_entries() {
    let mut s = Store::open_in_memory().unwrap();
    let keep = account(&s, "DE01");
    let gone = account(&s, "DE02");
    let once = PlannedKind::Once { amount: Money::euros(-80), date: d(6, 1) };
    s.insert_planned(&entry(keep, once), d(2, 1)).unwrap();
    s.insert_planned(&entry(gone, once), d(2, 1)).unwrap();
    s.delete_account(gone).unwrap();
    let left = s.planned_entries().unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].entry.account, keep);
}
