# Plugin compatibility

Choose one route per client. [Import the plugin](#host-discovery) if your client supports it, or [copy the five skills into a project](#project-skills). Using both can give you duplicate entries. You can also open a skill directly from a checkout or an extracted release.

| Callable skill | Starting material | Physical or native result |
| --- | --- | --- |
| [numera-comic-builder](../skills/numera-comic-builder/SKILL.md) | Book, source range and requested editions | Private project, accepted art and review records, exported reader or translation edition. |
| [numera-comic-storyboard](../skills/numera-comic-storyboard/SKILL.md) | Source spans, scene facts and reading order | Storyboard and native validation report with panel IDs, source coverage and approval status. |
| [numera-comic-cast](../skills/numera-comic-cast/SKILL.md) | Visible character, source period and costume | Six-view base PNG with source records, original digest, appearance state and measured pose rectangles. |
| [numera-comic-cast-renditions](../skills/numera-comic-cast-renditions/SKILL.md) | Physical base sheet and its provenance | Color, monochrome and sketch PNGs in `assets/cast/`, registered sheet revision and independent review decision. |
| [numera-comic-lettering](../skills/numera-comic-lettering/SKILL.md) | Accepted art, reading order and editable copy | Page text maps, `layers/text-mask.png`, `lettered.png` and `clean.png`. |

Every route keeps the [English Humanizer guide](../skills/numera-comic-builder/references/voice/humanizer/SKILL.md) under the builder skill. Claude Code also lists it separately. The Codex manifest points to the shared skills directory. Hosts with command support can expose `build`, `resume`, `inspect`, `review`, `repair`, `edit-text`, `export` and `doctor` as shortcuts.

Keep the [portable executable](#portable-installation) available for the steps that call the CLI. Configure the [optional MCP server](getting-started.md#run-from-an-agent-or-script) separately. Check image tools and model access in the session where you plan to render.

## Copilot shortcuts

The eight shortcuts under `com.github.copilot/commands/` mirror `commands/`. The verifier checks each pair byte for byte. Use the root Copilot plugin manifest to discover the five skills. If your host reads only skills, invoke the skill and use the corresponding CLI command.

## Host discovery

The 2.0.0 checkout includes 16 JSON files and one YAML manifest covering 13 formats and their marketplaces. Run `./bin/numera-comic-builder verify-plugins --source .` from the package root to check metadata against `config/plugin.json` and resources against `install/skill-files.txt`. To check discovery, start a fresh session in your client and look for all five names in the table above.

| Format | Files under the package root | How to load |
| --- | --- | --- |
| Agent Plugins 1.0.0 | `plugin.json` | Point the client at the directory containing the portable manifest and `skills/`. |
| Claude Code | `.claude-plugin/plugin.json`, `.claude-plugin/marketplace.json` | Try `claude --plugin-dir .` for one session or add the marketplace below. |
| Codex | `.codex-plugin/plugin.json`, `.agents/plugins/marketplace.json` | Add the checkout as a marketplace. Keep the portable root manifest alongside the Codex metadata. |
| Cursor | `.cursor-plugin/plugin.json`, `.cursor-plugin/marketplace.json` | Import the repository marketplace or use a local plugin directory. |
| Antigravity | `.antigravity-plugin/plugin.json` | Select the Antigravity descriptor when importing. The top-level `plugin.json` uses the Agent Plugins schema. |
| GitHub Copilot CLI | `.copilot-plugin/plugin.json` | Import the plugin directory in Copilot CLI. Check VS Code Copilot separately with [project skills](#project-skills). |
| Devin | `.devin-plugin/plugin.json` | Use the Devin plugin importer or copy the skill folders manually. |
| Kimi Code | `.kimi-plugin/plugin.json` | Import the local plugin or copy the skill folders manually. |
| Hermes | `.hermes-plugin/plugin.yaml` | The manifest declares five skills and no executable hooks. Use the [project installer](../.hermes-plugin/INSTALL.md) to place the skills. |
| Muse | `.muse-plugin/plugin.json`, `.muse-plugin/marketplace.json`, `.agents/plugins/marketplace.json` | Run `muse plugins validate .` at the package root. Muse can also [read the shared Codex catalog](https://meta-models.github.io/muse-code-sdk/1.4/guides/plugins/concepts/marketplaces-and-updates/). |
| OpenCode | `.opencode/opencode.json` | Start OpenCode in the package root. See [OpenCode setup](../.opencode/INSTALL.md). |
| Pi | `package.json` | Use the [local Pi package](../.pi/extensions/INSTALL.md) in a trusted project. |
| Gemini CLI | `gemini-extension.json` | Point the extension importer at the package root. |

For a persistent Claude Code install, use the repository marketplace.

```sh
claude plugin marketplace add KiaroSama/Numera-Comic-Builder
claude plugin install numera-comic-builder@numera-comic-builder-tools
```

For Codex, use a local checkout of the revision you want to inspect.

```sh
codex plugin marketplace add /absolute/path/to/Numera-Comic-Builder
codex plugin add numera-comic-builder@numera-comic-builder-tools
```

Factory Droid and Qwen Code can use the Claude-compatible marketplace. For Grok Build, use the portable directory. See the [Kiro instructions](../dev.kiro/INSTRUCTIONS.md) and [Hermes setup](../.hermes-plugin/INSTALL.md) for their local loading options.

## Project skills

Choose an existing workspace outside the package. From the extracted release, preview the destination first. The second command copies the skills into that workspace.

```sh
./bin/numera-comic-builder install-skills --source . --project "/path/to/workspace" --client codex --dry-run
./bin/numera-comic-builder install-skills --source . --project "/path/to/workspace" --client codex
```

On Windows use `bin\numera-comic-builder.exe`. When running from another directory, give `--source` the absolute path to the package root. The destination below is relative to `--project`.

| Client | `--client` value | Skill directory |
| --- | --- | --- |
| Claude Code | `claude` | `.claude/skills/` |
| Codex, Antigravity, Pi, Gemini CLI | `codex`, `antigravity`, `pi`, `gemini` | `.agents/skills/` |
| Cursor | `cursor` | `.cursor/skills/` |
| Kiro | `kiro` | `.kiro/skills/` |
| Cline | `cline` | `.cline/skills/` |
| Hermes | `hermes` | `.hermes/skills/` at the [trusted Git root](../.hermes-plugin/INSTALL.md) |
| OpenCode | `opencode` | `.opencode/skills/` |
| Copilot CLI, VS Code Copilot | `copilot`, `vscode` | `.github/skills/` |
| OpenClaw | `openclaw` | `skills/` |

`install-skills` copies the five complete skill folders, including references and licenses. It leaves identical copies alone and refuses linked targets, conflicting files and local edits. The preflight checks every destination before writing. If another writer claims a name during the copy, the command reports the folders already installed and leaves them in place. Even a dry run stops at the first conflict. To refresh a copy you own, close the client and move each differing skill folder to a fresh backup outside all skill directories. Run the preview again until it passes, then install and compare the result with your backup. For shared or linked folders, choose a separate workspace. An identical folder will be skipped. The command only copies skill files. It leaves account settings and MCP registration unchanged.

For an offline copy, keep the portable package nearby. Links to the recovery and project format guides open GitHub. The matching local copies are `docs/recovery.md` and `docs/project-format.md` under the package root.

### Other clients

For a user-wide install, manually copy all five directories from `skills/` into the folder your client reads. Common locations include `~/.agents/skills/` for Devin, `~/.kimi-code/skills/` for Kimi Code, `~/.vibe/skills/` for Vibe, `~/.trae/skills/` for Trae and `~/.nanobot/workspace/skills/` for Nanobot. Check for existing copies first. Keep the full directory tree so `numera-comic-builder/references/` stays beside its `SKILL.md`. Reopen the client and check that each skill appears once.

## Verification history

Claude Code 2.1.346 validated the expanded package on Linux x86_64 and listed all five skills, Humanizer and the eight commands. The validator flagged the missing catalog icon and indicated that the web catalog refuses packages containing executables. Use Claude Code for the portable package. Check discovery separately in each client.

The following local checks used isolated Linux x86_64 profiles and the packaged skill files. They did not submit prompts to a provider.

| Client | Check |
| --- | --- |
| Codex CLI 0.172.0-alpha.2 | Installed from the local marketplace. The app server returned all five skills on `skills/list`. |
| Copilot CLI 1.0.125 | `copilot --plugin-dir . plugin list --json` listed the enabled external plugin at version 2.0.0. |
| Gemini CLI 0.73.0 | Validated and linked the extension in a trusted test workspace. All five names appeared as enabled in `gemini skills list --all`. |
| OpenCode 1.19.6 | `opencode debug skill` listed all five names from the package root. |
| Pi 1.10.0 | The SDK resource loader read the local package and returned five names without diagnostics. |

Earlier checks on Linux x86_64 on November 30, 2026 used the following versions.

| Check | Observation |
| --- | --- |
| Claude Code 2.1.332 | `claude plugin validate .` passed and listed five comic skills, Humanizer, eight commands and the native binary. It suggested adding a directory listing icon. |
| Codex CLI 0.172.0-alpha.2 | A fresh profile installed the allowlisted package and `skills/list` returned all five comic skills. Loading only the compatibility manifest also exposed Humanizer and eight command proxies. |
| Static validation | The portable manifest passed the [Agent Plugins 1.0.0 schema](https://agent-plugins.org/schemas/1.0.0/plugin.schema.json). The Antigravity manifest passed the [v1 schema](https://antigravity.google/schemas/v1/plugin.json). Cursor and Antigravity still need native discovery checks. |

Separate native fixtures exercised the standalone storyboard and lettering procedures. The checks above cover package structure and discovery. Actual image generation needs a live run.

## Portable installation

The release directory contains its executable under `bin/`, the package allowlist, metadata and skill files. Install, update and uninstall take an explicit destination and support a dry run. The embedded package name and version must match the manifests. Installation checks every owned file before replacing it. A collision on the first install leaves the destination as it was. Update and uninstall require a receipt that identifies the package, its file list and its platform binary, with a SHA-256 digest for every entry.

Under the destination lock, the installer reserves a private workspace for each transaction before staging any file. It writes verified snapshots, publishes a recovery journal, then replaces each target from a working copy on that target’s filesystem. After an interruption it retires the files it can identify as its own. It also recognizes journals from earlier installers. A write interruption rolls the operation back the next time a modifying installer command uses the same destination. Recovery checks all affected targets and required backups before restoring any file. If it finds a conflict, it preserves the interrupted files and backups so the operator can resolve it and retry. Uninstall removes owned files whose hashes still match. It preserves other files and leaves the directory lock so concurrent callers can coordinate. Close the running application before updating its executable on Windows. The installer does not edit shell startup files or system-wide PATH.
