//! CLI application flow.

use crate::{
    analyze, cli, dashboard, explain, free, growth, journal, largest, mcp, ops, process, report,
    safety, snapshots, status, suggest, tui, uninstall, volume, worktrees,
};
use anyhow::{Context, Result};
use clap::{CommandFactory, Parser, ValueEnum as _, error::ErrorKind};
use colored::Colorize;
use std::ffi::{OsStr, OsString};
use std::io::IsTerminal;
use std::process::ExitCode;

fn print_error(message: &str) {
    eprintln!(
        "{} {}",
        "error:".red().bold(),
        report::terminal_safe(message)
    );
}

pub fn main_impl() -> ExitCode {
    let args = std::env::args_os().collect::<Vec<_>>();
    let json_requested = exact_json_flag(&args);
    let operation = operation_from_args(&args);
    let cli = match cli::Cli::try_parse_from(&args) {
        Ok(cli) => cli,
        Err(error) => return clap_error(error, json_requested, operation),
    };
    if let Some((rejecting, message)) = incompatible_flags(&cli) {
        if cli.json {
            if let Err(error) = report::print_json(rejecting, false, &[], None, &[message]) {
                print_error(&error.to_string());
            }
        } else {
            eprintln!("{} {}", "error:".red().bold(), message);
        }
        return ExitCode::from(2);
    }
    if cli.command.is_none()
        && (!std::io::stdin().is_terminal() || !std::io::stdout().is_terminal())
    {
        if let Err(error) = cli::Cli::command().print_help() {
            print_error(&error.to_string());
            return ExitCode::from(1);
        }
        let _ = report::write_stdout(b"\n");
        return ExitCode::from(2);
    }
    let json = cli.json;
    match run(cli) {
        Ok(code) => code,
        Err(error) => {
            let message = if operation == "dashboard" {
                format!("dashboard: {error:#}")
            } else {
                format!("{error:#}")
            };
            if json {
                if let Err(output_error) = report::print_error_json(operation, &message) {
                    print_error(&output_error.to_string());
                }
            } else {
                print_error(&message);
            }
            ExitCode::from(1)
        }
    }
}

/// The operation that refuses, and why, when a flag reaches a command that
/// cannot honour it.
fn incompatible_flags(cli: &cli::Cli) -> Option<(&'static str, String)> {
    let (operation, allow_apply, allow_yes, allow_yolo, allow_shred) = match cli.command.as_ref() {
        None | Some(cli::Command::Tui) => ("tui", false, false, false, false),
        Some(cli::Command::Scan { .. }) => ("scan", false, false, false, true),
        Some(cli::Command::Clean {
            target: Some(cli::CleanTarget::Leftovers),
        }) => ("leftovers", false, false, false, false),
        Some(cli::Command::Clean {
            target: Some(target @ (cli::CleanTarget::Docker | cli::CleanTarget::Simulators)),
        }) => (target.as_str(), true, true, true, false),
        Some(cli::Command::Clean {
            target: Some(target),
        }) => (target.as_str(), true, true, true, true),
        Some(cli::Command::Clean { target: None }) => ("clean", true, true, true, true),
        Some(cli::Command::Purge) => ("purge", true, true, true, true),
        Some(cli::Command::Free { .. }) => ("free", true, true, true, true),
        Some(cli::Command::Growth { .. }) => ("growth", false, false, false, false),
        Some(cli::Command::Snapshots) => ("snapshots", false, false, false, false),
        Some(cli::Command::Suggest { .. }) => ("suggest", false, false, false, false),
        Some(cli::Command::Mcp { .. }) => ("mcp", false, false, false, false),
        Some(cli::Command::Skill) => ("skill", false, false, false, false),
        Some(cli::Command::Optimize { .. }) => ("optimize", true, true, true, false),
        Some(cli::Command::TrashEmpty { .. }) => ("trash-empty", true, true, true, false),
        Some(cli::Command::Status { .. }) => ("status", false, false, false, false),
        Some(cli::Command::Disk { .. }) => ("disk", false, false, false, false),
        Some(cli::Command::Uninstall { .. }) => ("uninstall", false, false, false, false),
        Some(cli::Command::Analyze { .. }) => ("analyze", false, false, false, false),
        Some(cli::Command::Dashboard { .. }) => ("dashboard", false, false, false, false),
        Some(cli::Command::Largest { .. }) => ("largest", false, false, false, false),
        Some(cli::Command::Explain { .. }) => ("explain", false, false, false, false),
        Some(cli::Command::Worktrees) => ("worktrees", false, false, false, false),
        Some(cli::Command::AppStorage) => ("app-storage", false, false, false, false),
        Some(cli::Command::History { .. }) => ("history", false, false, false, false),
        Some(cli::Command::Completions { .. }) => ("completions", false, false, false, false),
        Some(cli::Command::Manpage) => ("manpage", false, false, false, false),
        Some(cli::Command::Icloud) => ("icloud", false, false, false, false),
    };
    let mut rejected = Vec::new();
    if cli.apply && !allow_apply {
        rejected.push("--apply");
    }
    if cli.yes && !allow_yes {
        rejected.push("-y/--yes");
    }
    if cli.yolo && !allow_yolo {
        rejected.push("--yolo");
    }
    if cli.shred && !allow_shred {
        rejected.push("--shred");
    }
    if cli.expect_digest.is_some()
        && (!allow_apply
            || !cli.apply
            || matches!(
                cli.command,
                Some(cli::Command::TrashEmpty { .. } | cli::Command::Optimize { .. })
            ))
    {
        rejected.push("--expect-digest");
    }
    if matches!(
        cli.command,
        None | Some(cli::Command::Tui | cli::Command::Mcp { .. } | cli::Command::Skill)
    ) && cli.json
    {
        rejected.push("--json");
    }
    (!rejected.is_empty()).then(|| {
        (
            operation,
            format!(
                "{operation} does not accept flag(s): {}",
                rejected.join(", ")
            ),
        )
    })
}

