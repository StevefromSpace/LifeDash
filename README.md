# LifeDash

A personal life dashboard (money first) that runs entirely on your own Windows computer. No account, no cloud.

**Today, Money, bills, investments, gym and weight, goals, tasks, notes, reading.**

## Install (Windows 10/11, about 2 minutes)

1. Open the [latest release](https://github.com/StevefromSpace/LifeDash/releases/latest) and download the `LifeDash_..._x64-setup.exe` file under **Assets**.
2. Double-click it. Windows will say **"Windows protected your PC"**. This is expected: the installer is not yet code-signed. Click **More info**, then **Run anyway**.
3. When the installer asks for a folder, pick a plain local one such as `C:\LifeDash`.
   Do **not** use OneDrive, Dropbox, Desktop or `C:\Program Files`, and never move the folder later (uninstall and reinstall instead).
4. Finish, then open **LifeDash** from the Start menu. It lives in the system tray; right-click the tray icon to quit.
5. Updates arrive by themselves. A backup is taken first.

Your data is in the `data` folder inside the install folder. **Copy that folder somewhere safe now and then; that is your backup.**
You can also export everything to Excel from inside the app.

### Something wrong?
- Wrong number or a bug: [open an issue](https://github.com/StevefromSpace/LifeDash/issues/new) and say what you did and what you expected. Never attach bank statements or screenshots with real balances.
- App will not start: read `startup-error.txt` in the data folder and attach it to the issue.
- Check your download if you like: compare its SHA256 (`Get-FileHash <file>` in PowerShell) with the one in the release notes.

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
