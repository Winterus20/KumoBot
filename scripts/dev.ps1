<#
.SYNOPSIS
    Builds kumod + kumo-rune (debug) and starts the local kumod daemon
    for solo development. The Rune UI is a separate native binary:
    launch it with `cargo run -p kumo-rune` (or .\target\debug\kumo-rune.exe)
    in another terminal; it connects to kumod on 127.0.0.1:8787 by default.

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

Push-Location $repoRoot
try {
    if ($SkipUiBuild.IsPresent) {
        Write-Warning "-SkipUiBuild has no effect anymore (no separate UI build step); ignoring."
    }

    $devStopwatch = [System.Diagnostics.Stopwatch]::StartNew()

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
