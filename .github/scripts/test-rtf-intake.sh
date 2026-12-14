#!/usr/bin/env bash
set -euo pipefail

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
scan=rust/builder-io/tests/fixtures/reaudit-readable-scan.png
hash=$(sha256sum "$scan" | cut -d' ' -f1)
book="$work/Book with scans"
cli=("$PWD/bin/numera-comic-builder" --project "$book" --json)
input="$work/story.rtf"
{
  printf '%s' '{\rtf1\ansi Before{\*\shppict{\pict\pngblip{\*\blipuid 00112233445566778899aabbccddeeff}'
  printf '\\bin%d ' "$(stat -c %s "$scan")"
  cat "$scan"
  printf '%s' '}} {\nonshppict{\pict\wmetafile8 0102}}After\page {\upr{Old\page words}{\*\ud \u915?}}}'
} > "$input"

"${cli[@]}" init --title 'An illustrated chapter'
"${cli[@]}" import --input "$input" --first 2 --last 2 |
  jq -e '.total_pages == 2 and .selected == [2,2]'
"${cli[@]}" inspect | jq -e '[.source.pages[].spans[].transcription] == ["Γ"]'
test ! -e "$book/assets/sha256/$hash"
"${cli[@]}" import --input "$input"
"${cli[@]}" inspect > "$work/source.json"
jq -e --arg hash "$hash" '.source.pages[0] |
  [.spans[].transcription] == ["Before"," After"] and
  [.illustrations[].asset] == [$hash] and [.review_regions[].locator.asset] == [$hash]' "$work/source.json"
cmp "$scan" "$book/assets/sha256/$hash"
cmp "$input" "$book/$(jq -r '.source.original_path' "$work/source.json")"
jq '.source | {source_digest, region_id:.pages[0].review_regions[0].id, reviewer:"Fixture reader",
  method:"Visual reading", disposition:"transcribed", additional_text:true,
  transcription:"Chapter 1.\nShe opened the gate.\nThe warning bell rang twice."}' \
  "$work/source.json" > "$work/receipt.json"
"${cli[@]}" ocr --receipt "$work/receipt.json"
"${cli[@]}" import --input "$input" --first 2 --last 2
"${cli[@]}" import --input "$input"
"${cli[@]}" inspect | jq -e --slurpfile review "$work/receipt.json" \
  '[.source.pages[].spans[].transcription] == ["Before",$review[0].transcription," After","Γ"]'
printf '%s\n' 'PASS selected RTF pages, exact scan bytes, Unicode and reviewed reading order'
