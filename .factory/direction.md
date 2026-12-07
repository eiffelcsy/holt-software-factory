# Direction

## Vision

Holt is the owner's coding-agent loop (implement, review, find the next idea, fix what broke) driven by buttons
instead of prompts. It is cheaper than prompting a frontier model directly because each step goes to the cheapest
model that can do it. A frontier model on the owner's own subscription (Claude, GPT or Gemini through its CLI)
plans, finds ideas and handles escalations. Cheap models (an API flash model through OpenCode now, a local model
later) build, review and answer questions. One developer per machine, fully local. The owner never has to chat
with an agent to get work done. Every surface still answers "why?" and "what now?" in place, and every idea the
owner writes gets an immediate response.

## Pillars

- **usable**: The owner's daily loop is four verbs: Build, Review, Ideas, Fix. Each is one click from where the owner
  is looking, and each shows its result where the click was made. Anything that adds a step, a view or a wait
  between the owner and a merged change has to justify itself against the plain prompting loop it replaces.
  (Owner-directed, 2026-12-07: usable now means the loop.)
- **leverage**: Frontier tokens go only where a cheap model fails or where judgment pays: plans, ideas, escalations.
  Builds, per-step reviews, answers and idea responses run on cheap models by default. Choose every change by
  useful verified output per unit of cost and usage. (Owner-directed.)
- **trust**: Deterministic checks, the irreversible-change gate and inspectable evidence. A cheap model's work is
  accepted on checks and evidence, never on its own claim. Trust comes from checks, not from extra approvals.
- **lean**: Each stage loads a small, fixed context with a token cap, never the whole board. Plans are short: exact
  files, functions and the check, enough for a small model to finish in one try. Structure exists only for work
  that repeats. Process with no measured payoff is off by default or cut. Vendor and model differences stay in
  adapters and generated files. (Owner-directed invariant.)

## Now

Built on 2026-12-07 (SPEC §15): Holt's take on every new owner idea with Build, Keep and Drop (H-36); Ask and Ask
frontier on every card, run, item and doc (H-37); Build as the idea's one click (H-38); Escalate on a failed build
and a Routes table of first-pass rate and cost per stage and agent (H-35); the compact board in brain prompts
(H-39); `release: false` and `audit.rate: 0` for new projects (H-40). Then Next as the landing screen: why
nothing runs, Needs you, Up next with Start these and one-click reject, Find next work, Since you were last here,
Ask about the project, Build now, and a six-entry menu (H-42).

Finish next: H-32 step 4 (the Diagnose button and one action per cause), H-34 and H-26. Then what H-35 to H-40 left:
an Escalate offer driven by a route's measured first-pass rate, a token cap per stage, and turning this project's
own release and audit off if they cost more than they catch. H-28 (Undo merge) waits: it is not on the loop.

Owner decision pending: **H-41 Attended chain.** One click runs one item's whole chain on the subscription while
the owner is at the machine, stopping at the first failure. Today's rule (§1.10, §7.9) forbids chaining
subscription runs. It stays until the owner decides.

Keep self-hosting Holt as the proving ground. Owner-held acceptance stays in the item records: H-17 step 3, H-10
signing, H-13 physical devices, the H-4/H-5/H-7 verifications, and live-model calibration.

## Never

Never expose credentials in prompts, bypass the irreversible-change gate, or claim unverified acceptance. Never
spend subscription accounts on unattended work. Escalation from a cheap model to a frontier subscription is always
an owner action. Never make Holt depend on a hosted service beyond the model APIs the owner configures, or share
one machine across developers. Never hard-code a vendor or model in the core. Never trade correctness for cheaper
tokens. Never add a gate, view or record kind that the plain prompting loop would not need, unless a measured
failure calls for it.
