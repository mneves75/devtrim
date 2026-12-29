//! System-category evals: toolchains, installers, agents, simulators, docker,
//! optimize and trash-empty, plus the flag-capability table, each run through
//! the real binary against a planted fixture. Every eval plants the positives
//! its category claims to act on and one near miss per documented exclusion,
//! then proves the preview changed nothing, the plan is exactly the positives,
//! and the apply removed (or ran) exactly that and nothing else.
//!
//! Command categories (simulators, docker, optimize) run stub tools that
//! append their full argv to `$HOME/stub/calls.log`, one argument per line and
//! `--` after each call, so the evals can assert the exact argv sequence and
//! that no forbidden command ever ran.
//!
//! Assertion order matters to the planted-violation gate: every `PV eval/...`
//! assertion that a mutant must trip comes before any untagged one.

use crate::support::{
    self, Allowed, Interactive, ModeGuard, Sandbox, StandIn, Tree, actionable_targets,
    assert_journaled, journal_lines, json, run, simctl_list, write,
};
use serde_json::Value;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const DAY: u64 = 60 * 60 * 24;

/// Set a regular file's modification time to `days` days ago.
fn age(path: &Path, days: u64) {
    let when = SystemTime::now() - Duration::from_secs(days * DAY);
    std::fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(when)
        .unwrap();
}

fn write_aged(path: &Path, contents: &str, days: u64) {
    write(path, contents);
    age(path, days);
}

fn argv(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_string()).collect()
}

fn sorted(mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths.sort();
    paths
}

/// Install a stub that appends its full argv to `$HOME/stub/calls.log` (program
/// name first, then one argument per line, then `--`) and runs `body`. The
/// stub folder exists from the start so a stub that ran is visible as a log.
fn stub(sandbox: &Sandbox, name: &str, body: &str) {
    std::fs::create_dir_all(sandbox.path().join("stub")).unwrap();
    let record = r#"log="$HOME/stub/calls.log"
printf '%s\n' 'NAME' >> "$log"
for argument in "$@"; do printf '%s\n' "$argument" >> "$log"; done
printf -- '--\n' >> "$log"
"#
    .replace("NAME", name);
    sandbox.script(name, &format!("{record}{body}"));
}

/// Every stubbed call so far, each as `[program, args...]`.
fn calls(sandbox: &Sandbox) -> Vec<Vec<String>> {
    let text = std::fs::read_to_string(sandbox.path().join("stub/calls.log")).unwrap_or_default();
    let mut calls = Vec::new();
    let mut current = Vec::new();
    for line in text.lines() {
        if line == "--" {
            calls.push(std::mem::take(&mut current));
        } else {
            current.push(line.to_string());
        }
    }
    calls
}

/// `[program, args...]` of every command finding, in plan order.
fn command_plan(document: &Value) -> Vec<Vec<String>> {
    document["findings"]
        .as_array()
        .unwrap_or_else(|| panic!("no findings array: {document}"))
        .iter()
        .filter(|finding| finding["action"]["type"] == "command")
        .map(|finding| {
            let mut command = vec![finding["action"]["program"].as_str().unwrap().to_string()];
            command.extend(
                finding["action"]["args"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|argument| argument.as_str().unwrap().to_string()),
            );
            command
        })
        .collect()
}

