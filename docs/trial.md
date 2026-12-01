---
kind: reference
paths: [app/**, scripts/**]
---
# Local trial

Build with `scripts/build-app.sh`; open with `python3 scripts/start-trial.py`.
The native app is `dist/Holt.app`. The launcher uses `trial/state` instead of the normal `~/.holt` state,
registers a small website in `trial/demo`, and leaves it paused. Nothing is pushed to a remote.

## Try the prepared task

1. Open Bridge. Read the pending direction, then Approve.
2. Open Board and select D-1. Read its outcomes and one-step plan.
3. Back in Bridge, Start project. This uses your signed-in Codex CLI and consumes its normal usage.
4. Watch Now for the worker and verification results. The worker uses a separate worktree.
5. Once merged, inspect `trial/demo/index.html` and its Git history. The item becomes built.
6. Approve its release in Bridge to create an explicit local version tag, or leave it waiting.

New idea accepts a title and context. Select it on Board, then **Approve and plan** to request a read-only model
plan; the foreman validates and applies its typed output before scheduling the build. Plan manually remains
available. Direction can be drafted from a brief and still requires approval. Board also offers research and
prioritisation; only approved ideas become work. Health displays measured history.

Direction and Docs save through the daemon and make Git commits. Editing direction pauses the project until its
new draft is approved. Failed runs offer Retry; inspect their worktrees and `.git`-directory check/error logs.

## Verified on this computer

On 2026-12-01, the actual signed-in Codex CLI completed D-1 (About section), D-2 planning, and D-2 building
(semantic local-only footer). All three demo tests passed; both branches merged locally. D-1 was released as
v0.1.0; D-2 was released as v0.2.0. Captured plan/build events are regression fixtures in `crates/adapters/tests/fixtures/`.
The launcher reconnects to this existing demo; the initial D-1 instructions apply to a fresh trial.

## Stop and reopen

Pause all stops new work; existing runs may finish. Stop on a run interrupts it and pauses its project. Start
project resumes interrupted work. Re-run the launcher to reconnect; avoid opening a second window unnecessarily.
To stop the isolated processes, send TERM to the PIDs in `trial/state/app.pid` and `trial/state/foreman.pid` after
pausing. The normal service is separate: `holt foreman install` / `holt foreman uninstall`.

## Current limits

Actual Codex planning/build acceptance passed. Claude/Gemini need their own installation and sign-in before
cross-vendor live acceptance can run. Recorded CLI usage excludes your other sessions and arrives only when
the CLI reports it; wall-clock and per-run token limits also bound work.

Pacing/reserves, sittings, typed stage orchestration, measured health, local PR-queue integration, device locks
and process-identity recovery now have implementations and targeted checks. Live remote-host acceptance,
physical device acceptance, complete native flow/visual acceptance and signed updates remain pending
in the milestone records. Unknown manifest formats ask conservatively. Guarded paths fall back to owner review
if a different signed-in adapter is unavailable. Review a project's detected check commands before starting it.

The project selector also contains **holt**, an isolated self-hosting clone. H-14 was built there by the real
Codex worker and merged after full foreman verification and an authorized review. Both trial projects are left
paused for inspection. Closing the window leaves Holt available from the native tray; Quit Holt exits the UI.

Now offers **Review yourself** when a model review is still queued. Read the diff, enter a review note and approve;
Holt binds the approval to that exact diff and still runs its merge and irreversible-change checks.
