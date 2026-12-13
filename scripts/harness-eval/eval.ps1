<#
.SYNOPSIS
    Fixed local evaluation set for harness changes (P0 measurement floor).

.DESCRIPTION
    A fixed set of small, real KumoBot tasks scored with deterministic,
    offline checks. The set answers one question: does a harness change
    still let a bot finish ordinary repo work without breaking the build?

    It is not a leaderboard. The task list is hard-coded in tasks.json and
    the checks are compile gates, so results are comparable only against
    earlier runs of the same set on this same repository.

    Modes:
        -List       validate tasks.json against the schema, print the set
        -Validate   run every task's check on the current tree (all must be green)
        -Run        drive each task through kumod and write a results file
        -DryRun     print exactly what -Run would do, no HTTP call, no write

    Exit codes:
        0  success
        1  schema or validation failure, or at least one task failed
        2  missing/unreachable kumod endpoint, or bad parameters

    Check commands must be a single native command (`cargo check -p <crate>`,
    `python scripts/...`). They run through a child PowerShell with
    -NoProfile so the caller's session state cannot change the result.

.PARAMETER List
    Validate the task set schema and print it. Does not run any check.

.PARAMETER Validate
    Run each task's check command on the current working tree. Every task
    must be green today: a red baseline means the task definition is broken
    (the check does not describe this repository), not that a bot failed.

.PARAMETER Run
    Send each task's prompt to a bot through kumod, wait for the turn to
    finish, then run the check and record the run. Requires a reachable
    kumod, a bot id and a clean working tree.

.PARAMETER DryRun
    Print the exact plan of -Run (endpoints, bot selection, checks, expected
    files) without sending anything. Never writes a results file.

.PARAMETER Label
    Short tag used in the results file name: results/<date>-<label>.json.
    Defaults to "run".

.PARAMETER Task
    Restrict -List/-Validate/-Run to one task id.

.PARAMETER BaseUrl
    kumod base URL, default http://127.0.0.1:8787. The API lives under /api.

.PARAMETER BotId
    Bot that receives the prompts. When omitted, the primary bot from
    GET /api/bots is used; -DryRun only reports that it would do so.

.PARAMETER TimeoutMinutes
    Per-task turn timeout, default 20 minutes.

.PARAMETER PollSeconds
    Event polling interval while waiting for the turn, default 5 seconds.

.PARAMETER AllowDirty
    Accept a dirty working tree in -Run. Without it a dirty tree is refused,
    because one task's edits would become the next task's starting point.
#>
[CmdletBinding()]
param(
    [switch]$List,
    [switch]$Validate,
    [switch]$Run,
    [switch]$DryRun,
    [string]$Label = "",
    [string]$Task = "",
    [string]$BaseUrl = "http://127.0.0.1:8787",
    [string]$BotId = "",
    [int]$TimeoutMinutes = 20,
    [int]$PollSeconds = 5,
    [switch]$AllowDirty
)

$ErrorActionPreference = "Stop"

$ScriptRoot = $PSScriptRoot
$RepoRoot = Split-Path -Parent (Split-Path -Parent $ScriptRoot)
$TasksPath = Join-Path $ScriptRoot "tasks.json"
$ResultsDir = Join-Path $ScriptRoot "results"
$Invariant = [System.Globalization.CultureInfo]::InvariantCulture

$SchemaTaskFields = @("id", "class", "prompt", "check", "expect_files", "notes")
$AllowedClasses = @("fix", "refactor", "test", "stub")
$GitReady = $true

function Write-Usage {
    Write-Host "usage: eval.ps1 [-List | -Validate | -Run | -DryRun] [-Task <id>] [-Label <tag>]"
    Write-Host "                [-BaseUrl <url>] [-BotId <id>] [-TimeoutMinutes <n>] [-PollSeconds <n>] [-AllowDirty]"
}

function Format-Seconds {
    param([double]$Seconds)
    return [double]([math]::Round($Seconds, 1))
}

# ---------------------------------------------------------------------------
# Task set loading and schema validation
# ---------------------------------------------------------------------------

