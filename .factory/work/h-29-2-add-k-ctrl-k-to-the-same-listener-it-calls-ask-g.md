---
item: H-29
step: 2
agent: deepseek
updated: 2026-12-04T14:46:28.126313Z
---
Done: `⌘K`/`Ctrl+K` in the existing keydown listener opens a palette through `ask('Go to or do…', '', names)` built from the `views` labels plus visible `[data-action]` button text or aria-label. `ask()` re-filters its suggestions on every `input`. Choosing a name maps back to `act(action, el)`; cancel or Escape does nothing. Review fixes: the palette skips disabled and `aria-disabled="true"` actions and leaves repeated labels out so it never acts on a different entry; the existing digit test's indentation is restored. Tests: "Command K opens the palette and choosing Now switches to the Now view", "Command K cancel leaves the current view unchanged", "Command K leaves disabled actions out of the palette" and "Command K leaves repeated action labels out of the palette"; all 62 native bridge tests pass and `holt check standard` is green.
Next: none; step 2 is the last step for H-29.
Open: none
