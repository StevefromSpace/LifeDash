# DEV ONLY (git checkout + background server). Installed-app users update from inside the app.
# Safe update: back up data, pull, build, swap, health-check; on any failure put the old
# program and the pre-update data back. Run from the repo root:
#   powershell -ExecutionPolicy Bypass -File scripts\update-windows.ps1
# Roll back by hand to the last update's backup:  ...update-windows.ps1 -Rollback
param([switch]$Rollback)
$ErrorActionPreference = "Stop"
$repo = Split-Path -Parent $PSScriptRoot
$app = Join-Path $env:LOCALAPPDATA "LifeDash"
$exe = Join-Path $app "lifedash-server.exe"
$data = Join-Path $env:APPDATA "LifeDash"
$stash = Join-Path $data "update-backups"
$url = "http://127.0.0.1:3000/"
if (Test-Path "C:\Strawberry\perl\bin") { $env:PATH = "C:\Strawberry\perl\bin;" + $env:PATH }

function Stop-App {
    Stop-ScheduledTask -TaskName LifeDash -ErrorAction SilentlyContinue
    Get-Process lifedash-server -ErrorAction SilentlyContinue | Stop-Process -Force
    Start-Sleep 2
}
function Restore($dir) {
    # An old program cannot read a database that a newer one already migrated, so the data goes back too.
    Stop-App
    Get-ChildItem $data -File -Filter "lifedash.db*" | Remove-Item -Force
    Get-ChildItem $dir -File -Filter "lifedash.db*" | Copy-Item -Destination $data -Force
    Copy-Item (Join-Path $dir "lifedash-server.exe") $exe -Force
    $prev = (Get-Content (Join-Path $dir "commit.txt")).Trim()
    git -C $repo reset --hard $prev | Out-Null
    Start-ScheduledTask -TaskName LifeDash
}
function Healthy {
    for ($i = 0; $i -lt 15; $i++) {
        Start-Sleep 2
        try { if ((Invoke-WebRequest $url -UseBasicParsing -TimeoutSec 5).StatusCode -eq 200) { return $true } } catch {}
    }
    return $false
}

if ($Rollback) {
    $last = Get-ChildItem $stash -Directory | Sort-Object Name | Select-Object -Last 1
    if (-not $last) { throw "no update backup found in $stash" }
    Restore $last.FullName
    Write-Host "Rolled back to $($last.Name)."; return
}

if (git -C $repo status --porcelain) { throw "uncommitted changes in $repo - commit or stash them first" }
$stamp = Get-Date -Format "yyyyMMdd-HHmmss"
$dir = Join-Path $stash $stamp
New-Item -ItemType Directory -Force $dir | Out-Null

Stop-App   # stopped first so the WAL is flushed and the copy is consistent
Get-ChildItem $data -File -Filter "lifedash.db*" | Copy-Item -Destination $dir
Copy-Item $exe (Join-Path $dir "lifedash-server.exe") -Force
(git -C $repo rev-parse HEAD) | Set-Content (Join-Path $dir "commit.txt")
# keep only the 5 newest update backups
Get-ChildItem $stash -Directory | Sort-Object Name -Descending | Select-Object -Skip 5 | Remove-Item -Recurse -Force

try {
    git -C $repo pull --ff-only
    if ($LASTEXITCODE -ne 0) { throw "git pull failed" }
    cargo build --release --locked -p lifedash-server --manifest-path (Join-Path $repo "Cargo.toml")
    if ($LASTEXITCODE -ne 0) { throw "build failed" }
    Copy-Item (Join-Path $repo "target\release\lifedash-server.exe") $exe -Force
    Start-ScheduledTask -TaskName LifeDash
    if (-not (Healthy)) { throw "new version did not answer on $url" }
    Write-Host "Updated. Backup kept in $dir (undo with -Rollback)."
} catch {
    Write-Host "Update failed: $_ - restoring the previous version and data." -ForegroundColor Red
    Restore $dir
    if (Healthy) { Write-Host "Restored. Nothing was lost." } else { Write-Host "Restore started but not answering; backup is in $dir" -ForegroundColor Red }
    exit 1
}
