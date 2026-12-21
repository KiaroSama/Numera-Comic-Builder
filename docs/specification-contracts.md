# Command contracts and acceptance criteria

This is the second part of the [design specification](specification.md). The numbered sections retain the original CLI proposal, verification criteria and reference register. For commands accepted by the current binary, use the [operator walkthrough](getting-started.md) and `numera-comic-builder --help`. The [acceptance register](requirements.md) names present implementations and outstanding checks.

## 17. CLI and Configuration

### 17.1 Commands

| Command | Behavior |
| --- | --- |
| `init` | Save explicit project defaults and portable paths |
| `import` | Ingest source/evidence/assets and report OCR/format state |
| `reference add` | Register/map a reference with provenance |
| `plan` | Prepare story/coverage/continuity/layout/reference work |
| `build`, `resume` | Advance ready stages; recover without duplicating accepted work |
| `jobs prepare`, `jobs list`, `jobs accept`, `jobs reconcile` | Typed host/service exchange and validation |
| `compose` | Rebuild page editions/maps from accepted assets |
| `text set`, `text import` | Validated re-lettering without unnecessary image generation |
| `review`, `repair` | Checks, review assignments and finding-bound corrections |
| `export` | Paired formats with output readback |
| `inspect`, `doctor`, `verify` | State, capabilities, runtime, GPU, integrity and export inspection |
| `verify-plugins` | Check host descriptors, marketplaces and packaged resources against the source metadata and file list |
| `install-skills` | Copy five full skill directories from `--source` to the selected `--client` location under `--project`. Support `--dry-run` and preserve existing edits. |
| `install`, `update`, `uninstall` | Transactional scoped package management |
| `mcp serve` | Optional stdio interface to the same runtime |

Provide `--json`, stable error codes and human diagnostics. Define exit codes centrally: `0 complete`, `2 invalid input/config`, `3 blocked capability`, `4 pending external work`, `5 validation/review failure`, `6 IO/resource failure`, `7 unresolved submission`. An `inspect` operation can itself succeed while reporting an incomplete project.

### 17.2 Initial configuration contract

Generate a schema and document defaults. Credentials use secret-source references, never literal values in committed TOML.

```toml
schema_version = 1

[project]
title = "Example Novel"
output_language = "en"
adaptation_mode = "faithful_full"
style = "manga"
reading_direction = "rtl"
color_mode = "monochrome"

[generation]
transport = "host"
canonical_model_id = "gemini-3.1-flash-image"
strategy = "whole_page"
resolution_policy = "provider_native"
preserve_originals = true
allow_automatic_upscale = false
allow_automatic_downscale = false

[compute]
device = "auto"
workers = 2
outstanding_image_jobs = 1

[review]
max_repair_rounds_per_finding = 3
require_current_receipts = true

[export]
formats = ["png", "pdf", "cbz", "epub"]
editions = ["lettered", "clean"]
pdf_quality = "max"
print_dpi = 300
attach_original_pngs = false
```

`provider_native` preserves actual returned samples/resolution; it does not invent higher resolution or unsupported sizes. Expose requested-size choices separately. Configure project budgets; make unknown cost visible before unattended paid execution.

### 17.3 PowerShell 7 example

After implementation this example must work with a connected capable host/transport. CLI calls have their own logging; the wrapper checks every exit code and does not log full arguments that could contain secrets.

