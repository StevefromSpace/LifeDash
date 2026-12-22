# LifeDash: handoff

> This is the living status file. **Update it at the end of every piece of work** (newest entry at the top of the log).
> Anyone, human or AI, should be able to read only this file and continue the work.

## Who is doing what
- **Owner:** product decisions, priorities, and merges.
- **Claude:** reviewer/merger and Rust + CI work; falls back to haiku subagents only if Antigravity struggles.
- **Antigravity:** default worker for `app/ui` polish and docs.
- **How to run Antigravity (CLI `agy`, run as `bili antigravity`, installed at `%LOCALAPPDATA%\agy\bin\agy`):** always launch it through bili: `bili antigravity -- -p "<task>" --mode accept-edits --print-timeout 30m` (use `--mode plan` for read-only research; `--model`/`--effort` to tune). Give it exact files and the acceptance check; never `--dangerously-skip-permissions`. Claude reviews the diff, runs `cargo test`/`node --test "app/ui/*.test.mjs"` and merges via PR. Antigravity must not touch migrations, `crates/`, or `.github/`, and never reads `samples/` or the user's data dir. Owner prefers plain CLI over tmux or a web hub; a bare `cmd` window is not the official CLI.

## What LifeDash is
LifeDash is a local-first personal life dashboard. It covers money, investments, gym, health, goals, calendar, bills, tasks and notes. It runs as a Windows desktop app and an Android app, built with Tauri v2 and a shared Rust core. Data is stored as plain SQLite on each device and synced directly between devices (over Tailscale or LAN). There is no cloud, and the AI runs locally.

## Owner context
- Owner is a **student** in India. Life will change (job, moving abroad, income types), so modules must stay easy to add, hide or reshape. Prefer small, removable features; keep schema additive so old data survives each change.

## Rules that never bend
- **It's a production app.** Nothing may break between updates, and no user data may ever be lost.
- **Every change goes through a PR** into `main`. CI must be green: the `check`, `supply-chain` and `secrets` jobs. `main` is protected, and that includes admins.
- **Migrations are additive-only** and are never edited after release. The store backs up (`VACUUM INTO`) before migrating, and refuses a DB written by a newer version.
- **Money is stored as integer minor units** (`amount_minor: i64`) plus a currency code. Never floats.
- **Never commit personal data**: statements, SMS, `.db` files, keys. `.gitignore` enforces this.
- `unsafe_code = "forbid"` is set workspace-wide.

## Layout
| Path | What |
|---|---|
| `crates/core/` | Shared domain logic (`lifedash-core`) |
| `crates/core/src/money.rs` | `Txn`, Direction/Source/Status |
| `crates/core/src/store.rs` | Plain SQLite store, additive migrations, backup before migrate, refuses newer DBs |
| `crates/server/` | **Desktop = local website**: axum on 127.0.0.1:3000 serving `app/ui` (CSP, nosniff, frame-deny) |
| `crates/core/migrations/` | `NNNN_name.sql`, additive only |
| `app/src-tauri/` | Tauri v2 **Android** app (`com.lifedash.app`); desktop entry removed. `gen/android` = Android Studio project |
| `crates/server/src/api/` | `mod.rs` (state, `ApiError`, `with_store`, csrf, `routes`) + one file per module (`money.rs`) |
| `app/ui/` | Static UI (no npm): hash-router SPA: `app.js` (ROUTES list + global quick-add), `quick.js` (quick-add parser, tests `node app/ui/quick.test.mjs`), `api.js` helpers, one `<module>.js` per module, `weight.js` (shown inside Gym), `more.js` (the "More" page listing sub pages), `fonts/` (Space Grotesk + Bricolage Grotesque, OFL) |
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
- **Branch/release state (2026-12-21):** latest release **v0.0.8**. **v0.0.9** (daily NAV + growth chart + total-units box + Record-SIPs button removed + Invest UI polish) is PR #23 on `feat/v0.0.9-nav`, **NOT merged on purpose: owner wants to test it first on a copy of real data**. After owner OK: merge, tag v0.0.9, check `gh release view v0.0.9 --json isDraft`, then check the 0.0.8 -> 0.0.9 update. Auto-update has never been verified for 0.0.5->0.0.6, 0.0.7->0.0.8 or 0.0.8->0.0.9. The real AMFI file was downloaded and imported on 2026-12-22 (14,297 schemes); the fetch inside the desktop app itself is still unverified.
- **DONE in PR #23 (owner approved 2026-12-21):** promoted Invest from a tab inside Money to its own sidebar module. Money has no Invest tab or link (owner decision 2026-12-22); contributions still debit a Money account. Invest is a top-level ROUTES entry (module ./invest.js, no DB change); phone width checked (4 bottom-bar items fit). Antigravity cannot be run headless; owner argues with it interactively.
- **Workflow:** owner starts a new chat per major/minor version; this file is the handover. Mobile: phone keeps its OWN local SQLite (decided 2026-12-20); v0.1.0 = mobile + sync, only after v0.0.9 ships.
- **Install/update on Windows:** use the NSIS installer from GitHub Releases; it updates itself. `scripts/install-windows.ps1` and `update-windows.ps1` are DEV ONLY (they register a background server that can shadow the app; the app now refuses to start next to an older one and tells the user to run `Unregister-ScheduledTask LifeDash`).
- **Data:** `<install folder>\data\lifedash.db` (plain SQLite, no key; falls back to `%APPDATA%\LifeDash`). Daily backup (hourly check) to `data\backups\lifedash-YYYY-MM-DD.db` (written to a `.tmp`, integrity-checked, then renamed); keeps 14, plus the last 5 `pre-update-*.db`. Restore = stop the app and copy a backup back as `lifedash.db`, or use Excel import. The installer's uninstall may remove the install folder, so export to Excel now and then.
- **Test vs prod on one machine:** prod = the installed app (`C:\LifeDash`, data in `C:\LifeDash\data`, port 3000). Test = a second copy on scratch data: `$env:LIFEDASH_DB="$env:TEMP\ld-scratch\lifedash.db"; $env:LIFEDASH_PORT=3001; cargo run -j 1 -p lifedash-server`, then open http://127.0.0.1:3001. Never point test at the real DB. Stop the scratch server afterwards.
- **Releases:** `release.yml` has `releaseDraft: false`, so a pushed tag publishes at once. (v0.0.4 was left as a draft and users saw no update; fixed by hand, then in the workflow.) Check `gh release view vX.Y.Z --json isDraft` after every release.
- **Known leftovers on the owner's laptop:** the dev `LifeDash` scheduled task is still registered (owner runs `Unregister-ScheduledTask LifeDash -Confirm:$false`), and `%APPDATA%\LifeDash.old` (~0.9 MB, old data) is the owner's to delete.
- Windows build no longer needs Strawberry Perl (SQLCipher/OpenSSL removed 2026-12-20).
- **Android APK is built on GitHub, not locally** (decided 2026-12-12). Workflow `.github/workflows/android.yml` builds a debug arm64 APK on ubuntu and uploads artifact `lifedash-debug-apk`. Install: `gh run download -n lifedash-debug-apk` then `adb install -r <apk>`. Phone: Samsung Galaxy A16 (SM-A166P), USB debugging on. Not re-verified against v0.0.5. Next milestone v0.1.0 = mobile alpha (open question: phone holds its own data vs shows the laptop over Tailscale).
- **Owner priority (2026-12-13): Money first.** Finish Money before touching other modules. Owner starts using the app **2026-12-30** to be ready for real use from **2027-01-01**.
- **AMFI NAV is built in v0.0.9** (the old archive tags are obsolete). CAS PDF import is dropped (PDF import was removed on purpose).
- **Phone access (website):** `scripts\phone-access.ps1` sets up `tailscale serve` (HTTPS, tailnet only, server stays on 127.0.0.1) and sets user env `LIFEDASH_HOST=<laptop>.ts.net` so the Host check accepts it. Needs Tailscale installed + signed in on laptop and phone (not installed yet as of 2026-12-14). The laptop must be on.
- **Waiting on the user:** nothing blocking. (Statement import was removed 2026-12-15, so no more samples are needed for now; SMS auto-logging is the remaining automation idea and needs SMS samples + the Android app.)
- **Statement import and encryption were removed on purpose** (owner decision); do not flag them as defects.
- **Owner's rules of engagement learned the hard way:** be quick and show results, don't over-explain; the UI must be one screen per page with little scrolling and "not too much to do"; Money must show **true numbers**; never ask for passwords; the harness blocks Claude from deleting `%APPDATA%\LifeDash`, ask the owner to run it via `!`; the laptop has ~0.7 GB free RAM so run cargo with `-j 1` and never start a second cargo.
- **Owner timeline:** starts real use **2026-12-30**, real tracking from **2027-01-01**.

