<#
.SYNOPSIS
    Computer-use benchmark runner: fixed task set in, fixed-schema report out.

.DESCRIPTION
    Phase 0 measurement infrastructure for the computer-use track. Runs the
    task set in scripts/computer-use-tasks.json and records, per run:

        success (bool), verdict, steps, turns, tool_calls, wall_ms,
        tokens, error type, checkpoints, plus the timing split that makes a
        turn explainable: model_ms_total / tool_ms_total /
        approval_wait_ms_total (where the wall clock went), full_tree_reads /
        light_polls (computer read cost), batch_calls / batch_expanded_steps
        (is `batch_actions` actually used?), decision_calls /
        decision_hit_rate, prefill_ms / decode_ms.

    Every timing field is `null` when it was not measured; zero is a
    measurement, null is the absence of one. Each run carries `timing_source`
    so a synthetic number can never be read as a live one:

        dry_run_synthetic      every timing value was synthesised by -DryRun
        live_event_timestamps  derived from the live event stream's own
                               created_at stamps (model/tool/approval split,
                               batch counters); fields the stream does not
                               carry stay null
        not_measured           the run ended before any timeline existed

    Two modes:

    -DryRun  (default) No model call, no HTTP. Deterministic synthetic results
             that exercise every metric branch (pass, partial, wall budget,
             tool error) so CI can validate the report format and the deltas
             without auth, cost or a running daemon.

    -Live    Sends each task prompt to a running kumod over HTTP only
             (default http://127.0.0.1:8787, loopback enforced). Requires a
             bot id and an already-started computer session: starting one is
             an explicit user action (contract section 1.6), so the runner
             never starts it. A task's success in live mode is a COMPLETION
             PROXY (turn completed inside the step and wall budget). The
             report carries the visual criterion of every task in
             `manual_verify` for human grading; it never claims visual
             verification on its own.

    Why the two budgets are reported separately: short (15 steps) and long
    (50 steps) tasks measure different things. A single blended score hides
    the honest expectation - short focused tasks are strong, long
    multi-application work is weak and expensive.

.PARAMETER DryRun
    Synthetic run. Default when neither -DryRun nor -Live is given.

.PARAMETER Live
    Live run against kumod. Never the default.

.PARAMETER BaseUrl
    kumod base URL. Only loopback hosts are accepted in live mode.

.PARAMETER BotId
    Bot that runs the tasks. Falls back to $env:KUMO_BENCH_BOT.

.PARAMETER Token
    Optional bearer token, for a reverse proxy in front of kumod. kumod
    itself has no auth today; unsigned requests are the normal local case.
    Falls back to $env:KUMO_BENCH_TOKEN.

.PARAMETER Repeat
    Runs every task N times. Repeats are how a single seed stops being a
    single seed; the report keeps `repeat` and `seed` per run so runs never
    pool silently.

.PARAMETER Tasks
    Task set path. Default scripts/computer-use-tasks.json.

.PARAMETER Out
    Report path. Default target/computer-bench/bench-<timestamp>.json.

.PARAMETER Compare
    Baseline report to diff against. Prints and stores success/steps/wall
    deltas per task and per class.

.PARAMETER NoPrintJson
    Skip dumping the report JSON to stdout (the file is still written).

.PARAMETER ValidateOnly
    Validate the task set and exit. No runs, no report.

.PARAMETER RequestTimeoutSec
    Per-HTTP-request timeout for live mode.

.EXAMPLE
    pwsh -File scripts/computer-use-bench.ps1 -DryRun

.EXAMPLE
    pwsh -File scripts/computer-use-bench.ps1 -DryRun -Repeat 2 -Compare target/computer-bench/bench-previous.json

.EXAMPLE
    pwsh -File scripts/computer-use-bench.ps1 -Live -BotId bot_0123456789

.NOTES
    Exit codes:
        0  run completed (dry run always; live when every run passed)
        1  live: at least one run failed (that is data, not a crash)
        2  usage error, invalid task set, unknown baseline report format
        3  live preflight failed honestly (kumod unreachable, no bot,
           computer session not ready, auth rejected)
#>
[CmdletBinding()]
param(
    [switch]$DryRun,
    [switch]$Live,
    [string]$BaseUrl = "http://127.0.0.1:8787",
    [string]$BotId,
    [string]$Token,
    [int]$Repeat = 1,
    [string]$Tasks,
    [string]$Out,
    [string]$Compare,
    [switch]$NoPrintJson,
    [switch]$ValidateOnly,
    [int]$RequestTimeoutSec = 30
)

$ErrorActionPreference = "Stop"

# Console output of the report JSON carries non-ASCII task ids and titles;
# never let a cp1252 console decide whether the run prints.
try { [Console]::OutputEncoding = [System.Text.Encoding]::UTF8 } catch { }

$ReportFormat = "kumo-computer-bench/v1"
$TaskFormat = "kumo-computer-tasks/v1"
$ClassBudgets = @{ short = 15; long = 50 }
$MinTasks = @{ short = 8; long = 4 }

$repoRoot = Split-Path -Parent $PSScriptRoot

# ------------------------------------------------------------------ utilities

function Format-Invariant {
    param($Value, [string]$Pattern = "F1", [string]$Fallback = "-")
    if ($null -eq $Value) { return $Fallback }
    return [string]::Format(
        [System.Globalization.CultureInfo]::InvariantCulture,
        ("{0:" + $Pattern + "}"),
        [double]$Value)
}

function Format-Signed {
    param($Value, [string]$Pattern = "F1", [string]$Fallback = "-")
    if ($null -eq $Value) { return $Fallback }
    $text = Format-Invariant -Value $Value -Pattern $Pattern
    if ([double]$Value -ge 0) { return "+" + $text }
    return $text
}

# ConvertFrom-Json silently turns ISO date strings into [datetime], so a
# baseline's timestamp must be re-rendered instead of stringified with the
# console culture.
function Format-IsoTime {
    param($Value)
    if ($null -eq $Value) { return "" }
    if ($Value -is [datetime]) { return $Value.ToString("yyyy-MM-ddTHH:mm:sszzz") }
    return [string]$Value
}

function Format-Boolean {
    param($Value)
    if ($null -eq $Value) { return "pending" }
    if ($Value) { return "PASS" }
    return "FAIL"
}

# Deterministic, bounded hash so dry-run results never drift between hosts.
function Get-StableHash {
    param([string]$Text)
    $acc = 5381
    foreach ($ch in $Text.ToCharArray()) {
        $acc = (($acc * 33) + [int][char]$ch) % 1000003
    }
    return [int]$acc
}

# ------------------------------------------------- per-run timing aggregation
#
# One rule holds the whole timing block together: `null` means "not measured",
# never zero. Zero is a measurement (for example "no approval was requested,
# so nothing waited"), which is exactly the distinction the report schema
# enforces. Sums are all-or-nothing for the same reason: a partial total would
# read as a full one.

# Reads a field from either a JSON-decoded object (PSCustomObject) or one of
# this script's own ordered dictionaries. A missing field is `null`, which is
# how a baseline written before the field existed stays honestly unmeasured
# instead of being counted as zero.
function Get-FieldValue {
    param($Object, [string]$Name)
    if ($null -eq $Object) { return $null }
    $dictionary = $Object -as [System.Collections.IDictionary]
    if ($null -ne $dictionary) {
        if ($dictionary.Contains($Name)) { return $dictionary[$Name] }
        return $null
    }
    $property = $Object.PSObject.Properties[$Name]
    if ($null -eq $property) { return $null }
    return $property.Value
}

# Sum of a per-run field, or `null` when any run (or the field itself) is
# unmeasured. Whole numbers only: milliseconds and counters.
function Get-NullableSum {
    param([object[]]$Runs, [string]$Name)
    if ($null -eq $Runs) { return $null }
    $total = 0.0
    $counted = 0
    foreach ($run in $Runs) {
        $value = Get-FieldValue -Object $run -Name $Name
        if ($null -eq $value) { return $null }
        $total = $total + [double]$value
        $counted++
    }
    if ($counted -eq 0) { return $null }
    return [int][math]::Round($total, 0)
}

# Mean of a per-run field over the runs that actually measured it. `null` when
# none did: a task whose runs were all unmeasured has no mean.
function Get-NullableMean {
    param([object[]]$Runs, [string]$Name)
    if ($null -eq $Runs) { return $null }
    $total = 0.0
    $counted = 0
    foreach ($run in $Runs) {
        $value = Get-FieldValue -Object $run -Name $Name
        if ($null -eq $value) { continue }
        $total = $total + [double]$value
        $counted++
    }
    if ($counted -eq 0) { return $null }
    return [math]::Round($total / $counted, 1)
}

# Decision hit rate across runs, weighted by each run's own decision count: a
# run that made two decisions must not weigh as much as one that made forty.
function Get-WeightedDecisionHitRate {
    param([object[]]$Runs)
    if ($null -eq $Runs) { return $null }
    $weighted = 0.0
    $weights = 0.0
    foreach ($run in $Runs) {
        $calls = Get-FieldValue -Object $run -Name "decision_calls"
        $rate = Get-FieldValue -Object $run -Name "decision_hit_rate"
        if ($null -eq $calls -or $null -eq $rate) { continue }
        $weight = [double]$calls
        if ($weight -le 0) { continue }
        $weighted = $weighted + ([double]$rate * $weight)
        $weights = $weights + $weight
    }
    if ($weights -le 0) { return $null }
    return [math]::Round($weighted / $weights, 3)
}

# Event `created_at` -> [DateTimeOffset]; `$null` when the stamp is unusable.
function ConvertTo-EventTime {
    param($Text)
    if ([string]::IsNullOrWhiteSpace([string]$Text)) { return $null }
    try {
        return [System.DateTimeOffset]::Parse([string]$Text, [System.Globalization.CultureInfo]::InvariantCulture)
    }
    catch {
        return $null
    }
}

# Milliseconds between two event timestamps; `$null` when either is unknown.
# Negative would mean the stamps are out of order, so it clamps to zero.
function Get-ElapsedMs {
    param($From, $To)
    if ($null -eq $From -or $null -eq $To) { return $null }
    $ms = ($To - $From).TotalMilliseconds
    if ($ms -lt 0) { return 0 }
    return [int][math]::Round($ms, 0)
}

# Short tool name from the qualified form the event stream carries
# (`mcp__computer-<id>__batch_actions` -> `batch_actions`).
function Get-ShortToolName {
    param([string]$Name)
    if ([string]::IsNullOrWhiteSpace($Name)) { return "" }
    $parts = $Name -split "__"
    return [string]$parts[$parts.Count - 1]
}

function Format-AlignedTable {
    param(
        [string[]]$Headers,
        [object[]]$Rows,
        [int[]]$RightAlign = @()
    )
    $cols = $Headers.Count
    $widths = New-Object int[] $cols
    for ($i = 0; $i -lt $cols; $i++) { $widths[$i] = ([string]$Headers[$i]).Length }
    foreach ($row in $Rows) {
        $cells = @($row)
        for ($i = 0; $i -lt $cols; $i++) {
            $len = 0
            if ($i -lt $cells.Count -and $null -ne $cells[$i]) { $len = ([string]$cells[$i]).Length }
            if ($len -gt $widths[$i]) { $widths[$i] = $len }
        }
    }

    $lines = New-Object System.Collections.Generic.List[string]

    $head = @()
    for ($i = 0; $i -lt $cols; $i++) {
        $head += ([string]$Headers[$i]).PadRight($widths[$i])
    }
    $lines.Add((($head -join "  ").TrimEnd()))

    $sep = @()
    for ($i = 0; $i -lt $cols; $i++) { $sep += ("-" * [math]::Max(1, $widths[$i])) }
    $lines.Add((($sep -join "  ")))

    foreach ($row in $Rows) {
        $cells = @($row)
        $line = @()
        for ($i = 0; $i -lt $cols; $i++) {
            $txt = ""
            if ($i -lt $cells.Count -and $null -ne $cells[$i]) { $txt = [string]$cells[$i] }
            if ($RightAlign -contains $i) { $line += $txt.PadLeft($widths[$i]) }
            else { $line += $txt.PadRight($widths[$i]) }
        }
        $lines.Add((($line -join "  ").TrimEnd()))
    }

    return $lines
}

# --------------------------------------------------------------- environment

function Get-MonitorInfo {
    $info = [ordered]@{ count = $null; source = "unavailable"; screens = @() }
    try {
        Add-Type -AssemblyName System.Windows.Forms -ErrorAction Stop
        $screens = [System.Windows.Forms.Screen]::AllScreens
        $items = @()
        foreach ($screen in $screens) {
            $items += [ordered]@{
                device = $screen.DeviceName
                bounds = ("{0},{1},{2},{3}" -f $screen.Bounds.X, $screen.Bounds.Y, $screen.Bounds.Width, $screen.Bounds.Height)
                primary = [bool]$screen.Primary
            }
        }
        if ($items.Count -gt 0) {
            $info.count = $items.Count
            $info.screens = $items
            $info.source = "System.Windows.Forms.Screen"
            return $info
        }
    }
    catch { }

    # Fallback for sessions where WinForms cannot load a display context.
    try {
        $controllers = @(Get-CimInstance -ClassName Win32_VideoController -ErrorAction Stop)
        if ($controllers.Count -gt 0) {
            $vc = $controllers[0]
            $info.count = 1
            $info.screens = @([ordered]@{
                device = [string]$vc.Name
                bounds = ("{0}x{1}" -f $vc.CurrentHorizontalResolution, $vc.CurrentVerticalResolution)
                primary = $true
            })
            $info.source = "Win32_VideoController (no per-monitor bounds)"
        }
    }
    catch { }

    return $info
}

function Get-GitInfo {
    param([string]$Root)
    $info = [ordered]@{ head = $null; branch = $null; dirty = $null }
    try {
        $head = & git -C $Root rev-parse --short HEAD 2>$null
        if ($LASTEXITCODE -eq 0 -and $head) { $info.head = ([string]($head | Select-Object -First 1)).Trim() }
        $branch = & git -C $Root rev-parse --abbrev-ref HEAD 2>$null
        if ($LASTEXITCODE -eq 0 -and $branch) { $info.branch = ([string]($branch | Select-Object -First 1)).Trim() }
        $porcelain = & git -C $Root status --porcelain 2>$null
        if ($LASTEXITCODE -eq 0) { $info.dirty = [bool]($porcelain) }
    }
    catch { }
    return $info
}

function Get-HostInfo {
    $osDescription = $env:OS
    try { $osDescription = [System.Runtime.InteropServices.RuntimeInformation]::OSDescription } catch { }
    $osVersion = $null
    try { $osVersion = [System.Environment]::OSVersion.Version.ToString() } catch { }
    $processPath = $null
    try { $processPath = (Get-Process -Id $PID).Path } catch { }

    return [ordered]@{
        hostname = [System.Net.Dns]::GetHostName()
        user = [System.Environment]::UserName
        os = $osDescription
        os_version = $osVersion
        powershell = $PSVersionTable.PSVersion.ToString()
        powershell_edition = [string]$PSVersionTable.PSEdition
        powershell_path = $processPath
        cwd = (Get-Location).Path
        monitor = Get-MonitorInfo
        git = Get-GitInfo -Root $repoRoot
    }
}

# --------------------------------------------------------------- task set I/O

function Read-JsonFile {
    param([string]$Path)
    $text = [System.IO.File]::ReadAllText($Path, [System.Text.Encoding]::UTF8)
    return ($text | ConvertFrom-Json)
}

function Write-JsonFile {
    param([string]$Path, $Value)
    $json = $Value | ConvertTo-Json -Depth 12
    $dir = Split-Path -Parent $Path
    if ($dir -and -not (Test-Path -LiteralPath $dir)) {
        New-Item -ItemType Directory -Force -Path $dir | Out-Null
    }
    # BOM-less UTF-8, matching the repo's file convention.
    $utf8 = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($Path, $json + "`n", $utf8)
}

function Assert-TaskSet {
    param($Set, [string]$Path)

    $errors = @()
    if ($null -eq $Set) {
        $errors += "task set is empty or not valid JSON"
    }
    else {
        if ([string]$Set.format -ne $TaskFormat) {
            $errors += ("format must be " + $TaskFormat + " (found '" + [string]$Set.format + "')")
        }
        foreach ($name in @("short", "long")) {
            $class = $Set.classes.$name
            if ($null -eq $class) {
                $errors += ("classes." + $name + " is missing")
                continue
            }
            $budget = [int]$class.step_budget
            if ($budget -ne $ClassBudgets[$name]) {
                $errors += ("classes." + $name + ".step_budget must be " + $ClassBudgets[$name] + " (found " + $budget + ")")
            }
            $wall = [int]$class.wall_budget_ms
            if ($wall -lt 30000 -or $wall -gt 3600000) {
                $errors += ("classes." + $name + ".wall_budget_ms outside 30000..3600000 (found " + $wall + ")")
            }
        }

        $tasks = @($Set.tasks)
        if ($tasks.Count -eq 0) {
            $errors += "tasks is empty"
        }

        $seenIds = @{}
        $counts = @{ short = 0; long = 0 }
        $index = 0
        foreach ($task in $tasks) {
            $index++
            $where = "tasks[" + $index + "] (" + [string]$task.id + ")"
            if ([string]::IsNullOrWhiteSpace([string]$task.id)) {
                $errors += ($where + ": id is required")
                continue
            }
            if ($seenIds.ContainsKey([string]$task.id)) {
                $errors += ($where + ": duplicate id")
            }
            else { $seenIds[[string]$task.id] = $true }

            $class = [string]$task.class
            if (-not $counts.ContainsKey($class)) {
                $errors += ($where + ": class must be short or long (found '" + $class + "')")
                continue
            }
            $counts[$class] = $counts[$class] + 1

            if ([int]$task.step_budget -ne $ClassBudgets[$class]) {
                $errors += ($where + ": step_budget must equal the class budget " + $ClassBudgets[$class] +
                    " (found " + [int]$task.step_budget + ")")
            }
            $wall = [int]$task.wall_budget_ms
            if ($wall -lt 30000 -or $wall -gt 3600000) {
                $errors += ($where + ": wall_budget_ms outside 30000..3600000 (found " + $wall + ")")
            }
            if ([string]::IsNullOrWhiteSpace([string]$task.title)) {
                $errors += ($where + ": title is required")
            }
            if ([string]::IsNullOrWhiteSpace([string]$task.prompt)) {
                $errors += ($where + ": prompt is required (that is what a live run sends)")
            }
            if ($null -eq $task.verify) {
                $errors += ($where + ": verify is required")
            }
            else {
                if ([string]::IsNullOrWhiteSpace([string]$task.verify.criterion)) {
                    $errors += ($where + ": verify.criterion is required (what is visible when it succeeded)")
                }
                $checkpoints = @($task.verify.checkpoints)
                if ($checkpoints.Count -lt 2) {
                    $errors += ($where + ": verify.checkpoints needs at least 2 entries for partial grading")
                }
                foreach ($cp in $checkpoints) {
                    if ([string]::IsNullOrWhiteSpace([string]$cp.id)) {
                        $errors += ($where + ": a checkpoint is missing its id")
                    }
                }
            }
        }

        foreach ($name in @("short", "long")) {
            if ($counts[$name] -lt $MinTasks[$name]) {
                $errors += ("class '" + $name + "' needs at least " + $MinTasks[$name] +
                    " tasks (found " + $counts[$name] + ")")
            }
        }
    }

    if ($errors.Count -gt 0) {
        Write-Host "invalid task set: $Path" -ForegroundColor Red
        foreach ($line in $errors) { Write-Host ("  - " + $line) -ForegroundColor Red }
        return $null
    }

    $normalized = [ordered]@{
        path = $Path
        format = [string]$Set.format
        version = [int]$Set.version
        short = $counts.short
        long = $counts.long
        tasks = $tasks
        step_budget_short = [int]$Set.classes.short.step_budget
        step_budget_long = [int]$Set.classes.long.step_budget
        wall_budget_ms_short = [int]$Set.classes.short.wall_budget_ms
        wall_budget_ms_long = [int]$Set.classes.long.wall_budget_ms
    }
    return $normalized
}

# ------------------------------------------------------------------- run shape

function New-RunRecord {
    param($Task, [int]$Repeat, [int]$RunIndex, [string]$SuccessSource)

    # PSCustomObject (not an ordered dictionary): Select-Object/Group-Object
    # resolve these keys as properties, which grouped summaries rely on.
    return [pscustomobject][ordered]@{
        task_id = [string]$Task.id
        title = [string]$Task.title
        class = [string]$Task.class
        repeat = $Repeat
        run_index = $RunIndex
        seed = ([string]$Task.id + "#" + $Repeat)
        step_budget = [int]$Task.step_budget
        wall_budget_ms = [int]$Task.wall_budget_ms
        success = $false
        verdict = "fail"
        success_source = $SuccessSource
        steps = 0
        tool_calls = 0
        turns = 0
        wall_ms = 0
        tokens = [ordered]@{
            uncached_input = 0
            cache_read = $null
            cache_write = $null
            output = 0
            estimated = $false
        }
        error = $null
        note = $null
        # Timing split (see `timing_source`): `null` = not measured. A live run
        # starts unmeasured and is filled in as the event timeline arrives, so
        # an early failure can never look like a fast turn.
        model_ms_total = $null
        tool_ms_total = $null
        approval_wait_ms_total = $null
        full_tree_reads = $null
        light_polls = $null
        batch_calls = $null
        batch_expanded_steps = $null
        decision_calls = $null
        decision_hit_rate = $null
        prefill_ms = $null
        decode_ms = $null
        flight_mode = $null
        replay_hit = $null
        replay_miss = $null
        timing_source = "not_measured"
        manual_verify = [string]$Task.verify.criterion
        checkpoints = @()
        poll_errors = 0
    }
}

function New-CheckpointResults {
    param($Task, [int]$MaxOk, [bool]$Graded)
    $out = @()
    $index = 0
    foreach ($cp in @($Task.verify.checkpoints)) {
        $index++
        $ok = $null
        if ($Graded) { $ok = ($index -le $MaxOk) }
        $out += [pscustomobject][ordered]@{
            id = [string]$cp.id
            label = [string]$cp.label
            ok = $ok
        }
    }
    # `,$out` keeps the array intact even if a task ever carries one checkpoint.
    return , $out
}

# Why these three indexes: with the shipped 14-task set they land on one short,
# one long and one short task, so a dry run covers wall-budget, tool-error and
# partial-success branches every time. Runs beyond the first pass stay clean.
function Get-DryRunOutcome {
    param([int]$RunIndex)
    switch ($RunIndex) {
        5 { return "wall_budget_exceeded" }
        8 { return "tool_error" }
        11 { return "partial" }
        default { return "pass" }
    }
}

function Invoke-DryRunRecord {
    param($Task, [int]$Repeat, [int]$RunIndex)

    $record = New-RunRecord -Task $Task -Repeat $Repeat -RunIndex $RunIndex -SuccessSource "dry_run_synthetic"
    $seed = [string]$record.seed
    $hash = Get-StableHash -Text $seed

    $budget = [int]$Task.step_budget
    if ($Task.class -eq "short") { $steps = 4 + ($hash % 10) }
    else { $steps = 16 + ($hash % 26) }
    if ($steps -gt $budget) { $steps = $budget }

    $perStepMs = 2200 + ($hash % 1800)
    $wall = ($steps * $perStepMs) + 1500 + ($hash % 3000)
    $calls = $steps + 1 + ($hash % 3)

    $uncached = 900 + ($steps * 240) + ($hash % 400)
    $record.tokens.uncached_input = [int]$uncached
    $record.tokens.cache_read = [int]([math]::Round($uncached * 0.45))
    $cachedWrite = [math]::Round($uncached * 0.35)
    if ($Repeat -gt 1) { $cachedWrite = 0 }
    $record.tokens.cache_write = [int]$cachedWrite
    $record.tokens.output = [int](120 + ($steps * 40) + ($hash % 150))
    $record.tokens.estimated = $false

    $outcome = Get-DryRunOutcome -RunIndex $RunIndex
    $checkpointCount = @($Task.verify.checkpoints).Count

    switch ($outcome) {
        "wall_budget_exceeded" {
            $record.success = $false
            $record.verdict = "fail"
            $record.steps = $budget
            $record.wall_ms = [int]$Task.wall_budget_ms
            $record.tool_calls = $budget + 2
            $record.turns = 1
            $record.error = [ordered]@{
                type = "wall_budget_exceeded"
                detail = ("task did not finish within " + [int]$Task.wall_budget_ms + " ms; step budget exhausted")
            }
            $record.checkpoints = New-CheckpointResults -Task $Task -MaxOk 1 -Graded $true
        }
        "tool_error" {
            $record.success = $false
            $record.verdict = "fail"
            $record.steps = [math]::Max(2, [int]($steps / 3))
            $record.wall_ms = [int]($wall / 3)
            $record.tool_calls = $record.steps + 1
            $record.turns = 1
            $record.error = [ordered]@{
                type = "tool_error"
                detail = "approval_denied: the approval was rejected mid-task"
            }
            $record.checkpoints = New-CheckpointResults -Task $Task -MaxOk 2 -Graded $true
        }
        "partial" {
            $record.success = $false
            $record.verdict = "partial"
            $record.steps = $steps
            $record.wall_ms = $wall
            $record.tool_calls = $calls
            $record.turns = 1
            $record.note = ([string]([math]::Max(1, [math]::Floor($checkpointCount * 0.6))) + "/" +
                $checkpointCount + " checkpoints reached; the target screen state was not verified")
            $record.checkpoints = New-CheckpointResults -Task $Task -MaxOk ([math]::Max(1, [math]::Floor($checkpointCount * 0.6))) -Graded $true
        }
        default {
            $record.success = $true
            $record.verdict = "pass"
            $record.steps = $steps
            $record.wall_ms = $wall
            $record.tool_calls = $calls
            $record.turns = 1
            $record.checkpoints = New-CheckpointResults -Task $Task -MaxOk $checkpointCount -Graded $true
        }
    }

    # Synthetic timing split (labelled `timing_source = dry_run_synthetic`).
    # Its job is to drive the aggregation and comparison code paths, not to
    # claim what a real turn costs: the wall clock is divided into a model
    # share, a tool share and the preparation remainder.
    $record.model_ms_total = [int][math]::Round($record.wall_ms * 0.62, 0)
    $record.tool_ms_total = [int][math]::Round($record.wall_ms * 0.30, 0)
    if ($outcome -eq "tool_error") {
        # This branch models a rejected approval, and the wait is real time.
        $record.approval_wait_ms_total = [int](1200 + ($hash % 3800))
    }
    else {
        # No approval was modelled, so nothing waited: a measured zero.
        $record.approval_wait_ms_total = 0
    }
    $record.full_tree_reads = [int](1 + [math]::Floor($record.steps / 2))
    $record.light_polls = [int]$record.steps
    $record.batch_calls = [int][math]::Floor($record.steps / 4)
    $record.batch_expanded_steps = [int]($record.batch_calls * 2 + ($hash % 3))
    $record.decision_calls = [int][math]::Floor($record.steps / 3)
    if ($record.decision_calls -gt 0) {
        $record.decision_hit_rate = [math]::Round(0.55 + (($hash % 30) / 100.0), 3)
    }
    # prefill_ms / decode_ms stay null on purpose: no provider reports that
    # split today, and inventing one would be fake precision.
    $record.timing_source = "dry_run_synthetic"

    return $record
}

# ---------------------------------------------------------------- live runner

function Invoke-KumoApi {
    param(
        [ValidateSet("GET", "POST")][string]$Method,
        [string]$Path,
        $Body,
        [int]$RequestTimeout = $RequestTimeoutSec
    )

    $uri = ($script:BenchBaseUrl.TrimEnd("/") + $Path)
    $params = @{
        Uri = $uri
        Method = $Method
        TimeoutSec = $RequestTimeout
        ErrorAction = "Stop"
    }
    if ($script:BenchToken) {
        $params["Headers"] = @{ Authorization = ("Bearer " + $script:BenchToken) }
    }
    if ($null -ne $Body) {
        $params["ContentType"] = "application/json"
        $params["Body"] = ($Body | ConvertTo-Json -Depth 8 -Compress)
    }
    return Invoke-RestMethod @params
}

function Get-ApiFailure {
    param($ErrorRecord)
    $status = 0
    $detail = [string]$ErrorRecord.Exception.Message
    try {
        $response = $ErrorRecord.Exception.Response
        if ($null -ne $response) { $status = [int]$response.StatusCode }
    }
    catch { }
    $type = "http_error"
    if ($status -eq 401 -or $status -eq 403) { $type = "auth_failed" }
    return [ordered]@{ type = $type; status = $status; detail = $detail }
}

function Get-EventsSince {
    param([int64]$Since)
    $events = Invoke-KumoApi -Method GET -Path ("/api/events?since=" + $Since + "&limit=5000")
    return @($events)
}

function Get-EventHead {
    $events = Get-EventsSince -Since 0
    if ($events.Count -eq 0) { return [int64]0 }
    $max = ($events | Measure-Object -Property event_id -Maximum).Maximum
    return [int64]$max
}

function Invoke-LiveRunRecord {
    param($Task, [int]$Repeat, [int]$RunIndex)

    $record = New-RunRecord -Task $Task -Repeat $Repeat -RunIndex $RunIndex -SuccessSource "turn_completed_within_budget"
    $record.checkpoints = New-CheckpointResults -Task $Task -MaxOk 0 -Graded $false
    $budget = [int]$Task.step_budget

    # Drain the event stream to the current head so earlier runs never bleed
    # into this task's counters.
    try {
        $script:BenchCursor = Get-EventHead
    }
    catch {
        $record.error = Get-ApiFailure -ErrorRecord $_
        $record.note = "could not read the event head; task not started"
        return $record
    }

    $stopwatch = [System.Diagnostics.Stopwatch]::StartNew()
    try {
        $ack = Invoke-KumoApi -Method POST -Path ("/api/bots/" + $script:BenchBotId + "/messages") -Body ([ordered]@{
                content = [string]$Task.prompt
                attachment_ids = @()
            })
    }
    catch {
        $record.wall_ms = [int]$stopwatch.ElapsedMilliseconds
        $record.error = Get-ApiFailure -ErrorRecord $_
        $record.note = "message not accepted; task could not start"
        return $record
    }

    $turnId = [string]$ack.turn_id
    # Anchor for the first model gap: the moment the daemon accepted the
    # prompt. The poll sleep below does not distort it, because both ends of
    # every gap are the events' own `created_at` stamps.
    $ackAt = [System.DateTimeOffset]::UtcNow
    $since = [int64]$script:BenchCursor
    $steps = 0
    $calls = 0
    $turns = 0
    $approvals = 0
    $pollErrors = 0
    $terminal = $null
    $usage = $null
    $cancelSent = $false

    # Timing accumulators (see the `timing_source` block in the header):
    #   model    -> gap between a finished activity and the next model-produced
    #               activity, so local context assembly is in it and tool work
    #               is not;
    #   tool     -> every tool_call_start -> tool_call_result pair, summed;
    #   approval -> ApprovalRequested -> ApprovalResolved, which is a SUBSET of
    #               the tool chain (the gate waits inside the tool call).
    $modelMs = 0
    $toolMs = 0
    $approvalWaitMs = 0
    $batchCalls = 0
    $batchExpanded = 0
    $flightMode = $script:BenchFlightMode
    $replayHits = 0
    $replayMisses = 0
    $replayObserved = $false
    $timingUsable = $true
    $awaitingModel = $true
    $modelGapStart = $ackAt
    $openToolCalls = @{}
    $openApprovals = @{}

    while ($null -eq $terminal) {
        if ($stopwatch.ElapsedMilliseconds -gt [int]$Task.wall_budget_ms) {
            $terminal = [ordered]@{
                type = "wall_budget_exceeded"
                detail = ("wall budget exceeded: " + [int]$Task.wall_budget_ms + " ms; steps=" + $steps)
            }
            break
        }

        Start-Sleep -Milliseconds 800

        $batch = @()
        try {
            $batch = Get-EventsSince -Since $since
        }
        catch {
            $pollErrors++
            continue
        }

        foreach ($event in $batch) {
            $eventId = [int64]$event.event_id
            if ($eventId -gt $since) { $since = $eventId }
            if ([string]$event.bot_id -ne [string]$script:BenchBotId) { continue }

            $kind = [string]$event.kind.type
            $data = $event.kind.data

            switch ($kind) {
                "tool_call_start" {
                    if ([string]$data.turn_id -eq $turnId) {
                        $steps++
                        $calls++
                        $at = ConvertTo-EventTime -Text $event.created_at
                        if ($null -eq $at) { $timingUsable = $false }
                        else {
                            # Only the first call of a batch closes the model
                            # gap; the rest of the batch runs after it.
                            if ($awaitingModel) {
                                $gap = Get-ElapsedMs -From $modelGapStart -To $at
                                if ($null -ne $gap) { $modelMs += $gap }
                                $awaitingModel = $false
                            }
                            $openToolCalls[[string]$data.tool_call.id] = $at
                        }
                        $shortName = Get-ShortToolName -Name ([string]$data.tool_call.name)
                        if ($shortName -eq "batch_actions" -or $shortName -eq "computer_act") {
                            # `batch_expanded_steps` counts what the batch really
                            # executes: one entry per `repeat`.
                            $batchCalls++
                            $stepsArg = Get-FieldValue -Object $data.tool_call.arguments -Name "steps"
                            foreach ($step in @($stepsArg)) {
                                if ($null -eq $step) { continue }
                                $repeat = Get-FieldValue -Object $step -Name "repeat"
                                if ($null -eq $repeat) { $batchExpanded += 1 }
                                else { $batchExpanded += [int]$repeat }
                            }
                        }
                        $evFlight = Get-FieldValue -Object $data -Name "flight_mode"
                        if (-not [string]::IsNullOrWhiteSpace([string]$evFlight)) {
                            $flightMode = [string]$evFlight
                        }
                    }
                }
                "tool_call_result" {
                    if ([string]$data.turn_id -eq $turnId) {
                        $evFlight = Get-FieldValue -Object $data -Name "flight_mode"
                        if (-not [string]::IsNullOrWhiteSpace([string]$evFlight)) {
                            $flightMode = [string]$evFlight
                        }
                        $evHit = Get-FieldValue -Object $data -Name "replay_hit"
                        if ($null -ne $evHit) {
                            $replayObserved = $true
                            if ($evHit -is [bool]) { if ($evHit) { $replayHits++ } }
                            else { $replayHits += [int]$evHit }
                        }
                        $evMiss = Get-FieldValue -Object $data -Name "replay_miss"
                        if ($null -ne $evMiss) {
                            $replayObserved = $true
                            if ($evMiss -is [bool]) { if ($evMiss) { $replayMisses++ } }
                            else { $replayMisses += [int]$evMiss }
                        }
                        $at = ConvertTo-EventTime -Text $event.created_at
                        if ($null -eq $at) { $timingUsable = $false }
                        else {
                            $callId = [string]$data.tool_call_id
                            if ($openToolCalls.ContainsKey($callId)) {
                                $gap = Get-ElapsedMs -From $openToolCalls[$callId] -To $at
                                if ($null -ne $gap) { $toolMs += $gap }
                                $openToolCalls.Remove($callId)
                            }
                            # The next model call starts after the last result.
                            $modelGapStart = $at
                            $awaitingModel = $true
                        }
                    }
                }
                "approval_requested" {
                    $approvals++
                    $at = ConvertTo-EventTime -Text $event.created_at
                    if ($null -eq $at) { $timingUsable = $false }
                    else { $openApprovals[[string]$data.approval.id] = $at }
                }
                "approval_resolved" {
                    $id = [string]$data.approval.id
                    $at = ConvertTo-EventTime -Text $event.created_at
                    if ($null -ne $at -and $openApprovals.ContainsKey($id)) {
                        $gap = Get-ElapsedMs -From $openApprovals[$id] -To $at
                        if ($null -ne $gap) { $approvalWaitMs += $gap }
                        $openApprovals.Remove($id)
                    }
                }
                "turn_completed" {
                    if ([string]$data.turn_id -eq $turnId) {
                        $turns++
                        if ($null -ne $data.usage) { $usage = $data.usage }
                        # Final answer segment: the last tool result (or the
                        # prompt itself) up to the completed turn.
                        $at = ConvertTo-EventTime -Text $event.created_at
                        if ($null -ne $at -and $awaitingModel) {
                            $gap = Get-ElapsedMs -From $modelGapStart -To $at
                            if ($null -ne $gap) { $modelMs += $gap }
                        }
                        $terminal = [ordered]@{ type = "completed"; detail = $null }
                    }
                }
                "turn_error" {
                    if ([string]$data.turn_id -eq $turnId) {
                        $terminal = [ordered]@{ type = "turn_error"; detail = [string]$data.error }
                    }
                }
                "turn_cancelled" {
                    if ([string]$data.turn_id -eq $turnId) {
                        $terminal = [ordered]@{
                            type = "turn_cancelled"
                            detail = ("iptal edildi: " + [string]$data.reason)
                        }
                    }
                }
            }
        }

        $script:BenchCursor = $since

        if ($null -eq $terminal -and $steps -gt $budget -and -not $cancelSent) {
            # The step budget is enforced client-side: the daemon cannot know it.
            $cancelSent = $true
            try {
                Invoke-KumoApi -Method POST -Path ("/api/bots/" + $script:BenchBotId + "/cancel") -Body ([ordered]@{}) | Out-Null
            }
            catch {
                $pollErrors++
            }
            $terminal = [ordered]@{
                type = "step_budget_exceeded"
                detail = ("step budget exceeded: " + $steps + " > " + $budget + "; turn cancel requested")
            }
        }
    }

    $stopwatch.Stop()
    $record.wall_ms = [int]$stopwatch.ElapsedMilliseconds
    $record.steps = $steps
    $record.tool_calls = $calls
    $record.turns = $turns
    $record.poll_errors = $pollErrors

    # A single unparsable stamp invalidates the whole timed split: a partly
    # timed turn must not be published as a fully timed one. Batch counters
    # come from the tool arguments, not from stamps, so they survive either way.
    if ($timingUsable) {
        $record.model_ms_total = [int][math]::Round($modelMs, 0)
        $record.tool_ms_total = [int][math]::Round($toolMs, 0)
        $record.approval_wait_ms_total = [int][math]::Round($approvalWaitMs, 0)
        $record.timing_source = "live_event_timestamps"
    }
    $record.batch_calls = [int]$batchCalls
    $record.batch_expanded_steps = [int]$batchExpanded
    if (-not [string]::IsNullOrWhiteSpace([string]$flightMode)) {
        $record.flight_mode = [string]$flightMode
    }
    if (-not $replayObserved) {
        try {
            $auditRows = @(Invoke-KumoApi -Method GET -Path ("/api/bots/" + $script:BenchBotId + "/computer-audit?limit=100"))
            $turnAuditRows = 0
            foreach ($row in $auditRows) {
                $rowTime = ConvertTo-EventTime -Text (Get-FieldValue -Object $row -Name "created_at")
                if ($null -ne $rowTime -and $rowTime -lt $ackAt) { continue }
                $turnAuditRows++
                $reason = [string](Get-FieldValue -Object $row -Name "reason")
                if ($reason -match "replay_hit") { $replayHits++ }
                if ($reason -match "replay_miss") { $replayMisses++ }
            }
            if ($turnAuditRows -gt 0 -and ($replayHits -gt 0 -or $replayMisses -gt 0)) {
                $replayObserved = $true
            }
        }
        catch { }
    }
    if ($replayObserved) {
        $record.replay_hit = [int]$replayHits
        $record.replay_miss = [int]$replayMisses
    }
    # full_tree_reads / light_polls (`kumo-mcp` middleware counters),
    # decision_* (no decision shadow yet), prefill_ms / decode_ms (no provider
    # split yet) stay null: the event stream does not carry them, and a
    # fabricated zero would be indistinguishable from a real measurement.

    if ($null -ne $usage) {
        $record.tokens.uncached_input = [int]$usage.uncached_input
        $record.tokens.cache_read = $usage.cache_read
        $record.tokens.cache_write = $usage.cache_write
        $record.tokens.output = [int]$usage.output
        $record.tokens.estimated = [bool]$usage.estimated
    }

    $passed = ($terminal.type -eq "completed") -and
        ($steps -le $budget) -and
        ($record.wall_ms -le [int]$Task.wall_budget_ms)

    if ($passed) {
        $record.success = $true
        $record.verdict = "pass"
        $record.note = "automatic verdict measures completion only; visual verification is human grading via manual_verify"
    }
    else {
        $record.success = $false
        $record.verdict = "fail"
        if ($terminal.type -ne "completed") {
            $record.error = [ordered]@{ type = [string]$terminal.type; detail = $terminal.detail }
        }
        else {
            $record.error = [ordered]@{
                type = "over_budget"
                detail = ("turn completed but outside budget: steps=" + $steps + "/" + $budget +
                    " wall=" + $record.wall_ms + "/" + [int]$Task.wall_budget_ms + " ms")
            }
        }
    }

    if ($approvals -gt 0) {
        $record.note = ([string]$record.note + " | approvals requested: " + $approvals +
            " (without a decision the turn waits for the wall budget)").Trim()
    }

    return $record
}

# ------------------------------------------------------------------- summaries

function Get-BenchSummary {
    param([object[]]$Runs, $Set)

    $result = [ordered]@{
        tasks = @($Runs | Select-Object -ExpandProperty task_id -Unique).Count
        runs = $Runs.Count
        success = 0
        partial = 0
        fail = 0
        success_rate = 0.0
        steps_mean = $null
        steps_max = $null
        wall_ms_total = 0
        wall_ms_mean = $null
        wall_ms_max = $null
        tool_calls_total = 0
        # Timing block: totals over every run (null when any run is unmeasured,
        # so a total is never a partial sum) and the means the comparison uses.
        model_ms_total = $null
        tool_ms_total = $null
        approval_wait_ms_total = $null
        full_tree_reads_total = $null
        light_polls_total = $null
        batch_calls_total = $null
        batch_expanded_steps_total = $null
        decision_calls_total = $null
        decision_hit_rate = $null
        prefill_ms_total = $null
        decode_ms_total = $null
        model_ms_mean = $null
        tool_ms_mean = $null
        approval_wait_ms_mean = $null
        full_tree_reads_mean = $null
        batch_calls_mean = $null
        tokens = [ordered]@{
            uncached_input = 0
            cache_read = 0
            cache_write = 0
            output = 0
            estimated_runs = 0
        }
        errors = [ordered]@{}
        by_class = [ordered]@{}
    }

    if ($Runs.Count -eq 0) {
        # A preflight abort still writes a report; its summary must keep the
        # same shape instead of dropping by_class entirely.
        foreach ($name in @("short", "long")) {
            $result.by_class[$name] = [ordered]@{
                tasks = 0
                runs = 0
                success = 0
                success_rate = $null
                steps_mean = $null
                steps_budget = $ClassBudgets[$name]
                wall_ms_mean = $null
                wall_ms_budget = $(if ($Set) { [int]$Set.("wall_budget_ms_" + $name) } else { $null })
            }
        }
        return $result
    }

    $result.success = @($Runs | Where-Object { $_.success }).Count
    $result.partial = @($Runs | Where-Object { $_.verdict -eq "partial" }).Count
    $result.fail = @($Runs | Where-Object { $_.verdict -eq "fail" }).Count
    $result.success_rate = [math]::Round($result.success / $Runs.Count, 3)
    $result.steps_mean = [math]::Round(($Runs | Measure-Object -Property steps -Average).Average, 1)
    $result.steps_max = [int](($Runs | Measure-Object -Property steps -Maximum).Maximum)
    $result.wall_ms_total = [int](($Runs | Measure-Object -Property wall_ms -Sum).Sum)
    $result.wall_ms_mean = [math]::Round(($Runs | Measure-Object -Property wall_ms -Average).Average, 0)
    $result.wall_ms_max = [int](($Runs | Measure-Object -Property wall_ms -Maximum).Maximum)
    $result.tool_calls_total = [int](($Runs | Measure-Object -Property tool_calls -Sum).Sum)

    # Timing totals come from the nullable helpers, never from
    # Measure-Object: a `$null` treated as zero would silently claim a
    # measurement that never happened.
    $result.model_ms_total = Get-NullableSum -Runs $Runs -Name "model_ms_total"
    $result.tool_ms_total = Get-NullableSum -Runs $Runs -Name "tool_ms_total"
    $result.approval_wait_ms_total = Get-NullableSum -Runs $Runs -Name "approval_wait_ms_total"
    $result.full_tree_reads_total = Get-NullableSum -Runs $Runs -Name "full_tree_reads"
    $result.light_polls_total = Get-NullableSum -Runs $Runs -Name "light_polls"
    $result.batch_calls_total = Get-NullableSum -Runs $Runs -Name "batch_calls"
    $result.batch_expanded_steps_total = Get-NullableSum -Runs $Runs -Name "batch_expanded_steps"
    $result.decision_calls_total = Get-NullableSum -Runs $Runs -Name "decision_calls"
    $result.decision_hit_rate = Get-WeightedDecisionHitRate -Runs $Runs
    $result.prefill_ms_total = Get-NullableSum -Runs $Runs -Name "prefill_ms"
    $result.decode_ms_total = Get-NullableSum -Runs $Runs -Name "decode_ms"
    $result.model_ms_mean = Get-NullableMean -Runs $Runs -Name "model_ms_total"
    $result.tool_ms_mean = Get-NullableMean -Runs $Runs -Name "tool_ms_total"
    $result.approval_wait_ms_mean = Get-NullableMean -Runs $Runs -Name "approval_wait_ms_total"
    $result.full_tree_reads_mean = Get-NullableMean -Runs $Runs -Name "full_tree_reads"
    $result.batch_calls_mean = Get-NullableMean -Runs $Runs -Name "batch_calls"

    foreach ($run in $Runs) {
        $result.tokens.uncached_input += [int]$run.tokens.uncached_input
        if ($null -ne $run.tokens.cache_read) { $result.tokens.cache_read += [int]$run.tokens.cache_read }
        if ($null -ne $run.tokens.cache_write) { $result.tokens.cache_write += [int]$run.tokens.cache_write }
        $result.tokens.output += [int]$run.tokens.output
        if ($run.tokens.estimated) { $result.tokens.estimated_runs++ }
        if ($null -ne $run.error) {
            $type = [string]$run.error.type
            if ($result.errors.Contains($type)) { $result.errors[$type] = $result.errors[$type] + 1 }
            else { $result.errors[$type] = 1 }
        }
    }

    foreach ($name in @("short", "long")) {
        $classRuns = @($Runs | Where-Object { $_.class -eq $name })
        if ($classRuns.Count -eq 0) {
            $result.by_class[$name] = [ordered]@{
                tasks = 0
                runs = 0
                success = 0
                success_rate = $null
                steps_mean = $null
                steps_budget = $ClassBudgets[$name]
                wall_ms_mean = $null
                wall_ms_budget = $null
            }
            continue
        }
        $classSuccess = @($classRuns | Where-Object { $_.success }).Count
        $result.by_class[$name] = [ordered]@{
            tasks = @($classRuns | Select-Object -ExpandProperty task_id -Unique).Count
            runs = $classRuns.Count
            success = $classSuccess
            success_rate = [math]::Round($classSuccess / $classRuns.Count, 3)
            steps_mean = [math]::Round(($classRuns | Measure-Object -Property steps -Average).Average, 1)
            steps_budget = $ClassBudgets[$name]
            wall_ms_mean = [math]::Round(($classRuns | Measure-Object -Property wall_ms -Average).Average, 0)
            wall_ms_budget = $(if ($Set) { [int]$Set.("wall_budget_ms_" + $name) } else { $null })
        }
    }

    return $result
}

function Get-TaskStatsMap {
    param([object[]]$Runs)
    $map = @{}
    foreach ($group in ($Runs | Group-Object -Property task_id)) {
        $rows = @($group.Group)
        $success = @($rows | Where-Object { $_.success }).Count
        $map[[string]$group.Name] = [ordered]@{
            runs = $rows.Count
            class = [string]$rows[0].class
            success = $success
            success_rate = [math]::Round($success / $rows.Count, 3)
            steps_mean = [math]::Round(($rows | Measure-Object -Property steps -Average).Average, 1)
            wall_ms_mean = [math]::Round(($rows | Measure-Object -Property wall_ms -Average).Average, 0)
            # Nullable means: a baseline written before these fields existed
            # has no timing numbers, and that stays `null` (unmeasured) instead
            # of becoming a zero the comparison would treat as a real value.
            model_ms_mean = Get-NullableMean -Runs $rows -Name "model_ms_total"
            tool_ms_mean = Get-NullableMean -Runs $rows -Name "tool_ms_total"
            approval_wait_ms_mean = Get-NullableMean -Runs $rows -Name "approval_wait_ms_total"
            full_tree_reads_mean = Get-NullableMean -Runs $rows -Name "full_tree_reads"
            batch_calls_mean = Get-NullableMean -Runs $rows -Name "batch_calls"
        }
    }
    return $map
}

function Import-BaselineReport {
    param([string]$Path)

    if (-not (Test-Path -LiteralPath $Path)) {
        Write-Host ("baseline not found: " + $Path) -ForegroundColor Red
        return $null
    }
    try {
        $report = Read-JsonFile -Path $Path
    }
    catch {
        Write-Host ("baseline is not valid JSON: " + $Path + " (" + $_.Exception.Message + ")") -ForegroundColor Red
        return $null
    }
    if ([string]$report.format -ne $ReportFormat) {
        Write-Host ("baseline format mismatch: expected " + $ReportFormat + ", found '" +
            [string]$report.format + "'") -ForegroundColor Red
        return $null
    }
    return $report
}

# -------------------------------------------------------- compare + printing

# Timing metrics the comparison tracks beyond pass% / steps / wall. Each entry
# is the per-task mean key computed by `Get-TaskStatsMap` (and the same key on
# the summary), plus the rounding its delta needs. JSON gets all of them; the
# terminal shows the three that explain a turn and one compact summary block.
$script:CompareTimingMetrics = @(
    @{ key = "model_ms_mean"; digits = 0 },
    @{ key = "tool_ms_mean"; digits = 0 },
    @{ key = "approval_wait_ms_mean"; digits = 0 },
    @{ key = "full_tree_reads_mean"; digits = 1 },
    @{ key = "batch_calls_mean"; digits = 1 }
)

# `new - old`, or `null` when either side is unmeasured: a delta against
# nothing is not a measurement.
function Get-Delta {
    param($Old, $New, [int]$Digits = 0)
    if ($null -eq $Old -or $null -eq $New) { return $null }
    return [math]::Round([double]$New - [double]$Old, $Digits)
}

function Get-CompareBlock {
    param($CurrentSummary, [object[]]$CurrentRuns, $Baseline)

    $baselineRuns = @($Baseline.runs)
    $baselineSummary = $Baseline.summary
    $oldMap = Get-TaskStatsMap -Runs $baselineRuns
    $newMap = Get-TaskStatsMap -Runs $CurrentRuns

    $tasks = @()
    # Keep the current run order (task-set order) instead of Group-Object order.
    $orderedIds = @()
    foreach ($run in $CurrentRuns) {
        $id = [string]$run.task_id
        if ($orderedIds -notcontains $id) { $orderedIds += $id }
    }
    foreach ($taskId in $orderedIds) {
        $new = $newMap[$taskId]
        $old = $oldMap[$taskId]
        $row = [ordered]@{
            task_id = $taskId
            class = $new.class
            old_success_rate = $null
            new_success_rate = $new.success_rate
            delta_success_rate = $null
            old_steps_mean = $null
            new_steps_mean = $new.steps_mean
            delta_steps_mean = $null
            old_wall_ms_mean = $null
            new_wall_ms_mean = $new.wall_ms_mean
            delta_wall_ms_mean = $null
            status = "baseline-missing"
        }
        foreach ($metric in $script:CompareTimingMetrics) {
            $key = [string]$metric.key
            $row["old_" + $key] = $null
            $row["new_" + $key] = $new[$key]
            $row["delta_" + $key] = $null
        }
        if ($null -ne $old) {
            $row.old_success_rate = $old.success_rate
            $row.delta_success_rate = [math]::Round($new.success_rate - $old.success_rate, 3)
            $row.old_steps_mean = $old.steps_mean
            $row.delta_steps_mean = [math]::Round($new.steps_mean - $old.steps_mean, 1)
            $row.old_wall_ms_mean = $old.wall_ms_mean
            $row.delta_wall_ms_mean = [math]::Round($new.wall_ms_mean - $old.wall_ms_mean, 0)
            $row.status = "compared"
            foreach ($metric in $script:CompareTimingMetrics) {
                $key = [string]$metric.key
                $oldValue = $old[$key]
                if ($null -eq $oldValue) { continue }
                $row["old_" + $key] = $oldValue
                $delta = Get-Delta -Old $oldValue -New $row["new_" + $key] -Digits ([int]$metric.digits)
                if ($null -ne $delta) { $row["delta_" + $key] = $delta }
            }
        }
        $tasks += $row
    }

    $dropped = @()
    foreach ($taskId in $oldMap.Keys) {
        if (-not $newMap.ContainsKey($taskId)) {
            $dropped += [ordered]@{
                task_id = $taskId
                class = $oldMap[$taskId].class
                old_success_rate = $oldMap[$taskId].success_rate
                old_steps_mean = $oldMap[$taskId].steps_mean
                old_wall_ms_mean = $oldMap[$taskId].wall_ms_mean
            }
        }
    }

    $block = [ordered]@{
        baseline_path = $script:BaselinePath
        baseline_format = [string]$Baseline.format
        baseline_generated_at = (Format-IsoTime $Baseline.generated_at)
        baseline_mode = [string]$Baseline.mode
        summary = [ordered]@{
            old_success_rate = $baselineSummary.success_rate
            new_success_rate = $CurrentSummary.success_rate
            delta_success_rate = [math]::Round($CurrentSummary.success_rate - $baselineSummary.success_rate, 3)
            old_steps_mean = $baselineSummary.steps_mean
            new_steps_mean = $CurrentSummary.steps_mean
            delta_steps_mean = $null
            old_wall_ms_mean = $baselineSummary.wall_ms_mean
            new_wall_ms_mean = $CurrentSummary.wall_ms_mean
            delta_wall_ms_mean = $null
        }
        tasks = $tasks
        dropped_tasks = $dropped
    }
    if ($null -ne $baselineSummary.steps_mean -and $null -ne $CurrentSummary.steps_mean) {
        $block.summary.delta_steps_mean =
            [math]::Round($CurrentSummary.steps_mean - $baselineSummary.steps_mean, 1)
    }
    if ($null -ne $baselineSummary.wall_ms_mean -and $null -ne $CurrentSummary.wall_ms_mean) {
        $block.summary.delta_wall_ms_mean =
            [math]::Round($CurrentSummary.wall_ms_mean - $baselineSummary.wall_ms_mean, 0)
    }
    # Timing summary deltas. `null` on either side (an older baseline, or a
    # run whose timeline was not measured) keeps the delta `null` too.
    foreach ($metric in $script:CompareTimingMetrics) {
        $key = [string]$metric.key
        $oldValue = Get-FieldValue -Object $baselineSummary -Name $key
        $newValue = Get-FieldValue -Object $CurrentSummary -Name $key
        $block.summary["old_" + $key] = $oldValue
        $block.summary["new_" + $key] = $newValue
        $block.summary["delta_" + $key] =
            (Get-Delta -Old $oldValue -New $newValue -Digits ([int]$metric.digits))
    }
    return $block
}

function Write-CompareTable {
    param($Block)

    Write-Host ""
    Write-Host "== compare vs baseline ==" -ForegroundColor Cyan
    Write-Host ("   baseline: " + $Block.baseline_path)
    Write-Host ("   baseline generated: " + $Block.baseline_generated_at + " (" + $Block.baseline_mode + ")")

    $rows = @()
    foreach ($task in $Block.tasks) {
        $rows += , @(
            $task.task_id,
            $task.class,
            $(if ($null -eq $task.old_success_rate) { "-" } else { Format-Invariant ($task.old_success_rate * 100) "F0" }),
            (Format-Invariant ($task.new_success_rate * 100) "F0"),
            $(if ($null -eq $task.delta_success_rate) { "-" } else { Format-Signed ($task.delta_success_rate * 100) "F0" }),
            $(if ($null -eq $task.old_steps_mean) { "-" } else { Format-Invariant $task.old_steps_mean "F1" }),
            (Format-Invariant $task.new_steps_mean "F1"),
            $(if ($null -eq $task.delta_steps_mean) { "-" } else { Format-Signed $task.delta_steps_mean "F1" }),
            $(if ($null -eq $task.old_wall_ms_mean) { "-" } else { Format-Invariant ($task.old_wall_ms_mean / 1000) "F1" }),
            (Format-Invariant ($task.new_wall_ms_mean / 1000) "F1"),
            $(if ($null -eq $task.delta_wall_ms_mean) { "-" } else { Format-Signed ($task.delta_wall_ms_mean / 1000) "F2" })
        )
    }
    $table = Format-AlignedTable -Headers @(
        "task", "class", "old pass%", "new pass%", "d-pass", "old steps", "new steps",
        "d-steps", "old wall s", "new wall s", "d-wall s"
    ) -Rows $rows -RightAlign @(2, 3, 4, 5, 6, 7, 8, 9, 10)
    foreach ($line in $table) { Write-Host $line }

    if ($Block.dropped_tasks.Count -gt 0) {
        Write-Host ""
        Write-Host "   tasks only in baseline (not measured now):" -ForegroundColor Yellow
        foreach ($dropped in $Block.dropped_tasks) {
            Write-Host ("     " + $dropped.task_id + " (" + $dropped.class + ", pass " +
                (Format-Invariant ($dropped.old_success_rate * 100) "F0") + "%, steps " +
                (Format-Invariant $dropped.old_steps_mean "F1") + ")")
        }
    }

    $summaryRows = @(, @(
            "overall",
            $(if ($null -eq $Block.summary.old_success_rate) { "-" } else { Format-Invariant ($Block.summary.old_success_rate * 100) "F1" }),
            (Format-Invariant ($Block.summary.new_success_rate * 100) "F1"),
            $(if ($null -eq $Block.summary.delta_success_rate) { "-" } else { Format-Signed ($Block.summary.delta_success_rate * 100) "F1" }),
            $(if ($null -eq $Block.summary.old_steps_mean) { "-" } else { Format-Invariant $Block.summary.old_steps_mean "F1" }),
            $(if ($null -eq $Block.summary.new_steps_mean) { "-" } else { Format-Invariant $Block.summary.new_steps_mean "F1" }),
            $(if ($null -eq $Block.summary.delta_steps_mean) { "-" } else { Format-Signed $Block.summary.delta_steps_mean "F1" }),
            $(if ($null -eq $Block.summary.old_wall_ms_mean) { "-" } else { Format-Invariant ($Block.summary.old_wall_ms_mean / 1000) "F1" }),
            $(if ($null -eq $Block.summary.new_wall_ms_mean) { "-" } else { Format-Invariant ($Block.summary.new_wall_ms_mean / 1000) "F1" }),
            $(if ($null -eq $Block.summary.delta_wall_ms_mean) { "-" } else { Format-Signed ($Block.summary.delta_wall_ms_mean / 1000) "F2" })
        ))
    Write-Host ""
    $summaryTable = Format-AlignedTable -Headers @(
        "scope", "old pass%", "new pass%", "d-pass", "old steps", "new steps", "d-steps",
        "old wall s", "new wall s", "d-wall s"
    ) -Rows $summaryRows -RightAlign @(1, 2, 3, 4, 5, 6, 7, 8, 9)
    foreach ($line in $summaryTable) { Write-Host $line }
    Write-Host ("   d-* = new - baseline; negative steps/wall is an improvement, positive pass% is too.") -ForegroundColor DarkGray

    # Per-task timing deltas print only when the baseline actually carried
    # them: a table of nothing but "-" would look like a measurement.
    $timingRows = @()
    $timingSeen = $false
    foreach ($task in $Block.tasks) {
        $oldModel = Get-FieldValue -Object $task -Name "old_model_ms_mean"
        $oldTool = Get-FieldValue -Object $task -Name "old_tool_ms_mean"
        $oldReads = Get-FieldValue -Object $task -Name "old_full_tree_reads_mean"
        if ($null -ne $oldModel -or $null -ne $oldTool -or $null -ne $oldReads) { $timingSeen = $true }
        $timingRows += , @(
            $task.task_id,
            $task.class,
            $(if ($null -eq $oldModel) { "-" } else { Format-Invariant $oldModel "F0" }),
            $(if ($null -eq $task.new_model_ms_mean) { "-" } else { Format-Invariant $task.new_model_ms_mean "F0" }),
            $(if ($null -eq $task.delta_model_ms_mean) { "-" } else { Format-Signed $task.delta_model_ms_mean "F0" }),
            $(if ($null -eq $oldTool) { "-" } else { Format-Invariant $oldTool "F0" }),
            $(if ($null -eq $task.new_tool_ms_mean) { "-" } else { Format-Invariant $task.new_tool_ms_mean "F0" }),
            $(if ($null -eq $task.delta_tool_ms_mean) { "-" } else { Format-Signed $task.delta_tool_ms_mean "F0" }),
            $(if ($null -eq $oldReads) { "-" } else { Format-Invariant $oldReads "F1" }),
            $(if ($null -eq $task.new_full_tree_reads_mean) { "-" } else { Format-Invariant $task.new_full_tree_reads_mean "F1" }),
            $(if ($null -eq $task.delta_full_tree_reads_mean) { "-" } else { Format-Signed $task.delta_full_tree_reads_mean "F1" })
        )
    }
    Write-Host ""
    if ($timingSeen) {
        Write-Host "   timing per task (mean per run):"
        foreach ($line in (Format-AlignedTable -Headers @(
                    "task", "class", "old model ms", "new model ms", "d-model ms",
                    "old tool ms", "new tool ms", "d-tool ms", "old reads", "new reads", "d-reads"
                ) -Rows $timingRows -RightAlign @(2, 3, 4, 5, 6, 7, 8, 9, 10))) {
            Write-Host ("   " + $line)
        }
    }
    else {
        Write-Host "   timing: the baseline carried no timing fields (unmeasured, not zero)." -ForegroundColor DarkGray
    }

    # Every tracked timing metric, including the two the task table leaves out
    # (approval waiting and batch usage), as baseline -> now.
    Write-Host "   timing overall (mean per run, baseline -> now):"
    foreach ($metric in $script:CompareTimingMetrics) {
        $key = [string]$metric.key
        $oldValue = Get-FieldValue -Object $Block.summary -Name ("old_" + $key)
        $newValue = Get-FieldValue -Object $Block.summary -Name ("new_" + $key)
        $delta = Get-FieldValue -Object $Block.summary -Name ("delta_" + $key)
        $line = "     " + $key.PadRight(24) +
            (Format-Invariant $oldValue "F1").PadLeft(10) + " -> " +
            (Format-Invariant $newValue "F1").PadLeft(10) + "   (" +
            (Format-Signed $delta "F1").PadLeft(9) + ")"
        Write-Host $line
    }
}

function Write-RunsTable {
    param([object[]]$Runs)

    $rows = @()
    foreach ($run in $Runs) {
        $errorText = "-"
        if ($null -ne $run.error) { $errorText = [string]$run.error.type }
        $verdictText = switch ($run.verdict) {
            "pass" { "PASS" }
            "partial" { "PARTIAL" }
            default { "FAIL" }
        }
        $rows += , @(
            [string]$run.run_index,
            [string]$run.task_id,
            [string]$run.class,
            (([string]$run.steps) + "/" + [string]$run.step_budget),
            [string]$run.turns,
            [string]$run.tool_calls,
            (Format-Invariant ($run.wall_ms / 1000) "F1"),
            # Timing split: "-" for a value this run never measured.
            $(if ($null -eq $run.model_ms_total) { "-" } else { Format-Invariant ($run.model_ms_total / 1000) "F1" }),
            $(if ($null -eq $run.tool_ms_total) { "-" } else { Format-Invariant ($run.tool_ms_total / 1000) "F1" }),
            $(if ($null -eq $run.full_tree_reads) { "-" } else { [string]$run.full_tree_reads }),
            $(if ($null -eq $run.batch_calls) { "-" } else { [string]$run.batch_calls }),
            [string]([int]$run.tokens.uncached_input + [int]$run.tokens.output),
            $verdictText,
            $errorText
        )
    }

    $table = Format-AlignedTable -Headers @(
        "#", "task", "class", "steps", "turns", "calls", "wall s", "model s", "tool s",
        "reads", "batch", "tokens", "result", "error"
    ) -Rows $rows -RightAlign @(0, 3, 4, 5, 6, 7, 8, 9, 10, 11)
    foreach ($line in $table) { Write-Host $line }
}

function Write-SummaryTables {
    param($Summary)

    Write-Host ""
    Write-Host "== summary ==" -ForegroundColor Cyan
    Write-Host ("   runs=" + $Summary.runs + "  pass=" + $Summary.success + "  partial=" + $Summary.partial +
        "  fail=" + $Summary.fail + "  success_rate=" + (Format-Invariant ($Summary.success_rate * 100) "F1") + "%")
    if ($Summary.steps_mean -ne $null) {
        Write-Host ("   steps mean=" + (Format-Invariant $Summary.steps_mean "F1") + " max=" + $Summary.steps_max +
            "  wall mean=" + (Format-Invariant ($Summary.wall_ms_mean / 1000) "F1") + "s total=" +
            (Format-Invariant ($Summary.wall_ms_total / 1000) "F1") + "s  calls=" + $Summary.tool_calls_total)
    }
    Write-Host ("   tokens: input=" + $Summary.tokens.uncached_input + " cache_read=" + $Summary.tokens.cache_read +
        " cache_write=" + $Summary.tokens.cache_write + " output=" + $Summary.tokens.output +
        " estimated_runs=" + $Summary.tokens.estimated_runs)
    # Where the wall clock went, plus the two counters that say whether the
    # cheap paths are used at all. "-" means not measured, never zero.
    Write-Host ("   timing: model=" + (Format-Invariant $Summary.model_ms_total "F0") +
        "ms tool=" + (Format-Invariant $Summary.tool_ms_total "F0") +
        "ms approval=" + (Format-Invariant $Summary.approval_wait_ms_total "F0") +
        "ms reads=" + (Format-Invariant $Summary.full_tree_reads_total "F0") +
        " polls=" + (Format-Invariant $Summary.light_polls_total "F0") +
        " batch=" + (Format-Invariant $Summary.batch_calls_total "F0") + "/" +
        (Format-Invariant $Summary.batch_expanded_steps_total "F0") +
        " (calls/steps) decisions=" + (Format-Invariant $Summary.decision_calls_total "F0") +
        " hit=" + (Format-Invariant $Summary.decision_hit_rate "F3") +
        " prefill=" + (Format-Invariant $Summary.prefill_ms_total "F0") +
        " decode=" + (Format-Invariant $Summary.decode_ms_total "F0"))

    if ($Summary.errors.Count -gt 0) {
        $errorRows = @()
        foreach ($key in $Summary.errors.Keys) { $errorRows += , @([string]$key, [string]$Summary.errors[$key]) }
        Write-Host ""
        Write-Host "   error types:"
        foreach ($line in (Format-AlignedTable -Headers @("type", "runs") -Rows $errorRows -RightAlign @(1))) {
            Write-Host ("   " + $line)
        }
    }

    if ($null -ne $script:BenchRunsForSummary) {
        $flightModes = @($script:BenchRunsForSummary | ForEach-Object { Get-FieldValue -Object $_ -Name "flight_mode" } | Where-Object { -not [string]::IsNullOrWhiteSpace([string]$_) } | Select-Object -Unique)
        $hitTotal = 0
        $missTotal = 0
        $anyReplay = $false
        foreach ($r in $script:BenchRunsForSummary) {
            $h = Get-FieldValue -Object $r -Name "replay_hit"
            $m = Get-FieldValue -Object $r -Name "replay_miss"
            if ($null -ne $h) { $hitTotal += [int]$h; $anyReplay = $true }
            if ($null -ne $m) { $missTotal += [int]$m; $anyReplay = $true }
        }
        if ($flightModes.Count -gt 0 -or $anyReplay) {
            $v2Parts = @()
            if ($flightModes.Count -gt 0) { $v2Parts += ("flight_mode=" + ($flightModes -join ",")) }
            if ($anyReplay) { $v2Parts += ("replay_hit=" + $hitTotal + " replay_miss=" + $missTotal) }
            Write-Host ("   v2: " + ($v2Parts -join "  "))
        }
    }

    $classRows = @()
    foreach ($name in $Summary.by_class.Keys) {
        $class = $Summary.by_class[$name]
        $classRows += , @(
            $name,
            [string]$class.tasks,
            [string]$class.runs,
            [string]$class.success,
            $(if ($null -eq $class.success_rate) { "-" } else { Format-Invariant ($class.success_rate * 100) "F1" }),
            $(if ($null -eq $class.steps_mean) { "-" } else { Format-Invariant $class.steps_mean "F1" }),
            [string]$class.steps_budget,
            $(if ($null -eq $class.wall_ms_mean) { "-" } else { Format-Invariant ($class.wall_ms_mean / 1000) "F1" })
        )
    }
    Write-Host ""
    Write-Host "   by class:"
    foreach ($line in (Format-AlignedTable -Headers @(
                "class", "tasks", "runs", "pass", "pass%", "steps mean", "steps budget", "wall mean s"
            ) -Rows $classRows -RightAlign @(1, 2, 3, 4, 5, 6, 7))) {
        Write-Host ("   " + $line)
    }
    Write-Host "   Short and long budgets are reported separately by design: one blended score would hide that" -ForegroundColor DarkGray
    Write-Host "   short focused tasks are strong while long multi-application work is weak and expensive." -ForegroundColor DarkGray
}

# ---------------------------------------------------------------------- main

$script:BenchBaseUrl = $BaseUrl
$script:BenchBotId = $BotId
$script:BenchToken = $Token
if (-not $script:BenchToken) { $script:BenchToken = $env:KUMO_BENCH_TOKEN }
if (-not $script:BenchBotId) { $script:BenchBotId = $env:KUMO_BENCH_BOT }
$script:BenchCursor = [int64]0
$script:BaselinePath = $Compare
$script:BenchFlightMode = $null
$script:BenchRunsForSummary = $null

if ($DryRun -and $Live) {
    Write-Host "pass either -DryRun or -Live, not both" -ForegroundColor Red
    exit 2
}
if ($Repeat -lt 1) {
    Write-Host "-Repeat must be at least 1" -ForegroundColor Red
    exit 2
}

$mode = "dry-run"
if ($Live) { $mode = "live" }

if (-not $Tasks) { $Tasks = Join-Path $repoRoot "scripts\computer-use-tasks.json" }
if (-not (Test-Path -LiteralPath $Tasks)) {
    Write-Host ("task set not found: " + $Tasks) -ForegroundColor Red
    exit 2
}

$taskSet = $null
try {
    $rawSet = Read-JsonFile -Path $Tasks
}
catch {
    Write-Host ("task set is not valid JSON: " + $Tasks + " (" + $_.Exception.Message + ")") -ForegroundColor Red
    exit 2
}
$taskSet = Assert-TaskSet -Set $rawSet -Path $Tasks
if ($null -eq $taskSet) { exit 2 }

Write-Host ("computer-use bench: mode=" + $mode + "  tasks=" + ($taskSet.short + $taskSet.long) +
    " (short " + $taskSet.short + " / long " + $taskSet.long + ")  budgets=" +
    $taskSet.step_budget_short + "/" + $taskSet.step_budget_long + "  repeat=" + $Repeat) -ForegroundColor Cyan

if ($ValidateOnly) {
    Write-Host ("task set valid: " + $Tasks) -ForegroundColor Green
    exit 0
}

$baseline = $null
if ($Compare) {
    $baseline = Import-BaselineReport -Path $Compare
    if ($null -eq $baseline) { exit 2 }
}

if (-not $Out) {
    $stamp = (Get-Date).ToString("yyyyMMdd-HHmmss")
    $Out = Join-Path $repoRoot ("target\computer-bench\bench-" + $stamp + ".json")
}

$aborted = $null
$hostInfo = Get-HostInfo
$evidence = [ordered]@{
    live_model_call = $false
    kumod_requested = $false
    kumod_base = $null
    bot_id = $null
    health_status = $null
    computer_session = $null
    success_rule = "task verify criterion (visual), dry run synthesised"
}

$runs = @()
$preflightFailure = $null

if ($Live) {
    $evidence.live_model_call = $true
    $evidence.kumod_requested = $true
    $evidence.kumod_base = $BaseUrl
    $evidence.bot_id = $script:BenchBotId

    # Loopback only: this runner is a local measurement tool, not a remote client.
    $uri = $null
    try { $uri = [System.Uri]$BaseUrl } catch { }
    $loopback = $false
    if ($null -ne $uri) {
        $loopback = @("127.0.0.1", "localhost", "::1", "[::1]").Contains($uri.Host)
    }
    if (-not $loopback) {
        $preflightFailure = [ordered]@{
            stage = "config"
            error = [ordered]@{
                type = "non_loopback_base_url"
                detail = ("live mode only talks to local kumod; got '" + $BaseUrl + "'")
            }
        }
    }

    if ($null -eq $preflightFailure) {
        try {
            $health = Invoke-KumoApi -Method GET -Path "/api/health"
            $evidence.health_status = [string]$health.status
        }
        catch {
            $failure = Get-ApiFailure -ErrorRecord $_
            $preflightFailure = [ordered]@{
                stage = "health"
                error = [ordered]@{
                    type = $(if ($failure.type -eq "auth_failed") { "auth_failed" } else { "kumod_unreachable" })
                    status = $failure.status
                    detail = ("kumod /api/health failed at " + $BaseUrl + ": " + $failure.detail)
                }
            }
        }
    }

    if ($null -eq $preflightFailure -and [string]::IsNullOrWhiteSpace($script:BenchBotId)) {
        $available = @()
        try {
            $bots = @(Invoke-KumoApi -Method GET -Path "/api/bots")
            foreach ($bot in $bots) { $available += [string]$bot.id }
        }
        catch { }
        $detail = "live mode needs a bot id: pass -BotId or set KUMO_BENCH_BOT"
        if ($available.Count -gt 0) { $detail += (" (known bots: " + ($available -join ", ") + ")") }
        $preflightFailure = [ordered]@{
            stage = "bot"
            error = [ordered]@{ type = "bot_not_configured"; detail = $detail }
        }
    }

    if ($null -eq $preflightFailure) {
        try {
            $session = Invoke-KumoApi -Method GET -Path ("/api/bots/" + $script:BenchBotId + "/computer")
            $state = [string]$session.state
            $sessionFlight = Get-FieldValue -Object $session -Name "flight_mode"
            if (-not [string]::IsNullOrWhiteSpace([string]$sessionFlight)) {
                $script:BenchFlightMode = [string]$sessionFlight
            }
            else {
                try {
                    $bots = @(Invoke-KumoApi -Method GET -Path "/api/bots")
                    $matchedBot = $bots | Where-Object { [string]$_.id -eq [string]$script:BenchBotId } | Select-Object -First 1
                    if ($null -ne $matchedBot) {
                        $flightCfg = Get-FieldValue -Object $matchedBot.computer -Name "flight"
                        if ($null -ne $flightCfg) {
                            $isDry = [bool](Get-FieldValue -Object $flightCfg -Name "dry_run")
                            $cfgMode = [string](Get-FieldValue -Object $flightCfg -Name "mode")
                            if ($isDry) { $script:BenchFlightMode = "dry_run" }
                            elseif (-not [string]::IsNullOrWhiteSpace($cfgMode)) { $script:BenchFlightMode = $cfgMode }
                        }
                    }
                }
                catch { }
            }
            $evidence.computer_session = [ordered]@{
                state = $state
                mode = [string]$session.mode
                driver_available = [bool]$session.driver.available
                driver_detail = $session.driver.detail
                holder = $session.holder
            }
            if (-not [string]::IsNullOrWhiteSpace([string]$script:BenchFlightMode)) {
                $evidence.computer_session["flight_mode"] = $script:BenchFlightMode
            }
            if (@("ready", "bot_driving").Contains($state) -eq $false) {
                $preflightFailure = [ordered]@{
                    stage = "computer_session"
                    error = [ordered]@{
                        type = "computer_session_not_ready"
                        detail = ("bot '" + $script:BenchBotId + "' computer session state is '" + $state +
                            "'; start it explicitly (POST /api/bots/" + $script:BenchBotId +
                            "/computer/start) - starting is a user action, the runner never does it")
                    }
                }
            }
            elseif (-not [bool]$session.driver.available) {
                $preflightFailure = [ordered]@{
                    stage = "computer_driver"
                    error = [ordered]@{
                        type = "computer_driver_unavailable"
                        detail = ("session is up but the driver reports unavailable: " +
                            [string]$session.driver.detail)
                    }
                }
            }
        }
        catch {
            $failure = Get-ApiFailure -ErrorRecord $_
            $preflightFailure = [ordered]@{
                stage = "computer_session"
                error = [ordered]@{
                    type = $(if ($failure.type -eq "auth_failed") { "auth_failed" } else { "computer_session_unreadable" })
                    status = $failure.status
                    detail = $failure.detail
                }
            }
        }
    }
}

if ($null -ne $preflightFailure) {
    $evidence.success_rule = "live preflight failed; no task was run"
    $aborted = $preflightFailure
}

# ---------------------------------------------------------------- execute runs

if ($null -eq $aborted) {
    $runIndex = 0
    foreach ($repeatIndex in (1..$Repeat)) {
        foreach ($task in $taskSet.tasks) {
            Write-Host ("==> [" + $runIndex + "] " + $task.id + " (" + $task.class + ", budget " +
                $task.step_budget + ")") -ForegroundColor DarkCyan
            if ($Live) {
                $record = Invoke-LiveRunRecord -Task $task -Repeat $repeatIndex -RunIndex $runIndex
            }
            else {
                $record = Invoke-DryRunRecord -Task $task -Repeat $repeatIndex -RunIndex $runIndex
            }
            $runs += $record
            $runIndex++
        }
    }
}
else {
    Write-Host ""
    Write-Host "live preflight failed - no task was run" -ForegroundColor Red
    Write-Host ("   stage: " + $aborted.stage) -ForegroundColor Red
    Write-Host ("   type:  " + $aborted.error.type) -ForegroundColor Red
    Write-Host ("   " + $aborted.error.detail) -ForegroundColor Red
}

# ------------------------------------------------------------------ assemble

$summary = Get-BenchSummary -Runs $runs -Set $taskSet
if (-not $Live) {
    $evidence.success_rule = "dry-run synthetic: exercises every metric branch, never a model result"
}

$report = [ordered]@{
    format = $ReportFormat
    generated_at = (Get-Date).ToString("yyyy-MM-ddTHH:mm:sszzz")
    mode = $mode
    dry_run = (-not $Live)
    evidence = $evidence
    runner = [ordered]@{
        script = "scripts/computer-use-bench.ps1"
        repeat = $Repeat
        compare_path = $(if ($Compare) { $Compare } else { $null })
        request_timeout_sec = $RequestTimeoutSec
    }
    host = $hostInfo
    source = [ordered]@{
        task_file = $Tasks
        task_format = $taskSet.format
        task_version = $taskSet.version
        short_tasks = $taskSet.short
        long_tasks = $taskSet.long
        step_budget_short = $taskSet.step_budget_short
        step_budget_long = $taskSet.step_budget_long
        wall_budget_ms_short = $taskSet.wall_budget_ms_short
        wall_budget_ms_long = $taskSet.wall_budget_ms_long
    }
    summary = $summary
    runs = $runs
}

if ($null -ne $aborted) {
    $report["aborted"] = $aborted
}

$compareBlock = $null
if ($null -ne $baseline) {
    $compareBlock = Get-CompareBlock -CurrentSummary $summary -CurrentRuns $runs -Baseline $baseline
    $report["compare"] = $compareBlock
}

# Guard the fixed shape before writing: a report that does not parse is worse
# than a run that fails loudly.
if ([string]$report.format -ne $ReportFormat) {
    Write-Host "internal: report format drifted" -ForegroundColor Red
    exit 2
}
if ([int]$report.runs.Count -ne [int]$summary.runs) {
    Write-Host "internal: summary.run count does not match runs[]" -ForegroundColor Red
    exit 2
}

try {
    Write-JsonFile -Path $Out -Value $report
}
catch {
    Write-Host ("report could not be written: " + $Out + " (" + $_.Exception.Message + ")") -ForegroundColor Red
    exit 2
}

# ---------------------------------------------------------------------- output

if (-not $NoPrintJson) {
    Write-Host ""
    Write-Host ("-- report json (" + $Out + ") --") -ForegroundColor DarkGray
    Write-Host (($report | ConvertTo-Json -Depth 12))
}

Write-Host ""
Write-Host "== runs ==" -ForegroundColor Cyan
if ($runs.Count -gt 0) { Write-RunsTable -Runs $runs }
else { Write-Host "   no runs (preflight aborted)" }

$script:BenchRunsForSummary = $runs
Write-SummaryTables -Summary $summary

if ($null -ne $compareBlock) { Write-CompareTable -Block $compareBlock }

Write-Host ""
if (-not $Live) {
    Write-Host "note: dry run - the numbers are synthetic and exercise the metric branches only." -ForegroundColor Yellow
    Write-Host "      they are not, and must never be quoted as, a model capability result." -ForegroundColor Yellow
}
Write-Host ("wrote " + $Out + "  (format " + $ReportFormat + ")") -ForegroundColor Green

if ($null -ne $aborted) {
    if ($aborted.stage -eq "config") { exit 2 }
    exit 3
}
if ($Live -and $summary.fail -gt 0) { exit 1 }
exit 0