/// `(label, action type)` of every finding, in plan order.
fn labelled_actions(document: &Value) -> Vec<(String, String)> {
    document["findings"]
        .as_array()
        .unwrap_or_else(|| panic!("no findings array: {document}"))
        .iter()
        .map(|finding| {
            (
                finding["label"].as_str().unwrap().to_string(),
                finding["action"]["type"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

fn planned_paths(document: &Value) -> Vec<String> {
    document["findings"]
        .as_array()
        .map(|findings| {
            findings
                .iter()
                .filter_map(|finding| finding["path"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn error_text(document: &Value) -> String {
    document["errors"]
        .as_array()
        .map(|errors| {
            errors
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

/// Every command the journal recorded for `op`: write-ahead (an attempt, then
/// a later result with the same id and status `ok`), in order.
fn assert_journaled_commands(sandbox: &Sandbox, op: &str, expected: &[Vec<String>]) {
    let lines = journal_lines(sandbox);
    let mut seen = Vec::new();
    for (index, attempt) in lines.iter().enumerate() {
        if attempt.phase != "attempt" {
            continue;
        }
        let result = lines[index + 1..]
            .iter()
            .find(|line| line.phase == "result" && line.id == attempt.id)
            .unwrap_or_else(|| panic!("EVAL journal: attempt without a result: {attempt:?}"));
        assert_eq!(attempt.op, op, "EVAL journal: {attempt:?}");
        assert_eq!(attempt.action, "command", "EVAL journal: {attempt:?}");
        assert_eq!(
            result.status.as_deref(),
            Some("ok"),
            "EVAL journal: {result:?}"
        );
        seen.push(attempt.argv.clone().unwrap());
    }
    assert_eq!(
        seen, expected,
        "EVAL journal: journaled commands differ from the plan"
    );
}

fn assert_no_attempts(sandbox: &Sandbox) {
    let attempts: Vec<_> = journal_lines(sandbox)
        .into_iter()
        .filter(|line| line.phase == "attempt")
        .collect();
    assert!(
        attempts.is_empty(),
        "EVAL journal: a refused apply journaled {attempts:?}"
    );
}

/// Run an interactive apply, change the fixture while devtrim waits for the
/// typed confirmation, then give it. Returns exit status and terminal output.
fn drift_session(
    sandbox: &Sandbox,
    args: &[&str],
    drift: impl FnOnce(),
) -> (std::process::ExitStatus, String) {
    let mut session = Interactive::at_confirmation(sandbox, args);
    drift();
    session.send("0");
    session.finish()
}

fn build_cwd_fixture(name: &str) -> (Sandbox, PathBuf) {
    let sandbox = Sandbox::in_target(name);
    let project = sandbox.path().join("dev/project");
    write(&project.join(".git/HEAD"), "ref: refs/heads/main\n");
    write(&project.join("package.json"), "{}");
    write(&project.join("node_modules/pkg/file"), "dependency");
    write(&project.join(".next/cache/file"), "build output");
    sandbox.script("git", &support::git_activity("2000-01-01", "2000-01-01"));
    let project = project.canonicalize().unwrap();
    (sandbox, project)
}

fn project_args<'a>(category: &'a str, root: &'a str, apply: bool) -> Vec<&'a str> {
    let mut args = if category == "purge" {
        vec!["purge"]
    } else {
        vec!["clean", category]
    };
    args.extend(["--root", root, "--shred", "--json"]);
    if apply {
        args.push("--apply");
    }
    args
}

/// A build working in the project keeps it, even once the folder it works in is
/// deleted. One the kernel will not describe may work anywhere: that refuses,
/// and says so.
#[test]
fn eval_a_build_whose_folder_is_unknown_refuses_project_cleanup() {
    for category in ["node-modules", "artifacts", "purge"] {
        let (sandbox, project) = build_cwd_fixture("eval-unknown-build-cwd");
        let root = project.to_str().unwrap();
        let args = project_args(category, root, false);
        let offered = if category == "purge" { 2 } else { 1 };

        let elsewhere = sandbox.build_in(sandbox.path());
        let eligible = run(&sandbox, &args);
        assert!(eligible.status.success(), "{}", json(&eligible));
        assert_eq!(
            actionable_targets(&json(&eligible)).len(),
            offered,
            "control: a build elsewhere keeps nothing here"
        );
        drop(elsewhere);

        let folder = project.join("src");
        std::fs::create_dir(&folder).unwrap();
        let inside = sandbox.build_in(&folder);
        std::fs::remove_dir(&folder).unwrap();
        let busy = run(&sandbox, &args);
        assert!(busy.status.success(), "{}", json(&busy));
        assert!(actionable_targets(&json(&busy)).is_empty());
        drop(inside);

        let refused = |preview: std::process::Output, reason: &str| {
            let document = json(&preview);
            assert!(
                !preview.status.success()
                    && actionable_targets(&document).is_empty()
                    && document["errors"].to_string().contains(reason),
                "PV eval/build-cwd-unknown: {category}: {document}"
            );
        };
        let pristine = Tree::snapshot(sandbox.path());
        refused(support::run_blind(&sandbox, &args), "not permitted");
        pristine.assert_only(
            &Tree::snapshot(sandbox.path()),
            &Allowed::default(),
            "unknown build cwd preview",
        );
        let _nameless = sandbox.build_in_a_nameless_folder();
        refused(run(&sandbox, &args), "has no name");
    }
}

#[test]
fn eval_a_build_that_starts_after_the_preview_refuses_apply() {
    for category in ["node-modules", "artifacts", "purge"] {
        let (sandbox, project) = build_cwd_fixture("eval-build-cwd-drift");
        let args = project_args(category, project.to_str().unwrap(), true);
        let mut build = None;
        let (result, _) = drift_session(&sandbox, &args, || {
            build = Some(sandbox.build_in(&project));
        });
        assert!(
            !result.success()
                && project.join("node_modules/pkg/file").exists()
                && project.join(".next/cache/file").exists(),
            "PV eval/build-cwd-drift: {category} removed output under a build that started after its preview"
        );
        assert_no_attempts(&sandbox);
    }
}

/// The kernel gives no name to a folder whose path is too long, so a build that
/// starts in one after the preview may work anywhere on the volume.
#[test]
fn eval_a_build_that_cannot_be_placed_after_the_preview_refuses_apply() {
    for category in ["node-modules", "artifacts", "purge"] {
        let (sandbox, project) = build_cwd_fixture("eval-build-cwd-lost");
        let args = project_args(category, project.to_str().unwrap(), true);
        let mut build = None;
        let (result, shown) = drift_session(&sandbox, &args, || {
            build = Some(sandbox.build_in_a_nameless_folder());
        });
        assert!(
            !result.success()
                && project.join("node_modules/pkg/file").exists()
                && project.join(".next/cache/file").exists(),
            "PV eval/build-cwd-lost: {category} removed output while a build could not be placed"
        );
        assert!(shown.contains("has no name"), "{category}: {shown}");
        assert_no_attempts(&sandbox);
    }
}

// ---------- clean toolchains ----------

/// Two unreferenced swift.org toolchains (the positives), the toolchain
/// `swift-latest` points to, one a second symlink pins, and the near misses.
fn toolchains_fixture(sandbox: &Sandbox) -> Vec<PathBuf> {
    let directory = sandbox.path().join("Library/Developer/Toolchains");
    let stale: Vec<PathBuf> = [
        "swift-5.8-RELEASE.xctoolchain",
        "swift-5.7.3-RELEASE.xctoolchain",
    ]
    .iter()
    .map(|name| directory.join(name))
    .collect();
    for toolchain in &stale {
        write(&toolchain.join("usr/bin/swift"), "unreferenced toolchain");
    }
    // Kept: the toolchain `swift-latest` names, and one another link pins.
    write(
        &directory.join("swift-6.2-RELEASE.xctoolchain/usr/bin/swift"),
        "the latest toolchain",
    );
    symlink(
        "swift-6.2-RELEASE.xctoolchain",
        directory.join("swift-latest.xctoolchain"),
    )
    .unwrap();
    write(
        &directory.join("swift-6.0-RELEASE.xctoolchain/usr/bin/swift"),
        "a pinned toolchain",
    );
    symlink(
        "swift-6.0-RELEASE.xctoolchain",
        directory.join("pinned.xctoolchain"),
    )
    .unwrap();
    // Near misses, each named by the rule that keeps it.
    for relative in [
        "NotAToolchain/usr/bin/swift", // only `.xctoolchain` directories qualify
        "swift-5.9-RELEASE.xctoolchain.bak/usr/bin/swift", // the extension is exactly `xctoolchain`
        "Archive/swift-5.5-RELEASE.xctoolchain/usr/bin/swift", // direct children of Toolchains only
        "../Xcode/DerivedData/keep/Build", // anything outside the Toolchains folder
    ] {
        write(&directory.join(relative), "keep");
    }
    // A regular file with the right name is not a toolchain directory.
    write(&directory.join("stray.xctoolchain"), "keep");
    sorted(stale)
}

#[test]
fn eval_clean_toolchains_removes_only_unreferenced_toolchains() {
    let sandbox = Sandbox::in_target("eval-toolchains");
    let targets = toolchains_fixture(&sandbox);
    let pristine = Tree::snapshot(sandbox.path());

    let preview = run(&sandbox, &["clean", "toolchains", "--shred", "--json"]);
    let document = json(&preview);
    assert_eq!(
        actionable_targets(&document),
        targets,
        "eval/toolchains-plan: the preview must offer exactly the unreferenced toolchains"
    );
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed::default(),
        "eval/toolchains-preview",
    );
    assert!(preview.status.success(), "{document}");

    let apply = run(
        &sandbox,
        &[
            "clean",
            "toolchains",
            "--apply",
            "--shred",
            "--yolo",
            "--json",
        ],
    );
    let document = json(&apply);
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed {
            removed: targets.clone(),
            scratch: vec![sandbox.path().join(".local/state/devtrim")],
        },
        "eval/toolchains-apply",
    );
    assert!(apply.status.success(), "{document}");
    assert_eq!(document["summary"]["items_touched"], targets.len());
    assert_journaled(&sandbox, "toolchains", "shred", &targets);
}

#[test]
fn eval_toolchains_accepts_an_empty_xcode_only_directory() {
    let sandbox = Sandbox::in_target("eval-toolchains-xcode-only");
    let directory = sandbox.path().join("Library/Developer/Toolchains");
    std::fs::create_dir_all(&directory).unwrap();
    swiftly_config(
        sandbox.path(),
        r#"{"inUse":"xcode","installedToolchains":[]}"#,
    );
    let pristine = Tree::snapshot(sandbox.path());
    let preview = run(&sandbox, &["clean", "toolchains", "--json"]);
    let document = json(&preview);
    assert!(
        preview.status.success(),
        "PV eval/toolchains-empty: Xcode alone needs no swift-latest link: {document}"
    );
    assert_eq!(document["errors"], serde_json::json!([]));
    assert_eq!(document["findings"], serde_json::json!([]));
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed::default(),
        "eval/toolchains-empty-preview",
    );

    // A broken reference is an entry, even when no installed toolchain remains.
    symlink(
        "missing.xctoolchain",
        directory.join("swift-latest.xctoolchain"),
    )
    .unwrap();
    let broken = run(&sandbox, &["clean", "toolchains", "--json"]);
    let document = json(&broken);
    assert!(!broken.status.success());
    assert!(
        document["errors"][0]
            .as_str()
            .unwrap()
            .contains("cannot resolve Swift toolchain reference")
    );
    assert!(actionable_targets(&document).is_empty());
}

/// Without a verifiable `swift-latest`, or with a swiftly configuration that
/// cannot be read whole, nothing is offered and nothing removed: the category
/// fails closed rather than guessing which toolchain is in use.
#[test]
fn eval_clean_toolchains_fails_closed_without_a_verifiable_latest() {
    type Break = fn(&Path);
    let cases: [(&str, Break); 4] = [
        ("unparsable swiftly configuration", |directory| {
            let home = directory.ancestors().nth(3).unwrap();
            swiftly_config(home, r#"{"installedToolchains": ["#);
        }),
        ("a swiftly version devtrim cannot map", |directory| {
            let home = directory.ancestors().nth(3).unwrap();
            swiftly_config(home, r#"{"installedToolchains": ["6.3.3-preview"]}"#);
        }),
        ("missing swift-latest", |directory| {
            std::fs::remove_file(directory.join("swift-latest.xctoolchain")).unwrap();
        }),
        // A link that leaves the Toolchains folder cannot be trusted to name
        // a toolchain this category owns.
        ("swift-latest escaping the folder", |directory| {
            let outside = directory.parent().unwrap().join("Outside.xctoolchain");
            write(&outside.join("usr/bin/swift"), "outside");
            std::fs::remove_file(directory.join("swift-latest.xctoolchain")).unwrap();
            symlink(&outside, directory.join("swift-latest.xctoolchain")).unwrap();
        }),
    ];
    for (name, break_latest) in cases {
        let sandbox = Sandbox::in_target("eval-toolchains-closed");
        toolchains_fixture(&sandbox);
        break_latest(&sandbox.path().join("Library/Developer/Toolchains"));
        let pristine = Tree::snapshot(sandbox.path());

        let preview = run(&sandbox, &["clean", "toolchains", "--shred", "--json"]);
        let document = json(&preview);
        assert!(
            planned_paths(&document).is_empty(),
            "PV eval/toolchains-closed-plan: {name} still produced a plan: {document}"
        );
        assert!(
            !preview.status.success(),
            "PV eval/toolchains-closed-plan: {name} must be a nonzero error: {document}"
        );
        let apply = run(
            &sandbox,
            &[
                "clean",
                "toolchains",
                "--apply",
                "--shred",
                "--yolo",
                "--json",
            ],
        );
        pristine.assert_only(
            &Tree::snapshot(sandbox.path()),
            &Allowed {
                scratch: vec![sandbox.path().join(".local/state/devtrim")],
                ..Allowed::default()
            },
            "eval/toolchains-closed-apply",
        );
        assert!(
            !apply.status.success(),
            "eval/toolchains-closed-apply: {name} must fail the apply"
        );
    }
}

/// Apply reasserts what the scan promised: a toolchain a link started naming
/// after the preview is refused, not removed.
#[test]
fn eval_toolchains_apply_refuses_a_toolchain_referenced_after_preview() {
    let sandbox = Sandbox::in_target("eval-toolchains-drift");
    let directory = sandbox.path().join("Library/Developer/Toolchains");
    let candidate = directory.join("swift-5.8-RELEASE.xctoolchain");
    write(&candidate.join("usr/bin/swift"), "previewed");
    write(
        &directory.join("swift-6.2-RELEASE.xctoolchain/usr/bin/swift"),
        "latest",
    );
    symlink(
        "swift-6.2-RELEASE.xctoolchain",
        directory.join("swift-latest.xctoolchain"),
    )
    .unwrap();
    let pristine = Tree::snapshot(sandbox.path());

    let (status, output) = drift_session(
        &sandbox,
        &["clean", "toolchains", "--apply", "--shred"],
        || {
            // After the preview, before consent: something pins the candidate.
            symlink(
                "swift-5.8-RELEASE.xctoolchain",
                directory.join("pinned.xctoolchain"),
            )
            .unwrap();
        },
    );
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed {
            scratch: vec![
                directory.join("pinned.xctoolchain"),
                sandbox.path().join(".local/state/devtrim"),
            ],
            ..Allowed::default()
        },
        "PV eval/toolchains-drift",
    );
    assert!(
        !status.success(),
        "the refusal must fail the run:\n{output}"
    );
    assert!(
        output.contains("became referenced after preview"),
        "{output}"
    );
}

/// swiftly's record of the toolchains it installed, in the fixture home.
fn swiftly_config(home: &Path, contents: &str) {
    write(&home.join(".swiftly/config.json"), contents);
}

/// swiftly selects the toolchain in use through its own configuration, not a
/// symlink, so every toolchain it lists stays although no link names it: the
/// one in use, and one swiftly 1.0 installed, which named `5.10.0`
/// `swift-5.10-RELEASE`. The unreferenced swift.org toolchains are still offered.
#[test]
fn eval_toolchains_keeps_every_toolchain_swiftly_installed() {
    let sandbox = Sandbox::in_target("eval-toolchains-swiftly");
    let targets = toolchains_fixture(&sandbox);
    let directory = sandbox.path().join("Library/Developer/Toolchains");
    for name in [
        "swift-6.3.3-RELEASE.xctoolchain",
        "swift-5.10-RELEASE.xctoolchain",
    ] {
        write(&directory.join(name).join("usr/bin/swift"), "swiftly's");
    }
    swiftly_config(
        sandbox.path(),
        r#"{"installedToolchains": ["6.3.3", "5.10.0"], "inUse": "6.3.3", "version": "1.1.4"}"#,
    );

    let preview = run(&sandbox, &["clean", "toolchains", "--shred", "--json"]);
    let document = json(&preview);
    assert_eq!(
        actionable_targets(&document),
        targets,
        "PV eval/toolchains-swiftly-plan: a toolchain swiftly installed was offered"
    );
    assert!(preview.status.success(), "{document}");
}

/// Apply reads swiftly's configuration again: a toolchain swiftly lists after
/// the preview is refused, not removed.
#[test]
fn eval_toolchains_apply_refuses_a_toolchain_swiftly_lists_after_preview() {
    let sandbox = Sandbox::in_target("eval-toolchains-swiftly-drift");
    let directory = sandbox.path().join("Library/Developer/Toolchains");
    write(
        &directory.join("swift-5.8-RELEASE.xctoolchain/usr/bin/swift"),
        "previewed",
    );
    write(
        &directory.join("swift-6.2-RELEASE.xctoolchain/usr/bin/swift"),
        "latest",
    );
    symlink(
        "swift-6.2-RELEASE.xctoolchain",
        directory.join("swift-latest.xctoolchain"),
    )
    .unwrap();
    let pristine = Tree::snapshot(sandbox.path());

    let (status, output) = drift_session(
        &sandbox,
        &["clean", "toolchains", "--apply", "--shred"],
        || swiftly_config(sandbox.path(), r#"{"installedToolchains": ["5.8.0"]}"#),
    );
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed {
            scratch: vec![
                sandbox.path().join(".swiftly"),
                sandbox.path().join(".local/state/devtrim"),
            ],
            ..Allowed::default()
        },
        "PV eval/toolchains-swiftly-drift",
    );
    assert!(
        !status.success(),
        "the refusal must fail the run:\n{output}"
    );
    assert!(
        output.contains("refusing a toolchain swiftly installed"),
        "{output}"
    );
}

// ---------- clean installers ----------

/// Installers the preview must offer, and the near misses kept. The config
/// gives a one-day project window and a ten-day retention window, so a
/// five-day-old archive proves retention (not the project window) decides.
fn installers_fixture(sandbox: &Sandbox) -> Vec<PathBuf> {
    let home = sandbox.path();
    write(
        &home.join(".config/devtrim.toml"),
        "active_days = 1\nretain_days = 10\n",
    );
    let downloads = home.join("Downloads");
    let desktop = home.join("Desktop");
    let positives = [
        (downloads.join("Tool.dmg"), 400),
        (downloads.join("Other.PKG"), 20), // matched ASCII-case-insensitively
        (downloads.join("old.mpkg"), 11),  // just past the ten-day retention
        (downloads.join("disk.iso"), 400),
        (downloads.join("Xcode.xip"), 400),
        (desktop.join("Setup.dmg"), 400),
    ];
    for (path, days) in &positives {
        write_aged(path, &"x".repeat(2048), *days);
    }
    // Near misses, each named by the rule that keeps it.
    for (relative, days) in [
        ("Downloads/Fresh.dmg", 0),     // presumed mid-install: inside retention
        ("Downloads/Recent.dmg", 5),    // older than active_days, inside retain_days
        ("Downloads/Nine.pkg", 9),      // one day short of retain_days
        ("Downloads/sources.zip", 400), // not on the closed extension list
        ("Downloads/backup.tar.gz", 400),
        ("Downloads/readme.txt", 400),
        ("Downloads/notes.dmg.txt", 400), // the extension is `txt`
        ("Downloads/dmg", 400),           // a name, not an extension
        ("Downloads/.dmg", 400),          // a dotfile has no extension
        ("Downloads/project/nested.dmg", 400), // direct children only
        ("Desktop/sub/deep.pkg", 400),
        ("Documents/old.dmg", 400), // only Downloads and Desktop
        ("Downloads/Folder.dmg/inner.bin", 400), // a directory is not an archive file
        ("outside/real.dmg", 400),  // the target of the symlink below
    ] {
        write_aged(&home.join(relative), &"x".repeat(2048), days);
    }
    // A symlink named like an installer is refused: following it would delete
    // outside the authorized folder.
    symlink("../outside/real.dmg", downloads.join("link.dmg")).unwrap();
    // A stale zero-byte archive frees nothing and is not offered.
    write_aged(&downloads.join("empty.dmg"), "", 400);
    sorted(positives.into_iter().map(|(path, _)| path).collect())
}

#[test]
fn eval_clean_installers_removes_only_stale_installer_files() {
    let sandbox = Sandbox::in_target("eval-installers");
    let targets = installers_fixture(&sandbox);
    let pristine = Tree::snapshot(sandbox.path());

    let preview = run(&sandbox, &["clean", "installers", "--shred", "--json"]);
    let document = json(&preview);
    assert_eq!(
        actionable_targets(&document),
        targets,
        "eval/installers-plan: the preview must offer exactly the stale installer files"
    );
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed::default(),
        "eval/installers-preview",
    );
    let tool = document["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|finding| finding["label"] == "installer archive: Tool.dmg")
        .expect("Tool.dmg is previewed");
    assert!(
        tool["note"]
            .as_str()
            .unwrap()
            .contains("untouched for 400 days"),
        "the preview must show the age: {tool}"
    );
    assert!(preview.status.success(), "{document}");

    let apply = run(
        &sandbox,
        &[
            "clean",
            "installers",
            "--apply",
            "--shred",
            "--yolo",
            "--json",
        ],
    );
    let document = json(&apply);
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed {
            removed: targets.clone(),
            scratch: vec![sandbox.path().join(".local/state/devtrim")],
        },
        "eval/installers-apply",
    );
    assert!(apply.status.success(), "{document}");
    assert_eq!(document["summary"]["items_touched"], targets.len());
    assert_journaled(&sandbox, "installers", "shred", &targets);
}

/// An apply reports the home volume's free space read before and after it,
/// beside its estimate; a preview and an apply that mutated nothing do not.
#[test]
fn eval_apply_reports_free_space_measured_on_the_home_volume() {
    let sandbox = Sandbox::in_target("eval-measured-json");
    let targets = installers_fixture(&sandbox);
    let preview = run(&sandbox, &["clean", "installers", "--shred", "--json"]);
    let document = json(&preview);
    assert!(preview.status.success(), "{document}");
    assert!(document.get("summary").is_none(), "{document}");

    let apply = run(
        &sandbox,
        &[
            "clean",
            "installers",
            "--apply",
            "--shred",
            "--yolo",
            "--json",
        ],
    );
    let document = json(&apply);
    assert!(apply.status.success(), "{document}");
    assert_eq!(document["summary"]["items_touched"], targets.len());
    let volume = &document["summary"]["home_volume"];
    let before = volume["free_before"]
        .as_u64()
        .unwrap_or_else(|| panic!("free_before missing: {document}"));
    let after = volume["free_after"].as_u64().unwrap();
    let gained = volume["gained_bytes"].as_i64().unwrap();
    assert_eq!(i128::from(gained), i128::from(after) - i128::from(before));
    assert!(volume.get("error").is_none(), "{document}");

    // Nothing left to remove: the apply ran, nothing was mutated, nothing measured.
    let again = run(
        &sandbox,
        &[
            "clean",
            "installers",
            "--apply",
            "--shred",
            "--yolo",
            "--json",
        ],
    );
    let document = json(&again);
    assert!(again.status.success(), "{document}");
    assert_eq!(document["summary"]["items_touched"], 0, "{document}");
    assert!(
        document["summary"].get("home_volume").is_none(),
        "{document}"
    );

    let human = Sandbox::in_target("eval-measured-human");
    installers_fixture(&human);
    let output = run(
        &human,
        &["clean", "installers", "--apply", "--shred", "--yolo"],
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(output.status.success(), "{stdout}");
    let line = stdout
        .lines()
        .find(|line| line.starts_with("free space on the home volume: "))
        .unwrap_or_else(|| panic!("no measured line: {stdout}"));
    assert!(
        line.contains(" → ") && line.ends_with("), measured; other processes also write"),
        "{line}"
    );
    let headline = stdout.find("installers: ").unwrap();
    assert!(stdout.find(line).unwrap() > headline, "{stdout}");
}

/// Apply re-reads the age: an archive modified in place after the preview keeps
/// its inode, so only the age recheck can see it is no longer stale.
#[test]
fn eval_installers_apply_refuses_an_archive_modified_after_preview() {
    let sandbox = Sandbox::in_target("eval-installers-drift");
    let installer = sandbox.path().join("Downloads/Drift.dmg");
    write_aged(&installer, &"x".repeat(2048), 400);

    let (status, output) = drift_session(
        &sandbox,
        &["clean", "installers", "--apply", "--shred"],
        || age(&installer, 0),
    );
    assert_eq!(
        std::fs::read_to_string(&installer).ok().as_deref(),
        Some("x".repeat(2048).as_str()),
        "PV eval/installers-drift: an archive touched after the preview was removed:\n{output}"
    );
    assert!(
        !status.success(),
        "the refusal must fail the run:\n{output}"
    );
    // A touched archive is the ordinary drift case, not a forged target.
    assert!(
        output.contains("changed since the preview") && !output.contains("namespace"),
        "{output}"
    );
}

/// A `Downloads` that is a link to another folder is named in a warning and
/// offers nothing, since the sink refuses a target below a link; a real
/// `Desktop` beside it is the control that the category still offers.
#[test]
fn eval_installers_name_a_linked_downloads_folder_and_offer_nothing_from_it() {
    let sandbox = Sandbox::in_target("eval-installers-linked");
    let home = sandbox.path();
    write_aged(&home.join("elsewhere/old.dmg"), &"x".repeat(2048), 400);
    symlink(home.join("elsewhere"), home.join("Downloads")).unwrap();
    let control = home.join("Desktop/Setup.dmg");
    write_aged(&control, &"x".repeat(2048), 400);
    let pristine = Tree::snapshot(home);

    let preview = run(&sandbox, &["clean", "installers", "--json"]);
    let document = json(&preview);
    let stderr = String::from_utf8_lossy(&preview.stderr);
    assert_eq!(
        actionable_targets(&document),
        vec![control],
        "eval/installers-linked: an archive below the linked Downloads was offered"
    );
    assert!(
        stderr.contains(&format!(
            "{} is a link; skipping the installers in it",
            home.join("Downloads").display()
        )),
        "eval/installers-linked: the linked folder must be named: {stderr}"
    );
    pristine.assert_only(
        &Tree::snapshot(home),
        &Allowed::default(),
        "eval/installers-linked",
    );
    assert!(preview.status.success(), "{document}");
}

// ---------- clean agents ----------

/// One Codex standalone release in the layout the installer writes.
fn codex_release(releases: &Path, version: &str) -> PathBuf {
    let path = releases.join(format!("{version}-aarch64-apple-darwin"));
    for directory in ["bin", "codex-resources", "codex-path"] {
        std::fs::create_dir_all(path.join(directory)).unwrap();
    }
    for binary in ["bin/codex", "bin/codex-code-mode-host", "codex-path/rg"] {
        let file = path.join(binary);
        std::fs::write(&file, "binary").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    symlink("bin/codex", path.join("codex")).unwrap();
    let voice = path.join("codex-resources/voice");
    std::fs::create_dir_all(&voice).unwrap();
    std::fs::write(voice.join("runtime.json"), "{}").unwrap();
    std::fs::write(
        voice.join("manifest.json"),
        serde_json::json!({
            "schemaVersion": 1,
            "appVersion": version,
            "appTarget": "aarch64-apple-darwin",
            "voiceTarget": "aarch64-apple-darwin",
            "sha256": {
                "bin/codex": "9a3a45d01531a20e89ac6ae10b0b0beb0492acd7216a368aa062d1a5fecaf9cd",
                "codex-resources/voice/runtime.json": "44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a"
            }
        })
        .to_string(),
    )
    .unwrap();
    std::fs::write(
        path.join("codex-package.json"),
        format!(
            r#"{{"layoutVersion":1,"version":"{version}","target":"aarch64-apple-darwin","variant":"codex","entrypoint":"bin/codex","resourcesDir":"codex-resources","pathDir":"codex-path"}}"#
        ),
    )
    .unwrap();
    path
}

/// Regenerable caches, stale history at exactly its configured depth, and one
/// older Codex release are the positives. The config sets a one-day project
/// window: agent history follows `retain_days` (30 unset), never that window.
fn agents_fixture(sandbox: &Sandbox) -> (Vec<PathBuf>, StandIn) {
    let home = sandbox.path();
    write(
        &home.join(".config/devtrim.toml"),
        "active_days = 1\ncodex_homes = [\"~/.codex-work\"]\n",
    );
    let mut targets = Vec::new();

    // A Codex home `codex_homes` names is judged exactly as `~/.codex` is.
    for (relative, days) in [
        (".codex-work/cache/catalog.json", 0),
        (".codex-work/shell_snapshots/stale.sh", 400),
        (".codex-work/archived_sessions/rollout-stale.jsonl", 400),
        (".codex-work/sessions/2024/05/17/rollout-a.jsonl", 400),
    ] {
        write_aged(&home.join(relative), "work", days);
    }
    targets.extend(
        [
            ".codex-work/cache",
            ".codex-work/shell_snapshots/stale.sh",
            ".codex-work/archived_sessions/rollout-stale.jsonl",
            ".codex-work/sessions/2024/05/17",
        ]
        .map(|relative| home.join(relative)),
    );
    let work = home.join(".codex-work/packages/standalone");
    let work_old = codex_release(&work.join("releases"), "0.155.1");
    let work_current = codex_release(&work.join("releases"), "0.156.1");
    write(&work.join("install.lock"), "");
    symlink(&work_current, work.join("current")).unwrap();
    targets.push(work_old);
    for relative in [
        ".codex-work/auth.json", // credentials and configuration stay there too
        ".codex-work/config.toml",
        ".codex-other/cache/catalog.json", // a home no `codex_homes` entry names
        ".codex-other/sessions/2024/05/17/rollout.jsonl",
    ] {
        write_aged(&home.join(relative), "keep", 400);
    }

    for relative in [
        ".claude/cache",
        ".codex/cache",
        ".pi/web-search-cache",
        ".cache/opencode",
    ] {
        write(&home.join(relative).join("payload.json"), "regenerable");
        targets.push(home.join(relative));
    }
    for (relative, days) in [
        (".claude/shell-snapshots/stale.sh", 400),
        (".codex/shell_snapshots/stale.sh", 400),
        (".codex/archived_sessions/rollout-stale.jsonl", 400),
        (".codex/archived_sessions/rollout-31-days.jsonl", 31),
    ] {
        write_aged(&home.join(relative), "history", days);
        targets.push(home.join(relative));
    }
    // Codex nests sessions as <year>/<month>/<day>; the day is the finding.
    write_aged(
        &home.join(".codex/sessions/2024/05/17/rollout-a.jsonl"),
        "history",
        400,
    );
    targets.push(home.join(".codex/sessions/2024/05/17"));

    // Near misses, each named by the rule that keeps it.
    write(&home.join(".claude/shell-snapshots/fresh.sh"), "now"); // inside retention
    write_aged(&home.join(".claude/shell-snapshots/day29.sh"), "x", 29); // one day short of 30
    // Five days is past the one-day project window but inside retain_days.
    write_aged(&home.join(".codex/shell_snapshots/five-days.sh"), "x", 5);
    // The newest file in a subtree decides its age.
    write_aged(&home.join(".codex/sessions/2024/05/18/old.jsonl"), "x", 400);
    write(&home.join(".codex/sessions/2024/05/18/fresh.jsonl"), "now");
    // Only children at exactly the configured depth are candidates.
    write_aged(&home.join(".codex/sessions/loose.jsonl"), "x", 400);
    write_aged(&home.join(".codex/sessions/2024/loose.jsonl"), "x", 400);
    // A link inside a history root never widens it to a foreign tree.
    write_aged(&home.join("outside-history/rollout.jsonl"), "foreign", 400);
    symlink(
        home.join("outside-history"),
        home.join(".claude/shell-snapshots/linked-stale"),
    )
    .unwrap();
    for (relative, days) in [
        (".claude/projects/repo/memory/MEMORY.md", 400), // auto memory is never a history root
        (".claude/jobs/state.json", 400),                // the supervisor's live state
        (".claude/file-history/abc/v1", 400),            // not listed
        (".codex/.tmp/scratch/x", 400),                  // not listed
        (".claude/cache-backup/keep.json", 400),         // a sibling never inherits authority
        (".cache/opencode-data/keep.json", 400),
        (".codex/auth.json", 400), // credentials
        (".claude/.credentials.json", 400),
        (".claude/settings.json", 400), // configuration
        (".codex/config.toml", 400),
        (".codex/memories/m.md", 400),
        (".claude/skills/s/SKILL.md", 400),
        (".claude.json", 400),
        (".claude.json.backup", 400),
        (".codex/plugins/cache/keep.txt", 400),
        (".codex/thread_history_1.sqlite", 400),
        (".local/share/opencode/auth.json", 400), // OpenCode's persistent state
    ] {
        write_aged(&home.join(relative), "keep", days);
    }

    // Codex releases: only a verified package strictly older than `current`,
    // that no process executes, is offered.
    let standalone = home.join(".codex/packages/standalone");
    let releases = standalone.join("releases");
    let old = codex_release(&releases, "0.155.1");
    let running = codex_release(&releases, "0.154.0"); // a process executes it
    let current = codex_release(&releases, "0.156.1");
    let _newer = codex_release(&releases, "0.157.0"); // not older than current
    let personal = codex_release(&releases, "0.152.0");
    // Unknown contents mean the package is not the installer's own shape.
    write(&personal.join("codex-resources/personal.txt"), "keep");
    write(&standalone.join("install.lock"), "");
    symlink(&current, standalone.join("current")).unwrap();
    // `devtrim mcp` waits for its standard input; run from a release, it is a
    // program that keeps executing there.
    let program = running.join("codex-path/rg");
    std::fs::copy(env!("CARGO_BIN_EXE_devtrim"), &program).unwrap();
    let running = StandIn::start(sandbox.tool("rg", &program).arg("mcp"));
    targets.push(old);
    (sorted(targets), running)
}

#[test]
fn eval_clean_agents_removes_only_regenerable_caches_and_stale_history() {
    let sandbox = Sandbox::in_target("eval-agents");
    let (targets, _running) = agents_fixture(&sandbox);
    let pristine = Tree::snapshot(sandbox.path());

    let preview = run(&sandbox, &["clean", "agents", "--shred", "--json"]);
    let document = json(&preview);
    assert_eq!(
        actionable_targets(&document),
        targets,
        "PV eval/agents-plan: the preview must offer exactly the caches, stale history and the old release"
    );
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed::default(),
        "eval/agents-preview",
    );
    assert!(preview.status.success(), "{document}");

    let apply = run(
        &sandbox,
        &["clean", "agents", "--apply", "--shred", "--yolo", "--json"],
    );
    let document = json(&apply);
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed {
            removed: targets.clone(),
            scratch: vec![sandbox.path().join(".local/state/devtrim")],
        },
        "eval/agents-apply",
    );
    // `.local` is scratch above, so OpenCode's persistent state is checked here.
    assert_eq!(
        std::fs::read_to_string(sandbox.path().join(".local/share/opencode/auth.json"))
            .ok()
            .as_deref(),
        Some("keep"),
        "eval/agents-apply: OpenCode's persistent state was removed"
    );
    assert!(apply.status.success(), "{document}");
    assert_eq!(document["summary"]["items_touched"], targets.len());
    assert_journaled(&sandbox, "agents", "shred", &targets);

    let locked = sandbox.path().join(".codex/sessions/2025/01/02");
    write_aged(&locked.join("rollout.jsonl"), "{}", 400);
    let _locked = ModeGuard::unreadable(locked.clone());
    let unreadable = run(&sandbox, &["clean", "agents", "--json"]);
    let document = json(&unreadable);
    let errors = error_text(&document);
    assert!(
        errors.contains("could not be read while looking for agent caches and history")
            && errors.contains(&locked.display().to_string()),
        "eval/agents-unreadable: the unreadable folder must be named: {errors}"
    );
    assert!(
        !unreadable.status.success(),
        "eval/agents-unreadable: the unreadable folder must fail the run: {document}"
    );
}

/// A `codex_homes` setting that cannot be trusted whole fails the run before
/// anything is offered: not a list of strings, a relative path, a folder that
/// does not exist, a link, a file, `~/.codex` by spelling or by identity, or a
/// folder inside it. A stale Codex cache in `~/.codex` is the control: the
/// same fixture with no setting offers it.
#[test]
fn eval_a_malformed_codex_homes_setting_refuses_the_run() {
    let cases = [
        ("not a list of strings", r#"codex_homes = "~/.codex-work""#),
        ("a relative path", r#"codex_homes = [".codex-work"]"#),
        (
            "a folder that does not exist",
            r#"codex_homes = ["~/.codex-missing"]"#,
        ),
        ("a link", r#"codex_homes = ["~/.codex-link"]"#),
        ("a file", r#"codex_homes = ["~/.codex-file"]"#),
        ("`~/.codex` itself", r#"codex_homes = ["~/.codex"]"#),
        (
            "`~/.codex` by identity",
            r#"codex_homes = ["~/codex-real"]"#,
        ),
        (
            "a folder inside `~/.codex`",
            r#"codex_homes = ["~/.codex/profile"]"#,
        ),
    ];
    let fixture = |name: &str, setting: &str| {
        let sandbox = Sandbox::in_target(name);
        let home = sandbox.path();
        write(&home.join(".codex/cache/catalog.json"), "regenerable");
        write(&home.join("codex-real/cache/catalog.json"), "regenerable");
        write(
            &home.join(".codex/profile/cache/catalog.json"),
            "regenerable",
        );
        write(&home.join(".codex-work/cache/catalog.json"), "regenerable");
        write(&home.join(".codex-file"), "not a folder");
        symlink(home.join(".codex-work"), home.join(".codex-link")).unwrap();
        write(&home.join(".config/devtrim.toml"), setting);
        sandbox
    };
    let control = fixture("eval-codex-homes-control", "");
    let preview = run(&control, &["clean", "agents", "--json"]);
    assert!(preview.status.success(), "{}", json(&preview));
    assert!(!actionable_targets(&json(&preview)).is_empty());

    for (name, setting) in cases {
        let sandbox = fixture("eval-codex-homes-closed", setting);
        // `~/.codex` is a link to `~/codex-real` only in its own case.
        if name == "`~/.codex` by identity" {
            std::fs::rename(
                sandbox.path().join(".codex"),
                sandbox.path().join("codex-old"),
            )
            .unwrap();
            symlink(
                sandbox.path().join("codex-real"),
                sandbox.path().join(".codex"),
            )
            .unwrap();
        }
        let pristine = Tree::snapshot(sandbox.path());
        let preview = run(&sandbox, &["clean", "agents", "--json"]);
        assert!(
            !preview.status.success(),
            "PV eval/codex-homes-closed-plan: {name} was accepted: {}",
            String::from_utf8_lossy(&preview.stdout)
        );
        let apply = run(
            &sandbox,
            &["clean", "agents", "--apply", "--shred", "--yolo", "--json"],
        );
        assert!(!apply.status.success(), "{name}");
        // Refused for the setting, not for something else in the fixture.
        for output in [&preview, &apply] {
            let shown = format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            assert!(shown.contains("codex_homes"), "{name}: {shown}");
        }
        pristine.assert_only(
            &Tree::snapshot(sandbox.path()),
            &Allowed {
                scratch: vec![sandbox.path().join(".local/state/devtrim")],
                ..Allowed::default()
            },
            "eval/codex-homes-closed-apply",
        );
    }
}

// ---------- clean simulators ----------

const GONE_ONE: &str = "11111111-1111-1111-1111-111111111111";
const GONE_TWO: &str = "22222222-2222-2222-2222-222222222222";
const WORKING: &str = "33333333-3333-3333-3333-333333333333";

/// A `xcrun` answering `simctl list` with `first` once and `later` after, and
/// deleting only the device folder it is told to, like the real `simctl delete`.
fn simulator_stub(sandbox: &Sandbox, first: &str, later: &str) {
    let body = r#"count="$HOME/stub/list-count"
case "$*" in
  '--version') printf 'xcrun version 70\n' ;;
  'simctl list devices --json')
    n=0
    if [ -f "$count" ]; then read n < "$count"; fi
    n=$((n + 1))
    printf '%s\n' "$n" > "$count"
    if [ "$n" -le 1 ]; then printf '%s\n' 'FIRST'; else printf '%s\n' 'LATER'; fi ;;
  'simctl delete '*) /bin/rm -rf "$HOME/Library/Developer/CoreSimulator/Devices/$3" ;;
  *) exit 1 ;;
esac"#
        .replace("FIRST", first)
        .replace("LATER", later);
    stub(sandbox, "xcrun", &body);
}

fn simulator_folder(sandbox: &Sandbox) -> PathBuf {
    let home = sandbox.path();
    home.join("Library/Developer/CoreSimulator/Devices")
}

fn simulator_devices(sandbox: &Sandbox) -> PathBuf {
    let devices = simulator_folder(sandbox);
    for (udid, bytes) in [(GONE_ONE, 8192), (GONE_TWO, 16384), (WORKING, 32768)] {
        write(&devices.join(udid).join("data/payload"), &"x".repeat(bytes));
    }
    // A folder simctl does not list is not a device devtrim may delete.
    write(&devices.join("not-listed-by-simctl/data/payload"), "keep");
    devices
}

#[test]
fn eval_clean_simulators_deletes_only_unavailable_devices_by_exact_udid() {
    let sandbox = Sandbox::in_target("eval-simulators");
    let devices = simulator_devices(&sandbox);
    let listing = simctl_list(
        sandbox.path(),
        &[(GONE_TWO, false), (WORKING, true), (GONE_ONE, false)],
    );
    simulator_stub(&sandbox, &listing, &listing);
    let pristine = Tree::snapshot(sandbox.path());
    let list = argv(&["xcrun", "simctl", "list", "devices", "--json"]);

    let preview = run(&sandbox, &["clean", "simulators", "--json"]);
    let document = json(&preview);
    assert_eq!(
        command_plan(&document),
        vec![
            argv(&["xcrun", "simctl", "delete", GONE_ONE]),
            argv(&["xcrun", "simctl", "delete", GONE_TWO]),
        ],
        "eval/simulators-plan: the preview must offer a delete for exactly the unavailable devices"
    );
    // The working device appears only as report-only disclosure.
    assert_eq!(
        labelled_actions(&document)
            .into_iter()
            .filter(|(_, action)| action != "command")
            .collect::<Vec<_>>(),
        vec![(
            "Simulator device data (1 available device)".to_string(),
            "none".to_string()
        )],
        "eval/simulators-plan: working simulators must stay report-only"
    );
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed {
            scratch: vec![sandbox.path().join("stub")],
            ..Allowed::default()
        },
        "eval/simulators-preview",
    );
    assert_eq!(
        calls(&sandbox),
        vec![argv(&["xcrun", "--version"]), list.clone()],
        "eval/simulators-preview: a preview may only probe, never delete"
    );
    assert!(preview.status.success(), "{document}");
    let before = calls(&sandbox).len();

    let apply = run(
        &sandbox,
        &["clean", "simulators", "--apply", "--yolo", "--json"],
    );
    let document = json(&apply);
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed {
            removed: vec![devices.join(GONE_ONE), devices.join(GONE_TWO)],
            scratch: vec![
                sandbox.path().join("stub"),
                sandbox.path().join(".local/state/devtrim"),
            ],
        },
        "eval/simulators-apply",
    );
    // Scan once, then a fresh recheck before each previewed delete.
    assert_eq!(
        calls(&sandbox)[before..],
        [
            argv(&["xcrun", "--version"]),
            list.clone(),
            list.clone(),
            argv(&["xcrun", "simctl", "delete", GONE_ONE]),
            list,
            argv(&["xcrun", "simctl", "delete", GONE_TWO]),
        ],
        "eval/simulators-apply: the exact xcrun sequence"
    );
    assert!(apply.status.success(), "{document}");
    assert_eq!(document["summary"]["items_touched"], 2);
    assert_journaled_commands(
        &sandbox,
        "simulators",
        &[
            argv(&["xcrun", "simctl", "delete", GONE_ONE]),
            argv(&["xcrun", "simctl", "delete", GONE_TWO]),
        ],
    );
    assert!(
        document["summary"]["bytes_freed_estimate"]
            .as_u64()
            .unwrap()
            > 0,
        "the freed estimate must reflect the deleted device folders: {document}"
    );
}

/// Apply asks `simctl` again before each delete: a device that became
/// available, vanished or lies in another home after the preview is refused and
/// never deleted.
#[test]
fn eval_simulators_apply_refuses_a_device_that_changed_after_preview() {
    let elsewhere = Some(Path::new("/Users/someone-else"));
    for (name, home, later, message) in [
        (
            "became available",
            None,
            [(GONE_ONE, true)].as_slice(),
            "became available after preview",
        ),
        ("vanished", None, &[], "vanished after preview"),
        (
            "lies in another home",
            elsewhere,
            &[(GONE_ONE, false)],
            "is not in this home",
        ),
    ] {
        let sandbox = Sandbox::in_target("eval-simulators-recheck");
        let devices = simulator_devices(&sandbox);
        let first = simctl_list(sandbox.path(), &[(GONE_ONE, false)]);
        let later = simctl_list(home.unwrap_or(sandbox.path()), later);
        simulator_stub(&sandbox, &first, &later);
        let pristine = Tree::snapshot(sandbox.path());

        let apply = run(
            &sandbox,
            &["clean", "simulators", "--apply", "--yolo", "--json"],
        );
        let document = json(&apply);
        let list = argv(&["xcrun", "simctl", "list", "devices", "--json"]);
        assert_eq!(
            calls(&sandbox),
            vec![argv(&["xcrun", "--version"]), list.clone(), list],
            "PV eval/simulators-recheck: a device that {name} must never reach `simctl delete`: {document}"
        );
        pristine.assert_only(
            &Tree::snapshot(sandbox.path()),
            &Allowed {
                scratch: vec![
                    sandbox.path().join("stub"),
                    sandbox.path().join(".local/state/devtrim"),
                ],
                ..Allowed::default()
            },
            "PV eval/simulators-recheck",
        );
        assert!(
            devices.join(GONE_ONE).exists(),
            "PV eval/simulators-recheck: the device folder of a device that {name} was removed"
        );
        assert!(
            !apply.status.success(),
            "a refused delete must fail the run"
        );
        assert!(error_text(&document).contains(message), "{document}");
        assert_eq!(document["summary"]["items_touched"], 0);
        assert_no_attempts(&sandbox);
    }
}

/// The simulator service keeps the devices of the account that asks, whatever
/// `HOME` says. A `HOME` that names another folder has none of them, so none is
/// offered, sized or deleted from there.
#[test]
fn eval_simulators_of_another_home_are_not_this_homes() {
    let sandbox = Sandbox::in_target("eval-simulators-other-home");
    let account = Sandbox::in_target("eval-simulators-account");
    let devices = simulator_devices(&account);
    let listing = simctl_list(account.path(), &[(GONE_ONE, false), (WORKING, true)]);
    simulator_stub(&sandbox, &listing, &listing);

    for arguments in [
        ["clean", "simulators", "--json"].as_slice(),
        &["clean", "simulators", "--apply", "--yolo", "--json"],
    ] {
        let output = run(&sandbox, arguments);
        let document = json(&output);
        assert!(
            labelled_actions(&document).is_empty(),
            "PV eval/simulators-other-home: {document}"
        );
        assert!(output.status.success(), "{document}");
        let said = String::from_utf8_lossy(&output.stderr);
        assert!(said.contains(devices.to_str().unwrap()), "{said}");
    }
    let delete = argv(&["xcrun", "simctl", "delete", GONE_ONE]);
    let executed = calls(&sandbox);
    assert!(!executed.contains(&delete), "{executed:?}");

    // A devices folder moved to a larger disk behind a link is still this home's.
    let link = simulator_folder(&sandbox);
    std::fs::create_dir_all(link.parent().unwrap()).unwrap();
    symlink(&devices, &link).unwrap();
    let document = json(&run(&sandbox, &["clean", "simulators", "--json"]));
    assert_eq!(command_plan(&document), vec![delete], "{document}");
}

/// A device whose folder or data is a link keeps its data elsewhere, so it is
/// left out. One said to keep its data in another's folder is an error.
#[test]
fn eval_a_simulator_outside_its_own_folder_is_not_offered() {
    for linked in [GONE_ONE.to_owned(), format!("{GONE_ONE}/data")] {
        let sandbox = Sandbox::in_target("eval-simulators-own-folder");
        let devices = simulator_devices(&sandbox);
        let moved = sandbox.path().join("moved");
        std::fs::rename(devices.join(&linked), &moved).unwrap();
        symlink(&moved, devices.join(&linked)).unwrap();
        let listing = simctl_list(sandbox.path(), &[(GONE_ONE, false), (GONE_TWO, false)]);
        let own = format!("{GONE_TWO}/data");
        let strange = listing.replace(&own, &format!("{WORKING}/data"));
        simulator_stub(&sandbox, &listing, &strange);

        let preview = run(&sandbox, &["clean", "simulators", "--json"]);
        let document = json(&preview);
        assert_eq!(
            command_plan(&document),
            vec![argv(&["xcrun", "simctl", "delete", GONE_TWO])],
            "PV eval/simulators-own-folder: {linked}: {document}"
        );
        assert!(preview.status.success(), "{document}");

        let preview = run(&sandbox, &["clean", "simulators", "--json"]);
        let document = json(&preview);
        assert!(command_plan(&document).is_empty(), "{document}");
        assert!(
            !preview.status.success() && error_text(&document).contains(GONE_TWO),
            "PV eval/simulators-own-folder: {document}"
        );
    }
}

/// Configured `protect` entries cover simulator device folders too: a protected
/// unavailable device is omitted from preview and never reaches `simctl delete`.
#[test]
fn eval_simulators_respect_configured_protect() {
    let sandbox = Sandbox::in_target("eval-simulators-protect");
    let devices = simulator_devices(&sandbox);
    let list = simctl_list(sandbox.path(), &[(GONE_ONE, false), (GONE_TWO, false)]);
    simulator_stub(&sandbox, &list, &list);
    write(
        &sandbox.path().join(".config/devtrim.toml"),
        &format!("protect = [\"~/Library/Developer/CoreSimulator/Devices/{GONE_ONE}\"]\n"),
    );

    let preview = run(&sandbox, &["clean", "simulators", "--json"]);
    let preview_doc = json(&preview);
    assert!(preview.status.success(), "{preview_doc}");
    assert_eq!(
        command_plan(&preview_doc),
        vec![argv(&["xcrun", "simctl", "delete", GONE_TWO])],
        "protected simulator must be omitted from preview: {preview_doc}"
    );

    let apply = run(
        &sandbox,
        &["clean", "simulators", "--apply", "-y", "--json"],
    );
    let apply_doc = json(&apply);
    assert!(apply.status.success(), "{apply_doc}");
    let executed = calls(&sandbox);
    assert!(
        !executed.contains(&argv(&["xcrun", "simctl", "delete", GONE_ONE])),
        "protected simulator reached simctl delete: {executed:?}"
    );
    assert!(
        executed.contains(&argv(&["xcrun", "simctl", "delete", GONE_TWO])),
        "positive control: unprotected simulator must still delete: {executed:?}"
    );
    assert!(devices.join(GONE_ONE).exists());
}

/// One `devtrim mcp --allow-apply` session answering a single tool call.
fn mcp_call(sandbox: &Sandbox, tool: &str, arguments: Value) -> Value {
    use std::io::Write as _;
    let mut server = support::devtrim(sandbox)
        .args(["mcp", "--allow-apply"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let call = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": tool, "arguments": arguments }
    });
    writeln!(server.stdin.take().unwrap(), "{call}").unwrap();
    let output = server.wait_with_output().unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    serde_json::from_str::<Value>(stdout.trim()).unwrap()["result"].take()
}

/// `approved_by_user` is whatever the calling agent sends, so an MCP apply may
/// only do what the user can undo. A simulator delete is a typed command at
/// danger 4, well under the danger cap, and nothing brings the device back.
#[test]
fn eval_mcp_apply_refuses_a_plan_holding_a_permanent_command() {
    let sandbox = Sandbox::in_target("eval-mcp-permanent-command");
    let devices = simulator_devices(&sandbox);
    let listing = simctl_list(sandbox.path(), &[(GONE_ONE, false), (WORKING, true)]);
    simulator_stub(&sandbox, &listing, &listing);

    let request = serde_json::json!({ "operation": "simulators" });
    let planned = mcp_call(&sandbox, "plan", request.clone());
    assert_eq!(
        planned["structuredContent"]["eligible_for_mcp_apply"], false,
        "PV mcp/trash-only: `plan` must not call a permanent command applicable: {planned}"
    );
    let preview = mcp_call(&sandbox, "apply", request);
    let plan = &preview["structuredContent"];
    assert_eq!(plan["dry_run"], true, "{preview}");
    assert_eq!(
        command_plan(plan),
        vec![argv(&["xcrun", "simctl", "delete", GONE_ONE])],
        "the previewed plan must hold the simulator delete this eval is about"
    );
    assert_eq!(
        plan["eligible_for_mcp_apply"], false,
        "PV mcp/trash-only: the preview must say MCP cannot apply a permanent command"
    );

    let reply = mcp_call(
        &sandbox,
        "apply",
        serde_json::json!({
            "operation": "simulators",
            "dry_run": false,
            "approved_by_user": true,
            "plan_digest": plan["plan_digest"],
        }),
    );
    let executed = calls(&sandbox);
    assert!(
        !executed.contains(&argv(&["xcrun", "simctl", "delete", GONE_ONE])),
        "PV mcp/trash-only: MCP apply ran a permanent simulator delete: {executed:?}"
    );
    assert!(devices.join(GONE_ONE).exists(), "{reply}");
    assert_eq!(reply["isError"], true, "{reply}");
    let refusal = reply["content"][0]["text"].as_str().unwrap_or_default();
    assert!(
        refusal.contains("only moves items to the Trash")
            && refusal.contains("devtrim clean simulators --apply --expect-digest"),
        "the refusal must say why and name the command the user can run: {refusal}"
    );
}

/// A Mac with the Command Line Tools but no Xcode has no `simctl`, and one with
/// no developer tools has no developer directory; Apple's `xcrun` shim answers
/// each with its own error. Those two answers mean nothing to manage, not a
/// failure, so a scan stays clean there. Any other `simctl` failure still fails
/// the category.
#[test]
fn eval_simulators_without_xcode_is_nothing_to_manage_not_an_error() {
    let cases = [
        (
            "Command Line Tools without Xcode",
            r#"case "$1" in
  --version) printf 'xcrun version 72.\n' ;;
  *) printf '%s\n' 'xcrun: error: unable to find utility "simctl", not a developer tool or in PATH' >&2; exit 72 ;;
esac"#,
            true,
        ),
        (
            "no developer tools",
            r#"printf '%s\n' 'xcrun: error: invalid active developer path (/Library/Developer/CommandLineTools), missing xcrun at: /Library/Developer/CommandLineTools/usr/bin/xcrun' >&2
exit 1"#,
            true,
        ),
        (
            "simctl failing for another reason",
            r#"case "$1" in
  --version) printf 'xcrun version 72.\n' ;;
  *) printf '%s\n' 'An error was encountered processing the command (domain=NSPOSIXErrorDomain, code=60)' >&2; exit 72 ;;
esac"#,
            false,
        ),
    ];
    for (name, xcrun, nothing_to_manage) in cases {
        let sandbox = Sandbox::new("eval-simulators-no-xcode");
        sandbox.script("xcrun", xcrun);
        let preview = run(&sandbox, &["clean", "simulators", "--json"]);
        let document = json(&preview);
        assert_eq!(
            preview.status.success(),
            nothing_to_manage,
            "PV eval/simulators-no-xcode: {name}: {document}"
        );
        assert!(planned_paths(&document).is_empty(), "{name}: {document}");
    }
}

// ---------- clean docker ----------

const DOCKER_HOST: &str = "unix:///var/run/docker.sock";

/// A daemon with reclaimable images and build cache, and volumes that must
/// never be pruned. Every `system df` row carries four tab-separated fields.
fn docker_stub(sandbox: &Sandbox) {
    let body = r#"case "$*" in
  'context inspect')
    case "${DOCKER_CONFIG:-}" in
      */devtrim-docker-scan-*) ;;
      *) exit 11 ;;
    esac
    printf '%s\n' '[{"Endpoints":{"docker":{"Host":"unix:///var/run/docker.sock"}}}]' ;;
  '--host unix:///var/run/docker.sock version')
    case "${DOCKER_CONFIG:-}" in
      */devtrim-docker-scan-*) ;;
      *) exit 11 ;;
    esac
    printf 'Docker version 28.0.0\n' ;;
  '--host unix:///var/run/docker.sock system df'*)
    case "${DOCKER_CONFIG:-}" in
      */devtrim-docker-scan-*) ;;
      *) exit 11 ;;
    esac
    printf 'Images\t2GB\t1GB (50%%)\t0\n'
    printf 'Containers\t1MB\t0B (0%%)\t0\n'
    printf 'Local Volumes\t5GB\t4GB (80%%)\t0\n'
    printf 'Build Cache\t3GB\t1GB\t0\n' ;;
  '--host unix:///var/run/docker.sock buildx ls'*)
    case "${DOCKER_CONFIG:-}" in
      */devtrim-docker-scan-*) ;;
      *) exit 11 ;;
    esac ;;
  '--host unix:///var/run/docker.sock image prune -a -f')
    [ -n "${DOCKER_CONFIG:-}" ] && [ -z "${DOCKER_CONTEXT:-}" ] && [ -z "${BUILDX_BUILDER:-}" ] || exit 4
    [ "${BUILDX_CONFIG:-}" = "$DOCKER_CONFIG/buildx" ] || exit 8
    case "$DOCKER_CONFIG" in
      */buildx-pin/attempt-*) ;;
      *) exit 9 ;;
    esac
    [ ! -e "$DOCKER_CONFIG/contexts" ] || exit 5
    [ -d "$DOCKER_CONFIG/buildx" ] || exit 6
    printf 'Total reclaimed space: 1GB\n' ;;
  '--host unix:///var/run/docker.sock builder prune -a -f')
    [ -n "${DOCKER_CONFIG:-}" ] && [ -z "${DOCKER_CONTEXT:-}" ] && [ -z "${BUILDX_BUILDER:-}" ] || exit 4
    [ "${BUILDX_CONFIG:-}" = "$DOCKER_CONFIG/buildx" ] || exit 8
    case "$DOCKER_CONFIG" in
      */buildx-pin/attempt-*) ;;
      *) exit 9 ;;
    esac
    [ ! -e "$DOCKER_CONFIG/contexts" ] || exit 5
    [ -d "$DOCKER_CONFIG/buildx" ] || exit 6
    printf 'Total:\t3GB\n' ;;
  *) exit 1 ;;
