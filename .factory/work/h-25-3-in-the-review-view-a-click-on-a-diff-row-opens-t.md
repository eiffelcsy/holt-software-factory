---
item: H-25
step: 3
agent: deepseek
updated: 2026-12-05T21:13:23+08:00
---
Done: Diff rows in Review yourself open `ask()` and store `state.reviewComments` keyed by path:line; comments render inline and can be removed. Added the disabled-until-commented **Request changes** button posting `request_changes` with the formatted note and shown diff, plus CSS and the app test `Review yourself collects line comments and sends them as request_changes`. Updated `docs/user-flows.md` flow 7 and Review recovery. Committed as 27a446c.
Next: Run the app tests and `holt check quick` where the toolchain is available.
Open: `holt` is not on PATH in this sandbox, so checks could not be run here.
