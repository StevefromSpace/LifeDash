-- Optional fixed Save amount (paise). NULL = use saved_pct of income. Additive: old rows/versions unaffected.
ALTER TABLE money_plan ADD COLUMN saved_fixed_minor INTEGER CHECK (saved_fixed_minor IS NULL OR saved_fixed_minor >= 0);
