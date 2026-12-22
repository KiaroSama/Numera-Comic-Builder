# Requirements and acceptance evidence

Numera Comic Builder began as a new Rust project. It has no earlier executable, migrated source functions, or pre-existing website. This register describes the implementation and the proof still needed. “Implemented” identifies a source path. A passing run requires a separate report for the revision, platform, host, and inputs under test. [Verification](verification.md)

## Product requirements

| ID | Implementation and scope |
| --- | --- |
| R01 | The first-party runtime is a Rust CLI. It has project commands, file logging and portable installation. Windows and Linux x64/arm64 execution require results from the respective runners. |
| R02 | Thirteen package formats point to one runtime and shared skills. Native loader coverage varies by host. [Compatibility](plugin-compatibility.md) |
| R03 | The intake library reads PDFs, common document formats, images and ordered image collections. Image-only narrative needs a transcription or a review disposition. [Source adapters](https://github.com/KiaroSama/Numera-Comic-Builder/tree/2.2/rust/builder-io/src) |
| R04 | Unicode input, language and reading-order flags, and English publication settings are implemented. Persian and Japanese semantic and visual review depend on the reader or host. |
| R05 | The planner supports a variable-length book, audits selected source span IDs, and prepares whole-page or per-panel image jobs from the layout. Correct characterization, event coverage and a faithful translation require editorial review. |
| R06 | The importer retains embedded illustrations and the reference registry accepts supplied images by role. The editor identifies each subject and records the source and story period for each reference. Every depicted character needs an approved six-view color, monochrome and sketch set for the applicable appearance state before the panel or containing page starts. |
| R07 | Cast continuity requires a reviewed model sheet for each character and applicable costume/state, plus explicit links from panel jobs to approved sheet revisions. The reviewer checks identity, age, clothing and asymmetry across views and all three renditions. Automatic visual likeness and full cross-chapter conflict detection remain open. |
| R08 | The generation ledger accepts real host artifacts and supports an explicit local service. The two primary provider routes have request adapters. Account access and actual model identity need provider evidence. |
| R09 | Project settings support manga, western comic, manhwa, manhua and webtoon. Monochrome is the default art instruction. The renderer preserves its source pixels. |
| R10 | The compositor shapes editable English dialogue, captions, signs and SFX. On-art lettering can use a homography, bend, outline and occlusion mask. The host supplies an English adaptation and text-free art. |
| R11 | Clean and lettered PNG editions share one original and revision. Both include the same empty balloon shells. The verifier reconstructs the editions and their detachable ink mask. |
| R12 | JSON maps record regions, reading order, font identity, glyph placement, transformed ink support and optional occlusion. CSV and Markdown supply human-readable views. [Project format](project-format.md) |
| R13 | The asset store preserves generation originals by hash. Composition starts from PNG working art and retains 8- or 16-bit samples. Foreign-format originals must be retained alongside any working conversion. |
| R14 | PDF has low, medium, high, lossless and MAX modes. MAX writes uncompressed color and separate alpha samples. Lossless uses Flate and preserves sample precision. [PDF writer](https://github.com/KiaroSama/Numera-Comic-Builder/blob/2.2/rust/builder-export/src/pdf.rs) |
| R15 | The native exporters write PNG collections, PDF, CBZ, fixed-layout EPUB, webtoon slices and editable ZIPs. Webtoon output requires a safe horizontal cut when a page exceeds the slice limit. |
| R16 | Humanizer and writing guidance are packaged with the host skills. Meaning, voice, names and numbers still need comparison with the locked adaptation. [Skills](../skills/) |
| R17 | Durable image jobs, attempt limits, explicit reconciliation, revision-bound reviews and bounded repair rounds are implemented. Some dependency invalidation and authenticated reviewer independence remain open. |
| R18 | An optional GPU path checks paired rasters and masks. The CPU handles composition and export. Hardware, speed and driver coverage need measured evidence. |
| R19 | The upstream register records ten named projects, inspected revisions, licenses and adopted ideas. Hosted research methods and research-model checkpoints have different implementation and availability levels. [Upstream register](upstream-provenance.md) |
| R20 | The lockfile, asset hashes, source and review receipts, and archive readback provide provenance. Reproducibility across machines, release attestations and any live service claims require dated evidence. |

## Acceptance assertions

| ID | Check owner and remaining evidence |
| --- | --- |
| A01 | `builder-io/tests/intake.rs` covers extraction and ordering. Mixed and scanned narrative that still needs review stays visible in the source index. Complex page layouts need visual comparison. |
| A02 | The index marks uncertain text order and scan regions. An OCR receipt identifies its source digest and affected region. Persian source order and Japanese vertical text need review against real pages. |
| A03 | `builder-core::audit` checks selected span IDs. The host job ledger enforces configured limits. Budget accounting alone cannot demonstrate that every important event survived adaptation. |
| A04 | The host writing workflow calls for locked names, figures, meaning and region IDs. There is no automatic semantic-equivalence test for a Humanizer edit. |
| A05 | `reference add` persists role, lock and validity window. The cast workflow also requires a source comparison, approved state and six visible views in each of the three version-matched renditions. A full cross-chapter precedence and visual continuity test remains open. |
| A06 | Native page preflight counts required images, splits a page into panel requests when its union exceeds proven capacity, and blocks an individual panel that still exceeds the route limit. The built-in host ceiling is five. Actual forwarding beyond the host requires a receipt. [Workflow](getting-started.md) |
| A07 | The persisted submission intent and unknown-outcome state support reconciliation before a retry. The exchange tests own interrupted or ambiguous job status. |
| A08 | The store and host verify asset hashes. Composition copies art bytes and exporters read the selected revision. Test non-PNG provider originals independently of working PNGs. |
| A09 | The verifier reconstructs both pages and the rasterized coverage mask. Rehashed but false masks are a regression case in `builder-delivery/tests/roundtrip.rs`. |
| A10 | Delivery re-shapes actual glyph IDs and replays mapped transforms, outlines and occlusion. Editorial review still checks lettering legibility and any lettering baked into the supplied art. |
| A11 | `text set` and `text import` edit the composition manifest. Re-composing reuses the supplied artwork. Editable bundle readback exercises the recomposition path. |
| A12 | The PDF exporter separates color and alpha, writes unfiltered MAX samples and Flate-encodes lossless samples. Native readback cases live in `builder-export/tests/publishing.rs`. |
| A13 | Lossy PDF presets resize and encode delivery copies. The export receipt records the chosen preset and output; verify individual page dimensions and JPEG parameters when auditing a particular edition. |
| A14 | PDF uses a file writer, checked PDF offsets and a temporary output. Peak memory still depends on a decoded page. Large-volume benchmarks, cancellation timing and disk-full injection require dedicated runs. |
| A15 | Native export tests own CBZ/EPUB order and entries. Delivery verifies webtoon image/JSON pairs and adjusts coordinates and effect origins for each slice. Independent reading-app coverage remains open. |
| A16 | Review evidence binds to an exact book and dependency digest. Unresolved repair ownership follows the book into a replacement revision. Reviewer identity is declared locally. |
| A17 | The store compares expected revisions and composition publishes a final book index. Interrupted pointer diagnostics have a regression case. Final approval rechecks the current coverage and the supported editable supplements. |
| A18 | The device checker reports backend, compares paired sample changes and handles forced-GPU failure. Hardware equivalence needs a run on a named device. |
| A19 | The installer checks the package allowlist and 17 descriptors (16 JSON and one YAML). Project installs support 13 client names and must preserve local edits. Native validation is documented separately for each host. [Plugin compatibility](plugin-compatibility.md) |
| A20 | CLI logging records operational events. Regression cases exercise signed-URL, credential and input redaction on the CLI and MCP boundaries. Keep operational logs private. |
| A21 | Installer tests cover portable ownership and transaction recovery. Real Windows Unicode paths, a locked executable and relocation need platform-specific evidence. |
| A22 | Artifact acceptance records original bytes, provenance class, route and hashes. A named model claim requires its real service evidence. A fixture or manual import cannot establish that claim. |

## Re-audit regression map

| Finding | Expected behavior and regression |
| --- | --- |
| RA-01 | Final source-linked publication needs typed current source, reading and plan coverage, checked against the composed page links. See `builder-delivery/tests/publication.rs` and the CLI workflow fixture. |
| RA-02 | A changed supported editable supplement invalidates approval. Export checks the bytes it actually writes. See the publication and MCP protocol fixtures. |
| RA-03 | Changing the book cannot remove an active repair worker from the independent review check. See the publication lineage test. |
| RA-04 | Image-only Word and RTF input exposes an image-bound OCR review region. See `builder-io/tests/document_review.rs`. |
| RA-05 | Prepared requests and payloads honor the current locked identity, applicable story position and operator exception. See `builder-host/tests/identity_authority.rs`. |
| RA-06 | Nested text boxes retain their own paragraphs and expose uncertain placement for review. See the document review fixtures. |
| RA-07 | EPUB ruby base and annotations retain distinct evidence and a reviewable reading. See the document review fixtures. |
| RA-08 | Whole-page and panel candidates are checked against typed route limits before selection. See `builder-host/tests/story_geometry.rs`. |
| RA-09 | Active SFX has visible glyph ink after transform and masking. See `builder-delivery/tests/reader_text_contract.rs`. |
| RA-10 | Final delivery requires current exact-text script evidence and editorial approval. See the reader-text fixture. |
| RA-11 | A false device comparison preserves its JSON and returns exit 5. Explicit unavailable hardware returns exit 3. See `numera-comic-builder-cli/tests/runtime_contracts.rs`. |
| RA-12 | CLI, MCP, and provider error paths sanitize diagnostics. Project events keep a 1 MiB active log and up to three rotated archives. See the runtime, protocol and diagnostics fixtures. |

These tests use synthetic source and art. See the final commit's workflow for the exact build and test results. Actual provider accounts, hardware execution, whole novel faithfulness and reader judgment require separate evidence.

## Follow-up regression map

| Finding | Expected behavior and regression |
| --- | --- |
| D4-01 | Typed text and scanned reading have separate evidence. `mixed_source_publication.rs` exercises OCR, rereading, coverage and PDF export for mixed Word and RTF. |
| D4-02 | Each active glyph layer changes at least one visible final sample. `reader_text_contract.rs` checks matching ink, multiple regions, outline, alpha and preserved approvals. |
| D4-03 | A combined prompt exceeding 64,000 UTF-8 bytes can fall back to independently valid panels. A page that requires one original or a panel that exceeds its limit still fails. |
| D4-04 | Character registration and generation share one machine-ID policy. Explicit registry migration keeps locked asset evidence and earlier revisions. |
| D4-05 | `verify` returns 5 for inconsistent book content, 6 for file I/O and 2 for invalid invocation. A valid book or intentionally pending inspection can return 0. |

The source and history tests also cover stable reading order, independent reviewed scans, exact attempt settlement, immutable approval recovery, simultaneous manifest editing, approved archive bytes and portable maintenance without taking ownership of an invalid destination.

## Character sheet acceptance

The production requirement extends R06, R07, A05 and A06. Before rendering any story panel, every character depicted in it needs an approved, model-generated turnaround for the applicable outfit and physical state. For a whole-page request, check the combined cast across its panels. The reviewer inspects the actual image. It must show the face from the front, three-quarter and profile angles and the whole body from the front, side and back. The full-body views must show the same outfit and character proportions from each angle. All three renditions must have the same native dimensions, orientation and view placement. A reviewed sketch is an actual supplied or host-produced image. [Review criteria](architecture.md#character-turnarounds-and-panel-approval)

Use the book’s process notes to preserve the following evidence.

- Each cast/state ID and revision, source page or official reference URL, rights basis and story period. Record the search for an authorized period-accurate color reference, the outcome, and any conflict with a locked assignment or a confirmed source illustration.
- The untouched authoritative image, its SHA-256 and the color, monochrome and sketch variant records, each with its own file digest, source relationship and origin. When monochrome is the sole authority, record the host job that made the color companion and identify inferred hues. For a supplied sketch, retain independent source and rights evidence.
- The six view regions, review date, distinct reviewer, decision and visual observations for all three renditions on that exact revision. Keep the defect and replacement for each rejected draft. A prior single-rendition approval requires a new complete revision before it can support a fresh story request.
- The actual approval timestamp for each relevant sheet, the actual start time of each panel or whole-page render, and that render’s bindings to the approved states and digests. Identify any pre-approval panel drafts as rejected in the production record.
- Any source angle or costume detail that remained unseen in the references, plus the decision the reviewer made on the generated interpretation.

A practical run supplies private, book-specific sheet images, their native receipts and actual review notes. Claims about a published color edition or an authoritative hue need independent evidence from the work. The host gate is responsible for verifying declared job bindings and image digests. Visual identity, a complete roster and the accuracy of the reviewer’s finding require inspection of the material for that book.

## Supplement scope

The supplement includes three independent numbered lists. The product list takes precedence over its generic rewrite and completion templates. Repository state and release operations have separate evidence.

| Product item | Disposition |
| --- | --- |
| 1–2 | R02, R03, R06 and R09 cover multiple graphic formats, 13 host formats, source intake and references. |
| 3–4 | The repository is Numera-Comic-Builder and the first-party runtime is Rust. |
| 5–6 | R08 and R19 identify upstream methods, model adapters and optional local generation. A configured route needs an actual producing host. |
| 7–8 | R04 and R16 cover multilingual intake, English publication and Humanizer. |
| 9 | R09–R15 cover monochrome defaults, English SFX, paired editions, coordinates, PNG and PDF quality. |
| 10–11 | The two earlier comic projects are credited architectural references. Generic instructions below apply where the new project has the necessary baseline or release event. |
| 12–13 | The root ignore file excludes local state and build output. The project declares GPL-3.0-or-later. [License](../LICENSE) |
| 14–15 | The upstream register accounts for named sources. This document maps the numbered requirements. |
| 16 | The requested initial release is unsigned. Publication evidence consists of the actual tag, downloadable target archives and checksums. Practical use needs its own run report. |
| 17 | Any account-only bot or organization setting that remains unavailable belongs in the delivery report with an actionable operator command where the service exposes one. |

| Generic rewrite item | Applicability |
| --- | --- |
| 1–3 | New Rust tests cover the new implementation. There is no former test count to preserve. The requested CI build matrix is Windows and Linux, x64 and arm64. |
| 4–5 | Upstream inspection is dated. README badges, topics and live repository settings each need their own inspection. |
| 6–9 | There were no legacy branches, website, worker or partial Rust port to migrate or clean up. Repository documentation applies to this new runtime. |
| 10–12 | PR and merge handling follow the actual publication instruction. Verify checks against the final commit. Clarify unresolved product decisions with the owner. |
| 13–15 | Use dated source research, record findings from available review services, and reuse maintained Rust dependencies. A configured external bot may still lack a completed run. |
| 16–18 | Parallel work and the pinned Rust toolchain apply. No source-language function inventory exists for a new implementation. |

| Generic completion item | Applicability |
| --- | --- |
| 1–3 | There was no rewrite branch or former local application to replace. The explicit unsigned initial release request determines this release's signing policy. |
| 4–6 | Inspect public metadata and actual feature evidence. Permission to publish does not establish a completed release. |
| 7–9 | Check any resulting branches and final-commit CI after publication. Hooks, clarification and specification records belong to the development process. |
| 10–12 | Historical cleanup requires a verified incident. The release matrix targets Windows and Linux 64-bit. Resolve material uncertainties with the owner. |
| 13–15 | Record research revisions, actual bot outcomes and the locked Rust dependencies. |
| 16–18 | An existing approved logo and old installation were conditional prerequisites. The project records its selected Rust version in the toolchain file. |
| 19–21 | There was no existing worker, legacy cache or source-language port. A later port needs its own migration inventory and equivalence checks. |
| 22–24 | English editorial guidance applies. Telegram-specific rules and before/after legacy benchmarks have no applicable component. Real-book, host and hardware tests need independently identifiable runs. |
| 25–27 | Check dynamic tag badges against the public repository. A future signed release requires a protected signing workflow. Legacy function-parity checks require an actual source-language predecessor. |
