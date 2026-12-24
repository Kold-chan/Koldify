#!/bin/bash
# Builds Rustify.app, a DMG and a ZIP from universal (or single-arch) Mach-O
# binaries. Run on macOS (locally or in GitHub Actions).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
VERSION="${VERSION:-$(grep '^version = "' "$ROOT/Cargo.toml" | head -1 | cut -d'"' -f2)}"
ARCH="${ARCH:-universal}"
BIN="${1:-$ROOT/dist/mac/Rustify}"
CLI="${2:-$ROOT/dist/mac/rustify-cli}"
OUT="${OUT:-$ROOT/dist/macos}"

test -f "$BIN" || { echo "missing binary: $BIN"; exit 1; }
test -f "$CLI" || { echo "missing CLI: $CLI"; exit 1; }
mkdir -p "$OUT"

APP="$OUT/Rustify.app"
rm -rf "$APP" "$OUT/dmg-stage"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

install -m 755 "$BIN" "$APP/Contents/MacOS/Rustify"
install -m 755 "$CLI" "$APP/Contents/MacOS/rustify-cli"
install -m 644 "$ROOT/assets/rustify.icns" "$APP/Contents/Resources/rustify.icns"
install -m 644 "$ROOT/MACOS.md" "$APP/Contents/Resources/README.md" 2>/dev/null || true

cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleDisplayName</key>
    <string>Rustify</string>
    <key>CFBundleExecutable</key>
    <string>Rustify</string>
    <key>CFBundleIconFile</key>
    <string>rustify.icns</string>
    <key>CFBundleIdentifier</key>
    <string>com.rustify.Rustify</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>Rustify</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>${VERSION}</string>
    <key>CFBundleVersion</key>
    <string>${VERSION}</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.music</string>
    <key>LSMinimumSystemVersion</key>
    <string>12.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSPrincipalClass</key>
    <string>NSApplication</string>
</dict>
</plist>
EOF

if command -v codesign >/dev/null 2>&1; then
    # Ad-hoc signature so Apple Silicon can run the app locally without a
    # Developer ID. For public distribution without Gatekeeper warnings,
    # sign with a Developer ID and notarize the DMG.
    codesign --force --sign - --timestamp=none "$APP/Contents/MacOS/rustify-cli" >/dev/null 2>&1 || true
    codesign --force --sign - --timestamp=none "$APP" >/dev/null 2>&1 || true
fi

DMG="$OUT/Rustify-${VERSION}-macos-${ARCH}.dmg"
ZIP="$OUT/Rustify-${VERSION}-macos-${ARCH}.zip"
rm -f "$DMG" "$ZIP"
mkdir -p "$OUT/dmg-stage"
cp -R "$APP" "$OUT/dmg-stage/"
ln -s /Applications "$OUT/dmg-stage/Applications"
hdiutil create -fs HFS+ -volname "Rustify ${VERSION}" -srcfolder "$OUT/dmg-stage" -ov -format UDZO "$DMG" >/dev/null
rm -rf "$OUT/dmg-stage"
ditto -c -k --sequesterRsrc --keepParent "$APP" "$ZIP"
echo "Created:"
ls -lh "$DMG" "$ZIP"
