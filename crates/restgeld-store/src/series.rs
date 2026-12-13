//! User decisions about detected series (add-recurrence-detection design D4).
//!
//! Detected series are recomputed from the transactions after every change; only what the user
//! decided is stored here, keyed by the JSON form of the series key. The detector never writes
//! these tables.

use std::collections::{HashMap, HashSet};

use chrono::NaiveDate;
use restgeld_core::{
    Money, TransactionId,
    detect::{Anchor, Cadence, EstimateChoice, RuleAmount, SeriesKey, SeriesRule, UserDecision},
};
use rusqlite::{OptionalExtension, Row, params};

use crate::{
    Store, StoreError,
    ledger::{fmt_date, parse_date},
};

/// What the user decided about one series. `Default` is "nothing decided".
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SeriesDecision {
    pub decision: UserDecision,
    pub estimate: EstimateChoice,
    pub user_name: Option<String>,
    pub user_amount: Option<Money>,
    pub user_cadence: Option<Cadence>,
    pub user_anchor: Option<Anchor>,
    /// Set by "Restore" on an ended series to the date of its latest booking; cleared
    /// once a newer booking arrives.
    pub restored_at: Option<NaiveDate>,
}

impl SeriesDecision {
    /// Whether the user edited any detected value ("Reset to detected" clears them).
    pub fn is_edited(&self) -> bool {
        self.user_name.is_some()
            || self.user_amount.is_some()
            || self.user_cadence.is_some()
            || self.user_anchor.is_some()
    }
}

/// Member overrides: transactions taken out of every series, and transactions moved to a series.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemberOverrides {
    pub excluded: HashSet<TransactionId>,
    pub reassigned: HashMap<TransactionId, SeriesKey>,
}

pub fn key_to_text(key: &SeriesKey) -> String {
    serde_json::to_string(key).expect("series keys serialise")
}

fn key_from_text(s: &str) -> rusqlite::Result<SeriesKey> {
    serde_json::from_str(s)
        .map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e)))
}

fn json_col<T: serde::de::DeserializeOwned>(s: Option<String>) -> rusqlite::Result<Option<T>> {
    s.map(|s| {
        serde_json::from_str(&s)
            .map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e)))
    })
    .transpose()
}

fn decision_from_row(r: &Row) -> rusqlite::Result<(SeriesKey, SeriesDecision)> {
    let key = key_from_text(&r.get::<_, String>(0)?)?;
    let decision = UserDecision::parse(&r.get::<_, String>(1)?).unwrap_or_default();
    let estimate = EstimateChoice::parse(&r.get::<_, String>(2)?).unwrap_or_default();
    let restored: Option<String> = r.get(7)?;
    Ok((
        key,
        SeriesDecision {
            decision,
            estimate,
            user_name: r.get(3)?,
            user_amount: r.get::<_, Option<i64>>(4)?.map(Money::from_cents),
            user_cadence: json_col(r.get(5)?)?,
            user_anchor: json_col(r.get(6)?)?,
            restored_at: restored.as_deref().map(parse_date).transpose()?,
        },
    ))
}

const DECISION_COLS: &str =
    "key, decision, estimate_choice, user_name, user_amount_cents, user_cadence, user_anchor, restored_at";

impl Store {
    /// Every stored decision.
    pub fn series_decisions(&self) -> Result<HashMap<SeriesKey, SeriesDecision>, StoreError> {
        let mut st = self.conn().prepare(&format!("SELECT {DECISION_COLS} FROM series_decisions"))?;
        Ok(st.query_map([], decision_from_row)?.collect::<Result<_, _>>()?)
    }

    pub fn series_decision(&self, key: &SeriesKey) -> Result<SeriesDecision, StoreError> {
        Ok(self
            .conn()
            .query_row(
                &format!("SELECT {DECISION_COLS} FROM series_decisions WHERE key = ?1"),
                [key_to_text(key)],
                decision_from_row,
            )
            .optional()?
            .map_or_else(SeriesDecision::default, |(_, d)| d))
    }

