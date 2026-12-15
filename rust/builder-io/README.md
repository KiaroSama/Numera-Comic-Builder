# Native source intake

The builder-io library imports a one-based, inclusive source range. PDF numbers are physical PDF pages, including covers. For EPUB the unit is a spine item. DOCX uses the main document, footnotes and endnotes as separate logical parts. FB2 uses body sections, plaintext uses form-feed boundaries and multipage TIFF uses frame numbers. Image folders, ZIP and CBZ archives use natural numeric order unless you supply an explicit list.

The project retains source bytes in sources/originals/, embedded assets in assets/sha256/, and source evidence in sources/extraction/revisions/. Read the active revision through builder_io::inspect. Import rejects encrypted or unsafe archive entries and never executes HTML scripts or retrieves remote images. Local HTML image links must resolve inside the source directory. The RTF adapter handles paragraphs, Unicode, single-byte codepages and embedded PNG/JPEG pict groups. Unsupported pictures stay visible in the review queue alongside the immutable original.

PDF text has line geometry in native PDF points. Embedded illustrations retain their placement, available stream bytes and display asset. Scan-only pages stay `blocked_capability` pending a visual or OCR receipt. Painted paths, shading, and Form XObjects can add a `pdf_visual_inventory` review region with the physical page, visible crop box and rotation. Open the retained PDF to classify that material. Persian bidirectional passages and vertical Japanese also need reading-order review when a machine finds a text layer.

The source index lists EPUB manifest images and DOCX header and footer artwork in `reference_inventory`. EPUB2 cover metadata and EPUB3 `cover-image` declarations identify cover candidates. The DOCX inventory follows local relationships from the main document to the referenced part and its image, including DrawingML and VML. These references are available even if the selected reading range omits the corresponding content. They add no spine entries, document parts or prose spans. Each retained asset has a single content hash with all of its source locators. A `review_required` entry identifies an unavailable or unsupported candidate. SVG evidence keeps its original bytes for visual review. Intake never rasterizes those SVGs or loads their remote resources.

### Ordering scans

The reader compares decimal runs by value, including Persian, Arabic-Indic and fullwidth digits. For example, `۲.png` comes before `۱۰.png`. If all parts compare equal, the original filenames decide the order. For example, `02.png`, `2.png` and `٠2.png` appear in that order. The names recorded on the pages stay exactly as supplied.

A folder includes scans in chapter subfolders. The reader skips directory links and a nested output project. Use a dedicated scan folder so unrelated pictures stay out of the book. An extracted chapter and its ZIP or CBZ use the same relative paths, such as `Chapter 2/10.png`. The reader checks image dimensions to count pages and decodes the selected scans, including individual TIFF frames. If a selected scan has unreadable pixels, the previous extraction remains active.

For a custom order, put a UTF-8 `order.json` at the root of the folder or archive. A single leading UTF-8 signature is accepted. List every image exactly once with its original spelling. For example, `["۱۰.png","۲.png"]` reverses the two scans above. Omit AppleDouble metadata companions from this list. A real image whose name begins with `._` still counts as a page.

### Reading RTF

The reader follows visible text and insertions. It omits explicitly hidden, deleted and moved-from runs, including their pictures and page breaks. A nested group can change visibility and restores its parent’s state on exit. Table cells, rows, sections and escaped line endings separate text. Joining controls, direction marks and typographic spaces survive in the transcription. This is a text and picture reader with a limited set of controls. It does not reproduce Word’s page layout.

For paired Word pictures, the reader keeps the first readable image. If both copies fail to decode, inspect the retained original. A visible picture can keep its accepted transcription after a hidden neighbor disappears. Its byte range and image bytes must still match, and every passage the transcription replaces must survive.

After upgrading, inspect the selected range before reviewing a ZIP, CBZ or RTF source. Existing decisions carry over when their evidence still matches. If the order or text shifted, check any reopened regions against the original and use the current IDs. A saved receipt for another member or passage cannot approve the replacement.

### Reading alternate editions

EPUB page numbers follow the actual package spine, including repeated and auxiliary entries. Inspect the page warnings for auxiliary content and for any declared fallback used in place of an unsupported format. An invalid fallback chain stops the import before it replaces the active extraction. The importer reads the declared media type even if a scan has no file extension. Each scan has one review linked to its position, including scans that need manual inspection. XHTML empty elements end at their closing slash, including in chapters with a document type declaration. The reader does not fetch external declarations or expand custom entities. If the chapter needs those entities to parse, it falls back to the HTML reader.

The Word importer reads one compatible branch of each alternate. It uses a fallback when it cannot interpret all required namespaces. Check the original if neither is readable. A direct hidden-run setting, deleted text and the source of a tracked move are omitted. Insertions, move destinations, real text tabs and explicit visible runs stay in order. A raster preview and its embedded SVG alternative describe one picture. If the preview has valid dimensions but its pixels fail to decode, the review points to the original SVG. The importer does not calculate inherited Word styles or render every Office extension.

Text and Markdown accept CR, LF and CRLF line endings. Byte ranges still point into the original encoding. FB2 images can span several XML text nodes.

## Review receipts

Pass a UTF-8 JSON object or array to builder_io::apply_ocr. Read the exact source digest and region ID from the active index. A batch advances one revision after every receipt validates. Repeating the same receipt is safe. Conflicting reviews fail without replacing an existing decision.

~~~json
{
  "source_digest": "<64 lowercase hexadecimal digits from the index>",
  "region_id": "p000001-r0001",
  "reviewer": "editor-1",
  "method": "source-image visual review",
  "disposition": "transcribed",
  "transcription": "Reviewed text in the language of the source.",
  "replaces_span_ids": ["p000001-s00001"]
}
~~~

Treat region and span IDs as opaque strings. Copy replacement IDs from the current inspection. A reviewed HTML or EPUB transcription has an ID tied to its receipt so an old correction cannot hide a new reading. For HTML and EPUB chapters it identifies the image or review evidence and the native text spans at extraction time. A different paragraph split can change which passage a span number refers to. Reimport carries over accepted decisions only when the evidence still supports them. If a stale receipt fails, compare the original page and the current spans before preparing a new receipt. Never substitute a new region ID in an old receipt.

Set additional_text to true only when a newly transcribed region contributes separate text on a page with an existing text layer. A replacement keeps original transcriptions and suppresses stale spans in the reading view. To classify a region without adding words, use illustration_only, blank, covered_by_text_layer or verified_text_order. The last two require an existing text layer. These receipts record extraction review. Literary fidelity still needs a source-aware editorial review.

When one reviewed transcription corrects another, the importer checks each target against the retained evidence. Changing an unrelated HTML scan preserves the correction, even if the surviving pictures receive new numbers. When a reader upgrade changes the order or positions of images, the importer reopens uncertain decisions. It checks the full sequence of source positions, including missing scans, even if the picture number and bytes still match. Replacing a target reopens the dependent decisions and restores the last supported reading. Inspect the active extraction and submit a fresh decision for each affected region.
