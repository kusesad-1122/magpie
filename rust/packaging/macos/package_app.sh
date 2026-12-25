#!/usr/bin/env bash
# Assemble MagpieRS.app, ad-hoc sign it, and emit .tar.gz / .dmg / SHA256SUMS.
#
# Usage: package_app.sh <binary> <version> <build> <out-dir> <arch>
# Example: package_app.sh target/x86_64-apple-darwin/release/magpie-rs 0.1.0 1 dist x86_64
set -euo pipefail

if [[ $# -ne 5 ]]; then
  echo "usage: $0 <binary> <version> <build> <out-dir> <arch>" >&2
  exit 64
fi

BINARY="$1"
VERSION="$2"
BUILD="$3"
OUT_DIR="$4"
ARCH="$5"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TEMPLATE="$SCRIPT_DIR/Info.plist.template"
APP_NAME="MagpieRS"
BUNDLE_ID="com.kusesad.magpie-rs"

if [[ ! -f "$BINARY" ]]; then
  echo "error: binary not found: $BINARY" >&2
  exit 66
fi

mkdir -p "$OUT_DIR"
OUT_DIR="$(cd "$OUT_DIR" && pwd)"
BUNDLE="$OUT_DIR/$APP_NAME.app"

rm -rf "$BUNDLE"
mkdir -p "$BUNDLE/Contents/MacOS" "$BUNDLE/Contents/Resources"

cp "$BINARY" "$BUNDLE/Contents/MacOS/magpie-rs"
chmod 755 "$BUNDLE/Contents/MacOS/magpie-rs"

sed \
  -e "s/__VERSION__/$VERSION/g" \
  -e "s/__BUILD__/$BUILD/g" \
  "$TEMPLATE" > "$BUNDLE/Contents/Info.plist"
chmod 644 "$BUNDLE/Contents/Info.plist"

plutil -lint "$BUNDLE/Contents/Info.plist"

actual_bundle_id="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$BUNDLE/Contents/Info.plist")"
if [[ "$actual_bundle_id" != "$BUNDLE_ID" ]]; then
  echo "error: unexpected bundle id: $actual_bundle_id" >&2
  exit 1
fi
lui_element="$(/usr/libexec/PlistBuddy -c 'Print :LSUIElement' "$BUNDLE/Contents/Info.plist")"
if [[ "$lui_element" != "true" ]]; then
  echo "error: LSUIElement must be true, got: $lui_element" >&2
  exit 1
fi

codesign --force --deep --sign - "$BUNDLE"
codesign --verify --deep --strict "$BUNDLE"

TAR_NAME="MagpieRS-$ARCH.tar.gz"
DMG_NAME="MagpieRS-$ARCH.dmg"
TAR_PATH="$OUT_DIR/$TAR_NAME"
DMG_PATH="$OUT_DIR/$DMG_NAME"

rm -f "$TAR_PATH" "$DMG_PATH"
COPYFILE_DISABLE=1 tar -czf "$TAR_PATH" -C "$OUT_DIR" "$APP_NAME.app"

STAGE_DIR="$(mktemp -d)"
trap 'rm -rf "$STAGE_DIR"' EXIT
cp -R "$BUNDLE" "$STAGE_DIR/"
ln -s /Applications "$STAGE_DIR/Applications"
hdiutil create -volname "$APP_NAME" -srcfolder "$STAGE_DIR" -ov -format UDZO "$DMG_PATH" >/dev/null

(
  cd "$OUT_DIR"
  shasum -a 256 "$TAR_NAME" "$DMG_NAME" > SHA256SUMS
)

echo "packaged:"
echo "  $BUNDLE"
echo "  $TAR_PATH"
echo "  $DMG_PATH"
echo "  $OUT_DIR/SHA256SUMS"
