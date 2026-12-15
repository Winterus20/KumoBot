<#
.SYNOPSIS
    One-command live smoke test for the running kumod.

    Read-only contract: this script never deletes, clears or rewrites anything.
    It reads the daemon health, lists the bots, sends ONE user message to one
    bot and waits for the assistant reply that turn produces. Exit code 0 = PASS,
    1 = FAIL; the last line is a single PASS/FAIL summary.

    The existing daemon is always preferred: nothing is started by default. With
    -StartDaemon the script launches .\scripts\dev.ps1 (hidden) and waits for
    health, which also reuses a daemon that is already up (dev.ps1 owns the
    single-daemon rule).

    Steps and what each proves:
      1  GET  /api/health                      daemon is alive and not degraded
      2  GET  /api/bots                        a target bot exists (primary by default)
      3  GET  /api/bots/{id}/messages?limit=5  baseline of already-known message ids
      4  POST /api/bots/{id}/messages          the turn was accepted (turn_id returned)
      5  GET  .../messages?limit=10  (poll)    a NEW non-empty assistant message exists

    This costs one real model call per run: do not wire it into a loop.

.PARAMETER Port
    Daemon port (default 8787).

.PARAMETER BotId
    Target bot id. Omitted: the primary bot, else the first bot in the roster.

.PARAMETER TimeoutSec
    Upper bound for both the daemon-start wait and the reply wait (default 60).

.PARAMETER StartDaemon
    Start the daemon through scripts\dev.ps1 when nothing answers. Off by
    default: without it the script only reports that the daemon is down.

.PARAMETER Prompt
    Message text sent to the bot. ASCII by design, so Windows PowerShell 5.1
    encoding quirks can never confuse the smoke path.
#>
[CmdletBinding()]
param(
    [int]$Port = 8787,
    [string]$BotId = "",
    [int]$TimeoutSec = 60,
    [switch]$StartDaemon,
    [string]$BindHost = "127.0.0.1",
    [string]$Prompt = "Smoke test: reply with the single word OK."
)

$ErrorActionPreference = "Stop"
$repoRoot = Split-Path -Parent $PSScriptRoot
$base = "http://$($BindHost):$Port"

function Write-Fail {
    param([string]$Message)
    Write-Host "[smoke] FAIL $Message" -ForegroundColor Red
    exit 1
}

function Get-Json {
    param([string]$Path)
    return Invoke-RestMethod -Uri "$base$Path" -Method Get -TimeoutSec 10 -ErrorAction Stop
}

# Array form of Get-Json that never yields a lone $null element: an empty
# JSON array deserializes to $null under Windows PowerShell 5.1, and
# @($null) would read as one element and dereference null fields.
function Get-JsonArray {
    param([string]$Path)
    return @(Get-Json -Path $Path | Where-Object { $null -ne $_ })
}

function Get-Health {
    try {
        return (Get-Json -Path "/api/health")
    }
    catch {
        return $null
    }
}

Write-Host "[smoke] target $base ($repoRoot)" -ForegroundColor Cyan

# --- 1. Daemon health ----------------------------------------------------
$health = Get-Health
if ($null -eq $health) {
    if (-not $StartDaemon.IsPresent) {
        Write-Fail "daemon not reachable on $base; start it with .\scripts\dev.ps1, or rerun this script with -StartDaemon."
    }
    $shellExe = if (Get-Command pwsh -ErrorAction SilentlyContinue) { "pwsh.exe" } else { "powershell.exe" }
    $devScript = Join-Path $PSScriptRoot "dev.ps1"
    Write-Host "[smoke] starting the daemon via scripts\dev.ps1 (hidden)..." -ForegroundColor Yellow
    Start-Process -FilePath $shellExe `
        -ArgumentList @("-NoProfile", "-ExecutionPolicy", "Bypass", "-File", $devScript, "-Port", $Port, "-BindHost", $BindHost) `
        -WorkingDirectory $repoRoot -WindowStyle Hidden | Out-Null
    $startDeadline = (Get-Date).AddSeconds($TimeoutSec)
    while ((Get-Date) -lt $startDeadline) {
        Start-Sleep -Seconds 1
        $health = Get-Health
        if ($null -ne $health) { break }
    }
    if ($null -eq $health) {
        Write-Fail "daemon did not answer on $base within ${TimeoutSec}s after -StartDaemon."
    }
}
if ($health.status -ne "ok") {
    Write-Fail ("daemon health is '{0}' (journal_error={1}); fix the daemon before trusting a turn result." -f $health.status, $health.journal_error)
}
Write-Host ("[smoke] health: ok (version {0}, uptime {1}s)" -f $health.version, $health.uptime_secs) -ForegroundColor Green

