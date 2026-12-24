//! The devtrim commands a report hands over, ready to paste into a shell.

use crate::report::terminal_safe_text;
use crate::safety::{Ctx, RootsOrigin};

/// ` --root '…'` for each folder this run was given with `--root`, so that a
/// command it hands over looks in the same places. Nothing for folders from
/// the configuration or the defaults, which the next run finds by itself.
pub(crate) fn root_flags(ctx: &Ctx) -> Result<String, &'static str> {
    let mut flags = String::new();
    if ctx.roots_origin != RootsOrigin::Flag {
        return Ok(flags);
    }
    for root in &ctx.roots {
        // A missing root can still be relative: anchored now, it names the
        // same folder wherever the command is pasted.
        let absolute =
            std::path::absolute(root).map_err(|_| "cannot resolve an absolute scan root.")?;
        let value = absolute.to_str().ok_or(
            "an explicit scan root is not valid UTF-8. Re-run a category preview with the original roots.",
        )?;
        flags.push_str(" --root ");
        flags.push_str(&shell_argument(value));
    }
    Ok(flags)
}

/// [`root_flags`], or a gap for the reader to fill where a folder cannot be
/// written out: never a command that quietly looks somewhere else.
pub(crate) fn root_flags_or_gap(ctx: &Ctx) -> String {
    root_flags(ctx).unwrap_or_else(|_| " --root …".into())
}

/// The command that previews, and with `--apply` acts on, a category: with
/// `roots` only where that category walks them.
pub(crate) fn clean(category: &str, roots: &str) -> String {
    let walks_roots = crate::ops::all()
        .iter()
        .any(|operation| operation.name() == category && operation.scans_roots());
    let roots = if walks_roots { roots } else { "" };
    format!("devtrim clean {category}{roots}")
}

/// One word for zsh, Bash or a POSIX.1-2024 shell. A character that would act
/// on a terminal or a page instead of showing, such as a line break or a
/// bidirectional override, is written as its bytes.
fn shell_argument(value: &str) -> String {
    if !value.contains('\n') && terminal_safe_text(value) == value {
        return format!("'{}'", value.replace('\'', "'\\''"));
    }
    let mut quoted = String::from("$'");
    for character in value.chars() {
        match character {
            // 3-digit octal keeps following digits literal and prevents GNU Bash 3.2
            // interactive history expansion from closing `$'...'` at `\'` or expanding `!`.
            '\'' => quoted.push_str("\\047"),
            '!' => quoted.push_str("\\041"),
            '\\' => quoted.push_str("\\\\"),
            shown if shown == '"' || shown.escape_debug().nth(1).is_none() => quoted.push(shown),
            hidden => {
                for byte in hidden.encode_utf8(&mut [0; 4]).bytes() {
                    quoted.push_str(&format!("\\{byte:03o}"));
                }
            }
        }
    }
    quoted.push('\'');
    quoted
}
