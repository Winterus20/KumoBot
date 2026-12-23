<#
.SYNOPSIS
Deterministic fixture test for scripts/computer-bench-replay.ps1.
.DESCRIPTION
Creates temporary baseline and candidate Six Clocks JSONL fixtures with numeric values,
null clocks (infer_ms, feedback_ms), both in_process and named_pipe_rpc wirings, and
multiple outcomes (confirmed, unverified). Verifies table mode, -Json mode, and
-Compare ... -Json mode, then cleans up temp files.
Requires Windows PowerShell 5.1+; this file is saved as UTF-8 with BOM.
#>
$ErrorActionPreference = 'Stop'

$scriptsDir = Split-Path $PSScriptRoot -Parent
$replayScript = Join-Path $scriptsDir 'computer-bench-replay.ps1'
if (-not (Test-Path -LiteralPath $replayScript)) {
    throw "Replay script not found: $replayScript"
}

function Assert-True {
    param(
        [Parameter(Mandatory = $true)][bool]$Condition,
        [Parameter(Mandatory = $true)][string]$Message
    )
    if (-not $Condition) {
        throw "ASSERTION FAILED: $Message"
    }
}

$tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("kumo-clocks-replay-test-" + [Guid]::NewGuid().ToString('N'))
$baselineDir = Join-Path $tempRoot 'baseline'
$candidateDir = Join-Path $tempRoot 'candidate'
$utf8NoBom = New-Object System.Text.UTF8Encoding $false

