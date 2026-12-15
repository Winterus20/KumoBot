<#
.SYNOPSIS
    Builds kumod + kumo-rune (debug) and starts the local kumod daemon
    for solo development. The Rune UI is a separate native binary:
    launch it with `cargo run -p kumo-rune` (or .\target\debug\kumo-rune.exe)
    in another terminal; it connects to kumod on 127.0.0.1:8787 by default.

    One daemon only: kumod is single by contract here. If something already
    serves the target port this script reuses it and exits 0 without starting
    a second process (measured 2026-12-15: three kumod processes piled up and
    one held 8787, so the next launch could not bind). Orphan kumod
    processes that own no port are stopped and reported; a kumod that
    listens on a *different* port is a deliberate second instance (another
    checkout) and is left alone, also reported.

    Fast path: when both debug binaries exist and are newer than the
    sources (and -ForceBuild is absent), kumod.exe launches directly.
    -Fast forces that freshness check; a missing binary is still built.
#>
[CmdletBinding()]
param(
    [string]$BindHost = "127.0.0.1",
    [int]$Port = 8787,
    [string]$DataDir = ".kumo-data",
    [switch]$Fast,
    [switch]$ForceBuild,
    # Deprecated no-op kept for muscle memory: there is no separate UI
    # build step anymore (Rune UI builds with the workspace).
    [switch]$SkipUiBuild
)

$ErrorActionPreference = "Stop"
$repoRoot = Split-Path -Parent $PSScriptRoot
$selfPid = [int]$PID

# PID currently LISTENING on $LocalPort, or 0 when the port is free.
# Get-NetTCPConnection is the primary path (present on Windows 8+);
# netstat parsing keeps the check working on hosts without the NetTCPIP
# cmdlets, where the port probes for a second daemon are then unavailable.
function Get-ListenerPid {
    param([int]$LocalPort)

    try {
        $conns = Get-NetTCPConnection -LocalPort $LocalPort -State Listen -ErrorAction Stop
        if ($conns) {
            return [int]($conns | Select-Object -First 1).OwningProcess
        }
        return 0
    }
    catch {
        $lines = & netstat -ano 2>$null
        foreach ($line in $lines) {
            if ($line -match "^\s*TCP\s+[^:]+:(\d+)\s+[^:]+:\d+\s+LISTENING\s+(\d+)\s*$") {
                if ([int]$Matches[1] -eq $LocalPort) {
                    return [int]$Matches[2]
                }
            }
        }
        return 0
    }
}

# Every local listening port held by one PID (empty when the NetTCPIP
# cmdlets are unavailable).
function Get-ListeningPortsForPid {
    param([int]$TargetPid)

    try {
        return @(Get-NetTCPConnection -State Listen -OwningProcess $TargetPid -ErrorAction Stop |
            ForEach-Object { [int]$_.LocalPort })
    }
    catch {
        return @()
    }
}

# Stops kumod processes that cannot serve this turn, keeping exactly one:
# $KeepPid when it owns the port, otherwise none survives (a fresh daemon
# is about to bind $KeepPort). Called with the current process filtered out.
function Stop-OrphanKumods {
    param(
        [int]$KeepPid,
        [int]$KeepPort,
        [object[]]$Processes
    )

    if ($Processes.Count -eq 0) {
        return
    }
    foreach ($proc in $Processes) {
        if ($proc.Id -eq $KeepPid) {
            continue
        }
        $foreignPorts = @(Get-ListeningPortsForPid -TargetPid $proc.Id |
            Where-Object { $_ -ne $KeepPort })
        if ($foreignPorts.Count -gt 0) {
            Write-Host "[dev] Leaving kumod PID $($proc.Id) alone: it serves port(s) $($foreignPorts -join ', '), a second daemon on purpose." -ForegroundColor DarkYellow
            continue
        }
        $startedAt = try { $proc.StartTime.ToString("HH:mm:ss") } catch { "unknown" }
        try {
            Stop-Process -Id $proc.Id -Force -ErrorAction Stop
            Write-Host "[dev] Stopped orphan kumod PID $($proc.Id) (started $startedAt); it owned no port." -ForegroundColor Yellow
        }
        catch {
            Write-Warning "[dev] Could not stop orphan kumod PID $($proc.Id): $_"
        }
    }
}

