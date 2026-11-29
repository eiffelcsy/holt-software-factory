# Holt — spec

A lean, agent-agnostic software factory. It researches, plans, schedules, builds and verifies software with any
coding agent (Claude Code, Codex, Antigravity/Gemini, …), and reports to its owner the way a team reports to a CTO:
decisions and outcomes, not code. Spun off from the process built for Otty (`otty-assistant-macos`).

A holt is an otter's den.

## 1. Principles

1. **Tokens go to features.** Process, docs and review are overhead with a budget (§10). A stage that doesn't
   pay for its tokens is cut.
2. **Code over prompts.** Scheduling, gates, limits, checks and reports are deterministic code. A model is used
   only where only a model can do the job.
3. **Records, not prose.** Plans, ideas, rules and decisions are small typed files. Tables, roadmaps and changelogs
   are generated views.
4. **Files are the protocol.** Any agent that can read files and run a shell can work here. Vendor-specific
   setup is generated from one source.
5. **Owner reviews decisions.** Reversible choices are made and logged by agents; irreversible ones (one-way doors,
   §6) wait for the owner. Releases, not merges, are the owner's gate.
6. **Lean code.** The smallest change that fully works; reuse before adding; deletion beats addition.
   Maintainability is measured (§10), not hoped for.
7. **Effort, never time.** Work is sized S / M / L (§4.1). No plan gives days, weeks or hours.
8. **Outside text never chooses actions.** Research reads untrusted pages, so it can only propose; it can't plan or
   build (§11).

## 2. Roles

| Role | Who | Does |
| --- | --- | --- |
| Owner | You | Sets direction, answers one-way doors, approves releases, audits a sample |
| Foreman | Holt's daemon (code) | Picks, schedules and dispatches work, spends usage, merges, reports |
| Workers | Any coding agent, headless | Research, plan, build, review, one step per run |
| Checks | Code | Verify tiers, bloat checks, drift, risk class, door detection |

## 3. Layout in a project

```
AGENTS.md                 canonical agent brief, short; CLAUDE.md is "@AGENTS.md"
src/**/AGENTS.md          generated: the rules for that area only
.factory/
  config.yaml             agents, pools, routing, verify tiers, risk, doors, budgets
  direction.md            vision, pillars, current priorities, no-go list (owner-written)
  items/H-12.md           one per idea or plan (§4)
  rules/<slug>.md         one per rule, with what enforces it
  knowledge/<slug>.md     durable lessons and preferences, shared by every agent
  work/<branch>.md        handoff log for an active branch (§7.5)
  checks/<slug>.md        manual / smoke checklist steps, by stable slug
.agents/skills/           portable SKILL.md files; .claude/skills links here
docs/                     only prose that must stay prose (design, architecture)
~/.holt/<project>/state.db  operational state, outside git: runs, usage, queue, metrics
```

Plans live in git, operations in the database. The database is per machine and shared by every worktree.

## 4. Records

### 4.1 Item

```yaml
---
id: H-12               # allocated by the foreman on main only (§7.1), so branches never collide
title: Usage pools
kind: plan             # idea | plan
status: planned        # idea · considering · planned · building · built · shipped · parked · rejected
impact: H              # H | M | L
effort: M              # S | S–M | M | M–L | L
pillar: autonomy       # from direction.md
depends_on: [H-10]
source: research/2026-11-29   # where the idea came from; untrusted sources are marked
reason:                # required for parked / rejected
done_when:
  - The foreman starts nothing on a pool marked empty until its reset time
steps:
  - { n: 1, title: Count tokens from headless output, effort: S, status: planned }
---
Goal and design, a few short paragraphs at most.
```

Effort scale: **S** one contained change following an existing pattern · **M** several parts across two or three
areas, some new design · **L** a new subsystem, stored data or a migration, a safety surface, or open unknowns.

Value per effort = impact (H 3, M 2, L 1) ÷ effort (S 1, S–M 1.5, M 2, M–L 2.5, L 3). Ties: unblocked first.

One item moves through every status in place. BRAINSTORM, roadmap and CHANGELOG are views over `items/`.

### 4.2 Rule

```yaml
---
slug: no-fetch-outside-net
paths: [src/main/**]       # where it applies; drives the nested AGENTS.md files
enforced_by: [test net.test.ts "no fetch in main but net.ts"]   # or: prose — <why nothing can check it>
---
Every request leaves through `send` in net.ts.
```

A rule with no `enforced_by` fails `holt check`. Rule text is one to three sentences.

### 4.3 Decision (a commit trailer)

```
Decision: SQLite index over a JSON scan | over: in-memory | because: 5k items | door: 2
```

- Written by the builder in the same run, only for a choice a reviewer couldn't guess. Most commits have none;
  an item has at most three.
