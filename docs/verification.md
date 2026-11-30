# Verification

The CI workflow defines formatting, Clippy, native tests, package checks and four release builds. Linux and Windows builds run on x64 and arm64 runners. Tests cover input extraction, source revision integrity, image-job recovery, editable lettering and file exports. See the GitHub Actions run for the exact revision.

For an end-to-end acceptance run, record the exact commit and successful CI run, then run the native CLI on a real source range. Keep the actual source, generated art and detailed private review outside the public repository. Bind the retained evidence to the native plan IDs, accepted original digests, assembled pages, paired editions and exported files. Record the physical pages covered, unresolved items and actual readback results. Each hardware, service or editorial claim needs an identifiable observation. [Build and verify a book](getting-started.md)

## What the automated checks cover

| Check | What to inspect |
| --- | --- |
| Source intake | Source hashes and page selections, archive order and traversal checks, duplicate text handling, and an actual segmented-Persian text fixture. [Intake tests](../rust/builder-io/tests/) |
| Cast and reference capacity | Six-view review, three matching image renditions, stale reference revisions, five distinct references fitting, and a six-reference page split without dropped inputs. [Cast tests](../rust/builder-host/tests/cast.rs) · [Page capacity tests](../rust/builder-host/tests/page_capacity.rs) |
| Book workflow | A CLI fixture records input spans, prepares image jobs, accepts supplied originals, assembles native pages, writes paired editions, checks review state and exports PDFs. Its generated test material is a fixture. [CLI integration](../rust/numera-comic-builder-cli/tests/workflow.rs) |
| Text and exports | Reconstruction of both editions from actual layers, rejection of a forged mask, 16-bit RGB/alpha and PDF cross-reference readback, and preservation of editable inputs. [Publishing tests](../rust/builder-export/tests/publishing.rs) · [Snapshot and bundle tests](../rust/builder-delivery/tests/roundtrip.rs) |
| Installer and release | The Rust quality job validates the package contract. Each target job checks the staged executable and plugins. Archive signing and release attestations belong to the separate publication workflow. [CI](../.github/workflows/ci.yml) · [Releases](release.md) |

## Review a real book

1. Save the native executable version and digest, source file hash, selected physical pages or logical units, and the exact source-index revision. Inspect the actual passage whenever OCR, language or reading order is uncertain.
2. Confirm coverage across the selected source and compare the script to its original. For each visible character, retain the matching six-view color, monochrome and sketch set, its source rights, appearance state, reviewer, verdict and time. Compare approval times to the generation start for each affected panel.
3. For each generated image, retain the job ID, attempt, request hash, ordered references and original file. Record rejected outputs and why each failed. Verify factual details such as costume, time of day, speaker and sequence visually.
4. Run `verify` on the composed book. Check a page-specific map against the visible ink, and inspect the clean copy at the same position. A fresh digest needs fresh review.
5. Open the actual delivered files. For PDF, compare page count, order, physical size and the first and last pages to the approved edition. For other containers, inspect the ordered members, referenced images and any translated maps. Retain the delivery hash, dimensions, verdict and any unresolved discrepancy privately.

For a reproducible report, distinguish the revision exercised by automated fixtures, the originals supplied by an actual host, the reviewer’s visual findings and the exported file reopened for delivery. A successful build cannot replace any of these records. [File formats](project-format.md) · [Publication limits](known-limitations.md)
