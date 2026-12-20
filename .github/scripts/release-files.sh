#!/usr/bin/env bash
# Shared file inventory for the staged package and its GitHub Release.
release_targets() {
  printf '%s\n' x86_64-pc-windows-msvc aarch64-pc-windows-msvc x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu
}

verify_ci_artifacts() {
  local dir=$1 target binary
  diff -u <(release_targets | sed 's/^/binary-/' | LC_ALL=C sort) \
    <(find "$dir" -mindepth 1 -maxdepth 1 -printf '%f\n' | LC_ALL=C sort)
  while read -r target; do
    binary=numera-comic-builder; if [[ $target == *windows* ]]; then binary+=.exe; fi
    [[ -s $dir/binary-$target/$binary && -f $dir/binary-$target/$binary && ! -L $dir/binary-$target/$binary ]]
    [[ $(find "$dir/binary-$target" -mindepth 1 | wc -l) == 1 ]]
  done < <(release_targets)
}

release_names() {
  local target suffix archive
  while read -r target; do
    suffix=tar.gz
    if [[ $target == *windows* ]]; then suffix=zip; fi
    archive="numera-comic-builder-$RELEASE_TAG-$target.$suffix"
    printf '%s\n' "$archive"
    if [[ $CHANNEL == stable ]]; then printf '%s\n' "$archive.sig"; fi
  done < <(release_targets)
  printf '%s\n' dependencies.spdx.json SHA256SUMS
  if [[ $CHANNEL == stable ]]; then
    printf '%s\n' SHA256SUMS.sig publisher.json publisher-cert.pem publisher-key.pem
  fi
}

verify_publisher() {
  local dir=$1 actual=$2
  [[ $actual =~ ^[0-9a-f]{64}$ && $actual == "${CERTIFICATE_SHA256,,}" ]]
  jq -e --arg sha "$GITHUB_SHA" --arg repo "$GITHUB_REPOSITORY" --arg tag "$RELEASE_TAG" \
    --arg fingerprint "$actual" --arg ci "$CI_RUN" --arg publisher "${GITHUB_REPOSITORY%%/*}" \
    '.schema_version == 1 and .product == "Numera Comic Builder" and .publisher == $publisher and
     .repository == $repo and .commit == $sha and .tag == $tag and
     .version == (if $tag=="2.0" then "2.0.0" else ($tag|ltrimstr("v")) end) and .ci_run_id == $ci and .certificate_sha256 == $fingerprint' \
    "$dir/publisher.json" >/dev/null
}

verify_identity() {
  local dir=$1 actual
  if [[ $CHANNEL == stable ]]; then
    actual=$(openssl x509 -in "$dir/publisher-cert.pem" -outform DER | sha256sum | cut -d' ' -f1)
    verify_publisher "$dir" "$actual"
    openssl x509 -in "$dir/publisher-cert.pem" -noout -pubkey | cmp - "$dir/publisher-key.pem"
    openssl dgst -sha256 -verify "$dir/publisher-key.pem" -signature "$dir/SHA256SUMS.sig" "$dir/SHA256SUMS"
  fi
}

verify_directory() {
  local dir=$1 name
  [[ -z $(find "$dir" -mindepth 1 -maxdepth 1 ! -type f -print -quit) ]]
  diff -u <(release_names | LC_ALL=C sort) <(find "$dir" -mindepth 1 -maxdepth 1 -type f -printf '%f\n' | LC_ALL=C sort)
  # Construct the checksum file from the exact expected archive, public key and signature names.
  (cd "$dir"; while read -r name; do
      case "$name" in SHA256SUMS|SHA256SUMS.sig) continue;; esac
      sha256sum "$name"
    done < <(release_names | LC_ALL=C sort)) | cmp - "$dir/SHA256SUMS"
  verify_identity "$dir"
  if [[ $CHANNEL == stable ]]; then
    for name in "$dir"/*.zip "$dir"/*.tar.gz; do
      openssl dgst -sha256 -verify "$dir/publisher-key.pem" -signature "$name.sig" "$name"
    done
  fi
}
