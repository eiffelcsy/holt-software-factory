---
item: H-17
step: 2
agent: deepseek
updated: 2026-12-04T01:56:28.195047Z
---
Done: Added placeholder Claude stream-json fixtures `claude-research.jsonl`, `claude-plan.jsonl`, `claude-build.jsonl` and `claude-review.jsonl`. Added `recorded_tests::real_claude_stages_protocol`, which replays every fixture through `parse("claude", …)`, requires usage input > 0, a non-empty final text and done ok=true, parses the plan `steps` array and the review `{pass, findings}` verdict, and rejects fixtures containing `$HOME`, `sk-` or `@`. Evidence: `cargo test -p holt-adapters --lib recorded_tests` — 2 passed; `cargo fmt --all --check && cargo clippy --all-targets -- -D warnings` — passed. Full `cargo test -p holt-adapters` also runs three `holt-agent-custom` sandbox tests, which fail in this worktree because nested `sandbox-exec` is not permitted; they are unrelated to this change.
Next: Step 3 is the owner-triggered live capture with `scripts/capture-claude-fixtures.py`; it overwrites these placeholders, then update `docs/trial.md` with the date and evidence paths.
Open: `cargo test -p holt-adapters` (all targets) cannot pass inside this worker sandbox because `sandbox-exec: sandbox_apply: Operation not permitted`; re-run the full check where nested sandboxing is allowed.
