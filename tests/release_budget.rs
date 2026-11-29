//! The release job runs the whole planted-violation table on one hosted
//! `macos-15-intel` runner. v0.19.0-beta1 ran out of the harness's
//! 3600-second budget with 200 of 290 test runs done, after every local gate
//! had passed, because nothing tied the budget to the table's size.

#![allow(clippy::panic, reason = "test assertions fail by panicking")]

use std::path::Path;

/// Seconds a case may take on that runner: 18 s a run in v0.19.0-beta1, whose
/// 90 unreached runs were mostly feature evals that also relink, taken as 1.5
/// times as dear.
const SECONDS_PER_CASE: u64 = 25;
/// Minutes the job spends before the planted stage (about 12, v0.19.0-beta1)
/// and after it (about 1), rounded up.
const MINUTES_AROUND_THE_STAGE: u64 = 15;

fn read(path: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(root.join(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// The integer after `prefix` on the first line starting with it, at or
/// after byte `from`.
fn number_after(text: &str, from: usize, prefix: &str) -> u64 {
    text[from..]
        .lines()
        .find_map(|line| line.strip_prefix(prefix))
        .and_then(|rest| rest.trim().parse().ok())
        .unwrap_or_else(|| panic!("no `{prefix}<integer>` line"))
}

#[test]
fn the_planted_table_fits_its_budget_and_the_budget_fits_the_release_job() {
    let harness = read("scripts/tests/planted-violations.py");
    let budget = number_after(&harness, 0, "TOTAL_DEADLINE_SECONDS = ");
    let cases = harness
        .lines()
        .filter(|line| line.starts_with("    Case("))
        .count() as u64;
    assert!(cases > 0, "no planted cases found");
    assert!(
        cases * SECONDS_PER_CASE <= budget,
        "{cases} planted cases need about {} s on the release runner; \
         TOTAL_DEADLINE_SECONDS is {budget}",
        cases * SECONDS_PER_CASE
    );

    let workflow = read(".github/workflows/release.yml");
    let gate = workflow
        .find("\n  gate:\n")
        .unwrap_or_else(|| panic!("release.yml has no `gate` job"));
    let job_minutes = number_after(&workflow, gate, "    timeout-minutes: ");
    assert!(
        budget + MINUTES_AROUND_THE_STAGE * 60 <= job_minutes * 60,
        "a {budget} s planted budget plus {MINUTES_AROUND_THE_STAGE} min around it \
         outlasts the gate job's {job_minutes}-minute limit"
    );
}
