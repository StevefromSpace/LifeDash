# Changelog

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
