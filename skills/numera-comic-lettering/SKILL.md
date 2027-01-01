---
name: numera-comic-lettering
description: Use when accepted comic or manga page art needs English dialogue, captions, signs or sound effects, when an existing line needs editing, or when a translator needs empty balloons and editable page layers.
---

# Numera Comic Lettering

In a Codex plugin installation, select `numera-comic-builder:numera-comic-lettering` directly. Start with accepted full-resolution page art, the English copy, its speakers and the reading direction. A manga can have RGB opening pages ahead of the grayscale story. For new artwork, start with the unlettered master and compose the shells and words as separate layers. An existing translation project can supply reusable empty shells from a clean layered source. Keep each original file and its SHA-256. An editable Numera ZIP can supply the composition and local assets after extraction.

Use the installed `numera-comic-builder` executable, or its absolute path under `bin`. Run the commands from a private working directory. For a new job, initialize it with `numera-comic-builder init --title "Rain"`. An existing project can go straight to the lettering pass.

## Write spoken English

Before editing, drafting or reviewing any translation, load all four packaged writing skills via the mandatory [writing and translation workflow](../numera-comic-builder/references/voice/index.md) and check the final text against its source. Apply the bundled Humanizer guide to the English draft. Read each line aloud in the speaker's voice. Use natural contractions, short reactions and conversational word order. Preserve the speaker's intent, names, who knows what and which details are uncertain. Keep a character's register through their word choice and rhythm. [English Humanizer](../numera-comic-builder/references/voice/humanizer/SKILL.md)

Choose the delivery before fitting the box. For manga, use `comic_neue_bold` for speech, `comic_neue_regular` for a whisper, and `comic_neue_bold_italic` for thoughts or strong stress. Use `kalam_bold` when a caption calls for a handwritten voice and `bangers_regular` for impact lettering. Keep quiet speech legible at page size. Set `font_size` and `min_font_size` for each region. DejaVu Sans remains available for a conventional sans-serif treatment.

Set short explanations with the speaker's usual lettering when that person says the line. Put narrator context in `caption` regions and keep a consistent look for remote speech. A supplemental reading note has its own page and heading after the story. Preserve its source spans and check that the reader learns the needed facts before the panels that rely on them.

## Place the words

Put `composition.json` beside the page PNGs. Coordinates are native pixels from the top left. List pages and regions in reading order. Choose a box inside an existing empty balloon for `on_art_text`. Use `dialogue` with `balloon_shape: "oval"` for an oval speech shell and `tail_x` and `tail_y` for its tip. A `whisper` can use the same shape with a dashed rim. Use `caption` for a caption box and `sfx` for lettering directly on art. Preserve existing page, panel, region, source-span and beat IDs.

This example fits a 320 × 480 unlettered master with room near the speaker and beside the falling drop.

```json
{
  "title": "Rain",
  "reading_direction": "rtl",
  "pages": [{
    "id": "p1", "art": "rain.png",
    "regions": [
      {"id":"voice","panel_id":"window","kind":"dialogue","speaker":"May","text":"Hear that?","x":146,"y":44,"w":132,"h":64,"tail_x":180,"tail_y":135,"balloon_shape":"oval","font_face":"comic_neue_bold","font_size":22,"min_font_size":18},
      {"id":"drop","panel_id":"window","kind":"sfx","text":"PLIP","x":38,"y":300,"w":100,"h":48,"font_face":"bangers_regular","font_size":26,"effect":{"matrix":[0.985,0.174,-4,-0.174,0.985,9,0,0,1],"bend_px":3,"outline_px":1,"outline_ink":255}}
    ]
  }]
}
```

Fit the copy at reading size. For manga, lead the eye from the right along the path approved on the raw plate. Point each speech tail toward its visible speaker. Place balloons in quiet art and protect faces, hands and any object that carries the beat. Use `shout` for a burst and `thought` for a scalloped shell. For an unframed thought, use `on_art_text` with italic lettering and an outline if the background calls for it. Check how a whisper or a shout reads next to ordinary speech at the same width. Anchor sound effects to the point and direction of the action, and leave planned silent panels clear. An optional page-sized 8-bit grayscale `effect.occlusion` mask can hide letters behind foreground ink.

Keep the physical trim and planned fold when fitting copy. If a line crowds the box, rewrap it, move it near the speaker or use a deliberate caption reserve with a clear handoff to the next image. Review the same reading path on the unlettered and lettered pages. [Raw plate review](../numera-comic-builder/references/story-and-style.md#review-the-raw-plate)

## Verify and deliver

```sh
numera-comic-builder compose --manifest composition.json
numera-comic-builder verify
```

For an imported source, write the ordered mapping to `book/plans/story.json` with the current source digest, matching page IDs, source pages and retained span IDs. Save `numera-comic-builder --json plan --manifest book/plans/story.json` to `book/plans/coverage.json`. Resolve pending regions and unmapped source text. A source-free book skips these files. If composition uses `--out proof`, keep the plans under `proof/plans/` and pass `--book proof` to verify, review and export. An incomplete source-linked build or resume exits 4.

```sh
numera-comic-builder review
```

Both editions share each page's art, color mode, crop, resolution and balloon shells. The revision also retains `art.png` before the shells and glyphs were drawn. Verification reconstructs the union of glyph and effect masks and checks for zero pixel changes outside it. Inspect the clean and lettered pages together at reading size, including the transition out of the colored introduction and the last story beat before any extras. Give the current `book_digest`, `dependency_sha256` and both editions to an independent reviewer. Copy both digests from `review` to the evidence JSON, along with the reviewer ID and an `observations` array recording the panel, speaker, fit, SFX and clean art they examined.

```sh
numera-comic-builder review --reviewer reader --decision approved --evidence review.json
numera-comic-builder export --edition lettered --quality max --output lettered.pdf
numera-comic-builder export --edition clean --quality max --output clean.pdf
numera-comic-builder export --kind editable --output editable.zip
```

Use the actual reviewer's ID and decision. Open both PDFs and check the ZIP for the composition, fonts, original art, masks and text maps. To revise one line, run `numera-comic-builder text set --manifest composition.json --page p1 --region voice --text "Hear that?"`. Recompose from the same master, verify the new revision and obtain a fresh review before replacing the exports.

## Acting review

Check the unlettered page beside the proof. Move a balloon if it hides a gaze target, a change of grip or a reaction. Preserve the empty interval around a silent beat.
