# Holt software factory — handoff to the next coding harness

Prepared 2026-12-01 on the owner's Mac. Read this before changing or starting anything.

## What the owner wants

Continue implementing the remaining Holt milestones until the application is useful and reliable enough for
the owner to inspect. The owner authorized implementation, local builds/tests, necessary task approvals and
real-agent acceptance work. They authorized a **new private GitHub test repository** for live host acceptance.
They selected **Antigravity CLI instead of Gemini CLI** as the second coding agent because their Codex usage
is ending. The immediate request is a handoff to another harness with access to these local files.

Use this checkout; do not reclone or reset it. Preserve the owner's project history and pending tasks.
Do not claim all milestones are complete. Signing, visual acceptance and hardware checks remain incomplete.

## Checkout and critical state

- Repository: `/Users/shiangking/Documents/ChatGPT/softwarefactory/holt-software-factory`
- Expected branch: `codex/local-preview` (verify).
- Latest committed checkpoint: `209cd0d` — review JSON schemas/recovery/pacing fixes.
- **A substantial implementation after that commit is UNCOMMITTED**, including new files. It passed the
  checks below. Review `git status`, `git diff`, and untracked source files; never discard or overwrite them.
- The installed app and release binaries lag portions of the source. Rebuild and safely restart before
  claiming the latest changes are available in the UI.
- `trial/`, `target/`, `dist/` are local artifacts, normally ignored by Git. Preserve them; they contain live
  acceptance repositories, installed CLIs, databases and model worktrees.
- `/private/tmp` holds temporary acceptance state/scripts and may disappear after a reboot. Preserve needed
  evidence in the repo's acceptance record before cleaning up. Do not commit databases/auth files.

Read `AGENTS.md`, `.factory/root-instructions.md`, `SPEC.md` (especially §15), `docs/architecture.md`,
`docs/building.md`, `docs/trial.md`, `docs/user-flows.md`, and `.factory/items/H-*.md`.
The milestone evidence and trial docs are **stale**: they still describe work now implemented and host tests
now passed. Update them from verified evidence, keeping genuinely unfinished checks open.

Repository conventions: deterministic orchestration/gates in core; vendor behavior in adapters; no new
dependencies without authorization; concise spec plan before changes; effort S/M/L, not time estimates.
No subagents were used. Do not start delegation unless the owner or applicable instructions request it.

## Architecture

Rust workspace: `crates/holt` is core/CLI/foreman; `crates/adapters` contains separate coding-agent, GitHub,
and notification executables. The native Tauri app has a separate workspace in `app/src-tauri`; its frontend
is plain JS in `app/src/main.js`, with no frontend bundler required.

The **foreman is deterministic Rust code**, not a model. It owns scheduling, account pacing, worker processes,
checks, Git worktrees, reviews, merge queues, releases, recovery, and SQLite state. Agent CLIs perform bounded
build or read-only proposal/review stages through a normalized external adapter protocol. `.factory` plans and
work logs live in Git; operational state lives in each `HOLT_HOME/state.db`. App/CLI use a Unix socket.
Workers do not write main directly. Review output is `{pass, findings[]}`; other stages have separate schemas.

## Implemented since 209cd0d (currently uncommitted)

1. **H-6 owner workflows:** conservative Python dependency parsing (PEP 621/Poetry), irreversible Decision
   trailers, configurable deterministic audit sampling, splitting a failed step while preserving completed
   steps/outcomes/later steps, and submitting committed owner branches through isolated checks and merge gates.
   CLI/API/UI entry points added. Owner submissions never retry as model builds. Take/give applies to unfinished
   steps and stops verified old processes. Integration tests cover success/failure/stop and S/L splits.
2. **Verification recovery:** check subprocess identity and process group recorded through the existing hidden
   worker handshake; bounded check duration/output; stopped verification cannot normally advance to merge.
   See the two code-review concerns below before considering this finished.
3. **H-9 health:** configured `dead_code`/`complexity` check levels, explicit failure metrics/questions, overhead
   research-interval stretching, and stricter review after missed audits/repeated reverts. This uses project
   tools, not a universal AST analyzer. Failure metrics count builds rather than planning/review failures.
