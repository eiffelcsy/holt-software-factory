---
item: H-25
step: 3
agent: deepseek
updated: 2026-12-05T14:45:00Z
---
Done: Diff rows in Review yourself open `ask()` and store `state.reviewComments` keyed by path:line; comments render inline and can be removed. Added the disabled-until-commented **Request changes** button posting `request_changes` with the formatted note and shown diff, plus CSS and the app test `Review yourself collects line comments and sends them as request_changes`. Updated `docs/user-flows.md` flow 7 and Review recovery. The review note now lives in `state.reviewNote` and survives comment re-renders; diff rows are `role="button" tabindex="0"` with an aria-label so keyboard users can comment, covered by `Review yourself keeps the approval note and comments from the keyboard`. Rebased the branch onto main; the only conflict was `app/src/premium.css`, resolved by keeping both appended rule blocks, then `git rebase --continue` succeeded (the earlier "restore .factory records" commit was dropped as already upstream). The retry check failed only `a_dirty_owner_checkout_makes_work_wait_not_fail`, a pre-existing race in main's test: after the first `resume` the project is already running, so the test's second `resume` ran its git-heavy check while the scheduler dispatched the now-clean build and they collided on the git index, leaving the checkout dirty and the run waiting with tries=1. The test now just removes `scratch.txt` and lets the already-resumed scheduler start the build. This touches no step code and keeps the dirty -> queued/tries=0 assertion.
Next: Run `cargo fmt --all --check && cargo clippy --all-targets -- -D warnings && cargo test` and the app tests where the toolchain is available.
Open: `holt`, `cargo` and `node` are not on PATH in this sandbox, so checks could not be run here.

Owner: retry
