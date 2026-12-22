> NOTE: bank statement import (CSV/XLS/PDF, CAS) was removed 2026-12-15. Mentions below are historical plans, not current features.

# LifeDash: research and build plan

## Context
The repo is empty (only the initial commit). The goal is a personal life dashboard that runs on your laptop and is used from both the laptop browser and your phone. It covers money (logged automatically from bank SMS and checked against bank statements), investments, gym, health, calendar (synced with Google and Samsung), goals, bills and subscriptions, and tasks/notes/reading. Constraints:
- Rust.
- Local-first. AI runs on your machine with **no Ollama**: it is embedded in the binary.
- Multi-currency later (the owner is in India now; may work abroad in the future while investing in India).
- Updates can roll out continuously without ever losing existing data.

## Research findings

### 1. Money automation (India)
- **Account Aggregator**: needs a regulated FIU licence, so it can't be used for a personal app. Skip it.
- **SMS auto-logging (primary feed, removes manual entry)**:
  - The LifeDash Android app reads incoming SMS from bank/UPI senders directly (see §6).
  - Fallback if reading SMS directly ever fails: the open-source exelaguilar/sms-forwarder app (MIT) sends them to a local endpoint instead.
  - Per-bank regexes pull out amount, debit/credit, account last 4 digits, merchant/VPA, UPI ref/RRN, date and available balance.
  - SMS that don't match go to a "rejected" log, never silently dropped.
- **Statement import (source of truth)**:
  - Parse each bank's CSV/XLS/PDF export, including password-protected PDFs.
  - Ideas and regexes come from these projects (borrowed, not forked):
    - juneja-varun/expense-analyser (HDFC/ICICI)
    - chinnidiwakar/FinOS (SMS + statement reconciliation, India)
    - mahaverick/personal-finance (HDFC/Axis/IDFC)
    - usmslm102/local-finance (offline, plugin parsers)
  - Firefly III and Actual Budget can't read Indian formats without manual CSV work, so we build our own.
- **SMS ↔ statement reconciliation (no double counting)**:
  - An SMS creates a row with `source=sms, status=provisional`.
  - A statement line is matched to a provisional row by:
    - (1) the same UPI ref/RRN, otherwise
    - (2) same account + amount + direction, with dates within ±2 days (closest first).
  - When they match, the row becomes `confirmed`. The statement's date and narration win, and your category and notes are kept.
  - A statement line with no match is inserted as a missed SMS.
  - A provisional row that falls inside the statement period but matches nothing is flagged **needs review** (for example a reversed or failed UPI payment). It is never deleted automatically.
  - Every statement line gets a hash, so importing the same statement again changes nothing.
  - The balance computed from your rows is checked against the SMS "Avl bal" and the statement's closing balance.
- **Categorisation**:
  - Merchant rules first.
  - Changing a category teaches the app a new rule.
  - Local AI is the fallback.

### 2. Investments
- **Holdings**: import the CAS PDF.
  - CAMS/KFintech covers mutual funds; NSDL/CDSL covers demat holdings.
  - The parser is `casparser` (MIT). It is Python, so we run its CLI locally and read its JSON. This is the fastest route; porting it to Rust can wait.
- **NAVs**: download AMFI `NAVAll.txt` daily.
  - AMFI added Plan and Option columns on 19 Aug 2026, so the parser finds columns **by header name, not by position**.
  - mfapi.in has reportedly stopped updating, so use AMFI only.
- **Everything else**: FD, PPF, EPF and gold are entered by hand.
- **Outputs**: XIRR, asset allocation and a net worth timeline.

### 3. Calendar (Google + Samsung)
- **Google**: two-way sync through the Google Calendar API, using the OAuth "desktop app" flow. The refresh token is stored locally.
- **Samsung**: Samsung Calendar shows any Google account added on the phone, so syncing Google covers it. Samsung has no public API and no built-in CalDAV support.
- **Our own events**: bills, workouts and goal deadlines go to a dedicated "LifeDash" Google calendar, so they appear on both automatically.
- Note: events you sync are stored by Google. That's inherent to using their calendar. Money data never goes there, only the event titles you choose.

### 4. Local AI (embedded, no Ollama)
- **Engine**: the `mistralrs` crate, built into the app.
  - Pure Rust, loads GGUF models.
  - v0.9 claims faster CPU decoding than llama.cpp.
  - On Windows it runs on the CPU.
