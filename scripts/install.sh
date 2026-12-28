#!/bin/sh
# One-line macOS installer for Holt:
#   curl -fsSL https://raw.githubusercontent.com/eiffelcsy/holt-software-factory/main/scripts/install.sh | sh
set -eu

REPO="eiffelcsy/holt-software-factory"
API_URL="https://api.github.com/repos/${REPO}/releases/latest"

if [ "$(uname -s)" != "Darwin" ]; then
    printf 'Holt currently supports macOS (Darwin) only.\n' >&2
    exit 1
fi

TMP_DIR=$(mktemp -d "${TMPDIR:-/tmp}/holt-install.XXXXXX")
trap 'rm -rf "$TMP_DIR"' EXIT

printf '==> Checking latest Holt release…\n'
RELEASE_JSON=$(curl -fsSL -H "Accept: application/vnd.github+json" -H "User-Agent: Holt-Installer" "$API_URL")

ZIP_URL=$(printf '%s' "$RELEASE_JSON" | grep -oE 'https://[^"]+Holt[^"]*\.zip' | head -n 1 || true)
SHA_URL=$(printf '%s' "$RELEASE_JSON" | grep -oE 'https://[^"]+Holt[^"]*\.zip\.sha256' | head -n 1 || true)

if [ -z "$ZIP_URL" ]; then
    printf 'No prebuilt macOS release asset found yet. Clone and build from source:\n' >&2
    printf '  git clone https://github.com/%s.git ~/holt && cd ~/holt && bash scripts/build-app.sh\n' "$REPO" >&2
    exit 1
fi

printf '==> Downloading %s…\n' "$ZIP_URL"
curl -fL --progress-bar "$ZIP_URL" -o "$TMP_DIR/Holt.zip"

if [ -n "$SHA_URL" ]; then
    printf '==> Verifying SHA-256 checksum…\n'
    curl -fsSL "$SHA_URL" -o "$TMP_DIR/Holt.zip.sha256"
    EXPECTED=$(awk '{print $1}' "$TMP_DIR/Holt.zip.sha256")
    ACTUAL=$(shasum -a 256 "$TMP_DIR/Holt.zip" | awk '{print $1}')
    if [ "$EXPECTED" != "$ACTUAL" ]; then
        printf 'Checksum mismatch (expected %s, got %s). Aborting.\n' "$EXPECTED" "$ACTUAL" >&2
        exit 1
    fi
fi

printf '==> Unpacking Holt.app…\n'
ditto -xk "$TMP_DIR/Holt.zip" "$TMP_DIR/unpacked"
APP_SRC=$(find "$TMP_DIR/unpacked" -maxdepth 3 -name 'Holt.app' -type d | head -n 1)
if [ -z "$APP_SRC" ]; then
    printf 'Holt.app not found in downloaded archive.\n' >&2
    exit 1
fi

DEST="/Applications/Holt.app"
if [ ! -w /Applications ]; then
    mkdir -p "$HOME/Applications"
    DEST="$HOME/Applications/Holt.app"
fi

(pkill -f "Holt.app/Contents/MacOS/Holt" >/dev/null 2>&1 || true)
sleep 1

printf '==> Installing to %s…\n' "$DEST"
rm -rf "$DEST"
ditto --noextattr --norsrc "$APP_SRC" "$DEST"
xattr -cr "$DEST" >/dev/null 2>&1 || true

printf '==> Launching Holt…\n'
open -a "$DEST"
printf 'Done! Holt is installed at %s and will auto-start its local foreman daemon.\n' "$DEST"
