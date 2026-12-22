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
| `reviews/history/` | Review decisions and repair assignments bind the book path, revision, dependencies and reviewer. An approved replacement records the active repair lineage. |
| `logs/builder.jsonl` | Timestamped, sanitized CLI events for an initialized project. Older entries are kept in a bounded rotation. |

Stage a book from a row-and-panel layout with `layout --plan FILE`. Its returned composition can then be edited directly. [Complete layout and job examples](getting-started.md)

## Reading FB2 locators

An FB2 element's `byte_range` addresses the decoded XML in UTF-8, after removal of the byte-order mark. It includes the opening tag and ends just after the closing tag. Decode the source first, then take the half-open byte range. Applying those offsets directly to a UTF-16 file selects the wrong text. The original file in `sources/originals/` retains its encoding and exact bytes.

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

Use a canvas large enough to contain the region. Add `speaker`, `panel_id`, `tail_x` and `tail_y` where applicable. `source_span_ids` and `beat_ids` link the region to editorial evidence. Projected on-art SFX can specify a region-local 3×3 homography, a vertical bend, ink, an outline and a grayscale page-sized occlusion image. The compositor copies the occlusion into the revision. [Region types](https://github.com/KiaroSama/Numera-Comic-Builder/blob/2.2/rust/builder-render/src/lib.rs) · [Effect types](https://github.com/KiaroSama/Numera-Comic-Builder/blob/2.2/rust/builder-render/src/effects.rs)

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

### Color evidence for page revisions

Starting in 2.2, a newly rendered page records `pixel_hash_version: 2` in its text map. Both edition hashes cover the pixel samples and their color interpretation. In particular, two PNGs with identical gray samples and different gamma values can look different. The renderer preserves explicit gamma and chromaticity when writing a new grayscale page. Verification checks the rendered page and the decoded PNG against the recorded evidence.

An unmarked page uses its original hash rules. Reopening an existing revision or restoring an unchanged editable archive keeps its old identity and files. A book can contain both earlier and new revisions. Webtoon exports carry the version for each new slice in `webtoon.json` and its local text map. A slice from a historical page remains unmarked.

To create a new rendering from an old input without disturbing an approved book, compose the source in a separate output directory and review the result there. Editing a version marker by hand invalidates the evidence.

### Final publication evidence

Source-free files can declare `"publication_mode": "manual"` in the composition. Use it for a manual book that carries page-number labels but has no imported source. Without an explicit mode, source-free editions with no source links remain eligible. A project with an imported source always follows source-linked publication.

The exact story mapping for an imported source is `plans/story.json` in the composed book. It names the source digest and maps each ordered page to retained source pages and spans. The matching `plans/coverage.json` comes from `plan --manifest`. A report includes its schema, extraction revision, selected range, normalized reading digest and the exact plan digest. Final approval recomputes the report and checks that the composed book has the same mapping. Reviewed transcriptions can replace earlier extraction spans while retaining their evidence.

Approval binds any recognized bibles and story, coverage or continuity plans copied into editable delivery. Adding, changing or removing one needs a fresh review. Screened reader-text evidence binds the exact text of each active region. Incompatible script and missing earlier evidence are visible in verification. The editor still checks English meaning and clarity. Each active text region must change a visible sample on the final page. The check accounts for fill, outline, clipping, occlusion, alpha and layer order. Empty translation balloons remain valid.

The editable ZIP includes the current snapshot, a standalone `composition.json`, maps, masks, fonts and recognized supplementary plans if supplied. It excludes the private source novel, old revisions and provider credentials. A full project backup must also preserve the source, job ledger and editorial histories. [Recovery](recovery.md)

A layout can supply a `trim` of `[width, height]` on each page. The page override can retain a portrait opening, a narrower or broader authored composition or a double-width spread. Place panels by the reading order and preserve the original region coordinates. The renderer retains the raster bounds of each ready plate and the PDF writes the corresponding physical width and height at the book's DPI.

A panel in `geometry.panels` may have up to sixteen `visual_checks`. Use `identity`, `expression`, `posture`, `prop_state`, `reflection`, `art_effect`, `panel_edge` or `acting_beat` as `kind`. Give each entry a concrete single-line `note`. Set `anchor_required` for a check that depends on a different accepted shot and attach that exact accepted job and original through `geometry.anchor` and its continuity reference.

Use `panel_edge` to specify a visible boundary and what it does for the reading path. For example, a coat continues past the lower rule into the paper, toward the person in the next shot. The frame coordinates still locate the shot and its lettering reserves. Use one whole-page original for any page with this check. The per-panel layout and local recipe routes cannot preserve its page-wide relationship. Use `acting_beat` to name a physical cause and what changes in response, such as an eye breaking contact or a hand shifting its weight. Hosted page and panel jobs and local shot prompts carry that cue. Use the ordinary host or loopback job payload when the model must receive the exact continuity image. The optional DiffSensei and Story2Board recipes forward the acting text.

## Review the accepted art

`jobs accept` retains the original and reports its SHA-256 and `planned_observations`. On the clean original, a different reviewer checks each planned panel edge and acting beat before lettering. Read the whole sequence at publication width and inspect the observed detail at native size. When an observation fails, repair the relevant job in a new page revision and review its original.

Write the actual request and original SHA-256 values, the reviewer ID and one observation for each listed panel and check into a JSON receipt. The check index starts at 1 within the panel's complete `visual_checks` list. The `region` uses normalized `[x, y, width, height]` on the original, measured from the top left. Choose a region that includes the visible evidence, describe what the reviewer saw and record whether it passed.

```json
{
  "request_sha256": "<exact request SHA-256>",
  "original_sha256": "<exact original SHA-256>",
  "reviewer_id": "art-editor",
  "observations": [
    {
      "panel_id": "right",
      "check": 1,
      "region": [0.25, 0.42, 0.35, 0.22],
      "passed": true,
      "note": "The coat crosses the lower rule and points toward the listener."
    }
  ]
}
```

```sh
numera-comic-builder --project BOOK --json jobs art-review --job JOB --receipt review.json
```

The receipt binds the reviewer’s notes to the exact original and request. The CLI validates hashes, matching observations and bounds. The reviewer judges the image. The native job assembly and continuity anchor routes require the receipt when either new check is planned, and assembly records its digest with the art. Legacy jobs keep their existing behavior.


### Projective lettering revisions

New warped pages include `effect_renderer: "normalized-projective-v1"` in the immutable text map. Their page revision ID includes this renderer identity. Pages without a text effect retain their existing IDs.

Earlier releases saved both original and normalized projection arithmetic under the same ID. When reading or recomposing an existing revision, the builder replays its complete mask, region bounds and lettered pixels against the saved evidence. Publication uses the matching projection when checking text on the final PDF. Recomposition keeps a matching historical revision and approval. An unchanged editable archive carries the source revision, both edition images and their hashes. Composing its `composition.json` into an empty directory reproduces that edition, including the bytes of its book index. Editing the composition or its artwork creates a new revision for each changed page. A different book location or changed publication evidence requires its own review.

## Scene review and storage

Run `numera-comic-builder --project book --json scene-report --storyboard book/storyboard.json` to inspect individual facts alongside structural coverage. A panel can map a passage while leaving a detail unresolved. Keep this report private because it includes the fact text.

For an optional review, pass `--reviews book/fact-reviews.json`. Supply a JSON array. Copy `fact_id`, `panel_id`, `source_sha256` and `page_sha256` from each relevant row. Add `reviewer`, `disposition` and a `note`. Choose `depicted`, `paraphrased`, `intentionally_omitted` or `unresolved`. Explain intentional omissions. If a courier asks for two bell strokes and the panel shows only the bell, mark the number of strokes unresolved until a reviewer accounts for it. Changed source evidence or a changed page can make a judgment stale. This report grants no approval and assigns no fidelity score.

Run `numera-comic-builder --project book --json storage-report` for a read-only inventory. `logical_bytes` counts each managed path. `unique_digest_bytes` counts identical content once. `known_physical_file_bytes` counts the length of each identified file once, even if several names share it. These totals do not measure allocated disk blocks. `unknown_physical_logical_bytes` records paths without a reliable identifier. Check retention references and anomalies before drawing conclusions. Duplicate content can still be required by separate revisions. The report never deletes files.

## Reviewed image descriptions for EPUB

For a fixed-layout EPUB, put optional page descriptions in `plans/epub-descriptions.json` under the selected book before final editorial review. Each entry applies to one image in one edition. Keep `clean` descriptions independent of the lettered edition, and check them for dialogue that should stay out of the clean book.

The file contains `schema_version` set to `1` and a `descriptions` array. Each entry has an `author`, a `description` object and an optional `review`. For example, a description of a clean page can read “Two friends meet on the station platform.” Use these fields to bind it to a real page.

| Field | Value |
| --- | --- |
| `page_id`, `revision` | Current page ID and revision from the composed book |
| `edition`, `image_sha256` | `clean` with the clean image digest or `lettered` with the lettered image digest |
| `language`, `reading_direction` | `en` and the book’s current direction |
| `text` | Nonblank description of this exact image |

A different reviewer checks the image, text and reading order. Record the reviewer’s name in `review.reviewer`, their decision in `review.decision`, and a copy of the entire reviewed object in `review.description`. Only `approved` with an exact match can replace the page title in the image’s alternative text. An absent, stale or unapproved description falls back to the title. Correct a malformed file or duplicate page and edition before export. Editing the file changes the publication evidence, so run editorial review again.

Inspect the exported XHTML, page order and navigation. Listen to both editions in a screen reader, checking the sequence, repeated titles and any accidental dialogue in the clean edition. Passing markup checks alone cannot establish accessibility.
