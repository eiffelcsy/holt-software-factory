---
item: H-17
step: 1
agent: deepseek
updated: 2026-12-04T02:10:00.000000Z
---
Done: SPEC §15 has the H-17 entry directly under the H-4/H-10 continuation. `scripts/capture-claude-fixtures.py` (144 lines) builds a throwaway git repo with AGENTS.md, direction, item, work log and one branch commit, asks `holt-agent-claude command` for each stage's argv (research, plan, build-step, review), runs the real `claude` CLI, then scrubs the home path, emails and `sk-` keys and writes `claude-{research,plan,build,review}.jsonl`. Smoke test: stub `claude` on PATH plus the real `target/debug/holt-agent-claude`; all four files were written, each had `home=0 sk=0 at=0` for the real home path/`sk-`/`@` greps, and `holt-agent-claude parse` over the stub `claude-plan.jsonl` yielded `text`, `usage` (input 12) and `done` (ok true). `cargo fmt --all --check` passes, `cargo clippy --all-targets -- -D warnings` passes, `cargo test -p holt-adapters --lib` passes (6 tests).
Next: H-17 step 2 — add placeholder Claude fixtures and the offline replay/scrub assertions.
Open: Full `cargo test` and `holt check quick` are blocked in this sandbox: protected `.git` metadata, unavailable `sandbox-exec` and missing tzdb fail unrelated tests (`adapter::tests::a_hung_adapter_is_terminated`, irreversible fingerprinting, recovery, sitting, custom-runtime sandbox). Re-run on the host. The live capture remains owner-triggered in step 3.
