# Local acceptance — 2026-12-01

## Actual signed-in Codex runs

- Demo D-1: built an accessible About section; foreman checks and local merge passed; v0.1.0.
- Demo D-2: owner idea approval → read-only typed plan → semantic footer build → three passing Node tests → local merge → v0.2.0.
- Holt H-14 in `trial/selfhost`: failing Go/PlatformIO regressions → Codex implementation → foreman standard checks → recorded review on the owner's authorization → local main merge. The verified patch is included in this checkout.

The self-hosted run exceeded its token cap when Codex reported end-of-turn usage, then automatically retried.
That exposed a policy bug: cap/time-out failures now require owner action; a regression verifies no automatic retry.
A separate review handoff binds owner approval to the inspected code diff and cancels an unstarted model review.

## Automated verification

- `cargo fmt --all --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --workspace`: 67 passing Rust tests.
- `node --experimental-vm-modules --test app/tests/main.test.mjs`: five passing bridge/render/action tests.
- `npm test` in the demo: three passing tests.
- Native workspace formatting/clippy and local macOS application build are checked separately.
- Host checks/merge/publication and issue-import deduplication use a throwaway bare Git remote and fake host adapter. No live GitHub PR, release or issue write was performed.

## Remaining acceptance

The native window has not received a complete visual/interactive flow pass. Live second-vendor authentication,
overnight unattended operation, physical device checks, and live Git-host acceptance require their environments.
Developer ID signing, notarisation and an update feed are not configured. Python dependency parsing, failed-step
splitting and owner-branch merging remain tracked in H-6; full health/complexity actions remain in H-9.
This is a usable supervised local preview; milestone records retain those unfinished checks.

D-3 review recovery: real Codex review returned pass/findings, passed validation and merged. The build ran once; four demo tests pass. Automated HTML checks confirm the footer link targets the unique h1 and keyboard focus styling is present. Browser interaction was blocked for local file URLs, so this does not claim a browser click/visual pass.
