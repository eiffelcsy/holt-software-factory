# Holt

A lean, agent-agnostic software factory: it researches, plans, schedules, builds and verifies software with any
coding agent, spends your usage limits well, and reports decisions to you instead of code.

A native macOS preview is ready for a local trial. It has live Bridge, Board, Item, Runs, Usage, Direction,
Docs and Setup screens backed by the foreman's owner-only Unix socket.

```sh
scripts/build-app.sh
python3 scripts/start-trial.py
```

The launcher opens `dist/Holt.app` with an isolated, paused demo repo in `trial/demo` and state in `trial/state`.
It makes no model calls. In Bridge, review and approve the direction, then Start project to run the prepared
one-step task with your signed-in Codex CLI. See [the trial guide](docs/trial.md).

Implemented: H-1/H-2 checks and records, H-3 generated agent instructions and skills, work-log enforcement,
external adapter protocol, and a local foreman build/verify/merge workflow with owner approvals and release tags.
H-4/H-5/H-6/H-10 have a usable preview slice, not full milestone acceptance. Cross-agent acceptance, automatic
research/planning, advanced pacing, health actions, host PRs, device runners and signed distribution remain open.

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
[docs/implementation.md](docs/implementation.md) for the remaining milestones.
