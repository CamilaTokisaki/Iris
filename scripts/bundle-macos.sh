#!/bin/sh
set -e
cd "$(dirname "$0")/.."
export RUSTFLAGS="--remap-path-prefix=$HOME=~"
cargo build --release
VER=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
APP=target/Iris.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS"
cp target/release/iris "$APP/Contents/MacOS/iris"
mkdir -p "$APP/Contents/Resources" target/Iris.iconset
for s in 16 32 128 256 512; do
  sips -z $s $s assets/icon.png --out "target/Iris.iconset/icon_${s}x${s}.png" >/dev/null
  d=$((s * 2))
  sips -z $d $d assets/icon.png --out "target/Iris.iconset/icon_${s}x${s}@2x.png" >/dev/null
done
cp LICENSE "$APP/Contents/Resources/LICENSE.txt"
python3 scripts/licenses.py aarch64-apple-darwin > "$APP/Contents/Resources/THIRD-PARTY.txt"
iconutil -c icns target/Iris.iconset -o "$APP/Contents/Resources/Iris.icns"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Iris</string>
  <key>CFBundleDisplayName</key><string>Iris</string>
  <key>CFBundleIdentifier</key><string>io.github.camilatokisaki.iris</string>
  <key>CFBundleVersion</key><string>$VER</string>
  <key>CFBundleShortVersionString</key><string>$VER</string>
  <key>CFBundleExecutable</key><string>iris</string>
  <key>CFBundleIconFile</key><string>Iris</string>
  <key>NSHumanReadableCopyright</key><string>Copyright (C) 2021-2026 CamilaTokisaki. All rights reserved.</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
codesign --force --sign - "$APP" >/dev/null 2>&1 || true
codesign --verify --deep --strict "$APP"
OUT=target/macos-zip
rm -rf "$OUT"
mkdir -p "$OUT/Iris" dist
cp -R "$APP" "$OUT/Iris/"
cp scripts/macos/*.txt "$OUT/Iris/"
cp LICENSE "$OUT/Iris/LICENSE.txt"
rm -f dist/Iris-*-macos-arm64.zip
ditto -c -k --norsrc --keepParent "$OUT/Iris" "dist/Iris-$VER-macos-arm64.zip"
echo "Готово: dist/Iris-$VER-macos-arm64.zip"
