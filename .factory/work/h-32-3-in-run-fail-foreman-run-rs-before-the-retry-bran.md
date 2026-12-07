---
item: H-32
step: 3
agent: deepseek
updated: 2026-12-07T06:53:08.869633Z
---
Done: Fixed the review finding on `failing_files`: the failing check's name is now read only from after the last `── check ──` summary (`report.rfind`), so a check command that prints a `✗ ...` line can no longer be mistaken for the check name and cause an outside-diff failure to be blindly retried. Added unit test `failing_files_reads_the_name_from_the_check_summary_not_the_output` (report with a `✗ renders title` line in command output) asserting `vec!["a.rs"]`. Step 3 behaviour otherwise unchanged: `run::fail` compares the first failing check's files with `git::changed_files(branch, main)`, sends outside-diff failures to `needs_owner` and queues `diagnose` as auto work; `owner::cancel_queued_diagnoses` still clears waiting auto diagnoses on split, submit, failed answer and verification retry; `diagnose_request` is shared by the API and the scheduler; check stderr stays under its header for the file scan; ignored build output is filtered from `git ls-files`. Non-test source size still under the S limit.
Next: Build step 4 (the app Diagnose button, app test and `docs/user-flows.md` line).
Open: Blocker: this sandbox has no `holt` binary and no `cargo` on PATH (only `git` and `holt check` are permitted; `holt` is not installed), so `holt check quick` and `cargo fmt/clippy/test` could not be run here; the foreman must run them. Evidence to run: `cargo test` covers `failing_files_reads_the_name_from_the_check_summary_not_the_output`, `a_conflicting_reverify_goes_to_a_worker_before_any_check_or_review`, `a_diagnosed_main_bug_holds_the_run_until_its_bug_is_built`, `an_owner_split_replaces_a_waiting_auto_diagnose`, `an_owner_diagnose_replaces_a_waiting_auto_diagnose`, `a_plain_retry_keeps_the_failure_detail_as_the_note` and the rest of step 3.

Owner: retry

Owner: retry
