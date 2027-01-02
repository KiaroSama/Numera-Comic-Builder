---
name: numera-comic-cast
description: Use when a comic needs character reference research, an era-specific model sheet or a six-view turnaround, especially when a cover, anime design or earlier image job gives conflicting evidence about the character's appearance.
---

# Source a character and draw the turnaround

Record the selected physical pages or spans, cast ID and scene state. Identify who appears on screen. Note the age, event, costume and marks that date the design.

## Choose an appearance for each scene

Keep one story identity for the character. Record each needed appearance separately with its `state_id`, the scenes or panels that use it, the story event or time, the source spans, and the approved reference paths and hashes. Record the age, outfit, hairstyle, injuries, disguise and other visible changes that matter in those scenes. Use the time of the event for memories and flashbacks. Apply a locked reference within its assigned scope.

If the evidence leaves materially different appearances plausible, name the character and affected scene, explain what is unclear, and ask the user to choose between the supported looks or supply a reference. Save the answer with the scene and evidence. Wait for it before preparing affected character or story image jobs. Continue work on confirmed appearances. Keep small inferred details in the design notes.

Scenes can share an atlas when its six images still represent the same design. For different ages, outfits or conditions that require different six-view images, register each atlas under its own native `cast_id` and map those IDs to the same story identity. Give each panel the applicable `cast_id`, `state_id`, revision and sheet digest. A named state on one native sheet shares that sheet's images.

## Start with the user's files

