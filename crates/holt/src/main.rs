//! `holt`: one binary for the CLI, the foreman, the checks and the MCP server (SPEC §12).
//!
//! Every command is a thin client: it parses arguments and calls into the library (`holt::…`).
//! Commands that change shared state go through the foreman's socket once it exists (H-5).

use std::process::ExitCode;

/// Every CLI command (SPEC §12) and the roadmap item that builds it (docs/implementation.md).
const COMMANDS: &[(&str, &str)] = &[
    ("check", "H-1"),
    ("init", "H-2"),
    ("new", "H-2"),
    ("move", "H-2"),
    ("ready", "H-2"),
    ("log", "H-4"),
    ("sync-agents", "H-3"),
    ("decisions", "H-5"),
    ("report", "H-5"),
    ("foreman", "H-5"),
    ("pause", "H-5"),
    ("resume", "H-5"),
    ("start", "H-5"),
    ("mcp", "H-5"),
    ("take", "H-6"),
    ("give", "H-6"),
    ("merge", "H-6"),
    ("audit", "H-6"),
    ("direction", "H-8"),
    ("ui", "H-10"),
];

fn main() -> ExitCode {
    let cmd = std::env::args().nth(1).unwrap_or_default();
    match COMMANDS.iter().find(|(name, _)| *name == cmd) {
        Some((name, item)) => {
            eprintln!("holt {name}: not built yet ({item} in docs/implementation.md)");
            ExitCode::from(2)
        }
        None => {
            let names: Vec<_> = COMMANDS.iter().map(|(n, _)| *n).collect();
            eprintln!("usage: holt <command>\ncommands: {}", names.join(" · "));
            ExitCode::from(if cmd.is_empty() || cmd == "--help" {
                0
            } else {
                2
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::COMMANDS;

    #[test]
    fn commands_are_unique_and_planned() {
        for (i, (name, item)) in COMMANDS.iter().enumerate() {
            assert!(
                !COMMANDS[..i].iter().any(|(n, _)| n == name),
                "{name} twice"
            );
            assert!(item.starts_with("H-"), "{name} has no roadmap item");
        }
    }
}
