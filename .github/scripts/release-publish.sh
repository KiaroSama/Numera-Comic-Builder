#!/usr/bin/env bash
# Publish a complete draft. Reconcile an interrupted GitHub response by release and asset IDs.
set -euo pipefail
source "$(dirname "$0")/release-files.sh"
dist=$1
api="repos/$GITHUB_REPOSITORY"
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
marker="<!-- numera-release $GITHUB_SHA ci=$CI_RUN "
release_names | LC_ALL=C sort > "$scratch/expected"
case "$CHANNEL:$RELEASE_TAG" in
  trial:v0.1.0) prerelease=true ;;
  stable:v0.1.1|stable:v1.0.0) prerelease=false ;;
  *) exit 1 ;;
esac
[[ $ASSET_ID =~ ^[1-9][0-9]*$ && $CI_RUN =~ ^[1-9][0-9]*$ && $GITHUB_SHA =~ ^[0-9a-f]{40}$ ]]

check_tag() {
  local object type sha
  object=$(gh api "$api/git/ref/tags/$RELEASE_TAG" --jq .object)
  while :; do
    type=$(jq -er .type <<< "$object")
    sha=$(jq -er .sha <<< "$object")
    [[ $sha =~ ^[0-9a-f]{40}$ ]]
    case "$type" in
      commit) [[ $sha == "$GITHUB_SHA" ]] || return 1; return 0 ;;
      tag) object=$(gh api "$api/git/tags/$sha" --jq .object) ;;
      *) return 1 ;;
    esac
  done
}

inventory() {
  local mode=${1:-complete}
  gh api --paginate --slurp "$api/releases/$release_id/assets?per_page=100" | jq 'add' > "$scratch/assets"
  jq -e --arg mode "$mode" 'all(.[]; (.id|type=="number") and (.name|type=="string") and
    ((.state=="uploaded" and .size>0 and (.digest|type=="string") and (.digest|test("^sha256:[0-9a-f]{64}$"))) or
     ($mode=="draft" and .state=="starter" and .size==0 and .digest==null))) and
    (map(.name)|unique|length)==length' "$scratch/assets" >/dev/null
  jq -r '.[].name' "$scratch/assets" | LC_ALL=C sort > "$scratch/remote-names"
  [[ -z $(comm -13 "$scratch/expected" "$scratch/remote-names") ]]
}

validate_uploaded() {
  local name size digest actual
  while IFS=$'\t' read -r name size digest; do
    actual=$(sha256sum "$dist/$name" | cut -d' ' -f1)
    [[ $digest == "sha256:$actual" && $size == "$(stat -c %s "$dist/$name")" ]]
  done < <(jq -r '.[]|select(.state=="uploaded")|[.name,.size,.digest]|@tsv' "$scratch/assets")
}

clear_failed_uploads() {
  local id name
  # A failed GitHub asset upload can leave an empty starter record that reserves its name.
  while IFS=$'\t' read -r id name; do
    gh api "$api/releases/$release_id" | jq -e --arg tag "$RELEASE_TAG" --arg line "${marker}artifact=$original -->" \
      '.draft==true and .tag_name==$tag and (.body|split("\n")|index($line)!=null)' >/dev/null
    gh api "$api/releases/assets/$id" | jq -e --arg name "$name" --argjson id "$id" \
      '.id==$id and .name==$name and .state=="starter" and .size==0 and .digest==null' >/dev/null
    gh api --method DELETE "$api/releases/assets/$id" --silent
  done < <(jq -r '.[]|select(.state=="starter")|[.id,.name]|@tsv' "$scratch/assets")
}

asset_meta() { jq -c --arg n "$1" '.[]|select(.name==$n)' "$scratch/assets"; }
read_asset() {
  local name=$1 dir=$2 row id actual
  row=$(asset_meta "$name")
  id=$(jq -er .id <<< "$row")
  gh api -H 'Accept: application/octet-stream' "$api/releases/assets/$id" > "$dir/$name"
  actual=$(sha256sum "$dir/$name" | cut -d' ' -f1)
  [[ "sha256:$actual" == "$(jq -er .digest <<< "$row")" ]]
}

check_complete() {
  local dir="$scratch/public" name
  inventory
  cmp "$scratch/expected" "$scratch/remote-names"
  mkdir -p "$dir"
  read_asset SHA256SUMS "$dir"
  # GitHub reports the SHA-256 for each uploaded file. Bind every name and digest to the checksum list.
  jq -r '.[]|select(.name!="SHA256SUMS" and .name!="SHA256SUMS.sig")|
    [.name,(.digest|ltrimstr("sha256:"))]|@tsv' "$scratch/assets" | LC_ALL=C sort | \
    awk -F '\t' '{print $2 "  " $1}' | cmp - "$dir/SHA256SUMS"
  if [[ $CHANNEL == stable ]]; then
    for name in publisher-cert.pem publisher-key.pem publisher.json SHA256SUMS.sig; do read_asset "$name" "$dir"; done
    verify_identity "$dir"
  fi
}