Use `reference add --character ID --input FILE --locked` for each supplied PNG, JPEG or WebP. Keep the original file digest and put its `assets/sha256/DIGEST` path into a reference manifest. Use `cast reference-plan --manifest FILE` to check the six-view inventory. Record measured crops only where the actual image shows that angle. Only verified matching character images with the `identity` role satisfy turnaround coverage; other roles are supporting evidence, never identity views. With a complete set or a complete atlas, keep the supplied six views. With one photo or an incomplete set, attach the original evidence and request only the missing views. Show reconstructed rear, costume or proportion details during review. [Reference manifest and modes](https://github.com/KiaroSama/Numera-Comic-Builder/blob/main/docs/getting-started.md#reuse-supplied-character-photos)

Run the reference plan separately for each appearance. Use only views that fit that outfit, age and condition in its manifest.

## Find the right appearance

Inspect labeled illustrations in the supplied edition. Search the native-script name and aliases with the volume, arc or episode. Open the publisher's book page, illustrator's release or official adaptation character page. Inspect the original image. In a group portrait, match the name, hairline, costume and asymmetric marks. Trace reposts to their source.

| Available evidence | Choice |
| --- | --- |
| Verified color art of this appearance | Use it to establish color and visible traits. |
| Same-period monochrome portrait and a younger official color promo | Preserve the portrait as primary evidence. Record which features the promo can corroborate. Treat unseen hues and clothing as interpretations. |
| Prose alone | Write the source-based character brief below before preparing an image job. |

For each source record its locator, edition and physical page or canonical URL, retrieval date, original project-relative file, SHA-256 of those bytes, rights basis and rights statement. Record any crop rectangle against the original. Keep separate notes on observed and inferred details. When identities remain ambiguous, look for a labeled view or use the prose-only branch for the uncertain features.

## Design from prose when visual evidence is missing

Read the selected scene and the relevant nearby passages. Before preparing a character image job, record a private brief for the character and scene. Cite physical pages, lines or indexed span IDs for these details:

- **Occupation and rank.** Identify the character's trade, office or social position at this point in the story. Check who holds the title, what authority it carries, and how the speaker knows the person. Resolve conflicting titles using the text.
- **Duties and actions.** Record what the character does, handles or oversees and what they are doing in this scene.
- **Personality and appearance.** Record explicit physical traits and what speech, reactions and behavior show. Distinguish a mood in this scene from a recurring trait.
- **Drawing choices.** Link the relevant clues to the clothing, work equipment, posture and expression in the prompt. Follow the setting and period. Mark unknown facts as unknown and label added details as adaptation choices.

For an elder who receives petitions at a town church and calmly consults a register, the office can inform the clerical clothing, the register belongs to the petition scene, and the calm response can guide the expression. Use the rank the text supports. A reliable picture still governs the details it establishes when prose fills other gaps.

## Obtain the physical sheet

A permitted, complete six-view PNG can serve as the base after inspection. Otherwise keep the source portraits as inputs and request a new turnaround. Adapt the native request example to the book's evidence, budget and actual host. Set `intent` to `character_sheet`, `cast_ids` to one ID and `cast_bindings` to an empty array. Supply ordered source files with their roles and hashes. A previous job ID alone supplies no pixels. [Native request example](https://github.com/KiaroSama/Numera-Comic-Builder/blob/f91a89e55c42684bb7aeef498987ff5257d59cc2/config/adapters/request.example.json)

Ask the artist for one character, one costume state and a plain background. The upper row shows face front, three-quarter and true profile. The lower row shows the entire body front, side and back, including the feet. Keep the wearer's left and right consistent. Choose color or monochrome from the evidence above.

Set `NCB` to the native executable, `BOOK` to the private project, and `JOB` to the request's job ID.

```sh
"$NCB" --project "$BOOK" jobs prepare --request "$BOOK/turnaround-request.json"
"$NCB" --project "$BOOK" jobs payload --job "$JOB"
"$NCB" --project "$BOOK" jobs reconcile --job "$JOB" --observation "$BOOK/submission-intent.json"
```

Use the returned request SHA-256 and `state: submission_intent` in the observation. Invoke the host image tool with its returned arguments. Keep the genuine original PNG and record the observed attempt, route, ordered reference hashes, dimensions and file digest in the result receipt. Reconcile an uncertain attempt before submitting another.

```sh
"$NCB" --project "$BOOK" jobs accept --job "$JOB" --receipt "$BOOK/result.json" --original "$RETURNED_PNG"
```

## Measure and hand off

Open the accepted or supplied PNG at native size. Inspect each view. Different crop coordinates can still show the same angle. If the three-quarter view repeats the profile, the back shows a second front, or a foot was cut off, record the failed take and request a corrected base. The native test exercises repeated regions, missing views and altered files. [Cast registration cases](https://github.com/KiaroSama/Numera-Comic-Builder/blob/f91a89e55c42684bb7aeef498987ff5257d59cc2/rust/builder-host/tests/cast.rs)

Pass the physical base PNG and the following private ledger to the sibling skill. [numera-comic-cast-renditions](../numera-comic-cast-renditions/SKILL.md)

- Project ID, cast ID, revision, artist, identity, source records and the reason for color or monochrome authority.
- Appearance `state_id`, costume, lighting, continuity and unresolved details.
- The source-based brief and its cited design choices when prose informed the sheet.
- Native width and height, original path and file digest, plus the job ID and request digest for a generated base.
- Use the six native names `face_front`, `face_three_quarter`, `face_profile`, `body_front`, `body_side`, `body_back`. For each, record its file/hash and measured top-left `[x/W, y/H, width/W, height/H]`. Preserve the same map for the companion renditions.

First, have a separate viewer confirm the base sheet against the original evidence. For a prose-based design, compare the brief and the visible choices with the cited passages. Check the same anatomical side across views, especially the rear hair fastening, asymmetric items and clothing construction. Record the base digest, views, evidence and decision. A wrong or unsupported identity needs a corrected base or an explicit design decision before you commission color or sketch companions. After the rendition skill registers and checks all three physical sheets, show the selected packet to the human for explicit approval before preparing story artwork.

## Acting review

For a recurring lead, compare a restrained reaction with a strong one at the same angle. Keep facial landmarks stable as the eyelids, jaw and shoulder line change. Record any deliberate asymmetry so a later close-up preserves it.
