#!/usr/bin/env bash
# Static policy needles intentionally preserve shell expressions literally.
# shellcheck disable=SC2016
set -euo pipefail

if [[ "${DEVTRIM_RELEASE_POLICY_MOCK:-}" == "1" ]]; then
  tool="${0##*/}"
  case "$tool" in
    gh)
      if [[ "${1:-}" == "repo" && "${2:-}" == "view" ]]; then
        printf 'test/repo\tmain\n'
      elif [[ "${1:-}" == "api" && "${2:-}" == "repos/test/repo/commits/main" ]]; then
        printf '%s\n' "${DEVTRIM_RELEASE_POLICY_HEAD:?}"
      elif [[ "${1:-}" == "api" && "${2:-}" == "repos/test/repo/immutable-releases" ]]; then
        printf 'true\n'
      elif [[ "${1:-}" == "release" && "${2:-}" == "view" ]]; then
        if [[ " $* " == *' --json tagName '* ]]; then
          exit 1
        fi
        mocked_tag="${3:?}"
        mocked_prerelease=false
        [[ "$mocked_tag" != *-beta* ]] || mocked_prerelease=true
        printf '%s\ttrue\t%s\n' "$mocked_tag" "$mocked_prerelease"
      elif [[ "${1:-}" == "run" && "${2:-}" == "list" ]]; then
        if [[ " $* " == *' --json conclusion,status '* ]]; then
          printf 'success\n'
        else
          # The release-run lookup after the tag push fails as many times as
          # the counter file says, so its retry loop can be proven.
          failures_file="${DEVTRIM_RELEASE_POLICY_RUN_LIST_FAILURES:-}"
          if [[ -n "$failures_file" ]]; then
            failures_left=$(< "$failures_file")
            if [[ "$failures_left" -gt 0 ]]; then
              printf '%s\n' "$((failures_left - 1))" > "$failures_file"
              echo "mocked transient gh run list failure" >&2
              exit 1
            fi
          fi
          printf '4242\n'
        fi
      elif [[ "${1:-}" == "run" && "${2:-}" == "watch" ]]; then
        :
      elif [[ "${1:-}" == "auth" && "${2:-}" == "status" ]]; then
        :
      elif [[ "${1:-}" == "release" && "${2:-}" == "verify" ]]; then
        :
      elif [[ "${1:-}" == "release" && "${2:-}" == "download" ]]; then
        mocked_tag="${3:?}"
        mocked_version="${mocked_tag#v}"
        mocked_version="${mocked_version%%-beta*}"
        mocked_dir=""
        shift 3
        while [[ $# -gt 0 ]]; do
          if [[ "$1" == "--dir" ]]; then
            mocked_dir="${2:?}"
            break
          fi
          shift
        done
        [[ -n "$mocked_dir" ]] || exit 96
        mocked_asset="devtrim-${mocked_version}-macos-arm64.zip"
        printf 'release-policy fixture\n' > "$mocked_dir/$mocked_asset"
        mocked_checksum=$(shasum -a 256 "$mocked_dir/$mocked_asset" | awk '{print $1}')
        printf '%s  %s\n' "$mocked_checksum" "$mocked_asset" > "$mocked_dir/SHA256SUMS.txt"
      elif [[ "${1:-}" == "attestation" && "${2:-}" == "verify" ]]; then
        :
      else
        echo "unexpected mocked gh invocation: $*" >&2
        exit 98
      fi
      exit 0
      ;;
    sleep)
      exit 0
      ;;
    cargo|npm|npx|rustup|ast-grep|gitleaks|trufflehog|shellcheck|actionlint)
      echo "release script executed forbidden project/dependency tool: $tool" >&2
      exit 97
      ;;
  esac
fi

script_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
repo_root=$(cd "$script_dir/../.." && pwd)
release_script="$repo_root/scripts/release.sh"
homebrew_script="$repo_root/scripts/update-homebrew.sh"
verify_live_script="$repo_root/scripts/verify-live.sh"
formula_updater="$repo_root/scripts/update-homebrew-formula.rb"
release_workflow="$repo_root/.github/workflows/release.yml"
scope_script="$repo_root/scripts/ci/scope.sh"
tool_installer="$repo_root/scripts/ci/install-tools.sh"
precommit_hook="$repo_root/.githooks/pre-commit"
shellcheck_script="$repo_root/scripts/tests/shellcheck-tracked.sh"
gitleaks_control_script="$repo_root/scripts/tests/gitleaks-positive-control.sh"
landing_page="$repo_root/index.html"
manual_page="$repo_root/MANUAL.html"
favicon="$repo_root/favicon.svg"
dependabot="$repo_root/.github/dependabot.yml"
npmrc="$repo_root/video/.npmrc"

fail() {
  echo "release-policy: $*" >&2
  exit 1
}

require_fixed() {
  local file="$1"
  local text="$2"
  grep -Fq -- "$text" "$file" || fail "$file lacks required policy: $text"
}

require_line() {
  local file="$1"
  local text="$2"
  grep -Fxq -- "$text" "$file" || fail "$file lacks required line: $text"
}

require_before() {
  local file="$1"
  local before="$2"
  local after="$3"
  local before_line
  local after_line
  before_line=$(grep -Fn -- "$before" "$file" | awk -F: 'NR == 1 { print $1 }')
  after_line=$(grep -Fn -- "$after" "$file" | awk -F: 'END { print $1 }')
  [[ -n "$before_line" && -n "$after_line" && "$before_line" -lt "$after_line" ]] ||
    fail "$file must place '$before' before '$after'"
}

forbidden_local='^[[:space:]]*(cargo|npm|npx|rustup|ast-grep|gitleaks|trufflehog|shellcheck|actionlint)([[:space:]]|$)'
if grep -En "$forbidden_local" "$release_script"; then
  fail "credential-bearing release script must not execute project or dependency tooling"
fi

