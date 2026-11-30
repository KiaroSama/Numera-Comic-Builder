# Image tools and original artifacts

Prepare a request from the accepted plan. The fixture in `config/adapters/request.example.json` shows the supported fields. Replace example digests with hashes of the book's real evidence. The job digest covers normalized request fields, including the exact prompt, ordered reference roles and canvas. Use the request digest returned by `jobs prepare` in every observation and result.

For the built-in host tool, use `provider_id=host` and the observed tool name as `route_model_id`. Leave an undisclosed model ID null. The `jobs payload` command prepares tool arguments. Use `jobs reconcile` with `submission_intent` **before** invoking the image tool. Record the provider handle when one exists. A connection loss leaves the attempt reserved. Record `unknown_outcome` and query the original handle. Avoid an automatic second generation.

For Gemini, the prepared JSON uses the image model’s `generateContent` endpoint and ordered inline image parts. For Sunburst, generation uses the images endpoint and editing uses multipart image files. Sending these cloud payloads and handling credentials belongs to the selected host. An endpoint listed in a model card supplies documentary evidence. Record the actual model identity and a returned original before claiming live compatibility. [Gemini](https://ai.google.dev/gemini-api/docs/models/gemini-3.1-flash-image) · [Sunburst](https://developers.openai.com/api/docs/models/gpt-image-2.6-sunburst.md)

With references, provide an evidence string, observed maximum reference count, and `reference_inputs=supported` under `capabilities`. Keep the ordered reference hashes on the return receipt. Never drop a reference to fit an undocumented host limit. `accept_native_dimensions=true` allows the recorded original canvas to differ from the request. Compute text geometry on that returned canvas before composing.

Pass the original PNG, JPEG or WebP and `ResultReceipt` to `jobs accept`. The CLI verifies full decoding, file and pixel digests, dimensions, model, request and reference bindings. A mismatch puts a copy of the artifact and its failure reason under `jobs/host/quarantine/`. Accepted originals live under `assets/host-originals/`. Acceptance means that the bytes passed transport checks. Visual approval belongs to the reviewer. For a supplied image with unknown execution history, use `manual_import`; never label it a verified model call.

## CLI sequence

```text
bin/numera-comic-builder --project BOOK jobs prepare --request job.json
bin/numera-comic-builder --project BOOK jobs payload --job courtyard-001
bin/numera-comic-builder --project BOOK jobs reconcile --job courtyard-001 --observation intent.json
bin/numera-comic-builder --project BOOK jobs accept --job courtyard-001 --receipt result.json --original returned.png
```

An intent document contains the exact `request_sha256` and `state=submission_intent`. Use `attempt=1` for the first reserved attempt. A manual import directly from a prepared job uses attempt zero. Count limits apply to provider submissions; manual imports do not consume an image call. A result includes `provider_id`, `route_model_id`, optional `canonical_model_id`, `evidence`, `original`, `file_sha256`, `width`, `height`, and ordered `reference_sha256`. Copy the receipt's returned original path into the page manifest when the visual review is complete.

## Concurrent image jobs

A request's optional `budget.max_parallel_images` is a whole number from 1 through 16. Omitting it reserves one active image job per book. For example, `"budget": {"book_images": 24, "chapter_images": 8, "max_parallel_images": 3}` allows up to three distinct image jobs to be in flight together when the other active requests allow three. Use the same limit on related requests when they should share that capacity.

The candidate and each active request in the same book contribute to the effective limit. The smallest limit applies across chapters. A job in `submission_intent`, `submitted` or `running` occupies one slot. Prepared requests wait outside the active count. Sibling panel jobs on one page can run together. A whole-page job overlaps every panel on that page. Different job IDs for the same panel or the same character-sheet scope also compete for one reservation. The ledger reserves the slot and attempt together. Image counts, per-job attempts, cost bounds and deadlines still apply, so a spare slot alone is insufficient to authorize another submission.

A job in `unknown_outcome` or `cancel_requested` pauses new reservations for its book until the provider's state is reconciled. Check the existing job and handle. Replaying its observation keeps the same attempt; identify the corresponding provider result before deciding whether to retry. [Recovery](../../../docs/recovery.md)

## Local service

A configured service on a literal loopback IP can accept the typed Numera HTTP envelope through `jobs submit-local`. See [local protocol](local-service.md). The request’s book/chapter image limits, optional cost ceiling, and deadline run before submitting. Unknown past costs block a priced budget unless the previous attempts had explicit upper bounds. No network access is required to prepare or manually accept jobs.

## Plan a page within the route's reference limit

Use `jobs preflight-page --spec FILE` before sending any image. The spec contains a base story-page request and an ordered array of panels. Each panel declares its ID, pixel rectangle `[x,y,width,height]`, drawing prompt, appearance bindings and additional references. Base references apply to every panel. The planner resolves approved turnaround PNGs and lists the exact image paths that every job will forward. A native host request can use up to five distinct reference paths. An observed smaller route limit takes precedence.

If the union fits, use the single page job. If it exceeds capacity, or the same character needs two appearance states on one page, the planner creates a job for each panel. A panel that exceeds capacity on its own must be replanned. The error names that panel and its reference files. Do not omit a character or sheet to make it fit.

Run `jobs prepare-page --spec FILE` to save all jobs together. Use each returned job ID with the normal payload, receipt and visual-review steps. Then run `jobs page-assets --plan PLAN_SHA`. The result supplies the original file path, digest and placement for every part. All CLI examples use the same `--project BOOK` root. Keep the panel rectangles in final page coordinates. Native placement preserves sample scale. Use the explicit source crop option where the design calls for clipping.

## Upstream layout and style data

TT_AutoManga's `hero-br-4`, `hero-br-wide`, and `hero-splash` layouts provide native pixel placements for the chosen canvas. Choose the reading direction before assigning story beats to the slots. Retain the returned `source_slot` and `rect` when turning the template into a page plan.

To request StoryDiffusion's bundled line-art or comic-book art direction, set `style_preset` on the job to `storydiffusion_line_art` or `storydiffusion_comic_book`. The payload lists the selected upstream data under `style_guidance`. Its drawing prompt includes the exact selected positive style and the visual exclusions. This works through the current host image tool.
