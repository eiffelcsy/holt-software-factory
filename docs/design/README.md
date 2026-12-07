---
kind: reference
paths: [app/**]
---
# Holt UI — design

The design for `holt ui` (SPEC §13, roadmap H-10). Build from this file; `holt-ui/` is the exact reference.

**Source of truth:** the Claude Design artifact <https://claude.ai/artifact/AbLVKgxJAetpreq6piFLWc> (view it there).
Edit the design there, then copy its `project/*` files over `holt-ui/` and update this README to match.
`holt-ui/` is a read-only mirror; last synced 2026-12-01 (byte-identical to artifact version `1796127693-ea0a`).

- `holt-ui/*.dc.html`: one file per screen, exported from a claude.ai design canvas. Plain HTML + a small JS class
  per file; they need the canvas runtime (`support.js`, not in the repo) to render, so opened locally they show
  raw `{{ }}` holes and no layout. Read them as source; view the design in the artifact.
  `{{ name }}` is a template hole filled by `renderVals()` in the same file; `<sc-for>` / `<sc-if>` are loop / if;
  `<dc-import name="Nav">` mounts `Nav.dc.html`.
- `holt-ui/canvas.json`: frame sizes and order only.
- All data in the files is sample data. The engine animations are a time-lapse; real steps take minutes to hours.

## Principles

1. **Instrument, not dashboard.** Visuals carry the state; text is IDs, values and short labels.
2. **Colour means one thing.** Amber = waits on the owner. Blue = a worker is running. Everything else is ink.
3. **Shape is role.** Diamond = gate (owner decides). Circle = worker stage. Square = stage run by code.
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

Type: Geist 300/400/500/600, Geist Mono 400/500 (bundled in the app; the canvas loads them from Google Fonts). Body 14–15, title 26–44 at 300–500,
label 10.5 mono uppercase +0.09em (rare). No radius except circles. No shadows, gradients or glow.

## Components

- **Frame** (`.fr`): 1px `rule` border on `frame`, 8px corner ticks top-left and bottom-right in `tick`;
  ticks light up on hover where the frame is interactive.
- **Buttons**: primary = ink fill, base text; secondary = transparent, `line` border; press moves 1px;
  focus = 1.5px blue outline, 2px offset. Targets ≥ 28px.
- **Status circle**: idea dotted ring → considering ring → planned ¼ → building ½ (blue) → built ¾ → shipped full
  (dim) → parked dashed.
- **Nav** (`Nav.dc.html`): numbered list, count per screen (amber for Next, blue for Runs), foreman state and
  pause at the foot. The app shows six entries and folds Health, Usage, Models and Settings under **More**.
- **Guide** (`Guide.dc.html`): a key of glyph + term + meaning, or numbered steps; opened by the `?` in each header.
- **Live mark**: blue dot with a slow expanding ring; gates breathe amber. All motion stops under
  `prefers-reduced-motion` (canvases redraw at 1 fps).

## Native (Tauri, macOS first)

- **Window:** overlay title bar (`titleBarStyle: Overlay`, hidden title). The OS draws the traffic lights in the
  38px strip at the top of the nav (the grey dots are placeholders); each screen's header sits on the same line and
  carries `data-tauri-drag-region`. Default 1280×800, minimum 960×640; the layouts wrap down to that.
- **Keys:** ⌘1–⌘9 switch views (shown in the nav), ⌘N new idea, ⌘⇧N add project, ⌘, Settings, ⌘O open from the menu
  bar, ⌘P pause. The same items sit in the native app menu.
- **Menu bar:** a template (monochrome) glyph; the amber diamond and count appear only when something waits.
  The popover closes on blur; picking a row opens the window on that item.
- **Notifications** are the OS's: title, body, click target only. They are read-only, like phone push; answers
  happen in the window.
- **Feel:** arrow cursor on controls, not a pointer; no text selection on chrome, only on content; no hover-only
  meaning, since menus and the popover also take keys.
- **Fonts** ship with the app; the UI makes no network requests of its own.

## Screens

| File | Screen | Reads | Interaction |
| --- | --- | --- | --- |
| `Main` | Bridge in the design; **Next** in the app (SPEC §13): live engine, stopped banner, Needs you, Up next, in progress, since last visit, Ask. The app drops the instruments, decisions and recent work here | runs, queue, items, usage, health, git trailers | answer irreversible changes, review plans, release, pause |
| `Board` | Impact × effort map, detail card, kanban by status | `items/` | select, unblocked filter |
| `Item` | Lifecycle rail, steps, done_when + evidence, trailers, report, work log | one item, `work/`, git | edit, park |
| `Now` | Runs: live token trace, cap ring, CI squares; merge queue; decision trailers | runs, PRs/CI | stop run |
| `Usage` | 24 h dial per account, week bar, api cap; annotated example dial | usage log, accounts config | — |
| `Health` | Tokens-by-stage ring; strip chart per §10 metric with its limit | metrics | hover shows action |
| `Direction` | Vision, now, never; pillar radar of open items | `direction.md`, items | edit, commit via foreman |
| `Docs` | `docs/` grouped by kind (reference · review · research), stale ones amber; the open doc's kind, paths and markdown source | `docs/*.md` headers, merge history, nested `AGENTS.md` links | pick a doc, edit kind / paths / text, save (committed to `main` at once), discard, new doc |
| `MenuBar` | Menu-bar item (glyph, amber diamond, count) and its popover: mini engine, what waits on you, account bars with reserve, pause; the native notification's content | queue, runs, usage | open an item in the window, pause / resume |
| `Setup` | Welcome on first launch: foreman, models, add project. Settings later: foreman, workers and autonomy, runners and detected serial ports, projects. Accounts with the owner-hours strip live in Models | foreman status, agent CLIs, `~/.holt/config.yaml` | start foreman, sign in (opens the CLI's login), add device, write config (only once the foreman runs) |
| `AddProject` | One step open at a time, done steps fold to a summary: folder → config → direction → check → share | `holt init` detection, check results, shares | edit detected values (hollow mark = guessed), merge `local`/`pr`, run check until green, set share |
| `Foundations` | Tokens and rules above | — | — |

## Live engine (`Main`, mini in `MenuBar`)

The factory's state machine (SPEC §5) drawn on a `<canvas>`: stages on one line, a retry arc verify → build,
an irreversible-change branch build ↔ you, dotted owner links to the Plan and Release gates, and a learn arc release → research.
Work items are squares moving along edges; worker stages show one progress ring per step. Hover a node for
its contents; a strip under the canvas lists the last four events. It reacts to the page: an approved irreversible change sends
the item back to build, a submitted review releases approved plans, a release empties the gate, pause freezes it.
In the real UI it is driven by foreman state changes (SPEC §7.1 `change()`), not by the demo sim.