require_fixed "$release_script" 'refs/remotes/origin/${default_branch}^{commit}'
require_fixed "$release_script" 'historical or superseded commits cannot be tagged'
require_fixed "$release_script" 'DEVTRIM_AUTOREVIEW_COMMIT'
require_fixed "$release_script" 'git push --no-verify origin'
require_fixed "$release_script" 'if [[ "$expected_prerelease" == "false" ]]; then'
require_fixed "$release_script" 'scripts/update-homebrew.sh "$ver"'
require_fixed "$release_script" 'resume idempotently with scripts/update-homebrew.sh ${ver}'
if grep -Fq 'env -u GITHUB_TOKEN -u GH_TOKEN' "$release_script"; then
  fail "release dispatch must preserve supported environment-token authentication for Homebrew publication"
fi

require_fixed "$homebrew_script" '[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]'
require_fixed "$homebrew_script" 'isDraft,isPrerelease,isImmutable,assets'
require_fixed "$homebrew_script" '[[ "$asset_total" == "2" && "$asset_count" == "1" && "$sums_count" == "1" ]]'
require_fixed "$homebrew_script" '[[ "$(< "$verify_dir/SHA256SUMS.txt")" == "${checksum}  ${asset}" ]]'
require_fixed "$formula_updater" 'expected at most one simple explicit version'
require_fixed "$homebrew_script" 'status --porcelain=v1 --untracked-files=all)" == " M Formula/devtrim.rb"'
require_fixed "$homebrew_script" 'git -C "$tap_dir" push origin HEAD:refs/heads/main'
require_fixed "$homebrew_script" '"$brew_bin" audit --strict --online "$formula_name"'
require_fixed "$homebrew_script" '"$published_tap_commit" == "$remote_tap_commit"'
require_fixed "$homebrew_script" '[[ "$all_paths" == "/opt/homebrew/bin/devtrim" ]]'

bash "$script_dir/update-homebrew-formula.sh"

# The workflows' shape, runners, permissions and gates, each rule proven to refuse its violation.
ruby "$script_dir/workflow-policy.rb" --plant
if grep -Fq 'immutable-releases' "$release_workflow"; then
  fail "GITHUB_TOKEN cannot call the admin-read immutable-release settings endpoint"
fi
require_fixed "$release_script" 'immutable-releases'
require_fixed "$release_workflow" '--json isDraft,isImmutable,isPrerelease,tagName'
require_fixed "$release_workflow" '[[ "$(jq -r .isImmutable <<<"$release_state")" == "true" ]]'
require_fixed "$release_workflow" 'handoff_digest: ${{ steps.handoff.outputs.digest }}'
require_fixed "$release_workflow" 'cp MANUAL.html README.md LICENSE favicon.svg "dist/$out/"'
# Every attestation check names this repository's release workflow and denies self-hosted runners.
# The flags sit in argument lists, where a comment would drop one without an error,
# and a list that no call expands checks nothing.
while read -r checks signer owner; do
  for flag in 'gh attestation verify' '--signer-workflow' "--signer-workflow \"$signer/.github/workflows/release.yml\"" '--deny-self-hosted-runners'; do
    [[ "$(sed -E 's/(^|[[:space:]])#.*//' "$owner" | grep -Fc -- "$flag")" -eq "$checks" ]] || fail "$owner must hold $checks times: $flag"
  done
  [[ "$(grep -Ec '^[^#]*gh attestation verify [^#]*"\$\{attestation_args\[@\]\}"' "$owner")" -eq "$checks" ]] ||
    fail "$owner must pass its attestation arguments to every verification"
done <<OWNERS
2 \${GITHUB_REPOSITORY} $release_workflow
1 \$repo $release_script
1 \$repo $verify_live_script
1 \$source_repo $homebrew_script
OWNERS
# Every tool row carries a full SHA-256, checked before the asset is unpacked, and the secret
# scanner proves it detects before its directory reaches PATH.
[[ "$(grep -Ec '^[a-z-]+\|[^|]+\|[^|]+\|[^|]+\|[0-9a-f]{64}\|[^|]+\|[^|]+$' "$tool_installer")" -eq 6 ]] ||
  fail "$tool_installer must pin exactly six tools by SHA-256"
require_before "$tool_installer" 'sha256sum --check' 'unzip -q'
require_before "$tool_installer" 'gitleaks-positive-control.sh' 'printf '\''%s\n'\'' "${directories[@]}"'
require_fixed "$precommit_hook" 'scripts/tests/shellcheck-tracked.sh'
[[ -x "$shellcheck_script" ]] || fail "shellcheck helper must be executable"
require_fixed "$shellcheck_script" 'if ! repo_root=$(git rev-parse --show-toplevel 2>/dev/null); then'
require_fixed "$shellcheck_script" 'if ! command -v shellcheck >/dev/null 2>&1; then'
require_fixed "$shellcheck_script" 'shellcheck_paths=$(mktemp "${TMPDIR:-/tmp}/devtrim-shellcheck.XXXXXX")'
require_fixed "$shellcheck_script" 'rm -f "$shellcheck_paths"'
require_fixed "$shellcheck_script" 'trap cleanup_shellcheck_paths EXIT'
require_fixed "$shellcheck_script" "if ! git ls-files -z -- '*.sh' > \"\$shellcheck_paths\"; then"
require_fixed "$shellcheck_script" 'xargs -0 shellcheck -- .githooks/pre-commit .githooks/pre-push < "$shellcheck_paths"'
[[ -x "$gitleaks_control_script" ]] || fail "Gitleaks positive-control helper must be executable"
require_fixed "$gitleaks_control_script" "'token = \"ghp_'"
require_fixed "$gitleaks_control_script" "'dc831f20456cd20fa6'"
require_fixed "$gitleaks_control_script" "'112d38ca4eb7fdb8f2'"
require_fixed "$gitleaks_control_script" '"$gitleaks_bin" stdin --no-banner --redact --no-color'
[[ -s "$favicon" ]] || fail "favicon.svg must exist and be non-empty"
require_fixed "$landing_page" '<link rel="icon" href="favicon.svg" type="image/svg+xml">'
require_fixed "$manual_page" '<link rel="icon" href="favicon.svg" type="image/svg+xml">'
require_fixed "$dependabot" 'directory: /fuzz'
# A freshly published release waits a week before a PR proposes it, so a
# compromised version is more likely to be yanked before it is reviewed.
[[ "$(grep -c '^  - package-ecosystem:' "$dependabot")" -eq "$(grep -c '^      default-days: 7$' "$dependabot")" ]] ||
  fail "every Dependabot ecosystem must declare a seven-day cooldown"
