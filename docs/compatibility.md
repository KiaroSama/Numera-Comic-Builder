# Compatibility

Compare the installed version's `--help` output and its actual host and hardware before beginning a book. Each part of the workflow has its own evidence. Opening an input, validating a host manifest and receiving a generated image are different checks.

## Input and language

| Source | Unit and behavior | What the reader checks |
| --- | --- | --- |
| Searchable, mixed or scanned PDF | Physical page number, one-based and inclusive. The index preserves original bytes, extracted spans, illustration occurrences and regions awaiting review. | Reading order, missing glyphs, image-only passages and repeated text from mixed layers. |
| EPUB, DOCX, FB2 | The importer uses format-specific logical units. EPUB follows its spine. | Compare chapter boundaries, ordering and presentation-only material against the source. |
| TXT, Markdown, HTML/XHTML, RTF | The source index retains the selected text and its original file. | Confirm section order, encoding, sidebars and footnotes. |
| JPEG, PNG, BMP, WebP, TIFF, image folders, CBZ and image ZIP | Individual images, ordered collections and TIFF frames can form the source pages. | Check order, rotation, transcription and whether an illustration contains story text. |
| Persian, English and Japanese sources | Unicode source text and reviewed OCR receipts can feed an English adaptation. The importer has a segmented-Persian PDF fixture. | Resolve script, dialect, right-to-left or vertical reading order and uncertain names against the original. |

The story range controls intake and coverage. The output can take more or fewer illustrated pages. DRM-protected or unsupported inputs need an authorized readable source. [Source adapters](https://github.com/KiaroSama/Numera-Comic-Builder/tree/2.3/rust/builder-io/src) · [Intake tests](https://github.com/KiaroSama/Numera-Comic-Builder/tree/2.3/rust/builder-io/tests) · [Native operator guide](getting-started.md)

## Hosts, image models and local workflows

| Route | Available interface | Evidence needed for a production claim |
| --- | --- | --- |
| Agent host with an image tool | The operator submits the prepared prompt and actual ordered reference images, then returns the original, request identity, dimensions and receipt. The built-in host route enforces at most five distinct references per request. | A successful response for that account and page. Record the reported model ID when available. |
| Google `gemini-3.1-flash-image` | Prepares `generateContent` with a documented native aspect ratio and resolution tier plus ordered inline images. An unsupported pixel size requires a replan. | A dated capability observation from the configured route and an authenticated submission with service evidence and the original. |
| OpenAI `gpt-image-2.6-sunburst` | Prepares generation or multipart edits with the native pixel size, PNG output and rendering quality. Both edges must be multiples of 16, with a maximum edge of 3840 px, a maximum ratio of 3:1 and 655,360 to 8,294,400 total pixels. | A dated capability observation from the configured route and an authenticated submission with service evidence and the original. |
| External local service | The CLI can submit a declared job to an explicit loopback URL. A separately managed bridge must implement Builder's protocol and reference ordering. | Actual service version, pinned workflow/checkpoint, accessible original and receipt for that job. |
| Pinned upstream planning tools | `plan --beat-brief FILE` resolves the Inkstone beat prompt against actual imported source spans. `jobs layout-template` scales the TT_AutoManga panel slots to the requested canvas. Optional StoryDiffusion prompt presets apply the selected style text to a real image request. | The returned source, template and prompt digests establish the plan or payload that was prepared. Generating artwork needs a separate image result. |
| DiffSensei or Story2Board recipes | `jobs brief --spec FILE --dialect diffsensei` or `story2board` resolves the prepared job, panel geometry and its declared subjects. DiffSensei exports call arguments with checked reference crops. Story2Board exports arguments with optional startup seed and a selected reference panel or accepted continuity anchor. For `geometry.art_only: true`, both recipes describe lettering reserves as text only; DiffSensei does not receive balloon-conditioning boxes. | Verify the specific installed workflow, model, reference capacity and output before assigning it a live result. |

Keep the exact generation original in its encoded format. The page assembler supports PNG, JPEG and WebP inputs, retains the original and uses a native-resolution working image. The final composition takes PNG page art. An already lettered image needs visual correction before it can supply a clean translation edition. [Typed image exchange](../skills/numera-comic-builder/references/image-jobs.md) · [Working image conversion](https://github.com/KiaroSama/Numera-Comic-Builder/blob/2.3/rust/builder-render/src/layout/original.rs) · [Adopted upstream work](upstream-provenance.md)

Live compatibility is specific to the provider account or local bridge that produced the result. The optional smoke workflow records the service response digest, requested and returned dimensions, cost evidence and visual review. [Authorized live smoke run](../skills/numera-comic-builder/references/image-jobs.md#authorized-live-smoke-run)

## Earlier project records

Open older editions with the existing inspection workflow. To publish again, recompose retained art and text when the verifier reports missing reader-text evidence. For an imported source, regenerate coverage against the current extraction and save both the report and exact plan in the composed book. Ask for a new editorial approval. Existing history remains available for comparison. [Recovery](recovery.md)

## Output and platform

| Surface | Behavior | Evidence |
| --- | --- | --- |
| Page editions | One source image, clean and lettered PNGs, detachable text mask, editable map, and content-addressed revision. | Native replay and visual review on the current book. |
| PDF | Low, medium and high JPEG delivery, sample-preserving lossless, and uncompressed MAX. The page image can have a separate alpha mask. | Inspect the actual exported file and samples for the selected preset. |
| PNG, CBZ, EPUB, webtoon, editable bundle | Single-page PNG, ZIP collections, ordered comic archives, fixed-layout EPUB and safe webtoon slicing with translated maps. | Read back page order, images, maps, slice positions and resource paths in the requested deliverable. |
| Windows and Linux | The CI target matrix has x64 and arm64 for both systems. Verify a named run and artifact before distributing a binary. | [Native CI](https://github.com/KiaroSama/Numera-Comic-Builder/actions/workflows/ci.yml) and [release channels](release.md). |
| Plugin and project skill discovery | Thirteen package formats and 13 project copy targets expose the Builder, Storyboard, Cast, Cast Renditions and Lettering skills. Native loader and schema evidence varies by host. | [Dated host tests and commands](plugin-compatibility.md). |
| CPU, optional wgpu | CPU performs native composition and export. GPU support applies to the exact page-pair comparison. | `doctor` inventories adapters. A completed `device-check` names the selected backend and executed tiles. [Performance](performance.md) |

The release matrix covers Linux and Windows. macOS, 32-bit systems, a particular Windows Server installation, and local GPU/model combinations require separate validation. [Verification](verification.md) · [Known limitations](known-limitations.md)
