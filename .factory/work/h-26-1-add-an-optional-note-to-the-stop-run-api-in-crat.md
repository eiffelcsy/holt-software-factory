---
item: H-26
step: 1
agent: deepseek
updated: 2026-12-07T03:13:23.636185Z
---
Done: `stop_run` takes an optional `note`. With a note it validates an active model build, a non-empty note, and that a worker pid is recorded (`ensure!(run.pid.is_some(), "the worker has no live process yet; try again in a moment")`), then calls the shared `foreman::owner::requeue`: a verified `recovery::stop`, writes `Owner: <note>` to the branch work log, resets `tries` and `retry_note`, changes the same run to `queued`, and calls `owner_start`. Refusing a `starting`/`checking` run with no recorded pid avoids requeueing a run whose old thread could still launch a worker, and leaves its status unchanged. Without a note the old pause-and-interrupt path is unchanged; an unverified worker goes to Needs you. Review fixes: `owner::requeue` is the one requeue path used by `stop_run`, the `failed`/`retry` answer and `request_changes`; the stale worker thread clears only its own `process_token` and returns `Ok(None)` when the run is no longer its own; `foreman/run.rs` treats a check error as another attempt once the run is no longer `checking`. Tests: `redirect_stops_a_running_build_and_requeues_it_with_the_owner_note` (whitespace note rejected, project stays unpaused, same run id and branch merge with `owner_started`, branch work log has `Owner: Keep the helper small`, redispatched prompt has `Retry note: Keep the helper small`) and `redirect_is_refused_until_a_worker_process_is_recorded` (a `starting` run with pid NULL is refused and stays `starting`). Added the H-26 line to SPEC §15. Retry fix: the earlier catch-up had committed conflict markers into `api/mod.rs` and `H-32.md`, so the item records could not be parsed. I rebased the branch onto main again, took `H-32.md` from main, and merged main's `failed`/`retry` arm (owner-agent guard, diagnosis `step` note, `escalate`) onto the shared `owner::requeue(core, run, retry_note.unwrap_or(answer), retry_note.unwrap_or("owner requested retry"), retry_note)`. No conflict markers remain (`git grep '^<<<<<<<'` is empty).
Next: step 2 adds the app Redirect button and the `docs/user-flows.md` Now entry.
Open: this sandbox blocks cargo and has no `holt` on PATH, so neither `cargo fmt/clippy/test` nor `holt check quick` ran after the rebase. The foreman must run them; main's `failed`/`retry` tests (diagnosis step note, escalate) are the most likely to catch a merge slip.

Owner: retry

Owner: retry

Owner: Escalated: retry this step on the frontier model (plan route).

Owner: retry
