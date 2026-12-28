use crate::support::{self, ModeGuard, Sandbox, git, git_activity, json, real_git, run};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

#[test]
fn a_preview_is_unchanged_while_other_sandboxes_come_and_go() {
    let home = Sandbox::in_target("stable-preview");
    let trash = home.path().join(".Trash");
    std::fs::create_dir(&trash).unwrap();
    std::fs::write(trash.join("old.txt"), "fixture").unwrap();
    let preview = || {
        let output = run(&home, &["trash-empty", "--json"]);
        let document = json(&output);
        assert!(output.status.success(), "{document}");
        support::actionable_targets(&document)
    };
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for _ in 0..32 {
                drop(Sandbox::in_target("neighbor"));
            }
        });
        for _ in 0..16 {
            assert_eq!(preview(), [trash.join("old.txt")]);
        }
    });
}

fn docker_script(sandbox: &Sandbox, image_prune_exit: i32) {
    // The `system df` format argument contains a real tab, so it is matched on
    // a prefix: an exact pattern would fall through to the catch-all and turn
    // a prune-failure test into a scan-failure test.
    let body = format!(
        "{}{image_prune_exit}{}",
        "case \"$*\" in\n  'context inspect') printf '[{\"Endpoints\":{\"docker\":{\"Host\":\"unix:///var/run/docker.sock\"}}}]\\n' ;;\n  '--host unix:///var/run/docker.sock version') printf 'Docker version 28.0.0\\n' ;;\n  '--host unix:///var/run/docker.sock system df'*) printf 'Images\\t2GB\\t1GB (50%%)\\t0\\n' ;;\n  '--host unix:///var/run/docker.sock buildx ls'*) ;;\n  '--host unix:///var/run/docker.sock image prune -a -f') printf 'prune refused by daemon\\n' >&2; exit ",
        " ;;\n  *) exit 1 ;;\nesac"
    );
    sandbox.script("docker", &body);
}

#[test]
fn no_arguments_in_a_non_terminal_prints_help_and_does_not_start_tui() {
    let sandbox = Sandbox::new("no-args");
    for args in [&["--json"][..], &["tui", "--json"]] {
        let refusal = run(&sandbox, args);
        assert!(!refusal.status.success());
        let result = json(&refusal);
        assert_eq!(result["operation"], "tui");
        assert!(result["errors"].to_string().contains("--json"), "{result}");
    }
    let output = run(&sandbox, &[]);
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert_eq!(output.status.code(), Some(2));
    assert!(stdout.contains("Usage: devtrim"));
    assert!(!stdout.contains("\u{1b}[?1049h"));
}

#[test]
fn parse_errors_escape_terminal_controls_from_argv() {
    let sandbox = Sandbox::new("clap-escape");
    // Clap strips ANSI sequences itself but passes other controls through,
    // such as the bidirectional override that reorders the rest of the line.
    let hostile = "\u{1b}]0;title\u{7}\u{202e}evil\u{85}";

    for args in [vec!["clean", hostile], vec!["help", hostile], vec![hostile]] {
        let output = run(&sandbox, &args);
        let stderr = String::from_utf8_lossy(&output.stderr);

        assert_eq!(output.status.code(), Some(2), "{args:?}: {stderr}");
        assert!(
            stderr.contains("evil"),
            "positive control: {args:?} echoes the argument"
        );
        assert!(
            !stderr.contains(['\u{1b}', '\u{7}', '\u{202e}', '\u{85}']),
            "{args:?} rendered raw terminal controls: {stderr:?}"
        );
    }
}

#[test]
fn run_time_json_errors_name_the_operation_that_failed() {
    let sandbox = Sandbox::new("run-error-operation");
    std::fs::create_dir_all(sandbox.path().join(".config")).unwrap();
    std::fs::write(
        sandbox.path().join(".config/devtrim.toml"),
        "unknown_field = 1\n",
    )
    .unwrap();

    for (args, operation) in [
        (vec!["clean", "caches", "--json"], "caches"),
        (vec!["scan", "--json"], "scan"),
        (vec!["largest", "--json"], "largest"),
    ] {
        let output = run(&sandbox, &args);
        let value = json(&output);
        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert!(
            value["errors"][0]
                .as_str()
                .unwrap()
                .contains("invalid config"),
            "{args:?} failed for another reason: {value}"
        );
        assert_eq!(value["operation"], operation, "{args:?}");
    }
}

