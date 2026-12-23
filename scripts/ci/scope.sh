#!/usr/bin/env bash
# Print `rust=true` when this run needs the slow Rust gates (planted violations and MSRV).
# A push to main and a release run every gate. A pull request skips these two only when every
# path it changes is documentation, site, media or lint rules, which no Cargo target reads;
# any other path, new ones included, runs them. Git matches the pathspecs itself, so no file
# name is parsed, and --no-renames counts both sides of a move.
set -euo pipefail

skip=(':(exclude,glob)*.md' ':(exclude)LICENSE' ':(exclude)index.html'
  ':(exclude)MANUAL.html' ':(exclude)styles.css' ':(exclude)favicon.svg'
  ':(exclude)docs/' ':(exclude)media/' ':(exclude)video/'
  ':(exclude)plans/' ':(exclude)memory/' ':(exclude)agent_planning/'
  ':(exclude)rules/' ':(exclude)rule-tests/' ':(exclude)sgconfig.yml' ':(exclude).githooks/')
rust=true
# Both sides must be full commit IDs: Git reads a missing one as HEAD, and a commit compared
# with itself changes nothing.
id='^[0-9a-f]{40}$'
if [[ "$EVENT" == pull_request && "$BASE" =~ $id && "$GITHUB_SHA" =~ $id ]]; then
  # Exit 0: nothing outside the list changed. 1: something did. Any other exit, an unknown
  # base among them, leaves both gates on. The head is the event's own commit, which no step
  # can override, never whatever a checkout input selected.
  rc=0
  git diff --quiet --no-renames "$BASE...$GITHUB_SHA" -- . "${skip[@]}" || rc=$?
  if [[ "$rc" == 0 ]]; then rust=false; fi
fi
echo "planted violations and MSRV run: $rust" >&2
echo "rust=$rust"
