-- add-fints-sync, design D7: the format the bank offers for each of a connection's accounts, as
-- reported by its last dialog, so the connection's card can tell which accounts can be fetched
-- without asking the bank. NULL: the bank offers neither CAMT nor MT940.
ALTER TABLE bank_connection_accounts ADD COLUMN format TEXT CHECK (format IN ('camt', 'mt940'));
