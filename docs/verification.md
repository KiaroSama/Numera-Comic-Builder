# Verification

Dispatch CI after pushing to `main`. Workspace jobs execute locked tests on native Linux and Windows x64 and arm64. On Linux x64, four product suites cover source intake and storyboarding, cast and image jobs, lettering and publication, and the CLI and MCP. The workspace job checks the remaining packages on that platform. On the other three platforms it checks the full workspace. The four portable builds and their smoke tests have separate results. Offline acceptance downloads the Linux x64 artifact and checks CLI initialization, source selection and planning. GitHub attaches all of these results to the commit the workflow checked.

```sh
gh workflow run ci.yml --ref main
sha=$(git rev-parse HEAD)
gh run list --commit "$sha" --workflow ci.yml --event workflow_dispatch \
  --json databaseId,headSha,status,conclusion
gh api "repos/KiaroSama/Numera-Comic-Builder/commits/$sha/check-runs" \
  --paginate --jq '.check_runs[] | [.name,.status,.conclusion,.details_url] | @tsv'
```

Compare the returned SHA with the pushed commit. Wait for 16 CI jobs and the five push security checks. Gitleaks scans Git history. CodeQL scans Rust and workflows separately. RustSec audits the Cargo lockfile and Semgrep CE checks Rust and workflow source. Dependency review inspects pull requests. [CI](../.github/workflows/ci.yml) · [Gitleaks](../.github/workflows/gitleaks.yml) · [CodeQL](../.github/workflows/codeql.yml) · [Semgrep CE](../.github/workflows/semgrep.yml)

For an end-to-end acceptance run, record the exact commit and successful CI run, then run the native CLI on a real source range. Keep the actual source, generated art and detailed private review outside the public repository. Bind the retained evidence to the native plan IDs, accepted original digests, assembled pages, paired editions and exported files. Record the physical pages covered, unresolved items and actual readback results. Each hardware, service or editorial claim needs an identifiable observation. [Build and verify a book](getting-started.md)

## What the automated checks cover

| Check | What to inspect |
| --- | --- |
| Source intake | Source hashes and page selections, archive order and traversal checks, duplicate text handling, and an actual segmented-Persian text fixture. [Intake tests](../rust/builder-io/tests/) |
| Reading alternatives | [EPUB, XHTML and FB2](../rust/builder-io/tests/document_review/chapters.rs) cover repeated spine items, fallback chains, review links for older image-only chapters, broken images and empty XML elements with and without a document type declaration. [Word cases](../rust/builder-io/tests/document_review/word.rs) check compatible alternatives, hidden edits and SVG selection when a PNG header survives pixel damage. [Text cases](../rust/builder-io/tests/intake.rs) compare decoded lines to their source bytes. |
| Saved corrections | [Correction chains](../rust/builder-io/tests/document_review/corrections.rs) check reordered dependencies, mixed replacement targets and a parser upgrade that reuses the third image’s old position for a fourth copy. They repeat the upgrade with a missing file that also makes the picture numbers match. The [CLI scenario](../.github/scripts/test-correction-chain.sh) removes an unrelated scan, verifies the corrected sentence, then removes the target and checks that a stale correction fails. |
| Illustrated HTML and EPUB | The [markup tests](../rust/builder-io/tests/document_review/markup.rs) check hidden material, ruby readings, text boundaries, both SVG link forms, missing resources and old receipts. They also check that an old correction cannot suppress a new transcription and that upgrading preserves an independent review when another image changes. The [CLI check](../.github/scripts/test-markup-intake.sh) compares the original bytes and reads back the transcription between its surrounding words after reimport. |
| Reader metadata | The [export tests](../rust/builder-export/tests/publishing.rs) parse ComicInfo, package, navigation and page XML. They compare titles and image descriptions with the original strings and verify that failed exports leave the previous book intact. |
| Scan order | [Folder and archive fixtures](../rust/builder-io/tests/scan_order.rs) check mixed decimal scripts, numeric ties, nested chapters, exact manifests, AppleDouble metadata and old page receipts. They also check TIFF selection and rollback after pixel damage. [CLI acceptance](../.github/scripts/test-portable-intake.sh) selects a single page and proves an invalid manifest leaves the active extraction intact. |
| Visible RTF | [Text cases](../rust/builder-io/tests/rtf_text.rs) cover hidden and tracked edits, tables, escaped newlines, spacing and joiners. [Picture cases](../rust/builder-io/tests/rtf_pictures.rs) check the visible scan, a damaged primary picture with and without a usable alternate, and the original target of an accepted correction. They also remove a hidden scan on either side of an identical visible copy. |
| Illustrated RTF | The [CLI check](../.github/scripts/test-rtf-intake.sh) compares a binary scan and the retained source with their original bytes. It reopens the book after changing the selection. The [picture tests](../rust/builder-io/tests/rtf_pictures.rs) cover nested properties, alternate images and incomplete files. The [text tests](../rust/builder-io/tests/rtf_text.rs) check which Unicode branch the reader selects. |
| Edited books | [Projective replay](../rust/builder-delivery/tests/projective_compatibility.rs) compares the complete book index across old and new editable packets after an editor omits optional settings. A changed line must still produce a new revision. |
| Cast and reference capacity | Six-view review, three matching image renditions, stale reference revisions, five distinct references fitting, and a six-reference page split without dropped inputs. [Cast tests](../rust/builder-host/tests/cast.rs) · [Page capacity tests](../rust/builder-host/tests/page_capacity.rs) |
| Book workflow | A CLI fixture records input spans, prepares image jobs, accepts supplied originals, assembles native pages, writes paired editions, checks review state and exports PDFs. Its generated test material is a fixture. [CLI integration](../rust/numera-comic-builder-cli/tests/workflow.rs) |
| Text and exports | Reconstruction of both editions from actual layers, rejection of a forged mask, 16-bit RGB/alpha and PDF cross-reference readback, and preservation of editable inputs. [Publishing tests](../rust/builder-export/tests/publishing.rs) · [Snapshot and bundle tests](../rust/builder-delivery/tests/roundtrip.rs) |
| Installer and release | The [portable tests](../rust/builder-install/tests/portable.rs) check 15 descriptors across 13 formats. [Project installation tests](../rust/builder-install/tests/skills.rs) compare every skill file for 13 client names, repeat the copy and exercise collision handling. Each target job checks the staged executable and plugins. Archive signing and release attestations run in the release workflow. [CI](../.github/workflows/ci.yml) · [Releases](release.md) |

