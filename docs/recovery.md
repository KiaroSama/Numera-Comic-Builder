# Recovery

Keep a copy of the project directory, composition input and external originals before changing a damaged project. A publication ZIP restores the composed book. After extraction, compare the `book_sha256` returned by `verify` with the approved `book_digest`. Recovering original source, job history and editorial decisions requires the project backup.

## Interrupted composition

1. Read the last published `book.json` and preserve it. Its page list names the complete book snapshot.
2. Run `numera-comic-builder --project PROJECT verify --book BOOK`. The verifier checks file and pixel hashes, dimensions, paired raster reconstruction, map placement and the complete mask. Inspect the reported page-pointer states.
3. If an interruption moved an individual page pointer ahead of the book, the prior book's revision remains authoritative. Run `numera-comic-builder --project PROJECT resume --manifest COMPOSITION --out BOOK` with the same input. Review the resulting book digest.
4. If verification detects missing or altered immutable content, restore that revision from a trusted backup. To reconstruct from retained inputs, use a new output directory and compare it against the known hashes. Preserve the damaged directory for diagnosis.

A resume can report `needs_review` after successful composition. The review decision belongs to the resulting book digest. Collect a fresh independent review when the contents or fingerprint changed.

For a source-linked book, `needs_coverage` with exit status 4 means the selected book needs a current mapping or coverage report, or the coverage check found unresolved material. Read `coverage_error` and use `next_command` after correcting the mapping or source. Request editorial review only when the build reports coverage ready.

If a prior approval loses its evidence file or the stored bytes are damaged, publication needs a new decision. A reviewer can request changes or supply a fresh independent approval. The original reviewer can also resubmit an exact backup of a recorded approval when the book and its dependencies still match. For a damaged dependency manifest, resubmit the exact receipt from a matching approval. The program recomputes the dependency bytes from current verified inputs before restoring the manifest. Restore a damaged review-history revision from a trusted backup before recording decisions.

## Ambiguous image submission

Run `numera-comic-builder --project PROJECT jobs list` and match the job ID, attempt, request digest, provider and handle to the host's records. After a timeout, check the service for an existing result. Reconcile an actual observation with `jobs reconcile --job ID --observation FILE`. When the original arrives, use `jobs accept --job ID --receipt FILE --original IMAGE`. Preserve the request, observation, receipt and returned bytes together. Retrying before the host resolves an ambiguous outcome can incur a second charge.

A book with a job in `unknown_outcome` or `cancel_requested` pauses new image reservations across its chapters. Other books in the same project directory can continue. Check the outstanding handle and record the provider's confirmed state. A confirmed `running` job still occupies a slot. A confirmed `cancelled` or `failed` job releases its slot, and its attempt remains counted. If the provider finishes an older revision that was already submitted, accept the original with its exact request digest and attempt. The ledger marks a late result as `superseded` and releases its slot. Use the current revision to assemble the page. Jobs already running keep their recorded attempts. Use `jobs list` to distinguish occupied slots from exhausted book, chapter or cost budgets.

## Stale changes, exports and installation

- A stale-write diagnostic means another revision became current. Reload the current source or reference history and reapply the intended change. Keep both revisions for comparison.
- Text edits target the composition manifest. The text commands serialize simultaneous edits in the manifest directory. A rejected first edit leaves its target directory untouched. Correct the region, compose again and verify the new book. Keep the original edition for comparison. Reviewers can inspect an older composition, then recompose its retained input to generate current reader-text evidence.
- For a source-linked book with legacy, missing or stale coverage, inspect the current extraction. Update the retained story mapping and regenerate `book/plans/coverage.json` from the exact `book/plans/story.json`. Match the edited book to that plan, then request a fresh review. Reimporting changed source bytes can reuse span names, so inspect the new readings before mapping them.
- Repair assignments follow one book through recomposition. A different reviewer approves the replacement. An unscoped legacy repair can require an independent decision before current approval.
- If a PDF reports that a region vanished on white paper or at a selected JPEG quality, adjust its ink or outline, or choose a quality that preserves that region. A failed export preserves an existing destination file. With a webtoon safe-cut error, add a full-width gutter or [review a boundary](getting-started.md#split-a-tall-page-for-webtoon-readers) and compose again.
- For portable installation, rerun a modifying installer command against the same destination to trigger journal recovery. The installer checks ownership and hashes before overwriting owned files. Without an existing lock, maintenance first checks the receipt or recovery journal. If someone changed a file after the interruption, preserve both copies and resolve the conflict before retrying. [Portable installation](plugin-compatibility.md)

A SHA-256 digest verifies particular bytes against an expected value. Keep a trusted copy of the expected project or release fingerprints outside the directory being recovered.

## Retitle a book from an older editable ZIP

Keep the extracted packet intact. Change the title in `composition.json` and compose into a new directory. Even when an old book has no embedded composition, the renderer compares each input against its verified page map and restores unchanged editions. A title change needs a new book review. Reformatting the same exported JSON alone preserves the original book index. Omitting null region fields or default effect settings also preserves the original index when the rest of the input agrees. Adding an empty `safe_cuts_y` array or writing a font size of `20.0` as `20` also keeps the original page revisions. Actual dialogue, image or cut changes require a new review. Keep the original archive until both editions verify.

## Recover story text and pictures

For HTML and EPUB, keep the original document and any linked files together. Compare the new reading order with the source before continuing. The static reader skips elements with the `hidden` attribute, ruby pronunciation text in the main narrative, and SVG descriptions and definitions. It does not compute CSS or run scripts. A missing image, a source set without a fallback, or an SVG drawing instance needs a visual check. Package references may still list assets outside the visible narrative.

Reimport the original to carry forward matching reviews. An old region number alone cannot identify a scan. If the importer requests another review, inspect the current image and its neighbors and record the new region ID. If a correction replaced another transcription, check the new text and its span ID before recording a fresh correction. Do not edit an old receipt to point at a new ID.

For standalone HTML, changing one linked image preserves independent reviews of other images whose source evidence still matches. An EPUB has one digest for the whole package. Changing even one image inside it gives the book a new digest. Reimport starts a fresh review of the entire EPUB and rejects receipts for the earlier file.

If a CBZ or EPUB export reports a character forbidden by XML 1.0, find the reported Unicode code point in the book or page title. Correct the source title, compose again and obtain approval for the corrected book. The previous delivery stays in place.

For RTF imports, reimport the retained original into a separate project to compare earlier transcriptions. Check running headers, comments, punctuation and any passage with a Unicode alternative before carrying forward source-linked work.

If you see a long sequence of hexadecimal digits in the story or a missing scan, compare the new extraction with the original page. The importer reads nested RTF picture properties, hexadecimal and counted binary PNG or JPEG data, and Word's paired picture formats. A pair represents one image. The reader uses the supported original first and falls back to the compatibility copy when necessary. It keeps the complete source file and extracts separate image assets only for selected pages. Review the image in its surrounding text before applying a transcription. Compare the page and source range before reusing an older decision.

Recheck selected byte ranges if a UTF-8 file begins with two consecutive byte order marks.
