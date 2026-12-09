#!/usr/bin/env bash
set -euo pipefail

legacy_recovery_at_capacity() {
  local dst=$1 cli=$2 operator=$3 stage=.numera-stage-legacy-full digest i status=0
  [[ $(stat -f -c %T "$dst") == tmpfs ]]
  mkdir "$dst/$stage"
  printf 'Partial legacy install\n' > "$dst/README.md"
  cp "$dst/README.md" "$dst/$stage/new-0"
  digest=$(sha256sum "$dst/README.md" | cut -d' ' -f1)
  jq -n --arg stage "$stage" --arg digest "$digest" \
    '{stage:$stage,changes:[{path:"README.md",old:null,new:$digest}]}' > "$dst/.numera-transaction.json"
  touch "$dst/.numera-installer.lock"
  printf 'User notes\n' > "$dst/notes.txt"
  # This private mount has at most 24 inodes. The rest of the runner is unaffected.
  for ((i=0; i<24; i++)); do touch "$dst/occupied-$i" 2>/dev/null || break; done
  [[ $(stat -f -c %d "$dst") == 0 ]]
  "$cli" --project "$operator" --json uninstall --destination "$dst" > "$operator/capacity.log" 2>&1 || status=$?
  [[ $status == 2 ]]
  grep -Fq 'No managed installation' "$operator/capacity.log"
  [[ ! -e $dst/README.md && ! -e $dst/.numera-transaction.json && ! -e $dst/$stage ]]
  [[ $(cat "$dst/notes.txt") == 'User notes' && -e $dst/occupied-0 ]]
}

if [[ ${1:-} == --legacy-at-capacity ]]; then
  legacy_recovery_at_capacity "$2" "$3" "$4"
  exit
fi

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
  [[ ! -e $dst/.numera-owned.json ]] || return 1
  if [[ $phase == preparing ]]; then
    local snapshots=("$dst"/.numera-stage-*/new-*)
    [[ -f ${snapshots[0]} && ! -e $dst/.numera-transaction.json && ! -e $dst/README.md ]]
  else
    [[ -f $dst/README.md && -f $dst/.numera-transaction.json ]]
  fi
}

stop_at_checkpoint() {
  local phase=$1 dst=$2 deadline=$((SECONDS+40)) state status=0 captured=false
  while kill -0 "$child" 2>/dev/null && ! at_checkpoint "$phase" "$dst"; do
    if (( SECONDS >= deadline )); then
      echo "Timed out waiting for the $phase checkpoint." >&2
      return 1
    fi
    sleep 0.001
  done
  if kill -STOP "$child" 2>/dev/null; then
    while state=$(awk '/^State:/ {print $2}' "/proc/$child/status" 2>/dev/null); do
      case $state in
        T|t)
          if at_checkpoint "$phase" "$dst"; then captured=true; fi
          break ;;
        Z|X) break ;;
      esac
      if (( SECONDS >= deadline )); then
        echo "Timed out waiting for the installer to stop." >&2
        return 1
      fi
      sleep 0.001
    done
    kill -KILL "$child" 2>/dev/null || true
  fi
  wait "$child" 2>/dev/null || status=$?
  child=''
  if [[ $captured == true && $status == 137 ]]; then return 0; fi
  if [[ $status == 0 || $status == 137 ]]; then return 75; fi
  cat "$root/interrupted.log" >&2
  return 1
}

exercise_recovery() {
  local phase=$1 dst attempt status=75
  local -a install
  for attempt in 1 2 3; do
    dst="$root/$phase install $attempt"
    mkdir -p "$dst/bin" "$dst/.numera-stage-writer"
    printf 'Writer’s notes\n' > "$dst/.tmp-owner"
    printf 'Keep this file too\n' > "$dst/bin/.tmp-owner"
    printf 'Private backup\n' > "$dst/.numera-stage-writer/saved-notes.txt"
    install=("$cli" --project "$root/operator" --json install --source "$src" --destination "$dst")
    "${install[@]}" > "$root/interrupted.log" 2>&1 & child=$!
    if stop_at_checkpoint "$phase" "$dst"; then status=0; break; else status=$?; fi
    [[ $status == 75 ]] || return "$status"
  done
  if [[ $status != 0 ]]; then
    echo "The installer passed the $phase checkpoint on all three attempts." >&2
    return 1
  fi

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
  mkdir -p "$root/mounted install/bin" "$root/legacy install"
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
    mount -t tmpfs -o "size=2m,nr_inodes=24,uid=$SUDO_UID,gid=$SUDO_GID,mode=0755" tmpfs "$5"
    setpriv --reuid "$SUDO_UID" --regid "$SUDO_GID" --clear-groups bash "$6" --legacy-at-capacity "$5" "$cli" "$operator"
  ' mounted-install "$root/mounted install" "$cli" "$src" "$root/operator" "$root/legacy install" "$PWD/.github/scripts/test-interrupted-install.sh"
fi
