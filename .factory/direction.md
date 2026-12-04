# Direction

## Vision

A lean, fully local software factory, one developer per machine, where a frontier model on the owner's own subscription (Claude, GPT or Gemini through its harness/CLI) does the thinking, and cheap, small models (an API flash model through OpenCode now, a local model later) do the building. Each plan, decision and check is shaped so a small model can carry it out right the first time. The developer's attention stays on the highest-level ideas and design decisions.

## Pillars

- **trust**: Deterministic checks, explicit owner gates and inspectable evidence, so cheaper models and higher throughput never trade away correctness. A small model's output is accepted on checks and evidence, never on its own claim.
- **leverage**: Get the most out of cheap and small models by giving them frontier-made plans and decisions. Planning, direction, research, prioritisation and failure diagnosis are brain work for the frontier model. Builds and per-step reviews are muscle work for the cheap model. Choose every change by useful verified output per unit of cost and usage. (Owner-directed. Replaces 'throughput' and keeps its efficiency rule: always focus on useful output per unit of usage.)
- **lean**: Small changes, bounded model work, portable adapters, and no process without a token budget. Vendor and model differences stay in adapters and generated files, never in the core. Holt runs locally, one developer per machine, with no hosted dependency. (Owner-directed invariant.)
- **usable**: Best-in-class ease of use of the whole platform (app, CLI and foreman), with functionality and flexibility kept at their peak. That includes making the brain/muscle routing easy to see and steer. (Owner-directed. Inferred that it now ranks just below leverage.)

## Now

Already in place: H-15's brain/muscle split has shipped. That covers account billing (subscription or api), split autonomy, owner and auto run triggers, and the rule that no auto run lands on a subscription. H-31 (Needs you details stay open or closed) and H-33 (unique sandbox temp folders) are built. H-18 and H-19 are built as the deterministic agent-switch and bounded soak evidence. The Tauri app exists, and H-10 only needs its owner-held verification and signing. Do not rebuild it. H-20 to H-24, H-27 and H-30 are rejected and stay closed.

Finish first: these items are part-built, each with step 1 building and its later steps planned. H-25 (line-comment review, 1 of 3 steps), H-26 (Redirect a running worker, 1 of 2), H-28 (Undo merge, 1 of 2), H-29 (keyboard triage and ⌘K, 1 of 2) and H-32 (Diagnose failed runs, 1 of 4). H-32 matters most for leverage: it is the frontier brain's way into a cheap model's failures. Its auto-queued diagnose already respects H-15. H-34 (a stop holds only that step) is still an unplanned idea.

Not yet built, next in order: (1) An OpenCode agent adapter, so that an API flash model (for example deepseek v4.1 flash, account `billing: api`) can run build and per-step review. The repo has no OpenCode code yet (checked by search). Keep it endpoint-agnostic, so a later local model is a config change and not new core code. (2) Tighter plan-stage output, so each step names exact files, functions and checks, sized for a small model to finish in one try. (3) First-pass verified rate and cost per route. Inferred: H-9 health records only project-wide `revert_rate` and `tokens_per_shipped_item` today, nothing per route. Use that data to offer escalation of a step that keeps failing. Under H-15 that escalation is a Diagnose or Start now button for the frontier subscription, never an automatic run.

Keep self-hosting Holt as the proving ground, with Claude Code on the owner's subscription as the brain. Owner-held, inferred from the item records: H-17 step 3 (the live Claude fixture capture), H-10 signing and notarisation, H-13 physical-device HIL, the H-4/H-5/H-7 milestone verifications, and live-model calibration.

## Never

Never expose credentials in prompts, bypass an owner gate, or claim unverified acceptance. Never spend subscription accounts on unattended work. Escalation from a cheap model to a frontier subscription is always an owner action. Never make Holt depend on a hosted service beyond the model APIs the owner configures, or share one machine across developers. Never hard-code a vendor or model in the core. Never sacrifice functionality and flexibility for ease of use, or correctness for cheaper tokens.
