# Local acceptance — 2026-12-01

## Actual signed-in Codex and cross-agent runs

- Demo D-1: built an accessible About section; foreman checks and local merge passed; `v0.1.0`.
- Demo D-2: owner idea approval → read-only typed plan → semantic footer build → three passing Node tests → local merge → `v0.2.0`.
- Demo D-3: real Codex build and review returned pass/findings, passed validation, and merged locally; four demo tests pass.
- Holt H-14 in `trial/selfhost`: failing Go/PlatformIO regressions → Codex implementation → foreman standard checks → recorded review on the owner's authorization → local main merge. The verified patch is included in this checkout.
- Private GitHub acceptance (`https://github.com/shiangking/holt-acceptance-20261201-175819`):
  - Issue `#1` imported as untrusted `R-1`; real Codex plan (`run 1`) passed; owner branch verified and merged via PR `#2`, CI run `46622423290`, and published GitHub release `v0.1.0` (`publication` status `done`, issue `#1` closed).
  - Real Codex `research` (`run 4`) and `prioritise` (`run 5`) merged locally and produced `R-2` (`considering`) awaiting owner idea approval.
  - Cross-vendor guarded review (`R-3`): real Codex build (`run 7`) passed checks → Antigravity (`agy` 1.5.21, `gemini-3.8-flash-medium`) general review (`run 8`) and security review (`run 9`) both returned `{pass: true, findings: []}` → `run 7` fast-forwarded to `main` (`39cc2dd`) → fixture `node --test` passed.

## Automated verification

- `cargo fmt --all --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --workspace`: 86 passing Rust tests across `holt` and `holt-adapters`.
- `cargo fmt --manifest-path app/src-tauri/Cargo.toml --all --check` and `cargo clippy --manifest-path app/src-tauri/Cargo.toml --all-targets -- -D warnings`: clean.
- `node --experimental-vm-modules --test app/tests/main.test.mjs`: 6 passing bridge/render/action tests.
- `npm test` in `trial/demo`: 4 passing tests; `node --test` in `trial/github-acceptance/repo`: 1 passing test.
- Local macOS packaging (`scripts/build-app.sh`) verifies `~/Applications/Holt.app` and `dist/Holt-local.zip` via `codesign --verify --deep --strict`.

## Remaining acceptance

- H-4 mid-step agent switch (one agent starts a step, stops mid-step, and a second vendor finishes from the work log) remains open; cross-vendor review is distinct from a mid-step switch.
- Live `direction` model drafting (`run 6` was cancelled while queued to reserve capacity), long unattended overnight operation, native window visual/interactive flow pass (local-file browser action blocked by URL policy), physical device / HIL acceptance, and Developer ID signing, notarisation, and signed updater feed remain open.
