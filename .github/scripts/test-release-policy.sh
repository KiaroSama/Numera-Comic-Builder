#!/usr/bin/env bash
set -euo pipefail
scripts=$(cd "$(dirname "$0")" && pwd)
source "$scripts/release-files.sh"
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
export FIXTURE_STATE="$root/state" GITHUB_REPOSITORY=sample/comic GITHUB_SERVER_URL=https://github.com
export GITHUB_SHA=1111111111111111111111111111111111111111 RELEASE_TAG=v0.1.0 CHANNEL=trial ASSET_ID=111 CI_RUN=123
export DEFAULT_BRANCH=main GITHUB_REF_NAME=$RELEASE_TAG
mkdir -p "$root/bin" "$FIXTURE_STATE/asset" "$root/dist" "$root/new"
cp "$scripts/tests/release-gh.sh" "$root/bin/gh"
printf '#!/usr/bin/env bash\nexit 0\n' > "$root/bin/sleep"
for tool in "$root/bin/gh" "$root/bin/sleep"; do
  if [[ ! -x "$tool" ]]; then chmod 755 "$tool"; fi
  [[ -x "$tool" ]]
done
export PATH="$root/bin:$PATH"
printf '%s\n' "$GITHUB_SHA" > "$FIXTURE_STATE/tag"
echo 100 > "$FIXTURE_STATE/next"; touch "$FIXTURE_STATE/writes"

expect_failure() {
  if "$@" > "$root/rejected" 2>&1; then echo "Expected rejection: $*" >&2; exit 1; fi
  if grep -F 'Unsupported fixture request' "$root/rejected"; then exit 1; fi
}
make_trial() {
  local dir=$1 content=$2 name
  while read -r name; do
    if [[ $name != SHA256SUMS ]]; then printf '%s %s\n' "$content" "$name" > "$dir/$name"; fi
  done < <(release_names)
  (cd "$dir" && while read -r name; do
    if [[ $name != SHA256SUMS ]]; then sha256sum "$name"; fi
  done < <(release_names | LC_ALL=C sort)) > "$dir/SHA256SUMS"
}
publisher() { bash "$scripts/release-publish.sh" "$1"; }
check_files() { bash -c 'set -euo pipefail; source "$1"; verify_directory "$2"' _ "$scripts/release-files.sh" "$1"; }

[[ $(release_names | sort -u | wc -l) == 6 ]]
[[ $(CHANNEL=stable RELEASE_TAG=2.0 release_names | sort -u | wc -l) == 14 ]]
mkdir "$root/native"
for target in x86_64-pc-windows-msvc aarch64-pc-windows-msvc x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu; do
  bin=numera-comic-builder; suffix=tar.gz
  if [[ $target == *windows* ]]; then bin+=.exe; suffix=zip; fi
  mkdir "$root/native/binary-$target"; echo fixture > "$root/native/binary-$target/$bin"
  printf '%s\n' "numera-comic-builder-2.0-$target.$suffix" "numera-comic-builder-2.0-$target.$suffix.sig"
done > "$root/stable-names"
printf '%s\n' SHA256SUMS SHA256SUMS.sig dependencies.spdx.json publisher.json publisher-cert.pem publisher-key.pem >> "$root/stable-names"
cmp <(LC_ALL=C sort "$root/stable-names") <(CHANNEL=stable RELEASE_TAG=2.0 release_names | LC_ALL=C sort)
check_native() { bash -c 'set -euo pipefail; source "$1"; verify_ci_artifacts "$2"' _ "$scripts/release-files.sh" "$root/native"; }
check_native; mkdir "$root/native/binary-extra"; expect_failure check_native; rmdir "$root/native/binary-extra"
mv "$root/native/binary-aarch64-unknown-linux-gnu" "$root/away"; expect_failure check_native
mv "$root/away" "$root/native/binary-aarch64-unknown-linux-gnu"
touch "$root/native/binary-x86_64-pc-windows-msvc/second"; expect_failure check_native
echo 'PASS the complete four native artifacts and all fourteen signed-release filenames'

mkdir "$root/public"
fingerprint=$(printf 'a%.0s' {1..64}); export CERTIFICATE_SHA256=${fingerprint^^}
jq -n --arg repo "$GITHUB_REPOSITORY" --arg sha "$GITHUB_SHA" --arg ci "$CI_RUN" --arg fp "$fingerprint" \
  '{schema_version:1,product:"Numera Comic Builder",publisher:"sample",repository:$repo,version:"2.0.0",tag:"2.0",
    commit:$sha,ci_run_id:$ci,certificate_sha256:$fp}' > "$root/identity"
cp "$root/identity" "$root/public/publisher.json"
check_publisher() { RELEASE_TAG=2.0 bash -c 'set -euo pipefail; source "$1"; verify_publisher "$2" "$3"' _ "$scripts/release-files.sh" "$root/public" "$1"; }
check_publisher "$fingerprint"; expect_failure check_publisher "$(printf 'b%.0s' {1..64})"
for field in schema_version product publisher repository version tag commit ci_run_id certificate_sha256; do
  jq --arg field "$field" '.[$field]="different"' "$root/identity" > "$root/public/publisher.json"
  expect_failure check_publisher "$fingerprint"
done
echo 'PASS the independent certificate pin and all nine fields in signed publisher metadata'

