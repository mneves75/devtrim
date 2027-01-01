# Structure rules for the three workflows, checked on the parsed YAML: GitHub reads
# `contents: "write"` and `{ contents: write }` as the same grant, so matching lines would not do.
#
#   ruby scripts/tests/workflow-policy.rb           check the tracked workflows
#   ruby scripts/tests/workflow-policy.rb --plant   and prove each rule refuses its violation
#
# This guards honest edits, not a hostile one: it runs from the same tree as the workflows and
# can be edited with them. Workflow changes stay a review obligation.
require "set"
require "yaml"

ROOT = File.expand_path("../..", __dir__)
WORKFLOWS = %w[ci gates release].freeze
READ_ONLY = { "contents" => "read" }.freeze
GATES = "./.github/workflows/gates.yml".freeze
PLANTED = "python3 scripts/tests/planted-violations.py".freeze
SCOPED = "steps.scope.outputs.rust == 'true'".freeze
HARNESS = File.read(File.join(ROOT, "scripts/tests/planted-violations.py")).freeze
CASES = HARNESS.scan(/^    Case\($/).size
SECONDS_PER_CASE, BASELINE_SECONDS = %w[SECONDS_PER_CASE BASELINE_SECONDS].map { |name| Integer(HARNESS[/^#{name} = (\d+)$/, 1]) }

# ci.yml holds nothing but this: any filter, condition or second job would let a commit past.
CI = {
  "name" => "CI",
  "on" => { "push" => { "branches" => ["main"] }, "pull_request" => nil },
  "permissions" => READ_ONLY,
  "concurrency" => { "group" => "${{ github.workflow }}-${{ github.ref }}", "cancel-in-progress" => true },
  "jobs" => { "gates" => { "uses" => GATES } },
}.freeze

# Every command line of each job, in order, one list per step. Another line, even one that only
# prints, can turn the next into text, undo a failure or swap a pinned tool, and what a step
# exports reaches only the next one, so any difference is refused.
COMMANDS = {
  "portable" => [
    ["rustup toolchain install"],
    ["scripts/ci/install-tools.sh \"$RUNNER_TEMP/tools\" >> \"$GITHUB_PATH\""],
    ["bash scripts/tests/release-policy.sh", "scripts/tests/shell-syntax.sh", "scripts/tests/shellcheck-tracked.sh", "actionlint"],
    ["cargo fmt --all -- --check"],
    ["ast-grep test --skip-snapshot-tests", "ast-grep scan --config sgconfig.yml"],
    ["cargo audit", "cargo audit --file fuzz/Cargo.lock"],
    ["python3 -B scripts/tests/pageload-controls-validation.py", "python3 -B scripts/tests/verify-live-controls.py",
     "python3 -B scripts/site/csp.py --check index.html MANUAL.html", "python3 -B scripts/tests/csp-controls.py",
     "python3 -B scripts/tests/pageload-controls.py google-chrome", "python3 -B scripts/tests/site-controls.py google-chrome",
     "python3 -B scripts/perf/site.py google-chrome",
     "python3 -B scripts/tests/video-audit-controls.py",
     "python3 -B video/film/scripts/facts.py --check video/film/facts.json https://mneves75.github.io/devtrim/ index.html MANUAL.html",
     "python3 -B video/film/scripts/check_facts.py video/film/facts.json video/film/copy.json video/src"],
    ["npm_version=\"$(npm --version)\"", "grep -Fqx '11.21.3' <<<\"$npm_version\"",
     "strict_allow_scripts=\"$(npm config get strict-allow-scripts)\"", "grep -Fqx 'true' <<<\"$strict_allow_scripts\"",
     "npm ci --strict-allow-scripts", "python3 -B ../scripts/video-audit.py",
     "npm run lint", "npm run format:check", "npm run build"],
    # TruffleHog prints raw matches on stdout, which must never reach the log.
    ["gitleaks git --redact --no-banner .",
     "trufflehog git \"file://$(pwd)\" --results=verified,unknown --fail --fail-on-scan-errors --no-update --no-color > /dev/null",
     "python3 -B scripts/tests/secret-scan-controls.py"],
    ["scripts/ci/clean-checkout.sh"],
  ],
  "verify" => [
    ["rustup toolchain install"],
    ["cargo clippy --locked --all-targets --all-features -- -D warnings"],
    ["cargo test --locked --all-targets --all-features"],
    ["python3 -B scripts/tests/audit-incidents.py", "python3 -B scripts/tests/audit-incidents-controls.py"],
    ["cargo build --locked", "python3 scripts/tests/tui.py target/debug/devtrim", "python3 scripts/tests/read-only-views.py target/debug/devtrim"],
    ["scripts/ci/clean-checkout.sh"],
  ],
  "msrv" => [
    ["scripts/ci/scope.sh >> \"$GITHUB_OUTPUT\""],
    ["rustup toolchain install 1.88.0 --profile minimal", "rustup run 1.88.0 cargo test --locked --all-targets --all-features"],
    ["scripts/ci/clean-checkout.sh"],
  ],
  "arm64" => [
    ["rustup toolchain install"],
    ["cargo build --release --locked --target aarch64-apple-darwin",
     "binary_type=\"$(file target/aarch64-apple-darwin/release/devtrim)\"", "grep -q 'arm64' <<<\"$binary_type\"",
     "target/aarch64-apple-darwin/release/devtrim --version"],
    ["bash scripts/ci/blood.sh"],
    ["scripts/ci/clean-checkout.sh"],
  ],
  "minimum" => [
    ["bash scripts/ci/blood.sh --verify-minimum"],
    ["scripts/ci/clean-checkout.sh"],
  ],
  "planted" => [
    ["scripts/ci/scope.sh >> \"$GITHUB_OUTPUT\""],
    ["rustup toolchain install", "cargo fetch --locked", "#{PLANTED} --shard ${{ matrix.shard }}/N"],
  ],
}.freeze
RUNNERS = { "portable" => "ubuntu-24.04", "verify" => "macos-15", "msrv" => "macos-15",
            "arm64" => "macos-26", "minimum" => "macos-15", "planted" => "macos-15" }.freeze
# The only steps that may carry a condition, by job, and all they may run.
CONDITIONAL = {
  "msrv" => ["rustup toolchain install 1.88.0 --profile minimal", "rustup run 1.88.0 cargo test --locked --all-targets --all-features"],
  "planted" => ["rustup toolchain install", "cargo fetch --locked", "#{PLANTED} --shard ${{ matrix.shard }}/N"],
}.freeze
SCOPE_STEP = {
  "name" => "Scope the slow Rust gates", "id" => "scope",
  "env" => { "EVENT" => "${{ github.event_name }}", "BASE" => "${{ github.event.pull_request.base.sha }}" },
  "run" => "scripts/ci/scope.sh >> \"$GITHUB_OUTPUT\"",
}.freeze
TOOLS_STEP = {
  "name" => "Install checksum-verified tools", "env" => { "GH_TOKEN" => "${{ github.token }}" },
  "run" => "scripts/ci/install-tools.sh \"$RUNNER_TEMP/tools\" >> \"$GITHUB_PATH\"",
}.freeze
BLOOD_STEP = {
  "name" => "Build and test the pinned Blood workspace on Apple Silicon",
  "env" => { "DEVTRIM_RUNNER_ENVIRONMENT" => "${{ runner.environment }}" },
  "run" => "bash scripts/ci/blood.sh",
}.freeze
PREVIEW_UPLOAD = {
  "name" => "Save the separate Blood preview for testing", "id" => "preview",
  "uses" => "actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9",
  "with" => { "name" => "devtrim-blood-macos-arm64-test-${{ github.run_attempt }}",
              "path" => "target/blood/preview/", "if-no-files-found" => "error", "retention-days" => 5 },
}.freeze
PREVIEW_DOWNLOAD = {
  "name" => "Download the tested Blood preview",
  "uses" => "actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333",
  "with" => { "artifact-ids" => "${{ needs.arm64.outputs.preview_id }}", "digest-mismatch" => "error",
              "merge-multiple" => true, "path" => "${{ runner.temp }}/blood-preview" },
}.freeze

# The release steps that may carry a condition, and which: a retry skips what is already published.
RELEASE_CONDITIONS = [
  ["Install pinned Rust", true, "validate"], ["Build beta artifact", true, "validate"], ["Package beta artifact", true, "validate"],
  ["Attest beta artifact", true, "state"], ["Publish beta prerelease", true, "state"],
  ["Select verified beta artifact", false, "state"], ["Publish production release", false, "state"],
].map do |name, beta, source|
  exists = source == "validate" ? "needs.validate.outputs" : "steps.state.outputs"
  [name, "needs.validate.outputs.is_beta == '#{beta}' && #{exists}.release_exists == 'false'"]
end.freeze
# What the fuzz job runs after its checkout, word for word: every target for a minute.
FUZZ_TARGETS = Dir.glob(File.join(ROOT, "fuzz/fuzz_targets/*.rs")).map { |path| File.basename(path, ".rs") }.sort.freeze
FUZZ_STEPS = [
  { "name" => "Install the current nightly and cargo-fuzz", "run" => <<~RUN },
    rustup toolchain install nightly --profile minimal --component rust-src
    cargo install cargo-fuzz --locked --version 0.13.2
  RUN
  { "name" => "Fuzz every target for 60 seconds", "shell" => "bash", "run" => <<~RUN },
    set -euo pipefail
    targets='#{FUZZ_TARGETS.join(" ")}'
    cargo fuzz build
    tr ' ' '\\n' <<<"$targets" | xargs -P 3 -I '{}' cargo fuzz run '{}' -- -max_total_time=60
  RUN
  { "name" => "Fuzz gates leave the checkout clean", "run" => "scripts/ci/clean-checkout.sh" },
].freeze

# The command lines a step runs: comments dropped, a trailing backslash joined.
def lines(step)
  step["run"].to_s.gsub(/\\\n\s*/, "").lines.map(&:strip).reject { |line| line.empty? || line.start_with?("#") }
end

def load(text)
  document = YAML.safe_load(text, aliases: false)
  # YAML 1.1 reads the bare `on` key as true; GitHub requires it spelled `on`.
  spelled = Psych.parse(text).root.children.each_slice(2).count { |key, _| key.plain && key.tag.nil? && key.value == "on" }
  document["on"] = document.delete(true) if document.key?(true) && spelled == 1
  document
end

# Rules every workflow follows.
def common_errors(name, document)
  errors = []
  errors << "#{name} must grant exactly contents: read at the workflow level" unless document["permissions"] == READ_ONLY
  (document.keys & %w[env defaults]).each { |key| errors << "#{name} sets #{key}" }
  document.fetch("jobs").each do |job_name, job|
    errors << "#{name} job #{job_name} suppresses failure" if job.key?("continue-on-error")
    errors << "#{name} job #{job_name} carries a condition" if job.key?("if")
    (job.keys & %w[defaults container services]).each { |key| errors << "#{name} job #{job_name} sets #{key}" }
    writer = name == "release" && job_name == "publish"
    (job["permissions"] || {}).each do |scope, value|
      errors << "#{name} job #{job_name} grants #{scope}: #{value}" unless %w[read none].include?(value) || writer
    end
    (job["steps"] || []).each do |step|
      label = "#{name} job #{job_name} step #{step["name"]}"
      errors << "#{label} suppresses failure" if step.key?("continue-on-error")
      # Bash ends a comment at the newline whatever precedes it; `lines` would join the next line to it.
      errors << "#{label} continues a comment" if step["run"].to_s.match?(/^\s*#.*\\$/)
      uses = step["uses"].to_s
      next if uses.empty?
      errors << "#{label} is not pinned to a full commit SHA" unless uses.match?(%r{\A[\w.-]+/[\w.-]+@[0-9a-f]{40}\z})
      # A restored cache is input no gate reviewed.
      errors << "#{label} uses actions/cache" if uses.match?(%r{\Aactions/cache[/@]}i)
      errors << "#{label} restores a package cache" if step["with"].to_h.keys.any? { |key| key.to_s.match?(/cache/i) }
      errors << "#{label} must pin an exact Node.js" if uses.match?(%r{\Aactions/setup-node[/@]}i) && !step.dig("with", "node-version").to_s.match?(/\A\d+\.\d+\.\d+\z/)
      next unless uses.match?(%r{\Aactions/checkout[/@]}i)
      (step.keys - %w[name uses with]).each { |key| errors << "#{label} sets #{key}" }
      with = step["with"] || {}
      errors << "#{label} keeps credentials" unless with["persist-credentials"] == false
      # Every checkout takes the event commit, so the gates test what was pushed or tagged.
      extra = with.keys - %w[fetch-depth persist-credentials]
      errors << "#{label} sets #{extra.join(", ")}" if extra.any?
    end
  end
  errors
end

def gates_errors(gates)
  errors = []
  errors << "gates must be callable only, without inputs" unless gates.key?("on") && gates["on"] == { "workflow_call" => nil }
  jobs = gates.fetch("jobs")
  return errors << "gates jobs must be exactly #{RUNNERS.keys.join(", ")}; found #{jobs.keys.join(", ")}" unless jobs.keys == RUNNERS.keys

  shards = jobs["planted"].dig("strategy", "matrix", "shard") || []
  errors << "arm64 must export the tested preview ID" unless
    jobs["arm64"]["outputs"] == { "preview_id" => "${{ steps.preview.outputs.artifact-id }}" } &&
    jobs["arm64"]["steps"].last == PREVIEW_UPLOAD
  errors << "minimum OS must download this build's preview by ID" unless
    jobs["minimum"]["needs"] == "arm64" && jobs["minimum"]["steps"].size == 4 &&
    jobs["minimum"]["steps"][1] == PREVIEW_DOWNLOAD
  jobs.each do |job_name, job|
    label = "gates job #{job_name}"
    allowed = %w[name runs-on timeout-minutes steps] + (job_name == "planted" ? ["strategy"] : [])
    allowed << "outputs" if job_name == "arm64"
    allowed << "needs" if job_name == "minimum"
    extra = job.keys - allowed
    errors << "#{label} sets #{extra.join(", ")}" if extra.any?
    errors << "#{label} must run on #{RUNNERS[job_name]}" unless job["runs-on"] == RUNNERS[job_name]
    steps = job["steps"] || []
    # The secret scans, the incident ledger and the scope step's merge base read the whole history.
    unless steps.dig(0, "with") == { "fetch-depth" => 0, "persist-credentials" => false } && steps[0]["uses"].start_with?("actions/checkout@")
      errors << "#{label} must start with a full-history checkout"
    end
    if CONDITIONAL.key?(job_name)
      errors << "#{label} must scope the slow gates second, exactly as pinned" unless steps[1] == SCOPE_STEP
    end
    if job_name == "arm64" && steps.count(BLOOD_STEP) != 1
      errors << "#{label} must pass the runner environment to the pinned Blood step exactly once"
    end
    steps.each do |step|
      where = "#{label} step #{step["name"]}"
      next if step == SCOPE_STEP || step == TOOLS_STEP
      next if job_name == "arm64" && (step == BLOOD_STEP || step == PREVIEW_UPLOAD)
      extra = step.keys - %w[name if uses with run working-directory]
      errors << "#{where} sets #{extra.join(", ")}" if extra.any?
      folder = "video" if lines(step).include?("npm ci --strict-allow-scripts")
      errors << "#{where} must run in #{folder || "the checkout root"}" unless step["working-directory"] == folder
      next unless step.key?("if")
      errors << "#{where} must run under exactly: if: #{SCOPED}" unless step["if"] == SCOPED
      closed = (CONDITIONAL[job_name] || []).map { |line| line.sub("/N", "/#{shards.size}") }
      (lines(step) - closed).each { |line| errors << "#{where} carries a condition but runs more than a scoped gate: #{line}" }
    end
    found = steps.map { |step| lines(step) }.reject(&:empty?)
    want = COMMANDS[job_name].map { |group| group.map { |line| line.sub("}}/N", "}}/#{shards.size}") } }
    next if found == want
    at = (0..want.size).find { |index| found[index] != want[index] }
    want, found = want[at] || [], found[at] || []
    at = (0..want.size).find { |index| found[index] != want[index] }
    errors << "#{label} must run: #{want[at] || "a new step"}; found: #{found[at] || "nothing"}"
  end

  # Shards 1/N to N/N, each once: a missing or repeated one leaves cases unproven. The harness
  # proves that its shards of one count partition the table.
  planted = jobs["planted"]
  errors << "gates planted shards must be 1 to N, each once; found #{shards.inspect}" unless !shards.empty? && shards == (1..shards.size).to_a
  errors << "gates planted strategy must only list its shards and never fail fast" unless planted["strategy"] == { "fail-fast" => false, "matrix" => { "shard" => shards } }
  errors << "gates planted job must run its shard under the scope" unless planted["steps"].size == 3 && planted["steps"][2]["if"] == SCOPED &&
    lines(planted["steps"][2]) == CONDITIONAL["planted"].map { |line| line.sub("/N", "/#{shards.size}") }
  # The job must outlast the harness's own deadline, whose message names the case it stopped at.
  needed = (CASES.fdiv([shards.size, 1].max).ceil * SECONDS_PER_CASE + BASELINE_SECONDS).fdiv(60).ceil + 2
  errors << "gates planted job needs a limit of #{needed} to 60 minutes" unless planted["timeout-minutes"].to_i.between?(needed, 60)
  errors
end

def release_errors(release)
  errors = []
  errors << "release must start on v* tags alone" unless release["on"] == { "push" => { "tags" => ["v*"] } }
  jobs = release.fetch("jobs")
  want = %w[validate gates fuzz prepare publish]
  return errors << "release jobs must be exactly #{want.join(", ")}; found #{jobs.keys.join(", ")}" unless jobs.keys == want

  errors << "release gates job must call the shared gates, unconditionally" unless
    jobs["gates"] == { "name" => "Gates", "needs" => "validate", "permissions" => READ_ONLY, "uses" => GATES }
  jobs.each { |name, job| errors << "release job #{name} must declare its own permissions" unless job["permissions"].is_a?(Hash) }
  jobs.except("gates").each { |name, job| errors << "release job #{name} must run on macos-15" unless job["runs-on"] == "macos-15" }
  { "fuzz" => "validate", "prepare" => %w[validate gates fuzz], "publish" => %w[validate prepare] }.each do |name, needs|
    errors << "release job #{name} must need exactly #{Array(needs).join(", ")}" unless jobs[name]["needs"] == needs
  end
  errors << "release fuzz job must only check out and run every target for a minute, unconditionally" unless
    jobs["fuzz"]["steps"][0]["uses"].to_s.start_with?("actions/checkout@") && jobs["fuzz"]["steps"].drop(1) == FUZZ_STEPS

  publish = jobs["publish"]
  errors << "the publisher must hold exactly its four grants" unless
    publish["permissions"] == %w[contents id-token attestations artifact-metadata].to_h { |scope| [scope, "write"] }
  conditions = jobs.values.flat_map { |job| job["steps"] || [] }.select { |step| step.key?("if") }.map { |step| step.values_at("name", "if") }
  errors << "release step conditions differ from the pinned ones" unless conditions == RELEASE_CONDITIONS
  errors << "the publisher must not check out source" if publish["steps"].any? { |step| step["uses"].to_s.match?(%r{\Aactions/checkout[/@]}i) }
  script = publish["steps"].map { |step| step["run"].to_s }.join("\n")
  errors << "the publisher must not run project tooling" if script.match?(/^\s*(cargo|npm|npx|rustup)\s/)
  # Downloaded release inputs are data to attest and upload, never a program.
  errors << "the publisher must not execute downloaded release inputs" if
    script.match?(%r{(^|[\s;&|(])(bash|sh|zsh|source|\.|python3?|node|perl|ruby|chmod)\s[^#\n]*handoff/|\./handoff/})
  digest_at = publish["steps"].index { |step| step["name"] == "Verify reviewed release inputs by digest" }
  attest_at = publish["steps"].index { |step| step["uses"].to_s.start_with?("actions/attest@") }
  digest = digest_at && publish["steps"][digest_at]
  errors << "the publisher must verify the inputs' digest before it attests them" unless
    digest && attest_at && digest_at < attest_at &&
    digest["env"] == { "EXPECTED_DIGEST" => "${{ needs.prepare.outputs.handoff_digest }}" } &&
    digest["run"].include?('[[ "$actual" == "$EXPECTED_DIGEST" ]]')
  errors
end

# A workflow no rule here reads could take any permission or run any action.
def stray_errors(files)
  (files - WORKFLOWS.map { |name| "#{name}.yml" }).map { |file| "no rule covers .github/workflows/#{file}" }
end

def workflow_errors(texts)
  documents = WORKFLOWS.map { |name| [name, load(texts.fetch(name))] }.to_h
  errors = documents.flat_map { |name, document| common_errors(name, document) }
  errors << "ci.yml differs from the one job that calls the shared gates" unless documents["ci"] == CI
  errors + gates_errors(documents["gates"]) + release_errors(documents["release"])
end

TEXTS = WORKFLOWS.map { |name| [name, File.read(File.join(ROOT, ".github/workflows/#{name}.yml"))] }.to_h.freeze
errors = workflow_errors(TEXTS) + stray_errors(Dir.children(File.join(ROOT, ".github/workflows")))
abort errors.map { |error| "workflow-policy: #{error}" }.join("\n") if errors.any?

if ARGV == ["--plant"]
  abort "workflow-policy: a fourth workflow is not refused" unless stray_errors(["ci.yml", "extra.yaml"]).size == 1
  # [workflow, text replaced, replacement, the refusal it must cause]
  [
    ["ci", "  pull_request:\n", "  pull_request:\n    paths: [src/**]\n", "ci.yml differs"],
    ["ci", "    uses: #{GATES}\n", "    uses: #{GATES}\n    if: github.actor != 'x'\n", "ci.yml differs"],
    ["ci", "\non:\n", "\ntrue:\n", "ci.yml differs"],
    ["gates", "  workflow_call:\n", "  workflow_call:\n    inputs: {}\n", "callable only"],
    ["gates", "permissions:\n  contents: read\n", "permissions: write-all\n", "contents: read at the workflow level"],
    ["gates", "    name: macOS checks\n", "    name: macOS checks\n    continue-on-error: true\n", "job verify suppresses failure"],
    ["gates", "    name: macOS checks\n", "    name: macOS checks\n    env:\n      A: b\n", "job verify sets env"],
    ["gates", "    name: macOS checks\n    runs-on: macos-15\n", "    name: macOS checks\n    runs-on: macos-26\n", "verify must run on macos-15"],
    ["gates", "    name: arm64 release build\n    runs-on: macos-26\n", "    name: arm64 release build\n    runs-on: macos-15\n", "arm64 must run on macos-26"],
    ["gates", "steps.preview.outputs.artifact-id", "steps.other.outputs.artifact-id", "must export the tested preview ID"],
    ["gates", "needs.arm64.outputs.preview_id", "github.run_id", "must download this build's preview by ID"],
    ["gates", "digest-mismatch: error", "digest-mismatch: warn", "must download this build's preview by ID"],
    ["gates", "          persist-credentials: false\n", "          persist-credentials: true\n", "keeps credentials"],
    ["gates", "          fetch-depth: 0\n", "          fetch-depth: 1\n", "full-history checkout"],
    ["gates", "          fetch-depth: 0\n", "          fetch-depth: 0\n          ref: main\n", "sets ref"],
    ["gates", "actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1", "actions/checkout@v7", "full commit SHA"],
    ["gates", "      - name: Format\n", "      - name: Cache\n        uses: actions/cache@#{"0" * 40}\n      - name: Format\n", "uses actions/cache"],
    ["gates", "          node-version: 26.15.0\n", "          node-version: 26.15.0\n          cache: npm\n", "restores a package cache"],
    ["gates", "        run: cargo fmt --all -- --check\n", "        run: cargo fmt --all -- --check || echo ok\n", "must run: cargo fmt"],
    ["gates", "        run: cargo fmt --all -- --check\n", "        run: echo cargo fmt --all -- --check\n", "must run: cargo fmt"],
    ["gates", "        run: cargo fmt --all -- --check\n", "        run: |\n          cat <<'END'\n          cargo fmt --all -- --check\n          END\n", "must run: cargo fmt"],
    ["gates", "          python3 -B scripts/tests/pageload-controls.py google-chrome\n", "", "must run: python3 -B scripts/tests/pageload-controls.py"],
    ["gates", "          python3 -B scripts/tests/site-controls.py google-chrome\n", "", "must run: python3 -B scripts/tests/site-controls.py"],
    ["gates", "          python3 -B scripts/perf/site.py google-chrome\n", "", "must run: python3 -B scripts/perf/site.py"],
    ["gates", "          cargo audit\n", "          echo \"\n          cargo audit\n          \"\n", "must run: cargo audit; found: echo"],
    ["gates", "'11.21.3'", "'11'", "must run: grep -Fqx '11.21.3'"],
    ["gates", "node-version: 26.15.0", "node-version: 26", "must pin an exact Node.js"],
    ["gates", "      - name: MSRV tests\n", "      - name: MSRV tests\n        working-directory: video\n", "step MSRV tests must run in the checkout root"],
    ["gates", "      - name: Checkout\n", "      - name: Checkout\n        env:\n          A: b\n", "step Checkout sets env"],
    ["gates", "        env:\n          DEVTRIM_RUNNER_ENVIRONMENT: ${{ runner.environment }}\n", "", "must pass the runner environment"],
    ["gates", "DEVTRIM_RUNNER_ENVIRONMENT: ${{ runner.environment }}", "DEVTRIM_RUNNER_ENVIRONMENT: github-hosted", "must pass the runner environment"],
    ["gates", "        run: bash scripts/ci/blood.sh\n", "          EXTRA: value\n        run: bash scripts/ci/blood.sh\n", "must pass the runner environment"],
    ["gates", "      - name: Locked arm64 release build\n",
     "      - name: Locked arm64 release build\n        env:\n          DEVTRIM_RUNNER_ENVIRONMENT: ${{ runner.environment }}\n", "step Locked arm64 release build sets env"],
    ["gates", "        run: cargo fmt --all -- --check\n", "        shell: bash {0} true\n        run: cargo fmt --all -- --check\n", "step Format sets shell"],
    ["gates", "        run: cargo fmt --all -- --check\n", "        if: false\n        run: cargo fmt --all -- --check\n", "must run under exactly"],
    ["gates", "          bash scripts/tests/release-policy.sh\n", "          echo first\n          bash scripts/tests/release-policy.sh\n", "must run: bash scripts/tests/release-policy.sh; found: echo first"],
    # A folder added to PATH counts from the next step on, so the tools need a step of their own.
    ["gates", "        env:\n          GH_TOKEN: ${{ github.token }}\n        run: scripts/ci/install-tools.sh \"$RUNNER_TEMP/tools\" >> \"$GITHUB_PATH\"\n\n      - name: Release policy, shell and workflow gates\n        run: |\n",
     "        run: |\n          scripts/ci/install-tools.sh \"$RUNNER_TEMP/tools\" >> \"$GITHUB_PATH\"\n", "must run: a new step; found: bash scripts/tests/release-policy.sh"],
    ["gates", "--no-color > /dev/null\n", "--no-color\n", "must run: trufflehog"],
    ["gates", "run: scripts/ci/scope.sh >>", "run: scripts/ci/scope.sh; echo rust=false >>", "scope the slow gates second"],
    ["gates", "          rustup run 1.88.0 cargo test", "          cargo clippy\n          rustup run 1.88.0 cargo test", "runs more than a scoped gate: cargo clippy"],
    ["gates", "shard: [1, 2]", "shard: [1, 2, 3]", "must run its shard under the scope"],
    ["gates", "shard: [1, 2]", "shard: [1, 1]", "1 to N, each once"],
    ["gates", "        shard: [1, 2]\n", "        shard: [1, 2]\n        exclude: [{ shard: 2 }]\n", "never fail fast"],
    ["gates", "      fail-fast: false\n", "      fail-fast: false\n      max-parallel: 1\n", "never fail fast"],
    ["gates", "--shard ${{ matrix.shard }}/2", "--shard 1/2", "must run its shard under the scope"],
    ["gates", "    timeout-minutes: 45\n    strategy:", "    timeout-minutes: 5\n    strategy:", "needs a limit of"],
    ["release", "    tags: [\"v*\"]\n", "    tags: [\"v1*\"]\n", "v* tags alone"],
    ["release", "    uses: #{GATES}\n", "    uses: ./.github/workflows/ci.yml\n", "call the shared gates"],
    ["release", "    needs: [validate, gates, fuzz]\n", "    needs: [validate, fuzz]\n", "prepare must need exactly"],
    ["release", "    needs: [validate, prepare]\n", "    needs: [validate, prepare]\n    if: always()\n", "job publish carries a condition"],
    ["release", " validate_path'", "'", "for a minute, unconditionally"],
    ["release", "          cargo fuzz build\n", "", "for a minute, unconditionally"],
    ["release", "          rustup toolchain install nightly", "          cargo install cargo-audit\n          rustup toolchain install nightly", "for a minute, unconditionally"],
    ["release", "      - name: Fuzz every target for 60 seconds\n", "      - name: Audit\n        run: npm audit\n\n      - name: Fuzz every target for 60 seconds\n", "for a minute, unconditionally"],
    ["release", "-max_total_time=60\n", "-runs=0\n", "for a minute, unconditionally"],
    ["release", "-max_total_time=60\n", "-max_total_time=60 || true\n", "for a minute, unconditionally"],
    ["release", "      - name: Fuzz every target for 60 seconds\n", "      - name: Fuzz every target for 60 seconds\n        if: false\n", "for a minute, unconditionally"],
    ["release", "          cargo fuzz build\n", "          # Skip tags \\\n          exit 0\n          cargo fuzz build\n", "for a minute, unconditionally"],
    ["release", "      - name: Fuzz gates leave the checkout clean\n", "      - name: Fuzz gates leave the checkout clean\n        if: false\n", "for a minute, unconditionally"],
    ["release", "        run: scripts/ci/clean-checkout.sh\n\n  prepare:", "        run: scripts/ci/clean-checkout.sh\n\n      - name: Later\n        run: touch later\n\n  prepare:", "for a minute, unconditionally"],
    ["gates", "          bash scripts/tests/release-policy.sh\n", "          bash scripts/tests/release-policy.sh\n          # Skip tags \\\n          exit 0\n", "continues a comment"],
    ["release", "    name: Prepare reviewed release inputs\n    needs: [validate, gates, fuzz]\n    runs-on: macos-15\n    timeout-minutes: 30\n    permissions:\n      contents: read\n",
     "    name: Prepare reviewed release inputs\n    needs: [validate, gates, fuzz]\n    runs-on: macos-15\n    timeout-minutes: 30\n    permissions:\n      contents: \"write\"\n", "job prepare grants contents: write"],
    ["release", "      - name: Verify reviewed release inputs by digest\n", "      - name: Verify reviewed release inputs by digest\n        if: false\n", "conditions differ"],
    ["release", "      attestations: write\n", "      attestations: write\n      issues: write\n", "exactly its four grants"],
    ["release", "        id: meta\n", "        id: meta\n        if: false\n", "conditions differ"],
    ["release", "    needs: [validate, prepare]\n    runs-on: macos-15\n", "    needs: [validate, prepare]\n    runs-on: self-hosted\n", "publish must run on macos-15"],
    ["release", "          gh release create \"${release_args[@]}\"\n", "          bash handoff/run.sh\n", "must not execute downloaded"],
  ].each do |name, before, after, expected|
    text = TEXTS[name].sub(before) { after }
    abort "workflow-policy: the plant changed nothing in #{name}: #{before}" if text == TEXTS[name]
    found = workflow_errors(TEXTS.merge(name => text)).join("\n")
    abort "workflow-policy: not refused as '#{expected}': #{after}\n#{found}" unless found.include?(expected)
  end
end
puts "workflow-policy: ok"
