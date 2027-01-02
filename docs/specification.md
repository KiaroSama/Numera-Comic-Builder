# Numera Comic Builder specification

The design baseline was prepared on 29 November 2026. It defines what Builder must deliver and how to evaluate it. The [requirements register](requirements.md) records which parts have code, which require a host or reviewer, and which still need evidence. To run the current program, use [Build a book](getting-started.md).

## Current decisions

| Area | Decision in force |
| --- | --- |
| Identity and distribution | The product is Numera Comic Builder and its executable is `numera-comic-builder`. The current release workflow targets Windows and Linux, each on x64 and arm64. Platform support and release publication have distinct evidence. [Distribution](release.md) |
| Client integration | Publish one set of five authoring and four writing skills in 13 formats. Clients can also load complete project skill folders. Keep native installation and discovery evidence separate from schema validation. [Host setup](plugin-compatibility.md) |
| Repository and practical acceptance | Complete and verify the native product on the exact source revision first. Exercise the finished binary through its public entry points. Keep real sources, rendered artwork and the book's review records private unless the owner authorizes publication. |
| Generation | Use the image-generation tool actually available to the host. Record its reported identity and the returned original. Named model adapters in the baseline describe compatible request formats. A built-in host request can use up to five distinct reference images. Split a larger page by panel or declare the missing capacity. |
| Character references | Accept one, several or six existing reference images. Reuse supplied views from exact originals and fill only missing angles. Preserve matching color, monochrome and drawn sketch renditions with individual hashes and native geometry. The face views are front, three-quarter and profile. The whole-body views are front, side and back. Verify the base identity before commissioning its companion renditions. Show the current cast packet to the human and wait for an explicit decision before story rendering. [Review procedure](getting-started.md#ask-the-human-to-approve-the-cast) |
| Publication | The default book is a faithful monochrome adaptation with editable English lettering. The clean and lettered editions share the same art. A future color edition needs its own production and verification. |
| Release channels | The initial trial is designated unsigned. Stable publication requires a separately verified protected signing run and the files actually published for its tag. [Release channels](release.md) |

## Baseline and traceability

Sections 1–16 follow below. [Sections 17–22 and 25](specification-contracts.md) cover proposed command and data contracts, all 22 acceptance assertions, and the source register. [Sections 23–24](implementation-plan.md) retain all 16 implementation tasks and their original acceptance checklists. Historical proposals for platforms, command names, layouts and paths are identified as design targets. Use the current CLI guide for commands.

For traceability, the SHA-256 of the original UTF-8 design document is `326a5cc4ab6331f12fd146574be67e8d9e4d266cbf55c1e58c0e889386f03f11`. The public copy uses portable example paths.

## Global Constraints

- Display name: **Numera Comic Builder**. Repository: **`KiaroSama/Numera-Comic-Builder`**. Canonical skill and executable: **`numera-comic-builder`**.
- Use a configurable checkout and a separate, user-selected portable installation directory.
- All first-party executable product logic is **Rust**, including installers, maintenance commands, orchestration, and MCP integration. Markdown, schemas, TOML, SVG, font assets, and WGSL are declarative resources.
- Windows 11 Enterprise and PowerShell 7 are the primary experience; Windows Server 2025 is a headless target. Design portable CLI operation for Linux/macOS and verify every published platform claim.
- Default publication language: **English only**. Default art: **monochrome**. Default adaptation: **complete and faithful**, with page count determined by the story.
- Preserve original input/provider bytes and native-resolution lossless PNG masters. Export presets never overwrite masters.
- Commit the **lettered PNG**, the **same page with empty balloons and no lettering/SFX text**, and its **page-specific text map** together.
- Distinguish canonical model IDs from routing aliases. Support **`gemini-3.1-flash-image`**, **`gpt-image-2.6-sunburst`**, and optional local backends through verified capabilities.
- Support 13 host formats, using the same five authoring and four writing skills and one Rust executable. See the [compatibility inventory](plugin-compatibility.md#host-discovery).
- Every executable component and authored script logs timestamped **INFO**, **WARNING**, **ERROR**, and **DEBUG** events. Never log credentials or signed access URLs. All code comments are English; publication and machine-readable numbers use ASCII digits.
- Prefer suitable hardware GPU execution. Explicit GPU requests must not silently become CPU execution. Distinguish local GPU computation from remote model inference.
- Use **GPL-3.0-or-later** for first-party code; preserve third-party notices and verify code, model, font, and sample licenses separately.
- Never infer live compatibility, independent review, source completeness, or release support from mocked tests alone.

## Review Focus

1. Mixed/scanned documents: Persian, Japanese vertical text, and mixed PDF regions must retain reading order and unresolved OCR evidence. Tasks 3–4 own these tests.
2. Long-story continuity: a late source/reference edit invalidates dependent work without losing scenes or introducing future character states. Tasks 5–6 and 15 own these tests.
3. Paired page identity: empty-balloon output preserves the same artwork; every changed pixel is explained by an actual text/effect mask. Tasks 8–10 own these tests.
4. Interrupted generation: reconcile a potentially billable submission before retrying; reject stale worker/review results. Tasks 7 and 15 own these tests.
5. Large MAX exports: samples, alpha, color interpretation, 64-bit offsets, disk usage, and bounded memory remain correct across a book. Tasks 11–12 own these tests.

## 1. Product Scope and Completion Standard

### 1.1 What to build

Build a local portable publishing tool operated through a CLI and agent skills. It accepts a novel, reads its content using available language/vision services, develops a traceable visual adaptation, generates artwork, composes pages, places editable English text, checks continuity, and exports reader and translation-ready editions.

Support manga, Western comics, manhwa, manhua, and vertical webtoon presets. Presets determine layout, pacing, panel reading direction, typography, tones, and framing. They do not override English-only output or automatically enable color.

The initial product does not require a desktop GUI or web frontend. A static review/contact-sheet output is acceptable. Editing must be practical through typed project files and focused CLI operations. Keep the format suitable for a future visual editor without making that editor necessary for this release.

### 1.2 Complete, faithful adaptation

The user selected **complete and faithful adaptation**. Preserve events, causality, revelations, relevant descriptions, dialogue meaning, internal thoughts, chronology, character intentions, and point of view. Artwork may convey several prose sentences, but that information must be accounted for in the coverage ledger.

Translate and adapt the medium; do not silently summarize the book. A page budget, token budget, model limit, or template must never remove a scene. Add pages, split work into batches, or pause resumably at a configured resource limit. Estimated page count is not an implicit maximum.

Explicit abridgment may be a future separately selected option, never a fallback from failed faithful adaptation. Initial acceptance tests use `faithful_full`. Neutral connective staging, such as an establishing shot, must be marked as adaptation-only and must not invent plot facts or motives.

### 1.3 What completion means

A completed book accounts for every selected chapter, includes every required page variant/map, has current review receipts and no unresolved blocking findings, and passes export readback. Partial drafts may be exported explicitly, with draft status in filenames/manifests. Missing, failed, or unreviewed pages are not a completed book.

The software can prove file, coordinate, revision, and pixel invariants. Literary fidelity and artistic quality also require actual source/visual review. Do not promise that one image-model call automatically produces professional publishing quality.

## 2. Requirement Register

| ID | Required behavior | Owning tasks |
| --- | --- | --- |
| R01 | Pure Rust, portable CLI, Windows-first experience and logging | 1, 2, 13, 16 |
| R02 | Thirteen plugin formats, five independently discoverable authoring skills, project skill installation and one Rust runtime | 13, 16 |
| R03 | PDF/scans/images/EPUB and common document inputs | 3, 4 |
| R04 | Language-independent intake, tested FA/EN/JA, English publication text | 4, 5, 9 |
| R05 | Full adaptation, source coverage, variable page count | 5, 6, 15 |
| R06 | Extracted and user-supplied character references | 3, 6 |
| R07 | Character, costume, location, prop and timeline continuity | 5, 6, 14, 15 |
| R08 | Model-generated artwork, both primary models, optional local routes | 7, 14 |
| R09 | Manga/comic/manhwa/manhua/webtoon presets, monochrome default | 6, 8 |
| R10 | English dialogue, captions, signs and stylized on-art SFX | 8, 9 |
| R11 | Simultaneous paired page editions from one master | 8, 9, 10 |
| R12 | Exact per-page text map, geometry, fonts, transforms and reading order | 2, 9, 10 |
| R13 | Native-quality PNGs and immutable provider originals | 2, 7, 8, 10 |
| R14 | PDF low through MAX; literal uncompressed MAX image samples | 11 |
| R15 | PNG, PDF, CBZ, fixed-layout EPUB, webtoon and editable bundles | 10, 11, 12 |
| R16 | Humanizer and pinned writing guides with meaning preservation | 5, 9, 13 |
| R17 | Resume, budgets, bounded retries, artifact-bound review | 2, 7, 14, 15 |
| R18 | GPU preference with truthful fallback/backend reporting | 8, 14, 16 |
| R19 | Concrete useful features from every named reference | 6, 8, 12, 14, 15, 16 |
| R20 | Real evidence, reproducible bundles and dependency provenance | 1, 14, 16 |

## 3. Repository Structure and Pure Rust Boundary

### 3.1 Required surfaces

Use the existing Numera/Revayat organization pattern. Read their applicable instructions before adopting conventions; replace unrelated project names, language directions, and domain assumptions.

| Path | Responsibility |
| --- | --- |
| `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, `.cargo/config.toml` | Workspace, committed lock, one verified toolchain, `cargo xtask` alias |
| `rust/builder-ir/` | Versioned domain types, schema generation, semantic validation |
| `rust/builder-core/` | Policies, dependency/coverage logic, planning and compute contracts |
| `rust/builder-store/` | Immutable assets, revisions, locks, transactions, recovery |
| `rust/builder-io/` | Document/ebook/image/archive ingestion and source evidence |
| `rust/builder-host/` | Typed planner/OCR/vision/image exchanges and optional transports |
| `rust/builder-render/` | CPU composition, shapes, text/SFX geometry, PNG output |
| `rust/builder-gpu/` | GPU implementations of compute traits; no reverse dependency |
| `rust/builder-export/` | Streaming PDF, CBZ, EPUB, webtoon and bundles |
| `rust/builder-review/` | Structural/pixel checks, findings and receipt validation |
| `rust/builder-install/` | Portable install, update and uninstall transactions, host metadata checks and project skill copies |
| `rust/numera-comic-builder-cli/` | CLI, orchestration, diagnostics, optional MCP entrypoint |
| `xtask/` | Rust schema, release, packaging and compatibility maintenance |
| `skills/numera-comic-builder/SKILL.md` | Canonical host workflow |
| `skills/numera-comic-builder/references/` | Stage/capability/voice/recovery guides |
| `commands/`, `config/`, `schemas/`, `examples/` | Host entrypoints, defaults, generated contracts, executable examples |
| `tests/fixtures/`, `install/skill-files.txt`, `docs/`, `.github/workflows/` | Test assets, exact package allowlist, documentation, CI/releases |

Keep files focused on one responsibility. Shared IR must not depend on CLI, provider transport or GPU implementations. Core policies must remain testable without paid APIs, model weights, or a GPU.

### 3.2 Runtime boundary

All first-party product logic is Rust. Do not embed Python helpers for OCR, PDF, image operations, or model calls. Default operation must not require Pillow, OpenCV, ImageMagick, Poppler, Tesseract, Node.js, or a browser runtime.

Platform APIs and GPU drivers may require platform FFI; document that distinction. Audit transitive features and native build dependencies. Avoid mandatory bundled C/C++ document/image engines in the default build. An optional independently managed local model service may use Python/CUDA; the Rust application calls it through a declared adapter, does not secretly install it, and does not claim those external internals are Rust.

Evaluate current components against fixtures rather than selecting names alone. Candidates include `serde`, `schemars`, `clap`, `tracing`, `thiserror`, `sha2`, `png`, selected `image` codecs, `zip`, `quick-xml`, `hayro`, `lopdf`, `pdf-writer`, `cosmic-text`, `swash`, `resvg`, `tiny-skia`, and `wgpu`. Verify licenses, feature flags, bit-depth support, and native dependencies before locking versions. Avoid broad codec defaults that unexpectedly require native libraries. [Component sources](specification-contracts.md#25-primary-source-register)

Use GPL-3.0-or-later for first-party code, preserve SPDX/notices, and document font redistribution/embedding rights. Code, weights, input books, guides, and generated assets have separate provenance. Unresolved source licensing prevents code copying; a research reference or compatible external adapter may still be appropriate.

## 4. Input Formats, Extraction and Languages

### 4.1 Mandatory input matrix

| Input | Required treatment |
| --- | --- |
| Searchable PDF | Text with page/region evidence, layout render checks, embedded illustrations and source provenance |
| Scanned/mixed PDF | Per-page/region classification and OCR; no duplicate text from existing text layers |
| EPUB 2/3 without DRM | Package/spine order, XHTML structure, navigation, illustrations, captions and notes |
| PNG/JPEG/TIFF/BMP/WebP | File or ordered folder, original bytes/orientation, actual coordinates; multi-page TIFF |
| ZIP/CBZ image scans | Safe extraction, natural or explicit manifest order, decompression bounds |
| TXT/Markdown | Encoding handling, source offsets, paragraph/chapter structure |
| HTML/XHTML | Narrative and local images; no script execution or implicit external fetches |
| DOCX | OOXML paragraphs/runs/images/notes and relationships; no executable content |
| FB2/zipped FB2 | Sections, notes and embedded image relationships |
| RTF | Tested paragraph/text/image subset; explicit unsupported-construct diagnostics |

Optional MOBI/KF8/AZW/AZW3, legacy binary DOC, CBR/RAR, CB7, AVIF and animated formats must have separately tested adapters before being advertised. If unsupported, give a format-specific explanation and accept a user-converted EPUB/PDF/TXT. Do not pass empty extraction as successful import or attempt DRM circumvention.

Support Unicode/long paths and spaces, including the user's Windows roots. Do not assume alphabetical filenames are the correct story order; save the resolved order and allow correction through a manifest.

### 4.2 Source evidence and OCR

Keep immutable source bytes and derived extraction revisions. Each source span needs a stable ID, digest, locator, language/script observation, reading order and extraction method. Use real format locators: PDF page/quadrilateral, EPUB spine/element/offset, text byte range plus encoding, DOCX part/paragraph/run, or scan page/polygon.

An existing text layer is evidence, not guaranteed truth. Detect scrambled glyph mapping, merged columns, duplicated OCR, repeated headers, and suspiciously empty regions. Classify headings, notes, illustration captions and front/back matter; an unclassified segment must remain visible in the ledger.

Handle Persian RTL, mixed scripts/numerals, horizontal/vertical Japanese, ruby/furigana, rotated scans and multi-column order according to the OCR adapter's actual capabilities. Separate original transcription from normalized reading text, retaining edits and uncertainty.

File intake can be language-independent; accurate recognition/understanding depends on available services. A Latin-only engine does not satisfy Persian/Japanese OCR. Route unsupported scripts to a declared host vision/OCR service or external local service. Without a suitable route, preserve the input and return `blocked_capability`. Require language-specific fixtures; do not claim universal recognition from an unrestricted input text field. [Example OCR language boundary](https://github.com/robertknight/ocrs)

Uncertain OCR affecting names, numbers, plot or dialogue blocks approval of the affected scene. Keep source images, alternate readings and reviewed resolutions. A confidence number alone cannot prove correctness. Verified unrelated scenes may continue.

### 4.3 English reader edition

Translate reader-facing dialogue, thoughts, captions, headings, signs, letters within art, and linguistic SFX into natural English. Use ASCII digits. Lock canonical English spellings/romanizations for proper names without replacing them with culturally unrelated names.

Original Persian/Japanese evidence may remain in internal provenance fields. Exported reader text and text-map `text` values are English. Do not infer page reading direction from source language: English inside a balloon reads left to right even when manga panels are ordered right to left.

## 5. Story Understanding, Coverage and English Writing

### 5.1 Persist understanding before rendering

Create a narrative bible with navigation summaries, detailed scenes and source spans. Track cast, aliases, relationships, locations, props, chronology, narrator/POV, setting rules, reveals and ambiguities. A summary indexes the source; it must not replace the source evidence supplied to later stages.

Represent scenes as ordered beats: actions, speech, internal thoughts, descriptive facts, reveals, transitions and emotional changes. Each beat links source spans and has an intended realization in artwork, dialogue, thoughts, captions, on-art text, or a combination. Several beats can share a panel; one beat can span panels.

The coverage ledger distinguishes `planned`, `rendered`, `reviewed`, `unresolved`, and `excluded_by_explicit_scope`. An exclusion needs a genuine scope decision. A cost or context-window limit is not permission to exclude content.

### 5.2 Coverage without false certainty

At scene/chapter boundaries, compare the adaptation to source spans. Account for each narrative span through beats or a reviewed explanation of where its information is expressed. Track omitted propositions, speaker swaps, invented actions, changed quantities, chronology errors and premature reveals separately.

Expose the coverage denominator, mappings, unresolved cases and reviewers. Mapping every span proves linkage, not necessarily semantic fidelity. Require source-aware editorial/bilingual review, especially for difficult passages. A planner's self-score is not independent evidence.

### 5.3 Humanizer and existing guides

Bundle the pinned Humanizer used by Revayat under `skills/numera-comic-builder/references/voice/humanizer/`: **v4.0.0**, upstream commit **`b48c832f0f809c1b5658edbb838c2521b72f2413`**. Preserve its MIT license/provenance and use it for English narration, dialogue, documentation and editorial prose. [Pinned Humanizer](https://github.com/blader/humanizer/tree/b48c832f0f809c1b5658edbb838c2521b72f2413)

For each translation, load all four packaged guides through the [writing and translation workflow](../skills/numera-comic-builder/references/voice/index.md). Select applicable guidance by actual source and output language. English output uses Humanizer even when the input is Persian/Japanese. Do not impose Persian writing mechanics on English. The four native writing skill pins and notices are recorded in [upstream provenance](upstream-provenance.md#packaged-writing-guides). [Revayat routing convention](https://github.com/KiaroSama/Revayat-Comic-Skill/blob/af02401ac9124ff3ba97dcef4024b8d149408740/skills/revayat-comic/references/voice/index.md)

Read the four pinned bundled guides for every translation, even if the host also has a separately installed copy. Record which guide/revision was actually used. Bundled presence alone is not proof of execution.

Humanizing preserves meaning, cast voice, formality, age, names, terminology, quantities, emphasis, ambiguity and intentionally unusual literary phrasing. Do not rewrite IDs, protocols, source transcriptions or approved text through a generic prose pass. Recheck source fidelity and text fit after edits. If a line cannot fit, use an equivalent shorter rendering, another balloon or a revised layout; do not delete the idea.

## 6. Character References and Continuity

### 6.1 Extraction, uploads and precedence

Extract original novel illustrations and retain their source occurrence. Character crops record source digest, crop rectangle/polygon, orientation and preprocessing transform. A group illustration does not automatically identify every face as the same character.

Accept user images mapped explicitly to character IDs, with multiple views, expressions, outfits, ages and transformation states. Precedence: user-locked assignment/reference; confirmed source illustration; source description; generated design sheet filling a genuine gap. Conflicts create findings rather than silently overwriting locks.

Reference sheets should preserve identity, hair, proportions, distinguishing marks, clothes and important props. Colored references can guide identity while publication stays monochrome. Retain color metadata for later user-requested colorization rather than destroying the reference colors.

When usable visual evidence is missing, record the source-based character brief before the first image request. Cite the character's occupation or rank, duties, behavior and physical description where the text establishes them. Use the job, setting and scene to guide clothing, equipment, posture and expression. Record unknowns and design choices separately. Independent review compares the brief and sheet against the cited passages.

### 6.2 Stable identity and scene state

Maintain character, location, prop and style bibles. Separate identity from outfit, injury, age, wetness, carried objects, lighting, hairstyle and expression at a particular story time. References from after a transformation must not leak into earlier chapters.

Map appearances to scenes and referenced source spans. Follow event chronology even when flashbacks appear later in the storyboard. Each approved atlas can describe several states that share its images. Distinct images for different appearances use distinct native bindings associated with the same editorial identity. Where the text and available images leave a material choice open, present the alternatives to the user, record the decision against that scene, and hold affected artwork until the answer.

Render jobs bind active state IDs and reference digests. Reference roles include `identity`, `costume`, `location`, `prop`, `pose` and `style`; pose must not replace identity. Record which references actually reached the tool, distinguishing observed forwarding from a host's declaration.

Validate reference capacity before submission. If required references exceed a route's capacity, use a documented alternate route, split the scene, or prepare a reviewed composite sheet retaining mappings. A crowded composite is not automatically equivalent to independent references. Never silently drop a character/reference. Block with an actionable reason when no acceptable route exists.

Use scene anchors, approved neighbors, location maps and character sheets selectively. Record why each is included. Avoid conditioning every panel on one pose or composition, which can destroy shot variety.

### 6.3 Revision propagation

Lock bible/reference revisions into plans. An update invalidates dependent jobs, compositions and reviews. A deliberately different earlier state can remain correct in its timeline. Preserve history and an explicit repair/migration plan instead of replacing shared files in place.

## 7. Layout, Pacing and Monochrome Artwork

### 7.1 Presets

Provide `manga`, `western-comic`, `manhwa`, `manhua`, and `webtoon` presets plus independent `reading_direction = ltr | rtl | vertical`. A new project defaults to monochrome manga with RTL panel order unless another preset is selected. Save the choice; never change it later from a source-language guess.

Plan actual panel/balloon order, gutters, safe areas, borders, spreads, page-turn reveals and visual emphasis. Support variable panel counts, splash pages, insets, nonrectangular panels, quiet panels and controlled border breaks. Do not turn the entire book into one repetitive grid or require dialogue on every page.

For the commercial manga route, plan a color cover and one or two color introductions before the monochrome story. Tie the ending to the selected source cutoff and place any credits or extras after it. Native `preserve_color` is per page. It selects reviewed color cast references and RGB assembly for the specified pages while retaining their original artwork, native scale and separate lettering. The default layout remains grayscale. [Volume planning and production](../skills/numera-comic-builder/references/story-and-style.md#plan-the-opening-story-and-ending)

For webtoon, store a logical sequence with safe segmentation boundaries. Generate/compose bounded segments, not a novel-length in-memory bitmap. Export each segment as PNG with a reading manifest. Any PDF pagination records its policy and coordinate transforms.

### 7.2 Whole-page and panel generation

Support both strategies. Whole-page text-free art is the default where the selected model reliably follows layout; per-panel generation supports controlled edits, variants, difficult scenes and limited page-composition routes. Save the strategy per project/job instead of inferring it from a model name.

Prompts contain relevant beats, shot, pose/action, cast state, references, environment, tone/style, layout and lettering-safe areas. Do not ask the image model for final dialogue or SFX glyphs. Language models plan text; the Rust layer renders exact text onto model-generated artwork.

Preserve returned dimensions. If they differ from the requested canvas, adopt actual dimensions and reflow vector layout before final geometry is locked, or regenerate. Never secretly resize to make old coordinates look correct.

Retain each original panel asset. Default native-scale placement must be considered during canvas planning. Crops, scales, rotations or perspective changes require explicit policy and recorded transforms. A downscaled composite is not an untouched native-resolution model image. Strict native preservation can require a larger canvas or replanning.

### 7.3 Monochrome quality

Default to black ink, white paper, grayscale shading and optional screen tones. Do not force a destructive 1-bit threshold. Reserve schema support for future `color` mode, but do not invoke colorization without an explicit setting.

Request monochrome from the model. Flag unexpected color; a deliberate recorded monochrome conversion may create a derived master while preserving the original. Do not conceal that conversion or claim it recovers detail. Do not automatically sharpen, denoise, upscale, quantize or lossy-recompress masters.

Speed lines, screen tones, impact lines and nonlinguistic effects are artwork. English words such as `CRASH`, `WHAM` and `RUSTLE` are detachable text/effect groups even when they visually resemble drawn ink.

## 8. Provider-Agnostic Model and Host Integration

### 8.1 Priority targets

| Target | Canonical ID | Contract |
| --- | --- | --- |
| Gemini 3.1 Flash Image / Nano Banana 2 | `gemini-3.1-flash-image` | Verified image generation/editing route; negotiate dimensions, references, formats and edit behavior |
| GPT-Image-2.6 Sunburst | `gpt-image-2.6-sunburst` | Appropriate image generation/edit endpoint or host tool; retrieve original artifacts |
| Local models | Explicit model/revision from adapter | Same typed exchange, declared backend/device/weight identity and limitations |

Google's card identifies the first model as stable, with image capabilities but without structured-output/function-calling support. The Sunburst card documents direct image generation/edit endpoints, not direct Responses or Chat Completions use. Keep planner JSON separate from image transport. [Google card](https://aistudio.google.com/docs/models/gemini-3.1-flash-image) · [Sunburst card](https://developers.openai.com/api/docs/models/gpt-image-2.6-sunburst.md)

Store `provider_id`, `canonical_model_id`, `route_model_id` and endpoint separately. A configured `antigravity/gemini-3.1-flash-image` is a route alias, not Google's canonical ID or proof that every gateway supports it.

Do not hardcode universal reference limits, resolutions, prices or route compatibility. Capability snapshots identify source, observation time and route. Verify constraints that affect each submission. Implement both primary model contracts; distinguish offline tests from actual live execution.

### 8.2 Integration paths

1. **Host-managed tools, preferred:** Rust prepares jobs; the coding host invokes its accessible native/MCP image tool and returns original artifacts plus evidence. No image API key is required in the CLI for this path.
2. **Optional direct Rust adapters:** documented provider APIs with user-configured credentials, sharing budgets, validation, retries and review. No mandatory dependency on Numera Gen MCP or any single gateway.
3. **External local services:** tested ComfyUI/SwarmUI workflows or another declared local service, with workflow hashes and actual capability limits. An OpenAI-compatible label does not establish a universal image/reference protocol.

Allow manual result imports with `execution_evidence = manual_import`. Validate their images, but do not label them as live-verified provider calls.

### 8.3 Capabilities and records

`HostCapabilities` separately covers planning, OCR, vision, image generation/editing, multi-reference input, masks/polarity, requested/actual dimensions, formats, seed/negative-prompt support, async handles, cancellation, idempotency, original retrieval and actual subagent support. Represent `supported`, `unsupported` and `unknown`, with evidence. Unknown does not mean supported.

`RenderJobRequest` includes project/chapter/scene/page/panel IDs, plan revision, source/bible/layout/prompt digests, ordered role-bound references, model/route, image intent, canvas, constraints, seed/mask if supported, expected outputs and attempt/budget binding.

`RenderJobResult` binds the exact request digest and attempt, external handle, actual route/model, original artifact paths, encoded/pixel hashes, actual format/dimensions, reference evidence, timestamps, returned parameters, cost/usage if known and provenance status. Missing observations stay unknown with reasons.

Quarantine mismatched revisions/hashes, missing references, previews substituted for originals, corrupt files and unexplained dimensions. A URL or thumbnail alone is not a retrieved original.

### 8.4 Submission recovery and budgets

Persist intent before submission. States include `prepared`, `submission_intent`, `submitted`, `running`, `succeeded`, `failed`, `unknown_outcome`, `cancel_requested` and `cancelled`. Provider success and canonical project acceptance are different decisions.

A timeout after a potentially billable submission enters `unknown_outcome`. Reconcile through its saved handle/idempotency mechanism before resubmitting. If the provider cannot reconcile, retain an explicit unresolved decision; do not automatically duplicate the job.

Bound transient/rate-limit retries with backoff/jitter and provider retry guidance. Distinguish safe status lookup from a new generation. Track per-job/chapter/book time, cost and image-count limits. Unknown price is not zero. Budget exhaustion checkpoints and pauses instead of abridging or silently switching models.

### 8.5 Optional research backends

Provide adapter contracts and integration recipes for DiffSensei, StoryDiffusion with SDXL/SD1.5, Story2Board with FLUX.1-dev, and compatible FLUX.2 routes from the references. Keep them optional, independently licensed and capability-tested. Research methods controlling attention cannot be promised inside a closed hosted API; adopt their planning/reference lessons there, and expose exact mechanisms only through compatible local inference.

Do not bundle weights or silently install runtimes. Published GPU experiments are not universal hardware requirements; report the selected integration's documentation and actual startup checks. Treat PhotoMaker-specific cast limits separately from generic StoryDiffusion capability.

## 9. One Master, Two Editions, Editable Text

### 9.1 Layer model

| Layer | Contents | Clean edition | Lettered edition |
| --- | --- | --- | --- |
| `artwork` | Model-generated illustration, tones, nonlinguistic effects, clean plates | Included | Included |
| `frames` | Borders, gutters, paper/background | Included | Included |
| `balloon_shells` | Balloon outlines/tails, blank caption containers | Included | Included |
| `lettering` | Dialogue, thoughts, narration, headings, page numbers | Excluded | Included |
| `on_art_text` | English SFX, signs, letters, labels, attached outlines/shadows | Excluded | Included |
| `masks` | Clip/occlusion geometry and complete text support | Applied as needed | Applied as needed |

Prefer generated text-free art without balloons; render shells in Rust for exact control. If an accepted image contains a deliberate empty shell, record it as baked artwork and avoid drawing it twice. Baked lettering is not an acceptable clean master.

Compose `clean.png` from the exact artwork, frames and shells also used by `lettered.png`; add only text/effect groups for the lettered edition. Never generate the two editions independently. Removing model-written text with inpainting is not the normal pairing strategy because it can change the artwork.

Keep artwork beneath detachable words. Clip an SFX behind a character using a stored foreground occlusion mask; do not repaint the character or underlying art to simulate occlusion. A master that needs text-leakage repair is repaired and reviewed once, then both editions are derived from that accepted master.

### 9.2 Balloon design and fit

Support speech, thought, whisper, shout, electronic/radio, narration and caption styles. Tails identify the correct speaker; balloons follow the intended reading order. Permit multiple balloons per utterance and continuation across panels. Shell geometry is separate from text geometry.

Use actual shaping, font metrics, line breaks, baseline positions, alignment, padding, outline and anti-aliasing. Bundle redistributable pinned fonts and deterministic fallback; do not depend on arbitrary fonts installed on the user's machine.

Fit shaped glyphs against the balloon's interior path, not only its bounding box. Enforce the preset's minimum legibility threshold. Overflow leads to equivalent reviewed wording, line-break changes, more space or replanning; shrinking text until it is unreadable is not an acceptable fix. Semantic edits return to fidelity review.

### 9.3 English SFX and embedded text

Support rotated, outlined, stretched, curved, warped, perspective-aligned and partially occluded English effects. Preserve exact display text even when glyphs are converted to vector outlines. Store font file identity/hash, shaped glyphs or outlines, transforms, stroke/fill, alpha/texture assets, z-order and occlusion sufficient to reconstruct the accepted appearance.

A model-generated ink texture may decorate an SFX group, but its exact English text and detachable geometry remain controlled. Untranscribed decorative glyphs are not an English effect. Signs, letters and labels obey the same clean-plate rule. Nonlinguistic impact bursts and speed lines remain in the clean artwork.

Add text detection/OCR plus visual review for accidental model-written text in any language. Detection may mistake hatching or facial marks for glyphs, so retain evidence and reviewed classifications. Mathematical removal of intentional overlays does not by itself prove the underlying art is text-free.

### 9.4 Exact pixel invariant

The pair shares width, height, sample precision, color interpretation, alpha semantics, artwork revision and balloon geometry. Define `D(x,y)` as any unequal decoded sample between clean and lettered, and `M(x,y)` as the union of actual lettering/on-art support masks, including anti-aliased edges, outlines, shadows and glows. Require `D(x,y) => M(x,y)` for every pixel.

Disabling all text groups must recreate the stored clean page pixel-for-pixel. Masks derive from actual rendered assets; a whole-page mask is not a legitimate shortcut. Compare decoded samples, not PNG compressed bytes. Store both encoded-file and canonical pixel hashes.

### 9.5 Bit-depth-safe composition

An RGBA8888 raster surface cannot preserve a 16-bit master. In particular, do not send a 16-bit page through an 8-bit-only image buffer and advertise preservation. Render glyph/shape coverage separately and composite it into the master with a defined deterministic 8/16-bit algorithm. Preserve straight-alpha storage, correct premultiplication boundaries, rounding and untouched samples, including RGB under fully transparent pixels. [tiny-skia implementation scope](https://github.com/linebender/tiny-skia) · [PNG specification](https://www.w3.org/TR/png-3/)

## 10. Exact Per-Page Text Map

### 10.1 Canonical map and coordinate convention

JSON is the canonical editable map. Export a Markdown text sheet and CSV for each page, plus an optional book index. Use the actual final PNG grid: top-left origin, x rightward, y downward. Bounds are half-open `[x, x + width)` and `[y, y + height)`. Store precise layout coordinates and integer raster support bounds; normalized coordinates are optional additions.

Every region records stable region/page/panel IDs, kind, speaker if relevant, exact English text, source/beat links, reading order, x/y/width/height, polygon/path, baselines, final line breaks, typography, transform and z-order. Each font asset resolves to immutable bytes and a SHA-256 digest. Curved/perspective SFX also preserves actual glyph geometry and occlusion; x/y alone is insufficient.

Bind the map to page revision, actual size, clean/lettered file hashes and pixel hashes. Geometry edits produce new maps. Text-only edits still invalidate lettering, fit checks, masks and affected export/review receipts. Coordinates from another resolution must never be reused silently.

### 10.2 Required schema families

Generate JSON Schema from Rust types and validate semantics as well as structure. Unknown major versions fail with migration guidance. Define an explicit policy for additive minor fields.

| Schema | Principal types |
| --- | --- |
| `project.schema.json` | `ProjectConfig`, edition/style/language/budget policy |
| `source.schema.json` | `SourceDocument`, `SourceSpan`, `SourceLocator`, OCR evidence |
| `story.schema.json` | `StoryBible`, `ScenePlan`, `Beat`, `CoverageLedger` |
| `references.schema.json` | `ReferenceAsset`, `CharacterState`, `ReferenceBinding` |
| `page.schema.json` | `PagePlan`, `PanelPlan`, `PageLayers`, `PageRevision` |
| `text-map.schema.json` | `PageTextMap`, `TextRegion`, `GlyphLayout` |
| `host-capabilities.schema.json` | `HostCapabilities`, tri-state evidence |
| `render-job.schema.json` | `RenderJobRequest`, `RenderJobResult`, attempts |
| `review.schema.json` | `ReviewReceipt`, `Finding`, repair status |
| `export.schema.json` | `ExportManifest`, `ExportPage`, verification |
| `worker.schema.json` | `WorkerAssignment`, `WorkerProposal`, context locks |

### 10.3 Representative text-region record

This is an illustrative region, not a complete page map or a fixture proving geometric correctness. Production coordinates come from the actual shaped/rendered page; page-level hashes and immutable font/asset records are also mandatory.

```json
{
  "region_id": "p000012-r004",
  "page_id": "p000012",
  "panel_id": "p000012-panel03",
  "kind": "speech",
  "speaker_id": "character-aya",
  "text": "Stay behind me.",
  "language": "en",
  "reading_order": 4,
  "source_span_ids": ["chapter02-span0088"],
  "beat_ids": ["chapter02-scene04-beat07"],
  "bounds_px": {"x": 212.0, "y": 486.0, "width": 430.0, "height": 168.0},
  "raster_support_px": {"x": 228, "y": 514, "width": 394, "height": 96},
  "balloon_id": "p000012-balloon04",
  "font_asset_id": "font-dialogue-regular",
  "font_size_px": 42.0,
  "line_height_px": 48.0,
  "lines": [
    {"text": "Stay behind", "baseline_px": {"x": 230.0, "y": 554.0}},
    {"text": "me.", "baseline_px": {"x": 388.0, "y": 602.0}}
  ],
  "alignment": "center",
  "transform": {"kind": "affine", "matrix": [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]},
  "z_index": 40,
  "clip_asset_id": "p000012-balloon04-interior",
  "rendered_glyph_asset_id": "p000012-r004-glyphs"
}
```

Document affine matrix order and perspective/path-warp conventions with round-trip fixtures. Markdown sheets list actual dimensions, panel/region IDs, speaker, text, order, coordinates and transform notes. Quote CSV commas/quotes/newlines correctly. A spreadsheet-safe CSV may escape formula prefixes, but must be separately identified and must not change canonical JSON text.

### 10.4 Editing

Support line changes, balloon moves, font replacement, SFX transforms, and focused panel/page regeneration. Re-letter without image calls when artwork is unchanged. Retain stable region IDs where identity/meaning persists; explicitly delete or replace records otherwise.

The initial publication remains English-only. Empty-balloon assets and maps intentionally support external translation. Importing another language must not silently change the edition's language policy; that requires a separately supported explicit future feature.

## 11. Image Preservation and Project Files

### 11.1 Originals, masters and derivatives

Distinguish original provider bytes, accepted composed PNG masters and delivery derivatives. A provider JPEG remains the preserved original JPEG; converting it to PNG prevents further JPEG loss but cannot restore detail already lost. Record dimensions, precision, orientation, color profile and intentional transforms.

Write noninterlaced Gray/RGB PNG masters with optional alpha and supported 8/16-bit precision. Preserve precision; do not silently call an 8-bit conversion on a 16-bit asset. Opaque pages may be the normal publication setting, but never flatten an existing transparent master implicitly during MAX export.

PNG's lossless compression does not degrade samples. Original quality means no unintended sample loss/resampling, not that PNG must contain raw uncompressed bytes. [PNG specification](https://www.w3.org/TR/png-3/)

### 11.2 Required project layout

| Project-relative path | Contents |
| --- | --- |
| `project.toml` | Saved settings and schema version |
| `sources/originals/`, `sources/extraction/` | Immutable inputs, extracted spans, OCR/order evidence |
| `bible/`, `story/chapters/` | Narrative, cast/state, terminology, references, scenes and coverage |
| `assets/sha256/` | Immutable source/generated/reference/font/mask assets |
| `jobs/`, `work/assignments/` | Exchange records and isolated proposals |
| `pages/p000001/current.json` | Transactional pointer to current accepted revision |
| `pages/p000001/revisions/r000001/art.png` | Accepted artwork before detachable shell/text composition |
| `pages/p000001/revisions/r000001/clean.png` | Same artwork with empty balloons/captions and no words |
| `pages/p000001/revisions/r000001/lettered.png` | English reader page |
| `pages/p000001/revisions/r000001/text-map.json` | Exact canonical page text map |
| `pages/p000001/revisions/r000001/text-map.md` | Readable text sheet |
| `pages/p000001/revisions/r000001/text-map.csv` | Tabular text view |
| `pages/p000001/revisions/r000001/layers/` | Shells, glyphs, SFX, masks and transforms |
| `pages/p000001/revisions/r000001/manifest.json` | Dimensions, provenance, digests and source links |
| `reviews/`, `exports/<export-id>/`, `logs/` | Findings/receipts, paired delivery bundles, redacted logs |

Page IDs are stable; chapter/volume manifests determine reading order. Inserting a page must not rename every later ID. Zero-padded examples are presentation conveniences, not a requirement to encode order into identity.

## 12. PDF Quality and Exact MAX Export

### 12.1 Presets

PDF quality is independent from PNG generation. Default to **`max`**. Keep resolved settings in export manifests and estimate storage before large exports. These are Builder defaults, not provider claims:

| Preset | Dimensions | PDF image encoding |
| --- | --- | --- |
| `low` | Cap long edge at 1200 px; never upscale | JPEG quality 65 |
| `medium` | Cap long edge at 2400 px; never upscale | JPEG quality 85 |
| `high` | Full master size | JPEG quality 95 |
| `lossless` | Full master size | Lossless Flate streams |
| `max` | Full master size | Raw uncompressed sample streams |

Expose override profiles with honest resolved values. Record resampler, encoder/version, quality, bit-depth/color conversions and actual dimensions. Low/medium/high may flatten alpha onto a configured paper color in derivative copies only. JPEG can harm line art; MAX and lossless preserve the same samples and visual fidelity, while MAX generally uses more space.

### 12.2 MAX contract

PDF page images ordinarily contain decoded samples, not an unchanged PNG container. For MAX:

- Match master width, height, component values/count, and 8/16-bit precision without resizing, sharpening, quantization or color conversion.
- Write raw row-major color samples to image XObjects with **no `/Filter` and no `/DecodeParms`**. Do not reuse compressed PNG IDAT or apply JPEG, JPEG 2000, Flate or predictors.
- Preserve straight alpha in an uncompressed `/DeviceGray` `/SMask` at matching precision. Do not premultiply samples or gamma-correct alpha; omit `/Matte` when no correction is needed. Preserve nonzero RGB under fully transparent pixels.
- Write 16-bit samples in big-endian order and use checked stream lengths.
- Preserve color interpretation. For compatible PNG `iCCP`, embed the decompressed ICC profile as ICCBased with `/N 1` or `/N 3`. Map sRGB declarations to a pinned sRGB profile. Do not silently discard conflicting or unsupported `gAMA`/`cHRM`/other color metadata; normalize deliberately before freezing the master or return an export compatibility error.
- Set `/Interpolate false`. Physical dimensions are `points = pixels * 72 / dpi`; DPI does not add detail. Validate finite positive DPI and legal page dimensions.
- Keep image/mask/ICC/content/xref streams uncompressed in MAX. Disable object-stream compression.
- Preserve original PNG files in normal page/bundle output. Optional `--attach-originals` embeds byte-identical PNG files as attachments, separately from raw page image objects; their existing PNG encoding remains unchanged.

Verify by independently parsing the PDF and reconstructing exact samples, alpha, precision, color interpretation and page transforms. Compare to the selected master revision. Arbitrary viewer screenshots are not a pixel-equality oracle because zoom, color management and anti-aliasing vary; rendered-page inspection is a separate order/visual check. [PDF image example](https://github.com/typst/pdf-writer/blob/main/examples/image.rs) · [PDF specification resources](https://pdfa.org/resource/iso-32000-pdf/)

### 12.3 Bounded memory and large offsets

Use a narrowly scoped streaming image-page PDF 1.7 writer in Rust, or prove an equivalent bounded library path. Write sequential objects through `BufWriter<File>`, retain checked `u64` offsets, and finish with an uncompressed cross-reference stream using `/W [1 8 2]`, including its own entry and correct `startxref`. Do not inherit an undocumented 10-digit traditional-xref offset limit.

Decode at most one page or row at a time. For alpha, use a second decode pass or bounded spool. Small object metadata may grow with page count; image memory must not grow with book length. The high-level `pdf-writer::Pdf` builds an in-memory document and does not by itself satisfy this requirement. [API documentation](https://docs.rs/pdf-writer/latest/pdf_writer/struct.Pdf.html)

For width W, height H, color components C, and precision b, raw color bytes are `W * H * C * (b / 8)`; alpha adds `W * H * (b / 8)`. A 4096 × 6144 RGB8 page is exactly 72 MiB of color samples. One hundred pages are 7.03125 GiB before overhead; the second edition approximately doubles that storage. Use checked arithmetic throughout.

Preflight temporary plus final disk use and filesystem size limits. Write temporary outputs, validate, then publish atomically. Cancellation/disk exhaustion must not leave a truncated PDF marked complete. Keep recovery records. Exporting both editions must use the same immutable ordered revision list and recorded geometry/profile.

## 13. Other Comic and Editing Exports

### 13.1 Mandatory exports

- **PNG bundle:** both native-quality editions, per-page JSON/Markdown/CSV maps, layers and ordered manifest.
- **CBZ:** both editions with ordered presentation names and optional `ComicInfo.xml`. Preserve PNG file bytes inside ZIP; archive deflation is not image quality loss. Support ZIP64 and verify extraction/order.
- **EPUB 3 fixed layout:** both editions with correct OCF/OPF/spine/navigation, `rendition:layout=pre-paginated`, one authored page per spine item, local resources, viewports, English metadata and reading progression. Put `mimetype` first and uncompressed. Preserve master PNG bytes. Supply English accessibility descriptions where available; raster lettering is not selectable text. [EPUB 3.3](https://www.w3.org/TR/epub-33/)
- **Webtoon:** bounded ordered PNG slices, safe boundaries, per-slice transformed text maps and a reader manifest. Never silently cut a word/balloon. PDF pagination is an explicit derivative.
- **Editable bundle:** bibles, plans, layers, text maps, hashes, permitted original/generated assets and enough configuration to re-letter/export without more generation. Use portable relative paths and exclude credentials, transient signed URLs and unnecessary caches. Source-novel inclusion is explicit; excluded assets are listed rather than becoming undisclosed broken links.

### 13.2 Optional interchange

Offer OpenRaster or another layer format only with reader round-trip evidence for layer order, alpha and transforms. The native JSON/assets bundle remains authoritative for features the interchange cannot represent.

Do not rename ZIP files to CBR/CB7. Actual RAR/7z writing requires compatible implementations and license review; PDF/CBZ/EPUB already cover baseline distribution.

Document a future Numera Comic Colorizer bridge using stable IDs, masks, dimensions, overlays and hashes. Do not auto-colorize or assume the existing Colorizer understands Builder schemas without a tested adapter.

## 14. Persistent State, Parallel Work and Review

### 14.1 Transactions and hashes

Use immutable content-addressed assets, versioned JSON and an append-only journal. A page transaction writes and validates every artifact, then atomically advances the current pointer. Recovery exposes the old complete revision or the new complete revision, never mixed clean/lettered/map files.

Define canonical pixel hashing over dimensions, sample format/precision, channel order, alpha interpretation, color-profile identity and decoded sample bytes. Keep file and pixel hashes distinct. A profile change must not be hidden behind unchanged numeric sample values.

Use Windows-compatible locks and crash recovery. Required functionality must not depend on symlinks or elevated privileges. Support relocation, schema migration with backups, integrity inspection and safe garbage collection; never remove originals or assets referenced by retained revisions.

### 14.2 Six stages, eight role entries

| Stage | Role | Main output |
| --- | --- | --- |
| 1 | Source/translation analyst | Verified extraction, source spans, English adaptation and uncertainties |
| 2 | Continuity/storyboard planner | Bibles, coverage, reference bindings and page/panel plans |
| 3 | Fidelity/language reviewer | Source comparison, voice review, script decisions |
| 4 | Art director/compositor | Image jobs, accepted artwork, shells, lettering and paired pages |
| 5a | Adversarial visual reviewer | Concrete identity/action/layout/text/continuity findings |
| 5b | Targeted repair worker | Minimal proposals bound to findings |
| 5c | Independent re-reviewer | Fresh inspection of repaired artifacts and affected dependencies |
| 6 | Final delivery reviewer | Book coverage/continuity, export readback, completion status |

Roles are not a demand for eight simultaneous agents. Use real independent agents when the host supports them. Otherwise perform sequential role passes and label them `sequential_role_pass`; never claim `independent_agent` from a role-name change within the same agent.

For a repaired artifact, the repairing agent's sequential pass can produce findings and provisional evidence but cannot supply final repair approval. Accept a final receipt from a distinct agent, a distinct human reviewer, or an independently identified external review service, bound to the exact artifacts. If none is available, retain `needs_review` or `blocked_capability` and allow only explicitly marked draft export. The fallback must not secretly weaken the no-self-approval rule or claim completed independent review.

Default resources: one coordinator, at most two proposal workers and one outstanding image submission per book. Keep worker concurrency, CPU/GPU processing and provider submissions separate. Increase them only within memory, rate, storage and continuity constraints.

### 14.3 Assignments and integration

The coordinator is the sole canonical writer. Assignments contain IDs, generations, role, source scope, expected artifacts, evidence requirements, dependency/context hashes and revision locks. Workers write only under `work/assignments/<assignment-id>/`.

Reject stale, cancelled, late, duplicate or wrong-generation proposals. Review actual artifacts before integrating in dependency/source order; refresh downstream continuity after accepted changes. A worker's summary is not a visual inspection. A repairer cannot provide its own sole approval.

Account for cancelled workers before replacement and for every worker before delivery. Late results must never overwrite a newer accepted page. Distinguish runtime concurrency from the number of editorial roles.

### 14.4 Findings and bounded repair

Findings include stable ID, severity, region/page, observed defect, source/artifact evidence, expected behavior, repair scope and status. Separate structural, semantic, visual and optional editorial suggestions. Missing content, wrong identity/action, unreadable text, English violations, stale maps, pair-invariant failure and corrupt exports are blocking.

Bind receipts to exact artifact/source/bible/text/layout hashes. Relevant edits invalidate them. Default to **3 automatic repair rounds per finding**, configurable within the generation budget. Exhaustion yields `needs_review` or `blocked`, never infinite regeneration or a fabricated pass.

Prefer text/layout repairs without image calls. If artwork changes, invalidate dependent lettering/maps/exports and review the new revision. Do not regenerate an entire chapter for one defective panel without a dependency-based reason.

## 15. GPU Policy and Performance

Support `--device auto|gpu|cpu`. The command determines the automatic selection. `doctor` in `auto` or `gpu` mode probes candidate devices. With `cpu`, it reports `probed: false`. `device-check` in `auto` mode tries hardware with a CPU fallback and reports selection, adapter, fallback reason and tile counters. `compose`, `build`, `resume` and `verify` use the CPU comparison path by default. With an explicit device those four commands report `compute.selected_device` and `compute.gpu_tiles`. `gpu` requires real hardware and fails visibly if it cannot complete the requested comparison. Software adapters are not hardware GPU execution.

Use appropriate `wgpu` backends: DX12/Vulkan on Windows, Vulkan on Linux and Metal on macOS where supported by the build. Do not imply CUDA from `wgpu`. Accelerate useful raster composition, masks, tones, contact sheets and comparisons; IO, text shaping or small operations can remain CPU tasks. Local device choice does not accelerate a cloud image API.

Maintain a deterministic CPU reference. Final output kernels must meet the exactness contract; if a GPU path varies by driver/float rounding, restrict it to previews or use the verified CPU final path with diagnostics. Do not weaken pair invariants for a GPU claim. Bound buffers through tiling and benchmark real representative workloads with backend, dimensions, time and memory recorded. [wgpu](https://github.com/gfx-rs/wgpu)

## 16. Plugin formats and skills

### 16.1 Packaging families

| Family | Paths |
| --- | --- |
| Agent Plugins | `plugin.json` |
| Claude Code | `.claude-plugin/plugin.json`, `.claude-plugin/marketplace.json` |
| Codex | `.codex-plugin/plugin.json`, `.agents/plugins/marketplace.json` |
| Cursor | `.cursor-plugin/plugin.json`, `.cursor-plugin/marketplace.json` |
| Antigravity | `.antigravity-plugin/plugin.json` |
| GitHub Copilot CLI | `.copilot-plugin/plugin.json` |
| Devin | `.devin-plugin/plugin.json` |
| Kimi Code | `.kimi-plugin/plugin.json` |
| Muse | `.muse-plugin/plugin.json`, `.agents/plugins/marketplace.json` |
| OpenCode | `.opencode/opencode.json` |
| Pi | `package.json` |
| Gemini CLI | `gemini-extension.json` |

Keep all 17 descriptors and marketplace files (16 JSON and one YAML) in sync with `config/plugin.json`. Validate each format according to its own rules. For instance, some clients expect a directory string where Claude accepts a list of paths. [Client setup and verification](plugin-compatibility.md) · [Pinned Revayat](https://github.com/KiaroSama/Revayat-Comic-Skill/tree/af02401ac9124ff3ba97dcef4024b8d149408740) · [Pinned Colorizer](https://github.com/KiaroSama/Numera-Comic-Colorizer-Skill/tree/09a28718cbf49a1c9e35ac564536857231194905)

One canonical `skills/numera-comic-builder/SKILL.md` links focused guides for intake, fidelity, bibles, images, layout, English text/SFX, pairing, coordinates, exports, review, concurrency, GPU and recovery. Keep the entrypoint concise and load relevant guides as needed.

### 16.2 Host entrypoints

Expose `build`, `resume`, `inspect`, `review`, `repair`, `edit-text`, `export` and `doctor` through shared commands with exact CLI equivalents. Detect actual host tools/subagents. A host without image generation uses a configured adapter or receives prepared jobs; a parsed manifest does not prove image capability.

Register nested voice skills where required and support direct local-file reading. Prefer a configured authoritative existing user guide while recording its revision; pinned copies provide reproducible fallback. Avoid mandatory unrelated plugin installations.

The CLI runs the full authoring workflow. The optional project-bound MCP server starts with `numera-comic-builder --project BOOK mcp serve`. It uses stdin and stdout for MCP messages and stderr for startup diagnostics. It exposes `doctor`, `inspect`, `verify` and `prepare_export` by default. An explicit `--export-root` enables export within an existing directory under the selected project. Both interfaces use the same project files and verification routines. [MCP client setup](getting-started.md#run-from-an-agent-or-script)

### 16.3 Install and release

For clients that read [project skills](plugin-compatibility.md#project-skills), `install-skills` takes an explicit source, project and client. A dry run previews the copy. Keep each skill directory intact, including nested Humanizer resources. Preserve identical installations and refuse linked targets, conflicts and local modifications. Keep executable installation, account setup and MCP registration separate.

Portable archives contain the binary, skills, schemas, examples and notices. Rust install/update/uninstall commands support dry runs, checksums, staging, rollback and owned-file manifests. Preserve user configuration and unrelated plugins; protect locally modified files. Do not change global PATH silently.

Test spaces/Unicode in the prescribed Windows paths and a user-selected portable directory without admin rights. Avoid unrequested background services. Synchronize Cargo, manifests, docs, package names and checksums from one version source. Verify every referenced resource is present in archives. Include an SBOM and third-party notices; platform support requires actual evidence.
