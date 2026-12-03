# Local acceptance — updated 2026-12-02

## Actual signed-in Codex and cross-agent runs

- Demo D-1: built an accessible About section; foreman checks and local merge passed; `v0.1.0`.
- Demo D-2: owner idea approval → read-only typed plan → semantic footer build → three passing Node tests → local merge → `v0.2.0`.
- Demo D-3: real Codex build and review returned pass/findings, passed validation, and merged locally; four demo tests pass.
- Holt H-14 in `trial/selfhost`: failing Go/PlatformIO regressions → Codex implementation → foreman standard checks → recorded review on the owner's authorization → local main merge. The verified patch is included in this checkout.
- Private GitHub acceptance (`https://github.com/shiangking/holt-acceptance-20261201-175819`):
  - Issue `#1` imported as untrusted `R-1`; real Codex plan (`run 1`) passed; owner branch verified and merged via PR `#2`, CI run `46622423290`, and published GitHub release `v0.1.0` (`publication` status `done`, issue `#1` closed).
  - Real Codex `research` (`run 4`) and `prioritise` (`run 5`) merged locally and produced `R-2` (`considering`) awaiting owner idea approval.
  - Cross-vendor guarded review (`R-3`): real Codex build (`run 7`) passed checks → Antigravity (`agy` 1.5.21, `gemini-3.8-flash-medium`) general review (`run 8`) and security review (`run 9`) both returned `{pass: true, findings: []}` → `run 7` fast-forwarded to `main` (`39cc2dd`) → fixture `node --test` passed.

## Automated verification

- `cargo fmt --all --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --workspace`: 86 passing Rust tests across `holt` and `holt-adapters`.
- `cargo fmt --manifest-path app/src-tauri/Cargo.toml --all --check` and `cargo clippy --manifest-path app/src-tauri/Cargo.toml --all-targets -- -D warnings`: clean.
- `node --experimental-vm-modules --test app/tests/main.test.mjs`: 6 passing bridge/render/action tests.
- `npm test` in `trial/demo`: 4 passing tests; `node --test` in `trial/github-acceptance/repo`: 1 passing test.
- Local macOS packaging (`scripts/build-app.sh`) verifies `~/Applications/Holt.app` and `dist/Holt-local.zip` via `codesign --verify --deep --strict`.

## Remaining acceptance

- H-4: actual mid-step cross-vendor continuation remains open. The new attempt reached Antigravity's
  administrator-set weekly quota (161h21m26s until reset). No cooldown/capacity bypass is used; an exact
  relative reset is now retained. The earlier cross-vendor guarded review remains a separate verified result.
- H-5/H-7: extended unattended overnight work and live multi-account/review-pruning calibration remain open.
- H-10: Developer ID identity, notarisation and a signed updater feed remain external prerequisites. This
  computer has no valid signing identity. Native WebKit navigation/render acceptance is now exercised below;
  full OS interaction/accessibility acceptance remains separate.
- H-13: physical serial/HIL acceptance still needs an actual test device; detected Bluetooth/debug ports are
  not counted as devices. Cloud runners are a later extension.


## H-10 design implementation — native UI

Implemented the holt-ui reference's shared local Geist/Geist Mono typography, status glyphs and guides;
Bridge live stage engine (active-worker packets, retry/owner/learn paths, pause/reduced-motion behavior),
account-window/throughput/overhead/health instruments, decision/idea review panels and trailers;
Board impact–effort plot, selection rail, search/ready filter and six lifecycle columns; Usage clock dials,
run intervals, reset markers, configured owner bands/reserves, account-window and monthly-cap meters;
Now recorded-sample traces/cap rings/check indicators/merge queue plus the existing Map/List view;
Health stage ring and recorded history/thresholds; Direction sections/radar/draft retention;
Item lifecycle/work-log/check/report evidence; grouped document browser/metadata editor/freshness hints;
account/runner/device setup and paused project wizard; native menu-bar quick-view popover.

All values are read from records, account configuration or measured foreman history through `ui_snapshot`
and `ui_item`. No fake capacity, forecast start time, token stream, outcome proof or healthy metric is inserted
when evidence is absent. Account capacity estimates and delayed CLI reporting are labelled. Reference samples
are not copied into product data. The system remains a supervised local preview; signed updates and the
remaining non-UI milestone acceptance above are not implied complete.

