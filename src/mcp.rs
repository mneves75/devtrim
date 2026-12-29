//! Native MCP server over stdio (JSON-RPC 2.0).
//!
//! Supports both newline-delimited JSON-RPC (MCP 2024-11-05+ stdio transport)
//! and `Content-Length` framed messages with bounded incremental reads.
//! Strictly read-only by default: live mutations via the `apply` tool require
//! starting the server with `--allow-apply` AND supplying `dry_run: false`,
//! `approved_by_user: true`, an exact SHA-256 `plan_digest` matching a fresh
//! re-scan under freshly reloaded `~/.config/devtrim.toml`, and a plan of
//! `danger <= 8` whose every action is a Trash move. `approved_by_user` is the
//! caller's word, so a plan holding anything that cannot be undone (permanent
//! deletion, or a typed command such as a Docker prune or a simulator delete)
//! is refused here and left to the CLI, the TUI or the Desktop app.

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use crate::cli::{Cli, Target};
use crate::{
    command_text, explain, free, growth, journal, ops, report, safety, snapshots, suggest, volume,
};

const SUPPORTED_PROTOCOL_VERSION: &str = "2024-11-05";
const MAX_MCP_MESSAGE_BYTES: usize = 4 * 1024 * 1024;
const MAX_MCP_HEADER_LINE_BYTES: usize = 8 * 1024;
const MAX_MCP_HEADERS: usize = 32;
const MAX_UNATTENDED_DANGER: u8 = 8;

const SERVER_INSTRUCTIONS: &str = "devtrim inspects and safely trims closed categories of developer \
disk output on macOS. Start with `overview` or `disk`. Use `list_findings`, `explain_path`, \
`growth`, `snapshots`, and `suggest` to inspect disk state. Preview cleanups with `plan` or \
`free_plan`, which return a cryptographic `plan_digest`. The MCP server is read-only by default; \
`apply` defaults to `dry_run: true`, requires starting `devtrim mcp --allow-apply` plus \
`dry_run: false`, `approved_by_user: true`, and the exact fresh `plan_digest`. It only moves items \
to the Trash, in plans of danger <= 8: a plan holding permanent deletion or a typed command \
(Docker prune, simulator delete) is refused, and the refusal names the command the user can run.";

