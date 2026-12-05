---
item: H-25
step: 2
agent: deepseek
updated: 2026-12-05T13:08:47.922012Z
---
Done: Extracted the failed-retry tail from `api::answer` into `owner::requeue(core, run_id, note)` (stop the live pid, tries=0, change to queued, owner start) and call it from the retry branch. Added `owner::request_changes(core, id, note, expected_diff)` with approve_review's guards (non-empty note, exact diff under the repo lock, build in waiting_review, review still queued); it cancels the queued review with 'owner requested changes', appends the note through `owner::note`, records `owner_review`, and calls `requeue`. Exposed API method `request_changes` beside `approve_review`. Allowed the `waiting_review → queued` transition so the shared requeue path can run. Added daemon test `owner_request_changes_requeues_the_build_and_records_line_comments` covering the success path and both refusals (stale diff, not waiting for review) with no changes on refusal. Evidence: new test asserts the review is cancelled, the build is queued with tries=0 and an owner start, the work log ends with `Owner: <path:line — note lines>`, and the refused cases leave state untouched. Existing approve/retry paths call the same shared code.
Next: Step 3 (review UI comments and Request changes button, app test, docs/user-flows.md).
Open: `holt check quick` could not be run here: `holt` is not on this sandbox PATH and build commands are denied, so the new daemon test has not been executed. Please run `cargo fmt --all --check && cargo clippy --all-targets -- -D warnings && cargo test`.
