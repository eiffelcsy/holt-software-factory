---
name: effort-not-time
description: "Size plans and ideas by effort (S/M/L, amount and complexity), never by time — no days, weeks or hours"
metadata:
  node_type: memory
  type: feedback
  originSessionId: 7229617f-a491-4645-a051-80e9fec1320e
  modified: 2026-11-19T01:36:27.083Z
---

Estimates in Otty's docs are effort only: S, M, L (and S–M, M–L) by the amount and complexity of the work, using the scale defined in DEVLOG's "How to use this doc". Never write days, weeks, hours or "a 1-day check" as an estimate in DEVLOG entries, roadmap rows, BRAINSTORM ideas, LAUNCH_READINESS or specs; a sub-step gets its own size instead ("M (corner check first: S)").

**Why:** the user asked on 2026-11-19 to rely only on effort estimates that don't consider time.

**How to apply:** when planning, size by scope and risk, not duration. `src/__tests__/rules/docsDrift.test.ts` fails on time in Size/Effort cells or on "(2 days)"-style estimates. Related: [[docs-pass-every-iteration]].
