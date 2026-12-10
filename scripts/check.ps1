<#
.SYNOPSIS
    Tiered workspace verification.

    Default (full, pre-push gate):
        cargo test --workspace
        cargo clippy --workspace --all-targets -- -D warnings
        generated-bindings drift check (kumo-proto frozen)
        pnpm build, only if apps/kumo-ui/package.json exists

    -Fast     cargo check only (no test compile/link, no clippy pass).
              Use in the edit loop; pair with -Package for a single crate.
    -Medium   cargo check + cargo test (skips the separate clippy pass,
              which recompiles the workspace with the clippy driver).

    -Package <name> scopes -Fast/-Medium to one crate, for example:
        .\scripts\check.ps1 -Fast -Package kumo-rune
        .\scripts\check.ps1 -Medium -Package kumo-proto

    Why tiers: measured 2026-12-10, touching kumo-proto alone forced a 60s
    cargo test --workspace --no-run rebuild of every test binary, and the
    full gate then paid a second full compile pass for clippy. The tiers keep
    the full gate for pre-push while making the dev loop seconds, not minutes.
#>
[CmdletBinding()]
param(
    [switch]$Fast,
    [switch]$Medium,
    [string]$Package
)

$ErrorActionPreference = "Stop"

if ($Fast -and $Medium) {
    Write-Error "Pass either -Fast or -Medium, not both."
    exit 2
}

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
    if ($Package) {
        $scopeArgs = @("-p", $Package)
        $scopeLabel = "package $Package"
    }
    else {
        $scopeArgs = @("--workspace")
        $scopeLabel = "workspace"
    }

    if ($Fast) {
        Invoke-CheckedStep -Label "cargo check $scopeLabel (fast tier)" -Command {
            cargo check @scopeArgs
        }
    }
    elseif ($Medium) {
        Invoke-CheckedStep -Label "cargo check $scopeLabel (medium tier)" -Command {
            cargo check @scopeArgs
        }
        Invoke-CheckedStep -Label "cargo test $scopeLabel (medium tier)" -Command {
            cargo test @scopeArgs
        }
    }
    else {
        Invoke-CheckedStep -Label "cargo test --workspace" -Command {
            cargo test --workspace
        }

        Invoke-CheckedStep -Label "cargo clippy --workspace --all-targets -- -D warnings" -Command {
            cargo clippy --workspace --all-targets -- -D warnings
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

        if (Test-Path "apps/kumo-ui/package.json") {
            Invoke-CheckedStep -Label "pnpm --dir apps/kumo-ui build" -Command {
                pnpm --dir apps/kumo-ui build
            }
        }
        else {
            Write-Host "==> skipping pnpm build (apps/kumo-ui/package.json not present)" -ForegroundColor DarkYellow
        }
    }

    Write-Host "All checks passed." -ForegroundColor Green
}
finally {
    Pop-Location
}