## Next steps
1. **v0.0.9:** owner tests PR #23 (link a fund via Edit > Daily NAV, add units or Total units, check chart) -> merge -> tag -> check isDraft -> verify auto-update from 0.0.8. Invest-as-own-module is already in the PR.
2. **Before real use (owner starts 2026-12-30, tracks from 2027-01-01):** enter real opening balances (Money > Accounts > Set balance); export Excel backup; back up the Tauri signing key `C:\Users\Johan Joseph\.tauri\lifedash.key`.
3. **v0.1.0 mobile:** phone keeps its own SQLite; embed server in `app/src-tauri` for Android; sync per `docs/sync-design.md` (HLC, order-independent reconcile, new migration for `user_hlc`, `extra_json`, `sync_*`); Android NAV downloader; SMS auto-logging later. APK is built on GitHub (`android.yml`), adb at `%LOCALAPPDATA%\Android\Sdk\platform-tools\adb.exe`.
4. **Non-money audit findings** (gym/health/goals/tasks/notes) are recorded in the Log below for later.

## Log
### 2026-12-21 — v0.0.9: daily NAV + growth chart (`feat/v0.0.9-nav`)
- **2026-12-22 colours:** owner wants the v0.0.8 colour scheme permanently; the Invest page now uses `area: "money"` (lime dark, green light) again.
- **2026-12-22 release audit:** no code blockers (v0.0.8 to candidate). Fixed the CHANGELOG download wording and the chart note. Accepted: restoring a 0.0.8 backup unlinks funds; no sale/redemption entry yet. Owner tested and ordered the release (no Antigravity review this time). Next: merge PR #23, tag v0.0.9, check that an installed 0.0.8 updates itself (never verified).
- **2026-12-22 audit fixes:** migration 0015 adds `invest_value.from_nav`; `revalue` only ever rebuilds from_nav=1 rows, so typed values are never overwritten, and it runs on link/relink/unlink, contribution add/delete, units edits and Excel restore. AMFI Plan/Option columns are now part of the scheme name (four Parag Parikh plans looked identical before). Gain compares against money in on the value date. Units stay editable. Test copies already on v14 keep their old NAV rows as typed values. For v0.1.0 sync: from_nav=1 rows are hard-deleted and rebuilt with new ids, so exclude them from sync.
- Migration 0014: `invest_holding.amfi_code`, `invest_scheme` (latest NAV of all AMFI schemes, search cache, not backed up), `invest_nav` (history of linked schemes, in the Excel backup). `crates/core/src/invest_nav.rs`: AMFI parser (by header name), exact integer valuation, `apply_schemes`/`relink_nav` write one `invest_value` row per NAV day, only when every contribution up to that day has units; `growth_series`.
- Server: `GET /api/invest/schemes?q=`, `POST /api/invest/contributions/{id}/units`, `GET /api/invest/growth?holding=`, `holdings.amfi_code`; `lifedash_server::import_nav_text`.
- Desktop: `app/src-tauri/src/nav.rs` downloads https://www.amfiindia.com/spages/NAVAll.txt 15 s after start then every 6 h (reqwest + rustls already in the lockfile via the updater). Android has no downloader yet (v0.1.0).
- Removed the "Record this month's SIPs" button (owner decision 2026-12-21: SIP rows had no units and broke value maths). Server endpoint /api/invest/record-sips and its tests stay, unused by the UI.
- POST /api/invest/holdings/{id}/total-units {units_milli}: fills only contributions without units, from the total minus those already set, split by amount (tests in invest_nav.rs). Year simulation (354 days, 708 entries, 2 funds, 405 contributions, scratch DB) all passed: growth vs independent calc, totals, relink, bad amfi code 400, backup 109 KB, no panics; month/year/txns 2-39 ms.
- Invest UI polish (owner: "not production ready, graph ugly"): growth chart = value area + dashed invested line, grid, range pills; holdings rows show value large with invested, gain and %.
- UI: AMFI search in the holding editor, inline units on contributions, growth card.
- STATUS: PR #23 open, NOT merged on purpose: owner wants to test it first (2026-12-21). Next: owner tests, then merge, tag v0.0.9, check `gh release view v0.0.9 --json isDraft`. Then v0.1.0 (phone own SQLite + sync).
- Not verified: the AMFI fetch from inside the desktop app; 0.0.8 -> 0.0.9 auto-update.