- **Model**: Qwen3-4B Q4 (about 2.5 GB), the realistic size for CPU-only use.
- **Packaging**:
  - It sits behind a cargo feature `ai` and a `trait Llm`, so the app builds and runs fully without it.
  - The model loads lazily on first use.
- **Uses**:
  - Categorise unknown merchants.
  - Parse SMS formats the regexes miss.
  - A monthly review.
  - Natural-language questions ("food spend in Oct?"), answered by generated SQL that runs on a **read-only** connection.

### 5. Updates without data loss
- **Migrations**:
  - Schema changes are `sqlx::migrate!()` migrations embedded in the binary and applied on startup.
  - Migrations are **additive only**: add tables and columns, never drop or rename in the same release. Old columns are removed only after a release that has already stopped using them.
- **Backups**:
  - Before applying any pending migration, take a consistent backup with `VACUUM INTO 'backups/lifedash-<version>-<ts>.db'`. Copying the raw file in WAL mode isn't safe.
  - A daily automatic backup also runs, keeping the last 30.
  - A backup is restored only by a one-command script.
- **Rollout**:
  - Each change is a git tag.
  - `update.ps1` runs `git pull` → `cargo build --release` → stop the service → swap the binary → start it.
  - Rollback is the previous binary plus the pre-migration backup.
- **Tests**: each migration runs in CI against a copy of a seeded old-version database, before it ships.

### 6. Hosting: local-first on both devices, synced (replaces the earlier "PWA + server" idea)
- **Why change**: if either device is lost, the other must still have everything, and each must work offline. That means **a full local copy on the phone and on the laptop**, not one device acting as a server.
- **App shell: Tauri v2**.
  - One Rust codebase builds a Windows desktop app and an **Android app** (sideloaded APK, no Play Store).
  - The UI is HTML/CSS shared by both builds.
  - All logic lives in a shared Rust crate `lifedash-core`.
- **Bonus**: the Android app can read bank SMS itself (`READ_SMS` / `RECEIVE_SMS`, allowed for sideloaded apps). **No separate forwarder app is needed.**
- **Sync**:
  - Each device keeps its own encrypted SQLite. **[Superseded 2026-12-20: the database is plain SQLite, not encrypted.]**
  - Each change becomes a row-level op `(row_uuid_v7, table, column values, hybrid-logical-clock, device_id)` in an append-only `changes` table.
  - When the devices can reach each other (home Wi-Fi or Tailscale), they swap the ops the other hasn't seen. The newest clock wins per field.
  - Deletes are tombstones, not hard deletes.
  - IDs are UUIDv7, so two devices never collide.
- **Later**: run the same sync endpoint on a home server. Devices then sync to it instead of to each other, with no data-model change.
- **Pairing and transport**:
  - Devices pair once by QR code, which exchanges keys.
  - Sync goes over Tailscale; each request is also signed with the device key.
  - A protocol/schema version handshake stops a device on an older schema from applying ops it doesn't understand. It asks you to update first.
- **Device loss**:
  - Revoke the lost device's key from the other device.
  - **Decided 2026-12-20: the database is NOT encrypted** (owner: not secret data, and a key file makes restore-from-scratch harder). Plain SQLite; any backup file just opens.
  - Plus the Excel export and a plain backup file you can copy anywhere.

### 7. Security and safe releases ("pushing an update must not break the app or lose data")
- **App security**:
  - App PIN/biometric lock (Android only; the desktop website has no login, localhost-only + Host/CSRF checks).
  - No telemetry.
  - Outbound calls go only to AMFI, the FX API and Google, from a hard-coded allowlist.
  - The Tauri capability allowlist is minimal, with a strict CSP and no remote scripts.
  - Secrets live in the OS keystore, never in the repo.
  - Inputs from SMS and statements are treated as untrusted. Parsing is bounds-checked, and SQL is always parameterised.
- **CI gate on every push (GitHub Actions)**: nothing merges or releases unless all of these pass.
  - `cargo fmt --check`, `clippy -D warnings`, `cargo test`.
  - `cargo audit` + `cargo deny` (vulnerable or unlicensed dependencies).
  - Migration tests on seeded databases from **every previous released version**.
  - Sync compatibility tests: version N talking to N-1.
  - Parser golden tests.