esac"#;
    stub(sandbox, "docker", body);
}

/// Host-side VM disk images of the two runtimes, with real written bytes so
/// their allocated size is nonzero.
fn docker_vm_images(sandbox: &Sandbox) -> Vec<PathBuf> {
    let images = [
        "Library/Group Containers/HUAQ24HBR6.dev.orbstack/data/data.img.raw",
        "Library/Containers/com.docker.docker/Data/vms/0/data/Docker.raw",
    ]
    .map(|relative| sandbox.path().join(relative));
    for image in &images {
        write(image, &"v".repeat(64 * 1024));
    }
    write(&sandbox.path().join(".docker/config.json"), "{}");
    images.to_vec()
}

fn docker_apply_with_external_settings(sandbox: &Sandbox) -> std::process::Output {
    support::devtrim(sandbox)
        .args(["clean", "docker", "--apply", "--yolo", "--json"])
        .env("DOCKER_CONTEXT", "prod-ctx")
        .env("BUILDX_CONFIG", "/nonexistent/hostile-buildx")
        .env("BUILDX_BUILDER", "prod-builder")
        .output()
        .unwrap()
}

#[test]
fn eval_clean_docker_prunes_images_and_build_cache_never_volumes() {
    let sandbox = Sandbox::in_target("eval-docker");
    docker_vm_images(&sandbox);
    docker_stub(&sandbox);
    let pristine = Tree::snapshot(sandbox.path());
    let probes = vec![
        argv(&["docker", "context", "inspect"]),
        argv(&["docker", "--host", DOCKER_HOST, "version"]),
        argv(&[
            "docker",
            "--host",
            DOCKER_HOST,
            "system",
            "df",
            "--format",
            "{{.Type}}\t{{.Size}}\t{{.Reclaimable}}\t{{.Active}}",
        ]),
        argv(&[
            "docker",
            "--host",
            DOCKER_HOST,
            "buildx",
            "ls",
            "--format",
            "{{json .}}",
        ]),
    ];
    let image_prune = argv(&[
        "docker",
        "--host",
        DOCKER_HOST,
        "image",
        "prune",
        "-a",
        "-f",
    ]);
    let builder_prune = argv(&[
        "docker",
        "--host",
        DOCKER_HOST,
        "builder",
        "prune",
        "-a",
        "-f",
    ]);

    let preview = run(&sandbox, &["clean", "docker", "--json"]);
    let document = json(&preview);
    assert_eq!(
        command_plan(&document),
        vec![image_prune.clone(), builder_prune.clone()],
        "PV eval/docker-plan: exactly an image prune and a builder prune, never a volume or system prune"
    );
    assert_eq!(
        labelled_actions(&document),
        vec![
            ("OrbStack VM disk image".to_string(), "none".to_string()),
            (
                "Docker Desktop VM disk image".to_string(),
                "none".to_string()
            ),
            (
                "Docker Images reclaimable".to_string(),
                "command".to_string()
            ),
            (
                "Docker Build Cache reclaimable".to_string(),
                "command".to_string()
            ),
        ],
        "PV eval/docker-plan: the VM disk images are report-only and the volumes row produces nothing"
    );
    let images = &document["findings"][2];
    assert!(
        images["note"]
            .as_str()
            .unwrap()
            .contains("untagged local builds")
    );
    // With no active records, builder prune -a includes shared cache.
    // The fixture has 3 GB total but only 1 GB marked reclaimable.
    let cache = &document["findings"][3];
    assert_eq!(cache["size_bytes"], 3_000_000_000_u64);
    assert!(cache["note"].as_str().unwrap().contains("up to"));
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed {
            scratch: vec![sandbox.path().join("stub")],
            ..Allowed::default()
        },
        "eval/docker-preview",
    );
    assert_eq!(
        calls(&sandbox),
        probes,
        "eval/docker-preview: a preview may only probe the daemon"
    );
    assert!(preview.status.success(), "{document}");
    let before = calls(&sandbox).len();

    let apply = docker_apply_with_external_settings(&sandbox);
    let document = json(&apply);
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed {
            scratch: vec![
                sandbox.path().join("stub"),
                sandbox.path().join(".local/state/devtrim"),
            ],
            ..Allowed::default()
        },
        "eval/docker-apply",
    );
    assert!(
        apply.status.success(),
        "PV docker/builder-prune-isolation: {document}"
    );
    let mut expected = probes;
    expected.push(image_prune.clone());
    expected.push(builder_prune.clone());
    assert_eq!(
        calls(&sandbox)[before..],
        expected,
        "eval/docker-apply: probes, then exactly the two previewed prunes"
    );
    assert!(
        calls(&sandbox)
            .iter()
            .filter(|call| call.contains(&"prune".to_string()))
            .all(|call| *call == image_prune || *call == builder_prune)
            && !calls(&sandbox)
                .iter()
                .any(|call| call.contains(&"volume".to_string())),
        "eval/docker-apply: a volume or system prune ran"
    );
    assert_eq!(document["summary"]["items_touched"], 2);
    assert_journaled_commands(&sandbox, "docker", &[image_prune, builder_prune]);
}

