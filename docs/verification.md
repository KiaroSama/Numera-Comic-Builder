# Verification

Dispatch CI after pushing to `main`. The four workspace jobs run the same locked tests on native Linux and Windows x64 and arm64, then stage and smoke-test each portable executable. Separate jobs check repository hygiene, formatting, Clippy, Rustdoc and the package manifest. The offline acceptance job downloads the actual Linux x64 artifact and checks CLI initialization, source selection and planning. GitHub shows these results on the commit the workflow checked.

```sh
gh workflow run ci.yml --ref main
sha=$(git rev-parse HEAD)
gh run list --commit "$sha" --workflow ci.yml --event workflow_dispatch \
  --json databaseId,headSha,status,conclusion
gh api "repos/KiaroSama/Numera-Comic-Builder/commits/$sha/check-runs" \
  --paginate --jq '.check_runs[] | [.name,.status,.conclusion,.details_url] | @tsv'
```

Compare the returned SHA with the pushed commit. Follow the check links until each job finishes. Push workflows scan Git history with Gitleaks, Rust and workflows with CodeQL, and the Cargo lockfile with RustSec. Dependency review inspects pull requests. [CI](../.github/workflows/ci.yml) · [Gitleaks](../.github/workflows/gitleaks.yml) · [CodeQL](../.github/workflows/codeql.yml)

For an end-to-end acceptance run, record the exact commit and successful CI run, then run the native CLI on a real source range. Keep the actual source, generated art and detailed private review outside the public repository. Bind the retained evidence to the native plan IDs, accepted original digests, assembled pages, paired editions and exported files. Record the physical pages covered, unresolved items and actual readback results. Each hardware, service or editorial claim needs an identifiable observation. [Build and verify a book](getting-started.md)

## What the automated checks cover

| Check | What to inspect |
| --- | --- |
| Source intake | Source hashes and page selections, archive order and traversal checks, duplicate text handling, and an actual segmented-Persian text fixture. [Intake tests](../rust/builder-io/tests/) |
| Cast and reference capacity | Six-view review, three matching image renditions, stale reference revisions, five distinct references fitting, and a six-reference page split without dropped inputs. [Cast tests](../rust/builder-host/tests/cast.rs) · [Page capacity tests](../rust/builder-host/tests/page_capacity.rs) |
| Book workflow | A CLI fixture records input spans, prepares image jobs, accepts supplied originals, assembles native pages, writes paired editions, checks review state and exports PDFs. Its generated test material is a fixture. [CLI integration](../rust/numera-comic-builder-cli/tests/workflow.rs) |
| Text and exports | Reconstruction of both editions from actual layers, rejection of a forged mask, 16-bit RGB/alpha and PDF cross-reference readback, and preservation of editable inputs. [Publishing tests](../rust/builder-export/tests/publishing.rs) · [Snapshot and bundle tests](../rust/builder-delivery/tests/roundtrip.rs) |
| Installer and release | Package and manifest integrity checks the portable contract. Each target job checks the staged executable and plugins. Archive signing and release attestations run in the release workflow. [CI](../.github/workflows/ci.yml) · [Releases](release.md) |

## Review a real book

1. Save the native executable version and digest, source file hash, selected physical pages or logical units, and the exact source-index revision. Inspect the actual passage whenever OCR, language or reading order is uncertain.
2. Confirm coverage across the selected source and compare the script to its original. For each visible character, retain the matching six-view color, monochrome and sketch set, its source rights, appearance state, reviewer, verdict and time. Compare approval times to the generation start for each affected panel.
3. For each generated image, retain the job ID, attempt, request hash, ordered references and original file. Record rejected outputs and why each failed. Verify factual details such as costume, time of day, speaker and sequence visually.
4. Run `verify` on the composed book. Check a page-specific map against the visible ink, and inspect the clean copy at the same position. A fresh digest needs fresh review.
5. Open the actual delivered files. For PDF, compare page count, order, physical size and the first and last pages to the approved edition. For other containers, inspect the ordered members, referenced images and any translated maps. Retain the delivery hash, dimensions, verdict and any unresolved discrepancy privately.

For a reproducible report, distinguish the revision exercised by automated fixtures, the originals supplied by an actual host, the reviewer’s visual findings and the exported file reopened for delivery. A successful build cannot replace any of these records. [File formats](project-format.md) · [Publication limits](known-limitations.md)
