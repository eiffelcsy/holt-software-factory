---
item: H-19
step: 1
agent: deepseek
updated: 2026-12-03T18:08:22.824186Z
---
Done: `--cycles` (positive, required) is the only bound; `--duration-seconds`/`--max-cycles` are gone and
`--interval-seconds 0` is accepted (no sleep after the last cycle). `--evidence PATH` writes a scrubbed evidence
JSON atomically in `run()`'s `finally` (status passed/failed, cycles requested/completed, restarts, failures,
binary sha256, UTC start/end; home and output paths replaced by `<home>`/`<output>`, on failure too).
Review fix: the evidence `commit` now comes from `source_commit()`, which runs `git rev-parse HEAD` in `ROOT` (the
Holt checkout under test) instead of the soak's throwaway fixture repo, and is `null` when git is unavailable.
Retry fix: `summary.json` keeps its `elapsed_seconds` (monotonic since `Soak` start, updated on every `save()`);
the self-test asserts it is present. `Soak` takes an optional `home` so the self-test can build one without the
daemon. `--self-test` checks the writer on passed and failed summaries, and now also that the commit is the source
repo's HEAD and never the fixture repo's. SPEC §15 has the H-19 line.
Next: step 2 — update `docs/trial.md` soak section and line 59 wording to the `--cycles` command.
Open: step 3 (owner-run bounded soak + evidence file + H-5/H-7 citations) still needs the owner and a
`target/release/holt` build; `cargo test` baseline failures need the foreman's normal environment.
Evidence: `python3 scripts/soak-local.py --self-test` -> `soak self-test passed`, exit 0 (recorded this run; it now
also asserts `elapsed_seconds` is in `summary.json`). The same self-test run against a copy patched back to
`self.git('rev-parse', 'HEAD')` fails with `AssertionError: <fixture sha>` (regression caught).
`python3 scripts/soak-local.py --output X` / `--cycles 0` / `--cycles -2` -> `--cycles must be a positive integer`;
`--interval-seconds -1` rejected; `--duration-seconds 60` -> `unrecognized arguments`; `--cycles 1
--interval-seconds 0` reached directory creation (validation passed). Failure path: importing the module, failing
`prepare()` on a fake binary -> evidence `status: failed`, `cycles_requested: 20`, `cycles_completed: 3`, failure
scrubbed to `<home>`/`<output>`, no `/Users/`, `/home/` or temp path in the file, no `evidence.tmp` left behind
(`commit: null` here because the sandbox blocks `.git`).
`cargo fmt --all --check` -> clean; `cargo clippy --all-targets -- -D warnings` -> clean; `cargo test` -> the same
5 pre-existing sandbox/timing failures (Rust untouched): `adapter::tests::a_hung_adapter_is_terminated`,
`check::irreversible::tests::dependency_gates_go_platformio_and_python`,
`foreman::recovery::tests::a_reused_pid_is_not_signalled`,
`foreman::recovery::tests::recovery_stops_only_the_recorded_worker_before_requeueing`,
`foreman::sitting::tests::sittings_only_show_questions_created_before_them_and_digest_once` (62 passed).
`holt check quick` cannot run here because the sandbox blocks `.git`; both quick checks (fmt, clippy) pass directly.
