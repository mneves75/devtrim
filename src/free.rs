//! Goal-based least-regret planner (`devtrim free <SIZE>`).
//!
//! Never creates deletion authority of its own: it runs a fresh full scan,
//! ranks already-authorized actionable findings by `(rebuild_cost, danger,
//! Reverse(size_bytes))`, selects the minimal prefix whose estimated bytes
//! cover the requested target, and routes each selected finding back to its
//! owning category's `Op::apply` for full reassertion and journaling.

use anyhow::Result;
use std::cmp::Reverse;
use std::collections::BTreeMap;

use crate::ops::{self, ApplyOutcome};
use crate::report::{self, Finding};
use crate::safety::Ctx;

#[derive(Debug, Clone)]
pub(crate) struct FreePlan {
    pub(crate) target_bytes: u64,
    pub(crate) selected_bytes: u64,
    pub(crate) total_available_bytes: u64,
    /// Selected findings paired with their owning category name.
    pub(crate) items: Vec<(&'static str, Finding)>,
    pub(crate) errors: Vec<String>,
}

impl FreePlan {
    pub(crate) fn findings(&self) -> Vec<Finding> {
        self.items
            .iter()
            .map(|(_, finding)| finding.clone())
            .collect()
    }

    pub(crate) fn shortfall_bytes(&self) -> u64 {
        self.target_bytes.saturating_sub(self.selected_bytes)
    }
}

pub(crate) fn plan(ctx: &Ctx, target_bytes: u64, shred: bool) -> FreePlan {
    let mut scan = ops::scan_all(ctx);
    report::effective_actions(&mut scan.findings, shred);

    let mut candidates: Vec<(&'static str, Finding)> = Vec::new();
    for section in &scan.sections {
        for finding in &scan.findings[section.range.clone()] {
            if finding.action.is_actionable() && finding.size_bytes > 0 {
                candidates.push((section.category, finding.clone()));
            }
        }
    }
    select_least_regret(target_bytes, candidates, scan.errors)
}

pub(crate) fn select_least_regret(
    target_bytes: u64,
    mut candidates: Vec<(&'static str, Finding)>,
    errors: Vec<String>,
) -> FreePlan {
    candidates.sort_by(|(left_cat, left), (right_cat, right)| {
        left.effective_rebuild_cost()
            .cmp(&right.effective_rebuild_cost())
            .then_with(|| left.danger.cmp(&right.danger))
            .then_with(|| Reverse(left.size_bytes).cmp(&Reverse(right.size_bytes)))
            .then_with(|| left_cat.cmp(right_cat))
            .then_with(|| left.label.cmp(&right.label))
            .then_with(|| left.path.cmp(&right.path))
    });

    let total_available_bytes = candidates
        .iter()
        .fold(0u64, |acc, (_, f)| acc.saturating_add(f.size_bytes));

    let mut selected = Vec::new();
    let mut selected_bytes = 0u64;
    if target_bytes > 0 {
        for (category, finding) in candidates {
            if selected_bytes >= target_bytes {
                break;
            }
            selected_bytes = selected_bytes.saturating_add(finding.size_bytes);
            selected.push((category, finding));
        }
    }

    FreePlan {
        target_bytes,
        selected_bytes,
        total_available_bytes,
        items: selected,
        errors,
    }
}

/// Applies each selected finding through its owning category `Op::apply`,
/// preserving every category's independent reassertions, liveness probes,
/// journal writes, and `VerifiedTarget` sink.
pub(crate) fn apply(plan: &FreePlan, ctx: &Ctx) -> Result<ApplyOutcome> {
    let mut grouped: BTreeMap<&'static str, Vec<Finding>> = BTreeMap::new();
    for (category, finding) in &plan.items {
        if finding.action.is_actionable() {
            grouped.entry(*category).or_default().push(finding.clone());
        }
    }
    let mut outcome = ApplyOutcome::new("free");
    for operation in ops::all() {
        let name = operation.name();
        let Some(batch) = grouped.remove(name) else {
            continue;
        };
        if batch.is_empty() {
            continue;
        }
        match operation.apply(&batch, ctx) {
            Ok(part) => outcome.merge(part),
            Err(error) => outcome.fail(error.context(name)),
        }
    }
    for (unknown_category, batch) in grouped {
        if !batch.is_empty() {
            outcome.fail(anyhow::anyhow!(
                "refusing {} finding(s) for unknown category `{unknown_category}`",
                batch.len()
            ));
        }
    }
    Ok(outcome)
}
