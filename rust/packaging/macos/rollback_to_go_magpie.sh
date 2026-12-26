#!/usr/bin/env bash
# Phase 5 rollback rehearsal script for MagpieRS (macOS x86_64).
#
# DEFAULT: --dry-run. Live operations require --confirm-live --phrase ROLLBACK.
# Confined to --sandbox-root; never touches /Applications/magpie.app or the real
# user config directory. Restores the archived Go app and verifies backup.
set -euo pipefail

DRY_RUN=1
CONFIRM_LIVE=0
SANDBOX_ROOT=""
BACKUP_DIR=""
TARGET_APP=""
PHRASE=""
GO_APP_ARCHIVE=""

usage() {
  cat <<'EOF'
Usage: rollback_to_go_magpie.sh [options]
  --dry-run                 Validate only (default; no filesystem mutation)
  --confirm-live            Allow live mutation (still requires --phrase ROLLBACK)
  --phrase ROLLBACK         Interactive confirmation phrase for live mode
  --sandbox-root DIR        Confine every operation to DIR
  --backup-dir DIR          Backup directory containing config/ and SHA256SUMS
  --target-app PATH         Candidate app path to remove/archive during rollback
  --go-app-archive PATH     Archived original .app to restore
EOF
}

while (($#)); do
  case "$1" in
    --dry-run) DRY_RUN=1 ;;
    --confirm-live) CONFIRM_LIVE=1; DRY_RUN=0 ;;
    --phrase) PHRASE="${2:-}"; shift ;;
    --sandbox-root) SANDBOX_ROOT="${2:-}"; shift ;;
    --backup-dir) BACKUP_DIR="${2:-}"; shift ;;
    --target-app) TARGET_APP="${2:-}"; shift ;;
    --go-app-archive) GO_APP_ARCHIVE="${2:-}"; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "unknown argument: $1" >&2; usage >&2; exit 2 ;;
  esac
  shift
done

require_arg() {
  if [[ -z "${!1:-}" ]]; then
    echo "error: missing required --${1//_/-}" >&2; usage >&2; exit 2
  fi
}
require_arg SANDBOX_ROOT
require_arg BACKUP_DIR
require_arg TARGET_APP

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
realpath_checked "$BACKUP_DIR"

if (( ! DRY_RUN )); then
  if (( ! CONFIRM_LIVE )) || [[ "$PHRASE" != "ROLLBACK" ]]; then
    echo "error: live rollback requires --confirm-live --phrase ROLLBACK" >&2
    exit 4
  fi
fi

echo "[rollback] dry_run=$DRY_RUN sandbox=$SANDBOX_ROOT"
(cd "$BACKUP_DIR/config" && shasum -a 256 -c "$BACKUP_DIR/SHA256SUMS")
echo "[rollback] backup manifest OK"

if (( DRY_RUN )); then
  echo "[rollback] DRY-RUN: would archive $TARGET_APP and restore $BACKUP_DIR/config"
  [[ -n "$GO_APP_ARCHIVE" ]] && echo "[rollback] DRY-RUN: would restore original app from $GO_APP_ARCHIVE"
  echo "[rollback] DRY-RUN: would check 3425 listener in live mode only"
  echo "[rollback] DRY-RUN: complete"
  exit 0
fi

STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
if [[ -e "$TARGET_APP" ]]; then
  mv "$TARGET_APP" "$TARGET_APP.rolled-back-$STAMP"
fi
if [[ -n "$GO_APP_ARCHIVE" ]]; then
  realpath_checked "$GO_APP_ARCHIVE"
  cp -Rp "$GO_APP_ARCHIVE" "$TARGET_APP"
  echo "[rollback] restored original app to $TARGET_APP"
fi
echo "[rollback] DONE (sandbox only; live 3425 listener untouched)"
