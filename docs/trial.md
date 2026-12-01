---
kind: reference
paths: [app/**, scripts/**]
---
# Local trial

Build with `scripts/build-app.sh`; open with `python3 scripts/start-trial.py`.
The verified installed app is `~/Applications/Holt.app`; the distribution copy is `dist/Holt.app`. The launcher uses `trial/state` instead of the normal `~/.holt` state,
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

On 2026-12-01, the actual signed-in Codex CLI completed D-1 (About section), D-2 planning/building (semantic local-only footer), and D-3 (back-to-top with real Codex review and recovery). Four demo tests pass; D-1 (`v0.1.0`) and D-2 (`v0.2.0`) are tagged locally. Captured plan/build events are regression fixtures in `crates/adapters/tests/fixtures/`.
In the private GitHub acceptance fixture (`shiangking/holt-acceptance-20261201-175819`), real Codex planning, `research`, `prioritise`, owner-branch PR/CI/release (`v0.1.0`, issue `#1`), and cross-vendor guarded review (Codex build → Antigravity `agy` 1.5.21 general + security passes → local merge + passing `node --test`) all completed.
The launcher reconnects to the existing `demo` and `holt` trial projects; the initial D-1 instructions apply to a fresh trial.

## Stop and reopen

Pause all stops new work; existing runs may finish. Stop on a run interrupts it and pauses its project. Start
project resumes interrupted work. Re-run the launcher to reconnect; avoid opening a second window unnecessarily.
To stop the isolated processes, send TERM to the PIDs in `trial/state/app.pid` and `trial/state/foreman.pid` after
pausing. The normal service is separate: `holt foreman install` / `holt foreman uninstall`.

## Current limits

Actual Codex planning/build/research/prioritise/review, GitHub PR/release host integration, and Antigravity (`agy`) cross-vendor guarded review passed in local/private acceptance. Claude and Gemini are not required for the trial when using Codex + Antigravity; `holt-agent-claude` remains unverified against a live CLI. Recorded CLI usage excludes your other sessions and arrives only when the CLI reports it; wall-clock and per-run token limits also bound work.

Pacing/reserves, sittings, typed stage orchestration, Python/Go/PlatformIO/npm/Cargo manifest gates, failed-step splitting, owner-branch submission, measured health/complexity checks, local PR-queue integration, device locks, and process-identity recovery all have implementations and automated tests. Native rendering/navigation, live direction drafting, health refactoring and owner/split/release workflows now pass acceptance. H-4 mid-step agent switching, full OS interaction acceptance, unattended overnight soak, physical device acceptance, Developer ID signing/notarisation, and signed updates remain open in the milestone records. Unknown manifest formats ask conservatively. Guarded paths fall back to owner review if a different signed-in adapter is unavailable. Review a project's detected check commands before starting it.

The project selector also contains **holt**, an isolated self-hosting clone. H-14 was built there by the real
Codex worker and merged after full foreman verification and an authorized review. Both trial projects are left
paused for inspection. Closing the window leaves Holt available from the native tray; Quit Holt exits the UI.

Now offers **Review yourself** when a model review is still queued. Read the diff, enter a review note and approve;
Holt binds the approval to that exact diff and still runs its merge and irreversible-change checks.


## Design UI checkpoint

The app now includes the holt-ui instruments: Bridge animated engine and decisions, Board map plus lifecycle
columns, Usage clock dials, Now traces/queue, Health history and Direction radar. The `?` button explains each
screen. Pausing freezes the engine; Reduce Motion stops animations. Usage capacities remain labelled estimates
until learned, and traces show only actual provider reports. Setup has account reserve/owner-hour and device
controls; Add project walks through folder, config, direction, standard checks and share without starting work.
Unsaved direction/document drafts survive navigation. The menu-bar glyph opens a compact quick view; right-click
retains Show/Pause/Quit. Closing the main window keeps the tray alive. This local build remains ad-hoc signed.

## Workflow and navigation checkpoint — 2026-12-02

Board cards, the selected preview and idea titles open their item. Run references open model/account/status,
review and retained check/work-log details. Bridge instruments and keyboard-accessible engine stages lead to
the relevant view. Start now and adjacent controls stay compact. A hard provider cooldown shows its local
reset time; Start now is disabled only when every configured eligible account is cooling down.

Reviews now inspect the exact verified implementation commit and receive the current and later steps.
A later documentation step is not required prematurely. Re-review checks an existing branch without a new
coding run; a clean, head-bound verification receipt keeps a foreman-recorded work log valid.
Live direction approval and a measured health/refactor loop passed; current evidence and remaining external
checks are in `.factory/checks/local-acceptance.md`.