### 2026-12-21 — v0.0.8: money leftovers, update notice (`fix/v0.0.8-money`)
- **Fixed (all with tests):** deleted SIP stayed deleted (`record_month_sips` dedupe now counts deleted rows); budget spent is net of refunds (`month_budgets`); bills need an account (`BillInput::checked`); Mark paid for any active bill (`app/ui/bills.js`); category delete text mentions the budget (`app/ui/money.js`); server-side double-submit guard on `POST /api/entry` (`AppState::is_duplicate_entry`, same entry within 3 s gives 409).
- **Found by a new test:** Excel export failed for notes over 32,767 chars (cell limit) while the API allowed 50,000. `MAX_BODY_TEXT` is now 30,000 in `crates/server/src/api/tasks.rs`. Older notes longer than that would still break the export (none known).
- **Checked, no bug:** restore keeps a deleted row deleted (`restore_keeps_a_deleted_row_deleted`). Golden upgrade test already existed (`every_past_schema_version_upgrades_and_keeps_its_data`).
- **Optimising: measured, nothing to do.** Debug build, 20,000 transactions: one month list 39 ms, year view 69 ms, accounts 20 ms, budgets 4 ms, invest overview 5 ms; only the all-time list (20,000 rows) takes 0.87 s. No index or code change needed.
- **Update notice:** the desktop updater writes its status to `<data>/update-status.txt`; `GET /api/update-status` returns it; `app/ui/app.js` shows it under the version when it says an update is available or installed. Checked on desktop and phone width by screenshot. The real 0.0.7 to 0.0.8 auto-update is not verified (needs the tray "Check for updates" on an installed 0.0.7).
- **Left:** refund budget maths only unit-tested; Year start/closing mid-year account mismatch (unsure); next is v0.0.9 (daily NAV + growth chart, migration `0014_invest_nav.sql`), then v0.1.0 (sync + phone own data).
### 2026-12-20 (late) — v0.0.7: Today redesign + holding edit/delete (`feat/today-compact`)
- **Today (`app/ui/today.js`, `style.css`):** module numbers are a 3-column grid of compact cards (detail text moved to a hover title), timeline and calendar below on a 2:1 grid. Owner approved the look after screenshots at 1366x768. Not checked: phone width, light mode.
- **Invest:** found that holdings could not be edited or deleted (gap, not intent). Added `Store::delete_holding` (`crates/core/src/invest.rs`: soft-deletes the holding, its contributions/values/plans and mirrored `invest:<id>` txns in one transaction; no migration, `deleted` columns already exist) and `POST /api/invest/holdings/{id}/delete`; UI Edit dialog + Delete (with confirm) in `app/ui/invest.js` (Antigravity wrote it; I fixed a missing `rupees` import). Test: `deleting_a_holding_removes_it_its_history_and_money_entries`. Verified by hand on the scratch server: edit saves, delete removes the row.
- **Left:** deleting a holding has no undo UI (rows are only soft-deleted; Excel restore may bring them back, see the v0.0.7 audit list).
### 2026-12-20 (night) — v0.0.6 money audit and fixes (`fix/v0.0.6-money`)
- **Scope (owner, 2026-12-20):** only Money is audited and fixed now; the other modules are for later (list below).
- **Fixed with a regression test each (see CHANGELOG 0.0.6):** re-paying a deleted bill payment (`bills.rs`), bank debit edited to Income (`ledger.rs`, flips only for `manual`/`sheet` rows), `Transfer` rejected as a category, bill anchor day kept on edit, SIP gain baseline, Record SIPs not in the future, rename/budget rules, paise display and `/year` range (`crates/server/src/api/ledger.rs`), Excel restore validation inside the transaction (`workbook.rs`: unreadable rows or bill amount <= 0 roll everything back).
- **Tested by hand on a scratch server (port 3001, fresh DB):** bill undo + re-pay, month-end anchor (Mar 31), category/budget refusals, case rename, SIP timing, gain 0 after a later SIP, backup round trip, corrupted-file restore (422, nothing imported). Not tested: a real bank-imported debit (no bank import any more; covered by a unit test), an upgrade from a real 0.0.5 database.
- **Known behaviour:** Excel restore only adds rows whose id is missing (merge); it never overwrites existing rows.
- **Left for v0.0.7 (Money):** a deleted SIP comes back on the next Record SIPs (needs a migration); restore may resurrect soft-deleted goals/categories (unsure if intended); a very long note may break the export (unsure); a bill with no account writes a payment in no account; "Mark paid" hidden for an early payment; Year start/closing mismatch for accounts opened mid-year (unsure); budget ignores refunds; deleting a category silently drops its budget (confirm text should say so); double-submit is only guarded in the UI.
- **Found in other modules, NOT fixed (owner will handle/test later):** gym/health: a weight entry with null wipes the weight; the 7-day weight baseline; cardio edit rounding; double-click save can duplicate. Goals: fractional goals; a ₹ goal unit mismatch; the savings goal resets on 1 Jan. Tasks: a recurring task reopened gets duplicated; the task list is capped at 100 rows. Notes: see the same double-submit note.
- **Next:** CI green, merge, tag `v0.0.6`, then `gh release view v0.0.6 --json isDraft` and confirm the 0.0.5 to 0.0.6 update on a machine with 0.0.5 installed. Open question still unanswered: v0.1.0 mobile (phone holds its own data vs shows the laptop over Tailscale).
- **Workflow (owner, 2026-12-20):** Antigravity (`bili antigravity -- -p ... --mode accept-edits`) takes UI polish and docs from now on; the owner does the complex tasks.

