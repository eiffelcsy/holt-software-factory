---
item: H-26
step: 2
agent: deepseek
updated: 2026-12-07T07:30:00.000000Z
---
Done: Added a **Redirect** button to `runActions` for active, non-owner build runs and a `redirect-run` handler that asks "What should the worker do instead?" and calls `stop_run {id, note}`, ignoring cancel or a blank note (app/src/main.js:235, app/src/main.js:699). Added the H-26 Now/Runs line to docs/user-flows.md flow 9. Added app test `Redirect asks for a note, sends it to stop_run and ignores an empty note` (app/tests/main.test.mjs:211), covering the button, owner exclusion, the note payload and blank-note no-op.
Next: Foreman to run `cargo fmt --all --check && cargo clippy --all-targets -- -D warnings && cargo test` and the app tests; the sandbox allows only `git`/`holt check` and no `holt` binary is on PATH, so I could not run them here.
Open: Verification commands not run in-sandbox (blocker); code and tests are ready.