fn exact_json_flag(args: &[OsString]) -> bool {
    args.iter()
        .skip(1)
        .take_while(|arg| arg.as_os_str() != OsStr::new("--"))
        .any(|arg| arg.as_os_str() == OsStr::new("--json"))
}

fn first_positional(args: &[OsString]) -> Option<(&OsStr, &[OsString])> {
    let mut index = 0;
    while index < args.len() {
        let argument = args[index].as_os_str();
        if argument == OsStr::new("--") {
            break;
        }
        if argument == OsStr::new("--root") {
            index = index.saturating_add(2);
            continue;
        }
        if argument
            .to_str()
            .is_some_and(|value| value.starts_with("--root="))
        {
            index = index.saturating_add(1);
            continue;
        }
        if argument.to_string_lossy().starts_with('-') {
            index = index.saturating_add(1);
            continue;
        }
        return Some((argument, &args[index + 1..]));
    }
    None
}

fn operation_from_args(args: &[OsString]) -> &'static str {
    const SUBCOMMANDS: &[&str] = &[
        "tui",
        "scan",
        "analyze",
        "dashboard",
        "status",
        "disk",
        "optimize",
        "uninstall",
        "largest",
        "explain",
        "worktrees",
        "app-storage",
        "history",
        "completions",
        "manpage",
        "icloud",
        "trash-empty",
        "purge",
        "free",
        "growth",
        "snapshots",
        "suggest",
        "mcp",
        "skill",
    ];
    let Some((argument, remaining)) = first_positional(args.get(1..).unwrap_or_default()) else {
        return "unknown";
    };
    match argument.to_str() {
        Some("clean") => clean_operation_from_args(remaining),
        Some(name) => SUBCOMMANDS
            .iter()
            .copied()
            .find(|&candidate| candidate == name)
            .unwrap_or("unknown"),
        None => "unknown",
    }
}

fn clean_operation_from_args(args: &[OsString]) -> &'static str {
    first_positional(args)
        .and_then(|(argument, _)| argument.to_str())
        .and_then(|argument| {
            cli::Target::value_variants()
                .iter()
                .find(|target| target.as_str() == argument)
        })
        .map_or("clean", cli::Target::as_str)
}

