#!/usr/bin/env bash
# devtrim release: preflight → tag → hosted gates/build/promotion → attest → release
# usage: scripts/release.sh <version>   (e.g. 0.4.0-beta1 or 0.4.0)
set -euo pipefail

release="${1:?usage: scripts/release.sh <version>}"
[[ $# -eq 1 ]] || { echo "ERROR: usage: scripts/release.sh <version>"; exit 1; }
[[ "$release" =~ ^([0-9]+\.[0-9]+\.[0-9]+)(-beta[1-9][0-9]*)?$ ]] || {
  echo "ERROR: version must be X.Y.Z or X.Y.Z-betaN (N starts at 1)"
  exit 1
}
ver="${BASH_REMATCH[1]}"
prerelease_suffix="${BASH_REMATCH[2]:-}"
tag="v${release}"
out="devtrim-${ver}-macos-arm64"
cd "$(dirname "$0")/.."

echo "==> verifying release state"
grep -Fqx "version = \"${ver}\"" Cargo.toml || { echo "ERROR: Cargo.toml version != ${ver}"; exit 1; }
version_pattern="${ver//./\\.}"
first_release_heading=$(grep -m1 '^## \[' CHANGELOG.md || true)
[[ "$first_release_heading" =~ ^##\ \[$version_pattern\]\ -\ [0-9]{4}-[0-9]{2}-[0-9]{2}$ ]] || {
  echo "ERROR: first CHANGELOG.md release heading is not ${ver}"
  exit 1
}
# The hosted ledger check accepts a row without a commit until the stable tag exists,
# so the beta would pass and the stable run fail with its tag already pushed.
# Every row below the table's header must have five cells and a commit; one without
# an ID in its first cell is named by its line.
unnamed_commits=$(awk -F'|' '/^\|/ && ++row > 2 && !(NF == 7 && $5 ~ /^[[:space:]]*[0-9a-f]+[[:space:]]*$/) { gsub(/[[:space:]]/, "", $2); printf "%s%s", sep, ($2 == "" ? "line " NR : $2); sep = ", " }' docs/incidents.md) || {
  echo "ERROR: cannot read docs/incidents.md"
  exit 1
}
[[ -z "$unnamed_commits" ]] || {
  echo "ERROR: docs/incidents.md names no commit for: ${unnamed_commits}"
  echo "ACTION: write the merged commit into those rows before tagging a beta or a stable version"
  exit 1
}
grep -Fqx "This source tree and its packaged documentation describe devtrim v${ver}." README.md || {
  echo "ERROR: README.md source-tree version != v${ver}"
  exit 1
}
[[ "$(grep -Ec "^This source tree and its packaged documentation describe devtrim v[0-9]+\\.[0-9]+\\.[0-9]+\\.$" README.md)" -eq 1 ]] || {
  echo "ERROR: README.md must contain exactly one source-tree version declaration"
  exit 1
}
grep -Fqx "    <span class=\"chip g\">v${ver}</span>" MANUAL.html || {
  echo "ERROR: MANUAL.html version chip != v${ver}"
  exit 1
}
[[ "$(grep -Ec "^    <span class=\\\"chip g\\\">v[0-9]+\\.[0-9]+\\.[0-9]+</span>$" MANUAL.html)" -eq 1 ]] || {
  echo "ERROR: MANUAL.html must contain exactly one version chip"
  exit 1
}
grep -Fqx "  <span>devtrim <b>v${ver}</b></span>" MANUAL.html || {
  echo "ERROR: MANUAL.html footer version != v${ver}"
  exit 1
}
[[ "$(grep -Ec "^  <span>devtrim <b>v[0-9]+\\.[0-9]+\\.[0-9]+</b></span>$" MANUAL.html)" -eq 1 ]] || {
  echo "ERROR: MANUAL.html must contain exactly one footer version"
  exit 1
}
[[ -z "$(git -c core.fsmonitor=false -c submodule.recurse=false status --porcelain=v1 --untracked-files=all --ignore-submodules=all)" ]] || {
  echo "ERROR: commit all changes before releasing"
  exit 1
}

repo_info=$(gh repo view --json nameWithOwner,defaultBranchRef --jq '[.nameWithOwner, .defaultBranchRef.name] | @tsv') || {
  echo "ERROR: cannot resolve the origin repository and its default branch"
  exit 1
}
IFS=$'\t' read -r repo default_branch <<< "$repo_info"
[[ -n "$repo" && -n "$default_branch" ]] || {
  echo "ERROR: origin repository metadata is incomplete"
  exit 1
}
current_branch=$(git symbolic-ref --quiet --short HEAD) || {
  echo "ERROR: releases must run from the checked-out default branch, not detached HEAD"
  exit 1
}
[[ "$current_branch" == "$default_branch" ]] || {
  echo "ERROR: release branch $current_branch is not the origin default branch $default_branch"
  exit 1
}
upstream=$(git rev-parse --abbrev-ref --symbolic-full-name '@{upstream}' 2>/dev/null) || { echo "ERROR: current branch has no upstream"; exit 1; }
[[ "$upstream" == "origin/$default_branch" ]] || {
  echo "ERROR: release branch must track origin/$default_branch, not $upstream"
  exit 1
}
git -c submodule.recurse=false fetch --quiet --no-tags origin \
  "refs/heads/${default_branch}:refs/remotes/origin/${default_branch}" || {
    echo "ERROR: cannot reach origin to verify the default-branch head"
    exit 1
  }
release_commit=$(git rev-parse 'HEAD^{commit}')
origin_commit=$(git rev-parse "refs/remotes/origin/${default_branch}^{commit}")
api_commit=$(gh api "repos/${repo}/commits/${default_branch}" --jq .sha) || {
  echo "ERROR: cannot query the current GitHub default-branch head"
  exit 1
}
[[ "$origin_commit" == "$api_commit" ]] || {
  echo "ERROR: fetched origin/$default_branch does not match GitHub's current default-branch head"
  exit 1
}
[[ "$release_commit" == "$origin_commit" ]] || {
  echo "ERROR: HEAD is not the current origin/$default_branch head; historical or superseded commits cannot be tagged"
  exit 1
}
git rev-parse "$tag" >/dev/null 2>&1 && { echo "ERROR: local tag $tag already exists"; exit 1; }
remote_tag=$(git ls-remote --tags origin "refs/tags/${tag}") || { echo "ERROR: cannot query remote tags"; exit 1; }
[[ -z "$remote_tag" ]] || { echo "ERROR: remote tag $tag already exists"; exit 1; }
gh release view "$tag" --json tagName >/dev/null 2>&1 && { echo "ERROR: GitHub release $tag already exists"; exit 1; }
immutable_enabled=$(gh api "repos/${repo}/immutable-releases" --jq .enabled)
[[ "$immutable_enabled" == "true" ]] || {
  echo "ERROR: GitHub immutable releases must be enabled before tagging"
  exit 1
}

if ! ci_conclusion=$(gh run list --workflow ci.yml --event push --commit "$release_commit" --limit 1 --json conclusion,status --jq '.[0] | select(.status == "completed") | .conclusion'); then
  echo "ERROR: could not query CI for release commit ${release_commit}"
  echo "ACTION: verify gh authentication and run: gh run list --workflow ci.yml --commit ${release_commit}"
  exit 1
fi
if [[ "$ci_conclusion" != "success" ]]; then
  echo "ERROR: release commit ${release_commit} has no successful completed CI run"
  echo "ACTION: wait for or rerun CI on that exact pushed commit, then retry this release"
  exit 1
fi

# An acknowledgment alone can be given without a review, and was for 0.9.2 and
# 0.26.0, so the status file only a finished run writes is required beside it.
command -v jq >/dev/null 2>&1 || { echo "ERROR: jq is required to read the autoreview status and the security-gate record"; exit 1; }
release_tree=$(git rev-parse "${release_commit}^{tree}")
review_status=".scratch/security-gate/${release_commit}/autoreview-${release_tree}.json"
if [[ "${DEVTRIM_AUTOREVIEW_COMMIT:-}" != "$release_commit" || ! -f "$review_status" || -L "$review_status" ]] ||
  ! jq -es 'length == 1 and (.[0] | .schema_version == 1 and .report_produced == true and (.status | IN("scoped-clean", "filtered", "findings", "incorrect")))' "$review_status" >/dev/null 2>&1; then
  echo "ERROR: manual local autoreview and final-diff inspection are required for commit $release_commit"
  echo "ACTION: without release credentials, run autoreview on everything since the last release, with --status-output outside the repository, and copy that file to $review_status, named by the tree it reviewed"
  echo "ACTION: inspect its findings and the final diff, then acknowledge that exact commit with:"
  echo "ACTION: DEVTRIM_AUTOREVIEW_COMMIT=$release_commit scripts/release.sh $release"
  exit 1
fi

# The deploy gate's verdict for this exact commit and target goes into the tag
# message, so a later rollback can reuse it from the tag alone. Beta releases
# deploy to staging; stable releases to production.
gate_target=production
[[ -z "$prerelease_suffix" ]] || gate_target=staging
gate_record=".scratch/security-gate/${release_commit}/${gate_target}.json"
[[ -f "$gate_record" && ! -L "$gate_record" ]] || {
  echo "ERROR: no security-gate record for commit ${release_commit} and target ${gate_target}"
  echo "ACTION: run the mneves-security deploy gate on this exact commit and write ${gate_record}"
  exit 1
}
# jq keeps the last of two equal keys, so a block verdict or a waiver list
# overridden later in the same object would clear. Python's parser reports
# every object member as written: a repeated name, or a second document,
# makes the record ambiguous and it is refused.
command -v python3 >/dev/null 2>&1 || { echo "ERROR: python3 is required to read the security-gate record"; exit 1; }
if ! python3 -I -c '
import json, sys
def unique(pairs):
    names = [name for name, _ in pairs]
    if len(names) != len(set(names)):
        raise ValueError("repeated key")
    return dict(pairs)
with open(sys.argv[1], encoding="utf-8") as record:
    json.load(record, object_pairs_hook=unique)
' "$gate_record" 2>/dev/null; then
  echo "ERROR: security-gate record ${gate_record} does not clear ${release_commit}: it must be one JSON document without a repeated key"
  exit 1
fi
if ! gate_verdict=$(jq -ser --arg commit "$release_commit" --arg tree "$release_tree" --arg target "$gate_target" '
  select(length == 1) | .[0]
  | select(.schema == 1 and .commit == $commit and .tree == $tree and .target == $target and .open_blockers == 0)
  | select($target != "production" or .independent_acceptance == "pass")
  | select((.waivers | type) == "array")
  | if .verdict == "pass" and (.waivers | length) == 0 then "PASS"
    elif .verdict == "waived" and (.waivers | length) > 0
      and all(.waivers[]; (.id | type) == "string" and (.id | test("\\A[A-Za-z0-9:._-]+\\z"))
        and (.expires | type) == "string"
        and (.expires | test("\\A[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z\\z"))
        and (.expires | fromdateiso8601 | todateiso8601) == .expires
        and (.expires | fromdateiso8601) > now)
    then "WAIVED " + ([.waivers[].id] | join(" "))
    else empty end' "$gate_record"); then
  echo "ERROR: security-gate record ${gate_record} does not clear ${release_commit} (tree ${release_tree}) for ${gate_target}"
  echo "ACTION: the record must name this commit, tree and target with no open blocker and a pass verdict, or a waived one whose every waiver has an ID and an unexpired YYYY-MM-DDTHH:MM:SSZ expiry"
  exit 1
fi
echo "==> security gate: ${gate_verdict} (${gate_target})"

echo "==> rechecking current default-branch head before tagging"
git -c submodule.recurse=false fetch --quiet --no-tags origin \
  "refs/heads/${default_branch}:refs/remotes/origin/${default_branch}" || {
    echo "ERROR: cannot refresh origin/$default_branch before tagging"
    exit 1
  }
origin_commit=$(git rev-parse "refs/remotes/origin/${default_branch}^{commit}")
api_commit=$(gh api "repos/${repo}/commits/${default_branch}" --jq .sha) || {
  echo "ERROR: cannot refresh the current GitHub default-branch head"
  exit 1
}
[[ "$release_commit" == "$origin_commit" && "$origin_commit" == "$api_commit" ]] || {
  echo "ERROR: origin/$default_branch advanced during preflight; do not tag a superseded commit"
  exit 1
}
[[ -z "$(git -c core.fsmonitor=false -c submodule.recurse=false status --porcelain=v1 --untracked-files=all --ignore-submodules=all)" ]] || {
  echo "ERROR: the working tree changed during release preflight"
  exit 1
}

echo "==> tag + hosted release workflow"
gh auth status
git tag --no-sign -a "$tag" -m "$tag" -m "security gate: ${gate_verdict} (${gate_target}, tree ${release_tree})"
if ! git push --no-verify origin "refs/tags/${tag}:refs/tags/${tag}"; then
  echo "ERROR: local tag $tag was created but the push failed"
  echo "RECOVER: inspect git ls-remote --tags origin refs/tags/$tag before acting"
  echo "RECOVER: if absent, fix the push issue, delete the local tag with git tag -d $tag, and rerun; if present, create the GitHub release manually"
  exit 1
fi

# The tag is already pushed, so a failed lookup is retried like an empty one:
# ending here would leave the release half done with no recovery guidance.
run_id=""
for _ in {1..30}; do
  if run_ids=$(gh run list --workflow release.yml --event push --commit "$release_commit" --limit 20 \
    --json databaseId,headBranch \
    --jq ".[] | select(.headBranch == \"${tag}\") | .databaseId"); then
    run_id=${run_ids%%$'\n'*}
    [[ -z "$run_id" ]] || break
  fi
  sleep 2
done
if [[ -z "$run_id" ]]; then
  echo "ERROR: release workflow did not start for $tag, or its runs could not be listed"
  echo "RECOVER: inspect Actions for the pushed tag; never move or reuse it"
  exit 1
fi
gh run watch "$run_id" --exit-status || {
  echo "ERROR: hosted release workflow failed for $tag"
  echo "RECOVER: inspect run ${run_id}; rerun it only after the failure is understood"
  exit 1
}

expected_prerelease=false
[[ -z "$prerelease_suffix" ]] || expected_prerelease=true
release_state=$(gh release view "$tag" --json tagName,isImmutable,isPrerelease \
  --jq '[.tagName, .isImmutable, .isPrerelease] | @tsv')
[[ "$release_state" == "$tag"$'\ttrue\t'"$expected_prerelease" ]] || {
  echo "ERROR: published release state does not match $tag"
  exit 1
}
gh release verify "$tag" --format json >/dev/null

verify_dir=$(mktemp -d "/tmp/devtrim-release-verify.XXXXXX")
trap 'rm -r "$verify_dir"' EXIT
gh release download "$tag" --dir "$verify_dir" --pattern "${out}.zip" --pattern SHA256SUMS.txt
( cd "$verify_dir" && shasum -a 256 -c SHA256SUMS.txt )
attestation_args=(
  --repo "$repo"
  --signer-workflow "$repo/.github/workflows/release.yml"
  --source-digest "$release_commit"
  --deny-self-hosted-runners
)
if [[ "$expected_prerelease" == "true" ]]; then
  attestation_args+=(--source-ref "refs/tags/${tag}")
fi
gh attestation verify "$verify_dir/${out}.zip" "${attestation_args[@]}" >/dev/null

if [[ "$expected_prerelease" == "false" ]]; then
  echo "==> updating Homebrew distribution"
  if ! scripts/update-homebrew.sh "$ver"; then
    echo "ERROR: ${tag} is released, but Homebrew publication or local verification failed"
    echo "ACTION: fix the reported issue, then resume idempotently with scripts/update-homebrew.sh ${ver}"
    exit 1
  fi
fi
echo "==> released and verified ${tag}"
