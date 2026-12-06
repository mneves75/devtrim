//! `devtrim-desktop`: Native GPU-rendered macOS Desktop & Menu Bar companion
//! for `devtrim`, built on `anomalyco/rune` + `rune-kit` + `rune-mac`.

#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        reason = "test assertions fail by panicking"
    )
)]

mod model;
mod tray;
mod views;
mod worker;

use devtrim::engine::format_bytes;
use model::{AppState, ConfirmPhase, NavSection, ThemePref};
use rune::AppSpec;
use tray::TrayAction;
use worker::WorkerMsg;

fn poll(state: &mut AppState, _dt: f64, _tx: &mut rune::Tx) -> bool {
    let mut dirty = false;

    state.ensure_live_started();

    if !state.frame_saved && state.worker.is_some() {
        state.frame_saved = rune_mac::remember_frame("devtrim-desktop");
    }

    if state.tray.is_none() && state.worker.is_some() {
        state.tray = tray::TrayHandle::start("devtrim");
    }

    // Drain background worker messages without blocking the UI thread.
    let mut pending = Vec::new();
    if let Some(worker) = &state.worker {
        while let Some(msg) = worker.try_recv() {
            pending.push(msg);
        }
    }
    for msg in pending {
        dirty = true;
        match msg {
            WorkerMsg::Overview(Ok(overview)) => {
                state.loading_overview = false;
                if let Some(tray) = &state.tray
                    && let Some(disk) = &overview.disk
                {
                    tray.update_status(
                        &format!("{} free", format_bytes(disk.available_bytes)),
                        &format_bytes(overview.actionable_bytes),
                    );
                }
                state.overview = Some(overview);
            }
            WorkerMsg::Overview(Err(error)) => {
                state.loading_overview = false;
                state.status_banner = Some(format!("Scan failed: {error}"));
            }
            WorkerMsg::FreePlan {
                size_label,
                shred,
                selection_epoch,
                result: Ok(plan),
            } => {
                if selection_epoch == state.selection_epoch
                    && !matches!(state.confirm, ConfirmPhase::Applying { .. })
                {
                    state.open_confirm_free(&plan, size_label, shred);
                    state.free_plan = Some(plan);
                }
            }
            WorkerMsg::FreePlan {
                size_label,
                shred: _,
                selection_epoch,
                result: Err(error),
            } => {
                if selection_epoch == state.selection_epoch {
                    state.status_banner =
                        Some(format!("Cannot build Free {size_label} plan: {error}"));
                }
            }
            WorkerMsg::Explain(Ok(explain)) => state.explain = Some(explain),
            WorkerMsg::Explain(Err(error)) => {
                state.status_banner = Some(format!("Explain failed: {error}"));
            }
            WorkerMsg::Explorer { dir, result } => {
                state.loading_explorer = false;
                state.explorer_dir = dir;
                match result {
                    Ok(listing) => {
                        state.explorer_entries = listing.entries;
                        state.explorer_unread = listing.unread_entries;
                    }
                    Err(error) => {
                        state.explorer_unread = 0;
                        state.status_banner = Some(format!("Explorer error: {error}"));
                    }
                }
            }
            WorkerMsg::Growth {
                growth,
                snapshots,
                suggest,
            } => {
                state.loading_growth = false;
                state.snapshots = snapshots;
                state.suggest = suggest;
                match growth {
                    Ok(report) => state.growth = Some(report),
                    Err(error) => state.status_banner = Some(format!("Growth error: {error}")),
                }
            }
            WorkerMsg::Vitals(report) => {
                state.loading_vitals = false;
                state.vitals = Some(report);
            }
            WorkerMsg::History(Ok(history)) => state.history = Some(history),
            WorkerMsg::History(Err(error)) => {
                state.status_banner = Some(format!("History error: {error}"));
            }
            WorkerMsg::Config(Ok(config)) => state.config = Some(config),
            WorkerMsg::Config(Err(error)) => {
                state.status_banner = Some(format!("Config error: {error}"));
            }
            WorkerMsg::ApplyDone {
                operation,
                ok,
                summary,
                detail,
            } => {
                state.confirm = ConfirmPhase::Finished {
                    operation,
                    ok,
                    summary,
                    detail,
                };
            }
        }
    }

    // Handle native macOS menu bar tray actions.
    let mut tray_actions = Vec::new();
    if let Some(tray) = &state.tray {
        while let Some(action) = tray.try_recv() {
            tray_actions.push(action);
        }
    }
    for action in tray_actions {
        dirty = true;
        match action {
            TrayAction::Activate => state.nav = NavSection::Overview,
            TrayAction::Rescan => {
                if state.worker.is_some() {
                    state.loading_overview = true;
                    state.invalidate_confirmation();
                    let roots = state.roots.clone();
                    let shred = state.shred_preview;
                    if let Some(worker) = &state.worker {
                        worker.request_overview(roots, shred);
                    }
                }
            }
            TrayAction::Free20G => {
                if let Some(worker) = &state.worker {
                    worker.request_free_plan(
                        state.roots.clone(),
                        20 * 1024 * 1024 * 1024,
                        "20GiB".into(),
                        false,
                        state.selection_epoch,
                    );
                }
            }
            TrayAction::OpenExplorer => state.nav = NavSection::Explorer,
            TrayAction::OpenGrowth => state.nav = NavSection::Growth,
            TrayAction::Quit => {
                if matches!(state.confirm, ConfirmPhase::Applying { .. }) {
                    state.status_banner = Some(
                        "Cannot quit while an apply is running; wait for completion first.".into(),
                    );
                } else {
                    std::process::exit(0);
                }
            }
        }
    }

    dirty
}