fn clap_error(error: clap::Error, json: bool, operation: &str) -> ExitCode {
    let kind = error.kind();
    if json {
        let (message, code) = match kind {
            ErrorKind::DisplayHelp => ("help has no JSON form".to_string(), 1),
            ErrorKind::DisplayVersion => ("version has no JSON form".to_string(), 1),
            _ => (error.to_string(), error.exit_code()),
        };
        if let Err(output_error) =
            report::print_json(operation, false, &[], None, std::slice::from_ref(&message))
        {
            print_error(&output_error.to_string());
            return ExitCode::from(1);
        }
        return exit_code(code);
    }

    let code = error.exit_code();
    if error.use_stderr() {
        // The message can quote an argument from argv; clap strips ANSI
        // sequences but passes other controls such as bidirectional overrides.
        eprint!("{}", report::terminal_safe_text(&error.to_string()));
        return exit_code(code);
    }
    if let Err(print_error_value) = error.print() {
        print_error(&print_error_value.to_string());
        return ExitCode::from(1);
    }
    exit_code(code)
}

fn exit_code(code: i32) -> ExitCode {
    u8::try_from(code)
        .map(ExitCode::from)
        .unwrap_or_else(|_| ExitCode::from(1))
}

fn run_history(limit: Option<usize>, json: bool) -> Result<ExitCode> {
    let journal_path = safety::default_journal_path()?;
    let history = match journal::read_history(&journal_path, limit.unwrap_or(20)) {
        Ok(history) => history,
        Err(error) if json => {
            let history = journal::History {
                entries: Vec::new(),
                errors: vec![format!("{error:#}")],
                truncated: false,
            };
            journal::print_json(&history)?;
            return Ok(ExitCode::from(1));
        }
        Err(error) => return Err(error),
    };
    if json {
        journal::print_json(&history)?;
    } else {
        journal::print_human(&history)?;
        for error in &history.errors {
            eprintln!("{} {}", "warn".yellow(), report::terminal_safe(error));
        }
    }
    // An incomplete audit is a partial operation: visible in errors AND status.
    Ok(exit_status(&history.errors))
}

fn generated_doc_json_error(operation: &str) -> Result<ExitCode> {
    report::print_json(
        operation,
        false,
        &[],
        None,
        &[format!("{operation} has no JSON form")],
    )?;
    Ok(ExitCode::from(1))
}

fn run_completions(shell: clap_complete::Shell, json: bool) -> Result<ExitCode> {
    if json {
        return generated_doc_json_error("completions");
    }
    let mut command = cli::Cli::command();
    let mut output = Vec::new();
    clap_complete::generate(shell, &mut command, "devtrim", &mut output);
    report::write_stdout(&output)?;
    Ok(ExitCode::SUCCESS)
}

fn run_manpage(json: bool) -> Result<ExitCode> {
    if json {
        return generated_doc_json_error("manpage");
    }
    let mut output = Vec::new();
    clap_mangen::Man::new(cli::Cli::command()).render(&mut output)?;
    report::write_stdout(&output)?;
    Ok(ExitCode::SUCCESS)
}

