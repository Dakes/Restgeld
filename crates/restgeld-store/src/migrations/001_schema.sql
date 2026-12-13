-- The schema of the first release (0.1.0). Released: never edit this file, every change is a new
-- migration appended in db.rs. Dates are ISO text, amounts INTEGER cents.

CREATE TABLE meta (key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL) STRICT;

-- add-camt-import, design D3 ------------------------------------------------------------------

CREATE TABLE accounts (
    id INTEGER PRIMARY KEY,
    identifier TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('checking', 'credit_card', 'other')),
    settlement_account_id INTEGER REFERENCES accounts(id) ON DELETE SET NULL,
    settlement_counterparty TEXT,
    -- ISO 4217 code from the file that created the account; no default, so it is never guessed.
    currency TEXT NOT NULL
) STRICT;

CREATE TABLE imports (
    id INTEGER PRIMARY KEY,
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    file_name TEXT NOT NULL,
    archive_name TEXT,
    file_sha256 TEXT NOT NULL,
    imported_at TEXT NOT NULL,
    read INTEGER NOT NULL,
    new INTEGER NOT NULL,
    duplicate INTEGER NOT NULL,
    pending_skipped INTEGER NOT NULL
) STRICT;

CREATE TABLE transactions (
    id INTEGER PRIMARY KEY,
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    booking_date TEXT NOT NULL,
    value_date TEXT,
    amount_cents INTEGER NOT NULL,
    currency TEXT NOT NULL,
    counterparty_name TEXT,
    counterparty_iban TEXT,
    ultimate_counterparty TEXT,
    creditor_id TEXT,
    mandate_ref TEXT,
    end_to_end_id TEXT,
    bank_ref TEXT,
    remittance TEXT,
    entry_info TEXT,
    bank_tx_code TEXT,
    purpose_code TEXT,
    fingerprint TEXT NOT NULL,
    ordinal INTEGER NOT NULL,
    import_id INTEGER REFERENCES imports(id) ON DELETE SET NULL,
    is_transfer INTEGER NOT NULL DEFAULT 0,
    UNIQUE (account_id, fingerprint, ordinal)
) STRICT;

CREATE INDEX transactions_by_date ON transactions (booking_date);
CREATE INDEX transactions_by_amount ON transactions (amount_cents, booking_date);

CREATE TABLE balances (
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    date TEXT NOT NULL,
    amount_cents INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('closing', 'interim', 'opening', 'manual')),
    -- When the bank created the export (YYYY-MM-DDTHH:MM:SS): a balance of the same date and
    -- kind from an older export does not replace one from a newer export. NULL for manual ones.
    created_at TEXT,
    UNIQUE (account_id, date, kind)
) STRICT;

CREATE TABLE transfer_links (
    tx_a INTEGER NOT NULL UNIQUE REFERENCES transactions(id) ON DELETE CASCADE,
    tx_b INTEGER NOT NULL UNIQUE REFERENCES transactions(id) ON DELETE CASCADE,
    origin TEXT NOT NULL CHECK (origin IN ('auto', 'manual'))
) STRICT;

-- A transaction is the peer of at most one transfer (tx_a and tx_b are unique only each alone).
CREATE TRIGGER transfer_links_one_per_transaction
BEFORE INSERT ON transfer_links
WHEN EXISTS (
    SELECT 1 FROM transfer_links
    WHERE tx_a IN (NEW.tx_a, NEW.tx_b) OR tx_b IN (NEW.tx_a, NEW.tx_b)
)
BEGIN
    SELECT RAISE(ABORT, 'transaction already linked as a transfer');
END;

-- Manual "this is not a transfer" decisions; never relinked automatically.
CREATE TABLE transfer_overrides (
    tx_id INTEGER PRIMARY KEY REFERENCES transactions(id) ON DELETE CASCADE,
    state TEXT NOT NULL CHECK (state IN ('not_transfer'))
) STRICT;

-- add-recurrence-detection, design D4 ---------------------------------------------------------
-- Detected series are recomputed from the transactions on every change. Only what the user
-- decided is stored, keyed by the series key (JSON of restgeld_core::detect::SeriesKey).

CREATE TABLE series_decisions (
    key TEXT PRIMARY KEY NOT NULL,
    decision TEXT NOT NULL DEFAULT 'none' CHECK (decision IN ('none', 'confirmed', 'rejected')),
    estimate_choice TEXT NOT NULL DEFAULT 'cautious' CHECK (estimate_choice IN ('average', 'cautious')),
    user_name TEXT,
    user_amount_cents INTEGER,
    user_cadence TEXT,
    user_anchor TEXT,
    restored_at TEXT
) STRICT;

-- "Merge with…": the series of `key` joins the series of `target_key`.
CREATE TABLE series_merges (
    key TEXT PRIMARY KEY NOT NULL,
    target_key TEXT NOT NULL
) STRICT;

-- A single transaction taken out of its series (target_key NULL) or moved to another one.
CREATE TABLE series_member_overrides (
    tx_id INTEGER PRIMARY KEY REFERENCES transactions(id) ON DELETE CASCADE,
    target_key TEXT
) STRICT;

-- "Make recurring": the user's own series (restgeld_core::detect::SeriesRule). `key` is the
-- counterparty's series key with the mean selected amount as part. Bookings of the counterparty
-- between min_cents and max_cents (magnitudes) whose remittance contains `purpose` (when set)
-- belong to it. `cadence` is the JSON of restgeld_core::detect::Cadence: the chosen rhythm, or with
-- auto_cadence the one found at creation, used while the bookings fit none.
CREATE TABLE series_rules (
    key TEXT PRIMARY KEY NOT NULL,
    cadence TEXT NOT NULL,
    auto_cadence INTEGER NOT NULL CHECK (auto_cadence IN (0, 1)),
    min_cents INTEGER NOT NULL CHECK (min_cents >= 0),
    max_cents INTEGER NOT NULL CHECK (max_cents >= min_cents),
    purpose TEXT,
    amount TEXT NOT NULL CHECK (amount IN ('mean', 'latest', 'highest'))
) STRICT;

-- add-balance-forecast, design D4 -------------------------------------------------------------

CREATE TABLE planned_entries (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    note TEXT NOT NULL DEFAULT '',
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('once', 'recurring', 'range')),
    amount_cents INTEGER,
    amount_min_cents INTEGER,
    amount_max_cents INTEGER,
    date TEXT,
    date_from TEXT,
    date_to TEXT,
    cadence TEXT,
    end_date TEXT,
    status TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open', 'done')),
    matched_tx INTEGER REFERENCES transactions(id) ON DELETE SET NULL,
    created_at TEXT NOT NULL
) STRICT;

CREATE TABLE planned_match_rejections (
    entry_id INTEGER NOT NULL REFERENCES planned_entries(id) ON DELETE CASCADE,
    tx_id INTEGER NOT NULL REFERENCES transactions(id) ON DELETE CASCADE,
    PRIMARY KEY (entry_id, tx_id)
) STRICT;