```powershell
$ErrorActionPreference = 'Stop'
$Builder = Join-Path $PWD 'bundle\bin\numera-comic-builder.exe'
$BookProject = Join-Path $PWD 'books\example'
$BookSource = Join-Path $PWD 'sources\example.epub'

function Write-BuilderLog {
    param(
        [ValidateSet('INFO', 'WARNING', 'ERROR', 'DEBUG')]
        [string]$Level,
        [string]$Message
    )
    $Stamp = [DateTimeOffset]::UtcNow.ToString('o')
    Write-Host "$Stamp [$Level] $Message"
}

function Invoke-Builder {
    param([string[]]$Arguments)
    Write-BuilderLog -Level 'INFO' -Message "Running operation: $($Arguments[0])"
    & $Builder @Arguments
    $BuilderExitCode = $LASTEXITCODE
    if ($BuilderExitCode -ne 0) {
        Write-BuilderLog -Level 'ERROR' -Message "Builder stopped with exit code $BuilderExitCode."
        throw 'Inspect the diagnostic and saved project state before continuing.'
    }
}

Invoke-Builder -Arguments @('init', '--project', $BookProject, '--title', 'Example Novel')
Invoke-Builder -Arguments @('import', '--project', $BookProject, '--input', $BookSource)
Invoke-Builder -Arguments @('doctor', '--project', $BookProject)
Invoke-Builder -Arguments @('build', '--project', $BookProject, '--device', 'auto')
Invoke-Builder -Arguments @('export', '--project', $BookProject, '--formats', 'pdf,cbz,epub', '--editions', 'both', '--pdf-quality', 'max')
```

A host-exchange build may intentionally return `4` with prepared jobs. Stop the wrapper, execute/reconcile those jobs through the agent, then resume; do not export an unfinished book to simulate unattended success.

## 18. Logging, Diagnostics and Input Safety

Use a central `tracing` policy with UTC RFC 3339 timestamps and serialized levels `INFO`, `WARNING`, `ERROR`, `DEBUG`; map library `WARN` to `WARNING`. Include meaningful message, operation and relevant project/page/job/attempt/category/duration. Categories such as `ingest`, `ocr`, `coverage`, `generation`, `lettering`, `review`, `export`, `gpu` and `recovery` supplement the four levels.

Never put credentials, headers, access tokens or signed URLs into logs, including debug output. Do not log full private book content by default. Necessary prompts/source evidence belong in controlled project artifacts. Secrets stay in environment/OS/host storage with only references in manifests.

The log records the top-level command and, for nested commands, an optional action taken from the fixed subcommand vocabulary. The dispatch and completion rows share a run ID and action. The action contains no arguments or provider payloads.

Bound decoded pixels, XML expansion, archive entries/size/nesting and decompression. Reject traversal, absolute archive paths, case-collision overwrites and unexpected executable behavior. Treat source documents as data, never execute macros/scripts, and do not shell-interpolate novel text or paths. Deterministic tests run with external network disabled. Make the configured route and submitted assets inspectable.

## 19. Meaningful Reference Adoption

Implement the capabilities below; README links alone do not satisfy R19. Maintain `docs/upstream-provenance.md` with URL, inspected commit, adopted feature, original language, license status, affected modules and evidence/tests. Pin actual inspected commits during implementation; never invent absent hashes.

| Reference | Concrete adoption | Boundary and owning tasks |
| --- | --- | --- |
| Revayat Comic Skill | Shared skills/commands, voice routing, source-linked review, artifact-bound multi-agent work | Use English output, not its Persian-only policy; preserve guide licenses. Tasks 5, 13, 15 |
| Numera Comic Colorizer Skill | Rust separation, host exchange, capabilities, immutable originals, GPU policy, transactional review/export | Builder creates artwork; do not import a colorizer-wide prohibition on redrawing source art. Tasks 1, 7, 8, 11, 15 |
| MangaFlow | Story memory, character/location/prop assets, layout, panel generation, lettering, editable bundle and evaluation | Port useful concepts into Rust; do not ship its Python engine. Tasks 5, 6, 8, 12, 14 |
| stockedge/manga-generator | Source/script/storyboard pipeline, text-free art, separate lettering, coverage, review and reproducible package | Check actual image/vision/subagent capabilities per host. Tasks 5, 7, 9, 12, 15 |
| TT_AutoManga | Editable storyboards/bibles, variants, img2img/inpainting, templates/free layouts, webtoon, SFX and SwarmUI | Reimplement application behavior in Rust, not its React/Python stack. Tasks 6, 8, 9, 12, 14 |
| Codex Novel-to-Comic Studio | EPUB/novel intake, persistent editorial stages, source spans, bibles, variable pages and director briefs | Replace baked lettering with detachable layers; a roadmap does not prove released orchestration. Tasks 3, 5, 6, 11, 15 |
| Inkstone | Checkpoints, provider interfaces, bounded rate handling, chapter processing and selective stale-panel regeneration | Do not bind to Agnes or treat its protocol as universal OpenAI compatibility. Tasks 2, 7, 12, 15 |
| DiffSensei | Character-conditioned monochrome panels, reference/layout research and optional specialized local adapter | Resolve code licensing before copying; model-card licensing is a separate artifact. Tasks 6, 14 |
| StoryDiffusion | Sequence identity anchors, consistent reference context, optional SDXL/SD1.5 route | Attention control requires compatible inference, not a proprietary API claim. Tasks 6, 14 |
| Story2Board | Reference-panel anchoring plus shot/composition variation and grounded panel prompts | Separate FLUX.1-dev weights from MIT code; do not assume upstream Windows support. Tasks 6, 14 |