Verification for this change: 89 Rust tests, 15 frontend bridge/action/state tests, root/native formatting
and clippy. Native WebKit render acceptance loads the app's own assets and a read-only snapshot exported from
both actual trial projects: 1280×900 and 960×640 screens, local fonts, no script errors or overflowing controls.
Both project passes include the 420×560 popover (40 captures total); the self-host pass exercises populated Docs and Board.
Final captures/real-data seeds remain local under `trial/ui-acceptance/{demo,holt}/`, outside Git. Reproduce with
`scripts/test-ui-native.py --home "$PWD/trial/state" --project demo --output /private/tmp/holt-ui-check`.
The native render bridge refuses writes; workflow mutations are covered separately by daemon/bridge tests.


## D-5 workflow recovery

Fixed stale idea batches after direct approval/planning (including partial batches), owner-return steps stuck
in `building` after their run was cancelled, and missing standard-check evidence in model review requests.
Returned work retains its existing branch; review evidence is bound to the checked commit. A dedicated
`retry_review` operation performs checks and model review without invoking a coding agent, preserves history,
and retains normal merge/risk/irreversible gates. Interrupted/failed verification cannot recover as generation.
Review job completion is displayed separately from the actual approved/changes-requested verdict.

Live trial D-5: original coding run 20 remains cancelled as history. Verification-only run 23 reused the same
implementation branch; Codex review run 24 returned pass with no findings; run 23 merged locally and D-5 is
`built`. All six demo tests pass on main. The HTML and test file Git blob IDs exactly match the original branch
before recovery: no new coding-agent run or implementation rewrite occurred. Idea batch 14 is resolved.
The trial is paused for inspection; release approval remains a separate owner action.

Regression checks: 95 Rust tests, 17 frontend tests and 20 native WebKit render checks; native clippy and local app packaging/signature checks.
Regression cases cover partial idea-batch cleanup, branch-preserving owner return, evidence bound to HEAD,
verification-only success/failure/retry, restart recovery and correct review-verdict labels. Local run/hash
proof is saved in `trial/checks/d5-recovery.json` (ignored operational evidence).


## Navigation and workflow continuation — 2026-12-02

- Compact Start now/Stop/review controls; whole Board preview, cards and idea titles open items. Run and
  merge references open run details with recorded model/account/review/check/log evidence. Bridge instruments
  navigate to their measured views; engine nodes support click and keyboard navigation.
- Queue controls use the run's configured eligible accounts. All eligible accounts in hard provider cooldown
  means Start now is disabled with the local reset time; an available fallback keeps it enabled.
- Reviews check out the head-bound verified implementation rather than main, reject changed review worktrees,
  and receive current/later steps so a future README step is not rejected prematurely. Verification-only retry
  retains code. A clean verified receipt accepts logs predating a foreman commit; post-rebase log/commit times
  are fixed together to avoid second-boundary check failures and unnecessary rebuilds.
- Live direction run 10 held its draft until explicit approval 8; approved main text equals that exact draft.
- Health fixture: owner-submitted 216-line repeated implementation measured 32.6% duplication; generated H-2
  refactor build 14 reduced it to 29 lines. Existing-code verification 16 → review 17 → merge passed with the
  same implementation blob and all six tests; measured duplication became 0%.
- Owner fixture: owner run 18 merged multiply, incomplete division run 19 failed without merging, live plan 20
  split only that failed step and retained completed/later steps and original outcomes. Verification-only 24 →
  review 25 accepted the existing partial implementation. Remaining runs 26/28 and reviews 27/30 completed the
  split steps; owner documentation run 31 completed the item. Audits recorded ok and release v0.1.0 shipped O-1.

Local operational proof is in `trial/milestone-acceptance/proof.json` (ignored). Read-only verification:
`python3 scripts/check-live-acceptance.py --home /private/tmp/holt-live-acceptance-20261201 --fixtures "$PWD/trial/milestone-acceptance"`.
Native output is retained in `trial/ui-acceptance/ready` and `real-cooldown`: 28 checks each, including both
window sizes, popover, actual card/run/instrument clicks and engine keyboard navigation. The demo layout pass
adds a labelled queued-run fixture only to its private read-only seed. The cooldown pass uses real fixture runs.
Current regression verification: 99 Rust tests, 23 frontend tests, root/native fmt and clippy; local signed bundle
and ZIP checks. Main demo's six tests pass and its project remains paused.

