# Known limitations

| Area | What still requires attention |
| --- | --- |
| Source extraction | Complex PDF text order, scanned text, embedded writing and vertical Japanese can require explicit page review and OCR receipts. Printed page numbers can differ from physical PDF indices. EPUB, DOCX and FB2 use logical units. |
| Adaptation | Final publication checks the current span mapping and exact text screening. A reader who understands the source still checks event order, speaker identity, omissions, translation and voice. |
| Image generation | Proprietary models, credentials and local research checkpoints are supplied externally. A prepared payload describes a request. The built-in image host currently accepts up to five reference images per request. A dense page can split into panel jobs, but a single panel still needs a route that fits every required reference. An actual provider response is needed to establish service availability, canonical model ID, cost and successful reference forwarding. |
| Visual consistency | The reference store supports roles, time windows and locks. The operator supplies story positions and chooses the right appearance. Automatic face matching and multi-chapter visual review remain open. |
| Lettering | Builder expects text-free PNG art and applies editable English layers over it. A baked-in word needs an art correction. Structural verification can pass while a balloon obscures a face, a speaker tail points the wrong way, or an SFX is difficult to read. |
| Webtoon | Tall pages need safe cuts outside lettering and effects. Full-width blank gutters can be detected automatically. A dark page needs a [reviewed boundary](getting-started.md#split-a-tall-page-for-webtoon-readers) or a layout edit within each 2,048-pixel span. The exporter keeps each input page's width. |
| PDF and scale | PDF vector and Form illustration candidates still need human review. The importer does not render their preview. The writer handles a page at a time, but large source dimensions can require substantial memory. MAX retains uncompressed image samples and produces large files. Resource ceilings, disk-full behavior and cancellation timing need workload-specific evidence. |
| GPU | Optional hardware acceleration applies to exact pair comparison. Device discovery or a successful CPU result does not establish a successful hardware run or a faster book build. |
| Review | A receipt records a named reviewer, exact dependencies and any active repair lineage. Reviewers declare their identities. A human still decides whether the repair addresses the issue. |
| Portability | Native host installation, hardware coverage and signed distribution are separate from a passing source test. Check the [dated host discovery evidence](plugin-compatibility.md#discovery-evidence), loaded skill paths and exact release workflow. Static manifest checks do not establish runtime discovery. |

[Acceptance register](requirements.md) · [Plugin compatibility](plugin-compatibility.md) · [Verification](verification.md)
