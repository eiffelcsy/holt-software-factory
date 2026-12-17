# Holt

A lean, agent-agnostic software factory: it researches, plans, schedules, builds and verifies software with any
coding agent, spends your usage limits well, and reports decisions to you instead of code.

This private preview repository is meant to be cloned and explored. Holt is usable as a local demo: connect a
provider, add a Git project, approve its direction and submit an idea. Its foreman plans the idea, routes each
stage to an eligible enabled model, builds in an isolated worktree, verifies, reviews and merges. GitHub PR,
CI and release shipping can be enabled per project. Public packaging and production signing are unfinished.

## Clone and build

Native Windows local preview: see [Windows setup](docs/windows.md). Build with `scripts/build-app.ps1`, then
open the paused demo with `scripts/start-trial-windows.ps1`; it uses the Windows CLIs and Credential Manager.

Prerequisites for the macOS bundle below: macOS 11 or newer, Rust stable, Cargo, Node.js 22+, Git and Xcode Command Line Tools. The `holt` core and its tests also build on Linux; the separate native Windows preview uses the setup linked above. Optional
provider CLIs (`codex`, `agy`, `claude`, `gemini`) or an OpenAI-compatible API connection may be used.

```sh
git clone https://github.com/shiangking/holt-software-factory-preview-20261202.git
cd holt-software-factory-preview-20261202
scripts/build-app.sh
python3 scripts/start-trial.py
```

The launcher builds and opens `~/Applications/Holt.app` (falling back to `dist/Holt.app`) with isolated demo state
under the ignored `trial/` directory. Build and tests:

```sh
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test --workspace
node --experimental-vm-modules --test app/tests/main.test.mjs
```

## First use

1. Open **Models**. Toggle on at least one CLI connection, or use **+ Add provider**. An API custom model needs an
   OpenAI-compatible HTTPS base URL, exact model ID, a model that supports function tools, and an API key. The
   key stays in the macOS Keychain. Its sandboxed coding tools can inspect/edit the worktree and run development
   commands, but have no network or credentials.
2. Open **Setup → Add a project**. Choose a Git repository with a clean `main` checkout. Review detected test
   commands, direction and sharing. For remote shipping, configure the project's `.factory/config.yaml` with
   `git: {merge: pr, adapter: /absolute/path/to/target/release/holt-host-github}`, a GitHub `origin`, and CI.
   Authenticate `gh` once in the owner's account; workers never receive that login.
3. In **Models → Route groups**, order the models for planning, build and review. Holt excludes disabled models,
   unavailable accounts and cooling-down subscriptions. It chooses among the remaining eligible route members,
   preserving the task branch and work log when it changes models after a recognisable quota/rate-limit signal.
   Hard limits are never bypassed by **Start now**.
   Set **Setup → Worker capacity** to allow 1–32 simultaneous runs. More workers can use more tokens
   sooner; provider cooldowns and optional owner budgets remain binding. Add project research
   settings to let Holt discover ideas automatically; generated ideas still wait for your approval.
4. Add an idea on **Board**. Approve its plan, then **Start project** on Bridge. Holt schedules the implementation,
   checks the exact commit, requests model review when needed, merges locally or through a PR, and asks you to
   approve a release version. Approved PR-mode releases push `main` and the tag, then create the GitHub release.

See [the trial guide](docs/trial.md) for controls, troubleshooting, provider behavior and exact acceptance limits.
The demo is practical but not a signed consumer release. Custom API keys are stored through Apple's
stable system Security tool, so rebuilding the ad-hoc-signed app does not change their Keychain access
identity. The default trial database is disposable and ignored by Git; switch to your normal `~/.holt`
state only after reviewing the trial guide.

Real Codex planning, builds, checks, local merges, direction, research, prioritisation, review recovery, owner
work and releases have passed acceptance. The demo has seven passing Node tests. GitHub issue import, PR/check
merging and release publication passed in private test repositories. A custom OpenAI-compatible model completed
an end-to-end build using file tools and tests; Codex work passed Antigravity general and security reviews.
Evidence is in [.factory/checks/local-acceptance.md](.factory/checks/local-acceptance.md).

Typed proposals, optional account budgets, risk-based reviews, measured health, owner sittings, device locks
and a persisted host queue are implemented. **Setup → Models** manages connected CLI agents and their On/Off
switches while retaining accounts and routes. Native tray controls and a sitting notification adapter are included.
Real mid-step vendor continuation, extended unattended/live-provider calibration, signed distribution/updates
and physical-device acceptance remain open in [.factory/items/](.factory/items/). The preview bundle is
ad-hoc signed; it is not notarised and does not update itself.

The daemon tests create real Unix sockets; run them outside a sandbox that blocks local sockets. Native client
checks use `cargo clippy --manifest-path app/src-tauri/Cargo.toml --all-targets -- -D warnings`. Its separate
workspace keeps desktop dependencies out of the portable core's CI.

The CLI is `target/release/holt`; run `holt --help`. Standalone unregistered projects can use init/new/move;
registered projects route new/move through the foreman. Plans are git records in `.factory/`; generated views
refresh with `holt views`. Machine state defaults to `~/.holt`, overridable with `HOLT_HOME` for an isolated trial.

Read [SPEC.md](SPEC.md), [docs/architecture.md](docs/architecture.md) and
[.factory/items/](.factory/items/) for the remaining milestones.

Holt also built its own Go/PlatformIO dependency-parser change through the foreman in an isolated local clone.
See [.factory/checks/local-acceptance.md](.factory/checks/local-acceptance.md) for evidence and remaining acceptance.