- `door: 1` (irreversible) must have been approved first (§6); the merge queue refuses an unapproved one.
- No separate decision files. `holt decisions` reads them from git.

### 4.4 Work log (handoff)

```yaml
---
item: H-12
step: 2
agent: codex
updated: 2026-11-29T22:14Z
---
Done: token counts parsed for claude and codex.
Next: gemini's JSON stats; then the limit-hit parser.
Open: none.
```

Updated before every stop (the stop check enforces it). It's what makes a mid-step switch between agents cheap.
Deleted when the branch merges.

### 4.5 Knowledge

Short facts any agent needs and the code can't show: preferences, lessons, pitfalls. One per file, with
`type: preference | lesson | reference`. Replaces each agent's private memory.

## 5. The loop

| # | Stage | Worker | Gate to start | Output |
| --- | --- | --- | --- | --- |
| 1 | Research | cheap model, read-only, web | auto, on schedule | notes + `idea` items marked untrusted |
| 2 | Groom | cheap model | auto | scores, merges duplicates, re-sorts against direction.md |
| 3 | Plan | strong model | **owner approves** the idea → plan promotion | `plan` item with steps and done_when |
| 4 | Schedule | foreman (code) | auto | queued steps |
| 5 | Build | best available agent, one step per run, own worktree | auto | commits + decision trailers + work log |
| 6 | Verify | checks, then review by risk (§8) | auto | pass, or back to 5 (max N tries), then "needs you" |
| 7 | Merge | foreman's merge queue | auto, unless a door-1 is unapproved | main |
| 8 | Release | foreman assembles | **owner approves** | tag + generated changelog |

Promotion in stage 3 is batched: the owner approves or rejects proposed plans in one sitting (the direction
review). That approval is also the barrier between untrusted research and what gets built.

## 6. Doors

| Door | Examples | Who decides |
| --- | --- | --- |
| 2: reversible | internal structure, naming, component design, which existing helper to use | agent; logged as a trailer if not obvious |
| 1: irreversible | schema migrations, stored data formats, public API or IPC shapes, new dependencies, guarded paths, cost, anything against direction.md | owner, before it's built |

Door 1 is detected **in code** from `config.yaml` (`doors:` paths and patterns, `package.json` dependency diffs,
migration folders), never left to the agent's judgement. An agent may also raise one. A door-1 question is short:
the choice, two or three options, a recommendation. Only that item waits; other work keeps going.

## 7. Foreman

### 7.1 Core

A local daemon (launchd on macOS, systemd elsewhere), shaped like a job runner:
- One store (`state.db`), one state machine per run; every status change goes through one `change()` that saves
  first and refuses illegal moves.
- One timer set for the next due thing; no polling. Catches up once on wake or launch.
- **Pause everything**, saved, with an optional end time.
- Sole writer of item ids and of `main`.

### 7.2 Picking work

Ready = unblocked, gate passed, step status `planned`. Order: value per effort, then dependency depth, then age.
Unanswered door-1 questions are capped (`limits.open_questions`); at the cap the foreman picks work that doesn't
need the owner.

### 7.3 Usage pools

```yaml
agents:
  claude: { run: "claude -p --output-format stream-json", pools: [claude-sub] }
  codex:  { run: "codex exec --json", pools: [chatgpt-sub] }
  gemini: { run: "gemini -p --output-format json", pools: [google-sub] }
  api:    { run: "...", pools: [api-key] }
pools:
  claude-sub:  { windows: [5h, 7d], reserve: 0.3, owner_hours: "09:00-19:00" }
  chatgpt-sub: { windows: [5h, 7d], reserve: 0.2 }
  api-key:     { monthly_cap_usd: 50 }
```

- **Measuring:** no vendor reports what's left, so the foreman keeps its own ledger: tokens per run from each CLI's
  JSON output; a limit hit marks the pool empty until the reset time in the error; each window's real size is
  learned from where hits happen. Unofficial meters (ccusage, codex usage tools) are optional, behind an adapter,
  marked fragile.
- **Spending:** maximise use. The weekly window is the binding limit and an unused 5-hour window is lost, so the
  week's budget is spread evenly and windows outside `owner_hours` are filled with long build steps. `reserve` is
  kept for the owner's own sessions inside `owner_hours`, released when the window resets before it would be needed.
- **Cost estimates** per step come from its effort size, refined from the ledger.

### 7.4 Routing

```yaml
route:
  research: [gemini, claude:haiku]
  groom:    [claude:haiku, codex:mini]
  plan:     [claude:opus, codex]
  build:    [claude:opus, codex, gemini]
  review:   { vendor: different_from_builder }
  needs_mac: [smoke, screens]     # stages that must run locally; others may go to cloud runners
```