function Get-TaskSet {
    if (-not (Test-Path -LiteralPath $TasksPath)) {
        return $null
    }
    $raw = Get-Content -LiteralPath $TasksPath -Raw -Encoding UTF8
    return ($raw | ConvertFrom-Json)
}

function Test-Property {
    param($Object, [string]$Name)
    if ($null -eq $Object) { return $false }
    return [bool]($Object.PSObject.Properties.Name -contains $Name)
}

function Test-TaskSetSchema {
    param($Set)

    $errors = New-Object System.Collections.Generic.List[string]

    if ($null -eq $Set) {
        $errors.Add("tasks.json is missing or unreadable: $TasksPath")
        return $errors.ToArray()
    }

    if (-not (Test-Property $Set "version")) {
        $errors.Add("document: missing field 'version'")
    }
    elseif ([int]$Set.version -ne 1) {
        $errors.Add("document: unsupported version '$($Set.version)' (expected 1)")
    }

    if (-not (Test-Property $Set "tasks")) {
        $errors.Add("document: missing field 'tasks'")
        return $errors.ToArray()
    }

    $tasks = @($Set.tasks)
    if ($tasks.Count -eq 0) {
        $errors.Add("document: 'tasks' is empty")
        return $errors.ToArray()
    }

    $seenIds = @{}
    $index = 0
    foreach ($task in $tasks) {
        $index++
        $label = "task #$index"
        foreach ($field in $SchemaTaskFields) {
            if (-not (Test-Property $task $field)) {
                $errors.Add("${label}: missing field '$field'")
            }
        }
        if (-not (Test-Property $task "id")) { continue }

        $id = [string]$task.id
        $label = "task '$id'"
        if ($id -notmatch "^[a-z0-9][a-z0-9-]*$") {
            $errors.Add("${label}: id must match ^[a-z0-9][a-z0-9-]*$")
        }
        if ($seenIds.ContainsKey($id)) {
            $errors.Add("${label}: duplicate id (first seen at task #$($seenIds[$id]))")
        }
        else {
            $seenIds[$id] = $index
        }

        if (Test-Property $task "class") {
            $class = [string]$task.class
            if ($AllowedClasses -notcontains $class) {
                $errors.Add("${label}: class '$class' is not one of $($AllowedClasses -join '|')")
            }
        }

        foreach ($field in @("prompt", "check")) {
            if (-not (Test-Property $task $field)) { continue }
            if ([string]::IsNullOrWhiteSpace([string]$task.$field)) {
                $errors.Add("${label}: field '$field' must not be empty")
            }
        }

        if (Test-Property $task "expect_files") {
            $files = @($task.expect_files)
            if ($files.Count -eq 0) {
                $errors.Add("${label}: field 'expect_files' must list at least one pattern")
            }
            else {
                foreach ($pattern in $files) {
                    if ([string]::IsNullOrWhiteSpace([string]$pattern)) {
                        $errors.Add("${label}: field 'expect_files' contains an empty pattern")
                    }
                }
            }
        }
    }

    return $errors.ToArray()
}

function Select-Tasks {
    param($Set, [string]$OnlyId)

    $tasks = @($Set.tasks)
    if (-not $OnlyId) { return $tasks }

    $match = @($tasks | Where-Object { [string]$_.id -eq $OnlyId })
    if ($match.Count -eq 0) {
        Write-Host "-Task '$OnlyId' does not exist in tasks.json" -ForegroundColor Red
        exit 1
    }
    return $match
}

function Write-TaskTable {
    param($Tasks, [string]$Note = "")

    Write-Host ("{0,-30} {1,-9} {2,-46} {3}" -f "id", "class", "check", "expect_files")
    Write-Host ("{0,-30} {1,-9} {2,-46} {3}" -f ("-" * 30), ("-" * 9), ("-" * 46), ("-" * 12))
    foreach ($task in $Tasks) {
        $files = (@($task.expect_files) -join ", ")
        Write-Host ("{0,-30} {1,-9} {2,-46} {3}" -f [string]$task.id, [string]$task.class, [string]$task.check, $files)
    }
    if ($Note) { Write-Host $Note }
}

# ---------------------------------------------------------------------------
# Check execution
# ---------------------------------------------------------------------------

