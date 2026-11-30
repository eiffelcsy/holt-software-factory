# Rules and what checks them

Every bullet in `CLAUDE.md`, in order, and what fails when it's broken (D-48). The first cell is the bullet's opening words: `src/__tests__/rules/coverage.test.ts` fails when a bullet has no row here, or a row no bullet. A rule nothing can check says **prose only**, with the reason. Test names are in "quotes" (the coverage test checks they exist); a rule's own words are in *italics*.

Where the checks live:
- **rule test**: `src/__tests__/rules/<file>`, static checks that read the source.
- **test**: an existing unit test, by file and test name.
- **lint**: `.oxlintrc.json`, run by `npm run lint`.
- **smoke**: the smoke harness, `tools/smoke/`.

| Rule | Enforced by |
| --- | --- |
| Target is macOS | Prose only: it says where things run, not something code can get wrong. CI runs on macOS. |
| The tool loop is src/main/loop | Test `allowedTools.test.ts` "refuses a tool the model calls without being offered it…" and "turns Claude's own search off unless search is allowed"; `anthropic.test.ts` "only searches when asked…". Rule test `boundaries.test.ts` (no electron in `loop.ts` or `runner.ts`). |
| Chats are saved as | Rule test `migrations.test.ts` (released migrations match committed hashes). Test `sqliteStore.test.ts` "writes a turn incrementally…", "never writes pictures to disk", "moves a database from the first release forward…"; `search.contract.ts`, run by `sqliteStore.test.ts`. |
| Attachments | Rule tests `preload.test.ts` (ids and names only) and `boundaries.test.ts` (`pdfjs-dist` and `mammoth` by `import()` only, as runtime dependencies; `maskSecrets` in the worker). Test `code.test.ts` (files) "hides well-known key shapes anywhere"; `trust.test.ts` "takes out key shapes but leaves NAME=value as the user wrote it". Test `hiddenLines.test.ts` (hinted lines never reach otty.db or a request, D-40). |
