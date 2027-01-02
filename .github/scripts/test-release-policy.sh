#!/usr/bin/env bash
set -euo pipefail
scripts=$(cd "$(dirname "$0")" && pwd)
source "$scripts/release-files.sh"
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
export FIXTURE_STATE="$root/state" GITHUB_REPOSITORY=sample/comic GITHUB_SERVER_URL=https://github.com
export GITHUB_SHA=1111111111111111111111111111111111111111 RELEASE_TAG=2.3 CHANNEL=stable ASSET_ID=111 CI_RUN=123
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
make_fixture() {
  local dir=$1 content=$2 name
  cp "$root/cert.pem" "$dir/publisher-cert.pem"
  openssl x509 -in "$root/cert.pem" -noout -pubkey > "$dir/publisher-key.pem"
  jq --arg fp "$CERTIFICATE_SHA256" '.certificate_sha256=$fp' "$root/identity" > "$dir/publisher.json"
  while read -r name; do
    case "$name" in
      *.zip|*.tar.gz)
        printf '%s %s\n' "$content" "$name" > "$dir/$name"
        openssl dgst -sha256 -sign "$root/key.pem" -out "$dir/$name.sig" "$dir/$name" ;;
      dependencies.spdx.json) printf '%s\n' "$content" > "$dir/$name" ;;
    esac
  done < <(release_names)
  (cd "$dir" && while read -r name; do
    case "$name" in SHA256SUMS|SHA256SUMS.sig) continue ;; esac
    sha256sum "$name" | sed 's/ \*/  /'
  done < <(release_names | LC_ALL=C sort)) > "$dir/SHA256SUMS"
  openssl dgst -sha256 -sign "$root/key.pem" -out "$dir/SHA256SUMS.sig" "$dir/SHA256SUMS"
}
publisher() { bash "$scripts/release-publish.sh" "$1"; }
check_files() { bash -c 'set -euo pipefail; source "$1"; verify_directory "$2"' _ "$scripts/release-files.sh" "$1"; }

[[ $(CHANNEL=stable RELEASE_TAG=2.3 release_names | sort -u | wc -l) == 14 ]]
mkdir "$root/native"
for target in x86_64-pc-windows-msvc aarch64-pc-windows-msvc x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu; do
  bin=numera-comic-builder; suffix=tar.gz
  if [[ $target == *windows* ]]; then bin+=.exe; suffix=zip; fi
  mkdir "$root/native/binary-$target"; echo fixture > "$root/native/binary-$target/$bin"
  printf '%s\n' "numera-comic-builder-2.3-$target.$suffix" "numera-comic-builder-2.3-$target.$suffix.sig"
done > "$root/stable-names"
printf '%s\n' SHA256SUMS SHA256SUMS.sig dependencies.spdx.json publisher.json publisher-cert.pem publisher-key.pem >> "$root/stable-names"
cmp <(LC_ALL=C sort "$root/stable-names") <(CHANNEL=stable RELEASE_TAG=2.3 release_names | LC_ALL=C sort)
check_native() { bash -c 'set -euo pipefail; source "$1"; verify_ci_artifacts "$2"' _ "$scripts/release-files.sh" "$root/native"; }
check_native; mkdir "$root/native/binary-extra"; expect_failure check_native; rmdir "$root/native/binary-extra"
mv "$root/native/binary-aarch64-unknown-linux-gnu" "$root/away"; expect_failure check_native
mv "$root/away" "$root/native/binary-aarch64-unknown-linux-gnu"
touch "$root/native/binary-x86_64-pc-windows-msvc/second"; expect_failure check_native
echo 'PASS the complete four native artifacts and all fourteen signed-release filenames'

mkdir "$root/public"
fingerprint=$(printf 'a%.0s' {1..64}); export CERTIFICATE_SHA256=${fingerprint^^}
jq -n --arg repo "$GITHUB_REPOSITORY" --arg sha "$GITHUB_SHA" --arg ci "$CI_RUN" --arg fp "$fingerprint" \
  '{schema_version:1,product:"Numera Comic Builder",publisher:"sample",repository:$repo,version:"2.3.0",tag:"2.3",
    commit:$sha,ci_run_id:$ci,certificate_sha256:$fp}' > "$root/identity"
