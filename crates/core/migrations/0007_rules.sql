-- Payee rules: if a txn's narration contains `pattern` (any case), it gets `category`.
-- Applied only to uncategorised rows, so a choice the owner made is never overwritten.
CREATE TABLE money_rule (
    pattern  TEXT PRIMARY KEY COLLATE NOCASE,
    category TEXT NOT NULL REFERENCES money_category (name)
);

-- Money moved between the owner's own accounts: not spend, not income.
INSERT OR IGNORE INTO money_category (name, sort) VALUES ('Transfer', 19);

INSERT INTO money_rule (pattern, category) VALUES
 ('groww','Investment'),('zerodha','Investment'),('kuvera','Investment'),
 ('paytm money','Investment'),('icici pru','Investment'),('sbi mutual','Investment'),
 ('sbimf','Investment'),('mutual fund','Investment'),('bse star','Investment'),
 ('bsestar','Investment'),('indian clearing','Investment'),('iccl','Investment'),
 ('nach','Investment');
