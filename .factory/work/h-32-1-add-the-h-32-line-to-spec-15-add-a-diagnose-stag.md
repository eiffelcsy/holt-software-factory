---
item: H-32
step: 1
agent: deepseek
updated: 2026-12-05T00:30:00.000000Z
---
Done: Added the one-line H-32 entry to SPEC §15. Added a read-only `diagnose` stage to `foreman/stage.rs`: it is in the `enqueue` list, has `schema` `{"cause":"step","explanation":"...","action":"..."}`, and a `validate` arm that parses a `Diagnosis` with a `Cause` enum and a non-empty explanation and action. Its result is written to the failed need's payload as `diagnosis` and no records are committed. Added the `diagnose {need}` API method with guards (open failed need, failed build run, none queued) that builds the request from the report, run events, `main...branch` diff, step work log and main, then enqueues through `enqueue_owner`. Unit tests: `foreman::stage::schema_tests::diagnose_accepts_every_typed_cause`, `diagnose_rejects_an_unknown_cause_or_shape`, `diagnose_rejects_an_empty_explanation`. Resolved the rebase conflict with main by keeping both the H-32 and H-33 §15 entries. Verified after rebase: `holt check quick` green and `holt check standard` green (70 rust lib tests incl. the three new ones, all integration and native bridge tests).
Next: Foreman verifies and merges step 1; step 2 maps each cause to its action.
Open: None.
