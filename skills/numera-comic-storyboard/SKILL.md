---
name: numera-comic-storyboard
description: Use when an imported novel or comic script needs a storyboard, a source-grounded beat sheet, a page-turn or panel-order revision, or a check for a missing scene or stale panel approval.
---

# Numera Comic Storyboard

Turn an imported source range into an editable page and panel plan. Start with the private book project and its selected physical pages. Save the plan and its native coverage report there.

## Direct a change the reader can see

For each important turn, record what the character expects, what interrupts it and what the character does next. Give each panel a job. In a quiet conversation a delayed glance or a hand that stops halfway can carry the turn. In an impact sequence, show the cause before the recoil. Let the strongest beat take more space. Reserve a silent panel when the reader needs time to notice a change.

Put visible details into each shot’s `visual_checks`. Use `expression` for eye direction, lids, brow tension and mouth shape. Use `posture` for balance, shoulders, grip and weight. Connect them in an `acting_beat` so the reviewer must locate the change on the returned artwork. Example for a failed attempt:

```json
[
  {"kind":"expression","note":"Her eyes leave the snapped string and meet the other player's gaze."},
  {"kind":"posture","note":"Her bow hand drops but her chin still holds the violin."},
  {"kind":"acting_beat","note":"She starts to apologize, catches the answering nod and raises the bow again."}
]
```

Read the thumbnails in order with all dialogue covered. If the emotional shift disappears, revise the silhouette, framing or timing before lettering. Keep a fixed reference for handedness, prop position, screen direction and light. Check finger count at full size. Request a localized repair if a gesture or an object drifts. Preserve deliberate stillness when the source calls for it.

## Read the source

Set `NCB` to the installed `numera-comic-builder` executable and `BOOK` to the imported project. Run these shell commands from your working directory.

```sh
ncb() { "$NCB" --project "$BOOK" --json "$@"; }
PLAN="$BOOK/planning"
mkdir -p "$PLAN"
ncb inspect > "$PLAN/source-inspection.json"
jq '{
  source_sha256: .source.source_digest,
  span_ids: [.source.pages[].spans[] |
    select(((.reading_text // .transcription) | test("\\S"))) | .id],
  elements: {},
  beat_band: "Track each change of action, intention or knowledge."
}' "$PLAN/source-inspection.json" > "$PLAN/beat-request.json"
ncb plan --beat-brief "$PLAN/beat-request.json" > "$PLAN/beat-brief.json"
```

The example selects all retained text in the imported range. For a long book, make one request per scene or chapter using its actual span IDs. Keep the same source digest throughout. Read the returned `prompt` and `source_evidence` together. Before writing or reviewing translated beats and dialogue, the host must load all four writing skills through the [writing and translation workflow](../numera-comic-builder/references/voice/index.md). The host writes the beats from this evidence. Check disputed reading order, speaker changes, illustrations and page breaks against the original. Record unverified details as open questions.

## Write the board

Save `planning/storyboard.json` with `schema_version: 1` and `source_digest` copied from the inspection. Use the following native fields. The first six collections are objects keyed by stable IDs.

| Collection | What to enter |
| --- | --- |
| `facts` | `text` and `source_span_ids` for each fact the adaptation depends on. |
| `cast` | Each depicted person's `fact_ids` and approved identity `reference_id`. Keep different ages and costumes distinguishable. |
| `references` | `role` (`background`, `identity` or `prop`), a project-relative `path`, and `approved_sha256` of the reviewed file. |
| `scenes` | `background_id` for each setting. Add `description` and `time_weather` where continuity depends on them. |
| `beats` | `text`, `essential`, `source_span_ids` and any supporting `fact_ids`. Account for each retained span and put every essential beat in a panel. |
| `approvals` | Start with `{}`. Each later entry belongs to one panel ID and stores `reviewer` and the reviewed `dependency_sha256`. |
| `pages` | An ordered array of `{id, panels}`. Each panel needs `id`, `scene_id`, `beat_ids`, `cast_ids`, `prop_ids` and `flow`. Add `art_path` when artwork exists. |

