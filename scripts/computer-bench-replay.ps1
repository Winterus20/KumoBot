<#
.SYNOPSIS
Replays Six Clocks JSONL logs into aligned tables or structured JSON, with optional baseline comparison.
.DESCRIPTION
Reads SixClocksEntry JSONL records from a file or directory (clocks-*.jsonl, fallback *.jsonl),
computes count, median, and p95 strictly over non-null values for each of the 8 clocks,
groups counts by driver_wiring, outcome, and flight_mode, and optionally compares against a baseline path.
Null or missing timing fields are never coerced to 0.
Requires Windows PowerShell 5.1+; this file is saved as UTF-8 with BOM.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$Path,
    [string]$Compare,
    [switch]$Json
)

$ErrorActionPreference = 'Stop'
$script:Utf8NoBom = New-Object System.Text.UTF8Encoding $false
$script:ClockNames = @(
    'observe_ms',
    'transport_ms',
    'infer_ms',
    'dispatch_ms',
    'settle_ms',
    'feedback_ms',
    'approval_ms',
    'total_ms'
)

function Get-OptionalProp {
    param(
        [Parameter(Mandatory = $true)]$Obj,
        [Parameter(Mandatory = $true)][string]$Name
    )
    if ($null -eq $Obj) { return $null }
    $prop = $Obj.PSObject.Properties[$Name]
    if ($null -eq $prop) { return $null }
    return $prop.Value
}

function Read-SixClocksEntries {
    param([Parameter(Mandatory = $true)][string]$TargetPath)

    if (-not (Test-Path -LiteralPath $TargetPath)) {
        throw "Six Clocks path does not exist: $TargetPath"
    }

    $item = Get-Item -LiteralPath $TargetPath
    $files = @()
    if ($item.PSIsContainer) {
        $files = @(Get-ChildItem -LiteralPath $item.FullName -File -Filter 'clocks-*.jsonl' | Sort-Object Name)
        if ($files.Count -eq 0) {
            $files = @(Get-ChildItem -LiteralPath $item.FullName -File -Filter '*.jsonl' | Sort-Object Name)
        }
    } else {
        $files = @($item)
    }

    $entries = New-Object System.Collections.Generic.List[object]
    foreach ($file in $files) {
        $lines = [System.IO.File]::ReadAllLines($file.FullName, $script:Utf8NoBom)
        foreach ($line in $lines) {
            if ([string]::IsNullOrWhiteSpace($line)) { continue }
            $parsed = $line | ConvertFrom-Json
            if ($null -ne $parsed) {
                $entries.Add($parsed)
            }
        }
    }
    return ,$entries.ToArray()
}

function Get-ClockStats {
    param([double[]]$Values)

    $n = $Values.Count
    if ($n -eq 0) {
        return [ordered]@{
            count  = 0
            median = $null
            p95    = $null
        }
    }

    $sorted = @($Values | Sort-Object)
    if (($n % 2) -eq 1) {
        $median = [double]$sorted[[int][Math]::Floor($n / 2)]
    } else {
        $hi = [int]($n / 2)
        $median = ([double]$sorted[$hi - 1] + [double]$sorted[$hi]) / 2.0
    }

    $p95Idx = [int][Math]::Ceiling(0.95 * $n) - 1
    if ($p95Idx -lt 0) { $p95Idx = 0 }
    if ($p95Idx -ge $n) { $p95Idx = $n - 1 }
    $p95 = [double]$sorted[$p95Idx]

    return [ordered]@{
        count  = $n
        median = [Math]::Round($median, 2)
        p95    = [Math]::Round($p95, 2)
    }
}

