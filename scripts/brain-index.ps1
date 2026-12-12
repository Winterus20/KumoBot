<#
.SYNOPSIS
Regenerates the generated sections of brain/index.md from the filesystem.
.DESCRIPTION
Marker pairs in brain/index.md delimit generated content:
  <!-- BEGIN GENERATED:decisions --> ... <!-- END GENERATED:decisions -->
  <!-- BEGIN GENERATED:research -->  ... <!-- END GENERATED:research -->
  <!-- BEGIN GENERATED:log -->       ... <!-- END GENERATED:log -->
Decisions are listed in full (small set, parsed from ADR frontmatter + H1).
Research and log list only the newest entries; the full inventory is found
with glob (brain/research/**/*.md, brain/log/*.md), never by hand.
Static sections outside the markers are never touched. Idempotent.
Requires Windows PowerShell 5.1+; this file is saved as UTF-8 with BOM.
#>
$ErrorActionPreference = 'Stop'
$utf8 = New-Object System.Text.UTF8Encoding $false
$bt = [char]96
$root = Split-Path $PSScriptRoot -Parent
$brain = Join-Path $root 'brain'
$indexPath = Join-Path $brain 'index.md'

function Read-Lines([string]$Path) { return [IO.File]::ReadAllLines($Path, $script:utf8) }

function Get-H1([string]$P) {
    foreach ($l in (Read-Lines $P)) {
        if ($l -match '^# (.+)') { return $Matches[1].Trim() }
    }
    return ''
}

function Trunc([string]$s, [int]$n) {
    if ($s.Length -le $n) { return $s }
    return $s.Substring(0, $n - 1) + [char]0x2026
}

function Rel-Path([string]$P) {
    return $P.Substring($brain.Length + 1).Replace([char]92, [char]47)
}

function Replace-Block([string[]]$Lines, [string]$Name, [string[]]$Block) {
    $begin = "<!-- BEGIN GENERATED:$Name -->"
    $end = "<!-- END GENERATED:$Name -->"
    $bi = [Array]::IndexOf($Lines, $begin)
    $ei = [Array]::IndexOf($Lines, $end)
    if ($bi -lt 0 -or $ei -lt 0 -or $ei -le $bi) { throw "Generated markers for '$Name' not found in brain/index.md" }
    $out = @()
    if ($bi -gt 0) { $out += $Lines[0..($bi - 1)] }
    $out += $begin
    $out += $Block
    $out += $end
    if ($ei -lt $Lines.Count - 1) { $out += $Lines[($ei + 1)..($Lines.Count - 1)] }
    return [string[]]$out
}

$lines = [string[]](Read-Lines $indexPath)

# --- Decisions: full table from frontmatter (id/status/created/tags) + H1 title
$decFiles = @(Get-ChildItem (Join-Path $brain 'decisions') -Filter *.md | Sort-Object Name)
$decRows = @('| ID | Başlık | Durum | Tarih | Etiketler |', '| :--- | :--- | :---: | :---: | :--- |')
foreach ($f in $decFiles) {
    $meta = @{}
    $inFm = $false
    foreach ($l in (Read-Lines $f.FullName)) {
        if ($l.Trim() -eq '---') {
            if (-not $inFm) { $inFm = $true; continue } else { break }
        }
        if ($inFm -and ($l -match '^([a-z_]+):\s*(.*)$')) { $meta[$Matches[1]] = $Matches[2].Trim() }
    }
    $id = $meta['id']
    if (-not $id) { $id = $f.BaseName.Substring(0, 4) }
    $title = ((Get-H1 $f.FullName) -replace '^\d{4}\s+—\s+', '') -replace '\|', '/'
    $rawTags = ($meta['tags'] -replace '^\[', '') -replace '\]$', ''
    $tags = @()
    foreach ($t in ($rawTags -split ',')) {
        $t = $t.Trim()
        if ($t) { $tags += ($bt + $t + $bt) }
    }
    $decRows += "| [$id](decisions/$($f.Name)) | $title | $($bt)$($meta['status'])$($bt) | $($meta['created']) | $($tags -join ', ') |"
}
$lines = Replace-Block $lines 'decisions' ([string[]]$decRows)

# --- Research: newest 10 only (full inventory via glob)
$resAll = @(Get-ChildItem (Join-Path $brain 'research') -Filter *.md -Recurse | Where-Object { $_.Name -notlike '_*' } | Sort-Object LastWriteTime -Descending)
$resBlock = @(
    '- [research/README.md](research/README.md) — araştırma standardı ve kök docs/ köprüsü; tam harita ve docs listesi orada.',
    "Toplam $($resAll.Count) araştırma kaydı; tam liste için glob: brain/research/**/*.md. En yeni 10 kayıt:"
)
foreach ($f in ($resAll | Select-Object -First 10)) {
    $t = Get-H1 $f.FullName
    if (-not $t) { $t = $f.BaseName }
    $resBlock += "- [$(Trunc $t 80)]($(Rel-Path $f.FullName))"
}
$lines = Replace-Block $lines 'research' ([string[]]$resBlock)

# --- Log: newest 15 only (full inventory via glob)
$logAll = @(Get-ChildItem (Join-Path $brain 'log') -Filter *.md | Where-Object { $_.Name -notlike '_*' } | Sort-Object -Property LastWriteTime, Name -Descending)
$logBlock = @("Toplam $($logAll.Count) günlük kaydı; tam liste için glob: brain/log/*.md. En yeni 15 kayıt:")
foreach ($f in ($logAll | Select-Object -First 15)) {
    $t = Get-H1 $f.FullName
    if (-not $t) { $t = $f.BaseName }
    $d = ''
    if ($f.BaseName -match '^(\d{4}-\d{2}-\d{2})') { $d = $Matches[1] }
    $logBlock += "- **$d** — [$(Trunc $t 90)](log/$($f.Name))"
}
$lines = Replace-Block $lines 'log' ([string[]]$logBlock)

$text = ($lines -join [Environment]::NewLine) + [Environment]::NewLine
[IO.File]::WriteAllText($indexPath, $text, $utf8)
$kb = [math]::Round((Get-Item $indexPath).Length / 1KB, 1)
Write-Output "brain/index.md regenerated: decisions=$($decFiles.Count) research_total=$($resAll.Count) log_total=$($logAll.Count) sizeKB=$kb"