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

    # The generated TypeScript bindings under apps/kumo-ui/src/generated are
    # frozen: cargo test -p kumo-proto (run via --workspace above) rewrites
    # them, so fail the gate if that tree drifts from git (staged or not).
    Invoke-CheckedStep -Label "generated drift check (kumo-proto frozen)" -Command {
        $drift = git status --porcelain -- apps/kumo-ui/src/generated
        if ($drift) {
            Write-Host $drift
            exit 1
        }
    }

    Write-Host "All checks passed." -ForegroundColor Green
}
finally {
    Pop-Location
}
