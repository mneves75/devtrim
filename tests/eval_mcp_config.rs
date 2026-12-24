//! Checks an independent reviewer wrote from the 0.21.1 claims alone:
//! D-21 (MCP `apply` runs only Trash-only plans, `free_plan` reports the same
//! rule, a missing or stale digest gets no fresh one) and D-20 (a config is
//! refused when another account may write it; a deny-only ACL grants nothing).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "test assertions fail by panicking"
)]

mod support;

use serde_json::Value;
use std::os::unix::fs::PermissionsExt;
use support::{ModeGuard, Sandbox, json, run, write};

const GONE: &str = "11111111-1111-1111-1111-111111111111";

fn mcp_call(sandbox: &Sandbox, tool: &str, arguments: Value) -> Value {
    mcp_call_on(&["mcp", "--allow-apply"], sandbox, tool, arguments)
}

fn mcp_call_on(server: &[&str], sandbox: &Sandbox, tool: &str, arguments: Value) -> Value {
    use std::io::Write as _;
    let mut server = support::devtrim(sandbox)
        .args(server)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let call = serde_json::json!({
        "jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": { "name": tool, "arguments": arguments }
    });
    writeln!(server.stdin.take().unwrap(), "{call}").unwrap();
    let output = server.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    serde_json::from_str::<Value>(stdout.trim()).unwrap()["result"].take()
}

#[test]
fn explain_path_reports_the_keep_marker_of_the_nearest_checkout() {
    let sandbox = Sandbox::in_target("mcp-project-keep");
    let repo = sandbox.path().canonicalize().unwrap().join("dev/project");
    let nested = repo.join("nested");
    let marker = repo.join("DISK_SPACE_KEEP");
    write(&repo.join(".git"), "gitdir: missing");
    write(&marker, "");
    write(&nested.join(".git"), "gitdir: missing");
    for (subject, expected) in [(&repo, serde_json::json!(marker)), (&nested, Value::Null)] {
        let reply = mcp_call_on(
            &["mcp"],
            &sandbox,
            "explain_path",
            serde_json::json!({"path": subject}),
        );
        let result = &reply["structuredContent"];
        assert_eq!(result["operation"], "explain", "{reply}");
        assert_eq!(result["protected"]["project_keep"], expected, "{reply}");
    }
    let _sealed = ModeGuard::unreadable(nested.clone());
    let reply = mcp_call_on(
        &["mcp"],
        &sandbox,
        "explain_path",
        serde_json::json!({"path": nested.join("target")}),
    );
    let result = &reply["structuredContent"];
    assert_eq!(result["operation"], "explain", "{reply}");
    assert_eq!(result["protected"]["builtin"], false, "{reply}");
    assert_eq!(
        result["protected"].get("project_keep"),
        Some(&Value::Null),
        "{reply}"
    );
    assert!(result["offers"].is_array(), "{reply}");
    assert!(
        result["errors"].to_string().contains("DISK_SPACE_KEEP"),
        "{reply}"
    );
}

