# Project Blueprint — Holt

## 1. Architecture & System Shape
Holt is a local-first, agent-agnostic software factory implemented as a Rust workspace (`crates/holt` library + `holt` binary, `crates/adapters` external JSON-lines adapters) and a native macOS-first Tauri desktop shell (`app/src-tauri` + vanilla ES-module frontend `app/src/`).

```
owner -> [Tauri UI (app/) | holt CLI | holt mcp] -> Unix socket (~/.holt/holt.sock, 0600)
                                                          |
  foreman (crates/holt/src/foreman/): timer -> schedule -> pace -> run -> check -> merge -> report
      |                         |                  |                 |
  ~/.holt/state.db (SQLite)   adapters/         host (git/gh)     notifier (macos)
  project repos: .factory/ (config, direction, blueprint, ui-spec, items, rules, work, memory)
```

### Core Architectural Invariants
- **Single static core binary, no async runtime:** `crates/holt` uses OS threads (`Condvar::wait_timeout` scheduler, socket accept thread, per-child reader threads) and bundled SQLite (`rusqlite`).
- **Plans in git, operations in SQLite:** `.factory/` markdown+YAML records are the source of truth in git; `~/.holt/state.db` stores runs, usage, events, needs_you, reviews, metrics, and locks.
- **Shell out, don't link:** `git`, `gh`, project check commands, and external agent adapters (`holt-agent-claude`, `holt-agent-codex`, `holt-agent-gemini`, `holt-agent-antigravity`, `holt-agent-opencode`) run as child processes over JSON-lines.
- **No vendor names in core:** Vendor/model specifics stay strictly in `crates/adapters`, templates, and test fixtures.
- **Brain/muscle split (SPEC §7.9):** Subscription accounts (`billing: subscription`) run only on explicit owner actions (including one-click attended chains); unattended work runs strictly on `billing: api` accounts.

## 2. Repository & Module Map

| Path | Responsibility |
| --- | --- |
| `crates/holt/src/config.rs` | `ProjectConfig` (`.factory/config.yaml`), `MachineConfig` (`~/.holt/config.yaml`), `Limits`, `Budget`, `Audit`, `Review`, `WorkflowConfig`, skills & memory helpers |
| `crates/holt/src/records/` | Typed frontmatter records (`item.rs`, `direction.rs`, `doc.rs`, `rule.rs`, `knowledge.rs`, `worklog.rs`, `ready.rs`, `frontmatter.rs`) and atomic writes |
| `crates/holt/src/check/` | Deterministic checks: levels, size/duplication, stale paths & time-estimate guard (`stale.rs`), risk classification, irreversible path/manifest detection (`irreversible.rs`) |
| `crates/holt/src/state.rs` | SQLite schema, migrations, `Store::change()` state machine, runs, usage, needs_you, events |
| `crates/holt/src/foreman/schedule.rs` | Project share ranking, `run.hold` filtering, conflict-aware parallel scheduling via `files_touched`, attended-chain propagation |
| `crates/holt/src/foreman/stage.rs` | Read-only typed stages (`direction`, `kickoff`, `blueprint`, `workflow`, `research`, `prioritise`, `plan`, `review`, `diagnose`, `status`, `take`, `ask`, `copilot`) with strict `#[serde(deny_unknown_fields)]` validation |
| `crates/holt/src/foreman/run.rs` | Isolated git worktree execution, branch rebase catch-up, zero-code-diff guard, check execution, failure routing (including out-of-diff failure diagnosis) |
| `crates/holt/src/foreman/health.rs` | Deterministic metrics (`tokens`, `overhead`, `verify_failure_rate`, `revert_rate`, `missed_bugs`, `duplication`, `churn`, `work_off_direction`) and bounded self-throttling |
| `crates/holt/src/foreman/merge.rs` | Sole writer to target branch (`main`), local fast-forward or PR queue (`host.rs`), irreversible approval gate |
| `crates/holt/src/foreman/terminal.rs` | Managed per-project terminal commands and local dev server process manager |
| `crates/holt/src/api/mod.rs` | Owner-only Unix socket JSON-lines server & client (`peer_is_owner` uid check), all API methods |
| `crates/holt/src/api/ui.rs` | Read-only `ui_snapshot` and `ui_item` builders: account telemetry, provider quota cache, `route_stats`, `routing_log`, blueprint/ui-spec/memory/skills snapshots |
| `crates/holt/src/mcp.rs` | Stdio MCP server delegating to `api::call` |
| `crates/adapters/` | External adapter binaries (`holt-agent-*`, `holt-host-github`, `holt-notify-macos`) |
| `app/src-tauri/` | Tauri v2 native shell, tray icon, socket bridge (`invoke('api', { method, params })`) |
| `app/src/` | Vanilla ES-module frontend (`index.html`, `styles.css`, `main.js`) with bundled Geist / GeistMono fonts |
| `app/tests/main.test.mjs` | Node VM integration tests exercising `app/src/main.js` against mocked Tauri IPC responses |

## 3. Trust & Safety Contracts
- **Socket auth:** `~/.holt` is `0700`, `holt.sock` is `0600`, and `api::server` verifies peer uid equals `geteuid()`.
- **Untrusted content:** Research/issue items (`source != owner`) are fenced as data in prompts and never auto-planned without owner approval.
- **Irreversible gate:** Detected in code from `irreversible.paths` and `irreversible.manifests`; merge refuses any unapproved irreversible change.
- **Scrubbed worker env:** Workers receive an allowlisted environment; API keys live in macOS Keychain (`crates/holt/src/keychain.rs`) and are never logged or passed in argv.

## 4. Verification & Test Harness
- **Quick:** `cargo fmt --all --check && cargo clippy --all-targets -- -D warnings`
- **Standard:** `cargo test --workspace` + `node --experimental-vm-modules --test app/tests/main.test.mjs`
- **Full:** Standard + `cargo clippy --manifest-path app/src-tauri/Cargo.toml --all-targets -- -D warnings`
- End-to-end Rust tests in `crates/holt/tests/` build isolated `TempDir` git repositories and run fake JSON-lines shell adapters.

## 5. Key Gaps Advancing Direction
1. **Per-stage token caps (`Limits.stage_max_tokens`):** Today all stages share a single `run_max_tokens` cap; small read-only stages (`take`, `ask`, `diagnose`, `review`, `prioritise`) need explicit stage caps.
2. **Route-measured Escalate offer:** `route_stats` already measures per-stage/agent first-pass rates, but failed build cards in `app/src/main.js` neither expose the **Escalate** button nor recommend escalation when a cheap route's measured first-pass rate drops.
3. **Self-hosting lean defaults & audit ROI:** Holt's own `.factory/config.yaml` still leaves `release` and `audit.rate` at legacy defaults (`true` / `0.1`), and Workflow lacks direct controls and audit-yield telemetry.
4. **Structured Needs-you cards in the revamped UI:** `renderNext()` handles `kickoff`, `direction`, `ideas`, and `failed`, but falls back to truncated raw JSON for `irreversible`, `release`, `audit`, `status`, and `stopped` needs.