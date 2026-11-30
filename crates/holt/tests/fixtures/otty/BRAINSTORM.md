# Otty — Feature brainstorm

A living list of ideas, so every iteration can ask: *what would make Otty more of a smart, friendly on-screen pet that helps with anything?*

## The vision, in one breath

> A small otter that lives on your screen, notices what you're looking at, and helps with whatever it is (explaining, fixing, writing, remembering, doing), and makes things with you that you keep: pages, decks, sheets and the little cards it gathers. In plain words and in your language, on your Mac first and later wherever you are, without ever making you feel stupid or watched.

Three pillars. An idea should push at least one of them without hurting the others:

1. **Alive**: it feels like a pet in a place of its own, not a window. The cove it lives in, its water-like motion and its painted art are part of the product, not a skin on a chat app.
2. **Aware**: it understands what's on screen and what you're trying to do.
3. **Able**: it can actually help you get the thing done, safely, and what it makes are **things you keep** (Pebbles, in the Pouch), not scrollback.

**Not a chat clone (2026-11-20).** A chat window with a cute avatar is what every assistant ships, and Otty loses that fight on model quality alone. Otty wins on what a chat app doesn't have: a living place (the cove), objects you can hold and keep (Pebbles and the Pouch), a pet that grows with you, and trust you can inspect. Later, the same objects become what people and their otters share (Raft). Each new screen asks: does this look and feel like Otty's place, or like a chat log?

Under all three: **trust**. Non-technical users first, privacy by default, confirm cards before anything with side effects. Trust is also Otty's ceiling, so it gets real engineering of its own: see [Trust: the ceiling](#trust-the-ceiling).

The **relationship** comes first. One otter that grows with you, knows you and tells you the truth is what a generic agent can't copy.

The long-run direction, from something you ask to something that looks after things for you, is in [AUTONOMY.md](AUTONOMY.md). Check big features against its checklist.

## How to use this doc
## Alive: pet and personality

| Idea | Impact | Effort | Status |
| --- | --- | --- | --- |
| Feature-teaching collection: first snip, first file, first translation each earn a keepsake, so rewards teach what Otty can do | H | M | considering, part of Otty's den; keepsakes need painted art (re-sized 2026-11-20) |
| Moods: sleeps after ~10 min idle (Zzz), wakes on hover, startled when grabbed, wiggles when dropped, cheers on success, head-tilt on errors. Must stay inside the idle budget (NFR-3): smooth endless animation is what cost 1.6% | H | S–M | shipped (D-38) |
| Speech-bubble micro-replies from the otter itself ("Copied!", "Reminder set for 5pm") instead of opening a window | M | S | considering, Look after me needs it to speak |
| Feed Otty: drop files on the otter and a new chat opens in the Otty window with them attached; the munch comes with painted frames | H | S–M | shipped (D-37) |

## Aware: understanding the screen and intent

| Idea | Impact | Effort | Status |
| --- | --- | --- | --- |
| Intent classifier for no-prompt captures (fix error, summarize, …) with a clarify card | M | L | → D-1 (re-scored 2026-11-20: a scaffold better models shrink) |
| Local OCR (Apple Vision) for snips: classifier input and text for non-vision models | H | M | → D-1 (part) |
| Full computer-use actions (click / type for the user) | H | L | parked: the guided overlay gets most of the value without Otty acting |

## Parked / rejected (with reasons)

- **Open the panel without trying ⌘C when nothing is highlighted.** *Rejected:* Otty can only find out whether something is highlighted by trying to copy it, and showing the panel first would take focus and lose the selection. If the wait feels slow, shorten the clipboard poll instead (it currently waits up to about 420 ms).
- **Continuous screen watching through a cloud model.** *Rejected:* it would send passwords, banking, medical details and other people's messages to a third party all day, for very little gain over a hotkey, and it goes against "without ever making you feel watched". Cost isn't the blocker: a text capture every 30 seconds is roughly $3–5 a month at today's reported prices. Revisit only if a capable model can run entirely on the Mac, and then still opt-in with a visible indicator.
- **Authority that grows as it's handed down (agents widening agents).** *Rejected* (narrowed again 2026-11-16). Agents starting agents isn't rejected: a run may delegate to sub-runs, and they may delegate again, as **sub-runs, where models plan and code sets the bounds** (Runtime). A smarter model should make better plans. What's rejected is anything that lets power grow on the way down, because prompt injection gets better as models do:
  - **A child getting a tool, grant or budget its parent lacks.** That is privilege escalation. A `delegate` request is a tool call that code checks, and it can only narrow.

## Concept notes

Longer sketches for big ideas, so the thinking isn't lost. Not plans: a sketch moves to DEVLOG when the idea is promoted.

### "Show me how": guided overlay instead of computer use

**Idea.** For "how do I…" questions, Otty doesn't just write steps; it *shows* them on the real screen, like a tutorial video played over your own apps.
- A ghost cursor (an otter paw, clearly not your pointer) glides to the next button and pulses there.

## Ideas from research: what people want and pay for (2026-11-29)

**What the research says.** Facts about the market change fast and most sources are vendor blogs or estimates, so every number here is **verify**.
- **Gmail read-only** stays last and dangerous, but it's where bills and appointments live; plan its policy before the paid launch, not after.
| Idea | Impact | Effort | Status |
| --- | --- | --- | --- |
| **Tiny first step** (Able): "I can't start the essay" or a Canvas assignment becomes three to seven small steps, the first under five minutes, with **Start the first one** putting it on Otty's calendar now. Steps are a ` ```steps `-style card the user edits; nothing is scheduled without the tap. Goblin Tools' best-loved trick, inside the companion | H | S–M | idea; uses `plan_event` and step cards |
| **Work beside me** (Alive): a body-doubling session. "Sit with me for 25 minutes" and Otty paddles in the pool beside the work, quiet, with a soft check-in at the end ("How did it go?") whose answer goes in Today. Local only, no model call during, and macOS Focus on if the user wants | H | S–M | idea; the paddling loop exists (D-82); measure its idle cost for long sessions |