## Check skill delivery

Run `./bin/numera-comic-builder --json verify-plugins --source .` at the package root. Check for 13 formats, 15 descriptors and five skill names. Follow the [project skill steps](plugin-compatibility.md#project-skills) in an empty workspace. Expect five changes in the preview, five in the first copy and zero in the next one. Open a fresh client session to check discovery. Record the client version separately from the file checks.

## Review a real book

1. Save the native executable version and digest, source file hash, selected physical pages or logical units, and the exact source-index revision. Inspect the actual passage whenever OCR, language or reading order is uncertain.
2. Confirm coverage across the selected source and compare the script to its original. For each visible character, retain the matching six-view color, monochrome and sketch set, its source rights, appearance state, reviewer, verdict and time. Compare approval times to the generation start for each affected panel.
3. For each generated image, retain the job ID, attempt, request hash, ordered references and original file. Record rejected outputs and why each failed. Verify factual details such as costume, time of day, speaker and sequence visually.
4. Run `verify` on the composed book. Check a page-specific map against the visible ink, and inspect the clean copy at the same position. A fresh digest needs fresh review.
5. Open the actual delivered files. For PDF, compare page count, order, physical size and the first and last pages to the approved edition. For other containers, inspect the ordered members, referenced images and any translated maps. Retain the delivery hash, dimensions, verdict and any unresolved discrepancy privately.

For a reproducible report, distinguish the revision exercised by automated fixtures, the originals supplied by an actual host, the reviewer’s visual findings and the exported file reopened for delivery. A successful build cannot replace any of these records. [File formats](project-format.md) · [Publication limits](known-limitations.md)

## Release 2.0 checks

Run the portable installer test against all 17 manifests. Compare the eight Copilot shortcuts with their canonical commands. Windows binaries carry icon and version resources. On every target compare `doctor.logo_sha256` with the SHA-256 of `docs/brand/Logo.png`.

Compare the same clean page, lettered page and text mask with `device-check --device cpu` and `device-check --device gpu`. Both runs must report the same changed pixel count and zero changes outside the mask. A machine without a suitable GPU should report a capability error on explicit hardware selection. CPU mode must report zero GPU tiles.

Check the current main commit against the SHA recorded in the [coverage SVG](https://kiarosama.github.io/Numera-Comic-Builder/coverage.svg). The percentage is the count of covered functions divided by the total function count. CI uses the exact ratio for the gate and rounds only the display to two decimal places.
