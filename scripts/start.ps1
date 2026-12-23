<#
.SYNOPSIS
    One-click KumoBot launcher: makes sure kumod is serving, then opens kumo-rune.

.DESCRIPTION
    Desktop-shortcut friendly wrapper around the solo dev flow. It never runs
    two daemons on the same port:
      - If kumod already listens on the target port it is reused.
      - If debug binaries are missing or older than the sources, kumod and
        kumo-rune are rebuilt first; a kumod from this checkout that is still
        serving the old binary is then restarted so the fresh code runs.
      - Otherwise a detached kumod is started (logs under <data-dir>\logs)
        and waited on until /api/health reports ok.
      - kumo-rune is launched detached and connected to the same base URL.
        Closing Rune leaves kumod running (it is a 24/7 daemon).

    The shortcut runs this with Windows PowerShell:
      powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts\start.ps1 -ShowErrorDialog
#>
[CmdletBinding()]
param(
    [string]$BindHost = "127.0.0.1",
    [int]$Port = 8787,
    [string]$DataDir = ".kumo-data",
    [string]$PluginsDir = "plugins",
    [switch]$ForceBuild,
    # Show a message box on failure (used by the desktop shortcut).
    [switch]$ShowErrorDialog
)

$ErrorActionPreference = "Stop"
$repoRoot = Split-Path -Parent $PSScriptRoot
$selfPid = [int]$PID
$kumodExe = Join-Path $repoRoot "target\debug\kumod.exe"
$runeExe = Join-Path $repoRoot "target\debug\kumo-rune.exe"

if ([IO.Path]::IsPathRooted($DataDir)) { $dataDirFull = $DataDir }
else { $dataDirFull = Join-Path $repoRoot $DataDir }
$logDir = Join-Path $dataDirFull "logs"

$probeHost = $BindHost
if ($probeHost -eq "0.0.0.0" -or $probeHost -eq "::") { $probeHost = "127.0.0.1" }
if ($probeHost -match ":") { $probeHost = "[$probeHost]" }
$baseUrl = "http://${probeHost}:$Port"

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

# Same single-daemon contract as scripts/dev.ps1: kumod processes that own no
# port are stale leftovers and are stopped before a fresh daemon starts.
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
        if ($proc.Id -eq $KeepPid -or $proc.Id -eq $selfPid) {
            continue
        }
        $foreignPorts = @(Get-ListeningPortsForPid -TargetPid $proc.Id |
            Where-Object { $_ -ne $KeepPort })
        if ($foreignPorts.Count -gt 0) {
            Write-Host "[start] Leaving kumod PID $($proc.Id) alone: it serves port(s) $($foreignPorts -join ', '), a second daemon on purpose." -ForegroundColor DarkYellow
            continue
        }
        $startedAt = try { $proc.StartTime.ToString("HH:mm:ss") } catch { "unknown" }
        try {
            Stop-Process -Id $proc.Id -Force -ErrorAction Stop
            Write-Host "[start] Stopped orphan kumod PID $($proc.Id) (started $startedAt); it owned no port." -ForegroundColor Yellow
        }
        catch {
            Write-Warning "[start] Could not stop orphan kumod PID $($proc.Id): $_"
        }
    }
}

function Test-KumodHealth {
    param([string]$Url)

    try {
        $health = Invoke-RestMethod -Uri "$Url/api/health" -TimeoutSec 2
        return ($null -ne $health -and $health.status -eq "ok")
    }
    catch {
        return $false
    }
}

function Show-LogTail {
    param([string]$Path, [string]$Label)

    if ((Test-Path $Path) -and ((Get-Item $Path).Length -gt 0)) {
        Write-Host "[start] Last lines of ${Label} ($Path):" -ForegroundColor DarkGray
        Get-Content -Path $Path -Tail 15 -ErrorAction SilentlyContinue |
            ForEach-Object { Write-Host "    $_" -ForegroundColor DarkGray }
    }
}