try {
    [void](New-Item -ItemType Directory -Path $baselineDir -Force)
    [void](New-Item -ItemType Directory -Path $candidateDir -Force)

    # Baseline: 2 actions
    # observe_ms: [100, 200] -> median 150
    # transport_ms: [10, 30] -> median 20
    # infer_ms: [null, 400] -> count 1, median 400
    # feedback_ms: [null, null] -> count 0, median null
    # total_ms: [200, 600] -> median 400
    $baselineLines = @(
        '{"timestamp":"2026-12-15T10:00:00Z","bot_id":"bot-1","turn_id":"t-1","action_id":"b-1","tool_name":"computer_find","driver_wiring":"in_process","flight_mode":"drive","outcome":"confirmed","observe_ms":100,"transport_ms":10,"infer_ms":null,"dispatch_ms":20,"settle_ms":50,"feedback_ms":null,"approval_ms":0,"total_ms":200}',
        '{"timestamp":"2026-12-15T10:00:02Z","bot_id":"bot-1","turn_id":"t-1","action_id":"b-2","tool_name":"computer_act","driver_wiring":"named_pipe_rpc","flight_mode":"background","outcome":"unverified","observe_ms":200,"transport_ms":30,"infer_ms":400,"dispatch_ms":40,"settle_ms":80,"feedback_ms":null,"approval_ms":10,"total_ms":600}'
    )

    # Candidate: 4 actions (covering the 4 semantic tools and 4 v2 flight modes)
    # observe_ms: [80, 120, 120, 160] -> median 120 (delta vs 150 = -30 ms, -20%)
    # transport_ms: [10, 20, 20, 40] -> median 20 (delta vs 20 = 0 ms, 0%)
    # infer_ms: [null, 250, 300, 350] -> count 3, median 300 (delta vs 400 = -100 ms, -25%)
    # feedback_ms: [null, null, null, null] -> count 0, median null, p95 null
    # total_ms: [150, 300, 300, 450] -> median 300 (delta vs 400 = -100 ms, -25%)
    $candidateLines = @(
        '{"timestamp":"2026-12-15T11:00:00Z","bot_id":"bot-1","turn_id":"t-2","action_id":"c-1","tool_name":"computer_find","driver_wiring":"in_process","flight_mode":"drive","outcome":"confirmed","observe_ms":80,"transport_ms":10,"infer_ms":null,"dispatch_ms":15,"settle_ms":40,"feedback_ms":null,"approval_ms":0,"total_ms":150}',
        '{"timestamp":"2026-12-15T11:00:02Z","bot_id":"bot-1","turn_id":"t-2","action_id":"c-2","tool_name":"computer_act","driver_wiring":"named_pipe_rpc","flight_mode":"background","outcome":"confirmed","observe_ms":120,"transport_ms":20,"infer_ms":250,"dispatch_ms":25,"settle_ms":60,"feedback_ms":null,"approval_ms":5,"total_ms":300}',
        '{"timestamp":"2026-12-15T11:00:04Z","bot_id":"bot-1","turn_id":"t-2","action_id":"c-3","tool_name":"computer_check","driver_wiring":"named_pipe_rpc","flight_mode":"guide","outcome":"unverified","observe_ms":120,"transport_ms":20,"infer_ms":300,"dispatch_ms":30,"settle_ms":70,"feedback_ms":null,"approval_ms":10,"total_ms":300}',
        '{"timestamp":"2026-12-15T11:00:06Z","bot_id":"bot-1","turn_id":"t-2","action_id":"c-4","tool_name":"computer_say","driver_wiring":"in_process","flight_mode":"dry_run","outcome":"confirmed","observe_ms":160,"transport_ms":40,"infer_ms":350,"dispatch_ms":30,"settle_ms":70,"feedback_ms":null,"approval_ms":0,"total_ms":450}'
    )

    [System.IO.File]::WriteAllLines((Join-Path $baselineDir 'clocks-2026-12-15.jsonl'), $baselineLines, $utf8NoBom)
    [System.IO.File]::WriteAllLines((Join-Path $candidateDir 'clocks-2026-12-15.jsonl'), $candidateLines, $utf8NoBom)

    # 1. Table mode
    $tableOut = & powershell -NoProfile -ExecutionPolicy Bypass -File $replayScript -Path $candidateDir
    Assert-True ($LASTEXITCODE -eq 0) "Table mode exited with $LASTEXITCODE"
    $tableText = ($tableOut -join "`n")
    Assert-True ($tableText -match 'feedback_ms\s+0\s+-\s+-') "Table mode must render '-' for null feedback_ms median/p95"
    Assert-True ($tableText -match 'in_process') "Table mode must include in_process wiring"
    Assert-True ($tableText -match 'named_pipe_rpc') "Table mode must include named_pipe_rpc wiring"
    Assert-True ($tableText -match 'confirmed') "Table mode must include confirmed outcome"
    Assert-True ($tableText -match 'unverified') "Table mode must include unverified outcome"
    Assert-True ($tableText -match 'Counts by flight_mode:') "Table mode must include Counts by flight_mode section"
    Assert-True ($tableText -match 'drive') "Table mode must include drive flight_mode"
    Assert-True ($tableText -match 'background') "Table mode must include background flight_mode"
    Assert-True ($tableText -match 'guide') "Table mode must include guide flight_mode"
    Assert-True ($tableText -match 'dry_run') "Table mode must include dry_run flight_mode"

    # 2. -Json mode
    $jsonOut = & powershell -NoProfile -ExecutionPolicy Bypass -File $replayScript -Path $candidateDir -Json
    Assert-True ($LASTEXITCODE -eq 0) "-Json mode exited with $LASTEXITCODE"
    $jsonObj = ($jsonOut -join "`n") | ConvertFrom-Json
    Assert-True ($jsonObj.count -eq 4) "Expected count=4, got $($jsonObj.count)"
    Assert-True ($jsonObj.clocks.feedback_ms.count -eq 0) "Expected feedback_ms.count=0, got $($jsonObj.clocks.feedback_ms.count)"
    Assert-True ($null -eq $jsonObj.clocks.feedback_ms.median) "Expected feedback_ms.median to be null, got $($jsonObj.clocks.feedback_ms.median)"
    Assert-True ($null -eq $jsonObj.clocks.feedback_ms.p95) "Expected feedback_ms.p95 to be null, got $($jsonObj.clocks.feedback_ms.p95)"
    Assert-True ($jsonObj.clocks.infer_ms.count -eq 3) "Expected infer_ms.count=3 (skipping null), got $($jsonObj.clocks.infer_ms.count)"
    Assert-True ([double]$jsonObj.clocks.infer_ms.median -eq 300.0) "Expected infer_ms.median=300, got $($jsonObj.clocks.infer_ms.median)"
    Assert-True ($jsonObj.by_wiring.in_process -eq 2) "Expected in_process=2"
    Assert-True ($jsonObj.by_wiring.named_pipe_rpc -eq 2) "Expected named_pipe_rpc=2"
    Assert-True ($jsonObj.by_outcome.confirmed -eq 3) "Expected confirmed=3"
    Assert-True ($jsonObj.by_outcome.unverified -eq 1) "Expected unverified=1"
    Assert-True ($jsonObj.by_flight_mode.drive -eq 1) "Expected by_flight_mode.drive=1"
    Assert-True ($jsonObj.by_flight_mode.background -eq 1) "Expected by_flight_mode.background=1"
    Assert-True ($jsonObj.by_flight_mode.guide -eq 1) "Expected by_flight_mode.guide=1"
    Assert-True ($jsonObj.by_flight_mode.dry_run -eq 1) "Expected by_flight_mode.dry_run=1"
    Assert-True ($null -eq $jsonObj.compare) "Expected compare=null without -Compare"

    # 3. -Compare ... -Json mode
    $cmpOut = & powershell -NoProfile -ExecutionPolicy Bypass -File $replayScript -Path $candidateDir -Compare $baselineDir -Json
    Assert-True ($LASTEXITCODE -eq 0) "-Compare -Json mode exited with $LASTEXITCODE"
    $cmpObj = ($cmpOut -join "`n") | ConvertFrom-Json
    Assert-True ($null -ne $cmpObj.compare) "Expected non-null compare object"
    Assert-True ($cmpObj.compare.baseline_count -eq 2) "Expected baseline_count=2"
    Assert-True ([double]$cmpObj.compare.clocks.observe_ms.delta_ms -eq -30.0) "Expected observe_ms.delta_ms=-30, got $($cmpObj.compare.clocks.observe_ms.delta_ms)"
    Assert-True ([double]$cmpObj.compare.clocks.observe_ms.delta_pct -eq -20.0) "Expected observe_ms.delta_pct=-20, got $($cmpObj.compare.clocks.observe_ms.delta_pct)"
    Assert-True ([double]$cmpObj.compare.clocks.infer_ms.delta_ms -eq -100.0) "Expected infer_ms.delta_ms=-100, got $($cmpObj.compare.clocks.infer_ms.delta_ms)"
    Assert-True ([double]$cmpObj.compare.clocks.infer_ms.delta_pct -eq -25.0) "Expected infer_ms.delta_pct=-25, got $($cmpObj.compare.clocks.infer_ms.delta_pct)"
    Assert-True ([double]$cmpObj.compare.clocks.total_ms.delta_ms -eq -100.0) "Expected total_ms.delta_ms=-100, got $($cmpObj.compare.clocks.total_ms.delta_ms)"
    Assert-True ($null -eq $cmpObj.compare.clocks.feedback_ms.delta_ms) "Expected feedback_ms.delta_ms=null"
    Assert-True ($null -eq $cmpObj.compare.clocks.feedback_ms.delta_pct) "Expected feedback_ms.delta_pct=null"

    Write-Output "PASS"
}
finally {
    if (Test-Path -LiteralPath $tempRoot) {
        Remove-Item -LiteralPath $tempRoot -Recurse -Force -ErrorAction SilentlyContinue
    }
}
