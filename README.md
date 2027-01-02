<div align="center">

<img src="docs/brand/Logo.png" width="240" alt="Numera Comic Builder">

# Numera Comic Builder

Adapt novels into English manga, comics and webtoons with original artwork, editable lettering and a matching clean edition.

[![Continuous integration](https://img.shields.io/github/actions/workflow/status/KiaroSama/Numera-Comic-Builder/ci.yml?branch=main&label=CI&style=flat-square)](https://github.com/KiaroSama/Numera-Comic-Builder/actions/workflows/ci.yml)
[![Workspace function coverage](https://kiarosama.github.io/Numera-Comic-Builder/coverage.svg)](https://github.com/KiaroSama/Numera-Comic-Builder/actions/workflows/ci.yml)
[![Gitleaks push scan](https://img.shields.io/github/actions/workflow/status/KiaroSama/Numera-Comic-Builder/gitleaks.yml?branch=main&event=push&label=Gitleaks&style=flat-square)](https://github.com/KiaroSama/Numera-Comic-Builder/actions/workflows/gitleaks.yml)
[![License](https://img.shields.io/github/license/KiaroSama/Numera-Comic-Builder?style=flat-square&color=2563eb)](LICENSE)
[![Latest tag](https://img.shields.io/github/v/tag/KiaroSama/Numera-Comic-Builder?style=flat-square&color=ea580c&label=tag)](https://github.com/KiaroSama/Numera-Comic-Builder/tags)
[![Latest release](https://img.shields.io/github/v/release/KiaroSama/Numera-Comic-Builder?include_prereleases&style=flat-square&color=dc2626&label=release)](https://github.com/KiaroSama/Numera-Comic-Builder/releases)
[![Workspace tests on Windows x64](https://img.shields.io/badge/dynamic/json?url=https%3A%2F%2Fapi.github.com%2Frepos%2FKiaroSama%2FNumera-Comic-Builder%2Fcommits%2Fmain%2Fcheck-runs%3Fcheck_name%3DRust%2520workspace%2520%2528windows-x64%2529%26filter%3Dlatest%26per_page%3D1&query=%24.check_runs%5B0%5D.conclusion&label=tests&style=flat-square&color=0d9488)](#testing-and-verification)
[![Pinned Rust toolchain](https://img.shields.io/badge/dynamic/toml?url=https%3A%2F%2Fraw.githubusercontent.com%2FKiaroSama%2FNumera-Comic-Builder%2Fmain%2Frust-toolchain.toml&query=%24.toolchain.channel&label=Rust&style=flat-square&color=8b5cf6)](https://github.com/KiaroSama/Numera-Comic-Builder/blob/2.2/rust-toolchain.toml)
[![Windows and Linux, x64 and arm64](https://img.shields.io/badge/platform-Linux%20%7C%20Windows%20%28x64%20%7C%20arm64%29-0891b2?style=flat-square)](#install)
[![Thirteen plugin formats and portable CLI](https://img.shields.io/badge/install-13%20formats%20%7C%20portable%20CLI-4f46e5?style=flat-square)](#install)
[![English documentation](https://img.shields.io/badge/docs-English-0284c7?style=flat-square)](docs/specification.md)
[![Repository size](https://img.shields.io/github/repo-size/KiaroSama/Numera-Comic-Builder?style=flat-square&color=ca8a04)](#workspace-layout)
[![Rust and optional wgpu](https://img.shields.io/badge/runtime-Rust%20%7C%20optional%20wgpu-059669?style=flat-square)](#architecture)
[![Manga, manhwa, manhua, and comics](https://img.shields.io/badge/scope-manga%20%7C%20manhwa%20%7C%20manhua%20%7C%20comics-e11d48?style=flat-square)](#overview)
[![Six stages and eight editorial roles](https://img.shields.io/badge/workflow-6%20stages%20%7C%208%20roles-7c3aed?style=flat-square)](docs/specification.md#142-six-stages-eight-role-entries)
[![Support donations](https://img.shields.io/badge/Support-donations-d04a9a?style=flat-square)](#donate)

</div>

## Overview

Builder takes a source range, keeps its original files and gives the agent a worklist of passages that need adaptation. The host reads the story, plans the panels, generates text-free art and submits the actual results. The Rust CLI ties them to their sources, places English lettering and exports the book.

A reader edition and a translation edition come from the same artwork. The translation edition retains the balloon shells with their wording removed. Each page has editable text and maps in JSON, CSV and Markdown. Manga, Western comic, manhwa, manhua and webtoon are available project styles. The default is monochrome manga with right-to-left reading order. [See the finished book structure](docs/project-format.md)

## Install

Look for the archive for your processor and operating system on the [Releases page](https://github.com/KiaroSama/Numera-Comic-Builder/releases). The trial and stable channels have different verification procedures. During development, a successful main-branch CI run offers time-limited, single-executable test artifacts. Use a checkout of that exact commit alongside a test executable for the skills and their package resources. [Verify a release](docs/release.md) · [Browse native CI artifacts](https://github.com/KiaroSama/Numera-Comic-Builder/actions/workflows/ci.yml)

| Platform | Release archive suffix | Executable after extraction |
| --- | --- | --- |
| Linux x64 | `x86_64-unknown-linux-gnu.tar.gz` | `bin/numera-comic-builder` |
| Linux arm64 | `aarch64-unknown-linux-gnu.tar.gz` | `bin/numera-comic-builder` |
| Windows x64 | `x86_64-pc-windows-msvc.zip` | `bin/numera-comic-builder.exe` |
| Windows arm64 | `aarch64-pc-windows-msvc.zip` | `bin/numera-comic-builder.exe` |

A portable archive needs no Rust toolchain. Run these from its extracted directory on Linux. On Windows, use `.\bin\numera-comic-builder.exe` in PowerShell 7.

```sh
./bin/numera-comic-builder --version
./bin/numera-comic-builder doctor
./bin/numera-comic-builder verify-plugins --source .
```

To copy the portable package to another directory, inspect the changes with `install --source . --destination DEST --dry-run`. Remove `--dry-run` when the destination is correct. Use `update --source . --destination DEST` for an existing installation and `uninstall --destination DEST` to remove files owned by Builder. Update and uninstall also accept `--dry-run`. Keep each book's work directory separate from the installation. [Installer ownership and recovery](docs/plugin-compatibility.md#portable-installation)

### Choose an agent skill

Install the **Numera Comic Builder** package once, then select the skill for the work at hand. Each name below opens its own instructions. The links also work when your host lets you read local files directly.

| Skill | When to call it | What you get |
| --- | --- | --- |
| [numera-comic-builder](skills/numera-comic-builder/SKILL.md) | Run a book from source selection through delivery. | A private project and, after composition, review and export, the requested book files. |
| [numera-comic-storyboard](skills/numera-comic-storyboard/SKILL.md) | Turn selected passages into scenes and panels. | A storyboard with source span IDs, ordered beats and drawing prompts. Native validation reports unresolved facts and panel approvals. |
| [numera-comic-cast](skills/numera-comic-cast/SKILL.md) | Find a character’s appearance for a particular arc or costume and make a turnaround. | A physical six-view PNG, its original sources and digest, measured view rectangles and appearance state. |
| [numera-comic-cast-renditions](skills/numera-comic-cast-renditions/SKILL.md) | Produce and review the color, monochrome and sketch versions of that turnaround. | Three PNGs, their file digests and a separately hashed cast revision that an independent reviewer can approve for story jobs. |
| [numera-comic-lettering](skills/numera-comic-lettering/SKILL.md) | Place or revise English dialogue, captions and sound effects on accepted art. | Editable text maps, a text mask and matching lettered and empty-balloon pages. |

For every translation or translation review, load all four standalone writing skills: [persian](skills/persian/SKILL.md), [persian-writing](skills/persian-writing/SKILL.md), [avoid-ai-writing](skills/avoid-ai-writing/SKILL.md) and [ux-writing](skills/ux-writing/SKILL.md). Follow the [mandatory writing workflow](skills/numera-comic-builder/references/voice/index.md); apply language-specific rules only where relevant.

For example, ask an installed host to “Use numera-comic-cast to find this character’s appearance in chapter six and prepare the six-view sheet.” The same nine skills and English Humanizer guide serve Agent Plugins, Claude Code, Codex, Cursor, Antigravity, Copilot CLI, Devin, Kimi Code, Muse, OpenCode, Pi and Gemini CLI. [Choose a loader and check host support](docs/plugin-compatibility.md).

For a project that reads skill folders directly, use one installation route per client. From the 2.2.0 package root, preview the copy into an existing workspace outside the package, then omit `--dry-run` to install. The command preserves local edits and leaves MCP settings alone. [All 13 client names and directories](docs/plugin-compatibility.md#project-skills)

```sh
./bin/numera-comic-builder install-skills --client copilot --project "/path/to/workspace" --dry-run
```

To use a marketplace instead, run the commands for your client.

```sh
claude plugin marketplace add KiaroSama/Numera-Comic-Builder
claude plugin install numera-comic-builder@numera-comic-builder-tools

codex plugin marketplace add /absolute/path/to/Numera-Comic-Builder
codex plugin add numera-comic-builder@numera-comic-builder-tools
```

The host supplies its authenticated image-generation tool. For a local workflow, connect a service implementing Builder's loopback exchange contract. The package includes the CLI and skills. Model accounts, weights, and OCR services have their own requirements. [Model and host matrix](docs/compatibility.md) · [Loopback service contract](skills/numera-comic-builder/references/local-service.md)

## Usage

The examples below assume the executable is on `PATH`. Start a book in a private directory. With a PDF, `--first` and `--last` include both physical pages and count covers.

```sh
numera-comic-builder --project my-book init --title "The Water Clock" --style manga --direction rtl
numera-comic-builder --project my-book import --input novel.pdf --first 1 --last 40
numera-comic-builder --project my-book inspect
numera-comic-builder --project my-book plan
```

1. Resolve missing text, mixed reading order and source uncertainties. Link the English story beats to the span IDs in `planning/source-work.json`. Add panels and pages as the story requires.
2. Research the era and verify the character's six views. Reuse supplied angles and complete any missing ones from the references. Keep matching color, monochrome and drawn-sketch sheets. Show them to the human and wait for an explicit decision before generating story images.
3. After the human approves the current cast packet, preflight each page against the host's reference capacity. The built-in host accepts up to five distinct images per request. Builder can prepare individual panel jobs when the whole page would exceed that limit. Keep the returned original and its receipt.
4. Assemble at native scale and place conversational English lettering. Use DejaVu Sans Regular, Bold, Oblique or Bold Oblique and adjust size to match delivery. Verify both editions and review the exact revision before exporting. For an imported source, generate the current coverage report and keep the audited plan alongside the composed book. [Follow the walkthrough](docs/getting-started.md)

For a commercial manga, plan the color cover and introductions, the monochrome story, and the final story beat before any back matter. Set the palette per page, then letter the reviewed unlettered originals. [Opening, panel flow and ending](skills/numera-comic-builder/references/story-and-style.md#plan-the-opening-story-and-ending)

| Command | Purpose |
| --- | --- |
| `init`, `doctor`, `inspect` | Create the project, inspect local capabilities, and read current source or book status. |
| `import`, `ocr`, `plan` | Index the source, record reviewed OCR, prepare a worklist, prepare an Inkstone source-span beat brief or validate a scene storyboard against source facts and editorial approvals. |
| `reference add/list/override`, `cast reference-plan/register/review/list` | Store original photos, check six-view coverage and record the matching sheet variants, appearance states and visual checks. |
| `cast approval-packet/human-approve` | Show the selected cast and current source to the human and record their decision before any story render. |
| `jobs layout-template` | Resolve a named TT_AutoManga panel layout into pixel rectangles for the current canvas and reading direction. |
| `jobs preflight-page/prepare-page` | Check reference capacity and retain a whole-page or panel job plan. |
| `jobs brief` | Prepare a DiffSensei or Story2Board recipe from a stored job and its geometry, ready for a separately installed compatible runner. |
| `jobs prepare/list/payload/reconcile/accept/submit-local` | Prepare a request, inspect its payload, reconcile attempts, accept original bytes or call an explicit loopback service. |
| `jobs page-assets/assemble-page`, `layout` | Recheck accepted originals, assemble a page and place panels and editable lettering regions. |
| `compose`, `build`, `resume`, `text set/import` | Compose an edition pair from a manifest, resume composition or revise editable strings. |
| `verify`, `device-check`, `review`, `repair` | Replay page composition, run the optional device comparison, inspect the book and record findings or decisions. |
| `export` | Write a PDF, PNG, CBZ, fixed-layout EPUB, sliced webtoon or editable ZIP. |
| `install-skills` | Preview or copy the nine skill directories to a named client workspace. |
| `mcp serve`, `verify-plugins`, `install/update/uninstall` | Run the stdio MCP service, validate package resources and manage the portable installation. |

Slash-separated command names in the table show alternatives. For example, run `numera-comic-builder jobs accept --help` for the arguments to accept a returned image. Scripts can pass `--project` to select a book and `--json` for compact output. MCP clients can connect to the same project over stdio. [Agent and script setup](docs/getting-started.md#run-from-an-agent-or-script)

After composing, verifying and approving the book, choose an export. For a lossless PDF, compressed data retain the frozen page samples. MAX uses uncompressed page image streams and may need substantially more disk space. [Output details and file size](docs/performance.md)

```sh
numera-comic-builder --project my-book export --edition lettered --quality lossless --output delivery/reader.pdf
numera-comic-builder --project my-book export --edition clean --quality lossless --output delivery/translation.pdf
numera-comic-builder --project my-book export --kind editable --output delivery/book-editable.zip
```

### Local compute

Use `--device cpu` to skip adapter discovery and compare pixels in software even without the GPU feature. On a GPU-enabled build, `--device gpu` requires hardware for pixel comparison in `compose`, `build`, `resume`, `verify` and `device-check`. A book reuses the same GPU pipeline across pages. Run `doctor --device gpu` to check for a candidate. `doctor --device cpu` skips probing. A successful comparison with nonzero `gpu_tiles` confirms execution. The default `auto` keeps book verification on CPU and lets `device-check` try hardware with a CPU fallback. Check `fallback_reason` and `selected_device` on `device-check`. Explicit device selection in book commands reports `compute.selected_device` and `compute.gpu_tiles`. The device choice applies to local pixel comparisons.

```sh
numera-comic-builder doctor --device cpu
numera-comic-builder --project book verify --device gpu
numera-comic-builder device-check --device gpu --clean clean.png --lettered lettered.png --mask mask.png
```

Decoding, layout, lettering and export use the CPU. For a CPU-only workflow, select a CPU host for image generation too. The CLI cannot change the hardware of an external image provider.

## Architecture

The host handles language, OCR when needed, image generation and visual decisions. Rust handles the source index, immutable files, request and review history, native page layout, lettering, paired-edition verification and export. The optional wgpu path compares clean and lettered page pixels against their mask. The output records whether hardware actually executed the comparison. [Data flow](docs/architecture.md) · [Reference selection and character review](docs/architecture.md#character-turnarounds-and-panel-approval)

## Workspace layout

| Path | Contents |
| --- | --- |
| [rust/](https://github.com/KiaroSama/Numera-Comic-Builder/tree/2.2/rust) | CLI and libraries for intake, storage, host jobs, layout, rendering, verification, delivery, installation and MCP. |
| [xtask/](https://github.com/KiaroSama/Numera-Comic-Builder/tree/2.2/xtask) | Release layout, dependency inventory and package checks. |
| [skills/](skills/) and [commands/](commands/) | Five callable comic skills, shared references, the English voice guide and host commands. |
| [config/](config/) and [install/](install/) | Plugin metadata, adapter examples and portable package allowlist. |
| [docs/](docs/) | [Specification](docs/specification.md), [implementation plan](docs/implementation-plan.md), [acceptance register](docs/requirements.md) and [provenance](docs/upstream-provenance.md). |

## Logging

An initialized book records command events in `logs/builder.jsonl`. Each record contains an RFC 3339 UTC timestamp, level and message. Warnings and errors also go to stderr. When reporting a problem, include the CLI version, command, exit status and a relevant log excerpt. A job ledger or provider payload can contain the original prompt, file paths or image data. Share a redacted excerpt when requesting support. [Recovery steps](docs/recovery.md) · [Issue tracker](https://github.com/KiaroSama/Numera-Comic-Builder/issues)

## Testing and verification

Dispatch main CI after pushing. The coverage job measures workspace functions with all features enabled. It fails at or below 85%. The [coverage badge](https://kiarosama.github.io/Numera-Comic-Builder/coverage.svg) shows the measured percentage and includes the commit in its SVG description. The commit shows distinct checks for repository hygiene, formatting and lint, package integrity, product tests, native workspace tests, portable builds and offline CLI acceptance. Linux and Windows x64 and arm64 each have a workspace test job and a portable build job. Dependency checks, CodeQL, Semgrep CE and Gitleaks run in separate workflows. [How to run and inspect CI](docs/verification.md) · [Main commit history](https://github.com/KiaroSama/Numera-Comic-Builder/commits/main/)

A real-book test also needs the source range, reviewed cast, actual image receipts and an editorial readback of the final pages. The structural verifier checks both editions and their masks. A reader checks the translation, depicted action, speaker and balloon placement. [Verification and evidence](docs/verification.md) · [Requirements and remaining checks](docs/requirements.md)

## Releases and tags

Tag `2.2` identifies the `2.2.0` package. Verify the [self-signed publisher fingerprint](docs/release.md) before trusting a download. The release workflow requires a successful main CI run and a passing Gitleaks push scan on the tagged commit before staging archives. Publication requires protected signing, checksums, archive signatures and provenance. Use the tag, executable version and verification material from the release you download. [Tags](https://github.com/KiaroSama/Numera-Comic-Builder/tags) · [Releases](https://github.com/KiaroSama/Numera-Comic-Builder/releases) · [Verification commands](docs/release.md)

## Limitations

Scanned pages, vertical Japanese and complex Persian or mixed reading order need confirmed text and reading order from a capable host or reader. Automatic comparisons cannot authenticate visual likeness, translator judgment or reviewer independence. Native loader coverage varies by host. Whole-book peak memory, GPU speedups and named online model access need workload-specific measurement. [Known limitations](docs/known-limitations.md) · [Compatibility](docs/compatibility.md) · [Performance](docs/performance.md)

## Author

Kiaro Sama maintains Numera Comic Builder. [GitHub profile](https://github.com/KiaroSama)

## License

Copyright (c) Kiaro Sama. Released under the [GNU General Public License v3.0 or later](LICENSE).

## Donate

| Currency | Network | Address |
| --- | --- | --- |
| Bitcoin (BTC) | Bitcoin | `bc1qmth5m03pu5hujw5xw5jmywam3jj3sqwqupesdt` |
| USDT, BNB, USDC, etc. | BEP20 | `0x0Bd0BA443a8B9cf15922bf7f0Bb0a4b495fD06Ef` |
| USDT, TRX, USDC, etc. | TRC20 | `TWBA3xFTqgZAeAYMxqo85xWnzvty3DcAhw` |
| Ethereum (ETH) | ERC20 | `0x0Bd0BA443a8B9cf15922bf7f0Bb0a4b495fD06Ef` |
| TON | TON | `UQCN8Umo_OfOWqImZetQsrNStPcmLkMAKajFyiCOhso23NDb` |
| Litecoin (LTC) | LTC | `ltc1qntqnnrunadurnw4cshv3qgspywrueyyeyngwuy` |
| Solana (SOL) | Solana | `7B2wkczUjmkDhETwQuknBL8sUsbuV7nErxc317TmQuwR` |
| Polygon (POL) | Polygon | `0x0Bd0BA443a8B9cf15922bf7f0Bb0a4b495fD06Ef` |
