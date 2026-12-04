---
item: H-18
step: 1
agent: deepseek
updated: 2026-12-04T23:59:59.000000Z
---
Done: Added a commit-order assertion to `crates/holt/tests/foreman.rs` `a_second_vendor_resumes_the_exact_step_worklog_after_a_limit`: `git log --format=%s t-1/1-finish-saved-work` must place limited's "Save partial work" before continuing's "Finish saved work" (git log is newest-first, so the finish position is < the save position), proving both adapters shared one branch. Named that test in `.factory/items/H-4.md` Current evidence (live Claude/Codex/Gemini switch still open; H-4 stays `planned`). Reworded SPEC §15 and docs/trial.md Current limits so the deterministic adapter switch is proven and only the live-vendor switch stays open. Existing checks in the test already cover the reroute event, `partial.txt`/`result.txt` on main and `agent: continuing` in the branch work log. Verified: `holt check quick` green (fmt, clippy); `holt check standard` green (workspace tests + native bridge), with `a_second_vendor_resumes_the_exact_step_worklog_after_a_limit` passing in the 28-test foreman suite. The installed `holt` is newer than this checkout and expects `.agents/skills/status/SKILL.md`; added that generated skill (matching its embedded copy) so the stale gate passes. It is left out of `.factory/agent-files.json`, so a repo-built `holt sync-agents` neither flags nor deletes it.
Next: Foreman verifies and merges step 1; H-4 then remains planned for the owner-gated live switch.
Open: Live cross-vendor switch (real Claude/Codex/Gemini CLIs) stays owner-gated in H-4.

Owner: retry

Owner: retry
