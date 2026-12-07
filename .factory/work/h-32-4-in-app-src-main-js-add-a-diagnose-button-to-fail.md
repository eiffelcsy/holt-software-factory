---
item: H-32
step: 4
agent: deepseek
updated: 2026-12-07T09:54:11.414172Z
---
Done: Rebased onto main c394a3d, resolving conflicts in `app/src/main.js` and `app/tests/main.test.mjs` by keeping both intents: the H-34/2 `Resume` label for stopped runs and the H-32.4 Diagnose flow. Step 4: a failed Needs you card shows **Diagnose**, which calls `api('diagnose',{need})`. A stored `payload.diagnosis` renders its cause and explanation and its one cause action through `act('answer', …)`: step→retry, main_bug/flaky→bug, bookkeeping→reverify, environment→park. Review fixes: diagnosed cards now keep Retry with note, Split, Take ownership and (unless the cause is park) Park, so retry, split, park and take stay usable; the generic primary button is dropped only when a cause action exists; Diagnose only appears for build cards (`step>0`), matching the API guard; Retry review and Escalate are no longer hidden by a diagnosis. Owner failed cards still show `Open owner task` and never a `bug` action. API `retry_note` now prefers the owner's typed note and falls back to a step diagnosis explanation, so Retry with note and Escalate keep their text; added a foreman test for owner-note precedence. App tests assert each cause shows exactly one non-note action while Retry with note, Split, Take and Park remain, plus a step-0 no-Diagnose test. Flow 7 Diagnose line in `docs/user-flows.md`.
Next: None — final step of H-32.
Open: Could not run `holt check standard`, `cargo fmt/clippy/test` or the app tests: `holt` is not on PATH (and no built binary is in the tree), and this sandbox restricts bash to `git`/`holt check`; conflicts and JS/test changes reviewed manually.
