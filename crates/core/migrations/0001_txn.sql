CREATE TABLE txn (
    id           TEXT PRIMARY KEY,
    account      TEXT NOT NULL,
    date         TEXT NOT NULL,
    amount_minor INTEGER NOT NULL,
    currency     TEXT NOT NULL,
    direction    TEXT NOT NULL,
    source       TEXT NOT NULL,
    status       TEXT NOT NULL,
    narration    TEXT NOT NULL,
    rrn          TEXT,
    category     TEXT,
    notes        TEXT,
    line_key     TEXT,
    updated_hlc  TEXT NOT NULL DEFAULT '',
    deleted      INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX txn_account_date ON txn (account, date);
CREATE INDEX txn_rrn ON txn (rrn);