pub(crate) fn run(cli: &Cli, allow_apply: bool, structured_only: bool) -> Result<ExitCode> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = stdout.lock();
    while let Some(raw) = read_message(&mut reader)? {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Value>(trimmed) {
            Ok(request) => handle_request(cli, allow_apply, structured_only, &request),
            Err(error) => Some(jsonrpc_error(
                Value::Null,
                -32700,
                &format!("parse error: {error}"),
            )),
        };
        if let Some(reply) = response {
            let encoded = serde_json::to_string(&reply).context("cannot serialize MCP reply")?;
            writeln!(writer, "{encoded}").context("cannot write MCP reply")?;
            writer.flush().context("cannot flush MCP reply")?;
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// Reads at most `limit` bytes up to and including `\n` without ever allocating
/// an unbounded line in memory. Returns `Ok(None)` on clean EOF before any byte.
fn read_bounded_line<R: BufRead>(reader: &mut R, limit: usize) -> Result<Option<String>> {
    let mut bytes = Vec::new();
    loop {
        let available = reader.fill_buf().context("cannot read MCP stdin")?;
        if available.is_empty() {
            if bytes.is_empty() {
                return Ok(None);
            }
            break;
        }
        let newline = available.iter().position(|&byte| byte == b'\n');
        let take = newline.map_or(available.len(), |position| position + 1);
        if bytes.len().saturating_add(take) > limit {
            bail!("MCP frame line exceeds {limit} byte limit");
        }
        bytes.extend_from_slice(&available[..take]);
        reader.consume(take);
        if newline.is_some() {
            break;
        }
    }
    String::from_utf8(bytes)
        .context("MCP frame line is not valid UTF-8")
        .map(Some)
}

fn read_message<R: BufRead>(reader: &mut R) -> Result<Option<String>> {
    loop {
        let Some(line) = read_bounded_line(reader, MAX_MCP_MESSAGE_BYTES)? else {
            return Ok(None);
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("Content-Length:")
            .or_else(|| trimmed.strip_prefix("content-length:"))
        {
            let content_len: usize = rest
                .trim()
                .parse()
                .context("invalid Content-Length header")?;
            if content_len > MAX_MCP_MESSAGE_BYTES {
                bail!("MCP Content-Length {content_len} exceeds limit");
            }
            let mut header_count = 0usize;
            loop {
                let Some(header) = read_bounded_line(reader, MAX_MCP_HEADER_LINE_BYTES)? else {
                    break;
                };
                if header.trim().is_empty() {
                    break;
                }
                header_count += 1;
                if header_count > MAX_MCP_HEADERS {
                    bail!("MCP frame exceeds {MAX_MCP_HEADERS} header limit");
                }
            }
            let mut body = vec![0u8; content_len];
            reader
                .read_exact(&mut body)
                .context("unexpected EOF reading MCP body")?;
            let text = String::from_utf8(body).context("MCP body is not valid UTF-8")?;
            return Ok(Some(text));
        }
        return Ok(Some(line));
    }
}

fn handle_request(
    cli: &Cli,
    allow_apply: bool,
    structured_only: bool,
    request: &Value,
) -> Option<Value> {
    let id = request.get("id").cloned();
    if request.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
        return Some(jsonrpc_error(
            id.unwrap_or(Value::Null),
            -32600,
            "invalid request: jsonrpc must be \"2.0\"",
        ));
    }
    let Some(method) = request.get("method").and_then(Value::as_str) else {
        return Some(jsonrpc_error(
            id.unwrap_or(Value::Null),
            -32600,
            "invalid request: missing method",
        ));
    };
    // JSON-RPC notifications have no `id` and expect no reply.
    if id.is_none() && method.starts_with("notifications/") {
        return None;
    }
    let valid_id = id
        .as_ref()
        .is_some_and(|value| value.is_string() || value.is_number());
    if !valid_id {
        return Some(jsonrpc_error(
            Value::Null,
            -32600,
            "invalid request: non-notification calls require a string or numeric `id`",
        ));
    }
    let reply_id = id.unwrap_or(Value::Null);
    if let Some(raw_params) = request.get("params")
        && !raw_params.is_object()
    {
        return Some(jsonrpc_error(
            reply_id,
            -32602,
            "invalid params: MCP request params must be a JSON object when present",
        ));
    }
    let params = request.get("params").cloned().unwrap_or_else(|| json!({}));

    match method {
        "initialize" => {
            let requested_version = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or(SUPPORTED_PROTOCOL_VERSION);
            let protocol_version = match requested_version {
                "2025-03-26" | "2024-11-05" => requested_version,
                _ => SUPPORTED_PROTOCOL_VERSION,
            };
            Some(jsonrpc_ok(
                reply_id,
                json!({
                    "protocolVersion": protocol_version,
                    "capabilities": { "tools": {} },
                    "serverInfo": {
                        "name": "devtrim",
                        "version": env!("CARGO_PKG_VERSION"),
                    },
                    "instructions": SERVER_INSTRUCTIONS,
                }),
            ))
        }
        "ping" => Some(jsonrpc_ok(reply_id, json!({}))),
        "tools/list" => Some(jsonrpc_ok(reply_id, json!({ "tools": tool_definitions() }))),
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return Some(jsonrpc_error(
                    reply_id,
                    -32602,
                    "tools/call requires string `name`",
                ));
            };
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let ctx = match safety::Ctx::from_cli(cli) {
                Ok(ctx) => ctx,
                Err(error) => {
                    return Some(jsonrpc_ok(
                        reply_id,
                        json!({
                            "content": [{ "type": "text", "text": format!("configuration error: {error:#}") }],
                            "isError": true,
                        }),
                    ));
                }
            };
            match call_tool(&ctx, allow_apply, name, &arguments) {
                Ok(outcome) => {
                    let content = if structured_only && !outcome.is_error {
                        json!([])
                    } else {
                        json!([{ "type": "text", "text": outcome.payload.to_string() }])
                    };
                    let mut result = json!({ "isError": outcome.is_error });
                    result["content"] = content;
                    result["structuredContent"] = outcome.payload;
                    Some(jsonrpc_ok(reply_id, result))
                }
                Err(error) => Some(jsonrpc_ok(
                    reply_id,
                    json!({
                        "content": [{ "type": "text", "text": format!("{error:#}") }],
                        "isError": true,
                    }),
                )),
            }
        }
        _ => Some(jsonrpc_error(
            reply_id,
            -32601,
            &format!("unknown method `{method}`"),
        )),
    }
}

struct ToolOutcome {
    payload: Value,
    is_error: bool,
}

impl ToolOutcome {
    fn ok(payload: Value) -> Self {
        Self {
            payload,
            is_error: false,
        }
    }
}

fn jsonrpc_ok(id: Value, result: Value) -> Value {
    let mut reply = json!({ "jsonrpc": "2.0", "id": id });
    reply["result"] = result;
    reply
}