First choice with capacity wins; a pool hit mid-run falls through to the next agent.

### 7.5 Runs

- One step per run, fresh context: `AGENTS.md` (+ the nested one for the touched area), the item, the step, the
  work log, the area's code map. Never the whole history.
- Prompt order keeps caches warm: stable parts first, the step last.
- Each run is in its own worktree, with a narrow permission allowlist, no access outside the worktree, and caps
  on steps and tokens.
- A run ends with: commits, work log updated, `holt check quick` green, or a stated reason it can't be.
- Interrupted (limit, crash, sleep): the next agent resumes from the work log.

### 7.6 Merge queue

Green steps land on `main` one at a time, rebased first; a conflict goes back to stage 5 as its own step.
Checklist and smoke steps use slugs, so parallel branches never renumber.

### 7.7 Git host

- **Branches:** one per step, `h-12/2-ledger-store`, cut from `main`; every run of that step uses it. Its work
  log is `work/h-12-2-ledger-store.md`. Small branches keep diffs, reviews and reverts small.
- **Landing**, set by `git.land` in `config.yaml`:
  - `local`: no host. The foreman rebases, fast-forwards `main` and pushes if a remote exists.
  - `pr`: the foreman pushes the branch and opens a PR with the step's brief as its body. It merges by rebase
    once green: `holt check standard` plus the host's required checks. Never squash, so trailers survive.
- **Host adapter:** `open_pr · update_pr · checks · merge · tag_release · list_issues`. GitHub through `gh`
  first; GitLab through `glab` later. No adapter means `local`. Hosts are adapters, like agents (§12).
- **Who pushes:** only the foreman, with the host CLI's own login. Workers commit in their worktree and have no
  push rights or tokens. Protect `main` so only the foreman and the owner can write to it.
- **Owner edits** from the UI (direction, item status, answers) are record-only commits the foreman makes on `main`.
- **Releases** (§9): the foreman tags `vX.Y.Z` on `main` and, with a host, publishes the generated changelog.
- **Issues:** open host issues are imported as `idea` items marked untrusted (`source: issue/123`), so they reach
  a build only through the direction review. Shipping the item closes the issue with a link to the release.

## 8. Verification and review

Code first, costing no tokens:
- the project's verify tiers (`quick` on stop, `standard` before merge, `full` when routes say so)
- coverage floors and lint baselines that only go up; a baseline never changes in the PR it excuses
- **bloat checks:** lines added vs the step's effort (an S over its limit goes back with "simplify"), duplication
  and complexity limits on changed files, new files and exports must have a user, dead code (`knip` or equivalent)
- drift: every path a doc or rule names exists; views regenerate cleanly
- risk class from paths (`low | normal | guarded`); door detection (§6)

Agent review, by risk only:

| Risk | Review |
| --- | --- |
| low | none beyond checks |
| normal | one cheap model: the diff and done_when only |
| guarded or door 1 | strong model from another vendor, plus a security pass |

Every review records what it caught. A review that catches nothing real in `review.prune_after` runs at a risk
class is switched off for that class; a rise in escapes (§10) switches it back on.

## 9. Reporting

- **Brief** per item, assembled by code (no model): the one-line summary, decision trailers, risk class, check
  results, diff stats, anything not done. Detail is a link, never inline.
- **Needs you:** one queue — door-1 questions, plans to approve, releases, items that failed N times.
- **Digest**, once a day: shipped, merged, waiting on you, usage spent vs budget, health (§10).
- **Notify** only when something waits on the owner. Notifiers are adapters: macOS notification first, then a
  phone push (ntfy or similar).
- **Release:** the foreman assembles the release's briefs and the door-1 decisions in it; the owner approves; the
  changelog is generated from item summaries.
- **Audit:** a random sample (`audit.rate`, start 1 in 10) is flagged for a deep look. A brief found hiding
  something tightens that risk class.

## 10. Health and economics

Measured per project, shown on the dashboard, and acted on by the foreman:

| Metric | Action when it worsens |
| --- | --- |
| tokens per shipped item, by stage | over `budget.overhead` (start 15% on non-build stages): cut the lowest-return stage |
| revert rate, escapes (bugs found after merge) | more door escalations; review back on; auto-merge off for that risk class |
| verify failure rate | smaller steps |
| net lines per feature, duplication trend, dead exports, churn (a file changed again soon after) | queue a refactor step before the next feature |
| drift from direction.md | flag in the digest |

Budgets and thresholds are config, tuned from measured runs; the starting numbers are placeholders.

## 11. Safety

- Research has no write access beyond `idea` items marked untrusted; owner promotion is the only path to a plan.
- An untrusted item's text is quoted, never followed, by later stages.
- Limits live in the foreman: spend caps, pause, door-1 refusal at merge, guarded paths never merged without their
  review, baselines never moved by the change they excuse.