Set all four `flow` strings. `reader_enters_with` records what the reader knows on arrival. `story_job` states the change shown. `reader_leaves_with` records the new knowledge. `handoff` points to the next panel or closes the scene. Only include people visible in the shot. Mark a memory or imagined outcome in the staging so it reads differently from a witnessed event.

Map each panel to the cast appearance for its event, including scenes shown out of chronological order. Use the stable story identity to track continuity and the approved appearance ID for the panel's visible design. If the appearance is still in question, follow the Cast skill's clarification step before preparing the affected artwork. [Scene appearance selection](../numera-comic-cast/SKILL.md#choose-an-appearance-for-each-scene)

Choose the page break after writing the beats. For a commercial manga, lay out the color cover and one or two color introductions first. Introduce a source-supported relationship, action or conflict. Set one physical trim for the edition's single pages. Mark the start of the monochrome story and the last complete beat supported by the selected source. Keep the story ending ahead of credits or extras. For each narrative page, record its dominant panel, the exact path through the frames and the reader's next question. Use a scene change, a reaction or a reveal to choose the number and size of frames. Leave an unlettered pause when the art carries the beat. [Opening, story and ending](../numera-comic-builder/references/story-and-style.md#plan-the-opening-story-and-ending)

Map explanations to the panel where the reader first needs them. Record the speaker or narrator, the supporting span and whether it describes a witnessed event, a report or a guess. Use a separate reading note after the last story page for longer source-supported background. [Context and supplemental pages](../numera-comic-builder/references/story-and-style.md#give-the-reader-context)

For a four-panel right-to-left candidate, inspect the actual slot coordinates with the following command. Keep the board's panels in reading order. A slot locates the beat on the canvas. Describe the visible edge separately when it shapes the reading path. Use another layout or an extra page when a beat needs more space.

```sh
ncb jobs layout-template --template hero-br-4 --width 1024 --height 1536 \
  --direction rtl > "$PLAN/layout-candidate.json"
ncb plan --storyboard "$PLAN/storyboard.json" > "$PLAN/storyboard-report.json"
jq '{missing_essential_beats, uncovered_source_span_ids,
     pending_pages_without_text, ready_for_approval, approved}' \
  "$PLAN/storyboard-report.json"
```

## Check changes

For a platform light going out, a red signal appearing and a train passing, a board can cite all three events yet show only the first and last. The native report lists the unmapped signal beat under `missing_essential_beats`. Give the signal a panel or map it to a panel that genuinely shows it. Recheck. Clean coverage makes the board eligible for review. `approved` stays false until a reviewer approves every current panel fingerprint.

Read each panel's `issues` and `status`. Restore missing references, resolve pending source readings and rerun after revisions. A stale fingerprint needs a fresh review of that panel. If an approved reference has yet to be supplied, hand over the source-linked beat sheet, board draft and missing reference IDs. Resume the native check with the real files and digests. Deliver the storyboard JSON and its latest report together.

## Keep the scene legible through cuts

Record the side of a threshold each person occupies, the camera side and the line of sight. Track a recurring prop by the current state and a few measurable landmarks. When a railing or door changes, bind a later view to the accepted shot that shows where the change occurred. Use its locked floor height, hinge, seam and damage position when the view changes. Make foreground objects occlude whoever stands behind them. For a reflection, check the plane, camera and subject position. Use a closer ordinary reaction shot when the scene supplies no reflecting surface.

Give the artist the source span for facts that affect a visible choice, such as an occupation, relationship, injury or likely reaction. For an `acting_beat` check in the job geometry, record what causes the reaction, who receives the look or gesture, and what changes from the preceding shot. Give the reviewer a visible sign to inspect, such as a hand loosening or the eyes finding a speaker. Track the approved face, clothing and prop state across the cut.

Use wide establishing views, narrow inserts and tall reactions where the beat calls for them. A sequence of closed frames can hold a quiet exchange. For a `panel_edge` check, name the relevant side, the visible line or open field, the object that crosses it if any, and the next pictured beat. Confirm the reader can follow that handoff on clean art at reading size. Use a whole-page original for an edge check and one wide master for a shared spread. Keep faces, decisive action details and lettering away from the fold. [Review the raw plate](../numera-comic-builder/references/story-and-style.md#review-the-raw-plate)