#[test]
fn clap_parse_errors_with_json_are_one_document_with_the_derived_operation() {
    let sandbox = Sandbox::new("clap-json-error");

    for (target, args) in [
        (
            "node-modules",
            vec!["--json", "clean", "node-modules", "--unknown"],
        ),
        (
            "node-modules",
            vec!["clean", "node-modules", "--unknown", "--json"],
        ),
        (
            "installers",
            vec!["clean", "installers", "--unknown", "--json"],
        ),
        ("agents", vec!["clean", "agents", "--unknown", "--json"]),
    ] {
        let output = run(&sandbox, &args);

        assert_eq!(output.status.code(), Some(2));
        assert!(output.stderr.is_empty());
        let value = json(&output);
        assert_eq!(value["operation"], target);
        assert_eq!(value["applied"], false);
        assert!(value["findings"].as_array().unwrap().is_empty());
        assert_eq!(value["errors"].as_array().unwrap().len(), 1);
        assert!(
            value["errors"][0]
                .as_str()
                .unwrap()
                .contains("unexpected argument")
        );
    }

    let output = run(
        &sandbox,
        &[
            "--root",
            "node-modules",
            "clean",
            "artifacts",
            "--unknown",
            "--json",
        ],
    );
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(json(&output)["operation"], "artifacts");
}

#[test]
fn json_help_and_version_are_one_nonzero_error_document() {
    let sandbox = Sandbox::new("clap-json-display");
    for (args, operation, message) in [
        (vec!["--help", "--json"], "unknown", "help has no JSON form"),
        (vec!["-h", "--json"], "unknown", "help has no JSON form"),
        (
            vec!["clean", "node-modules", "--help", "--json"],
            "node-modules",
            "help has no JSON form",
        ),
        (
            vec!["--version", "--json"],
            "unknown",
            "version has no JSON form",
        ),
        (vec!["-V", "--json"], "unknown", "version has no JSON form"),
    ] {
        let output = run(&sandbox, &args);

        assert_eq!(output.status.code(), Some(1));
        assert!(output.stderr.is_empty());
        let value = json(&output);
        assert_eq!(value["operation"], operation);
        assert_eq!(value["errors"], serde_json::json!([message]));
    }
}

/// Two stale repositories: `small` with a `node_modules`, `large` with a Rust
/// `target` and a `node_modules`. Returns the canonical dev root and both repos.
fn purge_fixture(sandbox: &Sandbox) -> (PathBuf, PathBuf, PathBuf) {
    let dev = sandbox.path().join("dev");
    let small = dev.join("alpha");
    let large = dev.join("beta");
    for project in [&small, &large] {
        std::fs::create_dir_all(project.join(".git")).unwrap();
        std::fs::create_dir_all(project.join("node_modules/pkg")).unwrap();
        std::fs::write(project.join("package.json"), "{}").unwrap();
    }
    std::fs::write(small.join("node_modules/pkg/index.js"), vec![b'x'; 100]).unwrap();
    std::fs::write(large.join("Cargo.toml"), "[package]\nname = \"beta\"\n").unwrap();
    std::fs::create_dir_all(large.join("target/debug")).unwrap();
    std::fs::write(large.join("target/debug/out"), vec![b'x'; 5000]).unwrap();
    std::fs::write(large.join("node_modules/pkg/index.js"), vec![b'x'; 1000]).unwrap();
    sandbox.script("git", &git_activity("2020-01-01", "2020-01-01"));
    let dev = dev.canonicalize().unwrap();
    (dev.clone(), dev.join("alpha"), dev.join("beta"))
}

#[test]
fn project_keep_marker_spares_both_kinds_of_output_without_hiding_other_projects() {
    let sandbox = Sandbox::in_target("project-keep");
    let (dev, small, large) = purge_fixture(&sandbox);
    let marker = large.join("DISK_SPACE_KEEP");
    let preview = || {
        let output = run(
            &sandbox,
            &["purge", "--root", dev.to_str().unwrap(), "--json"],
        );
        assert!(output.status.success(), "{output:?}");
        finding_paths(&json(&output))
    };
    assert_eq!(preview().len(), 3);
    std::fs::write(&marker, "").unwrap();
    assert_eq!(
        preview(),
        [small.join("node_modules").display().to_string()],
        "PV project/keep-preview"
    );
    let output = run(
        &sandbox,
        &[
            "explain",
            large.join("target").to_str().unwrap(),
            "--root",
            dev.to_str().unwrap(),
            "--json",
        ],
    );
    assert_eq!(
        json(&output)["protected"]["project_keep"],
        marker.to_str().unwrap()
    );
    std::fs::remove_file(&marker).unwrap();
    assert_eq!(preview().len(), 3);
    std::os::unix::fs::symlink("missing", &marker).unwrap();
    assert_eq!(
        preview(),
        [small.join("node_modules").display().to_string()]
    );
}