Push-Location $repoRoot
try {
    if ($SkipUiBuild.IsPresent) {
        Write-Warning "-SkipUiBuild has no effect anymore (no separate UI build step); ignoring."
    }

    $devStopwatch = [System.Diagnostics.Stopwatch]::StartNew()

    # --- Daemon ownership pre-flight (before any build) -------------------
    $portOwnerPid = Get-ListenerPid -LocalPort $Port
    $liveKumods = @(Get-Process -Name kumod -ErrorAction SilentlyContinue |
        Where-Object { $_.Id -ne $selfPid })

    if ($portOwnerPid -gt 0) {
        $ownerName = "unknown"
        try {
            $ownerName = (Get-Process -Id $portOwnerPid -ErrorAction Stop).ProcessName
        }
        catch {
            $ownerName = "unknown"
        }
        if ($ownerName -ne "kumod") {
            Write-Host "[dev] Port $Port is held by '$ownerName' (PID $portOwnerPid), not kumod; start nothing here, free the port or pass -Port." -ForegroundColor Red
            exit 1
        }
        Write-Host "[dev] kumod is already serving http://$($BindHost):$Port (PID $portOwnerPid); reusing the running daemon, no new process started." -ForegroundColor Yellow
        Stop-OrphanKumods -KeepPid $portOwnerPid -KeepPort $Port -Processes $liveKumods
        Write-Host "[dev] Nothing to do. Rune UI: cargo run -p kumo-rune" -ForegroundColor Green
        exit 0
    }

    if ($liveKumods.Count -gt 0) {
        Write-Host "[dev] $($liveKumods.Count) kumod process(es) alive but none serves port $Port; cleaning up before start." -ForegroundColor Yellow
    }
    Stop-OrphanKumods -KeepPid 0 -KeepPort $Port -Processes $liveKumods

    # True when any $Paths file/dir is newer than $Reference; missing
    # reference (no build yet) always counts as stale.
    function Test-Stale {
        param([string[]]$Paths, [string]$Reference)
        if (-not (Test-Path $Reference)) { return $true }
        $refTime = (Get-Item $Reference).LastWriteTime
        foreach ($p in $Paths) {
            if (Test-Path $p) {
                $item = Get-Item $p
                $newest = if ($item.PSIsContainer) {
                    (Get-ChildItem $p -Recurse -File -ErrorAction SilentlyContinue |
                        Measure-Object -Property LastWriteTime -Maximum).Maximum
                } else { $item.LastWriteTime }
                if ($newest -and $newest -gt $refTime) { return $true }
            }
        }
        return $false
    }

    $kumodExe = "target\debug\kumod.exe"
    $runeExe = "target\debug\kumo-rune.exe"
    $sourcesStale = Test-Stale -Paths @("crates", "apps/kumo-rune", "Cargo.toml", "Cargo.lock") -Reference $kumodExe
    $haveBoth = (Test-Path $kumodExe) -and (Test-Path $runeExe)
    $useFast = (-not $ForceBuild.IsPresent) -and $haveBoth -and (-not $sourcesStale)

    if (-not $useFast) {
        Write-Host "[dev] Building kumod + kumo-rune (debug)..." -ForegroundColor Cyan
        & cargo build -p kumod -p kumo-rune
        if ($LASTEXITCODE -ne 0) {
            throw "cargo build failed with exit code $LASTEXITCODE"
        }
    }
    else {
        Write-Host "[dev] Fast path: sources fresh, launching existing binaries directly (use -ForceBuild to rebuild)." -ForegroundColor Yellow
    }

    $kumodArgs = @(
        "--host", $BindHost,
        "--port", "$Port",
        "--data-dir", $DataDir,
        "--plugins-dir", "plugins"
    )
    Write-Host "[dev] Starting kumod on http://$($BindHost):$Port ..." -ForegroundColor Green
    Write-Host "[dev] Launch the Rune UI in another terminal: cargo run -p kumo-rune" -ForegroundColor Green
    & ".\$kumodExe" @kumodArgs
    if ($LASTEXITCODE -ne 0) {
        exit $LASTEXITCODE
    }
    Write-Host "[dev] Stopped after $([int]$devStopwatch.Elapsed.TotalSeconds)s." -ForegroundColor DarkGray
}
finally {
    Pop-Location
}
