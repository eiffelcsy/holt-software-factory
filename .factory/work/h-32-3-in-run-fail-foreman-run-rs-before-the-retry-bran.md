---
item: H-32
step: 3
agent: deepseek
updated: 2026-12-06T08:00:00Z
---
Done: `run::fail` now compares the first failing check's named files with `git::changed_files(branch, main)`; when they are all outside the diff it sends the run to `needs_owner` and queues `diagnose` through `stage::enqueue` as auto work. Request building moved into `stage::diagnose_request`, reused by the API and the auto path. Foreman test (1) now drives a real outside-diff check failure and asserts the run is not blindly retried (needs_owner, tries <= 1) before the bug is filed and later dispatched. Fixture fix: the failing check lives in `quick` only (`standard: []`), because `resume` runs `standard` on main and would otherwise refuse before the build starts.
Next: Run `holt check quick` and the standard suite, then build step 4 (app Diagnose button).
Open: Blocker: no `holt` binary (or cargo) is available on PATH in this sandbox, so `holt check quick` and the foreman suite could not be run here; the foreman must run the checks.
