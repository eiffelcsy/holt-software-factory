---
item: H-32
step: 3
agent: deepseek
updated: 2026-12-07T09:30:00Z
---
Done: Simplified step 3 to fit the S size guard without dropping required behaviour. Non-test source now measures 180 added / 37 deleted = 143 net lines (`git diff --numstat main`, excluding `tests/` and `.factory/`), under the 150 limit. Cuts: folded `first_failing_section` into a compact `failing_files`, shortened `named_files` with a `split` closure and `or_else`, kept `tracked_files` as a one-liner, made `owner::cancel_queued_diagnoses` shorter, and removed the two review-only unit tests inside `run.rs` (integration test (1) already covers the outside-diff path). Behaviour kept: `run::fail` compares the first failing check's files with `git::changed_files(branch, main)`, sends outside-diff failures to `needs_owner` and queues `diagnose` as auto work; `owner::cancel_queued_diagnoses` still clears waiting auto diagnoses on split, submit, failed answer and verification retry; `diagnose_request` is shared by the API and the scheduler; check stderr stays under its header for the file scan; ignored build output is filtered from `git ls-files`.
Next: Build step 4 (the app Diagnose button, app test and `docs/user-flows.md` line).
Open: Blocker: this sandbox has no `holt` binary and no `cargo` on PATH (only `git` and `holt check` are permitted; `holt` is not installed), so `holt check quick` and `cargo fmt/clippy/test` could not be run here; the foreman must run them. Evidence to run: `cargo test` covers `a_conflicting_reverify_goes_to_a_worker_before_any_check_or_review`, `a_diagnosed_main_bug_holds_the_run_until_its_bug_is_built`, `an_owner_split_replaces_a_waiting_auto_diagnose`, `an_owner_diagnose_replaces_a_waiting_auto_diagnose`, `a_plain_retry_keeps_the_failure_detail_as_the_note` and the rest of step 3.

Owner: retry
