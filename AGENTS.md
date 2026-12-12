# AGENTS.md: instructions for AI coding agents (Codex, Claude, etc.)

**Read these first, in this order. Do not ask the owner things these files already answer.**
1. `docs/HANDOFF.md`: the current status, next steps and log. This is the living source of truth.
2. `docs/PLAN.md`: the approved product plan, research, architecture and timeline. Every decision there is already made.
3. `docs/sync-design.md`: the sync protocol to implement.

## Owner's standing decisions (already answered; don't re-ask)
- **Banks:**
  - SBI, Kerala Gramin Bank and Bank of Baroda for now. Multi-currency comes later (the owner lives and works in India now; may work abroad in the future while investing in India).
  - Statement and SMS samples are pending from the owner. Kerala Gramin Bank is the priority. Remind them; don't block other work.
- **Apps:**
  - **Desktop = local website** (decided 2026-12-12): a Rust `axum` server on the laptop, bound to 127.0.0.1 (plus Tailscale later), serving the same `app/ui` in the browser. Android = Tauri v2 app (needs SMS access). Each device has a local encrypted DB, and devices sync peer-to-peer over Tailscale/LAN. A home server comes later.
  - No cloud services for user data.
- **SMS auto-logging:**
  - SMS creates *provisional* transactions, and statements reconcile them (`crates/core/src/reconcile.rs`).
  - There must never be duplicates, and SMS rows are never silently deleted.
- **AI:** fully local, embedded via `mistralrs` behind a cargo feature. **No Ollama, and no data leaves the device.**
- **Updates:**
  - Automatic, from GitHub Releases, with no uninstall/reinstall.
  - Desktop uses signed `tauri-plugin-updater`. Android uses the same keystore with an increasing versionCode.
- **Calendar:** two-way Google Calendar. Samsung Calendar shows Google calendars.

## Non-negotiable engineering rules (production app)
- Treat this as a **production** app holding real financial and health data. Nothing may break between updates, and no data may be lost.
- **Branches + PRs only.** `main` is protected (admins included). CI must pass: the `check`, `supply-chain` (cargo-deny + audit) and `secrets` (gitleaks) jobs.
- **Migrations:**
  - Additive-only, never edited after release.
  - The store backs up before migrating and refuses a DB newer than the app.
- **Money:** `amount_minor: i64` plus a currency code. Never floats.
- **Code rules:**
  - `unsafe_code = "forbid"`.
  - No `unwrap()` outside tests.
  - `cargo fmt`, and `cargo clippy -- -D warnings` clean.
  - Add tests for every money, sync or security path.
- **Never commit personal data** (statements, SMS, `.db` files, keys). See `.gitignore`.
- Conventional commits (`feat:`, `fix:`, `docs:`, `ci:`...).
- **After every piece of work, update `docs/HANDOFF.md`** (status, next steps and a dated log entry) in the same PR.

## Commands
```
cargo fmt --all
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cd app && cargo tauri dev        # desktop app
```
