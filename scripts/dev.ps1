<#
.SYNOPSIS
    Builds kumo-ui and starts the local kumod daemon for solo development.
#>
[CmdletBinding()]
param(
    [string]$BindHost = "127.0.0.1",
    [int]$Port = 8787,
    [string]$DataDir = ".kumo-data",
    [switch]$SkipUiBuild,
    [switch]$Fast,
    [switch]$ForceBuild,
    [switch]$MockLlm
)

$ErrorActionPreference = "Stop"
$repoRoot = Split-Path -Parent $PSScriptRoot

Push-Location $repoRoot
try {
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
    $uiSrcStale = Test-Stale -Paths @("apps/kumo-ui/src", "apps/kumo-ui/index.html", "apps/kumo-ui/package.json") -Reference "apps/kumo-ui/dist/index.html"
    $rustStale = Test-Stale -Paths @("crates", "Cargo.toml", "Cargo.lock") -Reference "target/debug/kumod.exe"
    $useFast = ($Fast.IsPresent) -or (-not $ForceBuild.IsPresent -and -not $uiSrcStale -and -not $rustStale -and (Test-Path "target/debug/kumod.exe"))

    if (-not $SkipUiBuild -and -not $useFast) {
        if (-not (Test-Path "apps/kumo-ui/node_modules")) {
            Write-Host "[dev] Installing kumo-ui dependencies..." -ForegroundColor Cyan
            & pnpm --dir apps/kumo-ui install
            if ($LASTEXITCODE -ne 0) {
                throw "pnpm install failed with exit code $LASTEXITCODE"
            }
        }

        Write-Host "[dev] Building apps/kumo-ui..." -ForegroundColor Cyan
        & pnpm --dir apps/kumo-ui build
        if ($LASTEXITCODE -ne 0) {
            throw "pnpm build failed with exit code $LASTEXITCODE"
        }
    }

    $kumodArgs = @(
        "--host", $BindHost,
        "--port", "$Port",
        "--data-dir", $DataDir,
        "--plugins-dir", "plugins",
        "--ui-dist", "apps/kumo-ui/dist"
    )
    if ($MockLlm) {
        $kumodArgs += "--mock-llm"
    }

    if ($useFast) {
        Write-Host "[dev] Fast path: sources fresh, launching existing kumod.exe directly (UI build skipped; use -ForceBuild to rebuild)." -ForegroundColor Yellow
    }
    Write-Host "[dev] Starting kumod on http://$($BindHost):$Port ..." -ForegroundColor Green
    if ($useFast) {
        & ".\target\debug\kumod.exe" @kumodArgs
    } else {
        & cargo run --bin kumod -- @kumodArgs
    }
    if ($LASTEXITCODE -ne 0) {
        exit $LASTEXITCODE
    }
    Write-Host "[dev] Stopped after $([int]$devStopwatch.Elapsed.TotalSeconds)s." -ForegroundColor DarkGray
}
finally {
    Pop-Location
}
