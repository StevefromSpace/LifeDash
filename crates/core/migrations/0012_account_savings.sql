-- Savings accounts: a flag, not a new kind (kind has a CHECK, changing it needs a table rebuild).
-- Transfers into/out of them are already neither income nor spend.
ALTER TABLE money_account ADD COLUMN is_savings INTEGER NOT NULL DEFAULT 0 CHECK (is_savings IN (0,1));