fn run(mut cli: cli::Cli) -> Result<ExitCode> {
    // Recovery and shell-integration commands must not depend on cleanup
    // configuration: a malformed devtrim.toml cannot be allowed to block
    // journal inspection or completion/man-page generation. Borrow only —
    // `Ctx::from_cli` still needs `cli.command` to route diagnostics.
    match cli.command {
        Some(cli::Command::History { limit }) => return run_history(limit, cli.json),
        Some(cli::Command::Completions { shell }) => return run_completions(shell, cli.json),
        Some(cli::Command::Manpage) => return run_manpage(cli.json),
        Some(cli::Command::Skill) => {
            report::write_stdout(include_bytes!("skill.md"))?;
            return Ok(ExitCode::SUCCESS);
        }
        _ => {}
    }
    let ctx = safety::Ctx::from_cli(&cli)?;
    let command = cli.command.take().unwrap_or(cli::Command::Tui);
    // The full-screen views — the TUI, `analyze` and `status --watch` — run in
    // raw mode, where Ctrl-C is a key, and must restore their terminal before
    // they exit, so each installs its own forwarding handler; every other run
    // kills the commands it started and exits at once.
    let full_screen = match command {
        cli::Command::Tui => true,
        cli::Command::Analyze { .. } => !ctx.json,
        cli::Command::Status { watch } => watch && !ctx.json,
        _ => false,
    };
    if !full_screen {
        process::exit_on_interrupt().context("cannot install the interrupt handler")?;
    }

    match command {
        cli::Command::Tui => tui::run(&ctx),
        cli::Command::Scan { all } => {
            if !ctx.json {
                ctx.diagnostic("info", ctx.roots_note());
            }
            let mut scan = ops::scan_all(&ctx);
            report::effective_actions(&mut scan.findings, cli.shred);
            if ctx.json {
                report::print_json("scan", false, &scan.findings, None, &scan.errors)?;
            } else {
                let failed = ops::failed_categories(&scan.sections);
                report::print_scan_human(&scan.findings, &scan.sections, &failed, all)?;
                for error in &scan.errors {
                    eprintln!("{} {}", "warn".yellow(), report::terminal_safe(error));
                }
            }
            Ok(exit_status(&scan.errors))
        }
        cli::Command::Status { watch } => status::run(&ctx, watch),
        cli::Command::Disk { ref warn_below } => volume::run_disk(&ctx, warn_below.as_ref()),
        cli::Command::Uninstall { ref app } => uninstall::run(&ctx, app),
        cli::Command::Analyze { ref path } => analyze::run(&ctx, path.as_deref()),
        cli::Command::Dashboard {
            ref path,
            ref output,
            no_open,
        } => dashboard::run(&ctx, path.as_deref(), output.as_deref(), no_open),
        cli::Command::Largest { top } => {
            if !ctx.json {
                ctx.diagnostic("info", ctx.roots_note());
            }
            let result = largest::scan(&ctx, top);
            report_tail("largest", &result.findings, &result.errors, &ctx)
        }
        cli::Command::Explain { ref path } => explain::run(&ctx, path),
        cli::Command::Worktrees => run_worktrees(&ctx),
        cli::Command::AppStorage => {
            let result = crate::app_storage::report(&ctx.home, &cli.roots);
            report_tail("app-storage", &result.findings, &result.errors, &ctx)
        }
        cli::Command::Optimize { ref tasks } => {
            let operation = ops::optimize::Optimize::new(tasks, cli.apply)?;
            run_op(&operation, &cli, &ctx)
        }
        cli::Command::Clean { target } => clean(target, &cli, &ctx),
        cli::Command::Purge => run_op(&ops::purge::Purge, &cli, &ctx),
        cli::Command::Free { ref size } => run_free(size.bytes, &cli, &ctx),
        cli::Command::Growth { since, record } => growth::run(&ctx, since.clamp(1, 365), record),
        cli::Command::Snapshots => {
            let result = snapshots::scan();
            report_tail("snapshots", &result.findings, &result.errors, &ctx)
        }
        cli::Command::Suggest { top } => {
            if !ctx.json {
                ctx.diagnostic("info", ctx.roots_note());
            }
            let result = suggest::scan(&ctx, top);
            report_tail("suggest", &result.findings, &result.errors, &ctx)
        }
        cli::Command::Mcp {
            allow_apply,
            structured_only,
        } => mcp::run(&cli, allow_apply, structured_only),
        #[allow(
            clippy::unreachable,
            reason = "context-free commands return earlier in run(), so no configuration failure can reach this arm"
        )]
        cli::Command::History { .. }
        | cli::Command::Completions { .. }
        | cli::Command::Manpage
        | cli::Command::Skill => {
            unreachable!("context-free commands are dispatched before configuration loads")
        }
        cli::Command::Icloud => run_icloud(&ctx),
        cli::Command::TrashEmpty {
            confirm_gb,
            only_devtrim,
        } => {
            let listed = if only_devtrim {
                ops::trash_findings_moved_by_devtrim(&ctx)
            } else {
                ops::trash_findings(&ctx)
            };
            let mut findings = match listed {
                Ok(findings) => findings,
                Err(error) => return command_error("trash-empty", false, &[], &ctx, error),
            };
            ops::filter_protected_findings(&mut findings, &ctx);
            let size = report::actionable_bytes(&findings);
            let scan_errors: Vec<_> = findings
                .iter()
                .filter_map(report::Finding::scan_error)
                .map(str::to_owned)
                .collect();
            let actionable = findings
                .iter()
                .any(|finding| finding.action.is_actionable());
            // A failure never reads as an empty Trash.
            let nothing_to_purge = if scan_errors.is_empty() {
                format!("{} nothing to purge in the Trash", "✓".green())
            } else {
                format!(
                    "{} nothing offered: the Trash items above could not be measured",
                    "✗".red()
                )
            };
            if !cli.apply {
                if ctx.json {
                    report::print_json("trash-empty", false, &findings, None, &scan_errors)?;
                } else if !actionable {
                    if !findings.is_empty() {
                        report::print_human(&findings)?;
                    }
                    report::print_line(&nothing_to_purge)?;
                } else {
                    report::print_human(&findings)?;
                    if only_devtrim {
                        report::print_line(&format!(
                            "\n{} no changes made. This list is what devtrim moved to the Trash; it is never purged from here.",
                            "preview-only".yellow().bold(),
                        ))?;
                    } else {
                        report::print_line(&format!(
                            "\n{} no changes made. Re-run with {} and {} to act.",
                            "dry-run".yellow().bold(),
                            "--apply".cyan(),
                            format!("--confirm={}", size / (1024 * 1024 * 1024)).cyan()
                        ))?;
                    }
                }
                return Ok(exit_status(&scan_errors));
            }
            // The journal names the object devtrim moved and the entry's time
            // just after the move, but not that the move setting that time was
            // devtrim's own: a rename in between cannot be told apart. So the
            // narrowed list grants no purge (0.17.1 security gate,
            // CORE-TRASH-PROVENANCE-2); the plain purge is unchanged.
            if only_devtrim {
                return command_error(
                    "trash-empty",
                    false,
                    &findings,
                    &ctx,
                    anyhow::anyhow!(
                        "trash-empty --only-devtrim is preview-only: devtrim cannot yet prove that the move which put an entry in the Trash was its own, so it never purges on that evidence; purge the whole Trash with `devtrim trash-empty --apply`, or remove the items listed yourself"
                    ),
                );
            }
            // As in `run_op`: a plan with nothing to purge has no size to
            // acknowledge and no consent to give, but it still starts an
            // apply, so an unwritable journal refuses it.
            if !actionable {
                return match journal::check_writable(&ctx) {
                    Err(error) => command_error("trash-empty", false, &findings, &ctx, error),
                    Ok(()) if ctx.json => print_outcome(
                        "trash-empty",
                        &findings,
                        &ops::ApplyOutcome::new("trash-empty"),
                        &ctx,
                    ),
                    Ok(()) if findings.is_empty() => {
                        report::print_line(&nothing_to_purge)?;
                        Ok(ExitCode::SUCCESS)
                    }
                    Ok(()) => {
                        report::print_human(&findings)?;
                        report::print_line(&nothing_to_purge)?;
                        print_outcome(
                            "trash-empty",
                            &findings,
                            &ops::ApplyOutcome::new("trash-empty"),
                            &ctx,
                        )
                    }
                };
            }
            if !ctx.json {
                report::print_human(&findings)?;
            }
            // The size acknowledgment names what a purge removes; the shared
            // gate is the consent every interactive mutation requires.
            if let Err(error) = safety::trash_gate(&findings, confirm_gb)
                .and_then(|()| safety::gate(safety::plan_danger(&findings), &ctx, &findings))
            {
                return command_error("trash-empty", false, &findings, &ctx, error);
            }
            if let Err(error) = crate::journal::check_writable(&ctx) {
                return command_error("trash-empty", false, &findings, &ctx, error);
            }
            match volume::measure_apply(&ctx.home, || ops::purge_trash(&findings, &ctx)) {
                Ok(outcome) => print_outcome("trash-empty", &findings, &outcome, &ctx),
                Err(error) => command_error("trash-empty", true, &findings, &ctx, error),
            }
        }
    }
}