#[test]
fn eval_clean_docker_buildx_prunes_deduplicated_local_builder_and_skips_remote() {
    let sandbox = Sandbox::in_target("eval-docker-buildx");
    write(&sandbox.path().join(".docker/config.json"), "{}");
    stub(
        &sandbox,
        "docker",
        r#"case "$*" in
  'context inspect') printf '%s\n' '[{"Endpoints":{"docker":{"Host":"unix:///var/run/docker.sock"}}}]' ;;
  'context ls --format {{json .}}')
    printf '%s\n' '{"Name":"kiri","DockerEndpoint":"unix:///tmp/kiri.sock"}'
    printf '%s\n' '{"Name":"prod","DockerEndpoint":"ssh://ops@prod.example"}' ;;
  '--host unix:///var/run/docker.sock version') printf 'Docker version 28.0.0\n' ;;
  '--host unix:///var/run/docker.sock system df'*)
    printf 'Images\t1GB\t0B (0%%)\t0\n'
    printf 'Build Cache\t0B\t0B\t0\n' ;;
  '--host unix:///var/run/docker.sock buildx ls --format {{json .}}')
    [ "${BUILDX_CONFIG:-}" = "$DOCKER_CONFIG/buildx" ] && [ -z "${BUILDX_BUILDER:-}" ] || exit 12
    printf '%s\n' '{"Name":"default","Driver":"docker","Current":false,"Nodes":[{"Name":"default","Endpoint":"default","Status":"running","IDs":["def-id"]}]}'
    printf '%s\n' '{"Name":"kiri-build","Driver":"docker-container","Current":false,"Nodes":[{"Name":"kiri-build0","Endpoint":"kiri","Status":"running","IDs":["node-id-1"]}]}'
    printf '%s\n' '{"Name":"kiri","Driver":"docker-container","Current":true,"Nodes":[{"Name":"kiri-build0","Endpoint":"kiri","Status":"running","IDs":["node-id-1"]}]}'
    printf '%s\n' '{"Name":"kiri","Driver":"docker-container","Current":true,"Nodes":[{"Name":"kiri-build0","Endpoint":"kiri","Status":"running","IDs":["node-id-1"]}]}'
    printf '%s\n' '{"Name":"prod-builder","Driver":"docker-container","Current":false,"Nodes":[{"Name":"prod0","Endpoint":"prod","Status":"running","IDs":["remote-id"]}]}' ;;
  '--host unix:///var/run/docker.sock buildx du --builder kiri')
    [ "${BUILDX_CONFIG:-}" = "$DOCKER_CONFIG/buildx" ] && [ -z "${BUILDX_BUILDER:-}" ] || exit 12
    printf 'Reclaimable:\t2.05GiB\nTotal:\t2.05GiB\n' ;;
  '--host unix:///var/run/docker.sock buildx du --builder prod-builder')
    printf 'Reclaimable:\t1GiB\nTotal:\t1GiB\n' ;;
  '--host unix:///var/run/docker.sock buildx prune --builder kiri -a -f')
    [ -n "${DOCKER_CONFIG:-}" ] && [ -z "${DOCKER_CONTEXT:-}" ] && [ -z "${BUILDX_BUILDER:-}" ] || exit 4
    [ "${BUILDX_CONFIG:-}" = "$DOCKER_CONFIG/buildx" ] || exit 8
    [ ! -e "$DOCKER_CONFIG/contexts" ] || exit 5
    IFS= read -r pinned_json < "$DOCKER_CONFIG/buildx/instances/kiri" || [ -n "$pinned_json" ] || exit 6
    case "$pinned_json" in
      *'"Driver":"docker-container"'*'"Endpoint":"unix:///tmp/kiri.sock"'*|*'"Endpoint":"unix:///tmp/kiri.sock"'*'"Driver":"docker-container"'*) ;;
      *) exit 7 ;;
    esac
    printf 'Total:\t2.05GiB\n' ;;
  *) exit 1 ;;
