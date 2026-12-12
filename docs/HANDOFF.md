# LifeDash: handoff

> This is the living status file. **Update it at the end of every piece of work** (newest entry at the top of the log).
> Anyone, human or AI, should be able to read only this file and continue the work.

## What LifeDash is
LifeDash is a local-first personal life dashboard. It covers money, investments, gym, health, goals, calendar, bills, tasks and notes. It runs as a Windows desktop app and an Android app, built with Tauri v2 and a shared Rust core. Data is stored encrypted on each device and synced directly between devices (over Tailscale or LAN). There is no cloud, and the AI runs locally.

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
| `crates/core/src/reconcile.rs` | Matches SMS transactions against statements (RRN first, then amount ±2 days) |
| `crates/core/src/store.rs` | Encrypted SQLite (SQLCipher) store, additive migrations, backup before migrate, refuses newer DBs |
| `crates/server/` | **Desktop = local website**: axum on 127.0.0.1:3000 serving `app/ui` (CSP, nosniff, frame-deny) |
| `crates/core/migrations/` | `NNNN_name.sql`, additive only |
| `app/src-tauri/` | Tauri v2 **Android** app (`com.lifedash.app`); desktop entry removed. `gen/android` = Android Studio project |
| `app/ui/` | Static UI (no npm): Today screen with demo data |
| `docs/sync-design.md` | Sync protocol design (HLC LWW, Noise, QR pairing) |
| `.github/workflows/ci.yml` | fmt, clippy, tests, cargo-deny, audit, gitleaks |

## How to run
```
cargo test --workspace            # all tests
cargo run -p lifedash-server      # desktop website -> open http://127.0.0.1:3000
cargo tauri android build --debug --target aarch64 --apk   # phone (from app/)
```

## Current status
- **Branch:** `phase-0-core`, pushed. A PR into `main` is open; CI must go green.
- **Done:**
  - core + reconcile + encrypted store (15 tests)
  - desktop local-website server (2 tests)
  - Today UI (demo data)
  - Android project generated
  - sync design doc, CI hardening and GitHub security
- **Windows build needs Strawberry Perl** on PATH (vendored OpenSSL for SQLCipher). Git Bash's perl fails with `Can't locate Locale/Maketext/Simple.pm`. GitHub Windows runners already have it.
- **Android build:** first attempt failed on that same Perl issue; retrying with Strawberry Perl. Not yet run on the phone (Samsung Galaxy A16, USB debugging on).
- **Waiting on the user:** masked statement + SMS samples from **Kerala Gramin Bank, SBI and Bank of Baroda**.

## Next steps
1. Get the Android APK building and installed on the phone (`adb install`).
2. Get CI green on the PR and merge.
3. Login (password + session cookie, argon2) for the website; it unlocks the store. PIN lock on Android.
4. Serve real data: JSON API in `crates/server`, Tauri commands on Android; replace demo data in `app/ui/app.js`.
5. Autostart the server on Windows login.
6. Bank parsers once samples arrive.
7. Sync per `docs/sync-design.md` (laptop server is a sync peer). Open points: `reconcile` must be order-independent, and a new migration is needed (`user_hlc`, `extra_json`, `sync_*`).

## Log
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
