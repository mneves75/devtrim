//! End-to-end evals for the 0.21 `morajabi/poo`-inspired capabilities:
//! `free`, `growth`, `snapshots`, `suggest`, `mcp`, `skill`, `--expect-digest`,
//! and read-only Claude Code native version reporting.

use crate::support::{Sandbox, json, run, write};
use std::io::Write;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_devtrim")
}

#[test]
fn free_plans_least_regret_and_enforces_expect_digest() {
    let sandbox = Sandbox::in_target("poo-free-plan");
    let cache = sandbox.path().join(".claude/cache");
    write(&cache.join("changelog.md"), &"x".repeat(8192));

    let preview = run(&sandbox, &["free", "4KiB", "--json"]);
    assert!(
        preview.status.code() == Some(0) || preview.status.code() == Some(1),
        "stderr: {}",
        String::from_utf8_lossy(&preview.stderr)
    );
    let document = json(&preview);
    assert_eq!(document["operation"], "free");
    assert_eq!(document["applied"], false);
    assert!(cache.exists(), "preview must never delete");

    // Passing a mismatched --expect-digest must fail closed and leave cache intact
    // even when `--yolo --shred` would otherwise approve the plan.
    let refused = run(
        &sandbox,
        &[
            "free",
            "4KiB",
            "--apply",
            "--yolo",
            "--shred",
            "--expect-digest",
            "0000000000000000000000000000000000000000000000000000000000000000",
            "--json",
        ],
    );
    assert_eq!(
        refused.status.code(),
        Some(1),
        "PV cli/expect-digest-drift: mismatched digest must refuse apply"
    );
    let refused_doc = json(&refused);
    assert!(
        refused_doc["errors"].as_array().is_some_and(|errors| {
            errors.iter().any(|error| {
                error
                    .as_str()
                    .is_some_and(|text| text.contains("plan drifted"))
            })
        }),
        "PV cli/expect-digest-drift: expected plan-drift refusal, got {refused_doc}"
    );
    assert!(
        cache.exists(),
        "PV cli/expect-digest-drift: cache must survive drifted digest"
    );

    // Report-only commands reject --expect-digest with exit 2.
    let bad_flag = run(
        &sandbox,
        &[
            "scan",
            "--expect-digest",
            "0000000000000000000000000000000000000000000000000000000000000000",
        ],
    );
    assert_eq!(bad_flag.status.code(), Some(2));
}

