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

use model::{AppState, ConfirmPhase, GrowthDetails, NavSection, ThemePref, WorkerState};
use rune::AppSpec;
use std::sync::mpsc::TryRecvError;
use tray::TrayAction;
use worker::{WorkerCmd, WorkerMsg};

fn drain_worker(state: &mut AppState) -> bool {
    let mut dirty = false;
    while let WorkerState::Running(worker) = &state.worker {
        // A final ApplyDone can still be queued when the worker exits.
        let msg = match worker.try_recv() {
            Ok(msg) => msg,
            Err(TryRecvError::Empty) => break,
            Err(TryRecvError::Disconnected) => {
                state.worker_stopped();
                if let Some(tray) = &state.tray {
                    tray.update_status(
                        "devtrim",
                        state.locale.text("Worker stopped", "Processo interrompido"),
                    );
                }
                return true;
            }
        };
        dirty = true;
        match msg {
            WorkerMsg::Overview { request, result } => {
                state.show_overview(request, result);
                if let Some(tray) = &state.tray {
                    let (title, summary) = state.tray_status();
                    tray.update_status(&title, &summary);
                }
            }
            WorkerMsg::FreePlan {
                gib,
                shred,
                selection_epoch,
                result,
            } => state.show_free_plan(gib, shred, selection_epoch, result),
            WorkerMsg::Explain { path, result } => state.show_explain(&path, result),
            WorkerMsg::Explorer { dir, result } => state.explorer.finish(dir, result),
            WorkerMsg::Runway { request, growth } => {
                if request == state.overview_request {
                    state.growth = Some(growth);
                }
            }
            WorkerMsg::Growth {
                request,
                snapshots,
                suggest,
            } => {
                if request == state.overview_request {
                    state.growth_details = GrowthDetails::Ready { snapshots, suggest };
                }
            }
            WorkerMsg::Vitals(report) => {
                state.loading_vitals = false;
                state.vitals = Some(report);
            }
            WorkerMsg::History(history) => state.history = Some(history),
            WorkerMsg::Config(Ok(config)) => state.config = Some(config),
            WorkerMsg::Config(Err(error)) => {
                state.status_banner = Some(format!("Config error: {error}"));
            }
            WorkerMsg::ApplyDone {
                operation,
                ok,
                summary,
                detail,
            } => state.finish_apply(operation, ok, summary, detail),
        }
    }
    dirty
}

