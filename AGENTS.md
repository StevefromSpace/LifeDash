# AGENTS.md: instructions for AI coding agents (Codex, Claude, Antigravity, etc.)

**Read these first, in this order. Do not ask the owner things these files already answer.**
1. `docs/HANDOFF.md`: the current status, next steps and log. This is the living source of truth.
2. `docs/PLAN.md`: the approved product plan, research, architecture and timeline. Every decision there is already made.
3. `docs/sync-design.md`: the sync protocol to implement.

**Roles and how Antigravity is run (`bili antigravity -- -p ... --mode accept-edits`): see "Who is doing what" in `docs/HANDOFF.md`.** Antigravity is the default worker for `app/ui` polish and docs; Claude reviews and merges.

## Owner's standing decisions (already answered; don't re-ask)
- **Banks:**
  - SBI, Kerala Gramin Bank and Bank of Baroda for now. Multi-currency comes later (the owner lives and works in India now; may work abroad in the future while investing in India).
  - Bank statement import (PDF/CSV) was built and then deliberately removed (2026-12-15); don't re-add it unprompted. Backup/restore is the Excel export + import.
- **Apps:**
  - **Desktop = local website** (decided 2026-12-12): a Rust `axum` server on the laptop, bound to 127.0.0.1 (plus Tailscale later), serving the same `app/ui` in the browser. Android = Tauri v2 app (needs SMS access). Each device has a local plain SQLite DB (no encryption, by owner decision 2026-12-20), and devices sync peer-to-peer over Tailscale/LAN. A home server comes later.
  - No cloud services for user data.
- **SMS auto-logging (future, Android only, not built):** SMS would create transactions on the phone. There must never be duplicates, and SMS rows are never silently deleted. The old statement-reconcile code was removed.
- **AI:** fully local, embedded via `mistralrs` behind a cargo feature. **No Ollama, and no data leaves the device.**
- **Updates:**
  - Automatic, from GitHub Releases, with no uninstall/reinstall.
  - Desktop uses signed `tauri-plugin-updater`. Android uses the same keystore with an increasing versionCode.
- **Colour scheme (2026-12-22):** the v0.0.8 colours are permanent, in dark and light. Don't change the palette or which accent a page uses unless the owner asks. The Invest page keeps Money's accent; the Invest card and dots on Today stay blue.
- **Calendar:** two-way Google Calendar. Samsung Calendar shows Google calendars.

## Non-negotiable engineering rules (production app)
- Treat this as a **production** app holding real financial and health data. Nothing may break between updates, and no data may be lost.
  - **This holds for every update, minor and major, with no exceptions.** Existing databases must open and keep all their data after any release. Never rename or drop columns/tables or change the meaning of stored values; add new ones and migrate forward. A release that cannot guarantee this does not ship, and a test that opens a database from the previous release belongs in the PR.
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

## Adding a module
Copy the money module. One module = one file per layer, nothing shared edited except the lists below.
1. **Core** `crates/core/src/<module>.rs`: types + `impl Store { pub fn ... }` using `self.conn` (`pub(crate)`); `#[cfg(test)]` tests with `tempfile` + `Store::open`. Add `pub mod <module>;` in `lib.rs`.
2. **Migration** `crates/core/migrations/NNNN_<module>.sql` (next free number, additive only), appended to `MIGRATIONS` in `store.rs`. Prefix tables with the module name; money as `*_minor INTEGER`.
3. **API** `crates/server/src/api/<module>.rs` with `pub fn routes() -> Router<AppState>`; add `mod <module>;` and `.merge(<module>::routes())` in `api/mod.rs`. Handlers: `with_store(&st, move |s| Ok(s.method(..)?)).await` (runs in spawn_blocking, returns `Json<T>`; `?` on `StoreError` gives 500; `run_store` returns raw `T`). Return `ApiError::new(StatusCode::X, "msg")` for user errors. Writes are POST and need header `x-lifedash` (the `api()` JS helper adds it). Test with `api::test_util::{test_state, post, send}`.
4. **UI** `app/ui/<module>.js` exporting `render(viewEl)` (use `api.js` helpers; `textContent` only for data), plus one line in `ROUTES` in `app/ui/app.js`: `{ hash: "#/x", label: "X", area: "x", module: "./x.js", icon: "<svg path d>" }` (add a `[data-area="x"]` colour block in `style.css`).
5. If the module has anything for the Today screen: `GET /api/<module>/summary?date=` returning `{cards:[{title,value,detail}], due:[{date,title,kind}]}`, and one line in `SOURCES` in `app/ui/today.js`.
6. Update `docs/HANDOFF.md` (layout, status, dated log). Run fmt, clippy, tests.

## Commands
```
cargo fmt --all
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cd app && cargo tauri dev        # desktop app
```
