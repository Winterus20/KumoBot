<#
.SYNOPSIS
    Builds the KumoBot Rune UI for the browser (wasm32-unknown-unknown).

    Same Rust views as the native desktop app; Rune renders them through
    WebGPU (WebGL2 fallback) on one canvas. See Rune WEB.md at the pinned rev.

    Steps:
        1. install the wasm32-unknown-unknown target when missing
        2. cargo build -p kumo-rune --target wasm32-unknown-unknown
        3. wasm-bindgen --target web into the output folder
        4. copy the full Inter faces Rune fetches after the first frame
        5. write an index.html that calls the exported start entry
        6. print the raw and gzip wasm size

    -Dev builds fast instead of small: unoptimized app, dependencies at
    opt-level 1, a separate target folder (web-dev) so the release cache
    survives. Do not ship a -Dev build.

    Examples:
        .\scripts\web-build.ps1
        .\scripts\web-build.ps1 -Dev
        .\scripts\web-build.ps1 -Out target\web -NoHtml
#>
[CmdletBinding()]
param(
    # Fast, unoptimized build in its own target folder (web-dev).
    [switch]$Dev,
    # Output folder for the static site, relative to the repo root.
    [string]$Out = "target/web",
    # Skip writing index.html (when the page is supplied by something else).
    [switch]$NoHtml,
    # Skip copying the Inter faces (the embedded subset still covers Latin).
    [switch]$NoFonts
)

$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
$wasmTarget = "wasm32-unknown-unknown"
$runePackage = "kumo-rune"
$wasmName = "kumo_rune.wasm"

function Invoke-CheckedStep {
    param(
        [string]$Label,
        [scriptblock]$Command
    )

    Write-Host "==> $Label" -ForegroundColor Cyan
    & $Command
    if ($LASTEXITCODE -ne 0) {
        Write-Error "$Label failed with exit code $LASTEXITCODE"
        exit $LASTEXITCODE
    }
}

# The wasm-bindgen CLI refuses a wasm whose bindgen schema differs from its own,
# so the installed CLI must match the wasm-bindgen crate Cargo.lock resolved.
function Get-LockedWasmBindgenVersion {
    $lockPath = Join-Path $repoRoot "Cargo.lock"
    if (-not (Test-Path $lockPath)) {
        throw "Cargo.lock not found at $lockPath"
    }

    $lines = Get-Content $lockPath
    for ($i = 0; $i -lt $lines.Count; $i++) {
        if ($lines[$i] -match '^\s*name\s*=\s*"wasm-bindgen"\s*$') {
            if ($i + 1 -lt $lines.Count -and $lines[$i + 1] -match '^\s*version\s*=\s*"([^"]+)"') {
                return $Matches[1]
            }
        }
    }
    return $null
}

# Rune ships the full Inter faces next to its own assets; upstream web-build.sh
# locates them the same way. cargo metadata gives the package path for the
# pinned git dependency, so no absolute path is hardcoded here.
function Get-RuneWebAssetsDir {
    $raw = & cargo metadata --format-version 1 2>$null
    if ($LASTEXITCODE -ne 0) {
        throw "cargo metadata failed (exit $LASTEXITCODE)"
    }

    $meta = ($raw -join "") | ConvertFrom-Json
    $rune = $meta.packages | Where-Object {
        $_.name -eq "rune" -and $_.source -ne $null -and $_.source -like "*anomalyco/rune*"
    } | Select-Object -First 1

    if (-not $rune) {
        throw "cargo metadata did not report the pinned rune package"
    }

    $assets = Join-Path (Split-Path -Parent $rune.manifest_path) "assets/web"
    if (-not (Test-Path $assets)) {
        throw "rune web assets not found at $assets"
    }
    return $assets
}

