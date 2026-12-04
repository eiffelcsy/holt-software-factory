---
item: H-29
step: 2
agent: deepseek
updated: 2026-12-04T13:50:00Z
---
Done: `⌘K`/`Ctrl+K` in the existing keydown listener opens a palette through `ask('Go to or do…', '', names)` built from the `views` labels plus visible `[data-action]` button text or aria-label. `ask()` re-filters its suggestions on every `input`. Choosing a name maps back to `act(action, el)`; cancel or Escape does nothing. Tests added: "Command K opens the palette and choosing Now switches to the Now view" and "Command K cancel leaves the current view unchanged"; all 60 native bridge tests pass and `holt check standard` is green.
Next: none; step 2 is the last step for H-29.
Open: none
