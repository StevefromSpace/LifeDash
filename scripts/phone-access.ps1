# Lets your phone open LifeDash over Tailscale (private network between your own devices only).
# Before: install Tailscale on this laptop and on the phone, and sign in to the same account on both.
# Run:  powershell -ExecutionPolicy Bypass -File scripts\phone-access.ps1
# Undo: tailscale serve reset; [Environment]::SetEnvironmentVariable("LIFEDASH_HOST", $null, "User")
$ErrorActionPreference = "Stop"
$ts = Get-Command tailscale -ErrorAction SilentlyContinue
if (-not $ts) { $ts = Get-Item "C:\Program Files\Tailscale\tailscale.exe" -ErrorAction SilentlyContinue }
if (-not $ts) { throw "Tailscale is not installed. Get it from https://tailscale.com/download and sign in first." }
$tsExe = if ($ts.Source) { $ts.Source } else { $ts.FullName }

$name = ((& $tsExe status --json | ConvertFrom-Json).Self.DNSName).TrimEnd(".")
if (-not $name) { throw "Tailscale is not signed in on this laptop." }

# HTTPS on https://<name>/ for tailnet devices only, forwarded to the local server. The server stays on 127.0.0.1.
& $tsExe serve --bg 3000
if ($LASTEXITCODE -ne 0) { throw "tailscale serve failed (enable HTTPS certificates in the Tailscale admin console, then retry)" }

# The server only answers to host names it knows; tell it this one.
[Environment]::SetEnvironmentVariable("LIFEDASH_HOST", $name, "User")
Stop-ScheduledTask -TaskName LifeDash -ErrorAction SilentlyContinue
Get-Process lifedash-server -ErrorAction SilentlyContinue | Stop-Process -Force
Start-ScheduledTask -TaskName LifeDash
Write-Host "Done. On your phone (Tailscale on), open: https://$name  then Chrome menu > Add to Home screen."
