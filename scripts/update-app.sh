#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
echo "[holt] Checking working tree…"
if ! git diff --quiet || ! git diff --cached --quiet; then
    echo "[holt] Warning: local uncommitted changes detected — stashing before pull…"
    git stash push -u -m "holt-auto-update-$(date +%s)" >/dev/null
fi
echo "[holt] Pulling latest changes from origin/main…"
git fetch -q origin main
git pull --ff-only origin main
echo "[holt] Building Holt (incremental)…"
HOLT_SKIP_DAEMON_RESTART=1 HOLT_SKIP_DMG=1 bash scripts/build-app.sh
echo "[holt] Installing Holt.app…"
(pkill -f "/Applications/Holt.app/Contents/MacOS" >/dev/null 2>&1 || true)
(pkill -f "$HOME/Applications/Holt.app/Contents/MacOS" >/dev/null 2>&1 || true)
sleep 1
if [ -w /Applications ]; then
    rm -rf /Applications/Holt.app
    ditto --noextattr --norsrc "$HOME/Applications/Holt.app" /Applications/Holt.app
    xattr -cr /Applications/Holt.app >/dev/null 2>&1 || true
    APP_PATH="/Applications/Holt.app"
else
    APP_PATH="$HOME/Applications/Holt.app"
fi
echo "[holt] Restarting foreman daemon…"
if command -v launchctl >/dev/null 2>&1; then
    launchctl kickstart -k "gui/$(id -u)/dev.holt.foreman" >/dev/null 2>&1 || true
fi
echo "[holt] Relaunching Holt…"
open -a "$APP_PATH"
echo "[holt] Update complete!"
