---
description: Review the composed variants, reading order and source coverage.
---

Review the composed variants, reading order and source coverage. Attach the revision to each finding. Follow the canonical `numera-comic-builder` skill. Substitute the actual book paths, identifiers and text.

For an imported source, put the ordered story mapping at `BOOK/book/plans/story.json` (or under the actual composed output directory). Audit it and save the report as `plans/coverage.json` before asking for an editorial receipt. Resolve pending regions and unmapped source text first. A source-free book skips these two files. A build or resume with incomplete coverage exits 4.

```text
bin/numera-comic-builder --project BOOK --json plan --manifest BOOK/book/plans/story.json > BOOK/book/plans/coverage.json
bin/numera-comic-builder --project BOOK review
```

For a custom composed directory, pass `--book BOOK/proof` to review and use `BOOK/proof/plans/` for the two files. Copy the fresh review digests only once coverage is ready.

For any translated text, before drafting or reviewing, open `skills/numera-comic-builder/references/voice/index.md` from the package root. Follow its mandatory writing and translation workflow, load all four packaged writing skills and compare the final wording with its source.