4. **Queue/pacing:** dependent prioritisation may finish an existing research batch beyond soft pace while
   retaining hard caps/reserves/cooldowns; scheduler calculates earliest pacing eligibility instead of sleeping
   until reset; build queue reasons; cancellation of queued proposal stages (not arbitrary builds/reviews).
5. **GitHub:** require a nonempty completed check set before merging a PR; empty check rollup is pending.
6. **Desktop/setup:** reconnecting an agent preserves custom adapter/accounts/limits; optional Gemini and
   Antigravity connection actions; owner-submit/split actions; `holt ui` locates the app.
7. **Adapters:** new `holt-agent-antigravity` for official `agy` CLI; Gemini pretty-JSON parsing/read-only mode
   compatibility. Both have tests; Antigravity is the selected live second agent.
8. **Packaging:** build/sign outside synced Documents to avoid FinderInfo/code-sign corruption, install a
   verified ad-hoc signed app to `~/Applications/Holt.app`, and produce `dist/Holt-local.zip`.
   Launcher prefers installed app and includes trial CLI directories in PATH.

No new Cargo dependencies were added.

### Code-review concerns identified just before handoff, NOT yet fixed

- `owner::submit`'s background thread in `crates/holt/src/foreman/owner.rs` unconditionally sets the run back
  to `checking` after creating its worktree. An immediate Stop before that line could be overwritten.
  Remove the redundant state reset and require the current state to remain checking before advancing.
- `run::check_inner` in `crates/holt/src/foreman/run.rs` unconditionally records a PID then releases the
  handshake. Guard that registration against an already interrupted/cancelled run, so a Stop just before
  process registration cannot be followed by a newly executing check. Determine allowed states from all
  callers (including merge verification); add a meaningful deterministic regression.
- Adapter `main_for` now uses a streaming JSON deserializer for Gemini/Antigravity to support pretty JSON.
  It currently propagates malformed/non-JSON input errors, while the adapter contract says unknown lines
  should be ignored. Review resilience without breaking multiline JSON support; test mixed diagnostic/JSON
  output if changing it.

These are review findings, not reproduced production failures. Existing tests are green but do not prove
those narrow interleavings safe.

## Verification actually completed

Most recent full checks, immediately before handoff:

```sh
cd /Users/shiangking/Documents/ChatGPT/softwarefactory/holt-software-factory
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test --workspace
node --experimental-vm-modules --test app/tests/main.test.mjs
```

**83 Rust tests and 6 frontend bridge/action tests passed.** Full Rust output is currently
`/private/tmp/holt-milestones-tests.log`. Native formatting/clippy and final packaging need another pass after
the latest adapter/queue changes:

```sh
cargo fmt --manifest-path app/src-tauri/Cargo.toml --all --check
cargo clippy --manifest-path app/src-tauri/Cargo.toml --all-targets -- -D warnings
scripts/build-app.sh
```

An earlier execution of the revised packaging script successfully installed and verified
`/Users/shiangking/Applications/Holt.app`, but it predates some current source changes.
No complete interactive/visual native-app pass has been performed. A local-file browser action was blocked
by browser URL policy; do not bypass that policy using another browser surface or a local HTTP proxy.

## Antigravity is installed and already authenticated

- Official `agy` CLI **1.5.21** installed/checksum verified using the official installer.
- Executable: `trial/tools/antigravity/agy`; installer also placed `~/.local/bin/agy`.
- Existing account sign-in worked: bounded read-only probes returned SUCCESS, including streaming input/output.
- `agy models` succeeded. Live review route uses `antigravity:gemini-3.8-flash-medium`.
  Model names can change; inspect actual available models if needed.
- Adapter binary: `target/release/holt-agent-antigravity`.
- `agy -p` requires a prompt argument; do not pass bare `-p` followed by flags.
- Adapter uses `--input-format stream-json --output-format stream-json --sandbox --mode plan` for read-only
  stages (`accept-edits` for builds), optionally `--model`.
