//! Planned entries and rejected match suggestions (add-balance-forecast design D4).

use std::collections::HashSet;

use chrono::NaiveDate;
use restgeld_core::{
    AccountId, Money, TransactionId,
    forecast::{Cadence, PlannedEntry, PlannedId, PlannedKind, PlannedStatus},
};
use rusqlite::{Row, params};

use crate::{
    Store, StoreError,
    ledger::{fmt_date, parse_date},
};

/// A stored entry and the day it was created (the matcher looks back 30 days from it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedRecord {
    pub entry: PlannedEntry,
    pub created_at: NaiveDate,
}

/// Flat column values of a [`PlannedKind`].
#[derive(Default)]
struct KindCols {
    kind: &'static str,
    amount: Option<i64>,
    min: Option<i64>,
    max: Option<i64>,
    date: Option<String>,
    from: Option<String>,
    to: Option<String>,
    cadence: Option<&'static str>,
    end: Option<String>,
}

fn kind_cols(kind: &PlannedKind) -> KindCols {
    match *kind {
        PlannedKind::Once { amount, date } => {
            KindCols { kind: "once", amount: Some(amount.cents()), date: Some(fmt_date(date)), ..KindCols::default() }
        }
        PlannedKind::Recurring { amount, cadence, first, end } => KindCols {
            kind: "recurring",
            amount: Some(amount.cents()),
            date: Some(fmt_date(first)),
            cadence: Some(cadence.as_str()),
            end: end.map(fmt_date),
            ..KindCols::default()
        },
        PlannedKind::Range { min, max, from, to } => KindCols {
            kind: "range",
            min: Some(min.cents()),
            max: Some(max.cents()),
            from: Some(fmt_date(from)),
            to: Some(fmt_date(to)),
            ..KindCols::default()
        },
    }
}

fn bad(what: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        0,
        rusqlite::types::Type::Text,
        format!("planned entry: missing or invalid {what}").into(),
    )
}

fn date_col(r: &Row, idx: usize, what: &str) -> rusqlite::Result<NaiveDate> {
    parse_date(&r.get::<_, Option<String>>(idx)?.ok_or_else(|| bad(what))?)
}

fn cents_col(r: &Row, idx: usize, what: &str) -> rusqlite::Result<Money> {
    r.get::<_, Option<i64>>(idx)?.map(Money::from_cents).ok_or_else(|| bad(what))
}

const COLS: &str = "id, name, note, account_id, kind, amount_cents, amount_min_cents, amount_max_cents, date, \
                    date_from, date_to, cadence, end_date, status, matched_tx, created_at";

fn record_from_row(r: &Row) -> rusqlite::Result<PlannedRecord> {
    let kind = match r.get::<_, String>(4)?.as_str() {
        "once" => PlannedKind::Once { amount: cents_col(r, 5, "amount")?, date: date_col(r, 8, "date")? },
        "recurring" => PlannedKind::Recurring {
            amount: cents_col(r, 5, "amount")?,
            cadence: r
                .get::<_, Option<String>>(11)?
                .as_deref()
                .and_then(Cadence::parse)
                .ok_or_else(|| bad("cadence"))?,
            first: date_col(r, 8, "date")?,
            end: r.get::<_, Option<String>>(12)?.as_deref().map(parse_date).transpose()?,
        },
        "range" => PlannedKind::Range {
            min: cents_col(r, 6, "min")?,
            max: cents_col(r, 7, "max")?,
            from: date_col(r, 9, "from")?,
            to: date_col(r, 10, "to")?,
        },
        _ => return Err(bad("kind")),
    };
    Ok(PlannedRecord {
        entry: PlannedEntry {
            id: PlannedId(r.get(0)?),
            name: r.get(1)?,
            note: r.get(2)?,
            account: AccountId(r.get(3)?),
            kind,
            status: if r.get::<_, String>(13)? == "done" { PlannedStatus::Done } else { PlannedStatus::Open },
            matched_tx: r.get::<_, Option<i64>>(14)?.map(TransactionId),
        },
        created_at: parse_date(&r.get::<_, String>(15)?)?,
    })
}