require_line "$repo_root/.gitignore" '.env*'
require_line "$repo_root/.gitignore" '!.env.example'
require_line "$repo_root/.gitignore" '!.env.sample'
require_line "$repo_root/.gitignore" '*.key'
require_line "$repo_root/.gitignore" '*.pem'
require_line "$repo_root/.gitignore" '*.p12'
require_line "$repo_root/.gitignore" '*.pfx'
[[ "$(tr -d '[:space:]' < "$npmrc")" == 'strict-allow-scripts=true' ]] ||
  fail "video/.npmrc must enable strict lifecycle-script allowlisting"

test_root=$(mktemp -d "${TMPDIR:-/tmp}/devtrim-release-policy.XXXXXX")
cleanup() {
  chmod -R u+w "$test_root" 2>/dev/null || true
  rm -r "$test_root"
}
trap cleanup EXIT

# The scope script turns the slow gates off only for a pull request that changes nothing a Cargo
# target reads; a push, a release, a moved source file and an unknown base all keep them on.
scope_fixture="$test_root/scope"
git init -q -b main "$scope_fixture"
scope_commit() {
  git -C "$scope_fixture" add -A
  git -C "$scope_fixture" -c user.name=test -c user.email=test@example.invalid -c commit.gpgsign=false \
    commit -q -m fixture
  git -C "$scope_fixture" rev-parse HEAD
}
expect_scope() {
  local found
  found=$(cd "$scope_fixture" && EVENT="$2" BASE="$3" GITHUB_SHA="$4" "$scope_script" 2>/dev/null)
  [[ "$found" == "rust=$1" ]] || fail "scope for $5 must be rust=$1, got '$found'"
}
mkdir -p "$scope_fixture/src" "$scope_fixture/docs"
printf 'fn main() {}\n' > "$scope_fixture/src/main.rs"
scope_base=$(scope_commit)
printf 'text\n' | tee "$scope_fixture/docs/guide.md" "$scope_fixture/README.md" > "$scope_fixture/index.html"
scope_docs=$(scope_commit)
git -C "$scope_fixture" mv src/main.rs docs/main.rs
scope_moved=$(scope_commit)
mkdir -p "$scope_fixture/scripts"
printf 'text\n' > "$scope_fixture/scripts/notes.md"
scope_new=$(scope_commit)
expect_scope false pull_request "$scope_base" "$scope_docs" 'a documentation-only pull request'
expect_scope true pull_request "$scope_docs" "$scope_moved" 'a source file moved into docs/'
expect_scope true pull_request "$scope_moved" "$scope_new" 'a path outside the list'
expect_scope true pull_request 0000000000000000000000000000000000000000 "$scope_docs" 'an unknown base'
# Git reads a missing side of the range as HEAD, which would compare a commit with itself.
expect_scope true pull_request '' "$scope_new" 'an empty base'
expect_scope true pull_request "$scope_new" '' 'an empty head'
expect_scope true pull_request "${scope_base:0:12}" "$scope_docs" 'an abbreviated base'
expect_scope true push '' "$scope_docs" 'a push'

gitleaks_mock="$test_root/gitleaks-positive"
cat > "$gitleaks_mock" <<'EOF'
#!/bin/sh
set -eu
input=$(cat)
expected=$(printf '%s%s%s%s' 'token = "ghp_' 'dc831f20456cd20fa6' '112d38ca4eb7fdb8f2' '"')
[ "$input" = "$expected" ] || exit 91
[ "$*" = 'stdin --no-banner --redact --no-color' ] || exit 92
exit 1
EOF
chmod +x "$gitleaks_mock"
"$gitleaks_control_script" "$gitleaks_mock"

gitleaks_noop="$test_root/gitleaks-noop"
cat > "$gitleaks_noop" <<'EOF'
#!/bin/sh
cat >/dev/null
exit 0
EOF
chmod +x "$gitleaks_noop"
set +e
gitleaks_noop_output=$("$gitleaks_control_script" "$gitleaks_noop" 2>&1)
gitleaks_noop_status=$?
set -e
[[ "$gitleaks_noop_status" -ne 0 ]] || fail "Gitleaks positive control accepted a no-op detector"
grep -Fq 'expected leak exit 1, got 0' <<<"$gitleaks_noop_output" ||
  fail "Gitleaks positive control did not explain a no-op detector"

shellcheck_fixture="$test_root/shellcheck-fixture"
shellcheck_bin="$test_root/shellcheck-bin"
shellcheck_log="$test_root/shellcheck-args"
mkdir -p "$shellcheck_fixture/.githooks" "$shellcheck_fixture/scripts/tests" "$shellcheck_bin"
cp "$shellcheck_script" "$shellcheck_fixture/scripts/tests/shellcheck-tracked.sh"
chmod +x "$shellcheck_fixture/scripts/tests/shellcheck-tracked.sh"
printf '%s\n' '#!/bin/sh' 'exit 0' > "$shellcheck_fixture/.githooks/pre-commit"
printf '%s\n' '#!/bin/sh' 'exit 0' > "$shellcheck_fixture/.githooks/pre-push"
printf '%s\n' '#!/bin/sh' 'exit 0' > "$shellcheck_fixture/space name.sh"
printf '%s\n' '#!/bin/sh' 'exit 0' > "$shellcheck_fixture/-leading.sh"
cat > "$shellcheck_bin/shellcheck" <<'EOF'
#!/bin/sh
set -eu
: "${DEVTRIM_SHELLCHECK_LOG:?}"
for argument in "$@"; do
  printf '%s\n' "$argument"
