#!/usr/bin/env bash
# KumoBot automatic updater (Linux/macOS/Termux, x86_64 assets).
#
# Downloads the newest GitHub Release (pre-releases included), verifies
# SHA256SUMS.txt, installs kumod/kumo/kumo-rune into --install-dir and
# stamps a VERSION file so re-runs are no-ops when already up to date.
#
# Usage:
#   scripts/update.sh [--install-dir DIR] [--tag TAG] [--force] [--dry-run]
# Env: KUMOBOT_REPO (default Winterus20/KumoBot)
set -euo pipefail

REPO="${KUMOBOT_REPO:-Winterus20/KumoBot}"
INSTALL_DIR="$HOME/.local/bin"
TAG=""
FORCE=0
DRY_RUN=0

while [ $# -gt 0 ]; do
  case "$1" in
    --install-dir) INSTALL_DIR="$2"; shift 2 ;;
    --tag) TAG="$2"; shift 2 ;;
    --force) FORCE=1; shift ;;
    --dry-run) DRY_RUN=1; shift ;;
    -h|--help) sed -n '2,12p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

for tool in curl python3 sha256sum tar; do
  command -v "$tool" >/dev/null 2>&1 || { echo "error: required tool not found: $tool" >&2; exit 1; }
done

ARCH="$(uname -m)"
case "$ARCH" in
  x86_64|amd64) ;;
  *) echo "error: release assets are x86_64 Linux; this machine is $ARCH." >&2
     echo "Build from source instead: cargo build --release --bin kumod --bin kumo --bin kumo-rune" >&2
     exit 1 ;;
esac

API="https://api.github.com/repos/${REPO}/releases"
if [ -n "$TAG" ]; then
  REL_URL="${API}/tags/${TAG}"
else
  REL_URL="${API}?per_page=10"
fi

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

echo "Fetching release metadata: $REL_URL"
curl -fsSL -H "Accept: application/vnd.github+json" "$REL_URL" -o "$TMP/releases.json"

# Resolve tag + asset URLs with python3 stdlib (no jq dependency).
python3 - "$TMP/releases.json" "$TAG" "$TMP/plan.env" <<'PY'
import json, sys
data = json.load(open(sys.argv[1]))
want_tag = sys.argv[2]
out = open(sys.argv[3], "w")
if isinstance(data, dict):  # single release by tag
    releases = [data]
else:
    releases = [r for r in data if not r.get("draft")]
if not releases:
    print("no releases found", file=sys.stderr); sys.exit(1)
rel = releases[0]
tag = rel.get("tag_name", "")
assets = {a["name"]: a["browser_download_url"] for a in rel.get("assets", [])}
asset = next((u for n, u in assets.items() if "linux-x86_64" in n and n.endswith(".tar.gz")), "")
sums = assets.get("SHA256SUMS.txt", "")
if not asset or not sums:
    print(f"release {tag} has no linux-x86_64 asset / SHA256SUMS.txt; assets: {sorted(assets)}", file=sys.stderr)
    sys.exit(1)
out.write(f"TAG={tag}\nASSET_URL={asset}\nSUMS_URL={sums}\nASSET_NAME={asset.rsplit('/',1)[-1]}\n")
PY
# shellcheck disable=SC1090
. "$TMP/plan.env"

CURRENT="none"
[ -f "$INSTALL_DIR/VERSION" ] && CURRENT="$(cat "$INSTALL_DIR/VERSION")"

if [ "$CURRENT" = "$TAG" ] && [ "$FORCE" != "1" ]; then
  echo "Already up to date: $TAG ($INSTALL_DIR)"
  exit 0
fi

echo "Plan: $CURRENT -> $TAG"
echo "  asset: $ASSET_NAME"
echo "  install dir: $INSTALL_DIR"
if [ "$DRY_RUN" = "1" ]; then
  echo "Dry run: no changes made."
  exit 0
fi

echo "Downloading $ASSET_NAME ..."
curl -fsSL -o "$TMP/asset.tar.gz" "$ASSET_URL"
curl -fsSL -o "$TMP/SHA256SUMS.txt" "$SUMS_URL"

EXPECTED="$(awk -v n="$ASSET_NAME" '$2 == n {print $1}' "$TMP/SHA256SUMS.txt")"
if [ -z "$EXPECTED" ]; then
  echo "error: $ASSET_NAME missing from SHA256SUMS.txt" >&2; exit 1
fi
ACTUAL="$(sha256sum "$TMP/asset.tar.gz" | awk '{print $1}')"
if [ "$EXPECTED" != "$ACTUAL" ]; then
  echo "error: checksum mismatch (expected $EXPECTED, got $ACTUAL)" >&2; exit 1
fi
echo "Checksum OK."

mkdir -p "$TMP/stage" "$INSTALL_DIR"
tar -xzf "$TMP/asset.tar.gz" -C "$TMP/stage"
for bin in kumod kumo kumo-rune; do
  if [ -f "$TMP/stage/$bin" ]; then
    install -m 0755 "$TMP/stage/$bin" "$INSTALL_DIR/$bin"
    echo "installed $INSTALL_DIR/$bin"
  fi
done
echo "$TAG" > "$INSTALL_DIR/VERSION"
echo "Done: $TAG installed to $INSTALL_DIR"
echo "Restart running kumod to pick up the new binary (e.g. systemctl --user restart kumod, or restart your dev.ps1 session)."
