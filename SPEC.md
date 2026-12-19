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
5. **Owner reviews decisions.** Reversible choices are made and logged by workers; irreversible ones (§6) wait
   for the owner. Releases, not merges, are the owner's gate.
6. **Lean code.** The smallest change that fully works; reuse before adding; deletion beats addition.
   Maintainability is measured (§10), not hoped for.
7. **Effort, never time.** Work is sized S / M / L (§4.1). No plan gives days, weeks or hours.
8. **Outside text never chooses actions.** Research reads untrusted pages, so it can only propose; it can't plan or
   build (§11).
9. **Stack-agnostic.** Any project with code in git, from web apps to firmware to trading systems. Holt knows no
   language, build tool or platform; `config.yaml` names the commands, manifests and resources a project needs.
10. **Brain and muscle.** Subscription accounts never run unattended (vendor terms): they run only when the owner
   acts. One action may run one item's whole chain (plan, build steps, review), like one prompt in the owner's
   own session; nothing it starts is retried or carried past that item or a failure without another owner action.
   Autonomous runs use API-key accounts only (§7.9).

## 2. Roles

| Role | Who | Does |
| --- | --- | --- |
| Owner | You | Briefs and approves direction, answers irreversible decisions, approves releases, audits a sample |
| Foreman | Holt's daemon (code) | Picks, schedules and dispatches work, spends usage, merges, reports |
| Workers | Any coding agent, headless | Research, plan, build, review, one step per run |
| Checks | Code | Check levels, size checks, stale paths, risk level, irreversible-change detection |

## 3. Layout in a project

```
AGENTS.md                 canonical agent instructions, short; CLAUDE.md is "@AGENTS.md"
src/**/AGENTS.md          generated: the rules for that area only
.factory/
  config.yaml             routing, needs, check levels, risk, irreversible paths, budgets
  direction.md            vision, pillars, current priorities, no-go list (drafted from the owner's brief, owner-approved)
  items/H-12.md           one per idea or plan (§4)
  rules/<slug>.md         one per rule, with what enforces it
  knowledge/<slug>.md     durable lessons and preferences, shared by every agent
  work/<branch>.md        work log for an active branch (§4.4)
  checks/<slug>.md        manual / smoke checklist steps, by stable slug
.agents/skills/           portable SKILL.md files; .claude/skills links here
docs/<slug>.md            long-form prose with a kind header (§4.6); Holt's views of it are in the app
~/.holt/config.yaml       machine: agents, accounts, runners, devices, projects and their shares
~/.holt/state.db          operational state for every project, outside git: runs, usage, queue, locks, metrics
```

Plans live in git, operations in the database. Accounts, machines and devices belong to the owner, not to a
project, so their config and the one database are per machine, shared by every project and worktree.

## 4. Records

### 4.1 Item

```yaml
---
id: H-12               # allocated by the foreman on main only (§7.1), so branches never collide
title: Usage accounts
kind: plan             # idea | plan
status: planned        # idea · considering · planned · building · built · shipped · parked · rejected
impact: H              # H | M | L
effort: M              # S | S–M | M | M–L | L
pillar: autonomy       # from direction.md
depends_on: [H-10]
source: research/2026-11-29   # owner | research/<date> | issue/<n>; only owner is trusted
reason:                # required for parked / rejected
done_when:
  - The foreman starts nothing on an account marked empty until its reset time
steps:
  - { n: 1, title: Count tokens from headless output, effort: S, status: planned }
  - { n: 2, title: Store usage, effort: S, status: planned, irreversible: new table in state.db }  # asked before it's built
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
Decision: SQLite index over a JSON scan | over: in-memory | because: 5k items
```

- Written by the builder in the same run, only for a choice a reviewer couldn't guess. Most commits have none;
  an item has at most three.
- An irreversible one (§6) ends with `| irreversible` and must have been approved first; the merge queue refuses
  an unapproved one.
- No separate decision files. `holt decisions` reads them from git.

### 4.4 Work log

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

### 4.6 Doc

Long-form prose that can't be a record: design, requirements, research, reviews. One per file in `docs/`, with a
header that tells code what to do with it:

```yaml
---
kind: reference            # reference | review | research
paths: [src/renderer/**]   # reference only: the areas it governs
---
```

- **reference**: a worker must follow it. `sync-agents` links it from the nested `AGENTS.md` of its `paths`, so a
  worker in that area is told to read it and others never load it.
- **review**: temporary. Each action in it becomes an `idea` item; the doc is deleted once none is left. A review
  untouched for `limits.stale_merges` merges shows in the digest.
- **research**: background, no duty to read. Written by the research stage, it is marked untrusted like its ideas.

A worker writes a doc only when its step's `done_when` names one, or as research. Handoffs stay in the work log;
docs are not a forum or a scratchpad.

## 5. The loop

| # | Stage | Who | Starts when | Output |
| --- | --- | --- | --- | --- |
| 0 | Direction | strong model, read-only repo, no web | the owner's brief | direction.md, once the **owner approves** |
| 1 | Research | cheap model, read-only, web | auto, when ideas run low (§7.2) | notes + `idea` items marked untrusted |
| 2 | Prioritise | cheap model | auto | scores, merges duplicates, re-sorts against direction.md |
| 3 | Plan | strong model | **owner approves** the idea | `plan` item with steps and done_when |
| 4 | Schedule | foreman (code) | auto | queued steps |
| 5 | Build | best available agent, one step per run, own worktree | auto | commits + decision trailers + work log |
| 6 | Verify | checks, then review by risk (§8) | auto | pass, or back to 5 (max N tries), then "needs you" |
| 7 | Merge | merge queue | auto, unless an irreversible change is unapproved | main |
| 8 | Release | foreman assembles | **owner approves** | tag + generated changelog |

"auto" above is `autonomy: full`. Under `split` (the default), stages 0–3 start only from an owner action, and
unattended stages run on API-key accounts only (§7.9).

Approval in stage 3 is per idea, by title: **Up next** on Next lists ideas by value, and the owner picks some and
presses **Start these**, or rejects one with ×, opening an idea's details only when the title is not enough. It is
the owner's only gate before building: the plan written after it is a reversible choice, so it is scheduled
without a second approval; anything irreversible in it still waits for the owner (§6). That approval is also the
barrier between untrusted research and what gets built. **Find next work** runs research then prioritise as one
owner action; an optional focus note travels in the request and the research skill keeps every idea to it.

An idea the owner writes is answered at once: a read-only `take` stage (on the `ask` route, else `build`, so the
cheap model) returns its fit with the direction, overlapping items, effort, risks and a sharper rewrite, shown on
the item. It changes no record. **Build** on the idea is its approval: it starts stage 3 as an owner action, with no
idea review. A read-only `ask` stage answers the owner's question about a run, Needs you card, item, doc or the whole project from a
context bundle built and capped in code (§13); **Ask frontier** puts the same question on the `plan` route.
Brain stages see the board as one short entry per item (id, title, kind, status, size, pillar, depends_on), never
every record's full header.

Stage 0 runs when a project is added and whenever the owner asks for a redraft. The brief is whatever the owner
has: the main idea, and any vision, pillars, priorities or no-gos, in a few lines. The worker reads it and the repo
(README, manifests, layout), fills every section of direction.md, marks what it inferred rather than took from the
brief, and asks at most three questions where the brief leaves a real gap. The draft waits in Needs you: approve,
edit then approve, or redraft with a note. Nothing else runs on the project before a direction is approved. Later
changes are a direct edit or a redraft from a new brief.

