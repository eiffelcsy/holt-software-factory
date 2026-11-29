# Holt UI — design

The design for `holt ui` (SPEC §13, roadmap H-10). Build from this file; `holt-ui/` is the exact reference.

- `holt-ui/*.dc.html`: one file per screen, exported from a claude.ai design canvas. Plain HTML + a small JS class
  per file; they need the canvas runtime (`support.js`) to render, so read them as source, don't open them.
  `{{ name }}` is a template hole filled by `renderVals()` in the same file; `<sc-for>` / `<sc-if>` are loop / if;
  `<dc-import name="Nav">` mounts `Nav.dc.html`.
- `holt-ui/canvas.json`: frame sizes and order only.
- All data in the files is sample data. The engine animations are a time-lapse; real steps take minutes to hours.

## Principles

1. **Instrument, not dashboard.** Visuals carry the state; text is IDs, values and short labels.
2. **Colour means one thing.** Amber = waits on the owner. Blue = an agent is running. Everything else is ink.
3. **Shape is role.** Diamond = gate (owner decides). Circle = agent stage. Square = stage run by code.
4. **Records, not cards** for lists: one framed surface, hairline rows. Cards only on the kanban.
5. **Mono is identity.** IDs, sizes, values, trailers, paths in Geist Mono; prose in Geist; magnitudes in Geist 300.
6. **Learnable.** Every data-heavy screen has a `?` key popover, closed by default.

## Tokens — Flexoki dark (Steph Ango, MIT)

| Token | Hex | Use | Contrast on base |
| --- | --- | --- | --- |
| base | `#1C1B1A` | page ground, with a 48px grid at 3.5% ink | — |
| frame | `#242322` | panels, popovers | — |
| raised | `#2A2928` / `#2E2D2B` | hover, selected | — |
| rule | `#343331` | dividers, frame borders | — |
| line | `#403E3C` | secondary borders, tracks | — |
| tick | `#6F6E69` | corner ticks, dim marks | decorative |
| muted | `#878580` | labels | 4.7:1 |
| quiet | `#9F9D96` | secondary text | 6.3:1 |
| ink | `#CECDC3` | text, primary button | 10.6:1 |
| amber | `#DA702C` | waits on you | 5.2:1 |
| blue | `#66A0C8` | running, focus ring | 6.2:1 |

Type: Geist 300/400/500/600, Geist Mono 400/500 (Google Fonts). Body 14–15, title 26–44 at 300–500,
label 10.5 mono uppercase +0.09em (rare). No radius except circles. No shadows, gradients or glow.

## Components

- **Frame** (`.fr`): 1px `rule` border on `frame`, 8px corner ticks top-left and bottom-right in `tick`;
  ticks light up on hover where the frame is interactive.
- **Buttons**: primary = ink fill, base text; secondary = transparent, `line` border; press moves 1px;
  focus = 1.5px blue outline, 2px offset. Targets ≥ 32px desktop, ≥ 44px phone.
- **Status circle**: idea dotted ring → considering ring → planned ¼ → building ½ (blue) → built ¾ → shipped full
  (dim) → parked dashed.
- **Nav** (`Nav.dc.html`): numbered list, count per screen (amber for Bridge, blue for Runs), foreman state and
  pause at the foot.
- **Guide** (`Guide.dc.html`): a key of glyph + term + meaning, or numbered steps; opened by the `?` in each header.
- **Live mark**: blue dot with a slow expanding ring; gates breathe amber. All motion stops under
  `prefers-reduced-motion` (canvases redraw at 1 fps).

## Screens

| File | Screen | Reads | Interaction |
| --- | --- | --- | --- |
| `Main` | Bridge: live engine, 4 instruments, Needs you queue, door-2 trailers | runs, queue, items, usage, health, git trailers | answer door, review plans, release, pause |
| `Board` | Impact × effort map, detail card, kanban by status | `items/` | select, unblocked filter |
| `Item` | Lifecycle rail, steps, done_when + evidence, trailers, brief, work log | one item, `work/`, git | edit, park |
| `Now` | Runs: live token trace, cap ring, CI squares; merge queue; next | runs, PRs/CI | stop run |
| `Usage` | 24 h dial per pool, week bar, api cap; annotated example dial | usage ledger, pools config | — |
| `Health` | Tokens-by-stage ring; strip chart per §10 metric with its limit | metrics | hover shows action |
| `Direction` | Vision, now, never; pillar radar of open items | `direction.md`, items | edit, commit via foreman |
| `Phone` | Mini engine + one-way door answered in place | queue | approve |
| `Foundations` | Tokens and rules above | — | — |

## Live engine (`Main`, mini in `Phone`)

The factory's state machine (SPEC §5) drawn on a `<canvas>`: stages on one line, a retry arc verify → build,
a door branch build ↔ you, dotted owner links to the Plan and Release gates, and a learn arc release → research.
Work items are squares moving along edges; agent stages show one progress ring per step. Hover a node for
its contents; a strip under the canvas lists the last four events. It reacts to the page: an approved door sends
the item back to build, a submitted review releases approved plans, a release empties the gate, pause freezes it.
In the real UI it is driven by foreman state changes (SPEC §7.1 `change()`), not by the demo sim.
