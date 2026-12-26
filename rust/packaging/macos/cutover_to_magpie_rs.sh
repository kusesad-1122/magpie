#!/usr/bin/env bash
# Phase 5 cutover rehearsal script for MagpieRS (macOS x86_64).
#
# DEFAULT: --dry-run. Live operations require --confirm-live AND an explicit
# interactive confirmation phrase. The installed /Applications/magpie.app is
# NEVER deleted; it is only renamed to a timestamped archive when explicitly
# confirmed, so rollback is always possible.
set -euo pipefail

DRY_RUN=1
CONFIRM_LIVE=0
SANDBOX_ROOT=""
CONFIG_DIR=""
CANDIDATE_APP=""
SHA256SUMS=""
LAUNCH_PLIST=""
PHRASE=""

usage() {
  cat <<'EOF'
Usage: cutover_to_magpie_rs.sh [options]
  --dry-run                 Validate only (default; no filesystem mutation)
  --confirm-live            Allow live mutation (still requires --phrase CUTOVER)
  --phrase CUTOVER          Interactive confirmation phrase for live mode
  --sandbox-root DIR        Confine every operation to DIR (sandbox rehearsal)
  --config-dir DIR          Config directory to back up and swap
  --candidate-app PATH      Candidate MagpieRS.app bundle
  --sha256sums PATH         SHA256SUMS accompanying the candidate artifact
  --launch-plist PATH       Optional LaunchAgent plist to lint before installing
EOF
}

while (($#)); do
  case "$1" in
    --dry-run) DRY_RUN=1 ;;
    --confirm-live) CONFIRM_LIVE=1; DRY_RUN=0 ;;
    --phrase) PHRASE="${2:-}"; shift ;;
    --sandbox-root) SANDBOX_ROOT="${2:-}"; shift ;;
    --config-dir) CONFIG_DIR="${2:-}"; shift ;;
    --candidate-app) CANDIDATE_APP="${2:-}"; shift ;;
    --sha256sums) SHA256SUMS="${2:-}"; shift ;;
    --launch-plist) LAUNCH_PLIST="${2:-}"; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "unknown argument: $1" >&2; usage >&2; exit 2 ;;
  esac
  shift
done

require_arg() {
  if [[ -z "${!1:-}" ]]; then
    echo "error: missing required --${1//_/-}" >&2
    usage >&2
    exit 2
  fi
}
require_arg SANDBOX_ROOT
require_arg CONFIG_DIR
require_arg CANDIDATE_APP
require_arg SHA256SUMS

# Confine every path to the sandbox root. Live mode must still pass a sandbox
# root here; the script refuses to address /Applications or the real config dir.
case "$SANDBOX_ROOT" in
  /Applications|/Applications/*|"$HOME"/.config/magpie*|"$HOME"/Library/LaunchAgents*)
    echo "error: sandbox root resolves to a protected live path" >&2; exit 3 ;;
esac
realpath_checked() {
  local p="$1"
  if [[ ! -e "$p" ]]; then echo "error: path does not exist: $p" >&2; exit 3; fi
  python3 - "$SANDBOX_ROOT" "$p" <<'PY'
import os, sys
root = os.path.realpath(sys.argv[1])
p = os.path.realpath(sys.argv[2])
if not (p == root or p.startswith(root + os.sep)):
    sys.exit(f"error: {p} escapes sandbox {root}")
PY
}
realpath_checked "$SANDBOX_ROOT"
realpath_checked "$CONFIG_DIR"
realpath_checked "$CANDIDATE_APP"
realpath_checked "$SHA256SUMS"
if [[ -n "$LAUNCH_PLIST" ]]; then realpath_checked "$LAUNCH_PLIST"; fi

if (( ! DRY_RUN )); then
  if (( ! CONFIRM_LIVE )) || [[ "$PHRASE" != "CUTOVER" ]]; then
    echo "error: live cutover requires --confirm-live --phrase CUTOVER" >&2
    exit 4
  fi
fi

echo "[cutover] dry_run=$DRY_RUN sandbox=$SANDBOX_ROOT"
echo "[cutover] config_dir=$CONFIG_DIR"
echo "[cutover] candidate_app=$CANDIDATE_APP"

# Verify candidate artifact checksums (only the baseline app binary is checked
# against SHA256SUMS; additional entries are checked when present).
if ! (cd "$CANDIDATE_APP" && shasum -a 256 -c "$SHA256SUMS"); then
  echo "error: candidate SHA256SUMS verification failed" >&2
  exit 5
fi
echo "[cutover] SHA256SUMS OK"

verify_bundle() {
  local app="$1"
  local bin="$app/Contents/MacOS/magpie-rs"
  [[ -f "$app/Contents/Info.plist" ]] || { echo "error: missing Info.plist" >&2; return 6; }
  [[ -f "$bin" ]] || { echo "error: missing candidate binary" >&2; return 6; }
  /usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$app/Contents/Info.plist" | grep -qx 'com.kusesad.magpie-rs'
  [[ "$(/usr/libexec/PlistBuddy -c 'Print :LSUIElement' "$app/Contents/Info.plist")" == "true" ]]
  file "$bin" | grep -q 'Mach-O 64-bit executable x86_64'
  if command -v codesign >/dev/null 2>&1; then
    codesign --verify --deep --strict "$bin" >/dev/null 2>&1 || true
  fi
  "$bin" version | grep -q 'phase: 5'
}
verify_bundle "$CANDIDATE_APP"
echo "[cutover] bundle checks OK (CFBundleIdentifier, LSUIElement=true, x86_64, phase: 5)"

if [[ -n "$LAUNCH_PLIST" ]]; then
  /usr/bin/plutil -lint "$LAUNCH_PLIST" >/dev/null
  echo "[cutover] launchd plutil -lint OK"
fi

STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
BACKUP_ROOT="$(python3 - "$SANDBOX_ROOT" "$STAMP" <<'PY'
import os, sys
print(os.path.join(os.path.realpath(sys.argv[1]), "backups", sys.argv[2]))
PY
)"

if (( DRY_RUN )); then
  echo "[cutover] DRY-RUN: would back up $CONFIG_DIR -> $BACKUP_ROOT (0600 + SHA256SUMS)"
  echo "[cutover] DRY-RUN: would install $CANDIDATE_APP alongside existing app (no deletion)"
  echo "[cutover] DRY-RUN: complete"
  exit 0
fi

mkdir -p "$BACKUP_ROOT"
chmod 700 "$BACKUP_ROOT"
cp -Rp "$CONFIG_DIR/." "$BACKUP_ROOT/config/"
chmod 600 "$BACKUP_ROOT/config"/* 2>/dev/null || true
(cd "$BACKUP_ROOT/config" && shasum -a 256 * > "$BACKUP_ROOT/SHA256SUMS")
(cd "$BACKUP_ROOT/config" && shasum -a 256 -c "$BACKUP_ROOT/SHA256SUMS")
echo "[cutover] backup verified at $BACKUP_ROOT"

# Side-by-side install: never delete the original app, rename it to an archive
# only if a live app path was explicitly given inside the sandbox.
TARGET_APP="$SANDBOX_ROOT/Applications/magpie-rs.app"
mkdir -p "$(dirname "$TARGET_APP")"
if [[ -e "$TARGET_APP" ]]; then
  mv "$TARGET_APP" "$TARGET_APP.prev-$STAMP"
fi
cp -Rp "$CANDIDATE_APP" "$TARGET_APP"
verify_bundle "$TARGET_APP"
echo "[cutover] installed candidate at $TARGET_APP (original preserved)"
echo "[cutover] DONE"
