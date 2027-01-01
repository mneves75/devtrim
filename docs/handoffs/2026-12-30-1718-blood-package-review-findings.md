# Package owner review, 2026-12-30

The independent review covered `95020a2..ad7cadf` by source inspection.
The five observations below concern that range. The later Mac mini runs
used isolated profiles and the Rust 0.28.0 comparison executable.

| Observation | Change | Evidence |
| --- | --- | --- |
| An unavailable owner hid measured bytes in the terminal. | `82231b5` keeps the total and displays the read-only warning. A measurement failure still suppresses the total. | Both locales and both conditions in `scripts/tests/blood-interaction.py`. |
| A safe Homebrew link could invalidate a plan. | `82231b5` allows specific owned relative links only in Trash moves. | `scripts/tests/blood-packages.py` compares an entire cache with a root link and a split cache with a nested link. A link into npm causes refusal. |
| Go preview and apply disagreed about installations and populated caches. | `e2bbcf8` admits an eligible populated module cache, verifies the installation, repeats the owner check and refuses permanent removal. | The package fixture checks read-only roots, missing download evidence and a reviewed Trash move. Real layouts beyond the tested pins remain unverified. |
| A hidden or denied entry could block a split cache. | `brew_layout` excludes hidden entries and uses the same name predicate as the reviewer. | A nonempty `.private` file stays outside the split plan. |
| The package scopes lacked an opted-in MCP execution test. | The guarded MCP control rejects absent consent, then checks the approved npm and Homebrew moves. | Two original inodes arrive in the disposable Trash. Earlier journal records are preserved. |

See [the reproduction steps](../blood.md#compare-with-rust-0280) and
[build receipts](../../tests.json). No real Trash or package data is
required for these controls.
