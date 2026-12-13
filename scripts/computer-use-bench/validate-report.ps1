<#
.SYNOPSIS
    Shape check for a kumo-computer-bench/v1 report.

.DESCRIPTION
    Validates the fixed report shape written by scripts/computer-use-bench.ps1
    against scripts/computer-use-bench/report.schema.json: required keys, value
    types, cross-field consistency (runs[] vs summary, class budgets, verdict
    counts) and, when -Tasks is given, that every run names a task from the
    task set and that the class inventories match.

    No JSON-Schema engine is needed on purpose: this must run on Windows
    PowerShell 5.1 and pwsh with nothing installed.

.PARAMETER Path
    Report JSON to validate.

.PARAMETER Tasks
    Optional task set. Enables id coverage and task-count checks.

.EXAMPLE
    pwsh -File scripts/computer-use-bench/validate-report.ps1 -Path target/computer-bench/bench-20261213-200000.json

.EXAMPLE
    pwsh -File scripts/computer-use-bench/validate-report.ps1 -Path $r -Tasks scripts/computer-use-tasks.json

.NOTES
    Exit codes: 0 valid, 1 invalid, 2 unreadable input.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string]$Path,
    [string]$Tasks
)

$ErrorActionPreference = "Stop"
try { [Console]::OutputEncoding = [System.Text.Encoding]::UTF8 } catch { }

$ReportFormat = "kumo-computer-bench/v1"
$TaskFormat = "kumo-computer-tasks/v1"
$ClassBudgets = @{ short = 15; long = 50 }
$issues = New-Object System.Collections.Generic.List[string]

function Add-Issue {
    param([string]$Text)
    $issues.Add($Text)
}

function Read-Json {
    param([string]$File)
    $text = [System.IO.File]::ReadAllText($File, [System.Text.Encoding]::UTF8)
    return ($text | ConvertFrom-Json)
}

function Test-Key {
    param($Object, [string]$Name, [string]$Where)
    if ($null -eq $Object) { Add-Issue ($Where + ": object is null"); return $false }
    if ($Object.PSObject.Properties.Name -notcontains $Name) {
        Add-Issue ($Where + ": missing key '" + $Name + "'")
        return $false
    }
    return $true
}

function Test-Type {
    param($Value, [string]$Expected, [string]$Where)
    switch ($Expected) {
        "string" { if ($null -eq $Value -or -not ($Value -is [string])) { Add-Issue ($Where + ": expected string, got " + $(if ($null -eq $Value) { "null" } else { $Value.GetType().Name })) } }
        "bool" { if (-not ($Value -is [bool])) { Add-Issue ($Where + ": expected bool, got " + $Value.GetType().Name) } }
        "int" { if (-not ($Value -is [int]) -and -not ($Value -is [long])) { Add-Issue ($Where + ": expected integer, got " + $Value.GetType().Name) } }
        "number" { if (-not ($Value -is [int]) -and -not ($Value -is [long]) -and -not ($Value -is [double]) -and -not ($Value -is [decimal])) { Add-Issue ($Where + ": expected number, got " + $Value.GetType().Name) } }
        "array" { if (-not ($Value -is [System.Array])) { Add-Issue ($Where + ": expected array") } }
        "object" { if ($null -eq $Value -or $Value -is [System.Array] -or $Value -is [string] -or $Value -is [int] -or $Value -is [bool]) { Add-Issue ($Where + ": expected object") } }
    }
}

if (-not (Test-Path -LiteralPath $Path)) {
    Write-Host ("report not found: " + $Path) -ForegroundColor Red
    exit 2
}

try {
    $report = Read-Json -File $Path
}
catch {
    Write-Host ("report is not valid JSON: " + $Path + " (" + $_.Exception.Message + ")") -ForegroundColor Red
    exit 2
}