#[test]
fn growth_snapshots_suggest_and_skill_honor_read_only_contracts() {
    let sandbox = Sandbox::in_target("poo-readonly-reports");
    write(
        &sandbox.path().join("dev/mystery/blob.bin"),
        &"a".repeat(16_384),
    );

    // Read-only commands reject --apply with exit 2.
    for command in [
        vec!["growth", "--apply"],
        vec!["snapshots", "--apply"],
        vec!["suggest", "--apply"],
        vec!["mcp", "--apply"],
        vec!["skill", "--apply"],
    ] {
        let output = run(&sandbox, &command);
        assert_eq!(
            output.status.code(),
            Some(2),
            "command {command:?} must reject --apply"
        );
    }

    // `devtrim skill` prints SKILL.md and rejects --json.
    let skill_out = run(&sandbox, &["skill"]);
    assert_eq!(skill_out.status.code(), Some(0));
    let skill_text = String::from_utf8_lossy(&skill_out.stdout);
    assert!(skill_text.contains("name: devtrim"));
    assert_eq!(run(&sandbox, &["skill", "--json"]).status.code(), Some(2));

    // `devtrim growth --json` returns one valid JSON document (read-only).
    let growth_ro = run(&sandbox, &["growth", "--json"]);
    let growth_doc = json(&growth_ro);
    assert_eq!(growth_doc["operation"], "growth");
    assert_eq!(growth_doc["recorded"], false);

    // Recording reuses the staging file a failed attempt left, so failures never
    // pile up in the state folder. A file others can open would hand them the
    // samples it becomes, and one the owner cannot read would lose them, so both
    // are refused as they stand.
    let state = sandbox.path().join(".local/state/devtrim");
    let staging = state.join(".snapshots.tmp");
    write(&staging, &"cut short".repeat(1024));
    let chmod = |path: &Path, access: &[&str]| {
        let mut command = Command::new("/bin/chmod");
        assert!(command.args(access).arg(path).status().unwrap().success());
    };
    let everyone = "group:everyone allow read";
    for (open, close) in [
        (&["640"][..], &["600"][..]),
        (&["604"], &["600"]),
        (&["200"], &["600"]),
        (&["+a", everyone], &["-N"]),
    ] {
        chmod(&staging, open);
        let refused = run(&sandbox, &["growth", "--record", "--json"]);
        assert_eq!(
            refused.status.code(),
            Some(1),
            "PV growth/staging-permissions: {open:?}"
        );
        let refused = json(&refused);
        assert_eq!(refused["recorded"], false, "{open:?}: {refused}");
        assert!(refused["errors"].to_string().contains(".snapshots.tmp"));
        assert_eq!(std::fs::metadata(&staging).unwrap().len(), 9 * 1024);
        chmod(&staging, close);
    }
    let recorded = json(&run(&sandbox, &["growth", "--record", "--json"]));
    assert_eq!(recorded["recorded"], true, "{recorded}");
    let mut kept: Vec<_> = std::fs::read_dir(&state)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.contains("snapshots"))
        .collect();
    kept.sort();
    assert_eq!(
        kept,
        ["snapshots.jsonl", "snapshots.lock"],
        "PV growth/staging-reuse: a failed attempt leaked a file"
    );
    // A rule the folder hands down can deny the owner the read, which is neither a mode
    // nor a grant. Publishing that file would end the history at the next run.
    chmod(
        &state,
        &["+a", "group:everyone deny read,file_inherit,only_inherit"],
    );
    let refused = run(&sandbox, &["growth", "--record", "--json"]);
    chmod(&state, &["-N"]);
    let code = refused.status.code();
    let refused = json(&refused);
    assert_eq!(refused["recorded"], false, "PV growth/read-back: {refused}");
    assert_eq!(code, Some(1), "{refused}");
    let errors = refused["errors"].to_string();
    assert!(errors.contains(".snapshots.tmp back"), "{refused}");
    let samples = std::fs::read_to_string(state.join("snapshots.jsonl")).unwrap();
    assert_eq!(samples.lines().count(), 1, "{samples}");

    // The public largest list stops at 100. A full page of bigger protected
    // trees must not hide an eligible result from the suggest command.
    write(
        &sandbox.path().join(".config/devtrim.toml"),
        "protect = [\"~/dev/protected\"]\n",
    );
    let contents = "b".repeat(65_536);
    for i in 0..101 {
        write(
            &sandbox.path().join(format!("dev/protected/{i}/blob")),
            &contents,
        );
    }
    let suggest_out = run(
        &sandbox,
        &["suggest", "--root", "~/dev", "--top", "1", "--json"],
    );
    let suggest_doc = json(&suggest_out);
    assert!(suggest_out.status.success(), "{suggest_doc}");
    assert_eq!(suggest_doc["operation"], "suggest");
    let findings = suggest_doc["findings"].as_array().unwrap();
    assert_eq!(
        findings.len(),
        1,
        "PV suggest/eligible-results: {suggest_doc}"
    );
    assert_eq!(
        findings[0]["path"],
        sandbox
            .path()
            .join("dev/mystery")
            .canonicalize()
            .unwrap()
            .to_str()
            .unwrap()
    );
    assert_eq!(findings[0]["action"]["type"], "info");
}

/// Claude Code keeps each version as its program or, as seen since 2.1.352, as a
/// link to its program inside an app bundle. Either way the older ones are listed
/// by what takes the space, and never offered for deletion.
#[test]
fn claude_native_versions_are_reported_read_only_never_deleted() {
    for bundled in [false, true] {
        let sandbox = Sandbox::in_target("poo-claude-versions");
        let versions = sandbox.path().join(".local/share/claude/versions");
        std::fs::create_dir_all(&versions).unwrap();
        let bundle = |version| format!("bundles/{version}@ab4ef419b2ae.fae5bba6");
        for version in ["2.1.334", "2.1.335", "2.1.336", "2.1.337", "2.2.0"] {
            let mut program = versions.join(version);
            if bundled {
                let inside = Path::new(&bundle(version)).join("claude.app/Contents/MacOS/claude");
                symlink(&inside, &program).unwrap();
                program = versions.join(inside);
            }
            write(&program, &"b".repeat(4096));
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
            if bundled {
                let app = versions.join(bundle(version)).join("claude.app");
                write(&app.join("Contents/Resources/icon"), &"i".repeat(4096));
            }
        }
        // The updater removes an old bundle and leaves the link to it behind.
        // A link to itself or to another version's bundle is no version either.
        symlink(bundle("2.1.330"), versions.join("2.1.330")).unwrap();
        symlink("2.1.331", versions.join("2.1.331")).unwrap();
        // Nor is a link deeper into one of its own.
        let inside = "claude.app/Contents/MacOS/claude";
        let another = Path::new(&bundle("2.1.334")).join(inside);
        symlink(another, versions.join("2.1.332")).unwrap();
        let deeper = Path::new(&bundle("2.1.333")).join("extra").join(inside);
        write(&versions.join(&deeper), "program");
        let executable = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(versions.join(&deeper), executable).unwrap();
        symlink(deeper, versions.join("2.1.333")).unwrap();
        let link = sandbox.path().join(".local/bin/claude");
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        symlink(versions.join("2.1.337"), &link).unwrap();

        // 2.1.337 is in use, 2.1.336 is there to go back to, and 2.2.0 is newer.
        let expected = ["2.1.334", "2.1.335"].map(|version| {
            let kept_in = bundled.then(|| bundle(version));
            versions.join(kept_in.unwrap_or(version.to_owned()))
        });
        for arguments in [
            ["clean", "agents", "--json"].as_slice(),
            &["clean", "agents", "--shred", "--json"],
        ] {
            let preview = run(&sandbox, arguments);
            let document = json(&preview);
            let findings = document["findings"].as_array().unwrap();
            let listed = findings
                .iter()
                .map(|finding| PathBuf::from(finding["path"].as_str().unwrap_or_default()));
            assert_eq!(
                listed.collect::<Vec<_>>(),
                expected,
                "PV agents/claude-bundles: {document}"
            );
            for finding in findings {
                assert_eq!(finding["action"]["type"], "info", "{document}");
                let size = if bundled { 2 * 4096 } else { 4096 };
                assert_eq!(finding["size_bytes"], size, "{document}");
            }
            assert!(preview.status.success(), "{document}");
        }

        // Without the link nobody can tell which version is in use.
        std::fs::remove_file(&link).unwrap();
        let refused = run(&sandbox, &["clean", "agents", "--json"]);
        assert_eq!(refused.status.code(), Some(1));
    }
}

