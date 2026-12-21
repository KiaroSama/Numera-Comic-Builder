---
name: numera-comic-cast-renditions
description: Use when a comic character needs a six-view turnaround, a matching sketch, a grayscale edition of a color design, or a color interpretation of an authoritative black-and-white design.
---

# Cast renditions

Before requesting companions, run `numera-comic-builder --project PROJECT --json cast sheet-chroma --image IMAGE`. This read-only check reports the bit depth, the first visible pixel with unequal RGB channels and the number of such pixels. Fully transparent pixels do not count. Even a one-step difference rules out a monochrome original. Keep the RGB master if its palette is intentional. If the approved design should be neutral, request a genuinely neutral source and review it before proceeding. Preserve the original bytes and record a reason for a deliberately achromatic color design.

Invoke `numera-comic-builder:numera-comic-cast-renditions` directly in Codex. Start with one character, a story era and authorized appearance evidence. Obtain the six-view base and its separate visual review against the strongest available originals. Resolve wrong identities, costume, reversed sides and uncertain rear details before generating companion images. Deliver three aligned PNGs and a review of that exact revision.

## Choose the authority

| Available evidence | Treatment |
| --- | --- |
| A reliable color design matches the era | Use the color design first. Keep the original RGB(A) turnaround. With `source_selection.authority="color"`, `cast register` derives deterministic BT.601 grayscale at the original dimensions and bit depth, preserving alpha. Omit the view's `color` field. |
| The strongest era-matched source is black and white | Set authority to `monochrome`. Preserve its original tones and commission a colorization from that sheet. Explain both source choice and palette in `source_selection.evidence`, e.g. “The volume illustration fixes the coat cut. Green fabric is inferred. The text identifies the brass clasp.” |

Keep original source files, locators, hashes and rights statements. If a portrait or a story illustration supplies only part of a turnaround, record which views the artist reconstructed and keep the source and the new sheet separately. Use `achromatic_reason` only for evidence of a genuinely neutral color design.

## Draw the companions

Lock one canvas and six normalized `[x,y,width,height]` crops measured from the upper left. Use `face_front`, `face_three_quarter`, `face_profile`, `body_front`, `body_side` and `body_back`. Preserve head turns, scale, pose and costume within **the same six rectangles** in every rendition. Request a separately drawn construction or pencil sketch, with visible form and line decisions. A grayscale copy, filter or traced edge map cannot establish this.

For each generated companion, write a job request with the following fields. The release includes `config/adapters/request.example.json`.

- `job_id`, `project_id`, `chapter`, `scene`, `page`, `revision`, `intent="character_sheet"`, `cast_ids=[cast_id]`, no cast bindings.
- Actual `source_sha256`, `bible_sha256`, `layout_sha256`, `provider_id`, `route_model_id`, and a drawing `prompt`. Keep an undisclosed `canonical_model_id` null.
- `canvas` with exact width and height, ordered `references` with role, project-relative path and SHA-256, and `budget` with book_images and chapter_images. Set `capabilities.reference_inputs="supported"` with observed `max_references` and `evidence`.

Set `BOOK` to the project directory, `JOB` to the job ID and `ORIGINAL` to the returned PNG path.

```sh
ncb() { numera-comic-builder --project "$BOOK" --json "$@"; }
ncb jobs prepare --request request.json
ncb jobs payload --job "$JOB"
ncb jobs reconcile --job "$JOB" --observation intent.json
# Invoke the prepared payload once and retrieve the original PNG.
ncb jobs accept --job "$JOB" --receipt returned.json --original "$ORIGINAL"
```

Set `intent.json` to the returned `request_sha256` and `state="submission_intent"` before submitting. A return receipt records that digest, attempt, provider and route IDs, actual evidence, `original=true`, file SHA-256, dimensions and ordered `reference_sha256`. Use `host_reported` or `local_service_reported` only for an observed return. If the result is uncertain, record `unknown_outcome` and reconcile that job. A manual import cannot establish a generated companion.

## Register and review

The sheet needs `project_id`, `cast_id`, `revision`, `artist_id`, `identity`, `source_selection` (authority, era, evidence), `states` (state_id, costume, lighting, continuity), and `sources` (locator, sha256, rights_basis, rights, and path for local evidence). Set rights_basis to user_authorized, original_creation, licensed, or public_domain as applicable. Each entry in `views` includes `view`, `path`, `sha256`, and `rect`. The release's `config/adapters/cast.example.json` shows a complete color sheet.

Add a `sketch` object to every view with `path`, `sha256`, `origin` and the exact `source_sha256` it depicts. Use `host_sketch` plus its accepted `job_id`, or `supplied_sketch` with its own matching source and rights row. For monochrome authority, also add `color` with `origin="host_colorized"`, the accepted job ID, original color path and hash, and the authoritative monochrome hash as `source_sha256`.

```sh
ncb cast register --sheet sheet.json > registered.json
ncb cast review --receipt decision.json
ncb cast list
```

A different reviewer opens all three stored PNGs and inspects each crop for identity, pose, state, palette and actual sketch work. Write `decision.json` with `project_id`, `cast_id`, `revision`, the returned `sheet_sha256`, `reviewer_id`, `decision` (`accept` or `reject`), concrete visual `notes`, and `reviewed_renditions=["color","monochrome","sketch"]` for acceptance. A failed comparison needs a rejection and a new revision. Preserve all three files and provenance with the review. Include the current version in the human's `cast approval-packet`. Story artwork waits for the human's explicit decision on that packet.

## Acting review

Check the smallest planned face crop in monochrome. Keep pupils distinct from shadow and preserve the mouth corners. Reject a rendition if tone conversion erases the expression on the approved sheet.