    /// Stores a decision; storing the default removes the row.
    pub fn set_series_decision(&self, key: &SeriesKey, d: &SeriesDecision) -> Result<(), StoreError> {
        let text = key_to_text(key);
        if *d == SeriesDecision::default() {
            self.conn().execute("DELETE FROM series_decisions WHERE key = ?1", [text])?;
            return Ok(());
        }
        let cadence = d.user_cadence.map(|c| serde_json::to_string(&c).expect("cadence serialises"));
        let anchor = d.user_anchor.map(|a| serde_json::to_string(&a).expect("anchor serialises"));
        self.conn().execute(
            "INSERT INTO series_decisions (key, decision, estimate_choice, user_name, user_amount_cents,
                 user_cadence, user_anchor, restored_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT (key) DO UPDATE SET decision = excluded.decision,
                 estimate_choice = excluded.estimate_choice, user_name = excluded.user_name,
                 user_amount_cents = excluded.user_amount_cents, user_cadence = excluded.user_cadence,
                 user_anchor = excluded.user_anchor, restored_at = excluded.restored_at",
            params![
                text,
                d.decision.as_str(),
                d.estimate.as_str(),
                d.user_name,
                d.user_amount.map(Money::cents),
                cadence,
                anchor,
                d.restored_at.map(fmt_date),
            ],
        )?;
        Ok(())
    }

