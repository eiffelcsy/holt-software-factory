---
kind: reference
paths: [app/**, crates/holt/src/api/**]
---
# Holt — user flows

How the owner uses Holt day to day, through the app (§13), the CLI and notifications. The spec is the source of
truth; this shows how its parts fit together from the owner's side.

The shape of it: your prompting loop (implement, review, find ideas, fix) as buttons, and **Next** is your "what's
next?": why nothing runs, what needs you, and what to start. **New idea** gets Holt's take
at once, **Build** takes it to a merge, a failure comes back with **Retry**, **Escalate** and **Ask**, and **Ask** on
any card, run, item, doc or the whole project answers "why?" in place. Cheap models do the work; the frontier only when you ask.

## Surfaces

| Surface | For |
| --- | --- |
| Menu-bar icon | A count of what waits on you, account use at a glance, pause |
| App window | Next, Board, Item, Runs, Debug, Direction, Docs; under More: Health, Usage, Models, Settings |
| Notification | A batch reached Needs you at a sitting; click opens it. Phone push mirrors it, read-only by design |
| Digest | Once a day: shipped, merged, waiting on you, usage vs budget, health |
| CLI | Setup, scripting, and everything the app does |

## 1. Set up the machine (once)

On first launch the app opens **Welcome**, three steps in order (or use the CLI):

1. **Foreman.** One button (`holt foreman install`) starts it as a launchd or systemd service.
2. **Models.** Pick the **brain** (your frontier subscription: plans, direction, research) and the **muscle**
   (a cheap API model: builds and repairs), and who reviews each step. Add a coding CLI (`claude`, `codex`, `gemini`, `agy`); sign in through its own login, which Holt
   never sees. Or **Add API provider**: an OpenAI-compatible endpoint run through `opencode`, its key kept in
   Keychain, with an optional price per million tokens for dollar cost.
3. **Project.** Opens Add project (flow 2).

Accounts, runners, devices and worker limits have working defaults; change them later in **Models** and
**Settings**. Everything is saved to `~/.holt/config.yaml` (§7.3, §7.4).

The app lives in the menu bar from then on. On a headless machine, use `holt foreman install` and edit
`~/.holt/config.yaml` by hand.

## 2. Add a project

In **Add project**, or `holt init` in the repo:

1. **Pick the folder.** Holt registers it and writes `.factory/`, with a `config.yaml` filled from the manifests
   and check commands it finds.
2. **Review the detected config:** check levels, dependency manifests, irreversible paths, risk levels, `needs`
   (§6, §7.4, §8). Fix anything it guessed wrong.
3. **Talk through the direction.** Write the main idea in a few lines. The brain reads it and the repo, drafts every
   section of direction.md and asks at most three questions. Reply as many times as you like; each reply redrafts.
   Approve when it is right, or write it yourself instead. This is the document that steers everything, so
   nothing runs until you approve it. Changing it later proposes rejections for ideas that no longer fit.
4. **Check.** The app runs `sync-agents` and `check` and shows what fails; fix it until it's green.
5. **Set the share** against your other projects.
6. **Start.** A new project waits, paused, until you press Start (`holt resume <project>`); it needs an approved
   direction and a green check.
7. Add a few ideas of your own (flow 4), or let research find some.

Existing records from another process come in through an importer, as Otty's will (§14).

## 3. Daily loop

Your daily loop is **Next**: open it and work down the page. Everything else is a click away.

1. **Stopped?** If nothing can run, a banner says why with the one button that fixes it: approve the direction
   draft, **Approve direction** after direction.md changed, or **Start project** when paused.
2. **Needs you.** Answer what waits (flows 6 to 8, 11): failures, reviews, releases. Builds waiting for review are
   listed with **Start review** (on your subscription) and **Review yourself**. **Run all** starts every run that
   waits only for your click, as one owner action.
3. **Up next** (flow 5). Your ideas by value, top five ticked. Untick what you don't want now, × what you never
   want, then **Start these**. Nothing there? **Find next work**, with a focus note if you have one.
4. **In progress** and **Since you were last here** show what is moving and what merged or failed while you were
   away. **Check status** on the Board after work done outside Holt.
5. Not sure what something means or what to do? **Ask** on that card, run, item or doc, or **Ask about this
   project** at the bottom of Next (flow 12).

### Execution and account controls

Both subscription and custom API models run and retry approved work. Split mode requires an action for new
planning/research; Full mode also enables those automatic workflows. Provider limits always apply.

Open **Workspace settings** to set tokens per attempt, model rounds, API output tokens, task/request/connection
timeouts, request retries, unknown-reset delay, task attempts and parallel workers. Zero leaves optional caps
unset. API output zero omits max_tokens and uses the provider default. CLIs may apply their own defaults.
Existing explicit execution settings survive upgrades.

In **Routing**, enable optional token-window budgets and edit every capacity, or set a monthly USD budget.
USD budgets need model prices or provider dollar reporting. Token budgets count measured input plus output.
These are owner budgets, not provider quotas; concurrent requests may overshoot a start-time budget check.
Legacy guessed windows, reserves and percentages never block a start. Real cooldowns use provider resets or
Retry-After; missing resets use the chosen short recheck delay (default 30 seconds). Billing/auth failures stop
with a clear error. Interrupted streams and exhausted turn caps are failures.

The menu-bar count and the daily digest tell you when step 1 has something; zero means Holt is working.

On Next, `j`/`k` move the selection, `a` approves, `r` rejects with a reason, `1`–`9` pick an option, `o` opens the item and `?` lists the keys. `⌘K` (`Ctrl+K`) opens a command palette from any view.

### What runs, and when

- **Right after Start**, only research and prioritise run, within the overhead budget. Nothing is built until you
  start ideas from Up next (flow 5).
- **Research** runs when a project is low on ideas waiting for you, not on a clock alone, so it never piles up
  a backlog you haven't read.
- **Usage follows provider limits.** Only real cooldowns and owner-enabled token/USD budgets restrict accounts.
- **Builds** run when an approved step and worker/device capacity are ready, in configured route order.
- **Your review never slows Holt.** Only the item that needs you waits; everything else keeps going, however much
  is unread. What needs you arrives in batches at your `owner.sittings` (start: once a day, with the digest), so
  asks are spread as far apart as they can be, and Holt times the steps that will ask so each lands in a batch.
- **Capacity goes unused only when nothing is ready**: no approved step, no refactor or test step, and research
  already at its floor. The digest says so, because only your approvals add work.
- **Usage** shows the result: each account against its pace line, what is scheduled into which window, and any
  capacity left unused because nothing was ready.

## 4. Add an idea

**New idea** in the header, or `holt new`. Your ideas are `source: owner` and trusted, unlike research's or
issues'. Give it a title and a few lines. The app opens the item and Holt answers at once with **Holt's take**:
how it fits the direction, which items it overlaps, its effort, its risks and a sharper wording. A cheap model writes
it (the `ask` route, else `build`) and it changes nothing.

- **Build** approves it: Holt plans it, then builds, checks, reviews and merges each step. On an `api` route nothing
  else needs your click; you hear back only on a failure or an irreversible step.
- **Keep as idea** leaves it in Up next for later; **Drop** rejects it.
- **Build now**, next to Save in the New idea box, skips the take and starts planning at once: for quick tasks
  ("fix this typo") where you already know you want it.

`holt new` and the API create the idea without a take unless asked (`take: true`).

### Report a bug

**Debug**: describe the bug (first line is the title) and **Send**. That is your approval: Holt records it as a
`bug: true` idea and plans it at once, skipping idea review. The thread shows the plan with its steps and done_when,
each build, check and review run, then merged or failed. Its decisions (an irreversible step, a failure) appear in the thread as
well as on Bridge; answer either. Past and open bugs are listed newest first.

## 5. Start ideas from Up next

When: any time. **Up next** on Next lists every idea (yours, research's, issues') by value per effort, top five
first (**Show all** for the rest). You decide by title; click one to see its details, Holt's take and done_when.

1. The top ideas come ticked. Untick any you don't want now; untrusted ones are marked EXT, and an idea a new
   direction made off-course shows the reason in amber.
2. **Start these (n)** approves the ticked ideas: each gets a plan with steps and done_when, scheduled at once,
   and a paused project is started. This is your only gate before building: a plan is reversible, and anything
   irreversible in it waits for you (flow 6). If a plan looks wrong on the Board, park it.
3. **×** rejects an idea in one click, keeping the off-direction reason when there is one, so it doesn't come back
   unchanged.
4. When ideas run out, **Find next work** runs research then prioritise as one action; type a focus first
   ("onboarding") to keep the new ideas to it. They land in Up next.

## 6. Answer an irreversible-change question

When: a build reaches something irreversible: a migration, a new dependency, a public API or wire shape (§6).

1. The question arrives in the next batch; the notification opens it: the choice, two or three options, a recommendation.
2. Pick an option, write your own answer, or park the item with a reason. Only that item waits; everything else kept going.
3. The answer is recorded and the step resumes. The merge queue refuses an unapproved irreversible change, so nothing slips past.

## 7. Unstick a failed item

When: an item failed verification N times and came to you.

1. The card says what happened (checks failed, review asked for changes, a conflict with main, a temporary error)
   and what to do. Details holds the report; the item holds the check results and the work log.
2. Choose one (§7.8): **retry** with a note, which is added to the work log for the next worker; **Escalate**, which
   retries it on the `plan` route (your frontier model) as your action; **split** the step, which goes back to
   planning for that step only; **park** it with a reason; or **take** it yourself (flow 10). Unsure which? **Ask**
   on the card first. **Diagnose** reads the failed run and its diff and offers one action for its cause: retry,
   file a bug and hold the run, re-run checks, or park. A failure whose first failing check is outside the step's
   diff skips blind retries and waits for that diagnosis.
3. On a build waiting for review, **Review yourself** opens its diff; click any line to comment, then **Request
   changes** sends those line comments to the work log for the next worker.

## 8. Approve a release

Only when the project's config has `release: true` (the default for projects made before `release` existed).
`holt init` writes `release: false`, so a new project ends the loop at merge and never asks.

1. The release shows its items' reports and every irreversible decision it contains.
2. Approve, and the foreman tags `vX.Y.Z`, publishes the generated changelog and closes the linked issues. Or hold
   it; merged work stays on `main` until a later release.

Merges are not your gate; releases are.

## 9. Steer

- **Change direction:** edit direction.md in the **Direction** view, or give it a new brief to redraft. The prioritise stage re-sorts the board against it;
  work off direction shows in the digest.
- **Edit a doc:** open it in **Docs**, change what you need and save; it is committed at once, with no step or queue.
  Give a new doc its `kind` (and `paths` if it's a reference) so workers in that area are pointed at it.
- **Change priorities between projects:** change their `share`s.
- **Check usage:** **Usage** shows each account's use against its pace line, the reserve kept for you, each
  project's share, and what's scheduled into which window.
- **Change when Holt asks you:** set `owner.sittings` to the times you want batches, once a day or more.
- **Pause** everything from the menu bar or nav, or one project from its menu (`holt pause <project>`), with an
  optional end time. Nothing new starts; running steps finish. **Resume** (`holt resume`) is the same control.
  To stop a run now, stop it from **Runs**: it holds only that step as a Needs you card without pausing the project,
  so every other step keeps running; **Resume** on that card continues from the work log. **Redirect** a running build
  with a note to steer the same worker without pausing the project (H-26).
  A merged build run shows **Undo merge** in **Runs**: give a reason and Holt reverts its commits as one commit
  through the same merge queue, then reopens the step.
- **Health:** **Health** shows §10's metrics. Holt acts on them itself (smaller steps, refactor steps, review back
  on); you only read it when the digest flags something.

## 10. Work alongside Holt

You still write code yourself. Inside `owner_hours`, each account keeps a `reserve` for your own sessions, so Holt
doesn't drain the limits you need.

- **Take a step:** `holt take <id>` (or **Take** on the item). The foreman schedules nothing on it. Work on the
  step's branch; the work log says what's done and what's next, the same one a worker uses. Keep it updated,
  and `holt give <id>` if you want workers to finish it.
- **Merge your own work:** `holt merge <branch>`. Your branch goes through the same merge queue and checks as any
  step; your irreversible changes count as approved. Don't push to `main` directly: only the foreman writes it.
- **Undo a merge:** a merged step shows **Undo merge** on the item too; give a reason and Holt reverts that run as
  one commit through the merge queue and reopens the step, or names the conflicting files in Needs you.

## 11. Audit a sample

When `audit.rate` is above 0 (1 in 10 if unset; `holt init` writes 0), that share of merged items comes to Needs you for a deep look. Read its diff against its report and
record `ok`, or `missed` with a note. `missed` tightens review for that risk level.

## From the phone

Pushes tell you something waits, with enough to judge whether it's urgent. Answering happens at the machine: the
app and CLI reach the foreman only through its local socket, so Holt has nothing exposed to the network.


### Review recovery

A completed review job has a separate verdict: **approved** or **changes requested**. Changes requested keeps
an approved item in its implementation lifecycle; it does not reject the idea. In **Review yourself**, a click on
any diff line adds a comment; **Request changes** cancels the queued model review and sends the line comments to the
work log before returning the build to the queue. Failed reviews offer **Retry
review · keep code**, which rechecks the existing branch and requests a new model review without a coding
agent. Deterministic check output is attached to the reviewed commit. Returning an owner step to workers
preserves its branch and restores its planned/queued state. Individual idea approvals remove the corresponding
entry from any pending batch while leaving other ideas available.

## 12. Ask

**Ask** sits on every Needs you card, run, item and doc, and **Ask about this project** at the bottom of Next. Type
the question; the answer appears there, newest first. Asks run even while the project is paused.

- Holt builds the context in code, each part capped: for a run, its status, last events, diff stat and work-log
  tail; for a card, its payload and run; for an item, its record and recent runs; for a doc, its text; for the
  project, the direction, the compact board, the last 15 runs and what needs you.
- **Ask** runs on the cheap model (the `ask` route, else `build`). **Ask frontier** puts the same question to the
  `plan` route, your frontier model, as your action.
- Answers change nothing. To act, use the card's buttons.
- Docs don't refresh on their own (that protects your draft), so reopen the doc to see its answer.