- Workers never see secrets; the foreman holds the agents' auth.
- Everything the foreman does is in `state.db` with how to undo it (revert the merge, re-open the item).

## 12. Agent-agnostic layer

- `AGENTS.md` is canonical and short. `holt sync-agents` generates `CLAUDE.md` (`@AGENTS.md`), `GEMINI.md`,
  nested `AGENTS.md` per rule `paths`, skill links (`.claude/skills` → `.agents/skills`) and each agent's hook config.
- Hooks don't port, so each agent's stop hook only calls `holt check quick` and the work-log check.
- Three ways in, each optional beyond the first: files, the `holt` CLI, an MCP server wrapping the CLI.
- CLI: `holt ready · new · move · check [tier] · handoff · decisions · brief <id> · sync-agents · ui · foreman`.
- Skills (SKILL.md): `plan`, `build-step`, `review`, `research`, `groom`. Each is short and points at records.

## 13. UI

Design: [docs/design/README.md](docs/design/README.md) (tokens, components, screens, live engine).

`holt ui`, a local web app over the files, `state.db` and `gh`:
- **Board:** items by status, sorted by value per effort, an "unblocked" filter.
- **Item:** spec, steps, done_when with evidence, decisions, brief.
- **Now:** active runs: agent, step, last work-log line, PR and CI.
- **Needs you:** the queue, answered in place.
- **Usage:** each pool's estimated use, reserve, what's scheduled into which window.
- **Health:** §10's metrics.
- **Direction:** edit direction.md.

Edits write the files and commit through the foreman. Read-only first.

## 14. From Otty

| Moves to Holt | Stays in Otty |
| --- | --- |
| `tools/verify` (tiers, risk, routes, coverage, hooks) | the rules' content, AUTONOMY, DESIGN, the pillars |
| the ship flow → `build-step` + merge queue + brief | the smoke harness's fake world, eval, ui-preview, art |
| the PR template → the brief | |
| rule coverage and docs-drift tests → `holt check` | |
| the S/M/L scale, value-per-effort scoring, statuses | |
| Claude memories (preferences and lessons) → `knowledge/` | |

Otty adopts Holt after H-4, with an importer that splits DEVLOG, BRAINSTORM, CHANGELOG and RULES into records.

## 15. Roadmap

| ID | Item | Effort | Depends on |
| --- | --- | --- | --- |
| H-1 | Verify kit extracted from Otty and used by it | S–M | — |
| H-2 | Record schemas, `holt check`, generated views, Otty importer | M | H-1 |
| H-3 | `AGENTS.md`, `sync-agents`, portable skills, knowledge import | S | H-2 |
| H-4 | Work log + stop check; a real Claude → Codex switch on one branch | S | H-3 |
| H-5 | Foreman core, one pool, build stage overnight, decision trailers, briefs, digest | M | H-4 |
| H-6 | Door detection, Needs you, merge queue, release gate | M | H-5 |
| H-7 | All pools, reserve, routing, cross-vendor review, review pruning | M | H-5 |
| H-8 | Research and groom stages against direction.md | M | H-6 |
| H-9 | Health metrics and self-throttling, bloat checks | S–M | H-7 |
| H-10 | UI, read-only then editing, per [docs/design](docs/design/README.md) | M–L | H-6 |
| H-11 | Holt builds Holt: its own roadmap moves into `.factory/items/` | S | H-5 |
| H-12 | Git host adapter: `pr` landing, host CI as a gate, release publishing, issue import (§7.7) | M | H-6 |

## 16. Open questions

- Usage meters are unofficial for every vendor; how much reserve is safe until the ledger is calibrated?
- Store items in Backlog.md's format to reuse its board, or keep this schema? (It lacks rules, evidence and risk.)
- Cloud runners (Claude Code cloud, Codex cloud) for stages that don't need the Mac: in H-7 or later?
- Language for the CLI and foreman: Node, to share the verify kit as-is?
- Land per step (§7.7) or per item? Per step keeps PRs small; per item gives one PR to read per feature.
- Do host CI minutes count as a usage pool (§7.3) when they are metered?
- Bugs: a `kind: bug` item, or ideas from issue import (§7.7) only?

## Research it builds on

Spec-driven toolkits (GitHub Spec Kit, Kiro, BMAD, Tessl), agent task stores (Backlog.md, Beads), orchestrators
(Conductor, Vibe Kanban, Claude Squad, Gas Town), standards (AGENTS.md, Agent Skills, ACP), StrongDM's software
factory and Dan Shapiro's five levels, Ralph loops and Addy Osmani's Compound Product. An ESEM 2026 study of 88k PRs
found that spec documents alone didn't reduce defects, so the checks, not the documents, carry the weight here.
