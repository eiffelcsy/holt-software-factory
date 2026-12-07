---
item: H-32
step: 3
agent: deepseek
updated: 2026-12-07T07:02:42.821907Z
---
Done: Simplified step 3 back under the S size limit (source net 141 lines, was 166): folded `tracked_files` into `named_files` (one `git ls-files` set, no separate helper) and removed the `worktree.is_dir()` gate, which the empty tracked list already covers. Removed the in-source unit test `failing_files_reads_the_name_from_the_check_summary_not_the_output` (src unit tests count as size) and moved its decoy coverage into the `a_diagnosed_main_bug_holds_the_run_until_its_bug_is_built` fixture: the failing check now prints a `✗ renders title (3ms)` line to stdout before the real `src/shared.rs:1:` stderr line, so the check name is still read only from the `── check ──` summary. Behaviour unchanged: `run::fail` compares the first failing check's files with `git::changed_files(branch, main)`, sends outside-diff failures to `needs_owner` and queues `diagnose` as auto work; `owner::cancel_queued_diagnoses` clears waiting auto diagnoses on split, submit, failed answer and verification retry; `diagnose_request` is shared by the API and the scheduler; check stderr stays under its header; ignored build output is filtered from `git ls-files`.
Next: Build step 4 (the app Diagnose button, app test and `docs/user-flows.md` line).
Open: Blocker: this sandbox has no `holt` binary and no `cargo` on PATH (only `git` and `holt check` are permitted; `holt` is not installed), so `holt check quick` and `cargo fmt/clippy/test` could not be run here; the foreman must run them. Evidence to run: `cargo test` covers `a_conflicting_reverify_goes_to_a_worker_before_any_check_or_review`, `a_diagnosed_main_bug_holds_the_run_until_its_bug_is_built` (now also the decoy-line case), `an_owner_split_replaces_a_waiting_auto_diagnose`, `an_owner_diagnose_replaces_a_waiting_auto_diagnose`, `a_plain_retry_keeps_the_failure_detail_as_the_note` and the rest of step 3.

Owner: retry

Owner: retry