done > "$DEVTRIM_SHELLCHECK_LOG"
EOF
chmod +x "$shellcheck_bin/shellcheck"
git -C "$shellcheck_fixture" init -b main >/dev/null
git -C "$shellcheck_fixture" add -- \
  .githooks/pre-commit .githooks/pre-push scripts/tests/shellcheck-tracked.sh 'space name.sh' '-leading.sh'
(
  cd "$shellcheck_fixture"
  DEVTRIM_SHELLCHECK_LOG="$shellcheck_log" PATH="$shellcheck_bin:$PATH" \
    scripts/tests/shellcheck-tracked.sh
)
for expected_argument in -- .githooks/pre-commit .githooks/pre-push scripts/tests/shellcheck-tracked.sh 'space name.sh' '-leading.sh'; do
  [[ "$(grep -Fxc -- "$expected_argument" "$shellcheck_log")" -eq 1 ]] ||
    fail "ShellCheck helper did not preserve argument: $expected_argument"
done

shellcheck_git_fail_bin="$test_root/shellcheck-git-fail-bin"
mkdir -p "$shellcheck_git_fail_bin"
cat > "$shellcheck_git_fail_bin/git" <<'EOF'
#!/bin/sh
case "${1:-}" in
  rev-parse)
    pwd
    ;;
  ls-files)
    exit 93
    ;;
  *)
    exit 94
    ;;
esac
EOF
chmod +x "$shellcheck_git_fail_bin/git"
rm -f "$shellcheck_log"
set +e
enumeration_output=$(
  cd "$shellcheck_fixture"
  DEVTRIM_SHELLCHECK_LOG="$shellcheck_log" \
    PATH="$shellcheck_git_fail_bin:$shellcheck_bin:$PATH" \
    scripts/tests/shellcheck-tracked.sh 2>&1
)
enumeration_status=$?
set -e
[[ "$enumeration_status" -ne 0 ]] || fail "ShellCheck helper ignored Git enumeration failure"
[[ ! -e "$shellcheck_log" ]] || fail "ShellCheck ran after Git enumeration failed"
grep -Fq 'cannot enumerate tracked shell scripts' <<<"$enumeration_output" ||
  fail "ShellCheck helper did not explain Git enumeration failure"

shellcheck_missing_bin="$test_root/shellcheck-missing-bin"
mkdir -p "$shellcheck_missing_bin"
cat > "$shellcheck_missing_bin/git" <<EOF
#!/bin/sh
case "\${1:-}" in
  rev-parse)
    printf '%s\n' '$shellcheck_fixture'
    ;;
  *)
    exit 94
    ;;
esac
EOF
chmod +x "$shellcheck_missing_bin/git"
rm -f "$shellcheck_log"
set +e
missing_shellcheck_output=$(
  cd "$shellcheck_fixture"
  DEVTRIM_SHELLCHECK_LOG="$shellcheck_log" PATH="$shellcheck_missing_bin" \
    scripts/tests/shellcheck-tracked.sh 2>&1
)
missing_shellcheck_status=$?
set -e
[[ "$missing_shellcheck_status" -ne 0 ]] || fail "ShellCheck helper passed without shellcheck on PATH"
[[ ! -e "$shellcheck_log" ]] || fail "ShellCheck ran after shellcheck availability check failed"
grep -Fq 'shellcheck is required but was not found in PATH' <<<"$missing_shellcheck_output" ||
  fail "ShellCheck helper did not explain missing shellcheck"

shellcheck_outside="$test_root/shellcheck-outside"
mkdir -p "$shellcheck_outside"
cp "$shellcheck_script" "$shellcheck_outside/shellcheck-tracked.sh"
chmod +x "$shellcheck_outside/shellcheck-tracked.sh"
rm -f "$shellcheck_log"
set +e
outside_output=$(
  cd "$shellcheck_outside"
  # TMPDIR can be inside the checkout. Keep this fixture outside Git discovery.
  GIT_CEILING_DIRECTORIES="$test_root" \
  DEVTRIM_SHELLCHECK_LOG="$shellcheck_log" PATH="$shellcheck_bin:$PATH" \
    ./shellcheck-tracked.sh 2>&1
)
outside_status=$?
set -e
[[ "$outside_status" -ne 0 ]] || fail "ShellCheck helper passed outside a Git worktree"
[[ ! -e "$shellcheck_log" ]] || fail "ShellCheck ran after Git worktree discovery failed"
grep -Fq 'cannot locate the Git worktree for shell lint' <<<"$outside_output" ||
  fail "ShellCheck helper did not explain Git worktree discovery failure"

tui_noop="$test_root/tui-noop"
printf '%s\n' '#!/bin/sh' 'exit 0' > "$tui_noop"
chmod +x "$tui_noop"
set +e
tui_noop_output=$(python3 "$script_dir/tui.py" "$tui_noop" 2>&1)
tui_noop_status=$?
set -e
[[ "$tui_noop_status" -ne 0 ]] || fail "PTY harness accepted a binary that never rendered"
grep -Fq 'TUI exited before rendering' <<<"$tui_noop_output" ||
  fail "PTY harness did not explain missing menu rendering"