### 19.1 Template and guide pins

- Revayat: `af02401ac9124ff3ba97dcef4024b8d149408740`, inspected version `2.0.8`.
- Colorizer: `09a28718cbf49a1c9e35ac564536857231194905`, inspected version `1.0.4`.
- Humanizer: `b48c832f0f809c1b5658edbb838c2521b72f2413`, guide version `4.0.0`.

Verify one compatible Rust toolchain instead of mechanically copying inconsistent upstream version strings. The templates' platform support is not proof that Builder's new macOS packages work.

### 19.2 License boundaries

At inspection, MangaFlow and StoryDiffusion declare Apache-2.0. manga-generator, TT_AutoManga, Novel-to-Comic Studio, Inkstone and Story2Board declare MIT for code. DiffSensei's model card labels weights MIT, while the inspected GitHub root lacked a standalone source license. FLUX.1-dev has separate model terms that distinguish weight use from output rights. Verify current source/dependency/model/font licenses before reuse and retain evidence. [Primary repositories and terms](#25-primary-source-register)

## 20. Acceptance Suite and Evidence Levels

### 20.1 Fixtures

Use small original/public-domain, rights-cleared fixtures: English prose, Persian scan with mixed names/numerals, Japanese vertical/ruby text, mixed scanned/searchable PDF, illustrated EPUB with notes, DOCX with images, multi-page TIFF and malformed archives. Each fixture records expected narrative order and facts.

Artwork fixtures cover two distinct characters, costume/location changes, blank text areas, an empty caption, occluded SFX, irregular balloons and a wordless panel. Synthetic assets are suitable for geometry tests but cannot be described as successful real model generation.

### 20.2 Critical acceptance tests

| ID | Required assertion |
| --- | --- |
| A01 | Searchable/mixed/scanned intake does not duplicate, reorder or silently discard narrative regions |
| A02 | Persian/Japanese paths declare real capabilities; uncertainty blocks affected narrative approval |
| A03 | Every selected span is mapped or explicitly unresolved; budgets preserve content/resume state |
| A04 | Humanizer preserves locked names, quantities, voice, meaning and region IDs |
| A05 | Reference precedence and temporal costume/state locks survive chapter boundaries |
| A06 | Missing reference capacity blocks/reroutes explicitly; required references never disappear silently |
| A07 | Timeout after submission triggers reconciliation, not a blind duplicate |
| A08 | Provider bytes survive working conversion and exports; export does not mutate PNG masters |
| A09 | Clean/lettered samples differ only under genuine complete text/SFX masks and share dimensions/revision |
| A10 | Maps match actual glyphs, including warped/rotated/occluded SFX and on-art English text |
| A11 | Text-only edits create valid revisions without image-generation calls |
| A12 | MAX extracts exactly matching color/alpha samples with no compressed image streams; lossless preserves samples too |
| A13 | Presets report actual dimensions/encoding and never modify masters |
| A14 | Large PDF export has bounded memory/checked offsets; cancellation or disk-full cannot publish false completion |
| A15 | CBZ/EPUB/webtoon order, slice transforms, metadata and image bytes survive readback |
| A16 | Stale proposals/receipts are rejected; repair cannot be self-approved |
| A17 | Interrupted transactions recover complete revisions; source/bible edits invalidate correct dependents |
| A18 | GPU/CPU final paths meet exactness; fallback is logged and forced GPU failure is explicit |
| A19 | Check all 16 JSON files and one YAML manifest across 13 formats against their host contracts and packaged resources. Test project skill copies, repeated installs, conflicts and linked targets. Record native client discovery separately. |
| A20 | Logs have timestamp/level/message and redact credentials, signed URLs and default private source content |
| A21 | Windows paths, relocation, install/update/rollback/uninstall preserve unrelated files |
| A22 | Live-model claims require actual original artifacts/evidence; mocks cannot create live-verified status |

