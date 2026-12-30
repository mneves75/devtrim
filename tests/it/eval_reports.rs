//! Fixture-derived report contracts through the real binary, with a complete
//! before/after filesystem oracle. External metrics use isolated PATH stubs.

use crate::support::{self, Allowed, Sandbox, Tree, json, on_disk, run, write};
use serde_json::Value;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::PathBuf;
use std::process::Output;
use std::time::{Duration, SystemTime};

fn unchanged(before: &Tree, sandbox: &Sandbox) {
    before
        .diff(&Tree::snapshot(sandbox.path()), &Allowed::default())
        .unwrap();
}

fn successful(output: &Output) {
    assert!(
        output.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn findings(document: &Value) -> Vec<(PathBuf, u64)> {
    document["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|finding| {
            (
                PathBuf::from(finding["path"].as_str().unwrap()),
                finding["size_bytes"].as_u64().unwrap(),
            )
        })
        .collect()
}

#[test]
fn eval_largest_ranks_fixture_totals_and_honors_top() {
    let sandbox = Sandbox::in_target("report-largest");
    let root = sandbox.path().join("work");
    // Sizes span many blocks, so the ranking stays strict on disk.
    write(&root.join("large/deep/blob"), &"x".repeat(73 * 1024));
    write(&root.join("large/direct"), &"x".repeat(29 * 1024));
    write(&root.join("small/blob"), &"x".repeat(11 * 1024));
    let deep = on_disk(&[&root.join("large/deep/blob")]);
    let large = deep + on_disk(&[&root.join("large/direct")]);
    symlink(root.join("large"), root.join("alias")).unwrap();
    let before = Tree::snapshot(sandbox.path());
    let output = run(
        &sandbox,
        &[
            "largest",
            "--root",
            root.to_str().unwrap(),
            "--top",
            "2",
            "--json",
        ],
    );
    let document = json(&output);
    assert_eq!(
        findings(&document),
        vec![(root.join("large"), large), (root.join("large/deep"), deep)],
        "PV eval/largest-ranking"
    );
    successful(&output);
    let one = run(
        &sandbox,
        &[
            "largest",
            "--root",
            root.to_str().unwrap(),
            "--top",
            "0",
            "--json",
        ],
    );
    assert_eq!(findings(&json(&one)), vec![(root.join("large"), large)]);
    successful(&one);
    unchanged(&before, &sandbox);
}

#[test]
fn eval_icloud_reports_large_logical_files_with_local_allocation() {
    let sandbox = Sandbox::in_target("report-icloud");
    let root = sandbox
        .path()
        .join("Library/Mobile Documents/com~apple~CloudDocs");
    write(&root.join("large.dat"), "allocated");
    let large = root.join("large.dat");
    std::fs::File::options()
        .write(true)
        .open(&large)
        .unwrap()
        .set_len(100 * 1024 * 1024)
        .unwrap();
    write(&root.join("small.dat"), "small");
    symlink(&large, root.join("linked.dat")).unwrap();
    let allocation = std::fs::metadata(&large).unwrap().blocks() * 512;
    let before = Tree::snapshot(sandbox.path());
    let output = run(&sandbox, &["icloud", "--json"]);
    let document = json(&output);
    assert_eq!(
        findings(&document),
        vec![(large, 100 * 1024 * 1024)],
        "PV eval/icloud-threshold"
    );
    let reported_allocation = document["findings"][0]["note"]
        .as_str()
        .unwrap()
        .split_whitespace()
        .find_map(|word| word.parse::<u64>().ok())
        .unwrap();
    assert_eq!(reported_allocation, allocation);
    assert_eq!(document["findings"][0]["action"]["type"], "info");
    successful(&output);
    unchanged(&before, &sandbox);
}

#[test]
fn eval_leftovers_reports_exact_hints_and_sizes() {
    let sandbox = Sandbox::in_target("report-leftovers");
    let root = sandbox.path().join("work");
    write(&root.join("codex-worktree.aB1234/blob"), &"x".repeat(31));
    write(
        &root.join("project/.supergoal/evidence/blob"),
        &"x".repeat(17),
    );
    write(&root.join("project/.supergoal/perf/blob"), &"x".repeat(7));
    write(&root.join("codex-worktree.short/blob"), "near miss");
    write(&root.join("ordinary.aB1234/blob"), "near miss");
    let cache = sandbox.path().join(".cache/huggingface/hub");
    write(&cache.join("weights"), "eligible cache");
    let before = Tree::snapshot(sandbox.path());
    let output = run(
        &sandbox,
        &[
            "clean",
            "leftovers",
            "--root",
            root.to_str().unwrap(),
            "--json",
        ],
    );
    let mut actual = findings(&json(&output));
    actual.sort();
    let mut expected = vec![
        (
            root.join("codex-worktree.aB1234"),
            on_disk(&[&root.join("codex-worktree.aB1234/blob")]),
        ),
        (
            root.join("project/.supergoal/evidence"),
            on_disk(&[&root.join("project/.supergoal/evidence/blob")]),
        ),
        (
            root.join("project/.supergoal/perf"),
            on_disk(&[&root.join("project/.supergoal/perf/blob")]),
        ),
    ];
    expected.sort();
    assert_eq!(actual, expected, "PV eval/leftovers-hints");
    successful(&output);
    let report = run(
        &sandbox,
        &["clean", "leftovers", "--root", root.to_str().unwrap()],
    );
    successful(&report);
    let human = String::from_utf8(report.stdout).unwrap();
    assert!(human.contains("codex-worktree.aB1234"), "{human}");
    assert!(
        !human.contains("--apply"),
        "report-only results must not offer an unsupported apply: {human}"
    );
    assert!(human.contains("nothing here is removed"), "{human}");
    let preview = run(&sandbox, &["clean", "caches"]);
    successful(&preview);
    let human_preview = String::from_utf8(preview.stdout).unwrap();
    assert!(
        human_preview.contains(cache.to_str().unwrap()),
        "{human_preview}"
    );
    assert!(
        human_preview.contains("Re-run with --apply to act"),
        "actionable previews must retain the apply hint: {human_preview}"
    );
    unchanged(&before, &sandbox);
}

#[test]
fn eval_uninstall_attributes_only_exact_bundle_identifier() {
    let sandbox = Sandbox::in_target("report-uninstall");
    let app = sandbox.path().join("Applications/EvalUniqueWidget.app");
    write(
        &app.join("Contents/Info.plist"),
        "fixture plist read by isolated plutil",
    );
    sandbox.script("plutil", "printf 'com.devtrim.evalwidget\\n'");
    sandbox.script("ps", "exit 0");
    let support = sandbox
        .path()
        .join("Library/Application Support/com.devtrim.evalwidget");
    let prefs = sandbox
        .path()
        .join("Library/Preferences/com.devtrim.evalwidget.plist");
    write(&support.join("blob"), "owned");
    write(&prefs, "prefs");
    write(
        &sandbox
            .path()
            .join("Library/Application Support/com.devtrim.evalwidget-extra/blob"),
        "neighbor",
    );
    write(
        &sandbox
            .path()
            .join("Library/Group Containers/group.com.devtrim.evalwidget/blob"),
        "shared",
    );
    let before = Tree::snapshot(sandbox.path());
    let output = run(&sandbox, &["uninstall", app.to_str().unwrap(), "--json"]);
    let mut actual = findings(&json(&output));
    actual.sort();
    let mut expected = vec![
        (app.clone(), on_disk(&[&app.join("Contents/Info.plist")])),
        (support.clone(), on_disk(&[&support.join("blob")])),
        (prefs.clone(), on_disk(&[&prefs])),
    ];
    expected.sort();
    assert_eq!(actual, expected, "PV eval/uninstall-identifier");
    successful(&output);
    unchanged(&before, &sandbox);
}

#[test]
fn eval_history_limit_selects_newest_results_across_rotation() {
    let sandbox = Sandbox::in_target("report-history");
    write(
        &sandbox.path().join(".config/devtrim.toml"),
        "malformed = [\n",
    );
    let config_refusal = run(&sandbox, &["clean", "caches", "--json"]);
    assert!(
        !config_refusal.status.success(),
        "the malformed configuration control must fail"
    );
    let record = |timestamp: u64, target: &str| {
        format!(
            "{{\"ts\":{timestamp},\"phase\":\"result\",\"op\":\"caches\",\"action\":\"trash\",\"target\":\"{target}\",\"size_bytes\":{timestamp},\"status\":\"ok\"}}\n"
        )
    };
    write(
        &sandbox.journal().with_extension("jsonl.1"),
        &record(1, "/fixture/old"),
    );
    write(
        &sandbox.journal(),
        &(record(2, "/fixture/middle") + &record(3, "/fixture/new")),
    );
    let before = Tree::snapshot(sandbox.path());
    let output = run(&sandbox, &["history", "--limit", "2", "--json"]);
    let document = json(&output);
    let targets: Vec<_> = document["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["target"].as_str().unwrap())
        .collect();
    assert_eq!(
        targets,
        vec!["/fixture/new", "/fixture/middle"],
        "PV eval/history-limit"
    );
    // A cut list says so: an apply of more items than the limit must not read
    // as if its oldest items never ran.
    assert_eq!(document["truncated"], true, "history-truncated");
    successful(&output);
    let human = run(&sandbox, &["history", "--limit", "2"]);
    successful(&human);
    let human_text = String::from_utf8_lossy(&human.stdout);
    assert!(
        human_text.contains("showing the newest 2 entries; older entries exist"),
        "history-truncated-human: {human_text}"
    );
    let all = run(&sandbox, &["history", "--limit", "3", "--json"]);
    assert_eq!(json(&all)["entries"][2]["target"], "/fixture/old");
    assert_eq!(json(&all)["truncated"], false, "history-complete");
    successful(&all);
    let whole = run(&sandbox, &["history", "--limit", "3"]);
    assert!(!String::from_utf8_lossy(&whole.stdout).contains("older entries exist"));
    unchanged(&before, &sandbox);
}

#[test]
fn eval_analyze_measures_children_and_discloses_partial_lower_bounds() {
    let sandbox = Sandbox::in_target("report-analyze");
    let root = sandbox.path().join("browse");
    write(&root.join("folder/visible"), &"x".repeat(23 * 1024));
    write(&root.join("folder/locked/hidden"), &"x".repeat(47 * 1024));
    write(&root.join("direct"), &"x".repeat(13 * 1024));
    symlink("folder", root.join("alias")).unwrap();
    let visible = on_disk(&[&root.join("folder/visible")]);
    let hidden = on_disk(&[&root.join("folder/locked/hidden")]);
    let direct = on_disk(&[&root.join("direct")]);
    let alias = on_disk(&[&root.join("alias")]);
    let before = Tree::snapshot(sandbox.path());
    let full = run(&sandbox, &["analyze", root.to_str().unwrap(), "--json"]);
    assert_eq!(
        findings(&json(&full)),
        vec![
            (root.join("folder"), visible + hidden),
            (root.join("direct"), direct),
            (root.join("alias"), alias)
        ]
    );
    successful(&full);
    let locked = root.join("folder/locked");
    let permissions = std::fs::metadata(&locked).unwrap().permissions();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o0)).unwrap();
    let inaccessible = std::fs::read_dir(&locked).is_err();
    let partial = run(&sandbox, &["analyze", root.to_str().unwrap(), "--json"]);
    std::fs::set_permissions(&locked, permissions).unwrap();
    assert!(
        inaccessible,
        "this eval requires an unprivileged user to prove partial measurement"
    );
    let document = json(&partial);
    assert_eq!(
        findings(&document),
        vec![
            (root.join("folder"), visible),
            (root.join("direct"), direct),
            (root.join("alias"), alias)
        ],
        "PV eval/analyze-partial"
    );
    assert!(!partial.status.success(), "PV eval/analyze-partial");
    assert!(
        !document["errors"].as_array().unwrap().is_empty(),
        "PV eval/analyze-partial"
    );
    assert!(
        document["findings"][0]["note"]
            .as_str()
            .unwrap()
            .contains("lower bound")
    );
    unchanged(&before, &sandbox);
}