- Stdin: one JSON line `{"event":"user","message":{"content":"FULL PROMPT"}}`.
- Final output: `{"event":"result","result":{"status":"SUCCESS","response":"...","usage":{...}}}`.
- Official docs: https://antigravity.google/docs/cli/headless/ and
  https://antigravity.google/docs/cli/reference .
- Optional Gemini CLI 0.71.1 is installed in `trial/tools/gemini/node_modules/.bin/gemini`, but the owner
  superseded that selection. Do not ask them to sign in to Gemini again.
- Never print credentials or copy auth stores into the repo. The CLIs manage their own sign-in.

Running Antigravity as the development harness and connecting it as a worker inside Holt are separate things.
You can finish this repository directly from Antigravity even if Codex account capacity is exhausted.

## Two separate running environments — do not confuse them

### Owner's native trial

- State: `trial/state`; socket `trial/state/holt.sock`; PIDs in `app.pid`, `foreman.pid`; logs in that directory.
- Projects: `demo` at `trial/demo`, and `holt` at `trial/selfhost` (isolated self-hosting clone).
- **Both projects are paused at handoff**. I paused demo to prevent new Codex use during transfer.
- Demo queued research run **9** and prioritise run **10** are preserved. They were user-requested; do not
  delete/cancel them arbitrarily. No active model worker was present in this environment at the last check.
- D-1 About, D-2 footer and D-3 back-to-top were built/merged with real Codex. D-3 recovered through real
  review; four demo Node tests pass. Releases v0.1.0/v0.2.0 exist; D-3 release may still await approval.
- Installed UI/daemon may still be old builds. Reopen safely after final build with
  `python3 scripts/start-trial.py`. It preserves project history/pause state and starts no model calls itself.
- Before restarting: inspect active runs, verify each PID command belongs to this trial, and do not kill an
  unrelated service. Replacing a binary does not upgrade an already running process.
- Main trial has not been automatically switched to Antigravity. When connecting it, set explicit stage routes
  if retaining Codex builds: default agent order is a BTreeMap and adding Antigravity can change default choice.

### Disposable real GitHub / cross-agent acceptance

- GitHub repo: **https://github.com/shiangking/holt-acceptance-20261201-175819** (private, authorized).
  Only disposable fixture data was uploaded, not Holt source or user secrets.
- Local repo: `trial/github-acceptance/repo`.
- Metadata: `trial/github-acceptance/meta.json`.
- **State home: `/private/tmp/holt-live-acceptance-20261201`**, also stored in
  `trial/github-acceptance/home-path`. Short path is required by macOS Unix socket length limits.
- PID/socket/log: `foreman.pid`, `holt.sock`, `foreman.log` under that state home.
- **Project `acceptance` is paused at handoff**, with no active worker at the final check.

Proven live acceptance:

- Real GitHub issue #1 imported as untrusted idea R-1, direct owner edit rejected; actual Codex plan run1 passed.
- Owner implementation submitted as run3, checked and merged through the real GitHub adapter.
- PR #2: https://github.com/shiangking/holt-acceptance-20261201-175819/pull/2
- Successful CI: https://github.com/shiangking/holt-acceptance-20261201-175819/actions/runs/46622423290
- Published release: https://github.com/shiangking/holt-acceptance-20261201-175819/releases/tag/v0.1.0
- Publication row status `done`; issue #1 closed automatically.
- Actual Codex research run4 and prioritise run5 merged; R-2 became considering with an owner idea question.
  Research did not auto-approve implementation.
- Direction run6 was cancelled while queued to reserve capacity; real direction acceptance is still pending.

**Cross-agent test blocked at the final inspection:**

- R-3: add “Run local checks before submitting a pull request.” to README plus a built-in Node regression.
- Codex build **run7 completed checks and is `waiting_review`**.
- Antigravity general review **run8 ended `needs_owner`** on branch `stage/8-review`, with summary
  **`EOF while parsing a value at line 1 column 0`**. This appeared during handoff preparation and has not
  been diagnosed. Inspect the stage/agent stdout, stderr and prompt handling under the scrubbed worker
  environment. Successful standalone probes do not establish that the full Holt integration works.
