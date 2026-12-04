---
item: H-29
step: 1
agent: deepseek
updated: 2026-12-04T06:20:00.000000Z
---
Done: Implemented H-29/1. Added `state.needIndex`; the selected Needs you decision gets a `selected` class, `aria-current="true"` and `tabindex="-1"`, and is focused after render. Extended the single document `keydown` listener with one key map that calls the existing `act()`: `a` sends the primary answer, `r` sends the existing park/reject answer (which asks via `ask()`), `1`–`9` call `choose-option`, `o` opens the item and `?` shows the key list in `#question` via `ask()`. Keys skip inputs/textarea/select/contenteditable, open dialogs, Ctrl/Alt/Meta, and every view except Needs you. Added CSS highlight and six app tests: key approval equals the button's `answer` call, `j` then `a` approves the second entry, cancelled `r` sends no API call, `1` picks option 0, an input-focused key sends no API call, and `?` opens the dialog. Added the H-29 line to SPEC §15 and the keys/⌘K line to `docs/user-flows.md`.
Evidence: `holt check standard` green (fmt, clippy, all Rust tests, 50 native bridge tests). `crates/holt/tests/check.rs` and `records.rs` now set `HOLT_HOME` to a throwaway dir so integration tests no longer read the developer's `~/.holt/config.yaml` (the unsupported `agents.deepseek.price` was turning five unrelated tests red).
Next: Foreman verifies and merges step 1; H-29/2 adds the ⌘K/Ctrl+K palette and its tests.
Open: Step 2 (⌘K palette) remains planned.