fn poll(state: &mut AppState, _dt: f64, _tx: &mut rune::Tx) -> bool {
    state.ensure_live_started();

    if !state.frame_saved && matches!(state.worker, WorkerState::Running(_)) {
        state.frame_saved = rune_mac::remember_frame("devtrim-desktop");
    }

    if state.tray.is_none() && matches!(state.worker, WorkerState::Running(_)) {
        state.tray = tray::TrayHandle::start("devtrim");
    }

    let mut dirty = drain_worker(state);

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
                state.invalidate_confirmation();
                state.rescan();
            }
            TrayAction::Free20G => state.ask_free_plan(20, false),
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

    dirty |= state.start_growth_if_visible();
    if let WorkerState::Running(worker) = &state.worker
        && let Some(dir) = state
            .explorer
            .take_request(state.nav == NavSection::Explorer)
        && !worker.send(WorkerCmd::Explorer(dir))
    {
        state.explorer.phase = model::ExplorerPhase::Failed("Worker unavailable.".into());
        dirty = true;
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
        ("overview-dark", |s| {
            scene_fixture(true, NavSection::Overview)(s)
        }),
        ("overview-light", |s| {
            scene_fixture(false, NavSection::Overview)(s)
        }),
        ("categories-dark", |s| {
            scene_fixture(true, NavSection::Categories)(s)
        }),
        ("explorer-dark", |s| {
            scene_fixture(true, NavSection::Explorer)(s)
        }),
        ("growth-dark", |s| {
            scene_fixture(true, NavSection::Growth)(s)
        }),
        ("history-dark", |s| {
            scene_fixture(true, NavSection::History)(s)
        }),
        ("settings-dark", |s| {
            scene_fixture(true, NavSection::Settings)(s)
        }),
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
    fn worker_loss_distinguishes_rejection_unknown_and_a_queued_result() {
        for (accepted, completed, expected) in [
            (false, false, "did not start"),
            (true, false, "outcome unknown"),
            (true, true, "result delivered"),
        ] {
            let mut state = AppState::sample_fixture();
            let (bridge, requests, replies) = worker::WorkerBridge::channels();
            state.worker = WorkerState::Running(bridge);
            state.open_confirm_category("caches");
            if accepted {
                state.dispatch_confirmed_apply();
                assert!(matches!(requests.try_recv(), Ok(WorkerCmd::Apply(_))));
                assert!(!drain_worker(&mut state), "empty channel is still live");
                assert!(matches!(state.confirm, ConfirmPhase::Applying { .. }));
                if completed {
                    replies
                        .send(WorkerMsg::ApplyDone {
                            operation: "caches".into(),
                            ok: true,
                            summary: expected.into(),
                            detail: String::new(),
                        })
                        .unwrap();
                }
                drop(requests);
            } else {
                drop(requests);
                state.dispatch_confirmed_apply();
                assert!(!matches!(state.confirm, ConfirmPhase::Applying { .. }));
            }
            drop(replies);
            assert!(drain_worker(&mut state));
            assert!(
                matches!(&state.confirm, ConfirmPhase::Finished { ok, summary, .. }
                if *ok == completed && summary.contains(expected))
            );
            assert!(matches!(state.worker, WorkerState::Stopped));
            assert!(!drain_worker(&mut state));
        }
    }

    #[test]
    fn growth_walks_once_on_demand_and_discards_a_previous_scans_replies() {
        let mut state = AppState::sample_fixture();
        let (bridge, requests, replies) = worker::WorkerBridge::channels();
        state.worker = WorkerState::Running(bridge);
        state.growth_details = GrowthDetails::Dormant;
        assert!(!state.start_growth_if_visible());
        state.nav = NavSection::Growth;
        assert!(state.start_growth_if_visible());
        assert!(!state.start_growth_if_visible());
        assert!(matches!(
            requests.try_recv(),
            Ok(WorkerCmd::Growth { request: 0 })
        ));
        let previous = state.growth.take().unwrap();
        state.rescan();
        assert!(matches!(
            requests.try_recv(),
            Ok(WorkerCmd::Overview { request: 1, .. })
        ));
        let details = |request| WorkerMsg::Growth {
            request,
            snapshots: worker::Probe::default(),
            suggest: worker::Probe::default(),
        };
        replies
            .send(WorkerMsg::Runway {
                request: 0,
                growth: previous,
            })
            .unwrap();
        replies.send(details(0)).unwrap();
        assert!(drain_worker(&mut state));
        assert!(state.growth.is_none());
        assert!(matches!(state.growth_details, GrowthDetails::Dormant));
        assert!(!state.start_growth_if_visible());

        let current = state.overview.take().unwrap();
        replies
            .send(WorkerMsg::Overview {
                request: 1,
                result: Ok(current),
            })
            .unwrap();
        assert!(drain_worker(&mut state));
        assert!(state.start_growth_if_visible());
        assert!(matches!(
            requests.try_recv(),
            Ok(WorkerCmd::Growth { request: 1 })
        ));
        replies.send(details(1)).unwrap();
        assert!(drain_worker(&mut state));
        assert!(matches!(state.growth_details, GrowthDetails::Ready { .. }));
        assert!(!state.start_growth_if_visible());
    }

    #[test]
    fn headless_overview_renders_all_nav_sections_without_panicking() {
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(
            AppState::sample_fixture(),
            views::view,
            (1180.0, 760.0),
            env,
        );
        for section in NavSection::ALL {
            // `update`, not a write to `rt.state`: a frame re-runs the view only for a change
            // the runtime was told about.
            rt.update(|state, _| state.nav = section);
            rt.frame(1.0 / 60.0);
            let title = rt.elements().into_iter().any(|element| {
                element.role == "heading" && element.text.as_deref() == Some(section.label())
            });
            assert!(title, "{section:?} must be the page on screen");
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

    /// A review opened while an apply runs would replace the Applying state:
    /// the tray could quit mid-apply and a second apply could queue behind it.
    /// A name that is not valid UTF-8 reaches this window with bytes replaced,
    /// so two targets can read alike while the digest binds the real one.
    #[test]
    fn a_plan_holding_a_target_it_cannot_show_exactly_is_not_reviewed() {
        let mut state = AppState::sample_fixture();
        state.open_confirm_category("caches");
        assert!(
            state.confirm.is_open(),
            "positive control: an exact plan opens"
        );

        let mut state = AppState::sample_fixture();
        let overview = state.overview.as_mut().unwrap();
        let cache = overview
            .findings
            .iter_mut()
            .find(|finding| finding.category == "caches")
            .unwrap();
        cache.path_exact = false;
        let plan = free_plan(overview.clone());
        state.open_confirm_category("caches");
        assert!(
            !state.confirm.is_open(),
            "a category review opened over an inexact path"
        );
        state.open_confirm_free(&plan, "10GiB".into(), false);
        assert!(
            !state.confirm.is_open(),
            "a free plan opened over an inexact path"
        );
        assert!(
            state
                .status_banner
                .as_deref()
                .is_some_and(|banner| banner.contains("devtrim CLI")),
            "the refusal must say where to review the plan"
        );

        // A finding with `path_exact == false` and an `exact_target` byte-exact
        // rendering (as produced by `engine::to_finding_item`) CAN be reviewed
        // because every non-UTF-8 byte is rendered explicitly as `\xNN`.
        let mut state = AppState::sample_fixture();
        let cache = state
            .overview
            .as_mut()
            .unwrap()
            .findings
            .iter_mut()
            .find(|finding| finding.category == "caches")
            .unwrap();
        cache.path_exact = false;
        cache.exact_target = Some(devtrim::engine::byte_exact_bytes(b"/tmp/bad\xffname"));
        state.open_confirm_category("caches");
        assert!(
            state.confirm.is_open(),
            "a non-UTF-8 target with a byte-exact rendering must open for review"
        );
        if let ConfirmPhase::Reviewing { targets, .. } = &state.confirm {
            assert!(
                targets.iter().any(|t| t.detail == "\"/tmp/bad\\xffname\""),
                "confirm row must show byte-exact \\xff escape: {targets:?}"
            );
        }

        // A typed command renders with explicit argument boundaries and escapes
        // right-to-left letters to `\u{...}` so no RTL reordering can occur.
        let mut state = AppState::sample_fixture();
        let cache = state
            .overview
            .as_mut()
            .unwrap()
            .findings
            .iter_mut()
            .find(|finding| finding.category == "caches")
            .unwrap();
        cache.action = devtrim::engine::Action::Command {
            program: "docker".into(),
            args: vec![
                "--host".into(),
                "unix:///tmp/\u{5d0}\u{5d1}/\u{5d2}.sock".into(),
            ],
        };
        let command_plan = devtrim::engine::FreePlanSnapshot {
            findings: state.overview.as_ref().unwrap().findings.clone(),
            ..plan.clone()
        };
        state.open_confirm_category("caches");
        assert!(
            state.confirm.is_open(),
            "byte-exact command row with escaped RTL opens safely"
        );
        if let ConfirmPhase::Reviewing { targets, .. } = &state.confirm {
            assert!(
                targets.iter().any(|t| {
                    t.detail
                        == "argv: [\"docker\", \"--host\", \"unix:///tmp/\\u{5d0}\\u{5d1}/\\u{5d2}.sock\"]"
                }),
                "command row must use explicit byte-exact argv boundaries: {targets:?}"
            );
        }
        state.confirm = ConfirmPhase::Closed;
        state.open_confirm_free(&command_plan, "10GiB".into(), false);
        assert!(
            state.confirm.is_open(),
            "free plan with byte-exact command row opens safely"
        );

        // Labels with right-to-left letters are also rendered byte-exact ASCII.
        let mut state = AppState::sample_fixture();
        state
            .overview
            .as_mut()
            .unwrap()
            .findings
            .iter_mut()
            .find(|finding| finding.category == "caches")
            .unwrap()
            .label = "builder \u{627}\u{628}".into();
        state.open_confirm_category("caches");
        assert!(
            state.confirm.is_open(),
            "byte-exact label with escaped RTL opens safely"
        );
        if let ConfirmPhase::Reviewing { targets, .. } = &state.confirm {
            assert!(
                targets
                    .iter()
                    .any(|t| t.label == "builder \\u{627}\\u{628}"),
                "label must escape RTL to \\u{{...}}: {targets:?}"
            );
        }
    }

    #[test]
    fn nothing_opens_over_an_apply_or_another_dialog() {
        let applying = || ConfirmPhase::Applying {
            operation: "caches".into(),
            title: "Clean caches".into(),
            plan_digest: "a".repeat(64),
            total_bytes: 1,
        };
        let mut state = AppState::sample_fixture();
        let plan = free_plan(state.overview.clone().unwrap());

        state.confirm = applying();
        state.open_confirm_category("caches");
        assert!(
            matches!(state.confirm, ConfirmPhase::Applying { .. }),
            "a category review must not replace an apply in flight"
        );
        state.open_confirm_free(&plan, "10GiB".into(), false);
        assert!(
            matches!(state.confirm, ConfirmPhase::Applying { .. }),
            "an arriving free plan must not replace an apply in flight"
        );

        state.confirm = ConfirmPhase::Closed;
        state.open_confirm_category("caches");
        state.open_confirm_free(&plan, "10GiB".into(), false);
        assert!(
            matches!(&state.confirm, ConfirmPhase::Reviewing { operation, .. } if operation == "caches"),
            "an arriving free plan must not replace the review on screen"
        );

        state.confirm = ConfirmPhase::Closed;
        state.open_confirm_free(&plan, "10GiB".into(), false);
        assert!(
            matches!(&state.confirm, ConfirmPhase::Reviewing { operation, .. } if operation == "free"),
            "positive control: with nothing open the free plan opens"
        );
    }

    /// A bidirectional override, a newline and a terminal escape, as a file
    /// name on disk or a line in the journal may hold them.
    const HOSTILE: &str = "\u{202e}gpj.exe\nsecond row\u{1b}[2J";

    fn taint(text: &mut String) {
        text.push_str(HOSTILE);
    }

    fn taint_finding(finding: &mut devtrim::engine::FindingItem) {
        taint(&mut finding.label);
        taint(&mut finding.note);
        for field in [
            &mut finding.path,
            &mut finding.rebuild_hint,
            &mut finding.project,
        ] {
            taint(field.get_or_insert_default());
        }
    }

    /// The sample state with hostile text in every field that comes from the
    /// scanned disk, the journal, the config file or an error.
    fn hostile_state() -> AppState {
        let mut state = AppState::sample_fixture();
        state.status_banner = Some(format!("Scan failed: {HOSTILE}"));
        let overview = state.overview.as_mut().unwrap();
        overview.findings.iter_mut().for_each(taint_finding);
        overview.errors.push(HOSTILE.into());
        let GrowthDetails::Ready { snapshots, suggest } = &mut state.growth_details else {
            panic!("sample growth details missing");
        };
        snapshots.items.iter_mut().for_each(taint_finding);
        suggest.items = overview.findings.clone();
        let history = state.history.as_mut().unwrap();
        for entry in &mut history.entries {
            taint(&mut entry.op);
            taint(&mut entry.action);
            for field in [&mut entry.target, &mut entry.status, &mut entry.error] {
                taint(field.get_or_insert_default());
            }
        }
        history.errors.push(HOSTILE.into());
        let config = state.config.as_mut().unwrap();
        taint(&mut config.roots_note);
        taint(&mut config.journal_path);
        config.roots.iter_mut().for_each(taint);
        config.protect.iter_mut().for_each(taint);
        state.explorer.dir.push(HOSTILE);
        let model::ExplorerPhase::Ready(listing) = &mut state.explorer.phase else {
            panic!("expected a populated Explorer fixture");
        };
        for entry in &mut listing.entries {
            taint(&mut entry.name);
            taint(&mut entry.path);
        }
        state.selected_finding = Some(0);
        state.explain = Some(devtrim::engine::ExplainSnapshot {
            path: HOSTILE.into(),
            builtin_protected: false,
            builtin_reason: Some(HOSTILE.into()),
            config_protected: Some(HOSTILE.into()),
            project_keep: Some(HOSTILE.into()),
            project_keep_unknown: false,
            offers: Vec::new(),
            errors: vec![HOSTILE.into()],
        });
        // Tool output and probe errors reach this list unescaped.
        let mut vitals = devtrim::engine::load_status();
        vitals
            .unavailable
            .push(format!("disk: unexpected df row: {HOSTILE}"));
        state.vitals = Some(vitals);
        state.loading_vitals = false;
        state
    }

    /// Every text and accessibility label on screen that would reorder or
    /// break as drawn. The apply result shows CLI output as lines, so a line
    /// break is its layout and only the other characters count there.
    fn drawn_raw(rt: &Runtime<AppState>, screen: &str) -> Vec<String> {
        let unsafe_to_draw = |character: char| {
            character.is_control()
                || matches!(
                    character,
                    '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
                )
        };
        rt.elements()
            .into_iter()
            // The page just left stays listed while it fades out; it was judged on its own turn.
            .filter(|element| !element.exiting)
            .flat_map(|element| {
                let lines = element.key.as_deref() == Some("apply-result-detail");
                [element.text, element.label]
                    .into_iter()
                    .flatten()
                    .filter(move |text| {
                        text.chars().any(|character| {
                            unsafe_to_draw(character) && !(lines && character == '\n')
                        })
                    })
            })
            .map(|text| format!("{screen}: {text:?}"))
            .collect()
    }

    /// Rune reorders text after a bidirectional override and breaks a line at
    /// a newline, so a name drawn raw can show a confirmation row that is not
    /// the target it stands for. No screen and no dialog may draw one.
    #[test]
    fn no_screen_draws_a_hostile_name_raw() {
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(hostile_state(), views::view, (1180.0, 760.0), env);
        let mut raw = Vec::new();
        for section in NavSection::ALL {
            rt.update(|state, _| state.nav = section);
            rt.frame(1.0 / 60.0);
            raw.extend(drawn_raw(&rt, section.label()));
        }

        rt.update(|state, _| {
            state.nav = NavSection::Overview;
            state.open_confirm_category("caches");
        });
        rt.frame(1.0 / 60.0);
        // Only the dialog's own target rows: the page behind it lists the same name.
        let reviewed: Vec<String> = rt
            .elements()
            .into_iter()
            .filter(|element| {
                element
                    .key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("confirm-target-path-"))
            })
            .filter_map(|element| element.text)
            .collect();
        raw.extend(drawn_raw(&rt, "review dialog"));

        rt.update(|state, _| {
            state.confirm = ConfirmPhase::Applying {
                operation: HOSTILE.into(),
                title: HOSTILE.into(),
                plan_digest: "a".repeat(64),
                total_bytes: 1,
            };
        });
        rt.frame(1.0 / 60.0);
        raw.extend(drawn_raw(&rt, "applying dialog"));

        for ok in [true, false] {
            rt.update(|state, _| {
                state.confirm = ConfirmPhase::Finished {
                    operation: HOSTILE.into(),
                    ok,
                    summary: HOSTILE.into(),
                    detail: format!("{{\n  \"target\": \"{HOSTILE}\"\n}}"),
                };
            });
            rt.frame(1.0 / 60.0);
            raw.extend(drawn_raw(&rt, "result dialog"));
        }
        assert!(raw.is_empty(), "drawn raw:\n{}", raw.join("\n"));
        assert!(
            reviewed
                .iter()
                .any(|text| text.contains("\\u{202e}gpj.exe\\nsecond row\\u{1b}[2J")),
            "positive control: the hostile name must reach a target row of the review dialog, escaped: {reviewed:?}"
        );
    }

    /// The CLI prints the reason after the whole plan. The dialog cut that output
    /// at 480 characters, so a refused apply showed the plan and no reason.
    #[test]
    fn a_refused_apply_says_why() {
        let findings = "{\"label\":\"cache\"},".repeat(100);
        let stdout = format!(
            "{{\"operation\":\"caches\",\"applied\":true,\"findings\":[{}],\"results\":[\
             {{\"finding\":0,\"path\":\"/a\",\"status\":\"ok\"}},\
             {{\"finding\":1,\"path\":\"/b\",\"status\":\"error\",\"error\":\"in use\"}},\
             {{\"finding\":2,\"status\":\"not_attempted\"}}],\"errors\":[\"plan drifted\"]}}",
            findings.trim_end_matches(',')
        );
        assert_eq!(
            worker::apply_detail(&stdout, "unused"),
            "plan drifted\nerror: /b: in use\nnot attempted: (command)"
        );
        let forged = r#"{"results":[{"path":"/a\nerror: /b","status":"error","error":"x\ny"}],"errors":["e\nf"]}"#;
        assert_eq!(
            worker::apply_detail(forged, ""),
            r"e\nf
error: /a\nerror: /b: x\ny",
            "a name with a line break is one row"
        );
        assert_eq!(worker::apply_detail("not JSON", ""), "not JSON");
        assert_eq!(worker::apply_detail("not JSON", "killed"), "killed");
    }

    /// The list of what did not finish was cut at 480 characters, so a long one
    /// hid the items after the first few.
    #[test]
    fn the_last_unfinished_item_can_be_scrolled_to() {
        let mut state = AppState::sample_fixture();
        let detail: Vec<_> = (1..=500).map(|n| format!("error: /c/{n}: busy")).collect();
        state.confirm = ConfirmPhase::Finished {
            operation: "caches".into(),
            ok: false,
            summary: "500 items did not finish".into(),
            detail: detail.join("\n"),
        };
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(state, views::view, (1180.0, 760.0), env);
        rt.frame(1.0 / 60.0);
        rt.update(|_, tx| tx.scroll_to_instant("apply-result-list", 0.0, f32::MAX));
        rt.frame(1.0 / 60.0);
        let shown = |key: &str| {
            let mut elements = rt.elements().into_iter();
            elements.find(|element| element.key.as_deref() == Some(key))
        };
        let lines = shown("apply-result-detail").unwrap();
        assert!(lines.text.unwrap().ends_with("/c/500: busy"));
        let list = shown("apply-result-list").expect("the list scrolls");
        let bottom = |rect: [f32; 4]| rect[1] + rect[3];
        assert!(bottom(lines.rect) <= bottom(list.rect) && bottom(list.rect) < 760.0);
    }

    /// A reply that is late, or about something no longer selected, must not
    /// change what the window says about the disk.
    #[test]
    fn a_stale_reply_changes_nothing() {
        let mut state = AppState::sample_fixture();
        let overview = state.overview.clone().unwrap();
        state.overview_request = 2;
        state.loading_overview = true;
        state.show_overview(1, Ok(overview.clone()));
        assert!(state.loading_overview, "an older scan ended the newer one");

        let explained = |path: &str| {
            Ok(devtrim::engine::ExplainSnapshot {
                path: path.into(),
                builtin_protected: false,
                builtin_reason: None,
                config_protected: None,
                project_keep: None,
                project_keep_unknown: false,
                offers: Vec::new(),
                errors: Vec::new(),
            })
        };
        let path = |index: usize| overview.findings[index].path.clone().unwrap();
        state.select_finding(Some(1));
        state.show_explain(path(0).as_ref(), explained(&path(0)));
        assert!(state.explain.is_none(), "an answer about another finding");
        state.show_explain(path(1).as_ref(), explained(&path(1)));
        assert!(state.explain.is_some(), "positive control: its own answer");
        state.select_finding(Some(2));
        assert!(state.explain.is_none(), "the previous finding's answer");

        state.show_overview(2, Ok(overview.clone()));
        assert!(!state.loading_overview);
        assert!(state.finding().is_none(), "a row of the previous list");

        state.show_overview(2, Err("disk went away".into()));
        state.open_confirm_category("caches");
        assert!(!state.confirm.is_open(), "a list older than a failed scan");

        let (bridge, asked, _replies) = worker::WorkerBridge::channels();
        state.worker = WorkerState::Running(bridge);
        state.ask_free_plan(10, false);
        state.ask_free_plan(10, false);
        assert_eq!(asked.try_iter().count(), 1, "a second click, a second scan");
        state.show_free_plan(
            10,
            false,
            state.selection_epoch - 1,
            Ok(free_plan(overview)),
        );
        assert!(!state.confirm.is_open(), "a plan for another selection");
        state.ask_free_plan(10, false);
        assert_eq!(asked.try_iter().count(), 1, "the button works again");
    }

    fn free_plan(overview: devtrim::engine::OverviewSnapshot) -> devtrim::engine::FreePlanSnapshot {
        devtrim::engine::FreePlanSnapshot {
            target_bytes: 1,
            selected_bytes: 1,
            total_available_bytes: 1,
            shortfall_bytes: 0,
            plan_danger: 2,
            plan_digest: "b".repeat(64),
            findings: overview.findings,
            errors: Vec::new(),
        }
    }

    /// No earlier sample, or a probe that failed, is not good news.
    #[test]
    fn missing_data_never_reads_as_good_news() {
        let text_on = |state: AppState, nav: NavSection| {
            let env = Env {
                system_dark: true,
                scale: 2.0,
            };
            let mut rt = Runtime::new(state, views::view, (1180.0, 760.0), env);
            rt.update(|state, _| state.nav = nav);
            rt.frame(1.0 / 60.0);
            let texts = rt.elements().into_iter().filter_map(|element| element.text);
            texts.collect::<Vec<_>>().join("\n")
        };
        let measured = |burn: Option<i64>| {
            let mut state = AppState::sample_fixture();
            let growth = state.growth.as_mut().unwrap();
            growth.days_until_full = None;
            growth.daily_burn_bytes = burn;
            growth.free_delta_bytes = burn;
            state
        };
        assert!(text_on(measured(None), NavSection::Overview).contains("Runway not measured"));
        assert!(text_on(measured(Some(-5)), NavSection::Overview).contains("Runway stable"));
        assert!(text_on(measured(None), NavSection::Growth).contains("No rate yet"));
        let mut first = measured(None);
        first.growth.as_mut().unwrap().baseline_ts = None;
        assert!(text_on(first, NavSection::Growth).contains("No earlier sample"));

        let full = || {
            let mut state = measured(Some(1 << 30));
            state.growth.as_mut().unwrap().current.free_bytes = 0;
            state
        };
        assert!(text_on(full(), NavSection::Overview).contains("~0.0 days runway"));
        assert!(text_on(full(), NavSection::Growth).contains("~0.0 days until full"));

        for nav in [NavSection::Overview, NavSection::Categories] {
            let mut failed = AppState::sample_fixture();
            assert!(failed.tray_status().1.contains("reclaimable"));
            failed.show_overview(failed.overview_request, Err("disk went away".into()));
            assert_eq!(failed.tray_status().1, "Last scan failed");
            let page = text_on(failed, nav);
            assert!(page.contains("disk went away") && page.contains("Rescan to try again"));
            assert!(page.contains("Disk not measured") && !page.contains("Scanning"));
        }

        // A plan says what it leaves out before anyone confirms it.
        let mut short = AppState::sample_fixture();
        let mut plan = free_plan(short.overview.clone().unwrap());
        plan.selected_bytes = 3 << 30;
        plan.shortfall_bytes = 7 << 30;
        plan.errors = vec!["caches: unreadable".into(), "docker: no answer".into()];
        short.open_confirm_free(&plan, "10GiB".into(), false);
        let review = text_on(short, NavSection::Overview);
        for said in ["3.0 GB of the 10GiB", "caches: unreadable (and 1 more)"] {
            assert!(review.contains(said), "{said}: {review}");
        }
        let mut nothing = AppState::sample_fixture();
        plan.findings.clear();
        nothing.open_confirm_free(&plan, "10GiB".into(), false);
        assert!(!nothing.confirm.is_open());
        assert!(text_on(nothing, NavSection::Overview).contains("caches: unreadable"));

        let mut failed = AppState::sample_fixture();
        let GrowthDetails::Ready { snapshots, .. } = &mut failed.growth_details else {
            panic!("sample growth details missing");
        };
        snapshots.errors.push("tmutil failed".into());
        let history = failed.history.as_mut().unwrap();
        history.entries.clear();
        history.errors.push("unreadable journal".into());
        let growth = text_on(failed, NavSection::Growth);
        assert!(growth.contains("tmutil failed") && !growth.contains("snapshots reported"));

        let mut failed = AppState::sample_fixture();
        let history = failed.history.as_mut().unwrap();
        history.entries.clear();
        history.errors.push("unreadable journal".into());
        let history = text_on(failed, NavSection::History);
        assert!(history.contains("unreadable journal") && !history.contains("No recorded"));
    }

    #[test]
    fn portuguese_locale_renders_all_nav_sections_without_panicking() {
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut initial = AppState::sample_fixture();
        initial.locale = devtrim::engine::Locale::PtBr;
        let mut rt = Runtime::new(initial, views::view, (1180.0, 760.0), env);
        for section in NavSection::ALL {
            rt.update(|state, _| state.nav = section);
            rt.frame(1.0 / 60.0);
            let title = rt.elements().into_iter().any(|element| {
                element.role == "heading"
                    && element.text.as_deref()
                        == Some(section.label_for(devtrim::engine::Locale::PtBr))
            });
            assert!(title, "{section:?} must render its pt-BR heading");
        }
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
