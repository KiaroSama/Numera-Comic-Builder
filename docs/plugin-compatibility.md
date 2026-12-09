# Plugin compatibility

The Numera Comic Builder package exposes five comic skills through five manifest formats. Select a skill by name after installing the package. With a local checkout or extracted release, open the corresponding `SKILL.md` directly.

| Callable skill | Starting material | Physical or native result |
| --- | --- | --- |
| [numera-comic-builder](../skills/numera-comic-builder/SKILL.md) | Book, source range and requested editions | Private project, accepted art and review records, exported reader or translation edition. |
| [numera-comic-storyboard](../skills/numera-comic-storyboard/SKILL.md) | Source spans, scene facts and reading order | Storyboard and native validation report with panel IDs, source coverage and approval status. |
| [numera-comic-cast](../skills/numera-comic-cast/SKILL.md) | Visible character, source period and costume | Six-view base PNG with source records, original digest, appearance state and measured pose rectangles. |
| [numera-comic-cast-renditions](../skills/numera-comic-cast-renditions/SKILL.md) | Physical base sheet and its provenance | Color, monochrome and sketch PNGs in `assets/cast/`, registered sheet revision and independent review decision. |
| [numera-comic-lettering](../skills/numera-comic-lettering/SKILL.md) | Accepted art, reading order and editable copy | Page text maps, `layers/text-mask.png`, `lettered.png` and `clean.png`. |

The package includes the English Humanizer voice guide and eight command shortcuts. Claude Code and the Codex compatibility manifest also expose Humanizer directly. The Agent Plugins root manifest exposes the five comic skills in Codex. They can read the bundled voice guide during their workflows.

## Host discovery

The CLI checks `config/plugin.json`, the family manifests and the paths in `install/skill-files.txt`. Host evidence below describes observations on Linux x86_64 on November 30, 2026.

| Family | Manifest or marketplace | Verification scope |
| --- | --- | --- |
| Agent Plugins | `plugin.json`, `.agents/plugins/marketplace.json` | The five-skill package manifest passed the published 1.0.0 JSON Schema. The Codex row covers the marketplace test. |
| Claude Code | `.claude-plugin/plugin.json`, `.claude-plugin/marketplace.json` | Claude Code 2.1.332 passed `claude plugin validate .` and enumerated all five names above, Humanizer, eight commands and the native binary. It suggested adding a directory listing icon. |
| Codex | `.codex-plugin/plugin.json` and the root manifest extension | Codex CLI 0.172.0-alpha.2 installed the allowlisted package in a fresh profile. `skills/list` returned all five names. A separate compatibility-manifest-only load also exposed Humanizer and the eight command proxies. |
| Cursor | `.cursor-plugin/plugin.json` | The manifest points to the skill and command directories. Native installation and discovery remain unverified. |
| Antigravity | `.antigravity-plugin/plugin.json` | The five-skill manifest passed the published v1 JSON Schema. Native installation and discovery remain unverified. |

These fresh inventories supersede the earlier single-comic-skill inventory. Separate native fixtures exercised the standalone storyboard and lettering procedures. Image tool visibility, model access and actual generation require their own observations. [Agent Plugins schema](https://agent-plugins.org/schemas/1.0.0/plugin.schema.json) · [Antigravity schema](https://antigravity.google/schemas/v1/plugin.json)

For a local Codex test, use the checkout of the revision you want to inspect. For Claude Code, install the corresponding version from its marketplace and reload the session.

```sh
claude plugin marketplace add KiaroSama/Numera-Comic-Builder
claude plugin install numera-comic-builder@numera-comic-builder-tools
codex plugin marketplace add /absolute/path/to/Numera-Comic-Builder
codex plugin add numera-comic-builder@numera-comic-builder-tools
```

## Portable installation

The release directory contains its executable under `bin/`, the package allowlist, metadata and skill files. Install, update and uninstall take an explicit destination and support a dry run. The embedded package name and version must match the manifests. Installation checks every owned file before replacing it. A collision on the first install leaves the destination as it was. Update and uninstall require a receipt that identifies the package, its file list and its platform binary, with a SHA-256 digest for every entry.

Under the destination lock, the installer reserves a private workspace for each transaction before staging any file. It writes verified snapshots, publishes a recovery journal, then replaces each target from a working copy on that target’s filesystem. After an interruption it retires the files it can identify as its own. It also recognizes journals from earlier installers. A write interruption rolls the operation back the next time a modifying installer command uses the same destination. Recovery checks all affected targets and required backups before restoring any file. If it finds a conflict, it preserves the interrupted files and backups so the operator can resolve it and retry. Uninstall removes owned files whose hashes still match. It preserves other files and leaves the directory lock so concurrent callers can coordinate. Close the running application before updating its executable on Windows. The installer does not edit shell startup files or system-wide PATH.