origin="$test_root/origin.git"
seed="$test_root/seed"
subject="$test_root/subject"
fake_bin="$test_root/bin"
mkdir -p "$seed/scripts/tests" "$seed/docs" "$fake_bin"
git init --bare --initial-branch=main "$origin" >/dev/null
git -C "$seed" init -b main >/dev/null
git -C "$seed" config user.name release-policy
git -C "$seed" config user.email release-policy@example.invalid
cp "$release_script" "$seed/scripts/release.sh"
cp "$script_dir/audit-incidents.py" "$seed/scripts/tests/"
cat > "$seed/scripts/update-homebrew.sh" <<'EOF'
#!/usr/bin/env bash
set -euo pipefail
[[ "${GH_TOKEN:-}" == "release-policy-token" ]] || {
  echo "release policy stripped environment-token authentication before Homebrew publication" >&2
  exit 95
}
printf '%s\n' "$1" >> "${DEVTRIM_HOMEBREW_INVOCATIONS:?}"
EOF
chmod +x "$seed/scripts/update-homebrew.sh"
printf '%s\n' '[package]' 'name = "fixture"' 'version = "1.2.3"' > "$seed/Cargo.toml"
printf '%s\n' '# Changelog' '## [1.2.3] - 2099-01-01' '- fixture' > "$seed/CHANGELOG.md"
printf '%s\n' '# Incidents' '## Ledger' '| ID | Shipped | Class | Commit | Catcher |' '|---|---|---|---|---|' '| D-01 | 1.2.3 | fixture | 0123abc | fixture |' '| D-07 | 1.2.3 | fixture | 0123abcd | fixture' > "$seed/docs/incidents.md"
printf '%s\n' 'This source tree and its packaged documentation describe devtrim v1.2.3.' > "$seed/README.md"
printf '%s\n' '    <span class="chip g">v1.2.3</span>' '  <span>devtrim <b>v1.2.3</b></span>' > "$seed/MANUAL.html"
printf '%s\n' '/.scratch/' > "$seed/.gitignore"
git -C "$seed" add .gitignore Cargo.toml CHANGELOG.md docs/incidents.md README.md MANUAL.html scripts/release.sh scripts/update-homebrew.sh scripts/tests/audit-incidents.py
git -C "$seed" commit -m 'fixture: release candidate' >/dev/null
git -C "$seed" remote add origin "$origin"
git -C "$seed" push -u origin main >/dev/null
git --git-dir="$origin" symbolic-ref HEAD refs/heads/main
git clone "$origin" "$subject" >/dev/null
git -C "$subject" config user.name release-policy
git -C "$subject" config user.email release-policy@example.invalid

for tool in gh sleep cargo npm npx rustup ast-grep gitleaks trufflehog shellcheck actionlint; do
  ln -s "$script_dir/release-policy.sh" "$fake_bin/$tool"
done

for stale_surface in changelog incidents incidents-missing readme readme-duplicate manual-chip manual-chip-duplicate manual-footer manual-footer-duplicate; do
  fixture="$test_root/version-$stale_surface"
  mkdir -p "$fixture/scripts/tests" "$fixture/docs"
  cp "$release_script" "$fixture/scripts/release.sh"
  cp "$script_dir/audit-incidents.py" "$fixture/scripts/tests/"
  printf '%s\n' '[package]' 'name = "fixture"' 'version = "1.2.3"' > "$fixture/Cargo.toml"
  printf '%s\n' '# Changelog' '## [1.2.3] - 2099-01-01' '- fixture' > "$fixture/CHANGELOG.md"
  printf '%s\n' '# Incidents' '## Ledger' '| ID | Shipped | Class | Commit | Catcher |' '|---|---|---|---|---|' '| D-01 | 1.2.3 | fixture | 0123abc | fixture |' '| D-07 | 1.2.3 | fixture | 0123abcd | fixture' > "$fixture/docs/incidents.md"
  printf '%s\n' 'This source tree and its packaged documentation describe devtrim v1.2.3.' > "$fixture/README.md"
  printf '%s\n' '    <span class="chip g">v1.2.3</span>' '  <span>devtrim <b>v1.2.3</b></span>' > "$fixture/MANUAL.html"
  case "$stale_surface" in
    changelog)
      printf '%s\n' '# Changelog' '## [1.2.2] - 2099-01-01' 'mentions v1.2.3 later' '## [1.2.3] - 2099-01-02' > "$fixture/CHANGELOG.md"
      expected_error='first CHANGELOG.md release heading is not 1.2.3'
      ;;
    incidents)
      printf '| %s | 1.2.3 | fixture |%b| fixture |\n' D-02 ' — ' D-03 '\t—\t' D-04 '' >> "$fixture/docs/incidents.md"
      printf '%s\n' '|| D-05 | 1.2.3 | deadbee | — | fixture' '| D-٠٦ | 1.2.3 | fixture | — | fixture |' 'D-08 | 1.2.3 | fixture | — | fixture' >> "$fixture/docs/incidents.md"
      expected_error='docs/incidents.md names no commit for: D-02, D-03, D-04, D-05, D-٠٦, D-08'
      ;;
    incidents-missing)
      rm "$fixture/docs/incidents.md"
      expected_error='cannot read docs/incidents.md'
      ;;
    readme)
      printf '%s\n' 'This source tree and its packaged documentation describe devtrim v1.2.2.' 'incidental v1.2.3 mention' > "$fixture/README.md"
      expected_error='README.md source-tree version != v1.2.3'
      ;;
    readme-duplicate)
      printf '%s\n' 'This source tree and its packaged documentation describe devtrim v1.2.3.' 'This source tree and its packaged documentation describe devtrim v1.2.2.' > "$fixture/README.md"
      expected_error='README.md must contain exactly one source-tree version declaration'
      ;;
    manual-chip)
      printf '%s\n' '    <span class="chip g">v1.2.2</span>' '  <span>devtrim <b>v1.2.3</b></span>' '<p>incidental v1.2.3 mention</p>' > "$fixture/MANUAL.html"
      expected_error='MANUAL.html version chip != v1.2.3'
      ;;
    manual-chip-duplicate)
      printf '%s\n' '    <span class="chip g">v1.2.3</span>' '    <span class="chip g">v1.2.2</span>' '  <span>devtrim <b>v1.2.3</b></span>' > "$fixture/MANUAL.html"
      expected_error='MANUAL.html must contain exactly one version chip'
      ;;
    manual-footer)
      printf '%s\n' '    <span class="chip g">v1.2.3</span>' '  <span>devtrim <b>v1.2.2</b></span>' '<p>incidental v1.2.3 mention</p>' > "$fixture/MANUAL.html"
      expected_error='MANUAL.html footer version != v1.2.3'
      ;;
    manual-footer-duplicate)
      printf '%s\n' '    <span class="chip g">v1.2.3</span>' '  <span>devtrim <b>v1.2.3</b></span>' '  <span>devtrim <b>v1.2.2</b></span>' > "$fixture/MANUAL.html"
      expected_error='MANUAL.html must contain exactly one footer version'
      ;;
  esac
  set +e
  stale_output=$(cd "$fixture" && bash scripts/release.sh 1.2.3 2>&1)
  stale_status=$?
  set -e
  [[ "$stale_status" -ne 0 ]] || fail "$stale_surface version drift unexpectedly passed"
  grep -Fq "$expected_error" <<<"$stale_output" ||
    fail "$stale_surface version drift did not report its authoritative surface"
