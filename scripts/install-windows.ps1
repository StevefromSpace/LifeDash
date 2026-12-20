# DEV ONLY: the installed app (NSIS setup) bundles its own server. Do not use this with it; it registers a
# background server that can shadow the app. Remove that with: Unregister-ScheduledTask LifeDash
# Builds the LifeDash website server and starts it hidden at every Windows login.
# Run from the repo root:  powershell -ExecutionPolicy Bypass -File scripts\install-windows.ps1
# Re-run after `git pull` to update. Remove with:  Unregister-ScheduledTask LifeDash
$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot
$dest = Join-Path $env:LOCALAPPDATA "LifeDash"
$exe = Join-Path $dest "lifedash-server.exe"

# (No OpenSSL or Perl needed any more: the database is plain SQLite.)
if (Test-Path "C:\Strawberry\perl\bin") { $env:PATH = "C:\Strawberry\perl\bin;" + $env:PATH }
cargo build --release --locked -p lifedash-server --manifest-path (Join-Path $repo "Cargo.toml")
if ($LASTEXITCODE -ne 0) { throw "build failed" }

# Stop the running copy so the exe can be replaced. Data stays in %APPDATA%\LifeDash.
Stop-ScheduledTask -TaskName LifeDash -ErrorAction SilentlyContinue
Get-Process lifedash-server -ErrorAction SilentlyContinue | Stop-Process -Force
New-Item -ItemType Directory -Force $dest | Out-Null
Copy-Item (Join-Path $repo "target\release\lifedash-server.exe") $exe -Force

# shortcut: UI files are served from this repo's app\ui (path baked in at build), so keep the repo where it is; embed the UI when we ship releases.
$action = New-ScheduledTaskAction -Execute "conhost.exe" -Argument "--headless `"$exe`""
$trigger = New-ScheduledTaskTrigger -AtLogOn -User $env:USERNAME
$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
    -ExecutionTimeLimit 0 -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1)
Register-ScheduledTask -TaskName LifeDash -Action $action -Trigger $trigger -Settings $settings -Force | Out-Null
Start-ScheduledTask -TaskName LifeDash
Write-Host "LifeDash installed. It starts at login: http://127.0.0.1:3000"
