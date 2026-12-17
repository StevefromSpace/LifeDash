CREATE TABLE gym_exercise (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL UNIQUE COLLATE NOCASE,
    muscle      TEXT NOT NULL,
    kind        TEXT NOT NULL CHECK (kind IN ('weight', 'bodyweight', 'cardio')),
    updated_hlc TEXT NOT NULL DEFAULT '',
    deleted     INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE gym_template (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    updated_hlc TEXT NOT NULL DEFAULT '',
    deleted     INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE gym_template_item (
    template_id TEXT NOT NULL REFERENCES gym_template (id),
    pos         INTEGER NOT NULL,
    exercise_id TEXT NOT NULL REFERENCES gym_exercise (id),
    sets        INTEGER NOT NULL,
    reps        INTEGER NOT NULL,
    PRIMARY KEY (template_id, pos)
);
-- weekday 0 = Monday .. 6 = Sunday; NULL template = rest day.
CREATE TABLE gym_plan (
    weekday     INTEGER PRIMARY KEY CHECK (weekday BETWEEN 0 AND 6),
    template_id TEXT REFERENCES gym_template (id)
);
CREATE TABLE gym_session (
    id          TEXT PRIMARY KEY,
    date        TEXT NOT NULL,
    template_id TEXT REFERENCES gym_template (id),
    note        TEXT NOT NULL DEFAULT '',
    updated_hlc TEXT NOT NULL DEFAULT '',
    deleted     INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX gym_session_date ON gym_session (date);
-- Weight in grams, distance in metres, duration in seconds.
CREATE TABLE gym_set (
    session_id  TEXT NOT NULL REFERENCES gym_session (id),
    pos         INTEGER NOT NULL,
    exercise_id TEXT NOT NULL REFERENCES gym_exercise (id),
    reps        INTEGER NOT NULL DEFAULT 0,
    weight_g    INTEGER NOT NULL DEFAULT 0,
    duration_s  INTEGER NOT NULL DEFAULT 0,
    distance_m  INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (session_id, pos)
);
CREATE INDEX gym_set_exercise ON gym_set (exercise_id);

INSERT INTO gym_exercise (id, name, muscle, kind) VALUES
    ('ex-bench-press', 'Bench press', 'Chest', 'weight'),
    ('ex-incline-db-press', 'Incline dumbbell press', 'Chest', 'weight'),
    ('ex-squat', 'Squat', 'Legs', 'weight'),
    ('ex-deadlift', 'Deadlift', 'Back', 'weight'),
    ('ex-overhead-press', 'Overhead press', 'Shoulders', 'weight'),
    ('ex-lateral-raise', 'Lateral raise', 'Shoulders', 'weight'),
    ('ex-pull-up', 'Pull-up', 'Back', 'bodyweight'),
    ('ex-lat-pulldown', 'Lat pulldown', 'Back', 'weight'),
    ('ex-barbell-row', 'Barbell row', 'Back', 'weight'),
    ('ex-bicep-curl', 'Bicep curl', 'Arms', 'weight'),
    ('ex-tricep-pushdown', 'Tricep pushdown', 'Arms', 'weight'),
    ('ex-leg-press', 'Leg press', 'Legs', 'weight'),
    ('ex-leg-curl', 'Leg curl', 'Legs', 'weight'),
    ('ex-lunges', 'Lunges', 'Legs', 'weight'),
    ('ex-calf-raise', 'Calf raise', 'Legs', 'weight'),
    ('ex-push-up', 'Push-up', 'Chest', 'bodyweight'),
    ('ex-dips', 'Dips', 'Chest', 'bodyweight'),
    ('ex-plank', 'Plank', 'Core', 'cardio'),
    ('ex-treadmill', 'Treadmill', 'Cardio', 'cardio'),
    ('ex-cycling', 'Cycling', 'Cardio', 'cardio'),
    ('ex-rowing', 'Rowing machine', 'Cardio', 'cardio');

-- One row per calendar day; every measurement optional.
CREATE TABLE health_log (
    date        TEXT PRIMARY KEY,
    weight_g    INTEGER,
    sleep_min   INTEGER,
    water_ml    INTEGER,
    steps       INTEGER,
    mood        INTEGER CHECK (mood IS NULL OR mood BETWEEN 1 AND 5),
    note        TEXT NOT NULL DEFAULT '',
    updated_hlc TEXT NOT NULL DEFAULT ''
);
-- key: water_ml | steps | sleep_min
CREATE TABLE health_target (
    key   TEXT PRIMARY KEY,
    value INTEGER NOT NULL
);
