# Holt v0.3 Roadmap & Build Plan

> **Status:** Completed Phases 0–4 and rebuilt `Holt.app`.

---

## Core Concept & Principles

- **Project Direction as System Prompt:** `direction.md` defines where the entire project is going and steers every autonomous decision.
- **T3 Code + Magpie + Autonomous Software Factory:** Combine T3 Code's responsive execution ergonomics, Magpie's provider/routing/usage intelligence, and an autonomous factory that continuously proposes and builds the next wave of improvements.
- **Smart Brain, Cheap Workhorse:** A frontier/smart planner handles direction, idea generation, workflow selection, micro-spec delegation, and failure triage; cheaper, faster models handle token-intensive code writing, edits, and routine checks.
- **Best-Practice Pipelines per Project:** Every project and task type follows the best-suited workflow pipeline rather than a rigid one-size-fits-all loop.
- **Fast Feature Churn (No Multi-Hour Review Bottlenecks):** Features are broken into small, <10-minute chunks. Once built and deterministically verified, they should be reviewed quickly by a fast model (or auto-fast-tracked) and immediately testable by the owner.

---

## Phase 0 — UI Revamp *(Based on `holt-agentic-preview`)*

- [x] Receive and inspect the UI template from the owner
- [x] Map Holt's screens (`Factory`, `Next`, `Runs`, `Usage`, `Direction`, `Workflow`, `Debug`, `Models`, `Routing`) to the new UI template
- [x] Revamp the desktop UI (`app/src/index.html`, `app/src/styles.css`, `app/src/main.js`) to match the template while preserving all live foreman API bindings, keyboard shortcuts (`⌘1–9`, `⌘N`, `⌘Enter`), and native accessible `<dialog>` modals

---

## Phase 1 — Speed & Preview *(Kill the Review Bottleneck)*

- [x] **Risk-tiered fast-track review:**
  - [x] Low-risk / small diff + passing deterministic checks → fast-track past blocking review when enabled (backed by `Undo merge`)
  - [x] Guarded paths (auth, migrations/schema, dependencies, config, large diffs) → require deeper review or owner sign-off
- [x] **Review timeout & fast fallback:** Focused review time budget (`review.timeout_seconds`, default 120s) in `reconcile` escalates stalled queued reviews to owner review / fallback without ever auto-approving
- [x] **One-click "Try it / Preview" on every built branch:**
  - [x] Per-project `preview` config (`command`, `url`, `ready_seconds`) in `.factory/config.yaml` and `Workflow → Developer controls`
  - [x] Live `preview_branch` RPC + **Try the feature** modal (renders worktree `index.html` inline or launches configured preview command/URL)
- [x] **One-line "Tweak this" follow-up:** `tweak_item` RPC + Factory workspace composer dispatches a targeted follow-up step directly to the workhorse on the same item without ticket ceremony

---

## Phase 2 — Project-Type Workflow Pipelines

- [x] **Declarative project workflow profiles** (`workflow` config + `detect_profile` for `web`, `api`, `cli`, `mobile` + `project_workflow` / `set_project_workflow` RPCs):
  - [x] *Web / UI app*, *Backend / API*, *CLI / Rust / Library*, *Mobile*, and *Bugfix (`Debug` tab)* recipes (`fast`, `bug`, `careful`)
- [x] **Workflow-aware smart planner:** `plan` stage prompt injects the active project profile and workflow recipe
- [x] **Micro-spec discipline for cheap models:** `plan` stage instructs the planner to emit small, self-contained steps naming exact files, target symbols, and verification checks (and failing-test-first for `bug` recipes)

---

## Phase 3 — Live Ergonomics, Parallel Lanes & Smart Triage

- [x] **T3 Code-style live worker stream:** `run_log` RPC + live Factory worker rows & Run details modal showing live work logs, events, and diff stats
- [x] **Parallel worktree lanes:** Configurable global worker concurrency (1–32) in `Workflow` & `Settings` + planner guidance to keep independent file changes in separate steps
- [x] **Smart failure triage:** `Diagnose`, `Retry review`, `Review diff yourself`, and `Undo merge` actions surfaced directly on `Next`, `Factory`, and `Runs`
- [x] **Live Magpie routing optimizer:** Live SVG routing view + per-stage role cards + expandable routing groups + `First-pass rate by stage & model` table on `Usage`

---

## Phase 4 — Continuous Wave-Based Autonomous Idea Engine

- [x] **Next-wave feature proposals:** `propose_wave` RPC + wave-mode `research` prompt proposing 3–5 small, high-impact features aligned with `direction.md`
- [x] **Rapid triage deck on `Next` & `Factory → Ideas`:** One-click **Approve & build**, **Inspect**, and **Drop / Not now**

