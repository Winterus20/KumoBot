<#
.SYNOPSIS
    Runs full workspace verification: cargo test, cargo clippy (-D warnings), and kumo-ui build.
#>
[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"
$repoRoot = Split-Path -Parent $PSScriptRoot

function Invoke-CheckedStep {
    param(
        [string]$Label,
        [scriptblock]$Command
    )

    Write-Host "==> $Label" -ForegroundColor Cyan
    & $Command
    if ($LASTEXITCODE -ne 0) {
        Write-Error "$Label failed with exit code $LASTEXITCODE"
        exit $LASTEXITCODE
    }
}

Push-Location $repoRoot
try {
    Invoke-CheckedStep -Label "cargo test --workspace" -Command {
        cargo test --workspace
    }

    Invoke-CheckedStep -Label "cargo clippy --workspace --all-targets -- -D warnings" -Command {
        cargo clippy --workspace --all-targets -- -D warnings
    }

    Invoke-CheckedStep -Label "pnpm --dir apps/kumo-ui build" -Command {
        pnpm --dir apps/kumo-ui build
    }

    Write-Host "All checks passed." -ForegroundColor Green
}
finally {
    Pop-Location
}