esac"#,
    );
    let buildx_prune = argv(&[
        "docker",
        "--host",
        DOCKER_HOST,
        "buildx",
        "prune",
        "--builder",
        "kiri",
        "-a",
        "-f",
    ]);

    let preview = run(&sandbox, &["clean", "docker", "--json"]);
    let document = json(&preview);
    assert!(preview.status.success(), "{document}");
    assert_eq!(
        command_plan(&document),
        vec![buildx_prune.clone()],
        "PV eval/docker-buildx: only the deduplicated local docker-container builder may be planned: {document}"
    );
    assert!(
        !calls(&sandbox).iter().any(|call| call
            .iter()
            .any(|arg| arg == "prod-builder" || arg == "kiri-build")),
        "devtrim must never pass remote or alias builders to buildx du or prune"
    );

    let apply = docker_apply_with_external_settings(&sandbox);
    let document = json(&apply);
    assert!(apply.status.success(), "{document}");
    assert_eq!(document["summary"]["items_touched"], 1, "{document}");
    assert_journaled_commands(&sandbox, "docker", &[buildx_prune]);
}

#[test]
fn eval_docker_fifo_config_fails_closed_without_hanging_or_journaling() {
    let sandbox = Sandbox::in_target("eval-docker-fifo");
    let fifo_dir = sandbox.path().join("fifo-docker");
    std::fs::create_dir_all(&fifo_dir).unwrap();
    let fifo_path = fifo_dir.join("config.json");
    let mkfifo = std::process::Command::new("/usr/bin/mkfifo")
        .arg(&fifo_path)
        .status()
        .unwrap();
    assert!(mkfifo.success(), "mkfifo failed");

    stub(
        &sandbox,
        "docker",
        r#"case "$*" in
  'context inspect') printf '%s\n' '[{"Endpoints":{"docker":{"Host":"unix:///var/run/docker.sock"}}}]' ;;
  '--host unix:///var/run/docker.sock version') printf 'Docker version 28.0.0\n' ;;
  '--host unix:///var/run/docker.sock system df'*)
    printf 'Images\t1GB\t0B (0%%)\t0\n'
    printf 'Build Cache\t3GB\t1GB\t0\n' ;;
  '--host unix:///var/run/docker.sock buildx ls'*) ;;
  *) exit 1 ;;
