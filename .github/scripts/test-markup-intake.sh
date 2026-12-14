#!/usr/bin/env bash
set -euo pipefail

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
scan=rust/builder-io/tests/fixtures/reaudit-readable-scan.png
cp "$scan" "$work/scan.png"
hash=$(sha256sum "$scan" | cut -d' ' -f1)
book="$work/Illustrated book"
cli=("$PWD/bin/numera-comic-builder" --project "$book" --json)
input="$work/chapter.html"
cat > "$input" <<'HTML'
<html><body><section hidden>Discard<img src="scan.png"></section><dl><dt>Who</dt><dd>Jo</dd></dl><p>Before<svg xmlns:xlink="http://www.w3.org/1999/xlink"><title>Decoration</title><image xlink:href="scan.png"/></svg>After</p></body></html>
HTML
"${cli[@]}" init --title 'A visible chapter'
"${cli[@]}" import --input "$input"
"${cli[@]}" inspect > "$work/inspect.json"
jq -e --arg hash "$hash" '.source.pages[0] |
  [.spans[].transcription] == ["Who","Jo","Before","After"] and
  [.illustrations[].asset] == [$hash] and [.review_regions[].locator.asset] == [$hash]' "$work/inspect.json"
cmp "$scan" "$book/assets/sha256/$hash"
cmp "$input" "$book/$(jq -r '.source.original_path' "$work/inspect.json")"
jq '.source | {source_digest, region_id:.pages[0].review_regions[0].id, reviewer:"Fixture reader",
  method:"Visual reading", disposition:"transcribed", additional_text:true,
  transcription:"Chapter 1.\nShe opened the gate.\nThe warning bell rang twice."}' \
  "$work/inspect.json" > "$work/review.json"
"${cli[@]}" ocr --receipt "$work/review.json"
"${cli[@]}" import --input "$input"
"${cli[@]}" inspect | jq -e --slurpfile receipt "$work/review.json" \
  '[.source.pages[].spans[].transcription] == ["Who","Jo","Before",$receipt[0].transcription,"After"]'
printf '%s\n' 'PASS visible HTML, exact SVG-linked scan and reviewed reading order'
