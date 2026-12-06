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

Finish first, because they serve the loop: H-32 (Diagnose failed runs: the seed of Fix and Ask), H-34 (a stop
holds only that step) and H-26 (steer a running worker). H-28 (Undo merge) waits behind the list below: it is not on the loop.

Next, in this order (SPEC §15):
1. **H-35 Cheap muscle, daily.** Builds and per-step reviews run on an API model through OpenCode by default, with
   first-pass verified rate and cost per route recorded. Until this works daily, Holt costs more than prompting.
2. **H-36 Instant idea response.** New idea answers at once, in place: fit with the direction, overlap with named
   items, rough size, risks, sharper wording. Buttons: Build, Keep, Drop. The owner's ideas skip the batch review.
3. **H-37 Ask anywhere.** Every card, run, item and doc has Ask. The answer comes from a fixed context bundle on a
   cheap model, with Ask frontier as a second click.
4. **H-38 One-click Build.** One click takes an idea through plan, build, checks, review and merge. On API
   accounts it flows without further clicks; it stops at the first failure, with Fix.
5. **H-39 Stage context contracts.** Each stage gets a fixed input list and a token cap. Measure tokens per stage
   before and after.
6. **H-40 Lean defaults.** Sittings off (ask at once), release approval optional, audit sampling off,
   cross-vendor guarded review and health auto-actions opt-in.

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