fn jsonrpc_error(id: Value, code: i32, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message,
        }
    })
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "overview",
            "description": "Home volume free space, per-category reclaimable totals, rebuild-cost breakdown, and top findings (read-only).",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "scan",
            "description": "Run a fresh read-only scan across all categories or one named category.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "category": { "type": "string", "description": "Optional category: caches, node-modules, artifacts, simulators, xcode, docker, toolchains, installers, agents, leftovers" }
                },
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "list_findings",
            "description": "Filter findings from a fresh scan by category, rebuild_cost, min_bytes, max_danger, or query substring (read-only).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "category": { "type": "string" },
                    "rebuild_cost": { "type": "string", "enum": ["none", "redownload", "rebuild", "irreplaceable"] },
                    "min_bytes": { "type": "integer", "minimum": 0 },
                    "max_danger": { "type": "integer", "minimum": 1, "maximum": 10 },
                    "query": { "type": "string" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200 }
                },
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "explain_path",
            "description": "Explain why a path is or is not offered: built-in protection, configured protect rules, and matching category offers (read-only).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Absolute or home-relative path to inspect" }
                },
                "required": ["path"],
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "plan",
            "description": "Preview an exact cleanup plan for one category, `clean` (all actionable categories), or `purge`, returning `plan_digest` and danger score (read-only).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "operation": { "type": "string", "description": "clean | caches | node-modules | artifacts | simulators | xcode | docker | toolchains | installers | agents | purge" }
                },
                "required": ["operation"],
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "free_plan",
            "description": "Preview a goal-based least-regret plan to reclaim SIZE (e.g. 20GiB), returning `plan_digest` (read-only).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "size": { "type": "string", "description": "Target space to reclaim, e.g. 20GiB, 5GB, 500MB" }
                },
                "required": ["size"],
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "growth",
            "description": "Show disk growth deltas, category spikes, and days-until-full runway (read-only).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "since_days": { "type": "integer", "minimum": 1, "maximum": 365 }
                },
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "snapshots",
            "description": "List local APFS / Time Machine snapshots with owner attribution (read-only).",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "suggest",
            "description": "Find large directories under scan roots not covered by any cleanup category (read-only).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "top": { "type": "integer", "minimum": 1, "maximum": 100 }
                },
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "history",
            "description": "Read recent apply entries from devtrim's write-ahead journal (read-only).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200 }
                },
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "disk",
            "description": "Read home volume available and total bytes, with optional warn_below threshold (read-only).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "warn_below": { "type": "string", "description": "Optional threshold size, e.g. 20GiB" }
                },
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true }
        },
        {
            "name": "apply",
            "description": "Preview a reviewed plan, or apply one that only moves items to the Trash. Defaults to dry_run=true. Executing live mutations requires launching `devtrim mcp --allow-apply` plus dry_run=false, approved_by_user=true, exact fresh plan_digest, and danger <= 8. A plan holding permanent deletion or a typed command (Docker prune, simulator delete) is always refused; the preview reports it as eligible_for_mcp_apply=false.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "operation": { "type": "string", "description": "clean | caches | node-modules | artifacts | simulators | xcode | docker | toolchains | installers | agents | purge | free" },
                    "size": { "type": "string", "description": "Required when operation is `free`" },
                    "plan_digest": { "type": "string", "description": "Exact SHA-256 digest returned by `plan` or `free_plan`" },
                    "dry_run": { "type": "boolean", "default": true },
                    "approved_by_user": { "type": "boolean", "default": false }
                },
                "required": ["operation"],
                "additionalProperties": false
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": true, "idempotentHint": false }
        }
    ])
}

fn target_from_name(name: &str) -> Option<Target> {
    match name {
        "caches" => Some(Target::Caches),
        "node-modules" => Some(Target::NodeModules),
        "artifacts" => Some(Target::Artifacts),
        "simulators" => Some(Target::Simulators),
        "xcode" => Some(Target::Xcode),
        "docker" => Some(Target::Docker),
        "toolchains" => Some(Target::Toolchains),
        "installers" => Some(Target::Installers),
        "agents" => Some(Target::Agents),
        "leftovers" => Some(Target::Leftovers),
        _ => None,
    }
}

