# Numera Comic Builder

[![CI](https://img.shields.io/github/actions/workflow/status/KiaroSama/Numera-Comic-Builder/ci.yml?label=CI&branch=main&style=flat-square&color=1B5E20)](https://github.com/KiaroSama/Numera-Comic-Builder/actions/workflows/ci.yml)
[![Gitleaks](https://img.shields.io/github/actions/workflow/status/KiaroSama/Numera-Comic-Builder/gitleaks.yml?label=Gitleaks&branch=main&style=flat-square&color=7B1FA2)](https://github.com/KiaroSama/Numera-Comic-Builder/actions/workflows/gitleaks.yml)
[![Release](https://img.shields.io/github/v/release/KiaroSama/Numera-Comic-Builder?include_prereleases&label=release&style=flat-square&color=2354A4)](https://github.com/KiaroSama/Numera-Comic-Builder/releases)
[![Rust](https://img.shields.io/badge/Rust-1.100.1-B7410E?logo=rust&style=flat-square&color=B7410E)](https://github.com/KiaroSama/Numera-Comic-Builder/blob/main/rust-toolchain.toml)
[![Release targets](https://img.shields.io/badge/targets-Windows%20%7C%20Linux%20x64%20%26%20arm64-005A9E?style=flat-square&color=005A9E)](https://github.com/KiaroSama/Numera-Comic-Builder/blob/main/docs/release.md)
[![License](https://img.shields.io/badge/license-GPL--3.0--or--later-775500?style=flat-square&color=775500)](https://github.com/KiaroSama/Numera-Comic-Builder/blob/main/LICENSE)
[![Repository size](https://img.shields.io/github/repo-size/KiaroSama/Numera-Comic-Builder?label=repo%20size&style=flat-square&color=6A4C93)](https://github.com/KiaroSama/Numera-Comic-Builder/tree/main)
[![PDF](https://img.shields.io/badge/export-PDF-9F1739?style=flat-square&color=9F1739)](https://github.com/KiaroSama/Numera-Comic-Builder/blob/main/docs/project-format.md)
[![Comics](https://img.shields.io/badge/export-CBZ%20%7C%20EPUB-315845?style=flat-square&color=315845)](https://github.com/KiaroSama/Numera-Comic-Builder/blob/main/docs/project-format.md)
[![Lettering](https://img.shields.io/badge/lettering-English-6A4700?style=flat-square&color=6A4700)](https://github.com/KiaroSama/Numera-Comic-Builder/blob/main/docs/architecture.md)
[![Plug-in packages](https://img.shields.io/badge/packages-5%20host%20formats-3D3F99?style=flat-square&color=3D3F99)](https://github.com/KiaroSama/Numera-Comic-Builder/blob/main/docs/plugin-compatibility.md)
[![Sponsor](https://img.shields.io/badge/Donate-support%20the%20author-A23878?style=flat-square&color=A23878)](#donate)

Numera Comic Builder adapts novels into monochrome English manga and comics. The Rust CLI keeps the original artwork, renders editable lettering onto a second edition and exports both editions for reading and translation.

## Installation

Download a platform archive from [Releases](https://github.com/KiaroSama/Numera-Comic-Builder/releases) after the corresponding CI and publication checks pass. Extract it to a directory you control. The executable is under `bin/`. See [release verification](docs/release.md) for checksums and signature evidence.

For an agent workflow, install the Claude Code plug-in or load the Codex skill. Cursor, Antigravity and Agent Plugins manifests use the same skill bundle. [Platform checks and install locations](docs/plugin-compatibility.md)

## Build a book

Use a project directory for the source and model artwork. The internal project preserves imported originals, the selected physical page range, the English script and rendered editions.

```sh
numera-comic-builder --project my-book init --title "Example novel"
numera-comic-builder --project my-book import --input source.pdf --first 1 --last 40
numera-comic-builder --project my-book plan
```

1. Resolve extraction and reading-order issues. Prepare the script and page plan with the host.
2. Render and review the depicted characters from six angles before making scene artwork. Bind the accepted cast revisions and costume states to the corresponding image job.
3. Check the image host's reference capacity. When a whole page exceeds it, use bounded panel jobs. Keep the returned art, including any artwork revised during review.
4. Assemble and letter the page. Use the printed text maps and readback to review the lettered and empty-balloon editions. Export with the desired format and quality.

Follow the [native walkthrough](docs/getting-started.md) or load the [canonical skill](skills/numera-comic-builder/SKILL.md) for the full workflow. [Architecture](docs/architecture.md) · [Project format](docs/project-format.md) · [Known limitations](docs/known-limitations.md) · [Requirements and evidence](docs/requirements.md)

## Author

KiaroSama and contributors.

## License

GPL-3.0-or-later. Font and skill licenses accompany their resources.

## Donate

See the repository owner's profile for support options.
