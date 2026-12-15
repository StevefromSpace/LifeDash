# LifeDash: handoff

> This is the living status file. **Update it at the end of every piece of work** (newest entry at the top of the log).
> Anyone, human or AI, should be able to read only this file and continue the work.

## What LifeDash is
LifeDash is a local-first personal life dashboard. It covers money, investments, gym, health, goals, calendar, bills, tasks and notes. It runs as a Windows desktop app and an Android app, built with Tauri v2 and a shared Rust core. Data is stored encrypted on each device and synced directly between devices (over Tailscale or LAN). There is no cloud, and the AI runs locally.

## Owner context
- Owner is a **student** in India. Life will change (job, moving abroad, income types), so modules must stay easy to add, hide or reshape. Prefer small, removable features; keep schema additive so old data survives each change.

## Rules that never bend
- **It's a production app.** Nothing may break between updates, and no user data may ever be lost.
- **Every change goes through a PR** into `main`. CI must be green: the `check`, `supply-chain` and `secrets` jobs. `main` is protected, and that includes admins.
- **Migrations are additive-only** and are never edited after release. The store backs up (`VACUUM INTO`) before migrating, and refuses a DB written by a newer version.
- **Money is stored as integer minor units** (`amount_minor: i64`) plus a currency code. Never floats.
- **Never commit personal data**: statements, SMS, `.db` files, keys. `.gitignore` enforces this.
- `unsafe_code = "forbid"` is set workspace-wide.
- **Workflow:** the main Claude session orchestrates. Subagent workers (haiku, sonnet or opus) implement.

## Layout
| Path | What |
|---|---|
| `crates/core/` | Shared domain logic (`lifedash-core`) |
| `crates/core/src/money.rs` | `Txn`, `StatementLine`, Direction/Source/Status |
| `crates/core/src/reconcile.rs` | Matches SMS transactions against statements (RRN first, then amount Â±2 days) |
| `crates/core/src/store.rs` | Encrypted SQLite (SQLCipher) store, additive migrations, backup before migrate, refuses newer DBs |
| `crates/core/src/keyfile.rs` | No password: random 256-bit key in `<db>.key`; `Store::open_keyed(db)`; refuses DB without key file |
| `crates/server/` | **Desktop = local website**: axum on 127.0.0.1:3000 serving `app/ui` (CSP, nosniff, frame-deny) |
| `crates/core/migrations/` | `NNNN_name.sql`, additive only |
| `app/src-tauri/` | Tauri v2 **Android** app (`com.lifedash.app`); desktop entry removed. `gen/android` = Android Studio project |
| `crates/server/src/api/` | `mod.rs` (state, `ApiError`, `with_store`, csrf, `routes`) + one file per module (`money.rs`) |
| `app/ui/` | Static UI (no npm): hash-router SPA: `app.js` (ROUTES list + global quick-add), `quick.js` (quick-add parser, tests `node app/ui/quick.test.mjs`), `api.js` helpers, one `<module>.js` per module, `weight.js` (shown inside Gym), `fonts/` (Bricolage Grotesque, OFL) |
| `docs/sync-design.md` | Sync protocol design (HLC LWW, Noise, QR pairing) |
| `.github/workflows/ci.yml` | fmt, clippy, tests, cargo-deny, audit, gitleaks |
| `.github/workflows/android.yml` | Builds the debug Android APK on Linux, uploads it as an artifact |

## How to run
```
cargo test --workspace            # all tests
cargo run -p lifedash-server      # desktop website -> open http://127.0.0.1:3000
cargo tauri android build --debug --target aarch64 --apk   # phone (from app/)
```

