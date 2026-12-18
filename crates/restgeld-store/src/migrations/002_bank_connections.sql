-- add-fints-sync, design D7: bank connections over FinTS. Adds to the schema of 0.1.0 and
-- changes nothing in it.

CREATE TABLE bank_connections (
    id INTEGER PRIMARY KEY,
    blz TEXT NOT NULL,
    -- As connected, for a bank that later leaves the directory.
    bank_name TEXT NOT NULL,
    login_name TEXT NOT NULL,
    -- Only ever set in an encrypted database (Store::set_pin); cleared when encryption is
    -- turned off.
    pin TEXT,
    -- The bank session of the FinTS library as JSON (system ID, bank parameters, approval
    -- method); NULL until the first dialog, and again when it cannot be read after an update.
    session TEXT,
    last_fetch_at TEXT,
    last_fetch_outcome TEXT,
    UNIQUE (blz, login_name)
) STRICT;

-- The accounts a bank reports for a connection, and which of them the user wants fetched.
CREATE TABLE bank_connection_accounts (
    connection_id INTEGER NOT NULL REFERENCES bank_connections(id) ON DELETE CASCADE,
    -- IBAN, otherwise the bank's account number: what ties it to accounts.identifier.
    identifier TEXT NOT NULL,
    product_name TEXT,
    selected INTEGER NOT NULL DEFAULT 0,
    last_fetch_at TEXT,
    -- The format the bank offers for this account, as its last dialog reported it, so the card
    -- can tell which accounts can be fetched without asking the bank. NULL: neither of the two.
    format TEXT CHECK (format IN ('camt', 'mt940')),
    UNIQUE (connection_id, identifier)
) STRICT;

-- The format of an account's first fetch stays its format. On the account, not the connection,
-- so that it survives removing the connection: an account fetched as MT940 never takes files.
ALTER TABLE accounts ADD COLUMN fetched_as TEXT CHECK (fetched_as IN ('camt', 'mt940'));