cp "$root/identity" "$root/public/publisher.json"
check_publisher() { RELEASE_TAG=2.3 bash -c 'set -euo pipefail; source "$1"; verify_publisher "$2" "$3"' _ "$scripts/release-files.sh" "$root/public" "$1"; }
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
# Disposable test identity for synthetic payloads only.
MSYS2_ARG_CONV_EXCL='/CN=' openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj '/CN=Release fixture' \
  -keyout "$root/key.pem" -out "$root/cert.pem" 2>"$root/keygen.log"
CERTIFICATE_SHA256=$(openssl x509 -in "$root/cert.pem" -outform DER | sha256sum | cut -d' ' -f1)
make_fixture "$root/dist" original
expect_failure env CHANNEL=trial RELEASE_TAG=v0.1.0 bash "$scripts/release-publish.sh" "$root/dist"
[[ ! -s "$FIXTURE_STATE/writes" ]]
make_fixture "$root/new" retry
check_files "$root/dist"
printf x >> "$root/new/dependencies.spdx.json"; expect_failure check_files "$root/new"
make_fixture "$root/new" retry
mkdir "$root/new/extra"; expect_failure check_files "$root/new"; rmdir "$root/new/extra"
echo 'PASS signed asset names, checksum damage and unexpected files'

# GitHub can accept the draft and first file, then reserve an empty name on a 502.
(cd "$root/dist" && zip -q "$FIXTURE_STATE/original.zip" ./*)
echo SHA256SUMS.sig > "$FIXTURE_STATE/fail-at"
expect_failure publisher "$root/dist"
jq -e '.draft==true and .prerelease==false' "$FIXTURE_STATE/release" >/dev/null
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
jq -e '.draft==false and .make_latest=="true"' "$FIXTURE_STATE/release" >/dev/null
[[ $(grep -c '^create$' "$FIXTURE_STATE/writes") == 1 && $(grep -c '^publish$' "$FIXTURE_STATE/writes") == 1 ]]
[[ $(grep -c '^delete-starter ' "$FIXTURE_STATE/writes") == 1 && $(grep -c '^upload SHA256SUMS$' "$FIXTURE_STATE/writes") == 1 ]]
jq -se 'length==14 and all(.state=="uploaded")' "$FIXTURE_STATE"/asset/*.json >/dev/null
while read -r row; do
  name=$(jq -r .name "$row"); cmp "$root/dist/$name" "${row%.json}.data"
done < <(find "$FIXTURE_STATE/asset" -name '*.json')
echo 'PASS redispatch recovers the original package by ID, clears only the failed starter and publishes the fourteen original files'

cp "$FIXTURE_STATE/writes" "$root/before"
publisher "$root/new"
cp "$FIXTURE_STATE/asset/100.data" "$root/checksums"; echo damaged > "$FIXTURE_STATE/asset/100.data"
expect_failure publisher "$root/new"; cp "$root/checksums" "$FIXTURE_STATE/asset/100.data"
cmp "$root/before" "$FIXTURE_STATE/writes"
echo 'PASS previously published releases are read-only, including rejection of damaged release evidence'

# Only the exact measured badge can pass the Pages readback.
cat > "$root/badge" <<SVG
<svg xmlns="http://www.w3.org/2000/svg">
  <title>coverage: 90.12%</title>
  <desc>Workspace function coverage at $GITHUB_SHA</desc>
  <text>90.12%</text>
</svg>
SVG
check_badge() { bash "$scripts/coverage.sh" verify-badge "$root/badge" "$root/served" 90.12% "$GITHUB_SHA"; }
cp "$root/badge" "$root/served"
check_badge
for edit in 's/coverage:/wrong:/' 's/>90.12%/>89.99%/' 's/11111111/00000000/' 's|</svg>||' 's/<svg /<html /'; do
  sed "$edit" "$root/badge" > "$root/served"
  expect_failure check_badge
done
echo 'PASS exact coverage badge and rejection of stale, invalid or changed markup'

# One dispatch starts while the actual tag push scan is still running. A skipped job must fail even in a green run.
echo 0 > "$FIXTURE_STATE/polls"; echo success > "$FIXTURE_STATE/tag-job"
bash "$scripts/release-scans.sh"
[[ $(cat "$FIXTURE_STATE/polls") == 2 ]]
echo skipped > "$FIXTURE_STATE/tag-job"; expect_failure bash "$scripts/release-scans.sh"
echo 'PASS waits for the separate tag push scan and rejects its skipped Gitleaks job'

# Compare the product arrays in CI with the packages explicitly left out
# of the remaining Linux workspace job. Use the actual Cargo member list.
check_partition() {
  local members=$1 groups=$2 exclusions=$3
  local differences
  differences=$(cat <(comm -3 <(LC_ALL=C sort "$groups") <(LC_ALL=C sort "$exclusions")) \
    <(LC_ALL=C sort "$groups" | uniq -d) \
    <(comm -23 <(LC_ALL=C sort -u "$groups") <(LC_ALL=C sort -u "$members")))
  if [[ -n $differences ]]; then
    echo "Inconsistent Linux test packages: $differences" >&2
    return 1
  fi
  [[ -s $groups && -s $members ]]
}
export LC_ALL=C
ci="$scripts/../workflows/ci.yml"
awk '$1=="packages:" { for(i=2;i<=NF;++i) print $i }' "$ci" > "$root/product"
awk '{ for(i=1;i<NF;++i) if($i=="--exclude") print $(i+1) }' "$ci" > "$root/excluded"
if [[ -z ${GITHUB_ACTIONS:-} && -n ${NUMERA_WORKSPACE_JSON:-} ]]; then
  # Windows can supply the actual Cargo output to a WSL shell without Rust.
  cp "$NUMERA_WORKSPACE_JSON" "$root/workspace.json"
else
  cargo metadata --no-deps --locked --format-version 1 > "$root/workspace.json"
fi
jq -er \
  '.workspace_members as $ids | .packages[] | select(.id as $id | $ids | index($id)) | .name' "$root/workspace.json" | tr -d '\r' > "$root/members"
check_partition "$root/members" "$root/product" "$root/excluded"
for change in '1d' '1p' '1s/$/-renamed/'; do
  sed "$change" "$root/product" > "$root/invalid"
  expect_failure check_partition "$root/members" "$root/invalid" "$root/excluded"
  grep -Fq "$(head -1 "$root/product")" "$root/rejected"
done
echo helper-for-tests >> "$root/members"
check_partition "$root/members" "$root/product" "$root/excluded"
echo 'PASS every product package runs exactly once and new residual packages stay in the workspace job'

py=python3
if ! "$py" -c 'import sys' >/dev/null 2>&1; then py=python; fi
{
sed -n '/^          def check_report(/,/^          root = pathlib.Path.cwd()/ { /root = pathlib.Path.cwd()/!p; }'   "$scripts/../workflows/semgrep.yml" | sed 's/^          //'
cat <<'PY'
import contextlib, io, pathlib, sys
files = ["rust/lib.rs", "rust/tests/read.rs", "xtask/src/main.rs", ".github/workflows/ci.yml"]
report = {"paths": {"scanned": files}, "errors": [], "results": []}
check_report(files, report, 0)
for incomplete in [
    {**report, "paths": {"scanned": files[:-1]}},
    {**report, "errors": ["unsupported rule"]},
    {**report, "results": [{"path": files[1], "check_id": "fixture-rule", "start": {"line": 9}}]},
]:
    output = io.StringIO()
    with contextlib.redirect_stdout(output):
        try:
            check_report(files, incomplete, 0)
        except SystemExit as error:
            assert error.code
        else:
            raise AssertionError("incomplete or flagged scan passed")
    if incomplete["results"]:
        assert "fixture fixture-rule rust/tests/read.rs 9" in output.getvalue().replace("\\", "/")
print("PASS scan inventory, missing inputs and fixture triage")
PY
} | "$py" -