/// A report's findings, then its errors as warnings: partial visibility is
/// disclosed in the errors and in the exit status alike.
fn report_tail(
    operation: &str,
    findings: &[report::Finding],
    errors: &[String],
    ctx: &safety::Ctx,
) -> Result<ExitCode> {
    if ctx.json {
        report::print_json(operation, false, findings, None, errors)?;
    } else {
        report::print_human(findings)?;
        for error in errors {
            ctx.diagnostic("warn", error.clone());
        }
    }
    Ok(exit_status(errors))
}

/// Nonzero whenever anything failed, however much else succeeded.
fn exit_status(errors: &[String]) -> ExitCode {
    if errors.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn run_worktrees(ctx: &safety::Ctx) -> Result<ExitCode> {
    if !ctx.json {
        ctx.diagnostic("info", ctx.roots_note());
    }
    let mut report = worktrees::report(ctx);
    if ctx.json {
        report.findings.push(report::Finding::new(
            "not assessed",
            None,
            0,
            worktrees::NOT_ASSESSED,
            1,
            report::Action::Info,
        ));
        report::print_json("worktrees", false, &report.findings, None, &report.errors)?;
    } else {
        for note in report.notes.drain(..) {
            ctx.diagnostic("info", note);
        }
        if report.findings.is_empty() {
            report::print_line("no linked worktrees under the scan roots")?;
        } else {
            report::print_findings(&report.findings)?;
        }
        ctx.diagnostic("info", worktrees::NOT_ASSESSED.to_owned());
        for error in &report.errors {
            ctx.diagnostic("warn", error.clone());
        }
    }
    Ok(exit_status(&report.errors))
}

fn run_icloud(ctx: &safety::Ctx) -> Result<ExitCode> {
    let findings = match ops::icloud_status(ctx) {
        Ok(findings) => findings,
        Err(error) => return command_error("icloud", false, &[], ctx, error),
    };
    let errors: Vec<String> = findings
        .iter()
        .filter_map(report::Finding::scan_error)
        .map(str::to_owned)
        .collect();
    if ctx.json {
        report::print_json("icloud", false, &findings, None, &errors)?;
    } else {
        report::print_human(&findings)?;
    }
    Ok(exit_status(&errors))
}

fn clean(target: Option<cli::CleanTarget>, cli: &cli::Cli, ctx: &safety::Ctx) -> Result<ExitCode> {
    match target.and_then(cli::CleanTarget::into_target) {
        Some(single) => run_op(ops::for_target(single).as_ref(), cli, ctx),
        None => run_clean_all(cli, ctx),
    }
}

/// Shared preview/confirm/apply flow for every `Op`, whether it is reached
/// through `clean <target>` or through a command of its own.
fn run_op(operation: &dyn ops::Op, cli: &cli::Cli, ctx: &safety::Ctx) -> Result<ExitCode> {
    if !ctx.json {
        eprintln!("{} scanning '{}'…", "devtrim".bold(), operation.name());
        if operation.scans_roots() {
            ctx.diagnostic("info", ctx.roots_note());
        }
    }
    let mut findings = match operation.scan(ctx, &ops::project::ScanObservations::default()) {
        Ok(findings) => findings,
        Err(error) => return command_error(operation.name(), false, &[], ctx, error),
    };
    ops::filter_protected_findings(&mut findings, ctx);
    report::effective_actions(&mut findings, cli.shred);
    let scan_errors: Vec<_> = findings
        .iter()
        .filter_map(report::Finding::scan_error)
        .map(str::to_owned)
        .collect();
    let actionable = findings
        .iter()
        .any(|finding| finding.action.is_actionable());

    if !cli.apply {
        if ctx.json {
            if matches!(cli.command, Some(cli::Command::Optimize { .. })) {
                report::print_json(operation.name(), false, &findings, None, &scan_errors)?;
            } else {
                report::print_plan_json(operation.name(), &findings, &scan_errors)?;
            }
        } else if findings.is_empty() {
            report::print_line(&format!(
                "{} nothing to clean in '{}'",
                "✓".green(),
                operation.name()
            ))?;
        } else {
            report::print_human(&findings)?;
            if actionable {
                report::print_line(&format!(
                    "\n{} no changes made. Re-run with {} to act.",
                    "dry-run".yellow().bold(),
                    "--apply".cyan()
                ))?;
            }
        }
        return Ok(exit_status(&scan_errors));
    }

    if let Some(expected_digest) = cli.expect_digest.as_deref() {
        let fresh_digest = report::plan_digest(operation.name(), &findings);
        if expected_digest != fresh_digest {
            return command_error(
                operation.name(),
                false,
                &findings,
                ctx,
                anyhow::anyhow!(
                    "plan drifted since preview (expected digest {expected_digest}, fresh {fresh_digest}); re-preview before applying"
                ),
            );
        }
    }

    // A plan with nothing to confirm still starts an apply, so it is refused
    // here; an actionable plan is checked after its confirmation below.
    if !actionable && let Err(error) = crate::journal::check_writable(ctx) {
        return command_error(operation.name(), false, &findings, ctx, error);
    }

    if findings.is_empty() {
        if ctx.json {
            let outcome = ops::ApplyOutcome::new(operation.name());
            return print_outcome(operation.name(), &findings, &outcome, ctx);
        } else {
            report::print_line(&format!(
                "{} nothing to clean in '{}'",
                "✓".green(),
                operation.name()
            ))?;
        }
        return Ok(ExitCode::SUCCESS);
    }

    if !ctx.json {
        report::print_human(&findings)?;
    }
    if !actionable {
        return match operation.apply(&findings, ctx) {
            Ok(outcome) => print_outcome(operation.name(), &findings, &outcome, ctx),
            Err(error) => command_error(operation.name(), false, &findings, ctx, error),
        };
    }

    let danger = safety::plan_danger(&findings);
    if let Err(error) = safety::gate(danger, ctx, &findings) {
        return command_error(operation.name(), false, &findings, ctx, error);
    }
    // After the confirmation, so a declined plan creates nothing, and before
    // the apply: a plan whose first attempt could not be journaled never starts.
    if let Err(error) = crate::journal::check_writable(ctx) {
        return command_error(operation.name(), false, &findings, ctx, error);
    }
    match volume::measure_apply(&ctx.home, || operation.apply(&findings, ctx)) {
        Ok(outcome) => print_outcome(operation.name(), &findings, &outcome, ctx),
        Err(error) => command_error(operation.name(), true, &findings, ctx, error),
    }
}

fn run_clean_all(cli: &cli::Cli, ctx: &safety::Ctx) -> Result<ExitCode> {
    if !ctx.json {
        eprintln!("{} scanning all actionable categories…", "devtrim".bold());
        ctx.diagnostic("info", ctx.roots_note());
    }
    let plan = ops::plan_clean_all(ctx, cli.shred);
    let findings = plan.findings();
    run_routed_plan(
        "clean",
        &findings,
        &plan.errors,
        None,
        "nothing actionable to clean",
        cli,
        ctx,
        || ops::apply_clean_all(&plan, ctx),
    )
}

fn run_free(target_bytes: u64, cli: &cli::Cli, ctx: &safety::Ctx) -> Result<ExitCode> {
    if !ctx.json {
        eprintln!(
            "{} planning least-regret cleanup for {}…",
            "devtrim".bold(),
            report::gb(target_bytes)
        );
        ctx.diagnostic("info", ctx.roots_note());
    }
    let plan = free::plan(ctx, target_bytes, cli.shred);
    let findings = plan.findings();
    let shortfall_note = (plan.shortfall_bytes() > 0).then(|| {
        format!(
            "{} selected {} of {} requested ({} shortfall)",
            "note:".yellow(),
            report::gb(plan.selected_bytes),
            report::gb(plan.target_bytes),
            report::gb(plan.shortfall_bytes())
        )
    });
    run_routed_plan(
        "free",
        &findings,
        &plan.errors,
        shortfall_note.as_deref(),
        "nothing actionable to reclaim",
        cli,
        ctx,
        || free::apply(&plan, ctx),
    )
}

/// Shared preview, `--expect-digest`, confirmation gate, journal preflight,
/// and apply driver for multi-category routed commands (`clean` and `free`).
#[allow(
    clippy::too_many_arguments,
    reason = "shared driver keeps multi-category preview/digest/gate/apply invariants identical across clean and free"
)]
fn run_routed_plan<F>(
    operation: &'static str,
    findings: &[report::Finding],
    plan_errors: &[String],
    preview_note: Option<&str>,
    empty_message: &str,
    cli: &cli::Cli,
    ctx: &safety::Ctx,
    apply_fn: F,
) -> Result<ExitCode>
where
    F: FnOnce() -> Result<ops::ApplyOutcome>,
{
    let actionable = findings.iter().any(|f| f.action.is_actionable());
    if !cli.apply {
        if ctx.json {
            report::print_plan_json(operation, findings, plan_errors)?;
        } else if findings.is_empty() {
            report::print_line(&format!("{} {empty_message}", "✓".green()))?;
            for error in plan_errors {
                eprintln!("{} {}", "warn".yellow(), report::terminal_safe(error));
            }
        } else {
            report::print_human(findings)?;
            if let Some(note) = preview_note {
                report::print_line(note)?;
            }
            report::print_line(&format!(
                "\n{} no changes made. Re-run with {} to act.",
                "dry-run".yellow().bold(),
                "--apply".cyan()
            ))?;
            for error in plan_errors {
                eprintln!("{} {}", "warn".yellow(), report::terminal_safe(error));
            }
        }
        return Ok(exit_status(plan_errors));
    }

    if let Some(expected_digest) = cli.expect_digest.as_deref() {
        let fresh_digest = report::plan_digest(operation, findings);
        if expected_digest != fresh_digest {
            return command_error(
                operation,
                false,
                findings,
                ctx,
                anyhow::anyhow!(
                    "{operation} plan drifted since preview (expected digest {expected_digest}, fresh {fresh_digest}); re-preview before applying"
                ),
            );
        }
    }
    if !actionable && let Err(error) = journal::check_writable(ctx) {
        return command_error(operation, false, findings, ctx, error);
    }
    if findings.is_empty() {
        if ctx.json {
            let mut empty_outcome = ops::ApplyOutcome::new(operation);
            empty_outcome.errors.extend_from_slice(plan_errors);
            return print_outcome(operation, findings, &empty_outcome, ctx);
        }
        report::print_line(&format!("{} {empty_message}", "✓".green()))?;
        for error in plan_errors {
            eprintln!("{} {}", "warn".yellow(), report::terminal_safe(error));
        }
        return Ok(exit_status(plan_errors));
    }
    if !ctx.json {
        report::print_human(findings)?;
    }
    let danger = safety::plan_danger(findings);
    if let Err(error) = safety::gate(danger, ctx, findings) {
        return command_error(operation, false, findings, ctx, error);
    }
    if let Err(error) = journal::check_writable(ctx) {
        return command_error(operation, false, findings, ctx, error);
    }
    match volume::measure_apply(&ctx.home, apply_fn) {
        Ok(mut outcome) => {
            outcome.errors.extend_from_slice(plan_errors);
            print_outcome(operation, findings, &outcome, ctx)
        }
        Err(error) => command_error(operation, true, findings, ctx, error),
    }
}