## Current status
- **Branch:** `website-money` (PR #2, stacked on PR #1 `phase-0-core`). **Website MVP done 2026-12-13**: Today, Money, Bills/IOUs, Invest, Gym (with weight), Goals, Tasks/Notes/Reading, daily backups, Windows autostart. 62 core + 15 server tests (2026-12-14).
- **Install/update on Windows:** `powershell -ExecutionPolicy Bypass -File scripts\install-windows.ps1` (release build to `%LOCALAPPDATA%\LifeDash\lifedash-server.exe`, scheduled task `LifeDash` at logon, hidden via `conhost --headless`). Re-run after `git pull`. UI is served from the repo's `app/ui` (path baked at build), so the repo must stay in place.
- **Data:** `%APPDATA%\LifeDash\lifedash.db` + `lifedash.db.key`. Daily backup (hourly check) to `%APPDATA%\LifeDash\backups\lifedash-YYYY-MM-DD.db` + a key copy; keeps 14. Restore = copy a backup + key back as `lifedash.db`/`lifedash.db.key` with the server stopped.
- **Windows (website) build needs Strawberry Perl** on PATH (vendored OpenSSL for SQLCipher); installed system-wide via winget. Git Bash's perl fails with `Can't locate Locale/Maketext/Simple.pm`.
- **Android APK is built on GitHub, not locally** (decided 2026-12-12). Cross-compiling OpenSSL for Android on Windows needs a Unix perl + `make` (Strawberry is rejected: "Please use a perl matching the building platform"). Workflow `.github/workflows/android.yml` builds a debug arm64 APK on ubuntu and uploads artifact `lifedash-debug-apk`. Install: `gh run download -n lifedash-debug-apk` then `adb install -r <apk>`. Phone: Samsung Galaxy A16 (SM-A166P), USB debugging on. If local Android builds are ever needed: install MSYS2 (perl + make).
- **Owner priority (2026-12-13): Money first.** Finish Money before touching other modules. Owner starts using the app **2026-12-30** to be ready for real use from **2027-01-01**.
- **Parked:** AMFI mutual-fund NAV auto-valuation is on branch `invest-nav` (pushed, no PR, gate never ran because the laptop ran out of memory). Resume after Money: run fmt/clippy/test one cargo at a time, try a real refresh, open a PR. Then FD auto-value + CAS PDF import.
- **Phone access (website):** `scripts\phone-access.ps1` sets up `tailscale serve` (HTTPS, tailnet only, server stays on 127.0.0.1) and sets user env `LIFEDASH_HOST=<laptop>.ts.net` so the Host check accepts it. Needs Tailscale installed + signed in on laptop and phone (not installed yet as of 2026-12-14). The laptop must be on.
- **Waiting on the user:** masked statement + SMS samples from **Kerala Gramin Bank, SBI and Bank of Baroda**.

## Next steps
1. ~~Android workflow green + APK on phone~~ (done 2026-12-13). Debug package id is `com.lifedash.app.debug`; launch: `adb shell am start -n com.lifedash.app.debug/com.lifedash.app.MainActivity`. `adb` is at `%LOCALAPPDATA%\Android\Sdk\platform-tools\adb.exe` (not on PATH).
2. CI is green on PR #1: merge it (owner's call).
2b. ~~Android safe-area bug~~ (fixed in CSS, 2026-12-13; not yet re-checked on phone).
3. ~~Website login~~ **removed 2026-12-13 (owner fears forgetting a password)**. DB key is a random 256-bit key in `<db>.key` next to the DB; **back up both files together**. Protections kept: Host must be 127.0.0.1/localhost (421), writes need header `x-lifedash` (403). PIN lock on Android still to do.
4. ~~JSON API + real data on website~~ done (`crates/server/src/api/`). Android has no backend yet: `app/ui` now calls `/api/*`, so the APK shows a failing lock screen until Tauri commands or an embedded server exist. **Owner decided (2026-12-13): website first, app later.**
4b. ~~Website modules~~ done (see Log 2026-12-13 MVP). Known gaps to pick up: see Log "Known gaps".
5. ~~Autostart~~ done (`scripts/install-windows.ps1`).
6. Bank parsers once samples arrive.
7. Sync per `docs/sync-design.md` (laptop server is a sync peer). Open points: `reconcile` must be order-independent, and a new migration is needed (`user_hlc`, `extra_json`, `sync_*`).

## Log
### 2026-12-14 (money: finish list)
- **Starting balance** for existing accounts: `Store::set_opening` + `POST /api/money/accounts/opening {name, opening, opening_date}`; Setup form defaults to the coming 1 January in December. Activity before the date stops counting.
- **Balance check** on the Accounts card: type what the bank shows, get match / "â‚¹X more/less, probably a missing spend/income". UI-only, no adjustment entry (owner fixes the missing entry instead).
- **Entries filters:** search (category/account/note/bank text/amount), category (from this month's entries, so typed-unknown names work), account; shows "n of m Â· net". Client-side over the loaded month.
- **CSV export:** "Download CSV" (month, honours filters) and "Download <year> as CSV" in Year summary. `app/ui/money-tools.js` (`matches`, `toCsv` with Excel formula guard + UTF-8 BOM, `balanceVerdict`), tests `node --test app/ui/money-tools.test.mjs`.
- **Spent-per-month bar chart** in Year summary (existing `barChart`).
- **Phone:** `LIFEDASH_HOST` env adds one allowed Host (tested: exact match only, `x.ts.net.evil.example` rejected). `scripts/phone-access.ps1`.
- Still missing for Money: bank statement import (samples), Android app + SMS.
### 2026-12-13 (Vivid redesign)
- Owner said the old dark UI felt "abandoned in 2015". New look **Vivid** (owner's pick): light background, colour per area (`[data-area]` on `<body>`: today teal, money green, gym orange, invest blue, bills pink, tasks violet, goals yellow), 2px ink borders, hard shadows, Bricolage Grotesque font (self-hosted, `app/ui/fonts/`). Nav: bottom bar on phones, sidebar â‰¥900px.
- **Global quick-add box** at the top of every page (`app/ui/quick.js`): `198 food swiggy` â†’ money entry (extra words become the txn note; `add_quick_entry` gained a `note` param), `70.4kg` â†’ weight, `todo pay rent tomorrow` â†’ task. Money page keeps its own form (account/date pickers).
- **Health page removed**, weight moved to the bottom of Gym (`weight.js` â†’ `weightCards`). API stays `/api/health/*`.
- Today: date is the heading; day timeline (Today / This week / Later) on the left, tiles + calendar on the right.
- Checked in a browser at 1360px and 390px: every page renders, no horizontal overflow (fix: `grid-template-columns: minmax(0,1fr)` on `.grid/.card/.stack`).
- Follow-ups: Today timeline doesn't show what was logged today yet.
### 2026-12-13 (website MVP)
- Built by 5 parallel module agents on worktree branches, merged into `website-money`. Migrations in order: 0001 txn, 0002 money (categories+aliases, accounts/wallets, transfers, income sources, budgets, year carry-over), 0003 bills (bill_item, iou_person, iou_entry), 0004 invest (holding, contrib, value, plan), 0005 gym+health, 0006 goals/tasks/notes/reading.
- Every module exposes `GET /api/<m>/summary?date=` â†’ `{cards:[{title,value,detail}], due:[{date,title,kind}]}`; `app/ui/today.js` (default route) shows all cards, a merged "Coming up" list and a month calendar of due items (click a day to filter).
- Cross-module rows in `txn`: bill mark-paid â†’ id `bill-{id}-{due}` (idempotent); investment contribution â†’ `invest:<id>` (category Investment, not counted as spend). Transfers between wallets never count as spend/income. IOUs never create txns.
- `Store::backup_into` (VACUUM INTO, stays encrypted); server `daily_backup` + `spawn_backups` thread (own connection).
- Verified in a browser on a scratch DB: all 8 pages render with no errors; quick add `Food(198) + Travel(80)` â†’ Today shows â‚¹278 spent; a â‚¹199 bill shows on Today, in Coming up and on the calendar.
- **Known gaps:** opening balances default 0 (owner must enter real ones in Money â†’ setup); no NAV/XIRR (manual values only); task monthly repeat drifts after month-end clamp (Jan 31â†’Feb 28â†’28); completing a repeating task can't be undone cleanly; note edit uses `prompt()`; no goal edit; no IOU entry edit/delete UI; no Health Connect import; Google Calendar sync and the Android app come after MVP.
- **2026-12-13 health trimmed to weight only** (owner: "too much"). Sleep/water/steps/mood/targets removed from core, API and UI; old `health_log` columns and `health_target` table are left in the DB unused (additive-migration rule). Weigh-in reminder on Today when the last weight is over 7 days old.
### 2026-12-13 (foundation for parallel modules)
- Removed password/lock screen/session cookie; key file `<db>.key` (CSPRNG via `getrandom`, create-new). DB exists but key missing: server refuses to start (never makes a fresh DB over data). Store opened once at startup in `Arc<Mutex<Store>>`.
- Removed Google Sheet importer (`sheet.rs`, `/api/import/sheet`, `calamine`). Owner starts fresh from 2027; no 2026 per-entry import (may add 2026 totals as manual summary entries). `Source::Sheet` stays only so old rows parse.
- Restructured for modules: see AGENTS.md "Adding a module". UI is now a hash-router SPA (`app.js` ROUTES, `api.js`, `money.js`), favicon added.
- Next: module agents (money extensions, bills, investments, gym+health, goals/tasks/notes/reading), then Today screen.
### 2026-12-13 (website)
- Branch `website-money`: core `entry.rs` (quick-add parser `Food(198) + Travel(40)`), `sheet.rs` (importer for the owner's yearly Google Sheet .xlsx: month tabs, Monthly, Investment, Income; ids deterministic so re-import adds 0), `Store::delete_txn` (soft delete). Server API + lock screen + money page.
- Verified with the real 2026 sheet: 665 rows, re-import adds 0; income 1,49,596 matches sheet; debits 1,60,268 = spend 1,27,333 + monthly 13,786 + SIP 19,000 + Dec `YT(149)` the sheet's own total missed. 8 rows flagged needs_review (typos, and April monthly 2690 vs parts 2691).
### 2026-12-13
- APK built on GitHub (run 49010911293), installed and opened on Galaxy A16: Today screen renders (demo data). Status-bar overlap noted.
- Owner is a student; plan must evolve with life phases (see Owner context).
- Owner's current expense tracking: Google Sheets in Drive (`My Drive/2026 Expense .gsheet`, also 2025, `Expenses Total 2025/2026`, `Expense_Format_v2`). `.gsheet` files are only pointers; need an .xlsx export (into gitignored `samples/`) to study columns/categories and build a one-time importer so history isn't lost.
- Studied owner's 2026 sheet; PLAN.md now has a section "What the owner's 2.5 years of Google Sheets tell us" with 11 design changes (owner's categories, splits, quick-entry syntax, Cash/UPI Lite wallets, income sources, automated balance audit, subscription end dates, SIP plans, IOUs, yearly summary, sheet import). Read it before Phase 2.
- Owner (2026-12-13): current plan is "thinking too low"; they will bring bigger changes. Ask for those before starting Phase 2 instead of building the current scope blindly.
- Paused here by owner. Resume at Next steps 2b/3. Still waiting on KGB/SBI/BoB statement + SMS samples.

### 2026-12-12 (CI fixes)
- chrono flagged unmaintained (RUSTSEC-2026-0543): replaced with `jiff` (`jiff::civil::Date`). Do not re-add chrono.
- deny.toml: allow `blessing` (SQLite) + `WTFPL`; `allow-wildcard-paths` for workspace path deps; core is `publish = false`.
- android.yml: NDK_HOME set from runner's `ANDROID_NDK_LATEST_HOME` inside the run step.
- android.yml: OpenSSL needs `RANLIB_aarch64_linux_android`/`AR_aarch64_linux_android` = NDK `llvm-ranlib`/`llvm-ar`.

### 2026-12-12 (Android build)
- Local Windows Android build failed twice on OpenSSL/Perl. Moved APK builds to GitHub Actions (`android.yml`). Strawberry Perl kept: it is needed for Windows builds of the encrypted store.

### 2026-12-12 (later)
- Encrypted store committed. Desktop Tauri entry removed; `crates/server` local website added. Android project generated; first APK build failed on Perl.

### 2026-12-12
- Planned the project and researched it.
- Built the core crate and reconcile, then the Tauri shell, Today UI and sync design doc.
- Hardened CI and GitHub.
- Started the encrypted store.
- Added AGENTS.md + docs/PLAN.md for the Codex handover on 2026-12-18.

### 2026-12-12: decision
- Desktop changed from a Tauri app to a **local website** (axum server on the laptop, opened in the browser), at the owner's request. Android stays Tauri. The laptop server acts as a sync peer. The Tauri desktop shell remains until the server replaces it.

## 2026-12-14 â€” Statement import (SBI, Bank of Baroda)
- `crates/core/src/statement.rs`: `pdf_words` (lopdf 0.48, decrypts with password, walks content streams incl. Form XObjects) â†’ `parse` (finds Date/Narration/Debit/Credit/Balance header, groups rows, checks each row against the running balance; any mismatch aborts the import).
- Verified on real Sepâ€“Nov SBI (142 lines) and Nov BoB (14 lines) PDFs in `samples/` (gitignored). Rerun: `LIFEDASH_SAMPLE=â€¦ LIFEDASH_SAMPLE_PW=â€¦ cargo test -p lifedash-core real_sample -- --ignored --nocapture` (prints counts only).
- `reconcile` now also lets a statement line claim a hand-typed entry with no `line_key` (keeps the typed narration), so typed + imported spends aren't double counted.
- `POST /api/import/statement?account=NAME`, raw PDF body (10 MiB), password in `x-pdf-password` header. UI: Money â†’ Accounts card â†’ "Import bank statement".
- Not done: own-account transfers (SBIâ†’BoB/KGB "JOHAN JO/BARB|KLGB") still import as spend/income; Kerala Gramin Bank works with the same parser (verified on a real Sep–Dec PDF, 151 lines; KGB paints every word twice, so `pdf_words` drops exact duplicates).
- Balance guarantee: after every import the server compares the app's balance on the statement's last day (`Store::accounts_on`) with the statement's closing balance and returns `balance_ok`, `app_balance_minor`, `account_starts`. The UI shows a green "matches" line or a red mismatch with the difference, plus a one-click "start this account at the statement's opening balance on its first day" fix that re-runs the import.

## 2026-12-15 — Money planning page (replaces Pots)
- **Left this month** = income − max(saved-first reserve, invested) − goal set-asides − unpaid bills due ≤ month end − spent. Derived, nothing stored per month, so it applies itself to every income. Paying a bill moves it from "bills" to "spent" and Left does not change. Code: `crates/core/src/plan.rs` (4 tests), migration `0009_plan.sql` (`money_plan.saved_pct` default 10, `money_goal`), `crates/server/src/api/plan.rs` (`GET /api/money/plan?date=`, `POST /api/money/plan/saved`, goals GET/POST/delete).
- `GET /api/money/summary` (Today cards) now shows Left this month from the same plan.
- UI: `app/ui/money.js` hero (big Left, stacked colour bar, saved-first %), bills checklist (Paid → `/api/bills/{id}/pay`), goals card. Pots UI is removed. Pots code/routes (`pots.rs`, `/api/money/pots*`, migration 0008) are dormant, delete when sure.
- Shortcuts (also in the `plan.rs` header): a bill paid in the bank but not marked paid counts twice until marked; EveryDays bills reserve one instalment per month.
- Not yet: Mix-design nav (Today/Money/More), money-arrived split screen, month-end leftover review, bank-statement auto-marking of bills.
- Check done on a scratch DB: phone layout renders, Paid keeps Left unchanged. Dark mode and desktop not re-checked.
