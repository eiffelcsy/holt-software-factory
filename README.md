# Holt

A lean, agent-agnostic software factory: it researches, plans, schedules, builds and verifies software with any
coding agent, spends your usage limits well, and reports decisions to you instead of code.

Status: H-1 and H-2 built: check commands, typed records, project initialization, item lifecycle, ready-step
ordering, generated views, record validation, and Otty/memory imports. The foreman and app are not built yet.
Next: H-3, generated agent instructions and portable skills.

Build and test with Rust (Cargo):

```sh
cargo build --release
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
```

The binary is `target/release/holt`. In a project Git repository:

```sh
holt init
holt new "An idea"
holt move H-1 considering
holt ready --json
holt views --check
holt check quick
```

IDs use the project's configured prefix, defaulting to the first letter of its folder name; `new` allocates on
`main` only. Init preserves existing config and instructions. Review commands marked `# guessed` before running
checks: they execute the project's tools. Records live in `.factory/`; editing them directly requires `holt views`
to refresh the generated roadmap, brainstorm and changelog. Machine registration and approval gates land later.

Read [SPEC.md](SPEC.md), [docs/architecture.md](docs/architecture.md) and
[docs/implementation.md](docs/implementation.md) for the remaining milestones.
