#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
cargo build --release --workspace
cargo build --manifest-path app/src-tauri/Cargo.toml --release
package_dir=$(mktemp -d "${TMPDIR:-/tmp}/holt-package.XXXXXX")
trap 'rm -rf "$package_dir"' EXIT
bundle="$package_dir/Holt.app"
app="$bundle/Contents"
mkdir -p "$app/MacOS" "$app/Resources/bin"
cp app/src-tauri/target/release/holt-ui "$app/MacOS/Holt"
for binary in holt holt-agent-codex holt-agent-claude holt-agent-gemini holt-agent-antigravity holt-agent-api holt-host-github holt-notify-macos; do
    cp "target/release/$binary" "$app/Resources/bin/$binary"
done
cp app/src-tauri/icons/icon.png "$app/Resources/icon.png"
VERSION=$(sed -n 's/^version = "\([^"]*\)"/\1/p' crates/holt/Cargo.toml | head -n 1)
VERSION=${VERSION:-0.2.0}
cat > "$app/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleName</key><string>Holt</string>
<key>CFBundleDisplayName</key><string>Holt</string>
<key>CFBundleExecutable</key><string>Holt</string>
<key>CFBundleIdentifier</key><string>dev.holt.app</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundleShortVersionString</key><string>${VERSION}</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleIconFile</key><string>icon.png</string>
<key>LSMinimumSystemVersion</key><string>11.0</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSMicrophoneUsageDescription</key><string>Holt uses the microphone when you click the dictation button to transcribe prompts via your configured Voice API.</string>
</dict></plist>
PLIST
xattr -cr "$bundle"
codesign --force --deep --sign - "$bundle"
codesign --verify --deep --strict "$bundle"
mkdir -p dist "$HOME/Applications"
install="$HOME/Applications/Holt.app"
if test -e "$install/Contents/Info.plist"; then
    identifier=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$install/Contents/Info.plist")
    test "$identifier" = dev.holt.app || { printf 'Another app already exists at %s\n' "$install" >&2; exit 1; }
    rm -rf "$install"
fi
ditto --noextattr --norsrc "$bundle" "$install"
xattr -cr "$install"
codesign --verify --deep --strict "$install"
preview="dist/Holt.app"
if test -L "$preview"; then
    rm "$preview"
elif test -e "$preview"; then
    identifier=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$preview/Contents/Info.plist")
    test "$identifier" = dev.holt.app || { printf 'Another app already exists at %s\n' "$preview" >&2; exit 1; }
    mv "$preview" "$package_dir/previous-Holt.app"
fi
ln -s "$install" "$preview"
codesign --verify --deep --strict "$preview"
ditto -c -k --keepParent --noextattr --norsrc "$bundle" dist/Holt-local.zip
if test "${HOLT_SKIP_DMG:-0}" != "1" && command -v hdiutil >/dev/null 2>&1; then
    dmg_stage="$package_dir/dmg"
    mkdir -p "$dmg_stage"
    ditto --noextattr --norsrc "$bundle" "$dmg_stage/Holt.app"
    ln -s /Applications "$dmg_stage/Applications"
    rm -f dist/Holt.dmg
    hdiutil create -volname "Holt" -srcfolder "$dmg_stage" -ov -format UDZO dist/Holt.dmg >/dev/null
fi
if test "${HOLT_SKIP_DAEMON_RESTART:-0}" != "1" && command -v launchctl >/dev/null 2>&1; then
    launchctl kickstart -k "gui/$(id -u)/dev.holt.foreman" >/dev/null 2>&1 || true
fi
printf 'Installed %s; packaged %s/dist/Holt-local.zip%s\n' "$install" "$(pwd)" "$(test -f dist/Holt.dmg && printf ' and dist/Holt.dmg' || true)"
