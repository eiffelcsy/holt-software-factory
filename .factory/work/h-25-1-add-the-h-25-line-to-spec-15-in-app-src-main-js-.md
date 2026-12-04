---
item: H-25
step: 1
agent: deepseek
updated: 2026-12-04T04:43:20Z
---
Done: Added `diffView(text)` to `app/src/main.js`: splits unified diff on `diff --git` and `@@`, renders one open `<details class="diff-file">` per file with path and +/− counts, a `diff-total` line, one `diff-hunk` header per hunk, and per-row old/new line numbers, all escaped (raw fallback for unstructured text). Used it for the Review yourself view (replacing the raw `<pre>`) and the Item "Checks & diff" evidence. Added the app test feeding a two-file diff (one file with two hunks and a deleted line) through Review yourself and the Item page. Added the H-25 line to SPEC §15. Evidence: `holt check standard` green (formatting, lint, 67+1+2+1+28+1+13+7+5+1+4+4+2 Rust tests, 45 native bridge tests including the new one).
Next: Step 2: extract the requeue tail into `owner::requeue`, add `request_changes` with approve_review's guards, expose the API method, and add the daemon tests.
Open: none
