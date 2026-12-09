#!/usr/bin/env bash
# Offline release API fixture. Every operation is confined to the current test's temporary state.
set -euo pipefail
[[ ${1-} == api && -n ${FIXTURE_STATE:-} ]]; shift
state=$FIXTURE_STATE
method=GET
route= input= filter= raw=false
while (($#)); do
  case $1 in
    --method) method=$2; shift 2 ;;
    --input) input=$2; shift 2 ;;
    --jq) filter=$2; shift 2 ;;
    -H) if [[ $2 == *application/octet-stream* ]]; then raw=true; fi; shift 2 ;;
    -f|-F) shift 2 ;;
    --paginate|--slurp|--silent) shift ;;
    *) route=$1; shift ;;
  esac
done
api="repos/$GITHUB_REPOSITORY"
case "$method:$route" in
  "GET:$api/git/ref/tags/$RELEASE_TAG")
    [[ $filter == .object ]]
    jq -n --arg sha "$(cat "$state/tag")" '{type:"commit",sha:$sha}' ;;
  "GET:$api/releases?per_page=100")
    if [[ -f $state/release ]]; then jq -s '[.]' "$state/release"; else echo '[[]]'; fi ;;
  "POST:$api/releases")
    [[ $input == - && ! -f $state/release ]]
    jq '. + {id:43}' > "$state/release"
    echo create >> "$state/writes"; cat "$state/release" ;;
  "GET:$api/releases/43/assets?per_page=100")
    shopt -s nullglob; rows=("$state"/asset/*.json)
    if ((${#rows[@]})); then jq -s '[.]' "${rows[@]}"; else echo '[[]]'; fi ;;
  "GET:$api/releases/43") cat "$state/release" ;;
  "GET:$api/releases/assets/"*)
    id=${route##*/}
    if [[ $raw == true ]]; then cat "$state/asset/$id.data"; else cat "$state/asset/$id.json"; fi ;;
  "DELETE:$api/releases/assets/"*)
    id=${route##*/}
    jq -e '.state=="starter" and .size==0 and .digest==null' "$state/asset/$id.json" >/dev/null
    rm "$state/asset/$id.json"
    echo "delete-starter $id" >> "$state/writes" ;;
  "POST:https://uploads.github.com/$api/releases/43/assets?name="*)
    name=${route##*=}; id=$(cat "$state/next"); echo "$((id+1))" > "$state/next"
    echo "upload $name" >> "$state/writes"
    if [[ -f $state/fail-at && $(cat "$state/fail-at") == "$name" ]]; then
      rm "$state/fail-at"
      jq -n --arg n "$name" --argjson id "$id" '{id:$id,name:$n,state:"starter",size:0,digest:null}' > "$state/asset/$id.json"
      exit 1
    fi
    cp "$input" "$state/asset/$id.data"
    digest=$(sha256sum "$input" | cut -d' ' -f1)
    jq -n --arg n "$name" --argjson id "$id" --argjson size "$(stat -c %s "$input")" --arg d "sha256:$digest" \
      '{id:$id,name:$n,state:"uploaded",size:$size,digest:$d}' > "$state/asset/$id.json" ;;
  "PATCH:$api/releases/43")
    [[ $input == - ]]; jq -s '.[0]+.[1]' "$state/release" - > "$state/updated"
    mv "$state/updated" "$state/release"; echo publish >> "$state/writes"; cat "$state/release" ;;
  "GET:$api/actions/artifacts/111")
    digest=$(sha256sum "$state/original.zip" | cut -d' ' -f1)
    expired=false; if [[ -f $state/expired ]]; then expired=true; fi
    jq -n --arg d "sha256:$digest" --arg sha "$GITHUB_SHA" --argjson expired "$expired" \
      '{digest:$d,expired:$expired,name:"release-assets-1",workflow_run:{id:88,head_sha:$sha}}' ;;
  "GET:$api/actions/runs/88")
    jq -n --arg repo "$GITHUB_REPOSITORY" --arg tag "$RELEASE_TAG" --arg sha "$GITHUB_SHA" \
      '{head_repository:{full_name:$repo},event:"workflow_dispatch",head_branch:$tag,head_sha:$sha,path:".github/workflows/release.yml"}' ;;
  "GET:$api/actions/artifacts/111/zip") cat "$state/original.zip" ;;
  "GET:$api/actions/workflows/gitleaks.yml/runs")
    count=$(cat "$state/polls"); echo "$((count+1))" > "$state/polls"
    status=completed; if [[ $count == 0 ]]; then status=in_progress; fi
    jq -n --arg sha "$GITHUB_SHA" --arg main "$DEFAULT_BRANCH" --arg tag "$GITHUB_REF_NAME" --arg status "$status" \
      '[{workflow_runs:[{id:1,head_sha:$sha,head_branch:$main,event:"push",run_number:10,run_attempt:1,status:"completed",conclusion:"success"},
                         {id:2,head_sha:$sha,head_branch:$tag,event:"push",run_number:11,run_attempt:1,status:$status,conclusion:"success"}]}]' ;;
  "GET:$api/actions/runs/1/jobs?per_page=100"|"GET:$api/actions/runs/2/jobs?per_page=100")
    conclusion=success
    if [[ $route == */2/jobs* ]]; then conclusion=$(cat "$state/tag-job"); fi
    jq -n --arg c "$conclusion" '[{jobs:[{name:"Gitleaks secret scan",conclusion:$c}]}]' ;;
  *) printf 'Unsupported fixture request %s %s\n' "$method" "$route" >&2; exit 92 ;;
esac