- Configured dependency acceptance: initial G-1 exercised owner review with no manifest policy and is not
  counted as a dependency-gate pass. After configuring `irreversible.manifests: [package.json]`, G-2 build 33
  hit the configured token ceiling after writing tested code; the owner inspected/saved that same output.
  Verification-only 34 reran checks, queued review 35 (held by the real provider cooldown), and the authorized
  owner reviewed the exact diff. The merge stopped at dependency question 35 with fingerprint
  `fffb2f002c1626dd7d163e19c445c8f234b11307`; main did not contain `fixture-proof-next` before that answer.
  Approval released the merge; all three tests passed offline, audits recorded ok, and v0.1.0 shipped G-1/G-2.
  No further coding-agent run was used to recover build 33. All acceptance projects are paused with no queued
  or active runs; original demo/self-host pause state and implementation history are preserved.

H-6, H-8, H-9 and H-12 acceptance records are now marked built. H-4/H-5/H-7/H-10/H-13 retain the specific open
checks listed above; no overnight, hardware or Developer ID/notarisation result is implied by this checkpoint.

## Models switch acceptance — 2026-12-02

Reproduced the installed app's stale switch/count after saving. Fixed by rendering the configuration returned by
the daemon's `set_agent_enabled` operation, preserving all other config. Native-app clicks verified Codex Off,
Antigravity Off, 0 enabled, navigation away/back, then both On with immediate count updates. Connection details
show the actual CLI version/login information. Both original connections were restored and both projects stayed
paused with no active work. Local event proof: `trial/checks/models-switches.json`.

Setup now has one expandable Models entry with connected connections first, functional accessible switches,
custom aliases and explicit model routes. Unconnected options say Not connected. CLI probes run only when the
Models panel is opened/refreshed. Failed requests release controls; rapid duplicate writes are suppressed.
Disabled agents are excluded from scheduler selection, eligible-account telemetry and cross-vendor fallback.

Real-daemon regression verifies off survives a restart without dispatching work; enabling resumes the same queued
job and merges after review, with accounts unchanged. Forced Start and different-adapter review also exclude
disabled connections. Frontend tests use independent serialized responses to catch the original stale-state bug.
Current checks: 106 Rust tests, 26 frontend tests, root/native fmt and clippy, and 30 native WebKit checks at both
window sizes plus popover. The live native app additionally verified actual off/off/on/on clicks and details.

## Models/account polish acceptance — 2026-12-02

The model directory now keeps connected providers first while adapting Magpie's narrow provider rail and compact
rows. Provider order is deterministic, and the selected row shows registration, version, stage/model routes,
account count and reserve. Custom rows expose Info, Test, Remove and their On/Off switch. Setup accounts expose
add, rename, attach, guarded detach and safe delete, with connection ownership spelled out as a quota/pacing
profile.

Backend regression proves custom model routing for one stage preserves unrelated build/review routes. Account
detach preserves the profile and refuses to remove the model's last pacing account. An isolated real daemon
created a custom model through the native macOS Security-framework path; its YAML contained the Keychain locator
but no secret, and the generated test Keychain item was cleaned up. The `security` CLI could not read the test
secret noninteractively, so no new claim is made for a shielded command-line read; the earlier interactive native
Keychain store/update/read/delete check remains the secret-value evidence.

Current checks after this pass: 111 Rust tests passed with one interactive Keychain test ignored, 27 frontend
tests passed, root/native fmt and clippy passed, and all 30 native WebKit renders passed at 1280×900 and 960×640
plus popover. The model fixture included Codex and a custom Keychain connection. There were no console errors,
alerts, overflowing controls, or oversized action buttons.

## Usage/routing acceptance — 2026-12-02

Magpie's routing and request surfaces were analysed from the local source and reference. Holt's useful equivalent
is actual run records plus reported token samples, not a separate model gateway. The Usage screen now has
**Routing · live and recent** and **Requests · reported usage**. Routing derives from the latest 200 real run
records for the project, with the configured stage route and current dispatch state. Queued and waiting rows
explain provider-capacity reasons; completed rows show their actual status. Requests list the latest reported
CLI token samples with run, account and input/output totals. No invented routing attempts, speeds, costs or
throughput are shown.