recover_package() {
  local original=$1 meta run expected
  meta=$(gh api "$api/actions/artifacts/$original")
  jq -e --arg sha "$GITHUB_SHA" \
    '.expired==false and (.name|test("^release-assets-[0-9]+$")) and .workflow_run.head_sha==$sha' <<< "$meta" >/dev/null
  run=$(jq -er .workflow_run.id <<< "$meta")
  gh api "$api/actions/runs/$run" | jq -e --arg repo "$GITHUB_REPOSITORY" --arg tag "$RELEASE_TAG" --arg sha "$GITHUB_SHA" \
    '.head_repository.full_name==$repo and .event=="workflow_dispatch" and .head_branch==$tag and .head_sha==$sha and .path==".github/workflows/release.yml"' >/dev/null
  expected=$(jq -er '.digest|select(test("^sha256:[0-9a-f]{64}$"))|ltrimstr("sha256:")' <<< "$meta")
  gh api "$api/actions/artifacts/$original/zip" > "$scratch/package.zip"
  printf '%s  %s\n' "$expected" "$scratch/package.zip" | sha256sum --check
  unzip -Z1 "$scratch/package.zip" | LC_ALL=C sort | cmp - "$scratch/expected"
  dist="$scratch/original"
  unzip -q "$scratch/package.zip" -d "$dist"
  verify_directory "$dist"
}

verify_directory "$dist"
check_tag
releases=$(gh api --paginate --slurp "$api/releases?per_page=100" | jq -c --arg tag "$RELEASE_TAG" '[.[][]|select(.tag_name==$tag)]')
jq -e 'length<=1' <<< "$releases" >/dev/null
if [[ $(jq length <<< "$releases") == 0 ]]; then
  if [[ $CHANNEL == trial ]]; then
    trust="Unsigned trial builds for practical testing."
  else
    trust="Windows executables carry timestamped Authenticode signatures. Detached signatures cover every executable, archive and the checksum list."
  fi
  notes=$(printf '%s\n\nCommit %s\n\nBuild evidence: %s/%s/actions/runs/%s\n\nRelease notes: %s/%s/blob/%s/docs/release.md\n\n%sartifact=%s -->' \
    "$trust" "$GITHUB_SHA" "$GITHUB_SERVER_URL" "$GITHUB_REPOSITORY" "$CI_RUN" \
    "$GITHUB_SERVER_URL" "$GITHUB_REPOSITORY" "$GITHUB_SHA" "$marker" "$ASSET_ID")
  release=$(jq -n --arg tag "$RELEASE_TAG" --arg sha "$GITHUB_SHA" --arg notes "$notes" --argjson pre "$prerelease" \
    '{tag_name:$tag,target_commitish:$sha,name:("Numera Comic Builder "+$tag),body:$notes,draft:true,prerelease:$pre}' | \
    gh api --method POST "$api/releases" --input -)
else
  release=$(jq -ce '.[0]' <<< "$releases")
fi
release_id=$(jq -er .id <<< "$release")
[[ $release_id =~ ^[1-9][0-9]*$ ]]
jq -e --arg tag "$RELEASE_TAG" --argjson pre "$prerelease" '.tag_name==$tag and .prerelease==$pre' <<< "$release" >/dev/null
if [[ $(jq -r .draft <<< "$release") == false ]]; then
  check_complete
  # A published trial predates the workflow marker. Its existing public bytes stay untouched.
  if [[ $CHANNEL == trial ]]; then jq -e --arg sha "$GITHUB_SHA" '.body|contains($sha)' <<< "$release" >/dev/null; fi
  exit 0
fi
original=$(jq -er --arg marker "$marker" \
  '.body|split("\n")|map(select(startswith($marker)))|select(length==1)|.[0]|ltrimstr($marker)|
   capture("^artifact=(?<id>[1-9][0-9]*) -->$").id' <<< "$release")
if [[ $original != "$ASSET_ID" ]]; then recover_package "$original"; fi
inventory draft
validate_uploaded
if jq -e 'any(.[]; .state=="starter")' "$scratch/assets" >/dev/null; then
  clear_failed_uploads
  inventory
fi
while read -r name; do
  existing=$(asset_meta "$name")
  if [[ -z $existing ]]; then
    gh api --method POST "https://uploads.github.com/$api/releases/$release_id/assets?name=$name" \
      -H 'Content-Type: application/octet-stream' --input "$dist/$name" --silent
  fi
done < "$scratch/expected"
check_complete
check_tag
if [[ $prerelease == true ]]; then latest=false; else latest=true; fi
jq -n --arg latest "$latest" '{draft:false,make_latest:$latest}' | \
  gh api --method PATCH "$api/releases/$release_id" --input - | \
  jq -e --arg tag "$RELEASE_TAG" --argjson pre "$prerelease" '.tag_name==$tag and .prerelease==$pre and .draft==false' >/dev/null
check_complete
