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

New idea accepts a title and context. Select the idea on Board, then Plan a contained task to supply an outcome.
The preview creates an owner-written S step. Automatic model planning and research are not implemented yet.
Direction and Docs save through the daemon and make Git commits. Editing direction pauses the project until its
new draft is approved. Failed runs offer Retry; inspect their worktrees and `.git`-directory check/error logs.

## Stop and reopen

Pause all stops new work; existing runs may finish. Stop on a run interrupts it and pauses its project. Start
project resumes interrupted work. Re-run the launcher to reconnect; avoid opening a second window unnecessarily.
To stop the isolated processes, send TERM to the PIDs in `trial/state/app.pid` and `trial/state/foreman.pid` after
pausing. The normal service is separate: `holt foreman install` / `holt foreman uninstall`.

## Current limits

This preview has a tested local worker/check/merge path. The acceptance suite uses deterministic fake workers;
a real Claude → Codex switch and overnight real-agent acceptance have not been performed. Codex is detected and
signed in here; Claude/Gemini require their own installation and sign-in. Parser support uses documented events;
usage caps can react only when the CLI reports usage. A wall-clock timeout also stops stalled runs.

Advanced pool pacing/reserves, scheduled batches/digests, automatic planning/research, health actions, host PRs,
device locks, complete restart/orphan recovery, tray UI, and signed updates remain open. Unknown manifest formats
ask conservatively. Guarded paths ask for an owner review. This is a supervised local trial, not an unattended
production factory. Adding another project runs its own configured check commands; review detected commands first.