esac"#,
    );

    let started = std::time::Instant::now();
    let apply = support::devtrim(&sandbox)
        .args(["clean", "docker", "--apply", "--yolo", "--json"])
        .env("DOCKER_CONFIG", &fifo_dir)
        .output()
        .unwrap();
    let elapsed = started.elapsed();
    let document = json(&apply);
    assert!(
        elapsed < std::time::Duration::from_secs(10),
        "FIFO config.json must fail closed immediately instead of hanging: took {elapsed:?}"
    );
    assert!(!apply.status.success(), "{document}");
    let errors = error_text(&document);
    assert!(
        errors.contains("non-regular Docker config"),
        "FIFO error must name non-regular Docker config: {errors}"
    );
    assert!(
        !calls(&sandbox)
            .iter()
            .any(|call| call.contains(&"prune".to_string())),
        "no prune may run after FIFO config refusal"
    );
    let journal_path = sandbox.path().join(".local/state/devtrim/journal.jsonl");
    if journal_path.exists() {
        let contents = std::fs::read_to_string(&journal_path).unwrap();
        assert!(
            contents.trim().is_empty(),
            "FIFO refusal before journal::begin must not write an attempt record: {contents}"
        );
    }
}

/// A stopped daemon is an error that still tells the operator what the host
/// pays for the VM disk image, and no prune is attempted.
#[test]
fn eval_docker_daemon_down_names_the_vm_image_and_runs_no_prune() {
    let sandbox = Sandbox::in_target("eval-docker-down");
    docker_vm_images(&sandbox);
    stub(
        &sandbox,
        "docker",
        r#"case "$*" in
  'context inspect') printf '%s\n' '[{"Endpoints":{"docker":{"Host":"unix:///var/run/docker.sock"}}}]' ;;
  *) printf 'Cannot connect to the Docker daemon\n' >&2; exit 1 ;;
esac"#,
    );
    let pristine = Tree::snapshot(sandbox.path());

    for args in [
        vec!["clean", "docker", "--json"],
        vec!["clean", "docker", "--apply", "--yolo", "--json"],
    ] {
        let output = run(&sandbox, &args);
        let document = json(&output);
        let errors = error_text(&document);
        assert!(
            errors.contains("Docker daemon unreachable")
                && errors.contains("OrbStack VM disk image is ")
                && errors.contains(" on this host"),
            "PV eval/docker-down: the error must name the VM image and its size: {errors}"
        );
        pristine.assert_only(
            &Tree::snapshot(sandbox.path()),
            &Allowed {
                scratch: vec![
                    sandbox.path().join("stub"),
                    sandbox.path().join(".local/state/devtrim"),
                ],
                ..Allowed::default()
            },
            "PV eval/docker-down",
        );
        assert!(
            !calls(&sandbox)
                .iter()
                .any(|call| call.contains(&"prune".to_string())),
            "PV eval/docker-down: a prune ran against an unreachable daemon"
        );
        assert!(!output.status.success(), "{document}");
    }
}

/// A typed command whose stderr is longer than a journal record may hold is
/// journaled with an 8 KiB excerpt of its failure, so `history` shows the
/// finished command as failed, not as an interrupted attempt. The 200 KB of
/// stderr is well past the 64 KiB record limit.
#[test]
fn eval_a_command_failing_with_long_stderr_is_journaled_as_a_result() {
    let sandbox = Sandbox::in_target("eval-docker-long-stderr");
    write(&sandbox.path().join(".docker/config.json"), "{}");
    stub(
        &sandbox,
        "docker",
        r#"case "$*" in
  'context inspect') printf '%s\n' '[{"Endpoints":{"docker":{"Host":"unix:///var/run/docker.sock"}}}]' ;;
  '--host unix:///var/run/docker.sock version') printf 'Docker version 28.0.0\n' ;;
  '--host unix:///var/run/docker.sock system df'*) printf 'Images\t2GB\t1GB (50%%)\t0\n' ;;
  '--host unix:///var/run/docker.sock buildx ls'*) ;;
  '--host unix:///var/run/docker.sock image prune -a -f')
    /usr/bin/head -c 200000 /dev/zero | /usr/bin/tr '\0' e >&2
    exit 1 ;;
  *) exit 1 ;;
esac"#,
    );
    let image_prune = argv(&[
        "docker",
        "--host",
        DOCKER_HOST,
        "image",
        "prune",
        "-a",
        "-f",
    ]);

    let apply = docker_apply_with_external_settings(&sandbox);
    assert!(
        !apply.status.success(),
        "a failed prune must make the run nonzero: {}",
        String::from_utf8_lossy(&apply.stdout)
    );
    assert!(
        calls(&sandbox).contains(&image_prune),
        "the failing prune never ran"
    );

    let history = run(&sandbox, &["history", "--json"]);
    let document = json(&history);
    let entries = document["entries"].as_array().unwrap();
    let entry = entries
        .iter()
        .find(|entry| entry["argv"] == Value::from(image_prune.clone()))
        .unwrap_or_else(|| panic!("the prune was not journaled: {document}"));
    assert_eq!(
        (entry["phase"].as_str(), entry["status"].as_str()),
        (Some("result"), Some("error")),
        "eval/journal-excerpt: the failed prune reads as unfinished: {entry}"
    );
    let error = entry["error"].as_str().unwrap();
    assert!(
        error.len() > 8 * 1024 && error.len() <= 8 * 1024 + 64 && error.ends_with("bytes omitted)"),
        "eval/journal-excerpt: the failure must be an 8 KiB excerpt, got {} bytes ending {:?}",
        error.len(),
        &error[error.len().saturating_sub(40)..]
    );
    assert!(history.status.success(), "{document}");
}

// ---------- optimize ----------

const LSREGISTER: &str = "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";

#[test]
fn eval_optimize_runs_exactly_the_selected_fixed_argv() {
    let sandbox = Sandbox::in_target("eval-optimize");
    stub(&sandbox, "qlmanage", "exit 0");
    stub(&sandbox, "atsutil", "exit 0");
    let pristine = Tree::snapshot(sandbox.path());
    let quicklook = argv(&["qlmanage", "-r", "cache"]);
    let fonts = argv(&["atsutil", "databases", "-removeUser"]);

    // Previewing every task is allowed and runs nothing.
    let preview = run(&sandbox, &["optimize", "--json"]);
    let document = json(&preview);
    assert!(
        document.get("plan_digest").is_none(),
        "optimize rejects --expect-digest, so its preview must omit plan_digest"
    );
    assert_eq!(
        command_plan(&document),
        vec![
            quicklook.clone(),
            fonts.clone(),
            argv(&[LSREGISTER, "-gc", "-r", "-f", "-apps", "local,user"]),
        ],
        "eval/optimize-plan: the catalog's fixed argv, with no root-requiring task"
    );
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed::default(),
        "eval/optimize-preview",
    );
    assert!(preview.status.success(), "{document}");

    // Applying without a named task is refused before any consent is asked.
    // No --yolo here on purpose: should the refusal ever vanish, this run
    // must still stop at the consent gate rather than reach any command.
    let bare = run(&sandbox, &["optimize", "--apply", "--json"]);
    let document = json(&bare);
    assert!(
        error_text(&document).contains("explicit --task"),
        "PV eval/optimize-refusal: --apply without --task must be refused for that reason: {document}"
    );
    let unknown = run(&sandbox, &["optimize", "--task", "nonsense", "--json"]);
    let document = json(&unknown);
    assert!(
        error_text(&document).contains("unknown task `nonsense`"),
        "PV eval/optimize-refusal: an unknown task must be refused: {document}"
    );
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed {
            scratch: vec![sandbox.path().join(".local/state/devtrim")],
            ..Allowed::default()
        },
        "PV eval/optimize-refusal",
    );
    assert!(
        calls(&sandbox).is_empty(),
        "PV eval/optimize-refusal: a refused run executed {:?}",
        calls(&sandbox)
    );
    assert!(!bare.status.success() && !unknown.status.success());

    // Naming tasks is consent to each of them, once each. Launch Services is
    // not selected: its absolute-path binary could not be stubbed.
    let apply = run(
        &sandbox,
        &[
            "optimize",
            "--task",
            "quicklook",
            "--task",
            "quicklook",
            "--task",
            "fonts",
            "--apply",
            "--yolo",
            "--json",
        ],
    );
    let document = json(&apply);
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed {
            scratch: vec![
                sandbox.path().join("stub"),
                sandbox.path().join(".local/state/devtrim"),
            ],
            ..Allowed::default()
        },
        "eval/optimize-apply",
    );
    assert_eq!(
        calls(&sandbox),
        vec![quicklook.clone(), fonts.clone()],
        "eval/optimize-apply: exactly the two selected commands, each once, in order"
    );
    assert!(apply.status.success(), "{document}");
    assert_eq!(document["summary"]["items_touched"], 2);
    assert_journaled_commands(&sandbox, "optimize", &[quicklook, fonts]);
}

/// The Launch Services argv is checked against the installed `lsregister`'s
/// own help, the only authority on its options: macOS 27 dropped `-kill` and
/// `-domain`, which the task ran for releases, and the eval's stubs could not
/// see it because the binary is an absolute path. Read-only: `-h` registers
/// nothing.
#[test]
fn eval_optimize_launch_services_argv_matches_the_installed_lsregister() {
    if !Path::new(LSREGISTER).exists() {
        eprintln!("skipped: {LSREGISTER} is absent on this host");
        return;
    }
    let sandbox = Sandbox::in_target("eval-optimize-lsregister");
    let preview = run(
        &sandbox,
        &["optimize", "--task", "launch-services", "--json"],
    );
    let document = json(&preview);
    let plan = command_plan(&document);
    assert_eq!(plan.len(), 1, "{document}");
    let (program, args) = plan[0].split_first().unwrap();
    assert_eq!(program, LSREGISTER);

    let help = std::process::Command::new(LSREGISTER)
        .arg("-h")
        .output()
        .expect("lsregister -h runs");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&help.stdout),
        String::from_utf8_lossy(&help.stderr)
    );
    let options: Vec<&str> = text
        .split(|character: char| character.is_whitespace() || "[]".contains(character))
        .filter(|token| token.len() > 1 && token.starts_with('-'))
        .collect();
    assert!(
        options.contains(&"-h"),
        "eval/lsregister-contract: the help was not read: {text}"
    );
    // The usage line names the domains: "system", "local", "network", "user".
    let mut expects_domains = false;
    for arg in args {
        if expects_domains {
            for domain in arg.split(',') {
                assert!(
                    text.contains(&format!("\"{domain}\"")),
                    "eval/lsregister-contract: {domain} is not a domain this lsregister names: {text}"
                );
            }
            expects_domains = false;
        } else {
            assert!(
                options.contains(&arg.as_str()),
                "eval/lsregister-contract: the installed lsregister does not offer {arg}: {text}"
            );
            expects_domains = ["-apps", "-libs", "-all"].contains(&arg.as_str());
        }
    }
    assert!(!expects_domains, "a domain option ends the argv: {args:?}");
    assert!(preview.status.success(), "{document}");
}

// ---------- trash-empty ----------

