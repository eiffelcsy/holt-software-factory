# Holt

A lean, agent-agnostic software factory: it researches, plans, schedules, builds and verifies software with any
coding agent, spends your usage limits well, and reports decisions to you instead of code.

A native macOS preview is ready for a local trial. It has live Bridge, Board, Item, Runs, Usage, Direction,
Health, Docs and Setup screens backed by the foreman's owner-only Unix socket.

```sh
scripts/build-app.sh
python3 scripts/start-trial.py
```

The launcher opens `dist/Holt.app` with an isolated, paused demo repo in `trial/demo` and state in `trial/state`.
It makes no model calls. In Bridge, review and approve the direction, then Start project to run the prepared
one-step task with your signed-in Codex CLI. See [the trial guide](docs/trial.md).

Real Codex acceptance passed: one prepared build, then an approved idea → model plan → build → tests → local
merge. The demo now has About and local-only footer sections, with three passing Node tests. Its changes remain
in the isolated demo repository.

The next implementation slices include typed direction/research/prioritisation, account pacing and reservations,
risk-based reviews, measured health, scheduled owner sittings, local device claims and a persisted host PR queue.
Host merge, publication and issue import pass tests against a temporary bare Git remote; no live GitHub write was made. Native tray controls and a sitting notification adapter are included. Full acceptance is tracked
honestly in [.factory/items/](.factory/items/); signed updates, live cross-vendor runs and physical hardware trials
are still pending.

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