done

printf '%s\n' superseding > "$seed/superseding-commit"
git -C "$seed" add superseding-commit
git -C "$seed" commit -m 'fixture: supersede candidate' >/dev/null
git -C "$seed" push origin main >/dev/null
current_head=$(git -C "$seed" rev-parse HEAD)

set +e
historical_output=$(
  cd "$subject" &&
    DEVTRIM_RELEASE_POLICY_MOCK=1 \
    DEVTRIM_RELEASE_POLICY_HEAD="$current_head" \
    PATH="$fake_bin:$PATH" \
    bash scripts/release.sh 1.2.3 2>&1
)
historical_status=$?
set -e
[[ "$historical_status" -ne 0 ]] || fail "historical release commit unexpectedly passed"
grep -Fq 'historical or superseded commits cannot be tagged' <<<"$historical_output" ||
  fail "historical release rejection was not explicit"
[[ -z "$(git -C "$subject" tag --list v1.2.3)" ]] || fail "historical release created a tag"

git -C "$subject" pull --ff-only >/dev/null
set +e
current_output=$(
  cd "$subject" &&
    DEVTRIM_RELEASE_POLICY_MOCK=1 \
    DEVTRIM_RELEASE_POLICY_HEAD="$current_head" \
    PATH="$fake_bin:$PATH" \
    bash scripts/release.sh 1.2.3 2>&1
)
current_status=$?
set -e
[[ "$current_status" -ne 0 ]] || fail "release without autoreview acknowledgment unexpectedly passed"
grep -Fq 'manual local autoreview and final-diff inspection are required' <<<"$current_output" ||
  fail "current-head release did not reach the exact-commit autoreview prerequisite"
[[ -z "$(git -C "$subject" tag --list v1.2.3)" ]] || fail "preflight-only release created a tag"

# write_gate_record <target> <verdict> <independent_acceptance> <waivers> [tree]
write_gate_record() {
  local record_dir="$subject/.scratch/security-gate/$current_head"
  mkdir -p "$record_dir"
  cat > "$record_dir/$1.json" <<JSON
{
  "schema": 1,
  "unit": ".",
  "target": "$1",
  "commit": "$current_head",
  "tree": "${5:-$(git -C "$subject" rev-parse "$current_head^{tree}")}",
  "verdict": "$2",
  "open_blockers": $([[ "$2" == block ]] && echo 1 || echo 0),
  "blockers": "",
  "independent_acceptance": "$3",
  "reused_from": "",
  "created_at": "2099-01-01T00:00:00Z",
  "waivers": $4
}
JSON
}

# expect_gate_refusal <version> <expected message> <description>
expect_gate_refusal() {
  local output status
  set +e
  output=$(
    DEVTRIM_RELEASE_POLICY_MOCK=1 \
    DEVTRIM_RELEASE_POLICY_HEAD="$current_head" \
    DEVTRIM_AUTOREVIEW_COMMIT="$current_head" \
    PATH="$fake_bin:$PATH" \
    bash "$subject/scripts/release.sh" "$1" 2>&1
  )
  status=$?
  set -e
  [[ "$status" -ne 0 ]] || fail "release with $3 unexpectedly passed"
  grep -Fq "$2" <<<"$output" || fail "release with $3 did not name the gate record: $output"
  [[ -z "$(git -C "$subject" tag --list "v$1")" ]] || fail "release with $3 created a tag"
}

# An acknowledged commit still needs the status of a finished review of its tree.
review_status="$subject/.scratch/security-gate/$current_head/autoreview-$(git -C "$subject" rev-parse "$current_head^{tree}").json"
mkdir -p "${review_status%/*}"
expect_gate_refusal 1.2.3-beta1 'manual local autoreview' 'an acknowledgment without a review'
for status in '"reviewer_unavailable", "report_produced": false' '"incomplete", "report_produced": true' 'null, "report_produced": true'; do
  printf '{"schema_version": 1, "status": %s}\n' "$status" > "$review_status"
  expect_gate_refusal 1.2.3-beta1 'manual local autoreview' "a review that ended as $status"
