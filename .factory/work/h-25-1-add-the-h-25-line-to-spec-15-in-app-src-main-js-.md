---
item: H-25
step: 1
agent: deepseek
updated: 2026-12-05T09:09:04.286348Z
---
Done: Added `diffView(text)` to `app/src/main.js`: splits unified diff on `diff --git` and `@@`, renders one open `<details class="diff-file">` per file with path and +/− counts, a `diff-total` line, one `diff-hunk` header per hunk, and per-row old/new line numbers, all escaped (raw fallback for unstructured text). Used it for the Review yourself view (replacing the raw `<pre>`) and the Item "Checks & diff" evidence. Added the app test feeding a two-file diff (one file with two hunks and a deleted line) through Review yourself and the Item page. Added the H-25 line to SPEC §15 and `.diff-*` rules to `app/src/premium.css` so the table keeps code indentation and monospace text with distinct added/removed rows. Rebased onto main (`c73ea0e`) and resolved the retry conflicts: SPEC §15 keeps main's newer entries plus the H-25 line; `tests/check.rs`/`tests/records.rs` take main's stronger sibling `-home` `HOLT_HOME` isolation (our edits were duplicates, so they drop out); `premium.css` keeps main's new rules plus the diff rules. `main.js` and `main.test.mjs` auto-merged and were reviewed for coherence (diffView still feeds both views and the test still matches its output). Pre-rebase evidence: `holt check standard` green (formatting, lint, workspace tests, 45 native bridge tests incl. the new one). Checks were not re-run after the rebase because this sandbox has no `holt`, `cargo`, `node` or `target`.
Next: Step 2: extract the requeue tail into `owner::requeue`, add `request_changes` with approve_review's guards, expose the API method, and add the daemon tests.
Open: Re-run `holt check standard` (or `holt check quick`) after the rebase; the sandbox lacks the build tooling.

Owner: retry
