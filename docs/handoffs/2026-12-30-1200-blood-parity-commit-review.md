# Blood preview review, 2026-12-30

The independent review examined changes from `fe01515` to `7420dfe`. The
three findings below were addressed in the subsequent work on this branch.
The review predates these fixes and the later terminal changes.

| Finding | Correction | Reproduction |
| --- | --- | --- |
| Registered checkouts outside discovery roots could disappear. | `blood/worktrees.blood` emits an unmeasured registration without opening an unverified checkout. | `scripts/tests/blood-interaction.py` limits discovery to the main tree, then expands the roots and redirects the reciprocal pointer. |
| A failed snapshot lock could mask prior history. | `blood/growth_store.blood` reads history on an early refusal if the locked read never ran. | `scripts/tests/blood.py` checks that a refusal preserves the 720 readable samples and reports no successful write. |
| Empty worktrees used different text. | Restored the released CLI string. | `scripts/tests/blood-parity.py` compares both worktrees cases with Rust 0.28.0. |

Use [the comparison procedure](../blood.md#compare-with-rust-0280)
and [the verification record](../../tests.json) for later builds. These
corrections do not establish parity for destructive operations.
