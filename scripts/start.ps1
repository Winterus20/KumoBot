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
        When the launcher started kumod, a hidden watcher waits until no
        kumo-rune process is left and then stops that kumod (brief Ctrl-C
        attempt, forced termination if it is still alive after 2s). A kumod
        that was already running (dev.ps1, another checkout) is never
        stopped by the watcher.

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
    [switch]$ShowErrorDialog,
    # Internal: hidden watcher mode spawned by the launcher; waits for the
    # Rune window to close and then stops the kumod PID the launcher started.
    [int]$WatchKumodPid = 0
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

# Sends CTRL_C_EVENT to kumod's (hidden) console so tokio's ctrl_c handler
# runs the graceful daemon shutdown. Returns $false when the console cannot
# be attached; the caller then falls back to Stop-Process -Force.
function Send-KumodCtrlC {
    param([int]$TargetPid)

    try {
        if (-not ("KumoConsoleCtrl" -as [type])) {
            Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
public static class KumoConsoleCtrl {
    [DllImport("kernel32.dll", SetLastError = true)] public static extern bool FreeConsole();
    [DllImport("kernel32.dll", SetLastError = true)] public static extern bool AttachConsole(uint dwProcessId);
    [DllImport("kernel32.dll", SetLastError = true)] public static extern bool SetConsoleCtrlHandler(IntPtr handler, bool add);
    [DllImport("kernel32.dll", SetLastError = true)] public static extern bool GenerateConsoleCtrlEvent(uint ctrlEvent, uint processGroupId);
}
"@
        }
        [KumoConsoleCtrl]::FreeConsole() | Out-Null
        if (-not [KumoConsoleCtrl]::AttachConsole([uint32]$TargetPid)) { return $false }
        [KumoConsoleCtrl]::SetConsoleCtrlHandler([IntPtr]::Zero, $true) | Out-Null
        $sent = [KumoConsoleCtrl]::GenerateConsoleCtrlEvent(0, 0)
        [KumoConsoleCtrl]::FreeConsole() | Out-Null
        [KumoConsoleCtrl]::SetConsoleCtrlHandler([IntPtr]::Zero, $false) | Out-Null
        return $sent
    }
    catch {
        return $false
    }
}

# --- Hidden watcher mode: stop the launcher-owned daemon with the UI -------
if ($WatchKumodPid -gt 0) {
    $watchLog = Join-Path $logDir "launcher-watcher.log"
    function Write-WatchLog {
        param([string]$Message)
        try {
            Add-Content -Path $watchLog -Encoding UTF8 `
                -Value ("[{0}] {1}" -f (Get-Date -Format "yyyy-MM-dd HH:mm:ss"), $Message)
        }
        catch {
            # Best effort: the watcher must not die just because logging failed.
        }
    }

    try {
        Write-WatchLog "watcher started for kumod PID $WatchKumodPid"
        while (@(Get-Process -Name kumo-rune -ErrorAction SilentlyContinue).Count -gt 0) {
            Start-Sleep -Milliseconds 500
        }
        Start-Sleep -Milliseconds 300
        $watched = Get-Process -Id $WatchKumodPid -ErrorAction SilentlyContinue
        if ($watched -and $watched.ProcessName -eq "kumod") {
            Write-WatchLog "kumo-rune closed; stopping kumod PID $WatchKumodPid"
            $signaled = Send-KumodCtrlC -TargetPid $WatchKumodPid
            if ($signaled) {
                # Short grace only: a detached kumod often sits in its own
                # process group where CTRL_C is ignored, so do not stall the
                # close for the full daemon grace window with a dead signal.
                try { $watched.WaitForExit(2000) | Out-Null } catch { }
            }
            if (Get-Process -Id $WatchKumodPid -ErrorAction SilentlyContinue) {
                Write-WatchLog "kumod still alive after Ctrl-C wait; forcing stop"
                try { Stop-Process -Id $WatchKumodPid -Force -ErrorAction Stop } catch { }
            }
            else {
                Write-WatchLog "kumod stopped cleanly"
            }
        }
        else {
            Write-WatchLog "kumod PID $WatchKumodPid already gone"
        }
    }
    catch {
        Write-WatchLog ("watcher error: " + $_.Exception.Message)
        try { Stop-Process -Id $WatchKumodPid -Force -ErrorAction SilentlyContinue } catch { }
    }
    exit 0
}

Push-Location $repoRoot
$startedKumodPid = 0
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
        $startedKumodPid = [int]$kumodProc.Id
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
    $uiPid = 0
    $runningRune = @(Get-Process -Name kumo-rune -ErrorAction SilentlyContinue |
        Where-Object { $_.Id -ne $selfPid })
    if ($runningRune.Count -gt 0) {
        $uiPid = [int]$runningRune[0].Id
        Write-Host "[start] kumo-rune is already open (PID $uiPid); not opening a second window." -ForegroundColor Yellow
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
        $uiPid = [int]$runeProc.Id
        Write-Host "[start] kumo-rune launched (PID $uiPid), connected to $baseUrl." -ForegroundColor Green
    }

    # --- Tie the launcher-owned daemon to the Rune window lifetime ---------
    if ($startedKumodPid -gt 0 -and $uiPid -gt 0) {
        $watchArgs = '-NoProfile -ExecutionPolicy Bypass -File "' + $PSCommandPath + '" -WatchKumodPid ' + $startedKumodPid
        Start-Process -FilePath "powershell.exe" -ArgumentList $watchArgs `
            -WorkingDirectory $repoRoot -WindowStyle Hidden | Out-Null
        Write-Host "[start] kumod (PID $startedKumodPid) will stop automatically when the Rune window closes." -ForegroundColor Green
    }
    elseif ($reuseDaemon) {
        Write-Host "[start] Reused kumod keeps running after Rune closes (it was not started by this launcher)." -ForegroundColor DarkGray
    }
}
catch {
    $message = $_.Exception.Message
    Write-Host "[start] ERROR: $message" -ForegroundColor Red
    # If this run started kumod and no Rune window ended up open, do not leave
    # the daemon behind: stop it the same way the watcher would have.
    if ($startedKumodPid -gt 0 -and -not (Get-Process -Name kumo-rune -ErrorAction SilentlyContinue)) {
        $null = Send-KumodCtrlC -TargetPid $startedKumodPid
        Start-Sleep -Milliseconds 800
        if (Get-Process -Id $startedKumodPid -ErrorAction SilentlyContinue) {
            try { Stop-Process -Id $startedKumodPid -Force -ErrorAction SilentlyContinue } catch { }
        }
    }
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
