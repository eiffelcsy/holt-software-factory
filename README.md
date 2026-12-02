# Holt

A lean, agent-agnostic software factory: it researches, plans, schedules, builds and verifies software with any
coding agent, spends your usage limits well, and reports decisions to you instead of code.

A native macOS preview is ready for a local trial. It has live Bridge, Board, Item, Runs, Usage, Direction,
Health, Docs and Setup screens backed by the foreman's owner-only Unix socket.

```sh
scripts/build-app.sh
python3 scripts/start-trial.py
```

The launcher opens `~/Applications/Holt.app` (falling back to `dist/Holt.app`) with an isolated demo repo in `trial/demo` and state in `trial/state`.
It makes no model calls. In Bridge, review and approve the direction, then Start project to run the prepared
one-step task with your signed-in Codex CLI. See [the trial guide](docs/trial.md).

Real Codex planning, builds, checks, local merges, direction, research, prioritisation, review recovery, owner
work and releases have passed acceptance. The demo has six passing Node tests. GitHub issue import, PR/check
merging and release publication passed in a private test repository, and Codex work passed Antigravity general
and security reviews. Evidence is in [.factory/checks/local-acceptance.md](.factory/checks/local-acceptance.md).

Typed proposals, account pacing/reservations, risk-based reviews, measured health, owner sittings, device locks
and a persisted host queue are implemented. **Setup → Models** manages connected CLI agents and their On/Off
switches while retaining accounts and routes. Native tray controls and a sitting notification adapter are included.
Real mid-step vendor continuation, extended unattended/live-provider calibration, signed distribution/updates
and physical-device acceptance remain open in [.factory/items/](.factory/items/).

Core build and validation:

```sh
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test --workspace
node --experimental-vm-modules --test app/tests/main.test.mjs
cargo build --release --workspace
```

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
