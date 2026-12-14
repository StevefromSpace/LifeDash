-- Pots budgeting: money already in the bank is split into pots; spends drain them.
CREATE TABLE money_pot (
    name TEXT PRIMARY KEY COLLATE NOCASE,
    sort INTEGER NOT NULL,
    plan_minor INTEGER NOT NULL DEFAULT 0 CHECK (plan_minor >= 0)
);
INSERT INTO money_pot (name, sort) VALUES
    ('Invest', 1), ('Bills & Recharge', 2), ('Food', 3), ('Snacks', 4),
    ('Travel', 5), ('Shopping & Wants', 6), ('Family', 7), ('Buffer', 8);

CREATE TABLE money_pot_cat (
    category TEXT PRIMARY KEY COLLATE NOCASE,
    pot TEXT NOT NULL REFERENCES money_pot(name)
);
INSERT INTO money_pot_cat (category, pot) VALUES
    ('Food', 'Food'), ('Snacks', 'Snacks'), ('Drinks', 'Snacks'), ('Travel', 'Travel'),
    ('Shopping', 'Shopping & Wants'), ('Tech', 'Shopping & Wants'), ('Print', 'Shopping & Wants'),
    ('Gym', 'Shopping & Wants'), ('Recharge', 'Bills & Recharge'), ('Subscriptions', 'Bills & Recharge'),
    ('Debt', 'Bills & Recharge'), ('Family', 'Family'), ('Donation', 'Family'),
    ('Health', 'Buffer'), ('Other', 'Buffer'), ('Investment', 'Invest');

-- from_pot NULL = from "to fill" money; to_pot NULL = back to "to fill".
CREATE TABLE money_pot_move (
    id INTEGER PRIMARY KEY,
    date TEXT NOT NULL,
    from_pot TEXT REFERENCES money_pot(name),
    to_pot TEXT REFERENCES money_pot(name),
    amount_minor INTEGER NOT NULL CHECK (amount_minor > 0),
    kind TEXT NOT NULL CHECK (kind IN ('fill', 'cover', 'sweep', 'move'))
);