# ------------------------------------------------------------------ top level
foreach ($key in @("format", "generated_at", "mode", "dry_run", "evidence", "runner", "host", "source", "summary", "runs")) {
    Test-Key -Object $report -Name $key -Where "report" | Out-Null
}
if ([string]$report.format -ne $ReportFormat) {
    Add-Issue ("format must be " + $ReportFormat + " (found '" + [string]$report.format + "')")
}
if (@("dry-run", "live").Contains([string]$report.mode) -eq $false) {
    Add-Issue ("mode must be dry-run or live (found '" + [string]$report.mode + "')")
}
if (-not ($report.dry_run -is [bool])) { Add-Issue "dry_run must be bool" }
if ([bool]$report.dry_run -ne ([string]$report.mode -eq "dry-run")) {
    Add-Issue "dry_run must agree with mode"
}
if ([string]::IsNullOrWhiteSpace([string]$report.generated_at)) { Add-Issue "generated_at is empty" }

# -------------------------------------------------------------------- evidence
$evidence = $report.evidence
foreach ($key in @("live_model_call", "kumod_requested", "kumod_base", "bot_id", "health_status", "computer_session", "success_rule")) {
    Test-Key -Object $evidence -Name $key -Where "evidence" | Out-Null
}
if ($evidence.live_model_call -is [bool] -and $evidence.live_model_call -and [string]$report.mode -ne "live") {
    Add-Issue "evidence.live_model_call is true but mode is not live"
}

# ------------------------------------------------------------------------ host
$hostInfo = $report.host
foreach ($key in @("hostname", "user", "os", "powershell", "powershell_edition", "cwd", "monitor", "git")) {
    Test-Key -Object $hostInfo -Name $key -Where "host" | Out-Null
}
foreach ($key in @("count", "source", "screens")) {
    Test-Key -Object $hostInfo.monitor -Name $key -Where "host.monitor" | Out-Null
}
Test-Type -Value $hostInfo.monitor.screens -Expected "array" -Where "host.monitor.screens"
foreach ($screen in @($hostInfo.monitor.screens)) {
    foreach ($key in @("device", "bounds", "primary")) {
        Test-Key -Object $screen -Name $key -Where "host.monitor.screens[]" | Out-Null
    }
}
foreach ($key in @("head", "branch", "dirty")) {
    Test-Key -Object $hostInfo.git -Name $key -Where "host.git" | Out-Null
}

# ---------------------------------------------------------------------- source
$source = $report.source
foreach ($key in @("task_file", "task_format", "short_tasks", "long_tasks", "step_budget_short", "step_budget_long", "wall_budget_ms_short", "wall_budget_ms_long")) {
    Test-Key -Object $source -Name $key -Where "source" | Out-Null
}
if ([string]$source.task_format -ne $TaskFormat) {
    Add-Issue ("source.task_format must be " + $TaskFormat)
}
if ([int]$source.short_tasks -lt 8) { Add-Issue ("source.short_tasks must be >= 8 (found " + [int]$source.short_tasks + ")") }
if ([int]$source.long_tasks -lt 4) { Add-Issue ("source.long_tasks must be >= 4 (found " + [int]$source.long_tasks + ")") }
if ([int]$source.step_budget_short -ne 15) { Add-Issue "source.step_budget_short must be 15" }
if ([int]$source.step_budget_long -ne 50) { Add-Issue "source.step_budget_long must be 50" }