### 2026-12-20 — "Saved" bug, quality system plan (`windows-app`)
- **Bug:** the Year table's "Saved" column was income − spent − invested, so income with no spending showed as saving. It was a wrong label, not wrong arithmetic. Fixed: `Totals::saved_minor` is now `left_over_minor` (`crates/core/src/ledger.rs`), API field `left_over_minor`, Year column "Left over" (`app/ui/money-year.js`). The goal source `savings_year` (`crates/core/src/goals.rs`) now excludes Transfer rows (own-account moves inflated it); test extended. New test `number_meaning_income_alone_is_left_over_not_saved`.
- **New rule:** every figure has one definition in `docs/NUMBERS.md` plus a worked-example test. Add a row there for any new figure.
- **Owner decisions (see `docs/PLAN.md` "Quality and updates"):** sync is same Wi-Fi/hotspot only for now (no accounts, no Tailscale needed; peer-to-peer later if needed); auto-update by default with a switch to turn it off; sync is built last. Memory file `sync-and-testing-direction`.
- **Already existed (earlier I wrongly called them missing):** golden upgrade test `every_past_schema_version_upgrades_and_keeps_its_data` and the newer-DB guard `too_new_is_refused` in `crates/core/src/store.rs`.
- **Data:** the owner's DB was moved to `%APPDATA%\LifeDash.old-20261220` (restorable) so the empty app can be tested.
- **Windows app** (`app/src-tauri`, branch `windows-app`, uncommitted): server became a library (`crates/server/src/lib.rs`), Tauri desktop shell with tray, single instance, window-hide-on-close. Installer built and silent-installed OK on a scratch DB; tray menu not clicked through; updater not built.
- **Updater:** `app/src-tauri/src/updates.rs` + tray items "Check for updates" and "Update automatically" (flag file `<data dir>/auto-update-off`). Works end to end (v0.0.2 to v0.0.3 to v0.0.4 confirmed by the owner). Before installing it calls `lifedash_server::backup_before_update` (`backups/pre-update-<ver>.db`); if the backup fails it does NOT update. Signed with the key at `%USERPROFILE%\.tauri\lifedash.key` (not in the repo; **back it up**). Public key is in `tauri.conf.json`. Release = push tag `vX.Y.Z`; `.github/workflows/release.yml` checks the tag against all versions, runs tests, builds, signs and uploads `latest.json`. Not done: rollback after a failed migration (backup exists, restore is manual), beta channel.
- **Next:** sync test plan below, then signed auto-updater (backup first, rollback on failure), CI smoke test of the built app, then sync.