function Measure-SixClocks {
    param([object[]]$Entries)

    $clocks = [ordered]@{}
    foreach ($clockName in $script:ClockNames) {
        $vals = New-Object System.Collections.Generic.List[double]
        foreach ($entry in $Entries) {
            $raw = Get-OptionalProp -Obj $entry -Name $clockName
            if ($null -ne $raw) {
                $vals.Add([double]$raw)
            }
        }
        $clocks[$clockName] = Get-ClockStats -Values $vals.ToArray()
    }

    $wiringMap = @{}
    $outcomeMap = @{}
    $flightModeMap = @{}
    foreach ($entry in $Entries) {
        $w = Get-OptionalProp -Obj $entry -Name 'driver_wiring'
        $wKey = if ([string]::IsNullOrWhiteSpace([string]$w)) { '(none)' } else { [string]$w }
        if (-not $wiringMap.ContainsKey($wKey)) { $wiringMap[$wKey] = 0 }
        $wiringMap[$wKey]++

        $o = Get-OptionalProp -Obj $entry -Name 'outcome'
        $oKey = if ([string]::IsNullOrWhiteSpace([string]$o)) { '(none)' } else { [string]$o }
        if (-not $outcomeMap.ContainsKey($oKey)) { $outcomeMap[$oKey] = 0 }
        $outcomeMap[$oKey]++

        $f = Get-OptionalProp -Obj $entry -Name 'flight_mode'
        $fKey = if ([string]::IsNullOrWhiteSpace([string]$f)) { '(none)' } else { [string]$f }
        if (-not $flightModeMap.ContainsKey($fKey)) { $flightModeMap[$fKey] = 0 }
        $flightModeMap[$fKey]++
    }

    $byWiring = [ordered]@{}
    foreach ($k in ($wiringMap.Keys | Sort-Object)) {
        $byWiring[$k] = $wiringMap[$k]
    }

    $byOutcome = [ordered]@{}
    foreach ($k in ($outcomeMap.Keys | Sort-Object)) {
        $byOutcome[$k] = $outcomeMap[$k]
    }

    $byFlightMode = [ordered]@{}
    foreach ($k in ($flightModeMap.Keys | Sort-Object)) {
        $byFlightMode[$k] = $flightModeMap[$k]
    }

    return [ordered]@{
        count          = $Entries.Count
        clocks         = $clocks
        by_wiring      = $byWiring
        by_outcome     = $byOutcome
        by_flight_mode = $byFlightMode
    }
}

function Format-MetricCell {
    param($Value)
    if ($null -eq $Value) { return '-' }
    return ([string]$Value)
}

function Format-SignedDelta {
    param($Value, [string]$Suffix)
    if ($null -eq $Value) { return '-' }
    $num = [double]$Value
    $prefix = if ($num -gt 0) { '+' } else { '' }
    return "$prefix$num$Suffix"
}

$entries = Read-SixClocksEntries -TargetPath $Path
$summary = Measure-SixClocks -Entries $entries

$compareResult = $null
if (-not [string]::IsNullOrWhiteSpace($Compare)) {
    $baselineEntries = Read-SixClocksEntries -TargetPath $Compare
    $baselineSummary = Measure-SixClocks -Entries $baselineEntries

    $compareClocks = [ordered]@{}
    foreach ($clockName in $script:ClockNames) {
        $baseMed = $baselineSummary.clocks[$clockName].median
        $candMed = $summary.clocks[$clockName].median
        $deltaMs = $null
        $deltaPct = $null

        if (($null -ne $baseMed) -and ($null -ne $candMed)) {
            $deltaMs = [Math]::Round(([double]$candMed - [double]$baseMed), 2)
            if ([double]$baseMed -gt 0) {
                $deltaPct = [Math]::Round(((([double]$candMed - [double]$baseMed) / [double]$baseMed) * 100.0), 2)
            }
        }

        $compareClocks[$clockName] = [ordered]@{
            baseline_median  = $baseMed
            candidate_median = $candMed
            delta_ms         = $deltaMs
            delta_pct        = $deltaPct
        }
    }

    $compareResult = [ordered]@{
        baseline_path  = $Compare
        baseline_count = $baselineSummary.count
        clocks         = $compareClocks
    }
}

$outputObj = [ordered]@{
    path           = $Path
    count          = $summary.count
    clocks         = $summary.clocks
    by_wiring      = $summary.by_wiring
    by_outcome     = $summary.by_outcome
    by_flight_mode = $summary.by_flight_mode
    compare        = $compareResult
}

if ($Json) {
    $outputObj | ConvertTo-Json -Depth 8
    exit 0
}

Write-Output ("Six Clocks Replay: {0} ({1} actions)" -f $Path, $summary.count)
Write-Output ""

