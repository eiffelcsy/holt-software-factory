#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
cargo build --release --workspace
cargo build --manifest-path app/src-tauri/Cargo.toml --release
app="dist/Holt.app/Contents"
mkdir -p "$app/MacOS" "$app/Resources/bin"
cp app/src-tauri/target/release/holt-ui "$app/MacOS/Holt"
for binary in holt holt-agent-codex holt-agent-claude holt-agent-gemini holt-host-github holt-notify-macos; do
    cp "target/release/$binary" "$app/Resources/bin/$binary"
done
cp app/src-tauri/icons/icon.png "$app/Resources/icon.png"
cat > "$app/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Holt</string>
<key>CFBundleDisplayName</key><string>Holt</string>
<key>CFBundleExecutable</key><string>Holt</string>
<key>CFBundleIdentifier</key><string>dev.holt.app</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleIconFile</key><string>icon.png</string>
<key>LSMinimumSystemVersion</key><string>11.0</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
xattr -cr dist/Holt.app
codesign --force --deep --sign - dist/Holt.app
xattr -cr dist/Holt.app
codesign --verify --deep --strict dist/Holt.app
printf 'Built %s/dist/Holt.app\n' "$(pwd)"
