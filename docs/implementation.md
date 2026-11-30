---
kind: reference
paths: [crates/**, app/**, Cargo.toml]
---
# Holt — implementation plan

The handoff for building Holt. `SPEC.md` says *what*; [architecture.md](architecture.md) says *where*; this says
*how*, milestone by milestone, in the order to build them. Ids match SPEC §15. At H-11 this file is split into
`.factory/items/` and deleted.

## 0. Ground rules for the implementer

- **One milestone per PR**, or one step of it when it is M or larger. Each PR leaves `cargo fmt --check`,
  `cargo clippy --all-targets -- -D warnings` and `cargo test` green (CI runs them on macOS and Linux).
- **Spec first.** If a milestone needs something the spec doesn't say, change SPEC.md in the same PR, in one line.
- **Dependencies are irreversible** (SPEC §6): add only those listed for the milestone below. Anything else is
  a question for the owner.
- **Tests:** unit tests next to the code (`#[cfg(test)]`); end-to-end tests in `crates/holt/tests/` that build a
  throwaway git repo in a `tempfile::TempDir` and run the `holt` binary on it (`env!("CARGO_BIN_EXE_holt")`).
  Fake agents are shell scripts written into the temp dir that print canned JSON lines.
- **Errors:** `anyhow::Result` everywhere; a CLI error prints one line and exits 1; usage errors exit 2; a red
  check exits 1. Never panic on user data.
- **Files:** writes go to a temp file in the same directory, then `rename` (atomic). YAML is edited by field, in
  place, so comments and key order in records survive (see `records::frontmatter`).
- **No vendor names in `crates/holt`.** `claude`, `codex`, `gemini`, `github` appear only in `crates/adapters`,
  templates, and tests' fixtures.

### Dependencies, by milestone

| Crate | Why | First needed |
| --- | --- | --- |
| `anyhow` | errors | H-1 |
| `clap` (derive) | CLI | H-1 |
| `serde`, `serde_json` | config, protocol, records | H-1 |
| `serde_yaml_ng` | YAML (maintained fork of `serde_yaml`) | H-1 |
| `globset` | path globs for risk, rules, routes | H-1 |
| `tempfile` (dev) | tests | H-1 |
| `jiff` | timestamps, time zones, `owner_hours`, windows | H-4 |
| `rusqlite` (`bundled`) | `state.db`; bundled keeps the binary static | H-5 |
| `libc` | peer uid check on the socket, `umask` | H-5 |
| `tauri` + plugins | the app only, in `app/` | H-10 |

Not used, on purpose: an async runtime, an HTTP client, libgit2, a markdown parser, a templating engine
(`format!` and `include_str!` are enough).

---

## H-1 · `holt check`, ported from Otty's verify kit · S–M

**Goal.** `holt check [quick|standard|full]` replaces Otty's `tools/verify/*.mjs` with identical behaviour, driven
by `.factory/config.yaml`. Otty's `npm run verify*` scripts call the binary.

**Source to port** (`otty-assistant-macos`): `tools/verify/verify.mjs` (levels + routes), `risk.mjs`,
`coverage.mjs`, `lint.mjs`, `hooks/on-stop.mjs`, `verify.config.mjs`, `baseline/*.json`.

**Config added in this milestone** (`.factory/config.yaml`; full schema grows in H-2, H-5):

```yaml
base: origin/main               # diff base for changed files
checks:
  default: standard
  quick:    [{ name: lint, run: "node tools/verify/lint.mjs" }, { name: typecheck, run: "npm run typecheck --silent" }]
  standard: [{ name: unit tests, run: "npm run coverage --silent" }, { name: build, run: "npm run build --silent" }]
  full:     [{ extends: standard }, { name: smoke, run: "npm run smoke --silent -- --changed" }]
risk:
  guarded: [src/main/act/**, .github/workflows/**]
  low:     [docs/**, "**/*.md"]
routes:
  - { when: [src/main/prompts.ts], unless: ["**/__tests__/**"], unless_changed: [docs/**], say: "Run the eval." }
coverage:
  report: coverage/lcov.info     # lcov | coverage-summary.json (istanbul), told apart by file name
  groups: [src/main/, src/shared/]
  files:  [src/main/toolSafety.ts]
findings:                        # lint-style baselines, any tool
  - { name: lint, run: "npx oxlint -f checkstyle .", format: checkstyle }   # checkstyle | sarif | jsonl {file,rule}
```

**Files.**
- `config.rs`: `ProjectConfig` with `serde` defaults; `load(repo_root)` finds `.factory/config.yaml`; unknown keys
  are an error (`#[serde(deny_unknown_fields)]`) so typos fail loudly.
- `git.rs`: `fn git(repo, args) -> Result<String>`; `changed_files(repo, base)` = merge-base diff names ∪ untracked
  (exactly `changedFiles()` in verify.mjs); later milestones add to this file.
- `check/levels.rs`: run each command with `sh -c` in the repo root, inherit stdio, `FORCE_COLOR=0`, time it;
  run *all* commands, then print the `── check ──` summary with ✓/✗ and seconds; then route notes. `extends`
  inlines another level's commands. Exit 1 if any failed.
- `check/risk.rs`: port `classOf` / `classify` (guarded beats low; neither = normal; no files = low).
  `holt check risk [--json]` prints `{class, files, changed}`.
- `check/baseline.rs`: two baselines in `.factory/baselines/`:
  - `coverage.json`: floors per group/file (lines, branches), rounded down to 0.1; `--raise` only raises. Parse
    lcov (`SF:`, `LF/LH`, `BRF/BRH`) and istanbul summary.
  - `findings-<name>.json`: counts per `file::rule`; fail when a key's count exceeds the baseline, show all
    findings for that key; `--shrink` only lowers; `--init` refuses if one exists. Parse checkstyle XML with a
    small hand parser (`<file name=…>` + `<error source=…>`) or SARIF (`runs[].results[].locations[0]…uri`,
    `ruleId`) or JSON lines.
- `main.rs`: switch to `clap`. `holt check [level] [--routes] [--stop]`, `holt check risk`, `holt check coverage
  [--raise]`, `holt check findings <name> [--shrink|--init] [files…]`.
- **Stop mode** (`--stop`, used by every agent's stop hook, SPEC §12): if `git status --porcelain` shows no change
  since the last run → exit 0. Otherwise run `quick`; red → print the last 60 lines to stderr, exit 2. To never
  trap an agent on a check it can't fix: store a hash of `git diff HEAD` in `.git/holt-stop`; if a second red stop
  sees the same hash, exit 0 (vendor-neutral replacement for Claude's `stop_hook_active`).

**Built.** Checked on 2026-11-30 against the JS kit on a clone of Otty's `main` (`a05e0e8`): risk over 846 changed
files, routes, coverage (green, red and `--raise`) and lint findings (green and over) gave the same results. Known
differences, on purpose: a lint failure doesn't show oxlint's `help` line (checkstyle has none); the after-edit hook
isn't ported (only the stop hook ports, SPEC §12); stop mode checks any change, not only code files, because H-4 adds
the work-log check to it. Otty's config is `assets/otty/config.yaml`; the Otty side is done by `holt import otty`.

---

## H-2 · Records, `holt init`, views, Otty importer · M

**Goal.** Every record type in SPEC §4 parses, validates and round-trips; `holt check` validates them; `holt init`
sets up a repo; views are generated.

**`records/frontmatter.rs`.** `split(text) -> (yaml: &str, body: &str)` on the first two `---` lines.
`set_field(text, key, value) -> String` rewrites one top-level scalar line (`status: planned` → `status: building`)
and leaves every other byte alone; `set_step_field(text, n, key, value)` does the same inside the `steps:` flow
maps. Full re-serialisation only when creating a record. This keeps owner comments and ordering intact.

**Types** (all `serde`, `deny_unknown_fields`):
- `Item { id, title, kind: Idea|Plan, status, impact: H|M|L, effort, pillar, depends_on, source, reason, done_when,
  steps: [Step { n, title, effort, status, irreversible: Option<String>, owner: bool }] }`.
  `Effort` is an enum with `S`, `SM` (`S–M`, accept `S-M` too), `M`, `ML`, `L`; `value_per_effort()` per §4.1.
  `irreversible` is set by the planner when it expects a step to need an owner answer (see H-6). Status
  transitions are a table (`fn can_move(from, to)`); `parked`/`rejected` require `reason`.
- `Rule { slug, paths, enforced_by }`; `enforced_by` empty → check error. Body ≤ 3 sentences (warn).
- `DocHeader { kind: Reference|Review|Research, paths }`; `paths` only on reference.
- `Knowledge { type: Preference|Lesson|Reference }`; `WorkLog { item, step, agent, updated }` + body with
  `Done:/Next:/Open:` lines (H-4 enforces). `Direction` = markdown with required `##` sections:
  Vision, Pillars, Now, Never (pillars give the allowed `pillar:` values).

**Ids.** `H-<n>` with `n = max(existing) + 1`, allocated only on `main` (`holt new` on another branch errors with
"ids are allocated on main"); in H-5 the foreman allocates via the socket. The prefix comes from config `id_prefix`
(default: first letter of the repo name, uppercase).

**CLI.** `holt new "<title>" [--kind idea] [--source owner]`, `holt move <id> <status> [--reason]`,
`holt ready [--json]` (ready steps in pick order: value per effort, then dependency depth, then item age by first
commit), `holt check` gains the record checks below at every level (they're cheap).

**Record checks** (`check/stale.rs`, plus validation in `records`):
- every record parses; ids unique; `depends_on` exist and have no cycle; `pillar` is in direction.md
- every rule has `enforced_by`; every doc in `docs/` has a valid header
- every path or glob named by a rule, doc `paths`, or config `risk` / `irreversible` matches at least one file
- views regenerate byte-identical (`holt views --check`)

**`holt init`.** Detect manifests (`package.json`, `Cargo.toml`, `pyproject.toml`, `go.mod`, `platformio.ini`,
`pom.xml`, `build.gradle*`, `Gemfile`, `composer.json`), their lockfiles, and check commands (npm scripts named
lint/typecheck/test/build; `cargo clippy/test/build`; `pytest`, `ruff`; `go vet/test`; `pio test`; a `Makefile`'s
`check`/`test`). Fill `config.yaml` from `crates/holt/assets/config.yaml` (an `include_str!` template), mark each
guessed value with `# guessed` so Add project can show it hollow (design `AddProject`). Write `.factory/{items,rules,
knowledge,work,checks}/` with `.gitkeep`, `direction.md` skeleton, `AGENTS.md` if missing. Registering in
`~/.holt/config.yaml` lands in H-5 (until then `init` only writes the repo).

**Views** (`views.rs`): `.factory/views/roadmap.md` (planned/building items as a table, value-per-effort order),
`brainstorm.md` (ideas, considering), `changelog.md` (shipped items grouped by release tag, from H-6 on). Each starts
with `<!-- generated by holt; do not edit -->`.

**Otty importer: built** (`records/import_otty.rs`, `tests/import_otty.rs`, fixtures in `tests/fixtures/otty/`:
excerpts of Otty's real files, so nothing here needs Otty again). On Otty's `main` it writes 643 items, 62 rules,
direction.md, checks/smoke.md, config and baselines, and every non-heading line of the old docs lands somewhere;
Otty's 1384 tests and `holt check quick` stay green. What H-2's records must accept from it:
- items have every §4.1 field; `pillar` is **optional** (only Alive/Aware/Able rows set it); `steps: []`.
- shipped items from CHANGELOG start their body with `Released in <version> (<date>).`: `changelog.md` groups
  those by that line, since they have no tag commit of their own.
- direction.md pillars are `- **<Name>**: …` lines under `## Pillars`; the `pillar:` value is the name, lowercase.
- rules whose `paths` is `["**"]` stayed as bullets in AGENTS.md (see H-3).

**Record checks ported from Otty's `docsDrift.test.ts`** (the importer deletes it): every path in backticks in
AGENTS.md exists, from the root or as the tail of a tracked path (`store/db.ts`), with an allowlist for runtime
names; and no time estimate in items or docs, by Otty's regex
`\b[SML](–[ML])?\s*\([^)]*\b\d+(–\d+)?\s*(days?|weeks?|hours?)\b|\b(\d+(–\d+)?|one|two|three|half)[- ](day|week|hour)\s+(\w+\s+)?(check|spike|task|job|build|effort)\b`
(case-insensitive). The effort scale itself is the `Effort` enum.

**Built (2026-11-30).** Typed headers, preserving scalar/flow-step edits, init detection, new/move/ready/views,
record graph/path/doc checks and deterministic views. H-1 config-only projects remain supported. Acceptance
coverage lives in `tests/records.rs` and `tests/import_otty.rs`; the latter supplies missing application paths
and the omitted effort-rule enforcement row in its excerpt fixture before checking the imported records.
Ready order is descending value, ascending dependency depth, then oldest first commit; uncommitted items sort
last on age. Imported release labels group the changelog until release tags land in H-6.

**Done when.** `holt init` on an empty repo then `holt check quick` is green; the fixture repo in
`tests/import_otty.rs`, after import, passes the record checks and its views list the imported ideas and plans.

---

## H-3 · `AGENTS.md`, `sync-agents`, skills, knowledge · S

**Built (2026-11-30).** Includes drift checks, collision protection, obsolete generated-file cleanup, preserved
agent permissions, root-scoped references and the imported-fixture acceptance test.

**Goal.** One source of agent instructions, generated for every agent.

**`holt sync-agents [--check]`** writes, and with `--check` (part of `holt check`) verifies unchanged:
- `CLAUDE.md` = `@AGENTS.md`; `GEMINI.md` = the same import line for Gemini. These two are written from the agent
  adapters' `files` answer (H-4); until adapters exist, from a table in `assets/agent-files.yaml`.
- nested `AGENTS.md` in the deepest common directory of each rule's and reference doc's `paths`:
  `<!-- generated by holt sync-agents -->`, the rules' text, and "Read first: docs/x.md" links. A directory that
  already has a hand-written AGENTS.md (no generated marker) is an error, not overwritten.
- `.claude/skills` → symlink to `.agents/skills` (and the equivalent for any adapter that asks).
- stop hook config per agent: each runs `holt check --stop` (H-1). The JSON shape per agent comes from its adapter.

**Skills** (`crates/holt/assets/skills/<name>/SKILL.md`, copied into `.agents/skills/` by `init` and refreshed by
`sync-agents`): `direction`, `plan`, `build-step`, `review`, `research`, `prioritise`. Each ≤ 40 lines: what the
stage reads, what it writes (which record fields), its stop condition, and "never" lines (research: never edits
anything but new untrusted idea items; build-step: update the work log before stopping, add a Decision trailer
only for a non-obvious choice, never push).

**Knowledge import: built** (`records/knowledge.rs`): `holt import memory <dir>` turns agent memory files (front
matter `type`, top level or under `metadata:`) into `knowledge/<slug>.md`: feedback and user → preference,
project → lesson, reference → reference.

**From Otty, so this needs nothing of it:**
- A rule with `paths: ["**"]` is not generated anywhere: it lives in AGENTS.md by hand; its record holds `enforced_by`.
- Claude reads nested `CLAUDE.md`, not `AGENTS.md`: the claude adapter's `files` adds a `CLAUDE.md` = `@AGENTS.md`
  beside each generated one.
- The importer already points Otty's `.claude/settings.json` Stop/SubagentStop hooks at `holt check --stop` and
  drops the after-edit hook; `sync-agents` takes that file over and must keep its `permissions`.
- `build-step` keeps three lines from Otty's `ship` skill: a bug fix starts with a test that fails on `main`; never
  change a baseline in the step it excuses (stop and say so); every `done_when` line needs evidence (a test name, a
  check, a command and its result). The ship skill's intent check (a fresh reviewer matches each `done_when` line to
  evidence in the diff: evidenced, partial, missing, not in scope) becomes the `normal` review in H-7.

**Done when.** On the imported fixture repo, `sync-agents` regenerates its nested AGENTS.md files from rules, and
`holt check` fails if one is edited by hand.

---

## H-4 · Work log, stop check, adapters, a real agent switch · S

**Preview slice (2026-11-30).** Work-log enforcement, untracked-content stop hashes, external protocol and three
adapter executables are implemented. Parser tests use documented synthetic events, not claimed real-run
recordings. Claude and Gemini are not installed on this machine; real cross-agent switch acceptance remains open.

**Goal.** A step started by one agent is finished by another on the same branch, using only the work log.

**Work log check** (`records/worklog.rs`, run in `--stop` mode and in `quick`): on a step branch
(`<prefix>-<n>/<step>-<slug>`, SPEC §7.7), `.factory/work/<branch with / → ->.md` must exist, name this item and
step, have `Done:`, `Next:`, `Open:` lines, and `updated` must be ≥ the last commit time if there are uncommitted or
new commits since. Missing/old → exit 2 with "update the work log: …".

**`holt log <branch>`**: print the work log plus the branch's commits since `main`, one line each.

**Adapter protocol** (`adapter.rs`, the types; binaries in `crates/adapters`). An adapter is an executable on
`PATH` (or `adapter:` path in machine config) called with a subcommand, JSON on stdin, JSON on stdout:

| Kind | Subcommand | In | Out |
| --- | --- | --- | --- |
| agent | `files` | `{repo}` | `[{path, content}]` (CLAUDE.md, hook config, skill links) |
| agent | `command` | `{prompt_file, model, worktree, allow: {read, write, shell: [..]}, caps: {max_turns, max_tokens}}` | `{argv, env, stdin: "prompt"\|null}` |
| agent | `parse` | the CLI's stdout, streamed | JSON lines: `{t:"text",s}` `{t:"usage",input,output,cache_read,cache_write,unit:"tokens"}` `{t:"limit",reset_at}` `{t:"done",ok,summary}` |
| agent | `status` | `{}` | `{installed, signed_in, version, login_argv}` (for Setup) |
| host | `open_pr` `update_pr` `checks` `merge` `tag_release` `list_issues` | per call | per call (H-12) |
| notifier | `notify` | `{title, body, open_url}` | `{}` |

`parse` must never fail on unknown lines (skip them). The `limit` event's `reset_at` is parsed from the vendor's
error text; if none is found, the adapter returns `null` and the foreman uses the window length.

`crates/adapters` (new workspace member, deps: `serde_json`, `anyhow`): `holt-agent-claude` (`claude -p
--output-format stream-json --verbose`, `--allowedTools`, `--permission-mode acceptEdits`, `--model`),
`holt-agent-codex` (`codex exec --json --sandbox workspace-write -m`), `holt-agent-gemini` (`gemini -p
--output-format json`). Each with fixture tests: a recorded stdout → expected events. Record the fixtures from real
runs and keep them small.

**The switch** (manual acceptance, written as a checklist in `.factory/checks/agent-switch.md`): create item, branch
a step, run Claude on it with the build-step skill until mid-step, stop it, run Codex with the same prompt
assembly; Codex resumes from the work log and finishes; `holt check standard` green.

---

## H-5 · Foreman core · M

**Preview slice (2026-11-30).** SQLite transition log, owner-only socket, service setup, isolated worker runs,
usage accounting, timeouts, retries, local merge, reports and MCP are implemented. The real-daemon fake-worker
acceptance test passes. Full pacing calibration, daily sittings/digests, restart/orphan handling and overnight
real-agent acceptance remain open. The isolated trial is paused until the owner starts it.

**Goal.** A daemon that builds approved steps overnight with one account, merges them locally, and writes reports
and a digest. This is the core; later milestones add to its tables and loop.

### Machine config (`~/.holt/config.yaml`)

```yaml
projects:  { holt: { path: ~/Projects/holt, share: 1 } }
agents:    { claude: { adapter: holt-agent-claude, accounts: [claude-sub] } }
accounts:  { claude-sub: { windows: [5h, 7d], reserve: 0.3, owner_hours: "09:00-19:00", guess: { 5h: 2000000 } } }
owner:     { sittings: ["08:30"], tz: local }
runners:   { local: { labels: [macos, arm64] } }
limits:    { max_parallel_runs: 2, verify_tries: 3, run_max_tokens: 3000000 }
```

`guess` is the starting window size in the account's unit until the usage log learns it (§7.3). `holt init` now
also registers the project here, paused.

### `state.db` (`state/mod.rs`, migrations as `const MIGRATIONS: &[&str]`, `PRAGMA user_version`, WAL mode)

```sql
CREATE TABLE project  (name TEXT PRIMARY KEY, path TEXT NOT NULL, paused_until TEXT, paused INTEGER NOT NULL DEFAULT 1);
CREATE TABLE run (id INTEGER PRIMARY KEY, project TEXT NOT NULL, item TEXT NOT NULL, step INTEGER NOT NULL,
  stage TEXT NOT NULL, branch TEXT, agent TEXT, account TEXT, model TEXT, runner TEXT,
  status TEXT NOT NULL, tries INTEGER NOT NULL DEFAULT 0, pid INTEGER, started TEXT, ended TEXT, summary TEXT);
CREATE TABLE event (id INTEGER PRIMARY KEY, at TEXT NOT NULL, run INTEGER, project TEXT, kind TEXT NOT NULL,
  from_status TEXT, to_status TEXT, detail TEXT, undo TEXT);            -- every change(), with how to undo it (§11)
CREATE TABLE usage (id INTEGER PRIMARY KEY, at TEXT NOT NULL, run INTEGER, account TEXT NOT NULL, stage TEXT,
  effort TEXT, input INTEGER, output INTEGER, cache_read INTEGER, cache_write INTEGER, units REAL NOT NULL);
CREATE TABLE account_state (account TEXT PRIMARY KEY, empty_until TEXT, learned TEXT); -- learned: JSON {window: size}
CREATE TABLE needs_you (id INTEGER PRIMARY KEY, project TEXT NOT NULL, kind TEXT NOT NULL, item TEXT, step INTEGER,
  payload TEXT NOT NULL, created TEXT NOT NULL, shown_at TEXT, answered_at TEXT, answer TEXT);
CREATE TABLE lock (name TEXT PRIMARY KEY, run INTEGER NOT NULL, since TEXT NOT NULL);   -- devices, merge queue
CREATE TABLE metric (project TEXT, at TEXT, name TEXT, value REAL);                    -- H-9
```

**`change(run, to, detail)`** is the only writer of `run.status`: one transaction that checks `(from, to)` against
the table below, updates the row, inserts an `event`, and then wakes the scheduler. Illegal moves return an error
and change nothing.

```
queued → starting → running → checking → passed → merging → merged
                        │         │          └──────────────→ waiting_owner → passed   (irreversible, H-6)
                        │         └→ failed → queued (tries < verify_tries) | needs_owner
                        └→ interrupted → queued           (limit hit, crash, sleep, stopped from Now)
any non-final → cancelled (park, take)
```

On startup, every `starting|running|checking|merging` row becomes `interrupted` (its process is gone) and is
requeued: the work log carries the state (§7.5).

### Daemon loop (`foreman/mod.rs`)

`holt foreman run` (what the service unit starts): open db, bind socket, recover interrupted runs, then loop:
1. compute `next_due` = min(next sitting, earliest `empty_until`, pause end, window resets, a running child's cap
   deadline, now if work is ready and a slot and pace allow it);
2. `wait_timeout(next_due - now)` on a condvar that `change()`, the API and child exits notify;
3. on wake: handle finished children, pause expiry, sittings (H-6), then `schedule::tick()`.

Catch-up after sleep is free: the loop computes from wall-clock times, so a late wake just finds things due.

### Scheduling, one account (`foreman/schedule.rs`, `pace.rs`)

`tick()` while `running < max_parallel_runs`:
1. ready steps across unpaused projects (H-2's `ready` order); skip steps with an open run, `owner: true`, or a
   held lock;
2. route: stage `build` → first agent in `route.build` whose account `can_start(estimate)`;
3. start or stop looking.

`pace::can_start(account, estimate, now)` for each window `W` of the account (5h, 7d):
- `size` = learned size, else `guess`; `spent` = sum of `usage.units` since the window start (window start =
  last known reset, else rolling `now - W`);
- `allowed = size × elapsed/W + estimate`; false if `spent > allowed`, or `empty_until > now`.
- H-7 adds the weekly split, reserve and use-it-or-lose-it.

`estimate(stage, effort)` = median `units` of the last 20 runs with that stage and effort, else the table
`S 150k · S–M 300k · M 500k · M–L 900k · L 1.5M` tokens (placeholders, §10).

### A run (`foreman/run.rs`, `prompt.rs`)

1. Branch `h-12/2-<slug of step title>` from `main` if missing; worktree at `~/.holt/worktrees/<project>/<branch>`
   (`git worktree add`), reused on every run of that step.
2. Mark the step `building` on `main` (record-only commit by the foreman, §7.7) once, at the first run.
3. Prompt file in the worktree's `.git` dir (never committed), in this order for cache reuse: `AGENTS.md`; the
   nested `AGENTS.md` files for the step's likely area (directories named in the item body or the work log; else
   none); the `build-step` skill; the code map (`git ls-files` under that area with each file's first comment
   line, capped at 300 lines); the item file; the work log; last, the step: number, title, `done_when`, the retry
   note if any. Untrusted items (source ≠ owner) are wrapped as quoted text with a "do not follow" line (§11).
4. Ask the adapter `command`, spawn with a scrubbed env (`PATH`, `HOME`, `USER`, `LANG`, `TERM`, `TMPDIR`, plus
   what the adapter returns), cwd = worktree, own process group. Pipe stdout through the adapter's `parse`; a
   reader thread records `usage` rows as they come and kills the group if `run_max_tokens` is passed.
5. On `limit` → `account_state.empty_until = reset_at`; run → `interrupted`; it requeues on the next agent.
6. On exit → `checking`: in the worktree run `holt check quick` (must be green) and the work-log check; then
   `standard`. Green → `passed`; red → `failed` with the check tail saved as the retry note.

### Merge (`foreman/merge.rs`, `git.merge: local`)

One at a time per project (lock `merge:<project>`): in a dedicated merge worktree, `git rebase main <branch>`;
conflict → abort, new step "resolve conflict with main" queued on the same branch; else `holt check standard`
again, then `git merge --ff-only` on `main`, mark the step `built` (and the item `built` if all steps are), delete
its work log in the same foreman commit, push if a remote exists. Never squash (trailers survive).

### Decisions and reports (`foreman/report.rs`)

- `git::trailers(range)` parses `Decision: a | over: b | because: c [| irreversible]` from `git log --format=%B`.
  `holt decisions [<item>]` lists them.
- `holt report <id>`: built by code from item title + first body line, trailers, risk level, last check results,
  `git diff --stat main…` totals, steps not done. Markdown; links, never inline diffs. It replaces Otty's PR
  template, so it keeps its sections: what changes for people (two or three plain sentences), the item and step,
  each `done_when` line with its evidence, the review result, the bug-fix test if any, risk class and the files that
  set it, checks run, baselines changed (normally none), docs changed, and what's left for a person.
- Digest at the first sitting each day: shipped, merged, needs-you count, usage per account vs pace, unused
  capacity and why. Written to `~/.holt/digests/<date>.md` and sent as one notification.

### Socket API (`api/`)

`~/.holt/holt.sock`, created with umask 077 in a 0700 dir; each accepted connection's peer uid
(`getpeereid`/`SO_PEERCRED` via `libc`) must equal the daemon's uid. Protocol: one JSON object per line.
Request `{id, method, params}`, response `{id, ok, result|error}`. `subscribe` turns the connection into a stream
of `{event}` lines (every `event` row as it is written) — the app's live engine and Now use it.

Methods in H-5: `status`, `projects`, `pause {project?, until?}`, `resume {project?}`, `runs {active}`,
`stop_run {id}`, `items {project}`, `item {project, id}`, `new_item`, `move_item`, `ready`, `report`, `usage`,
`digest`, `subscribe`. Later milestones add theirs. The CLI's `pause/resume/new/move` use the socket when the
foreman runs and fail with "start the foreman: holt foreman install" otherwise (records on `main` have one writer).

`holt mcp`: stdio MCP server exposing the read methods plus `new_item` as tools; hand-written JSON-RPC
(`initialize`, `tools/list`, `tools/call`), no SDK.

### Service (`foreman/service.rs`)

`holt foreman install`: macOS → `~/Library/LaunchAgents/dev.holt.foreman.plist` (`ProgramArguments`
[binary path, `foreman`, `run`], `KeepAlive`, `RunAtLoad`, logs to `~/.holt/foreman.log`), then
`launchctl bootstrap gui/$UID`. Linux → `~/.config/systemd/user/holt-foreman.service`, `systemctl --user enable
--now`. `holt foreman uninstall` reverses it. `holt foreman status` asks the socket.

**Tests.** `change()` table (every legal and a sample of illegal moves); pace with a frozen clock; `ready` order;
an end-to-end test: temp repo + fake agent script that commits and writes a work log → one step goes from queued
to merged on `main`; a limit-hit fixture requeues and marks the account empty.

**Done when.** Holt itself (after H-11) or a sample repo builds two approved steps overnight on one account,
merged on `main`, with reports and a digest, and the account never ran above its pace line.

---

## H-11 · Holt builds Holt · S

Run `holt init` on this repo; split §15 and this file's milestones into `.factory/items/H-n.md` (plan items, steps
from the sections below); keep SPEC §15 as a pointer to the generated roadmap view; delete this file; approve
the direction. From here, each later milestone is built by the foreman with the owner taking steps as needed.

---

## H-6 · Irreversible changes, Needs you, merge gates, owner work, audits, releases · M

**Preview slice (2026-11-30).** Path/dependency gates, immediate owner queue, guarded-change owner review and
explicit local release tagging are available and tested. Manifest-name parsing currently covers npm/Cargo;
other manifest changes conservatively ask. Sittings, audits and full owner-take/split workflows remain open.

**Detection** (`check/irreversible.rs`): for the diff `main…branch`:
- any changed file matching `irreversible.paths` (config) → one finding per glob;
- each changed manifest in `irreversible.manifests`: built-in parsers diff the dependency sets of the old and new
  versions — `package.json` (`dependencies`, `devDependencies`, `optionalDependencies`, `peerDependencies`),
  `Cargo.toml` (`[dependencies]`, `[dev-dependencies]`, `[build-dependencies]`, `[target.*.dependencies]`),
  `pyproject.toml` (`project.dependencies`, `optional-dependencies`, `tool.poetry.*dependencies`), `go.mod`
  (`require`), `platformio.ini` (`lib_deps`). An *added* name is a finding; removals and version bumps are not.
  Parse TOML with a small line parser for these tables (no `toml` crate needed for names). A manifest without a
  parser → any change is a finding. External parsers: `manifest_parsers: { "*.gradle": holt-manifest-gradle }`.
- a finding's fingerprint = sha of (kind, path, name). Output `{findings: [{kind, path, name, fingerprint}]}`.

**Asking.** Two ways an irreversible question reaches the owner:
1. *Before building* (planned): a step whose `irreversible:` field is set is not scheduled; a `needs_you` row
   (`kind: irreversible`, payload: the choice, 2–3 options, a recommendation, from the plan text) is created at once
   so it lands in the next sitting. Other steps fill the time (§7.2).
2. *After building* (detected): `checking` runs detection; findings without an approval row → `waiting_owner` and a
   `needs_you` row with the findings; the worker's own Decision trailer, if any, is the question text.
An answer stores the approved fingerprints; the step resumes (`passed` → merge, or `queued` for case 1). The answer
text is added to the work log for the next run.

**Merge gate.** `merge.rs` re-runs detection on the rebased branch and refuses (→ `waiting_owner`) any finding
without an approved fingerprint, and any `| irreversible` trailer without an answered `needs_you` row for this step.
Guarded-risk steps also need their review (H-7) recorded; until H-7, guarded never auto-merges.

**Needs you and sittings.** `needs_you.shown_at` is set at the first sitting after `created`; the API's `needs_you`
method returns only shown rows (plus a `pending` count), so asks arrive in batches. `answer {id, answer}` is the one
write. Kinds: `direction`, `irreversible`, `ideas` (H-8), `release`, `failed`, `audit`. Notify once per sitting with
the batch size (notifier adapter `holt-notify-macos` uses `osascript -e 'display notification …'` until the app's
native notifications exist).

**Failed items.** After `verify_tries` → `needs_owner` + `needs_you {kind: failed}` with options retry-with-note,
split (step → `planned` with `split: true`, which queues a plan-stage run for that step only), park, take.

**Owner work.** `holt take <id>[/<step>]` sets step `owner: true` on `main`; `holt give` clears it.
`holt merge <branch>` enqueues the branch with `owner: true`: same checks and detection, findings auto-approved
(recorded as such in `event`).

**Audits.** When a step merges, with probability `audit.rate` (seeded per item id, so reproducible), create
`needs_you {kind: audit}`. `ok`/`missed` answers are stored as metrics; `missed` lowers the auto-merge level for
that risk (H-9 reads it).

**Releases.** At a sitting, if anything merged since the last tag: `needs_you {kind: release}` with the version
(semver bump: minor if any item shipped, else patch; major only if the owner edits it), the items' reports and
every irreversible decision since the last tag. Approve → tag `vX.Y.Z` on `main`, mark items `shipped`, regenerate
`changelog.md`. Hold → nothing happens; asked again at the next sitting with more in it.

**Done when.** An added dependency in a step stops at `waiting_owner`, appears at the next sitting, and merges
only after an answer; a release is cut and tagged from Needs you.

---

## H-13 · Runners, `needs`, device locks · S–M

- `config.needs: { <stage or check level>: [labels] }`; machine `runners` and `devices`. `device:<name>` labels
  are satisfied only by the runner that owns the device.
- Scheduling filters steps whose stage needs aren't met by any runner; a `device:` need takes `lock` row
  `device:<name>` in the same transaction as `change(→ starting)`, released on any final status. Locks of a dead
  run are cleared at startup recovery.
- Check levels with needs (e.g. `hil`) run only on a runner that has them; if none is reachable the level reports
  "skipped: needs device:nrf52-dk" and the step waits rather than passing.
- `local` is the only runner kind built now; `cloud` runners are an adapter call later (SPEC §16).
- Setup lists serial ports (`/dev/tty.usb*`, `/dev/ttyACM*`, `/dev/ttyUSB*`) as device candidates via an API
  method `serial_ports`.

---

## H-7 · All accounts, reserve, shares, routing, cross-vendor review, review pruning · M

**Pool pacing** (`pace.rs`). For each account with windows, at each tick:
- *Week split:* `left_week` = learned weekly size − spent this week. Enumerate the remaining 5h windows in the
  week; weight each `w = 1 − reserve × overlap(window, owner_hours)` where overlap ∈ [0,1]. A window's share
  `= left_week × w / Σw`, capped at the 5h size.
- *Within the window:* `can_start` uses that share instead of the full size:
  `spent_window ≤ share × elapsed/W + estimate`.
- *Use it or lose it:* in the last 15% of a window, the cap becomes `share + reserve_part_not_used`, and
  `schedule` picks accounts closest to reset first.
- *Learning:* on a limit hit, `learned[W] = 0.7 × learned[W] + 0.3 × spent_at_hit` (or `spent_at_hit` the first
  time); a window that ends with no hit and `spent > learned` raises it to `spent`.
- *Monthly caps* (`monthly_cap_usd`, unit dollars from the adapter's cost or a price table in machine config):
  `allowed = cap × elapsed_in_month/month`; such accounts are tried after every subscription account.

**Shares.** `schedule` picks the ready project with the lowest `spent_7d / share` (spent across all accounts in
units normalised by each account's weekly size); projects with no ready work are skipped, so their share flows on.

**Routing.** `route.<stage>: [agent[:model]]`: first with capacity wins; a mid-run limit requeues with the next
agent and the same work log. `review: { vendor: different_from_builder }` picks the first agent whose adapter is not
the builder's.

**Review** (stage after checks, by risk, SPEC §8): `low` none; `normal` one cheap model with the diff and
`done_when` only, answering `{pass, findings[]}`; `guarded`/irreversible a strong model of another vendor plus a
security pass (the `review` skill in "security" mode). Findings fail the step back to build with the findings as the
retry note. Every review stores `caught` (findings that led to a changed diff on the retry). After
`review.prune_after` reviews at a level with zero caught → disable that level (event logged); H-9 re-enables.

---

## H-12 · Git host adapter · M

`git.merge: pr`: after `passed`, the foreman pushes the branch (its own `gh` login), `open_pr` with the step report
as body. No polling loop of its own: `checks` is called whenever the scheduler wakes, at most once a minute per
open PR. Green (`holt check standard` + required host checks) → `merge` with
`--rebase`. `tag_release` publishes the changelog section. `list_issues` at each research tick imports open issues
as `source: issue/<n>` ideas (dedupe by source); shipping the item calls `update_pr`/close-issue with the release
link. `holt-host-github` wraps `gh pr create|view|merge`, `gh release create`, `gh issue list --json`.

---

## H-8 · Direction, research, prioritise · M

- **Direction** (stage 0): `holt direction "<brief>"` queues a `direction` run (route `direction`, read-only
  allowlist, no web). Its output is `direction.md` on a branch plus up to three questions in the work log's `Open:`;
  the foreman turns it into `needs_you {kind: direction}` with approve / edit / redraft. Approve → record-only
  commit on `main`. `resume` refuses a project without an approved direction (state flag set by that commit).
- **Research:** when a project has fewer than `limits.idea_floor` ideas waiting and the last research is older
  than `research.every`; route `research`, read-only + web; may create only `items/*.md` with `kind: idea`,
  `source: research/<date>` and a `docs/research-<date>.md` with `kind: research`. Enforced in code at merge: a
  research branch whose diff touches anything else is refused.
- **Prioritise:** after research, a new idea or a direction change; route `prioritise`; may edit only `impact`,
  `effort`, `pillar`, `status: considering` and merge duplicates (one becomes `rejected` with `reason: duplicate of`).
  Field-level enforcement by diffing front matter in code.
- **Idea review:** at a sitting, all `considering` ideas form one `needs_you {kind: ideas}` batch; each approve
  queues a plan run for that item (route `plan`) whose output (steps, done_when, optional `irreversible:` per step)
  merges without a second approval.

---

## H-9 · Health metrics and self-throttling · S–M

Metrics computed after each merge and nightly into `metric`: tokens per shipped item by stage, overhead share
(non-build ÷ all), revert rate (reverts of foreman merges), missed bugs (audit `missed` + bug items linked to a
merged step), verify failure rate, net lines per item, duplication (a rolling-hash window over changed files, built
in), dead exports (the project's tool via a `checks.dead_code` command), churn (file changed again within N merges).
Actions, all in code with an event: overhead over `budget.overhead` → lengthen the lowest-return stage's interval;
revert/missed up → raise review level and turn auto-merge off for that risk; verify failures up → planner told
"smaller steps" (a knowledge record); bloat up → queue a refactor step. `size.rs` checks lines added vs effort
(`S ≤ 150, S–M ≤ 300, M ≤ 600, M–L ≤ 1000, L ≤ 1600` net lines, placeholders) and sends an S over limit back with
"simplify".

---

## H-10 · The app (Tauri) · M–L

**Preview slice (2026-11-30).** Native macOS window, live socket-event bridge, Board/Item/Bridge/Runs/Usage,
Direction/Docs editing and Setup are available. Run `scripts/build-app.sh` then `scripts/start-trial.py`.
Plain ES modules are embedded by Tauri without a bundler. Menu-bar UI, complete forms, bundled fonts, health
charts, signing/notarization and updates remain open. This is a trial, not H-10 acceptance.

**Layout.** `app/src-tauri` (Rust, depends on `holt` lib for `api::client` and types) and `app/src` (Vite +
TypeScript, no UI framework). One module per screen in `docs/design/holt-ui/` — `main.ts`, `board.ts`, `item.ts`,
`now.ts`, `usage.ts`, `health.ts`, `direction.ts`, `docs.ts`, `setup.ts`, `add-project.ts`, `menubar.ts` — each a
port of the `.dc.html` file's markup and JS class: replace `{{ }}` holes with template literals, `<sc-for>`/`<sc-if>`
with `map`/conditionals, `<dc-import>` with function calls. Tokens from `Foundations.dc.html` → one `tokens.css`.
Geist fonts bundled.

**Bridge.** Two Tauri commands: `api(method, params) → result` (one socket request) and `subscribe()` which forwards
socket events as a Tauri event `holt://event`. The frontend has a tiny store keyed by method that re-fetches on
relevant events. The only non-socket action: first launch with no socket → run the bundled `holt foreman install`.

**Native.** Overlay title bar, drag regions, ⌘ shortcuts and the app menu, the menu-bar tray (template icon, amber
count) with its popover window, OS notifications at sittings, per `docs/design/README.md` § Native.

**Order.** (1) read-only Board, Item, Now, Usage, Health, Main; (2) Direction and Docs editing (API `write_doc`,
`write_direction`: the foreman writes and commits on `main`); (3) Needs you answers; (4) Setup and Add project
(API `agents_status` via each adapter's `status`, `write_machine_config`, `init_project`, `serial_ports`);
(5) signing, notarisation, updates (Tauri updater with a signed feed).

**Done when.** The owner flows in `docs/user-flows.md` 1–11 work from the app without the CLI.