# ------------------------------------------------------------------------ runs
Test-Type -Value $report.runs -Expected "array" -Where "runs"
$runs = @($report.runs)
foreach ($run in $runs) {
    if ($null -eq $run) { Add-Issue "runs[] contains null"; continue }
    $where = "runs[" + [string]$run.run_index + "] (" + [string]$run.task_id + ")"
    foreach ($key in @(
            "task_id", "title", "class", "repeat", "run_index", "seed", "step_budget", "wall_budget_ms",
            "success", "verdict", "success_source", "steps", "tool_calls", "turns", "wall_ms",
            "tokens", "error", "note", "manual_verify", "checkpoints", "poll_errors"
        )) {
        Test-Key -Object $run -Name $key -Where $where | Out-Null
    }
    if ([string]::IsNullOrWhiteSpace([string]$run.task_id)) { Add-Issue ($where + ": task_id is empty") }
    if (@("short", "long").Contains([string]$run.class) -eq $false) { Add-Issue ($where + ": class invalid") }
    if ([int]$run.step_budget -ne $ClassBudgets[[string]$run.class]) {
        Add-Issue ($where + ": step_budget " + [int]$run.step_budget + " does not match class budget")
    }
    if (-not ($run.success -is [bool])) { Add-Issue ($where + ": success must be bool") }
    if (@("pass", "partial", "fail").Contains([string]$run.verdict) -eq $false) {
        Add-Issue ($where + ": verdict invalid ('" + [string]$run.verdict + "')")
    }
    if ([bool]$run.success -and [string]$run.verdict -ne "pass") {
        Add-Issue ($where + ": success true but verdict is not pass")
    }
    if ([int]$run.steps -lt 0 -or [int]$run.wall_ms -lt 0) { Add-Issue ($where + ": negative steps/wall_ms") }
    if ([int]$run.steps -gt [int]$run.step_budget -and $null -eq $run.error) {
        Add-Issue ($where + ": steps exceed the budget without a recorded error")
    }
    if ([string]$run.verdict -eq "fail" -and $null -eq $run.error) {
        Add-Issue ($where + ": verdict fail without an error type")
    }
    if ($null -ne $run.error) {
        if ([string]::IsNullOrWhiteSpace([string]$run.error.type)) { Add-Issue ($where + ": error.type is empty") }
    }
    if ([string]::IsNullOrWhiteSpace([string]$run.manual_verify)) {
        Add-Issue ($where + ": manual_verify is empty (the visual criterion must survive into the report)")
    }
    Test-Type -Value $run.checkpoints -Expected "array" -Where ($where + ".checkpoints")
    if ($run.tokens.PSObject.Properties.Name -notcontains "uncached_input") {
        Add-Issue ($where + ".tokens: missing uncached_input")
    }
    if ($run.tokens.PSObject.Properties.Name -notcontains "estimated") {
        Add-Issue ($where + ".tokens: missing estimated")
    }
}

# --------------------------------------------------------------------- summary
$summary = $report.summary
foreach ($key in @("tasks", "runs", "success", "partial", "fail", "success_rate", "steps_mean",
        "steps_max", "wall_ms_total", "wall_ms_mean", "wall_ms_max", "tool_calls_total",
        "tokens", "errors", "by_class")) {
    Test-Key -Object $summary -Name $key -Where "summary" | Out-Null
}
if ([int]$summary.runs -ne $runs.Count) {
    Add-Issue ("summary.runs " + [int]$summary.runs + " != runs[] count " + $runs.Count)
}
$successCount = @($runs | Where-Object { $_.success }).Count
if ([int]$summary.success -ne $successCount) {
    Add-Issue ("summary.success " + [int]$summary.success + " != counted " + $successCount)
}
foreach ($name in @("short", "long")) {
    Test-Key -Object $summary.by_class -Name $name -Where "summary.by_class" | Out-Null
    $classSummary = $summary.by_class.$name
    foreach ($key in @("tasks", "runs", "success", "success_rate", "steps_mean", "steps_budget",
            "wall_ms_mean", "wall_ms_budget")) {
        Test-Key -Object $classSummary -Name $key -Where ("summary.by_class." + $name) | Out-Null
    }
    $classRuns = @($runs | Where-Object { $_.class -eq $name })
    if ([int]$classSummary.runs -ne $classRuns.Count) {
        Add-Issue ("summary.by_class." + $name + ".runs does not match runs[]")
    }
    if ([int]$classSummary.steps_budget -ne $ClassBudgets[$name]) {
        Add-Issue ("summary.by_class." + $name + ".steps_budget must be " + $ClassBudgets[$name])
    }
}
foreach ($key in @("uncached_input", "cache_read", "cache_write", "output", "estimated_runs")) {
    Test-Key -Object $summary.tokens -Name $key -Where "summary.tokens" | Out-Null
}

