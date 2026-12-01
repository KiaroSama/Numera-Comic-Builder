# Numera Comic Builder repair verification

The source audit used main commit `18305035e627c05bab842e28e5d6e0a2ab7538af` with 22 successful checks. Use the workflow run for the repair commit to obtain its exact SHA, per-target jobs, native binaries and x64 performance artifacts.

[Audited commit](https://github.com/KiaroSama/Numera-Comic-Builder/commit/18305035e627c05bab842e28e5d6e0a2ab7538af) · [Repair build and measurements](https://github.com/KiaroSama/Numera-Comic-Builder/actions/workflows/ci.yml)

| Finding | Implementation and evidence |
|---|---|
| CB-01 | CLI and MCP final output paths use a typed current approval. The CLI fixture covers pending, changes requested and approved output. The MCP fixture uses a real composed and reviewed book. |
| CB-02 | The approval digest covers the composed book, current source and reference state, original assets, plans, maps and masks. Source-change and map-integrity checks exercise the stale boundary. |
| CB-03 | The provider payload tests exercise supported and rejected geometry, Google request aspect ratio and size, Sunburst size and quality, and preserved native original dimensions. |
| CB-04 | Owner budget configuration is revisioned in the locked book ledger. Tests cover nominal ID changes, sibling project isolation, retries, deadlines, parallelism and bounded or unknown cost. |
| CB-05 | Cache and staged revision readback verify the full image, lettering and manifest set. An incomplete immutable revision produces a specific error. Recompose retained inputs in a fresh output directory and request a new review. |
| CB-06 | Raster originals remain source-linked. Vector- and Form-XObject-bearing PDF pages record pending visual review and physical locators when inline art is not representable as a raster asset. |
| CB-07 | EPUB metadata covers and DOCX header and footer illustrations have a separate reference inventory. Bounded SVG originals and unresolved references remain visible for review. |
| CB-08 | Opt-in live smoke requests record the service handle, ordered references, dimensions, response digest, received original and cost evidence. Named hosted service or GPU runs require current credentials and separately recorded receipts. [Live smoke instructions](../skills/numera-comic-builder/references/image-jobs.md) |
| CB-09 | Native manga fonts, image-only plates, oval speech, independently shaped emphasis, outside-balloon SFX and panel-local continuity checks extend the existing paired-edition workflow. The varied-trim fixture verifies a portrait and a double-width spread. Visual comparison and private source-linked review remain necessary. |
| CB-10 | The renderer verifies and holds output directory handles and rejects pre-existing links. Linux and Windows directory validation fixtures exercise the boundary. |
| CB-11 | The final cast policy is confirmed. Six distinct views, required renditions and the human cast receipt remain the production workflow. A storyboard or preflight plan can be reviewed before generating finished art. |
| CB-12 | Four native targets remain in CI. The x64 native release jobs generate separate Windows and Linux edition measurements. The device comparison reports the backend used. Model-side GPU performance depends on the configured service. |

The supplied reference is distributed as raster pages. Its lettering credits and letter shapes support a CC Wild Words identification, with the exact publisher font version unconfirmed. Commercial font files are governed by the foundry license. The plugin bundles licensed Comic Neue, Kalam and Bangers assets, and carries their notices into editable bundles.

[Comicraft font licensing](https://www.comicbookfonts.com/pages/licensing) · [Bundled assets and licenses](upstream-provenance.md)

The offline CI jobs run the locked workspace and the focused host, source, rendering and delivery suites. Formatting, Clippy, Rustdoc, package integrity and the actual Gitleaks push job are separate checks. The real novel sample, rendered finding receipts, externally generated artwork, cost or account details, and final private PDF remain in the private project.
