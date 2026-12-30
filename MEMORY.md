# Project Memory

## Current production state (0.28.0)

[Version 0.28.0](https://github.com/mneves75/devtrim/releases/tag/v0.28.0) shipped at `a274a1f5b469aa0f3a1315215b68b66f49ed7c48` (tree `50fda546e57ef0ea7d7800882ec636f5750b4988`). [#189](https://github.com/mneves75/devtrim/pull/189) added the first review shortcut and fixed hidden suggestions. [#190](https://github.com/mneves75/devtrim/pull/190) recorded the merge in D-51.

[Main CI](https://github.com/mneves75/devtrim/actions/runs/52658243717), [beta1](https://github.com/mneves75/devtrim/actions/runs/52661107429) and [production](https://github.com/mneves75/devtrim/actions/runs/52662870923) passed. The immutable downloads matched byte for byte. The [Homebrew formula](https://github.com/mneves75/homebrew-devtrim/commit/167f3c33e1e1e83a578e346b8c92c16136477c59) installed the same executable. See [tests.json](tests.json) for the hashes and release checks.

The published CLI returned the one eligible suggestion behind 101 larger protected folders. Denying access to process information suppressed the first review and kept failed categories visible. A missing project root instead warns and leaves independent categories available.

## Previous production state (0.27.2)

[Version 0.27.2](https://github.com/mneves75/devtrim/releases/tag/v0.27.2) shipped on 2026-12-29 at `38333b5a8590b9b91d22d3e06cf0ac63a16dd10a` (tree `85d23793941e2bb743c820745fdae6f8f67fcb08`). [#186](https://github.com/mneves75/devtrim/pull/186) fixed the empty Swiftly directory case. [#187](https://github.com/mneves75/devtrim/pull/187) recorded its merge in D-50.

[Main CI](https://github.com/mneves75/devtrim/actions/runs/52543150959), [beta1](https://github.com/mneves75/devtrim/actions/runs/52543995645) and [production](https://github.com/mneves75/devtrim/actions/runs/52546082210) passed. The immutable archives matched byte for byte. See [tests.json](tests.json) for the checksums and test results.

The [Homebrew formula](https://github.com/mneves75/homebrew-devtrim/commit/04be126f35fc5f3625ce7d8c16f83708e3bde7e9) installs the verified binary. With an empty Toolchains directory, the published CLI reports no findings. A dangling link or an unreferenced installation still stops the preview with an error.

## Previous production state (0.27.1)

[Version 0.27.1](https://github.com/mneves75/devtrim/releases/tag/v0.27.1) shipped on 2026-12-29 at `9c5c14ddbdb415c15223b57cb1d95c97aa43f569` (tree `6442b451402900114016351b5e2e17f84c97f0df`), after [#183](https://github.com/mneves75/devtrim/pull/183) (`3a65579`) and [#184](https://github.com/mneves75/devtrim/pull/184) (`9c5c14d`).

[Main CI](https://github.com/mneves75/devtrim/actions/runs/52466563714) (and [52464908327](https://github.com/mneves75/devtrim/actions/runs/52464908327) on `3a65579`), [beta1](https://github.com/mneves75/devtrim/actions/runs/52467222103) and [production](https://github.com/mneves75/devtrim/actions/runs/52468555520) passed. The immutable stable arm64 ZIP matches beta1 byte for byte. Its SHA-256 is `d7a3d2b998fdfff72975cb52215fc2d0e0052ed85b1a2d06d5bf495510d9e459`; the installed binary SHA-256 is `a3eae9766a11dde874732df6c13d73878a1d6f4590a524ac92478f773017b4d3`. The tag records `WAIVED SEC-16 SEC-17 SEC-21` (owner `@mneves75`, expiring `2027-01-12T00:00:00Z`), with independent cross-model acceptance `pass`.

The [Homebrew formula](https://github.com/mneves75/homebrew-devtrim/commit/5c221e8e6beb2c285587a90fac2fcd43c2051e1d) was updated and tested, and `/opt/homebrew/bin/devtrim --version` reports `devtrim 0.27.1`. `scripts/verify-live.sh 0.27.1` checked the hosted files, release attestation, checksum and build provenance.

## Previous production state (0.27.0)

[Version 0.27.0](https://github.com/mneves75/devtrim/releases/tag/v0.27.0) shipped on 2026-12-28 at `190ff112ef36db85f92a3dcfe9300f4e4dc23b37` (tree `532c316d98fe4bccc66d712baadc056dc9d12b48`), after [#181](https://github.com/mneves75/devtrim/pull/181).

[Main CI](https://github.com/mneves75/devtrim/actions/runs/52228363685), [beta2](https://github.com/mneves75/devtrim/actions/runs/52229217103) and [production](https://github.com/mneves75/devtrim/actions/runs/52230863168) passed. The immutable stable arm64 ZIP matches beta2 byte for byte. Its SHA-256 is `65b66d35536b3d6dae2b01a80a1b711ea4a8f6b058d3e31570afb45c31a74bc2`. Beta1 was built before the site and CI changes.

The [Homebrew formula](https://github.com/mneves75/homebrew-devtrim/commit/134e34042b2a2f4abefc5878a1aad712ebb85409) was updated and tested. `scripts/verify-live.sh 0.27.0` checked the hosted files, release attestation, checksum and build provenance. See [measurements and limits](docs/performance.md) for both the controlled CI runs and direct site visits.

## Previous production state (0.26.2)

[Version 0.26.2](https://github.com/mneves75/devtrim/releases/tag/v0.26.2) shipped on 2026-12-26 at commit `c0a869c07203734dc9332b4c8f2aa8095abbbf6b` (tree `3a616874c7e0c0bfabfdc8f95c9934210f0ee7e7`), from PRs [#175](https://github.com/mneves75/devtrim/pull/175), [#176](https://github.com/mneves75/devtrim/pull/176) and [#178](https://github.com/mneves75/devtrim/pull/178). It fixes incidents D-44 to D-47: `DISK_SPACE_KEEP` also pauses recorded submodules, Claude Code's app bundles are read, simulators outside this home are left alone, and Gradle's caches are kept while a Wrapper under another name runs.

[Main CI](https://github.com/mneves75/devtrim/actions/runs/52015403102), [beta](https://github.com/mneves75/devtrim/actions/runs/52015798136) and [production](https://github.com/mneves75/devtrim/actions/runs/52017099814) passed. Both immutable releases carry the same arm64 ZIP with SHA-256 `c0bb06550e164b514a0d147b1b8dad68daecaa11d0d7619e0dd8559a44a8cb1b`. The tag records `WAIVED SEC-16 SEC-21`, accepted by the owner for this version until 2026-12-29T23:59:59Z.

The [Homebrew formula](https://github.com/mneves75/homebrew-devtrim/commit/cbd5bb4b7c0a84a216ce71f62524b7f3a2709dd8) was updated and tested, and `scripts/verify-live.sh 0.26.2` passed. One script tried the published versions on disposable checkouts with real running processes: 0.26.1 failed four of its 27 checks, one for each incident, 0.26.2 none.

[SECURITY.md](SECURITY.md) names the renamed Wrappers that are still missed. Two smaller limits were accepted in review: a superproject whose index changes during the last check, and a Java app that passes on `-jar` with a missing file, which makes `clean caches` keep Gradle's caches and report an error.

## Previous production state (0.26.1)

[Version 0.26.1](https://github.com/mneves75/devtrim/releases/tag/v0.26.1) shipped on 2026-12-25 at commit `51a1aa84c08e7bde724a8a552a50c63eb7d16495` (tree `d715f9202c92a25020c28f7fd2499ff8dfedae4a`), from PRs [#171](https://github.com/mneves75/devtrim/pull/171), [#172](https://github.com/mneves75/devtrim/pull/172) and [#173](https://github.com/mneves75/devtrim/pull/173). It fixes incidents D-42 and D-43, which the late code review of 0.26.0 found: a shell that becomes a build's next step is asked again, and Gradle's caches are kept while its Wrapper runs without its script.

[Main CI](https://github.com/mneves75/devtrim/actions/runs/51818659624), [beta](https://github.com/mneves75/devtrim/actions/runs/51819286275) and [production](https://github.com/mneves75/devtrim/actions/runs/51820698848) passed. Both immutable releases carry the same arm64 ZIP with SHA-256 `45f8559df24278da43926bf4ccfd745ffb4de055bcab8971847a8ee7f6cc6173`. The tag records `WAIVED SEC-16 SEC-21`, accepted by the owner for this version until 2026-12-29T23:59:59Z. This time the code review ran before the tag, and `scripts/release.sh` refuses to tag without its status file.

The [Homebrew formula](https://github.com/mneves75/homebrew-devtrim/commit/c8f8835b0603d4fdbc478f305c3a564265d92030) was updated and tested, and `scripts/verify-live.sh 0.26.1` passed. One script tried the published versions on disposable checkouts with real running processes: 0.26.0 failed one of its 21 checks (D-43), 0.26.1 none.

## Previous production state (0.26.0)

[Version 0.26.0](https://github.com/mneves75/devtrim/releases/tag/v0.26.0) shipped on 2026-12-24 at commit `a1d458ffa09306e7bb29b0b2024530c585ce6d72` (tree `f0b8a85ad39d6298bcbb7b8d50434fe1eb3b3e5e`), from PRs [#166](https://github.com/mneves75/devtrim/pull/166) and [#169](https://github.com/mneves75/devtrim/pull/169). Cleanup asks the kernel which programs hold a folder instead of starting `pgrep` and `lsof`, and incidents D-32 to D-41 are fixed.

[Main CI](https://github.com/mneves75/devtrim/actions/runs/51651233515), [beta](https://github.com/mneves75/devtrim/actions/runs/51653143713) and [production](https://github.com/mneves75/devtrim/actions/runs/51656835371) passed. Both immutable releases carry the same arm64 ZIP with SHA-256 `af75e7ff70cde1410c598cc2f3e44d027d84ce2b324d1e2f395764d6a9276751`. The tag records `WAIVED SEC-16 SEC-21`, accepted by the owner for this version until 2026-12-29T23:59:59Z.

The [Homebrew formula](https://github.com/mneves75/homebrew-devtrim/commit/b336fd9222cac576fe5cbb34c3b1795f7202d894) was updated and tested, and `scripts/verify-live.sh 0.26.0` passed. One script tried the published versions on disposable checkouts with a real running build: 0.25.3 failed one of its 19 checks (D-35), 0.26.0 none. See [plan 028](plans/028-0.26-overhaul.md).

## Previous production state (0.25.3)

[Version 0.25.3](https://github.com/mneves75/devtrim/releases/tag/v0.25.3) shipped on 2026-12-24 at commit `2b74b4b00ea64dbb225e690aa7e6659c1a8bb017` (tree `19a680a9ffac934f5a7e70b96fec2e2cfa42f783`), from PRs [#164](https://github.com/mneves75/devtrim/pull/164) and [#167](https://github.com/mneves75/devtrim/pull/167). It fixes incidents D-28 to D-31: `explain` below a folder it cannot list, a growth history its owner could not read back, a repository created around a target during its last check, and a `plan_digest` that left out each item's project.

[Main CI](https://github.com/mneves75/devtrim/actions/runs/51625561284), [beta](https://github.com/mneves75/devtrim/actions/runs/51628952655) and [production](https://github.com/mneves75/devtrim/actions/runs/51632965953) passed. Both immutable releases carry the same arm64 ZIP with SHA-256 `d7538c7e297b6765295e9fd31c765167bd6b30b543daabefda31e7ae6a0960c1`. The tag records `WAIVED SEC-16 SEC-21`, accepted by the owner until 2026-12-29 at 23:59 UTC. The full audit that 0.25.1 went without is done: independent reviewers found nothing critical, high or medium in the program.

`0.25.2` has a tag on `f7671dc` and a beta, but no stable release: its [production run](https://github.com/mneves75/devtrim/actions/runs/51538599311) stopped at the incident ledger because four rows named no commit. `scripts/release.sh` now refuses to tag in that state.

The [Homebrew formula](https://github.com/mneves75/homebrew-devtrim/commit/43019742c1b5e22fbdd00404dab45e41cc68f66f) was updated and tested, and `scripts/verify-live.sh 0.25.3` passed. One script tried both published versions on disposable checkouts: 0.25.1 failed four of its 15 checks, 0.25.3 none. See [plan 027](plans/027-0.25.2-audit.md).

## Previous production state (0.25.1)

[Version 0.25.1](https://github.com/mneves75/devtrim/releases/tag/v0.25.1) shipped [PR #157](https://github.com/mneves75/devtrim/pull/157) on 2026-12-23 at commit `92193d7be0647467adabaf8ee388c83b91b734e3` (tree `9db94d2a42e3217eac65985ba8e8697e02ab2a46`). A checkout can pause project cleanup with `DISK_SPACE_KEEP`. The CLI exposes `plan_digest` for actionable previews that support `--expect-digest`.

[Main CI](https://github.com/mneves75/devtrim/actions/runs/51412954285), [beta](https://github.com/mneves75/devtrim/actions/runs/51414784726) and [production](https://github.com/mneves75/devtrim/actions/runs/51418399977) passed. Both immutable releases carry the same arm64 ZIP with SHA-256 `0bc9f57e0ddf2ac87324472cc3ee2dbe961fcf474c3c6efb5e6efbc837e6b40d`. The tag records `WAIVED gate:audit SEC-16 SEC-21`. The owner granted those exceptions only for 0.25.1, through 2026-12-29 at 23:59 UTC. The full audit was still outstanding; it was done for 0.25.3.

The [Homebrew formula](https://github.com/mneves75/homebrew-devtrim/commit/d53cce61516d75b01dd4fde628df84659d114f4e) passed audit and installation tests. `scripts/verify-live.sh 0.25.1` verified the release and its provenance. A disposable test with two checkouts confirmed that adding a marker removed only the protected checkout from the preview and that applying with the old digest stopped before either checkout changed.

## Previous production state (0.25.0)

[Version 0.25.0](https://github.com/mneves75/devtrim/releases/tag/v0.25.0) shipped commit `a23e94a41a48b54f098c39183fd62284ff0954e6` (tree `5c7ea69fb365ef36fd43e00187e18b5bd44e7f11`) on 2026-12-22, from PRs [#161](https://github.com/mneves75/devtrim/pull/161) and [#162](https://github.com/mneves75/devtrim/pull/162). [Main CI](https://github.com/mneves75/devtrim/actions/runs/51069054001), [beta](https://github.com/mneves75/devtrim/actions/runs/51070627073) and [production](https://github.com/mneves75/devtrim/actions/runs/51074991479) passed, and both releases carry the same ZIP, SHA-256 `1048606c5ba55a77610b0318950551c2576db388932d69851b5456b6bbb1f072`. The production tag records `WAIVED SEC-16 SEC-21`; the owner's waiver covers this version only and ends on 2026-12-29.

The [Homebrew formula](https://github.com/mneves75/homebrew-devtrim/commit/95ac93b59520396f759d934860e78b7933356403) was updated and tested, `scripts/verify-live.sh 0.25.0` passed, and the release host resolves only `/opt/homebrew/bin/devtrim`, at 0.25.0. A release now waits about 14 minutes for its checks instead of about 70. What changed and what it measured: [performance](docs/performance.md) and [plan 026](plans/026-0.25-hillclimb.md).

## Previous production state (0.24.0)

[Version 0.24.0](https://github.com/mneves75/devtrim/releases/tag/v0.24.0) shipped `ce84a62` on 2026-12-22 ([hosted run](https://github.com/mneves75/devtrim/actions/runs/50985605726)). ZIP SHA-256 `2bbc629c7404d3b6e0eea24ea59d241de37cbb9c010aab0c7c5c5ec3eff5158e`. Homebrew was updated and `scripts/verify-live.sh 0.24.0` passed. The production tag records the waived control IDs; that waiver covered this version only.

## Previous production state (0.23.0)

The CLI indexes journal outcomes once. A filtered MCP query scans only the requested category. Desktop loads Explorer on demand. The site defers poster downloads until the corresponding videos approach the viewport. See [measurements and limits](docs/performance.md).

PR [#156](https://github.com/mneves75/devtrim/pull/156) shipped commit `ee6ff1547b851f0136648c1be498eaa9769dd5b7` (tree `dedd65696098c3a2284c865b09e1df97ad1abf2f`). [Main CI](https://github.com/mneves75/devtrim/actions/runs/49169093941) passed all six jobs. [Beta](https://github.com/mneves75/devtrim/actions/runs/49170266893) and [production](https://github.com/mneves75/devtrim/actions/runs/49177694417) published identical immutable Apple silicon ZIPs for `v0.23.0-beta1` and `v0.23.0`. SHA-256 was `8803d3f5fcb74491eac485c826ad3e25bca13f73a1269e54b7f17d3925c1d755`. Both release tags record `WAIVED gate:audit`.

The [Homebrew formula](https://github.com/mneves75/homebrew-devtrim/commit/0bd369b71a806d3602e804de8c0b4f93a2f9765f) passed style, audit, upgrade and test. The release host resolved only `/opt/homebrew/bin/devtrim` and reported `devtrim 0.23.0`.

## Previous production state (0.22.0)

[Version 0.22.0](https://github.com/mneves75/devtrim/releases/tag/v0.22.0) shipped `c75b5d258141eaf3770000b8e899b8649e8d5922`. See the [changelog](CHANGELOG.md) for the unified clean command and Desktop changes.

## Previous production state (0.21.1)

`0.21.1` is a security patch on 0.21.0 plus a rebuilt Desktop companion interface (incidents D-20 to D-23 in `docs/incidents.md`):
- **Config:** `~/.config/devtrim.toml` is refused when another account can write it (mode or ACL) or it sits on a volume mounted to ignore ownership. The folders above the file are not checked (follow-up A-1).
- **MCP:** `devtrim mcp --allow-apply` runs only a plan whose every action is a Trash move; `plan`, `free_plan` and `apply` share one eligibility rule.
- **Desktop companion:** every drawn name passes the terminal escape; the window refuses a plan it cannot show reliably. A confirm row is not byte-exact (stated in `SECURITY.md`; a byte-exact row is planned for 0.21.2).
- **Trash:** a Trash move checks the filesystem of every folder from `/` down to the target's folder.
- **Dependencies:** `serde_json` 1.0.157 in the three lockfiles (RUSTSEC-2026-0649, RUSTSEC-2026-0650).

Source `6b223cc27e3afa64f1932679c4f993a9d54ed773` (tree `2c0e60c20cbde6d015d6cbc664626607be1d1511`; PR #145 squash). Main push CI `47836094645` passed on its third attempt; the first two failed on `journal::tests::attempt_guard_keeps_a_pair_in_one_rotation_generation` ("journal rotation skipped: journal.lock is already held"), a test this release does not touch. Immutable `v0.21.1-beta1` (hosted run `47841736096`) and stable `v0.21.1` (hosted run `47858002485`, second attempt after the same test failed once) carry the same ZIP SHA-256 `0ad6207216e7ed31f7a4903456c72f2c6a5467bc98b0dc9bede3825377242fd7` and binary SHA-256 `cacf9108ecbd64bad92d427ca3dd2bfbd0c675886283fe18197f0561dd9cf83d`; both pass `scripts/verify-live.sh`. Homebrew tap `mneves75/homebrew-devtrim` commit `9935ca6` publishes `0.21.1`; `/opt/homebrew/bin/devtrim` reports `devtrim 0.21.1`. Security gate (`.scratch/security-gate/6b223cc…/{staging,production}.json`): **WAIVED SEC-16** by the owner for 0.21.1 only, expiring 2026-12-14; independent acceptance passed on the seventh round.

Follow-ups for 0.21.2: fix the flaky journal rotation test (find what still holds `journal.lock` after `finish`); byte-exact Desktop confirm row; A-1, NV-D1, N-E1; the "Shred preview" toggle's contrast in light mode; the terminal captures on the landing page still show `devtrim v0.17.0`.

## Previous production state (0.21.0)

`0.21.0` integrates the safety-preserving lessons from `morajabi/poo` and adds the optional native GPU-rendered macOS Desktop & Menu Bar companion (`desktop/`, built on `anomalyco/rune` + `rune-kit` + `rune-mac`, excluded from the root crate's MSRV 1.88 workspace):
- **Core CLI & Agent capabilities:** `RebuildCost` + `rebuild_hint` metadata, `devtrim free <SIZE>` least-regret goal planner (routing apply through owning categories), `devtrim growth [--since <days>] [--record]` (descriptor-anchored `O_NOFOLLOW` + exclusive `flock` + `0600` `O_EXCL` + atomic `renameat`; refuses incomplete/erroring samples), read-only `devtrim snapshots` (prefix naming hints, ownership unverified), read-only `devtrim suggest [--top N]`, native stdio JSON-RPC 2.0 MCP server (`devtrim mcp [--allow-apply]`, strictly read-only by default, per-request config reload, bounded incremental framing, strict JSON-RPC/MCP object params) + `devtrim skill`, cryptographic SHA-256 `plan_digest` & `--expect-digest <sha256>` (hashing targets, `(dev, ino, gen)`, actions, complete `CommandAuthority` including Buildx nodes, danger, and sizes), read-only Claude Code native version reporting (`Action::Info`, zero deletion authority), and 14 default project roots (+opencode/windsurf/cursor worktrees).
- **Native macOS Desktop & Menu Bar app (`desktop/`):** links strictly read-only `devtrim::engine` in-process, adds a native `rune::Tray` Menu Bar status item, and routes every mutation exclusively through the verified paired sibling `devtrim --apply --expect-digest <sha256>` binary (`verify_trusted_executable` full ancestor-chain + `acl_get_fd_np` + `MNT_IGNORE_OWNERSHIP` + leaf check; 900 s `SIGTERM`-first timeout, 2 MiB output cap; full wrapped target list and `COMMAND`/`SHRED`/`TRASH` tags in Confirm modal; `ConfirmPhase` + `selection_epoch` + typed-GB gate for `danger >= 9`), plus descriptor-anchored `desktop/scripts/bundle-app.sh` (`renameatx_np(..., RENAME_EXCL)`).
- **Formal, Property, Mutation, CLS & Security Gates:** 8th TLA+ model `formal/PlanApplyBinding.tla` (**46/46** configs across 8 models passing under pinned `everystate@0.4.1`), 25 fixed-seed `proptest` suites, 3 new planted-violation mutants (`mcp/digest-drift`, `mcp/read-only-default`, `cli/expect-digest-drift` — all `CAUGHT`, 299 total cases fitting the release budget), `0.000000` load + post-interaction Chrome CLS on `index.html` and `MANUAL.html` under Slow-3G + cache disabled at desktop and mobile widths, full Rust `1.100.0` + MSRV `1.88.0` test suites + `fuzz/Cargo.toml --bins` + 3-lockfile parity (`Cargo.lock`, `fuzz/Cargo.lock`, `desktop/Cargo.lock`) + `release-policy.sh` + `csp` + `film-controls.py` + `gitleaks` + `trufflehog` + `cargo audit` (0 vulns), `video/package.json` `minimatch` `11.0.10` (`GHSA-3924-r96c-gp9w`, zero waivers), and **PASS** from independent cross-model `gpt-6.2-sol` (high reasoning) security gate after 4 adversarial rounds.

Source `fdf2966cadce6577a3f02df204423f1d285fb14e` (tree `cd41a108b36c69cdf7ff51b5f232624e8a352614`; PR #144 squash `3c3ba0f` + changelog prep `fdf2966`). Main push CI `47705766764` (6/6 green). Immutable `v0.21.0-beta1` (hosted run `47707533633`, 59m32s full unsharded release gates + 9m03s 5-target nightly fuzz) and stable `v0.21.0` (hosted run `47714112133`) carry the exact same ZIP SHA-256 `fc7db004d45be72644276bf4eda263f34114ea0f82c4b0f728a04684728b6d04` and binary SHA-256 `367700155e9e98e14f54fcad3ea0e0926847a7a2b9a4a9e2e56aaa6bfaae6cdf`; both pass `scripts/verify-live.sh`. Homebrew tap `mneves75/homebrew-devtrim` commit `fcbd527` publishes `0.21.0`; `/opt/homebrew/bin/devtrim` (`devtrim 0.21.0`) matches binary SHA-256 `36770015…`. Security gate (`.scratch/security-gate/fdf2966…/{staging,production}.json`, `independent_acceptance: pass`): **PASS** with **zero waivers**.

## Previous production state (0.20.1)

0.20.1 ships the full 0.20.0 performance, formal-verification, property-testing, simplification, and security overhaul (#135, `217b7e6`) plus npm security dependency updates for `ws` 8.23.0, `terser` 5.51.3, and `cross-spawn` 7.1.2 across `video/` (#136, `15f11a2`) and `media/brag/source/remotion/` (#138, `4950841`): `ATTR_DIR_ENTRYCOUNT` empty-directory skipping in `getattrlistbulk(2)` discovery walks, `ScanObservations::activity_if_stale` reflog-spawn avoidance, shared `ProjectRootScan` reuse in `Leftovers`, offline dashboard/manual JS+CSS responsiveness, CI/mutation-harness acceleration, explicit Rust state-machine enums (`Registry`, `QuarantineCleanup`, `BackgroundWork`), two new TLA+ models (`BuildxPin`, `UvLockStop`, 39/39 passing configs across 7 models), 22 fixed-seed `proptest` suites, APFS full Unicode casefold for configured `protect` entries (D-19, `protect/unicode-casefold`), and −126 net production LOC simplification.

Source `495084155424b01dfee347e185eecefde63cd5eb` (tree `22e2c3720afec0b8447e28bee15e3f8d1ebddb67`). Main push CI `46763839904` (6/6 green). Immutable `v0.20.1-beta1` (hosted run `46765610365`) and stable `v0.20.1` (hosted run `46779960978`) carry the exact same ZIP SHA-256 `edb755509e808cc865bcd0c1b9b12aa61beacea39e21d14eb060552f729e44a8` and binary SHA-256 `83cdfb58c8106bba0a9040630ab5ad21585d170c070ae603bb2947d3223dc19d`; both pass `scripts/verify-live.sh`. Homebrew tap `mneves75/homebrew-devtrim` commit `603dbd8` publishes `0.20.1`; `/opt/homebrew/bin/devtrim` (`devtrim 0.20.1`) matches binary SHA-256 `83cdfb58…` and passed `tui.py` and `read-only-views.py`. Security gate (`production.json`) and production readiness (`readiness/4950841…/production.json`, fresh `gpt-6.2-sol` high `READINESS PASS` 0.98): **PASS** with **zero waivers**.

## Previous production state (0.19.1)

0.19.1 ships the follow-up security hardening from the full-repo audit of the surfaces the 0.19.0 audit had not read: `hardened_git` clears every `git rev-parse --local-env-vars` name plus `GIT_ATTR_SOURCE` and passes `--no-replace-objects`, with empty/relative `GIT_CONFIG_GLOBAL`/`GIT_CONFIG_SYSTEM` pointed at `/dev/null` instead of removed (`git/local-env-vars`, `git/config-no-fallback`); `worktrees::leads_back` refuses a trailing `/`, `/.` or `/..` on `gitdir:` and a symlinked `commondir`, keeping a legitimate relative `commondir` (`worktrees/gitdir-trailing-slash`, `worktrees/commondir-symlink`); `Xcode::apply` and `Artifacts::apply` refuse non-normal `..` targets through the shared `reject_non_normal_raw_path`, and `is_source_packages` folds APFS `ſ` (`xcode/non-normal-target`, `xcode/apfs-source-packages-fold`, `artifacts/non-normal-target`); the CLI's second stop signal kills registered process groups with a non-blocking `try_lock` (`process/second-signal-kill`); `tui::run_apply` refuses every read-only operation; and the simulators mutation test caps its subprocess time so it no longer reaches a real `simctl` (D-15). The planted table is 295 cases / 298 runs.

Source `cb43c5709aaba41ac3241d6974e9201026b00c8b` (tree `65d924ec`). Immutable `v0.19.1-beta1` (hosted run `46501934048`) and stable `v0.19.1` (hosted run `46518114188`) pass `scripts/verify-live.sh 0.19.1`; Homebrew publishes `devtrim 0.19.1` at `/opt/homebrew/bin/devtrim`. Security gate: **PASS** with **zero waivers** and independent acceptance **pass** (`.scratch/security-gate/cb43c57…/`); reviewers: fresh-context adversarial review of `4893bac..6d08536` (no P0/P1/P2, two P3 fixed), Codex `gpt-6.2-sol` high autoreview of `99eb991` (one P3 fixed) and of `cb43c57` (clean). Claude and Gemini reviewers were unavailable on quota.

## Previous production state (0.19.0)

0.19.0 ships APFS sharing-flag private-size lower-bound walks (`BulkMode::Unshared`, ~2.5× fewer retired instructions on `scan`/`purge`/`node-modules`), 12 `proptest` bug-history properties (`src/properties.rs`, `docs/bug-properties.md`), 5 TLA+ state-machine models (`formal/`, `docs/state-machines.md`, `scripts/formal/check.py`), 4-shard CI planted-violation runs, and Git/`lsof`/SwiftPM security hardening (`git/alias-refs-override`, `git/absolute-path`, `git/no-absolute-path`, `git/exec-path`, `git/relative-config`, `liveness/swift-package`, `liveness/lsof-file-set-reset`, `liveness/lsof-unnamed-file`, `hdiutil` retry D-12, release planted budget 7800 s D-14). PRs #129, #130, #131, #132.

Source `7186f00e42011095ae008e9973bf3d972c2dc6e9` (site closeout `4893bacd270e30354930762fe4c561b1d434bd16`). Immutable `v0.19.0-beta2` and stable `v0.19.0` (hosted release run `46335422616`, published 2026-11-30) pass `scripts/verify-live.sh 0.19.0`; Homebrew publishes `devtrim 0.19.0` at `/opt/homebrew/bin/devtrim`. Security gate: **PASS** with **zero waivers** (`.scratch/security-gate/7186f00…/`, `.scratch/security-gate/4893bac…/`).

## Previous production state (0.16.0)

0.16.0 ships APFS `getattrlistbulk(2)` batched directory walks (removing unused `CloneFamily` fields), `~/.t3/worktrees` default root discovery, verified local Docker `buildx` container builder cache pruning with per-attempt `0700` `DOCKER_CONFIG`/`BUILDX_CONFIG` isolation, enriched read-only `worktrees` (`in-use`/`dirty`/`clean` + UTC activity with atomic `--attr-source=<empty-tree>` and `GIT_CONFIG_COUNT` filter neutralization) and `leftovers` (`.git/objects/tmp_objdir-*` + `~/.ollama/models`, `~/.lmstudio/models`), Mole-inspired TUI upgrades (overview card, 6-cell share bars at >=96 cols, live progress bar, `o` category jump, post-apply Trash hint), 2026+ landing-page/manual redesign, and permanent retirement of the `GHSA-g3hv-75wg-m249` npm audit waiver (`video/audit-waivers.json` is `[]`). Plan: `plans/020-agent-era-perf-ux.md` (PR #101).

Source `45daa25cd62f23e2b05e470ddd1eaec22165686b`, tree `e11ec50c8462698c32490ed187ffdc8cd4c3a417`.
Immutable `v0.16.0-beta1` (run `44968377996`) and stable `v0.16.0` (run `44970344995`, published 2026-11-22) carry the ZIP SHA-256 `912cc97a446d208de15a52323cf5c4fc5e031ab3c7c1f586a05c93d756c61c9b`; both pass `scripts/verify-live.sh`. Homebrew tap `7656d47` publishes `0.16.0`; `/opt/homebrew/bin/devtrim` is `0.16.0` (SHA-256 `b5906877ea47963f8eb235e59e05d6aabde24ec7dc1334da03e9cea5903a8791`).

Security gate: **PASS** with **zero waivers** (`.scratch/security-gate/45daa25cd62f23e2b05e470ddd1eaec22165686b/`, reused by exact tree from `fbdc52f33439912ba01068ce24f89da6f0c182f4`). Independent cross-model GPT-6.2 Sol audits closed all repository-controlled findings (0 Critical, 0 High, 0 Medium, 0 Low). Pre-existing follow-ups: `CORE-PARSE-1` (`lsof` omitted-name hypothesis) and TruffleHog default output flag in CI/release workflows. Post-promotion closeout updates `index.html` links to `v0.16.0`, regenerates `video/film/facts.json`, and adds `llms.txt` for AI agents.

## Previous production state (0.13.1)

0.13.1 is the comment prune and whole-project audit (#89, #91): journal
rotation only at apply start, scoped fail-closed in `leftovers` and
`installers`, the `node_modules` lockfile note walks to the repository root,
the `trash-empty --confirm` wording, `release.sh` recovery guidance, gate
hardening, and the fuzz lock's rustix 1.1.6. Plan: `plans/017` (the comment
refactor-versus-delete table). Source
`2cce2065cbf1d82345251df405f4f86eed05dc20`, tree
`4e219a1602e00d33c63a7426ee981ef9fc94cb1d`.

Immutable `v0.13.1-beta1` and stable `v0.13.1` (published 2026-11-14T14:20:51Z,
release run 43602278456) carry the ZIP SHA-256
`30105738db2c725636e975c13535315c6b1cda4c0d7e80af72bc11204b3877a9`; both pass
`verify-live.sh`. Homebrew tap `6a4eb6f` publishes 0.13.1 with the formula the
gate audited (SHA-256 `726b03ee…`); the sole visible `/opt/homebrew/bin/devtrim`
has SHA-256 `685ca52fc708efe029ba2a50c75887601eb7079a8a152273697b9b4ead4d0a19`.

Independent acceptance: mneves-verify PASS (GPT-6.1 Sol), autoreview
scoped-clean at P1, `reviewer` agent PASS. Security gate: a full audit per tree
(2341bd8, then 4e219a1 after the changelog fix), WAIVED solely for
GHSA-g3hv-75wg-m249 through 2026-11-30; production first blocked on SEC-21
device evidence and the exact tap formula, both closed by evidence. Open
needs-validation item: CORE-PARSE-1 (can Apple `lsof` omit a name record at
exit 0). Merging to `main` deploys GitHub Pages, so a site change is gated
before its merge.

## Previous production state (0.13.0)

0.13.0 is the UI/UX redesign and whole-project audit (#86): TUI results title
leads with the mode, confirmation states effect and count, the footer keeps
`q quit`/`b back`/`? keys` at 64×18, site frames come from the real binary,
13 audit fixes and 11 behavior-preserving refactors (−393 lines). Plan:
`plans/016`. Source `2fc5b85c5e523d9b3a80d7ccc128ca8dd36bfd0f`, tree
`532ead709e03c19dbf03b0ba152c70638c6749fe`.

Immutable `v0.13.0-beta1` and stable `v0.13.0` (published 2026-11-11T20:56:55Z)
carry the ZIP SHA-256
`d09dc6e8368caf300ca6f792d0b8c7bfea3c1f04daeaeb623ed91f37fb11be19`; both pass
`verify-live.sh`. Homebrew tap `e90ea63cd2aeb8a0a1b7d190a179df59c23198f2`
publishes 0.13.0; the sole visible `/opt/homebrew/bin/devtrim` has SHA-256
`d1851c1e01856a6656d2fc512c4d9df5f59c4cf727ce4341abfd03bceca9beb4`.

Independent acceptance: Sol code review, `reviewer` agent, autoreview
scoped-clean at P1, mneves-verify PASS 7/7 on its third round. Security gate
WAIVED solely for GHSA-g3hv-75wg-m249 through 2026-11-30 (records reused for
2fc5b85 from 1192c58, same tree). The stable release run 43089044465 needed two
reruns of its deterministic-gates job for runner infrastructure only
(`hdiutil create` "Resource busy", then a RustSec advisory-db fetch IO error);
no code, test or gate changed.

## Previous production state (0.12.6)

0.12.6 adds `app-storage`, a metadata-only report of four known WhatsApp
containers and saved Screen Studio projects under explicit roots (#80).
All findings are informational; it reads no message contents and creates no
cleanup authority. Scope and frozen acceptance: `docs/specs/app-storage/spec.md`.
Source: `13ccd96b21ab3e03e85e713c19a7a83d8c52bbc1`, tree
`456fd42cdae5db6009641dd4eb707649e1739537` (#81 synchronizes the fuzz lock).

Immutable `v0.12.6-beta2` and stable `v0.12.6` (tag object `9a6626f`, published
2026-11-02T21:19:44Z) carry the same ZIP, SHA-256
`013a8d434ddf75a479a9d36b7c3891e77ecdae84e11139aff7075c87a08d54d4`.
Both pass `verify-live.sh`. Homebrew tap
`206e03bdca9e8dfb4a57d19ed8060320f1769955` publishes 0.12.6; the sole visible
`/opt/homebrew/bin/devtrim` matches the beta/stable binary SHA-256
`c4fd3fc265e72f1c787107885e0073d5d39e50a0d608265ed07a15b0a59afcf7`.
Canonical production release and Homebrew audit/upgrade/test completed successfully.

Owner-authorized Astra independent code acceptance is PASS8/8, with 147 authored
files reconciled to full reading evidence; published-artifact acceptance is
PASS4/4, including real binary cases, tamper rejection and three actual foreign
device boundaries. Security gates are WAIVED solely for the existing developer
video advisory GHSA-g3hv-75wg-m249 through 2026-11-30; no acceptance waiver.
Exact-main CI41508214505 passed on its single retry after an isolated PTY timeout;
no code, assertion or deadline was changed. Beta1 published nothing after its
fuzz lock drift was caught. Both lockfiles and the actual compiler now have an
explicit pre-tag check documented in AGENTS/CLAUDE.

The landing closeout targets verified stable 0.12.6; post-merge served-byte proof
is required before delivery. Story: `memory/2026-11-02.md`. Keep the cited receipts
in `.scratch/app-storage-delivery/` and `.scratch/security-gate/13ccd96b21ab3e03e85e713c19a7a83d8c52bbc1/`.

## Previous production state (0.12.5)

0.12.5 fixes the three problems the owner reported: sizes are bytes on disk
(allocated blocks, hard links once, as `du` counts), `devtrim history` says
when it cut the list (`truncated`), and the apply JSON carries per-item
`results` joined by the exact path (#77, #78). Story: `memory/2026-11-02.md`.
Main `0c761f8c55cbb88db77d8f9383a67dd22c989bd8` (tree `798791f`), content gated
at `43db6bd` (staging and production WAIVED: GHSA-g3hv-75wg-m249 only;
independent acceptance pass: four Sol split readings of tree `090ab2f` plus the
delta's verifier). The owner's `gate:independent-acceptance` waiver (to
2026-11-08) cleared #77's merge only. Immutable `v0.12.5-beta1` (tag object
`1efd589`) and stable `v0.12.5` (tag object `d931abc`, published
2026-11-02T05:52:27Z) carry the same ZIP (SHA-256
`4c090d805ec96384ec224d11bc25c87f024cd5c4e17f969586090489e9df0600`); both pass
`verify-live.sh`. Homebrew (tap `3a80cc3`) upgraded 0.12.4 -> 0.12.5;
`/opt/homebrew/bin/devtrim` is the sole visible binary (SHA-256
`d7ee70a7e9cdc7637e5113446020b645db8686a878938885516b6b7d92af75ff`). Proof:
`verify.sh offline` and the extra gates on `4759093`
(`.scratch/verify-0.12.5/`), mneves-verify (Sol) PASS, Sol autoreview
scoped-clean on each delta, CI 41384187082 (main). Follow-ups: H-1, N-1, N-3
and the npm 12 empty-HOME query (journal); the GHSA waiver fails the video gate
on 2026-12-01 unless removed first.

## Previous production state (0.12.4)

0.12.4 ships no binary behaviour change: the 24 s demo film and its checks
(#68, #69), the CI changes (#70 faster runs, #71 PR-scoped planted
violations and MSRV, #72 the policy's own step and checkout keys pinned) and
the version bump (#73). Story: `memory/2026-10-31.md`, `memory/2026-11-01.md`.
Main `ef4c96e815b5f7e23094084b9bf22ed51e391f12` (tree `96d2b07`), content gated
at `29b0eb7` (staging and production WAIVED: GHSA-g3hv-75wg-m249, owner waiver
until 2026-11-30, reused by tree; independent acceptance Sol pass). Immutable
`v0.12.4-beta1` (tag object `eba1f1b`) and stable `v0.12.4` (tag object
`6ca77c2`, published 2026-11-01T19:27:46Z) carry the same ZIP (SHA-256
`1a8d195505f568a51cc81aeac744595d5fd7c29ff882678a53bab35a9bceba28`); both pass
`verify-live.sh`. Homebrew (tap `eff4a93`) upgraded 0.12.3 -> 0.12.4;
`/opt/homebrew/bin/devtrim` is the sole visible binary (SHA-256
`06fd8a5dc175bd24c7a6393dc4d76bff90c6505099bd4d8ba80af397bb13faef`). Proof: all
local gates on `d2cfeae`/`29b0eb7` (`.scratch/verify-0.12.4/`), Sol autoreview
scoped-clean on the branch and on `ef4c96e`, CI 41331531967 (PR) and
41333554115 (main). The first beta attempt stopped at "commit all changes"
before tagging (untracked `docs/handoffs/`, parked in `.scratch` for the run).
Follow-ups: HN4 (release policy step outside `publish`'s needs closure is
accepted), HN3 (runner rewrite stays a review obligation); the GHSA waiver
fails the video gate on 2026-12-01 unless removed first.

## Previous production state (0.12.3)

0.12.3 fixes `optimize --task launch-services` for macOS 27 (`lsregister -gc -r
-f -apps local,user`, danger 3) with a contract test against the installed
tool's `-h`, links stable 0.12.2 from the landing page, and replaces the raw
video `npm audit` with `scripts/video-audit.py` and dated GHSA waivers. Story:
`memory/2026-10-30.md`. Main `543ee4c17dfd3479897c5d46f6cd3ca997cab93f` (tree
`4ae941a`), content gated at `e8f4141` (verdict WAIVED: GHSA-g3hv-75wg-m249,
owner waiver until 2026-11-30, reused by tree). `v0.12.3-beta1` (main
`343f393`) stopped in the hosted video gate and published nothing. Immutable
`v0.12.3-beta2` and stable `v0.12.3` (tag object `26bd3b2`, published
2026-10-31T12:39:57Z) carry the same ZIP (SHA-256
`38df5156b33c5518bab864477927f3c86099fcce22088ccd1236b6b5e48796b8`). The local
release.sh died with the session after pushing the tag; the hosted run
(41199350646) passed, then `verify-live.sh 0.12.3` and `update-homebrew.sh
0.12.3` ran by hand. Homebrew (tap `a3c2cb2`) upgraded to 0.12.3;
`/opt/homebrew/bin/devtrim` is the sole visible binary (SHA-256
`ad58f46fdc95f13727daceb864903f5e9b7b3841964876034c980f557b45285e`). Proof: all
gates at `e8f4141` (`.scratch/verify-0.12.3/gates-e-summary.log`), autoreview
scoped-clean, mneves-verify (Sol) round 3 PASS after round 2 FAIL
(`.scratch/verify-0.12.3/sol-verify3/`). The waiver fails the video gate on
2026-12-01 unless removed first. Not run for real: the Launch Services apply
(it would change this Mac's database).

## Previous production state (0.12.2)

0.12.2 closes the 0.12.1 follow-ups the owner asked for on 2026-10-30 ("do it
all"): bare `~` roots, the home-root warning, `applied: false` when the journal
is unwritable, `verify-live.sh`, the gate verdict in the tag, hash-only CSP for
styles with `csp.py`'s own tokenizer, and the manual fixes. Story and evidence:
`memory/2026-10-30.md`. Main `702d0959b18d3e9291add7369cb6d8a47a486339` (tree
`ec4c0b4`), content reviewed and gated at `2feb6df` (gate reused by tree).
Immutable `v0.12.2-beta1` and stable `v0.12.2` (tag object `e44a357`) point at
that commit and carry the same ZIP (SHA-256
`06c03a06d881a5edf790aeaee78a0c9ec4ca31c7dacc89bd5841ed4bb58603c7`). The
production publish job failed once with a GitHub API HTTP 500; with no release
created and main unchanged it was rerun (`gh run rerun 41119216014 --failed`)
and passed, then release.sh's tail (verification, `update-homebrew.sh 0.12.2`)
ran by hand. Homebrew (tap `f5f15de`) upgraded to 0.12.2;
`/opt/homebrew/bin/devtrim` is the sole visible binary (SHA-256
`2f1e2e7e75d629d7ed40d4682b56d415b2ffa281966cbc5781be938a4894592f`).
Proof: all gates at `2feb6df` (`.scratch/verify-0.12.2/gates-2feb6df-summary.log`),
mneves-verify (Sol) round 9 PASS after round 8 FAIL
(`.scratch/verify-0.12.2/sol-verify9/verdict.md`), autoreview clean, security
gate PASS staging and production (`.scratch/security-gate/702d095…/`, reused
from `2feb6df…`). Release CI and beta were not skipped: release.sh requires
them. Known defect found during verification: `optimize --task
launch-services` exits 64 on macOS 27 (`lsregister` lost `-kill`/`-domain`),
fixed in 0.12.3. npm 12 refuses `config get cache` for a path containing a
UUID ("protected"); devtrim fails closed for the npm cache only.

## Previous production state (0.12.1)

0.12.1 is the owner's 2026-10-29 request: a full source audit of 0.12.0, its
fixes with failing-first proof, a TUI review, the landing-page redesign around
real devtrim screens, and production. Story and evidence: `memory/2026-10-29.md`.
PR #61 squash-merged to `94ec37a7f44585162bd16ad00cbae6c3de1093aa` (tree
`6f1d253acba34ca46b90d6251f6cd68049d8c78f`); main CI passed. Immutable
`v0.12.1-beta1` and stable `v0.12.1` both point at that commit, and production
reused the beta ZIP byte for byte (SHA-256
`53f768799b9a98c1c96d24668cb034743fb6886552ee6a455fbdde2cc96533e5`). The beta
artifact's checksum and attestation verified, and the PTY TUI and read-only-view
suites passed against its binary. Homebrew (tap `1cb0b31`) upgraded 0.12.0 →
0.12.1 and ran its test; `/opt/homebrew/bin/devtrim` is the sole visible binary
and is byte-identical to the beta executable (SHA-256
`0979dae301e6c019d5ddf660c58c20252a4f7d50b7b3464399fbc0e367527630`).
Proof: full planted-violations 213/213 locally and in CI; mneves-verify (Fable)
round 1 FAIL on missing end-to-end tests, corrected, round 2 PASS 7/7
(`.scratch/verify-0.12.1/r2/verdict.md`); autoreview (Astra, P0–P2) clean on the
release diff; security gate PASS for staging and production
(`.scratch/security-gate/94ec37a…/`, reused from `fa849fb…`; its work logs were
removed during cleanup, the verdict records remain). Gate plan items P-01 to P-05
(verdict in the tag message, a scripted live check, security.txt, local tool
versions, a repo `.gitignore` for `.scratch/`) are open for the next release. The
site serves the main checkout byte for byte over HTTPS with its CSP. The next
source section is 0.12.2.

## Previous production state (0.12.0)

0.12.0 ships the 2026-10-17 dashboard feature plus the owner's 2026-10-18
journal/tooling/documentation hardening scope; story in
`plans/015-html-dashboard.md`, `memory/2026-10-17.md` and `memory/2026-10-18.md`.
Tag `v0.12.0` points at `01bbd3e9b8f1e8e36bf4694d036a6fba244f72cf` (tree
`4b5507c898af4e4b70f3d381f1188dfb8039b122`), produced by squash-merging PR #50,
#51 and #52 onto the reviewed candidate. Immutable `v0.12.0-beta1` and stable
`v0.12.0` both point at that commit, and production reused the beta ZIP byte for
byte: both releases carry SHA-256
`ffd3275d20020c3fe689ed2ec0103a54989cdb5d1a278eded032fabacc81dc47`, selected by
the hosted "Select verified beta artifact" job. Attestations verify signer
workflow, source digest, tag and a hosted runner; a tampered ZIP and a wrong
source digest both fail. Homebrew upgraded 0.11.0 → 0.12.0 and ran its test;
`/opt/homebrew/bin/devtrim` is the sole visible binary, reports 0.12.0 and is
byte-identical to the beta executable (SHA-256
`cfbeb9fea4e0834bcab43f3e8789016665615e1eafa138d571cbc645af59619c`). The PTY TUI,
read-only-view and dashboard suites pass against the downloaded beta, and an
isolated-HOME fixture scan with `active_days = 1` offers exactly its
`node_modules` and `.next` (200,038 B and 400,000 B, action trash) with no
errors. Gate records: `.scratch/security-gate/01bbd3e9…/` (staging PASS,
production PASS, reconciled from `.scratch/security-gate/c3936e93-tree-4b5507c/`).
The only release-level waiver remains the 50 ms page-load gate. The landing page
links stable 0.12.0; the next source section is 0.12.1.

## Previous production state (0.11.0)

0.11.0 is the owner's 2026-10-16 request: a full source review, its fixes,
what was missing, a test suite cut to the tests that guard something, docs,
site and production. Story and evidence: `memory/2026-10-16.md`; review and
gate evidence in `.scratch/review-014/`, security gate records in
`.scratch/security-gate/d3e8691…/` (staging PASS, production WAIVED for SEC-21
until 2026-11-30: the credential-compromise runbook goes into SECURITY.md in
the next release).

PR #37 squash-merged to `d3e86910c2e1e7e456af059709fccf871e631cf8` (tree
`5ebe5047…`, the audited tree). Main CI `38949721395` passed. Immutable
`v0.11.0-beta1` and stable `v0.11.0` both point at that commit; production
reused the beta ZIP byte for byte (SHA-256
`c12d1f898918c59108e9ac2edfa801da7a398de730fae3ce84352b4d2d3baf4f`, checked with
`cmp`); attestations verify tag, source digest and a hosted runner, and a wrong
digest fails. Homebrew tap `38d82f8`; `/opt/homebrew/bin/devtrim` is the sole
binary, reports 0.11.0 and is byte-identical to the beta executable; the PTY TUI
and read-only-view suites pass against the downloaded and the installed binary.
A read-only live scan with the beta exits 0 with no errors (0.10.9 failed
`node-modules` and `artifacts` on this Mac) and offers 20.75 GiB.

Waived and not PASS: the 50 ms page-load budget (load p50 52–60 ms, LCP p50
72–88 ms under load). The landing page linked stable 0.11.0 until 0.12.0
shipped.

## Previous production state (0.10.9)

Plan `plans/013-adversarial-review-fixes.md` scopes five confirmed fixes:
absolute decoded build CWDs, complete bounded retained Trash ownership,
cumulative TUI scan failures, fail-closed Data-volume metrics, and excluded
project-root namespaces. Source and packaged documentation identify 0.10.9;
the preceding 0.10.8 work shipped with this release rather than separately.

The main session witnessed regression failures before the fixes. The full Rust
suite passed 508 tests, and fresh-context Astra black-box acceptance passed
all five bug criteria. Fuzzing, fresh audits, secret scans and video gates passed.
Rust 1.88 also passed all 508 tests. Optional page timing budgets failed with
the corrected measurement tool. Split mutation proof accounts for all 149 cases
and 150 tagged assertions; the local single full run failed its unchanged
rebuild deadline. The unchanged unified gate subsequently passed on PR #30,
merged main, beta and production. Details of the earlier local checks remain
in `memory/2026-10-08.md`.
The final measurement collected 120 valid samples after the mutation workers
finished; all four page/viewport combinations still failed the unchanged 50 ms
budget. The owner explicitly waived that timing release gate and instructed us
to ignore the blocked external review export on 2026-10-09. Neither waived
check is reported as passed.

PR #30 was squash-merged to `adbadf498bcc6fad7bd0d514221bf87ef956df77`;
its file tree matched reviewed commit `93e2cf4` exactly. PR CI `37882176303`
and exact-main CI `37883840310` passed. Immutable `v0.10.9-beta1` and stable
`v0.10.9` point at that merged commit. Hosted release runs `37885234145` and
`37890552663` passed every non-waived gate, including all 150 mutation
assertions and five bounded fuzz targets. Production skipped rebuilding and
reused the beta ZIP byte for byte, independently checked with `cmp` and SHA-256
`b273e1527f4ca872ee58799e1edec8b554bfc8025f33c5ea10778ddce4cc7bcf`.
Both immutable release manifests and source/workflow attestations verified;
a deliberately wrong source digest was rejected for the expected mismatch.

Homebrew tap `9c7bdea4fa8a6add5d2fc84e3e2aa24a0da597a9` publishes that URL
and checksum. Strict online audit, upgrade and formula tests passed.
`/opt/homebrew/bin/devtrim` is the sole visible binary and reports `0.10.9`;
its bytes match the downloaded beta executable. Both the downloaded beta and
the installed binary passed real PTY TUI and read-only-view suites against
disposable homes. Evidence is retained in `.scratch/review-013/` and
`.scratch/verify-013/`; the delivery journal is `memory/2026-10-09.md`.
The landing page now links stable 0.10.9; `0.10.10` is the next Unreleased
changelog section. Cargo and both lockfiles remain at released version 0.10.9.

## Previous production state (0.10.7)

Production is verified. `v0.10.7-beta1` and `v0.10.7` both point at `0b71b18`;
production reused the beta archive byte for byte (ZIP SHA-256
`6e00356ae6d44b314afc826e0877773846b0c8e774a16de94e97365d1a5a4a38`) and is
immutable. The downloaded beta passed checksum, attestation (source `0b71b18`,
the beta tag, a GitHub-hosted runner; a wrong source digest fails), the PTY TUI
suite and read-only views run from the download path, and a live read-only
`scan` (exit 1 only for the known unreadable Berlin `.fseventsd`). Homebrew
installs and tests 0.10.7 as the sole visible `devtrim` (tap `e11eaf5`).

0.10.7 makes every TUI action key explain itself (Scan everything names the
category view that can act, "b, then 2 (caches)"), names what the next `A`
does in the footer, explains the menu badges, fits every footer line at 64×18,
and gives the Codex-release tests an injected `lsof` probe. Story in
`memory/2026-10-04.md`.

## Previous state (0.10.6)

Production is verified. `v0.10.6-beta1` and `v0.10.6` both point at `b8a6468`;
production reused the beta archive byte for byte (ZIP SHA-256
`3cee0095a10508b43a46ee9d95f87c1aff7f522c64017f9cf5a57b8809923d2b`) and is
immutable. The downloaded beta passed checksum, attestation (source `b8a6468`,
the beta tag, a GitHub-hosted runner; a wrong source digest fails), the PTY TUI
suite run from a long download path, read-only views, and a live read-only
`scan`. Homebrew installs and tests 0.10.6 as the sole visible `devtrim` (tap
`bc9084e`, closed out with `scripts/update-homebrew.sh` after the release
script's local watch was killed; the hosted workflow itself succeeded).

0.10.6 adds `trash-empty --only-devtrim` (journaled Trash identity), per-folder
DerivedData liveness while Xcode runs (age gate plus Xcode's open files judged
by device), the Homebrew cache split around Git clones, `.cxx`,
`.terragrunt-cache` and Nuxt `.output` with a Terraform-state guard, and error
counts apart in totals. Story in `memory/2026-10-03.md`.

## Previous state (0.10.5)

Production is verified. `v0.10.5-beta1` and `v0.10.5` both point at `57bfb08`;
production reused the beta archive byte for byte (ZIP SHA-256
`1a6f5f724ccf34041ff74adea956d1dc04c153e955a18615712b79fc93e14ac3`) and is
immutable. The downloaded beta passed checksum, attestation (source `57bfb08`,
the beta tag, a GitHub-hosted runner; a wrong source digest fails), the PTY TUI
suite run from a long download path, read-only views, and a live read-only
`purge` on this Mac. Homebrew installs and tests 0.10.5 as the sole visible
`devtrim` (tap `bd839e2`).

0.10.5 contains each project-scan failure to where it happened: an unreadable
folder and a failing repository are error findings that block only themselves;
a new repository (no commit object) is skipped and named; a `node_modules`
needs a `package.json` beside it. Four autoreview rounds hardened the
new-repository check; independent black-box verification (GPT-6, fresh context)
passed on the final binary. Story in `memory/2026-10-03.md`.

## Previous state (0.10.4)

Production is verified. `v0.10.4-beta1` and `v0.10.4` both point at `a5dc366`;
production reused the beta archive byte for byte (ZIP SHA-256
`85deb2054d5c1fb3a42936f7564f64b6b90e7cbe4dec34f7e7d27a53bceff4d4`) and is
immutable. The downloaded beta passed checksum, attestation (a wrong source
digest fails), the PTY TUI suite, read-only views, and the black-box
roots/build-output script. Homebrew installs and tests 0.10.4 as the sole
visible `devtrim` (tap `74b875e`).

0.10.4 splits `retain_days` (agent history, installers) from `active_days`
(project build output), adds `~/.codex/worktrees` to the default roots, and
skips orphaned linked worktrees instead of failing the category. The owner's
config is `active_days = 3` with default retention (30). Story and reviews in
`memory/2026-09-28.md`.

## Previous state (0.10.3)

Production is verified. `v0.10.3-beta1` and `v0.10.3` both point at `f642f8a`;
production reused the beta archive byte for byte (ZIP SHA-256
`ba9d3cbeba536d5c6856f4fc9a15216bbdb8a35ed28f435cbd550097c5d7e512`) and is
immutable. The downloaded beta passed checksum, attestation (source `f642f8a`;
a wrong source digest fails), the PTY TUI suite, read-only views, and the
black-box roots/build-output script. Homebrew installs and tests 0.10.3 as the
sole visible `devtrim` (tap `d1a9508`).

0.10.3 scans the existing conventional project folders by default and names
the roots in every human preview, keeps a `node_modules` inside its repository's
build output with that output, and stops test fixtures leaking under `target/`.
The story, reviews, and the open owner decision (agent worktree containers as
default roots) are in `memory/2026-09-27.md`.

## Previous state (0.10.2)

Production is verified. `v0.10.2-beta1` and `v0.10.2` both point at `43c0438`;
production reused the beta archive byte for byte (ZIP SHA-256
`ea305f1f336691786c7c7d83d207ea9264acfb4e49e9be725b38b41ba0b08360`) and is
immutable. The downloaded beta passed checksum, attestation (source `43c0438`,
the beta tag, a GitHub-hosted runner; a wrong source digest fails), the PTY TUI
suite run from its own 143-character download directory, read-only views, and
black-box fixture checks of the new purge and DerivedData protections. Homebrew
installs and tests 0.10.2 as the sole visible `devtrim` (tap `9d505e5`).

The change set, its reviews, the release evidence and the open owner decisions
are in `memory/2026-09-26.md` under "0.10.2". Its independent verifier could not
run the two `--shred` applies because the host's dcg guard matches that flag;
the Rust suite and the hosted release gates exercise those paths.

## Previous state (0.10.1)

Production is verified. `v0.10.1-beta2` and `v0.10.1` both point at `0a1a9c2`;
production reused the beta archive byte for byte (ZIP SHA-256
`61ba4571c06d988f69daba9b992979d568bdaceda2cc6ffd10d24d7d52540be6`) and is
immutable. The downloaded beta passed checksum, attestation (source `0a1a9c2`,
the beta tag, a GitHub-hosted runner), the five PTY TUI flows run from its own
143-character download directory, and read-only views. Homebrew installs and
tests 0.10.1 as the sole visible `devtrim`.

`v0.10.1-beta1` (`b0aa29a`) exists only as a tag. A push to main during its
workflow made the hosted publish job refuse, because the release commit was no
longer origin/main's head. The 0.10.0 review residual (a space in a row's last
cell) is fixed. Open items are in `memory/2026-09-26.md`.

## Previous state (0.10.0)

Production is verified. `v0.10.0-beta2` and `v0.10.0` both point at `acc53f9`;
production reused the beta archive byte for byte (ZIP SHA-256
`45bb0b41a9537a905300f5b1ae69c3f3ec9a0c1955705f9a418b25297e2f615f`) and is
immutable. The downloaded beta passed checksum, attestation (source `acc53f9`,
the beta tag, a GitHub-hosted runner), the five PTY TUI flows run from its own
138-character download directory, and read-only views. Homebrew installs and
tests 0.10.0 as the sole visible `devtrim`.

`v0.10.0-beta1` (`a8a8104`) is superseded: its detail pane cut long paths
silently. One accepted review residual remains: a space in a full row's last
cell reads as padding. The next-patch fix is to break before a space that would
take the last column. Releases 0.9.7 and 0.9.8 are recorded in `CHANGELOG.md`
and `memory/2026-09-23.md`. The story and the lesson of this release are in
`memory/2026-09-26.md`.

## Previous state (0.9.6)

Production is verified. `v0.9.6-beta1` and `v0.9.6` both point at `2d00795`;
production reused the beta archive byte for byte (ZIP SHA-256
`c52e54f2490159bb6aa6c7733b48229b731156b0dedacc1ca0d6dceab0758f69`) and is
immutable. The downloaded beta passed checksum, attestation, the PTY TUI flow
and read-only views, and failed 0 of 10 real node-modules previews at load
average 170-276 where released 0.9.5 failed 2 of 10. Homebrew installs and
tests 0.9.6 as the sole visible `devtrim`.

0.9.6 fixes a liveness probe that refused too often to be trusted. Using 0.9.5
for real, `clean artifacts --apply` refused with "lsof cwd probe exited with
status 1"; the probe reproduced at 2 of 5 runs and the released binary's
node-modules preview failed 2 of 10 times. `lsof -p` exits 1 when *any* listed
PID is gone or unreadable, and a short-lived `node` exiting between `pgrep`
and `lsof` is routine on a machine running many agents.

The fix binds each cwd to its `p` line, accepts exit 1 only when every
unreported PID is absent from a fresh `pgrep`, and looks up once any PID that
first appears in that recheck. Reviews moved it from "relax a check" to
"relax it with evidence": Security found the successor gap (a build's next
step, never looked up) and that `pgrep` hides devtrim's own ancestors without
`-a`; Spec found the new planted case could not reach its marker because
`unwrap_err` panicked first.

Lesson: a fail-closed probe that fails on benign races trains people to retry
until it passes, which is its own safety failure. Make the refusal precise
rather than rare.

## Previous state (0.9.5)

Production is verified. `v0.9.5-beta1` and `v0.9.5` both point at `d019459`;
production reused the beta archive byte for byte (ZIP SHA-256
`490e5e3d86ff3ed9edfe3847e16ae473555afee02a7010b1131993f772d88061`), the
release is immutable, and the attestation verifies against the release commit
with self-hosted runners denied. The first production publisher attempt failed
in "Revalidate publication state" on `unexpected end of JSON input` — an empty
GitHub API response, before anything was published, with `main` and both tags
unchanged — so only that job was rerun, which kept the digest-bound inputs; the
script's post-publish verification and `scripts/update-homebrew.sh 0.9.5` were
then run by hand. The downloaded beta passed the PTY TUI flow and read-only
views, and its live previews on this Mac showed the simulator disclosure, no
`.DS_Store` finding, and the corrected Docker notes. Homebrew installs and
tests 0.9.5 as the sole visible `devtrim`.

0.9.5 came from *using* devtrim on a Mac down to 1.7 GB free and comparing its
plan with what actually held the space. The tool's safety held; its picture of
the disk did not. Simulators that still work held 101 GB across 26 devices
while `clean simulators` reported nothing, because its only authority is
unavailable devices. `clean xcode` offered Finder's `.DS_Store` as a symbol
cache. The Docker build-cache preview said 4.902 GB where `builder prune -a`
removed 17.37 GB, and the VM-image note contradicted OrbStack's own FAQ.

Lesson worth keeping: **a report-only finding still changes behavior.** The
first simulator disclosure made apply refuse the plan (it carried no command
authority) and made a disclosure-only `--apply` walk 100+ GB twice, because the
CLI applies plans with nothing actionable. Both were caught by writing the
apply-path test before trusting "it's just visibility".

Second lesson: settle a vendor-accounting claim in the vendor's source, not in
one observation. moby's `DiskUsage` counts RECLAIMABLE as not-in-use *and*
not-shared, and BuildKit's `prune` skips the shared check under `All`, so the
estimate is "up to" SIZE, never "exactly".

Rejected with reasons: deleting working simulators or old runtimes (destroys
app data; runtimes here were all used within days), Playwright per-revision GC
(Playwright already collects unreferenced revisions on install), and write-bit
repair for read-only trees (no managed tree on this machine has one).

## Previous state (0.9.4)

Production is verified. `v0.9.4-beta1` and `v0.9.4` both point at `728ec4f`;
production reused the beta archive byte for byte (ZIP SHA-256
`14d759aacbd3725a46a34b095e4a638589c96531acc4f26d57b779ad32a6dce2`), the
release is immutable, and the attestation verifies against the tag with
self-hosted runners denied. The new digest handoff step ran in both hosted
workflows. The downloaded beta passed the PTY TUI flow including type-ahead
discard, the read-only views, and end-to-end checks that a hostile
`.git/config` runs nothing during preview (with a plain-`git` control that did
run it) and that `trash-empty --apply` refuses without consent. Homebrew
installs and tests 0.9.4 as the sole visible `devtrim`.

A whole-codebase review found the two things this tool must never do — act
during a *preview*, and act on a screen nobody read — both reachable. A dry-run
scan ran programs named by a scanned repository's `.git/config`
(`gpg.program` through `log.showSignature`, a promisor remote's `uploadpack`
through a lazy fetch), and TUI keys typed during a scan approved a permanent
plan that was never displayed. Both were reproduced end to end, fixed, and are
now proven by fixtures that arm exactly one path each, with positive controls.

The same pass found `trash-empty --apply` bypassing the shared confirmation, a
Trash acknowledgment measured over a different set than the plan, a
check-then-rename restore that could overwrite a recreated file, clap errors
carrying bidi controls from argv, `lsof` display escapes defeating liveness,
DerivedData liveness blind to Xcode.app builds (`SWBBuildService`, observed with
`Xcode` as parent), and a release publisher attesting an artifact bound only by
name. `release-policy.sh` passed with `write-all` and friends; it now reads
permissions from parsed YAML because line matching kept missing spellings.

Staleness had a false-positive shape nobody had tested: an old project cloned
today read as stale because only HEAD's commit date counted. Activity is now the
newer of HEAD's commit date (read on its own) and the newest HEAD reflog entry.
The first version read the commit date *through* the reflog walk; autoreview
showed the newest entry need not name HEAD.

Process that worked: three Claude reviewers plus a correctness hunt plus a Codex
autoreview of the entire tree (a synthetic commit adding the tree onto an empty
root, in a frozen clone), then autoreview on the fix diff, one rerun,
scoped-clean. Every reviewer found something the others did not; the Codex pass
independently confirmed the git-config execution. `planted-violations.py` went
from 6 to 12 proven boundaries.

Environment lessons: the host ran at load average 160–460 from other sessions,
which made a 5-second test module take 318 s and once made a planted mutant
"fail to compile" without saying why — the gate now prints the compiler tail.
A PTY test home under the system temp dir resolves into protected
`/private/var`, so apply there is refused; use the build directory.

## Previous state (0.9.3)

0.9.2 made deletion evidence a required field — and shipped an entry whose
evidence was false. `~/Library/Caches/gh` was described as the GitHub CLI's
cache; go-gh resolves that to `$XDG_CACHE_HOME/gh` then `~/.cache/gh` and never
to `~/Library/Caches`. Verified here: `XDG_CACHE_HOME` unset, `~/.cache/gh`
present, `~/Library/Caches/gh` absent. The entry had carried that authority
since 0.9.1 on the strength of its name. It is gone; gh's real cache is listed
with evidence that states the resolution order.

That is the lesson worth keeping: **requiring evidence does not make the
evidence true.** The mechanism worked exactly as designed while one of the
strings it forced me to write was simply wrong. Only a review that went and
read the vendor's source caught it.

Three further rounds each found the claim running slightly ahead of the
mechanism: a doc saying "proven below" applied to three tests when one had
assertions; those assertions checking the const helper rather than the loop they
sat in; and `every_agent_entry_carries_evidence` holding two loops where only
one was planted. `planted-violations.py` now carries six cases — two deletion
boundaries and four per-list evidence loops, markers kept mutually
non-prefixing — and the gate leaked 558 MB per early failure until cleanup moved
into a `finally`.

Process note: the 0.9.2 release attestation (`DEVTRIM_AUTOREVIEW_COMMIT`) was
given without running autoreview. Running it afterwards is what found all of the
above. An attestation gate is worth exactly what the attestation is worth.

## Previous state (0.9.2)

Two lessons that had lived only as prose are now structural. Evidence is a
required field: `safety::DeletionEntry` and `HistoryRoot` carry it, so a new
deletion-list entry without justification does not compile, a blank one fails a
const assertion, and a test names the offending path. Six entries had already
reached a release on the strength of a directory *name*; that specific mistake
can no longer be made quietly. What the field cannot do is judge whether the
cited source supports deletion — that stays review's job, and the standard says
so rather than implying the gate is stronger than it is.

`scripts/tests/planted-violations.py` answers the sharper failure: this repo
shipped a symlink-refusal assertion that could not fail, and nothing noticed for
several commits. The gate breaks each guarded branch on a throwaway copy and
requires the *tagged* assertion to fail, rejecting a mutant that does not
compile, selects no test, or fails elsewhere. Deleting the symlink branch is
deliberately not the mutation — the file-type check below also rejects a link —
so it makes a symlink positively eligible instead. Two fixed cases, ~14 seconds,
wired into `verify.sh offline`, CI and the read-only release job, with
`release-policy.sh` requiring all three and forbidding a fourth in the
credential-bearing script.

The plan came from GPT-6 Astra, which usefully argued *down* a broad
`cargo-mutants` gate (its "caught" means any test failed, not the intended one),
an evidence framework, and new gates for the regenerable paths. Every guard was
proven by breaking what it guards: E0063, a const-evaluation panic, the named
path, MISSED, ERROR, and the policy failure.

## Previous state (0.9.1)

0.9.0 justified every closed-list entry by what its directory was named. 0.9.1
checked all fifteen load-bearing claims against the vendors' own documentation
instead. Nothing was contradicted — no rule called a directory safe to delete
when it is not — but two entries rested on no source at all and are gone:
`~/.claude/downloads`, which Anthropic documents nowhere and which was empty
everywhere it could be examined, and `~/Library/Caches/claude-cli-nodejs`, which
holds per-project MCP diagnostic logs that nothing regenerates. `.codex/cache`
stayed, with its comment walked back to say it rests on direct inspection rather
than on a vendor source that does not exist — applying the standard to one
directory and exempting the next is the inconsistency the release existed to
remove.

Three review axes then found what the gates could not, and all of it was in the
tests rather than the binary. A symlink-refusal test had been silently disarmed:
its fixture sat under a root retired during 0.9.0 review, so the scan never
reached the symlink check and deleting that check would have left the suite
green. SECURITY.md still documented the corroboration rule removed with that
same root. And fixing those removed the only assertions guarding the
"`projects` and `jobs` are never roots" boundary, so that sentence is now
executable — asserted in both directions, because an *ancestor* entry like
`.claude` would have passed a downward-only check while making both trees
deletable. Each new assertion carries a planted-violation proof.

0.9.0 had also made every category fail-closed on an unreadable timestamp when
only the age gate reads one; `dir_stats` reports the gap now and lets the
staleness caller be the one to refuse.

The durable lesson, across eleven review rounds: the enforcement was never the
problem. Every single defect was in what the closed lists contained, or in a
test that asserted a count where it should have asserted a reason.

## Previous state (0.9.0)

A tenth category, `agents`, covers coding-agent storage in two tiers. The split
is the whole design: a regenerable cache costs a re-fetch, a session transcript
costs the transcript, and one danger score cannot honestly describe both. The
history tier is age-gated on the newest *regular file* in the subtree, because a
directory's own mtime moves on creation and on removal — a store restored from
backup would otherwise read as permanently active. Codex nests sessions as
`<year>/<month>/<day>`, so `HistoryRoot::depth` makes the day directory the
unit; waiting for a year to go stale would never offer the current one.

Two stores were measured and left out rather than shipped. `.codex/lanes`
produced 558 findings for 0.25 GB against the development machine — a preview
nobody can read is not a preview, and the natural unit is a lane, which the
on-disk naming does not express. The paste cache has the same shape and is worth
2 MB. Dropping both took the category from 592 findings to 34 for 2.51 GB.

`~/Library` is still protected wholesale. `safety::MANAGED_LIBRARY_CACHES` is the
closed carve-out for its `Caches` subtree and is read by both the protection
boundary and the cache category, so the two cannot drift into previewing a path
the sink refuses. The XDG spellings of tools that use the platform location on
macOS were removed rather than listed twice: two findings sharing one label read
as a duplicate, not as two places.

Three independent review axes each found something no gate could. The standards
axis: `metadata.modified()` failing silently would have let a subtree read older
than it is, so an unreadable timestamp now refuses instead of abstaining; `clean
agents` had no CLI-level test; a negative assertion about `include_files` had no
positive control. The spec axis: the docs claimed VS Code and JetBrains *logs*,
which live under `Application Support` and `Logs` — the claim was narrowed
rather than the boundary widened.

The independent model review found the one that mattered. Claude Code stores its
auto memory at `~/.claude/projects/<project>/memory/`, and keys memory by
repository root while keying transcripts by working directory — so a project
directory can hold memory and no live transcript, go stale, and be deleted. The
directories exist on this machine; the category would have destroyed them. The first
fix narrowed the unit to session-shaped entries; a later pass retired the root
outright, for the reason recorded below. The same
review showed a shell snapshot is not a cache — it is written once per session,
sourced by every later shell call, and never rewritten — so both snapshot
directories moved to the age-gated tier; and that `Caches/JetBrains` is the IDE
*system directory* holding the non-regenerable `LocalHistory` store, so it left
the carve-out entirely.

The lesson is the one this repo keeps relearning: the enforcement was sound in
all three cases. What was wrong was what the closed lists contained.

Running it for real against a full disk then found what no test had. `caches`
apply stopped at the first refused finding, and the `uv` cache — permanently
unremovable because a source distribution inside it carries its own `.git` —
sorts first, so it blocked all eight remaining caches and reported zero while
4.56 GB sat there. Apply now continues and records every failure. The same run
showed two more roots failing the ratio rule: `.codex/.tmp` gave 324 findings
for 0.07 GB and `.claude/file-history` 123 for 0.10 GB, so both left the list
alongside lanes and the paste cache.

Two confirming passes then found three more, the same defect class repeating.
`~/.claude/jobs/<id>` is the background-session supervisor's state, not job
output: a pinned session is kept alive while idle, so an idle stretch past the
window would delete a directory a live process owns — and `pins.json` sits right
there recording it, which is the tell that a closed category has gone one
directory too far. Dropped. `Agents::apply` still carried the `break` that the
same commit removed from `Caches::apply`, so one resumed session abandoned every
later finding, contradicting the "falls out of the plan" promise in three
documents. And `Caches/deno` is `DENO_DIR`, and `location_data/<hash>/kv.sqlite3` holds
every default-path `Deno.openKv()` database with `local_storage` beside it.
Dropped. A fifth pass then retired `~/.claude/projects` outright: narrowing the
unit to session-shaped entries protected `memory/`, but Claude Code retains a
Desktop- or Cowork-originated transcript at any age and nothing in the filename
says which — so age was never evidence there, and telling them apart would mean
reading transcript contents, the same shape that disqualified `jobs`. It
returned 0.00 GB here, so the trade was easy. Its `require_session_shape`
machinery went with it.

The pattern across all of them — JetBrains, deno, the project
directories, and the job supervisor state — is that a directory named like a cache is not thereby a cache, and
only reading what a tool actually stores inside it settles the question.

That session reclaimed 36 GiB on the development machine (11 GiB free to 47),
with `active_days` lowered to 10. The largest remaining item is the OrbStack VM
disk image at 45.1 GB, which devtrim reports and deliberately never touches.

## Previous state (0.8.2)

Scanning is concurrent: ten categories on scoped threads joined in registry
order, proven equivalent rather than assumed. Over a fixed 25-repository corpus
the parallel binary and the released 0.8.1 serial binary produce the same
SHA-256, and twelve consecutive parallel runs produce that one digest.
Exactly-once probing survives — still one `git log` per repository per scan —
because each repository's observation is an `Arc<OnceLock<..>>` cloned out from
under the mutex, so no lock is ever held across a subprocess.

The suite lost roughly 250 lines of duplicated and vacuous tests and now runs in
about half the wall time. Two independent review axes then found what no gate
could: the home root had lost its only protection assertion when a test was
deleted, and the pathless forged-command payload disappeared when tests were
collapsed into loops. Both are restored with positive controls that fail when
the production branch is deliberately broken.

The deletion sink now has an adversarial test. A mutator thread swaps the target
with a symbolic link to a bystander while the sink runs; the bystander survives
every interleaving across sixty loaded runs. Its assertions took three attempts:
both "no quarantine leftover" and "the leftover is a directory" are false under
a hostile mutator, because declining to move an entry back over an occupied name
is the safe outcome, and the leftover may be the mutator's own symlink.

## 0.8.1 production release

The user authorized production deployment after source delivery. Immutable
`v0.8.1-beta1` and `v0.8.1` both point to
`6fa2c8d04b55b374d286ba40db4eba7cdea08826`; hosted runs `33939147875` and
`33940354222` passed every release gate. Production reused the beta archive
without rebuilding. Both release and artifact attestations verified; the ZIP
SHA-256 is `5cc59b980bd034aa9e3bc602e558078a7f94a7887a6265c92a45fef952a5cc2d`.
The downloaded binary passed isolated TUI and read-only-view checks. Homebrew
tap commit `70a8b1a` publishes 0.8.1; audit, upgrade, formula tests, and the sole
visible `/opt/homebrew/bin/devtrim` version check passed. The landing page now
targets 0.8.1 and the changelog opens 0.8.2 Unreleased.

## 0.8.1 audit completed

The requested audit plan, decisions, sources and evidence are in
`agent_planning/archive/devtrim-audit.md`. The user approved integrating the existing
Rust/video edits and sending the diff/context to OpenAI for GPT-6 Astra
autoreview. Source version and both Cargo locks are 0.8.1; no release or tag
is part of this source-delivery task.

Hugging Face cleanup now targets only `hub`, preserving authentication state.
One preview shares process/Git observations, including failures; apply probes
again. Installer eligibility uses one metadata read, and read-only dashboards
avoid idle redraws and offscreen formatting. Redundant wrappers, duplicate
parsing/geometry and unused video scaffolding were removed or consolidated.

Rust 1.98.1 and MSRV 1.88.0 each pass 212 unit tests and 56 CLI tests; the one
ignored unit is a helper process covered by its parent test. The full offline
helper, arm64 release build, all five 60-second fuzz targets, fresh dependency
audits, secret scanners, independent Standards/Spec review, desktop/mobile
manual QA and video gates pass. The new terminal driver exposed and fixed a
partial-frame synchronization race without relaxing the quit deadline.

Baseline/candidate JSON is identical on the 32,180-entry scan corpus and
5,000-installer corpus. Host load above 260 on 18 CPUs made latency comparisons
unreliable; no speedup percentage is claimed. The benchmark harness refuses
such timing. P3 autoreview identified one missed post-run load guard; its
red/green regression passes and the confirming full source review is clean.
The generated video is independently verified because autoreview cannot
inspect binary diffs. All accepted findings and source-delivery gates are closed.

## Project environment

The synchronous Rust CLI includes the Ratatui/Crossterm interface. The native
Rune companion reads through `devtrim::engine` and invokes the CLI to apply.
The manual and landing page are static HTML. The demo and historical brag
films have separate npm projects. `scripts/verify.sh` selects the pinned compiler.
QA uses disposable HOME/PATH PTYs and CLI fixtures; performance uses isolated
corpora and preserved release binaries. Authorized worktrees need separate
Cargo targets and evidence paths. Commands and boundaries live in AGENTS.md.

## 0.8.0 feature baseline

0.8.0 adds the three parity commands deferred from 0.7.0, two of them narrower
than asked. `uninstall` resolves an app's bundle identifier and lists what macOS
keys to it, but cannot delete: `is_protected` refuses `/Applications` and all of
`~/Library` outside a four-entry allowlist, and widening that would weaken every
command. `optimize` is three fixed-argv tasks with `--apply` requiring an
explicit `--task`. `status --watch` samples on a worker thread.

Ten review findings, all real, mostly the same failure: a claim outrunning the
implementation. `uninstall` promised "every file belonging to an app" while
matching only identifier-named paths; group-container matching was unsound in
both directions and was removed; `optimize --apply` still bundled every task
behind one prompt; `status --watch` joined a worker that could not be
interrupted; the battery row called a failed probe "none".

## Previous state (0.7.0)

0.7.0 adds three surfaces and closes one measurement defect. `analyze` is an
interactive read-only disk explorer that measures on a worker thread and streams
results, so a directory taking minutes never freezes the interface. `status`
reports machine vitals with a health score that names the inputs it could not
read. `clean installers` reclaims stale `dmg`/`pkg`/`mpkg`/`iso`/`xip` archives
from `Downloads` and `Desktop`. Terminal styling moved to semantic tokens with a
`NO_COLOR` baseline and a `?` key reference.

Four independent reviews ran before release — security, standards, spec, and a
P3 autoreview — and every one found something no gate did. The three that
mattered most: `clean docker --apply` was fully broken because the new
report-only VM-image finding was pushed first and the apply loop refused
anything without a command authority; `status` measured the SEALED root volume,
reporting a 94%-full machine as 17% used; and the monochrome danger ladder was
defeated at the render site by `theme.bold()` while the theme's own test kept
passing because it exercises `style()`. Two of my own tests were passing
vacuously (a help-overlay assertion satisfied by the footer, a colour positive
control reading the environment).

## Archived state at 0.6.3

The remaining decisions and next steps record the 0.6.3 worktree. Likewise,
dated [handoffs](docs/handoffs/) describe their original sessions. Use
[the agent guide](AGENTS.md) for current procedures.

devtrim 0.6.3 is the immutable production release. Production reused the exact
verified beta artifact, and the Homebrew tap plus the sole visible local
installation report 0.6.3. That release closed eight evidence-backed gaps:
terminal-safe complete command actions, TUI protected-Trash filtering before
approval, fail-closed present Swift aliases, capability-scoped global flags
(including command-only `--shred` rejection), implicit-TUI JSON rejection, exact
release-version declarations, and category-specific apply authorization for
Xcode/toolchain direct children.

The then-unreleased tree extends category authorization to `node_modules`,
denies Git metadata names ASCII-case-insensitively from scan through
open-handle preflight, and aligns artifact scan/apply around the same
case-insensitive dependency-namespace boundary. Direct `.git` case variants in
Trash are warned about and left without blocking other exact items. Ordinary CI
now runs full-history Gitleaks and TruffleHog gates; Gitleaks must trip a
non-allowlisted runtime positive control before its directory reaches `PATH` or
either CI path trusts a clean result. The source landing page now targets the
immutable v0.6.3 release, but the public GitHub Pages deployment still serves
v0.6.2; no push or deployment was authorized for this worktree.

On a controlled `node_modules` corpus, devtrim and Mole 1.52.0 both found the
same 20 stale trees and excluded all 5 recent controls. Under high machine load,
15 alternating samples averaged 0.481 s for devtrim and 5.800 s for Mole; this
is a narrow scanner-path comparison, not a whole-product performance claim.

### Decisions at 0.6.3

- `uninstall` is a CONSERVATIVE REPORT, not an inventory, and must keep saying
  so. Identifier matching cannot see an app that stores data under a product
  name (VS Code's `~/Library/Application Support/Code`), and group containers
  are omitted entirely because their names come from an arbitrary entitlement —
  a suffix rule both misses real ones and misattributes others.
- A maintenance task that cannot do what its name says is omitted, not shipped
  with a warning. DNS is out because `dscacheutil -flushcache` does not clear
  the `mDNSResponder` resolver cache it would advertise.
- `optimize --apply` requires an explicit `--task`: `plan_danger` takes the
  maximum, so an unselected default lets a trivial task ride in on an expensive
  one's prompt.
- A version bump must regenerate `fuzz/Cargo.lock`, or the hosted fuzz job fails
  its clean-checkout step after running all five targets.
- `analyze` never creates deletion authority. Deletion here is always bound to a
  closed, corroborated category; an explorer that deleted the highlighted path
  would swap structural evidence for the operator's aim. Mole's analyze deletes;
  this one does not, and the README says so.
- Every remaining gap is stated in the README with its reason. An undisclosed
  gap is worse than a declared one, and that section is now what keeps
  `uninstall`'s narrowness and `optimize`'s three-task catalog honest rather
  than looking like oversights.
- `status` measures `/System/Volumes/Data`, not `/`. Only `statfs` separates the
  two: `st_dev` is identical across `/`, `/System/Volumes/Data` and `/Users`
  because of the APFS firmlink, so no metadata comparison can find that
  boundary. Memory used is `active + wired + compressed`; counting reclaimable
  inactive pages reports a healthy machine at 96%.
- A device comparison stops foreign mounts (proved on `/Volumes/Recovery`) but
  cannot stop the system/data firmlink — and should not, since that is the
  user's own data.
- Command output whose column count varies must be indexed from the END
  (`netstat -ib` link rows are 10 or 11 fields wide), and fields must be matched
  by exact key, never substring (`usec = ` ends with `sec = `).
- An aggregate is exact or refused; a top-N display list may skip a row.
- Physical removal accepts only a private `VerifiedTarget`; serialized paths
  are presentation-only.
- Git metadata matching is ASCII-case-insensitive at scanner, ownership,
  category, target-validation, and open-handle boundaries; an ordinary
  directory named `git` remains eligible.
- `node_modules` apply independently reasserts a real leaf inside its physical
  owner and rejects raw non-normal spellings, symlinked category ancestors,
  ASCII-case-insensitive Git metadata and outer dependency namespaces before
  the shared sink.
- Artifact scan and apply independently reject ASCII-case variants of the
  `node_modules` namespace; the scanner alone is never deletion authority.
- Direct Git-metadata-named Trash children remain in place with a warning and
  do not block other exact previewed items.
- Owner-reported npm and Homebrew caches are authorized only inside exact
  program namespaces and revalidated at apply.
- The structural deletion rule has positive-control tests and runs in
  pre-commit, CI, and release validation.
- MSRV is a mandatory executed gate; absence of its toolchain is a failure.
- An invariant a machine can check becomes a gate, not prose. `CODING_STANDARDS.md`
  carries only what clippy and ast-grep cannot see, as citable `S<n>` rules, and
  states each gate's blind spot so review knows where its work actually is.
- Pathname TOCTOU remains documented rather than overstated as solved.
- A production release may consume only an immutable, attested beta artifact
  from the same dereferenced commit; production never rebuilds it.
- The production release script is the sole automatic Homebrew entrypoint. Its
  idempotent closeout re-verifies the immutable artifact, updates only the tap
  formula with a normal push, locks local validation to that commit, and proves
  the existing sole `/opt/homebrew/bin/devtrim` installation. Beta skips it.
- Actionable size measurement, Docker size parsing, and config schema parsing
  fail closed; partial or ambiguous inputs never become cleanup authority.
- A failed final-tag workflow never moves the tag. Recovery may publish the
  already verified beta bytes manually, then fixes the workflow on `main`.
- Every human apply states the data-loss risk. `-y` skips normal y/N only;
  `--yolo` skips interactive prompts, but operation-specific acknowledgments
  such as `trash-empty --confirm=<gb>` remain mandatory.
- Aggregated sizes saturate instead of wrapping, and measurement errors fail
  closed before they can lower a danger score or authorize mutation.
- The TUI is a presentation adapter over existing `Op` owners. A matching typed
  approval is required at apply time, and CLI bypass flags are rejected.
- Global mutation flags are capability-scoped and rejected when the selected
  command cannot honor them; command-only Docker and simulator cleanup reject
  filesystem-only `--shred`, so flags never become silent no-ops.
- Xcode and Swift toolchain apply reassert the scanner's exact direct-child
  category shape before passing a target to the shared deletion sink.
- Terminal escaping happens at the final human rendering sink for the complete
  action or message; structured JSON retains the original value.
- Ratatui 0.30.2/Crossterm 0.29 require MSRV 1.88. Default Ratatui features,
  including its optional layout cache, stay off; the graph resolves patched
  `lru 0.18.2` instead of affected `0.12.5`.
- Fixed protected path components are compared ASCII case-insensitively at the
  shared validation boundary, while component-aware matching keeps similarly
  prefixed names such as `/systematic` outside the protected set.
- Release builds run without write or OIDC authority. A separate publisher job
  receives the packaged artifact and alone owns attestation and release writes;
  retrying all jobs replaces only the intermediate handoff, while retrying the
  publisher refreshes remote release state before deciding whether to create.
- Structural deletion enforcement uses separate rules for ordinary Rust source
  and the single owner module; positive controls prove a forged second sink is
  rejected both inside and outside that module.
- `Finding::command` alone issues the closed `CommandAuthority` capability;
  Docker and simulator apply require that capability, its validated endpoint or
  UDID, and its exact serialized action to agree before execution.
- Historical immutable tags and releases are provenance records and stay
  intact. The earlier request to delete or rewrite them was rejected.
- The production landing page remains on the current stable download during a
  beta, then advances only after exact-byte production promotion. Artifact
  validation does not treat `index.html` as a beta package version surface.
- The demo-video dependency graph is a release gate and receives weekly npm
  Dependabot coverage; shipped inline scripts use exact CSP hashes.
- Journal paths are opened component-by-component without following symlinks;
  apply writers serialize each synced record and keep rotation coordination
  across attempt/result, while `history` creates no state, waits for active
  guarded attempts, pairs legacy records across generations, and bounds input.
- Permanent recursive deletion performs a complete same-device/Git-marker
  preflight before the first removal, then repeats the checks while consuming
  the quarantined tree through directory handles.
- Hosted release credentials never share a job with repository or dependency
  execution. The local pre-tag phase is provenance-only; hosted read-only jobs
  produce the handoff consumed by the no-checkout publisher. After immutable
  publication, the local Homebrew closeout uses the authenticated tap boundary
  and scrubs token environment variables from install/test execution.

### Next boundary at 0.6.3

0.5.0, 0.6.0, and 0.6.1 each passed independent security review plus structured
P3 autoreview, and the 0.6.2 local candidate passed the same review boundary,
with every verified release-scope finding fixed before publication; full
Rust/MSRV/npm/workflow/security gates, bounded fuzz runs, real PTY TUI passes,
exact-commit CI, staged-binary smoke tests, and exact-byte production promotion
also passed. Notarization
remains blocked on notarytool credentials (Developer ID cert exists locally;
runbook in SECURITY.md). Residual path-based windows (parent resolution,
Trash, single-entry unlink) are documented, not hidden.
