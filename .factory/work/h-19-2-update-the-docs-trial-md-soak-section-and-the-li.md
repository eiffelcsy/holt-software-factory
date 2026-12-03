---
item: H-19
step: 2
agent: deepseek
updated: 2026-12-03T18:12:37.345994Z
---
Done: `docs/trial.md` soak section now shows the bounded command
  `python3 scripts/soak-local.py --output "$PWD/trial/soak-new" --cycles 20 --restart-every 5 --interval-seconds 0 --evidence "docs/evidence/soak-<date>.json"`
  and documents the scrubbed, atomic evidence JSON (status, cycles requested/completed, restarts, failures, commit,
  binary sha256, no absolute paths, written on failure too) plus `--self-test`; no `--duration-seconds` example is left
  (`grep -rn duration-seconds docs` returns nothing). The "Current limits" wording replaces "unattended overnight soak"
  with "live-model overnight calibration (the bounded deterministic soak is recorded under `docs/evidence/`)".
  Evidence: `cargo fmt --all --check` OK; `cargo clippy --all-targets -- -D warnings` OK; `python3
  scripts/soak-local.py --self-test` printed "soak self-test passed".
Next: step 3 (owner): build `target/release/holt`, run the 20-cycle/4-restart soak with `--evidence docs/evidence/soak-<date>.json`, commit it and cite it in H-5/H-7 "Current evidence".
Open: `cargo test` has 5 failures here that are sandbox/environment only and unrelated to this docs-only change —
  git metadata is not readable (`fatal: error opening .../.git: Operation not permitted`) so
  `check::irreversible::tests::dependency_gates_go_platformio_and_python` reports "fingerprint failed"; no time zone
  database (`failed to find time zone UTC`); process/signal assumptions in `adapter::tests::a_hung_adapter_is_terminated`
  and the two `foreman::recovery` tests. The foreman must re-run `cargo test` outside this sandbox.
