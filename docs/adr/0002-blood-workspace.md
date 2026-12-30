# ADR-0002 — Build the Blood successor in this repository

- **Date** 2026-12-29
- **Status** Accepted for development. Production promotion is pending.
- **Supersedes** The development decision in [ADR-0001](0001-stay-on-rust-do-not-port-to-blood.md).

The owner chose Blood for the next version. Keep 0.28.0 as the final Rust
line, including the Rune companion, release scripts and locked dependencies.
Keep the successor in the same repository so its behavior can be checked
against the same fixtures, threat model, CLI contracts and release history.
Use separate manifests and output paths. The Blood executable does not invoke
or link the Rust program.

The first native version is 0.29.0-alpha.1. Blood 0.0.26 supplies the
[compiler](https://github.com/anomalyco/blood/releases/tag/v0.0.26),
[UI](https://github.com/anomalyco/blood/tree/5e39bf1df33b6f948a10ad29dc8060682bf0233d/pkg/ui)
and [target definitions](https://github.com/anomalyco/blood/blob/5e39bf1df33b6f948a10ad29dc8060682bf0233d/docs/targets.md).
The default Apple Silicon target requires macOS 15. The current user base
includes macOS 13 and 14. Keep the Rust download available to those users.

The language decision alone establishes neither an improvement in speed
nor equivalent safety. Native code in dependencies runs with process privileges.
Review changes to the compiler pin, package hashes, FFI permissions, C sources
and callbacks together. The [port contract](../blood.md) describes what can
run today and which evidence is still required before replacing a release.
