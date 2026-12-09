#!/usr/bin/env bash
set -euo pipefail

cli="$PWD/bin/numera-comic-builder"
root=$(mktemp -d)
child=''
cleanup() {
  if [[ -n $child ]]; then kill -KILL "$child" 2>/dev/null || true; wait "$child" 2>/dev/null || true; fi
  rm -rf "$root"
}
trap cleanup EXIT
src="$root/package"
mkdir -p "$src/bin" "$root/operator"
while IFS= read -r path; do
  [[ -n $path && $path != \#* ]] || continue
  cp --parents -- "$path" "$src/"
done < install/skill-files.txt
cp -- "$cli" "$src/bin/"
# Keep the transaction active long enough to stop it on a busy runner.
for ((i=0; i<128; i++)); do
  path="commands/recovery-fixture-$i.md"
  printf 'Fixture %s\n' "$i" > "$src/$path"
  printf '%s\n' "$path" >> "$src/install/skill-files.txt"
done
at_checkpoint() {
  local phase=$1 dst=$2
  if [[ $phase == preparing ]]; then
    local snapshots=("$dst"/.numera-stage-*/new-*)
    [[ -f ${snapshots[0]} && ! -e $dst/README.md ]]
  else
    [[ -f $dst/README.md && -f $dst/.numera-transaction.json ]]
  fi
}

exercise_recovery() {
  local phase=$1 dst="$root/$1 install" status=0
  mkdir -p "$dst/bin" "$dst/.numera-stage-writer"
  printf 'Writer’s notes\n' > "$dst/.tmp-owner"
  printf 'Keep this file too\n' > "$dst/bin/.tmp-owner"
  printf 'Private backup\n' > "$dst/.numera-stage-writer/saved-notes.txt"
  local install=("$cli" --project "$root/operator" --json install --source "$src" --destination "$dst")
  "${install[@]}" > "$root/interrupted.log" 2>&1 & child=$!
  local deadline=$((SECONDS+40))
  until at_checkpoint "$phase" "$dst"; do
    if ! kill -0 "$child" 2>/dev/null || (( SECONDS >= deadline )); then
      echo "Installer did not reach its $phase checkpoint." >&2
      cat "$root/interrupted.log" >&2
      return 1
    fi
    sleep 0.001
  done
  kill -STOP "$child"
  kill -KILL "$child"
  wait "$child" 2>/dev/null || status=$?
  child=''
  [[ $status == 137 && ! -f $dst/.numera-owned.json ]]

  "${install[@]}" > "$root/recovered.json"
  test "$(cat "$dst/.tmp-owner")" = 'Writer’s notes'
  test "$(cat "$dst/bin/.tmp-owner")" = 'Keep this file too'
  test "$(cat "$dst/.numera-stage-writer/saved-notes.txt")" = 'Private backup'
  (
    cd "$dst"
    jq -r '.files | to_entries[] | "\(.value)  \(.key)"' .numera-owned.json | sha256sum --strict --check --quiet -
    {
      jq -r '.files | keys[]' .numera-owned.json
      printf '%s\n' .tmp-owner bin/.tmp-owner .numera-stage-writer/saved-notes.txt .numera-owned.json .numera-installer.lock
    } | LC_ALL=C sort > "$root/expected"
    find . -type f -printf '%P\n' | LC_ALL=C sort > "$root/actual"
    diff -u "$root/expected" "$root/actual"
    awk -F/ '{ dir=""; for (i=1; i<NF; i++) { dir=(i==1 ? $i : dir "/" $i); print dir } }' \
      "$root/expected" | LC_ALL=C sort -u > "$root/expected-dirs"
    find . -mindepth 1 -type d -printf '%P\n' | LC_ALL=C sort > "$root/actual-dirs"
    diff -u "$root/expected-dirs" "$root/actual-dirs"
  )
}

exercise_recovery preparing
exercise_recovery applying

if [[ ${1:-} == --mounted-bin ]]; then
  # GitHub's Ubuntu runner can supply a private mount. Run all installer commands as its normal user.
  mkdir -p "$root/mounted install/bin"
  sudo -n unshare --mount --propagation private bash -euc '
    dst=$1 cli=$2 src=$3 operator=$4
    mount -t tmpfs -o "size=256m,uid=$SUDO_UID,gid=$SUDO_GID,mode=0755" tmpfs "$dst/bin"
    [[ $(stat -c %d "$dst") != "$(stat -c %d "$dst/bin")" ]]
    run=(setpriv --reuid "$SUDO_UID" --regid "$SUDO_GID" --clear-groups "$cli" --project "$operator" --json)
    "${run[@]}" install --source "$src" --destination "$dst" >/dev/null
    cmp -- "$cli" "$dst/bin/numera-comic-builder"
    printf "Keep this note\n" > "$dst/bin/.tmp-owner"
    "${run[@]}" update --source "$src" --destination "$dst" | jq -e ".changed_files == []" >/dev/null
    "${run[@]}" uninstall --destination "$dst" >/dev/null
    [[ ! -e $dst/bin/numera-comic-builder && $(cat "$dst/bin/.tmp-owner") == "Keep this note" ]]
  ' mounted-install "$root/mounted install" "$cli" "$src" "$root/operator"
fi
