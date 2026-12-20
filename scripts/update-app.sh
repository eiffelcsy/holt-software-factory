#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
echo "[holt] Pulling latest changes from origin/main…"
git pull --ff-only origin main
echo "[holt] Building Holt (incremental)…"
bash scripts/build-app.sh
echo "[holt] Updating /Applications/Holt.app…"
rm -rf /Applications/Holt.app
cp -R "$HOME/Applications/Holt.app" /Applications/Holt.app
if command -v launchctl >/dev/null 2>&1; then
    launchctl kickstart -k "gui/$(id -u)/dev.holt.foreman" >/dev/null 2>&1 || true
fi
echo "[holt] Relaunching Holt…"
(pkill -x "Holt" || true)
sleep 1
open -a /Applications/Holt.app
echo "[holt] Update complete!"