- **Branches**: `main` is protected. You work on feature branches, then PR, then CI.
- **Releases**:
  - Releases are git tags. The Tauri updater needs **signed** builds, so a tampered update is refused.
  - Rollout order: laptop first, then phone after a day of normal use.
- **Auto-update from GitHub Releases (no uninstalling, data kept)**:
  - **CI builds**: pushing a tag `vX.Y.Z` makes GitHub Actions (`tauri-action`) build both apps, sign them, and publish a GitHub Release.
  - **Windows**: the official `tauri-plugin-updater` reads `latest.json` from the release, checks its signature, then downloads and installs in place.
  - **Android**: the Tauri updater does not support mobile, so there are two ways to update the APK:
    - **Obtainium**: an open-source app that watches GitHub Releases. Simplest, zero code. A private repo works if you give Obtainium a token.
    - **Built-in later**: a small in-app check against the GitHub Releases API that downloads the APK and opens Android's installer (`REQUEST_INSTALL_PACKAGES`). Android then needs only one tap to confirm.
  - **Data is kept as long as**:
    - (a) every APK is signed with the **same keystore**, backed up offline (lose it and you must uninstall, which wipes data);
    - (b) `versionCode` always increases.
    - CI enforces both.
- **Data safety on update**:
  - Migrations are additive only.
  - A `VACUUM INTO` backup is taken automatically before every migration.
  - Restoring is one command.
  - The other device still holds a full copy as a natural extra backup.

## What the owner's 2.5 years of Google Sheets tell us (studied 2026-12-13)
Source: `2026 Expense .xlsx` (sheets: Total, Income, Expense, Monthly, Investment, one per month). Older sheets: 2024-25, 2025, Expenses Total, Expense_Format_v2. Private data, never commit.

**How the owner tracks today**
- One row per day: `total` + description like `Food(198) + Travel(493+1050) + Snacks(20)`. Category is the word, amounts in brackets.
- Separate sheets for income (with source breakdown), monthly recurring (subscriptions/recharges/gym), and investments (per-fund SIP status + plan notes).
- **Manual balance audits**: "Audit 20/03/2026 – Equal(28859)" with BOB/SBI/KGB balances, marked pass/fail. This is reconciliation done by hand.
- Owner's own wish list in the sheet: proper categories, a subscription section, expanded descriptions, *less* typing detail.

**2026 facts that shape the design**
- Income ₹1.50L, spend ₹1.27L, recurring ₹13.8k, SIPs ₹19k → net −₹10.5k for the year. Spend rose from ₹5k (Jan) to ₹18k (Oct).
- ~300 small food/snack/drink entries a year (₹20–200) ≈ 28% of spend. Shopping ≈ ₹23k, travel ≈ ₹16k.
- ~₹6k went to Cash / UPI Lite with no detail (invisible to SMS and statements).
- Income is mixed: family "Expense" money, allowance, side earnings (computer-parts sales, IoT, projects, server).
- Family spends appear as their own items (Papa/Amma/Kunju recharge/shopping); debts lent/forgiven too.

**Changes to the plan because of this**
1. **Category set = the owner's words**, not a generic list: Food, Snacks, Drinks, Shopping, Travel, Recharge, Subscriptions, Gym, Print, Tech/Server, Health, Family, Donation, Debt, Cash. Aliases merge variants (`Snacks+Drink`, `Drink&Snack`, `UPI_Lite`/`UPI Lite`). Merchant rules map Swiggy/Zepto/Instamart/KFC → Food, Amazon → Shopping, Vi/Jio/Airtel → Recharge.
2. **Split transactions**: one payment can be `Snacks(20)+Drinks(60)`. Txn gets optional splits (category, amount); sum must equal the txn.
3. **Quick-entry box that accepts the owner's own syntax**: type `Food(198) + Travel(80)` and it becomes split entries. Zero learning curve, and the same parser powers the sheet import.
4. **Cash & UPI Lite wallets** as accounts. A top-up is a *transfer* (not spend); spends from them need a 2-second "what was it?" prompt (notification on phone). This closes the ₹6k blind spot.
5. **Income sources** as first-class: Family support, Allowance, Side income (parts sales / IoT / projects), Refund. Dashboard shows "own earnings" growing separately — fits the student → job path.
6. **Balance audit, automated**: per-account expected balance vs. latest balance from SMS/statement; show pass/fail history like the sheet's audit log. Manual "count my cash" audit for the Cash wallet.
7. **Subscriptions & plans with end dates**: gym ("4499 for 4.5 months, ends 30/11/2026"), recharges, YouTube, Google AI, AMC. Reminders before expiry; auto-detect from recurring SMS.
8. **Investment plans as dated notes → reminders**: per fund SIP amount/status (Active/Paused/Stopped) + plan ("stop PSU June 2027", "ELSS withdraw May 2028"). Track invested-to-date per fund even before CAS import.
9. **People / IOUs**: lent, borrowed, forgiven ("Debt_forgiven(200)"), and family spends tagged to a person.
10. **Yearly + monthly summary screen** mirroring the "Total" sheet (income, spend, recurring, invested, saved, carried over from last year) — then the "money wrapped" story view.
11. **One-time history import** of all sheets (2024–2026): parse the daily description syntax, keep each original line in `notes`, flag unparseable bits (typos like `Snacks(60`) for review rather than guessing. Imported rows get `source = Sheet`, so later SMS/statement reconciliation never touches them.

