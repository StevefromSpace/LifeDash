# Changelog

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
