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

# Field read that tolerates a missing key: `$null` is the honest "not
# measured" value, so a report written before a timing field existed must not
# crash the check nor be read as a zero.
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

function Test-Type {
    param($Value, [string]$Expected, [string]$Where)
    switch ($Expected) {
        "string" { if ($null -eq $Value -or -not ($Value -is [string])) { Add-Issue ($Where + ": expected string, got " + $(if ($null -eq $Value) { "null" } else { $Value.GetType().Name })) } }
        "bool" { if (-not ($Value -is [bool])) { Add-Issue ($Where + ": expected bool, got " + $Value.GetType().Name) } }
        "int" { if (-not ($Value -is [int]) -and -not ($Value -is [long])) { Add-Issue ($Where + ": expected integer, got " + $(if ($null -eq $Value) { "null" } else { $Value.GetType().Name })) } }
        "number" { if (-not ($Value -is [int]) -and -not ($Value -is [long]) -and -not ($Value -is [double]) -and -not ($Value -is [decimal])) { Add-Issue ($Where + ": expected number, got " + $(if ($null -eq $Value) { "null" } else { $Value.GetType().Name })) } }
        "array" { if (-not ($Value -is [System.Array])) { Add-Issue ($Where + ": expected array") } }
        "object" { if ($null -eq $Value -or $Value -is [System.Array] -or $Value -is [string] -or $Value -is [int] -or $Value -is [bool]) { Add-Issue ($Where + ": expected object") } }
    }
}

# Nullable scalar: `null` is the honest "not measured" value and stays valid;
# any non-null value must still carry the expected type. This is what keeps an
# unmeasured timing field from being silently replaced by a zero.
function Test-NullableType {
    param($Value, [string]$Expected, [string]$Where)
    if ($null -eq $Value) { return }
    Test-Type -Value $Value -Expected $Expected -Where $Where
}

# The value as a number, or `$null` when it is unmeasured or not a number at
# all (the type check reports that separately; a cast here must never throw).
function Get-NumericValue {
    param($Value)
    if ($null -eq $Value) { return $null }
    if ($Value -is [int] -or $Value -is [long] -or $Value -is [double] -or $Value -is [decimal]) {
        return [double]$Value
    }
    return $null
}