- README is guarded; successful acceptance must show **two separate Antigravity passes: general and security**,
  followed by run7 merged and fixture `node --test` passing. Review table remained empty after run8 failed.
- No owner fallback review approval was used for R-3. Do not fabricate success or replace the cross-vendor
  review with owner approval just to make acceptance green.
- Fixture routes build/plan/direction to Codex and review to `antigravity:gemini-3.8-flash-medium`; merge is now
  local (the separate real PR/publication workflow above already passed).
- Fix the adapter/integration failure, then use the failed review question's retry flow and resume when ready.
  Do not create another R-3 or requeue the already verified build. All projects are paused; no model worker
  remained active at the final handoff check.
- Existing Codex account pacing must be respected. Do not reset learned usage/limits to force a start.
- Worker environments are scrubbed; the real review is also testing that Antigravity auth works under the
  daemon environment, beyond the already successful standalone probes.

## Safe local API inspection/resume

Use absolute paths or run from this checkout. Each command opens one short-lived socket request.

```python
import json, socket
from pathlib import Path
ROOT = Path('/Users/shiangking/Documents/ChatGPT/softwarefactory/holt-software-factory')
HOME = Path((ROOT / 'trial/github-acceptance/home-path').read_text().strip())
# For the owner's trial instead: HOME = ROOT / 'trial/state'
def call(method, params=None):
    with socket.socket(socket.AF_UNIX) as conn:
        conn.settimeout(30)
        conn.connect(str(HOME / 'holt.sock'))
        conn.sendall((json.dumps({'id': 1, 'method': method, 'params': params or {}}) + '\n').encode())
        response = json.loads(conn.makefile().readline())
    if not response['ok']:
        raise RuntimeError(response['error'])
    return response['result']
print(json.dumps(call('status'), indent=2))
print(json.dumps(call('runs'), indent=2))
# After inspecting the live acceptance runs, when ready:
# call('resume', {'project': 'acceptance'})
```

Read-only SQLite inspection is useful for `review`, `publication`, `event`, `usage`, and `account_state`.
Do not directly mutate SQLite operational state to bypass gates. API `pause`, `stop_run`, `cancel_stage`,
`merge_owner`, `split`, `answer` etc. are implemented in `crates/holt/src/api/mod.rs`.

Temporary helpers in `/private/tmp` are useful references but many are **one-shot**. Read before using:
`holt-cross-agent.py` creates R-3; `holt-live-plan.py` imports/plans/submits work; do not rerun either wholesale.
`holt-agy-upgrade.py` restarts only the acceptance daemon and asserts no active runs first; it supplies PATH
for Antigravity. Old `holt-reopen.py` includes stale hardcoded commits and should not be reused wholesale.

## Recommended next steps

1. Inspect the working tree and both environments. Confirm the paused state and diagnose run8's empty/invalid
   review output (`EOF while parsing a value at line 1 column 0`).
2. Finish the in-progress Codex→Antigravity guarded-review acceptance, fixing actual failures through the
   pipeline without rebuilding run7 unnecessarily. Save sanitized evidence and pause the fixture when done.
3. Resolve the narrow verification-stop races/parser resilience concerns above and rerun appropriate checks.
4. Update `.factory/checks/local-acceptance.md`, relevant H-6/H-7/H-8/H-9/H-10/H-12 records, roadmap views, and
   trial docs. H-12 has actual host evidence now; H-4's mid-step agent-switch acceptance is different from
   cross-vendor review and remains unproven. Commit coherent checkpoints after review/tests.
5. Build/package current app; safely upgrade the owner's trial daemon/UI preserving all history and queues.
   Leave projects paused for inspection unless intentionally running authorized acceptance work.
6. Continue remaining milestones with evidence. Native flow/visual acceptance, genuine unattended soak,
   Developer ID/notarisation/updater configuration, and physical-device testing remain open. No Developer ID
   identity or serial test device was available. Cloud runners remain a later extension.

Be candid about limits: 83 automated tests do not prove visual flows, physical hardware, long unattended
operation, provider failover, or a mid-step agent switch. Source changes alone do not mean the running app
has been upgraded. Give the owner a concise usable checkpoint with exact remaining prerequisites.