#[test]
fn eval_status_uses_resident_memory_and_names_unavailable_metrics() {
    let sandbox = Sandbox::in_target("report-status");
    sandbox.script("sysctl", "case \"$*\" in *hw.memsize*) printf '1048576\\n';; *hw.logicalcpu*) printf '4\\n';; *vm.loadavg*) printf '{ 1.25 0.75 0.5 }\\n';; *kern.boottime*) printf '{ sec = 1700000000, usec = 0 }\\n';; *) exit 1;; esac");
    sandbox.script("vm_stat", "printf 'Mach Virtual Memory Statistics: (page size of 4096 bytes)\\nPages free: 10.\\nPages speculative: 2.\\nPages active: 20.\\nPages inactive: 80.\\nPages wired down: 5.\\nPages occupied by compressor: 3.\\n'");
    sandbox.script("df", "printf 'Filesystem 1024-blocks Used Available Capacity Mounted on\\n/dev/eval 1000 250 750 25%% /\\n'");
    sandbox.script("pmset", "case \"$*\" in *batt*) printf \"Now drawing from 'AC Power'\\n -InternalBattery-0 85%%; charging;\\n\";; *therm*) printf 'CPU_Speed_Limit = 100\\n';; *) exit 1;; esac");
    sandbox.script("netstat", "printf 'Name Mtu Network Address Ipkts Ierrs Ibytes Opkts Oerrs Obytes Coll\\nen0 1500 <Link#1> aa:bb 1 0 1234 2 0 5678 0\\n'");
    sandbox.script(
        "ps",
        "printf 'PID %%CPU RSS COMM\\n321 12.5 128 FixtureWorker\\n'",
    );
    let before = Tree::snapshot(sandbox.path());
    let output = run(&sandbox, &["status", "--json"]);
    let document = json(&output);
    assert_eq!(
        document["memory"]["used_bytes"], 114688,
        "PV eval/status-memory"
    );
    assert_eq!(document["memory"]["inactive_bytes"], 327680);
    assert_eq!(document["memory"]["free_bytes"], 49152);
    assert_eq!(document["disk"]["available_bytes"], 768000);
    assert_eq!(
        document["load_average"],
        serde_json::json!([1.25, 0.75, 0.5])
    );
    assert_eq!(document["network"]["received_bytes"], 1234);
    assert_eq!(document["network"]["sent_bytes"], 5678);
    assert_eq!(document["top_processes"][0]["resident_bytes"], 131072);
    assert_eq!(document["battery"]["percent"], 85);
    successful(&output);
    unchanged(&before, &sandbox);
    sandbox.script("vm_stat", "printf 'fixture unavailable\\n' >&2; exit 7");
    let before = Tree::snapshot(sandbox.path());
    let unavailable = run(&sandbox, &["status", "--json"]);
    let document = json(&unavailable);
    assert!(
        document["memory"].is_null() && !unavailable.status.success(),
        "PV eval/status-unavailable"
    );
    assert!(
        document["unavailable"]
            .as_array()
            .unwrap()
            .iter()
            .any(|reason| reason.as_str().unwrap().contains("fixture unavailable")),
        "PV eval/status-unavailable"
    );
    assert!(
        document["health"]["missing_inputs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|input| input == "memory")
    );
    assert_eq!(document["network"]["received_bytes"], 1234);
    unchanged(&before, &sandbox);
}

#[test]
fn eval_status_data_failure_never_uses_sealed_root() {
    assert!(std::fs::metadata("/System/Volumes/Data").is_ok());
    let sandbox = Sandbox::in_target("report-status-data");
    sandbox.script("sysctl", "case \"$*\" in *hw.memsize*) printf '1048576\\n';; *hw.logicalcpu*) printf '4\\n';; *vm.loadavg*) printf '{ 0 0 0 }\\n';; *kern.boottime*) printf '{ sec = 1700000000, usec = 0 }\\n';; *) exit 1;; esac");
    sandbox.script("vm_stat", "printf 'Mach Virtual Memory Statistics: (page size of 4096 bytes)\\nPages free: 10.\\nPages speculative: 2.\\nPages active: 20.\\nPages inactive: 80.\\nPages wired down: 5.\\nPages occupied by compressor: 3.\\n'");
    sandbox.script("pmset", "case \"$*\" in *batt*) printf \"Now drawing from 'AC Power'\\n\";; *therm*) printf 'CPU_Speed_Limit = 100\\n';; *) exit 1;; esac");
    sandbox.script("netstat", "printf 'Name Mtu Network Address Ipkts Ierrs Ibytes Opkts Oerrs Obytes Coll\\nen0 1500 <Link#1> aa:bb 1 0 1234 2 0 5678 0\\n'");
    sandbox.script(
        "ps",
        "printf 'PID %%CPU RSS COMM\\n321 0.0 128 FixtureWorker\\n'",
    );
    let root = "printf 'Filesystem 1024-blocks Used Available Capacity Mounted on\\n/dev/root 1000 100 900 10%% /\\n'";
    sandbox.script("df", &format!("if [ \"$2\" = /System/Volumes/Data ]; then printf 'Filesystem 1024-blocks Used Available Capacity Mounted on\\n/dev/data 1000 950 50 95%% /System/Volumes/Data\\n'; else {root}; fi"));
    let before = Tree::snapshot(sandbox.path());
    let control = run(&sandbox, &["status", "--json"]);
    successful(&control);
    assert_eq!(json(&control)["disk"]["used_bytes"], 950 * 1024);
    unchanged(&before, &sandbox);
    for (body, reason) in [
        (
            "printf 'synthetic Data-volume permission denied\\n' >&2; exit 1",
            "synthetic Data-volume permission denied",
        ),
        (
            "printf 'Filesystem\\n/dev/data malformed row\\n'",
            "unexpected df row",
        ),
    ] {
        sandbox.script(
            "df",
            &format!("if [ \"$2\" = /System/Volumes/Data ]; then {body}; else {root}; fi"),
        );
        let before = Tree::snapshot(sandbox.path());
        let output = run(&sandbox, &["status", "--json"]);
        let document = json(&output);
        assert!(
            document["disk"].is_null() && !output.status.success(),
            "PV eval/status-data-failure"
        );
        assert!(
            document["unavailable"]
                .as_array()
                .unwrap()
                .iter()
                .any(|value| value.as_str().unwrap().contains(reason)),
            "PV eval/status-data-failure"
        );
        assert!(
            document["health"]["missing_inputs"]
                .as_array()
                .unwrap()
                .iter()
                .any(|value| value == "disk"),
            "PV eval/status-data-failure"
        );
        unchanged(&before, &sandbox);
    }
}

/// `disk` reports the home volume's free space; with `--warn-below` it speaks
/// only below the threshold, and either answer exits 0. A malformed size is a
/// usage error; mutation flags are refused.
#[test]
fn eval_disk_reports_free_space_and_warns_only_below_the_threshold() {
    let sandbox = Sandbox::in_target("report-disk");
    let before = Tree::snapshot(sandbox.path());

    let plain = run(&sandbox, &["disk"]);
    successful(&plain);
    let text = String::from_utf8(plain.stdout).unwrap();
    assert!(
        text.starts_with("home volume: ") && text.contains(" free of ") && text.contains("% free)"),
        "{text}"
    );

    let quiet = run(&sandbox, &["disk", "--warn-below", "1"]);
    successful(&quiet);
    assert!(quiet.stdout.is_empty(), "{quiet:?}");
    assert!(quiet.stderr.is_empty(), "{quiet:?}");

    let low = run(&sandbox, &["disk", "--warn-below", "1000TiB"]);
    successful(&low);
    let text = String::from_utf8(low.stdout).unwrap();
    assert!(
        text.starts_with("warning: only ")
            && text.ends_with(" free on the home volume (below 1000TiB)\n"),
        "{text}"
    );

    let document = run(&sandbox, &["disk", "--warn-below", "1000TiB", "--json"]);
    successful(&document);
    let value = json(&document);
    assert_eq!(value["operation"], "disk");
    assert_eq!(value["warn_below_bytes"], 1000_u64 << 40);
    assert_eq!(value["below"], true);
    assert_eq!(value["errors"], serde_json::json!([]));
    let available = value["available_bytes"].as_u64().unwrap();
    assert!(
        available <= value["total_bytes"].as_u64().unwrap(),
        "{value}"
    );
    let unbounded = json(&run(&sandbox, &["disk", "--json"]));
    assert!(unbounded["warn_below_bytes"].is_null(), "{unbounded}");
    assert_eq!(unbounded["below"], false, "{unbounded}");

    for size in ["12XB", "", "-5G", "nan", "1e3", "99999999999999999999TiB"] {
        let refused = run(&sandbox, &["disk", "--warn-below", size]);
        assert_eq!(refused.status.code(), Some(2), "{size:?}: {refused:?}");
        assert!(refused.stdout.is_empty(), "{size:?}: {refused:?}");
        let message = String::from_utf8(refused.stderr).unwrap();
        assert!(
            message.contains("--warn-below <SIZE>"),
            "{size:?}: {message}"
        );
    }
    let refused = run(&sandbox, &["disk", "--warn-below", "12XB", "--json"]);
    assert_eq!(refused.status.code(), Some(2));
    assert_eq!(json(&refused)["operation"], "disk");

    let refused = run(&sandbox, &["disk", "--apply"]);
    assert_eq!(refused.status.code(), Some(2), "{refused:?}");
    assert!(
        String::from_utf8(refused.stderr)
            .unwrap()
            .contains("disk does not accept flag(s): --apply")
    );
    unchanged(&before, &sandbox);

    // A home folder that does not exist has no volume to read: an error with
    // a nonzero status, unlike a low reading, and one JSON document under --json.
    // (The home is refused while resolving it, before `statvfs`; the
    // `statvfs` failure itself is the unit test in src/volume.rs.)
    let missing = sandbox.path().join("missing-home");
    let unreadable = |extra: &[&str]| {
        support::devtrim(&sandbox)
            .arg("disk")
            .args(extra)
            .env("HOME", &missing)
            .output()
            .unwrap()
    };
    let human = unreadable(&[]);
    assert_eq!(human.status.code(), Some(1), "{human:?}");
    let message = String::from_utf8(human.stderr).unwrap();
    assert!(message.contains("missing-home"), "{message}");
    let document = unreadable(&["--json"]);
    assert_eq!(document.status.code(), Some(1), "{document:?}");
    let value = json(&document);
    assert_eq!(value["operation"], "disk");
    assert!(
        value["errors"][0]
            .as_str()
            .unwrap()
            .contains("missing-home"),
        "{value}"
    );
    assert!(!missing.exists());
}

#[test]
fn eval_generated_docs_expose_commands_and_refuse_json() {
    let sandbox = Sandbox::in_target("report-generated");
    write(
        &sandbox.path().join(".config/devtrim.toml"),
        "malformed = [\n",
    );
    let config_refusal = run(&sandbox, &["clean", "caches", "--json"]);
    assert!(
        !config_refusal.status.success(),
        "the malformed configuration control must fail"
    );
    let before = Tree::snapshot(sandbox.path());
    for args in [
        vec!["completions", "bash"],
        vec!["completions", "fish"],
        vec!["manpage"],
    ] {
        let output = run(&sandbox, &args);
        successful(&output);
        let text = String::from_utf8(output.stdout)
            .unwrap()
            .replace("\\-", "-");
        for command in [
            "analyze",
            "trash-empty",
            "history",
            "uninstall",
            "optimize",
            "disk",
        ] {
            assert!(
                text.contains(command),
                "PV eval/generated-commands: {args:?} lacks {command}"
            );
        }
        assert!(text.contains("devtrim"));
        let mut json_args = args.clone();
        json_args.push("--json");
        let refused = run(&sandbox, &json_args);
        assert!(!refused.status.success());
        assert!(!json(&refused)["errors"].as_array().unwrap().is_empty());
    }
    unchanged(&before, &sandbox);
}

#[test]
fn eval_scan_human_summarizes_large_categories_and_all_lists_every_target() {
    let sandbox = Sandbox::in_target("report-scan");
    let root = sandbox.path().join("work");
    std::fs::create_dir_all(&root).unwrap();
    for index in 0..10 {
        let path = sandbox
            .path()
            .join(format!("Downloads/eval-installer-{index}.dmg"));
        write(&path, &"x".repeat((index + 1) * 17 * 1024));
        std::fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(90 * 86400))
            .unwrap();
    }
    let before = Tree::snapshot(sandbox.path());
    let summarized = run(&sandbox, &["scan", "--root", root.to_str().unwrap()]);
    successful(&summarized);
    let summarized = String::from_utf8(summarized.stdout).unwrap();
    let review = summarized
        .lines()
        .find(|line| line.contains("Review first:"))
        .unwrap_or_else(|| panic!("missing review command: {summarized}"));
    assert!(review.contains("devtrim clean installers"), "{review}");
    assert!(!review.contains("--apply"), "{review}");
    assert!(summarized.contains("devtrim clean installers --apply"));
    let same_folders = format!(
        "devtrim purge --root '{}'.",
        root.canonicalize().unwrap().display()
    );
    assert!(
        summarized.contains(&same_folders),
        "PV commands/same-roots: {summarized}"
    );
    for index in 0..10 {
        assert_eq!(
            summarized.contains(&format!("eval-installer-{index}.dmg")),
            index >= 5,
            "PV eval/scan-summary"
        );
    }
    let all = run(
        &sandbox,
        &["scan", "--root", root.to_str().unwrap(), "--all"],
    );
    successful(&all);
    let all = String::from_utf8(all.stdout).unwrap();
    for index in 0..10 {
        assert!(
            all.contains(&format!("eval-installer-{index}.dmg")),
            "PV eval/scan-all"
        );
    }
    unchanged(&before, &sandbox);
}