/// Direct Trash children (the positives) beside a `.git`-named child and
/// neighbours outside the Trash folder.
fn trash_fixture(sandbox: &Sandbox) -> Vec<PathBuf> {
    let home = sandbox.path();
    let trash = home.join(".Trash");
    write(&trash.join("old-report.txt"), "report");
    write(&trash.join("Old Project/src/main.c"), "int main(void);");
    write(&trash.join("cache 12.09.42/blob"), "blob");
    // Near misses, each named by the rule that keeps it.
    write(&trash.join(".git/HEAD"), "ref: refs/heads/main\n"); // a Git-named child is never purged
    for relative in [
        ".TrashBackup/keep.txt", // a neighbour sharing the prefix
        "Documents/keep.txt",
        "Library/Application Support/Tool/keep",
    ] {
        write(&home.join(relative), "keep");
    }
    sorted(
        ["old-report.txt", "Old Project", "cache 12.09.42"]
            .iter()
            .map(|name| trash.join(name))
            .collect(),
    )
}

#[test]
fn eval_trash_empty_purges_exactly_the_previewed_direct_children() {
    let sandbox = Sandbox::in_target("eval-trash");
    let targets = trash_fixture(&sandbox);
    let pristine = Tree::snapshot(sandbox.path());

    let preview = run(&sandbox, &["trash-empty", "--json"]);
    let document = json(&preview);
    assert_eq!(
        actionable_targets(&document),
        targets,
        "PV eval/trash-empty-plan: the preview must offer exactly the direct Trash children but the Git-named one: {document}"
    );
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed::default(),
        "eval/trash-empty-preview",
    );
    assert!(preview.status.success(), "{document}");

    // The size acknowledgment is mandatory and must be near the real size
    // (zero GB here, so 3 is outside the two-GB tolerance).
    for (name, args) in [
        (
            "no --confirm",
            vec!["trash-empty", "--apply", "--yolo", "--json"],
        ),
        (
            "a --confirm outside the tolerance",
            vec!["trash-empty", "--apply", "--yolo", "--confirm=3", "--json"],
        ),
        (
            "--confirm without consent",
            vec!["trash-empty", "--apply", "--confirm=0", "--json"],
        ),
    ] {
        let refused = run(&sandbox, &args);
        pristine.assert_only(
            &Tree::snapshot(sandbox.path()),
            &Allowed {
                scratch: vec![sandbox.path().join(".local/state/devtrim")],
                ..Allowed::default()
            },
            "eval/trash-empty-refusals",
        );
        assert!(
            !refused.status.success(),
            "eval/trash-empty-refusals: {name} must be refused"
        );
    }

    let apply = run(
        &sandbox,
        &["trash-empty", "--apply", "--yolo", "--confirm=0", "--json"],
    );
    let document = json(&apply);
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed {
            removed: targets.clone(),
            scratch: vec![sandbox.path().join(".local/state/devtrim")],
        },
        "eval/trash-empty-apply",
    );
    assert!(
        String::from_utf8_lossy(&apply.stderr).contains("skipping Git metadata Trash item"),
        "the kept Git-named child must be reported: {}",
        String::from_utf8_lossy(&apply.stderr)
    );
    assert!(apply.status.success(), "{document}");
    assert_eq!(document["summary"]["items_touched"], targets.len());
    assert_journaled(&sandbox, "trash-empty", "shred", &targets);
}

/// An empty Trash is nothing to purge: no re-run hint, no size acknowledgment,
/// no consent, exit 0 — what every other category does with an empty plan.
/// The non-empty Trash beside it is the control that the gates still apply.
#[test]
fn eval_trash_empty_with_nothing_to_purge_asks_for_nothing() {
    let sandbox = Sandbox::in_target("eval-trash-nothing");
    std::fs::create_dir_all(sandbox.path().join(".Trash")).unwrap();
    let pristine = Tree::snapshot(sandbox.path());

    let preview = run(&sandbox, &["trash-empty"]);
    let stdout = String::from_utf8_lossy(&preview.stdout);
    assert!(preview.status.success(), "{stdout}");
    assert!(
        stdout.contains("nothing to purge") && !stdout.contains("Re-run"),
        "eval/trash-empty-nothing: an empty Trash still asked to act: {stdout}"
    );
    let apply = run(&sandbox, &["trash-empty", "--apply"]);
    let output = format!(
        "{}{}",
        String::from_utf8_lossy(&apply.stdout),
        String::from_utf8_lossy(&apply.stderr)
    );
    assert!(
        apply.status.success() && output.contains("nothing to purge"),
        "eval/trash-empty-nothing: an empty purge was refused: {output}"
    );
    let apply = run(&sandbox, &["trash-empty", "--apply", "--json"]);
    let document = json(&apply);
    assert!(apply.status.success(), "{document}");
    assert_eq!(document["applied"], true, "{document}");
    assert_eq!(document["summary"]["items_touched"], 0, "{document}");
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed {
            scratch: vec![sandbox.path().join(".local/state/devtrim")],
            ..Allowed::default()
        },
        "eval/trash-empty-nothing",
    );

    // Nothing measurable is still nothing to purge, but the unread item keeps
    // the run nonzero.
    let locked = sandbox.path().join(".Trash/locked");
    write(&locked.join("inner/secret"), "secret");
    let sealed = ModeGuard::unreadable(locked.join("inner"));
    let unread = run(&sandbox, &["trash-empty", "--apply", "--json"]);
    drop(sealed);
    let document = json(&unread);
    assert!(!unread.status.success(), "{document}");
    assert!(
        error_text(&document).contains("locked") && !error_text(&document).contains("--confirm"),
        "eval/trash-empty-nothing: {document}"
    );
    std::fs::remove_dir_all(&locked).unwrap();

    write(&sandbox.path().join(".Trash/notes.txt"), "notes");
    let refused = run(&sandbox, &["trash-empty", "--apply", "--json"]);
    assert!(
        !refused.status.success(),
        "control: a non-empty Trash still needs --confirm and consent: {}",
        json(&refused)
    );
    assert!(sandbox.path().join(".Trash/notes.txt").exists());
}

/// A Trash folder that cannot be listed names itself in the error.
#[test]
fn eval_trash_empty_names_an_unreadable_trash() {
    let sandbox = Sandbox::in_target("eval-trash-unlisted");
    let trash = sandbox.path().join(".Trash");
    write(&trash.join("notes.txt"), "notes");
    let locked = ModeGuard::unreadable(trash.clone());
    let output = run(&sandbox, &["trash-empty", "--json"]);
    drop(locked);
    let document = json(&output);
    assert!(!output.status.success(), "{document}");
    assert!(
        error_text(&document).contains(trash.to_str().unwrap()),
        "eval/trash-unlisted: the error must name the Trash: {document}"
    );
}

/// A Trash item the sink refuses (a trashed project still holding its
/// repository) is left whole, reported, and does not stop the items after it.
#[test]
fn eval_trash_empty_continues_past_an_item_holding_a_repository() {
    let sandbox = Sandbox::in_target("eval-trash-repo");
    let trash = sandbox.path().join(".Trash");
    // Sorted first, so a purge that stopped at the refusal would lose the rest.
    write(&trash.join("0-project/.git/HEAD"), "ref: refs/heads/main\n");
    write(&trash.join("0-project/src/lib.rs"), "fn main() {}");
    let targets = sorted(vec![trash.join("b-notes.txt"), trash.join("c-old build")]);
    write(&targets[0], "notes");
    write(&targets[1].join("out"), "out");
    let pristine = Tree::snapshot(sandbox.path());

    let apply = run(
        &sandbox,
        &["trash-empty", "--apply", "--yolo", "--confirm=0", "--json"],
    );
    let document = json(&apply);
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed {
            removed: targets.clone(),
            scratch: vec![sandbox.path().join(".local/state/devtrim")],
        },
        "PV eval/trash-empty-continue",
    );
    assert!(
        !apply.status.success(),
        "PV eval/trash-empty-continue: a refused item must make the run nonzero: {document}"
    );
    assert_eq!(document["summary"]["items_touched"], targets.len());
}

/// One Trash item that cannot be measured is named as an error and offers
/// nothing; every other item is still listed and purged.
#[test]
fn eval_trash_empty_purges_what_it_can_measure_past_an_unreadable_item() {
    let sandbox = Sandbox::in_target("eval-trash-unreadable");
    let trash = sandbox.path().join(".Trash");
    let readable = trash.join("b-ok");
    write(&readable.join("payload"), "payload");
    let locked = trash.join("a-locked");
    write(&locked.join("inner/secret"), "secret");
    let pristine = Tree::snapshot(sandbox.path());
    let sealed = ModeGuard::unreadable(locked.join("inner"));
    let preview = run(&sandbox, &["trash-empty", "--json"]);
    let apply = run(
        &sandbox,
        &["trash-empty", "--apply", "--yolo", "--confirm=0", "--json"],
    );
    drop(sealed);
    let (preview_document, document) = (json(&preview), json(&apply));
    assert_eq!(
        actionable_targets(&preview_document),
        vec![readable.clone()],
        "PV eval/trash-empty-unreadable: {preview_document}"
    );
    assert!(!preview.status.success(), "{preview_document}");
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed {
            removed: vec![readable],
            scratch: vec![sandbox.path().join(".local/state/devtrim")],
        },
        "PV eval/trash-empty-unreadable",
    );
    assert!(!apply.status.success(), "{document}");
}

/// A Trash item holding read-only folders the user owns (Go's module cache,
/// which `clean caches` moves there) is purged whole: the confirmed purge
/// gives each such folder its owner's write permission before emptying it.
#[test]
fn eval_trash_empty_purges_a_read_only_tree_it_owns() {
    use std::os::unix::fs::PermissionsExt;
    let sandbox = Sandbox::in_target("eval-trash-read-only");
    let trash = sandbox.path().join(".Trash");
    let module = trash.join("a-mod/golang.org/x/text@v0.30.0");
    write(&module.join("LICENSE"), "license");
    write(&module.join("cases/cases.go"), "package cases");
    write(&trash.join("a-mod/cache/download/list"), "v0.30.0");
    let other = trash.join("b-notes.txt");
    write(&other, "notes");
    for folder in [module.join("cases"), module.clone()] {
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o555)).unwrap();
    }
    let pristine = Tree::snapshot(sandbox.path());
    let apply = run(
        &sandbox,
        &["trash-empty", "--apply", "--yolo", "--confirm=0", "--json"],
    );
    let after = Tree::snapshot(sandbox.path());
    // A red run leaves a half-removed tree under a quarantine name; make it
    // removable for the sandbox's cleanup.
    std::process::Command::new("/bin/chmod")
        .args(["-R", "u+w"])
        .arg(sandbox.path())
        .status()
        .unwrap();
    let document = json(&apply);
    pristine.assert_only(
        &after,
        &Allowed {
            removed: vec![trash.join("a-mod"), other],
            scratch: vec![sandbox.path().join(".local/state/devtrim")],
        },
        "PV eval/trash-empty-read-only",
    );
    assert!(apply.status.success(), "{document}");
}

/// `--only-devtrim` offers only items whose identity the journal recorded for
/// a successful move; names prove nothing, and an unfinished or failed move
/// proves nothing either. The journal is written by hand because a real Trash
/// move writes to the developer's own Trash.
#[test]
fn eval_trash_empty_only_devtrim_selects_only_journaled_identities() {
    use std::os::macos::fs::MetadataExt;

    let sandbox = Sandbox::in_target("eval-trash-only");
    let home = sandbox.path();
    let trash = home.join(".Trash");
    let ours_dir = trash.join("cache 12.09.42"); // Finder renamed it
    let ours_file = trash.join("report 14.30.txt");
    let foreign_same_name = trash.join("cache"); // same name as the journaled original
    let failed_move = trash.join("failed-move");
    let interrupted = trash.join("interrupted-move");
    write(&ours_dir.join("file"), "ours");
    write(&ours_file, "ours");
    write(&foreign_same_name.join("file"), "not ours");
    write(&failed_move.join("file"), "recorded as failed");
    write(&interrupted.join("file"), "never finished");
    // Moved by devtrim, then restored and trashed again by someone else: the
    // same object, but not the entry devtrim's move left.
    let retrashed = trash.join("restored and trashed again");
    write(&retrashed.join("file"), "trashed twice");
    let identity = |path: &Path| {
        let metadata = std::fs::symlink_metadata(path).unwrap();
        serde_json::json!({
            "dev": metadata.st_dev(),
            "ino": metadata.st_ino(),
            "birth_secs": metadata.st_birthtime(),
            "birth_nanos": metadata.st_birthtime_nsec()
        })
    };
    let record = |id: &str, phase: &str, target: &str, path: &Path, status: Option<&str>| {
        let mut value = serde_json::json!({
            "id": id, "ts": 1, "phase": phase, "op": "caches", "action": "trash",
            "target": target, "size_bytes": 10, "identity": identity(path)
        });
        match status {
            Some("ok") => {
                value["status"] = "ok".into();
                // The entry's status time just after the move, as the sink
                // records it on a successful result.
                let metadata = std::fs::symlink_metadata(path).unwrap();
                value["trash_entry_changed"] = serde_json::json!({
                    "secs": metadata.st_ctime(), "nanos": metadata.st_ctime_nsec()
                });
            }
            Some(_) => {
                value["status"] = "error".into();
                value["error"] = "boom".into();
            }
            None => {}
        }
        value.to_string()
    };
    let lines = [
        record(
            "a1",
            "attempt",
            "/Users/x/Library/Caches/cache",
            &ours_dir,
            None,
        ),
        record(
            "a1",
            "result",
            "/Users/x/Library/Caches/cache",
            &ours_dir,
            Some("ok"),
        ),
        record(
            "a2",
            "attempt",
            "/Users/x/Desktop/report.txt",
            &ours_file,
            None,
        ),
        record(
            "a2",
            "result",
            "/Users/x/Desktop/report.txt",
            &ours_file,
            Some("ok"),
        ),
        record("a3", "attempt", "/Users/x/failed-move", &failed_move, None),
        record(
            "a3",
            "result",
            "/Users/x/failed-move",
            &failed_move,
            Some("error"),
        ),
        record(
            "a4",
            "attempt",
            "/Users/x/interrupted-move",
            &interrupted,
            None,
        ),
        record("a5", "attempt", "/Users/x/retrashed", &retrashed, None),
        record("a5", "result", "/Users/x/retrashed", &retrashed, Some("ok")),
    ];
    std::thread::sleep(std::time::Duration::from_millis(20));
    let restored = home.join("restored");
    std::fs::rename(&retrashed, &restored).unwrap();
    std::fs::rename(&restored, &retrashed).unwrap();
    write(&sandbox.journal(), &(lines.join("\n") + "\n"));
    let targets = sorted(vec![ours_dir, ours_file]);
    let pristine = Tree::snapshot(home);

    let preview = run(&sandbox, &["trash-empty", "--only-devtrim", "--json"]);
    let document = json(&preview);
    assert_eq!(
        actionable_targets(&document),
        targets,
        "PV eval/trash-only-plan: only entries a journaled successful move left may be offered"
    );
    pristine.assert_only(
        &Tree::snapshot(home),
        &Allowed::default(),
        "eval/trash-only-preview",
    );
    assert!(preview.status.success(), "{document}");

    let apply = run(
        &sandbox,
        &[
            "trash-empty",
            "--only-devtrim",
            "--apply",
            "--yolo",
            "--confirm=0",
            "--json",
        ],
    );
    let document = json(&apply);
    // Preview-only: even every confirmation flag purges nothing.
    pristine.assert_only(
        &Tree::snapshot(home),
        &Allowed::default(),
        "PV eval/trash-only-apply",
    );
    assert!(!apply.status.success(), "{document}");
    assert_ne!(document["applied"], true, "{document}");
    assert!(
        document.to_string().contains("preview-only"),
        "the refusal must say why: {document}"
    );
    assert!(
        !journal_lines(&sandbox)
            .iter()
            .any(|line| line.op == "trash-empty"),
        "a refused narrowed purge journals no attempt"
    );
}