## Architecture
- **Workspace**:
  - `crates/core` holds models, migrations, parsers, reconciliation, sync and the AI trait, plus tests.
  - `crates/server` serves the desktop as a **local website** on 127.0.0.1 (decided 2026-12-12; no desktop app).
  - `app/src-tauri` is the Tauri v2 **Android** shell (needed to read SMS); `app/ui` is shared by both.
  - `crates/sync-server` is a small `axum` binary used later for the home server.
- **Storage**: `sqlx` with SQLCipher (`libsqlite3-sys` bundled-sqlcipher). **[Superseded 2026-12-20: the database is plain SQLite, not encrypted.]**
- **UI**: plain HTML + htmx-style partials rendered by Rust commands, plus uPlot charts. No heavy JS framework.
- **Money values**: always `amount_minor: i64` plus a `currency` code, never floats. INR is the home currency, converted with daily FX rates from frankfurter.app.
- **Core modules**: `crates/core/src/{money,sms,import,reconcile,sync,invest,gym,health,goals,calendar,tasks,ai}/`.
- **Banks (yours)**: State Bank of India, Kerala Gramin Bank and Bank of Baroda.
  - Each bank gets its own statement parser and SMS regex set.
  - SBI and BoB formats are common in open-source parsers.
  - Kerala Gramin Bank is rare, so it must be built from your samples.

## Modules
1. **Today screen**: spend today, budget left, bills due, today's workout, upcoming events, goal streaks.
2. **Money**: accounts (banks + Cash + UPI Lite wallets), split transactions, quick-entry in the owner's `Food(198) + Travel(80)` syntax, income sources, budgets, SMS feed, statement import, reconciliation inbox, balance-audit history, people/IOUs, monthly + yearly summary.
3. **Bills and subscriptions**: recharges, YouTube, gym memberships with start/end dates; detected from recurring transactions; reminders before expiry.
4. **Investments and net worth**: per-fund SIP status + dated plans (reminders), invested-to-date, then CAS/NAV for live value.
5. **Gym**: workout templates, logging sets, personal records, progressive-overload chart.
6. **Health**: weight, sleep, water and steps, entered by hand. Health Connect import comes later.
7. **Goals**: tied to real data ("save ₹1L" reads money, "bench 80kg" reads gym).
8. **Calendar**.
9. **Tasks, notes (markdown) and reading list**.
10. **Later**: multi-currency, habits/journal, a yearly "money wrapped" summary.

## v0.1.0 (phone + sync)
The current plan is `docs/v0.1.0-plan.md` (2026-12-22). It replaces the timeline below for this milestone.

## Development timeline
Estimates assume about 10–12 hours a week. The app becomes usable after Phase 3, and everything after that ships as safe incremental updates.

> **Status 2026-12-13:** the website MVP (money, bills/IOUs, investments, gym, health, goals, tasks/notes/reading, Today + calendar of due items, daily backups, Windows autostart) is built. Order changed by the owner: website first, then Google Calendar sync and the Android app. See `docs/HANDOFF.md`.
>
> **Status 2026-12-15:** Statement import removed; Money redesigned into 5 tabs (`Overview | History | Accounts | Bills | Invest`) with `Month | Week | Day` toggle, IOUs removed from Bills, and Mix look applied. See `docs/HANDOFF.md` for details.