/// Git takes time to answer, so the repository above a target can change while
/// the target is judged for the last time. The control run removes the output
/// and counts the tracked-file queries; in the second run the last of them
/// finishes with a new paused checkout around the same output.
#[test]
fn a_checkout_created_during_the_last_check_keeps_its_output() {
    for name in ["node_modules", "target"] {
        let sandbox = Sandbox::in_target("owner-changes");
        let dev = sandbox.path().join("dev");
        std::fs::create_dir_all(dev.join("project/.git")).unwrap();
        let app = dev.canonicalize().unwrap().join("project/app");
        let target = app.join(name);
        let queries = sandbox.path().join("queries");
        let purge = |changes_at: usize| {
            support::write(&app.join("package.json"), "{}");
            support::write(&app.join("Cargo.toml"), "[package]\n");
            support::write(&target.join("debug/out"), "output");
            support::write(&queries, "");
            sandbox.script(
                "git",
                &format!(
                    "case \"$*\" in *ls-files*)\n  echo >>'{queries}'\n  if [ \"$(/usr/bin/wc -l <'{queries}')\" -eq {changes_at} ]; then /bin/mkdir '{app}/.git'; : >'{app}/DISK_SPACE_KEEP'; fi ;;\nesac\n{}",
                    git_activity("2020-01-01", "2020-01-01"),
                    queries = queries.display(),
                    app = app.display(),
                ),
            );
            let root = dev.to_str().unwrap();
            run(
                &sandbox,
                &[
                    "purge", "--root", root, "--json", "--shred", "--apply", "--yolo",
                ],
            )
        };
        let control = purge(0);
        assert!(control.status.success(), "{control:?}");
        assert!(!target.exists(), "{control:?}");
        let last = std::fs::read_to_string(&queries).unwrap().lines().count();

        let changed = purge(last);
        assert!(app.join("DISK_SPACE_KEEP").is_file(), "{changed:?}");
        assert!(
            target.join("debug/out").is_file(),
            "PV project/owner-recheck: {name}: {changed:?}"
        );
        assert_eq!(changed.status.code(), Some(1), "{changed:?}");
        let errors = json(&changed)["errors"].to_string();
        assert!(
            errors.contains("repository changed while it was checked")
                && errors.contains(target.to_str().unwrap()),
            "{errors}"
        );
    }
}

#[test]
fn preview_digest_binds_the_reviewed_projects_and_actions() {
    let sandbox = Sandbox::in_target("review-projects");
    let (dev, small, large) = purge_fixture(&sandbox);
    let preview = [
        "purge",
        "--root",
        dev.to_str().unwrap(),
        "--json",
        "--shred",
    ];
    let plan = json(&run(&sandbox, &preview));
    let digest = plan["plan_digest"].as_str().unwrap();
    assert_eq!(digest.len(), 64);
    let mut apply = preview.to_vec();
    apply.extend(["--apply", "-y", "--expect-digest", digest]);
    let marker = large.join("DISK_SPACE_KEEP");
    std::fs::write(&marker, "").unwrap();
    let refused = run(&sandbox, &apply);
    assert!(!refused.status.success());
    assert!(
        json(&refused)["errors"]
            .to_string()
            .contains("plan drifted")
    );
    assert!(!sandbox.journal().exists());
    assert!(small.join("node_modules").is_dir());
    assert!(large.join("target").is_dir());
    let revised = json(&run(&sandbox, &preview));
    let revised_digest = revised["plan_digest"].as_str().unwrap();
    assert_ne!(digest, revised_digest);
    assert!(
        !String::from_utf8_lossy(&refused.stdout).contains(revised_digest),
        "a refusal must not hand over the digest of a plan nobody reviewed"
    );
    let trash = json(&run(&sandbox, &preview[..4]));
    assert_ne!(trash["plan_digest"].as_str().unwrap(), revised_digest);
    apply.pop();
    apply.push(revised_digest);
    let confirmation = run(&sandbox, &apply);
    assert!(!confirmation.status.success());
    assert!(
        json(&confirmation)["errors"]
            .to_string()
            .contains("typed confirmation")
    );
    assert!(small.join("node_modules").is_dir());
    apply[preview.len() + 1] = "--yolo";
    let accepted = run(&sandbox, &apply);
    assert!(accepted.status.success(), "{accepted:?}");
    assert!(!small.join("node_modules").exists());
    assert!(large.join("target/debug/out").is_file());
    assert!(large.join("node_modules/pkg/index.js").is_file());
    assert!(marker.is_file());
}

