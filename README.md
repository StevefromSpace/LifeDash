# LifeDash

A personal life dashboard (money first) that runs entirely on your own computer.

## Privacy
- All data stays on your device, in the `data` folder inside the folder you chose in the installer (e.g. `C:\LifeDash\data\lifedash.db`; older installs keep `%APPDATA%\LifeDash\lifedash.db`) (plain SQLite, **not encrypted**; protect it with your Windows login / disk encryption).
- The only network call is the update check to GitHub Releases. Nothing else leaves the machine.

## Backups and restore
- Pick a plain local folder (not OneDrive/Dropbox/Desktop, and not `C:\Program Files`), and never move it after installing: uninstall and reinstall instead. Back up the `data` folder yourself.
- A copy is taken daily into `backups` next to the database (newest 14 kept) and before every update.
- To restore: quit LifeDash (tray icon → Quit), copy a backup over `lifedash.db`, start it again.
- You can also export / import everything as an Excel workbook from the app.

## Development
See `AGENTS.md` and `docs/HANDOFF.md`.