#[test]
fn structured_only_suppresses_only_the_duplicate_success_payload() {
    let sandbox = Sandbox::in_target("mcp-content");
    let plan = serde_json::json!({"operation": "agents"});
    let regular = mcp_call_on(&["mcp"], &sandbox, "plan", plan.clone());
    let payload = &regular["structuredContent"];
    assert_eq!(regular["content"][0]["text"], payload.to_string());
    let flags = &["mcp", "--structured-only"];
    let lean = mcp_call_on(flags, &sandbox, "plan", plan);
    assert_eq!(lean["isError"], false);
    assert_eq!(lean["structuredContent"], *payload);
    assert_eq!(lean["content"], serde_json::json!([]));
    let error = mcp_call_on(flags, &sandbox, "unknown", serde_json::json!({}));
    assert_eq!(error["isError"], true);
    assert!(
        error["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("unknown tool")
    );
}

#[test]
fn list_findings_scans_only_the_selected_category() {
    let sandbox = Sandbox::in_target("mcp-category");
    sandbox.script(
        "npm",
        "echo invoked >> \"$HOME/npm.log\"\nprintf '%s\\n' \"$HOME/.npm\"",
    );
    write(&sandbox.path().join(".claude/cache/changelog.md"), "data");
    let list = |args| mcp_call_on(&["mcp"], &sandbox, "list_findings", args);
    let agents = list(serde_json::json!({"category": "agents", "limit": 1}));
    assert_eq!(
        agents["structuredContent"]["findings"][0]["category"],
        "agents"
    );
    assert!(!sandbox.path().join("npm.log").exists());
    assert_eq!(
        list(serde_json::json!({"category": "unknown"}))["isError"],
        true
    );
    let all = list(serde_json::json!({}));
    assert_eq!(all["isError"], false);
    assert!(sandbox.path().join("npm.log").exists());
}

/// Whichever tool asked, a folder nobody could look into is an error, or the
/// host reads a short list as a complete one.
#[test]
fn every_scan_tool_reports_what_it_could_not_read() {
    let sandbox = Sandbox::in_target("mcp-scan-errors");
    let sealed = sandbox.path().join("dev/sealed");
    std::fs::create_dir_all(&sealed).unwrap();
    let _sealed = ModeGuard::unreadable(sealed);
    for tool in ["list_findings", "scan"] {
        for arguments in [
            serde_json::json!({}),
            serde_json::json!({"category": "node-modules"}),
        ] {
            let reply = mcp_call_on(&["mcp"], &sandbox, tool, arguments.clone());
            assert!(
                reply["structuredContent"]["errors"]
                    .to_string()
                    .contains("dev/sealed"),
                "PV mcp/scan-errors: {tool} {arguments}: {reply}"
            );
        }
    }
}

/// The command a refusal hands over has to scan the folders the refused plan
/// came from, or its digest can never match.
#[test]
fn a_refusal_names_the_command_for_the_same_roots() {
    let sandbox = Sandbox::in_target("mcp-hint-roots");
    let root = sandbox.path().canonicalize().unwrap().join("it's work");
    std::fs::create_dir_all(&root).unwrap();
    let quoted = format!("'{}'", root.to_str().unwrap().replace('\'', r"'\''"));
    let server = ["mcp", "--root", root.to_str().unwrap()];
    for (arguments, command) in [
        (
            serde_json::json!({"operation": "purge"}),
            format!("`devtrim purge --root {quoted} --apply --expect-digest "),
        ),
        (
            serde_json::json!({"operation": "free", "size": "1GiB"}),
            format!("`devtrim free 1GiB --root {quoted} --apply --expect-digest "),
        ),
        (
            serde_json::json!({"operation": "agents"}),
            "`devtrim clean agents --apply --expect-digest ".to_owned(),
        ),
    ] {
        let mut arguments = arguments;
        arguments["dry_run"] = false.into();
        let reply = mcp_call_on(&server, &sandbox, "apply", arguments);
        let refusal = reply["content"][0]["text"].as_str().unwrap();
        assert!(
            refusal.contains(&command),
            "PV commands/same-roots: {command}: {refusal}"
        );
    }
}

/// A home whose only reclaimable item is one unavailable simulator, deleted by
/// a typed `xcrun simctl delete` command (permanent).
fn simulator_home(name: &str) -> Sandbox {
    let sandbox = Sandbox::in_target(name);
    let devices = sandbox
        .path()
        .join("Library/Developer/CoreSimulator/Devices");
    write(&devices.join(GONE).join("data/payload"), &"x".repeat(65536));
    let listing =
        serde_json::json!({ "devices": { "com.apple.CoreSimulator.SimRuntime.iOS-17-0": [{
            "dataPath": "/tmp/device", "dataPathSize": 0, "logPath": "/tmp/log",
            "udid": GONE, "isAvailable": false,
            "deviceTypeIdentifier": "com.apple.CoreSimulator.SimDeviceType.iPhone-16",
            "state": "Shutdown", "name": "iPhone 16", "lastUsedAt": "2026-09-01T10:00:00Z"
        }]}})
        .to_string();
    let body = r#"case "$*" in
  '--version') printf 'xcrun version 70\n' ;;
  'simctl list devices --json') printf '%s\n' 'LISTING' ;;
  'simctl delete '*) printf 'deleted\n' >> "$HOME/simctl-deleted"; /bin/rm -rf "$HOME/Library/Developer/CoreSimulator/Devices/$3" ;;
  *) exit 1 ;;
esac"#
        .replace("LISTING", &listing);
    sandbox.script("xcrun", body.as_str());
    sandbox
}

fn has_hex_digest(text: &str) -> bool {
    text.split(|c: char| !c.is_ascii_hexdigit())
        .any(|word| word.len() == 64)
}

/// D-21: `free_plan` must report the same eligibility `apply` enforces. A free
/// plan whose items include a permanent typed command is not MCP-applicable,
/// and a live `apply` of it must refuse and run nothing.
#[test]
fn review_free_plan_with_a_permanent_command_is_not_mcp_eligible() {
    let sandbox = simulator_home("review-free-plan-command");
    let planned = mcp_call(&sandbox, "free_plan", serde_json::json!({ "size": "1GiB" }));
    let plan = &planned["structuredContent"];
    let has_command = plan["findings"]
        .as_array()
        .unwrap_or_else(|| panic!("no findings: {planned}"))
        .iter()
        .any(|finding| finding["action"]["type"] == "command");
    assert!(
        has_command,
        "fixture must put the simulator delete in the free plan: {planned}"
    );
    assert_eq!(
        plan["eligible_for_mcp_apply"], false,
        "free_plan called a permanent command MCP-applicable: {planned}"
    );

    let reply = mcp_call(
        &sandbox,
        "apply",
        serde_json::json!({
            "operation": "free", "size": "1GiB", "dry_run": false,
            "approved_by_user": true, "plan_digest": plan["plan_digest"],
        }),
    );
    assert_eq!(reply["isError"], true, "{reply}");
    assert!(
        !sandbox.path().join("simctl-deleted").exists(),
        "MCP free apply ran a permanent simulator delete: {reply}"
    );
    let refusal = reply["content"][0]["text"].as_str().unwrap_or_default();
    assert!(
        refusal.contains("only moves items to the Trash")
            && refusal.contains("devtrim free 1GiB --apply --expect-digest"),
        "{refusal}"
    );
}

