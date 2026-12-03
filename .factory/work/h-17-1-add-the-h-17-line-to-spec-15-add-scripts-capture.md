---
item: H-17
step: 1
agent: deepseek
updated: 2026-12-03T17:41:49.428162Z
---
Done: SPEC §15 has the H-17 entry directly under the H-4/H-10 continuation. Added `scripts/capture-claude-fixtures.py`, which builds a throwaway repo, asks `holt-agent-claude command` for each stage's argv, runs the real `claude` CLI, scrubs `$HOME`/emails/`sk-` keys and writes `claude-{research,plan,build,review}.jsonl`. Smoke-tested end to end with a stub `claude` CLI writing to a temp directory. `cargo fmt --all --check` and `cargo clippy --all-targets -- -D warnings` pass. `cargo test -p holt-adapters --lib` passes (6 tests).
Next: H-17 step 2 — add placeholder Claude fixtures and the offline replay/scrub assertions.
Open: Full `cargo test` is blocked in this sandbox: protected `.git` metadata, unavailable `sandbox-exec` and missing tzdb fail unrelated tests; re-run on the host. The live capture remains owner-triggered in step 3.