function Resolve-CheckShell {
    $pwsh = Get-Command pwsh -ErrorAction SilentlyContinue
    if ($pwsh) { return $pwsh.Source }
    $legacy = Get-Command powershell -ErrorAction SilentlyContinue
    if ($legacy) { return $legacy.Source }
    throw "no PowerShell host found to run check commands"
}

function Invoke-TaskCheck {
    param([string]$CheckCommand, [string]$CheckId = "check", [int]$TimeoutSeconds = 1800)

    $shell = Resolve-CheckShell
    $tmpDir = Join-Path $env:TEMP "kumo-harness-eval"
    if (-not (Test-Path -LiteralPath $tmpDir)) {
        New-Item -ItemType Directory -Path $tmpDir -Force | Out-Null
    }

    $stamp = [guid]::NewGuid().ToString("n")
    $scriptFile = Join-Path $tmpDir ("task-$stamp.ps1")
    $outFile = Join-Path $tmpDir ("task-$stamp.out")
    $errFile = Join-Path $tmpDir ("task-$stamp.err")

    $safeId = $CheckId -replace "[^A-Za-z0-9_-]", "_"
    # A missing native command leaves $LASTEXITCODE null, which would read as
    # success; map it to 127 so an unrunnable check can never look green.
    $body = @(
        "# harness-eval check: $safeId"
        "`$ErrorActionPreference = 'Continue'"
        $CheckCommand
        "if (`$null -eq `$LASTEXITCODE) { exit 127 }"
        "exit `$LASTEXITCODE"
        ""
    ) -join "`r`n"
    Set-Content -LiteralPath $scriptFile -Value $body -Encoding UTF8

    $watch = [System.Diagnostics.Stopwatch]::StartNew()
    $timedOut = $false
    try {
        $proc = Start-Process -FilePath $shell `
            -ArgumentList @("-NoProfile", "-ExecutionPolicy", "Bypass", "-File", $scriptFile) `
            -NoNewWindow -PassThru `
            -RedirectStandardOutput $outFile -RedirectStandardError $errFile

        $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
        while (-not $proc.HasExited) {
            if ((Get-Date) -gt $deadline) {
                $timedOut = $true
                try { $proc.Kill() } catch { }
                break
            }
            Start-Sleep -Milliseconds 250
        }
        $proc.WaitForExit()
        if ($timedOut) { $exitCode = 124 } else { $exitCode = $proc.ExitCode }
    }
    catch {
        $timedOut = $true
        $exitCode = 124
    }
    $watch.Stop()
    Start-Sleep -Milliseconds 100

    $tail = @()
    foreach ($file in @($outFile, $errFile)) {
        if (Test-Path -LiteralPath $file) {
            $lines = @(Get-Content -LiteralPath $file -Encoding UTF8 -ErrorAction SilentlyContinue)
            if ($lines.Count -gt 0) { $tail += ($lines | Select-Object -Last 6) }
        }
    }
    $tailText = (@($tail) -join " | ")
    if ($tailText.Length -gt 1200) { $tailText = $tailText.Substring(0, 1200) }

    foreach ($file in @($scriptFile, $outFile, $errFile)) {
        if (Test-Path -LiteralPath $file) { Remove-Item -LiteralPath $file -Force -ErrorAction SilentlyContinue }
    }

    if ($watch.Elapsed.TotalSeconds -gt $TimeoutSeconds) { $timedOut = $true }

    return [pscustomobject]@{
        command    = $CheckCommand
        exit_code  = [int]$exitCode
        seconds    = (Format-Seconds $watch.Elapsed.TotalSeconds)
        timed_out  = $timedOut
        output_tail = $tailText
    }
}

# ---------------------------------------------------------------------------
# kumod driving helpers (used by -Run / -DryRun only)
# ---------------------------------------------------------------------------

function Get-Json {
    param([string]$Uri)
    return (Invoke-RestMethod -Method Get -Uri $Uri -TimeoutSec 15)
}

# Cursor of the newest event in the daemon's log. -Run records it before a
# prompt is sent so the following poll only reads this task's own events.
function Get-LatestEventId {
    $cursor = [long]0
    for ($page = 0; $page -lt 20; $page++) {
        $batch = @(Get-Json -Uri "$BaseUrl/api/events?since=$cursor&limit=5000")
        if ($batch.Count -eq 0) { break }
        foreach ($event in $batch) {
            if ($null -eq $event) { continue }
            $id = [long]$event.event_id
            if ($id -gt $cursor) { $cursor = $id }
        }
        if ($batch.Count -lt 5000) { break }
    }
    return [long]$cursor
}

function Get-DirtyFiles {
    if (-not $GitReady) { return @() }
    $lines = @(& git status --porcelain --untracked-files=all)
    if ($LASTEXITCODE -ne 0) {
        $script:GitReady = $false
        Write-Host "warning: git status failed (exit $LASTEXITCODE); repo file tracking is disabled" -ForegroundColor Yellow
        return @()
    }
    $paths = @()
    foreach ($line in $lines) {
        $text = [string]$line
        if ($text.Length -le 3) { continue }
        $rest = $text.Substring(3).Trim()
        $rest = $rest.Trim('"')
        if ($rest.Contains(" -> ")) {
            foreach ($part in $rest.Split(" -> ")) {
                $value = $part.Trim().Trim('"')
                if ($value) { $paths += $value }
            }
        }
        elseif ($rest) {
            $paths += $rest
        }
    }
    return @($paths | Where-Object { $_ -and ($_ -notlike "scripts/harness-eval/results/*") } | Sort-Object -Unique)
}

function Test-ExpectedFile {
    param([string]$Pattern, [string]$Path)
    return [bool]($Path -like $Pattern)
}

function Find-ExpectedMatches {
    param([string[]]$Patterns, [string[]]$Paths)
    $matched = @()
    foreach ($path in $Paths) {
        foreach ($pattern in $Patterns) {
            if (Test-ExpectedFile -Pattern $pattern -Path $path) {
                $matched += $path
                break
            }
        }
    }
    return @($matched | Sort-Object -Unique)
}

function Invoke-BotMessage {
    param([string]$BotIdValue, [string]$Prompt)

    $uri = "$BaseUrl/api/bots/$([System.Uri]::EscapeDataString($BotIdValue))/messages"
    $payload = @{ content = $Prompt } | ConvertTo-Json -Compress
    $bytes = [System.Text.Encoding]::UTF8.GetBytes($payload)
    return (Invoke-RestMethod -Method Post -Uri $uri -ContentType "application/json; charset=utf-8" `
            -Body $bytes -TimeoutSec 30)
}

