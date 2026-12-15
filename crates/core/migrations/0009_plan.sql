-- Money plan: one saved-first percentage and money goals. Everything else (Left this month,
-- set-asides) is derived from txn + bill_item on read, so nothing here can drift from the ledger.
CREATE TABLE money_plan (
    id        INTEGER PRIMARY KEY CHECK (id = 1),
    saved_pct INTEGER NOT NULL DEFAULT 10 CHECK (saved_pct BETWEEN 0 AND 100)
);
INSERT INTO money_plan (id, saved_pct) VALUES (1, 10);

CREATE TABLE money_goal (
    id            TEXT PRIMARY KEY,
    name          TEXT NOT NULL,
    target_minor  INTEGER NOT NULL CHECK (target_minor > 0),
    monthly_minor INTEGER NOT NULL CHECK (monthly_minor > 0),
    start_month   TEXT NOT NULL,           -- YYYY-MM, first month that sets money aside
    deleted       INTEGER NOT NULL DEFAULT 0
);