fn print_outcome(
    operation: &str,
    findings: &[report::Finding],
    outcome: &ops::ApplyOutcome,
    ctx: &safety::Ctx,
) -> Result<ExitCode> {
    // A journal failure after a successful mutation keeps the touched summary
    // truthful but must still surface as an error with a nonzero status.
    let mut errors = outcome.errors.clone();
    errors.extend(
        findings
            .iter()
            .filter_map(report::Finding::scan_error)
            .map(str::to_owned),
    );
    errors.extend(ctx.take_journal_errors());
    if ctx.json {
        let results = report::item_results(findings, &ctx.take_apply_results());
        report::print_apply_json(
            operation,
            findings,
            Some(&outcome.summary),
            &results,
            &errors,
        )?;
    } else {
        if errors.is_empty() {
            report::print_summary(&outcome.summary)?;
        } else {
            print_non_success_summary(&outcome.summary)?;
        }
        for error in &errors {
            print_error(error);
        }
    }
    Ok(exit_status(&errors))
}

fn print_non_success_summary(summary: &report::Summary) -> std::io::Result<()> {
    for note in &summary.notes {
        report::print_line(&format!("  {}", report::terminal_safe(note)))?;
    }
    let (marker, status) = if summary.items_touched == 0 {
        ("✗".red().bold(), "failed".red().bold())
    } else {
        ("!".yellow().bold(), "partial".yellow().bold())
    };
    report::print_line(&format!(
        "\n{marker} {} {status}: {}",
        report::terminal_safe(&summary.op),
        report::summary_counts(summary)
    ))?;
    match report::home_volume_line(summary) {
        Some(line) => report::print_line(&report::terminal_safe(&line)),
        None => Ok(()),
    }
}

fn command_error(
    operation: &str,
    applied: bool,
    findings: &[report::Finding],
    ctx: &safety::Ctx,
    error: anyhow::Error,
) -> Result<ExitCode> {
    if ctx.json {
        let errors = [format!("{error:#}")];
        if applied {
            // An apply that stopped partway may already have removed items.
            let results = report::item_results(findings, &ctx.take_apply_results());
            report::print_apply_json(operation, findings, None, &results, &errors)?;
        } else {
            report::print_json(operation, false, findings, None, &errors)?;
        }
        Ok(ExitCode::from(1))
    } else {
        Err(error)
    }
}
