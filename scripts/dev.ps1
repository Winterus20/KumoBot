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
    [switch]$MockLlm
)

$ErrorActionPreference = "Stop"
$repoRoot = Split-Path -Parent $PSScriptRoot

Push-Location $repoRoot
try {
    if (-not $SkipUiBuild) {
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

    Write-Host "[dev] Starting kumod on http://$($BindHost):$Port ..." -ForegroundColor Green
    & cargo run --bin kumod -- @kumodArgs
    if ($LASTEXITCODE -ne 0) {
        exit $LASTEXITCODE
    }
}
finally {
    Pop-Location
}