fn call_tool(
    ctx: &safety::Ctx,
    allow_apply: bool,
    name: &str,
    args: &Value,
) -> Result<ToolOutcome> {
    match name {
        "overview" => Ok(ToolOutcome::ok(tool_overview(ctx)?)),
        "scan" => Ok(ToolOutcome::ok(tool_scan(ctx, args)?)),
        "list_findings" => Ok(ToolOutcome::ok(tool_list_findings(ctx, args)?)),
        "explain_path" => Ok(ToolOutcome::ok(tool_explain_path(ctx, args)?)),
        "plan" => Ok(ToolOutcome::ok(tool_plan(ctx, allow_apply, args)?)),
        "free_plan" => Ok(ToolOutcome::ok(tool_free_plan(ctx, allow_apply, args)?)),
        "growth" => {
            let since_days = args
                .get("since_days")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(7);
            let doc = growth::build_report(ctx, &ops::scan_all(ctx), since_days, false);
            Ok(ToolOutcome::ok(
                serde_json::to_value(doc).context("cannot encode growth report")?,
            ))
        }
        "snapshots" => {
            let result = snapshots::scan();
            Ok(ToolOutcome::ok(json!({
                "operation": "snapshots",
                "findings": result.findings,
                "errors": result.errors,
            })))
        }
        "suggest" => {
            let top = args
                .get("top")
                .and_then(Value::as_u64)
                .and_then(|v| usize::try_from(v).ok());
            let result = suggest::unexplained(ctx, &ops::scan_all(ctx), top);
            Ok(ToolOutcome::ok(json!({
                "operation": "suggest",
                "findings": result.findings,
                "errors": result.errors,
            })))
        }
        "history" => {
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .and_then(|v| usize::try_from(v).ok())
                .unwrap_or(20)
                .clamp(1, 200);
            let history = journal::read_history(&ctx.journal_path, limit)?;
            Ok(ToolOutcome::ok(json!({
                "operation": "history",
                "entries": history.entries,
                "truncated": history.truncated,
                "errors": history.errors,
            })))
        }
        "disk" => Ok(ToolOutcome::ok(tool_disk(ctx, args)?)),
        "apply" => tool_apply(ctx, allow_apply, args),
        _ => bail!("unknown tool `{name}`"),
    }
}

