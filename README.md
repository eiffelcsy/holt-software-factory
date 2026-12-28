# Holt

A lean, agent-agnostic software factory for macOS: it researches, plans, schedules, builds, and verifies software with any coding CLI (`codex`, `claude`, `agy`, `gemini`) or OpenAI-compatible API gateway (OpenRouter, OpenAI, DeepSeek, Gemini, Ollama, LM Studio), tracks real usage across models, streams live thinking & commands right inside each chat, and lets you preview your app live while builds merge.

## Quick Install (macOS)

**Option 1 — One-line installer (latest GitHub Release):**
```sh
curl -fsSL https://raw.githubusercontent.com/eiffelcsy/holt-software-factory/main/scripts/install.sh | sh
```
Or download `Holt.dmg` from [GitHub Releases](https://github.com/eiffelcsy/holt-software-factory/releases) and drag **Holt** into **Applications**. On first launch, Holt automatically installs and starts its local background daemon and walks you through a 3-step guided setup (connect an API or CLI → pick or create a project → choose Simple or Factory mode).

**Option 2 — Build from source:**
Prerequisites: macOS 11+, Rust stable, Cargo, Node.js 22+, Git, and Xcode Command Line Tools.

```sh
git clone https://github.com/eiffelcsy/holt-software-factory.git
cd holt-software-factory
bash scripts/build-app.sh
rm -rf /Applications/Holt.app && cp -R "$HOME/Applications/Holt.app" /Applications/Holt.app
open -a /Applications/Holt.app
```

`scripts/build-app.sh` builds the Rust core + Tauri shell, signs and installs `~/Applications/Holt.app`, packages `dist/Holt-local.zip` + `dist/Holt.dmg`, and restarts the `dev.holt.foreman` LaunchAgent. Updates are available directly inside **Settings → Updates** (one-click self-update for both Release installs and source clones).

## Verification & CI/CD

GitHub Actions workflows live under [.github/workflows/](.github/workflows/):
- **`ci.yml`** — runs on pushes to `main` and pull requests:
  - Rust core (`macos-latest` + `ubuntu-latest`): `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`
  - UI VM tests (Node 22): `node --experimental-vm-modules --test app/tests/main.test.mjs`
  - Desktop shell (macOS): `cargo clippy --manifest-path app/src-tauri/Cargo.toml --all-targets -- -D warnings`
- **`release.yml`** — runs on `v*` tags or manual dispatch: verifies UI tests, builds & packages `dist/Holt-local.zip` + SHA-256 checksum, uploads the artifact, and publishes a GitHub Release on tags.

Run all checks locally:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
node --experimental-vm-modules --test app/tests/main.test.mjs
```

## Key Features

- **Command Chat (`Chat`):** Dedicated full-screen, multi-conversation cross-project control center with guarded access to global limits, models, routing, dev servers, deployments, and live UI appearance.
- **Factory Workspace:** Kickoff, Blueprint, Plan, Build, Review, and Next-Wave Research with isolated git worktrees, repeatable browser E2E checks, and live dev-server static fallback. Dropping an idea deletes it from **Ideas**, shifts remaining unbuilt idea IDs down, and numbers the next wave right after shipped/active features.
- **Models & Gateways:** Connect CLI subscriptions or any OpenAI-compatible API gateway, auto-detect and hide/unhide individual models, configure independent per-model overrides (`vision`, `reasoning_effort`, `context_window`, `max_output_tokens`, `max_turns`), and store keys securely in the macOS Keychain.
- **Voice & Image APIs:** Connect any Whisper-compatible `/audio/transcriptions` API for dictation across chatboxes, and choose between `agy` (default) or an OpenAI-compatible `/images/generations` endpoint for `generate_image`.
- **Routing & Usage:** Architectural stage flow view (`Kickoff · Plan · UI Build · Build · Review · Research`) with solid energy wires, compact Holt logo hub, click-to-promote ranked model rows, KPI strip (including tokens offloaded), and per-model usage bar-graph highlighting.
- **Smoked-Stone Translucent Appearance:** Bundled Greek temple dusk wallpaper (plus presets & custom image upload) with independent panel blur, right main area blur, and glass tint sliders in **Models → Voice & Image APIs → Appearance**.

## Docs & Architecture

- [SPEC.md](SPEC.md) — system specification
- [docs/architecture.md](docs/architecture.md) — daemon, adapter, and UI architecture
- [docs/trial.md](docs/trial.md) — isolated trial setup and troubleshooting
