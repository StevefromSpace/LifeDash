CREATE TABLE goal_goal (
    id           TEXT PRIMARY KEY,
    title        TEXT NOT NULL,
    area         TEXT NOT NULL,
    unit         TEXT NOT NULL,
    start_value  INTEGER NOT NULL,
    target_value INTEGER NOT NULL,
    start_date   TEXT NOT NULL,
    deadline     TEXT,
    status       TEXT NOT NULL DEFAULT 'active',
    why          TEXT NOT NULL DEFAULT '',
    source       TEXT NOT NULL DEFAULT 'manual',
    updated_hlc  TEXT NOT NULL DEFAULT '',
    deleted      INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE goal_progress (
    id          TEXT PRIMARY KEY,
    goal_id     TEXT NOT NULL REFERENCES goal_goal (id),
    date        TEXT NOT NULL,
    value       INTEGER NOT NULL,
    updated_hlc TEXT NOT NULL DEFAULT '',
    deleted     INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX goal_progress_goal ON goal_progress (goal_id, date);
CREATE TABLE goal_milestone (
    id          TEXT PRIMARY KEY,
    goal_id     TEXT NOT NULL REFERENCES goal_goal (id),
    title       TEXT NOT NULL,
    done        INTEGER NOT NULL DEFAULT 0,
    updated_hlc TEXT NOT NULL DEFAULT '',
    deleted     INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE task_task (
    id          TEXT PRIMARY KEY,
    title       TEXT NOT NULL,
    due         TEXT,
    priority    TEXT NOT NULL DEFAULT 'normal',
    done        INTEGER NOT NULL DEFAULT 0,
    done_on     TEXT,
    recur       TEXT,
    updated_hlc TEXT NOT NULL DEFAULT '',
    deleted     INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE note_note (
    id          TEXT PRIMARY KEY,
    title       TEXT NOT NULL,
    body        TEXT NOT NULL DEFAULT '',
    tags        TEXT NOT NULL DEFAULT '',
    pinned      INTEGER NOT NULL DEFAULT 0,
    updated     TEXT NOT NULL,
    updated_hlc TEXT NOT NULL DEFAULT '',
    deleted     INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE reading_item (
    id          TEXT PRIMARY KEY,
    title       TEXT NOT NULL,
    author      TEXT NOT NULL DEFAULT '',
    kind        TEXT NOT NULL DEFAULT 'book',
    status      TEXT NOT NULL DEFAULT 'want',
    pages_total INTEGER NOT NULL DEFAULT 0,
    pages_read  INTEGER NOT NULL DEFAULT 0,
    rating      INTEGER,
    notes       TEXT NOT NULL DEFAULT '',
    updated_hlc TEXT NOT NULL DEFAULT '',
    deleted     INTEGER NOT NULL DEFAULT 0
);
