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

[Build a book from a source file](getting-started.md)

## From source page to published page

1. Import a one-based inclusive range. The source index keeps logical units and page locators specific to each format. A mixed or scanned page can need a receipt resolving several regions.
2. Run the planner to export a source worklist. A host prepares the English adaptation, identifies the cast and timeline, decides the page count and maps story beats back to the source. Audit the proposed plan and review its meaning against the actual pages.
3. Identify every character who will appear in the selected story and list the costume, age and physical state that applies in each scene. For each panel, gather source evidence and generate the required model sheets for everyone who will appear. Start that panel only after reviewers accept the color, monochrome and sketch renditions of the applicable sheet revision for every depicted character. For whole-page generation, apply this rule to everyone in the page’s panels.
4. Prepare each story image request with digests for the source, story bible, layout, approved cast sheets and ordered references. Submit through an available host or explicit local service. Accept the actual original with its result receipt.
5. Supply a composition manifest linking approved art and editable lettering regions. The compositor constructs the clean image, applies the text layer, and writes the lettered image and maps. Each book index names the exact revision of each page.
6. Verify the published pair, then visually check continuity, source fidelity, reading order and legibility. Recording review evidence binds that decision to the book digest. Export the approved edition and retain its index and receipts.

The critical trust boundary is the generation service. A requested route, a host-reported model ID and an independently verified provider response are different kinds of evidence. Image bytes establish what was delivered. An original receipt and upstream service metadata establish who produced it. [Job exchange types](https://github.com/KiaroSama/Numera-Comic-Builder/blob/2.2/rust/builder-host/src/types.rs)

Rendering and export work without a network service once local inputs exist. The renderer is CPU based. Optional GPU verification reports its selected backend, tile counts and fallback reason. Exported pages preserve their original order even when the reading direction is right-to-left. [Project format](project-format.md)

## Character turnarounds and panel approval

For a character in a given story state, generate an actual model sheet with six inspectable views. Use a comparable scale for all three full-body views and keep both feet in frame. Note which side the profile shows so the next artist can place asymmetric details correctly. Keep the outfit, hairstyle, proportions, equipment and asymmetric features consistent across the sheet. A scene-specific change of outfit, age or physical state needs an identified variant.

| Subject | Required views | What the reviewer checks |
| --- | --- | --- |
| Face | Front, three-quarter, profile | The front is square to the viewer. The three-quarter angle shows facial depth and the far eye where anatomy permits. The profile clearly shows the contour of brow, nose, lips and chin. Match the hairline, distinctive features and apparent age to the source. |
| Whole body | Front, side, back | Show the figure from head to feet in all three views. The side is a true lateral view. The back shows rear hair, closures, straps and carried equipment. The same clothing layers, silhouette and sides of asymmetrical details carry through all views. |

### Sources and rendition provenance

A character sheet has a color rendition, a monochrome rendition and a sketch. All three belong to the same character, appearance state and revision. They share native dimensions, orientation and the six view rectangles. A reviewer compares eye lines, profiles, pose, silhouette, costume and asymmetric details at corresponding positions. Matching file dimensions alone cannot establish visual alignment.

Start with the user's locked assignment. Within that constraint, look for an authorized, accurately identified color reference from the relevant story period. A confirmed illustration from the work takes precedence over an earlier adaptation or a general description. Use the source text to check age, costume and physical state and to resolve details the artwork leaves unseen. Record the source, rights, applicable period, search result and any conflicts. An unverified color image has no authority over a confirmed monochrome illustration.

| Available authority | Material retained for the reviewed sheet |
| --- | --- |
| Period-appropriate color evidence | Retain the exact authoritative input PNG. Derive the monochrome rendition using BT.601 luminance weights on the encoded RGB samples, preserving native dimensions, 8- or 16-bit depth and any alpha channel. Retain a separately supplied or host-produced sketch with traceable provenance. Distinguish source-observed colors from other artist choices. |
| Only authoritative monochrome evidence | Retain its exact original PNG and hash. The host can supply a color companion anchored to that original. Identify the inferred hues and the generating job. Retain the matched sketch and its origin alongside both. |

Keep source illustrations and the finished turnaround distinguishable. If an illustration shows only one angle, the five other angles are reconstructions and need explicit review. A sketch must be a real image file. A supplied sketch needs its own rights record. A host-produced companion needs the accepted preparatory image job that used the corresponding authoritative source. The sheet records separate provenance and file digests for all three renditions. The private process notes identify which colors have source support. For a genuinely achromatic color design, record the source evidence in `source_selection.achromatic_reason`.

Use `cast register --sheet FILE` to register the six views and the source evidence. Use `cast review --receipt FILE` to bind a reviewer’s decision about all three renditions to the registration digest. `cast list` exposes the recorded revisions and identifies older single-rendition entries in `legacy_sheet_revisions`. The registration digest identifies the sheet and its versioned metadata. Each PNG also has a digest. Retain rejected materials, reasons and any replacement revision. A panel rendered before one of its depicted characters was approved remains a rejected draft.

The host job gate checks current approved sheet revisions for the cast declared in each story image request. The manga request uses the registered monochrome images. Only the selected reference PNGs count toward this route’s image limit. The coordinator compares the proposed composition with the per-panel roster and checks approval timestamps against each actual render start. A page can begin while a character appearing exclusively on a different page awaits review. A background-only preparatory image and a turnaround generation have distinct intents. After a sheet or cast state changes, review its replacement and check which panel receipts used the old revision. [Character sheet requirements](requirements.md#character-sheet-acceptance) · [Registration example](../config/adapters/cast.example.json)
