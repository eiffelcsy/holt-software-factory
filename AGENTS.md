# Holt — notes for agents

- The spec is `SPEC.md`. Plan a change there (roadmap, §15) before building it; keep it short.
- Lean: the smallest change that fully works, reuse before adding, delete rather than add. No options or layers
  nobody asked for.
- Code over prompts: scheduling, gates, limits and checks are deterministic code; a model only where only a model
  can do it.
- No vendor-specific code in the core. Agent differences live in adapters and generated files.
- Size work S / M / L by effort (SPEC §4.1). Never write days, weeks or hours as an estimate.
- Docs stay concise. Prefer a record or a check over prose.
- Code: `crates/holt` (map in `docs/architecture.md`, build order in `.factory/items/`). Before a PR:
  `cargo fmt --all --check && cargo clippy --all-targets -- -D warnings && cargo test`.

<!-- holt scoped references -->

Read first: .factory/root-instructions.md