    /// "Merge with…": `from` maps to `into`.
    pub fn series_merges(&self) -> Result<HashMap<SeriesKey, SeriesKey>, StoreError> {
        let mut st = self.conn().prepare("SELECT key, target_key FROM series_merges")?;
        let rows = st.query_map([], |r| {
            Ok((key_from_text(&r.get::<_, String>(0)?)?, key_from_text(&r.get::<_, String>(1)?)?))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Merges `from` into `into`. Keys that pointed at `from` follow it, so chains never form.
    pub fn merge_series(&mut self, from: &SeriesKey, into: &SeriesKey) -> Result<(), StoreError> {
        if from == into {
            return Ok(());
        }
        let (from, into) = (key_to_text(from), key_to_text(into));
        let tx = self.conn_mut().transaction()?;
        tx.execute("UPDATE series_merges SET target_key = ?2 WHERE target_key = ?1", params![from, into])?;
        tx.execute(
            "INSERT INTO series_merges (key, target_key) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET target_key = excluded.target_key",
            params![from, into],
        )?;
        tx.execute("DELETE FROM series_merges WHERE key = target_key", [])?;
        tx.commit()?;
        Ok(())
    }

    pub fn unmerge_series(&self, key: &SeriesKey) -> Result<(), StoreError> {
        self.conn().execute("DELETE FROM series_merges WHERE key = ?1", [key_to_text(key)])?;
        Ok(())
    }

    pub fn member_overrides(&self) -> Result<MemberOverrides, StoreError> {
        let mut st = self.conn().prepare("SELECT tx_id, target_key FROM series_member_overrides")?;
        let rows = st.query_map([], |r| Ok((TransactionId(r.get(0)?), r.get::<_, Option<String>>(1)?)))?;
        let mut out = MemberOverrides::default();
        for row in rows {
            let (tx, target) = row?;
            match target {
                Some(t) => {
                    out.reassigned.insert(tx, key_from_text(&t)?);
                }
                None => {
                    out.excluded.insert(tx);
                }
            }
        }
        Ok(out)
    }

    /// `None` takes the transaction out of every series; `Some` moves it to that series.
    pub fn set_member_override(&self, tx: TransactionId, target: Option<&SeriesKey>) -> Result<(), StoreError> {
        self.conn().execute(
            "INSERT INTO series_member_overrides (tx_id, target_key) VALUES (?1, ?2)
             ON CONFLICT (tx_id) DO UPDATE SET target_key = excluded.target_key",
            params![tx.0, target.map(key_to_text)],
        )?;
        Ok(())
    }

    pub fn clear_member_override(&self, tx: TransactionId) -> Result<(), StoreError> {
        self.conn().execute("DELETE FROM series_member_overrides WHERE tx_id = ?1", [tx.0])?;
        Ok(())
    }

    /// The user's own series ("Make recurring"): key with part → rule.
    pub fn series_rules(&self) -> Result<HashMap<SeriesKey, SeriesRule>, StoreError> {
        let mut st = self
            .conn()
            .prepare("SELECT key, cadence, auto_cadence, min_cents, max_cents, purpose, amount FROM series_rules")?;
        let rows = st.query_map([], |r| {
            let key = key_from_text(&r.get::<_, String>(0)?)?;
            let cadence = json_col(Some(r.get::<_, String>(1)?))?.expect("value given");
            let amount = r.get::<_, String>(6)?;
            let rule = SeriesRule {
                cadence,
                auto: r.get(2)?,
                min_cents: r.get(3)?,
                max_cents: r.get(4)?,
                purpose: r.get(5)?,
                amount: RuleAmount::parse(&amount).ok_or_else(|| {
                    rusqlite::Error::FromSqlConversionFailure(6, rusqlite::types::Type::Text, amount.into())
                })?,
            };
            Ok((key, rule))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// "Create series": stores a user series in one transaction and confirms it (the user said it
    /// recurs). The series it replaces go with everything decided about them; the selected
    /// bookings come back if the user had taken them out of every series; bookings the rule would
    /// take that the user left out are taken out of every series.
    pub fn save_user_series(&mut self, s: &NewUserSeries) -> Result<(), StoreError> {
        let text = key_to_text(s.key);
        let cadence = serde_json::to_string(&s.rule.cadence).expect("cadence serialises");
        let tx = self.conn_mut().transaction()?;
        for old in s.replaces.iter().filter(|k| *k != s.key) {
            delete_rule(&tx, &key_to_text(old))?;
        }
        tx.execute(
            "INSERT INTO series_rules (key, cadence, auto_cadence, min_cents, max_cents, purpose, amount)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (key) DO UPDATE SET cadence = excluded.cadence, auto_cadence = excluded.auto_cadence,
                 min_cents = excluded.min_cents, max_cents = excluded.max_cents, purpose = excluded.purpose,
                 amount = excluded.amount",
            params![
                text,
                cadence,
                s.rule.auto,
                s.rule.min_cents,
                s.rule.max_cents,
                s.rule.purpose,
                s.rule.amount.as_str()
            ],
        )?;
        tx.execute(
            "INSERT INTO series_decisions (key, decision) VALUES (?1, 'confirmed')
             ON CONFLICT (key) DO UPDATE SET decision = 'confirmed'",
            [&text],
        )?;
        for id in s.include {
            tx.execute("DELETE FROM series_member_overrides WHERE tx_id = ?1 AND target_key IS NULL", [id.0])?;
        }
        for id in s.exclude {
            tx.execute(
                "INSERT INTO series_member_overrides (tx_id, target_key) VALUES (?1, NULL)
                 ON CONFLICT (tx_id) DO UPDATE SET target_key = NULL",
                [id.0],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Deletes a user series with everything decided about it.
    pub fn delete_series_rule(&mut self, key: &SeriesKey) -> Result<(), StoreError> {
        let tx = self.conn_mut().transaction()?;
        delete_rule(&tx, &key_to_text(key))?;
        tx.commit()?;
        Ok(())
    }
}

/// A user series to store ("Create series").
#[derive(Clone, Copy, Debug)]
pub struct NewUserSeries<'a> {
    pub key: &'a SeriesKey,
    pub rule: &'a SeriesRule,
    /// The selected bookings.
    pub include: &'a [TransactionId],
    /// Bookings the rule would take that the user did not select.
    pub exclude: &'a [TransactionId],
    /// The user's series the selected bookings belonged to.
    pub replaces: &'a [SeriesKey],
}

fn delete_rule(tx: &rusqlite::Transaction, key: &str) -> rusqlite::Result<()> {
    tx.execute("DELETE FROM series_rules WHERE key = ?1", [key])?;
    tx.execute("DELETE FROM series_decisions WHERE key = ?1", [key])?;
    tx.execute("DELETE FROM series_merges WHERE key = ?1 OR target_key = ?1", [key])?;
    // Bookings moved into it go back to detection, or they would form a series under its key.
    tx.execute("DELETE FROM series_member_overrides WHERE target_key = ?1", [key])?;
    Ok(())
}
