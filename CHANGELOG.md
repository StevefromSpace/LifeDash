# Changelog

## 0.0.9
Adds new tables and columns only; existing data opens as before (a backup is taken first).
- New: link a mutual fund to its AMFI scheme (Edit a holding, "Daily NAV") and value it daily. The desktop app downloads the public AMFI NAV file about daily, even with no fund linked (it fills the fund search). No app data is sent; AMFI sees your IP address, as with any website. If the download fails, the last NAV stays and the page shows its date.
- New: Invest shows value, gain and a growth chart (1M / 6M / 1Y / All) built from the daily NAV. History starts the day you link a fund.
- A linked fund is valued only when every contribution has its units, so enter the units bought on each contribution ("Save units"); otherwise it shows "waiting for units/NAV", or its last value with a "units missing" note. Values you type yourself are never replaced by a NAV.
- Invest is now its own item in the sidebar instead of a tab inside Money (contributions still debit a Money account). Old #/invest links keep working.
- New: "Total units held" in a holding's Edit dialog. Enter your total once and the units left unfilled on contributions are worked out (split by amount); nothing is overwritten. Refused if every contribution already has units.
- Removed the "Record this month's SIPs" button: it logged contributions without units, which broke the value maths. Log each contribution with its units instead (SIP amount and day stay on a holding as a reminder; nothing already recorded changes).
- The backup (Excel export) includes the NAV history of linked funds. Restoring a backup made with 0.0.8 unlinks the funds in it; link them again.

## 0.0.8
No database changes; existing data opens as before.
- Fixed: a SIP you delete no longer comes back when "Record SIPs" runs again.
- Fixed: budgets now subtract refunds in the same category (never below zero).
- Fixed: Excel backup failed for notes over 32,767 characters; notes are now limited to 30,000.
- Bills: a bill needs a paid-from account, and "Mark paid" works any time (pay early and the next due date moves on).
- Deleting a category now says its monthly budget is removed too.
- Adding the identical entry twice within 3 seconds is refused (guards double-clicks and retries).
- The app shows a notice (bottom of the menu) when an update is available or installed and waiting for a restart.

## 0.0.7
No database changes; existing data opens as before.
- Today page redesigned: numbers are a compact grid of module cards (details on hover), then the timeline and a smaller calendar, all aligned and fitting one screen.
- Investments: holdings can now be edited (name, type, SIP amount and day, status, debit account, note) and deleted. Delete asks first and also removes the holding's contributions, values, plans and their money entries; set status to stopped to keep history.

## 0.0.6
Money correctness fixes (no database changes; existing data opens as before).
- Fixed: after deleting a bill's payment, paying it again recorded nothing, so Spent was too low. The payment is now restored.
- Fixed: editing a bank debit to the Income category turned it into a credit and moved the balance by twice its amount.
- Fixed: editing a bill due on a short month (e.g. Feb 28 for a "31st" bill) moved it to the 28th for good; it now returns to the 31st.
- Fixed: a SIP added after the latest value no longer shows as a loss; Gain compares the value with what was invested up to that date.
- Fixed: "Record SIPs" no longer books SIPs dated in the future.
- `Transfer` can no longer be picked as a category in quick-add or edit (use the Transfer form); budgets can only be set for spending categories.
- Category rename now also moves rows typed in a different case, and allows case-only renames (Pets to pets).
- Today cards show paise (₹99.99, not ₹99); the Year page rejects absurd years instead of crashing.
- Excel restore now checks every row inside the import and undoes everything if one is unreadable (before, a bad bill date could break Bills and Today for good). Old backups with a bill amount of 0 or less, or an unparseable date, are now refused.
- `docs/NUMBERS.md`: "Saved this year" corrected; Invested, Value and Invest Gain added.

## 0.0.5
- Excel backup now includes bills, IOUs, investments, gym, weight, goals, tasks, notes and reading (before, restoring lost them). A test fails if a new table is not covered.
- A safety copy (`backups/pre-restore.db`) is made before every Excel import; the import size limit is 32 MiB and the unzip limit counts real bytes.
- The app refuses to open next to an older background server and says how to remove it.
- Double-tapping Log/Add can no longer post twice; failed task toggles reset; notes edit in a dialog (keeps line breaks); money rows work from the keyboard.
- A notice appears once if two databases exist (install folder and AppData).
- CI and release run the UI tests; release actions are pinned to commit SHAs; the old PowerShell scripts are marked dev-only.

## 0.0.4
- Fixed: changing the category of a bank credit could turn it into a debit and move the balance by twice its amount.
- Equal-amount debits and credits across your accounts are no longer auto-labelled Transfer (it could hide real money); use the Transfer entry.
- Daily backups are written to a temporary file, checked and then renamed; old `pre-update` copies are pruned.
- Excel import refuses files that unzip to more than 256 MiB.
- Release check now also compares the Cargo versions with the tag.
- Removed dead statement-reconcile code; docs corrected (no encryption, no statement import).

## 0.0.3
- Accounts can be renamed, set to any balance (including 0) or deleted; no default accounts for new users.
- Version shown bottom-left.

## 0.0.2
- Dependency updates only (used to test automatic updates).

## 0.0.1
- First Windows release: Today, Money, bills, investments, gym and weight, goals, tasks, notes, reading.
- Installer lets you pick the install folder; all data (database, backups, web view cache) stays in its `data` subfolder (falls back to `%APPDATA%\LifeDash`); daily backups; Excel export and import.
- Automatic updates (signed), with a backup taken before each one.