#[test]
fn mcp_stdio_binary_handles_handshake_plan_and_refuses_unapproved_apply() {
    let sandbox = Sandbox::in_target("poo-mcp-stdio");
    let cache = sandbox.path().join(".claude/cache");
    write(&cache.join("changelog.md"), &"z".repeat(4096));
    // Block journal.jsonl with a directory so even a planted mutant that
    // disables read-only mode fails closed before ever reaching real Trash.
    let state_dir = sandbox.path().join(".local/state");
    std::fs::create_dir_all(state_dir.join("devtrim/journal.jsonl")).unwrap();

    // First run: discover the exact fresh plan_digest via `plan`.
    let mut plan_child = Command::new(bin())
        .arg("mcp")
        .env("HOME", sandbox.path())
        .env("XDG_STATE_HOME", &state_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = plan_child.stdin.as_mut().unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"2024-11-05"}}}}"#
        )
        .unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","method":"notifications/initialized"}}"#
        )
        .unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{{}}}}"#
        )
        .unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{"name":"plan","arguments":{{"operation":"agents"}}}}}}"#
        )
        .unwrap();
        // Malformed envelope (missing jsonrpc 2.0) must be rejected with JSON-RPC error.
        writeln!(
            stdin,
            r#"{{"id":4,"method":"tools/call","params":{{"name":"disk","arguments":{{}}}}}}"#
        )
        .unwrap();
    }
    let output = plan_child.wait_with_output().unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "mcp stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let replies: Vec<serde_json::Value> = stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(replies.len(), 4, "expected 4 JSON-RPC replies: {stdout}");
    assert_eq!(replies[0]["result"]["serverInfo"]["name"], "devtrim");
    assert_eq!(replies[1]["result"]["tools"].as_array().unwrap().len(), 12);
    assert_eq!(replies[2]["result"]["isError"], false);
    let digest = replies[2]["result"]["structuredContent"]["plan_digest"]
        .as_str()
        .expect("plan must return 64-hex plan_digest");
    assert_eq!(digest.len(), 64);
    assert_eq!(replies[3]["error"]["code"], -32600);

    // Second run: default `devtrim mcp` (without `--allow-apply`) must refuse
    // live apply even when the caller supplies `approved_by_user: true` AND the
    // exact matching `plan_digest` (PV mcp/read-only-default).
    let mut apply_child = Command::new(bin())
        .arg("mcp")
        .env("HOME", sandbox.path())
        .env("XDG_STATE_HOME", &state_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let stdin = apply_child.stdin.as_mut().unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{{"name":"apply","arguments":{{"operation":"agents","dry_run":false,"approved_by_user":true,"plan_digest":"{digest}"}}}}}}"#
        )
        .unwrap();
    }
    let apply_out = apply_child.wait_with_output().unwrap();
    assert_eq!(apply_out.status.code(), Some(0));
    let apply_reply: serde_json::Value =
        serde_json::from_str(String::from_utf8(apply_out.stdout).unwrap().trim()).unwrap();
    assert_eq!(
        apply_reply["result"]["isError"], true,
        "PV mcp/read-only-default: default read-only MCP must refuse live apply"
    );
    let err_text = apply_reply["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_default();
    assert!(
        err_text.contains("read-only"),
        "PV mcp/read-only-default: expected read-only refusal, got: {err_text}"
    );
    assert!(cache.exists(), "read-only MCP apply must never touch disk");
}