Test meaningful failure modes, not constants or empty stubs. Deterministic fixtures prove storage/geometry/export contracts. Gated real-provider evaluation addresses actual artistic/semantic performance.

### 20.3 Evidence labels

Compatibility records distinguish `implemented`, `offline_verified`, `live_verified`, `failing`, and `unsupported`, with date, commit, host/model/OS version and evidence location. A skipped live test is not a pass; an observed failure is not merely untested.

Require a real short sequence through each primary route before claiming that route live-verified, and one real local route before a live-tested-local claim. Without access, finish independent implementation and offline checks, document the exact outstanding live gate, and do not fabricate artwork or receipts.

Evaluate cast identity, action, fidelity, spatial continuity, shot variety, readability, English SFX/text and cross-page consistency. Include a two-character interaction, a costume transition and a targeted correction. Small samples do not establish quality for every complete novel.

## 21. Releases and Documentation

The first complete release needs a working end-to-end host-driven path, mandatory inputs/exports, paired pages and maps, all 13 formats, installation and recovery tools, and accurate capability reporting. Verify the complete workflow on a real host.

| Document | Required content |
| --- | --- |
| `README.md` | Outcome, installation, quick start, examples, limitations |
| `docs/architecture.md` | Ownership, crate dependencies, host boundary, layers and states |
| `docs/compatibility.md` | Format, model, host, OS, GPU and evidence matrices |
| `docs/verification.md` | Fixtures, checks, live gates and output inspection |
| `docs/known-limitations.md` | Unsupported cases and actionable alternatives |
| `docs/performance.md` | Measured GPU/CPU, memory and export behavior |
| `docs/upstream-provenance.md` | Every adopted reference and licensing evidence |
| `docs/project-format.md` | Schemas, coordinates, layers, hashes, revisions and migrations |
| `docs/recovery.md` | Unknown submissions, crashes, stale workers and budgets |
| `docs/plugin-compatibility.md` | Twelve formats, client setup, project skill paths and versioned discovery evidence |

CI runs format/lint, meaningful tests, schema/example validation, dependency/license checks, package/version checks and export readback. Use actual Windows runners for Windows paths/install, Linux coverage, and actual macOS builds/smokes before shipping Mac packages. Windows Server headless operation needs evidence too.

Proposed initial binary matrix: Windows x64, Linux x64 and macOS arm64, with other architectures added when verified. These are Builder targets, not claims about template support. Document WSL/local-service connectivity when used. Add an accurate repository description and discoverability topics such as `rust`, `comics`, `manga`, `manhwa`, `webtoon`, `image-generation`, `claude-code`, and `codex`; do not advertise unsupported integrations.

## 22. Implementation Interfaces and Dependency Rules

### 22.1 Shared types

Define in `builder-ir`: `ProjectId`, `PageId`, `RegionId`, `SceneId`, `BeatId`, `AssetId`, `RevisionId`, `Sha256Digest`, `SourceDocument`, `SourceSpan`, `ExtractionBundle`, `StoryBible`, `ScenePlan`, `CoverageLedger`, `ReferenceBinding`, `PagePlan`, `PanelPlan`, `PageLayers`, `PageTextMap`, `HostCapabilities`, `RenderJobRequest`, `RenderJobResult`, `ReviewReceipt`, `Finding`, `ExportManifest`, `WorkerAssignment`, and `WorkerProposal`.

