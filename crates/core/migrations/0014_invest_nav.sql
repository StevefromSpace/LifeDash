-- Daily NAV for mutual funds. Additive only.
-- amfi_code links a holding to an AMFI scheme ('' = not linked, valued by hand as before).
ALTER TABLE invest_holding ADD COLUMN amfi_code TEXT NOT NULL DEFAULT '';
-- Cache of the latest NAV of every AMFI scheme (replaced daily; used for the search box). Not backed up.
CREATE TABLE invest_scheme (
    amfi_code TEXT PRIMARY KEY,
    name      TEXT NOT NULL,
    nav_micro INTEGER NOT NULL,
    nav_date  TEXT NOT NULL
);
-- NAV history of linked schemes only (one row per scheme per day), NAV in millionths of a rupee.
CREATE TABLE invest_nav (
    amfi_code TEXT NOT NULL,
    date      TEXT NOT NULL,
    nav_micro INTEGER NOT NULL,
    PRIMARY KEY (amfi_code, date)
);