function Wait-BotTurn {
    param(
        [string]$BotIdValue,
        [string]$TurnId,
        [long]$SinceEventId,
        [int]$TimeoutSeconds,
        [int]$Poll
    )

    $watch = [System.Diagnostics.Stopwatch]::StartNew()
    $cursor = $SinceEventId
    $state = "timeout"
    $turnIds = @{}
    $toolCalls = 0
    $usage = [pscustomobject]@{
        uncached_input = [uint64]0
        cache_read     = [uint64]0
        cache_write    = [uint64]0
        output         = [uint64]0
        estimated_any  = $false
    }

    $deadline = (Get-Date).AddSeconds($TimeoutSeconds)
    while ((Get-Date) -lt $deadline) {
        $events = @()
        try {
            $events = @(Get-Json -Uri "$BaseUrl/api/events?since=$cursor&limit=500")
        }
        catch {
            Start-Sleep -Seconds $Poll
            continue
        }

        foreach ($event in $events) {
            if ($null -eq $event) { continue }
            $eventId = [long]$event.event_id
            if ($eventId -gt $cursor) { $cursor = $eventId }

            if ([string]$event.bot_id -ne $BotIdValue) { continue }

            $kind = $event.kind
            if ($null -eq $kind) { continue }
            $kindType = [string]$kind.type
            $data = $kind.data
            $eventTurn = $null
            if ($null -ne $data -and (Test-Property $data "turn_id")) {
                $eventTurn = [string]$data.turn_id
            }
            if ($eventTurn) { $turnIds[$eventTurn] = $true }

            if ($kindType -eq "tool_call_start") { $toolCalls++ }

            if ($kindType -eq "turn_completed" -and (Test-Property $data "usage") -and $null -ne $data.usage) {
                $u = $data.usage
                if (Test-Property $u "uncached_input") { $usage.uncached_input += [uint64]$u.uncached_input }
                if (Test-Property $u "cache_read" -and $null -ne $u.cache_read) { $usage.cache_read += [uint64]$u.cache_read }
                if (Test-Property $u "cache_write" -and $null -ne $u.cache_write) { $usage.cache_write += [uint64]$u.cache_write }
                if (Test-Property $u "output") { $usage.output += [uint64]$u.output }
                if ((Test-Property $u "estimated") -and [bool]$u.estimated) { $usage.estimated_any = $true }
            }

            if ($eventTurn -eq $TurnId) {
                if ($kindType -eq "turn_completed") { $state = "completed" }
                elseif ($kindType -eq "turn_cancelled") { $state = "cancelled" }
                elseif ($kindType -eq "turn_error") { $state = "error" }
            }
        }

        if ($state -ne "timeout") { break }
        Start-Sleep -Seconds $Poll
    }

    $watch.Stop()
    return [pscustomobject]@{
        state          = $state
        seconds        = (Format-Seconds $watch.Elapsed.TotalSeconds)
        turns          = $turnIds.Count
        tool_calls     = $toolCalls
        last_event_id  = [long]$cursor
        usage          = $usage
    }
}