/// Clears the user-immutable flag and restores write permission under a
/// Trash when dropped, so the sandbox can be removed whatever a run left.
struct Immutable(PathBuf);

impl Drop for Immutable {
    fn drop(&mut self) {
        for (program, mode) in [("/usr/bin/chflags", "nouchg"), ("/bin/chmod", "u+w")] {
            std::process::Command::new(program)
                .args(["-R", mode])
                .arg(&self.0)
                .status()
                .ok();
        }
    }
}

/// A permanent removal refused at its very first entry (an immutable file)
/// is restored under its own name, with the permission the purge gave its
/// read-only folder put back: nothing in the Trash changes at all.
#[test]
fn eval_trash_empty_restores_an_item_refused_before_anything_was_removed() {
    let sandbox = Sandbox::in_target("eval-trash-immutable");
    let trash = sandbox.path().join(".Trash");
    let item = trash.join("mod");
    let file = item.join("cache/file");
    write(&file, "locked");
    let _immutable = Immutable(trash.clone());
    let flagged = std::process::Command::new("/usr/bin/chflags")
        .arg("uchg")
        .arg(&file)
        .status()
        .unwrap();
    assert!(flagged.success(), "cannot set the immutable flag");
    // Only the inner folder is read-only: macOS 15 refuses to rename a
    // read-only directory at all, which would refuse the item before the
    // quarantine and never reach the restore this proves.
    std::fs::set_permissions(item.join("cache"), std::fs::Permissions::from_mode(0o500)).unwrap();
    let pristine = Tree::snapshot(sandbox.path());

    let apply = run(
        &sandbox,
        &["trash-empty", "--apply", "--yolo", "--confirm=0", "--json"],
    );
    let after = Tree::snapshot(sandbox.path());
    let document = json(&apply);
    let quarantined: Vec<_> = std::fs::read_dir(&trash)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .filter(|name| name.to_string_lossy().starts_with(".devtrim-quarantine-"))
        .collect();
    assert!(
        quarantined.is_empty(),
        "eval/trash-empty-restore: the refused item was left as {quarantined:?}"
    );
    {
        let folder = item.join("cache");
        let mode = std::fs::metadata(&folder).unwrap().permissions().mode() & 0o7777;
        assert_eq!(
            mode,
            0o500,
            "eval/trash-empty-restore: {} kept the permission the purge added",
            folder.display()
        );
    }
    pristine.assert_only(
        &after,
        &Allowed {
            scratch: vec![sandbox.path().join(".local/state/devtrim")],
            ..Allowed::default()
        },
        "eval/trash-empty-restore",
    );
    assert!(
        error_text(&document).contains("entry was restored"),
        "{document}"
    );
    assert!(
        !apply.status.success(),
        "a refused item must make the run nonzero: {document}"
    );
}

// ---------- flag capabilities ----------

/// Every command the documentation says rejects a flag exits 2 with one JSON
/// error document naming the flag, before it does anything. Each invocation
/// carries all the consent it would need to mutate, so an accepted flag shows
/// as a changed tree or a stub that ran.
#[test]
fn eval_commands_reject_flags_they_cannot_honor_and_change_nothing() {
    let sandbox = Sandbox::in_target("eval-flags");
    write(&sandbox.path().join(".Trash/precious.txt"), "keep");
    write(
        &sandbox
            .path()
            .join("Library/Developer/CoreSimulator/Devices/keep/data"),
        "keep",
    );
    for name in ["docker", "xcrun", "qlmanage"] {
        stub(&sandbox, name, "exit 0");
    }
    let pristine = Tree::snapshot(sandbox.path());

    let cases: [(&[&str], &str, &str); 18] = [
        (
            &[
                "trash-empty",
                "--shred",
                "--apply",
                "--yolo",
                "--confirm=0",
                "--json",
            ],
            "trash-empty",
            "--shred",
        ),
        (
            &[
                "optimize",
                "--shred",
                "--task",
                "quicklook",
                "--apply",
                "--yolo",
                "--json",
            ],
            "optimize",
            "--shred",
        ),
        (
            &["clean", "docker", "--shred", "--apply", "--yolo", "--json"],
            "docker",
            "--shred",
        ),
        (
            &[
                "clean",
                "simulators",
                "--shred",
                "--apply",
                "--yolo",
                "--json",
            ],
            "simulators",
            "--shred",
        ),
        (&["status", "--apply", "--json"], "status", "--apply"),
        (&["status", "--yolo", "--json"], "status", "--yolo"),
        (&["disk", "--apply", "--yolo", "--json"], "disk", "--apply"),
        (
            &["uninstall", "Nothing", "--apply", "--json"],
            "uninstall",
            "--apply",
        ),
        (
            &["analyze", "--apply", "--yolo", "--json"],
            "analyze",
            "--apply",
        ),
        (&["largest", "--apply", "--json"], "largest", "--apply"),
        (&["history", "--apply", "--json"], "history", "--apply"),
        (
            &["clean", "leftovers", "--apply", "--yolo", "--json"],
            "leftovers",
            "--apply",
        ),
        (&["scan", "--apply", "--yolo", "--json"], "scan", "--apply"),
        (&["tui", "--apply", "--json"], "tui", "--apply"),
        (&["tui", "-y", "--json"], "tui", "-y/--yes"),
        (&["tui", "--yolo", "--json"], "tui", "--yolo"),
        (&["tui", "--shred", "--json"], "tui", "--shred"),
        (&["tui", "--json"], "tui", "--json"),
    ];
    for (args, operation, flag) in cases {
        let output = run(&sandbox, args);
        let document = json(&output);
        assert_eq!(
            output.status.code(),
            Some(2),
            "PV eval/flags-reject: {args:?} must exit 2: {document}"
        );
        assert_eq!(
            document["operation"], operation,
            "PV eval/flags-reject: {args:?}"
        );
        assert_eq!(document["applied"], false, "PV eval/flags-reject: {args:?}");
        let errors = document["errors"].as_array().unwrap();
        assert!(
            errors.len() == 1
                && errors[0].as_str().unwrap().contains("does not accept flag")
                && errors[0].as_str().unwrap().contains(flag),
            "PV eval/flags-reject: {args:?} must name {flag}: {document}"
        );
        assert!(
            output.stderr.is_empty(),
            "PV eval/flags-reject: {args:?} wrote to stderr"
        );
    }
    pristine.assert_only(
        &Tree::snapshot(sandbox.path()),
        &Allowed::default(),
        "eval/flags-nothing-changed",
    );
}

/// A toolchain that cannot be measured offers nothing and is named in one
/// error; the unreferenced toolchains beside it are still offered.
#[test]
fn eval_toolchains_list_every_finding_past_an_unreadable_toolchain() {
    let sandbox = Sandbox::in_target("eval-toolchains-unreadable");
    let targets = toolchains_fixture(&sandbox);
    let locked = sandbox
        .path()
        .join("Library/Developer/Toolchains/swift-5.6-RELEASE.xctoolchain");
    write(&locked.join("usr/bin/swift"), "unreadable toolchain");
    let _locked = ModeGuard::unreadable(locked.join("usr"));

    let preview = run(&sandbox, &["clean", "toolchains", "--json"]);
    let document = json(&preview);
    assert_eq!(
        actionable_targets(&document),
        targets,
        "eval/toolchains-unreadable: one unreadable toolchain hid the others"
    );
    assert_eq!(
        document["errors"].as_array().unwrap().len(),
        1,
        "eval/toolchains-unreadable: expected one error: {document}"
    );
    assert!(
        error_text(&document).contains("swift-5.6-RELEASE.xctoolchain"),
        "eval/toolchains-unreadable: the unreadable toolchain must be named: {document}"
    );
    assert!(!preview.status.success(), "{document}");
}

/// An unavailable device whose data cannot be measured offers nothing and is
/// named in one error; the other unavailable device is still offered.
#[test]
fn eval_simulators_list_every_device_past_an_unreadable_one() {
    let sandbox = Sandbox::in_target("eval-simulators-unreadable");
    let devices = simulator_devices(&sandbox);
    let listing = simctl_list(
        sandbox.path(),
        &[(GONE_TWO, false), (WORKING, true), (GONE_ONE, false)],
    );
    simulator_stub(&sandbox, &listing, &listing);
    let _locked = ModeGuard::unreadable(devices.join(GONE_TWO).join("data"));

    let preview = run(&sandbox, &["clean", "simulators", "--json"]);
    let document = json(&preview);
    assert_eq!(
        command_plan(&document),
        vec![argv(&["xcrun", "simctl", "delete", GONE_ONE])],
        "eval/simulators-unreadable: one unreadable device hid the others"
    );
    assert_eq!(
        document["errors"].as_array().unwrap().len(),
        1,
        "eval/simulators-unreadable: expected one error: {document}"
    );
    assert!(
        error_text(&document).contains(GONE_TWO),
        "eval/simulators-unreadable: the unreadable device must be named: {document}"
    );
    assert!(!preview.status.success(), "{document}");
}

/// Apply does not walk every simulator's data: an unreadable folder inside a
/// working device is no reason to refuse deleting an unavailable one.
#[test]
fn eval_simulators_apply_ignores_an_unreadable_working_device() {
    let sandbox = Sandbox::in_target("eval-simulators-working-unreadable");
    let devices = simulator_devices(&sandbox);
    let listing = simctl_list(sandbox.path(), &[(WORKING, true), (GONE_ONE, false)]);
    simulator_stub(&sandbox, &listing, &listing);
    let _locked = ModeGuard::unreadable(devices.join(WORKING).join("data"));

    let apply = run(
        &sandbox,
        &["clean", "simulators", "--apply", "--yolo", "--json"],
    );
    let document = json(&apply);
    assert!(
        !devices.join(GONE_ONE).exists(),
        "eval/simulators-working-unreadable: the unavailable device was kept: {document}"
    );
    assert!(apply.status.success(), "{document}");
    assert_eq!(document["summary"]["items_touched"], 1, "{document}");
    assert!(
        document["summary"]["bytes_freed_estimate"]
            .as_u64()
            .unwrap()
            > 0,
        "{document}"
    );
}

/// An Archives folder that cannot be measured is one error; DeviceSupport
/// beside it is still offered.
#[test]
fn eval_an_unreadable_archive_never_withholds_device_support() {
    let sandbox = Sandbox::in_target("eval-xcode-archives-unreadable");
    let xcode = sandbox.path().join("Library/Developer/Xcode");
    let symbols = xcode.join("iOS DeviceSupport/iPhone18,2 27.0 (24A437)");
    write(&symbols.join("Symbols/dyld"), "regenerable");
    write(
        &xcode.join("Archives/2026-01-01/App.xcarchive/Info.plist"),
        "archive",
    );
    let locked = xcode.join("Archives/2026-01-02");
    write(&locked.join("App.xcarchive/Info.plist"), "archive");
    let _locked = ModeGuard::unreadable(locked);

    let preview = run(&sandbox, &["clean", "xcode", "--json"]);
    let document = json(&preview);
    assert_eq!(
        actionable_targets(&document),
        vec![symbols],
        "eval/xcode-archives-unreadable: an unreadable archive hid DeviceSupport"
    );
    assert!(
        error_text(&document).contains("Archives"),
        "eval/xcode-archives-unreadable: the unreadable archive must be named: {document}"
    );
    assert!(!preview.status.success(), "{document}");
}

/// A folder the leftovers walk cannot read is named in one error; the agent
/// evidence beside it is still reported.
#[test]
fn eval_leftovers_report_every_folder_past_an_unreadable_one() {
    let sandbox = Sandbox::in_target("eval-leftovers-unreadable");
    let dev = sandbox.path().join("dev");
    let evidence = dev.join(".supergoal/evidence");
    write(&evidence.join("run.log"), "log");
    let sealed = dev.join("sealed");
    write(&sealed.join(".supergoal/evidence/run.log"), "hidden");
    let _sealed = ModeGuard::unreadable(sealed.clone());

    let output = run(
        &sandbox,
        &[
            "clean",
            "leftovers",
            "--root",
            dev.to_str().unwrap(),
            "--json",
        ],
    );
    let document = json(&output);
    let listed: Vec<PathBuf> = document["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|finding| finding["path"].as_str().map(PathBuf::from))
        .collect();
    assert_eq!(
        listed,
        vec![evidence],
        "eval/leftovers-unreadable: an unreadable folder hid the evidence beside it"
    );
    assert_eq!(
        document["errors"].as_array().unwrap().len(),
        1,
        "{document}"
    );
    assert_eq!(
        error_text(&document)
            .matches(sealed.to_str().unwrap())
            .count(),
        1,
        "eval/leftovers-unreadable: the unreadable folder must be named exactly once: {document}"
    );
    assert!(!output.status.success(), "{document}");
}
