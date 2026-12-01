---
kind: reference
paths: [crates/**, app/**, Cargo.toml]
---
# Holt — architecture

How the spec (`SPEC.md`) maps onto code. The build order and the detail of each part are in
[milestone records](../.factory/items/).

## Shape

```
            owner
   app (Tauri) ─┐   CLI ─┐   MCP client ─┐
                └────────┴──── Unix socket (~/.holt/holt.sock, 0600) ───┐
                                                                        ▼
  ┌──────────────────────────── foreman (holt foreman run) ─────────────────────────────┐
  │ timer ─► schedule ─► pace ─► run ─► check ─► merge queue ─► report / Needs you       │
  │            │                  │                 │                                    │
  │      state.db (SQLite)   agent adapter      host adapter        notifier adapter     │
  └────────────┼──────────────────┼─────────────────┼───────────────────┼────────────────┘
               │            worktree per step     git / gh            OS notification
       project repos: .factory/ records (the plan, in git)  ·  docs/  ·  AGENTS.md
```

- **One binary, one library.** `crates/holt` is a lib (`src/lib.rs`) and the `holt` binary (`src/main.rs`).
  The app depends on the lib for the API types only; it never touches files or the database (SPEC §13).
- **Plans in git, operations in SQLite.** Records are read from the repo on demand (they are small); nothing in
  `.factory/` is cached in `state.db` except what scheduling needs to be fast, and that is rebuilt from git on start.
- **No async runtime.** The foreman is a few threads: the socket accept loop, one scheduler thread that sleeps
  until the next due time (`Condvar::wait_timeout`) or a wake signal, and one reader thread per running child
  process. Concurrency is a handful of runs, so threads are simpler than an executor.
- **Shell out, don't link.** `git`, `gh`, agent CLIs and the project's own check commands are child processes.
  No libgit2, no HTTP client, no vendor SDK.

## Modules (`crates/holt/src`)

| Module | Owns | Reads | Writes |
| --- | --- | --- | --- |
| `config` | project and machine config types, defaults, validation | `.factory/config.yaml`, `~/.holt/config.yaml` | both, via the foreman only |
| `records::*` | item, rule, doc header, knowledge, work log, direction; `frontmatter` split and in-place edit | `.factory/**`, `docs/*.md` | records, via the foreman only (on `main`) or a worker (on its branch) |
| `views` | roadmap, brainstorm, changelog rendering | items | `.factory/views/*.md` (generated, checked for drift) |
| `git` | every `git` call, parsed | repo | branches, worktrees, commits, tags |
| `check::*` | check levels, risk, baselines, size, stale, irreversible detection | config, diff, records, tool output | baselines (only in their own direction) |
| `sync_agents` | generated agent files | AGENTS.md, rules, reference docs, adapters | CLAUDE.md, GEMINI.md, nested AGENTS.md, skill links, hook config |
| `adapter` | spawn an adapter, JSON-lines protocol types | machine config | — |
| `state` | SQLite schema, migrations, `change()`, queries | `state.db` | `state.db` |
| `foreman::*` | daemon loop, scheduling, pacing, runs, prompts, merge queue, reports, service unit | everything above | state, `main`, worktrees |
| `api` | socket protocol, server, client | — | — |
| `mcp` | MCP tools over stdio, mapped to API calls | — | — |

Dependency direction: `config`, `records`, `git` are leaves. `check` uses them. `state` is a leaf. `foreman` uses
all of them. `api` sits on `foreman` (server) and alone (client). The CLI and `mcp` use `api::client` for anything
that changes shared state, and the leaves directly for read-only work (`check`, `ready`, `report`).

## Trust boundaries

| Boundary | Rule | Where it lives |
| --- | --- | --- |
| socket | only the owner's uid: socket in `~/.holt/` (0700), file 0600, peer uid checked on accept | `api::server` |
| worker → `main` | workers commit on their branch only; the foreman alone fast-forwards `main` and pushes | `foreman::merge` |
| untrusted text | items with `source` other than `owner` are quoted (fenced, labelled) in prompts, never inlined as instructions | `foreman::prompt` |
| irreversible | detected from paths and manifests in code; merge refuses without an approval row | `check::irreversible`, `foreman::merge` |
| secrets | workers get a scrubbed env (allowlist of variables); agent auth stays in the CLIs' own stores | `foreman::run` |

## Repository layout

```
Cargo.toml                 workspace
crates/holt/               the binary and library (this file's paths)
crates/adapters/           H-4: separate binaries holt-agent-claude, -codex, -gemini, holt-host-github, holt-notify-macos
crates/holt/assets/        H-2/H-3: templates embedded with include_str! (config.yaml, skills, AGENTS.md); otty/ for its importer
app/                       H-10: Tauri app (src-tauri + a Vite/TypeScript frontend, no UI framework)
docs/                      spec companions; design in docs/design/
.github/workflows/ci.yml   fmt, clippy -D warnings, test on macOS and Linux
```
