---
kind: reference
paths: [crates/**, app/**, Cargo.toml]
---
# Holt — implementation plan

`SPEC.md` defines behavior; [architecture.md](architecture.md) maps the code. Milestone plans and acceptance
now live in `.factory/items/`; `.factory/views/roadmap.md` is the generated work list.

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
