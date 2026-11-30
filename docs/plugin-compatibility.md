# Plugin compatibility

Version 0.1.0 ships one skill and seven manifest documents covering five package formats. The CLI verifies the manifests against `config/plugin.json` and checks every entry in `install/skill-files.txt`. Native loaders can impose additional constraints.

| Family | Package | Observation on 2026-11-30, Linux x86_64 |
| --- | --- | --- |
| Agent Plugins | `plugin.json` and `.agents/plugins/marketplace.json` | Root manifest passed the published 1.0.0 schema. Codex accepted the local marketplace entry. |
| Claude Code | `.claude-plugin/plugin.json`, `.claude-plugin/marketplace.json` | Claude Code 2.1.332 validated the package, discovering the Builder and Humanizer skills and all eight commands. It suggested a directory listing icon. |
| Codex | `.codex-plugin/plugin.json` plus the root manifest extension | Codex CLI 0.172.0-alpha.2 added the local marketplace and installed Builder 0.1.0. Its loader accepts `ON_USE` as the authentication policy. |
| Cursor | `.cursor-plugin/plugin.json` | Manifest has the template’s directory-valued skills and commands. A native Cursor installation test is still open. |
| Antigravity | `.antigravity-plugin/plugin.json` | Manifest passed the published v1 JSON schema. A native host installation test is still open. |

[Agent Plugins schema](https://agent-plugins.org/schemas/1.0.0/plugin.schema.json) · [Antigravity schema](https://antigravity.google/schemas/v1/plugin.json)

In Claude Code, add the marketplace with `claude plugin marketplace add KiaroSama/Numera-Comic-Builder`, then run `claude plugin install numera-comic-builder@numera-comic-builder-tools`. For a local checkout, Codex accepts `codex plugin marketplace add /absolute/path/to/Numera-Comic-Builder` followed by `codex plugin add numera-comic-builder@numera-comic-builder-tools`. The installed skill uses whichever image tool the host actually supplies. Tool visibility, model access and live generation need separate evidence.

## Portable installation

The release directory contains its executable under `bin/`, the package allowlist, metadata and skill files. Install, update and uninstall take an explicit destination and support a dry run. The embedded package name and version must match the manifests. Installation checks every owned file before replacing it and refuses collisions with an unrelated file.

Each transaction stages old and new bytes before publishing a journal. A write interruption rolls the operation back the next time a modifying installer command uses the same destination. An external change to a target during recovery leaves the backups in place and produces a diagnostic. Uninstall removes owned files whose hashes still match. It preserves other files and leaves the directory lock so concurrent callers can coordinate. Close the running application before updating its executable on Windows. The installer does not edit shell startup files or system-wide PATH.
