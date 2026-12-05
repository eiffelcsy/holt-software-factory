---
item: H-25
step: 3
agent: deepseek
updated: 2026-12-05T18:07:37.828315Z
---
Done: Diff rows in Review yourself open `ask()` and store `state.reviewComments` keyed by path:line; comments render inline and can be removed. Added the disabled-until-commented **Request changes** button posting `request_changes` with the formatted note and shown diff, plus CSS and the app test `Review yourself collects line comments and sends them as request_changes`. Updated `docs/user-flows.md` flow 7 and Review recovery. The review note now lives in `state.reviewNote` and survives comment re-renders; diff rows are `role="button" tabindex="0"` with an aria-label so keyboard users can comment, covered by `Review yourself keeps the approval note and comments from the keyboard`. The retry check failed only `a_dirty_owner_checkout_makes_work_wait_not_fail`: the scheduler left `wait` at its long default when a dirty checkout blocked queued builds, so after the test removed `scratch.txt` nothing woke the scheduler to dispatch. `schedule::tick` now caps the wait at 1s on that branch, so cleaning the checkout resumes work without another `resume`; the test keeps the dirty -> queued/tries=0 assertion and its second `resume` stays removed. Evidence from the foreman run: app tests 73/73 pass (including the three H-25 tests), and `foreman::owner::tests::owner_request_changes_requeues_the_build_and_records_line_comments` passes; the dirty-checkout test is the one fixed here.
Next: Re-run `cargo fmt --all --check && cargo clippy --all-targets -- -D warnings && cargo test` and the app tests where the toolchain is available; confirm `a_dirty_owner_checkout_makes_work_wait_not_fail` now reaches merged.
Open: `holt`, `cargo` and `node` are not on PATH in this sandbox, so checks could not be run here after the scheduler change.

Owner: retry