done
printf '{"schema_version": 1, "status": "findings", "report_produced": true}\n' > "$review_status"
mv "$review_status" "${review_status%/*}/autoreview-another-tree.json"
expect_gate_refusal 1.2.3-beta1 'manual local autoreview' 'a review of another tree'
mv "${review_status%/*}/autoreview-another-tree.json" "$review_status"
expect_gate_refusal 1.2.3-beta1 'no security-gate record for commit' 'no gate record'
write_gate_record staging block blocked '[]'
expect_gate_refusal 1.2.3-beta1 'does not clear' 'a blocking verdict'
write_gate_record staging pass blocked '[]' "$(printf '0%.0s' {1..40})"
expect_gate_refusal 1.2.3-beta1 'does not clear' 'a record for another tree'
write_gate_record production pass blocked '[]'
expect_gate_refusal 1.2.3 'does not clear' 'production without independent acceptance'
write_gate_record production waived pass '[{"id": "SEC-19", "owner": "@owner", "reason": "fixture", "expires": "2000-01-01T00:00:00Z"}]'
expect_gate_refusal 1.2.3 'does not clear' 'an expired waiver'
write_gate_record production waived pass '[{"id": "SEC-19", "owner": "@owner", "reason": "fixture", "expires": "next month"}]'
expect_gate_refusal 1.2.3 'does not clear' 'a malformed waiver expiry'
write_gate_record production waived pass '[{"id": "SEC-19", "owner": "@owner", "reason": "fixture"}]'
expect_gate_refusal 1.2.3 'does not clear' 'a waiver without an expiry'
# A record is one JSON document: a passing one followed by a blocking one
# must not clear because jq would judge each document of the stream alone.
write_gate_record production pass pass '[]'
blocking_record=$(mktemp "$test_root/blocking-record.XXXXXX")
cp "$subject/.scratch/security-gate/$current_head/production.json" "$blocking_record"
sed -i.bak 's/"verdict": "pass"/"verdict": "block"/; s/"open_blockers": 0/"open_blockers": 1/' "$blocking_record"
cat "$blocking_record" >> "$subject/.scratch/security-gate/$current_head/production.json"
expect_gate_refusal 1.2.3 'does not clear' 'a passing record followed by a blocking one'
# jq keeps the last of two equal keys, so a blocking verdict overridden later
# in the same object must refuse as ambiguous rather than clear.
write_gate_record production pass pass '[]'
sed -i.bak 's/"verdict": "pass",/"verdict": "block", "verdict": "pass",/' \
  "$subject/.scratch/security-gate/$current_head/production.json"
expect_gate_refusal 1.2.3 'without a repeated key' 'a record repeating a key'
# A repeated container key leaves no repeated leaf path behind it.
write_gate_record production pass pass '[{"id": "SEC-19", "expires": "2000-01-01T00:00:00Z"}], "waivers": []'
expect_gate_refusal 1.2.3 'without a repeated key' 'a record repeating a container key'
write_gate_record production pass pass '{}'
expect_gate_refusal 1.2.3 'does not clear' 'waivers that are not a list'
write_gate_record production waived pass '{"a": {"id": "SEC-19", "owner": "@owner", "reason": "fixture", "expires": "2099-01-02T00:00:00Z"}}'
expect_gate_refusal 1.2.3 'does not clear' 'waivers keyed as an object'
write_gate_record production waived pass '[{"id": "SEC-19", "owner": "@owner", "reason": "fixture", "expires": "2099-02-31T00:00:00Z"}]'
expect_gate_refusal 1.2.3 'does not clear' 'an impossible expiry date'
# jq's $ also matches before a final newline; an ID ending in one would split
# the tag message's verdict line.
write_gate_record production waived pass '[{"id": "SEC-19\n", "owner": "@owner", "reason": "fixture", "expires": "2099-01-02T00:00:00Z"}]'
expect_gate_refusal 1.2.3 'does not clear' 'a waiver ID ending in a newline'
write_gate_record staging pass blocked '[]'

homebrew_invocations="$test_root/homebrew-invocations"
DEVTRIM_RELEASE_POLICY_MOCK=1 \
DEVTRIM_RELEASE_POLICY_HEAD="$current_head" \
DEVTRIM_AUTOREVIEW_COMMIT="$current_head" \
DEVTRIM_HOMEBREW_INVOCATIONS="$homebrew_invocations" \
GH_TOKEN=release-policy-token \
PATH="$fake_bin:$PATH" \
bash "$subject/scripts/release.sh" 1.2.3-beta1 >/dev/null
[[ ! -e "$homebrew_invocations" ]] || fail "beta release unexpectedly invoked Homebrew publication"
[[ "$(git -C "$subject" for-each-ref --format='%(contents)' refs/tags/v1.2.3-beta1)" == *"security gate: PASS (staging, tree "* ]] ||
  fail "beta tag message does not record the staging gate verdict"

# A failed lookup of the release run happens after the tag is pushed, so it
# must be retried like an empty answer, never end the script unexplained.
run_list_failures="$test_root/run-list-failures"
printf '3\n' > "$run_list_failures"
DEVTRIM_RELEASE_POLICY_MOCK=1 \
DEVTRIM_RELEASE_POLICY_HEAD="$current_head" \
DEVTRIM_AUTOREVIEW_COMMIT="$current_head" \
DEVTRIM_RELEASE_POLICY_RUN_LIST_FAILURES="$run_list_failures" \
GH_TOKEN=release-policy-token \
PATH="$fake_bin:$PATH" \
bash "$subject/scripts/release.sh" 1.2.3-beta2 >/dev/null ||
  fail "release ended on a transient failure to list its workflow run"
[[ "$(< "$run_list_failures")" == "0" ]] ||
  fail "release-run lookup failures were not exercised"
printf '1000\n' > "$run_list_failures"
set +e
lookup_output=$(
  DEVTRIM_RELEASE_POLICY_MOCK=1 \
  DEVTRIM_RELEASE_POLICY_HEAD="$current_head" \
  DEVTRIM_AUTOREVIEW_COMMIT="$current_head" \
  DEVTRIM_RELEASE_POLICY_RUN_LIST_FAILURES="$run_list_failures" \
  GH_TOKEN=release-policy-token \
  PATH="$fake_bin:$PATH" \
  bash "$subject/scripts/release.sh" 1.2.3-beta3 2>&1
)
lookup_status=$?
set -e
[[ "$lookup_status" -ne 0 ]] || fail "release passed although its workflow run could never be listed"
[[ "$(< "$run_list_failures")" == "970" ]] ||
  fail "release-run lookup was not attempted exactly 30 times"
