# Holt — user flows

How the owner uses Holt day to day, through the app (§13), the CLI and notifications. The spec is the source of
truth; this shows how its parts fit together from the owner's side.

The shape of it: Holt works on its own and comes to you only for decisions. Most days you glance at the menu bar,
read the digest, and answer a few items in **Needs you**.

## Surfaces

| Surface | For |
| --- | --- |
| Menu-bar icon | A count of what waits on you, pool use at a glance, pause |
| App window | Board, Item, Now, Needs you, Usage, Health, Direction |
| Notification | Something waits on you; click opens that item. Phone push mirrors it, read-only by design |
| Digest | Once a day: shipped, merged, waiting on you, usage vs budget, health |
| CLI | Setup, scripting, and everything the app does |

## 1. Set up the machine (once)

In the app's **Setup**, on first launch, or with the CLI:

1. **Start the foreman.** The app does this with one button (`holt foreman install`), starting it as a launchd or
   systemd service.
2. **Agents.** Setup shows each agent CLI (`claude`, `codex`, `gemini`): installed, signed in. Sign in through the
   button, which opens that CLI's own login. The foreman runs as your user and uses those logins; workers never
   see them, and Holt never handles your credentials.
3. **Pools, runners and devices.** Fill in the forms; connected serial ports are offered as devices. They're saved
   to `~/.holt/config.yaml` (§7.3, §7.4).

The app lives in the menu bar from then on. On a headless machine, use `holt foreman install` and edit
`~/.holt/config.yaml` by hand.

## 2. Add a project

In **Add project**, or `holt init` in the repo:

1. **Pick the folder.** Holt registers it and writes `.factory/`, with a `config.yaml` filled from the manifests
   and verify commands it finds.
2. **Review the detected config:** verify tiers, dependency manifests, door paths, risk classes, `needs`
   (§6, §7.4, §8). Fix anything it guessed wrong.
3. **Write direction.md:** vision, pillars, current priorities, no-go list. This is the one document Holt can't
   write for you, and the one that steers everything.
4. **Check.** The app runs `sync-agents` and `check` and shows what fails; fix it until it's green.
5. **Set the share** against your other projects.
6. Add a few ideas of your own (flow 4), or let research find some.

Existing records from another process come in through an importer, as Otty's will (§14).

## 3. Daily glance

1. The menu-bar icon shows a count. Zero means nothing waits on you; Holt is spending usage on approved work.
2. Once a day the digest arrives. Read it; follow a link only if something looks off.
3. If the count isn't zero, open **Needs you** (flows 5 to 8, 11).

To see work in progress, open **Now**: each active run with its agent, step, last work-log line, PR and CI.

## 4. Add an idea

**New idea** on the Board, or `holt new`. Your ideas are `source: owner` and trusted, unlike research's or
issues'. Give it a title and a few lines; groom scores it against direction.md and sizes it.

## 5. Direction review: approve ideas

When: the review comes up in Needs you, batched, so you do this in one sitting rather than item by item.

1. Each proposed idea shows its summary, impact, effort, pillar and value per effort. Untrusted ones (from research
   or issues) are marked, and their text is quoted, never followed.
2. Approve, or reject with a reason. Rejected and parked items keep the reason, so they don't come back unchanged.
3. An approved idea gets a plan with steps and done_when, which is scheduled straight away. This is your only gate
   before building: a plan is reversible, and anything irreversible in it stops at a door (flow 6). If a plan
   looks wrong on the Board, park it.

## 6. Answer a door-1 question

When: a build reaches something irreversible: a migration, a new dependency, a public API or wire shape (§6).

1. The notification opens the question: the choice, two or three options, a recommendation.
2. Pick an option, or write your own answer. Only that item waits; everything else kept going.
3. The answer is recorded and the step resumes. The merge queue refuses an unapproved door 1, so nothing slips past.

## 7. Unstick a failed item

When: an item failed verification N times and came to you.

1. Open it: the brief, the check results, the work log's last "Next" and "Open".
2. Choose one (§7.8): **retry** with a note, which is added to the work log for the next agent; **split** the step,
   which goes back to planning for that step only; **park** it with a reason; or **take** it yourself (flow 10).

## 8. Approve a release

1. The release shows its items' briefs and every door-1 decision it contains.
2. Approve, and the foreman tags `vX.Y.Z`, publishes the generated changelog and closes the linked issues. Or hold
   it; merged work stays on `main` until a later release.

Merges are not your gate; releases are.

## 9. Steer

- **Change direction:** edit direction.md in the **Direction** view. Groom re-sorts the board against it; drift
  from it shows in the digest.
- **Change priorities between projects:** change their `share`s.
- **Check usage:** **Usage** shows each pool's estimated use, the reserve kept for you, each project's share, and
  what's scheduled into which window.
- **Pause** everything from the menu bar, or one project (`holt pause <project>`), with an optional end time.
  Nothing new starts; running steps finish. To stop a run now, stop it from **Now**; the next agent resumes from
  its work log.
- **Health:** **Health** shows §10's metrics. Holt acts on them itself (smaller steps, refactor steps, review back
  on); you only read it when the digest flags something.

## 10. Work alongside Holt

You still write code yourself. Inside `owner_hours`, each pool keeps a `reserve` for your own sessions, so Holt
doesn't drain the limits you need.

- **Take a step:** `holt take <id>` (or **Take** on the item). The foreman schedules nothing on it. Work on the
  step's branch; the work log says what's done and what's next, the same handoff an agent uses. Keep it updated,
  and `holt give <id>` if you want agents to finish it.
- **Land your own work:** `holt land <branch>`. Your branch goes through the same merge queue and checks as any
  step; your door 1s count as approved. Don't push to `main` directly: only the foreman writes it.

## 11. Audit a sample

About one item in ten (`audit.rate`) comes to Needs you for a deep look. Read its diff against its brief and
record `ok`, or `hid` with a note. `hid` tightens review for that risk class.

## From the phone

Pushes tell you something waits, with enough to judge whether it's urgent. Answering happens at the machine: the
app and CLI reach the foreman only through its local socket, so Holt has nothing exposed to the network.
