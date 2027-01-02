# Build a book

Start with the extracted release for your operating system. Its executable is `bin/numera-comic-builder` on Linux and `bin/numera-comic-builder.exe` on Windows. The commands below use the name `numera-comic-builder` on PATH. Use a separate working directory for each book and keep originals and review records there. [Installation and host setup](plugin-compatibility.md)

## Run from an agent or script

Use the same CLI for each book. For an existing project, pass its directory explicitly and add `--json` for compact results on stdout.

```sh
numera-comic-builder --project /absolute/path/to/book --json inspect
numera-comic-builder --project /absolute/path/to/book --json jobs list
```

Check the exit status and read stderr separately. An invalid command line can write plain text to stderr and leave stdout empty. `verify` uses exit status 5 for inconsistent book content and 6 for a file I/O failure. `build` and `resume` can return a JSON review result with exit status 4 when a current editorial approval is pending. Run `numera-comic-builder --help` for all commands or add `--help` to a command for its arguments.

Use `inspect --book book/proof` to read a custom composed output, and `storage-report` for a read-only inventory of the project's retained files.

To connect an MCP client that uses the `mcpServers` format, save the following entry in its configuration. Replace both paths with the absolute paths on the machine that runs the client. On Windows, use the `.exe` and escape any backslashes in JSON.

```json
{
  "mcpServers": {
    "numera-comic-builder": {
      "command": "/absolute/path/to/install/bin/numera-comic-builder",
      "args": ["--project", "/absolute/path/to/book", "mcp", "serve"]
    }
  }
}
```

