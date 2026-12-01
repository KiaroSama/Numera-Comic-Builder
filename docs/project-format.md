# Project format

A project directory holds private source material, working decisions and generated files. A composed book directory is a portable snapshot for inspection or export. The CLI defaults to the project's `book/` directory and accepts an explicit output directory.

| Project path | Contents |
| --- | --- |
| `project.json` | Title, style, reading direction, English output, color mode, generation, review and export defaults. |
| `sources/originals/` | Byte-preserved imported source files. |
| `sources/extraction/current.json`, `sources/extraction/revisions/` | Pointer and immutable source indexes, with an inclusive selected range, locators, spans, illustrations and review regions. |
| `assets/sha256/` | Immutable content-addressed assets including imported illustrations or reference material. |
| `assets/cast/<sha256>.png` | Exact color, monochrome and sketch PNGs stored by file digest. A separate sheet registration digest binds view rectangles, origin, source records and appearance states. |
| `assets/assembled/<sha256>.png` | Native-scale grayscale page or panel assembly. Its returned receipt lists the source digest, crop and destination for each part. |
| `references/history/` | Revisioned references with character ID, role, digest, optional validity interval and lock flag. |
| `planning/source-work.json` | Worklist for external story planning. Span IDs connect the source to an editorial plan. |
| `jobs/host/ledger.json` | Cast revisions and reviews, prepared page plans, individual image requests, attempt numbers, provider handles, evidence class and result history. This private file may contain prompts or reference paths. |
| `reviews/history/` | Review receipts and repair events. Book digest and reviewer identify the applicable decision. |
| `logs/builder.jsonl` | Timestamped operational events emitted by the CLI in an initialized project. |

Stage a book from a row-and-panel layout with `layout --plan FILE`. Its returned composition can then be edited directly. [Complete layout and job examples](getting-started.md)

## Composition input

The asset paths are relative to the composition manifest. Page IDs and region IDs use ASCII letters, digits, hyphens or underscores. The order of the pages and regions determines the publication and lettering order. Bounds are in native source pixels. A minimal composition using a supplied text-free PNG looks like this.

```json
{
  "title": "The Water Clock",
  "reading_direction": "rtl",
  "dpi": 300,
  "pages": [{
    "id": "p01",
    "art": "art/page01.png",
    "source_pages": [1],
    "regions": [{
      "id": "r01",
      "kind": "narration",
      "text": "The clock stopped at dawn.",
      "x": 40, "y": 40, "w": 420, "h": 108,
      "source_pages": [1]
    }]
  }]
}
```

Use a canvas large enough to contain the region. Add `speaker`, `panel_id`, `tail_x` and `tail_y` where applicable. `source_span_ids` and `beat_ids` link the region to editorial evidence. Projected on-art SFX can specify a region-local 3×3 homography, a vertical bend, ink, an outline and a grayscale page-sized occlusion image. The compositor copies the occlusion into the revision. [Region types](../rust/builder-render/src/lib.rs) · [Effect types](../rust/builder-render/src/effects.rs)

Select a manga face per region with `font_face`. Available choices include `comic_neue_regular`, `comic_neue_bold`, `comic_neue_bold_italic`, `bangers_regular` and `kalam_bold`. Set `balloon_shape: "oval"` to fit a framed region inside an ellipse. The option works in normalized layout plans and in native-pixel compositions. The JSON text map and editable composition preserve the explicit choice. An on-art region such as `sfx` or `on_art_text` has no shell.

## Published snapshot

`book.json` is authoritative for page order, revision, dimension, paths and edition hashes. The embedded `composition` object points to editable resources inside the snapshot. Each page revision lives under `pages/<page-id>/revisions/<revision>/`.

| Revision file | Meaning |
| --- | --- |
| `art.png` | The unchanged PNG input used here. Any earlier provider original in another format belongs with the job. |
| `clean.png`, `lettered.png` | Paired editions preserving the same artwork and shell geometry. |
| `layers/text-mask.png` | An 8-bit coverage raster for all detachable lettering, including antialiased edges. Optional region-specific occlusions live in the same directory. |
| `text-map.json`, `text-map.md`, `text-map.csv` | Machine-readable placement evidence and two views for editors. The JSON carries font/glyph data, transforms, text, bounds and source references. |
| `manifest.json`, `index-entry.json` | Edition and map fingerprints, dimensions, pixel characteristics and the index record for the revision. |

Map coordinates start at the upper-left pixel and increase rightward and downward. The declared region `bounds_px` describes the layout rectangle. The ink's `raster_support_px` records `x`, `y`, `width` and `height` after effects. Its right and bottom edges are exclusive. It can extend beyond the layout rectangle. Font assets and their license are under `assets/fonts/` in the composed book.

The editable ZIP includes the current snapshot, a standalone `composition.json`, maps, masks, fonts and recognized supplementary plans if supplied. It excludes the private source novel, old revisions and provider credentials. A full project backup must also preserve the source, job ledger and editorial histories. [Recovery](recovery.md)

A layout can supply a `trim` of `[width, height]` on each page. The page override can retain a portrait opening, a narrower or broader authored composition or a double-width spread. Place panels by the reading order and preserve the original region coordinates. The renderer retains the raster bounds of each ready plate and the PDF writes the corresponding physical width and height at the book's DPI.

A panel in `geometry.panels` may have up to sixteen `visual_checks`. Use `identity`, `expression`, `posture`, `prop_state`, `reflection` or `art_effect` as `kind`. Give each entry a concrete single-line `note`. Set `anchor_required` for a check that depends on a different accepted shot and attach that exact accepted job and original through `geometry.anchor` and its continuity reference. The resulting provider request preserves those checks on whole pages and on their corresponding split panels. Review the resulting images for those visible details.
