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
| `crates/core/src/store.rs` | Encrypted SQLite (SQLCipher) store + migrations *(in review)* |
| `crates/core/migrations/` | `NNNN_name.sql`, additive only |
| `app/src-tauri/` | Tauri v2 shell (`com.lifedash.app`, strict CSP) |
| `app/ui/` | Static UI (no npm): Today screen with demo data |
| `docs/sync-design.md` | Sync protocol design (HLC LWW, Noise, QR pairing) |
| `.github/workflows/ci.yml` | fmt, clippy, tests, cargo-deny, audit, gitleaks |

## How to run
```
cargo test --workspace            # all tests
cargo tauri dev                   # run desktop app (from app/)
```

## Current status
- **Branch:** `phase-0-core`, pushed. There is no PR yet; one will open once the store lands.
- **Done:**
  - core workspace and reconcile (7 tests)
  - Tauri desktop shell
  - Today UI
  - sync design doc
  - CI hardening and GitHub security (secret scanning + push protection, Dependabot, branch protection)
- **In progress:** encrypted store (Sonnet worker).
- **Blocked or waiting on the user:**
  - Bank statement and SMS samples from **Kerala Gramin Bank, SBI and Bank of Baroda** (masked). These are needed for the parsers.
  - The Android Studio SDK and NDK install is in progress on the user's machine. Use a real phone with USB debugging; no emulator is needed.

## Next steps
1. Review and commit the store, open a PR, and get CI green.
2. Set up the Android build (`cargo tauri android init`) once the SDK is ready.
3. Add a PIN lock and wire the Today screen to real data (Tauri commands).
4. Build the bank parsers once samples arrive.
5. Implement sync per `docs/sync-design.md`. Open points: `reconcile` must be order-independent for concurrent merge, and a new migration is needed (`user_hlc`, `extra_json`, `sync_*`).

## Log
### 2026-12-12
- Planned the project and researched it.
- Built the core crate and reconcile, then the Tauri shell, Today UI and sync design doc.
- Hardened CI and GitHub.
- Started the encrypted store.
- Added AGENTS.md + docs/PLAN.md for the Codex handover on 2026-12-18.

### 2026-12-12: decision
- Desktop changed from a Tauri app to a **local website** (axum server on the laptop, opened in the browser), at the owner's request. Android stays Tauri. The laptop server acts as a sync peer. The Tauri desktop shell remains until the server replaces it.
