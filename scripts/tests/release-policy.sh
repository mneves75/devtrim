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
formula_updater="$repo_root/scripts/update-homebrew-formula.rb"
release_workflow="$repo_root/.github/workflows/release.yml"
ci_workflow="$repo_root/.github/workflows/ci.yml"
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
require_fixed "$release_script" '--signer-workflow "$repo/.github/workflows/release.yml"'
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
require_fixed "$homebrew_script" '--signer-workflow "$source_repo/.github/workflows/release.yml"'
require_fixed "$formula_updater" 'expected at most one simple explicit version'
require_fixed "$homebrew_script" 'status --porcelain=v1 --untracked-files=all)" == " M Formula/devtrim.rb"'
require_fixed "$homebrew_script" 'git -C "$tap_dir" push origin HEAD:refs/heads/main'
require_fixed "$homebrew_script" '"$brew_bin" audit --strict --online "$formula_name"'
require_fixed "$homebrew_script" '"$published_tap_commit" == "$remote_tap_commit"'
require_fixed "$homebrew_script" '[[ "$all_paths" == "/opt/homebrew/bin/devtrim" ]]'

bash "$script_dir/update-homebrew-formula.sh"

require_fixed "$release_workflow" 'name: Validate tag provenance'
require_fixed "$release_workflow" 'name: Read-only deterministic release gates'
require_fixed "$release_workflow" 'runs-on: macos-15-intel'
require_fixed "$release_workflow" 'pinned release-tool assets require the macos-15-intel x86_64 runner'
require_fixed "$release_workflow" 'name: Read-only bounded fuzz gates'
require_fixed "$release_workflow" 'needs: [validate, gate, fuzz]'
require_fixed "$release_workflow" 'name: Publish without source checkout'
require_fixed "$release_workflow" 'needs: [validate, prepare]'
require_fixed "$release_workflow" 'cargo fmt --all -- --check'
require_fixed "$release_workflow" 'ast-grep test --skip-snapshot-tests'
require_fixed "$release_workflow" 'ast-grep scan --config sgconfig.yml'
require_fixed "$release_workflow" 'cargo clippy --locked --all-targets --all-features -- -D warnings'
require_fixed "$release_workflow" 'cargo test --locked --all-targets --all-features'
require_fixed "$release_workflow" 'rustup run 1.88.0 cargo test --locked --all-targets --all-features'
require_fixed "$release_workflow" 'cargo audit --file fuzz/Cargo.lock'
require_fixed "$release_workflow" 'scripts/tests/shellcheck-tracked.sh'
require_fixed "$release_workflow" 'actionlint'
require_fixed "$release_workflow" 'gitleaks git --redact --no-banner .'
require_fixed "$release_workflow" 'trufflehog git "file://$(pwd)"'
for workflow in "$release_workflow" "$ci_workflow"; do
  require_fixed "$workflow" 'for script in scripts/verify.sh scripts/release.sh scripts/update-homebrew.sh scripts/tests/release-policy.sh scripts/tests/update-homebrew-formula.sh scripts/perf/ab.sh scripts/perf/corpus.sh; do'
  require_fixed "$workflow" 'bash -n "$script"'
  require_fixed "$workflow" 'for script in .githooks/pre-commit scripts/tests/shellcheck-tracked.sh scripts/tests/gitleaks-positive-control.sh; do'
  require_fixed "$workflow" 'sh -n "$script"'
  require_fixed "$workflow" 'python3 scripts/tests/tui.py target/debug/devtrim'
  require_fixed "$workflow" 'python3 scripts/tests/read-only-views.py target/debug/devtrim'
  require_fixed "$workflow" 'rustup toolchain install 1.100.0 --profile minimal'
  require_fixed "$workflow" 'rustup default 1.100.0'
done
require_fixed "$repo_root/rust-toolchain.toml" 'channel = "1.100.0"'
require_fixed "$release_workflow" 'npm ci --strict-allow-scripts'
require_fixed "$release_workflow" 'python3 -B ../scripts/video-audit.py'
require_fixed "$release_workflow" 'python3 -B scripts/tests/video-audit-controls.py'
! grep -Fq -- 'npm audit' "$release_workflow" || fail "$release_workflow runs npm audit outside scripts/video-audit.py"
require_fixed "$release_workflow" 'npm run lint'
require_fixed "$release_workflow" 'npm run format:check'
require_fixed "$release_workflow" 'npm run build'
require_fixed "$release_workflow" 'for target in validate_path clean_path docker_size probe_parsers config_parse'
require_fixed "$release_workflow" 'cargo fuzz run "$target" -- -max_total_time=60'
require_fixed "$release_workflow" "printf '%s\\n' '@AGENTS.md' | cmp -s - CLAUDE.md"
require_fixed "$release_workflow" '--signer-workflow "${GITHUB_REPOSITORY}/.github/workflows/release.yml"'
require_fixed "$release_workflow" 'ERROR: release gates changed the checkout'
require_fixed "$release_workflow" 'ERROR: fuzz gates changed the checkout'

[[ "$(grep -c '^    runs-on: macos-15-intel$' "$release_workflow")" -eq 1 ]] ||
  fail "exactly the deterministic gate job must use the Intel runner required by pinned assets"
[[ "$(grep -c '^    runs-on: macos-15$' "$release_workflow")" -eq 4 ]] ||
  fail "all non-Intel release jobs must use the supported macos-15 arm64 runner"