# A nullable measurement that may only sit inside a closed range.
function Test-NullableRange {
    param($Value, [double]$Min, [double]$Max, [string]$Where)
    $number = Get-NumericValue -Value $Value
    if ($null -eq $number) { return }
    if ($number -lt $Min -or $number -gt $Max) {
        Add-Issue ($Where + ": " + $number + " outside " + $Min + ".." + $Max)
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
            "tokens", "error", "note", "manual_verify", "checkpoints", "poll_errors",
            "model_ms_total", "tool_ms_total", "approval_wait_ms_total", "full_tree_reads",
            "light_polls", "batch_calls", "batch_expanded_steps", "decision_calls",
            "decision_hit_rate", "prefill_ms", "decode_ms", "timing_source"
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

    # Timing block: nullable integers/numbers, and the source label must agree
    # with the report mode so a synthetic number can never pass as a live one.
    Test-NullableType -Value $run.model_ms_total -Expected "int" -Where ($where + ".model_ms_total")
    Test-NullableType -Value $run.tool_ms_total -Expected "int" -Where ($where + ".tool_ms_total")
    Test-NullableType -Value $run.approval_wait_ms_total -Expected "int" -Where ($where + ".approval_wait_ms_total")
    Test-NullableType -Value $run.full_tree_reads -Expected "int" -Where ($where + ".full_tree_reads")
    Test-NullableType -Value $run.light_polls -Expected "int" -Where ($where + ".light_polls")
    Test-NullableType -Value $run.batch_calls -Expected "int" -Where ($where + ".batch_calls")
    Test-NullableType -Value $run.batch_expanded_steps -Expected "int" -Where ($where + ".batch_expanded_steps")
    Test-NullableType -Value $run.decision_calls -Expected "int" -Where ($where + ".decision_calls")
    Test-NullableType -Value $run.decision_hit_rate -Expected "number" -Where ($where + ".decision_hit_rate")
    Test-NullableType -Value $run.prefill_ms -Expected "int" -Where ($where + ".prefill_ms")
    Test-NullableType -Value $run.decode_ms -Expected "int" -Where ($where + ".decode_ms")
    Test-NullableRange -Value $run.decision_hit_rate -Min 0 -Max 1 -Where ($where + ".decision_hit_rate")
    if (-not (@("dry_run_synthetic", "live_event_timestamps", "not_measured").Contains([string]$run.timing_source))) {
        Add-Issue ($where + ": timing_source invalid ('" + [string]$run.timing_source + "')")
    }
    if ([bool]$report.dry_run -and [string]$run.timing_source -ne "dry_run_synthetic") {
        Add-Issue ($where + ": a dry run must label its timing as dry_run_synthetic")
    }
    if ((-not [bool]$report.dry_run) -and [string]$run.timing_source -eq "dry_run_synthetic") {
        Add-Issue ($where + ": a live run cannot carry synthetic timing")
    }
    # Negative time is never a measurement, it is a broken one.
    foreach ($field in @("model_ms_total", "tool_ms_total", "approval_wait_ms_total", "prefill_ms", "decode_ms")) {
        $number = Get-NumericValue -Value (Get-FieldValue -Object $run -Name $field)
        if ($null -ne $number -and $number -lt 0) {
            Add-Issue ($where + "." + $field + " is negative")
        }
    }
    foreach ($field in @("full_tree_reads", "light_polls", "batch_calls", "batch_expanded_steps", "decision_calls")) {
        $number = Get-NumericValue -Value (Get-FieldValue -Object $run -Name $field)
        if ($null -ne $number -and $number -lt 0) {
            Add-Issue ($where + "." + $field + " is negative")
        }
    }
}

# --------------------------------------------------------------------- summary
$summary = $report.summary
foreach ($key in @("tasks", "runs", "success", "partial", "fail", "success_rate", "steps_mean",
        "steps_max", "wall_ms_total", "wall_ms_mean", "wall_ms_max", "tool_calls_total",
        "model_ms_total", "tool_ms_total", "approval_wait_ms_total", "full_tree_reads_total",
        "light_polls_total", "batch_calls_total", "batch_expanded_steps_total",
        "decision_calls_total", "decision_hit_rate", "prefill_ms_total", "decode_ms_total",
        "model_ms_mean", "tool_ms_mean", "approval_wait_ms_mean", "full_tree_reads_mean",
        "batch_calls_mean",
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

# Timing totals/means: `null` is valid and expected when nothing was measured;
# a non-null value must still be the right shape.
foreach ($key in @("model_ms_total", "tool_ms_total", "approval_wait_ms_total",
        "full_tree_reads_total", "light_polls_total", "batch_calls_total",
        "batch_expanded_steps_total", "decision_calls_total", "prefill_ms_total", "decode_ms_total")) {
    Test-NullableType -Value (Get-FieldValue -Object $summary -Name $key) -Expected "int" -Where ("summary." + $key)
}
foreach ($key in @("model_ms_mean", "tool_ms_mean", "approval_wait_ms_mean", "full_tree_reads_mean", "batch_calls_mean")) {
    Test-NullableType -Value (Get-FieldValue -Object $summary -Name $key) -Expected "number" -Where ("summary." + $key)
}
Test-NullableType -Value (Get-FieldValue -Object $summary -Name "decision_hit_rate") -Expected "number" -Where "summary.decision_hit_rate"
Test-NullableRange -Value (Get-FieldValue -Object $summary -Name "decision_hit_rate") -Min 0 -Max 1 -Where "summary.decision_hit_rate"

# The summary must agree with its runs: a total that includes a run the report
# shows as unmeasured would be a claim the runs themselves deny.
foreach ($field in @("model_ms_total:model_ms_total", "tool_ms_total:tool_ms_total",
        "approval_wait_ms_total:approval_wait_ms_total", "full_tree_reads_total:full_tree_reads",
        "light_polls_total:light_polls", "batch_calls_total:batch_calls",
        "batch_expanded_steps_total:batch_expanded_steps", "decision_calls_total:decision_calls")) {
    $summaryField = $field.Split(":")[0]
    $runField = $field.Split(":")[1]
    $total = Get-NumericValue -Value (Get-FieldValue -Object $summary -Name $summaryField)
    $measured = 0
    $unmeasured = 0
    foreach ($run in $runs) {
        $runValue = Get-NumericValue -Value (Get-FieldValue -Object $run -Name $runField)
        if ($null -eq $runValue) { $unmeasured++ } else { $measured += $runValue }
    }
    if ($runs.Count -gt 0) {
        if ($null -eq $total -and $unmeasured -eq 0) {
            Add-Issue ("summary." + $summaryField + " is null but every run measured " + $runField)
        }
        if ($null -ne $total) {
            if ($unmeasured -gt 0) {
                Add-Issue ("summary." + $summaryField + " is measured but " + $unmeasured + " run(s) did not measure " + $runField + " (partial sum)")
            }
            elseif ([int]$total -ne [int][math]::Round($measured, 0)) {
                Add-Issue ("summary." + $summaryField + " " + $total + " != sum of runs " + [int][math]::Round($measured, 0))
            }
        }
    }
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
            "new_steps_mean", "delta_steps_mean", "old_wall_ms_mean", "new_wall_ms_mean", "delta_wall_ms_mean",
            "old_model_ms_mean", "new_model_ms_mean", "delta_model_ms_mean",
            "old_tool_ms_mean", "new_tool_ms_mean", "delta_tool_ms_mean",
            "old_approval_wait_ms_mean", "new_approval_wait_ms_mean", "delta_approval_wait_ms_mean",
            "old_full_tree_reads_mean", "new_full_tree_reads_mean", "delta_full_tree_reads_mean",
            "old_batch_calls_mean", "new_batch_calls_mean", "delta_batch_calls_mean")) {
        Test-Key -Object $compare.summary -Name $key -Where "compare.summary" | Out-Null
    }
    Test-Type -Value $compare.tasks -Expected "array" -Where "compare.tasks"
    foreach ($row in @($compare.tasks)) {
        foreach ($key in @("task_id", "class", "old_success_rate", "new_success_rate", "delta_success_rate",
                "old_steps_mean", "new_steps_mean", "delta_steps_mean", "old_wall_ms_mean",
                "new_wall_ms_mean", "delta_wall_ms_mean",
                "old_model_ms_mean", "new_model_ms_mean", "delta_model_ms_mean",
                "old_tool_ms_mean", "new_tool_ms_mean", "delta_tool_ms_mean",
                "old_approval_wait_ms_mean", "new_approval_wait_ms_mean", "delta_approval_wait_ms_mean",
                "old_full_tree_reads_mean", "new_full_tree_reads_mean", "delta_full_tree_reads_mean",
                "old_batch_calls_mean", "new_batch_calls_mean", "delta_batch_calls_mean",
                "status")) {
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