fn scene_fixture(dark: bool, nav: NavSection) -> impl Fn(&mut AppState) {
    move |s: &mut AppState| {
        *s = AppState::sample_fixture();
        s.theme = if dark {
            ThemePref::Dark
        } else {
            ThemePref::Light
        };
        s.nav = nav;
    }
}

fn main() {
    let mut spec = AppSpec::new("devtrim", (1180.0, 760.0), AppState::new_live, views::view);
    spec.poll = Some(poll);
    spec.scenes = &[
        ("overview-dark", |s| scene_fixture(true, NavSection::Overview)(s)),
        ("overview-light", |s| scene_fixture(false, NavSection::Overview)(s)),
        ("categories-dark", |s| scene_fixture(true, NavSection::Categories)(s)),
        ("explorer-dark", |s| scene_fixture(true, NavSection::Explorer)(s)),
        ("growth-dark", |s| scene_fixture(true, NavSection::Growth)(s)),
        ("history-dark", |s| scene_fixture(true, NavSection::History)(s)),
        ("settings-dark", |s| scene_fixture(true, NavSection::Settings)(s)),
        ("confirm-trash", |s| {
            scene_fixture(true, NavSection::Overview)(s);
            s.open_confirm_category("caches");
        }),
        ("confirm-danger9", |s| {
            scene_fixture(true, NavSection::Overview)(s);
            s.shred_preview = true;
            s.open_confirm_category("artifacts");
        }),
    ];
    rune::run(spec);
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    #[test]
    fn headless_overview_renders_all_nav_sections_without_panicking() {
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(AppState::sample_fixture(), views::view, (1180.0, 760.0), env);
        for section in NavSection::ALL {
            rt.state.nav = section;
            rt.frame(1.0 / 60.0);
        }
    }

    #[test]
    fn selection_change_invalidates_open_confirmation_review() {
        let mut state = AppState::sample_fixture();
        state.open_confirm_category("caches");
        assert!(state.confirm.is_open());
        assert!(state.confirm.can_confirm(state.selection_epoch));

        state.toggle_shred_preview();
        assert!(
            !state.confirm.is_open(),
            "toggling shred mode must invalidate an open confirmation modal"
        );
    }

    #[test]
    fn danger_nine_or_shred_requires_exact_typed_gb_before_confirm_unlocks() {
        let mut state = AppState::sample_fixture();
        state.shred_preview = true;
        state.open_confirm_category("artifacts");
        assert!(state.confirm.is_open());
        assert!(
            !state.confirm.can_confirm(state.selection_epoch),
            "danger >= 9 plan must block Confirm until exact whole GB is typed"
        );

        let expected_gb = (11_600_000_000u64 / 1_073_741_824).to_string();
        if let ConfirmPhase::Reviewing { typed_input, .. } = &mut state.confirm {
            **typed_input = rune::TextEdit::new("999");
        }
        assert!(
            !state.confirm.can_confirm(state.selection_epoch),
            "wrong typed GB must remain blocked"
        );

        if let ConfirmPhase::Reviewing { typed_input, .. } = &mut state.confirm {
            **typed_input = rune::TextEdit::new(expected_gb);
        }
        assert!(
            state.confirm.can_confirm(state.selection_epoch),
            "exact typed GB must unlock Confirm"
        );
    }

    #[test]
    fn apply_subprocess_argv_always_binds_expect_digest_and_capability_flags() {
        let req = worker::ApplyRequest {
            operation: "caches".into(),
            size_arg: None,
            plan_digest: "a".repeat(64),
            danger: 3,
            shred: false,
            roots: vec!["/Users/dev/Projects".into()],
        };
        let argv = worker::build_apply_argv(&req);
        assert_eq!(
            argv,
            vec![
                "clean",
                "caches",
                "--apply",
                "-y",
                "--expect-digest",
                &"a".repeat(64),
                "--json",
                "--root",
                "/Users/dev/Projects",
            ]
        );

        let shred_req = worker::ApplyRequest {
            operation: "free".into(),
            size_arg: Some("10GiB".into()),
            plan_digest: "b".repeat(64),
            danger: 9,
            shred: true,
            roots: Vec::new(),
        };
        let shred_argv = worker::build_apply_argv(&shred_req);
        assert_eq!(
            shred_argv,
            vec![
                "free",
                "10GiB",
                "--apply",
                "--yolo",
                "--shred",
                "--expect-digest",
                &"b".repeat(64),
                "--json",
            ]
        );
    }
}
