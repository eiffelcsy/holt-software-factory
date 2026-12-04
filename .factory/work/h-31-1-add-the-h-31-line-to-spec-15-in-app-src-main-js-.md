---
item: H-31
step: 1
agent: deepseek
updated: 2026-12-04T04:54:34.000000Z
---
Done: Added `needOpen:{}` to `state`, rendered the `question()` Details & evidence `<details data-need="${n.id}" ...>` from `state.needOpen[n.id]` with the old release/direction default as fallback, and added the capture-phase `document` `toggle` listener that records `state.needOpen[id]=target.open`. Added `app/tests/main.test.mjs` test 'Needs you keeps each details open state across votes, option picks and toggles'. Added the one-line H-31 entry to SPEC §15. Verified: `holt check quick` green (fmt, clippy); `holt check standard` native bridge tests 45/45 passing including the new test. `holt check standard` rust tests still fail at `crates/holt/tests/check.rs` because the developer's global `~/.holt/config.yaml` has a newer `agents.deepseek.price` field; this is pre-existing and unrelated to H-31, and H-26/1 already fixes it by isolating test homes (unmerged here).
Next: Foreman verifies and merges step 1; standard rust tests pass once the H-26 test-home isolation is on main or run with a clean HOLT_HOME.
Open: Local `cargo test` blocked by the stale global machine config above; no H-31 code is involved.
