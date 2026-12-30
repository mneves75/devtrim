//! Read-only discovery of large directories under scan roots that no devtrim
//! cleanup category currently offers or covers (`devtrim suggest`).
//!
//! Creates no deletion authority: every finding is `Action::Info`.

use std::collections::BTreeSet;
use std::path::Path;

use crate::largest;
use crate::ops;
use crate::report::{Action, Finding};
use crate::safety::{self, Ctx};

pub(crate) struct SuggestResult {
    pub(crate) findings: Vec<Finding>,
    pub(crate) errors: Vec<String>,
}

/// Lists the large directories that `scan`, which must cover every category,
/// does not account for.
pub(crate) fn unexplained(ctx: &Ctx, scan: &ops::ScanResult, top: Option<usize>) -> SuggestResult {
    let limit = top.unwrap_or(15).clamp(1, 100);
    let (ranked, mut errors) = largest::ranked_roots(&ctx.roots);
    errors.extend_from_slice(&scan.errors);

    let offered: BTreeSet<&Path> = scan
        .findings
        .iter()
        .filter(|finding| finding.action.is_actionable())
        .filter_map(Finding::target)
        .collect();

    let findings = ranked
        .into_iter()
        .filter(|(path, _)| {
            // Path order groups descendants immediately after their parent.
            // Check both directions before counting this row toward the limit.
            safety::protection_reason(path, &ctx.home).is_none()
                && safety::config_protect_entry(path, &ctx.protect).is_none()
                && !path.ancestors().any(|ancestor| offered.contains(ancestor))
                && !offered
                    .range(path.as_path()..)
                    .next()
                    .is_some_and(|p| p.starts_with(path))
        })
        .take(limit)
        .map(|(path, size)| {
            Finding::new(
                "unexplained large directory",
                Some(path),
                size,
                "report-only; large directory not covered by any devtrim cleanup category",
                1,
                Action::Info,
            )
        })
        .collect();

    SuggestResult { findings, errors }
}
