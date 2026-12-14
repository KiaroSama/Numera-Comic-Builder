#!/usr/bin/env bash
set -euo pipefail

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
book="$work/Reader project"
cli=("$PWD/bin/numera-comic-builder" --project "$book" --json)
for file in extra first revision; do
  cp rust/builder-io/tests/fixtures/reaudit-readable-scan.png "$work/$file.png"
done
input="$work/chapter.html"
printf '%s' '<p>Before<img src="extra.png"><img src="first.png"><img src="revision.png">After</p>' > "$input"
"${cli[@]}" init --title 'Corrected chapter'
"${cli[@]}" import --input "$input"
"${cli[@]}" inspect | jq '.source | {source_digest, region_id:.pages[0].review_regions[1].id,
  reviewer:"Fixture reader", method:"First reading", disposition:"transcribed",
  transcription:"The warning bell rang.", additional_text:true}' > "$work/first.json"
"${cli[@]}" ocr --receipt "$work/first.json"
"${cli[@]}" inspect | jq '.source | {source_digest, region_id:.pages[0].review_regions[2].id,
  reviewer:"Second reader", method:"Compared the complete sentence", disposition:"transcribed",
  transcription:"The warning bell rang twice.",
  replaces_span_ids:[.pages[0].spans[] | select(.kind=="reviewed_transcription") | .id]}' > "$work/revision.json"
jq -e '.replaces_span_ids | length==1' "$work/revision.json"
"${cli[@]}" ocr --receipt "$work/revision.json"
rm "$work/extra.png"
"${cli[@]}" import --input "$input"
"${cli[@]}" inspect > "$work/changed.json"
jq -e '.source.pages[0] |
  ([.spans[] | (.reading_text // .transcription) | select(length > 0)] ==
    ["Before","The warning bell rang twice.","After"]) and
  ([.review_regions[] | select(.resolution == null)] | length == 1)' "$work/changed.json"
"${cli[@]}" ocr --receipt "$work/revision.json"
"${cli[@]}" import --input "$input"
"${cli[@]}" inspect | jq -e --slurpfile previous "$work/changed.json" '.source == $previous[0].source'
rm "$work/first.png"
"${cli[@]}" import --input "$input"
if "${cli[@]}" ocr --receipt "$work/revision.json"; then
  echo 'The obsolete correction was accepted' >&2
  exit 1
fi
"${cli[@]}" inspect | jq -e '[.source.pages[].spans[].transcription] == ["Before","After"]'
printf '%s\n' 'PASS preserved independent corrections and rejected replay after target loss'
