CREATE TABLE bill_item (
    id           TEXT PRIMARY KEY,
    name         TEXT NOT NULL,
    amount_minor INTEGER NOT NULL,
    category     TEXT NOT NULL,
    account      TEXT NOT NULL,
    cycle        TEXT NOT NULL,            -- monthly | yearly | days | once
    cycle_n      INTEGER NOT NULL DEFAULT 1, -- N for 'days'
    next_due     TEXT NOT NULL,
    anchor_day   INTEGER NOT NULL,         -- day-of-month to return to after short months
    end_date     TEXT,
    remind_days  INTEGER NOT NULL DEFAULT 3,
    active       INTEGER NOT NULL DEFAULT 1,
    note         TEXT,
    deleted      INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX bill_item_due ON bill_item (active, next_due);

CREATE TABLE iou_person (
    id      TEXT PRIMARY KEY,
    name    TEXT NOT NULL UNIQUE COLLATE NOCASE,
    deleted INTEGER NOT NULL DEFAULT 0
);

-- Signed effect on "they owe you" is derived from kind: lent, repaid_out, forgiven add; borrowed,
-- repaid_in, forgave subtract. Nothing here touches the txn table.
CREATE TABLE iou_entry (
    id           TEXT PRIMARY KEY,
    person_id    TEXT NOT NULL REFERENCES iou_person(id),
    date         TEXT NOT NULL,
    kind         TEXT NOT NULL,
    amount_minor INTEGER NOT NULL,
    note         TEXT,
    deleted      INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX iou_entry_person ON iou_entry (person_id, date);
