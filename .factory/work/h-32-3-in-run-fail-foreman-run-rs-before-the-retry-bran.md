---
item: H-32
step: 3
agent: deepseek
updated: 2026-12-07T03:15:00Z
---
Done: `run::fail` now compares the first failing check's named files with `git::changed_files(branch, main)`; when they are all outside the diff it sends the run to `needs_owner` and queues `diagnose` through `stage::enqueue` as auto work. Request building moved into `stage::diagnose_request`, reused by the API and the auto path. Foreman test `a_diagnosed_main_bug_holds_the_run_until_its_bug_is_built` now drives a real outside-diff check failure: it asserts the run is `needs_owner` with tries <= 1 (no blind retry), a stored `main_bug` diagnosis, then a `bug: true` item plus hold, and that the run only dispatches after that bug is built. Fixture fix: the failing check lives in `quick` only (`standard: []`), because `resume` runs `standard` on main and would otherwise refuse before the build starts. Rerun fixture: the held step's worker stamps a per-process work-log line (and T-2 drops `result.txt`) so the re-dispatch after the bug is built passes the work-log and rebase guards instead of retrying to `needs_owner`.
Next: Build step 4 (the app Diagnose button, app test and `docs/user-flows.md` line).
Open: Blocker: this sandbox has no `holt` binary and no `cargo` on PATH (only `git` is permitted), so `holt check quick` and `cargo fmt/clippy/test` could not be run here; the foreman must run them. Evidence to run: foreman test `a_diagnosed_main_bug_holds_the_run_until_its_bug_is_built` covers done_when 4, and `cargo test` covers the rest of step 3.