| Phase | Scope | Est. |
|---|---|---|
| 0 | CI gate, branch protection, signing keys, workspace layout | 0.5 wk |
| 1 | Tauri desktop + Android shells, encrypted SQLite, migrations + backup-before-migrate, PIN lock, Today page | 2 wk | **[Superseded 2026-12-20: the database is plain SQLite, not encrypted.]**
| 2 | Money (categories, splits, quick-entry, Cash/UPI Lite wallets) + SBI/BoB/KGB statement parsers + tests | 2.5 wk |
| 3 | On-phone SMS reading + reconciliation + rules categoriser | 2 wk |
| 3b | Device pairing + phone↔laptop sync → **start using it daily** | 2 wk |
| 4 | Bills/subscriptions (with end dates) + budgets + balance-audit + monthly/yearly summary | 1.5 wk |
| 5 | Gym + health | 1–2 wk |
| 6 | Investments (CAS + AMFI) + net worth | 2 wk |
| 7 | Google Calendar sync + goals | 2 wk |
| 8 | Tasks/notes/reading | 1 wk |
| 9 | Local AI (mistralrs) | 2 wk |
| 10 | Multi-currency, other banks | 1–2 wk |
| 11 | Optional home sync server (`crates/sync-server`) | 1 wk |

Total: about 20–24 weeks for every feature, with daily use starting around week 9.

## Quality and updates (decided 2026-12-20, after the "Saved" bug)
Why: a mislabelled number is as damaging to users as a crash. The bar is "a user never loses data or
trusts a wrong figure".
1. **Number meanings:** `docs/NUMBERS.md` is the one definition of every figure; each has a worked-example test. Changing a figure means changing the doc, the test and the label together.
2. **Upgrade safety (exists):** `store.rs` tests open a DB left at every past schema version with the newest code and check rows survive; a newer DB is refused; backup (`VACUUM INTO`) before every migration. Keep adding a case when a migration changes existing data.
3. **Rule tests (todo):** proptest for invariants: balance = opening + credits − debits; importing the same statement twice adds nothing; transfers never change income or spend; two devices merging edits in either order end identical.
4. **Backup/restore test (todo):** a backup restores to identical data.
5. **Built-app smoke test in CI (todo):** start the installed app on a scratch DB and click the core flows.
6. **Auto-update (todo):** Tauri updater with signed releases on GitHub, on by default with a Settings switch to turn it off; automatic backup before update; if the migration fails, roll back and keep the old version. Release to the owner first as a beta, then everyone; a hotfix goes straight through. The update signing key must be backed up: losing it means existing installs can never update. Android cannot update silently when sideloaded: use an in-app "update available" prompt (or a store).
7. **Diagnostics:** an "Export diagnostics" file the user can send, no telemetry.
8. **Sync (last, after features):** devices on the same Wi-Fi or a phone hotspot find each other, pair once by QR, no account or server. Peer-to-peer and shared-folder transports can come later behind the same encrypted change log; Tailscale stays optional. Before building, add the sync columns from `docs/sync-design.md` in one additive migration.

## Verification
- `cargo test` covers:
  - parser tests on anonymised sample statements and SMS for each bank
  - reconciliation tests: match by RRN, match by fuzzy date, missed SMS, reversed payment, importing the same statement twice
  - money-math tests
  - migration tests on a seeded old database
- Sync tests:
  - Two in-memory devices edit offline, then converge to the same state.
  - Deletes stay deleted.
  - An older-schema peer is refused.
- Run `cargo tauri dev` on the laptop. Install the APK on the phone via `cargo tauri android build`.
- End-to-end:
  - Receive a real bank SMS on the phone, then sync, and check it shows on the laptop.
  - Import that month's statement and check there are no duplicates and the balance matches the closing balance.
  - Turn off Wi-Fi, edit on both devices, reconnect, and check the edits merge.

## Needed from you before Phases 2–3
- Banks: SBI, Kerala Gramin Bank, Bank of Baroda (confirmed).
- One anonymised statement from each.
- 3–4 sample transaction SMS from each bank, with numbers masked.
- Exports (.xlsx) of the older sheets (2024-25, 2025, Expenses Total, Expense_Format_v2) for the history import. 2026 already received (in Downloads, not in repo).
