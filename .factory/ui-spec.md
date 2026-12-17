# UI Design System & Spec — Holt Desktop App (`app/src/`)

## 1. Visual Direction & Principles
- **Instrument, not dashboard:** Compact, high-signal engineering workspace built on a warm Flexoki dark palette. Visual status (dots, tags, progress rails, clock dials) carries state; copy stays short and direct.
- **Semantic color discipline:**
  - **Blue (`#79accb`)**: active worker / live thinking / focus rings / planner analysis.
  - **Amber (`#e18c52`)**: waits on owner / pending approval / paused state.
  - **Green (`#87a987`)**: verified / ready to try / merged / shipped.
  - **Red (`#d16d6a`)**: failure / destructive action / error strip.
  - **Ink & neutrals**: all structural chrome and prose.
- **Zero external network requests:** Fonts (`Geist`, `GeistMono`) are bundled locally in `app/src/fonts/`; all icons are inline 24×24 stroke SVGs (`stroke-width: 1.5`).
- **Strict XSS escaping:** Every dynamic string from records, diffs, logs, or models MUST pass through `esc()` before template interpolation.

## 2. Design Tokens (`app/src/styles.css`)

| Token | Hex | Role |
| --- | --- | --- |
| `--base` | `#1c1b1a` | Primary page canvas |
| `--panel` | `#242322` | Elevated panels, cards, inspector |
| `--lift` | `#2a2928` | Hover fill, subtle icon wells |
| `--rule` | `#343331` | 1px panel borders and hairline dividers |
| `--line` | `#484640` | Secondary button borders and form inputs |
| `--muted` | `#918e87` | Eyebrows, timestamps, metadata labels |
| `--quiet` | `#aaa69c` | Secondary body prose |
| `--ink` | `#dedbd0` | Primary text and primary button fill |
| `--blue` | `#79accb` | Running state, focus-visible ring, live pulse |
| `--amber` | `#e18c52` | Owner attention, pending counts, paused badge |
| `--green` | `#87a987` | Passed checks, ready/shipped badges |
| `--red` | `#d16d6a` | Failed runs, danger buttons, error strip |

### Typography & Spacing
- **UI Sans:** `Geist, -apple-system, sans-serif` — body `13.5px` (`line-height: 1.65`), `h1` `30px` (`420` weight, `-1px` tracking), `h2` `17px` (`500`), `h3` `13px` (`550`).
- **Monospace:** `GeistMono, monospace` (`--mono`) — IDs, branch names, token counts, timestamps, `.eyebrow` (`10px`, uppercase, `0.11em` tracking).
- **Serif accent:** `Georgia, serif` italic for editorial emphasis in page headings.
- **Radii:** `6px` for `.panel`, `4px` for buttons and chips, `3px` for `.tag` and `.k` keycaps, `50%` for `.dot` and `.avatar`. No drop shadows or neon gradients.
- **Spacing scale:** 4px/8px base; panel padding `24px` (`.pad`), panel head `18px 22px`, stack gap `18px`, inline gap `7px–10px`.

## 3. Application Shell & Views (`app/src/index.html`, `app/src/main.js`)
- **Layout:** Two-column grid (`210px` fixed `.sidebar` + `minmax(0, 1fr)` `.shell`), responsive collapse on narrow viewports with mobile drawer toggle.
- **Topbar (`54px` sticky, `data-tauri-drag-region`):** Project breadcrumb, status tag (`LOCAL`/`LIVE`/`PAUSED`), current branch + git controls, refresh, help guide, and primary **New idea** button.
- **Navigation groups (`VIEW_ORDER`):**
  1. **Workspace:** `Factory` (live feature thread, pipeline rail, collapsible inspector, composer), `Next` (Needs you queue, proposed ideas, active prep runs, recent activity), `Runs` (5-column pipeline board: Scheduling, Planning, Building, Review, Shipped).
  2. **Project:** `Direction` (brief editor, structured blueprint & roadmap, UI spec swatches, project/global memory), `Workflow` (profile, recipe, review/merge guardrails, workflow system prompt).
  3. **Resources:** `Usage` (per-model SVG clock dials, connected allowances, stacked token chart, stage breakdown, first-pass scoreboard), `Models` (brain/muscle picker, CLI & API connections, accounts), `Routing` (per-stage route editor, model performance scoreboard, live routing log).
- **Bottom drawer (`#terminal-drawer`):** Live run thinking feed, managed terminal commands, and local dev server controls.
- **Modal (`<dialog id="modal">`):** Feature full-page view, run log viewer, hunk/line-comment diff review modal, Settings modal, New idea / Add project modals.

## 4. Component Contracts & States
- **Buttons:** Min height `32px` (`28px` for `.small`), `1px` active press translate, `2px solid var(--blue)` `focus-visible` outline (`3px` offset), `opacity: 0.45` when disabled.
- **Decision cards (`.decision`):** Stacked inside `.panel` with hairline bottom dividers; eyebrow + icon, `h2` title, concise body, structured evidence/options block (`background: #1e1d1b`, `border: 1px solid var(--rule)`), and bottom `.actions` row with one clear `.primary` CTA.
- **State preservation:** Collapsible `<details>` elements carry `data-details-key` and scrollable regions carry `data-scroll-key` so periodic `refresh()` polls never reset user scroll or open/closed state.
- **Accessibility & motion:** `aria-selected` on tabs, `role="switch"` + `aria-checked` on toggles, `role="alert"` on `#error`, `role="status"` on `#toast`, and `prefers-reduced-motion` disables pulse animations.