---
item: H-18
step: 1
agent: deepseek
updated: 2026-12-04T23:59:59.000000Z
---
Done: Added a commit-order assertion to `crates/holt/tests/foreman.rs` `a_second_vendor_resumes_the_exact_step_worklog_after_a_limit`: `git log --format=%s t-1/1-finish-saved-work` must place limited's "Save partial work" before continuing's "Finish saved work" (git log is newest-first, so the finish position is < the save position), proving both adapters shared one branch. Named that test in `.factory/items/H-4.md` Current evidence (live Claude/Codex/Gemini switch still open; H-4 stays `planned`). Reworded SPEC §15 and docs/trial.md Current limits so the deterministic adapter switch is proven and only the live-vendor switch stays open. Existing checks in the test already cover the reroute event, `partial.txt`/`result.txt` on main and `agent: continuing` in the branch work log.
Next: Foreman verifies and merges step 1; H-4 then remains planned for the owner-gated live switch.
Open: `holt check quick` cannot run here: the installed `holt` expects `.agents/skills/status/SKILL.md`, which this checkout's source does not generate (binary newer than the repo), so its stale gate exits before cargo. Direct `cargo fmt/clippy/test` is also blocked by this worker's restricted shell (only `git` and `holt check` are permitted). Re-run `cargo fmt --all --check && cargo clippy --all-targets -- -D warnings && cargo test -p holt --test foreman a_second_vendor_resumes_the_exact_step_worklog_after_a_limit` (then full `cargo test`) on the host/foreman.

Owner: retry

Owner: retry
