# Build a book

Start with the extracted release for your operating system. Its executable is `bin/numera-comic-builder` on Linux and `bin/numera-comic-builder.exe` on Windows. The commands below use the name `numera-comic-builder` on PATH. Use a separate working directory for each book and keep originals and review records there. [Installation and host setup](plugin-compatibility.md)

## Import and adapt

```sh
numera-comic-builder --project book init --title "The Water Clock" --style manga --direction rtl
numera-comic-builder --project book doctor
numera-comic-builder --project book import --input source.pdf --first 1 --last 4
numera-comic-builder --project book inspect
numera-comic-builder --project book plan
```

The inclusive range counts physical PDF pages, including covers. Adjust the format, range, reading direction and eventual number of manga pages for the material at hand. The worklist in `book/planning/source-work.json` contains source page locators and span IDs. Use the host’s source-reading and language tools to resolve uncertain reading order or scans, then write the English beats, cast, scene changes, unresolved facts, panel actions and dialogue. To audit coverage, run `plan --manifest book/story-plan.json` with an ordered `pages` array. Each page has an `id`, its `source_pages` and the actual `source_span_ids` from intake. Review unmapped spans and compare the adaptation to the source. [Source and project formats](project-format.md)

## Approve the cast visible in each panel

Gather period-appropriate references, then have the image host draw each character’s front, three-quarter and profile face views and front, side and back whole-body views. Review the actual sheet for the applicable outfit and physical state. A single PNG can contain all six views. Record the file hash and the normalized crop for each view. Record the source locator, rights basis, artist and named state in the sheet JSON. Replace example hashes with digests of the files actually used. [Cast registration example](../config/adapters/cast.example.json) · [Visual approval criteria](architecture.md#character-turnarounds-and-panel-approval)

```sh
numera-comic-builder --project book cast register --sheet book/traveller-sheet.json
numera-comic-builder --project book cast review --receipt book/traveller-review.json
numera-comic-builder --project book cast list
```

Use the returned registration `sheet_sha256` in the review JSON and later panel bindings. The PNG has its own file hash. The review carries `project_id`, `cast_id`, `revision`, `sheet_sha256`, `reviewer_id`, `decision` and specific `notes`. Only an accepted revision can supply the visible character. Keep rejected originals and the rationale for corrections in the private project. Compare each relevant approval time to the actual start of the page or panel that uses it.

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

Preflight reports the selected mode, capacity, plan ID, parts and requests. Preparation persists the plan and jobs. The built-in host route has an observed five-reference ceiling; supply a lower cap if the active route supports fewer. Five is a limit on distinct images in a request, not on people in a book. A page whose combined references fit can render in one request. When the union exceeds capacity, the planner splits by panel while retaining the required images. A single panel whose own references exceed the cap blocks with its required count. Revise that panel’s staging or use a route with demonstrated capacity. The job budget must also cover the selected parts.

## Generate, reconcile and accept original images

For every returned job ID, inspect its request and ordered references. Use the image-generation tool available in the host to submit the actual images and prompt. For an explicitly configured compatible local service, use `jobs submit-local --job JOB_ID --endpoint URL`. It accepts a loopback endpoint. No external model weights ship in the release.

For a host-managed submission, record the submission intent before sending, and reconcile the returned handle and later status with `jobs reconcile --job JOB_ID --observation FILE`. The observation contains the native request SHA-256, state and available handle. After a timeout, reconcile that same operation before starting another attempt. Save the actual returned original bytes. The result receipt includes request digest, attempt, provider/route, evidence class, original flag, file digest, dimensions and ordered reference digests. Report the canonical model only when the service supplies it. [Image exchange](../skills/numera-comic-builder/references/image-jobs.md)

```sh
numera-comic-builder --project book jobs accept --job JOB_ID --receipt result.json --original original.png
numera-comic-builder --project book jobs page-assets --plan PLAN_ID
numera-comic-builder --project book jobs assemble-page --plan PLAN_ID
```

Replace the IDs with values from preparation. Repeat acceptance for all parts. `page-assets` rechecks accepted originals and cast bindings. `assemble-page` returns the page’s project-relative `art` and `sha256`, native destination rectangles and a trace back to the parts. `exact` requires the native dimensions to fit exactly. `contain` centers an image that fits inside its destination. `cover` requires an explicit source crop. These operations preserve native pixel scale. Check that the visible cast, event, time of day and composition agree with the script before lettering. Retain the actual image and a decision for each rejected or repaired revision.

## Place editable lettering and export

Place the following JSON in `book/layout-plan.json`. Use the actual art path and digest returned by assembly. This example keeps a 96-pixel caption band below the 1024-pixel artwork. A book can use multiple rows, separate native-size panel images, header and footer bands, or on-art lettering. Regions use normalized positions inside their named space. The generated composition records their final pixel bounds.

```json
{
  "title": "The Water Clock", "reading_direction": "rtl", "dpi": 300,
  "trim": [1024, 1120], "pages": [{
    "id": "p01", "source_pages": [1],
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
numera-comic-builder --project book review --reviewer EDITOR --decision approved --evidence book/review.json
numera-comic-builder --project book export --edition lettered --quality lossless --output delivery/reader.pdf
numera-comic-builder --project book export --edition clean --quality lossless --output delivery/clean.pdf
numera-comic-builder --project book export --kind editable --output delivery/editable.zip
```

Use the current `book_sha256` from verification as `book_digest` in the review file, along with the same `reviewer` and an `observations` array containing specific findings. Verify the paired editions and visually check each page before recording approval. For uncompressed PDF image samples, choose `--quality max`. A `.webtoon.zip` filename selects the safe-cut webtoon exporter and retains translated text maps. [Recovery](recovery.md) · [Formats and acceptance evidence](requirements.md)