## 6. Reversible and irreversible changes

| Change | Examples | Who decides |
| --- | --- | --- |
| reversible | internal structure, naming, component design, which existing helper to use | worker; logged as a decision if not obvious |
| irreversible | schema migrations, stored data formats, public API, IPC or wire shapes, memory or flash layouts, new dependencies, guarded paths, cost, anything against direction.md | owner, before it's built |

Irreversible changes are detected **in code** from `config.yaml`, never left to the worker's judgement:
- `irreversible.paths`: paths and patterns, such as migration folders or a flash layout file.
- `irreversible.manifests`: dependency manifests (`package.json`, `Cargo.toml`, `pyproject.toml`, `go.mod`,
  `platformio.ini`, …). An added dependency is irreversible. Holt ships parsers for common formats as adapters; a
  manifest with no parser counts any change as irreversible.

A worker may also raise one. The question to the owner is short: the choice, two or three options, a
recommendation. Only that item waits; other work keeps going.

## 7. Foreman

### 7.1 Core

A local daemon (launchd on macOS, systemd elsewhere), one per machine, serving every project listed in
`~/.holt/config.yaml`. It is shaped like a job runner:
- One store (`state.db`), one state machine per run; every status change goes through one `change()` that saves
  first and refuses illegal moves.
- One timer set for the next due thing; no polling. Catches up once on wake or launch.
- **Pause** everything or one project, saved, with an optional end time. Pause starts nothing new; running runs
  finish their step. Stopping a run from **Runs** holds only that step through a Needs you card and does not pause
  the project (§7.5).
- A new project starts paused. **Start** is the first resume, allowed once direction.md is approved and
  `holt check` is green. Start answers at once and runs the standard checks in the background; a red
  result keeps the project paused and says why in the engine events.
- Sole writer of item ids and of `main`.
- `holt foreman install` writes and loads the launchd or systemd unit.

### 7.2 Picking work

Ready = unblocked, gate passed, step status `planned`. Order: value per effort, then dependency depth, then age.
**Owner items are spaced, never a brake.** The owner's review never slows the factory; usage comes first.
- Nothing waits on the owner but the one item that needs them. Unanswered questions, unread releases and
  audits don't stop or slow other work, and there is no cap on what waits in Needs you.
- What needs the owner (irreversible questions, releases, audits) reaches Needs you in batches at
  `owner.sittings` (start: once a day, with the digest), so asks are as far apart as possible. The foreman orders
  steps so each batch is ready by its sitting: a step that will raise a question is started early enough to ask
  at the next one, and other work fills the time in between.
- Merged work never waits for a release; a release candidate is cut at a sitting from whatever has merged.
- Capacity is left unused only when nothing is ready at all: no approved step, refactor or test step from §10,
  and research already at `limits.idea_floor`. The digest says so, since only the owner's approvals add work.

**When each stage runs.** Build, verify and merge run whenever a step is ready and an account is within its pace (§7.3). Research
runs when a project has fewer than `limits.idea_floor` ideas waiting for review, at most once per `research.every`.
Prioritise runs after research, a new idea or a direction change. So a newly started project only researches and
prioritises, within `budget.overhead` (§10), until the owner approves its first ideas.

**Each time an account is within its pace**, the foreman decides, in code and in this order:
1. Project: the ready one furthest below its `share`.
2. Step: that project's best ready step, by the order above.
3. Worker: the first agent in the stage's route whose account is within its pace (§7.4); an account whose window
   is about to reset with its share unspent goes first.
4. Go: start if the step's cost estimate fits that account's pace; else the step waits for the next account that
   fits. Long steps prefer windows outside `owner_hours`.

Across projects, accounts are split by each project's `share`. The next run goes to the ready project furthest below
its share. A project with no ready work leaves its share to the others.

```yaml
projects:                 # ~/.holt/config.yaml
  otty:     { path: ~/Projects/otty, share: 2 }
  firmware: { path: ~/Projects/fw,   share: 1 }
```

### 7.3 Accounts

Accounts are the owner's, so they are machine-wide (`~/.holt/config.yaml`), with one usage log in `state.db` for every
project. Two projects never spend the same subscription twice.

```yaml
agents:
  claude: { run: "claude -p --output-format stream-json", accounts: [claude-sub] }
  codex:  { run: "codex exec --json", accounts: [chatgpt-sub] }
  gemini: { run: "gemini -p --output-format json", accounts: [google-sub] }
  api:    { run: "...", accounts: [api-key] }
accounts:
  claude-sub:  { windows: [5h, 7d], reserve: 0.3, owner_hours: "09:00-19:00" }
  chatgpt-sub: { windows: [5h, 7d], reserve: 0.2 }
  api-key:     { monthly_cap_usd: 50 }
```

- **Measuring:** no vendor reports what's left, so the foreman keeps its own usage log: tokens per run from each CLI's
  JSON output; a limit hit marks the account empty until the reset time in the error; each window's real size is
  learned from where hits happen. Unofficial meters (ccusage, codex usage tools) are optional, behind an adapter,
  marked fragile.
- **Spending: one plan for the whole pool.** Every connected account is planned together, each in its own units
  (tokens, messages, dollars). The aim is to use every week fully without burning a window early:
  - **Week:** each account's weekly limit is split over the windows left in its week, weighted so windows outside
    `owner_hours` take more and those inside hold `reserve` back for the owner's own sessions.
  - **Window:** a window's share is paced across it, not spent at once. A run starts only while the account's
    spend in the window is at or below the share for the time elapsed, plus one step's estimate, so work is
    spread through the window and the account is never empty when the owner needs it.
  - **Use it or lose it:** near a window's reset, unspent share and any `reserve` not needed by then go to that
    account's next steps first. A window cut short by a real limit hit lowers that account's learned size.
  - **Accounts without windows** (`monthly_cap_usd`) are spread evenly over the month and used last, after the
    subscriptions, which are lost if unused.
- **Cost estimates** per step come from its effort size, refined from the usage log.

### 7.4 Routing

```yaml
route:
  direction:  [claude:opus, codex]
  research:   [gemini, claude:haiku]
  prioritise: [claude:haiku, codex:mini]
  plan:       [claude:opus, codex]
  build:      [claude:opus, codex, gemini]
  prereview:  [deepseek]         # optional cheap first pass; the frontier reviewer sees only what it passes
  review:     [claude:sonnet]    # normal risk; or { vendor: different_from_builder }
  review_guarded: [claude:opus]  # guarded or irreversible; falls back to `review`
needs:                            # per stage or check level: labels a runner must have
  smoke: [macos]
  hil:   [device:nrf52-dk]
```

First choice with capacity wins; a limit hit mid-run falls through to the next agent.

Runners and devices are machine-wide, like accounts:

```yaml
runners:                  # ~/.holt/config.yaml
  local: { labels: [macos, arm64] }
  cloud: { labels: [linux] }
devices:
  nrf52-dk: { runner: local, port: /dev/tty.usbmodem1 }
```

