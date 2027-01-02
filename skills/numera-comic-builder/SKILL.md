---
name: numera-comic-builder
description: Use when a novel, illustrated PDF or other source needs to become a complete English manga, comic, manhwa, manhua or webtoon, or when a book build needs to resume from existing production artifacts.
---

# Numera Comic Builder

Start with a book directory, the source file, the selected physical pages or chapters, and the requested style. Use the portable `bin/numera-comic-builder` executable (`.exe` on Windows). Keep originals, briefs and reviews together in the private directory. Confirm that the active host can generate original images with references.

## Check the host

Use one discovery route. If the host already lists all nine skills (five authoring and four writing skills), keep that installation. For a separate workspace that needs skill files, run `bin/numera-comic-builder install-skills --source . --client CLIENT --project WORKSPACE --dry-run` from the matching 2.4.0 package. Choose the [client directory](https://github.com/KiaroSama/Numera-Comic-Builder/blob/main/docs/plugin-compatibility.md#project-skills) and confirm the preview before removing `--dry-run`. Keep the executable in the package. Restart the client and verify discovery.

## Start or resume a book

```sh
numera-comic-builder --project book init --title "The Water Clock" --style manga --direction rtl
numera-comic-builder --project book import --input novel.pdf --first 1 --last 8
numera-comic-builder --project book --json inspect
numera-comic-builder --project book plan
```

When reopening an editable archive, keep the verified page assets and maps. After a title change, compare the unchanged page revisions and review the book again. For webtoon delivery, check proposed `safe_cuts_y` in both editions at final size. Keep the last good layout until composition verifies the cuts against actual lettering and effects.

Use the actual requested range. Read the source worklist, check physical-page order against the original, and submit `ocr --receipt` for unresolved text, illustrations and reading order. Keep covers, illustrations and contents in their original positions. For an existing book, start with `inspect` and continue from the current evidence. When invoking the CLI from an agent, pass the project directory explicitly, parse JSON on stdout and check the exit status before advancing.

Before drafting or reviewing any translated or source-adapted text, follow the mandatory [writing and translation workflow](references/voice/index.md). Load all four packaged writing skills, apply relevant language rules and keep source facts and character voice intact.

| Stage | Skill and handoff |
| --- | --- |
| Plot and panels | Use `numera-comic-storyboard` to produce ordered, source-linked panels and English lines. Verify that essential beats have a home. |
| Visible cast | Use `numera-comic-cast` for researched six-view character bases and story appearance states. Verify the base identity and rear construction against source evidence before making companions. Use `numera-comic-cast-renditions` to register and review the matched color, monochrome and sketch. |
| Human cast review | Run `cast approval-packet --scope FILE` for the whole selected cast and current source. Show the actual sheets, sources and reconstructed details to the human. Ask for explicit approval of that packet. Pause until the human answers. Record their decision with `cast human-approve --receipt FILE`. A change to a reviewed sheet or the source needs a fresh review. |
| Page artwork | Use `jobs preflight-page`, then `jobs prepare-page` with the same page spec. Run the prepared `jobs payload` on the selected host after recording its submission intent. Accept the actual originals and use `jobs assemble-page` to obtain the art path, digest and placement trace. [Image jobs](references/image-jobs.md) |
| Publication | Use `numera-comic-lettering` on the assembled originals for editable English dialogue, sound effects, captions, paired pages and PDF or editable export. Apply the [English voice guide](references/voice/humanizer/SKILL.md) and read the dialogue aloud for natural spoken English. Give fitting emphasis its own type treatment. |

Five distinct references fit the built-in host route. After human approval, bind each depicted character's current approved sheet and state. If the native preflight splits a page, submit the returned parts and their own references. Inspect accepted art for the specified identity, scene action and reading order. Let the actual request and result receipts determine what can be reused. [Story and style](references/story-and-style.md)

Use `plan --manifest` to audit the adaptation. Use `build --manifest` when the reviewed composition manifest is ready. Check `resume`, the paired page proof and current editorial approval before export. Tell the reader which range was covered and which files were delivered. [Review and exports](references/review-and-exports.md)

## Acting review

Before approving a page, hide the lettering. Check whether a reader can identify the trigger, the reaction and the changed intent. Ask for a repair when consecutive faces repeat despite a turn in the source. Preserve the accepted master until the replacement passes review.
