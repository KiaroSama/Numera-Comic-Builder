#!/usr/bin/env bash
# A manual dispatch can start before GitHub has registered the tag's push scan.
set -euo pipefail
repo="repos/$GITHUB_REPOSITORY"
for ((poll=0; poll<60; poll++)); do
  scans=$(gh api --paginate --slurp --method GET "$repo/actions/workflows/gitleaks.yml/runs" \
    -f event=push -f head_sha="$GITHUB_SHA" -F per_page=100)
  completed=0
  for ref in "$DEFAULT_BRANCH" "$GITHUB_REF_NAME"; do
    run=$(jq -c --arg sha "$GITHUB_SHA" --arg ref "$ref" \
      '[.[].workflow_runs[]|select(.head_sha==$sha and .head_branch==$ref and .event=="push")]|max_by(.run_number,.run_attempt)' <<< "$scans")
    if [[ $(jq -r '.status' <<< "$run") != completed ]]; then continue; fi
    jq -e '.conclusion=="success"' <<< "$run" >/dev/null
    id=$(jq -er .id <<< "$run")
    gh api --paginate --slurp "$repo/actions/runs/$id/jobs?per_page=100" | jq -e \
      '[.[].jobs[] | select(.name=="Gitleaks secret scan")]|length==1 and all(.conclusion=="success")' >/dev/null
    ((completed+=1))
  done
  if [[ $completed == 2 ]]; then exit 0; fi
  sleep 15
done
echo "No completed Gitleaks push scans for both $DEFAULT_BRANCH and $GITHUB_REF_NAME at $GITHUB_SHA." >&2
exit 1