function Get-TelemetrySnapshot {    try {
        return (Get-Json -Uri "$BaseUrl/api/telemetry")
    }
    catch {
        return $null
    }
}

function Get-Delta {
    param($Before, $After, [string]$Field)
    if ($null -eq $Before -or $null -eq $After) { return $null }
    if (-not (Test-Property $After $Field)) { return $null }
    $new = [double]$After.$Field
    if (-not (Test-Property $Before $Field)) { return $new }
    return ($new - [double]$Before.$Field)
}

# ---------------------------------------------------------------------------
# Modes
# ---------------------------------------------------------------------------

function Resolve-SelectedTasks {
    $set = Get-TaskSet
    $errors = Test-TaskSetSchema -Set $set
    if ($errors.Count -gt 0) {
        Write-Host "tasks.json schema violations ($($errors.Count)):" -ForegroundColor Red
        foreach ($errorText in $errors) { Write-Host "  - $errorText" -ForegroundColor Red }
        exit 1
    }
    return (Select-Tasks -Set $set -OnlyId $Task)
}

function Invoke-ListMode {
    $tasks = Resolve-SelectedTasks
    Write-Host "harness-eval task set: $($tasks.Count) task(s), schema version 1, OK" -ForegroundColor Green
    Write-TaskTable -Tasks $tasks
    Write-Host "checks are compile gates; pass/fail in -Run is decided by check + expected files + turn state"
}

function Invoke-ValidateMode {
    $tasks = Resolve-SelectedTasks

    $dirty = @(Get-DirtyFiles)
    if ($dirty.Count -gt 0) {
        Write-Host "warning: working tree is dirty ($($dirty.Count) path(s)); checks ran against uncommitted state" -ForegroundColor Yellow
    }

    $failures = @()
    Write-Host ("{0,-30} {1,-9} {2,-10} {3,7} {4}" -f "id", "class", "exit_code", "seconds", "check")
    Write-Host ("{0,-30} {1,-9} {2,-10} {3,7} {4}" -f ("-" * 30), ("-" * 9), ("-" * 10), ("-" * 7), ("-" * 12))
    foreach ($item in $tasks) {
        $result = Invoke-TaskCheck -CheckCommand ([string]$item.check) -CheckId ([string]$item.id)
        $line = ("{0,-30} {1,-9} {2,-10} {3,7:N1} {4}" -f [string]$item.id, [string]$item.class,
            $result.exit_code, [double]$result.seconds, [string]$item.check)
        if ($result.exit_code -eq 0) {
            Write-Host $line -ForegroundColor Green
        }
        else {
            Write-Host $line -ForegroundColor Red
            $failures += [pscustomobject]@{
                id     = [string]$item.id
                check  = [string]$item.check
                tail   = $result.output_tail
            }
        }
    }

    if ($failures.Count -gt 0) {
        Write-Host "baseline is NOT green ($($failures.Count) task(s)):" -ForegroundColor Red
        foreach ($failure in $failures) {
            Write-Host "  - $($failure.id): '$($failure.check)' exited non-zero" -ForegroundColor Red
            if ($failure.tail) { Write-Host "    $($failure.tail)" -ForegroundColor DarkGray }
        }
        Write-Host "A red baseline means the task definition is broken for this repository, not that a bot failed." -ForegroundColor Red
        exit 1
    }

    Write-Host "baseline green: all $($tasks.Count) check command(s) pass on the current tree" -ForegroundColor Green
}