Scheduler selection now weighs subscription accounts by how far below their rolling window they are before the
existing urgency/route order. This spreads work away from fuller windows without relaxing hard windows, monthly
caps, reserves, cooldowns, owner hours or model/stage enablement. Paid USD accounts remain after subscriptions.

Frontend regressions cover the Usage panels, routing reasons in Usage and Now, escaping, and the reported-request
ledger. Core checks pass with 111 noninteractive Rust tests and one interactive Keychain test ignored. All 30
native WebKit renders pass at 1280×900 and 960×640 plus popover with a queued reason and completed request
fixture. Live app verification observed the real demo Usage page: 22 routing rows, 27 reported request rows,
actual account windows, and no console/layout failures. The app/foreman were restarted with the bundled release
binary while preserving both paused projects and no active runs.

## Reliability continuation

Added `scripts/soak-local.py`: a real daemon with explicitly deterministic fixture workers, isolated state,
copied/hash-recorded binary, repeated build/check/review/merge/release cycles, alternating connection routing,
periodic restarts, bounded runtime and durable progress/failure output. A smoke run passed 2 cycles and 2 restarts
(`trial/soak-smoke-20261202-c/summary.json`); that short run does not count as overnight or live-vendor acceptance.

Digest/account reporting now separates dollars from tokens, calculates overhead from input/output reports, uses
the scheduler's UTC month boundary, reports actual project pause/queue activity, and omits unknown health.
Missed-bug counts come from recorded missed audits. Regression cases cover mixed dollar/token accounts, absent
health and UTC month boundaries. No source-name heuristic is treated as a discovered bug.

## Subscription usage correction — 2026-12-02

Usage previously showed only Holt-recorded tokens divided by configured guesses, which did not represent
account-wide subscription consumption. The Codex adapter now uses the signed-in CLI app server’s
`account/rateLimits/read` without starting a model turn or reading credential files/chat history.
An optional vendor-neutral `quota` adapter operation returns percentages, reset times, plan and observation
stamp. UI snapshots cache it for 30 seconds, retain the scheduling token windows separately, and show
unavailable/expired states. Other adapters do not claim subscription support. Scheduling policy is unchanged.

Verified live against the account service: 5h and 7d windows displayed in Usage/clock dial; token guesses
remain 2M/20M in separate scheduler telemetry. Source/fetch time and remaining percentages render.
113 Rust tests passed (one interactive Keychain test ignored), 32 frontend tests passed, root/native
fmt/clippy passed. Native read-only WebKit acceptance: 32 renders, zero failures, both supported sizes.
Model assertions now run before capture (previous long delayed assertions could outlive their view).
Evidence: `trial/ui-acceptance/subscription-quota/`. Verified local bundle rebuilt and reopened with both
projects paused and no active/queued runs. No remote changes or coding model runs were started for this check.

## Usage overview and routing presentation — 2026-12-02

Adapted Magpie's allowance-card/summary/trend/model/account overview, retaining a compact clock at the top.
Provider quotas stay separate from Holt-only call/run and token reports. Period and Used/Left controls
are functional; request/routing details remain expandable. Stage pills select the routing diagram;
source → Holt → connection wires and Holt packets move only for assigned starting/running work,
freeze while paused and respect reduced motion. Route groups collapse to summary rows and expand to
the existing validated ordered editor/save path. No provider credentials or scheduling policies changed.

Checks: 113 Rust tests, 37 frontend tests, root/Tauri fmt and clippy; native WebKit interaction/render
evidence at `trial/ui-acceptance/magpie-overview-installed/` (34 captures, both window sizes and popover).
Native assertions cover stage selection, group expand/collapse, period and Used/Left toggles.
The Python native harness now fails its process when result.json contains failures.

## Custom API provider setup repair — 2026-12-02

Root causes: the submit handler constructed FormData from a div; the action was buried below
routing, accepted only a complete completion URL, and skipped the final Models rerender. The
worker also failed to pass a selected connection reference to the custom adapter and selected
the first matching adapter's key. Hyphenated provider names could corrupt the model ID.