The stdio connection offers four read-only tools by default. Use `doctor` for capabilities, `inspect` for project state, `verify` for the composed book and `prepare_export` to preview a filename, edition and quality. To enable `export`, append `"--export-root", "exports"` to `args` after creating that directory within the selected project. Use the CLI and the installed skills to import sources, edit the project, and manage image jobs. Ask the human to approve the current cast packet before starting story artwork. [Installed skills](../README.md#choose-an-agent-skill)

An MCP export name uses a stem of 1–96 ASCII letters, digits, hyphens or underscores and one lowercase extension (`.pdf`, `.cbz`, `.epub`, `.zip`, or `.png`). Separators, extra dots and reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM0`–`COM9`, `LPT0`–`LPT9`, in any case) are rejected. Export webtoon bundles through the CLI. The preview reports eligible requests, a disabled export route, name collisions, pending approval or an incompatible format. It creates no files. Actual export checks permission, approval and filename availability again.

Use a separate export directory. A path inside the book's reserved working files, such as `book/plans/`, fails the destination check during both preview and export. If the preview reports that error, change the configured export root before retrying.

MCP accepts newline-delimited input messages of up to 1 MiB. The result limit is 1 MiB of UTF-8 tool text before the JSON-RPC envelope adds its own escapes. Oversized results return a short tool error and the session stays open.

## Import and adapt

```sh
numera-comic-builder --project book init --title "The Water Clock" --style manga --direction rtl
numera-comic-builder --project book doctor
numera-comic-builder --project book import --input source.pdf --first 1 --last 4
numera-comic-builder --project book inspect
numera-comic-builder --project book plan
```

For a downloaded build, `doctor` reports the package version, publisher, source repository and Git commit in addition to the available devices. Compare `source_commit` with the commit recorded on its CI run or release. Source builds that omit the build commit return `null` for that field.

The inclusive range counts physical PDF pages, including covers. Adjust the format, range, reading direction and eventual number of manga pages for the material at hand. The worklist in `book/planning/source-work.json` contains source page locators and span IDs. Use the host’s source-reading and language tools to resolve uncertain reading order or scans, then write the English beats, cast, scene changes, unresolved facts, panel actions and dialogue. To audit coverage, run `plan --manifest book/story-plan.json` with an ordered `pages` array. Each page has an `id`, its `source_pages` and the actual `source_span_ids` from intake. Review unmapped spans and compare the adaptation to the source. Inspect the review regions on illustrated pages, including pages that already have a heading or paragraph. Use the region ID from the current index when submitting OCR. Review each image occurrence, even when two scans share the same bytes. On a Word part containing only floating drawings, classify the images first. If a scan supplies text, its reading-order check appears. A part consisting entirely of confirmed illustrations or blank images needs no second decision. Reimport an older Word project once to refresh that worklist while retaining its accepted receipts. Accepted image text appears at its position in the document regardless of which receipt arrives first. On an older project with one reading for several scans, the first independent transcription retires that combined reading. Complete the reopened image decisions against their own scans. EPUB ruby places the base text in a reading candidate and retains the attached reading separately for review. [Source and project formats](project-format.md)

For a commercial manga, plan the color cover and one or two color introductions before the monochrome story. Set a chapter opening once, group panels by the beat and plan the ending around the last event in the chosen source. Credits and other extras follow the story. [Opening, layout and ending](../skills/numera-comic-builder/references/story-and-style.md#plan-the-opening-story-and-ending)

## Adapt with a planning template

To prepare a source-grounded beat prompt, put the current source SHA-256 and selected span IDs in a JSON file. The CLI reads the actual span text from the immutable source index and returns the template and prompt digests. Give the resulting prompt to the host, then check proposed essential beats against the source. The project can also validate the storyboard’s beats, facts, character continuity and panel approvals.

```json
{"source_sha256":"<source index's source digest>","span_ids":["<indexed span ID>"]}
```

```sh
numera-comic-builder --project book plan --beat-brief book/beat-input.json
numera-comic-builder --project book plan --storyboard book/storyboard.json
numera-comic-builder --project book jobs layout-template --template hero-br-wide --width 600 --height 900 --direction rtl
```

The layout command returns native pixel rectangles, source slots and the catalog hash. Transfer the desired rectangles to the page specification. Additional layouts are `hero-br-4` and `hero-splash`. A stored image request can select the optional prompt preset `storydiffusion_line_art` or `storydiffusion_comic_book`. An adapter recipe for a prepared job is available through `jobs brief --spec FILE --dialect diffsensei` or `story2board`. The recipe still requires a compatible external runner, appropriate weights and real result evidence. [Stage workflow](../skills/numera-comic-builder/references/story-and-style.md) · [Image-job contract](../skills/numera-comic-builder/references/image-jobs.md)

## Approve the cast visible in each panel

Find an authorized reference that matches the period, costume, age and physical state. Start with the user’s locked assignment and the illustrations for the relevant part of the work. Look for an era-accurate color reference from the creator, publisher or another authorized source. Record where you looked and what the source actually establishes. If only an authoritative monochrome reference exists, retain that file and identify any colors the host infers.

If the character has no reliable visual reference, use the text to establish their occupation, rank, duties and behavior in the selected scene. Cite the passages and use them to choose suitable clothing, equipment, posture and expression. Mark unknown details and adaptation choices in the brief. Review the result against it before requesting the other renditions. [Source-based character brief](../skills/numera-comic-cast/SKILL.md#design-from-prose-when-visual-evidence-is-missing)

For a character who changes clothes or physical condition, record which appearance belongs to each scene. Use story time for flashbacks and make one reference plan per look. Each native atlas has one set of six images. Register materially different atlases under distinct cast IDs, keep their shared identity in the story plan, and bind the exact appearance in each panel. If incompatible looks remain plausible, show the choices and source context to the user and wait before creating the affected images. [Scene appearance selection](../skills/numera-comic-cast/SKILL.md#choose-an-appearance-for-each-scene)

Have the artist prepare three renditions of the same turnaround. Each must show face front, three-quarter and profile views, and head-to-foot body front, side and back views. Use the same scale, ordering, outfit and six crop rectangles across all three native-size images. Keep the sourced illustrations separately from any newly drawn poses. [Registration example](../config/adapters/cast.example.json) · [Source and visual review criteria](architecture.md#sources-and-rendition-provenance)

1. **Choose the authoritative input.** Set `source_selection.authority` to `color` or `monochrome` and record the relevant era and source evidence. Each input view’s `path` and `sha256` identify its authoritative PNG. A single atlas PNG can supply all six views through distinct normalized rectangles.
2. **Prepare the other renditions.** For color authority, provide an RGB or RGBA PNG and omit the view’s `color` companion. The CLI retains the original and derives monochrome at native resolution and bit depth, with the same alpha samples. For monochrome authority supply an accepted host-generated color companion. Document the hues the source leaves uncertain. A genuinely achromatic approved design can carry a specific `source_selection.achromatic_reason`. Monochrome source art may use an RGB container when its visible pixels are neutral. In both cases supply an actual sketch PNG. A supplied sketch needs its own rights evidence. A host-created rendition needs its accepted preparatory job ID and the exact reference image digest. Use the authoritative original for colorization. A sketch can reference this turnaround’s original, color or monochrome image.
3. **Record the pose map and review.** Each view uses normalized top-left `[x, y, width, height]`. Preserve the same geometry in each rendition, including the far face angle and the back of the outfit. The file hashes establish which images were submitted. Visually compare the faces, clothes and pose alignment before approval.

The following fragment illustrates one view when monochrome is the authority. Use real paths and returned job IDs. Repeat for the other five named views in the complete registration document.

```json
{
  "view": "face_front", "rect": [0, 0, 0.33, 0.40],
  "path": "references/keeper-mono.png", "sha256": "<exact original PNG digest>",
  "color": {
    "path": "references/keeper-color.png", "sha256": "<color PNG digest>",
    "origin": "host_colorized", "source_sha256": "<exact original PNG digest>",
    "job_id": "<accepted color job>"
  },
  "sketch": {
    "path": "references/keeper-sketch.png", "sha256": "<sketch PNG digest>",
    "origin": "host_sketch", "source_sha256": "<exact original PNG digest>",
    "job_id": "<accepted sketch job>"
  }
}
```

Use a `character_sheet` preparatory request to produce a host companion. Set its `cast_ids` to the single character ID and include the actual source PNG for that companion in the ordered references. Follow the generation and acceptance steps below before attempting to register the returned companion. For a permitted, pre-existing sketch, use `origin: "supplied_sketch"`, link the sketch through its source and rights record, and omit `job_id`. Preserve original bytes during any transfer.

```sh
numera-comic-builder --project book cast register --sheet book/traveller-sheet.json
numera-comic-builder --project book cast review --receipt book/traveller-review.json
numera-comic-builder --project book cast list
```

Use the returned registration `sheet_sha256` in the review JSON and later panel bindings. For each view, `variants.color`, `variants.monochrome` and `variants.sketch` record an immutable path, the file digest, the source digest and the origin. Host-generated entries also record the job and request digest. The registered view’s primary `path` and `sha256` point to its monochrome PNG. The review carries `project_id`, `cast_id`, `revision`, `sheet_sha256`, `reviewer_id`, `decision`, `reviewed_renditions` and specific `notes`. Inspect all three renditions and list `["color", "monochrome", "sketch"]` when accepting the sheet. Use the recorded monochrome reference for this manga route. Keep rejected originals and correction reasons in the private project.

## Reuse supplied character photos

Add each original to the private project. Use the resulting SHA-256 to locate it in `assets/sha256/`. The command retains the original encoded bytes.

```sh
numera-comic-builder --project book reference add --character traveller --input traveller-front.jpg --locked
numera-comic-builder --project book --json cast reference-plan --manifest book/traveller-photos.json > book/traveller-coverage.json
```

Use the same machine ID for `reference add`, `cast_id` and `cast_ids`. An ID contains 1 to 128 ASCII letters, digits, periods, underscores or hyphens. The standalone IDs `.` and `..` are reserved. Keep display names such as `旅人` in the sheet's `identity` text.

If an older registry lists an unsupported ID, select an unused machine ID and rekey the exact old value.

```sh
numera-comic-builder --project book reference list
numera-comic-builder --project book reference rekey --from '旅人' --to traveller-1
```

Rekeying saves a new registry revision with the same original images, roles and lock windows. The old revision stays in history. Update affected cast manifests to use the new ID. A reference override remains scoped to its exact drawing request and registry revision.

Locked identities apply before a job is prepared or submitted. A timed lock uses inclusive positive integer `--from` and `--until` values. Set `story_position` in the job specification (or page base) for the corresponding position in your plan. Supply the locked image with an identity role or use a registered rendition whose accepted ancestry leads to it. An operator can record a scoped exception with `reference override --manifest REQUEST --human-id ID --reason TEXT`. It applies to that request and current registry revision.

The reference manifest needs `project_id`, `cast_id`, `revision` and an `images` array. Each image supplies its project-relative `path`, `sha256`, a source `locator`, its `role` and any observed `views`. Each observed view has a native top-left `rect_px: [x, y, width, height]`. A full-body front photograph may also support a face-front crop if the face is legible. Leave `views` empty on a photo that supplies supporting details without a confirmed view.

Use the six standard names `face_front`, `face_three_quarter`, `face_profile`, `body_front`, `body_side` and `body_back`. They can come from individual images, distinct crops in one sheet, or both. Only images with the `identity` role (the default when omitted) can satisfy turnaround views. Supporting costume, pose, location, prop and style crops remain in the source inventory but never fill identity angles or take priority over identity images. Put the best matching story-period identity reference first if more than one has the same view. `reuse_complete` means all six views were supplied and can be used without a new turnaround. `complete_missing` lists the missing angles. Generate only those angles with the supplied photos as evidence. Pass the selected view's `working_path`, `working_sha256` and normalized `rect` into cast registration. For PNG these point to the original. For JPEG and WebP they identify a lossless PNG of the decoded, unrotated original pixels. Keep the original and the working PNG together and show which details had to be reconstructed.

## Ask the human to approve the cast

Once the cast sheets are ready, make one packet for the selected story and its entire planned cast. The scope JSON needs `project_id`, `source_sha256` from the native source index, and `cast_ids`. For a multi-state sheet, set `state_ids` for that cast ID to the array of states the human will see. Set `cast_ids` to an empty array when the selected story has no characters.

```sh
numera-comic-builder --project book --json cast approval-packet --scope book/cast-scope.json > book/cast-packet.json
```

Show the actual six-view files in the packet, the source references, the appearance states and which details were reconstructed. Ask the human to approve or reject that exact packet. The internal cast reviewer checks the images before this step. The human decides whether the comic may use them. Wait for an explicit answer before preparing any story page or panel, including an establishing page with no people.

To prepare an offline gallery of the exact packet, run `numera-comic-builder --project book cast gallery --scope book/cast-scope.json --output cast-gallery.html` with the same scope used for approval. A saved approval packet can also be supplied through `--scope`. The output is relative to the project and must stay inside it. The gallery embeds the verified renditions and packet digest for human review. Record the human decision separately.

Record an actual human answer with `cast human-approve --receipt FILE`. The receipt repeats the scope fields and supplies the returned `packet_sha256`, the actual `human_id`, `decision` (`approve` or `reject`) and `evidence` from the human's response. Reissue the packet and ask again if the source, selected state or any sheet in it changes. Keep the sources and response private.

## Plan image requests against the host's capacity

Create a page specification such as the one below. Replace bracketed values with actual source, bible, layout and registration digests and actual host capability evidence. The canvas is in pixels. Panel rectangles are top-left `[x, y, width, height]`. The first panel here is on the right because the scene reads right to left.

```json
{
  "base": {
    "job_id": "clock-p01", "project_id": "clock", "chapter": "ch01",
    "scene": "courtyard", "page": "p01", "revision": 1,
    "intent": "story_page", "cast_ids": ["traveller"],
    "provider_id": "host", "route_model_id": "host-image-tool",
    "source_sha256": "<source digest>", "bible_sha256": "<approved bible digest>",
    "layout_sha256": "<approved drawing plan digest>",
    "prompt": "An empty courtyard at night, followed by the traveller arriving at the stopped clock. Monochrome. Keep the artwork free of words.",
    "canvas": {"width": 1024, "height": 1024},
    "budget": {"book_images": 12, "chapter_images": 6, "max_attempts": 1},
    "capabilities": {"reference_inputs": "supported", "max_references": 5,
                     "evidence": "<dated observation for the actual host route>"}
  },
  "fit": "exact",
  "panels": [
    {"id": "yard", "rect": [512, 0, 512, 1024],
     "prompt": "The empty courtyard in moonlight.", "cast_bindings": []},
    {"id": "arrival", "rect": [0, 0, 512, 1024],
     "prompt": "The traveller looks up at the clock. Her rain cloak is still wet.",
     "cast_bindings": [{"cast_id": "traveller", "state_id": "courtyard-rain",
                        "revision": 1, "sheet_sha256": "<accepted registration digest>"}]}
  ]
}
```

Use the same project ID in the sheet, review and request. Shared references go in `base.references`; extra scene references go in the relevant panel. Cast bindings resolve the current sheet originals. Keep the approved character's images on each panel where that character appears.

```sh
numera-comic-builder --project book jobs preflight-page --spec book/page01.json
numera-comic-builder --project book jobs prepare-page --spec book/page01.json
numera-comic-builder --project book jobs list
```

Preflight reports the selected mode, capacity, plan ID, parts and requests. Preparation persists the plan and jobs. The built-in host route carries up to five distinct images per request. Supply a lower cap if the active route supports fewer. Each verified image occupies one slot even when multiple roles use the same bytes. The UTF-8 limit includes the constraints, style and cast or layout instructions in the final prompt. When the whole-page references exceed capacity or the combined drawing prompt exceeds 64,000 UTF-8 bytes, the planner tries separate panel requests. Each panel keeps its full drawing prompt and ordered references. Each request must fit the prompt, route and budget limits. A page-wide crop or a planned panel edge can require one original for the whole page. If a single panel exceeds the limit, use the diagnostic to revise that panel's prompt or staging. If an updated planner would split a saved plan differently, assemble any output you need from its accepted originals before preparing a higher page revision with new job IDs. Preparing that revision supersedes the earlier plan for assembly. Its accepted original images remain in the project.

Set `base.preserve_color: true` on the cover and other color pages. Write a color prompt for those jobs. The planner forwards the matching approved color references and native assembly retains RGB. For a standalone `layout` plan, set `preserve_color: true` on the corresponding page. Default pages use grayscale. Use the same color description for art combined into a color page. RGB layout composites translucent artwork onto the selected page background. Native monochrome layout converts color to grayscale intensity and composites that intensity onto white, retaining the highest source sample precision, even when the selected page background is nonwhite. Both archive the original files. For PDF delivery, use untagged RGB, sRGB or an RGB ICC profile. PNGs with only custom gamma or chromaticity tags need explicit color normalization before PDF export.

## Generate, reconcile and accept original images

For every returned job ID, inspect its request and ordered references. Use the image-generation tool available in the host to submit the actual images and prompt. For an explicitly configured compatible local service, use `jobs submit-local --job JOB_ID --endpoint URL`. It accepts a loopback endpoint. No external model weights ship in the release.

For a story request with `geometry`, set `art_only: true` on that object. In a page specification this is `base.geometry.art_only`. The native `jobs payload` tells the model to leave continuous scenery or paper in each `dialogue` reserve. It carries that instruction into split panels. Draw the speech balloons, captions, text and sound effects during composition. Open the returned art and check every reserve for generated balloon outlines or lettering before accepting it for layout.

For a host-managed submission, record the submission intent before sending, and reconcile the returned handle and later status with `jobs reconcile --job JOB_ID --observation FILE`. Include the native request SHA-256, the numbered `attempt`, the state and any provider handle. The first submission is attempt 1. After a confirmed failure, the next submission intent and its follow-up events use the next number. After a timeout, reconcile that same operation before starting another attempt. Save the actual returned original bytes. The result receipt includes request digest, attempt, provider/route, evidence class, original flag, file digest, dimensions and ordered reference digests. Report the canonical model only when the service supplies it. [Image exchange](../skills/numera-comic-builder/references/image-jobs.md)

```sh
numera-comic-builder --project book jobs accept --job JOB_ID --receipt result.json --original original.png
numera-comic-builder --project book jobs page-assets --plan PLAN_ID
numera-comic-builder --project book jobs assemble-page --plan PLAN_ID
```

Replace the IDs with values from preparation. Repeat acceptance for all parts. If the result includes `planned_observations`, submit the [art review receipt](project-format.md#review-the-accepted-art) before running `page-assets`. That command rechecks accepted originals, cast bindings and required art observations. `assemble-page` returns the page’s project-relative `art` and `sha256`, native destination rectangles and a trace back to the parts. `exact` requires the native dimensions to fit exactly. `contain` centers an image that fits inside its destination. `cover` requires an explicit source crop. These operations preserve native pixel scale. Check that the visible cast, event, time of day and composition agree with the script before lettering. Retain the actual image and a decision for each rejected or repaired revision.

## Place editable lettering and export

Place the following JSON in `book/layout-plan.json`. Use the actual art path and digest returned by assembly. This example keeps a 96-pixel caption band below the 1024-pixel artwork. A book can use multiple rows, separate native-size panel images, header and footer bands, or on-art lettering. Regions use normalized positions inside their named space. The generated composition records their final pixel bounds.

The native revision keeps `art.png` as the immutable unlettered master. The compositor builds `clean.png` with empty balloon shapes and `lettered.png` with the same shapes and the finished text.

Before translating or reviewing any translation, load all four packaged writing skills via the [writing and translation workflow](../skills/numera-comic-builder/references/voice/index.md). Use the bundled Humanizer guide to turn translated dialogue into spoken English. For manga, choose `comic_neue_bold` for speech, `comic_neue_regular` for a whisper and `comic_neue_bold_italic` for thoughts or emphasis. Use `bangers_regular` for impact lettering and `kalam_bold` for handwritten captions. Set `balloon_shape: "oval"` on speech or whisper regions to fit text inside an oval shell. Read the finished pages at reading size before approving the layout. [Lettering skill](../skills/numera-comic-lettering/SKILL.md)

```json
{
  "title": "The Water Clock", "reading_direction": "rtl", "dpi": 300,
  "trim": [1024, 1120], "pages": [{
    "id": "p01", "source_pages": [1], "source_span_ids": ["<retained span ID>"],
    "rows": [{"caption_height": 96, "panels": [{
      "id": "wholepage", "art": "assets/assembled/<actual digest>.png",
      "sha256": "<actual digest>",
      "regions": [{"id": "dawn", "kind": "narration", "space": "caption",
                   "rect": [0.04, 0.05, 0.92, 0.90],
                   "text": "The water clock had stopped.", "source_pages": [1]}]
    }]}]
  }]
}
```

```sh
numera-comic-builder --project book layout --plan book/layout-plan.json --out book/layout
numera-comic-builder --project book compose --manifest book/layout/composition.json --out book/book
numera-comic-builder --project book verify
```

For an imported source, place the ordered adaptation mapping at `book/book/plans/story.json`. Include the current `source_digest` and the same page IDs, source page numbers and retained span IDs as the composed book. Create the plans directory before writing these files. Generate the coverage report from that exact plan.

```sh
numera-comic-builder --project book --json plan --manifest book/book/plans/story.json
```

Save the JSON output to `book/book/plans/coverage.json` only after the command succeeds. Redirecting directly to an existing report can erase it before the audit starts.

Run `review` after writing coverage and resolving pending regions and unmapped source text. A source-free composition follows the same editorial approval process without source plan files. If using `--out book/proof`, write both files under `book/proof/plans/` and pass `--book book/proof` to verify, review and export. Build or resume with incomplete coverage returns `needs_coverage` and exit status 4, with the selected book, reason and next command. Record `repair --finding ID --worker ID` before changing an edition. Another person must review its replacement. Changes to approved supplements need a fresh review.

Copy the current `book_digest` and `dependency_sha256` from `review` into the review file once `coverage_ready` is true. Submit a receipt with the same `reviewer` and an `observations` array of specific nonblank strings or objects with a nonblank `note` or `observation` string. Verify the paired editions and visually check each page before recording approval.

```sh
numera-comic-builder --project book review
numera-comic-builder --project book review --reviewer EDITOR --decision approved --evidence book/review.json
numera-comic-builder --project book export --edition lettered --quality lossless --output delivery/reader.pdf
numera-comic-builder --project book export --edition clean --quality lossless --output delivery/clean.pdf
numera-comic-builder --project book export --kind editable --output delivery/editable.zip
```

Choose `--quality max` for uncompressed PDF image samples. Quality controls PDF image encoding. PDF, CBZ, EPUB and single-page PNG deliver just the selected edition. A plain ZIP or `--kind png` contains both editions, the native editable composition, text maps, fonts and any retained supplementary files. `--kind editable` shares the same native editable evidence. A webtoon ZIP contains both editions and slice-local text maps, without the native editable composition or bundled fonts. Check the export's `disclosure` before distribution. All three bundle kinds require a `.zip` output. Use PDF, CBZ or EPUB when sharing a selected reader edition.

An editable composition can include an `editor_metadata` object at book, page, region and effect level with string `note` or `label` and a string array `tags`. Unknown fields are omitted. These notes are editable evidence and can travel with the native ZIP bundles.

### Split a tall page for webtoon readers

An output name ending in `.webtoon.zip` selects slices up to 2,048 pixels high. The exporter looks for two adjacent blank rows. If the artwork has no white or transparent gutter, inspect both editions and put `"safe_cuts_y": [1500]` on the page in the layout or composition. On a 3,000-pixel page this allows a split just before zero-based row 1500. The exporter takes the last safe boundary within each slice. Layout rejects unordered, repeated and out-of-range rows and cuts through text boxes or tails before replacing the manifest. Composition checks the rendered ink and effects as well.

List distinct rows in increasing order, strictly inside the final page. No cut can cross a text box, visible ink or a balloon tail. Compose again and review the new revision. Each slice has a local text map and the same source offset for both editions.

[Recovery](recovery.md) · [Formats and acceptance evidence](requirements.md)