/// D-21: a refusal for a missing or stale digest hands back no digest the
/// caller could replay without showing the user a plan. The positive control
/// is the dry-run preview, which does carry one.
#[test]
fn review_missing_or_stale_digest_refusal_carries_no_fresh_digest() {
    let sandbox = Sandbox::in_target("review-digest-refusal");
    let preview = mcp_call(
        &sandbox,
        "apply",
        serde_json::json!({ "operation": "agents" }),
    );
    let digest = preview["structuredContent"]["plan_digest"]
        .as_str()
        .unwrap_or_else(|| panic!("{preview}"))
        .to_owned();
    assert!(
        has_hex_digest(&digest),
        "positive control: the preview carries a digest"
    );
    assert_eq!(
        preview["structuredContent"]["eligible_for_mcp_apply"], true,
        "an empty agents plan is Trash-only: {preview}"
    );

    let missing = mcp_call(
        &sandbox,
        "apply",
        serde_json::json!({ "operation": "agents", "dry_run": false, "approved_by_user": true }),
    );
    let text = missing["content"][0]["text"].as_str().unwrap_or_default();
    assert_eq!(missing["isError"], true, "{missing}");
    assert!(text.contains("missing `plan_digest`"), "{text}");
    assert!(
        !has_hex_digest(text),
        "missing-digest refusal leaked a digest: {text}"
    );

    let stale = "0".repeat(63) + "1";
    let drifted = mcp_call(
        &sandbox,
        "apply",
        serde_json::json!({
            "operation": "agents", "dry_run": false, "approved_by_user": true,
            "plan_digest": stale,
        }),
    );
    let text = drifted["content"][0]["text"].as_str().unwrap_or_default();
    assert_eq!(drifted["isError"], true, "{drifted}");
    assert!(text.contains("plan drifted"), "{text}");
    assert!(
        !text.contains(&digest),
        "stale-digest refusal leaked the fresh digest: {text}"
    );
}

/// D-20 near miss: an ACL holding only `deny` entries grants no account
/// anything, so the config still loads; the same file with an `allow` entry
/// is refused.
#[test]
fn review_a_deny_only_acl_config_still_loads() {
    let sandbox = Sandbox::new("review-config-deny-acl");
    let config = sandbox.path().join(".config/devtrim.toml");
    write(&config, "active_days = 14\n");
    std::fs::set_permissions(&config, std::fs::Permissions::from_mode(0o600)).unwrap();
    let chmod = |args: &[&str]| {
        assert!(
            std::process::Command::new("/bin/chmod")
                .args(args)
                .arg(&config)
                .status()
                .unwrap()
                .success()
        );
    };
    chmod(&["+a", "group:everyone deny write,delete"]);
    let output = run(&sandbox, &["clean", "agents", "--json"]);
    assert_eq!(
        output.status.code(),
        Some(0),
        "a deny-only ACL was refused: {}",
        json(&output)
    );
    chmod(&["+a", "group:everyone allow read"]);
    let output = run(&sandbox, &["clean", "agents", "--json"]);
    assert_eq!(output.status.code(), Some(1), "{}", json(&output));
    let document = json(&output);
    assert!(
        document["errors"][0]
            .as_str()
            .unwrap_or_default()
            .contains("ACL grants access"),
        "{document}"
    );
}

/// Every preview answers one question: would a live `apply` of this plan run
/// on this server? A read-only server runs none, so none is eligible there.
#[test]
fn review_no_preview_is_eligible_on_a_read_only_server() {
    let sandbox = Sandbox::in_target("review-read-only-eligibility");
    let arguments = serde_json::json!({ "operation": "agents" });
    let allowed = mcp_call(&sandbox, "plan", arguments.clone());
    assert_eq!(
        allowed["structuredContent"]["eligible_for_mcp_apply"], true,
        "positive control: with --allow-apply the plan is eligible: {allowed}"
    );
    for tool in ["plan", "apply"] {
        let preview = mcp_call_on(&["mcp"], &sandbox, tool, arguments.clone());
        assert_eq!(
            preview["structuredContent"]["eligible_for_mcp_apply"], false,
            "`{tool}` on a read-only server: {preview}"
        );
    }
    let free = mcp_call_on(
        &["mcp"],
        &sandbox,
        "free_plan",
        serde_json::json!({ "size": "1GiB" }),
    );
    assert_eq!(
        free["structuredContent"]["eligible_for_mcp_apply"], false,
        "`free_plan` on a read-only server: {free}"
    );
}