# --------------------------------------------------------------------- compare
if ($report.PSObject.Properties.Name -contains "compare") {
    $compare = $report.compare
    foreach ($key in @("baseline_path", "baseline_format", "baseline_generated_at", "baseline_mode", "summary", "tasks", "dropped_tasks")) {
        Test-Key -Object $compare -Name $key -Where "compare" | Out-Null
    }
    if ([string]$compare.baseline_format -ne $ReportFormat) {
        Add-Issue "compare.baseline_format must be " + $ReportFormat
    }
    foreach ($key in @("old_success_rate", "new_success_rate", "delta_success_rate", "old_steps_mean",
            "new_steps_mean", "delta_steps_mean", "old_wall_ms_mean", "new_wall_ms_mean", "delta_wall_ms_mean")) {
        Test-Key -Object $compare.summary -Name $key -Where "compare.summary" | Out-Null
    }
    Test-Type -Value $compare.tasks -Expected "array" -Where "compare.tasks"
    foreach ($row in @($compare.tasks)) {
        foreach ($key in @("task_id", "class", "old_success_rate", "new_success_rate", "delta_success_rate",
                "old_steps_mean", "new_steps_mean", "delta_steps_mean", "old_wall_ms_mean",
                "new_wall_ms_mean", "delta_wall_ms_mean", "status")) {
            Test-Key -Object $row -Name $key -Where "compare.tasks[]" | Out-Null
        }
    }
}

# --------------------------------------------------------------------- aborted
if ($report.PSObject.Properties.Name -contains "aborted") {
    $aborted = $report.aborted
    foreach ($key in @("stage", "error")) {
        Test-Key -Object $aborted -Name $key -Where "aborted" | Out-Null
    }
    if (@("config", "health", "bot", "computer_session", "computer_driver").Contains([string]$aborted.stage) -eq $false) {
        Add-Issue ("aborted.stage invalid ('" + [string]$aborted.stage + "')")
    }
    if ([string]::IsNullOrWhiteSpace([string]$aborted.error.type)) {
        Add-Issue "aborted.error.type is empty"
    }
    if ([string]::IsNullOrWhiteSpace([string]$aborted.error.detail)) {
        Add-Issue "aborted.error.detail is empty (an abort must say why)"
    }
    if ($runs.Count -gt 0) {
        Add-Issue "aborted report still carries runs; an abort must not fabricate results"
    }
}

# ------------------------------------------------------------------ task coverage
if ($Tasks -and $runs.Count -gt 0) {
    if (-not (Test-Path -LiteralPath $Tasks)) {
        Add-Issue ("task set not found: " + $Tasks)
    }
    else {
        $taskSet = Read-Json -File $Tasks
        if ([string]$taskSet.format -ne $TaskFormat) {
            Add-Issue ("task set format is not " + $TaskFormat)
        }
        $setIds = @($taskSet.tasks | ForEach-Object { [string]$_.id })
        $runIds = @($runs | ForEach-Object { [string]$_.task_id })
        foreach ($id in ($runIds | Sort-Object -Unique)) {
            if ($setIds -notcontains $id) { Add-Issue ("run task id '" + $id + "' is not in the task set") }
        }
        # Every task must appear at least once: a report that silently skipped
        # a task would look better than it is.
        if ($summary.runs -ge $setIds.Count) {
            foreach ($id in $setIds) {
                if ($runIds -notcontains $id) { Add-Issue ("task '" + $id + "' has no run in this report") }
            }
        }
    }
}

# ------------------------------------------------------------------------ verdict
if ($issues.Count -gt 0) {
    Write-Host ("invalid report: " + $Path) -ForegroundColor Red
    foreach ($issue in $issues) { Write-Host ("  - " + $issue) -ForegroundColor Red }
    exit 1
}

Write-Host ("report valid: " + $Path) -ForegroundColor Green
Write-Host ("  format=" + [string]$report.format + " mode=" + [string]$report.mode + " runs=" +
    $runs.Count + " (short " + [int]$summary.by_class.short.runs + " / long " +
    [int]$summary.by_class.long.runs + ")  pass=" + [int]$summary.success +
    "  compare=" + $(if ($report.PSObject.Properties.Name -contains "compare") { "yes" } else { "no" }))
exit 0
