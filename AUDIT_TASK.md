# Task for Antigravity: remaining UI audit items (LifeDash, UI-only)

Read AGENTS.md first. Work ONLY in app/ui/ (plain HTML/CSS/JS). Do NOT touch crates/, migrations, or any API shape. Production app: never break existing data; no new dependencies. After each item run `node --test app/ui/*.test.mjs` (must stay green) and commit with a conventional message. Do not push.

1. Transfer badges (#6): in the Money transaction rows (app/ui/money.js txnRow), rows whose category is "Transfer" (own-account moves, auto-detected) get a small "Transfer" badge and muted amount colour, and are never styled as income/expense.
2. Native confirm dialogs (#9): replace every window.confirm()/alert() in app/ui/*.js with the existing <dialog> pattern (see editDialog / #edit-dialog in money.js; helpers in app/ui/money-ui.js). One small shared helper `confirmDialog(message, okLabel)` returning a Promise<boolean>; keyboard accessible (Esc cancels, focus on the safe button).
3. Today reset button (#10): on the Today page (app/ui/today.js) add a quiet "Reset view" control that restores the default period/anchor date (today, Day mode) so the user never gets lost after paging. Keep it small; only visible when the view is not at today.
4. Compact selects (#11, #12): the account/category <select>s and the Money entry rows take too much room, especially at phone width (390px). Make them compact (smaller min-height ~36px, tighter padding, one row where it fits) without hurting tap targets (>=36px) or contrast. Check at 390px and 1280px widths for no horizontal scroll.

When done, append a short entry to docs/HANDOFF.md ("UI audit items 6, 9-12"): what changed + what you did NOT verify. Final message: list of commits and anything unfinished.