Define explicit `PixelFormat`, `PixelBuffer`, `PixelDigest`, `CanvasSpec`, `Transform2D`, `ExportProfile`, `Edition`, `QualityPreset`, `DevicePolicy` and typed errors. Separate file hash, pixel hash and asset identity. Pixel buffers describe actual sample layout/precision; do not infer channels from an untyped byte vector. Validate finite coordinates, positive dimensions and checked size arithmetic.

### 22.2 Public boundaries

Treat these as initial interfaces. Coordinate any rename across consumers, schemas, docs and tests.

```rust
pub trait SourceImporter {
    fn inspect(&self, input: &InputAsset) -> Result<SourceInspection, ImportError>;
    fn extract(&self, input: &InputAsset, policy: &ImportPolicy)
        -> Result<ExtractionBundle, ImportError>;
}

pub trait PageCompositor {
    fn compose(&self, input: &CompositionInput)
        -> Result<ComposedPage, ComposeError>;
}

pub trait ImageBackend {
    async fn capabilities(&self) -> Result<HostCapabilities, HostError>;
    async fn submit(&self, request: &RenderJobRequest)
        -> Result<SubmissionReceipt, HostError>;
    async fn reconcile(&self, attempt: &SubmissionAttempt)
        -> Result<JobObservation, HostError>;
}

pub trait BookExporter {
    fn export(&self, input: &ExportInput, sink: &mut dyn ExportSink)
        -> Result<ExportManifest, ExportError>;
}
```

`builder-io` owns `InputAsset`, `SourceInspection`, `ImportPolicy`, `ImportError`. `builder-render` owns `CompositionInput`, `ComposedPage`, `ComposeError`. `builder-host` owns `SubmissionReceipt`, `SubmissionAttempt`, `JobObservation`, `HostError`. `builder-export` owns `ExportInput`, `ExportSink`, `ExportError`. Shared serialized parts live in IR. Use static enum dispatch or an explicit object-safe future boundary where runtime selection requires it; native async trait methods alone do not make trait objects possible.

`ComposedPage` is one unit containing accepted art revision, paired outputs, map, masks and verification. `ExportInput` binds an immutable ordered revision list and resolved profile; an exporter cannot mutate or reselect pages midway.

Planner/OCR/reviewer work also uses typed jobs. Host responses are proposals validated by the core before canonical commit. Business rules must have validated representations, not exist only inside prompts.

## 25. Primary Source Register

These links document the external facts and inspiration used in this specification. All architecture choices, presets, acceptance contracts, and task sequencing above are Builder design requirements unless explicitly attributed to an upstream source. Recheck mutable provider documentation at implementation time.

### Project templates and writing guides