# --- 2. Bots -------------------------------------------------------------
try {
    $bots = Get-JsonArray -Path "/api/bots"
}
catch {
    Write-Fail "GET /api/bots failed: $_"
}
if ($bots.Count -eq 0) {
    Write-Fail "no bots configured; nothing to smoke-test."
}
if ($BotId) {
    $bot = $bots | Where-Object { $_.id -eq $BotId } | Select-Object -First 1
    if (-not $bot) {
        Write-Fail ("bot '{0}' not found (roster: {1})." -f $BotId, (($bots | ForEach-Object { $_.id }) -join ", "))
    }
}
else {
    $bot = $bots | Where-Object { $_.is_primary } | Select-Object -First 1
    if (-not $bot) { $bot = $bots[0] }
}
Write-Host ("[smoke] bots: {0} (target: {1} = {2}, provider {3}, model {4})" -f $bots.Count, $bot.name, $bot.id, $bot.provider, $bot.model) -ForegroundColor Green

# --- 3. Baseline ---------------------------------------------------------
try {
    $baseline = Get-JsonArray -Path "/api/bots/$($bot.id)/messages?limit=5"
}
catch {
    Write-Fail "GET /api/bots/$($bot.id)/messages failed: $_"
}
$knownIds = @{}
foreach ($message in $baseline) { $knownIds[$message.id] = $true }
Write-Host ("[smoke] baseline: {0} recent message(s) recorded" -f $baseline.Count) -ForegroundColor DarkGray

# --- 4. Send one message -------------------------------------------------
$payload = @{ content = $Prompt; attachment_ids = @() } | ConvertTo-Json -Compress
try {
    $ack = Invoke-RestMethod -Uri "$base/api/bots/$($bot.id)/messages" -Method Post `
        -Body $payload -ContentType "application/json" -TimeoutSec 15 -ErrorAction Stop
}
catch {
    Write-Fail "POST /api/bots/$($bot.id)/messages failed: $_"
}
if (-not $ack.accepted) {
    Write-Fail "the daemon did not accept the message (turn_id=$($ack.turn_id))."
}
Write-Host ("[smoke] sent: turn {0} accepted for bot {1}" -f $ack.turn_id, $bot.id) -ForegroundColor Green

# --- 5. Wait for the reply ----------------------------------------------
$watch = [System.Diagnostics.Stopwatch]::StartNew()
$reply = $null
while ($watch.Elapsed.TotalSeconds -lt $TimeoutSec) {
    Start-Sleep -Milliseconds 750
    try {
        $messages = Get-JsonArray -Path "/api/bots/$($bot.id)/messages?limit=10"
    }
    catch {
        Write-Fail "GET /api/bots/$($bot.id)/messages failed while waiting: $_"
    }
    $candidate = $messages |
        Where-Object {
            $_.role -eq "assistant" -and
            -not $knownIds.ContainsKey($_.id) -and
            $_.content_text -and $_.content_text.Trim().Length -gt 0
        } |
        Select-Object -Last 1
    if ($candidate) {
        $reply = $candidate
        break
    }
}

if ($null -eq $reply) {
    Write-Fail ("no assistant reply within {0:N1}s (bot={1} turn={2}); the turn likely failed - check GET /api/events?since=0 for a turn_error." -f $watch.Elapsed.TotalSeconds, $bot.id, $ack.turn_id)
}

$preview = ($reply.content_text -replace "\s+", " ").Trim()
if ($preview.Length -gt 60) { $preview = $preview.Substring(0, 60) + "..." }
Write-Host ("[smoke] reply: {0}" -f $preview) -ForegroundColor Green
Write-Host ("[smoke] PASS bot={0} ({1}) provider={2} model={3} turn={4} reply_chars={5} elapsed={6:N1}s" -f `
        $bot.name, $bot.id, $bot.provider, $bot.model, $ack.turn_id, $reply.content_text.Length, $watch.Elapsed.TotalSeconds) -ForegroundColor Green
exit 0
