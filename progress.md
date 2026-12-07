# Progress — 0.21.1

Branch `feat/0-21-1` from `4df0e1c` (production 0.21.0). Status of each check is in `tests.json`.

- Landing page lists the 0.21.0 commands it omitted and the Desktop companion; the first draft came from a written plan handed to another agent and was reviewed and corrected here. Folded into this release's pull request.
- Workflows no longer pipe a tool's version into an early-exiting `grep` (ShellCheck 0.12 SC2337), which failed `verify.sh offline` at `workflow` on a machine with the newer ShellCheck.
- Desktop companion: layered Liquid Glass icon; every screen rebuilt around one panel; confirm dialog sized to its content.
- Security audit (`security-audit`, standard profile, budget 20 agents) closed incomplete: the budget ran out before final verification of three records, 19 of 53 units were deferred, and the last critic pass was not clean. Its five leads are fixed or disclosed:
  - D-20: a config another account can write is refused.
  - D-21: an MCP apply ran permanent typed commands; it now only moves items to the Trash.
  - D-22: the Desktop companion drew scanned names raw; every text sink escapes first.
  - D-23: a Trash move checked only the target's own folder for APFS or HFS+; it checks every folder from `/` down.
  - The tracked agent Stop hook runs `verify.sh` from the checked-out branch: disclosed in `docs/agents/verification.md`. Changing the hook is the owner's decision.
- Desktop review state: nothing opens over an apply or another dialog; the result text no longer claims a typed command went to the Trash.
- Planted table: 302 cases (305 runs). New: `mcp/trash-only`, `desktop/escape-shown`, `desktop/escape-text`; the runner copies `desktop/src` so the root crate's guard can be mutated.
- Version 0.21.1 in `Cargo.toml`, the three lockfiles, the Desktop manifest, README, the manual and `llms.txt`; the landing page stays on 0.21.0 until the release is live.
- The fuzz crate cannot be checked from a worktree nested inside another checkout (cargo finds the outer workspace), so the fuzz lock check and the five fuzz runs go with the release gate in a checkout of their own.
- Reviews: a fresh reviewer, three autoreview rounds and two independent acceptance rounds. Fixed from them: Vitals text drawn raw, one eligibility value for every MCP preview, the config permission recheck and the ownership-ignoring volume refusal, the inspector's "Protected" row, whole paths in the confirm dialog, and no review in the window for a target whose name is not valid UTF-8 or holds right-to-left letters.
- Declined, with reasons: chart labels stay "GB" over a 2^30 divisor because the CLI prints the same convention (`src/report.rs`); the digest in an ineligible-plan refusal is the plan's own and MCP will not accept it.
- Follow-ups for 0.21.2: a byte-exact confirm row with explicit argument boundaries in the Desktop window; check the folders above the config file; a private Docker scan directory when `TMPDIR` is unset; audit `desktop/Cargo.lock` in CI and Dependabot; an untrusted-names caveat in the MCP server instructions.
- No test exists for the ownership-ignoring volume refusal or the permission recheck: the first needs a mount, the second a race.
- Gate results for the frozen tree are in the private release record and summarized in the changelog's Verification entry; this file is not edited after the freeze.
- Released: `v0.21.1` on `6b223cc`, live checks passed; results are in `tests.json`. The landing page moved to v0.21.1 with a Desktop film in the closeout change.
