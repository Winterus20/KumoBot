<#
.SYNOPSIS
    KumoBot automatic updater (Windows).

    Downloads the newest GitHub Release (pre-releases included),
    verifies SHA256SUMS.txt, installs kumod.exe / kumo.exe /
    kumo-rune.exe into -InstallDir and stamps a VERSION file so
    re-runs are no-ops when already up to date. No manual clicking
    on the Releases page needed.

    Examples:
        .\scripts\update.ps1
        .\scripts\update.ps1 -Tag v0.1.0-pre-alpha.1
        .\scripts\update.ps1 -DryRun
#>
[CmdletBinding()]
param(
    [string]$InstallDir = "$env:LOCALAPPDATA\KumoBot\bin",
    [string]$Repo = "Winterus20/KumoBot",
    [string]$Tag = "",
    [switch]$Force,
    [switch]$DryRun
)

$ErrorActionPreference = "Stop"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$headers = @{ "Accept" = "application/vnd.github+json"; "User-Agent" = "KumoBot-Updater" }

$apiBase = "https://api.github.com/repos/$Repo/releases"
if ($Tag) {
    $release = Invoke-RestMethod -Uri "$apiBase/tags/$Tag" -Headers $headers
}
else {
    $releases = Invoke-RestMethod -Uri "$apiBase`?per_page=10" -Headers $headers
    $release = $releases | Where-Object { -not $_.draft } | Select-Object -First 1
}
if (-not $release) { throw "no releases found for $Repo" }

$asset = $release.assets | Where-Object { $_.name -like "*windows-x86_64*.zip" } | Select-Object -First 1
$sums = $release.assets | Where-Object { $_.name -eq "SHA256SUMS.txt" } | Select-Object -First 1
if (-not $asset -or -not $sums) {
    throw "release $($release.tag_name) has no windows-x86_64 asset / SHA256SUMS.txt"
}

$versionFile = Join-Path $InstallDir "VERSION"
$current = "none"
if (Test-Path $versionFile) { $current = (Get-Content $versionFile -Raw).Trim() }

if ($current -eq $release.tag_name -and -not $Force.IsPresent) {
    Write-Host "Already up to date: $($release.tag_name) ($InstallDir)"
    return
}

Write-Host "Plan: $current -> $($release.tag_name)"
Write-Host "  asset: $($asset.name)"
Write-Host "  install dir: $InstallDir"
if ($DryRun.IsPresent) {
    Write-Host "DryRun: no changes made."
    return
}

$tmp = Join-Path ([IO.Path]::GetTempPath()) ("kumobot-update-" + [guid]::NewGuid())
New-Item -ItemType Directory -Force -Path $tmp | Out-Null
try {
    $zipPath = Join-Path $tmp $asset.name
    $sumsPath = Join-Path $tmp "SHA256SUMS.txt"
    Write-Host "Downloading $($asset.name) ..."
    Invoke-WebRequest -Uri $asset.browser_download_url -Headers $headers -OutFile $zipPath
    Invoke-WebRequest -Uri $sums.browser_download_url -Headers $headers -OutFile $sumsPath

    $expectedLine = Get-Content $sumsPath | Where-Object { $_ -match [regex]::Escape($asset.name) } | Select-Object -First 1
    if (-not $expectedLine) { throw "$($asset.name) missing from SHA256SUMS.txt" }
    $expected = ($expectedLine -split '\s+')[0]
    $actual = (Get-FileHash -Path $zipPath -Algorithm SHA256).Hash.ToLower()
    if ($actual -ne $expected.ToLower()) {
        throw "checksum mismatch (expected $expected, got $actual)"
    }
    Write-Host "Checksum OK."

    $stage = Join-Path $tmp "stage"
    Expand-Archive -Path $zipPath -DestinationPath $stage -Force
    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null

    foreach ($bin in @("kumod.exe", "kumo.exe", "kumo-rune.exe")) {
        $src = Join-Path $stage $bin
        if (-not (Test-Path $src)) { continue }
        $dest = Join-Path $InstallDir $bin
        if (Test-Path $dest) {
            # A running .exe cannot be overwritten, but it can be renamed.
            $old = "$dest.old-" + (Get-Date -Format "yyyyMMddHHmmss")
            Move-Item -Path $dest -Destination $old -Force
        }
        Move-Item -Path $src -Destination $dest -Force
        Write-Host "installed $dest"
    }
    # Clean up renamed-out old binaries where possible (locked ones stay
    # until the process exits; harmless leftover, noted for the user).
    Get-ChildItem -Path $InstallDir -Filter "*.old-*" | ForEach-Object {
        try { Remove-Item $_.FullName -Force -ErrorAction Stop }
        catch { Write-Warning "leftover $($_.Name) (still locked by a running process); delete it after stopping kumod/kumo-rune" }
    }
    Set-Content -Path $versionFile -Value $release.tag_name -Encoding ASCII
    Write-Host "Done: $($release.tag_name) installed to $InstallDir"
    Write-Host "Restart running kumod / kumo-rune to pick up the new binaries."
}
finally {
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