cat > "$root/jobs" <<'JOBS'
Repository hygiene (pure Rust)
Rust workspace (windows-x64)
Lettering, PDF and editable delivery
CLI and MCP integration
Cast approval and host exchange
Format, Clippy & Rustdoc
Source intake and storyboard
Package and manifest integrity
Build portable executable (linux-arm64)
Build portable executable (linux-x64)
Rust workspace (windows-arm64)
Build portable executable (windows-arm64)
Rust workspace (linux-x64)
Rust workspace (linux-arm64)
Build portable executable (windows-x64)
Offline CLI acceptance
Workspace function coverage
Publish coverage badge
JOBS
jq -Rn '[{jobs:[inputs|{name:.,conclusion:"success"}]}]' < "$root/jobs" > "$root/good-jobs"
jq -e -f "$scripts/release-ci-jobs.jq" "$root/good-jobs" > /dev/null
for changed in '.[0].jobs|=.[1:]' '.[0].jobs+=[.[0].jobs[0]]' '.[0].jobs[0].conclusion="skipped"'; do
  jq "$changed" "$root/good-jobs" > "$root/changed-jobs"
  expect_failure jq -e -f "$scripts/release-ci-jobs.jq" "$root/changed-jobs"
done
echo 'PASS the precise eighteen current CI jobs, with missing, duplicate and skipped controls'
make_trial "$root/dist" original
make_trial "$root/new" retry
check_files "$root/dist"
printf x >> "$root/new/dependencies.spdx.json"; expect_failure check_files "$root/new"
make_trial "$root/new" retry
mkdir "$root/new/extra"; expect_failure check_files "$root/new"; rmdir "$root/new/extra"
echo 'PASS trial and stable asset names, checksum damage and unexpected files'

# GitHub can accept the draft and first file, then reserve an empty name on a 502.
(cd "$root/dist" && zip -q "$FIXTURE_STATE/original.zip" ./*)
echo dependencies.spdx.json > "$FIXTURE_STATE/fail-at"
expect_failure publisher "$root/dist"
jq -e '.draft==true and .prerelease==true' "$FIXTURE_STATE/release" >/dev/null
[[ $(wc -l < "$FIXTURE_STATE/writes") == 3 ]]
jq -se 'length==2 and any(.state=="starter") and any(.state=="uploaded")' "$FIXTURE_STATE"/asset/*.json >/dev/null
echo 'PASS interrupted upload leaves the complete asset and an empty starter in a private draft'

# A stale tag, manually owned draft or divergent uploaded bytes must stop before any writes.
cp "$FIXTURE_STATE/writes" "$root/before"
printf '%040d\n' 0 > "$FIXTURE_STATE/tag"; expect_failure publisher "$root/dist"
printf '%s\n' "$GITHUB_SHA" > "$FIXTURE_STATE/tag"
cp "$FIXTURE_STATE/release" "$root/ours"
jq '.body="Maintainer draft"' "$root/ours" > "$FIXTURE_STATE/release"; expect_failure publisher "$root/dist"
cp "$root/ours" "$FIXTURE_STATE/release"
cp "$FIXTURE_STATE/asset/100.json" "$root/asset"
jq '.digest="sha256:"+("0"*64)' "$root/asset" > "$FIXTURE_STATE/asset/100.json"; expect_failure publisher "$root/dist"
cp "$root/asset" "$FIXTURE_STATE/asset/100.json"
cmp "$root/before" "$FIXTURE_STATE/writes"
echo 'PASS a moved tag, foreign draft and conflicting existing digest each leave the release alone'

# Simulate a fresh workflow dispatch: the packaged output changes but the original artifact still exists.
export ASSET_ID=222
touch "$FIXTURE_STATE/expired"; expect_failure publisher "$root/new"; rm "$FIXTURE_STATE/expired"
cmp "$root/before" "$FIXTURE_STATE/writes"
echo 'PASS an expired original artifact leaves every existing draft asset in place'
publisher "$root/new"
jq -e '.draft==false and .make_latest=="false"' "$FIXTURE_STATE/release" >/dev/null
[[ $(grep -c '^create$' "$FIXTURE_STATE/writes") == 1 && $(grep -c '^publish$' "$FIXTURE_STATE/writes") == 1 ]]
[[ $(grep -c '^delete-starter ' "$FIXTURE_STATE/writes") == 1 && $(grep -c '^upload SHA256SUMS$' "$FIXTURE_STATE/writes") == 1 ]]
jq -se 'length==6 and all(.state=="uploaded")' "$FIXTURE_STATE"/asset/*.json >/dev/null
while read -r row; do
  name=$(jq -r .name "$row"); cmp "$root/dist/$name" "${row%.json}.data"
done < <(find "$FIXTURE_STATE/asset" -name '*.json')
echo 'PASS redispatch recovers the original package by ID, clears only the failed starter and publishes the six original files'

cp "$FIXTURE_STATE/writes" "$root/before"
publisher "$root/new"
jq --arg sha "$GITHUB_SHA" '.body=("Unsigned trial. Commit "+$sha)' "$FIXTURE_STATE/release" > "$root/legacy"
cp "$root/legacy" "$FIXTURE_STATE/release"; publisher "$root/new"
cp "$FIXTURE_STATE/asset/100.data" "$root/checksums"; echo damaged > "$FIXTURE_STATE/asset/100.data"
expect_failure publisher "$root/new"; cp "$root/checksums" "$FIXTURE_STATE/asset/100.data"
cmp "$root/before" "$FIXTURE_STATE/writes"
echo 'PASS previously published and historical trials are read-only, including rejection of damaged release evidence'

# One dispatch starts while the actual tag push scan is still running. A skipped job must fail even in a green run.
echo 0 > "$FIXTURE_STATE/polls"; echo success > "$FIXTURE_STATE/tag-job"
bash "$scripts/release-scans.sh"
[[ $(cat "$FIXTURE_STATE/polls") == 2 ]]
echo skipped > "$FIXTURE_STATE/tag-job"; expect_failure bash "$scripts/release-scans.sh"
echo 'PASS waits for the separate tag push scan and rejects its skipped Gitleaks job'
