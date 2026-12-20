-- New users start with no accounts: the five seeded in 0002 were the first owner's own banks.
-- Only untouched seeds go (zero opening balance, nothing references them), so nobody's data changes.
DELETE FROM money_account
WHERE name IN ('SBI','Bank of Baroda','Kerala Gramin Bank','Cash','UPI Lite')
  AND opening_minor = 0
  AND NOT EXISTS (SELECT 1 FROM txn t WHERE t.account = money_account.name COLLATE NOCASE)
  AND NOT EXISTS (SELECT 1 FROM money_transfer m
                  WHERE m.from_account = money_account.name COLLATE NOCASE
                     OR m.to_account = money_account.name COLLATE NOCASE)
  AND NOT EXISTS (SELECT 1 FROM bill_item b WHERE b.account = money_account.name COLLATE NOCASE)
  AND NOT EXISTS (SELECT 1 FROM invest_holding i WHERE i.account = money_account.name COLLATE NOCASE);
