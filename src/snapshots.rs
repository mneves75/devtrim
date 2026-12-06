//! Read-only visibility into local APFS / Time Machine snapshots with owner
//! attribution. Never deletes snapshots and creates no deletion authority.

use anyhow::{Context, Result};
use std::process::Command;

use crate::process::{BoundedCommand as _, QUERY_TIMEOUT};
use crate::report::{Action, Finding};

pub(crate) struct SnapshotsResult {
    pub(crate) findings: Vec<Finding>,
    pub(crate) errors: Vec<String>,
}

pub(crate) fn scan() -> SnapshotsResult {
    match query_tmutil() {
        Ok(output) => SnapshotsResult {
            findings: parse_snapshots(&output),
            errors: Vec::new(),
        },
        Err(error) => SnapshotsResult {
            findings: Vec::new(),
            errors: vec![format!("{error:#}")],
        },
    }
}

fn query_tmutil() -> Result<String> {
    let mut command = Command::new("/usr/bin/tmutil");
    command.args(["listlocalsnapshots", "/"]);
    let output = command
        .output_within(QUERY_TIMEOUT)
        .context("cannot run `/usr/bin/tmutil listlocalsnapshots /`")?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        if detail.is_empty() {
            anyhow::bail!("tmutil listlocalsnapshots failed with {}", output.status);
        }
        anyhow::bail!(
            "tmutil listlocalsnapshots failed with {}: {detail}",
            output.status
        );
    }
    String::from_utf8(output.stdout).context("tmutil returned non-UTF-8 output")
}

pub(crate) fn snapshot_owner(name: &str) -> &'static str {
    const OWNERS: &[(&str, &str)] = &[
        ("com.bombich.ccc", "Carbon Copy Cloner"),
        ("com.backblaze", "Backblaze"),
        ("com.arqbackup", "Arq"),
        ("com.haystacksoftware.arq", "Arq"),
        ("com.shirtpocket", "SuperDuper!"),
        ("com.econtechnologies.chronosync", "ChronoSync"),
        ("com.apple.TimeMachine", "Time Machine"),
        ("com.apple.os.update", "macOS Update"),
    ];
    OWNERS
        .iter()
        .find(|(prefix, _)| name.starts_with(prefix))
        .map_or("other application", |(_, owner)| *owner)
}

pub(crate) fn parse_snapshots(stdout: &str) -> Vec<Finding> {
    let mut findings = Vec::new();
    for raw_line in stdout.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with("Snapshots for disk") {
            continue;
        }
        let owner = snapshot_owner(line);
        let note = format!(
            "local APFS snapshot matching {owner} naming convention (prefix hint; ownership unverified; report-only — APFS snapshots hold freed blocks until thinned or expired)"
        );
        findings.push(Finding::new(line, None, 0, note, 1, Action::Info));
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attributes_time_machine_and_third_party_snapshots() {
        let sample = "\
Snapshots for disk /:
com.apple.TimeMachine.2026-12-06-120000.local
com.bombich.ccc.3A1B2C.2026-12-05-080000
com.backblaze.bzbackup.2026-12-04-010000
com.example.custom.snapshot
";
        let findings = parse_snapshots(sample);
        assert_eq!(findings.len(), 4);
        assert!(findings.iter().all(|f| f.action == Action::Info));
        assert!(findings[0].note.contains("Time Machine"));
        assert!(findings[1].note.contains("Carbon Copy Cloner"));
        assert!(findings[2].note.contains("Backblaze"));
        assert!(findings[3].note.contains("other application"));
    }
}