Added a top-level Add provider action, HTTPS base-URL normalization, default save-only selection,
working form submission/cancellation, immediate directory refresh and correct per-run credential
selection. New versioned references retain exact model IDs. Existing reference format is still read.

116 Rust tests and 37 frontend tests pass; fmt/clippy pass for root and Tauri. Disposable-key
acceptance verifies Keychain presence, secret-free configuration/API results and deletion. Adapter
command tests verify the exact model/URL and no key in returned command data. Native evidence:
`trial/ui-acceptance/custom-provider-accepted/` (36 captures; the provider submission uses an explicitly
mocked disposable UI connection, never a live credential). Real provider HTTP acceptance awaits
the owner's credentials; no paid request was made. Installed app rebuilt and signature verified;
trial projects remain paused with no active or queued runs.

## Finder metadata in review and verification — 2026-12-02

Reproduced "commit or stash owner changes first" from reviewer run 32 after macOS created
`trial/demo/.DS_Store`. Build and worker output used the source-status exclusion, but guarded review
and verification shared `foreman::owner::clean_main` and still ran unfiltered Git status. That shared
check now uses the same source-status definition. Tests confirm `.DS_Store` at root and nested levels
is ignored while a real untracked owner file remains blocking.

## Autonomous GitHub shipping acceptance — 2026-12-02

Created private repository `shiangking/holt-demo-autonomous-20261202` and configured the demo with
`git.merge: pr` plus the installed `holt-host-github` adapter. GitHub Actions now runs `npm test`
for main pushes and pull requests.

D-6 was completed through the configured custom-model route. GLM 5.3 ran the coding-tool build;
model review passed at the verified branch head; Holt opened PR #1 only after local verification.
GitHub CI completed successfully at PR head `edc1a57a2c60da3d177e3517f50e9370885b1b87`; Holt then
merged the PR at `2026-12-02T10:54:19Z` (merge commit `624d28c1c2fd1e913a428321535ae228e8de8297`).
Release `v0.6.0` was published at `2026-12-02T10:54:56Z`.

Acceptance caught a publication gap: release tagging had used the configured `pr` mode but left the
release commit on local main while only its tag was pushed remotely. Fixed publication to push
`main:main` before the tag/release. The shipped release commit `bb4dc9415be1d46cc56751b72a0aaff39b80cb21`
was pushed and a main-branch CI run passed. The GitHub adapter now refuses a release unless its local
tag exists.

Evidence: <https://github.com/shiangking/holt-demo-autonomous-20261202/pull/1> and
<https://github.com/shiangking/holt-demo-autonomous-20261202/releases/tag/v0.6.0>. Repository is
private. No credentials are stored in project configuration or worker environments.

## Stable custom-API Keychain access — 2026-12-03

Replaced direct Security framework reads and writes, whose ACL was bound to an unstable ad-hoc Holt
binary, with `/usr/bin/security` plus an Apple-signed Keychain item owner. Secrets are sent to the
tool on stdin as hexadecimal by `-X`; no secret appears in argv or logs. Status and Test methods
inspect metadata only. New connections use `dev.holt.custom.v2.*`; `get` migrates a legacy item once,
and reads/writes accept both old and stable references.

The currently configured DeepSeek and GLM custom connections were migrated through the new backend and
reported present via metadata-only status/test calls. Unit acceptance covers reference compatibility;
interactive migration and prompting remain local Keychain checks rather than hosted CI inputs. Full
suite: 123 Rust tests and 39 frontend tests pass; Rustfmt and Clippy pass. Installed app rebuilt,
signed and reopened.

## Worker capacity and idea automation — 2026-12-03

Setup now exposes and saves the global `limits.max_parallel_runs` from 1 to 32, with run-token and
timeout fields. The cap covers build and proposal workers and remains subordinate to account pacing,
reserves, cooldowns, runner/device locks and hosted checks. Automatic research remains opt-in through
project `research.every_seconds` and `research.idea_floor`; it creates at most ten ideas per research
batch, which are presented for owner approval before exact-head planning and building.

Acceptance: 123 Rust tests and 40 frontend tests pass; Rustfmt and Clippy pass. The capacity UI test
saves 10 workers and verifies the shared-usage warning.
