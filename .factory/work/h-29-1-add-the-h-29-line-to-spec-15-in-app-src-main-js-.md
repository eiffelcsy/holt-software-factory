---
item: H-29
step: 1
agent: deepseek
updated: 2026-12-04T08:30:00.000000Z
---
Done: Implemented H-29/1. Added `state.needIndex`; the selected Needs you decision gets a `selected` class, `aria-current="true"` and `tabindex="-1"`, and is focused after a `j`/`k` move (not after ordinary refreshes). Extended the single document `keydown` listener with one key map that calls the existing `act()`: `a` sends the entry's primary action (`submit-ideas` for an ideas batch, otherwise the primary `answer`), `r` sends the existing reject action only for kinds that have one (`irreversible`, `review`, `failed`) and asks via `ask()`, `1`–`9` call `choose-option`, `o` opens the item and `?` shows the key list in `#question` via `ask()`. Keys skip inputs/textarea/select/contenteditable, open dialogs, Ctrl/Alt/Meta, and every view except Needs you. Added CSS highlight and eight app tests: key approval equals the button's `answer` call, `j` then `a` approves the second entry, cancelled `r` sends no API call, `1` picks option 0, an input-focused key sends no API call, `?` opens the dialog, `a` on an ideas need submits `approved`, and `r` on a kind without a reject action sends nothing. Added the H-29 line to SPEC §15 and the keys/⌘K line to `docs/user-flows.md`.
Evidence: `holt check standard` green (fmt, clippy, all Rust tests, 52 native bridge tests). The new guard tests fail on the previous commit: `a` on ideas omitted `approved`, and `r` sent a park for `health`. `crates/holt/tests/check.rs` and `records.rs` now set `HOLT_HOME` to a throwaway dir so integration tests no longer read the developer's `~/.holt/config.yaml`.
Next: Foreman verifies and merges step 1; H-29/2 adds the ⌘K/Ctrl+K palette and its tests.
Open: Step 2 (⌘K palette) remains planned.