Write-Output "Per-Action Timings (ms):"
$actionFmt = "{0,-14} {1,-16} {2,-15} {3,-11} {4,6} {5,6} {6,6} {7,6} {8,6} {9,6} {10,6} {11,6}"
Write-Output ($actionFmt -f 'action_id', 'tool_name', 'driver_wiring', 'outcome', 'obs', 'xpt', 'inf', 'dsp', 'stl', 'fbk', 'apr', 'tot')
Write-Output ('-' * 116)
foreach ($entry in $entries) {
    $aid = [string](Get-OptionalProp -Obj $entry -Name 'action_id')
    if ($aid.Length -gt 14) { $aid = $aid.Substring(0, 14) }
    $tool = [string](Get-OptionalProp -Obj $entry -Name 'tool_name')
    if ($tool.Length -gt 16) { $tool = $tool.Substring(0, 16) }
    $wiring = [string](Get-OptionalProp -Obj $entry -Name 'driver_wiring')
    if ($wiring.Length -gt 15) { $wiring = $wiring.Substring(0, 15) }
    $outcome = [string](Get-OptionalProp -Obj $entry -Name 'outcome')
    if ($outcome.Length -gt 11) { $outcome = $outcome.Substring(0, 11) }

    Write-Output ($actionFmt -f `
        $aid, $tool, $wiring, $outcome, `
        (Format-MetricCell (Get-OptionalProp -Obj $entry -Name 'observe_ms')), `
        (Format-MetricCell (Get-OptionalProp -Obj $entry -Name 'transport_ms')), `
        (Format-MetricCell (Get-OptionalProp -Obj $entry -Name 'infer_ms')), `
        (Format-MetricCell (Get-OptionalProp -Obj $entry -Name 'dispatch_ms')), `
        (Format-MetricCell (Get-OptionalProp -Obj $entry -Name 'settle_ms')), `
        (Format-MetricCell (Get-OptionalProp -Obj $entry -Name 'feedback_ms')), `
        (Format-MetricCell (Get-OptionalProp -Obj $entry -Name 'approval_ms')), `
        (Format-MetricCell (Get-OptionalProp -Obj $entry -Name 'total_ms')))
}

Write-Output ""
Write-Output "Aggregate Clocks (ms):"
$aggFmt = "{0,-15} {1,6} {2,10} {3,10}"
Write-Output ($aggFmt -f 'clock', 'count', 'median_ms', 'p95_ms')
Write-Output ('-' * 44)
foreach ($clockName in $script:ClockNames) {
    $st = $summary.clocks[$clockName]
    Write-Output ($aggFmt -f $clockName, $st.count, (Format-MetricCell $st.median), (Format-MetricCell $st.p95))
}

Write-Output ""
Write-Output "Counts by driver_wiring:"
foreach ($k in $summary.by_wiring.Keys) {
    Write-Output ("  {0,-20} {1}" -f $k, $summary.by_wiring[$k])
}

Write-Output ""
Write-Output "Counts by outcome:"
foreach ($k in $summary.by_outcome.Keys) {
    Write-Output ("  {0,-20} {1}" -f $k, $summary.by_outcome[$k])
}

Write-Output ""
Write-Output "Counts by flight_mode:"
foreach ($k in $summary.by_flight_mode.Keys) {
    Write-Output ("  {0,-20} {1}" -f $k, $summary.by_flight_mode[$k])
}

if ($null -ne $compareResult) {
    Write-Output ""
    Write-Output ("Compare vs Baseline: {0} ({1} actions)" -f $Compare, $compareResult.baseline_count)
    $cmpFmt = "{0,-15} {1,11} {2,12} {3,10} {4,10}"
    Write-Output ($cmpFmt -f 'clock', 'baseline_ms', 'candidate_ms', 'delta_ms', 'delta_pct')
    Write-Output ('-' * 62)
    foreach ($clockName in $script:ClockNames) {
        $c = $compareResult.clocks[$clockName]
        Write-Output ($cmpFmt -f `
            $clockName, `
            (Format-MetricCell $c.baseline_median), `
            (Format-MetricCell $c.candidate_median), `
            (Format-SignedDelta -Value $c.delta_ms -Suffix 'ms'), `
            (Format-SignedDelta -Value $c.delta_pct -Suffix '%'))
    }
}
