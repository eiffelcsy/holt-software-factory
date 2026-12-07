---
item: H-28
step: 2
agent: deepseek
updated: 2026-12-07T08:23:04.006187Z
---
Done: Added `Cli::Undo { run, reason }` in `crates/holt/src/main.rs`, which calls `undo_run`. Added **Undo merge** to merged build runs in `app/src/main.js`: in `runActions` for Now/Runs rows and in the Item steps list, with an `undo-run` handler that asks for a reason through `ask`, does nothing when cancelled or blank, and calls `api('undo_run',{id,reason})`. Added a single `canUndo(r)` helper (used by both `runActions` and `renderItem`) so the button only shows for a merged build run whose item is not shipped, whose step is still `built`, that is not itself an `owner/undo-` run, and that has no newer merged build for the same step. Added the H-28 line to SPEC §15 and the Runs/Item lines to `docs/user-flows.md`. Resolved the rebase conflict with main's H-26 Redirect work by keeping both: `runActions` now shows Redirect and Undo merge, the `redirect-run` and `undo-run` handlers coexist, and the Now flow text carries both the Redirect and Undo merge sentences. Fixed the CI flake in `owner_branch_is_verified_and_merged_without_an_agent`: the test `git()` helper now retries a transient `index.lock` (the daemon commits/polls the same repo), and `source_status` now runs `git status` with `GIT_OPTIONAL_LOCKS=0` so background polling never takes the index lock.
Next: Step complete; foreman verifies with `holt check quick` and `cargo test`.
Open: `holt` and `cargo` are not on PATH in this sandbox, so `holt check quick`, `cargo fmt --check`, clippy and `cargo test` could not run here; the change is unverified by tools in this session.

Owner: retry