## Phase 5 — T3 Code + Magpie Harness Upgrades (Completed)
- [x] **Cut the Harness Tax:** advisory step-size limits (`merge.rs`), foreman auto-generated `.factory/work/*.md` logs (`run.rs`), leaner 1–2 step plans with no impossible browser checks (`stage.rs`), `opencode` v2.4.3 shell permissions & `reasoningEffort: "low"` for DeepSeek/Flash (`holt-agent-opencode.rs`), and transient/bookkeeping auto-retries.
- [x] **Magpie Autonomy:** automatic Cheap → Frontier escalation (`run.rs`), persistent `.factory/memory.md` auto-captured from tweaks/revamps/review catches and injected into planner & builder prompts (`config.rs`, `prompt.rs`, `stage.rs`, `review.rs`, `api/mod.rs`), and conflict-aware parallel build scheduling via `files_touched` (`records/item.rs`, `stage.rs`, `schedule.rs`).
- [x] **Real CLI Quota Routing:** non-blocking live CLI headroom lookup (`api/ui.rs`) wired into `schedule::select_with_pace` (`schedule.rs`) to fail over at 99.5%+ and prefer models with more real headroom.
- [x] **T3 Code Ergonomics:** structured live tool cards (`holt-agent-opencode.rs` + `main.js`), unified 6-stage Feature Timeline (`Blueprint → Plan → Build → Check → Review → Shipped`), mid-run steering (`steer_run` RPC + adaptive `Steer live run` composer), persistent side-by-side `Preview` tab in Factory, and `.factory/memory.md` editor in Direction.

## Phase 6 — Daily-Driver Coding Harness (Completed)
- [x] **Managed Terminal & Background Process Drawer:** `foreman/terminal.rs` process manager (`terminal_run`, `terminal_list`, `terminal_stop`, `start_dev_server`) with auto-detected `localhost` URLs, live stdout/stderr ring buffer, persistent bottom drawer showing `N running` badge, Stop/Open controls, and interactive `$ command` runner.
- [x] **Zero-Ceremony Quick Task Mode:** `quick_task` RPC and composer mode skipping planning/item ceremony to dispatch a direct 1-step build in an isolated worktree immediately.
- [x] **Run-Scoped Live Streaming & Line-Level Diff Comments:** `agent.rs` binds `run = id` to every progress/tool event; colored diff viewer supports hover `+` line comments (`comment_line` RPC) that dispatch straight back to the worker.
- [x] **Real Managed Dev-Server Preview:** Factory right-hand `Preview` tab automatically embeds the running dev server (`http://127.0.0.1:<port>`) with 1-click `Start server` / `Stop` controls.
- [x] **Global User Memory (`~/.holt/memory.md`) & Ordered Model Fallback Chains:** cross-project memory injected into every planner & builder prompt (`config.rs`, `stage.rs`, `run.rs`), editable in Direction; multi-model `#1 → #2 → #3` fallback chain toggles in Models.
- [x] **Git / GitHub Workflow:** topbar `Pull`, `Push ↑N`, and `PR ↗` controls (`git_pull`, `git_push`, `create_pr` via `gh`).

## Phase 7 — Ultra-Fast Execution + Interactive Kickoff + UI Architect + 4-Lens Critic (Completed)
- [x] **1-Turn Pre-Packed Execution Engine:** `prompt.rs` pre-loads the repo file tree, `.factory/ui-spec.md`, `.factory/blueprint.md`, and `files_touched` directly into Turn 1; `holt-agent-opencode.rs` adds `batch_write` for single-turn multi-file creation; `merge.rs` skips duplicate post-rebase `standard` checks when `main` hasn't moved.
- [x] **Dedicated UI Architect Spec (`.factory/ui-spec.md`) & Super-Detailed Dual-Track Blueprints:** `stage.rs` `blueprint` produces both a Codex-grade `blueprint.md` and a dedicated `ui-spec.md` (exact CSS tokens, typography, layout chrome, component anatomy, hover/empty/responsive polish) plus 3–5 cohesive phased features with detailed build prompts and `files_touched`.
- [x] **Interactive App Kickoff Workflow:** `kickoff` stage + `approve_kickoff` RPC replicate the winning workflow: short app idea → frontier planner proposes best features, phases, and UI direction → interactive checklist in **Next** → 1-click **Approve Blueprint, UI Spec & Start Building**.
- [x] **Recursive 4-Lens Autonomous Improvement Engine:** upgraded `research` stage inspects the actual codebase and proposes concrete improvements across `[Feature/UX]`, `[UI Polish]`, `[Security/Reliability]`, and `[Efficiency]` every wave.
