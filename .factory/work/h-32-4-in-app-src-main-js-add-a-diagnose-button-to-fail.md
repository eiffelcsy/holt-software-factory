---
item: H-32
step: 4
agent: deepseek
updated: 2026-12-07T09:25:00.000000Z
---
Done: Step 4: a failed Needs you card shows **Diagnose**, which calls `api('diagnose',{need})`. A stored `payload.diagnosis` renders its cause and explanation and exactly one action for that cause through `act('answer', …)`: step→retry, main_bug/flaky→bug, bookkeeping→reverify, environment→park. Non-diagnosed cards keep Retry, split, take, park, escalate. Added the app test proving the Diagnose call and each cause's exact answer payload, and the flow 7 Diagnose line in `docs/user-flows.md`. Retry fix: owner failed cards are excluded from diagnosis rendering (`!p.owner`), so they keep `Open owner task` (`data-answer="approve"`) and never show a `bug` action; added an app test for that case.
Next: None — final step of H-32.
Open: Could not run `cargo fmt/clippy/test` or the app tests: `holt` is not on PATH and this sandbox restricts bash to `git`/`holt check`; JS and test changes reviewed manually.
