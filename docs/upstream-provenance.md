# Upstream provenance

The table distinguishes installed upstream resources from design references. The dates and commit IDs identify the material inspected on 2026-11-30. The presence of a paper or model card does not establish that a local checkpoint works on a particular GPU. No model weights are bundled.

| Project and inspected revision | License at inspection | Material used in Builder |
| --- | --- | --- |
| [Revayat Comic Skill](https://github.com/KiaroSama/Revayat-Comic-Skill/tree/af02401ac9124ff3ba97dcef4024b8d149408740) | GPL-3.0 family | Five host package families, nested voice guide, structured handoff and artifact-bound editorial review. Current Codex rejected its marketplace authentication value; Builder uses the value accepted by the tested client. |
| [Numera Comic Colorizer](https://github.com/KiaroSama/Numera-Comic-Colorizer-Skill/tree/09a28718cbf49a1c9e35ac564536857231194905) | GPL-3.0 family | Immutable originals, typed host exchanges and native-dimension checks in `builder-host`. |
| [Humanizer 4.0.0](https://github.com/blader/humanizer/tree/b48c832f0f809c1b5658edbb838c2521b72f2413) | MIT | English editorial skill in `skills/numera-comic-builder/references/voice/humanizer/`. The original guide and its license are distributed together. |
| [MangaFlow](https://github.com/flare200020/MangaFlow/tree/b517986089c0a726d0ff90a46911098d2af289b3) | Apache-2.0 | `plan --storyboard` fills the original `scene.txt` and `item.txt` to brief reusable backgrounds and visible props. The planner records references actually used by each panel. |
| [manga-generator](https://github.com/stockedge/manga-generator/tree/d194672ad387220dc8fac46eb98c38ce9d899c4d) | MIT | Scoped review design in the native storyboard. Each approval binds the bytes of the panel art and selected references. Updating a prop at the same path invalidates the panels that use it. |
| [TT_AutoManga](https://github.com/TTDiang2/TT_AutoManga/tree/3ad631803871016e5b6c5c3c69dd59f9491f521a) | MIT | Three sets of numeric slot coordinates from backend/composer_builtins.py are bundled in layouts.json. The native jobs layout-template command scales these slots for the selected page dimensions and reading direction. The SwarmUI client remains an external program. |
| [Codex Novel-to-Comic Studio](https://github.com/lhfer/codex-novel-to-comic-studio/tree/7c64ef96b0ccb28a55ae514e185e92cb2364daac) | MIT | Its story-before-page and reader-flow design informs the native storyboard. Builder checks essential beats, reviewed source spans, panel reading order, and visible cast before approving layouts. |
| [Inkstone](https://github.com/phaethix/inkstone/tree/c7e1c939e12757ce1b25bea36d3d1751497169ee) | MIT | The unmodified core/harness/data/stages/beats.md prompt, MIT license and upstream NOTICE are shipped. The native beat brief substitutes verified imported source spans, known elements and optional beat guidance. |
| [DiffSensei](https://github.com/jianzongwu/DiffSensei/tree/9fed2ab50c89f19da12d7796edfa6a41eebf23c8) | Source license unconfirmed. Model card separately labels weights MIT. | `jobs brief` emits the documented subject and dialogue box interface with normalized corners. It validates capacity, subject order and reviewed references. Builder independently implements this interface and does not distribute the upstream source. |
| [StoryDiffusion](https://github.com/HVision-NKU/StoryDiffusion/tree/8de45e424887766fdd84dc917436ff8605f00149) | Apache-2.0 | Two positive and negative string pairs from utils/style_template.py are bundled under the Apache license. Explicit StoryDiffusion style selections modify the actual job payload. Neural attention and weights require a separately installed inference runtime. |
| [Story2Board](https://github.com/DavidDinkevich/Story2Board/tree/92ef11077c3a596a32241e434b0c527ec54f2546) | MIT code. FLUX.1-dev weights have separate terms. | `jobs brief` prepares the published shot-script arguments and prompts. An accepted scene anchor is bound to its original file and receipt. The export prepares inputs for an external runner. |

The Gemini and Sunburst model cards identify different image endpoints. The provider payload command prepares their documented wire shapes offline. A host-reported or manually imported artifact carries that provenance explicitly. No named hosted model run is implied by an offline contract test. [Gemini model card](https://ai.google.dev/gemini-api/docs/models/gemini-3.1-flash-image) · [Sunburst model card](https://developers.openai.com/api/docs/models/gpt-image-2.6-sunburst.md)

## Reused resources

The portable bundle includes the data below under `skills/numera-comic-builder/references/upstream/`, together with each upstream license. The native binary embeds the same bytes. Runtime receipts identify the upstream file hash and the hash of the local data used.

| Installed resource | Change and scope | Upstream SHA-256 |
| --- | --- | --- |
| `tt-automanga/layouts.json` | The numeric slots and labels for `hero-br-4`, `hero-br-wide`, and `hero-splash` were extracted from the static template table. Builder stores the data as JSON. | `7032460987db7b99384a24248bc77aecb8daa892026ed766eb49a754a572ac3a` |
| `inkstone/beats.md` | Exact upstream bytes. `plan --beat-brief` binds the template to its selected source spans. | `065d26f4f71f668def0f2360fc2f5dcdb62709f9bccb3b48fec63a1c7563363a` |
| `mangaflow/scene.txt` | Exact upstream bytes. The storyboard uses this template for background reference briefs. | `a31800dfbbe17a760ae938b5703e7eae9ff920b10a762049f384e60c7bafdd18` |
| `mangaflow/item.txt` | Exact upstream bytes. The storyboard uses this template for prop reference briefs. | `b8b348617b9719f17aed4a550949a0b61f7a2abd3ba7cd28be5934d1345af002` |
| `storydiffusion/styles.json` | The `Comic book` and `Line art` positive/negative strings were extracted verbatim from the style table. Builder stores the pairs as JSON and renders exclusions as text on native hosts. | `f172a5a800a2f849796aa996127c5a1e6ba677e0e7387cb773f1145e30465352` |

The upstream executable clients and training code stay outside these resources. Each project has its own model compatibility and licensing requirements. [TT_AutoManga template declarations](https://github.com/TTDiang2/TT_AutoManga/blob/3ad631803871016e5b6c5c3c69dd59f9491f521a/backend/composer_builtins.py#L68-L80) · [Inkstone beat template](https://github.com/phaethix/inkstone/blob/c7e1c939e12757ce1b25bea36d3d1751497169ee/core/harness/data/stages/beats.md) · [StoryDiffusion preset declarations](https://github.com/HVision-NKU/StoryDiffusion/blob/8de45e424887766fdd84dc917436ff8605f00149/utils/style_template.py#L28-L35)

MangaFlow uses DejaVu Sans Regular in its renderer. TT_AutoManga uses Regular and Bold as Linux fallbacks. Builder includes the original DejaVu Sans 2.37 Regular, Bold, Oblique and Bold Oblique faces and retains the release's Bitstream Vera and Arev notices. Oblique and Bold Oblique are the font family's own slanted faces. [MangaFlow renderer](https://github.com/flare200020/MangaFlow/blob/b517986089c0a726d0ff90a46911098d2af289b3/pipeline/editor/rendering.py#L16-L48) · [TT_AutoManga fonts](https://github.com/TTDiang2/TT_AutoManga/blob/3ad631803871016e5b6c5c3c69dd59f9491f521a/backend/render/fonts.py#L15-L29) · [DejaVu 2.37](https://github.com/dejavu-fonts/dejavu-fonts/releases/tag/version_2_37)

Builder includes unchanged Comic Neue Regular, Bold and Bold Italic, Bangers Regular and Kalam Bold files from Google Fonts. Each family uses the SIL Open Font License 1.1. The installer distributes the licenses beside the font notices. Editable exports include the exact fonts and license files used by the book. [Font notices](../rust/builder-render/assets/NOTICE.txt) · [Comic Neue](https://github.com/google/fonts/tree/9b83905ab4e7a6034297ff95598d37644fb7d378/ofl/comicneue) · [Bangers](https://github.com/google/fonts/tree/c13390277dfb1fcc7415d84ef7ef9cfc1e52f8c1/ofl/bangers) · [Kalam](https://github.com/google/fonts/tree/6e4b84c976cadb3c49a40fd9a1c203e4f7fcf2da/ofl/kalam)

Rust checks cover [storyboard source and approval binding](https://github.com/KiaroSama/Numera-Comic-Builder/blob/2.3/rust/builder-core/tests/storyboard.rs), [template digests and host presets](https://github.com/KiaroSama/Numera-Comic-Builder/blob/2.3/rust/builder-host/tests/upstream.rs), and [shot geometry and continuity](https://github.com/KiaroSama/Numera-Comic-Builder/blob/2.3/rust/builder-host/tests/story_geometry.rs). The [workflow guide](getting-started.md) shows the corresponding commands.

## Packaged writing guides

| Pinned upstream | License | Static packaged material |
| --- | --- | --- |
| [Persian](https://github.com/Mojtaba-Alehosseini/persian-skill/tree/d7bab9cb741baa74e50c1aaba66d25b5c4280f79) | MIT | Guide, writing references, glossary and idioms; original LICENSE and NOTICE. |
| [Persian Writing](https://github.com/ali2000hos/persian-writing/tree/960d70a3cb3eff2a16f26bcdcc835bdcd2ea3c9f) | MIT | Guide, relevant translation/writing/localization references, RTL rule; original LICENSE and THIRD_PARTY_NOTICES. |
| [Avoid AI Writing](https://github.com/conorbronsdon/avoid-ai-writing/tree/48cd2aa4a556f3d28b497bc25f3b7a5579e7abe4) | MIT | Guide and pattern reference; original LICENSE and NOTICE. One sample literal Markdown-link is space-separated to pass portable link validation. |
| [UX Writing](https://github.com/batuhankarasakal/Skills/tree/36b162c1db8272ccd529eab8fb6636c07c2740ba/skills/ux-writing) | MIT | Guide and example; original LICENSE. |

Each standalone SKILL.md is a Builder-specific loader; UPSTREAM.md retains the source guide. No upstream tooling or fonts are bundled or required. All four guides must be loaded before drafting or reviewing any translation; rules apply by relevance, not indiscriminately.

The Persian Writing package includes relevant text references for prose craft, translation, register, localization, editorial rules, narrative structure, and short copy. The upstream office-format, font, document-generation, Iran forms, spreadsheet, programmatic cleanup service/API and external-tool references are excluded because Builder's own renderer/CLI owns those concerns. Avoid AI Writing's complete standalone guide, pattern reference and static examples are included; executable detector, category map tied to that implementation, router and tools are excluded. UX Writing ships the full guide and static example but not host-specific agent manifest or executable checks. All four are static writing guidance, not a claim of the upstream tools' full functionality.

One trailing whitespace character in the Persian Writing translation reference was removed for repository diff hygiene; the wording is unchanged.
