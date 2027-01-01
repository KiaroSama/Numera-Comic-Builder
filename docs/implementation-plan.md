# Implementation plan

The 16 tasks below retain the deliverables, dependencies, test intentions and acceptance criteria from the 29 November 2026 design. An unchecked box identifies an original acceptance item. Current results and evidence appear in the [requirements register](requirements.md), [verification guide](verification.md) and [compatibility matrix](compatibility.md). Prospective module names and test invocations refer to the design. Current build and user commands appear in the [README](../README.md).

Read the [current decisions](specification.md#current-decisions) before applying the baseline. In particular, the Windows/Linux matrix, the available host generator, the per-request reference limit, three matching cast renditions and a native run after CI take precedence over historical examples. The [acceptance assertions](specification-contracts.md#202-critical-acceptance-tests) distinguish source inspection, fixture results and live evidence.

## 23. Implementation Plan

Each task produces a checkable deliverable. The owning tests below are focused acceptance or integration tests, not a requirement to reproduce every internal function in a test. Implement one task, run its checks, review the result, and commit a coherent change before proceeding. Parallelize tasks only when their interfaces and dependency contexts are ready. These tasks preserve the R01–R20 requirements and A01–A22 acceptance assertions defined earlier in this specification.

Wire each stage's working CLI handler as that stage lands: Task 2 owns `init`/store inspection, Task 3 `import`, Task 5 planning entrypoints, Task 6 reference commands, Task 7 job exchange, Tasks 8–10 composition/text verification, and Tasks 11–12 export. Place handlers under `rust/numera-comic-builder-cli/src/commands/` and exercise them from the owning integration tests. Task 13 can then validate actual commands and host discovery. Task 14 runs its short model sequences through those explicit stage commands or an integration harness; Task 15 adds the complete automatic scheduler, cross-stage recovery and book-level orchestration. Do not require Task 15's unbuilt scheduler to pass earlier tasks, and do not present unfinished orchestration as an end-to-end host smoke test.

### Task 1: Establish the workspace, constraints, and logging

**Files:** `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `.cargo/config.toml`, `LICENSE`, `rust/numera-comic-builder-cli/src/main.rs`, `rust/numera-comic-builder-cli/src/logging.rs`, `xtask/Cargo.toml`, `xtask/src/main.rs`, `docs/upstream-provenance.md`.

**Consumes:** This specification and the pinned template repositories. **Produces:** A buildable Rust workspace, CLI identity/version, common logging initialization, and verified dependency policy.

- [ ] Inspect existing local repository content and applicable instructions; preserve unrelated work. Verify the template pins and extract only applicable conventions.
- [ ] Select one actual supported Rust toolchain/edition and audit candidate crate features for the default pure Rust runtime boundary. Record mandatory platform dependencies separately from optional external inference services.
- [ ] Create the workspace and `numera-comic-builder --version`, with error handling and structured logs using the required four serialized levels.
- [ ] Define the `xtask` package and the Cargo alias in `.cargo/config.toml`: under `[alias]`, set `xtask = "run --package xtask --"`. Subsequent `cargo xtask ...` commands must resolve from a clean checkout.
- [ ] Add `rust/numera-comic-builder-cli/tests/logging_contract.rs`: INFO/WARNING/ERROR/DEBUG entries include RFC 3339 timestamps and meaningful messages; seeded credential and signed-URL values never appear in default or debug output. This owns A20.
- [ ] Run `cargo test -p numera-comic-builder-cli --test logging_contract` and `cargo check --workspace --locked`; expect success and no unapproved required runtime-language dependency. Verify `cargo xtask --help` resolves the alias.
- [ ] Record the toolchain/dependency decisions and commit the workspace foundation.

### Task 2: Versioned IR, schemas, and transactional project store

**Files:** `rust/builder-ir/src/{ids,source,story,page,text,host,review,export}.rs`, `rust/builder-store/src/{assets,journal,transaction,migration}.rs`, `schemas/`, `tests/fixtures/project/`.

**Consumes:** Task 1's workspace and logging. **Produces:** The shared Section 22 types; `ProjectStore::open`, `put_asset`, `begin_page_revision`, `commit_page_revision`, and `recover` operations with typed results.

- [ ] Define schema-version, ID, hash, coordinate, pixel-format, and revision semantics, including file/pixel hash separation. Reject nonfinite coordinates, impossible dimensions, invalid sample lengths, and arithmetic overflow.
- [ ] Add `rust/builder-store/tests/transaction_recovery.rs` and `rust/builder-ir/tests/schema_roundtrip.rs` for crash injection, relocatable paths, old/new schema versions, and rejection of a mixed page/map transaction.
- [ ] Implement immutable assets, writer locks, journal recovery, validated page commit, and migration backups. Keep the original provider file distinct from normalized working and final master artifacts.
- [ ] Generate schemas through `cargo xtask schemas` and validate every example against them; require semantic checks for impossible bounds/dimensions and mismatched page IDs.
- [ ] Run `cargo test -p builder-store --test transaction_recovery` and `cargo test -p builder-ir --test schema_roundtrip`; expect complete old-or-new revisions and explicit invalid-input failures. This establishes part of A17.
- [ ] Commit the storage and IR contract before dependent workers implement consumers.

### Task 3: Structured sources and original illustration extraction

**Files:** `rust/builder-io/src/import/{pdf,epub,images,archive,text,html,docx,fb2,rtf}.rs`, `rust/builder-io/src/source_order.rs`, `rust/builder-io/tests/import_fidelity.rs`.

**Consumes:** `InputAsset`, `SourceImporter`, source IR, and `ProjectStore`. **Produces:** `ExtractionBundle` with source spans, chapter order, raw assets, candidate illustration occurrences, and OCR-required regions.

- [ ] Create minimal rights-cleared fixtures for every mandatory format and pathological ordering/encoding cases. Include a mixed searchable/scanned PDF rather than testing only separate all-text and all-image documents.
- [ ] Add assertions for EPUB spine order, PDF text/image deduplication, footnotes, multi-page TIFF, Unicode Windows paths, malformed XML/archive limits, and source illustration original-byte retention. This owns A01 and part of A08/A21.
- [ ] Implement format sniffing and adapters; reject unsupported formats with specific capability messages instead of passing empty extraction as success. Distinguish encrypted, unsupported, corrupt, and genuinely empty input.
- [ ] Extract illustrations with occurrence locators/crop provenance; preserve originals and orientation transforms. Do not assign characters automatically when identity is ambiguous.
- [ ] Run `cargo test -p builder-io --test import_fidelity`; verify expected source order, content, and asset hashes for each mandatory fixture.
- [ ] Commit the input matrix and document precisely which optional formats remain unsupported.

### Task 4: OCR, multilingual evidence, and English normalization boundary

**Files:** `rust/builder-host/src/{ocr,language_jobs}.rs`, `rust/builder-io/src/ocr_merge.rs`, `rust/builder-host/tests/multilingual_intake.rs`, `skills/numera-comic-builder/references/source-intake.md`.

**Consumes:** Task 3 extraction/OCR regions and host capability IR. **Produces:** Evidence-linked OCR/translation requests and validated extraction revisions.

- [ ] Add Persian RTL, Japanese vertical/ruby, and mixed-script fixtures with known reading order and ambiguous text. Include rotated scans and repeated headers to exercise geometry and narrative filtering.
- [ ] Implement OCR capability negotiation, raw transcription versus normalized text, uncertainty spans, source-region mapping, and duplicate suppression.
- [ ] Reject a Latin-only or unknown OCR capability for the Persian/Japanese fixture; preserve the source and return `blocked_capability` until a suitable response is supplied.
- [ ] Ensure uncertain names, numbers, and events cannot receive approved scene status without a reviewed resolution; preserve original evidence when an English interpretation changes.
- [ ] Run `cargo test -p builder-host --test multilingual_intake`; expected behavior includes both successful supplied evidence and explicit blocked/unresolved cases. This owns A02.
- [ ] Commit the intake guide and provider-neutral OCR exchange without adding a mandatory foreign-language runtime.

### Task 5: Faithful adaptation, bibles, coverage, and voice review

**Files:** `rust/builder-core/src/{story,coverage,glossary}.rs`, `rust/builder-host/src/planning_jobs.rs`, `rust/builder-review/src/fidelity.rs`, `skills/numera-comic-builder/references/voice/`, `rust/builder-core/tests/faithful_adaptation.rs`.

**Consumes:** Verified source spans, extraction revisions, and language jobs. **Produces:** `StoryBible`, `ScenePlan`, `CoverageLedger`, English text proposals, and meaning-preserving review receipts.

- [ ] Define beat/source mappings and adaptation-only staging records, with no arbitrary page-count ceiling. Keep summary/index records separate from the detailed source used for adaptation.
- [ ] Bundle and pin Humanizer and the voice index with licenses; implement host-visible/direct-file guidance and record actual guide revisions in review evidence.
- [ ] Add a source fixture containing an internal monologue, a numeric clue, a delayed reveal, and an apparent contradiction. Require every proposition to remain represented or explicitly unresolved.
- [ ] Add tests that budget limits pause instead of abridging; humanizing cannot change locked names/numbers/IDs; edited wording invalidates fidelity/fit receipts. This owns A03/A04.
- [ ] Implement structured planning exchanges, validation, coverage reports, and bilingual review assignments. A complete set of source links alone must not be presented as proof of semantic fidelity.
- [ ] Run `cargo test -p builder-core --test faithful_adaptation`; require explicit gaps when a candidate omits the monologue or reveals a fact too early, then commit.

### Task 6: References, timeline state, and expressive storyboard planning

**Files:** `rust/builder-core/src/{references,timeline,layout,shots}.rs`, `rust/builder-core/tests/reference_continuity.rs`, `rust/builder-core/tests/layout_presets.rs`, `config/presets/`.

**Consumes:** Story bibles, source illustration assets, user reference mappings, and coverage ledger. **Produces:** Locked `ReferenceBinding`, character/location/prop state revisions, and `PagePlan`/`PanelPlan` across all presets.

- [ ] Implement reference precedence, crop provenance, role assignments, timeline-aware state, and explicit conflict findings. User-locked identity references must not be silently replaced by generated sheets.
- [ ] Add a two-character/future-costume fixture and verify that identity and costume do not swap or leak backward in the timeline. This owns A05.
- [ ] Implement variable page/panel counts, LTR/RTL/vertical order, balloon reserve geometry, shot variation, splash/inset/nonrectangular cases, and webtoon safe boundaries.
- [ ] Detect required-reference capacity violations before rendering; exercise the explicit composite/split/alternate-route decision path and blocked outcome. This owns A06 with Task 7.
- [ ] Run `cargo test -p builder-core --test reference_continuity` and `cargo test -p builder-core --test layout_presets`; verify coverage survives replanning and no silent page cap exists.
- [ ] Commit the bibles/layout contract and reference-derived feature notes.

### Task 7: Host generation exchange and safe resumption

**Files:** `rust/builder-host/src/{capabilities,jobs,submission,reconcile,ingest}.rs`, `rust/builder-host/tests/submission_recovery.rs`, `rust/builder-host/tests/result_validation.rs`.

**Consumes:** Accepted plans, reference bindings, capability snapshots, and project journal. **Produces:** `ImageBackend` implementations/exchange driver, persisted attempts, and quarantined or accepted original artifacts.

- [ ] Implement tri-state capability evidence and separate canonical/route model identity for both priority models. Keep planning/OCR capabilities distinct from image-generation capabilities.
- [ ] Persist submission intent and immutable request bindings before external action; implement status reconciliation and bounded retries. Record unknown prices as unknown, never zero.
- [ ] Inject a timeout after remote success; assert that resume retrieves/reconciles the same attempt without an unrecorded second submission. This owns A07.
- [ ] Add result tests for missing references, wrong page revision, returned thumbnail, changed size, corrupted image, unknown metadata, and a valid original artifact. Complete A06/A08.
- [ ] Implement budget accounting, explicit cancellation state, and manual-import provenance. Do not silently substitute another model or omit a character when a route fails.
- [ ] Run `cargo test -p builder-host --test submission_recovery` and `cargo test -p builder-host --test result_validation`; commit only after stale/invalid results are quarantined reliably.

### Task 8: Text-free page composition and GPU path

**Files:** `rust/builder-render/src/{canvas,layers,balloons,compositor,png}.rs`, `rust/builder-gpu/src/{device,compose,masks}.rs`, `rust/builder-render/tests/native_composition.rs`, `rust/builder-gpu/tests/parity.rs`.

**Consumes:** Accepted original artwork, actual canvas dimensions, page plans, and immutable assets. **Produces:** `PageCompositor`, accepted `art.png`, empty-shell clean page, and deterministic layer metadata.

- [ ] Implement actual-size adoption/reflow and explicit placement transforms; reject hidden resizing in strict native-preservation mode.
- [ ] Add native pixel/bit-depth/orientation fixtures, irregular panels, blank shells, and a colored-result monochrome-policy case. Keep the original bytes unchanged through every accepted transformation.
- [ ] Implement CPU composition and bounded tiled processing before introducing GPU acceleration. Define straight-alpha sample handling and preserve untouched samples, including nonzero RGB under fully transparent pixels.
- [ ] Keep 16-bit masters out of an RGBA8-only drawing-buffer round trip. Render glyph/shape coverage separately and composite into the original 16-bit sample representation with a defined deterministic algorithm. Do not use `.to_rgb8()` or equivalent truncation in a preservation path.
- [ ] Add GPU selection/reporting and useful kernels; compare final pixels to the CPU reference and restrict non-exact kernels to previews. Hardware GPU, software adapters, and CPU fallback must be distinguished. This owns A18.
- [ ] Run `cargo test -p builder-render --test native_composition` and available `cargo test -p builder-gpu --test parity`; record unavailable hardware honestly rather than treating a skip as GPU verification.
- [ ] Commit accepted art/clean-page composition and measured backend behavior.

### Task 9: English lettering, SFX, precise maps, and text-only editing

**Files:** `rust/builder-render/src/{fonts,lettering,sfx,text_map}.rs`, `rust/builder-render/tests/lettering_geometry.rs`, `rust/builder-render/tests/text_edit.rs`, `assets/fonts/`, `rust/numera-comic-builder-cli/src/commands/text.rs`.

**Consumes:** Clean artwork/shells, accepted English script, font assets, and actual page geometry. **Produces:** Shaped lettering, SFX/masks, `PageTextMap`, lettered page, and Markdown/CSV text sheets.

- [ ] Implement licensed bundled fonts, glyph shaping, line breaks, interior-path fit, legibility limits, and deterministic fallback behavior. Resolve font assets by immutable digest, not just family name.
- [ ] Implement on-art text as detachable groups with outline/shadow, affine/perspective/path transforms, clipping, and occlusion metadata. Keep linguistic SFX distinct from nonlinguistic motion or impact effects.
- [ ] Add exact geometry tests for a rotated SFX behind a character, a nonrectangular balloon, a multiline caption, background signage, and a wordless page. Verify final line breaks and glyph support on the accepted pixel grid. This owns A10.
- [ ] Implement `text set` and `text import` with semantic/English validation, revision creation, receipt invalidation, and no generation call for unchanged artwork. This owns A11 and completes A04.
- [ ] Run `cargo test -p builder-render --test lettering_geometry` and `cargo test -p builder-render --test text_edit`; compare map coordinates to actual raster support, not planned rectangles alone.
- [ ] Commit lettering/maps with documented coordinate conventions and editable examples.

### Task 10: Atomic paired outputs and verification reports

**Files:** `rust/builder-review/src/{pixel_pair,text_presence,map_binding}.rs`, `rust/builder-store/src/page_commit.rs`, `rust/builder-review/tests/paired_pages.rs`.

**Consumes:** Art/clean/lettered assets, complete glyph masks, and text maps. **Produces:** Verified `ComposedPage` revisions committed as one transaction.

- [ ] Implement the exact difference-mask invariant and clean re-render equality check; reject whole-page placeholder masks. Include anti-aliased edges, shadows, outlines, glows, and warped glyph support in genuine text masks.
- [ ] Add cases with a changed nontext pixel, missing SFX removal, mismatched resolution, stale text map, and cropped shadow support. Each must fail specifically.
- [ ] Add a text-leakage gate for accidental generated glyphs, with OCR/detection evidence plus visual review. Keep reviewed false positives distinct from confirmed lettering; do not claim an OCR pass mathematically proves the absence of all text.
- [ ] Bind map hashes and receipts to actual encoded/pixel revisions and validate empty/wordless text maps.
- [ ] Compose and publish the two page PNGs plus text files atomically; verify recovery cannot mix editions from different revisions.
- [ ] Run `cargo test -p builder-review --test paired_pages`; require all A09/A10 binding invariants and transaction checks to pass.
- [ ] Commit paired output verification and a small inspectable sample bundle.

### Task 11: Streaming PDF and quality presets

**Files:** `rust/builder-export/src/pdf/{writer,objects,xref,image,color,verify}.rs`, `rust/builder-export/src/profile.rs`, `rust/builder-export/tests/pdf_preservation.rs`, `rust/builder-export/tests/pdf_resources.rs`.

**Consumes:** Immutable accepted page list, PNG masters, and `ExportProfile`. **Produces:** Paired PDF exports, sample/structure readback, and `ExportManifest`.

- [ ] Add RGB/Gray, 8/16-bit, alpha, ICC, odd-sized, and differently sized page fixtures with known samples. Include nonzero color under zero alpha, partially transparent edges, and 16-bit gradients that would reveal accidental truncation or byte swapping.
- [ ] Implement bounded raw image writing, explicit color/alpha handling, checked 64-bit offsets/lengths, page transforms, and atomic output. Stream through a bounded buffer rather than collecting a full book in an in-memory PDF builder.
- [ ] Use an uncompressed cross-reference stream with a 64-bit offset field, such as `/W [1 8 2]`; include its own object entry and correct `startxref`. Disable object streams in MAX. Test the serializer and independent reader against offsets beyond classic decimal-table limits.
- [ ] Preserve straight color samples; store alpha in a separate uncompressed `/DeviceGray` soft mask without an inappropriate `/Matte`. Serialize 16-bit samples in big-endian order. Preserve matching ICC interpretation without gamma-correcting alpha or converting frozen master samples.
- [ ] Implement the five presets with exact resolved parameters; MAX omits compression filters on image, mask, ICC, content, and xref streams. Optional original-PNG attachments preserve their encoded bytes and are distinct from page image samples.
- [ ] Parse the exported PDF through an independent reading path and assert exact MAX/lossless samples plus original master immutability. Check widths, heights, bit depths, component counts, alpha, profiles, and physical placement. This owns A12/A13.
- [ ] Add a counting/offset sink and large-offset fixtures to verify 64-bit handling without requiring huge CI files; measure memory across repeated pages and inject disk-full/cancellation. This owns A14. Run a real large export as a separate release/performance gate before advertising measured large-file limits.
- [ ] Run `cargo test -p builder-export --test pdf_preservation` and `cargo test -p builder-export --test pdf_resources`; commit with evidence, including any unsupported profile/color-space case.

### Task 12: CBZ, fixed-layout EPUB, webtoon, and editable bundles

**Files:** `rust/builder-export/src/{cbz,epub,webtoon,bundle}.rs`, `rust/builder-export/tests/comic_roundtrip.rs`, `docs/project-format.md`.

**Consumes:** Ordered accepted page revisions/maps and export profiles. **Produces:** Both editions in mandatory non-PDF formats, editable bundle, and verification manifests.

- [ ] Implement archive byte preservation, ZIP64, stable presentation filenames, actual reading order, and `ComicInfo.xml` where applicable. Keep stable page IDs independent from exported sequence filenames.
- [ ] Implement fixed-layout EPUB package/spine/navigation and per-page viewports with correct English/reading-direction metadata. Put the `mimetype` entry first and store it uncompressed; declare `rendition:layout` as `pre-paginated` and use valid local resource references.
- [ ] Implement bounded webtoon segment exports and coordinate transforms; a slice through text/balloons must replan or fail explicitly. Preserve the association between a segment and its logical page/sequence coordinates.
- [ ] Implement relocatable editable bundles with checksums and deliberate source inclusion policy; exclude secrets/caches and record omitted originals rather than hiding dangling dependencies.
- [ ] Run `cargo test -p builder-export --test comic_roundtrip`; require image hashes, order, paths, maps, and a text-only edit after bundle import to survive. This owns A15.
- [ ] Commit format documentation and a readback report, without claiming unsupported CBR/CB7 exports.

### Task 13: Shared skills, plugin formats and host commands

**Files:** `skills/`, `commands/`, `config/plugin.json`, [host descriptors and marketplaces](specification.md#161-packaging-families), `install/skill-files.txt`, `rust/builder-install/`, `rust/numera-comic-builder-cli/` and [client setup guides](plugin-compatibility.md).

**Consumes:** Working CLI contracts and references. **Produces:** Thirteen plugin formats, five standalone skills for building, storyboarding, cast research, cast renditions and lettering, eight command shortcuts and one Rust CLI with optional MCP service.

- [ ] Use one package metadata source. Keep each descriptor consistent with the host schema and point every format to the same skills.
- [ ] Write the six-stage/eight-role workflow, honest capability discovery, direct-file guide fallback, review, recovery, and export instructions.
- [ ] Use the CLI for host commands. Keep the wrappers free of duplicated policy and Python or Node runtime dependencies.
- [ ] For A19, exercise `verify-plugins --source .` against all 17 descriptors and marketplace files (16 JSON and one YAML). Check packaged resources, versions and access to the nested Humanizer guide.
- [ ] Exercise `install-skills` for each project destination. Check preview, complete copies, identical repeat runs, conflicts, local edits and linked paths. Verify the command leaves account settings and MCP registration alone.
- [ ] Test discovery in available clients. Record client names, versions and observations separately from static validation. For the optional stdio MCP server, verify that logs never contaminate protocol stdout.
- [ ] Commit the plugin packages and compatibility matrix.

### Task 14: Real model adapters, local services, and quality evaluation

**Files:** `rust/builder-host/src/adapters/`, `config/adapters/`, `examples/model-smoke/`, `docs/compatibility.md`, `docs/performance.md`, `docs/upstream-provenance.md`.

**Consumes:** Stable host exchange, composition, and review pipeline. **Produces:** Verified primary routes, optional local adapters/recipes, capability matrices, and actual sequence evaluation.

- [ ] Complete the Gemini 3.1 Flash Image and Sunburst 2.6 host/direct route contracts, using documented image endpoints and original artifact retrieval. Keep image transports separate from structured story planning.
- [ ] Implement one working generic external local-service path and explicit workflow adapters/recipes for compatible research backends; mark every unsupported/unverified limit honestly. Keep weight licenses distinct from code licenses and preserve workflow/model revision evidence.
- [ ] Run deterministic transport contract tests with secrets/network disabled by default. Do not record a fixture replay as a real provider execution.
- [ ] Where authorized credentials/tools are available, run a short rights-cleared sequence through each primary route, including two characters, on-art English SFX composition, a costume change, and one targeted repair.
- [ ] Record actual request/result/artifact hashes, model/route, reference forwarding, dimensions, quality findings, budget, and failures. Complete A22; never promote mock-only evidence to live verification.
- [ ] Evaluate GPU/local runtime behavior separately from cloud generation and commit measured evidence plus the feature-adoption matrix.

### Task 15: Full pipeline, independent review, resume, and dependency invalidation

**Files:** `rust/builder-core/src/{pipeline,dependencies,assignments,budgets}.rs`, `rust/builder-review/src/receipts.rs`, `rust/numera-comic-builder-cli/src/commands/{build,resume,review,repair}.rs`, `rust/numera-comic-builder-cli/tests/book_workflow.rs`.

**Consumes:** All implemented stages and artifacts. **Produces:** A complete source-to-book workflow with truthful status, bounded repair, single-writer integration, and resumability.

- [ ] Implement the six stages/eight roles, independent versus sequential evidence labels, resource caps, and coordinator-owned commits. Only actual separate-agent review can carry an `independent_agent` label.
- [ ] Add a single-agent repair case: its own sequential review remains provisional, completion stays `needs_review`, and a distinct artifact-bound reviewer receipt is required to clear the repair. Verify that a marked draft can still be exported and that missing reviewer capability is reported explicitly.
- [ ] Add interrupted/submitted/late-worker/budget-exhausted scenarios; verify resume never silently abridges, duplicates a paid attempt, or accepts stale work.
- [ ] Change a source fact, reference, costume-state boundary, or text region and assert exactly the affected plans/pages/reviews/exports become stale. Complete A16/A17 and coverage checks.
- [ ] Run a multi-chapter fixture with every mandatory artifact, a wordless page, a repaired page, and a chapter-boundary continuity check. Every retained narrative span must remain accounted for at completion.
- [ ] Run `cargo test -p numera-comic-builder-cli --test book_workflow`; require truthful pending/blocked/complete exit semantics and all completion conditions.
- [ ] Commit the end-to-end pipeline and one verified complete sample with clearly labeled synthetic versus live artifacts.

### Task 16: Portable installs, CI, release evidence, and final handoff

**Files:** `rust/builder-install/`, `xtask/src/{release,package,verify}.rs`, `.github/workflows/`, `README.md`, required `docs/` files, and release manifests/notices.

**Consumes:** Working pipeline, packages, tests, and compatibility evidence. **Produces:** Reproducible portable release archives, checksums, notices, install/update/rollback, and accurate user documentation.

- [ ] Implement scoped install/update/uninstall with dry-run manifests, staging, modified-file protection, rollback, and configuration preservation.
- [ ] Test paths containing spaces/Unicode, read-only destinations, interrupted update, project relocation, Windows Server headless operation, and uninstall preserving unrelated files. This owns A21.
- [ ] Implement CI quality, schema, package, license, and output-readback gates; use actual platform runners for claimed platforms. Validate only declared feature combinations rather than enabling mutually incompatible optional backends blindly.
- [ ] Run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, and `cargo xtask verify-release`; document explicitly optional hardware/live suites separately.
- [ ] Confirm every R01–R20 requirement links to implemented behavior and evidence, and every A01–A22 assertion has an owning check. Remove unsupported marketing claims and resolve blocking findings.
- [ ] Produce final build/install instructions, evidence index, known limitations, example outputs, and release artifacts. Report what was actually built and tested, which live checks remain unavailable, and exactly how to run the project.

## 24. Coding Agent's Final Delivery Checklist

- [ ] The repository builds from a clean checkout with the pinned Rust toolchain and documented platform prerequisites.
- [ ] First-party product logic and installation tooling are Rust; no required hidden Python/Node/image-engine runtime exists.
- [ ] All 13 formats use supported fields and share five authoring and four writing skills and one Rust executable. Check that a client lists all nine skills independently and that a project copy preserves every reference.
- [ ] Mandatory source formats preserve originals, order, language evidence, and illustration references.
- [ ] Full adaptation retains the source coverage ledger; no fixed page cap or budget path silently abridges.
- [ ] English-only text includes balloons, captions, signs, and on-art SFX; Humanizer preserves source meaning and locked terms.
- [ ] References/state remain consistent across panels and chapters, with explicit conflicts and revisions.
- [ ] Both primary models have implemented, documented routes; local routes have honest capability/evidence labels.
- [ ] Every accepted page has matching clean/lettered PNGs and exact page-specific JSON/Markdown/CSV text maps.
- [ ] The clean version has empty balloons and no linguistic SFX/text, while preserving nonlinguistic artwork effects.
- [ ] Original bytes, native master samples, and bit depth survive composition/export according to documented intentional transforms.
- [ ] MAX PDF has raw uncompressed page image samples and verified sample equality; all presets leave masters untouched.
- [ ] CBZ, fixed-layout EPUB, webtoon, and editable bundle exports pass ordering/resource readback tests.
- [ ] Review receipts are artifact-bound; repairs re-enter review; stale/late work cannot overwrite current pages.
- [ ] Interrupted builds/export/install recover correctly; unknown generation outcomes reconcile before resubmission.
- [ ] GPU preference, CPU fallback, logs, credential redaction, paths with spaces, and portable installs are tested.
- [ ] Every named reference has a concrete adopted feature, source/license record, and corresponding module/test.
- [ ] The final report distinguishes implemented, offline-verified, live-verified, failing, and unsupported capabilities.

Do not stop at a plan, empty crates, generated manifests, a mock screenshot, or placeholder provider functions when executing this specification. Deliver a usable vertical pipeline and continue through the required tasks. If an external capability blocks a live check, finish all independent work, preserve the pending job/evidence, and report the precise remaining dependency without claiming that the blocked check passed.
