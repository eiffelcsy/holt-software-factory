---
item: H-29
step: 1
agent: deepseek
updated: 2026-12-04T05:20:00.000000Z
---
Done: Implemented H-29/1. Added `state.needIndex`; the selected Needs you decision gets a `selected` class, `aria-current="true"` and `tabindex="-1"`, and is focused after render. Extended the single document `keydown` listener with one key map that calls the existing `act()`: `a` sends the primary answer, `r` sends the existing park/reject answer (which asks via `ask()`), `1`–`9` call `choose-option`, `o` opens the item and `?` shows the key list in `#question` via `ask()`. Keys skip inputs/textarea/select/contenteditable, open dialogs, Ctrl/Alt/Meta, and every view except Needs you. Added CSS highlight and six app tests: key approval equals the button's `answer` call, `j` then `a` approves the second entry, cancelled `r` sends no API call, `1` picks option 0, an input-focused key sends no API call, and `?` opens the dialog. Added the H-29 line to SPEC §15 and the keys/⌘K line to `docs/user-flows.md`.
Evidence: `holt check quick` green (fmt, clippy). `holt check standard` native bridge tests: 50 passed. `cargo test --workspace` still fails only the two existing environment-dependent `check.rs` tests (`a_level_runs_every_command_then_routes`, `stop_mode_lets_an_agent_go_on_the_second_identical_red`) because the host `~/.holt/config.yaml` has unsupported `agents.deepseek.price`; this change does not touch Rust or that config.
Next: Foreman verifies and merges step 1; H-29/2 adds the ⌘K/Ctrl+K palette and its tests.
Open: Host machine config `agents.deepseek.price` makes the two `check.rs` tests red; fix the host config. Step 2 (⌘K palette) remains planned.
