#!/bin/sh
# Build Veyra.app (arm64) and an installable DMG into dist/.
# Usage: ./scripts/package.sh
set -eu
cd "$(dirname "$0")/.."

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
APP=dist/Veyra.app
STAGE=dist/dmg
DMG=dist/Veyra-$VERSION-arm64.dmg

cargo build --release --target aarch64-apple-darwin

rm -rf "$APP" "$STAGE" dist/Veyra.iconset "$DMG"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$STAGE"

cp target/aarch64-apple-darwin/release/veyra "$APP/Contents/MacOS/veyra"
cp Info.plist "$APP/Contents/Info.plist"
printf 'APPL????' > "$APP/Contents/PkgInfo"

# Original icon, drawn by the app itself.
"$APP/Contents/MacOS/veyra" --write-iconset dist/Veyra.iconset
iconutil -c icns dist/Veyra.iconset -o "$APP/Contents/Resources/Veyra.icns"
rm -rf dist/Veyra.iconset

# Ad-hoc signature (required on Apple Silicon). Replace "-" with a Developer ID
# identity and notarize for distribution to other Macs without Gatekeeper prompts.
codesign --force --sign - --timestamp=none "$APP"
codesign --verify --strict "$APP"

cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
hdiutil create -quiet -volname "Veyra" -srcfolder "$STAGE" -ov -format UDZO "$DMG"
rm -rf "$STAGE"

echo "App: $APP ($(lipo -archs "$APP/Contents/MacOS/veyra"))"
echo "DMG: $DMG ($(du -h "$DMG" | cut -f1))"