function Test-SourcesNewer {
    param([string[]]$Paths, [datetime]$ReferenceTime)

    foreach ($p in $Paths) {
        $full = Join-Path $repoRoot $p
        if (-not (Test-Path $full)) { continue }
        $item = Get-Item $full
        $newest = if ($item.PSIsContainer) {
            (Get-ChildItem $full -Recurse -File -ErrorAction SilentlyContinue |
                Measure-Object -Property LastWriteTime -Maximum).Maximum
        } else { $item.LastWriteTime }
        if ($newest -and $newest -gt $ReferenceTime) { return $true }
    }
    return $false
}

Push-Location $repoRoot
try {
    # --- Build when binaries are missing or stale --------------------------
    $referenceTime = $null
    if ((Test-Path $kumodExe) -and (Test-Path $runeExe)) {
        $kumodTime = (Get-Item $kumodExe).LastWriteTime
        $runeTime = (Get-Item $runeExe).LastWriteTime
        $referenceTime = if ($kumodTime -lt $runeTime) { $kumodTime } else { $runeTime }
    }
    $needsBuild = $ForceBuild.IsPresent -or ($null -eq $referenceTime) -or
        (Test-SourcesNewer -Paths @("crates", "apps\kumo-rune", "Cargo.toml", "Cargo.lock") -ReferenceTime $referenceTime)
    $builtFresh = $false
    if ($needsBuild) {
        Write-Host "[start] Building kumod + kumo-rune (debug)..." -ForegroundColor Cyan
        & cargo build -p kumod -p kumo-rune
        if ($LASTEXITCODE -ne 0) {
            throw "cargo build failed with exit code $LASTEXITCODE"
        }
        $builtFresh = $true
    }

    if (-not (Test-Path $logDir)) {
        New-Item -ItemType Directory -Path $logDir -Force | Out-Null
    }

    # --- Daemon ownership pre-flight ---------------------------------------
    $ownerPid = Get-ListenerPid -LocalPort $Port
    $reuseDaemon = $false
    if ($ownerPid -gt 0) {
        $ownerName = "unknown"
        $ownerPath = ""
        try {
            $ownerProc = Get-Process -Id $ownerPid -ErrorAction Stop
            $ownerName = $ownerProc.ProcessName
            $ownerPath = $ownerProc.Path
        }
        catch {
            $ownerName = "unknown"
        }
        if ($ownerName -ne "kumod") {
            throw "Port $Port is held by '$ownerName' (PID $ownerPid), not kumod. Free the port or pass -Port."
        }
        if ($builtFresh -and $ownerPath -and ($ownerPath -ieq $kumodExe)) {
            Write-Host "[start] Rebuilt kumod; restarting the running daemon (PID $ownerPid) so the fresh binary serves." -ForegroundColor Yellow
            Stop-Process -Id $ownerPid -Force -ErrorAction Stop
            $deadline = (Get-Date).AddSeconds(10)
            while ((Get-Date) -lt $deadline -and (Get-ListenerPid -LocalPort $Port) -gt 0) {
                Start-Sleep -Milliseconds 200
            }
            if ((Get-ListenerPid -LocalPort $Port) -gt 0) {
                throw "Port $Port is still busy after stopping old kumod PID $ownerPid."
            }
            $ownerPid = 0
        }
        else {
            if ($builtFresh) {
                Write-Host "[start] Rebuilt binaries, but the running kumod comes from '$ownerPath'; reusing it." -ForegroundColor DarkYellow
            }
            Write-Host "[start] kumod is already serving $baseUrl (PID $ownerPid); reusing the running daemon." -ForegroundColor Yellow
            $reuseDaemon = $true
        }
    }

    $kumodProc = $null
    if (-not $reuseDaemon) {
        $liveKumods = @(Get-Process -Name kumod -ErrorAction SilentlyContinue |
            Where-Object { $_.Id -ne $selfPid })
        Stop-OrphanKumods -KeepPid 0 -KeepPort $Port -Processes $liveKumods

        $kumodOut = Join-Path $logDir "kumod.out.log"
        $kumodErr = Join-Path $logDir "kumod.err.log"
        $kumodArgs = @(
            "--host", $BindHost,
            "--port", "$Port",
            "--data-dir", $DataDir,
            "--plugins-dir", $PluginsDir
        )
        Write-Host "[start] Starting kumod on $baseUrl ..." -ForegroundColor Green
        $kumodProc = Start-Process -FilePath $kumodExe -ArgumentList $kumodArgs `
            -WorkingDirectory $repoRoot -WindowStyle Hidden `
            -RedirectStandardOutput $kumodOut -RedirectStandardError $kumodErr -PassThru
    }

    # --- Wait for a healthy daemon -----------------------------------------
    $deadline = (Get-Date).AddSeconds(60)
    $healthy = $false
    while ((Get-Date) -lt $deadline) {
        if ($null -ne $kumodProc -and $kumodProc.HasExited) {
            Show-LogTail -Path (Join-Path $logDir "kumod.err.log") -Label "kumod stderr"
            throw "kumod exited right after start (exit code $($kumodProc.ExitCode))."
        }
        if (Test-KumodHealth -Url $baseUrl) {
            $healthy = $true
            break
        }
        Start-Sleep -Milliseconds 300
    }
    if (-not $healthy) {
        if ($null -ne $kumodProc) {
            Show-LogTail -Path (Join-Path $logDir "kumod.err.log") -Label "kumod stderr"
        }
        throw "kumod did not become healthy at $baseUrl within 60s."
    }
    if ($null -ne $kumodProc) {
        Write-Host "[start] kumod ready (PID $($kumodProc.Id))." -ForegroundColor Green
    }

    # --- Open the Rune UI --------------------------------------------------
    $runningRune = @(Get-Process -Name kumo-rune -ErrorAction SilentlyContinue |
        Where-Object { $_.Id -ne $selfPid })
    if ($runningRune.Count -gt 0) {
        Write-Host "[start] kumo-rune is already open (PID $($runningRune[0].Id)); not opening a second window." -ForegroundColor Yellow
    }
    else {
        $runeOut = Join-Path $logDir "kumo-rune.out.log"
        $runeErr = Join-Path $logDir "kumo-rune.err.log"
        $previousBase = $env:KUMO_BASE_URL
        $env:KUMO_BASE_URL = $baseUrl
        try {
            $runeProc = Start-Process -FilePath $runeExe -WorkingDirectory $repoRoot `
                -WindowStyle Hidden -RedirectStandardOutput $runeOut -RedirectStandardError $runeErr -PassThru
        }
        finally {
            if ($null -eq $previousBase) {
                Remove-Item Env:KUMO_BASE_URL -ErrorAction SilentlyContinue
            }
            else {
                $env:KUMO_BASE_URL = $previousBase
            }
        }
        Start-Sleep -Milliseconds 1200
        if ($runeProc.HasExited) {
            Show-LogTail -Path $runeErr -Label "kumo-rune stderr"
            throw "kumo-rune exited right after launch (exit code $($runeProc.ExitCode))."
        }
        Write-Host "[start] kumo-rune launched (PID $($runeProc.Id)), connected to $baseUrl." -ForegroundColor Green
    }
}
catch {
    $message = $_.Exception.Message
    Write-Host "[start] ERROR: $message" -ForegroundColor Red
    if ($ShowErrorDialog.IsPresent) {
        try {
            Add-Type -AssemblyName System.Windows.Forms
            [System.Windows.Forms.MessageBox]::Show($message, "KumoBot launcher",
                [System.Windows.Forms.MessageBoxButtons]::OK,
                [System.Windows.Forms.MessageBoxIcon]::Error) | Out-Null
        }
        catch {
            # No dialog available (e.g. non-interactive session); console output stays.
        }
    }
    exit 1
}
finally {
    Pop-Location
}
