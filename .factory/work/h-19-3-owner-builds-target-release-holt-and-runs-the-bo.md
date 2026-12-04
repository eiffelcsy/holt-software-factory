---
item: H-19
step: 3
agent: deepseek
updated: 2026-12-04T01:51:38.193714Z
---
Done: `python3 scripts/soak-local.py --self-test`, `cargo fmt --all --check` and `cargo clippy --all-targets -- -D warnings` pass; `target/release/holt` is built (sha256 `c37acfa438a3b7f79ba87ae06194bc82f91110dd206b2cb20ad92c46c1039505`). The bounded soak cannot run in this worker sandbox: AF_UNIX `bind()` returns `OSError: [Errno 1] Operation not permitted`, so the isolated daemon exits before cycle 1 (see gitignored `trial/soak-h19-20261204c/summary.json`). No valid 20-cycle evidence exists, so the failed draft evidence file was removed rather than committed.
Next: Run outside the worker sandbox with `python3 scripts/soak-local.py --output <new-short-path> --cycles 20 --restart-every 5 --interval-seconds 0 --evidence docs/evidence/soak-<UTC-date>.json`; require status `passed`, 20 cycles and 4 restarts, commit it, and cite that file plus this exact command in the H-5 and H-7 "Current evidence" sections.
Open: Blocked by the worker sandbox (no Unix socket bind). `holt check quick` cannot read protected `.git` metadata here, and `cargo test` fails only on sandbox-sensitive tests (socket/process signal/time-zone database); 62 tests pass, 5 environment failures.
