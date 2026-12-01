# Local acceptance — 2026-12-01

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

- H-4 mid-step agent switch (one agent starts a step, stops mid-step, and a second vendor finishes from the work log) remains open; cross-vendor review is distinct from a mid-step switch.
- Live `direction` model drafting (`run 6` was cancelled while queued to reserve capacity), long unattended overnight operation, native window visual/interactive flow pass (local-file browser action blocked by URL policy), physical device / HIL acceptance, and Developer ID signing, notarisation, and signed updater feed remain open.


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
