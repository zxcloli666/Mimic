#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP_PATH="/Applications/Mimic.app"
SKIP_BUILD=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --skip-build) SKIP_BUILD=1; shift ;;
    --dest) APP_PATH="$2"; shift 2 ;;
    *) echo "Usage: $0 [--skip-build] [--dest /Applications/Mimic.app]" >&2; exit 1 ;;
  esac
done

DESKTOP_BIN="${ROOT_DIR}/target/release/mimic-desktop"
MCP_BIN="${ROOT_DIR}/target/release/mimic-mcp"
ICON_PATH="${ROOT_DIR}/assets/icons/mimic.icns"
VERSION="${MIMIC_VERSION:-0.1.0}"

if [[ "$SKIP_BUILD" -eq 0 ]]; then
  CARGO_PROFILE_RELEASE_STRIP=symbols cargo build --release -p mimic-desktop -p mimic-mcp --manifest-path "${ROOT_DIR}/Cargo.toml"
fi

if [[ ! -x "$DESKTOP_BIN" ]]; then
  echo "Release binary not found: $DESKTOP_BIN" >&2
  exit 1
fi

if [[ ! -x "$MCP_BIN" ]]; then
  echo "Release binary not found: $MCP_BIN" >&2
  exit 1
fi

if [[ ! -f "$ICON_PATH" ]]; then
  echo "App icon not found: $ICON_PATH" >&2
  exit 1
fi

STAGE_DIR="$(mktemp -d)"
trap 'rm -rf "$STAGE_DIR"' EXIT

BUNDLE="${STAGE_DIR}/Mimic.app"
mkdir -p "${BUNDLE}/Contents/MacOS" "${BUNDLE}/Contents/Resources"

cp "$DESKTOP_BIN" "${BUNDLE}/Contents/MacOS/mimic-desktop"
chmod +x "${BUNDLE}/Contents/MacOS/mimic-desktop"
strip "${BUNDLE}/Contents/MacOS/mimic-desktop" 2>/dev/null || true
cp "$MCP_BIN" "${BUNDLE}/Contents/MacOS/mimic-mcp"
chmod +x "${BUNDLE}/Contents/MacOS/mimic-mcp"
strip "${BUNDLE}/Contents/MacOS/mimic-mcp" 2>/dev/null || true
cp "$ICON_PATH" "${BUNDLE}/Contents/Resources/mimic.icns"

cat > "${BUNDLE}/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>
  <string>Mimic</string>
  <key>CFBundleDisplayName</key>
  <string>Mimic</string>
  <key>CFBundleIdentifier</key>
  <string>dev.mimic.desktop</string>
  <key>CFBundleExecutable</key>
  <string>mimic-desktop</string>
  <key>CFBundleIconFile</key>
  <string>mimic.icns</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleVersion</key>
  <string>${VERSION}</string>
  <key>CFBundleShortVersionString</key>
  <string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key>
  <string>12.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSAppTransportSecurity</key>
  <dict>
    <key>NSAllowsArbitraryLoads</key>
    <true/>
  </dict>
</dict>
</plist>
EOF

mkdir -p "$(dirname "$APP_PATH")"
rm -rf "$APP_PATH"
mv "$BUNDLE" "$APP_PATH"

xattr -cr "$APP_PATH"
codesign --force --deep --sign - "$APP_PATH"
codesign --verify --deep --strict "$APP_PATH"
touch "$APP_PATH"

LSREGISTER="/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister"
if [[ -x "$LSREGISTER" ]]; then
  "$LSREGISTER" -f "$APP_PATH"
fi

echo "Installed ${APP_PATH} (${VERSION})"
