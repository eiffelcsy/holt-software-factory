---
kind: reference
paths: [app/**, scripts/**]
---
# Local trial

Build with `scripts/build-app.sh`; open with `python3 scripts/start-trial.py`.
The verified installed app is `~/Applications/Holt.app`; `dist/Holt.app` links to that copy to avoid synced-folder
metadata invalidating its signature. `dist/Holt-local.zip` contains the standalone bundle.
The launcher uses `trial/state` instead of the normal `~/.holt` state,
registers a small website in `trial/demo`, and leaves it paused. Nothing is pushed to a remote.

## Try the prepared task

1. Open Next. Read the pending direction, then Approve.
2. Open Board and select D-1. Read its outcomes and one-step plan.
3. Back in Next, Start project. This uses your signed-in Codex CLI and consumes its normal usage.
4. Watch Now for the worker and verification results. The worker uses a separate worktree.
5. Once merged, inspect `trial/demo/index.html` and its Git history. The item becomes built.
6. A fresh trial asks no release question (`holt init` writes `release: false`). To try the release gate, set
   `release: true` in `trial/demo/.factory/config.yaml`; Next then offers the release, which creates a local tag.

New idea accepts a title and context, opens the item and shows Holt's take when the cheap model answers. **Build**
requests a read-only model plan; the foreman validates and applies its typed output before scheduling the build. Plan manually remains
available. Direction can be drafted from a brief and still requires approval. Board also offers research and
prioritisation; only approved ideas become work. Health displays measured history.

Automatic research is opt-in per project by adding `research: {every_seconds: N, idea_floor: N}` to
`.factory/config.yaml`. When fewer than `idea_floor` ideas are waiting and the interval has elapsed,
the research route proposes up to ten ideas; issue import also adds ideas. Every generated idea goes to
**Needs you** with approve / reject controls. Approval alone starts read-only planning;
the validated plan then enters the normal build, review, merge and optional release queue.

Set **Settings → Workers & autonomy → Maximum active workers** from 1 to 32. This is a global cap across
build and proposal stages, not extra provider quota: provider cooldowns, optional owner budgets, devices and GitHub
checks can still make fewer active. Raising it increases concurrency and total token consumption; it
does not reset or multiply any subscription allowance. The same route may reuse one account only as
provider limits and optional owner budgets permit, while multiple enabled accounts/connections can be pooled.

Direction and Docs save through the daemon and make Git commits. Editing direction pauses the project until its
new draft is approved. Failed runs offer Retry; inspect their worktrees and `.git`-directory check/error logs.

## Verified on this computer

On 2026-12-01, the actual signed-in Codex CLI completed D-1 (About section), D-2 planning/building (semantic local-only footer), and D-3 (back-to-top with real Codex review and recovery). Four demo tests pass; D-1 (`v0.1.0`) and D-2 (`v0.2.0`) are tagged locally. Captured plan/build events are regression fixtures in `crates/adapters/tests/fixtures/`.
In the private GitHub acceptance fixture (`shiangking/holt-acceptance-20261201-175819`), real Codex planning, `research`, `prioritise`, owner-branch PR/CI/release (`v0.1.0`, issue `#1`), and cross-vendor guarded review (Codex build → Antigravity `agy` 1.5.21 general + security passes → local merge + passing `node --test`) all completed.
The launcher reconnects to the existing `demo` and `holt` trial projects; the initial D-1 instructions apply to a fresh trial.

## Stop and reopen

Pause all stops new work; existing runs may finish. Stop on a run holds only that step through a Needs you
card and does not pause the project; Resume on the card continues from the work log. Re-run the launcher to
reconnect; avoid opening a second window unnecessarily.
To stop the isolated processes, send TERM to the PIDs in `trial/state/app.pid` and `trial/state/foreman.pid` after
pausing. The normal service is separate: `holt foreman install` / `holt foreman uninstall`.

## Current limits

Actual Codex planning/build/research/prioritise/review, GitHub PR/release host integration, and Antigravity (`agy`) cross-vendor guarded review passed in local/private acceptance. Claude and Gemini are not required for the trial when using Codex + Antigravity; `holt-agent-claude` remains unverified against a live CLI. Recorded CLI usage excludes your other sessions and arrives only when the CLI reports it; wall-clock and per-run token limits also bound work.

Pacing/reserves, sittings, typed stage orchestration, Python/Go/PlatformIO/npm/Cargo manifest gates, failed-step splitting, owner-branch submission, measured health/complexity checks, local PR-queue integration, device locks, and process-identity recovery all have implementations and automated tests. Native rendering/navigation, live direction drafting, health refactoring and owner/split/release workflows now pass acceptance. H-4 mid-step agent switching is proven for deterministic adapters by `a_second_vendor_resumes_the_exact_step_worklog_after_a_limit` in `crates/holt/tests/foreman.rs`; the live Claude/Codex/Gemini switch remains open. Full OS interaction acceptance, live-model overnight calibration (the bounded deterministic soak is recorded under `docs/evidence/`), physical device acceptance, Developer ID signing/notarisation, and signed updates remain open in the milestone records. Unknown manifest formats ask conservatively. Guarded paths fall back to owner review if a different signed-in adapter is unavailable. Review a project's detected check commands before starting it.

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

## Models and reliability — 2026-12-02

Open **Models**. The searchable directory follows Magpie’s provider rail: OpenAI, Google, Anthropic and
custom connections. Connected providers come first, and each row shows connection state, reported version,
project routes, accounts and reserve. Shipped presets are limited to Codex, Antigravity, Gemini CLI and Claude
Code. **Add** configures a preset without creating a second connection-button area.

On/Off is saved immediately. Off excludes the connection from new build, planning, research, prioritisation and
review routing while retaining its adapters, accounts, quotas, routes and running work. Specific model names come
from project routes; CLI defaults are labelled. **Info** shows the reported version, sign-in state, accounts and
login command. Checking status makes no model request. Normal Bridge and Board refreshes do not run CLI probes.

### Execution and account controls

Both subscription and custom API models run and retry approved work. Split mode requires an action for new
planning/research; Full mode also enables those automatic workflows. Provider limits always apply.

Open **Workspace settings** to set tokens per attempt, model rounds, API output tokens, task/request/connection
timeouts, request retries, unknown-reset delay, task attempts and parallel workers. Zero leaves optional caps
unset. API output zero omits max_tokens and uses the provider default. CLIs may apply their own defaults.
Existing explicit execution settings survive upgrades.

In **Routing**, enable optional token-window budgets and edit every capacity, or set a monthly USD budget.
USD budgets need model prices or provider dollar reporting. Token budgets count measured input plus output.
These are owner budgets, not provider quotas; concurrent requests may overshoot a start-time budget check.
Legacy guessed windows, reserves and percentages never block a start. Real cooldowns use provider resets or
Retry-After; missing resets use the chosen short recheck delay (default 30 seconds). Billing/auth failures stop
with a clear error. Interrupted streams and exhausted turn caps are failures.

### Bring your own API

Open Models → **Custom model** and enter:

- an OpenAI-compatible HTTPS endpoint, normally the vendor's `/v1/chat/completions` URL;
- the provider's exact model ID;
- the API key.

The key is stored in your login macOS Keychain. Holt's YAML contains only a Keychain locator. Runs go through
the `opencode` CLI (`brew install opencode`), which reads the key from the worker's environment. Read-only stages
deny edits; builds allow edits and only the step's shell allowlist; web fetch and paths outside the worktree are
denied. The API sees the prompt and the repository files opencode reads; review the endpoint before routing private
code there. A new connection runs only the stages it is routed to (build when unrouted); **Edit** on its row ticks
which stages it may run and sets an optional price (USD per million input and output tokens) that gives each run a
dollar cost. The connection dialog can assign build or build/review routes,
or save the connection without changing routes.

The API key is absent from the app's config, logs, usage database and Git. It is passed to the local adapter only
while a request is running. A custom endpoint is trusted with the prompt content sent there; use a provider whose
data policy you accept. Local endpoint testing validates URL/Keychain presence and makes no paid model request.
The custom row’s **Test** button reports only Keychain presence and the endpoint host. **Remove** deletes the
connection, its pacing account and its Keychain item. Saving a connection for selected stages merges those
project routes with the existing route map; it does not replace unrelated build or review choices.

The local reliability soak uses its own disposable repository, home and copied binary. It alternates enabled
fixture connections, runs checks/reviews/merges/releases, and periodically restarts the daemon. It never calls
Codex, Antigravity or another model. The cycle count is the only bound; a longer soak is a larger `--cycles`:

```sh
python3 scripts/soak-local.py --output "$PWD/trial/soak-new" \
  --cycles 20 --restart-every 5 --interval-seconds 0 \
  --evidence "docs/evidence/soak-<date>.json"
```

The output directory must be new. Read its `summary.json` for status, cycle count, restarts and errors; `soak.pid`
identifies the controller. TERM stops it and its own daemon. `--evidence` writes a scrubbed copy to
`docs/evidence/soak-<date>.json`: status, cycles requested/completed, restarts, failures, the Holt commit and the
binary sha256, with home and output paths replaced by placeholders and no absolute paths, written atomically and
also on failure. `python3 scripts/soak-local.py --self-test` checks that writer without a daemon. Extended local
execution and live-provider calibration are separate checks; neither is inferred from a soak run.

## Usage and routing — 2026-12-02

Usage now has two routing/request panels adapted from Magpie. **Routing · live and recent** shows the latest
actual run records, the selected or requested connection and current status. A queued or waiting run explains its
provider capacity reason inline and in Now. **Requests · reported usage** lists the latest actual CLI usage
reports with run, account and reported input/output tokens. It shows reported samples only, not invented
throughput.

Account selection now prefers the subscription furthest below its window before falling back to the original
pacing/reset order; paid USD accounts remain last. Selection still respects hard windows, monthly caps, reserves,
cooldowns, owner hours, model enablement and the stage route. Existing run controls and merge/release gates are
unchanged.

## Subscription meters — 2026-12-02

Usage reads Codex’s current subscription percentages and reset times through the signed-in CLI’s
`account/rateLimits/read` service, cached for 30 seconds. No coding run is started. The 5h and 7d meters
and clock dial show provider percentages, source and fetch time; expired readings request refresh.
Sign-in/network failures show unavailable rather than zero. Other adapters currently show unavailable.
The request ledger and configured token budgets remain Holt-only accounting, separate from subscription
usage; these estimates never impose scheduler quotas. Named pacing profiles do not select different CLI logins.

## Usage overview and routing layout — 2026-12-02

Usage keeps the clock dials above a Magpie-style Overview: provider allowance cards, Used/Left,
24-hour/7-day/30-day activity filters, call/token totals, daily bars and model/account tables.
Calls count distinct Holt runs with usage reports, not hidden CLI HTTP requests. Allowances include
external subscription use; activity is Holt-only across projects. Missing quotas/costs remain unavailable.
Raw request and routing records expand below the overview.

Models uses stage pills above the source → Holt → connection diagram. Dashed paths and Holt packets
animate only assigned starting/running workers while the project is unpaused, and respect Reduce Motion.
Queued/checking work does not animate. Route groups start compact; expand a row to edit and save its
ordered connections/model IDs. Automatic and different-vendor policies remain labelled.

## Add an API provider — 2026-12-02

Open **Models → + Add provider** at the top. Enter a connection name, HTTPS base URL
(for example `https://provider.example/v1`), exact model ID and API key. A full
`/chat/completions` endpoint also works. Holt appends `/v1/chat/completions` to a bare
host, or `/chat/completions` to an existing base path. This is the OpenAI-compatible
chat-completions protocol; other native provider protocols are not implied.

The default saves the connection without changing project routes. Alternatively select
build, build/review, planning, review or both. The new provider appears immediately under Custom connection;
expand a route group to select it later. API keys stay in macOS Keychain. Custom APIs
support proposal/review stages and coding builds. The Test action
checks local configuration/Keychain presence without making a paid request.

Custom API builds provide list/read/write/edit tools and a command tool for tests. Commands run in a
macOS sandbox with writes restricted to the step's worktree and a private temporary directory.
Network access, host credentials and Git metadata are unavailable to commands. Install dependencies
beforehand; the foreman records commits and independently verifies/merges the result. Tool output,
file sizes, command duration, model turns and tokens are bounded. Tokens are reported after every
provider response.

### Autonomous GitHub shipping

The trial demo is connected to the private
[`shiangking/holt-demo-autonomous-20261202`](https://github.com/shiangking/holt-demo-autonomous-20261202)
repository. Its project config uses `git.merge: pr` and the installed `holt-host-github` adapter.
Builds use the configured custom-model route, model review runs at the exact verified branch head,
and Holt opens a pull request only after local verification. The remote CI check must complete
successfully at the recorded head before Holt merges the PR. Merge updates local `main`; the release
approval then pushes the release commit and tag, creates the GitHub release and closes linked issues.
The GitHub CLI login stays in its own credential store and is not exposed to worker commands.

### Stable Keychain access

Custom API keys are stored through Apple's system Security tool, so rebuilding Holt's ad-hoc-signed
app or foreman no longer changes the Keychain trust identity. macOS may prompt once when an existing
legacy item is migrated; new and migrated items can then be read by normal Holt requests without a
password prompt. Status and **Test** inspect Keychain metadata and never read the key. Credentials
remain out of configuration, command arguments, logs and worker environments.

### Operating notes

- **Two environments.** The trial uses `trial/state`. The live GitHub acceptance uses its own state home,
  named in `trial/github-acceptance/home-path`. It sits under `/private/tmp` because macOS limits Unix
  socket path length, so a reboot can clear it. Check each PID's command before you stop a process.
- **Restarts.** Replacing a binary doesn't upgrade a running foreman or app. Rebuild, then reopen with
  `python3 scripts/start-trial.py`; it keeps history and pause state and starts no model calls.
- **Antigravity (`agy`).** `agy -p` needs the prompt as its argument. Stdin is one line,
  `{"event":"user","message":{"content":"…"}}`. Read-only stages use `--mode plan --sandbox`, and builds
  use `accept-edits`. Model names change, so check `agy models`. When you add it beside Codex, set
  explicit stage routes: the default agent order is alphabetical, so a new agent can change the default.
- Never commit `trial/`, `target/`, `dist/`, databases or CLI auth stores.
