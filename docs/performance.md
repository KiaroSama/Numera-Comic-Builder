# Performance and resource use

Image generation runs in the selected host or local service. Native layout, lettering and export run on the machine holding the project. Record the two costs separately. A host timeout can leave a job pending after service work has begun. [Image-job recovery](recovery.md#ambiguous-image-submission)

## What has been timed

GitHub's Linux quality job on revision `1541e2861365f2753611050178546744a263eb30` recorded the following step durations on 30 November 2026. The workspace test step included compilation and fixture execution. These timings describe that runner, cache and revision. [CI run 46478289979](https://github.com/KiaroSama/Numera-Comic-Builder/actions/runs/46478289979)

| Hosted CI step | Elapsed time |
| --- | ---: |
| Clippy, workspace, all targets and features | 48 s |
| Workspace tests, all targets and features | 107 s |
| Verify release package contract | 4 s |

For production measurements, record the exact binary version and SHA, CPU/GPU and driver, OS, image dimensions and sample depth, page count, output profile, elapsed time, peak resident memory and output bytes. Report the maximum page dimensions and number of pages for each run. This project has no measured production page rate, whole-book memory ceiling or GPU speedup in the public performance record.

## CPU and GPU comparison

The optional `device-check` command reads clean, lettered and mask PNGs and compares their decoded samples in tiles of 16,384 pixels. It records the first uncovered changed pixel, tile counts per device, the adapter, fallback reason and elapsed milliseconds. The PNG readers restrict a scanline to 8 MiB. The tile limit applies to this comparison. Other stages allocate buffers appropriate to their own operation. [Verifier](https://github.com/KiaroSama/Numera-Comic-Builder/blob/2.2/rust/builder-gpu/src/lib.rs) · [PNG row handling](https://github.com/KiaroSama/Numera-Comic-Builder/blob/2.2/rust/builder-gpu/src/read.rs)

```sh
numera-comic-builder --json device-check --device cpu --clean clean.png --lettered lettered.png --mask layers/text-mask.png
numera-comic-builder --json device-check --device auto --clean clean.png --lettered lettered.png --mask layers/text-mask.png
```

Use the same three original files for both runs. Compare `valid`, `pixels_checked`, `changed_pixels` and `unmasked_changed_pixels` before comparing time. For a repeatable hardware claim, require positive `gpu_tiles`, the identified adapter and the exact binary digest. With the GPU feature enabled, explicit `--device gpu` fails when usable hardware cannot complete the check. An `auto` `device-check` run can use CPU, GPU or both. `doctor --device auto` probes candidates; `doctor --device cpu` skips discovery. The default `auto` book commands (`compose`, `build`, `resume`, `verify`) use the CPU comparator. Explicit `cpu` and `gpu` book runs expose `compute.selected_device` and `compute.gpu_tiles`. A candidate reported by `doctor` requires a successful hardware comparison before performance can be measured. [Cross-tile and transparent-pixel tests](https://github.com/KiaroSama/Numera-Comic-Builder/blob/2.2/rust/builder-gpu/tests/verification.rs)

## PDF storage and memory

| PDF quality | Image data written |
| --- | --- |
| `low` | 8-bit JPEG, quality 65. Downsample long edges over 1,200 px. |
| `medium` | 8-bit JPEG, quality 85. Downsample long edges over 2,400 px. |
| `high` | 8-bit JPEG, quality 95 at native size. |
| `lossless` | Native samples with Flate compression. Preserve supported color precision and alpha. |
| `max` | Native uncompressed samples. A page with alpha gets a separate uncompressed mask. |

For the JPEG presets, the exporter composites transparency over white. For a 2,000 × 3,000 page, 8-bit grayscale samples take 6,000,000 bytes before PDF objects and metadata. At the same dimensions, 16-bit RGBA uses 48,000,000 bytes including alpha. These are calculated sample sizes. The actual output also includes profiles, page structures and other metadata. [PDF implementation](https://github.com/KiaroSama/Numera-Comic-Builder/blob/2.2/rust/builder-export/src/pdf.rs)

The PDF exporter processes one page at a time and keeps a PDF object offset table. It materializes decoded page data and can allocate additional page-sized buffers for colors, masks, compression or resampling. MAX estimates free space before writing and publishes through a temporary file. Available RAM, free disk during the write and the largest individual page all matter. CPU/GPU selection does not change PDF encoding. [Exporter](https://github.com/KiaroSama/Numera-Comic-Builder/blob/2.2/rust/builder-export/src/lib.rs) · [16-bit readback checks](https://github.com/KiaroSama/Numera-Comic-Builder/blob/2.2/rust/builder-export/tests/publishing.rs)

## Intake bounds

The importer currently caps an encoded source at 512 MiB, an archive entry at 64 MiB, an image at 100 million pixels, and a selection's source inventory at 50,000 units where enforced. These are input checks. Production timing and memory still depend on the document, extraction needs and decoded page size. [Intake limits](https://github.com/KiaroSama/Numera-Comic-Builder/blob/2.2/rust/builder-io/src/lib.rs)

The portable x64 build jobs measure two synthetic books with 20 and 100 pages from the staged Linux and Windows binaries on that workflow SHA. The fixtures alternate grayscale 8- and 16-bit plates with a speech balloon and an outlined transformed sound effect. The JSON artifacts record the sample dimensions, trial elapsed time, sampled process working set, free-disk reserve, MAX and lossless file sizes, and the selected CPU or optional comparison backend. These measurements describe the native compositor and export. Hosted image throughput and costs require separate real service evidence.

[CI runs and measurement artifacts](https://github.com/KiaroSama/Numera-Comic-Builder/actions/workflows/ci.yml)

## Font maintenance and replay

The release retains Rustybuzz 0.20.1 and ttf-parser 0.25.1. Their RustSec maintenance notices identify HarfRust and Skrifa as maintained candidates. HarfRust 0.16.2 and Skrifa 0.50.0 both declare Rust 1.85 support. Rustybuzz is a direct dependency of rendering and verification; ttf-parser also arrives through Fontdue and PDF Oxide. Removing the direct shaper would leave other parser consumers. A switch requires identical glyph IDs, clusters, advances, line breaks, masks and archived book digests, or a versioned legacy replay path. The existing projective replay fixtures and the shaping baseline are the comparison controls. The replacement has not passed that compatibility gate on the four native targets, so this release retains the existing stack.

[Rustybuzz maintenance advisory](https://rustsec.org/advisories/RUSTSEC-2026-0206.html) · [ttf-parser maintenance advisory](https://rustsec.org/advisories/RUSTSEC-2026-0192.html) · [HarfRust](https://crates.io/crates/harfrust) · [Skrifa](https://crates.io/crates/skrifa)
