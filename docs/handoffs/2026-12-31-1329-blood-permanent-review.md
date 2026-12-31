# Blood permanent cleanup review · 2026-12-31

The first review covered `3e4f0ea..67f4cb1`. A second review followed the
link-handling change at `eb3d2ab`. See [the feature matrix](../blood-compatibility.md)
for the Rust comparison and [the verification record](../../tests.json)
for the executable fingerprints.

## Findings and checks

- **Missing native coverage.** The APFS harness now checks both outcomes
  for Xcode directories, installer files and Swift toolchains. It tests
  missing checkout evidence, protected contents, invalid package types,
  active toolchain references and hard links.
- **Approval could precede refusal of a linked Swift bundle.** Blood now
  reviews nested symlinks in verified projects and Swift bundles before
  asking for consent. The native writer opens the link itself. A change
  after the snapshot stops removal and triggers exclusive restoration.
  The Desktop fixture left the active compiler intact. The CLI fixture
  preserved checkout metadata while removing named, tagged and Node
  output directories.
- **Unclear terminal refusal.** The English and Brazilian Portuguese
  notices distinguish a Trash-only selection from a failed permanent
  verification. Either path returns before creating a confirmation.
- **Ambiguous hard-link control.** The same bundle now passes review
  before another name is added to the compiler. The native harness also
  rejects a symlink with two names.

## Remaining boundaries

The plan digest binds the reviewed roots. It does not capture every
descendant. The native snapshot is taken later. A change between the
final name check and removal is still possible. An uncertain result
stays pending and must never be retried automatically.

The Rust Xcode activity checks cover DerivedData. Neither implementation
establishes that Xcode is idle for DeviceSupport cleanup. The installer
checks establish age and file identity. They cannot certify that a disk
image is unmounted. Those conditions remain operational risks.