A stage runs only on a runner that has all its `needs`; one with no `needs` may run anywhere. A `device:` need is
an exclusive lock in `state.db`, held for the run, so two runs from any project never share a board, an emulator
slot or a test account. A project names its own resources the same way.

### 7.5 Runs

- One step per run, fresh context: `AGENTS.md` (+ the nested one for the touched area), the item, the step, the
  work log, the area's code map. Never the whole history.
- Prompt order keeps caches warm: stable parts first, the step last.
- Each run is in its own worktree, with a narrow permission allowlist, no access outside the worktree but the
  devices it holds, and caps on steps and tokens.
- A run ends with: commits, work log updated, `holt check quick` green, or a stated reason it can't be.
- Bookkeeping is the foreman's, so it never fails a step: before checks it restores `.factory` files other than the
  step's work log to main, regenerates agent files, runs the project's `format` commands (`config.yaml`), and
  stamps the work log (also on a verification-only rerun).
- Worktrees share the project's git config. An agent that changes it outside branch tracking has the change undone
  and its run failed.
- Interrupted (limit, crash, sleep): the next worker resumes from the work log automatically. A run stopped from
  **Runs** instead holds only its step through a Needs you card and does not pause the project; Resume continues
  from the same work log.

### 7.6 Merge queue

Green steps merge into `main` one at a time, rebased first; a conflict goes back to stage 5 as its own step.
Every build run and reverify first rebases its branch onto `main`, so no run checks or reviews stale code. On a
conflict, reverify stops before checks; a build run gets the branch as `main` plus one commit holding the conflict
markers, the worker resolves them by editing files only (its sandbox cannot write git metadata), and the foreman
refuses leftover markers and squashes the result onto `main`.
Checklist and smoke steps use slugs, so parallel branches never renumber.

### 7.7 Git host

- **Branches:** one per step, `h-12/2-usage-log`, cut from `main`; every run of that step uses it. Its work
  log is `work/h-12-2-usage-log.md`. Each step merges on its own, so diffs
  and reverts stay small; a whole item is read at its release (§9).
- **Merging**, set by `git.merge` in `config.yaml`:
  - `local`: no host. The foreman rebases, fast-forwards `main` and pushes if a remote exists.
  - `pr`: the foreman pushes the branch and opens a PR with the step's report as its body. It merges by rebase
    once green: `holt check standard` plus the host's required checks. Never squash, so trailers survive.
- **Host adapter:** `open_pr · update_pr · checks · merge · tag_release · list_issues`. GitHub through `gh`
  first; GitLab through `glab` later. No adapter means `local`. Hosts are adapters, like agents (§12).
- **Who pushes:** only the foreman, with the host CLI's own login. Workers commit in their worktree and have no
  push rights or tokens. Protect `main` so only the foreman can write to it.
- **Owner edits** from the UI (direction, docs, item status, answers) are record-only commits the foreman makes on
  `main` at once: no step, no queue, no checks beyond the doc header.
- **Releases** (§9): the foreman tags `vX.Y.Z` on `main` and, with a host, publishes the generated changelog.
- **Issues:** open host issues are imported as `idea` items marked untrusted (`source: issue/123`), so they reach
  a build only once the owner starts it from Up next. Shipping the item closes the issue with a link to the release.

### 7.8 Owner work

- **Take a step:** `holt take <id>` marks it `owner`; the foreman schedules nothing on it. The owner works on the
  step's branch and keeps its work log. `holt give <id>` hands it back to workers.
- **Merge own work:** the owner's branches go through the same queue, `holt merge <branch>`: same checks, same
  detection, but the owner's irreversible changes count as approved. So the foreman stays sole writer of `main`.
- **Failed items** (§9) offer: retry with a note (added to the work log), split the step (back to stage 3 for
  that step only), park with a reason, or take it. **Escalate** is a retry that runs the step on the `plan`
  route (the brain) as an owner action; the run's request file keeps that route for its later tries.

### 7.9 Brain and muscle

Subscription plans (Claude, ChatGPT, Gemini) are for a person's own attended use, so every account has a `billing`,
and the foreman enforces in code who may start a run on it. Prompts never decide this.

```yaml
autonomy: split           # ~/.holt/config.yaml: split (default) | full
accounts:
  claude-sub: { billing: subscription, windows: [5h, 7d] }
  deepseek:   { billing: api, monthly_cap_usd: 50 }
```

- **`billing`**: `subscription` or `api`. Omitted, it fails safe: an account used by a CLI agent adapter is
  `subscription`; one used only by an owner-defined API connection is `api`. An API key used through a CLI says
  `billing: api` explicitly.
- **Owner action**: a click in the app, a CLI command, or an MCP tool call from the owner's own session. It starts
  the runs it names at once, ahead of automatic work and outside soft pacing (hard caps, cooldowns and locks
  still hold). If the parallel cap is full they wait at most 15 minutes, then expire and show "click again".
  Runs started on approving an idea batch, a direction or a release are that click's runs, including the
  direction prune and the prioritise that follows a research click; a project paused at that moment runs them
  on its Start click instead.
- **Subscription runs** start only from an owner action. **Build** on an idea is one action for that item's
  chain: plan, each step in order, checks, the one item review (§8) and merges, each run started only as the one
  before it passes. They are never retried, repaired or carried past the item automatically: a failure, a
  malformed answer or a follow-up stage outside that chain on a subscription account comes straight to Needs you
  (not held for a sitting, since the owner just acted), with a one-click Retry that is itself an owner action.
  A mid-run limit hit falls through only to accounts the same trigger allows.
- **Brain stages**: direction, research, prioritise, plan, status and owner-requested review. **Muscle**: build, the
  automatic item review (§8), the format repair of any stage answer (`route.repair`), and the
  owner's `take` and `ask` (on the `ask` route, else `build`). Ask frontier and Escalate run on the `plan` route.
- **`split`** (default): brain stages run on owner action, on any account, typically the subscriptions. Muscle runs
  automatically on `api` accounts only. Research and prioritise lose their timer and become buttons. A step whose
  route has no `api` account waits with that reason and a **Start now** button (an owner action, so a subscription
  may run it); its verify review then needs an `api` reviewer or waits as a **Review** button.
- **`full`**: every stage, brain included, runs automatically, on `api` accounts only. Owner actions may still use
  subscriptions.
- **Visible**: Models shows each account's billing and Settings the mode; Runs and Usage say which runs were owner-started and
  why automatic work waits. With no `api` account, split mode still works fully by clicks.

## 8. Verification and review

Automatic review and fall-through follow §7.9: unattended reviews use `api` accounts only.

