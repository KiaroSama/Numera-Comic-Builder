# Architecture

Numera Comic Builder runs as a portable Rust CLI. The host reads the indexed story, adapts it in English, requests illustrations and supplies editorial judgments. The CLI stores the evidence for those decisions, composes two editions from the same art and writes the publication files. Installing Builder alone does not give an account access to an image model or OCR service.

| Component | Responsibility |
| --- | --- |
| `builder-io`, `builder-core` | Import originals, index selected physical or logical pages, preserve source spans and review regions, and audit proposed coverage. |
| `builder-store` | Hash assets and publish immutable JSON revisions through a locked pointer. |
| `builder-host` | Validate job requests, check budgets and reference capacity, prepare provider-specific payloads, record ambiguous outcomes and accept original image bytes with a receipt. |
| `builder-render` | Copy original PNG art, paint balloon shells, shape English text with bundled fonts, rasterize layers and publish edition pairs with text maps. |
| `builder-delivery` | Verify the published snapshot by replaying lettering and effects. Write editable archives, paired PNG bundles and ordered webtoon slices. |
| `builder-export` | Write PDF, CBZ and fixed-layout EPUB from a selected revision. PDF presets govern delivery image encoding. |
| `builder-gpu` | Optionally compare decoded clean and lettered pixels with their coverage mask on an available compute device. |
| `builder-install`, `builder-mcp` | Validate package resources, install into an explicit directory, and expose scoped host operations through MCP. |
| `numera-comic-builder-cli` | Dispatch commands and record project settings, references, text edits, operational logs and revision-bound reviews. |

## From source page to published page

1. Import a one-based inclusive range. The source index keeps logical units and page locators specific to each format. A mixed or scanned page can need a receipt resolving several regions.
2. Run the planner to export a source worklist. A host prepares the English adaptation, identifies the cast and timeline, decides the page count and maps story beats back to the source. Audit the proposed plan and review its meaning against the actual pages.
3. Identify every character who will appear in the selected story and list the costume, age and physical state that applies in each scene. Gather source evidence, generate the required model sheets, then wait for visual review of the whole roster before starting any story panel.
4. Prepare each story image request with digests for the source, story bible, layout, approved cast sheets and ordered references. Submit through an available host or explicit local service. Accept the actual original with its result receipt.
5. Supply a composition manifest linking approved art and editable lettering regions. The compositor constructs the clean image, applies the text layer, and writes the lettered image and maps. Each book index names the exact revision of each page.
6. Verify the published pair, then visually check continuity, source fidelity, reading order and legibility. Recording review evidence binds that decision to the book digest. Export the approved edition and retain its index and receipts.

The critical trust boundary is the generation service. A requested route, a host-reported model ID and an independently verified provider response are different kinds of evidence. Image bytes establish what was delivered. An original receipt and upstream service metadata establish who produced it. [Job exchange types](../rust/builder-host/src/types.rs)

Rendering and export work without a network service once local inputs exist. The renderer is CPU based. Optional GPU verification reports its selected backend, tile counts and fallback reason. Exported pages preserve their original order even when the reading direction is right-to-left. [Project format](project-format.md)

## Character turnarounds and panel approval

For a character in a given story state, generate an actual model sheet with six inspectable views. Use a comparable scale for all three full-body views and keep both feet in frame. Choose the same visible side for the face profile and body side view. Keep the outfit, hairstyle, proportions, equipment and asymmetric features consistent across the sheet. A scene-specific change of outfit, age or physical state needs an identified variant.

| Subject | Required views | What the reviewer checks |
| --- | --- | --- |
| Face | Front, three-quarter, profile | The front is square to the viewer. The three-quarter angle shows facial depth and the far eye where anatomy permits. The profile clearly shows the contour of brow, nose, lips and chin. Match the hairline, distinctive features and apparent age to the source. |
| Whole body | Front, side, back | Show the figure from head to feet in all three views. The side is a true lateral view. The back shows rear hair, closures, straps and carried equipment. The same clothing layers, silhouette and sides of asymmetrical details carry through all views. |

Use the user's locked assignment first, then a confirmed illustration from the relevant story period, then the source description. An official publisher's matching edition or a creator-approved design can corroborate the illustration. An earlier adaptation can supply an otherwise unseen angle after checking age, clothing and physical state against the selected scene. Record a disagreement with its specific sources. Fill gaps with a generated design and mark the inferred details.

Register the original sheet, its digest and revision, six view regions, character and state IDs, source citations and the named artist or generation host. The reviewer inspects the actual views against those citations and records the decision and concrete observations for that digest. A rejected sheet stays in the project history with its defects and replacement revision. An earlier panel rendered before cast approval is a rejected production draft. Give the newly generated panel its own receipt tied to the approved references.

The host job gate checks the current approved sheets for the cast declared in each story image request. The coordinator separately checks that the roster covers everyone depicted and that all required sheets are approved before the first panel submission. A background-only preparatory image and a turnaround generation have distinct intents. After a sheet or cast state changes, review its replacement and check which panel receipts used the old revision. [Character sheet requirements](requirements.md#character-sheet-acceptance)