/// A category whose scan failed keeps its row in the human table, marked as
/// failed with the command that retries it, instead of vanishing.
#[test]
fn eval_scan_table_keeps_a_failed_category_visible() {
    let sandbox = Sandbox::in_target("report-scan-failed");
    let root = sandbox.path().join("dev");
    std::fs::create_dir_all(&root).unwrap();
    let output = support::run_blind(&sandbox, &["scan", "--root", root.to_str().unwrap()]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(!output.status.success(), "{stdout}");
    assert!(!stdout.contains("Review first:"), "{stdout}");
    for category in ["node-modules", "artifacts"] {
        let row = stdout
            .lines()
            .find(|line| line.trim_start().starts_with(category))
            .unwrap_or_else(|| panic!("no {category} row: {stdout}"));
        assert!(row.contains("failed"), "{row}");
        assert!(row.contains(&format!("devtrim clean {category}")), "{row}");
    }
}

/// A protected folder inside an app's container lowers that one size to a
/// disclosed lower bound; every path is still reported.
#[test]
fn eval_uninstall_reports_every_path_past_an_unreadable_folder() {
    let sandbox = Sandbox::in_target("report-uninstall-unreadable");
    let app = sandbox.path().join("Applications/EvalLockedWidget.app");
    write(&app.join("Contents/Info.plist"), "plist");
    sandbox.script("plutil", "printf 'com.devtrim.evallocked\\n'");
    sandbox.script("ps", "exit 0");
    let container = sandbox
        .path()
        .join("Library/Containers/com.devtrim.evallocked");
    write(&container.join("Data/readable"), "readable");
    write(&container.join("locked/secret"), "secret");
    let lock = |mode| {
        std::fs::set_permissions(
            container.join("locked"),
            std::fs::Permissions::from_mode(mode),
        )
        .unwrap()
    };
    lock(0o000);
    let output = run(&sandbox, &["uninstall", app.to_str().unwrap(), "--json"]);
    lock(0o755);
    let document = json(&output);
    let row = document["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|finding| finding["path"].as_str() == Some(container.to_str().unwrap()))
        .unwrap_or_else(|| panic!("container not reported: {document}"));
    assert!(
        row["note"].as_str().unwrap().contains("lower bound"),
        "{document}"
    );
    assert!(
        document["findings"].as_array().unwrap().len() >= 2,
        "{document}"
    );
    // A partial read is a partial operation (SECURITY.md layer 9).
    assert!(
        !output.status.success(),
        "eval/uninstall-partial: a partial read exited 0: {document}"
    );
    assert!(
        document["errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|error| error
                .as_str()
                .unwrap()
                .contains(container.to_str().unwrap())),
        "eval/uninstall-partial: the error must name the folder: {document}"
    );
}

/// One iCloud Drive file whose metadata cannot be read is named as an error;
/// the large file beside it is still listed. A folder with read but no search
/// permission lists its names while every lookup inside it fails.
#[test]
fn eval_icloud_lists_what_it_can_read_past_an_unreadable_file() {
    let sandbox = Sandbox::in_target("report-icloud-unstat");
    let root = sandbox
        .path()
        .join("Library/Mobile Documents/com~apple~CloudDocs");
    let large = root.join("large.dat");
    write(&large, "x");
    std::fs::File::options()
        .write(true)
        .open(&large)
        .unwrap()
        .set_len(100 * 1024 * 1024)
        .unwrap();
    let hidden = root.join("nosearch/hidden.dat");
    write(&hidden, "hidden");
    let lock = |mode| {
        std::fs::set_permissions(root.join("nosearch"), std::fs::Permissions::from_mode(mode))
            .unwrap()
    };
    lock(0o600);
    let names_listed = std::fs::read_dir(root.join("nosearch")).is_ok();
    let stat_refused = std::fs::symlink_metadata(&hidden).is_err();
    let output = run(&sandbox, &["icloud", "--json"]);
    lock(0o755);
    assert!(
        names_listed && stat_refused,
        "this eval needs a folder whose names list but whose entries cannot be inspected"
    );
    let document = json(&output);
    assert!(
        document["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|finding| finding["path"].as_str() == Some(large.to_str().unwrap())),
        "eval/icloud-unstat: one unreadable file hid the rest: {document}"
    );
    assert!(!output.status.success(), "{document}");
    assert!(
        document["errors"]
            .as_array()
            .unwrap()
            .iter()
            .any(|error| error.as_str().unwrap().contains("hidden.dat")),
        "{document}"
    );
}

/// One unreadable folder in iCloud Drive is named as an error while the
/// files that could be read are still listed.
#[test]
fn eval_icloud_lists_what_it_can_read_past_an_unreadable_folder() {
    let sandbox = Sandbox::in_target("report-icloud-unreadable");
    let root = sandbox
        .path()
        .join("Library/Mobile Documents/com~apple~CloudDocs");
    let large = root.join("large.dat");
    write(&large, "x");
    std::fs::File::options()
        .write(true)
        .open(&large)
        .unwrap()
        .set_len(100 * 1024 * 1024)
        .unwrap();
    write(&root.join("locked/hidden.dat"), "hidden");
    let lock = |mode| {
        std::fs::set_permissions(root.join("locked"), std::fs::Permissions::from_mode(mode))
            .unwrap()
    };
    lock(0o000);
    let output = run(&sandbox, &["icloud", "--json"]);
    lock(0o755);
    let document = json(&output);
    assert!(!output.status.success(), "{document}");
    assert!(
        document["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|finding| finding["path"].as_str() == Some(large.to_str().unwrap())),
        "{document}"
    );
    assert!(
        document["errors"].to_string().contains("locked"),
        "{document}"
    );
}

/// Rotation belongs to an apply: a read-only command never renames the
/// journal, so `trash-empty --only-devtrim` cannot rotate away the oldest
/// ownership evidence it is about to read. The apply is the positive control
/// proving this fixture is oversized enough to rotate.
#[test]
fn eval_only_an_apply_rotates_the_journal() {
    let sandbox = Sandbox::in_target("report-rotation-on-apply");
    write(&sandbox.journal(), "audit evidence\n");
    std::fs::OpenOptions::new()
        .write(true)
        .open(sandbox.journal())
        .unwrap()
        .set_len(10 * 1024 * 1024 + 1)
        .unwrap();
    std::fs::create_dir_all(sandbox.path().join("Downloads")).unwrap();
    let before = Tree::snapshot(sandbox.path());
    for args in [
        vec!["clean", "installers"],
        vec!["clean", "installers", "--json"],
        vec!["trash-empty", "--only-devtrim", "--json"],
        vec!["history", "--json"],
        vec!["largest", "--root", "Downloads", "--json"],
    ] {
        let output = run(&sandbox, &args);
        assert!(
            !String::from_utf8_lossy(&output.stderr).contains("rotation"),
            "{args:?}: {output:?}"
        );
        before
            .diff(&Tree::snapshot(sandbox.path()), &Allowed::default())
            .unwrap_or_else(|error| panic!("{args:?} rotated the journal: {error}"));
    }
    let apply = run(
        &sandbox,
        &["clean", "installers", "--apply", "-y", "--json"],
    );
    successful(&apply);
    assert!(
        sandbox.journal().with_extension("jsonl.1").exists(),
        "an apply must rotate the oversized journal: {apply:?}"
    );
}