function Write-HtmlEntry {
    param([string]$Dir)

    $html = @"
<!doctype html>
<html lang="tr">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<meta name="theme-color" media="(prefers-color-scheme: dark)" content="#202020">
<meta name="theme-color" media="(prefers-color-scheme: light)" content="#F3F3F3">
<meta name="color-scheme" content="dark light">
<meta name="mobile-web-app-capable" content="yes">
<meta name="apple-mobile-web-app-capable" content="yes">
<meta name="apple-mobile-web-app-status-bar-style" content="black-translucent">
<meta name="description" content="KumoBot - arka plan ajani paneli">
<link rel="manifest" href="./manifest.webmanifest">
<link rel="icon" type="image/svg+xml" href="./icon.svg">
<link rel="icon" href="./favicon.ico" sizes="any">
<link rel="apple-touch-icon" href="./apple-touch-icon.png">
<title>KumoBot</title>
<style>
html, body { margin: 0; height: 100%; height: 100dvh; background: #111; overflow: hidden; overscroll-behavior: none; touch-action: manipulation; -webkit-tap-highlight-color: transparent; }
canvas { display: block; }
#loading { position: fixed; inset: 0; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 14px; padding: calc(24px + env(safe-area-inset-top)) calc(24px + env(safe-area-inset-right)) calc(24px + env(safe-area-inset-bottom)) calc(24px + env(safe-area-inset-left)); box-sizing: border-box; color: #eee; font: 15px system-ui, sans-serif; text-align: center; }
#bar-track { width: min(420px, 85vw); height: 14px; border: 1px solid #555; border-radius: 7px; overflow: hidden; background: #222; }
#bar-fill { height: 100%; width: 0%; background: #4da3ff; transition: width .15s linear; }
#load-status { color: #ccc; font-size: 14px; }
#fatal { color: #f66; font: 14px system-ui, sans-serif; max-width: 560px; white-space: pre-wrap; }
</style>
</head>
<body>
<div id="loading">
<div>KumoBot yukleniyor...</div>
<div id="bar-track"><div id="bar-fill"></div></div>
<div id="load-status">Hazirlaniyor...</div>
<div id="fatal"></div>
</div>
<script type="module">
import init from './kumo_rune.js';

// Fetch the wasm module through a readable stream so download progress is
// visible on screen (the package is tens of MB and a stalled transfer used
// to look like a silent black page). Surface failures in the DOM next to
// the frozen bar, including how many bytes arrived before the failure.
var fillEl = document.getElementById('bar-fill');
var statusEl = document.getElementById('load-status');
var fatalEl = document.getElementById('fatal');
var receivedBytes = 0;
function fmtMb(bytes) { return (bytes / 1048576).toFixed(1) + ' MB'; }
function setProgress(received, total) {
    receivedBytes = received;
    if (total > 0) {
        var pct = Math.min(100, Math.round(received * 100 / total));
        fillEl.style.width = pct + '%';
        statusEl.textContent = 'Indiriliyor: ' + fmtMb(received) + ' / ' + fmtMb(total) + ' (%' + pct + ')';
    } else {
        statusEl.textContent = 'Indiriliyor: ' + fmtMb(received);
    }
}
async function fetchWasm(url) {
    var resp = await fetch(url);
    if (!resp.ok) { throw new Error(url + ' HTTP ' + resp.status); }
    var total = Number(resp.headers.get('content-length')) || 0;
    if (!resp.body) {
        var buf = await resp.arrayBuffer();
        setProgress(buf.byteLength, total);
        return new Uint8Array(buf);
    }
    var reader = resp.body.getReader();
    var chunks = [];
    var lastShown = 0;
    for (;;) {
        var step = await reader.read();
        if (step.done) { break; }
        chunks.push(step.value);
        receivedBytes += step.value.byteLength;
        if (receivedBytes - lastShown >= 262144) { lastShown = receivedBytes; setProgress(receivedBytes, total); }
    }
    setProgress(receivedBytes, total);
    var out = new Uint8Array(receivedBytes);
    var offset = 0;
    for (var i = 0; i < chunks.length; i++) { out.set(chunks[i], offset); offset += chunks[i].byteLength; }
    return out;
}
try {
    statusEl.textContent = 'Indiriliyor...';
    var wasmUrl = new URL('kumo_rune_bg.wasm', import.meta.url);
    var bytes = await fetchWasm(wasmUrl);
    fillEl.style.width = '100%';
    statusEl.textContent = 'Indirildi, derleniyor...';
    await init(bytes);
    document.getElementById('loading').style.display = 'none';
} catch (err) {
    var extra = receivedBytes > 0 ? ' (indirilen: ' + fmtMb(receivedBytes) + ')' : '';
    fatalEl.textContent = 'KumoBot baslatilamadi: ' + err + extra;
    statusEl.textContent = 'Indirme yarida kaldi';
    console.error(err);
}
</script>
</body>
</html>
"@
    $path = Join-Path $Dir "index.html"
    Set-Content -Path $path -Value $html -Encoding UTF8
    return $path
}

function Write-ManifestEntry {
    param([string]$Dir)

    $manifest = @'
{
    "name": "KumoBot",
    "short_name": "KumoBot",
    "lang": "tr",
    "start_url": ".",
    "scope": ".",
    "display": "standalone",
    "background_color": "#111111",
    "theme_color": "#202020",
    "icons": [
        {"src": "./icon-192.png", "sizes": "192x192", "type": "image/png", "purpose": "any"},
        {"src": "./icon-512.png", "sizes": "512x512", "type": "image/png", "purpose": "any"},
        {"src": "./icon-512.png", "sizes": "512x512", "type": "image/png", "purpose": "maskable"}
    ]
}
'@
    $path = Join-Path $Dir "manifest.webmanifest"
    Set-Content -Path $path -Value $manifest -Encoding UTF8
    return $path
}

function Write-WasmSizes {
    param([string]$WasmPath)

    $raw = (Get-Item $WasmPath).Length
    $gzip = 0

    # GZipStream disposes its base stream by default, which turns the later
    # Length read into an ObjectDisposedException; leaveOpen keeps it readable.
    # The file handle is $source, not $input: $input is a PowerShell automatic
    # variable and silently shadows an assignment here.
    $source = [System.IO.File]::OpenRead($WasmPath)
    $sink = New-Object System.IO.MemoryStream
    $gz = New-Object System.IO.Compression.GZipStream($sink, [System.IO.Compression.CompressionLevel]::Optimal, $true)
    $buffer = New-Object byte[] 1048576
    try {
        while (($read = $source.Read($buffer, 0, $buffer.Length)) -gt 0) {
            $gz.Write($buffer, 0, $read)
        }
        $gz.Dispose()
        $gzip = $sink.Length
    } finally {
        if ($gz) { $gz.Dispose() }
        $sink.Dispose()
        $source.Dispose()
    }

    Write-Host ""
    Write-Host "==> wasm size" -ForegroundColor Cyan
    Write-Host ("    raw  {0:N0} B ({1:N1} MiB)" -f $raw, ($raw / 1MB))
    Write-Host ("    gzip {0:N0} B ({1:N1} MiB)" -f $gzip, ($gzip / 1MB))
}

Push-Location $repoRoot
try {
    # 1. wasm target
    $installed = & rustup target list --installed 2>$null
    if ($LASTEXITCODE -ne 0) {
        Write-Error "rustup target list failed"
        exit $LASTEXITCODE
    }
    if ($installed -notcontains $wasmTarget) {
        Invoke-CheckedStep "adding the $wasmTarget target" { rustup target add $wasmTarget }
    }

    # 2. cargo build
    $outDir = if ([System.IO.Path]::IsPathRooted($Out)) { $Out } else { Join-Path $repoRoot $Out }
    New-Item -ItemType Directory -Force -Path $outDir | Out-Null

    $cargoArgs = @("build", "-p", $runePackage, "--target", $wasmTarget)
    if ($Dev) {
        $cargoArgs += @("--target-dir", (Join-Path $repoRoot "target/web-dev"))
        $profileDir = "debug"
    } else {
        $cargoArgs += "--release"
        $profileDir = "release"
    }
    Invoke-CheckedStep "cargo $($cargoArgs -join ' ')" { & cargo @cargoArgs }

    $targetRoot = if ($Dev) { Join-Path $repoRoot "target/web-dev" } else { Join-Path $repoRoot "target" }
    $wasmPath = Join-Path $targetRoot "$wasmTarget/$profileDir/$wasmName"
    if (-not (Test-Path $wasmPath)) {
        Write-Error "expected wasm at $wasmPath"
        exit 1
    }

    # 3. wasm-bindgen, with the schema version pinned by Cargo.lock
    $locked = Get-LockedWasmBindgenVersion
    $cli = Get-Command wasm-bindgen -ErrorAction SilentlyContinue
    if (-not $cli) {
        Write-Error "wasm-bindgen CLI not found. Install the locked version:"
        Write-Host "    cargo install -f wasm-bindgen-cli --version $locked --locked"
        exit 1
    }
    $cliVersion = ((& wasm-bindgen --version) -replace '^wasm-bindgen\s+', "").Trim()
    if ($locked -and ($cliVersion -ne $locked.Trim())) {
        Write-Error "wasm-bindgen CLI $cliVersion does not match Cargo.lock ($locked). Fix it with:"
        Write-Host "    cargo install -f wasm-bindgen-cli --version $locked --locked"
        exit 1
    }
    Invoke-CheckedStep "wasm-bindgen --target web ($cliVersion)" {
        wasm-bindgen --target web --out-dir $outDir $wasmPath
    }

    # 4. Inter faces
    if ($NoFonts) {
        Write-Host "==> skipping Inter faces (-NoFonts)" -ForegroundColor Yellow
    } else {
        $assetsDir = Get-RuneWebAssetsDir
        $faces = Get-ChildItem -Path $assetsDir -Filter "Inter-*.ttf" -ErrorAction SilentlyContinue
        if (-not $faces) {
            Write-Warning "no Inter-*.ttf found in $assetsDir; text outside the embedded subset falls back"
        } else {
            Write-Host "==> copying Inter faces" -ForegroundColor Cyan
            foreach ($face in $faces) {
                Copy-Item -Path $face.FullName -Destination $outDir -Force
                Write-Host ("    {0} ({1:N0} B)" -f $face.Name, $face.Length)
            }
        }
    }

    # 5. index.html
    if ($NoHtml) {
        Write-Host "==> skipping index.html (-NoHtml)" -ForegroundColor Yellow
    } else {
        Write-Host "==> writing index.html" -ForegroundColor Cyan
        $htmlPath = Write-HtmlEntry -Dir $outDir
        Write-Host "    $htmlPath"
        $manifestPath = Write-ManifestEntry -Dir $outDir
        Write-Host "    $manifestPath"
        $webAssetsDir = Join-Path $repoRoot "scripts\web-assets"
        if (Test-Path -LiteralPath $webAssetsDir) {
            foreach ($iconName in @("icon.svg", "favicon.ico", "icon-192.png", "icon-512.png", "apple-touch-icon.png")) {
                $iconSrc = Join-Path $webAssetsDir $iconName
                if (Test-Path -LiteralPath $iconSrc) { Copy-Item -LiteralPath $iconSrc -Destination $outDir -Force }
            }
        }
    }

    # 6. size report
    Write-WasmSizes -WasmPath (Join-Path $outDir "kumo_rune_bg.wasm")

    Write-Host ""
    Write-Host "==> done: $outDir" -ForegroundColor Green
    Write-Host "    serve it with .wasm as application/wasm; kumod reads KUMO_UI_DIR" -ForegroundColor Gray
} finally {
    Pop-Location
}
