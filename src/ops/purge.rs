//! Project build output in one plan: stale `node_modules` and corroborated
//! build artifacts across every scanned repository, grouped by project with
//! the largest project first.
//!
//! It adds no authority of its own. Every finding comes from the
//! `node-modules` or `artifacts` scanner, with that category's staleness and
//! build-liveness gates, and is applied by the same category, which reasserts
//! its exact target shape — so a finding routed to the wrong one is refused,
//! never deleted. Ambiguous names such as `build` or `dist` stay unmatched.

use anyhow::Result;
use std::collections::BTreeMap;
use std::path::Path;

use super::artifacts::Artifacts;
use super::node_modules::NodeModules;
use super::project::ScanObservations;
use super::{Action, ApplyOutcome, Finding, Op, is_node_modules_name};
use crate::liveness::{Held, build_folders};
use crate::safety::Ctx;

pub(crate) struct Purge;

impl Op for Purge {
    fn name(&self) -> &'static str {
        "purge"
    }

    fn scans_roots(&self) -> bool {
        true
    }

    fn scan(&self, ctx: &Ctx, observations: &ScanObservations) -> Result<Vec<Finding>> {
        let (node_modules_result, artifacts_result) = std::thread::scope(|scope| {
            let node_modules_handle = scope.spawn(|| NodeModules.scan(ctx, observations));
            let artifacts_handle = scope.spawn(|| Artifacts.scan(ctx, observations));
            (node_modules_handle.join(), artifacts_handle.join())
        });
        let mut findings = node_modules_result
            .map_err(|_| anyhow::anyhow!("node-modules scan thread terminated abnormally"))??;
        let artifact_findings = artifacts_result
            .map_err(|_| anyhow::anyhow!("artifacts scan thread terminated abnormally"))??;
        findings.extend(artifact_findings);
        order_by_project(&mut findings);
        Ok(findings)
    }

    fn apply(&self, findings: &[Finding], ctx: &Ctx) -> Result<ApplyOutcome> {
        self.apply_with_process_cwds(findings, ctx, build_folders)
    }
}

impl Purge {
    /// Each category probes build liveness afresh for its own batch and before
    /// each target's removal, as its own `apply` does; tests supply the probe
    /// instead of the host's.
    fn apply_with_process_cwds(
        &self,
        findings: &[Finding],
        ctx: &Ctx,
        process_cwds: impl Fn() -> Result<Vec<Held>>,
    ) -> Result<ApplyOutcome> {
        let (node_modules, artifacts): (Vec<Finding>, Vec<Finding>) = findings
            .iter()
            .filter(|finding| matches!(finding.action, Action::Trash | Action::Shred))
            .cloned()
            .partition(|finding| {
                finding
                    .target()
                    .and_then(Path::file_name)
                    .is_some_and(is_node_modules_name)
            });
        let mut outcome = ApplyOutcome::new(self.name());
        // The two categories authorize their batches independently, so one
        // refusing must not keep the other's unrelated targets.
        if !node_modules.is_empty() {
            match NodeModules.apply_with_process_probe(&node_modules, ctx, &process_cwds) {
                Ok(part) => outcome.merge(part),
                Err(error) => outcome.fail(error.context(NodeModules.name())),
            }
        }
        if !artifacts.is_empty() {
            match Artifacts.apply_with_process_probe(&artifacts, ctx, &process_cwds) {
                Ok(part) => outcome.merge(part),
                Err(error) => outcome.fail(error.context(Artifacts.name())),
            }
        }
        Ok(outcome)
    }
}

