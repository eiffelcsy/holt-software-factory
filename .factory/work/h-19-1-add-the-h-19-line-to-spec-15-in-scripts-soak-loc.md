---
item: H-19
step: 1
agent: deepseek
updated: 2026-12-03T17:51:25.491863Z
---
Done: `--cycles` (positive, required) is the only bound; `--duration-seconds`/`--max-cycles` are gone and
`--interval-seconds 0` is accepted (no sleep after the last cycle). `--evidence PATH` writes a scrubbed evidence
JSON atomically in `run()`'s `finally` (status passed/failed, cycles requested/completed, restarts, failures,
`git rev-parse HEAD`, binary sha256, UTC start/end; home and output paths replaced by `<home>`/`<output>`, on
failure too). `--self-test` checks the writer on passed and failed summaries. SPEC §15 has the H-19 line.
Evidence: `python3 scripts/soak-local.py --self-test` -> `soak self-test passed`; failure path exercised by
importing the module, failing `prepare()` on a fake binary and reading the evidence file -> `status: failed`,
`cycles_requested: 20`, `commit: null`, failures show `<home>`/`<output>`, no `/Users/`, `/home/` or temp home.
`cargo fmt --all --check` -> FMT_OK; `cargo clippy --all-targets -- -D warnings` -> clean.
`cargo test` fails 5 pre-existing timing/process tests unrelated to this change (Rust untouched):
`adapter::tests::a_hung_adapter_is_terminated`, `check::irreversible::tests::dependency_gates_go_platformio_and_python`,
`foreman::recovery::tests::a_reused_pid_is_not_signalled`,
`foreman::recovery::tests::recovery_stops_only_the_recorded_worker_before_requeueing`,
`foreman::sitting::tests::sittings_only_show_questions_created_before_them_and_digest_once`. `holt check quick`
cannot run here because the sandbox blocks `.git`; both quick checks (fmt, clippy) pass directly.
Next: step 2 — update `docs/trial.md` soak section and line 59 wording to the `--cycles` command.
Open: step 3 (owner-run bounded soak + evidence file + H-5/H-7 citations) still needs the owner and a
`target/release/holt` build; `cargo test` baseline failures need the foreman's normal environment.