function Invoke-DryRunMode {
    $tasks = Resolve-SelectedTasks

    $targetBot = $BotId
    if (-not $targetBot) { $targetBot = "<primary bot from GET /api/bots>" }

    Write-Host "dry run: no HTTP call is made and no results file is written" -ForegroundColor Yellow
    Write-Host "base url      : $BaseUrl (api prefix /api)"
    Write-Host "bot           : $targetBot"
    Write-Host "turn timeout  : $TimeoutMinutes minute(s), poll every $PollSeconds second(s)"
    Write-Host "results target: $(Join-Path $ResultsDir ('<date>-' + $(if ($Label) { $Label } else { 'run' }) + '.json'))"
    Write-Host "per task      : POST /api/bots/<id>/messages, poll GET /api/events, then run the check"
    Write-Host ""

    Write-TaskTable -Tasks $tasks

    foreach ($item in $tasks) {
        Write-Host "prompt [$($item.id)]: $($item.prompt)"
    }
    Write-Host ""
    Write-Host "to execute for real: start kumod, then run eval.ps1 -Run -Label <tag> [-BotId <id>]"
}

function Invoke-RunMode {
    if (-not $Label) { $Label = "run" }
    if ($Label -notmatch "^[A-Za-z0-9._-]+$") {
        Write-Host "bad -Label '$Label': use letters, digits, '.', '_' or '-'" -ForegroundColor Red
        exit 2
    }

    $tasks = Resolve-SelectedTasks

    # Probe the endpoint first: a missing daemon is the more actionable
    # failure and must still produce the -DryRun hint on a dirty tree.
    try {
        $health = Get-Json -Uri "$BaseUrl/api/health"
    }
    catch {
        Write-Host "kumod is not reachable at $BaseUrl ($($_.Exception.Message))" -ForegroundColor Red
        Write-Host "start kumod, or use -DryRun to print the plan without sending anything" -ForegroundColor Red
        exit 2
    }

    $dirty = @(Get-DirtyFiles)
    if (-not $GitReady) {
        Write-Host "-Run needs a git working tree to track changed files; this directory is not one" -ForegroundColor Red
        exit 2
    }
    if ($dirty.Count -gt 0 -and -not $AllowDirty) {
        Write-Host "working tree is dirty ($($dirty.Count) path(s)); refusing to measure a dirty baseline" -ForegroundColor Red
        Write-Host "commit or stash first, or pass -AllowDirty to accept it" -ForegroundColor Red
        exit 2
    }

    $targetBot = $BotId
    if (-not $targetBot) {
        try {
            $bots = @(Get-Json -Uri "$BaseUrl/api/bots")
        }
        catch {
            Write-Host "cannot list bots at $BaseUrl/api/bots ($($_.Exception.Message)); pass -BotId" -ForegroundColor Red
            exit 2
        }
        $primary = @($bots | Where-Object { $_.is_primary -eq $true })
        if ($primary.Count -gt 0) { $targetBot = [string]$primary[0].id }
        elseif ($bots.Count -gt 0) { $targetBot = [string]$bots[0].id }
        else {
            Write-Host "no bot exists on this kumod; create one and pass -BotId" -ForegroundColor Red
            exit 2
        }
    }

    $stamp = [DateTime]::UtcNow
    $dateTag = $stamp.ToString("yyyy-MM-dd", $Invariant)
    $runs = @()
    $passCount = 0
    $failCount = 0

    foreach ($item in $tasks) {
        $taskId = [string]$item.id
        $taskStart = [DateTime]::UtcNow
        $watch = [System.Diagnostics.Stopwatch]::StartNew()
        Write-Host "==> $taskId ($($item.class))" -ForegroundColor Cyan

        $dirtyBefore = @(Get-DirtyFiles)
        $telemetryBefore = Get-TelemetrySnapshot
        $cursorBefore = [long]0
        try {
            $cursorBefore = Get-LatestEventId
        }
        catch {
            $cursorBefore = [long]0
        }

        $turn = $null
        $failureReason = ""
        $sendError = ""
        try {
            $send = Invoke-BotMessage -BotIdValue $targetBot -Prompt ([string]$item.prompt)
            $postSeconds = (Format-Seconds $watch.Elapsed.TotalSeconds)
            $accepted = [bool]$send.accepted
            if ($accepted) {
                $turn = Wait-BotTurn -BotIdValue $targetBot -TurnId ([string]$send.turn_id) `
                    -SinceEventId $cursorBefore -TimeoutSeconds ($TimeoutMinutes * 60) -Poll $PollSeconds
            }
            else {
                $failureReason = "message was not accepted by the agent loop"
                $turn = [pscustomobject]@{
                    state         = "not_accepted"
                    seconds       = 0.0
                    turns         = 0
                    tool_calls    = 0
                    last_event_id = [long]$cursorBefore
                    usage         = [pscustomobject]@{
                        uncached_input = [uint64]0
                        cache_read     = [uint64]0
                        cache_write    = [uint64]0
                        output         = [uint64]0
                        estimated_any  = $false
                    }
                }
            }
            $turn | Add-Member -NotePropertyName accepted_turn_id -NotePropertyValue ([string]$send.turn_id)
            $turn | Add-Member -NotePropertyName accepted -NotePropertyValue $accepted
            $turn | Add-Member -NotePropertyName post_seconds -NotePropertyValue $postSeconds
            if ($turn.state -eq "timeout") {
                $failureReason = "turn did not finish within $TimeoutMinutes minute(s)"
                try {
                    Invoke-RestMethod -Method Post -Uri "$BaseUrl/api/bots/$([System.Uri]::EscapeDataString($targetBot))/cancel" `
                        -ContentType "application/json" -Body "{}" -TimeoutSec 15 | Out-Null
                }
                catch { }
            }
            elseif ($turn.state -ne "completed") {
                $failureReason = "turn ended as $($turn.state)"
            }
        }
        catch {
            $sendError = $_.Exception.Message
            $failureReason = "message send failed: $sendError"
        }

        $check = Invoke-TaskCheck -CheckCommand ([string]$item.check) -CheckId $taskId
        $watch.Stop()

        $dirtyAfter = @(Get-DirtyFiles)
        $changed = @($dirtyAfter | Where-Object { $dirtyBefore -notcontains $_ })
        $expectedMatched = @(Find-ExpectedMatches -Patterns @($item.expect_files) -Paths $changed)
        $expectedUnmatched = @(@($item.expect_files) | Where-Object {
                $pattern = $_
                -not ($expectedMatched | Where-Object { Test-ExpectedFile -Pattern $pattern -Path $_ })
            })

        if ($check.exit_code -ne 0 -and -not $failureReason) {
            $failureReason = "check exited $($check.exit_code)"
        }
        elseif ($expectedMatched.Count -eq 0 -and -not $failureReason) {
            $failureReason = "check green but no expected file was touched"
        }

        $verdict = "passed"
        if ($failureReason) { $verdict = "failed"; $failCount++ } else { $passCount++ }

        $telemetryAfter = Get-TelemetrySnapshot
        $run = [pscustomobject]@{
            task_id       = $taskId
            class         = [string]$item.class
            prompt        = [string]$item.prompt
            check_command = [string]$item.check
            expect_files  = @($item.expect_files)
            started_at    = $taskStart.ToString("o", $Invariant)
            seconds_total = (Format-Seconds $watch.Elapsed.TotalSeconds)
            turn          = $turn
            tokens        = [pscustomobject]@{
                prompt_tokens     = (Get-Delta -Before $telemetryBefore -After $telemetryAfter -Field "total_prompt_tokens")
                completion_tokens = (Get-Delta -Before $telemetryBefore -After $telemetryAfter -Field "total_completion_tokens")
                cached_tokens     = (Get-Delta -Before $telemetryBefore -After $telemetryAfter -Field "total_cached_tokens")
                estimated_usage   = [bool]$turn.usage.estimated_any
            }
            cost          = [pscustomobject]@{
                estimated_usd_known_price = (Get-Delta -Before $telemetryBefore -After $telemetryAfter -Field "estimated_cost_usd")
                cost_unknown_records      = (Get-Delta -Before $telemetryBefore -After $telemetryAfter -Field "cost_unknown_records")
                note                      = "delta of GET /api/telemetry across this task; null when telemetry was unavailable"
            }
            files         = [pscustomobject]@{
                changed_repo_paths = $changed
                expected_matched   = $expectedMatched
                expected_unmatched = $expectedUnmatched
            }
            check         = $check
            verdict       = $verdict
            failure_reason = $failureReason
        }
        $runs += $run

        Write-Host ("    verdict={0} check_exit={1} check_seconds={2} changed_files={3}" -f `
                    $verdict, $check.exit_code, $check.seconds, $changed.Count)
        if ($failureReason) { Write-Host "    reason: $failureReason" -ForegroundColor Red }
    }

    $finished = [DateTime]::UtcNow
    $commit = (& git rev-parse HEAD)
    if ($LASTEXITCODE -ne 0) { $commit = "unknown" }

    if (-not (Test-Path -LiteralPath $ResultsDir)) {
        New-Item -ItemType Directory -Path $ResultsDir -Force | Out-Null
    }
    $resultsPath = Join-Path $ResultsDir ("{0}-{1}.json" -f $dateTag, $Label)

    $document = $null
    if (Test-Path -LiteralPath $resultsPath) {
        $existing = Get-Content -LiteralPath $resultsPath -Raw -Encoding UTF8 | ConvertFrom-Json
        $document = $existing
        $document.runs = @(@($existing.runs) + $runs)
    }
    else {
        $document = [pscustomobject]@{
            version    = 1
            set        = "scripts/harness-eval/tasks.json"
            set_version = 1
            label      = $Label
            base_url   = $BaseUrl
            bot_id     = $targetBot
            repo_commit = [string]$commit
            started_at = $stamp.ToString("o", $Invariant)
            finished_at = $finished.ToString("o", $Invariant)
            runs       = @()
        }
        $document.runs = $runs
    }
    $document.label = $Label
    $document.finished_at = $finished.ToString("o", $Invariant)
    $summaryObject = [pscustomobject]@{
        runs_total  = @($document.runs).Count
        runs_passed = @(@($document.runs) | Where-Object { $_.verdict -eq "passed" }).Count
        runs_failed = @(@($document.runs) | Where-Object { $_.verdict -ne "passed" }).Count
        this_session_passed = $passCount
        this_session_failed = $failCount
    }
    Add-Member -InputObject $document -NotePropertyName summary -NotePropertyValue $summaryObject -Force

    $json = $document | ConvertTo-Json -Depth 12
    Set-Content -LiteralPath $resultsPath -Value $json -Encoding UTF8

    Write-Host ""
    Write-Host "results written: $resultsPath" -ForegroundColor Green
    Write-Host "session: $passCount passed, $failCount failed"

    if ($failCount -gt 0) { exit 1 }
    exit 0
}

# ---------------------------------------------------------------------------
# Entry point
# ---------------------------------------------------------------------------

$modeCount = 0
foreach ($switchValue in @($List, $Validate, $Run, $DryRun)) {
    if ($switchValue) { $modeCount++ }
}
if ($modeCount -gt 1) {
    Write-Host "pass only one of -List, -Validate, -Run, -DryRun" -ForegroundColor Red
    Write-Usage
    exit 2
}
if ($modeCount -eq 0) {
    Write-Host "no mode given" -ForegroundColor Red
    Write-Usage
    exit 2
}

Push-Location $RepoRoot
try {
    if ($List) { Invoke-ListMode; exit 0 }
    if ($Validate) { Invoke-ValidateMode; exit 0 }
    if ($DryRun) { Invoke-DryRunMode; exit 0 }
    Invoke-RunMode
}
finally {
    Pop-Location
}
