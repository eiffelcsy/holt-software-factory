---
item: H-28
step: 1
agent: deepseek
updated: 2026-12-07T03:24:00.000000Z
---
Done: Rebased onto newer main twice. main took user_version 11 (`run.hold`), so `run.merge_base` is now user_version 12 and the binary refuses newer DBs (`version <= 12`). Resolved the second rebase's conflict markers in `state/mod.rs` (kept both migrations) and in `foreman.rs` (kept both undo tests and main's newer take/escalation/direction tests). Earlier kept main's newer CLI test homes and H-25 record state. Added the `run.merge_base` migration and recorded main's head before ff/PR merges. Added `owner::undo` + `undo_run`, reusing a shared owner verification tail; the revert commit goes on `owner/undo-<run>-<id>` through `verify_submission` and `merge`. `finish` reopens undo steps as planned, sets a built item to building, writes the owner note to the step work log, and records an undo event. Added `undo_reverts_a_merged_step_through_the_queue_and_reopens_it` and `undo_conflict_opens_needs_you_and_leaves_main_unchanged` in `crates/holt/tests/foreman.rs`. Isolated `HOLT_HOME` in the `check` and `records` CLI test helpers so they never read the developer's machine config. Review fixes: the scheduler now ignores merged runs so a reopened step is picked up again (test resumes and waits for a new build run); a conflict's Needs you puts the undo run id in `run` (agent `owner`, retry refused cleanly) and the original under `original`; `undo` refuses undo runs, aborts an empty revert, and cleans up the queued run, `owner/undo-*` branch and prep worktree on every failure path. `holt check standard` green. Review fix: the undo run is now inserted directly as `checking`/`owner` (`Store::enqueue_checking`) before any git preparation, so the scheduler can never pick it up or start a build worker while the revert is prepared; cleanup can no longer delete a run a worker is using. Test-race fix: `finish` records health before `core.change(..., "merged")`, and the conflict trial pauses before its own main commit, so a reader that sees merged main never collides with health's index write (`git add -- .factory`). This also makes the undo test's `before..main` log count deterministic. Retry fix: `undo` now refuses unless the step is still `built`, no run for that item/step is active (status not `cancelled`/`merged`), and no newer merged run exists; all guards run under the repo lock before any state or git change. The conflict test now checks a retry is refused with main unchanged, and a new `undo_refuses_a_run_replaced_by_a_newer_merge` test covers undoing a run after the step was rebuilt and merged again. Simplification for the size gate: removed the duplicate pre-lock undo guards so validation runs once under the repo lock, and reused the existing `build_run` helper instead of hand-rolled polling loops; the step diff is now 593 added / 31 deleted. Retry: rebased onto current main (04dc623) with no conflicts, keeping both sides (main's newer host/run/stage/adapter changes plus this branch's undo code); no conflict markers remain.
Next: H-28/2 CLI `holt undo`, app Undo merge button, SPEC §15 and user-flows entries
Open: `holt check standard` cannot run in this session because the `holt` binary is not on PATH and the sandbox permits only `git` and `holt check` (no `cargo`). The rebase onto main is done; run `holt check standard` (or `cargo fmt --all --check && cargo clippy --all-targets -- -D warnings && cargo test --workspace`) to confirm.

Owner: update updated: in the work log to now; the code is done

Owner: retry

Owner: retry

Owner: retry

Owner: Rebase this branch onto main and resolve the conflicts, keeping the intent of both sides. Then run holt check standard and update the work log.
