-- Marks value rows calculated from a daily NAV (1); values typed by the user stay 0 and are never
-- changed by a NAV. Additive only: every existing row counts as typed.
ALTER TABLE invest_value ADD COLUMN from_nav INTEGER NOT NULL DEFAULT 0;
