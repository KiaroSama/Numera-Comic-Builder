---
name: numera-comic-lettering
description: Use when accepted comic or manga page art needs English dialogue, captions, signs or sound effects, when an existing line needs editing, or when a translator needs empty balloons and editable page layers.
---

# Numera Comic Lettering

In a Codex plugin installation, select `numera-comic-builder:numera-comic-lettering` directly. Start with an accepted full-resolution grayscale PNG for each page, the English copy, its speaker and the reading direction. If words are already baked into the only master, obtain the accepted text-free art or a clean layered source. Keep each original file and its SHA-256. An existing editable Numera ZIP can supply the full composition and its local assets after extraction.

Use the installed `numera-comic-builder` executable, or its absolute path under `bin`. Run the commands from a private working directory. For a new job, initialize it with `numera-comic-builder init --title "Rain"`. An existing project can go straight to the lettering pass.

## Write spoken English

Apply the bundled Humanizer guide to the English draft. Read each line aloud in the speaker's voice. Use natural contractions, short reactions and conversational word order. Preserve the speaker's intent, names, who knows what and which details are uncertain. Keep a character's register through their word choice and rhythm. [English Humanizer](../numera-comic-builder/references/voice/humanizer/SKILL.md)

Choose the delivery before fitting the box. Start normal speech at `dejavu_sans_regular`. Use `dejavu_sans_oblique` for a thought, quiet aside or gentle stress. Use `dejavu_sans_bold` for a call or sharp command and `dejavu_sans_bold_oblique` for a strong emotional push or moving sound effect. Use `font_size` and `min_font_size` to keep that difference visible without making quiet words hard to read.

## Place the words

Put `composition.json` beside the page PNGs. Coordinates are native pixels from the top left. List pages and regions in reading order. Choose a box inside an existing empty balloon for `on_art_text`. Use `dialogue` with `tail_x` and `tail_y` when a new shell and tail are needed. Use `caption` for a caption box and `sfx` for lettering directly on art. Preserve existing page, panel, region, source-span and beat IDs.

This example fits a 320 × 480 master with a blank balloon near its top and room beside the falling drop.

```json
{
  "title": "Rain",
  "reading_direction": "rtl",
  "pages": [{
    "id": "p1", "art": "rain.png",
    "regions": [
      {"id":"voice","panel_id":"window","kind":"on_art_text","speaker":"May","text":"Hear that?","x":146,"y":44,"w":132,"h":46,"font_face":"dejavu_sans_oblique","font_size":22,"min_font_size":18},
      {"id":"drop","panel_id":"window","kind":"sfx","text":"PLIP","x":38,"y":300,"w":100,"h":48,"font_face":"dejavu_sans_bold_oblique","font_size":26,"effect":{"bend_px":3,"outline_px":1,"outline_ink":255}}
    ]
  }]
}
```

Fit the copy at reading size. Move the box or rewrap the line if it crosses a face, a panel edge or another balloon. Keep SFX by their source. An optional page-sized 8-bit grayscale `effect.occlusion` mask can hide letters behind foreground ink.

## Verify and deliver

```sh
numera-comic-builder compose --manifest composition.json
numera-comic-builder verify
numera-comic-builder review
```

Both editions share the art, crop, resolution and balloon shells. Verification reconstructs the union of glyph and effect masks and checks for zero pixel changes outside it. Inspect the clean and lettered pages together at reading size. Give the current `book_digest` and both editions to an independent reviewer. Their evidence JSON contains that digest, their `reviewer` ID and an `observations` array recording the panel, speaker, fit, SFX and clean art they examined.

```sh
numera-comic-builder review --reviewer reader --decision approved --evidence review.json
numera-comic-builder export --edition lettered --quality max --output lettered.pdf
numera-comic-builder export --edition clean --quality max --output clean.pdf
numera-comic-builder export --kind editable --output editable.zip
```

Use the actual reviewer's ID and decision. Open both PDFs and check the ZIP for the composition, fonts, original art, masks and text maps. To revise one line, run `numera-comic-builder text set --manifest composition.json --page p1 --region voice --text "Hear that?"`. Recompose from the same master, verify the new revision and obtain a fresh review before replacing the exports.
