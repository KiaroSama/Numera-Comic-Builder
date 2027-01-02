# Plugin compatibility

Choose one route per client. [Import the plugin](#host-discovery) if your client supports it, or [copy the nine skills into a project](#project-skills). Using both can give you duplicate entries. You can also open a skill directly from a checkout or an extracted release.

| Callable skill | Starting material | Physical or native result |
| --- | --- | --- |
| [numera-comic-builder](../skills/numera-comic-builder/SKILL.md) | Book, source range and requested editions | Private project, accepted art and review records, exported reader or translation edition. |
| [numera-comic-storyboard](../skills/numera-comic-storyboard/SKILL.md) | Source spans, scene facts and reading order | Storyboard and native validation report with panel IDs, source coverage and approval status. |
| [numera-comic-cast](../skills/numera-comic-cast/SKILL.md) | Visible character, source period and costume | Six-view base PNG with source records, original digest, appearance state and measured pose rectangles. |
| [numera-comic-cast-renditions](../skills/numera-comic-cast-renditions/SKILL.md) | Physical base sheet and its provenance | Color, monochrome and sketch PNGs in `assets/cast/`, registered sheet revision and independent review decision. |
| [numera-comic-lettering](../skills/numera-comic-lettering/SKILL.md) | Accepted art, reading order and editable copy | Page text maps, `layers/text-mask.png`, `lettered.png` and `clean.png`. |
| [persian](../skills/persian/SKILL.md) | Persian source or target text | Source and language-specific review. |
| [persian-writing](../skills/persian-writing/SKILL.md) | Persian translation or writing | Natural, mechanically correct localized text. |
| [avoid-ai-writing](../skills/avoid-ai-writing/SKILL.md) | Draft or translated copy | Context-appropriate editorial review. |
| [ux-writing](../skills/ux-writing/SKILL.md) | Signs, labels, captions, reader-facing copy | Clear concise text with source meaning preserved. |

Every translation uses the [mandatory writing workflow](../skills/numera-comic-builder/references/voice/index.md).

Every route keeps the [English Humanizer guide](../skills/numera-comic-builder/references/voice/humanizer/SKILL.md) under the builder skill. Claude Code also lists it separately. The Codex manifest points to the shared skills directory. Hosts with command support can expose `build`, `resume`, `inspect`, `review`, `repair`, `edit-text`, `export` and `doctor` as shortcuts.

Keep the [portable executable](#portable-installation) available for the steps that call the CLI. Configure the [optional MCP server](getting-started.md#run-from-an-agent-or-script) separately. Check image tools and model access in the session where you plan to render.

## Copilot shortcuts

The eight shortcuts under `com.github.copilot/commands/` mirror `commands/`. The verifier checks each pair byte for byte. Use the root Copilot plugin manifest to discover the nine skills. If your host reads only skills, invoke the skill and use the corresponding CLI command.

## Host discovery

The 2.4.0 checkout includes 17 manifests (16 JSON files and one YAML) covering 13 formats and their marketplaces. It ships five authoring and four writing skills and eight command shortcuts. Run `./bin/numera-comic-builder verify-plugins --source .` from the package root to check metadata against `config/plugin.json` and resources against `install/skill-files.txt`. To check discovery, start a fresh session in your client and look for all nine names in the table above.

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
| Hermes | `.hermes-plugin/plugin.yaml` | The manifest declares nine skills and no executable hooks. Use the [project installer](../.hermes-plugin/INSTALL.md) to place the skills. |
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

### Check the loaded version

From the intended portable root, run `./bin/numera-comic-builder --json doctor --device cpu`. Compare its `version` and `source_commit` with the version in `config/plugin.json` and the release commit. On Windows use `bin\numera-comic-builder.exe`. Source builds without a source stamp can report `null` for `source_commit`.

In the host, inspect the source path for each of the nine loaded skills. For example, Codex `skills/list` reports the source from the active app-server context. Compare the current source file with the corresponding packaged `SKILL.md`. If the loaded files, descriptor version and executable match the same release, record that release and the client version. If the host points to an older cached package (such as 0.1.1) while the portable root reports 2.4.0, the versions differ. If the client does not expose source paths or the source commit is unknown, record discovery or binary provenance as indeterminate until the evidence is available. Restart a fresh session after an explicitly approved update to the selected plugin or project installation and repeat the check.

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

For a user-wide install, manually copy all nine directories from `skills/` into the folder your client reads. Common locations include `~/.agents/skills/` for Devin, `~/.kimi-code/skills/` for Kimi Code, `~/.vibe/skills/` for Vibe, `~/.trae/skills/` for Trae and `~/.nanobot/workspace/skills/` for Nanobot. Check for existing copies first. Keep the full directory tree so `numera-comic-builder/references/` stays beside its `SKILL.md`. Reopen the client and check that each skill appears once.

## Discovery evidence

Historical observations from the 2.0.0 release, recorded December 20, 2026. The isolated Linux x64 profiles listed below used packaged skills and did not submit provider prompts. No native discovery check for the 2.4.0 package is claimed by these results. The extracted portable executable is the expected binary location, but the discovery checks did not establish which executable the hosts would invoke.

| Host family | Version and checked artifact | Discovery method | Outcome |
| --- | --- | --- | --- |
| Agent Plugins | 1.0.0 manifest | Schema validation only | Unverified native discovery |
| Claude Code | 2.1.346, 2.0.0 package | Validator and skill list | Verified for that client/package |
| Codex | 0.172.0-alpha.2, 2.0.0 package | App server `skills/list` after local marketplace install | Verified for that client/package |
| Cursor | Manifest only | Static inventory | Unverified native discovery |
| Antigravity | Manifest only | Schema validation | Unverified native discovery |
| GitHub Copilot CLI | 1.0.125, 2.0.0 package | `copilot --plugin-dir . plugin list --json` | Verified plugin enabled, skill discovery unverified |
| Devin | Descriptor only | Static inventory | Unverified native discovery |
| Kimi Code | Descriptor only | Static inventory | Unverified native discovery |
| Hermes | YAML descriptor only | Static inventory | Unverified native discovery |
| Muse | Descriptors only | Static inventory | Unverified native discovery |
| OpenCode | 1.19.6, 2.0.0 package | `opencode debug skill` | Verified for that client/package |
| Pi | 1.10.0, 2.0.0 package | SDK resource loader | Verified for that client/package |
| Gemini CLI | 0.73.0, 2.0.0 package | `gemini skills list --all` after trusted extension link | Verified for that client/package |

Claude Code also listed Humanizer and eight commands. It flagged a missing catalog icon and indicated that the web catalog refuses packages containing executables. Record a new dated row with client version, package version, actual skill source, discovery method, executable path class (checkout, portable root, cache, or unknown) and outcome for each additional native check.

Earlier checks on Linux x86_64 on November 30, 2026 used the following versions.

| Check | Observation |
| --- | --- |
| Claude Code 2.1.332 | `claude plugin validate .` passed and listed five comic skills, Humanizer, eight commands and the native binary. It suggested adding a directory listing icon. |
| Codex CLI 0.172.0-alpha.2 | A fresh profile installed the allowlisted package and `skills/list` returned all five comic skills. Loading only the compatibility manifest also exposed Humanizer and eight command proxies. |
| Static validation | The portable manifest passed the [Agent Plugins 1.0.0 schema](https://agent-plugins.org/schemas/1.0.0/plugin.schema.json). The Antigravity manifest passed the [v1 schema](https://antigravity.google/schemas/v1/plugin.json). Cursor and Antigravity still need native discovery checks. |

Separate native fixtures exercised the standalone storyboard and lettering procedures. The checks above cover package structure and discovery. Actual image generation needs a live run.

## Portable installation

The installer recognizes the recorded file lists for 0.1.0, 2.0.0, 2.1.0, 2.2.0 and 2.3.0. If the receipt conflicts with the inventory, it stops before changing files. A dry run reports `old_version`, `new_version` and `receipt_changed` even when the payload stays the same. A successful result with `cleanup_pending: true` means the change has already taken effect. Read `cleanup_message`, resolve the reported problem and let the next modifying operation finish cleanup.

The release directory contains its executable under `bin/`, the package allowlist, metadata and skill files. Install, update and uninstall take an explicit destination and support a dry run. The embedded package name and version must match the manifests. Installation checks every owned file before replacing it. A collision on the first install leaves the destination as it was. Update and uninstall require a receipt that identifies the package, its file list and its platform binary, with a SHA-256 digest for every entry.

Under the destination lock, the installer reserves a private workspace for each transaction before staging any file. It writes verified snapshots, publishes a recovery journal, then replaces each target from a working copy on that target’s filesystem. After an interruption it retires the files it can identify as its own. It also recognizes journals from earlier installers. A write interruption rolls the operation back the next time a modifying installer command uses the same destination. Recovery checks all affected targets and required backups before restoring any file. If it finds a conflict, it preserves the interrupted files and backups so the operator can resolve it and retry. Uninstall removes owned files whose hashes still match. It preserves other files and leaves the directory lock so concurrent callers can coordinate. Close the running application before updating its executable on Windows. The installer does not edit shell startup files or system-wide PATH.
