-- AMFI NAV auto-valuation. NAV is fixed-point: nav_micro = rupees x 10^6 (INR 12.3456 -> 12345600).
ALTER TABLE invest_holding ADD COLUMN amfi_code TEXT;
-- NAVs only for schemes the owner linked (privacy: nothing else is kept).
CREATE TABLE invest_nav (
    scheme_code TEXT NOT NULL,
    date        TEXT NOT NULL,
    nav_micro   INTEGER NOT NULL,
    PRIMARY KEY (scheme_code, date)
);
-- Name search cache: replaced wholesale from the last downloaded NAVAll.txt.
CREATE TABLE amfi_scheme (
    scheme_code TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    isin        TEXT NOT NULL DEFAULT ''
);