fn status_str(s: PlannedStatus) -> &'static str {
    match s {
        PlannedStatus::Open => "open",
        PlannedStatus::Done => "done",
    }
}

impl Store {
    /// All entries, open ones first, then by name.
    pub fn planned_entries(&self) -> Result<Vec<PlannedRecord>, StoreError> {
        let mut st = self.conn().prepare(&format!(
            "SELECT {COLS} FROM planned_entries ORDER BY status = 'done', name COLLATE NOCASE, id"
        ))?;
        Ok(st.query_map([], record_from_row)?.collect::<Result<_, _>>()?)
    }

    /// Inserts `entry` (its id is ignored) and returns the new id. The caller validates first.
    pub fn insert_planned(&self, entry: &PlannedEntry, created_at: NaiveDate) -> Result<PlannedId, StoreError> {
        let k = kind_cols(&entry.kind);
        self.conn().execute(
            "INSERT INTO planned_entries (name, note, account_id, kind, amount_cents, amount_min_cents,
                 amount_max_cents, date, date_from, date_to, cadence, end_date, status, matched_tx, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                entry.name,
                entry.note,
                entry.account.0,
                k.kind,
                k.amount,
                k.min,
                k.max,
                k.date,
                k.from,
                k.to,
                k.cadence,
                k.end,
                status_str(entry.status),
                entry.matched_tx.map(|t| t.0),
                fmt_date(created_at),
            ],
        )?;
        Ok(PlannedId(self.conn().last_insert_rowid()))
    }

    /// Replaces every field of an existing entry except its creation date.
    pub fn update_planned(&self, entry: &PlannedEntry) -> Result<(), StoreError> {
        let k = kind_cols(&entry.kind);
        self.conn().execute(
            "UPDATE planned_entries SET name = ?2, note = ?3, account_id = ?4, kind = ?5, amount_cents = ?6,
                 amount_min_cents = ?7, amount_max_cents = ?8, date = ?9, date_from = ?10, date_to = ?11,
                 cadence = ?12, end_date = ?13, status = ?14, matched_tx = ?15
             WHERE id = ?1",
            params![
                entry.id.0,
                entry.name,
                entry.note,
                entry.account.0,
                k.kind,
                k.amount,
                k.min,
                k.max,
                k.date,
                k.from,
                k.to,
                k.cadence,
                k.end,
                status_str(entry.status),
                entry.matched_tx.map(|t| t.0),
            ],
        )?;
        Ok(())
    }

    pub fn delete_planned(&self, id: PlannedId) -> Result<(), StoreError> {
        self.conn().execute("DELETE FROM planned_entries WHERE id = ?1", [id.0])?;
        Ok(())
    }

    /// Marks an entry done (optionally with its real booking) or open again.
    pub fn set_planned_status(
        &self,
        id: PlannedId,
        status: PlannedStatus,
        matched: Option<TransactionId>,
    ) -> Result<(), StoreError> {
        self.conn().execute(
            "UPDATE planned_entries SET status = ?2, matched_tx = ?3 WHERE id = ?1",
            params![id.0, status_str(status), matched.map(|t| t.0)],
        )?;
        Ok(())
    }

    pub fn planned_rejections(&self) -> Result<HashSet<(PlannedId, TransactionId)>, StoreError> {
        let mut st = self.conn().prepare("SELECT entry_id, tx_id FROM planned_match_rejections")?;
        let rows = st.query_map([], |r| Ok((PlannedId(r.get(0)?), TransactionId(r.get(1)?))))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Rejects a match suggestion: this transaction is never suggested for this entry again.
    pub fn reject_planned_match(&self, id: PlannedId, tx: TransactionId) -> Result<(), StoreError> {
        self.conn().execute(
            "INSERT OR IGNORE INTO planned_match_rejections (entry_id, tx_id) VALUES (?1, ?2)",
            params![id.0, tx.0],
        )?;
        Ok(())
    }
}