Code first, costing no tokens:
- the project's check levels (`quick` on stop, `standard` before merge, `full` when `config.yaml` says so)
- coverage floors and lint baselines that only go up; a baseline never changes in the PR it excuses
- **size checks:** net lines added vs the step's effort, not counting tests and docs (an S over its limit goes back with "simplify"), duplication
  and complexity limits on changed files, new files and exports must have a user, dead code (the project's tool: `knip`, `vulture`, `cargo udeps`, …)
- stale paths: every path a doc or rule names exists; views regenerate cleanly; every doc has a valid header
- stale docs: a reference doc unchanged while its `paths` changed in `limits.stale_merges` merges
- risk level from paths (`low | normal | guarded`); irreversible-change detection (§6)

Agent review runs once per item, on its last step before that step merges, over the whole item's diff: each
earlier step's recorded merge plus this branch. Earlier normal-risk steps merge on their checks; a guarded or
irreversible step keeps its own review. Findings go back to the last step's builder, and the re-review sees only
the fix. By risk only:

| Risk | Review |
| --- | --- |
| low | none beyond checks |
| normal | `route.prereview` (cheap) first, then `route.review`: the diff, done_when and steps only, a few turns |
| guarded or irreversible | the same cheap pass, then `route.review_guarded` from another vendor, free to read the repo, plus a security pass |

A review gets the diff, the item's outcomes and steps and a one-line check result, never the whole backlog or the
check log. Every finding carries a `fix` the cheap builder can apply. A re-review gets the diff since the last
failed review and those findings, and checks only that they are fixed and nothing new broke. Two failed frontier
reviews of one item go to the owner instead of a third.

Every review records what it caught. A review that catches nothing real in `review.prune_after` runs at a risk
level is switched off for that level; a rise in missed bugs (§10) switches it back on.

## 9. Reporting

- **Report** per item, assembled by code (no model): the one-line summary, decision trailers, risk level, check
  results, diff stats, anything not done. Detail is a link, never inline.
- **Needs you:** one queue: direction drafts, irreversible-change questions, ideas to approve, releases, items that failed N times, audits.
- **Digest**, once a day: shipped, merged, waiting on you, usage spent vs budget, health (§10), stale docs and
  old reviews (§4.6).
- **Notify** only when a batch reaches Needs you at a sitting (§7.2). Notifiers are adapters: the app's native
  notification first, opening the batch; then a phone push (ntfy or similar).
- **Release:** the foreman assembles the release's reports and the irreversible decisions in it; the owner approves; the
  changelog is generated from item summaries. `release: false` in a project's config asks no release question, so
  merge is the end of the loop; `holt init` writes it for new projects.
- **Audit:** a random sample (`audit.rate`: 1 in 10 when unset, 0 in new projects from `holt init`) joins Needs you for a deep look. The owner records
  `ok` or `missed` with a note; `missed` tightens that risk level.
- **Phone push is read-only by design.** Answers go through the socket (§12), so Holt has no remote surface.

## 10. Health and economics

Measured per project, shown on the dashboard, and acted on by the foreman:

| Metric | Action when it worsens |
| --- | --- |
| tokens per shipped item, by stage | over `budget.overhead` (start 15% on non-build stages): cut the lowest-return stage |
| revert rate, missed bugs (found after merge) | more changes sent to the owner; review back on; auto-merge off for that risk level |
| verify failure rate | smaller steps |
| net lines per feature, duplication trend, dead exports, churn (a file changed again soon after) | queue a refactor step before the next feature |
| work off direction.md | flag in the digest |

Budgets and thresholds are config, tuned from measured runs; the starting numbers are placeholders.

## 11. Safety

- Research has no write access beyond `idea` items marked untrusted; owner approval is the only path to a plan.
- The direction worker reads only the owner's brief and the repo, with no web, so direction.md never carries
  untrusted text.
- An untrusted item's or research doc's text is quoted, never followed, by later stages.
- Limits live in the foreman: spend caps, pause, refusing unapproved irreversible changes at merge, guarded paths never merged without their
  review, baselines never moved by the change they excuse.
- Workers never see secrets; the foreman holds the agents' auth.
- Everything the foreman does is in `state.db` with how to undo it (revert the merge, re-open the item).

## 12. Agent-agnostic layer

- `AGENTS.md` is canonical and short. `holt sync-agents` generates `CLAUDE.md` (`@AGENTS.md`), `GEMINI.md`,
  nested `AGENTS.md` per rule and reference-doc `paths`, skill links (`.claude/skills` → `.agents/skills`) and each agent's hook config.
- Hooks don't port, so each agent's stop hook only calls `holt check quick` and the work-log check.
- Holt is one static Rust binary, `holt`: CLI, foreman, checks and MCP server. A project needs no runtime for it,
  whatever its stack.
- The foreman serves one local API on a Unix socket only the owner's account can open; no HTTP port. The CLI,
  the app (§13) and the MCP server are its clients.
- Ways in, each optional beyond the first: files, the `holt` CLI, the MCP server.
- Adapters (agents, hosts, notifiers, manifest parsers beyond the built-in ones) are external commands that speak
  JSON, so none is compiled into the core.
- CLI: `holt init · direction · ready · new · move · take · give · merge · pause · resume (start) · audit · check [level] · log ·
  decisions · report <id> · sync-agents · ui · mcp · foreman [install]`. The CLI can do everything the app can.
- `holt init` registers the repo in `~/.holt/config.yaml` and writes `.factory/` with a `config.yaml` filled from the
  manifests and check commands it finds. `holt direction "<brief>"` runs stage 0 and puts the draft in Needs you.
- Skills (SKILL.md): `direction`, `plan`, `build-step`, `review`, `research`, `prioritise`, `status`. Each is short and points at records.

## 13. UI

Design: [docs/design/README.md](docs/design/README.md) (tokens, components, screens, live engine).

A native app built with Tauri: a menu-bar icon showing what waits on you and account use, and a window with these
views. `holt ui` opens it. It bundles the `holt` binary; its one action outside the socket is running
`holt foreman install` on first launch, since the socket needs a foreman. Otherwise it is a client of the
foreman's socket (§12) and reads and writes nothing itself:
- **Nav**, in the order of use: Next, Board, Runs, Debug, Direction, Docs; **More** folds Health, Usage, Models
  and Settings, and opens by itself on one of them. Labels name the control; explanations live in the `?` guide.
- **Welcome** (first launch, while there is no project): start the foreman, connect a model, add a project.
- **Settings:** foreman, workers and `autonomy`, runners and devices, projects. Writes `~/.holt/config.yaml`.
- **Models:** **Brain and muscle** first: pick the brain (direction, research, prioritise, plan; runs on your
  clicks), the muscle (build, repair; runs on its own) and which of them does per-step reviews. Then connections
  (each CLI's sign-in opens its own login; API keys stay in Keychain). Accounts, limit estimates, live routing and
  per-stage route groups sit under **Advanced**.
- **Add project:** pick a folder, `holt init`, review the detected config, write a brief and approve the drafted
  direction.md, run `sync-agents` and `check` until green, set the share, then **Start**.
- **Board:** items by status, sorted by value per effort, an "unblocked" filter, a **Shipped** switch, **New idea**
  (`source: owner`, which opens the item with **Holt's take** and **Build / Keep as idea / Drop**; its **Build now**
  skips the take and starts planning, for quick tasks), and **Find
  ideas**, **Prioritise** and **Check status**.
- **Item:** spec, steps, done_when with evidence, decisions, report, Holt's take, and **Build** on an idea.
- **Ask** and **Ask frontier** on every Needs you card, run, item and doc, and on the whole project from Next (the
  context is the direction head, the compact board, the last 15 runs and open needs); answers show in place,
  newest first. Take, ask and diagnose run even while the project is paused: they change no records.
  Failed build cards also offer **Escalate**.
- **Debug:** one thread per bug, newest first. Sending a description creates an idea with `bug: true`
  (`source: owner`) and starts its plan stage as an owner action; the thread then shows its runs, plan and
  done_when, outcome, and its Needs you cards, answered in place.
- **Next** opens with the live engine, then answers, in order: why nothing runs, what needs me, what to start,
  what is moving, what changed. A **stopped** banner names the one cause with its fix: an unapproved draft,
  direction.md changed since approval (**Approve direction**, `approve_direction`), or a paused project (**Start
  project**). **Needs you** holds the cards, every build waiting for review (**Start review** or **Review
  yourself**) and one **Run all** for runs that wait only for an owner click. **Up next** lists ideas by value, top
  five, each with ✓ (picked by default) and ×; **Start these (n)** resumes a paused project and plans each picked
  idea as an owner action. Below them, **Find next work** with an optional focus note. **In progress** lists open
  items with steps built; **Since you were last here** lists builds merged or failed since the last visit; then
  **Ask about this project**. Usage, health, decisions and recent runs live on their own views.
- **Runs:** active runs: agent, step, last work-log line, PR and CI; merge queue; recorded decisions.
- **Needs you:** the queue, answered in place.
- **Brain actions** (§7.9), on Board, Item and Direction: **Redraft**, **Research**, **Prioritise**,
  **Plan**, **Review**, each with a model picker that offers subscriptions. Settings holds the `autonomy` toggle.
- **Usage:** each account's estimated use against its pace line, reserve, each project's share, what's scheduled
  into which window, and any capacity left unused because nothing was ready.
- **Health:** §10's metrics, and a **Routes** table: runs, merged, first-pass rate, tokens and cost per stage and
  agent.
- **Direction:** edit direction.md, or redraft it from a new brief.
- **Docs:** `docs/` by kind: edit any doc in place, see which areas a reference governs, how many actions a
  review has left, and which docs are stale. Saving commits at once (§7.7).

Edits go through the socket; the foreman writes the files and commits. Read-only first, except Direction and Docs,
which edit from the start. **Pause / resume** sits in the menu bar and the nav for everything, and in each
project's menu for that project; a paused project shows as paused on every view. The owner's flows are in
`docs/user-flows.md`.

## 14. From Otty

| Moves to Holt | Stays in Otty |
| --- | --- |
| `tools/verify` (tiers, risk, routes, coverage, hooks), ported to Rust | the rules' content, AUTONOMY, DESIGN, the pillars |
| the ship flow → `build-step` + merge queue + report | the smoke harness's fake world, eval, ui-preview, art |
| the PR template → the report | |
| rule coverage and docs-drift tests → `holt check` | |
| the S/M/L scale, value-per-effort scoring, statuses | |
| Claude memories (preferences and lessons) → `knowledge/` | |

Otty adopts Holt after H-4, with an importer that splits DEVLOG, BRAINSTORM, CHANGELOG and RULES into records
(`holt import otty .` on a clean `main`, review the diff, `holt sync-agents`, install `holt` in Otty's CI). Holt
keeps what it needs from Otty in `crates/holt/assets/otty/` and test fixtures, so nothing later reads Otty's repo.
Its other docs get a header (§4.6): DESIGN and REQUIREMENTS are `reference`; AUTONOMY and EFFICIENCY are
`research`, with the lines that steer moved to direction.md; UX_REVIEW, FIRST_RUN and LAUNCH_READINESS are
`review`, emptied into items once by the owner or one plan run, then deleted.

## 15. Roadmap

The canonical milestone plans, implementation detail and acceptance evidence live in
[.factory/items/](.factory/items/). See the [generated roadmap](.factory/views/roadmap.md),
[build conventions](docs/building.md) and [code layout](docs/architecture.md).

### The loop as buttons (direction of 2026-12-07)

Holt replaces the owner's prompting loop (implement, review, find ideas, fix) with four one-click verbs, and makes it
cheaper by routing each step to the cheapest model that can do it. The built parts below are described in §5,
§7.8, §7.9, §9 and §13 and in `docs/user-flows.md`. H-32, H-34 and H-26 finish on their own records; H-28 waits.

- **H-35 Cheap muscle, daily (M).** Built: **Escalate** on a failed build retries it on the `plan` route as an
  owner action, and Health's **Routes** table shows runs, merged, first-pass rate, tokens and cost per stage and
  agent. Routing build and review to an `api` connection stays a project `route` setting. Left: an Escalate offer
  driven by a route's measured first-pass rate.
- **H-36 Instant idea response (S–M).** Built: **New idea** sends `take: true`; a read-only `take` stage answers
  `{fit, overlaps, effort, risks, rewrite}` on the `ask` route, else `build`, from the direction, the compact board
  and the idea. The item shows it with **Build**, **Keep as idea** and **Drop**.
- **H-37 Ask anywhere (M).** Built: `ask {project, target, question, frontier}` for `run:`, `need:`, `item:` and
  `doc:` targets. Code builds each context bundle with per-part caps; the answer is kept in the run's request file
  and listed by `answers {project}`. **Ask frontier** uses the `plan` route.
- **H-38 One-click Build (M).** Built: the idea's primary button is **Build** (plan, then build, checks, review and
  merge with no further click on `api` routes; a failure stops at Needs you with Retry, Escalate, Diagnose and
  Ask). The plan skill asks for the fewest steps, each naming files, functions and its check. Left: H-32 step 4's
  Diagnose button and its one action per cause.
- **H-39 Stage context contracts (S–M).** Built: brain-stage prompts get the compact board, not every item's full
  header; take and ask have their own short prompts and a 6-turn cap. Left: a token cap per stage beyond the run cap.
- **H-40 Lean defaults (S).** Built: `release: false` skips the release question; `holt init` writes it and
  `audit: {rate: 0}` for new projects. Sittings were already off by default. Left: cross-vendor guarded review and
  health auto-actions stay as configured.
- **H-42 Next (M).** Built: Next replaces Bridge (§13): the stopped banner and `approve_direction`, Up next with
  per-idea Start and reject in place of the batched idea review, Find next work with a focus note, Since you were
  last here, Ask about the project (`project:` target), Build now on New idea, and a six-entry nav with More.
  `direction_approved` in `status` is true only when the approved text equals direction.md.
- **H-41 Attended chain (S–M, owner approved 2026-12-07).** Built: **Build** on an idea runs its whole chain on a
  subscription as that one click (§1.10, §7.9): plan, steps in order, checks, one item review, merges. It stops at
  the first failure in Needs you with the existing Retry and Escalate, and never starts another item. A step is
  part of the click when its item's last merged plan or build run was; its review inherits the same.
- **H-43 One review per item (M).** Built: normal-risk review runs once, on the item's last step, over the whole
  item's diff (§8). Earlier steps merge on their checks; guarded or irreversible steps keep their own review.

### Three modes on native harness guardrails (proposed 2026-12-18, not yet approved)

Holt routes and gates; the harness runs the agent. The loop (§5), gates (§6, §8), merge queue (§7.6), billing
(§7.9) and reporting (§9) stay as they are. Only how a single agent run is restricted changes, modelled on T3 Code.

- **Modes.** `chat`: an owner thread on a live harness session, in a worktree or the current checkout. It is owner
  work (§7.8), so its branch reaches `main` through `holt merge`. `pipeline`: today's `autonomy: split`.
  `factory`: today's `autonomy: full`.
- **H-44 Session transport (M–L).** One session protocol in the core, ACP (JSON-RPC over stdio), used by every
  mode. An adapter shrinks to the command that starts its ACP agent, plus `status` and `quota`. The per-vendor
  `command`/`parse` code goes. Spike first: check that each harness's ACP agent reports token usage and limit
  resets. Without them, §7.3 pacing can't work, so keep the JSON-lines path for that harness.
- **H-45 Permission modes (M).** A run gets one of Supervised, Auto-accept edits, Auto or Full access, applied with
  the harness's own setting and never emulated. A harness that lacks a mode never offers it, so a route that needs
  it skips that harness. Read-only stages use the harness's plan mode. Defaults: chat uses the project default
  (Full access); unattended builds use Full access, or Auto where the harness has it, and an approval request
  holds the run as a Needs you card. Writes stay inside the worktree; reads follow the harness.
- **H-46 Drop emulated limits (S).** Delete the per-stage shell allowlists, `--allowedTools` lists, agy permission
  JSON, `max_turns` and the behaviour rules in build and stage prompts (tool names, "ultra-fast" rules). Prompts
  keep the task, `done_when`, the work log and the answer schema; the harness reads AGENTS.md itself.
- **H-47 Chat (M–L).** A thread view in the app: send, steer, Stop (allowed only once the turn has started),
  approve or decline (declining with text sends it as feedback), resume through the harness's native session.
  Every way a turn ends settles its open tool calls and approvals.
- **Three rule layers, chosen by who is watching, not by mode.** (1) *Session rules* (T3's) apply to every
  session, chat included. (2) *Unattended rules* add Holt's guards to pipeline and factory runs: scrubbed env,
  per-run token cap and timeout, git-config restore, quoting of untrusted text, approval → Needs you, and the
  billing gate (§7.9). (3) *Workflow gates* (§6, §8, merge queue) apply to every branch that reaches `main`,
  chat branches included through `holt merge`. Code: `session` (ACP client, permission modes) underneath, the
  unattended guard (today's `foreman::agent`) wrapping it, `foreman::chat` beside it. §11 splits into "every
  session" and "unattended runs".

### Log of built slices

H-1–H-3 are built. H-4–H-13 have implemented slices with remaining acceptance held explicitly in their records.
Real Codex demo planning, builds, checks, local merges and owner release tagging passed on 2026-12-01.
External account setup, physical devices and signed distribution still need their corresponding environment.

H-8 implementation: reuse the bounded agent runner in read-only mode for typed direction, planning, research
and prioritisation results; validate and apply only stage-permitted record fields in code. Idea approval is
required before planning. Existing projects without a research schedule stay unchanged.

H-7 implementation: anchor account windows persistently, reserve estimated in-flight usage, apply owner-hour
reserves and weekly window shares, rank projects by normalised spend/share, and enforce monthly USD caps only
with metered dollar usage. Keep reset wakeups deterministic.

H-13 implementation: select the local runner by stage/check labels and claim device locks atomically with
run dispatch, releasing them on interruption/failure/completion. Surface unavailable needs as waiting, not green.

H-9 implementation: enforce effort-sized diffs, record usage/failure/churn/duplication metrics after merges
and nightly, and apply conservative smaller-step/refactor/review actions from measured signals.

H-12 implementation: a host-neutral persisted PR queue and external GitHub CLI adapter; match-head merges,
required green checks, rebased local main recovery, and explicit release publishing. Default mode remains local.

H-7 review implementation: run bounded read-only diff/outcome reviews after deterministic checks; require a
different adapter and a security pass for guarded work, fall back to an owner gate when no such vendor exists,
and prune only measured zero-yield normal reviews. Preserve retry diagnostics independently of display status.

H-11 implementation: migrate every milestone and its acceptance notes into typed `.factory/items/` records,
retain unverified acceptance as owner-held steps, and exercise a contained remaining task in an isolated local
self-hosting clone before applying its verified patch to this development branch.

Plain failures: each Needs you card names what happened and what to do, read from its report in the app (a
conflict's retry carries a filled-in rebase note); `format:` commands run before checks so formatting never fails a
step.

Owner-first UX: Bridge leads with Needs you (incl. waiting reviews and one Run all for click-only runs), then
Progress and Usage; Models leads with a brain/muscle picker over route groups; the foreman tidies step bookkeeping
before checks instead of failing the step.

H-29 implementation: one Needs you keydown listener moves the selection with j/k, approves with a, rejects with a typed reason with r, picks options with 1–9, opens the item with o and shows the keys with ?; every key calls the existing act() path with no new API or gate.

H-10 implementation: add a native tray with show/pause/quit controls and a decision count, keep the factory
running when its window closes, and supply the sitting notifier as a separate macOS adapter.

H-12 continuation: import host issues as untrusted, deduplicated ideas and persist release publication jobs
after local owner approval; retry idempotently and surface failures for an explicit retry.

H-6 continuation: an owner can inspect and approve a build whose model review is still queued; cancel the
unstarted review, bind the approval to the code diff, and retain all deterministic merge and irreversible gates.

H-5 budget-stop correction: token-cap and timeout failures wait for owner review rather than automatically
retrying and spending more on the same work. Vendor usage can arrive only at completion, so overshoot is recorded.

H-5 report continuation: expose recorded per-run verification output in item/release reports, and test sitting
cutoffs so a question created after a missed sitting waits for the next one. Notifier errors remain nonfatal.

Trial launcher: describe each launch as making no model calls while preserving existing history and pause state.

Local packaging: remove bundle metadata after ad-hoc signing and verify the complete signature before reporting a successful build.

Review queue correction: reviews finishing an existing build may use remaining account capacity beyond the
soft pacing line; retain hard window/monthly caps, owner reserve and provider cooldowns. Show queued reasons
for capacity, pause and resource waits instead of implying an absent worker.

Review format/recovery fix: give review its own JSON schema; keep verified builds waiting when a reviewer needs attention, and recover only legacy build requeues explicitly caused by reviewer failure.

H-6 continuation: conservatively parse Python dependency names; split only a failed build step into validated smaller steps while preserving completed/later steps; accept owner branches through isolated verification and existing merge gates. Add native and CLI entry points with integration coverage.

H-9 continuation: run configured dead_code/complexity levels during health checks, record failures explicitly, raise review after repeated reverts, and stretch automatic research intervals when measured overhead exceeds budget.

H-6 completion checks: honor configurable deterministic audit sampling and gate irreversible Decision trailers as fingerprinted findings.

H-12 live acceptance correction: an empty host check list is pending, never green; PR merging requires an observed completed check set.

Desktop continuation: connecting an existing agent preserves its adapter/accounts and limits; expose the native app through holt ui.

Verification recovery: persist check subprocess identities before execution, bound check duration, and prevent stopped verification from later advancing to merge.

Research completion: dependent prioritisation may finish an existing research batch beyond the soft pacing line while retaining hard account caps, reserves and cooldowns.

Gemini compatibility: parse complete JSON documents (including pretty-printed output), request plan approval mode for read-only stages and auto_edit for builds, and keep the installed trial CLI discoverable through the launcher.

Local distribution: stage and verify the app outside synced Documents, install a verified copy in ~/Applications, and produce a metadata-free ZIP; retain Developer ID/notarisation as external prerequisites.

Split effort floor: S steps may split into narrower S steps; larger steps must split into strictly smaller effort classes.

Antigravity connection: add a separate agy JSON adapter, using plan mode for read-only stages and accept-edits for builds, preserving sandboxing and canonical token/error reporting. User selected it instead of Gemini CLI for live cross-agent acceptance.

Queue usability: wake at the earliest pacing eligibility time rather than only at a window reset, and allow cancellation of queued proposal stages without changing build steps.

Antigravity & verification resilience: pass explicit headless read-only/shell permission settings for agy, fail clearly when headless permission denials leave empty output, ignore non-JSON diagnostic lines in streaming JSON parsers, and guard verification process registration and owner submission against concurrent stops.

Owner run override & Antigravity builds: allow an owner to start a queued run immediately via `start_run` (bypassing soft window pacing/reserve while retaining hard caps, cooldowns, pause, and locks), and allow `command(*)` inside `agy --sandbox` for build stages.

Now mind-map view: render project items branching into per-step phase rails (`build`, `check`, `review`, `merge`, `ship`) and child stage runs, with a Map/List toggle.

H-10 visual implementation: port the holt-ui reference's shared typography, guides, live engine, Board map,
account dials, health history, item evidence, document editor, setup wizard and menu-bar popover. Read an
owner-only UI snapshot for measured account windows/reservations, run samples/checks, events and decisions;
show unknown data explicitly, never animate invented throughput. Preserve existing task controls, pause state,
editor drafts, reduced-motion preferences and check/approval gates. Validate with API, DOM and native rendering
checks and install a rebuilt local app. Effort L.

Workflow consistency: reconcile idea-review batches against current items and approved planning runs;
returning an unfinished owner step preserves its branch and restores a schedulable planned step. Attach
head-bound foreman verification evidence to model reviews. Add an explicit verify-existing/review retry path
that reruns deterministic checks and review without dispatching a build agent; interruption/failure must never
silently turn that operation into code generation. Preserve failed-review history and all merge gates. Effort M.

Usability and remaining acceptance: make run/item references open their records, keep action buttons compact,
and validate navigation in native WebKit. Exercise direction drafting and cross-vendor continuation in isolated
fixtures with real agents; record health/owner workflow acceptance and rebuild the installed app. Preserve owner
pause state, historical evidence, model budgets and approval gates. Effort L.

Provider-limit recovery: normalize reported relative reset durations in the adapter protocol; retain hard
cooldowns and explain their exact local reset time in queued-run controls instead of offering a misleading
Start now override. Verify the observed Antigravity weekly-limit envelope without consuming more quota. Effort S.

Review workspace correction: mount each read-only review on its head-bound verified build commit, including
retries. Reject missing/stale evidence and modified stage worktrees. Exercise a reviewer reading a file that
exists only on the implementation branch, then retry the live health refactor without coding again. Effort S.

Step-aware review: include the current and remaining steps alongside item outcomes. Review the current
step and existing behavior; require outcomes assigned to later steps only when those steps are submitted.
Verify all item outcomes on the final step. Re-review existing partial work without another coding run. Effort S.

Verification freshness: a foreman commit can follow the worker work-log timestamp. Accept that existing
log only when a passing standard-verification record binds the exact clean commit; any new commit, dirty
file or untracked source still requires a fresh log. Use one explicit timestamp for the foreman’s post-rebase
log refresh and its commit, preventing a second-boundary race from requeueing a valid build. Effort S.

H-4/H-10 continuation: mid-step continuation from one adapter to another through the shared branch and work log
is proven deterministically by `crates/holt/tests/foreman.rs` `a_second_vendor_resumes_the_exact_step_worklog_after_a_limit`;
only the live Claude/Codex/Gemini switch remains open. Expose real stage/project usage in the native wheel without
duplicate pacing logic. Effort S–M.

H-17 live acceptance: capture research, plan, build-step and review output from a signed-in Claude CLI through
`holt-agent-claude`, replay the scrubbed stream-json offline through `parse("claude", …)`, and check each
stage's JSON contract. Effort S.

Models setup: replace separate connection buttons with one connected-first model directory. Let the owner enable
or disable a configured model without deleting its adapter/accounts, and show live install, sign-in, account and
stage information. Disabled models are excluded from scheduling and review routing. Effort S.

Models acceptance: refresh saved connection state immediately after toggle/connect, keep CLI probes confined to
the Models view, include custom aliases and explicit route/model names, and validate persistent off/on plus
disabled build/review fallback against the daemon and native app. Preserve active work and account cooldowns.

H-5/H-7 reliability: add a bounded isolated daemon soak with deterministic adapters, repeated build/check/review/
merge/release cycles, alternating enabled connections and periodic restarts. Persist progress and failures; keep
this measured runtime evidence separate from live-model quota calibration and real cross-vendor acceptance.

H-19 implementation: bound the soak by an explicit positive `--cycles` (accepting `--interval-seconds 0`) and write
a path-scrubbed evidence JSON atomically with `--evidence`, so one bounded deterministic run is citable from H-5/H-7.

Reporting acceptance: derive non-build overhead from reported input/output tokens, keep dollar caps separate,
use UTC monthly boundaries consistently, show observed health and actual queue/pause reasons, and omit absent
measurements. Missed-bug evidence comes from recorded audit findings, never a connection/source-name heuristic.

Desktop reopen: explicitly show the main window on startup and macOS reopen events; closing to the tray must
not leave an ordinary relaunch with only a hidden window. Keep the foreman and existing pause state separate.

Custom model connections: support owner-defined OpenAI-compatible HTTPS chat endpoints in Models. Store the API
key only in the owner's macOS Keychain; configuration holds a Keychain reference, never the secret. Require a
model name, allowlist network access to the entered endpoint, redact secrets from logs/errors, report provider
usage when present, and route only explicit project stages. Reversible and disposable for local use; connection
testing must not ask the model to edit or execute code.

Models and accounts usability: group the model directory by provider with a compact searchable list and a narrow
selection rail, adapted from Magpie’s Agents model picker. Keep shipped presets to the main coding agents and
owner-defined API connections. Show how each account connects to a model and expose add, rename, console login,
reserve/owner-hours/cap editing and safe removal; refuse removal while active work still references it.

Subscription usage correction: read current account percentages/reset times through each adapter’s optional quota method. Codex uses account/rateLimits/read through its signed-in CLI; do not scan chat history or infer provider capacity from tokens. Keep scheduling estimates separate, label freshness/unavailable states, and retain the clock dial. Effort S–M.

Usage/routing presentation (M): adapt Magpie’s Overview allowance cards, period totals, trend and model/account rows while retaining Holt’s clock dials. Stage pills select the live source → Holt → account diagram; animate only dispatched workers. Route groups are compact expandable rows with the existing validated save path. Provider quotas and Holt-only run/token accounting remain explicitly separate; unavailable figures stay unavailable.

Custom provider setup repair (M): expose Add provider at the top of Models, accept an OpenAI-compatible base URL or completion endpoint, store the key in Keychain, refresh the saved connection immediately, and pass the selected connection reference/key to its adapter. Preserve exact model IDs including slashes/hyphens and default to saving without changing project routes. Verify with disposable credentials and no paid calls.

Custom API builds (M): add a bounded chat-completions tool loop with worktree file inspection/editing and sandboxed test commands. Keep command environments free of credentials, enforce turn/token/output/time caps, retain per-turn usage, and leave verification/merge gates with the foreman. Existing connections can opt into build without re-entering their Keychain key. Accept with deterministic adversarial fixtures and a disposable live-provider build when available.

Stable Keychain access (S): custom API secrets are stored through Apple's system Security tool so ad-hoc rebuilds of the Holt app and foreman do not create new Keychain trust identities. Status checks use metadata and never read the secret; reads happen only when a request needs the key, remain out of argv/logs, and existing raw-Keychain items receive a one-time migration from the installed owner session.

Account limit editor (S): show every configured window, including `1d`, beside its active estimate. Saving preserves unrelated windows and allows values above current usage. Run token cap is removable by clearing it; a removed cap is not sent to the adapter and does not interrupt a run.

Finder metadata (S): macOS `.DS_Store` and `Icon\r` files are filesystem browsing metadata, not owner source changes. Exclude them from Holt's clean-main and worker-output checks while retaining strict rejection of every other tracked or untracked change.

GitHub release completion (S): in PR mode, publication pushes the release commit on `main` before creating the remote tag and release. A remote tag alone does not count as shipped when its commit is absent from remote `main`.

Worker capacity and idea automation (S): expose the machine-wide active-run cap from 1 to 32 and explain shared quota effects. Automatic research remains opt-in through project `research.every_seconds` and `research.idea_floor`; generated ideas enter the owner-review gate, and only approved ideas proceed to exact-head planning followed by normal build/review/merge/release routing.

Brain/muscle split (M, H-15): account `billing` (fail-safe default by adapter) and machine `autonomy: split | full`
(§7.9). Runs record their trigger (`owner` or `auto`); the scheduler, retries, format repair, chained stages and
fall-through drop subscription accounts for every `auto` start. Owner actions start at once and expire if never
dispatched. Subscription failures come straight to Needs you with a Retry click. Accept with a test that no `auto`
run ever lands on a subscription account, in both modes, including retry and repair paths.

Redirect (S, H-26): a note on `stop_run` interrupts the verified build worker without pausing the project, writes `Owner: <note>` to its work log and requeues the same run and branch for the owner-triggered worker.

H-31: keep each Needs you entry's Details & evidence open/closed state per need id across votes, option picks and refreshes. Effort S.

H-32: diagnose a failed build inside Holt with a read-only typed stage; code validates the cause and maps each one to a single existing action. Effort M.

H-33: add a process-wide atomic counter to the sandbox tool temp folder name so parallel sandbox tests in one process never collide; keep `fs::create_dir` and add no dependency. Effort S.

Branch catch-up (owner fix): rebase every reused branch onto `main` before a build or reverify; the foreman does the git work and the worker only resolves markers (§7.6). Effort S.

Bundled adapters (S): a bare adapter name resolves next to the `holt` binary before PATH, so a foreman installed
from a terminal still finds the app's adapters. Paths and names with no sibling keep PATH lookup.

Opencode, dollar cost and the owner loop (M): owner-defined API connections run through the `opencode` CLI
(`holt-agent-opencode`), replacing Holt's own chat-completions tool loop. The stored connection and Keychain key are
unchanged; opencode gets the key from the worker's environment and a per-run config whose permissions allow edits
only on write stages and shell only for the step's allowlist. A connection may carry `price: {input, output}` (USD
per million tokens); the owner's price wins over a reported cost, and every usage row keeps `cost_usd`. API accounts
show "Pay-as-you-go · $X this month" instead of an allowance. Claude limits are read with `claude -p /usage`, a
local command with no model call. The app nav follows the owner loop (§13); Setup becomes Welcome and Settings.

Status check (M): work finished outside Holt (by hand, another tool, or an owner verification step with no
branch) has no path to `built`. **Check status** runs a read-only `status` stage that may read the repo and run
`git log`/`git show`, and answers `{"done":[{"id","step","evidence"}]}` for unfinished steps (or step-less items)
that main already proves. Code rejects shipped, built, rejected, unknown, running or evidence-less proposals; the
rest go to Needs you at once. Only the owner's approval, re-checked against current records, marks those steps
built (the item too once every step is), in one commit that lists each evidence line. The **Shipped** switch on
the Board hides shipped items by default.

Connection settings and owner steps (S): **Edit** on a Models row opens the connection's stages (ticks) and, for API
connections, its price, saved together by `update_connection`; ticking every stage stores no restriction. A new API
connection may run only the stages it is routed to. The plan stage may set `owner: true` on a step a worker cannot do
(the owner's sign-in, subscription, device or judgment, or a `.factory/` record change), so such steps never reach a
worker. Stage answers are read up to the end of the first JSON object, so a note after it no longer fails the run.
Research proposes at least half new capabilities toward the Vision, looked up against comparable tools, and at most
one test, evidence or review-hygiene idea per batch.
Asking for a brain stage again replaces a run the owner stopped (`interrupted`); a queued or working one still
refuses the second request.

Review cost (S–M): reviews were 82% of frontier spend (Opus, ~100 KB each, ~4 per merged step). Trim the packet,
cap normal-risk turns, route review by risk (`prereview`, `review`, `review_guarded`), require a `fix` per finding,
re-review only the delta, and send a step's second failed frontier review to the owner.

Debug tab (S): the owner describes a bug like chatting with an agent. A bug is an idea marked `bug: true`, not a new
`kind` (kind changes to `plan` when planned; the mark stays). `new_item` takes `bug` and returns the new id; the app
then calls `approve_idea`, so describing the bug is the approval and plan → build → verify → merge run unchanged.
The thread is read from the item, its runs and its Needs you rows; no new state.

H-25 implementation: render build diffs per file and hunk in the app, let the owner comment on any diff line, and send those comments to the work log through a requeue that cancels the queued model review. Effort S–M.

H-28 implementation: **Undo merge** reverts a merged build run's commits as one `Revert "…"` commit on an `owner/undo-` branch through the same owner-submission queue, then reopens the step as planned with the reason in its work log; a run merged before its base was recorded is refused, and a conflicting revert goes to Needs you. Effort S–M.

H-34: stopping a run holds only that step through a Needs you card and never pauses the project; limit, crash and sleep interruptions still resume automatically. Effort M.

## 16. Open questions

- Usage meters are unofficial for every vendor; how much reserve is safe until the usage log is calibrated?
- Store items in Backlog.md's format to reuse its board, or keep this schema? (It lacks rules, evidence and risk.)
- Cloud runners (Claude Code cloud, Codex cloud) for stages with no local `needs`: in H-13 or later?
- Do host CI minutes count as an account (§7.3) when they are metered?

## Research it builds on

Spec-driven toolkits (GitHub Spec Kit, Kiro, BMAD, Tessl), agent task stores (Backlog.md, Beads), orchestrators
(Conductor, Vibe Kanban, Claude Squad, Gas Town), standards (AGENTS.md, Agent Skills, ACP), StrongDM's software
factory and Dan Shapiro's five levels, Ralph loops and Addy Osmani's Compound Product. An ESEM 2026 study of 88k PRs
found that spec documents alone didn't reduce defects, so the checks, not the documents, carry the weight here.