fn tool_overview(ctx: &safety::Ctx) -> Result<Value> {
    let volume_space = volume::free_space(&ctx.home).ok();
    let scan = ops::scan_all(ctx);
    let mut categories = Vec::new();
    let mut by_rebuild_cost: BTreeMap<&'static str, u64> = BTreeMap::new();
    let mut actionable_total = 0u64;
    let mut top_findings: Vec<(&'static str, &report::Finding)> = Vec::new();

    for section in &scan.sections {
        let slice = &scan.findings[section.range.clone()];
        let bytes = report::actionable_bytes(slice);
        actionable_total = actionable_total.saturating_add(bytes);
        let actionable_count = slice.iter().filter(|f| f.action.is_actionable()).count();
        for finding in slice {
            if finding.action.is_actionable() {
                let cost = finding.effective_rebuild_cost().as_str();
                *by_rebuild_cost.entry(cost).or_default() += finding.size_bytes;
                top_findings.push((section.category, finding));
            }
        }
        categories.push(json!({
            "category": section.category,
            "actionable_bytes": bytes,
            "actionable_count": actionable_count,
            "total_findings": slice.len(),
        }));
    }
    top_findings.sort_by_key(|entry| std::cmp::Reverse(entry.1.size_bytes));
    let top: Vec<Value> = top_findings
        .into_iter()
        .take(20)
        .map(|(cat, f)| {
            json!({
                "category": cat,
                "label": f.label,
                "path": f.path,
                "size_bytes": f.size_bytes,
                "danger": f.danger,
                "rebuild_cost": f.effective_rebuild_cost(),
                "rebuild_hint": f.rebuild_hint,
                "action": f.action,
            })
        })
        .collect();
    Ok(json!({
        "operation": "overview",
        "disk": volume_space.map(|s| json!({
            "available_bytes": s.available,
            "total_bytes": s.total,
        })),
        "actionable_bytes": actionable_total,
        "by_rebuild_cost": by_rebuild_cost,
        "categories": categories,
        "top_findings": top,
        "errors": scan.errors,
    }))
}

fn tool_scan(ctx: &safety::Ctx, args: &Value) -> Result<Value> {
    let (operation, scan) = match category(args)? {
        Some(target) => (target.as_str(), ops::scan_category(ctx, target)),
        None => ("scan", ops::scan_all(ctx)),
    };
    Ok(json!({
        "operation": operation,
        "actionable_bytes": report::actionable_bytes(&scan.findings),
        "plan_danger": safety::plan_danger(&scan.findings),
        "plan_digest": report::plan_digest(operation, &scan.findings),
        "findings": scan.findings,
        "errors": scan.errors,
    }))
}

/// The one category a call asks for, or none for all of them.
fn category(args: &Value) -> Result<Option<Target>> {
    args.get("category")
        .and_then(Value::as_str)
        .map(|name| target_from_name(name).with_context(|| format!("unknown category `{name}`")))
        .transpose()
}

fn tool_list_findings(ctx: &safety::Ctx, args: &Value) -> Result<Value> {
    let cost_filter = args.get("rebuild_cost").and_then(Value::as_str);
    let min_bytes = args.get("min_bytes").and_then(Value::as_u64).unwrap_or(0);
    let max_danger = args
        .get("max_danger")
        .and_then(Value::as_u64)
        .and_then(|v| u8::try_from(v).ok())
        .unwrap_or(10);
    let query = args
        .get("query")
        .and_then(Value::as_str)
        .map(str::to_ascii_lowercase);
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .and_then(|v| usize::try_from(v).ok())
        .unwrap_or(100)
        .clamp(1, 200);

    let scan = match category(args)? {
        Some(target) => ops::scan_category(ctx, target),
        None => ops::scan_all(ctx),
    };
    let mut rows = Vec::new();
    for section in &scan.sections {
        for finding in &scan.findings[section.range.clone()] {
            if finding.size_bytes < min_bytes || finding.danger > max_danger {
                continue;
            }
            if cost_filter.is_some_and(|want| finding.effective_rebuild_cost().as_str() != want) {
                continue;
            }
            if let Some(ref needle) = query {
                let hay = format!(
                    "{} {} {}",
                    finding.label,
                    finding.path.as_deref().unwrap_or_default(),
                    finding.note
                )
                .to_ascii_lowercase();
                if !hay.contains(needle) {
                    continue;
                }
            }
            rows.push((section.category, finding));
        }
    }
    let total_matched = rows.len();
    rows.sort_by_key(|(_, finding)| std::cmp::Reverse(finding.size_bytes));
    let findings: Vec<_> = rows
        .into_iter()
        .take(limit)
        .map(|(category, finding)| {
            json!({
                "category": category,
                "label": finding.label,
                "path": finding.path,
                "size_bytes": finding.size_bytes,
                "danger": finding.danger,
                "rebuild_cost": finding.effective_rebuild_cost(),
                "rebuild_hint": finding.rebuild_hint,
                "action": finding.action,
                "note": finding.note,
            })
        })
        .collect();
    Ok(json!({
        "operation": "list_findings",
        "total_matched": total_matched,
        "findings": findings,
        "errors": scan.errors,
    }))
}

fn tool_explain_path(ctx: &safety::Ctx, args: &Value) -> Result<Value> {
    let Some(raw_path) = args.get("path").and_then(Value::as_str) else {
        bail!("explain_path requires string `path`");
    };
    let expanded = if let Some(rest) = raw_path.strip_prefix("~/") {
        ctx.home.join(rest)
    } else if raw_path == "~" {
        ctx.home.clone()
    } else {
        PathBuf::from(raw_path)
    };
    let explained = explain::explain(ctx, &expanded)?;
    let offers: Vec<Value> = explained
        .offers
        .iter()
        .map(|(category, relation, finding)| {
            json!({
                "category": category,
                "relation": relation.as_str(),
                "finding": finding,
            })
        })
        .collect();
    Ok(json!({
        "operation": "explain",
        "path": explained.path.display().to_string(),
        "protected": {
            "builtin": explained.builtin.is_some(),
            "builtin_reason": explained.builtin,
            "project_keep": explained.project_keep,
            "config": explained.config,
        },
        "offers": offers,
        "errors": explained.errors,
    }))
}

enum PlannedRoute {
    Single(Box<dyn ops::Op>),
    Free(free::FreePlan),
    CleanAll(ops::CleanAllPlan),
}

fn preview_operation(
    ctx: &safety::Ctx,
    operation: &str,
    size_str: Option<&str>,
) -> Result<(Vec<report::Finding>, PlannedRoute, Vec<String>)> {
    if operation == "free" {
        let Some(size_text) = size_str else {
            bail!("operation `free` requires `size` (e.g. `20GiB`)");
        };
        let parsed = volume::parse_size(size_text).map_err(|msg| anyhow::anyhow!(msg))?;
        let plan = free::plan(ctx, parsed.bytes, false);
        let findings = plan.findings();
        let errors = plan.errors.clone();
        return Ok((findings, PlannedRoute::Free(plan), errors));
    }
    if operation == "clean" {
        let plan = ops::plan_clean_all(ctx, false);
        let findings = plan.findings();
        let errors = plan.errors.clone();
        return Ok((findings, PlannedRoute::CleanAll(plan), errors));
    }
    let single: Box<dyn ops::Op> = match target_from_name(operation) {
        Some(Target::Leftovers) => {
            bail!("`leftovers` is report-only and cannot be planned for apply")
        }
        Some(target) => ops::for_target(target),
        None if operation == "purge" => Box::new(ops::purge::Purge),
        None => bail!("unsupported operation `{operation}`"),
    };
    let scan = ops::scan_operations(ctx, &[single.as_ref()], None);
    Ok((scan.findings, PlannedRoute::Single(single), scan.errors))
}

/// Whether every action in the plan is a Trash move. An allow-list: whatever
/// else an action may become, only a Trash move can be undone.
fn trash_only(findings: &[report::Finding]) -> bool {
    findings
        .iter()
        .filter(|finding| finding.action.is_actionable())
        .all(|finding| finding.action == report::Action::Trash)
}

/// The one rule for what `apply` may run without the user at a terminal. The
/// previews report it and `apply` enforces it, so they cannot disagree.
pub(crate) fn unattended_eligible(danger: u8, findings: &[report::Finding]) -> bool {
    danger <= MAX_UNATTENDED_DANGER && trash_only(findings)
}

/// What every preview reports as `eligible_for_mcp_apply`: whether a live
/// `apply` of this exact preview would run on this server.
fn would_apply(
    allow_apply: bool,
    danger: u8,
    findings: &[report::Finding],
    scan_errors: &[String],
) -> bool {
    allow_apply && scan_errors.is_empty() && unattended_eligible(danger, findings)
}

fn tool_plan(ctx: &safety::Ctx, allow_apply: bool, args: &Value) -> Result<Value> {
    let Some(operation) = args.get("operation").and_then(Value::as_str) else {
        bail!("plan requires string `operation`");
    };
    if operation == "free" {
        bail!("use `free_plan` to preview a goal-based free plan");
    }
    let (findings, _, errors) = preview_operation(ctx, operation, None)?;
    let danger = safety::plan_danger(&findings);
    let digest = report::plan_digest(operation, &findings);
    Ok(json!({
        "operation": operation,
        "actionable_bytes": report::actionable_bytes(&findings),
        "plan_danger": danger,
        "plan_digest": digest,
        "eligible_for_mcp_apply": would_apply(allow_apply, danger, &findings, &errors),
        "findings": findings,
        "errors": errors,
    }))
}

fn tool_free_plan(ctx: &safety::Ctx, allow_apply: bool, args: &Value) -> Result<Value> {
    let Some(size) = args.get("size").and_then(Value::as_str) else {
        bail!("free_plan requires string `size`");
    };
    let (findings, route, errors) = preview_operation(ctx, "free", Some(size))?;
    let danger = safety::plan_danger(&findings);
    let digest = report::plan_digest("free", &findings);
    let (shortfall, target_bytes) = match &route {
        PlannedRoute::Free(plan) => (plan.shortfall_bytes(), plan.target_bytes),
        PlannedRoute::Single(_) | PlannedRoute::CleanAll(_) => (0, 0),
    };
    Ok(json!({
        "operation": "free",
        "target_bytes": target_bytes,
        "selected_bytes": report::actionable_bytes(&findings),
        "shortfall_bytes": shortfall,
        "plan_danger": danger,
        "plan_digest": digest,
        "eligible_for_mcp_apply": would_apply(allow_apply, danger, &findings, &errors),
        "findings": findings,
        "errors": errors,
    }))
}

fn tool_disk(ctx: &safety::Ctx, args: &Value) -> Result<Value> {
    let space = volume::free_space(&ctx.home)?;
    let below = if let Some(threshold) = args.get("warn_below").and_then(Value::as_str) {
        let parsed = volume::parse_size(threshold).map_err(|msg| anyhow::anyhow!(msg))?;
        Some(space.available < parsed.bytes)
    } else {
        None
    };
    Ok(json!({
        "operation": "disk",
        "available_bytes": space.available,
        "total_bytes": space.total,
        "below_threshold": below,
    }))
}

fn tool_apply(ctx: &safety::Ctx, allow_apply: bool, args: &Value) -> Result<ToolOutcome> {
    let Some(operation) = args.get("operation").and_then(Value::as_str) else {
        bail!("apply requires string `operation`");
    };
    let size = args.get("size").and_then(Value::as_str);
    let dry_run = args.get("dry_run").and_then(Value::as_bool).unwrap_or(true);
    let approved = args
        .get("approved_by_user")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let supplied_digest = args.get("plan_digest").and_then(Value::as_str);

    let (findings, route, scan_errors) = preview_operation(ctx, operation, size)?;
    let fresh_digest = report::plan_digest(operation, &findings);
    let danger = safety::plan_danger(&findings);
    let trash_only = trash_only(&findings);
    let eligible = unattended_eligible(danger, &findings);
    let roots = command_text::root_flags_or_gap(ctx);
    let command = match operation {
        "free" => format!("devtrim free {}{roots}", size.unwrap_or("<SIZE>")),
        "clean" | "purge" => format!("devtrim {operation}{roots}"),
        category => command_text::clean(category, &roots),
    };
    let cli_hint = format!("{command} --apply --expect-digest {fresh_digest}");

    if dry_run {
        return Ok(ToolOutcome::ok(json!({
            "operation": operation,
            "applied": false,
            "dry_run": true,
            "allow_apply_enabled": allow_apply,
            "plan_digest": fresh_digest,
            "plan_danger": danger,
            "eligible_for_mcp_apply": would_apply(allow_apply, danger, &findings, &scan_errors),
            "actionable_bytes": report::actionable_bytes(&findings),
            "findings": findings,
            "errors": scan_errors,
        })));
    }

    if !allow_apply {
        bail!(
            "MCP server is running read-only (start with `devtrim mcp --allow-apply` to authorize host-mediated apply, or ask the user to run `{cli_hint}`)"
        );
    }

    // Before the approval check, so no one is asked to approve a plan this
    // server will not run.
    if !eligible {
        let why = if trash_only {
            ""
        } else {
            " and holds an action that cannot be undone (permanent deletion or a typed command)"
        };
        bail!(
            "MCP apply refused: it only moves items to the Trash, in plans of danger {MAX_UNATTENDED_DANGER}/10 or less. This plan is danger {danger}/10{why}. Ask the user to review it and run `{cli_hint}`"
        );
    }
    if !approved {
        bail!(
            "MCP apply refused: set `approved_by_user: true` only after showing the previewed plan to the user and obtaining explicit confirmation"
        );
    }
    // These two refusals hand back no digest this server would accept: the
    // caller previews again, and that reply carries the plan to show the user.
    let Some(expected_digest) = supplied_digest else {
        bail!(
            "MCP apply refused: missing `plan_digest`; preview with `plan` or `free_plan` first and show the user that plan"
        );
    };
    if expected_digest != fresh_digest {
        bail!(
            "MCP apply refused: plan drifted since preview (supplied {expected_digest}); preview again and have the user confirm the new plan"
        );
    }
    if !scan_errors.is_empty() {
        bail!(
            "MCP apply refused: fresh scan reported errors ({})",
            scan_errors.join("; ")
        );
    }
    if !findings.iter().any(|f| f.action.is_actionable()) {
        return Ok(ToolOutcome::ok(json!({
            "operation": operation,
            "applied": false,
            "dry_run": false,
            "plan_digest": fresh_digest,
            "note": "nothing actionable to apply",
        })));
    }
    journal::check_writable(ctx)?;

    let mut outcome = volume::measure_apply(&ctx.home, || match &route {
        PlannedRoute::Free(free_plan) => free::apply(free_plan, ctx),
        PlannedRoute::CleanAll(clean_plan) => ops::apply_clean_all(clean_plan, ctx),
        PlannedRoute::Single(single) => single.apply(&findings, ctx),
    })?;
    outcome.errors.extend(ctx.take_journal_errors());
    let results = report::item_results(&findings, &ctx.take_apply_results());
    let has_errors = !outcome.errors.is_empty();
    let applied = outcome.summary.items_touched > 0;

    Ok(ToolOutcome {
        payload: json!({
            "operation": operation,
            "applied": applied,
            "dry_run": false,
            "plan_digest": fresh_digest,
            "summary": outcome.summary,
            "results": results,
            "errors": outcome.errors,
        }),
        is_error: has_errors,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_ctx(home: PathBuf) -> safety::Ctx {
        safety::Ctx::for_test(home)
    }

    #[test]
    fn mcp_apply_refuses_without_approval_and_refuses_drifted_digest() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap();
        let cache = home.join(".claude/cache");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("changelog.md"), "hello").unwrap();
        let ctx = test_ctx(home);

        // 1. Default dry_run=true returns digest and never touches disk.
        let dry = call_tool(&ctx, false, "apply", &json!({"operation": "agents"})).unwrap();
        assert_eq!(dry.payload["applied"], false);
        assert_eq!(dry.payload["dry_run"], true);
        assert!(cache.exists());
        // A Trash-only plan stays applicable once the server allows apply.
        let allowed = call_tool(&ctx, true, "apply", &json!({"operation": "agents"})).unwrap();
        assert_eq!(allowed.payload["eligible_for_mcp_apply"], true);

        // 2. Without --allow-apply, live apply is refused even with approved_by_user=true.
        let read_only = call_tool(
            &ctx,
            false,
            "apply",
            &json!({
                "operation": "agents",
                "dry_run": false,
                "approved_by_user": true,
                "plan_digest": dry.payload["plan_digest"]
            }),
        );
        assert!(read_only.is_err());
        assert!(cache.exists());

        // 3. With allow_apply=true, dry_run=false without approved_by_user refuses.
        let no_approval = call_tool(
            &ctx,
            true,
            "apply",
            &json!({"operation": "agents", "dry_run": false, "plan_digest": dry.payload["plan_digest"]}),
        );
        assert!(no_approval.is_err());
        assert!(cache.exists());

        // Block ctx.journal_path directly with a directory so even if a planted
        // mutant bypasses the digest check, journal::check_writable fails closed
        // before apply can ever reach NSFileManager / real Trash.
        std::fs::create_dir_all(&ctx.journal_path).unwrap();

        // 4. dry_run=false with wrong digest refuses (PV mcp/digest-drift).
        let wrong_digest = call_tool(
            &ctx,
            true,
            "apply",
            &json!({
                "operation": "agents",
                "dry_run": false,
                "approved_by_user": true,
                "plan_digest": "0000000000000000000000000000000000000000000000000000000000000000"
            }),
        );
        let error = wrong_digest
            .err()
            .expect("PV mcp/digest-drift: apply accepted a stale digest");
        assert!(
            error.to_string().contains("plan drifted"),
            "PV mcp/digest-drift: expected plan-drift refusal, got {error:#}"
        );
        assert!(cache.exists());
    }

    #[test]
    fn plan_apply_binding_conformance_matches_tla_matrix() {
        let fixture = ops::TestFixture::new("devtrim-mcp-binding");
        let root = fixture.path().to_path_buf();
        std::fs::create_dir_all(&root).unwrap();
        let home = root.canonicalize().unwrap();
        let cache = home.join(".claude/cache");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("changelog.md"), "hello").unwrap();
        let ctx = test_ctx(home);
        // Block the journal with a directory so the lone eligible combination
        // proves it passed all authorization/digest/danger checks without ever
        // reaching NSFileManager Trash.
        std::fs::create_dir_all(&ctx.journal_path).unwrap();

        let preview = call_tool(&ctx, true, "plan", &json!({"operation": "agents"})).unwrap();
        assert!(
            preview.payload["actionable_bytes"].as_u64().unwrap() > 0,
            "fixture must produce an actionable finding so the eligible branch reaches journal::check_writable"
        );
        let fresh_digest = preview.payload["plan_digest"].as_str().unwrap().to_owned();
        let stale_digest = "0".repeat(64);

        for allow_apply in [false, true] {
            for approved in [false, true] {
                for drifted in [false, true] {
                    let digest = if drifted {
                        &stale_digest
                    } else {
                        &fresh_digest
                    };
                    let result = call_tool(
                        &ctx,
                        allow_apply,
                        "apply",
                        &json!({
                            "operation": "agents",
                            "dry_run": false,
                            "approved_by_user": approved,
                            "plan_digest": digest,
                        }),
                    );
                    let message = format!("{:#}", result.err().expect("journal dir blocks apply"));
                    let expected = if !allow_apply {
                        "running read-only"
                    } else if !approved {
                        "approved_by_user"
                    } else if drifted {
                        "plan drifted"
                    } else {
                        "cannot write apply journal"
                    };
                    assert!(
                        message.contains(expected),
                        "allow={allow_apply} approved={approved} drifted={drifted}: expected {expected:?}, got {message:?}"
                    );
                    assert!(cache.exists());
                }
            }
        }

        // Report-only operations stay unplannable even when allow_apply is enabled.
        let leftovers = call_tool(
            &ctx,
            true,
            "apply",
            &json!({
                "operation": "leftovers",
                "dry_run": false,
                "approved_by_user": true,
                "plan_digest": fresh_digest,
            }),
        );
        assert!(
            format!(
                "{:#}",
                leftovers
                    .err()
                    .expect("report-only leftovers must refuse apply")
            )
            .contains("report-only")
        );

        // Non-trash / high-danger plans are ineligible for unattended MCP apply.
        let permanent = report::Finding::new(
            "artifacts",
            Some(cache.clone()),
            5,
            "test",
            MAX_UNATTENDED_DANGER,
            report::Action::Shred,
        );
        assert!(!unattended_eligible(
            MAX_UNATTENDED_DANGER,
            std::slice::from_ref(&permanent)
        ));
        let high_trash = report::Finding::new(
            "caches",
            Some(cache.clone()),
            5,
            "test",
            MAX_UNATTENDED_DANGER + 1,
            report::Action::Trash,
        );
        assert!(!unattended_eligible(
            MAX_UNATTENDED_DANGER + 1,
            std::slice::from_ref(&high_trash)
        ));
        assert!(cache.exists());
    }
}
