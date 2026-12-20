-- Investments. Money is paise (*_minor); units are milli-units (thousandths) as integers.
CREATE TABLE invest_holding (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    kind        TEXT NOT NULL,
    note        TEXT NOT NULL DEFAULT '',
    sip_minor   INTEGER NOT NULL DEFAULT 0,
    sip_day     INTEGER NOT NULL DEFAULT 1,
    status      TEXT NOT NULL,
    account     TEXT NOT NULL DEFAULT '',
    deleted     INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE invest_contrib (
    id           TEXT PRIMARY KEY,
    holding_id   TEXT NOT NULL REFERENCES invest_holding(id),
    date         TEXT NOT NULL,
    amount_minor INTEGER NOT NULL,
    units_milli  INTEGER,
    sip_month    TEXT,
    deleted      INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX invest_contrib_holding ON invest_contrib (holding_id, date);
-- one auto-recorded SIP per fund per month (soft-deleted rows don't count)
CREATE UNIQUE INDEX invest_contrib_sip ON invest_contrib (holding_id, sip_month)
    WHERE sip_month IS NOT NULL AND deleted = 0;
CREATE TABLE invest_value (
    id           TEXT PRIMARY KEY,
    holding_id   TEXT NOT NULL REFERENCES invest_holding(id),
    date         TEXT NOT NULL,
    value_minor  INTEGER NOT NULL,
    deleted      INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX invest_value_holding ON invest_value (holding_id, date);
CREATE TABLE invest_plan (
    id          TEXT PRIMARY KEY,
    holding_id  TEXT NOT NULL REFERENCES invest_holding(id),
    date        TEXT NOT NULL,
    note        TEXT NOT NULL,
    done        INTEGER NOT NULL DEFAULT 0,
    deleted     INTEGER NOT NULL DEFAULT 0
);
