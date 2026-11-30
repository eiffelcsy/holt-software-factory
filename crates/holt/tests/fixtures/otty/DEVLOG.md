# Otty — Dev log

The working plan: what's next, how we'll build it, and how to check it works.

**How to use this doc**
- Every piece of work gets an entry here **before** it's built: goal, design, steps, done-when.
- When an entry ships, move a short summary to [CHANGELOG.md](CHANGELOG.md), delete it here, and add its checks to the smoke test below.
- Ideas that aren't planned yet live in [BRAINSTORM.md](BRAINSTORM.md). Promote one by writing an entry here.
- Status: ⏳ next · 🔨 in progress · 🧪 built, needs a Mac test · ⏸ parked.
- **Size is effort, never time.** It measures how much work there is and how hard it is, not how long it takes, so plans and ideas never give days, weeks or hours. One scale, used here, in BRAINSTORM and in LAUNCH_READINESS:
  - **S:** one contained change in one area, following a pattern that already exists; little new design, a handful of tests.
  - **M:** several parts across two or three areas (for example main, IPC and a screen), some new design such as a new channel, query or component, and a normal set of tests and smoke steps.
  - **L:** a new subsystem or a change that reaches many areas: new stored data or a migration, a safety-sensitive surface that needs attack tests, open unknowns to settle first, or many tests and smoke steps.
  - **S–M, M–L:** in between. Split a step out with its own size when one part is much bigger or riskier than the rest ("L (step 1: M)").

## Architecture (current)

```
┌──────────────── main process (Node 24) ────────────────┐
│ index.ts       the lifecycle, nothing else             │
```

## Roadmap

| ID | Item | Status | Depends on | Size |
| D-87 | Long work stays in its chat: work card and strip, questions on the card and from a speech box over the pool, the report as a doc Pebble in the same chat (Spec 14) | 📐 spec | D-63 (done), D-77 (done), D-82 (done) | L |
| D-48 | Agents check their own work: a reusable verify kit (one command, hooks, lint, rules as tests, intent evidence, earned auto-merge) | 🔨 phases 1–2 built; phase 3 near the beta | phase 2 uses D-47's harness | M–L (phase 1: S–M) |
| D-14 | Otty's own snip: a cute paw cursor on a frozen screen and instant crop | ⏸ skipped for now, by choice | — | M |

**Priority (2026-11-24): core first, then the closed beta, then Your features.** The owner moved D-55 down: a person's features need something in Otty to connect to, and BRAINSTORM's own rule is that core features *offer* services and never move onto the host. So the order is:

## D-87 · Long work stays in its chat 📐 spec

**Goal.** A look-up started in a chat lives there: its progress and its questions in that chat, a question asked once from the pool when the user is elsewhere, and the report back in the same chat as a doc Pebble (Spec 14). The Logbook and Home's Needs you stay the index, and open the chat instead of deciding themselves.

**Build (L).**
1. Main: `ActivityItem.sourceChatId` and `asking` (card parts from `cards.ts`); chat events carry their work cards; the report appends to the source chat through `ChatSession` when it still exists, else a report chat as today.
2. Work card and work strip in the chat (`useChat`, `Messages.tsx`), the nested confirm card reusing `ConfirmCard`.
3. Logbook, Home and the pool: Open chat instead of Decide; the pool's needs-you click opens the chat.
4. The `say` view: its window next to the bubble (`showInactive`), `say:show` and `say:decide` in `CHANNELS`, one question at a time, never while paused.
5. Doc Pebbles: `PebbleKind` `doc`, the ` ```doc ` fence in the job prompt, the doc card, the viewer's `doc` scene, PDF export through `draw.ts`, the `doc` glyph.
6. Scenes, smoke specs per path (card, speech box, Open chat; report lands in the same chat), eval case for the doc report.

**Done when.** Spec 14's "Done when".

## D-48 · Agents check their own work 🔨 phases 1–2 built

**Goal.** A coding agent can take a DEVLOG entry to a green PR, and the checks, not the owner, prove three things:
- the code **works**: unit tests, the smoke harness, the eval;
- it's **clean**: lint, no dead code, the house style;

## D-14 · Otty's own snip: a paw cursor and a frozen screen ⏸

**Goal.** Snipping should feel like Otty, not like a system tool, and be faster too. The whole-screen shortcut shipped ahead of this in 0.5.0.

### Done when
- ⌥⇧Space shows Otty's paw on a softly dimmed, frozen screen within a blink. Dragging shows the pinched paw, rounded selection and size pill; releasing adds the snip at once, with no grey macOS box.
- Snipping an open menu keeps the menu in the picture.
- Clicking without dragging snaps that whole display.
- The paw is easy to see on white, black and a photo.
- With two displays, both work.
- Reduced motion turns off the boop.


## Smoke-test checklist

Run on a Mac before every release. Keep it current: each shipped item adds its checks here.

**Automated (D-47).** `npm run smoke` runs every step that has a spec tagged `@step-N` (`tools/smoke/specs/`), and `npm run smoke -- --grep @gate` runs the release gate. A ✋ marks what a person must still check, with the reason; a step can be both. `tools/smoke/__tests__/coverage.test.ts` fails when a step has neither a tag nor a ✋.

1. `npm install && npm run dev`. The otter appears in the bottom-right corner, and Otty appears in the menu bar.
2. First run: onboarding shows. Paste the key → **Test** → the result names the model. With a text-only model it warns that snips won't work.
