-- Undoes 002_bank_connections.sql (Store::revert): the bank connections go, with every remembered
-- PIN and bank session, and so does the format an account was fetched in. Accounts and their
-- bookings stay.

DROP TABLE bank_connection_accounts;
DROP TABLE bank_connections;
ALTER TABLE accounts DROP COLUMN fetched_as;
