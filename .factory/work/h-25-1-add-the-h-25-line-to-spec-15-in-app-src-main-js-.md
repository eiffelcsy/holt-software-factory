---
item: H-25
step: 1
agent: deepseek
updated: 2026-12-04T08:20:00.000000Z
---
Done: Added `diffView(text)` to `app/src/main.js`: splits unified diff on `diff --git` and `@@`, renders one open `<details class="diff-file">` per file with path and +/− counts, a `diff-total` line, one `diff-hunk` header per hunk, and per-row old/new line numbers, all escaped (raw fallback for unstructured text). Used it for the Review yourself view (replacing the raw `<pre>`) and the Item "Checks & diff" evidence. Added the app test feeding a two-file diff (one file with two hunks and a deleted line) through Review yourself and the Item page. Added the H-25 line to SPEC §15. Also pointed the CLI helpers in `tests/check.rs` and `tests/records.rs` at a per-repo `HOLT_HOME`, so they no longer read the shared `~/.holt` config (a concurrent branch had left an unreadable `agents.deepseek.price`). Addresses the retry finding: added `.diff-file`, `.diff-hunk`, `.diff-rows`, `.diff-body` and `.diff-line.add`/`.del` rules to `app/src/premium.css` so the table keeps code indentation and monospace text, and added/removed rows are visually distinct. Evidence: `holt check standard` green (formatting, lint, all Rust workspace tests, 45 native bridge tests including the new one). The retry check hit a pre-existing race in `failed_owner_checks_do_not_merge_or_retry_as_a_model_build` (the daemon records `needs_owner` just before the failed question), so that test now polls for the question instead of unwrapping once; `holt check standard` is green again.
Next: Step 2: extract the requeue tail into `owner::requeue`, add `request_changes` with approve_review's guards, expose the API method, and add the daemon tests.
Open: none

Owner: retry
