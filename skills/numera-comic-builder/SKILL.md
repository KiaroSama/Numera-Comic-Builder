---
name: numera-comic-builder
description: Adapt novels and illustrated prose into English manga, comics, manhwa, manhua or webtoons using source-linked page plans, a host image tool, editable lettering and paired exports.
---

# Numera Comic Builder

Use the portable `bin/numera-comic-builder` executable (`.exe` on Windows). Run `--help` on it and the requested subcommand to see the installed version's flags. Work in a private book directory. Ask the user before sharing source text or character references with an additional service.

1. **Read the selected source.** Record the physical pages or chapter range. Capture covers, contents and illustrations separately. Check extraction against the page, especially Persian direction, Japanese vertical runs, speaker changes, negatives and unresolved text. Preserve original assets and source locators.
2. **Plan every scene.** Track character aliases, viewpoint, time, clothing, props and what each person actually knows. Connect each selected span to an ordered beat. Preserve thoughts, uncertainty and narrative causes. Add a page when the scene needs room. See [story and style](references/story-and-style.md).
3. **Prepare imagery and English copy.** Before rendering any story page, prepare matching color, monochrome and sketch six-view turnarounds for every visible character. Use confirmed source designs and authorized references. Have a different reviewer compare the six views, record the decision, and pin each approved sheet and appearance state in the render request. See [cast registration and review](references/story-and-style.md#register-and-review-the-cast). Bind each image request to the page revision and the actual reference hashes. Keep dialogue, sound effects and captions as editable English strings. Apply the [English voice guide](references/voice/humanizer/SKILL.md) to prose while preserving names, facts, register and region IDs.
4. **Generate original artwork.** Use the authenticated host image tool selected by the user. Request the planned monochrome art and keep letters out of the generated pixels. Save the returned original, record its real dimensions and route, and pass the receipt to the CLI. See [image jobs](references/image-jobs.md).
5. **Compose, review and repair.** Place balloons in reading order. Check faces, hands, identity, actions and temporal state against the story. Have another reader inspect the repaired artwork before marking it final. Re-lettering operates on the original master. See [review and exports](references/review-and-exports.md).
6. **Deliver both editions.** Export the lettered and empty-balloon pages from the same master. Include their page maps. Inspect the final pages at reading size. Give the user the files and state which capabilities were tested.

The default is monochrome manga with English lettering. Define layout and reading order for each book. Discover the actual tool and model before claiming that image generation, editing, OCR or a GPU is available.