### 2026-12-19 — UI audit items 6, 9-12 (`ui/audit-items`)
- **Transfer badges (#6, `app/ui/money.js`):** `txnRow` adds a `"Transfer"` badge and muted `⇄` amount for `"Transfer"` rows without expense/income styling.
- **Accessible confirm dialogs (#9, `app/ui/money-ui.js` + `bills.js`, `goals.js`, `gym.js`, `invest.js`, `money.js`, `tasks.js`):** added `confirmDialog(message, okLabel)` (`<dialog>`, Esc cancels, focuses Cancel) and replaced all native `confirm()` calls.
- **Today reset view (#10, `app/ui/today.js`):** added a quiet `"Reset view"` chip in the Today header, visible only when paged away from the current month or filtered to a picked day.
- **Compact selects & Money rows (#11, #12, `app/ui/style.css`):** set `select` `min-height: 36px`, `#money-tab-body input, #money-tab-body select` `min-height: 38px; width: 100%; min-width: 0`, `.row-2 > *` `min-width: 0`, and tightened `.txn-list li` / `.mini-txn-row` padding.
- **Not verified:** live browser rendering at 390px and 1280px widths (verified via CSS/DOM inspection and `node --test app/ui/*.test.mjs` 11/11).

### 2026-12-19 — Money UI polish on `ui/money-polish` (#1, #2, #3, #4, #5, #7, #8)
- **Visible & editable Save % (`app/ui/money.js`):** added `Save X%` pill in Month-mode hero strip (`savePctDialog` posting to `POST /api/money/plan/saved`).
- **True Month stacked bar & bills header (`app/ui/money.js`):** added `Saved / Invested` segment (`savedMonth`) so Month bar + legend sums to Income; `Monthly bills` header now displays `plan.bills_unpaid_minor` (`X/Y paid · ₹... unpaid`).
- **One-screen Invest & History (`app/ui/invest.js`, `app/ui/money.js`):** collapsed the 4 `Invest` forms (`Log a contribution`, `Update current value`, `Plans and reminders`, `Add a fund or holding`) into closed `<details class="card">` sections; collapsed `Year summary` in `History` into `<details id="yr-details">` (lazy-loaded on open).
- **Mobile layout (`app/ui/style.css`):** `.row-2` collapses to `1fr` below `460px`, and `.txn-list .actions` moves to a second row below `500px`.

### 2026-12-17 (late) — Category rename/delete tests & dark-mode/layout CSS pass
- **Category tests (`crates/core/src/ledger.rs`, `crates/server/src/api/ledger.rs`):** added `rename_and_delete_category` unit test (verifying txn/alias/budget updates, built-in protection, and `NotFound` errors) plus API tests for `/api/money/categories/rename` and `/api/money/categories/delete` (`200`/`400`/`404`).
- **Dark-mode & layout polish (`app/ui/style.css`):** added `color-scheme: dark` (fixes native date/month picker icons and scrollbars), dark `.pot-red` background (`#33141f`), `flex-wrap: wrap` on `.card-head`, `minmax(0, 1fr)` on `.txn-list li`, and removed the dead 2-column `.hero-top` / `.hero-stats` grid so Month hero text sits cleanly on one line.

### 2026-12-17 — Debug APK installed on Samsung Galaxy A16 (`SM-A166P`)
- Downloaded `lifedash-debug-apk` from GitHub Actions run `49870704160` (`website-money`), replaced the previous debug install on `R9ZY30NJKNT` (`SM-A166P`, different runner debug signature), and launched `com.lifedash.app.debug/com.lifedash.app.MainActivity`. Next for phone: either wire embedded `lifedash-server` into `app/src-tauri` for standalone DB/API, or run `scripts/phone-access.ps1` once Tailscale is installed.

### 2026-12-16 (night) — Day-first Overview polish, category budgets & rename/delete
- **Day-first Overview (`app/ui/money.js`):** flipped period toggle to `Day | Week | Month` (defaulting to `Day`); Day and Week always track spending (never income/left), with no `Invested ₹0.00` or middle `#hero-stats` boxes and no top-right `#month` picker. Added `↓/↑ X% vs <prev>` delta in Week and Month modes.
- **Balanced 3-column layout (`app/ui/money.js`):** moved `Where it went` under `Income` (column 3) with category `%` labels, capped recent entries under `Spending` to 3, and scoped `Monthly bills` and `Income` to the full month (`monthRange()`) across all period modes.
- **Category dropdown, budgets, rename & delete (`crates/core/src/ledger.rs`, `crates/server/src/api/ledger.rs`, `app/ui/money.js`):** replaced category chips in `Spending` with `<select id="entry-category">`; added `rename_category` / `delete_category` (`POST /api/money/categories/rename`, `POST /api/money/categories/delete`); clicking any category pill in `Accounts → Categories` opens a modal to rename, set an optional monthly budget (`/api/money/budgets`), or delete it; Month-mode `Where it went` shows `₹spent / ₹budget` (`bar-warn` red when over). Rebuilt `lifedash-server.exe` and restarted `LifeDash` task.

### 2026-12-16 (late) — Week spent display, linked categories, and Overview card polish
- **Week mode hero (`app/ui/money.js`):** when `incomeMinor === 0`, Week mode now shows `"Spent this week"` (`₹...`, positive) instead of `"Over this week by −₹..."`, matching Day mode.
- **Linked categories (`app/ui/money.js`):** removed the 8-chip cap in `Spending` (`paintChips`) and filtered `Income / Transfer / Investment` out of `Accounts → Categories` pills, so every category added in `Accounts` appears immediately as a chip in `Spending`.
- **UI polish (`app/ui/style.css`):** refined card padding, borders, pill badges, `.bill-circle.paid` contrast, hover states, and `Add expense` / `Move money` button styling across `Spending`, `Monthly bills`, and `Income`.

### 2026-12-16 — Backend bill-payment guard & dead code cleanup
- **Bill duplicate-payment guard (`crates/core/src/bills.rs`):** `mark_bill_paid` now checks if a non-deleted `bill-{id}-%` transaction already exists on `paid_on`; if `due > paid_on`, it returns an error (`"already marked paid today"`), preventing infinite same-day future-month clicks at the core layer too. Added unit test `rejects_future_repeat_paid_same_day`.
- **Dead code & license cleanup:** deleted dormant `crates/core/src/pots.rs` (removed `pub mod pots;` from `crates/core/src/lib.rs`, kept `migrations/0008_pots.sql` per additive-migration rule), deleted unused `app/ui/money-setup.js`, and added Space Grotesk's copyright notice to `app/ui/fonts/OFL.txt`.
- **Checks:** `cargo fmt --all -- --check` and `node --test app/ui/quick.test.mjs app/ui/money-tools.test.mjs` (11/11) pass. (`cargo test` locally stalled compiling `openssl-sys v0.9.118`; CI runs full `fmt`/`clippy`/`test` on push to `website-money`.) (Historic: the openssl stall no longer applies.)

### 2026-12-15 (evening) — Money page redesigned (5 tabs, Month/Week/Day, Bills & Invest merged, Accounts deduplicated, DB wiped)
- **Files changed:** `app/ui/money.js`, `app/ui/bills.js`, `app/ui/invest.js`, `app/ui/more.js`, `app/ui/app.js`, `app/ui/style.css`, `docs/HANDOFF.md`, `docs/PLAN.md` (plus `cargo fmt --all` on `crates/core/src/plan.rs` and `crates/server/src/api/plan.rs` from the earlier uncommitted work).
- **Money tabs & navigation (`app/ui/money.js`, `app/ui/app.js`, `app/ui/more.js`):**
  - Rebuilt Money into 5 tabs: **`Overview | History | Accounts | Bills | Invest`**. Removed the old `<details id="more-box">` accordion from `Overview`.
  - `#/bills` and `#/invest` now route into `money.js` (opening the `Bills` or `Invest` tab and highlighting `Money` in nav); removed `Bills` and `Invest` from `app/ui/more.js` (`More` now holds `Gym & weight`, `Tasks & notes`, `Goals`).
  - Hid the global sticky quick-add bar (`#quick` in `app/ui/app.js`) when on `#/money` (`#/bills`, `#/invest`) so there aren't two competing entry boxes on the same screen.
- **Overview tab (`app/ui/money.js`):**
  - Added **`Day`** to the period toggle: **`Month | Week | Day`** with `< Period >` stepping and month jump picker. In `Day` mode, entry/income/transfer dates sync to the viewed day.
  - **Hero card:** transparent Month math (`Income · spent · bills · saved` so `Left` reconciles visually), Week/Day stat boxes computed from that period's actual txns (not month-wide `invested_minor`), stacked colour bar + legend, and a clickable **Wallets strip** (`SBI`, `KGB`, `BoB`, `Cash`, `UPI Lite` live balances; clicking jumps to `Accounts`).
  - **3-column layout (`>=900px`, single-column on phones):**
    1. **Spending** (always visible) with **`Expense | Transfer`** toggle (`Transfer` posts to `POST /api/money/transfers`), amount input supporting both `amount + chip` and `Food(198) + Travel(80)` quick syntax, optional note, date, account, category chips, and recent 6 expenses with category colour dots; **Where it went** card below.
    2. **Monthly bills** checklist with `X/Y paid · ₹... due` header, `+` button to open `Bills` tab, circle checkboxes to mark paid, and 1-tap undo on paid (`bill-*`) rows.
    3. **Income** card with `+` inline form (`Income(amount)` + source + account + note) and income list with source badges.
- **History & Accounts tabs (`app/ui/money.js`):**
  - `History`: month selector, summary line, Search / Category / Account filters, CSV export, and `Year summary` (`renderYear` from `money-year.js`).
  - `Accounts`: stripped all old-system duplicates (`Balance check`, `Budget & savings goals` / `Saved first %`, and `money-setup.js` forms for `Aliases`, duplicate `Set starting balance`, duplicate `Transfers`, and `Monthly budgets`). Now has just **Wallets & accounts** (live balance, 1-click `Set balance` modal posting to `/api/money/accounts/opening`, `+ Add account` inline form) and **Categories** (pill list + `+ Add`). `app/ui/money-setup.js` is now unused and can be deleted in cleanup.
- **Bills & Invest tabs (`app/ui/bills.js`, `app/ui/invest.js`):**
  - Removed IOU cards/form (`#iou-*`, `/api/ious*`) from `app/ui/bills.js`; made both `bills.js` and `invest.js` embeddable via `render(view, { embedded: true })`.
  - Replaced free-text Account & Category `<input>` fields in `bills.js` (`bl-account`, `bl-category`) and `invest.js` (`n-account`) with `<select>` dropdowns populated from `/api/money/accounts` and `/api/money/categories`.
  - **Bug fixed (UI):** `bills.js` previously showed `Mark paid` on `"Later"` future-month bills, allowing infinite same-day payments (each click advanced `next_due` by 1 cycle and inserted a new `bill-{id}-{due}` txn on `today`). `Mark paid` is now only shown when `overdue`, `week`, or `days_left <= remind_days`. (Follow-up: also guard `mark_bill_paid` in `crates/core/src/bills.rs`.)
- **Styling (`app/ui/style.css`):** unified `#money-tab-body .card` and `.money-hero` with `1.5px solid var(--line)` and subtle shadows, added `.seg-sm`, `.pill-stat`, `.wallets-strip`, `.wallet-pill`, `.cat-dot`, `.empty-hint`, `.bill-row` / `.bill-circle` styles, and mobile-wrapping `.money-tabs`.
- **Database & verification:** wiped `%APPDATA%\LifeDash\lifedash.db*` and `backups/` at the owner's request; restarted `target\debug\lifedash-server.exe` on port 3000 (fresh DB). `node --test app/ui/quick.test.mjs app/ui/money-tools.test.mjs` passed (11/11). Note: `cargo test` in the sandbox/local shell stalled compiling `openssl-sys v0.9.118`; CI will run full `fmt`/`clippy`/`test` on push. (Historic.)

### 2026-12-15 (late) — Statement import REMOVED, reel-style Money, Mix look. UNCOMMITTED
**Historic (2026-12-15, all of this was later committed and released).** **State when Claude stopped: all of this is in the working tree on `website-money`, NOT committed, NOT reinstalled.** The owner interrupted the final "reinstall + commit" step. First thing to do: `git status`, `cargo test -j 1`, run the UI once (see "How to run" + the scratch-DB recipe below), then commit (`feat: reel-style money page, Mix look, remove statement import`) and run `scripts\install-windows.ps1` so the installed server picks up the new UI/binary (the UI is served from the repo's `app/ui`, but the binary changed too, so reinstall).

What changed (owner asked, 2026-12-15: "we are removing statement, give me something like the reel screenshot, apply the redesign, be quick"):
- **Statement import deleted**: `crates/core/src/statement.rs`, `crates/server/src/api/import.rs`, `pub mod statement;` (lib.rs), `.merge(import::routes())` + `mod import;` (api/mod.rs), `lopdf` dep (crates/core/Cargo.toml; Cargo.lock updated), the import box/handlers in `app/ui/money.js`. The older log entry "Statement import (SBI, Bank of Baroda)" below describes deleted code; it stays only as history. If imports come back, recover from git history (commit `9892fd9` or earlier has `statement.rs`). Kept on purpose: `reconcile.rs`, `Source::Statement`, `StatementLine` (db values / tests still use them), `rules.rs` auto-categorise + Transfer detection.
- **Money page = one page like the owner's reel screenshot** (`app/ui/money.js`): big "Left this month" hero + stacked colour bar + saved-first % box, `+ Money arrived` and `+ Cash` buttons, add form (amount, note, date, **category chips**, account; Income chip shows an income-source select), Bills-still-to-pay checklist, Goals card, **Where it went** (category bars), **Spending by week** (5 bars: days 1-7, 8-14, ...; `renderWeeks`), and a "More" `<details>` with accounts/entries/filters/CSV/year. The add form posts `{date,text:"Food(198)",note,account,income_source}` to `/api/entry` (same grammar as before, built from the chip). 9 chips max (Income + first 8 categories, minus Income/Transfer/Investment).
- **Mix redesign applied**: Space Grotesk (self-hosted `app/ui/fonts/space-grotesk-{500,700}.ttf`, SIL OFL; the OFL.txt in fonts/ covers Bricolage only, **add Space Grotesk's OFL notice**), `--font` falls back to Bricolage; nav = **Today / Money / More** (`app/ui/app.js` ROUTES: routes with `sub: true` — Gym, Tasks, Goals, Invest, Bills — are hidden from the bar and listed on the new `app/ui/more.js` page; "More" is highlighted while on a sub page); **dark mode** via `prefers-color-scheme` (near-black + lime `#c6f432`) in `app/ui/style.css` (end of file); `<meta color-scheme="light dark">`.
- Verified on a scratch DB with Playwright: phone width renders, +Money arrived (₹12,000 → Left ₹10,800 with 10% saved-first), chip spend (Food ₹198 → Left ₹10,602, Where it went + W3 bar update), dark mode screenshot OK, no console errors. `cargo test -j 1`: 70 core + 17 server pass. NOT checked: desktop (≥900px) width, More page screenshot, Today page in dark mode, the other sub pages in dark mode (their per-area dark colours are set, contrast not audited).
- **Scratch-DB recipe** (never touch the real DB to test): PowerShell, `Stop-ScheduledTask LifeDash`, kill `lifedash-server`, `$env:Path="C:\Strawberry\perl\bin;"+$env:Path; $env:CARGO_BUILD_JOBS="1"; $env:LIFEDASH_DB="$env:TEMP\ld-scratch\lifedash.db"; cargo run -j 1 -p lifedash-server`, open http://127.0.0.1:3000/#/money, **`location.reload()` after any JS/hash change**. Afterwards re-run `install-windows.ps1` so the real task is back.
- Known loose ends from this change: `money-setup.js` / `money-year.js` / `money-tools.js` untouched but still reachable only under More; `unknownNames` helper was deleted with the old text box; pots code (`pots.rs`, `/api/money/pots*`, migration 0008) still dormant — delete the Rust + routes (keep the migration file: migrations are never edited/removed once released... it was only ever on this branch, but removing it would break any DB that already applied it, so keep it).
- Owner's real DB still holds earlier test data (a KGB PDF was imported into the wrong account once; 307 txns, mostly uncategorised). The owner authorised a wipe (2026-12-15) but the harness blocks deleting `%APPDATA%\LifeDash`; they must run it with the `!` prefix: stop task `LifeDash`, delete `%APPDATA%\LifeDash\lifedash.db*` (keep nothing; backups folder too if they want a clean start), start the task. Not yet done as far as Claude knows — ask.

### 2026-12-14 (money: finish list)
- **Starting balance** for existing accounts: `Store::set_opening` + `POST /api/money/accounts/opening {name, opening, opening_date}`; Setup form defaults to the coming 1 January in December. Activity before the date stops counting.
- **Balance check** on the Accounts card: type what the bank shows, get match / "₹X more/less, probably a missing spend/income". UI-only, no adjustment entry (owner fixes the missing entry instead).
- **Entries filters:** search (category/account/note/bank text/amount), category (from this month's entries, so typed-unknown names work), account; shows "n of m · net". Client-side over the loaded month.
- **CSV export:** "Download CSV" (month, honours filters) and "Download <year> as CSV" in Year summary. `app/ui/money-tools.js` (`matches`, `toCsv` with Excel formula guard + UTF-8 BOM, `balanceVerdict`), tests `node --test app/ui/money-tools.test.mjs`.
- **Spent-per-month bar chart** in Year summary (existing `barChart`).
- **Phone:** `LIFEDASH_HOST` env adds one allowed Host (tested: exact match only, `x.ts.net.evil.example` rejected). `scripts/phone-access.ps1`.
- Still missing for Money: bank statement import (samples), Android app + SMS.
### 2026-12-13 (Vivid redesign)
- Owner said the old dark UI felt "abandoned in 2015". New look **Vivid** (owner's pick): light background, colour per area (`[data-area]` on `<body>`: today teal, money green, gym orange, invest blue, bills pink, tasks violet, goals yellow), 2px ink borders, hard shadows, Bricolage Grotesque font (self-hosted, `app/ui/fonts/`). Nav: bottom bar on phones, sidebar ≥900px.
- **Global quick-add box** at the top of every page (`app/ui/quick.js`): `198 food swiggy` → money entry (extra words become the txn note; `add_quick_entry` gained a `note` param), `70.4kg` → weight, `todo pay rent tomorrow` → task. Money page keeps its own form (account/date pickers).
- **Health page removed**, weight moved to the bottom of Gym (`weight.js` → `weightCards`). API stays `/api/health/*`.
- Today: date is the heading; day timeline (Today / This week / Later) on the left, tiles + calendar on the right.
- Checked in a browser at 1360px and 390px: every page renders, no horizontal overflow (fix: `grid-template-columns: minmax(0,1fr)` on `.grid/.card/.stack`).
- Follow-ups: Today timeline doesn't show what was logged today yet.
### 2026-12-13 (website MVP)
- Built by 5 parallel module agents on worktree branches, merged into `website-money`. Migrations in order: 0001 txn, 0002 money (categories+aliases, accounts/wallets, transfers, income sources, budgets, year carry-over), 0003 bills (bill_item, iou_person, iou_entry), 0004 invest (holding, contrib, value, plan), 0005 gym+health, 0006 goals/tasks/notes/reading.
- Every module exposes `GET /api/<m>/summary?date=` → `{cards:[{title,value,detail}], due:[{date,title,kind}]}`; `app/ui/today.js` (default route) shows all cards, a merged "Coming up" list and a month calendar of due items (click a day to filter).
- Cross-module rows in `txn`: bill mark-paid → id `bill-{id}-{due}` (idempotent); investment contribution → `invest:<id>` (category Investment, not counted as spend). Transfers between wallets never count as spend/income. IOUs never create txns.
- `Store::backup_into` (VACUUM INTO); server `daily_backup` + `spawn_backups` thread (own connection).
- Verified in a browser on a scratch DB: all 8 pages render with no errors; quick add `Food(198) + Travel(80)` → Today shows ₹278 spent; a ₹199 bill shows on Today, in Coming up and on the calendar.
- **Known gaps:** opening balances default 0 (owner must enter real ones in Money → setup); no NAV/XIRR (manual values only); task monthly repeat drifts after month-end clamp (Jan 31→Feb 28→28); completing a repeating task can't be undone cleanly; no goal edit; no IOU entry edit/delete UI; no Health Connect import; Google Calendar sync and the Android app come after MVP. (v0.0.5: note edit now uses a dialog.)
- **2026-12-13 health trimmed to weight only** (owner: "too much"). Sleep/water/steps/mood/targets removed from core, API and UI; old `health_log` columns and `health_target` table are left in the DB unused (additive-migration rule). Weigh-in reminder on Today when the last weight is over 7 days old.
### 2026-12-13 (foundation for parallel modules)
- (Historic, removed again) Key file `<db>.key`: the DB is now plain SQLite, no key. Store opened once at startup in `Arc<Mutex<Store>>`.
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
- Local Windows Android build failed twice on OpenSSL/Perl. Moved APK builds to GitHub Actions (`android.yml`). Strawberry Perl kept: it is needed for Windows builds of the encrypted store. **[Superseded 2026-12-20: the database is plain SQLite, not encrypted.]**

### 2026-12-12 (later)
- Encrypted store committed. Desktop Tauri entry removed; `crates/server` local website added. Android project generated; first APK build failed on Perl. **[Superseded 2026-12-20: the database is plain SQLite, not encrypted.]**

### 2026-12-12
- Planned the project and researched it.
- Built the core crate and reconcile, then the Tauri shell, Today UI and sync design doc.
- Hardened CI and GitHub.
- Started the encrypted store. **[Superseded 2026-12-20: the database is plain SQLite, not encrypted.]**
- Added AGENTS.md + docs/PLAN.md for the Antigravity handover on 2026-12-18.

### 2026-12-12: decision
- Desktop changed from a Tauri app to a **local website** (axum server on the laptop, opened in the browser), at the owner's request. Android stays Tauri. The laptop server acts as a sync peer. The Tauri desktop shell remains until the server replaces it.

## 2026-12-14 — Statement import (SBI, Bank of Baroda) — **REMOVED 2026-12-15, history only**
- `crates/core/src/statement.rs`: `pdf_words` (lopdf 0.48, decrypts with password, walks content streams incl. Form XObjects) → `parse` (finds Date/Narration/Debit/Credit/Balance header, groups rows, checks each row against the running balance; any mismatch aborts the import).
- Verified on real Sep–Nov SBI (142 lines) and Nov BoB (14 lines) PDFs in `samples/` (gitignored). Rerun: `LIFEDASH_SAMPLE=… LIFEDASH_SAMPLE_PW=… cargo test -p lifedash-core real_sample -- --ignored --nocapture` (prints counts only).
- `reconcile` now also lets a statement line claim a hand-typed entry with no `line_key` (keeps the typed narration), so typed + imported spends aren't double counted.
- `POST /api/import/statement?account=NAME`, raw PDF body (10 MiB), password in `x-pdf-password` header. UI: Money → Accounts card → "Import bank statement".
- Not done: own-account transfers (SBIâ†’BoB/KGB "JOHAN JO/BARB|KLGB") still import as spend/income; Kerala Gramin Bank works with the same parser (verified on a real Sep–Dec PDF, 151 lines; KGB paints every word twice, so `pdf_words` drops exact duplicates).
- Balance guarantee: after every import the server compares the app's balance on the statement's last day (`Store::accounts_on`) with the statement's closing balance and returns `balance_ok`, `app_balance_minor`, `account_starts`. The UI shows a green "matches" line or a red mismatch with the difference, plus a one-click "start this account at the statement's opening balance on its first day" fix that re-runs the import.

## 2026-12-15 — Money planning page (replaces Pots)
- **Left this month** = income − max(saved-first reserve, invested) − goal set-asides − unpaid bills due ≤ month end − spent. Derived, nothing stored per month, so it applies itself to every income. Paying a bill moves it from "bills" to "spent" and Left does not change. Code: `crates/core/src/plan.rs` (4 tests), migration `0009_plan.sql` (`money_plan.saved_pct` default 10, `money_goal`), `crates/server/src/api/plan.rs` (`GET /api/money/plan?date=`, `POST /api/money/plan/saved`, goals GET/POST/delete).
- `GET /api/money/summary` (Today cards) now shows Left this month from the same plan.
- UI: `app/ui/money.js` hero (big Left, stacked colour bar, saved-first %), bills checklist (Paid → `/api/bills/{id}/pay`), goals card. Pots UI is removed. Pots code/routes (`pots.rs`, `/api/money/pots*`, migration 0008) are dormant, delete when sure.
- Shortcuts (also in the `plan.rs` header): a bill paid in the bank but not marked paid counts twice until marked; EveryDays bills reserve one instalment per month.
- Not yet: Mix-design nav (Today/Money/More), money-arrived split screen, month-end leftover review, bank-statement auto-marking of bills.
- Check done on a scratch DB: phone layout renders, Paid keeps Left unchanged. Dark mode and desktop not re-checked.

## 2026-12-19 - Savings card replaces Save-first
- Removed the Save-first reserve (`saved_pct`/`saved_fixed_minor` plan API + UI). Left this month = income - invested - goals - unpaid bills - spend. Columns stay in `money_plan` (unused, additive policy).
- Savings = an account with `is_savings=1` (migration 0012). Hero shows a Savings card with Add to savings / Withdraw (plain transfers, never income or spend). Accounts rows polished (badge, balance, Set balance, Mark as savings).

- Left now includes savings transfers: `savings_net_minor` (into savings minus out) is subtracted, so Add to savings lowers Left and Withdraw raises it (core `plan.rs`, test `savings_transfers_move_left_both_ways`).
- Year: start/closing balance only count accounts opened by then; `null` (shown "n/a") when none were (server `api/ledger.rs` year).
- Updates: `scripts/update-windows.ps1` backs up db+exe to `%APPDATA%\LifeDash\update-backups\<stamp>` (keeps 5), `git pull --ff-only`, builds, swaps, health-checks, auto-restores on failure; `-Rollback` restores the last backup. CI guard: core test `every_past_schema_version_upgrades_and_keeps_its_data`.
- Not done: phone auto-update (signed release APK + Obtainium or in-app prompt).


## 2026-12-20 - Install location (user request)
- Installer (NSIS) already has a folder-picker page (hidden only in passive/update runs, which reuse the old folder). `app/src-tauri/src/desktop.rs portable_data_dir()` now puts the DB, key, backups and the WebView2 cache (`data_directory(.. "webview")`) in `<install folder>\data` via `lifedash_server::set_data_dir`. Skipped in debug builds, when `LIFEDASH_DB` is set, or when an existing `%APPDATA%\LifeDash\lifedash.db` is found (so current users' data never moves); falls back to `%APPDATA%` if the folder is not writable.
- Not verified on a real install: install to `C:\LifeDash`, run, check nothing is written to AppData; uninstall leaves `data\` behind. Installing under `C:\Program Files` is not writable for a per-user app, so it falls back to `%APPDATA%`.
- Known leftovers outside the folder: installer registry keys (uninstall entry, Start Menu shortcut) and the autostart entry if enabled. Unavoidable for a Windows installer.
- Audit of the install-folder change (GO, no data-loss path; uninstall/update never touch `data\\`). MEDIUM, open: (1) reinstalling to a *different* folder starts empty and the old `data\\` is orphaned (only Excel export/import recovers it); (2) moving/renaming the install folder leaves a stale registry InstallLocation, so the next update installs into the old path with an empty DB; (3) if both `data\\lifedash.db` and the legacy `%APPDATA%` DB exist the portable one wins silently, and `backup_before_update` may back up the wrong one. LOW: a pre-existing read-only `data\\` gives a startup error, not the AppData fallback; OneDrive/Dropbox folders can corrupt SQLite WAL.
- Red-team (ranked): updater never run end to end; unsigned installer so SmartScreen; wrong numbers and untested uninstall/reinstall; no auth on 127.0.0.1:3000 on shared PCs; scope creep with one maintainer. Advice: release v0.0.1 then a trivial v0.0.2 to your own PC first, back up the signing key, stage to ~10 people, write a SmartScreen install guide, and ship Today/Money/Bills only.
