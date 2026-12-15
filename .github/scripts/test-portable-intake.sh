#!/usr/bin/env bash
set -euo pipefail

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
book="$work/Reader project"
cli=("$PWD/bin/numera-comic-builder" --project "$book" --json)
"${cli[@]}" init --title 'The two letters'
chapter="$work/Story.rtf"
printf '%s' '{\rtf1\ansi A{\v Draft\page hidden}{\deleted Old}B\cell C\cell\row\pard D\zwnj E\page F}' > "$chapter"
"${cli[@]}" import --input "$chapter"
"${cli[@]}" inspect > "$work/reading.json"
jq -e '.source | .total_pages == 2 and
  ([.pages[].spans[].transcription] == ["AB","C","D\u200cE","F"])' "$work/reading.json"
cmp "$chapter" "$book/$(jq -r '.source.original_path' "$work/reading.json")"

folder="$work/Scans"
mkdir "$folder"
for num in ۱۰ ۲ ٣; do
  cp rust/builder-io/tests/fixtures/reaudit-readable-scan.png "$folder/$num.png"
done
"${cli[@]}" import --input "$folder" --first 2 --last 2
"${cli[@]}" inspect | jq -e '.source |
  .total_pages == 3 and .selected_range == [2,2] and .pages[0].illustrations[0].locator.member == "٣.png"'
printf '\357\273\277%s' '["۱۰.png","۲.png","٣.png"]' > "$folder/order.json"
"${cli[@]}" import --input "$folder"
"${cli[@]}" inspect > "$work/ordered.json"
jq -e '[.source.pages[].illustrations[0].locator.member] == ["۱۰.png","۲.png","٣.png"]' "$work/ordered.json"
printf '%s' '["۱۰.png","۲.png","۲.png"]' > "$folder/order.json"
if "${cli[@]}" import --input "$folder"; then
  echo 'Duplicate scan manifest unexpectedly replaced the previous reading order' >&2
  exit 1
fi
"${cli[@]}" inspect | jq -e --slurpfile prior "$work/ordered.json" '.source == $prior[0].source'
printf '%s\n' 'PASS visible RTF, numeric scan selection and stable order after a rejected manifest'

chapters="$work/Chapters"
mkdir -p "$chapters/Chapter ۲" "$chapters/Chapter 10"
for page in 'Chapter ۲/10.png' 'Chapter 10/1.png' 'Chapter ۲/３.png'; do
  cp rust/builder-io/tests/fixtures/reaudit-readable-scan.png "$chapters/$page"
done
"${cli[@]}" import --input "$chapters" --first 2 --last 2
"${cli[@]}" inspect | jq -e '.source | .total_pages == 3 and
  .pages[0].number == 2 and .pages[0].illustrations[0].locator.member == "Chapter ۲/10.png"'
printf '%s\n' 'PASS nested chapter range with mixed decimal scripts'