/// Largest project first, then largest target within it; ties break on the
/// path so the order is the same on every run.
fn order_by_project(findings: &mut [Finding]) {
    let mut totals: BTreeMap<Option<String>, u64> = BTreeMap::new();
    for finding in findings.iter() {
        let total = totals.entry(finding.project.clone()).or_default();
        *total = total.saturating_add(finding.size_bytes);
    }
    let total = |finding: &Finding| totals.get(&finding.project).copied().unwrap_or(0);
    findings.sort_by(|left, right| {
        total(right)
            .cmp(&total(left))
            .then_with(|| left.project.cmp(&right.project))
            .then_with(|| right.size_bytes.cmp(&left.size_bytes))
            .then_with(|| left.path.cmp(&right.path))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::Action;
    use std::path::PathBuf;

    fn finding(path: &str, size: u64, project: &str) -> Finding {
        Finding::new(
            "test",
            Some(PathBuf::from(path)),
            size,
            "test",
            5,
            Action::Trash,
        )
        .with_project(Path::new(project))
    }

    /// Routing trusts nothing but the leaf name, and each category reasserts its
    /// own shape at apply; a finding sent to the wrong one must come back as a
    /// refusal with the target intact. The repository is genuinely stale, so
    /// the artifacts shape check is the only thing standing between the decoy
    /// and deletion — no later staleness refusal can stand in for it.
    #[test]
    fn a_misrouted_finding_is_refused_by_the_category_that_receives_it() {
        let fixture = crate::ops::TestFixture::new("devtrim-purge-route");
        let root = fixture.path().to_path_buf();
        crate::ops::project::init_old_git_repo(&root.join("dev/project")).unwrap();
        // Without reflogs the repository is judged by its commit from 2000.
        crate::ops::remove_test_path(root.join("dev/project/.git/logs"));
        let decoy = root.join("dev/project/src");
        std::fs::create_dir_all(&decoy).unwrap();
        std::fs::write(decoy.join("main.rs"), "fn main() {}").unwrap();
        let root = root.canonicalize().unwrap();
        let decoy = root.join("dev/project/src");
        let ctx = Ctx {
            roots: vec![root.join("dev")],
            ..Ctx::for_test(root.clone())
        };
        let mut plan = vec![finding(
            decoy.to_str().unwrap(),
            12,
            root.join("dev/project").to_str().unwrap(),
        )];
        crate::report::effective_actions(&mut plan, true);

        // No build process runs in the fixture; the host's own churn must not
        // decide which check refuses.
        let outcome = Purge
            .apply_with_process_cwds(&plan, &ctx, || Ok(Vec::new()))
            .unwrap();

        assert!(
            decoy.join("main.rs").exists(),
            "PV purge/misroute-refused: a misrouted source directory was deleted"
        );
        assert_eq!(outcome.summary.items_touched, 0);
        assert!(
            outcome
                .errors
                .iter()
                .any(|error| error.contains("artifact corroboration changed after preview")),
            "the refusal must come from the artifacts shape check: {:?}",
            outcome.errors
        );
        crate::ops::remove_test_path(root);
    }

    #[test]
    fn a_keep_marker_added_after_preflight_spares_each_project_target() {
        for name in ["node_modules", "target"] {
            let fixture = crate::ops::TestFixture::new("devtrim-purge-keep");
            let home = fixture.path().to_path_buf();
            let repo = home.join("dev/project");
            crate::ops::project::init_old_git_repo(&repo).unwrap();
            crate::ops::remove_test_path(repo.join(".git/logs"));
            std::fs::write(repo.join("package.json"), "{}").unwrap();
            std::fs::write(repo.join("Cargo.toml"), "[package]").unwrap();
            let target = repo.join(name);
            std::fs::create_dir_all(&target).unwrap();
            let ctx = Ctx {
                roots: vec![home.join("dev")],
                ..Ctx::for_test(home)
            };
            let mut plan = [finding(target.to_str().unwrap(), 1, repo.to_str().unwrap())];
            crate::report::effective_actions(&mut plan, true);
            let probes = std::cell::Cell::new(0usize);
            let outcome = Purge
                .apply_with_process_cwds(&plan, &ctx, || {
                    probes.set(probes.get() + 1);
                    if probes.get() == 2 {
                        std::fs::write(repo.join("DISK_SPACE_KEEP"), "")?;
                    }
                    Ok(Vec::new())
                })
                .unwrap();
            assert_eq!(probes.get(), 2, "{name}: {:?}", outcome.errors);
            assert!(target.is_dir(), "PV project/keep-recheck: {name}");
            assert_eq!(outcome.summary.items_touched, 0);
            let refusal = outcome.errors.join("\n");
            assert!(
                refusal.contains("DISK_SPACE_KEEP") && refusal.contains(target.to_str().unwrap()),
                "{name}: {refusal}"
            );
        }
    }

    #[test]
    fn info_and_none_findings_do_not_trigger_spurious_artifacts_probe() {
        let fixture = crate::ops::TestFixture::new("devtrim-purge-info-filter");
        let root = fixture.path().to_path_buf();
        let repo = root.join("dev/project");
        crate::ops::project::init_old_git_repo(&repo).unwrap();
        crate::ops::remove_test_path(repo.join(".git/logs"));
        std::fs::write(repo.join("package.json"), "{}").unwrap();
        let modules = repo.join("node_modules");
        std::fs::create_dir_all(modules.join("pkg")).unwrap();
        std::fs::write(modules.join("pkg/index.js"), "x").unwrap();
        let root = root.canonicalize().unwrap();
        let modules = root.join("dev/project/node_modules");
        let ctx = Ctx {
            roots: vec![root.join("dev")],
            ..Ctx::for_test(root.clone())
        };
        let mut plan = vec![
            finding(
                modules.to_str().unwrap(),
                1,
                root.join("dev/project").to_str().unwrap(),
            ),
            crate::ops::project::unread_folders_finding(
                "node_modules",
                &[crate::ops::project::UnreadFolder::new(
                    &root.join("dev/blocked"),
                    &anyhow::anyhow!("permission denied"),
                )],
            ),
            Finding::new("note", None, 0, "informational", 1, Action::None),
        ];
        crate::report::effective_actions(&mut plan, true);

        let probes = std::cell::Cell::new(0usize);
        let outcome = Purge
            .apply_with_process_cwds(&plan, &ctx, || {
                probes.set(probes.get() + 1);
                Ok(Vec::new())
            })
            .unwrap();

        assert_eq!(outcome.summary.items_touched, 1, "{:?}", outcome.errors);
        assert!(outcome.errors.is_empty(), "{:?}", outcome.errors);
        assert!(!modules.exists());
        // NodeModules probes once for preflight and once before the one target's
        // removal; Artifacts must never run or probe for Info/None findings.
        assert_eq!(
            probes.get(),
            2,
            "Info/None findings must not trigger a spurious Artifacts probe"
        );
        crate::ops::remove_test_path(root);
    }
}