/// One cache the scan cannot measure must not take the rest of the category
/// with it. The unreadable cache is named in one error finding, so the run
/// still exits nonzero, and is never offered; the readable cache listed before
/// it and the one listed after it are. Once it is readable again the same run
/// offers all three.
#[test]
fn one_unreadable_cache_does_not_fail_the_caches_category() {
    let sandbox = Sandbox::in_target("caches-unreadable");
    let home = sandbox.path().canonicalize().unwrap();
    let before = home.join(".cache/huggingface/hub");
    let broken = home.join(".cache/node/corepack");
    let after = home.join(".cache/gh");
    for cache in [&before, &broken, &after] {
        support::write(&cache.join("entry"), "cached");
    }
    std::fs::create_dir_all(broken.join("v1")).unwrap();
    let locked = ModeGuard::unreadable(broken.join("v1"));

    let output = run(&sandbox, &["clean", "caches", "--json"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let value = json(&output);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    let mut offered = value["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|finding| finding["path"].as_str().map(str::to_owned))
        .collect::<Vec<_>>();
    offered.sort();
    let mut expected = vec![before.display().to_string(), after.display().to_string()];
    expected.sort();
    assert_eq!(offered, expected, "PV caches/unreadable-cache: {value}");
    assert!(
        value.get("plan_digest").is_none(),
        "an incomplete preview must not offer a digest: {value}"
    );
    let errors = value["errors"].as_array().unwrap();
    assert_eq!(errors.len(), 1, "{errors:?}");
    let error = errors[0].as_str().unwrap();
    assert!(
        error.contains("could not be read") && error.contains(&broken.display().to_string()),
        "{error}"
    );

    drop(locked);
    let healed = run(&sandbox, &["clean", "caches", "--json"]);
    assert!(
        healed.status.success(),
        "{}",
        String::from_utf8_lossy(&healed.stderr)
    );
    assert_eq!(finding_paths(&json(&healed)).len(), 3);
}

/// "Nothing to clean" with a check mark says that everything was looked at.
#[test]
fn an_empty_plan_is_good_news_only_when_the_scan_was_complete() {
    let sandbox = Sandbox::in_target("empty-plan");
    let folder = sandbox.path().join(".cache/node/corepack/v1");
    let clean = |arguments: &[&str]| {
        let output = run(&sandbox, arguments);
        (
            output.status.code(),
            String::from_utf8(output.stdout).unwrap(),
        )
    };
    let good_news = "✓ nothing actionable to clean";
    let (code, stdout) = clean(&["clean"]);
    assert_eq!(code, Some(0), "{stdout}");
    assert!(stdout.contains(good_news), "{stdout}");

    std::fs::create_dir_all(&folder).unwrap();
    let _locked = ModeGuard::unreadable(folder);
    for arguments in [&["clean"][..], &["clean", "--apply", "-y"]] {
        let (code, stdout) = clean(arguments);
        assert_eq!(code, Some(1), "{stdout}");
        assert!(!stdout.contains(good_news), "{stdout}");
    }
}

/// A tracked-file query that fails is no evidence either way, so the category
/// refuses rather than offer what it could not check, and says why in Git's
/// own words.
#[test]
fn a_failing_tracked_file_check_refuses_rather_than_trusts() {
    let sandbox = Sandbox::new("tracked-check-fails");
    let (dev, _small, _large) = purge_fixture(&sandbox);
    sandbox.script(
        "git",
        "case \"$*\" in\n  *ls-files*) echo 'fatal: index file corrupt' >&2; exit 128 ;;\n  *' -g '*) printf 'HEAD@{2020-01-01}\\n' ;;\n  *) printf '2020-01-01\\n' ;;\nesac",
    );

    let output = run(
        &sandbox,
        &["purge", "--root", dev.to_str().unwrap(), "--json"],
    );

    assert!(!output.status.success());
    let value = json(&output);
    assert!(
        value["findings"]
            .as_array()
            .unwrap()
            .iter()
            .all(|finding| finding["path"].is_null()),
        "{value}"
    );
    let errors = value["errors"].to_string();
    assert!(
        errors.contains("Git tracked-file check failed") && errors.contains("index file corrupt"),
        "{value}"
    );
}

fn finding_paths(value: &Value) -> Vec<String> {
    value["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|finding| finding["path"].as_str().unwrap().to_string())
        .collect()
}

/// The tracked-file check against real Git. A pathspec setting in the caller's
/// environment makes Git refuse `--literal-pathspecs` outright, so the check
/// must not inherit one. CocoaPods recommends committing `Pods`; the untracked
/// `target` beside it is the positive control.
#[test]
fn the_tracked_file_check_uses_real_git_and_ignores_ambient_pathspec_settings() {
    let sandbox = Sandbox::in_target("tracked-real-git");
    sandbox.script("git", &format!("exec '{}' \"$@\"", real_git().display()));
    let project = sandbox.path().join("dev/app");
    std::fs::create_dir_all(project.join("Pods/Alamofire")).unwrap();
    std::fs::write(project.join("Podfile"), "platform :ios, '17.0'\n").unwrap();
    std::fs::write(
        project.join("Pods/Alamofire/Session.swift"),
        "// vendored\n",
    )
    .unwrap();
    std::fs::write(project.join("Cargo.toml"), "[package]\nname = \"app\"\n").unwrap();
    std::fs::create_dir_all(project.join("target/debug")).unwrap();
    std::fs::write(project.join("target/debug/out"), vec![b'x'; 4096]).unwrap();
    for args in [
        &["init", "-q"][..],
        &["add", "-f", "--", "Podfile", "Pods", "Cargo.toml"],
        &["commit", "-q", "-m", "vendored pods"],
    ] {
        git(&sandbox, &project, "2000-01-01T00:00:00Z", args);
    }
    let project = project.canonicalize().unwrap();

    // One makes Git refuse the query outright; the other would silently turn
    // its pathspec magic into a literal name that matches nothing.
    for setting in ["GIT_ICASE_PATHSPECS", "GIT_LITERAL_PATHSPECS"] {
        let output = support::devtrim(&sandbox)
            .args(["purge", "--root", project.to_str().unwrap(), "--json"])
            .env(setting, "1")
            .output()
            .unwrap();

        assert!(
            output.status.success(),
            "{setting}: {}",
            String::from_utf8_lossy(&output.stdout)
        );
        let paths = finding_paths(&json(&output));
        assert!(
            !paths.contains(&project.join("Pods").display().to_string()),
            "{setting}: a committed Pods directory was offered: {paths:?}"
        );
        assert!(
            paths.contains(&project.join("target").display().to_string()),
            "{setting}: positive control: the untracked target was not offered: {paths:?}"
        );
    }
}

/// A failed liveness probe is no evidence that nothing is building, so the
/// stale output beside it is refused, not offered: in each category alone and
/// in both halves of one `scan`, which share a single memoized probe. The
/// same fixture is offered once the probe answers.
#[test]
fn project_cleanup_probe_failures_are_nonzero_json_errors() {
    let sandbox = Sandbox::in_target("project-probe-failure");
    let project = sandbox.path().join("dev/project");
    std::fs::create_dir_all(project.join(".git")).unwrap();
    std::fs::create_dir_all(project.join("node_modules/pkg")).unwrap();
    std::fs::write(project.join("package.json"), "{}").unwrap();
    std::fs::write(project.join("node_modules/pkg/index.js"), "x").unwrap();
    std::fs::create_dir_all(project.join("target")).unwrap();
    std::fs::write(project.join("Cargo.toml"), "[package]\nname = \"test\"\n").unwrap();
    std::fs::write(project.join("target/output"), "x").unwrap();
    sandbox.script("git", &git_activity("2020-01-01", "2020-01-01"));
    let offered = |value: &Value| {
        value["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|finding| finding["path"].as_str().map(str::to_owned))
            .count()
    };

    let control = run(&sandbox, &["scan", "--json"]);
    assert_eq!(
        offered(&json(&control)),
        2,
        "positive control: with no build running both outputs are offered"
    );

    for target in ["node-modules", "artifacts"] {
        let output = support::run_blind(&sandbox, &["clean", target, "--json"]);

        assert!(!output.status.success());
        let value = json(&output);
        assert_eq!(value["operation"], target);
        assert_eq!(offered(&value), 0, "{value}");
        assert!(
            value["errors"][0]
                .as_str()
                .unwrap()
                .contains("cannot verify build-process liveness")
        );
    }
    let scan = support::run_blind(&sandbox, &["scan", "--json"]);
    assert!(!scan.status.success());
    let value = json(&scan);
    assert_eq!(offered(&value), 0, "{value}");
    for operation in ["node-modules", "artifacts"] {
        assert!(
            value["errors"].as_array().unwrap().iter().any(|error| {
                let error = error.as_str().unwrap();
                error.contains(operation) && error.contains("cannot verify build-process liveness")
            }),
            "{operation}: {value}"
        );
    }
}

#[test]
fn empty_json_apply_includes_a_zero_summary() {
    let sandbox = Sandbox::new("empty-apply-summary");
    let output = run(&sandbox, &["clean", "caches", "--apply", "-y", "--json"]);

    assert!(output.status.success());
    let value = json(&output);
    assert_eq!(value["applied"], true);
    assert_eq!(value["summary"]["op"], "caches");
    assert_eq!(value["summary"]["items_touched"], 0);
    assert_eq!(value["summary"]["bytes_freed_estimate"], 0);
    assert!(value["summary"]["notes"].as_array().unwrap().is_empty());
}

#[test]
fn status_reads_system_tools_in_the_c_locale() {
    let sandbox = Sandbox::new("status-locale");
    // As on a pt_BR machine: decimal commas unless the probe pins LC_ALL=C.
    sandbox.script(
        "sysctl",
        "case \"$*\" in\n  '-n vm.loadavg') if [ \"${LC_ALL:-}\" = C ]; then printf '{ 1.50 2.25 3.00 }\\n'; else printf '{ 1,50 2,25 3,00 }\\n'; fi ;;\n  *) exit 1 ;;\nesac",
    );

    let output = support::devtrim(&sandbox)
        .args(["status", "--json"])
        .env("LC_ALL", "pt_BR.UTF-8")
        .output()
        .unwrap();

    let value = json(&output);
    assert_eq!(
        value["load_average"],
        serde_json::json!([1.5, 2.25, 3.0]),
        "{value}"
    );
}

#[test]
fn shred_is_explicit_in_preview() {
    let sandbox = Sandbox::in_target("shred-preview");
    std::fs::create_dir_all(sandbox.path().join(".cache/uv")).unwrap();
    std::fs::write(sandbox.path().join(".cache/uv/file"), "x").unwrap();
    let output = run(&sandbox, &["clean", "caches", "--shred", "--json"]);
    assert!(output.status.success());
    let value = json(&output);
    assert_eq!(value["findings"][0]["action"]["type"], "shred");
    assert_eq!(value["findings"][0]["danger"], 9);
}

#[test]
fn owner_reported_cache_outside_namespace_is_skipped() {
    let sandbox = Sandbox::new("owner-cache-outside");
    let documents = sandbox.path().canonicalize().unwrap().join("Documents");
    std::fs::create_dir_all(&documents).unwrap();
    std::fs::write(documents.join("sentinel"), "keep").unwrap();
    let called = sandbox.path().join("npm-called");
    sandbox.script(
        "npm",
        &format!(
            "printf '%s\\n' '{}'; : > '{}'",
            documents.display(),
            called.display()
        ),
    );

    let output = run(&sandbox, &["clean", "caches", "--json"]);
    let value = json(&output);

    assert!(output.status.success());
    assert!(
        called.exists(),
        "the fake npm owner command was not exercised"
    );
    assert!(documents.join("sentinel").exists());
    assert!(
        value["findings"]
            .as_array()
            .unwrap()
            .iter()
            .all(|finding| finding["path"].as_str() != documents.to_str())
    );
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("outside a home cache location; skipping")
    );
}

#[test]
fn failed_docker_prune_is_nonzero_with_truthful_zero_summary() {
    let sandbox = Sandbox::new("docker-failure");
    docker_script(&sandbox, 9);
    let output = run(
        &sandbox,
        &["clean", "docker", "--apply", "--yolo", "--json"],
    );
    assert!(!output.status.success());
    let value = json(&output);
    assert_eq!(value["summary"]["items_touched"], 0);
    let errors = value["errors"].as_array().unwrap();
    assert_eq!(errors.len(), 1);
    // Proves the failure came from the prune itself, not from a mismatched scan mock.
    assert!(
        errors[0].as_str().unwrap().contains("image prune -a -f"),
        "expected prune failure, got {errors:?}"
    );
    assert!(
        errors[0].as_str().unwrap().contains("exit status: 9")
            && errors[0]
                .as_str()
                .unwrap()
                .contains("prune refused by daemon"),
        "expected status and stderr, got {errors:?}"
    );
    assert_eq!(value["findings"].as_array().unwrap().len(), 1);
    assert!(!String::from_utf8_lossy(&output.stderr).contains("DATA-LOSS WARNING"));
    let records =
        std::fs::read_to_string(sandbox.path().join(".local/state/devtrim/journal.jsonl")).unwrap();
    let records = records
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        records[0]["argv"],
        serde_json::json!([
            "docker",
            "--host",
            "unix:///var/run/docker.sock",
            "image",
            "prune",
            "-a",
            "-f"
        ])
    );
    assert_eq!(records[1]["status"], "error");
}

#[test]
fn human_apply_prints_data_loss_warning_before_action() {
    let sandbox = Sandbox::new("risk-warning");
    docker_script(&sandbox, 0);

    let output = run(&sandbox, &["clean", "docker", "--apply", "-y"]);

    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("DATA-LOSS WARNING"));
}

/// A stub command that records its own pid, starts a descendant that outlives
/// any polite exit, records that pid, and blocks: the shape of `docker` running
/// a prune through a plugin child. Every process it started is killed when the
/// guard drops, so a failing test cannot leave a 400-second `sleep` behind.
struct BlockingFamily {
    stub: PathBuf,
    descendant: PathBuf,
    devtrim: Option<std::process::Child>,
}

impl BlockingFamily {
    fn new(sandbox: &Sandbox) -> Self {
        Self {
            stub: sandbox.path().join("stub.pid"),
            descendant: sandbox.path().join("descendant.pid"),
            devtrim: None,
        }
    }

    /// The shell lines that make a stub block as a family.
    fn body(&self) -> String {
        format!(
            "echo $$ > '{}'\n/bin/sleep 400 &\necho $! > '{}'\nwait",
            self.stub.display(),
            self.descendant.display()
        )
    }

    fn start(&mut self, sandbox: &Sandbox, args: &[&str]) {
        self.devtrim = Some(
            support::devtrim(sandbox)
                .args(args)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .unwrap(),
        );
    }

    fn pid(path: &Path) -> Option<String> {
        let pid = std::fs::read_to_string(path).ok()?;
        let pid = pid.trim();
        (!pid.is_empty()).then(|| pid.to_owned())
    }

    fn alive(pid: &str) -> bool {
        Command::new("/bin/kill")
            .args(["-0", pid])
            .output()
            .unwrap()
            .status
            .success()
    }

    /// Waits until the stub and its descendant are both running.
    fn running(&self) -> (String, String) {
        for _ in 0..1500 {
            if let (Some(stub), Some(descendant)) =
                (Self::pid(&self.stub), Self::pid(&self.descendant))
            {
                return (stub, descendant);
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        panic!("the stub command never started its descendant");
    }

    /// Sends `signal` to devtrim and returns its exit code and stderr.
    fn interrupt(&mut self, signal: &str) -> (Option<i32>, String) {
        let devtrim = self.devtrim.as_mut().unwrap();
        Command::new("/bin/kill")
            .args(["-s", signal, &devtrim.id().to_string()])
            .output()
            .unwrap();
        for _ in 0..600 {
            if let Some(status) = devtrim.try_wait().unwrap() {
                let mut stderr = String::new();
                std::io::Read::read_to_string(devtrim.stderr.as_mut().unwrap(), &mut stderr)
                    .unwrap();
                return (status.code(), stderr);
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        // Not exiting is the same failure as a wrong status: the signal was
        // ignored, as it is when the test runs under `nohup`.
        panic!("PV process/interrupt-status: devtrim did not exit within 60 s of {signal}");
    }

    /// Whether the process is gone within fifteen seconds. A killed process is
    /// reaped by launchd, which can take a moment.
    fn gone(pid: &str) -> bool {
        // Wall-clock, not a count: on a loaded machine each `kill` takes
        // seconds to start, and the stub's `sleep` outlives any poll.
        let started = std::time::Instant::now();
        while started.elapsed() < std::time::Duration::from_secs(15) {
            if !Self::alive(pid) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        false
    }
}

impl Drop for BlockingFamily {
    fn drop(&mut self) {
        for path in [&self.stub, &self.descendant] {
            if let Some(pid) = Self::pid(path) {
                Command::new("/bin/kill").args(["-9", &pid]).output().ok();
            }
        }
        if let Some(devtrim) = self.devtrim.as_mut() {
            devtrim.kill().ok();
            devtrim.wait().ok();
        }
    }
}

/// Interrupting a plain CLI run stops every command it started. The scan's
/// `docker` query blocks as a family; devtrim must exit with the conventional
/// status and leave neither the stub nor its descendant running.
fn an_interrupted_scan_kills_the_commands_it_started(signal: &str, status: i32) {
    let sandbox = Sandbox::new("interrupt-scan");
    let mut family = BlockingFamily::new(&sandbox);
    sandbox.script("docker", &family.body());
    family.start(&sandbox, &["scan", "--json"]);
    let (stub, descendant) = family.running();
    // Control: before the signal, both are running.
    assert!(BlockingFamily::alive(&stub) && BlockingFamily::alive(&descendant));

    let (code, stderr) = family.interrupt(signal);

    assert_eq!(
        code,
        Some(status),
        "PV process/interrupt-status: {signal} gave {code:?}: {stderr}"
    );
    assert!(
        BlockingFamily::gone(&stub),
        "PV process/interrupt-kill: the stub command {stub} survived {signal}"
    );
    assert!(
        BlockingFamily::gone(&descendant),
        "PV process/interrupt-kill: the stub's descendant {descendant} survived {signal}"
    );
}

#[test]
fn sigint_kills_every_command_a_scan_started_and_exits_130() {
    an_interrupted_scan_kills_the_commands_it_started("INT", 130);
}

#[test]
fn sigterm_kills_every_command_a_scan_started_and_exits_143() {
    an_interrupted_scan_kills_the_commands_it_started("TERM", 143);
}

/// Closing the terminal window sends SIGHUP to devtrim, never to the commands
/// in their own process groups, so the default action would leave them running.
#[test]
fn sighup_kills_every_command_a_scan_started_and_exits_129() {
    an_interrupted_scan_kills_the_commands_it_started("HUP", 129);
}

/// A typed mutation command in flight: `docker image prune` blocks as a
/// family. Interrupted, devtrim kills it and exits 130, and the journal keeps
/// the attempt with no result, which `history` reports as interrupted.
#[test]
fn an_interrupted_apply_kills_the_prune_and_leaves_an_interrupted_journal_entry() {
    let sandbox = Sandbox::new("interrupt-apply");
    let mut family = BlockingFamily::new(&sandbox);
    let host = "unix:///var/run/docker.sock";
    sandbox.script(
        "docker",
        &format!(
            "case \"$*\" in\n  'context inspect') printf '[{{\"Endpoints\":{{\"docker\":{{\"Host\":\"{host}\"}}}}}}]\\n' ;;\n  '--host {host} version') printf 'Docker version 28.0.0\\n' ;;\n  '--host {host} system df'*) printf 'Images\\t2GB\\t1GB (50%%)\\t0\\n' ;;\n  '--host {host} buildx ls'*) ;;\n  '--host {host} image prune -a -f')\n{}\n ;;\n  *) exit 1 ;;\nesac",
            family.body()
        ),
    );
    family.start(
        &sandbox,
        &["clean", "docker", "--apply", "--yolo", "--json"],
    );
    let (stub, descendant) = family.running();

    let (code, stderr) = family.interrupt("INT");

    assert_eq!(code, Some(130), "{stderr}");
    assert!(
        BlockingFamily::gone(&stub),
        "PV process/interrupt-kill: the prune {stub} survived"
    );
    assert!(
        BlockingFamily::gone(&descendant),
        "PV process/interrupt-kill: the prune's child {descendant} survived"
    );
    let journal = std::fs::read_to_string(sandbox.journal()).unwrap();
    let phases = journal
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap()["phase"].clone())
        .collect::<Vec<_>>();
    assert_eq!(phases, vec![Value::from("attempt")], "{journal}");
    let history = json(&run(&sandbox, &["history", "--json"]));
    assert_eq!(history["entries"][0]["status"], "interrupted", "{history}");
}

/// A pipe that is full and that nobody reads, to hand devtrim as its stderr:
/// any write to it blocks for as long as the test lives.
fn full_unread_pipe() -> (std::io::PipeReader, std::io::PipeWriter) {
    use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
    use std::io::Write as _;

    let (reader, mut writer) = std::io::pipe().unwrap();
    let flags = fcntl_getfl(&writer).unwrap();
    fcntl_setfl(&writer, flags | OFlags::NONBLOCK).unwrap();
    loop {
        match writer.write(&[b'x'; 4096]) {
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => break,
            Err(error) => panic!("cannot fill the pipe: {error}"),
        }
    }
    fcntl_setfl(&writer, flags).unwrap();
    (reader, writer)
}

/// The interrupt must never wait on the outside world. With stderr full and
/// unread, a handler that wrote a message before exiting stalled for as long
/// as nobody read it, and the run kept deleting meanwhile. Here an apply is
/// interrupted right after its first journal attempt: devtrim must exit 130
/// promptly, and the caches after the first must still be there.
#[test]
fn an_interrupt_with_a_full_unread_stderr_still_exits_promptly_and_stops_deleting() {
    let sandbox = Sandbox::in_target("interrupt-full-stderr");
    let home = sandbox.path().canonicalize().unwrap();
    // The first cache listed is large, so the signal lands while it is being
    // removed; the other two are small and must survive it.
    let caches = [
        ".cache/huggingface/hub",
        ".cache/node/corepack",
        ".cache/gh",
    ];
    for directory in 0..40 {
        let folder = home.join(caches[0]).join(format!("d{directory}"));
        std::fs::create_dir_all(&folder).unwrap();
        for file in 0..150 {
            std::fs::write(folder.join(format!("f{file}")), "x").unwrap();
        }
    }
    for cache in &caches[1..] {
        support::write(&home.join(cache).join("entry"), "x");
    }
    let (reader, writer) = full_unread_pipe();
    let mut devtrim = support::devtrim(&sandbox)
        .args(["clean", "caches", "--apply", "--yolo", "--shred", "--json"])
        .env("HOME", &home)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::from(writer))
        .spawn()
        .unwrap();

    let journal = sandbox.journal();
    let journaled = (0..6000).any(|_| {
        let written = std::fs::read_to_string(&journal).is_ok_and(|text| text.contains('\n'));
        if !written {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        written
    });
    if !journaled {
        devtrim.kill().ok();
        devtrim.wait().ok();
        panic!(
            "the apply wrote no journal record within 30 s, so the signal would not interrupt it"
        );
    }
    Command::new("/bin/kill")
        .args(["-s", "INT", &devtrim.id().to_string()])
        .output()
        .unwrap();
    let signalled = std::time::Instant::now();
    let mut code = None;
    for _ in 0..200 {
        if let Some(status) = devtrim.try_wait().unwrap() {
            code = Some(status.code());
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    if code.is_none() {
        devtrim.kill().ok();
        devtrim.wait().ok();
    }
    drop(reader);

    assert_eq!(
        code,
        Some(Some(130)),
        "PV process/interrupt-prompt: devtrim never exited after SIGINT"
    );
    assert!(
        signalled.elapsed() < std::time::Duration::from_secs(10),
        "PV process/interrupt-prompt: took {:?} to exit",
        signalled.elapsed()
    );
    assert!(
        caches[1..].iter().all(|cache| home.join(cache).exists()),
        "PV process/interrupt-prompt: a cache after the first was removed after the signal"
    );
}

/// `--help` lists the commands in the order a cleanup runs (preview, clean,
/// empty the Trash, then the reports and utilities) and ends with examples.
/// The set of commands is the public contract and must not change with it.
#[test]
fn help_lists_cleanup_first_and_ends_with_examples() {
    let sandbox = Sandbox::new("help-order");
    let output = run(&sandbox, &["--help"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(0), "{stdout}");

    let commands: Vec<&str> = stdout
        .lines()
        .skip_while(|line| *line != "Commands:")
        .skip(1)
        .take_while(|line| line.starts_with("  "))
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    assert_eq!(
        commands,
        [
            "scan",
            "clean",
            "purge",
            "free",
            "trash-empty",
            "explain",
            "history",
            "tui",
            "analyze",
            "largest",
            "suggest",
            "growth",
            "snapshots",
            "status",
            "disk",
            "dashboard",
            "worktrees",
            "app-storage",
            "icloud",
            "uninstall",
            "optimize",
            "completions",
            "manpage",
            "mcp",
            "skill",
            "help",
        ],
        "{stdout}"
    );
    let examples = stdout
        .split_once("Examples:")
        .map(|(_, rest)| rest)
        .unwrap_or_else(|| panic!("no examples: {stdout}"));
    for example in [
        "devtrim scan",
        "devtrim clean caches --apply",
        "devtrim scan --json",
    ] {
        assert!(examples.contains(example), "{example} missing: {stdout}");
    }
}
