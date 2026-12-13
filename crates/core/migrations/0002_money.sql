-- Money extensions: categories + aliases, accounts, transfers, income sources, budgets, yearly carry-over.
-- txn.account stays the account NAME (TEXT), so old rows (e.g. "manual") keep working.
CREATE TABLE money_category (
    name TEXT PRIMARY KEY COLLATE NOCASE,
    sort INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE money_alias (
    alias    TEXT PRIMARY KEY COLLATE NOCASE,
    category TEXT NOT NULL REFERENCES money_category(name)
);
CREATE TABLE money_account (
    name          TEXT PRIMARY KEY COLLATE NOCASE,
    kind          TEXT NOT NULL CHECK (kind IN ('bank','cash','wallet')),
    opening_minor INTEGER NOT NULL DEFAULT 0,
    opening_date  TEXT NOT NULL DEFAULT '2000-01-01'
);
-- Money moved between own accounts. Never spend or income.
CREATE TABLE money_transfer (
    id           TEXT PRIMARY KEY,
    date         TEXT NOT NULL,
    from_account TEXT NOT NULL,
    to_account   TEXT NOT NULL,
    amount_minor INTEGER NOT NULL CHECK (amount_minor > 0),
    note         TEXT NOT NULL DEFAULT '',
    deleted      INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX money_transfer_date ON money_transfer (date);
CREATE TABLE money_income_source (
    txn_id TEXT PRIMARY KEY,
    source TEXT NOT NULL
);
CREATE TABLE money_budget (
    category     TEXT PRIMARY KEY COLLATE NOCASE,
    amount_minor INTEGER NOT NULL CHECK (amount_minor > 0)
);
-- Amount carried into `year` from the year before (owner-typed).
CREATE TABLE money_year (
    year        INTEGER PRIMARY KEY,
    carry_minor INTEGER NOT NULL
);

INSERT INTO money_category (name, sort) VALUES
 ('Food',1),('Snacks',2),('Drinks',3),('Shopping',4),('Travel',5),('Recharge',6),
 ('Subscriptions',7),('Gym',8),('Print',9),('Tech',10),('Health',11),('Family',12),
 ('Donation',13),('Debt',14),('Cash',15),('Investment',16),('Income',17),('Other',18);

INSERT INTO money_alias (alias, category) VALUES
 ('Snack','Snacks'),('Snack+Drink','Snacks'),('Snacks+Drink','Snacks'),('Snack+Drinks','Snacks'),
 ('Snacks+Drinks','Snacks'),('Drink&Snack','Snacks'),('Drink','Drinks'),
 ('Swiggy','Food'),('Zepto','Food'),('Instamart','Food'),('KFC','Food'),
 ('Amazon','Shopping'),('Flipkart','Shopping'),
 ('Bus','Travel'),('Bus_ticket','Travel'),('Auto','Travel'),('Metro','Travel'),
 ('Vi','Recharge'),('Jio','Recharge'),('Airtel','Recharge'),('Vi_Recharge','Recharge'),('MobileRecharge','Recharge'),
 ('YT','Subscriptions'),('YouTube','Subscriptions'),('Netflix','Subscriptions'),('Spotify','Subscriptions');

INSERT INTO money_account (name, kind) VALUES
 ('SBI','bank'),('Bank of Baroda','bank'),('Kerala Gramin Bank','bank'),('Cash','cash'),('UPI Lite','wallet');