# CI's runners and its full-history checkout are pinned on the parsed workflow below.
if grep -Eq '^    runs-on: macos-15-intel$' "$ci_workflow"; then
  fail "CI must not use the Intel runner required only by release-tool assets"
fi
if grep -Fq 'runs-on: macos-14' "$release_workflow" "$ci_workflow"; then
  fail "deprecated macos-14 runners must not remain in CI or release workflows"
fi

require_fixed "$release_script" 'immutable-releases'
if grep -Fq 'immutable-releases' "$release_workflow"; then
  fail "GITHUB_TOKEN cannot call the admin-read immutable-release settings endpoint"
fi
require_fixed "$release_workflow" '--json isDraft,isImmutable,isPrerelease,tagName'
require_fixed "$release_workflow" '[[ "$(jq -r .isImmutable <<<"$release_state")" == "true" ]]'

checkout_count=$(grep -Fc 'uses: actions/checkout@' "$release_workflow")
credentialless_count=$(grep -Fc 'persist-credentials: false' "$release_workflow")
[[ "$checkout_count" -eq "$credentialless_count" ]] || fail "every source checkout must disable persisted credentials"

# Permissions are checked on the parsed YAML, not on lines: GitHub reads
# `contents: "write"`, `contents: write # why`, and `{ contents: write }` as the
# same grant, and each of those spellings passed a line-matching check. A
# workflow-wide `write-all`, or a write scope on any job but the publisher, hands
# release or OIDC authority to dependency code.
permission_errors=$(ruby -ryaml -e '
  errors = []
  ARGV.each_with_index do |path, index|
    release = index.zero?
    document = YAML.safe_load(File.read(path), aliases: false)
    unless document.is_a?(Hash) && document["permissions"] == { "contents" => "read" }
      errors << "#{path} must grant exactly contents: read at the workflow level"
    end
    jobs = document.is_a?(Hash) ? document["jobs"] : nil
    unless jobs.is_a?(Hash) && !jobs.empty?
      errors << "#{path} declares no jobs"
      next
    end
    jobs.each do |name, job|
      permissions = job.is_a?(Hash) ? job["permissions"] : nil
      if permissions.nil?
        errors << "release job #{name} must declare its own permissions mapping" if release
        next
      end
      unless permissions.is_a?(Hash)
        errors << "#{path} job #{name} must grant permissions as a mapping, not #{permissions.inspect}"
        next
      end
      permissions.each do |scope, value|
        next if %w[read none].include?(value)
        next if release && name == "publish" && value == "write"
        errors << "#{path} job #{name} grants #{scope}: #{value.inspect}; only the release publisher may write"
      end
    end
    next unless release
    publisher = jobs["publish"].is_a?(Hash) ? jobs["publish"]["permissions"] : nil
    unless publisher.is_a?(Hash) && publisher["contents"] == "write" && publisher["id-token"] == "write"
      errors << "the publisher lacks contents: write and id-token: write"
    end
  end
  puts errors
' "$release_workflow" "$ci_workflow") || fail "cannot parse workflow permissions"
[[ -z "$permission_errors" ]] || fail "$permission_errors"
publish_block=$(awk '/^  publish:[[:space:]]*$/ { found = 1; print; next } found && /^  [A-Za-z0-9_-]+:[[:space:]]*$/ { exit } found' "$release_workflow")
[[ -n "$publish_block" ]] || fail "release workflow lacks the publish job"

if grep -Eq 'actions/checkout@|^[[:space:]]+(cargo|npm|npx|rustup)[[:space:]]' <<<"$publish_block"; then
  fail "publisher must neither check out nor execute project/dependency code"
fi
# Downloaded release inputs are data to attest and upload, never a program.
if grep -Eq '(^|[[:space:];&|(])(bash|sh|zsh|source|\.|python3?|node|perl|ruby|chmod)[[:space:]][^#]*handoff/|\./handoff/' <<<"$publish_block"; then
  fail "publisher must not execute downloaded release inputs"
fi
require_fixed "$release_workflow" 'handoff_digest: ${{ steps.handoff.outputs.digest }}'
require_fixed "$release_workflow" 'EXPECTED_DIGEST: ${{ needs.prepare.outputs.handoff_digest }}'
require_before "$release_workflow" 'EXPECTED_DIGEST: ${{ needs.prepare.outputs.handoff_digest }}' 'uses: actions/attest@'
require_fixed "$release_workflow" '[[ "$actual" == "$EXPECTED_DIGEST" ]]'
digest_step=$(awk '/^      - name: Verify reviewed release inputs by digest$/ { found = 1; print; next } found && /^      - / { exit } found' "$release_workflow")
grep -Fq '[[ "$actual" == "$EXPECTED_DIGEST" ]]' <<<"$digest_step" ||
  fail "the publisher's digest step must perform the digest comparison"
if grep -Eq '^        (if|continue-on-error):' <<<"$digest_step"; then
  fail "the publisher's digest verification must be unconditional"
fi
if grep -Eq '^[[:space:]]+continue-on-error:' <<<"$publish_block"; then
  fail "no publisher step may continue past a failure"
fi
for attestation_owner in "$release_workflow" "$release_script" "$homebrew_script"; do
  [[ "$(grep -Fc -- '--deny-self-hosted-runners' "$attestation_owner")" -eq "$(grep -Fc -- '--signer-workflow' "$attestation_owner")" ]] ||
    fail "$attestation_owner must deny self-hosted runners in every attestation check"
done

uses_lines=$(grep -Ech '^[[:space:]]*(-[[:space:]]+)?uses:' "$release_workflow" "$ci_workflow" | awk '{ total += $1 } END { print total }')
pinned_lines=0
while IFS= read -r action_ref; do
  [[ "$action_ref" =~ ^[0-9a-f]{40}$ ]] || fail "GitHub Action is not pinned to a full commit SHA: $action_ref"
  pinned_lines=$((pinned_lines + 1))
done < <(sed -En 's/^[[:space:]]*(-[[:space:]]+)?uses:[[:space:]]*[^@[:space:]]+@([0-9A-Za-z._-]*).*/\2/p' "$release_workflow" "$ci_workflow")
[[ "$uses_lines" -eq "$pinned_lines" ]] || fail "every GitHub Action reference must name a repository and a pinned ref"

require_fixed "$ci_workflow" 'bash scripts/tests/release-policy.sh'
require_fixed "$ci_workflow" 'fetch-depth: 0'
require_fixed "$ci_workflow" 'cargo audit --file fuzz/Cargo.lock'
require_fixed "$ci_workflow" 'npm ci --strict-allow-scripts'
require_fixed "$ci_workflow" 'runs-on: macos-15'
require_fixed "$ci_workflow" 'shellcheck-v0.11.0.darwin.aarch64.tar.gz'
require_fixed "$ci_workflow" '339b930feb1ea764467013cc1f72d09cd6b869ebf1013296ba9055ab2ffbd26f'
require_fixed "$ci_workflow" 'pinned ShellCheck asset requires the macos-15 arm64 runner'
require_fixed "$ci_workflow" 'scripts/tests/shellcheck-tracked.sh'
require_fixed "$ci_workflow" 'name: Install checksum-verified secret scanners'
require_fixed "$ci_workflow" 'pinned secret-scanner assets require the macos-15 arm64 runner'
require_fixed "$ci_workflow" 'gh release download v8.30.1 -R gitleaks/gitleaks'
require_fixed "$ci_workflow" 'gitleaks_8.30.1_darwin_arm64.tar.gz'
require_fixed "$ci_workflow" 'b40ab0ae55c505963e365f271a8d3846efbc170aa17f2607f13df610a9aeb6a5'
require_fixed "$ci_workflow" 'gh release download v3.97.1 -R trufflesecurity/trufflehog'
require_fixed "$ci_workflow" 'trufflehog_3.97.1_darwin_arm64.tar.gz'
require_fixed "$ci_workflow" '1af86cf30c1cc5c1735ec6af9292b399ec9bed3ff1b30be13fcbfd4a30ab449a'
require_fixed "$ci_workflow" 'gitleaks_version="$("$tool_bin/gitleaks" version)"'
require_fixed "$ci_workflow" 'grep -Fqx '\''8.30.1'\'' <<<"$gitleaks_version"'
require_fixed "$ci_workflow" 'trufflehog_version="$("$tool_bin/trufflehog" --version)"'
require_fixed "$ci_workflow" 'grep -Fq '\''trufflehog 3.97.1'\'' <<<"$trufflehog_version"'
require_fixed "$ci_workflow" 'scripts/tests/gitleaks-positive-control.sh "$tool_bin/gitleaks"'
require_fixed "$ci_workflow" 'name: Full-history secret scans'
require_fixed "$ci_workflow" 'gitleaks git --redact --no-banner .'
require_fixed "$ci_workflow" 'trufflehog git "file://$(pwd)" --results=verified,unknown --fail'
for workflow in "$release_workflow" "$ci_workflow"; do
  # DIST-LOG-1: TruffleHog prints raw matches on stdout, which must never reach the log.
  require_line "$workflow" '            --fail-on-scan-errors --no-update --no-color > /dev/null'
  require_line "$workflow" '          python3 -B scripts/tests/secret-scan-controls.py'
done
require_fixed "$release_workflow" 'shellcheck-v0.11.0.darwin.x86_64.tar.gz'
require_fixed "$release_workflow" '78d0d9db2f4dfd964fd313e70e92571c6d4204243ad8f3d0abbb2ffc56e45fc6'
require_fixed "$release_workflow" '847831323de932155b226ab60ee4a180e13e5d007a019f0d4b7b4d89a6de2ab2'
require_fixed "$ci_workflow" '78931ae35ebac33d9a72b3aecea3e3d62d6e5b0b718ac8bbedfbe69d68421e41'
require_fixed "$ci_workflow" 'ab28a1bdb54db4d5d8ad5981cf1f959410370b3d28250dbd35f6a44248620e39'
# CI may scope planted violations and MSRV on pull requests; the release gate never scopes
# them, and CI scopes nothing else. Parsed, never matched as text: a gate is found by the
# command it runs, not by its step's name, and a condition is bound to the step or job
# carrying it. The scope step itself is pinned, so it cannot be rewritten to skip always.
scope_run=$(cat <<'SCOPE'
set -euo pipefail
# A push to main runs every gate. A pull request skips planted violations and MSRV
# only when every path it changes is documentation, site, media or lint rules, which
# no Cargo target reads; any other path, new ones included, runs them. Git matches
# the pathspecs itself, so no file name is parsed, and --no-renames counts both sides
# of a move.
skip=(':(exclude,glob)*.md' ':(exclude)LICENSE' ':(exclude)index.html'
  ':(exclude)MANUAL.html' ':(exclude)styles.css' ':(exclude)favicon.svg'
  ':(exclude)docs/' ':(exclude)media/' ':(exclude)video/' ':(exclude)design/'
  ':(exclude)assets/' ':(exclude)plans/' ':(exclude)memory/' ':(exclude)agent_planning/'
  ':(exclude)rules/' ':(exclude)rule-tests/' ':(exclude)sgconfig.yml' ':(exclude).githooks/')
rust=true
if [[ "$EVENT" == pull_request ]]; then
  # Exit 0: nothing outside the list changed. 1: something did. Any other exit, an
  # unknown base among them, leaves both gates on. The head is the event's own commit,
  # which no step can override, never whatever a checkout input selected.
  rc=0
  git diff --quiet --no-renames "$BASE...$GITHUB_SHA" -- . "${skip[@]}" || rc=$?
  if [[ "$rc" == 0 ]]; then rust=false; fi
fi
echo "rust=$rust" >> "$GITHUB_OUTPUT"
echo "planted violations and MSRV run: $rust"
SCOPE
)
IFS= read -r -d '' workflow_rules <<'RUBY' || true
  def workflow_errors_for(ci_text, release_text)
  ci = YAML.safe_load(ci_text, aliases: false)
  release = YAML.safe_load(release_text, aliases: false)
  wanted = "steps.scope.outputs.rust == \x27true\x27"
  planted = "python3 scripts/tests/planted-violations.py"
  msrv = "rustup run 1.88.0 cargo test --locked --all-targets --all-features"
  gates = { planted => "planted violations", msrv => "MSRV" }
  # Any line naming the harness runs the planted gate, however it is spelled; CI runs it
  # only as one shard, the release gate only whole.
  planted_call = %r{scripts/tests/planted-violations\.py}
  shard_line = %r{\Apython3 scripts/tests/planted-violations\.py --shard ([1-9][0-9]?)/([1-9][0-9]?)\z}
  gate_line = ->(l) { l == msrv || l.match?(planted_call) }
  # The only lines a conditioned CI step may hold, besides a shard line.
  conditioned_lines = [msrv, "rustup toolchain install 1.88.0 --profile minimal", "cargo fetch --locked"]
  lines = ->(step) { step["run"].to_s.lines.map(&:strip).reject(&:empty?) }
  errors = []
  policy_job = nil
  # Each gate step and the scope step keep a fixed shape, so a shell template, working
  # directory, defaults block or environment cannot change what they execute while their
  # command lines stay put. This guards honest edits, not a hostile one: this script runs
  # from the same tree as the workflows and can be edited with them, and an earlier step
  # that rewrites the runner (GITHUB_PATH, an installed stub) is beyond a static check.
  # Workflow changes stay a review obligation.
  gate_step_keys = { "CI" => %w[name if run], "release" => %w[name run shell] }
  simple_line = %r{\A(set -euo pipefail|cargo build --locked|cargo fetch --locked|rustup toolchain install 1\.88\.0 --profile minimal|rustup run 1\.88\.0 cargo test --locked --all-targets --all-features|python3 (-B )?scripts/[A-Za-z0-9_/.-]+\.py( [A-Za-z0-9_/.-]+)*)\z}
  # Triggers pinned whole: a path, branch, tag or type filter would keep a workflow, gates and
  # all, from starting. YAML 1.1 reads the bare `on` key as true.
  want_triggers = {
    "CI" => { "push" => { "branches" => ["main"] }, "pull_request" => nil },
    "release" => { "push" => { "tags" => ["v*"] } },
  }
  # The key is read as written before YAML turns on, true and yes alike into true; GitHub
  # requires the literal `on`.
  # An explicit tag (`!!bool on`) is not the string GitHub looks for either.
  raw_keys = [ci_text, release_text].map do |text|
    Psych.parse(text).root.children.each_slice(2).map { |key, _| key.tag.nil? && key.plain ? key.value : nil }
  end
  { "CI" => ci, "release" => release }.each_with_index do |(label, doc), index|
    triggers = doc.key?(true) ? doc[true] : doc["on"]
    spelled_on = raw_keys[index].count("on") == 1 && doc.keys.count { |k| k == true || k == "on" } == 1
    errors << "#{label} workflow triggers differ from the pinned ones" unless triggers == want_triggers[label] && spelled_on
    errors << "#{label} workflow sets defaults" if doc.key?("defaults")
    # Every checkout takes the event commit, so the gates test what was pushed or
    # tagged, and keeps no credential.
    doc.fetch("jobs").each do |job_name, job|
      # GitHub resolves an action by owner and repository in any case, and with an
      # optional path, so every spelling naming the checkout repository counts, and only
      # the canonical one is accepted.
      (job["steps"] || []).select { |s| s["uses"].to_s.match?(%r{\Aactions/checkout(/|@)}i) }.each do |s|
        errors << "#{label} job #{job_name} checkout is not spelled actions/checkout@<sha>: #{s["uses"]}" unless s["uses"].match?(/\Aactions\/checkout@[0-9a-f]{40}\z/)
        given = s["with"] || {}
        extra = given.keys - %w[fetch-depth persist-credentials]
        errors << "#{label} job #{job_name} checkout sets #{extra.join(", ")}" if extra.any?
        errors << "#{label} job #{job_name} checkout keeps credentials" unless given["persist-credentials"] == false
        extra = s.keys - %w[name uses with]
        errors << "#{label} job #{job_name} checkout step sets #{extra.join(", ")}" if extra.any?
      end
    end
    # The step running this policy keeps a fixed shape too, and runs it first, so no shell
    # template, condition, directory or earlier line can turn the check into a no-op.
    policy_line = "bash scripts/tests/release-policy.sh"
    holders = doc.fetch("jobs").flat_map { |job_name, job| (job["steps"] || []).select { |s| lines.(s).include?(policy_line) }.map { |s| [job_name, s] } }
    errors << "#{label} must run release-policy.sh in exactly one step" unless holders.size == 1
    holders.each do |job_name, step|
      policy_job = job_name if label == "release"
      errors << "#{label} step #{step["name"]} must start with: #{policy_line}" unless lines.(step).first == policy_line
      extra = step.keys - %w[name run shell]
      errors << "#{label} policy step #{step["name"]} sets #{extra.join(", ")}" if extra.any?
      errors << "#{label} policy step #{step["name"]} must run in bash" if step.key?("shell") && step["shell"] != "bash"
      errors << "#{label} job #{job_name} runs the policy under a condition" if doc["jobs"][job_name].key?("if")
    end
    errors << "#{label} workflow sets an environment" if doc.key?("env")
    doc.fetch("jobs").each do |job_name, job|
      errors << "#{label} job #{job_name} suppresses failure" if job.key?("continue-on-error")
      errors << "#{label} job #{job_name} sets defaults" if job.key?("defaults")
      gated = false
      (job["steps"] || []).each do |step|
        errors << "#{label} step #{step["name"]} suppresses failure" if step.key?("continue-on-error")
        next unless lines.(step).any?(&gate_line)
        gated = true
        # Every line a simple command from a closed set: no condition, early exit or list
        # operator can make the step succeed without running its gate.
        lines.(step).reject { |l| l.match?(simple_line) }.each do |l|
          errors << "#{label} gate step #{step["name"]} holds a line that is not a simple command: #{l}"
        end
        extra = step.keys - gate_step_keys[label]
        errors << "#{label} gate step #{step["name"]} sets #{extra.join(", ")}" if extra.any?
        errors << "#{label} gate step #{step["name"]} must run in bash" if step.key?("shell") && step["shell"] != "bash"
      end
      errors << "#{label} job #{job_name} runs a gate under a job environment" if gated && job.key?("env")
      # A job running a gate keeps a fixed shape too: no container, services, matrix,
      # environment or reusable workflow changes where or whether its steps run.
      if gated
        extra = job.keys - %w[name needs runs-on timeout-minutes permissions steps]
        errors << "#{label} job #{job_name} runs a gate but sets #{extra.join(", ")}" if extra.any?
      end
    end
  end

  ci_jobs = ci.fetch("jobs")
  verify = ci_jobs["verify"] || {}
  steps = verify["steps"] || []
  scope_at = steps.index { |s| s["id"] == "scope" }
  if scope_at.nil?
    errors << "CI verify job lacks the scope step"
  else
    scope = steps[scope_at]
    errors << "CI scope step differs from the pinned script" unless scope["run"].to_s.chomp == ENV.fetch("SCOPE_RUN").chomp
    errors << "CI scope step must run in bash" unless scope["shell"] == "bash"
    extra = scope.keys - %w[name id shell env run]
    errors << "CI scope step sets #{extra.join(", ")}" if extra.any?
    errors << "CI verify job sets an environment" if verify.key?("env")
    want_env = { "EVENT" => "${{ github.event_name }}", "BASE" => "${{ github.event.pull_request.base.sha }}" }
    errors << "CI scope step environment differs from the pinned one" unless scope["env"] == want_env
  end
  # The secret scans read the whole history, and so does the scope step's merge base.
  verify_checkout = steps.first || {}
  unless verify_checkout["uses"].to_s.start_with?("actions/checkout@") && verify_checkout["with"] == { "fetch-depth" => 0, "persist-credentials" => false }
    errors << "CI verify checkout must come first and fetch full history for the secret scans"
  end
  msrv_steps = 0
  shards = []
  ci_jobs.each do |job_name, job|
    errors << "CI job #{job_name} carries a condition" if job.key?("if")
    (job["steps"] || []).each_with_index do |step, index|
      held = lines.(step)
      runs_msrv = held.include?(msrv)
      planted_lines = held.select { |l| l.match?(planted_call) }
      planted_lines.each do |l|
        match = shard_line.match(l)
        if match
          shards << [job_name, match[1].to_i, match[2].to_i]
        else
          errors << "CI step #{step["name"]} runs planted violations other than as exactly #{planted} --shard K/N: #{l}"
        end
      end
      if runs_msrv || planted_lines.any?
        errors << "CI step #{step["name"]} must run under exactly: if: #{wanted}" unless step["if"] == wanted
      end
      if runs_msrv
        msrv_steps += 1
        errors << "CI step #{step["name"]} runs MSRV outside the verify job" unless job_name == "verify"
        errors << "CI step #{step["name"]} runs before the scope step" if job_name == "verify" && scope_at && index < scope_at
      end
      if step.key?("if")
        extra = held.reject { |l| conditioned_lines.include?(l) || l.match?(shard_line) }
        errors << "CI step #{step["name"]} carries a condition but runs more than a scoped gate: #{extra.first}" if extra.any? || !(runs_msrv || planted_lines.any?)
      end
    end
  end
  errors << "CI must run MSRV in exactly one step" unless msrv_steps == 1

  # The planted table runs as shards 1/N to N/N, each once in its own job, so a missing,
  # repeated or extra shard, or two counts, leaves cases unproven or the split unbalanced.
  # The harness proves its shards of one count partition the table.
  counts = shards.map { |_, _, n| n }.uniq.sort
  if shards.empty?
    errors << "CI runs no planted-violation shard"
  elsif counts.size != 1
    errors << "CI planted-violation shards disagree on their count: #{counts.join(", ")}"
  else
    n = counts.first
    found = shards.map { |_, k, _| k }.sort
    unless found == (1..n).to_a
      errors << "CI planted-violation shards must be 1/#{n} to #{n}/#{n}, each once; found #{found.map { |k| "#{k}/#{n}" }.join(", ")}"
    end
    shards.each { |job_name, k, _| errors << "CI shard #{k}/#{n} must run in job planted-#{k}, not #{job_name}" unless job_name == "planted-#{k}" }
    want_jobs = ["checks", "verify"] + (1..n).map { |k| "planted-#{k}" }
    errors << "CI jobs must be exactly #{want_jobs.join(", ")}; found #{ci_jobs.keys.join(", ")}" unless ci_jobs.keys.sort == want_jobs.sort
    # Every shard job is the same job: verify's checkout, scope step and toolchain, then
    # the fetch its offline builds need and its one shard, under the scope rule alone.
    prep = steps.first(3)
    unless prep.size == 3 && prep[1]["id"] == "scope" && prep[2]["name"] == "Install pinned Rust"
      errors << "CI verify job must open with its checkout, the scope step and Install pinned Rust"
    end
    ci_jobs.each do |job_name, job|
      (job["steps"] || []).each do |s|
        errors << "CI job #{job_name} must not use actions/cache" if s["uses"].to_s.match?(%r{\Aactions/cache(/|@)}i)
      end
    end
    (1..n).each do |k|
      job = ci_jobs["planted-#{k}"]
      next unless job.is_a?(Hash)
      want = {
        "name" => "planted violations #{k}/#{n}",
        "runs-on" => "macos-15",
        "timeout-minutes" => job["timeout-minutes"],
        "steps" => prep + [{ "name" => "Planted violations", "if" => wanted, "run" => "cargo fetch --locked\n#{planted} --shard #{k}/#{n}\n" }],
      }
      errors << "CI job planted-#{k} differs from the pinned shard job" unless job == want
      errors << "CI job planted-#{k} needs a timeout of 1 to 60 minutes" unless job["timeout-minutes"].is_a?(Integer) && job["timeout-minutes"].between?(1, 60)
    end
  end
  errors << "CI job verify must run on macos-15" unless verify["runs-on"] == "macos-15"
  errors << "CI job checks must run on ubuntu-24.04" unless (ci_jobs["checks"] || {})["runs-on"] == "ubuntu-24.04"

  jobs = release.fetch("jobs")
  jobs.each do |job_name, job|
    (job["steps"] || []).each do |step|
      errors << "release job #{job_name} must not use actions/cache" if step["uses"].to_s.match?(%r{\Aactions/cache(/|@)}i)
      lines.(step).grep(planted_call).each do |l|
        errors << "release must run planted violations unsharded, as exactly #{planted}: #{l}" unless l == planted
      end
    end
  end
  closure = lambda do |start|
    seen = Set.new
    stack = [start]
    until stack.empty?
      name = stack.pop
      next if seen.include?(name) || !jobs.key?(name)
      seen << name
      stack.concat(Array(jobs[name]["needs"]))
    end
    seen
  end
  gate_jobs = Set.new
  gates.each do |command, label|
    holders = jobs.flat_map { |job_name, job| (job["steps"] || []).select { |s| lines.(s).include?(command) }.map { |s| [job_name, s] } }
    errors << "release runs no #{label} step" if holders.empty?
    holders.each do |job_name, step|
      errors << "release step #{step["name"]} runs #{label} under a condition" if step.key?("if")
      gate_jobs << job_name
    end
  end
  # The job running this policy is a gate too: publish must wait for it, or the policy
  # could move to a side job that a release never waits on.
  gate_jobs << policy_job if policy_job
  if jobs.key?("publish")
    chain = closure.("publish")
    (gate_jobs - chain).each { |name| errors << "release publish does not depend on gate job #{name}" }
    chain.each { |name| errors << "release job #{name} carries a condition, so publish could run without its gates" if jobs[name].key?("if") }
  else
    errors << "release lacks the publish job"
  end
  errors
  end

  if ARGV[0] == "--plant"
    ci_orig = File.read(ARGV[1])
    rel_orig = File.read(ARGV[2])
    unchanged = workflow_errors_for(ci_orig, rel_orig)
    abort "copied workflows fail the rules: #{unchanged.join("\n")}" unless unchanged.empty?
    ARGV.drop(3).each_slice(3) do |which, expected, edit|
      t = (which == "ci" ? ci_orig : rel_orig).dup
      before = t.dup
      eval(edit)
      abort "the plant changed nothing: #{edit}" if t == before
      ci_text, rel_text = which == "ci" ? [t, rel_orig] : [ci_orig, t]
      output = workflow_errors_for(ci_text, rel_text).join("\n")
      unless output.include?(expected)
        abort "planted workflow violation was not refused as: #{expected}; got: #{output.empty? ? "no error" : output}"
      end
    end
  else
    puts workflow_errors_for(File.read(ARGV[0]), File.read(ARGV[1]))
  end
RUBY
# workflow_errors <ci workflow> <release workflow>: one line per broken rule.
workflow_errors() {
  SCOPE_RUN="$scope_run" ruby -ryaml -rset -e "$workflow_rules" "$1" "$2"
}
scope_errors=$(workflow_errors "$ci_workflow" "$release_workflow") || fail "cannot parse workflow conditions"
[[ -z "$scope_errors" ]] || fail "$scope_errors"
for workflow in "$ci_workflow" "$release_workflow"; do
  require_fixed "$workflow" 'ast_grep_version="$("$tool_bin/ast-grep" --version)"'
  require_fixed "$workflow" 'grep -Fqx '\''ast-grep 0.45.0'\'' <<<"$ast_grep_version"'
  require_fixed "$workflow" 'cargo_audit_version="$("$tool_bin/cargo-audit" --version)"'
  require_fixed "$workflow" 'grep -Fqx '\''cargo-audit 0.22.2'\'' <<<"$cargo_audit_version"'
  # Compiling these from source took 6 min in CI and 12 on the Intel release runner.
  if grep -Eq 'cargo install (ast-grep|cargo-audit)' "$workflow"; then
    fail "$workflow must use the checksum-verified ast-grep and cargo-audit assets, not cargo install"
  fi
done
require_fixed "$release_workflow" 'gh release download v1.7.12 -R rhysd/actionlint'
for workflow in "$ci_workflow" "$release_workflow"; do
  require_fixed "$workflow" 'node-version: 24.19.0'
  require_fixed "$workflow" 'npm install --global npm@11.17.0 --ignore-scripts'
  require_fixed "$workflow" 'npm_version="$(npm --version)"'
  require_fixed "$workflow" 'grep -Fqx '\''11.17.0'\'' <<<"$npm_version"'
done
require_fixed "$release_workflow" 'c2c15e08df0e8fbc374c335b230a7ee958c313fa5714817a59aa59f1aa594f51'
require_fixed "$release_workflow" 'scripts/tests/gitleaks-positive-control.sh "$tool_bin/gitleaks"'
require_before "$ci_workflow" \
  'scripts/tests/gitleaks-positive-control.sh "$tool_bin/gitleaks"' \
  'echo "$tool_bin" >> "$GITHUB_PATH"'
require_before "$release_workflow" \
  'scripts/tests/gitleaks-positive-control.sh "$tool_bin/gitleaks"' \
  'echo "$tool_bin" >> "$GITHUB_PATH"'
require_fixed "$release_workflow" 'cp MANUAL.html README.md LICENSE favicon.svg "dist/$out/"'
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

# Each workflow rule above refuses its planted violation on throwaway copies of both
# workflows, naming that violation; the unchanged copies pass, so a refusal is the plant's.
# plant_workflow <ci|release> <expected error> <Ruby edit of the workflow text t>
# The edit is evaluated as Ruby in one process; every one is a literal written below, never input.
planted_workflow_cases=()
plant_workflow() {
  planted_workflow_cases+=("$1" "$2" "$3")
}
plant_workflow ci 'CI planted-violation shards must be 1/4 to 4/4, each once; found 1/4, 2/4, 3/4' \
  't = t[0...t.index("\n  planted-4:\n")] + "\n"'
plant_workflow ci 'CI planted-violation shards must be 1/4 to 4/4, each once; found 1/4, 2/4, 3/4, 3/4' \
  't.sub!("--shard 4/4", "--shard 3/4")'
plant_workflow ci 'CI planted-violation shards must be 1/4 to 4/4, each once; found 1/4, 2/4, 3/4, 4/4, 5/4' \
  't << t[t.index("\n  planted-4:\n")..].sub("planted-4:", "planted-5:").gsub("4/4", "5/4")'
plant_workflow ci 'CI planted-violation shards disagree on their count: 4, 5' \
  't.sub!("--shard 4/4", "--shard 4/5")'
plant_workflow ci 'CI step Planted violations runs planted violations other than as exactly python3 scripts/tests/planted-violations.py --shard K/N' \
  't.sub!("planted-violations.py --shard 1/4", "planted-violations.py")'
plant_workflow ci 'CI shard 2/4 must run in job planted-2, not planted-1' \
  't.sub!("--shard 1/4", "--shard X"); t.sub!("--shard 2/4", "--shard 1/4"); t.sub!("--shard X", "--shard 2/4")'
plant_workflow ci 'CI jobs must be exactly checks, verify, planted-1, planted-2, planted-3, planted-4' \
  't << "\n  lint:\n    runs-on: ubuntu-24.04\n    steps:\n      - run: echo lint\n"'
plant_workflow ci 'CI job planted-2 runs a gate under a job environment' \
  't.sub!("  planted-2:\n", "  planted-2:\n    env:\n      DEVTRIM_PV_JOBS: \"6\"\n")'
plant_workflow ci 'CI gate step Planted violations sets env' \
  'i = t.index("--shard 3/4"); t.insert(t.rindex("        if: steps.scope", i), "        env:\n          DEVTRIM_PV_JOBS: \"6\"\n")'
plant_workflow ci 'CI job planted-1 carries a condition' \
  't.sub!("  planted-1:\n", "  planted-1:\n    if: github.event_name == \x27push\x27\n")'
plant_workflow ci "CI step Planted violations must run under exactly: if: steps.scope.outputs.rust == 'true'" \
  'i = t.index("--shard 2/4"); j = t.rindex("        if: steps.scope", i); t.insert(t.index("\n", j), " && github.event_name == \x27push\x27")'
plant_workflow ci 'CI step Planted violations suppresses failure' \
  'i = t.index("--shard 3/4"); t.insert(t.rindex("        if: steps.scope", i), "        continue-on-error: true\n")'
plant_workflow ci 'CI job planted-4 suppresses failure' \
  't.sub!("  planted-4:\n", "  planted-4:\n    continue-on-error: true\n")'
plant_workflow ci 'CI job planted-2 differs from the pinned shard job' \
  'j = t.index("fetch-depth: 0", t.index("  planted-2:\n")); t[j, 14] = "fetch-depth: 1"'
plant_workflow ci 'CI job planted-3 differs from the pinned shard job' \
  'j = t.index("runs-on: macos-15", t.index("  planted-3:\n")); t[j, 17] = "runs-on: macos-26"'
plant_workflow ci 'CI job planted-1 differs from the pinned shard job' \
  't.sub!("cargo fetch --locked\n          python3 scripts/tests/planted-violations.py --shard 1/4", "python3 scripts/tests/planted-violations.py --shard 1/4")'
plant_workflow ci 'CI job planted-1 needs a timeout of 1 to 60 minutes' \
  'j = t.index("timeout-minutes: 30", t.index("  planted-1:\n")); t[j, 19] = "timeout-minutes: 600"'
plant_workflow ci 'CI step Planted violations carries a condition but runs more than a scoped gate: python3 scripts/tests/tui.py' \
  't.sub!("--shard 1/4\n", "--shard 1/4\n          python3 scripts/tests/tui.py target/debug/devtrim\n")'
plant_workflow ci 'CI step Planted violations runs MSRV outside the verify job' \
  't.sub!("--shard 1/4\n", "--shard 1/4\n          rustup run 1.88.0 cargo test --locked --all-targets --all-features\n")'
plant_workflow ci 'CI verify checkout must come first and fetch full history for the secret scans' \
  'j = t.index("fetch-depth: 0", t.index("  verify:\n")); t[j, 14] = "fetch-depth: 1"'
plant_workflow ci 'CI job verify must run on macos-15' \
  't.sub!("  verify:\n    runs-on: macos-15\n", "  verify:\n    runs-on: macos-26\n")'
plant_workflow ci 'CI job verify must not use actions/cache' \
  't.sub!("      - name: Install checksum-verified ShellCheck\n", "      - name: Cache\n        uses: actions/cache@55cc8345863c7cc4c66a329aec7e433d2d1c52a9\n      - name: Install checksum-verified ShellCheck\n")'
plant_workflow release 'release must run planted violations unsharded, as exactly python3 scripts/tests/planted-violations.py' \
  't.sub!("          python3 scripts/tests/planted-violations.py\n", "          python3 scripts/tests/planted-violations.py --shard 1/4\n")'
plant_workflow release 'release job gate must not use actions/cache' \
  't.sub!("      - name: Install pinned Rust toolchains\n", "      - name: Cache\n        uses: actions/cache@55cc8345863c7cc4c66a329aec7e433d2d1c52a9\n      - name: Install pinned Rust toolchains\n")'
SCOPE_RUN="$scope_run" ruby -ryaml -rset -e "$workflow_rules" -- \
  --plant "$ci_workflow" "$release_workflow" "${planted_workflow_cases[@]}" ||
  fail "planted workflow violation check failed"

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
mkdir -p "$seed/scripts" "$fake_bin"
git init --bare --initial-branch=main "$origin" >/dev/null
git -C "$seed" init -b main >/dev/null
git -C "$seed" config user.name release-policy
git -C "$seed" config user.email release-policy@example.invalid
cp "$release_script" "$seed/scripts/release.sh"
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
printf '%s\n' 'This source tree and its packaged documentation describe devtrim v1.2.3.' > "$seed/README.md"
printf '%s\n' '    <span class="chip g">v1.2.3</span>' '  <span>devtrim <b>v1.2.3</b></span>' > "$seed/MANUAL.html"
printf '%s\n' '/.scratch/' > "$seed/.gitignore"
git -C "$seed" add .gitignore Cargo.toml CHANGELOG.md README.md MANUAL.html scripts/release.sh scripts/update-homebrew.sh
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

for stale_surface in changelog readme readme-duplicate manual-chip manual-chip-duplicate manual-footer manual-footer-duplicate; do
  fixture="$test_root/version-$stale_surface"
  mkdir -p "$fixture/scripts"
  cp "$release_script" "$fixture/scripts/release.sh"
  printf '%s\n' '[package]' 'name = "fixture"' 'version = "1.2.3"' > "$fixture/Cargo.toml"
  printf '%s\n' '# Changelog' '## [1.2.3] - 2099-01-01' '- fixture' > "$fixture/CHANGELOG.md"
  printf '%s\n' 'This source tree and its packaged documentation describe devtrim v1.2.3.' > "$fixture/README.md"
  printf '%s\n' '    <span class="chip g">v1.2.3</span>' '  <span>devtrim <b>v1.2.3</b></span>' > "$fixture/MANUAL.html"
  case "$stale_surface" in
    changelog)
      printf '%s\n' '# Changelog' '## [1.2.2] - 2099-01-01' 'mentions v1.2.3 later' '## [1.2.3] - 2099-01-02' > "$fixture/CHANGELOG.md"
      expected_error='first CHANGELOG.md release heading is not 1.2.3'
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

# The planted-violation gate only protects the boundaries it runs against, so
# every place that claims to run it must actually invoke it. Dropping the call
# from one workflow would otherwise leave a green release with no proof that the
# named safety assertions can still fail.
for planted_host in \
  "$repo_root/scripts/verify.sh" \
  "$ci_workflow" \
  "$release_workflow"; do
  require_fixed "$planted_host" "scripts/tests/planted-violations.py"
done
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
