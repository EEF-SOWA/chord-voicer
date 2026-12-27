#!/bin/sh
# Builds a double-clickable "CHORDIA.app" (and a zip of it) from the desktop app.
set -eu
cd "$(dirname "$0")/.."
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
TARGET=${CARGO_TARGET_DIR:-target}
cargo build --release -p chord_voicer_app --bin chord-voicer
APP="target/standalone/CHORDIA.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$TARGET/release/chord-voicer" "$APP/Contents/MacOS/chord-voicer"
# BTC chord model weights (make them with the btc_convert example); without them the app uses DSP analysis.
if [ -f target/btc/btc_large_voca.safetensors ]; then
  cp target/btc/btc_large_voca.safetensors "$APP/Contents/Resources/"
fi
cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>CHORDIA</string>
  <key>CFBundleDisplayName</key><string>CHORDIA</string>
  <key>CFBundleIdentifier</key><string>com.eonaudio.chordvoicer</string>
  <key>CFBundleExecutable</key><string>chord-voicer</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF
# Ad-hoc signature: Apple Silicon refuses to run unsigned binaries.
codesign --force --deep --sign - "$APP"
(cd target/standalone && rm -f "CHORDIA-$VERSION-macos.zip" && ditto -c -k --keepParent "CHORDIA.app" "CHORDIA-$VERSION-macos.zip")
echo "$APP"
