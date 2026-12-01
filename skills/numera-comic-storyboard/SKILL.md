---
name: numera-comic-storyboard
description: Use when an imported novel or comic script needs a storyboard, a source-grounded beat sheet, a page-turn or panel-order revision, or a check for a missing scene or stale panel approval.
---

# Numera Comic Storyboard

Turn an imported source range into an editable page and panel plan. Start with the private book project and its selected physical pages. Save the plan and its native coverage report there.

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

The example selects all retained text in the imported range. For a long book, make one request per scene or chapter using its actual span IDs. Keep the same source digest throughout. Read the returned `prompt` and `source_evidence` together. The host writes the beats from this evidence. Check disputed reading order, speaker changes, illustrations and page breaks against the original. Record unverified details as open questions.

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

Choose the page break after writing the beats. For a commercial manga, lay out the color cover and one or two color introductions first. Mark the start of the monochrome story and the final source-supported beat. Keep the story ending ahead of credits or extras. For each narrative page, record its dominant panel, the exact path through the frames and the reader's next question. Use a scene change, a reaction or a reveal to choose the number and size of frames. Leave an unlettered pause when the art carries the beat. [Opening, story and ending](../numera-comic-builder/references/story-and-style.md#plan-the-opening-story-and-ending)

Map explanations to the panel where the reader first needs them. Record the speaker or narrator, the supporting span and whether it describes a witnessed event, a report or a guess. Use a separate reading note after the last story page for longer source-supported background. [Context and supplemental pages](../numera-comic-builder/references/story-and-style.md#give-the-reader-context)

For a four-panel right-to-left candidate, inspect the actual slot coordinates with the following command. Keep the board's panels in reading order. Use custom rectangles, another layout or an extra page when a beat needs more space.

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

Give each expression an immediate cause and an outward sign. Note who is watching whom, the direction of a bow or point, weight on the feet, and the change in a hand, eyebrow or mouth after a line. Keep the approved face and clothing by checking consecutive views of the same person. Review the clean pages in order. A set of individually plausible stills can still have a broken scene axis or a recurring face that changes between frames.

Use wide establishing views, narrow inserts, tall reactions and occasional full-page or double-width compositions where the beat calls for one. Declare each native trim and crop in the layout. Reserve the binding fold of a spread and allow a quiet pause to occupy substantial space. Choose different panel dimensions for a reveal, a physical action and a detail that can be read in a small frame.
