---
item: H-31
step: 1
agent: deepseek
updated: 2026-12-04T05:10:00.000000Z
---
Done: Added `needOpen:{}` to `state`, rendered the `question()` Details & evidence `<details data-need="${n.id}" ...>` from `state.needOpen[n.id]` with the old release/direction default as fallback, and added the capture-phase `document` `toggle` listener that records `state.needOpen[id]=target.open`. Added `app/tests/main.test.mjs` test 'Needs you keeps each details open state across votes, option picks and toggles'. Added the one-line H-31 entry to SPEC §15. To make the item's `cargo test` gate runnable, applied the already-reviewed H-26/1 HOLT_HOME isolation to the `holt()`/`cli()` helpers in `crates/holt/tests/check.rs` and `crates/holt/tests/records.rs` (same code as H-26/1 commit 10c454d; no assertions changed). Verified: `holt check quick` green; `holt check standard` green — fmt, clippy, all rust tests (check.rs 2/2, records.rs 13/13, foreman 28/28, adapters all green) and native bridge tests 45/45 including the new test.
Next: Foreman verifies and merges step 1. If H-26/1 lands first, the identical test-home hunks merge cleanly.
Open: None.
