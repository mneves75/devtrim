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
- Next action: reviewer and autoreview on the branch, then the full gate and the security gate on the frozen tree, then the pull request.