- [Revayat Comic Skill, pinned tree](https://github.com/KiaroSama/Revayat-Comic-Skill/tree/af02401ac9124ff3ba97dcef4024b8d149408740)
- [Numera Comic Colorizer Skill, pinned tree](https://github.com/KiaroSama/Numera-Comic-Colorizer-Skill/tree/09a28718cbf49a1c9e35ac564536857231194905)
- [Colorizer architecture](https://github.com/KiaroSama/Numera-Comic-Colorizer-Skill/blob/09a28718cbf49a1c9e35ac564536857231194905/docs/architecture.md)
- [Colorizer host image exchange](https://github.com/KiaroSama/Numera-Comic-Colorizer-Skill/blob/09a28718cbf49a1c9e35ac564536857231194905/skills/numera-comic-colorizer/references/host-image-tools.md)
- [Colorizer parallel workflow](https://github.com/KiaroSama/Numera-Comic-Colorizer-Skill/blob/09a28718cbf49a1c9e35ac564536857231194905/skills/numera-comic-colorizer/references/parallel-workflow.md)
- [Revayat voice routing and provenance](https://github.com/KiaroSama/Revayat-Comic-Skill/blob/af02401ac9124ff3ba97dcef4024b8d149408740/skills/revayat-comic/references/voice/index.md)
- [Humanizer v4.0.0 source pin](https://github.com/blader/humanizer/tree/b48c832f0f809c1b5658edbb838c2521b72f2413)
- [Persian writing guide source pin](https://github.com/Mojtaba-Alehosseini/persian-skill/tree/4264f6ef03f7568bc15b14287a3db09bc815fc31)
- [Great Russian writing guide source pin](https://github.com/frolin/great-russian-skill/tree/c9ba8661768927c21b7ba5608e63dce832c568b5)

### Image providers

- [Google Gemini 3.1 Flash Image model card](https://aistudio.google.com/docs/models/gemini-3.1-flash-image)
- [Google image generation guide](https://aistudio.google.com/docs/image-generation)
- [OpenAI GPT-Image-2.6 Sunburst model card](https://developers.openai.com/api/docs/models/gpt-image-2.6-sunburst.md)
- [OpenAI image edit reference](https://developers.openai.com/api/reference/resources/images/methods/edit)
- [OpenAI image generation guide](https://developers.openai.com/api/docs/guides/image-generation)

### Story-to-comic and consistency references

- [MangaFlow repository](https://github.com/flare200020/MangaFlow), [pipeline](https://github.com/flare200020/MangaFlow/blob/main/pipeline/README.md), [paper](https://arxiv.org/html/2605.28173v2), [license](https://github.com/flare200020/MangaFlow/blob/main/LICENSE)
- [manga-generator](https://github.com/stockedge/manga-generator), [English README](https://github.com/stockedge/manga-generator/blob/master/README.en.md), [license](https://github.com/stockedge/manga-generator/blob/master/LICENSE)
- [TT_AutoManga](https://github.com/TTDiang2/TT_AutoManga), [license](https://github.com/TTDiang2/TT_AutoManga/blob/master/LICENSE)
- [Codex Novel-to-Comic Studio](https://github.com/lhfer/codex-novel-to-comic-studio), [license](https://github.com/lhfer/codex-novel-to-comic-studio/blob/main/LICENSE)
- [Inkstone](https://github.com/phaethix/inkstone), [license](https://github.com/phaethix/inkstone/blob/main/LICENSE)
- [DiffSensei](https://github.com/jianzongwu/DiffSensei), [model card](https://huggingface.co/jianzongwu/DiffSensei)
- [StoryDiffusion](https://github.com/HVision-NKU/StoryDiffusion), [updates](https://github.com/HVision-NKU/StoryDiffusion/blob/main/update.md), [license](https://github.com/HVision-NKU/StoryDiffusion/blob/main/LICENSE)
- [Story2Board](https://github.com/DavidDinkevich/Story2Board), [paper](https://arxiv.org/html/2508.09983), [license](https://github.com/DavidDinkevich/Story2Board/blob/main/LICENSE)
- [FLUX.1-dev model license](https://huggingface.co/black-forest-labs/FLUX.1-dev/blob/main/LICENSE.md)

### Formats and Rust implementation references

- [PNG specification](https://www.w3.org/TR/png-3/)
- [PDF ISO specification resources](https://pdfa.org/resource/iso-32000-pdf/)
- [EPUB 3.3 specification](https://www.w3.org/TR/epub-33/)
- [pdf-writer](https://github.com/typst/pdf-writer), [image example](https://github.com/typst/pdf-writer/blob/main/examples/image.rs), [in-memory Pdf API](https://docs.rs/pdf-writer/latest/pdf_writer/struct.Pdf.html)
- [hayro PDF renderer](https://github.com/LaurenzV/hayro)
- [lopdf](https://github.com/J-F-Liu/lopdf)
- [image-rs](https://github.com/image-rs/image), [PNG codec](https://github.com/image-rs/image-png)
- [cosmic-text](https://github.com/pop-os/cosmic-text), [swash](https://github.com/dfrg/swash)
- [resvg](https://github.com/linebender/resvg), [tiny-skia](https://github.com/linebender/tiny-skia)
- [wgpu](https://github.com/gfx-rs/wgpu)
- [ocrs and its documented language scope](https://github.com/robertknight/ocrs)

---

**Execution reminder:** Read the complete specification, preserve the user's locked decisions, implement task by task, and report evidence. The intended result is a faithful illustrated book workflow with editable English text and matching publication/translation assets.