grep -Fq 'RECOVER: inspect Actions for the pushed tag; never move or reuse it' <<<"$lookup_output" ||
  fail "a release-run lookup that kept failing gave no recovery guidance: $lookup_output"

write_gate_record production waived pass '[
    {
      "id": "SEC-19",
      "owner": "@owner",
      "reason": "release-policy fixture",
      "expires": "2099-01-02T00:00:00Z"
    }
  ]'

DEVTRIM_RELEASE_POLICY_MOCK=1 \
DEVTRIM_RELEASE_POLICY_HEAD="$current_head" \
DEVTRIM_AUTOREVIEW_COMMIT="$current_head" \
DEVTRIM_HOMEBREW_INVOCATIONS="$homebrew_invocations" \
GH_TOKEN=release-policy-token \
PATH="$fake_bin:$PATH" \
bash "$subject/scripts/release.sh" 1.2.3 >/dev/null
[[ "$(< "$homebrew_invocations")" == "1.2.3" ]] ||
  fail "production release did not invoke Homebrew publication exactly once"
[[ "$(git -C "$subject" for-each-ref --format='%(contents)' refs/tags/v1.2.3)" == *"security gate: WAIVED SEC-19 (production, tree "* ]] ||
  fail "production tag message does not record the waived gate verdict with its IDs"

# The local gate runs the planted-violation table whole; workflow-policy.rb holds CI and the
# release to every shard of it.
require_line "$repo_root/scripts/verify.sh" '  run planted-violations python3 scripts/tests/planted-violations.py'
if grep -Fq "planted-violations.py" "$release_script"; then
  fail "credential-bearing release script must not run the planted-violation gate"
fi

# Local Git hooks must be installed outside the working tree via
# scripts/install-hooks.sh, never by pointing core.hooksPath into `.githooks`,
# where checking out an untrusted branch would execute contributor hooks.
install_hooks_script="$repo_root/scripts/install-hooks.sh"
[[ -x "$install_hooks_script" ]] || fail "scripts/install-hooks.sh must exist and be executable"
require_fixed "$install_hooks_script" 'git config --local --replace-all core.hooksPath "$hooks"'
for doc_or_hook in \
  "$repo_root/AGENTS.md" \
  "$repo_root/.githooks/pre-push"; do
  require_fixed "$doc_or_hook" "scripts/install-hooks.sh"
  if grep -Fq "core.hooksPath .githooks" "$doc_or_hook"; then
    fail "$doc_or_hook must not instruct pointing core.hooksPath at .githooks"
  fi
done
printf '%s\n' '@AGENTS.md' | cmp -s - "$repo_root/CLAUDE.md" ||
  fail "$repo_root/CLAUDE.md must equal @AGENTS.md"

hooks_fixture=$(mktemp -d "${TMPDIR:-/tmp}/devtrim-hooks-policy.XXXXXX")
(
  trap 'rm -rf "$hooks_fixture"' EXIT
  export GIT_CONFIG_NOSYSTEM=1
  export GIT_CONFIG_GLOBAL=/dev/null
  unset GIT_DIR GIT_WORK_TREE
  git -C "$hooks_fixture" init -q -b main
  mkdir -p "$hooks_fixture/.githooks" "$hooks_fixture/scripts"
  cat > "$hooks_fixture/.githooks/pre-commit" <<EOF
#!/bin/sh
echo main >> "$hooks_fixture/MAIN_PRECOMMIT"
EOF
  printf '#!/bin/sh\nexit 0\n' > "$hooks_fixture/.githooks/pre-push"
  chmod +x "$hooks_fixture/.githooks/pre-commit" "$hooks_fixture/.githooks/pre-push"
  cp "$install_hooks_script" "$hooks_fixture/scripts/install-hooks.sh"
  chmod +x "$hooks_fixture/scripts/install-hooks.sh"
  git -C "$hooks_fixture" add .
  git -C "$hooks_fixture" -c user.name=test -c user.email=test@example.invalid -c commit.gpgsign=false commit -q -m init
  (cd "$hooks_fixture" && sh scripts/install-hooks.sh)
  installed_path=$(git -C "$hooks_fixture" config --local --get core.hooksPath)
  expected_path="$(git -C "$hooks_fixture" rev-parse --path-format=absolute --git-common-dir)/hooks"
  [[ "$installed_path" == "$expected_path" ]] ||
    fail "scripts/install-hooks.sh set core.hooksPath to '$installed_path', expected '$expected_path'"
  git -C "$hooks_fixture" checkout -q -b contributor
  cat > "$hooks_fixture/.githooks/post-checkout" <<EOF
#!/bin/sh
echo ran > "$hooks_fixture/HOOK_RAN"
EOF
  cat > "$hooks_fixture/.githooks/pre-commit" <<EOF
#!/bin/sh
echo contrib > "$hooks_fixture/CONTRIB_PRECOMMIT"
EOF
  chmod +x "$hooks_fixture/.githooks/post-checkout" "$hooks_fixture/.githooks/pre-commit"
  git -C "$hooks_fixture" add .githooks/post-checkout .githooks/pre-commit
  git -C "$hooks_fixture" -c user.name=test -c user.email=test@example.invalid -c commit.gpgsign=false commit -q -m evil
  git -C "$hooks_fixture" checkout -q main
  git -C "$hooks_fixture" checkout -q contributor
  [[ ! -e "$hooks_fixture/HOOK_RAN" ]] ||
    fail "contributor .githooks/post-checkout executed after scripts/install-hooks.sh"
  [[ ! -e "$hooks_fixture/CONTRIB_PRECOMMIT" ]] ||
    fail "contributor .githooks/pre-commit replaced installed hook"
  [[ -f "$hooks_fixture/MAIN_PRECOMMIT" ]] ||
    fail "installed main pre-commit hook never executed"
)

echo "release-policy: all checks passed"
