//! Read-only discovery of large directories under scan roots that no devtrim
//! cleanup category currently offers or covers (`devtrim suggest`).
//!
//! Creates no deletion authority: every finding is `Action::Info`.

use std::path::{Path, PathBuf};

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
    // Request all measured directories before filtering covered and protected
    // paths so qualifying entries are never hidden behind covered entries.
    let largest_res = largest::scan(ctx, Some(usize::MAX));
    let offered_paths: Vec<PathBuf> = scan
        .findings
        .iter()
        .filter(|finding| finding.action.is_actionable())
        .filter_map(|finding| finding.target().map(Path::to_path_buf))
        .collect();

    let mut errors = largest_res.errors;
    errors.extend_from_slice(&scan.errors);

    let findings = largest_res
        .findings
        .into_iter()
        .filter(|finding| {
            let Some(path) = finding.target() else {
                return false;
            };
            if safety::protection_reason(path, &ctx.home).is_some()
                || safety::config_protect_entry(path, &ctx.protect).is_some()
            {
                return false;
            }
            !offered_paths.iter().any(|offered| {
                path == offered || path.starts_with(offered) || offered.starts_with(path)
            })
        })
        .take(limit)
        .map(|finding| {
            Finding::new(
                "unexplained large directory",
                finding.target().map(Path::to_path_buf),
                finding.size_bytes,
                "report-only; large directory not covered by any devtrim cleanup category",
                1,
                Action::Info,
            )
        })
        .collect();

    SuggestResult { findings, errors }
}
