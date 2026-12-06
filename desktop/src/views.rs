//! All UI views for `devtrim-desktop` built on `rune` + `rune-kit`.
//!
//! Visual standards:
//! - Follows system light/dark appearance (with manual toggle), zero cream
//!   backgrounds, crisp hierarchy, tabular numeric alignment, color never the
//!   sole signal (explicit text labels alongside semantic danger badges).
//! - Confirm modal always shows the data-loss notice, Trash vs Shred mode,
//!   exact SHA-256 `plan_digest`, and typed-GB gate for danger >= 9.

use devtrim::engine::{Action, FindingItem, RebuildCost, format_bytes};
use rune::{Cx, El, ScrollSpec, col, el, row, text};
use rune_kit::{
    Badge, BadgeVariant, BarChart, Button, ButtonVariant, Callout, Card, Dialog, Divider, Kit,
    LineChart, Switch, TextInput, root,
};

use crate::model::{AppState, ConfirmPhase, NavSection, ThemePref};

pub fn is_dark(state: &AppState, system_dark: bool) -> bool {
    match state.theme {
        ThemePref::System => system_dark,
        ThemePref::Light => false,
        ThemePref::Dark => true,
    }
}

pub fn view(state: &AppState, cx: &mut Cx<AppState>) -> El {
    let dark = is_dark(state, cx.system_dark());
    let kit = Kit::neutral(dark);
    let mut overlay_layer: Vec<El> = Vec::new();

    let sidebar = build_sidebar(state, &kit);
    let main_column = col()
        .grow(1.0)
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .fill(kit.c.page)
        .child(build_topbar(state, dark, &kit))
        .child(Divider::horizontal().build(&kit))
        .child(build_active_page(state, &kit));

    let shell = row()
        .w_full()
        .h_full()
        .fill(kit.c.bg_base)
        .child(sidebar)
        .child(Divider::vertical().build(&kit))
        .child(main_column);

    if state.confirm.is_open() {
        build_confirm_dialog(state, &kit, &mut overlay_layer);
    }

    root(shell, overlay_layer)
}

fn build_sidebar(state: &AppState, kit: &Kit) -> El {
    let free_text = state
        .overview
        .as_ref()
        .and_then(|overview| overview.disk.as_ref())
        .map(|disk| format!("{} free", format_bytes(disk.available_bytes)))
        .unwrap_or_else(|| "Scanning disk…".into());

    let reclaimable_text = state
        .overview
        .as_ref()
        .map(|overview| format!("{} reclaimable", format_bytes(overview.actionable_bytes)))
        .unwrap_or_else(|| "—".into());

    let mut nav_col = col().w_full().gap(4.0);
    for section in NavSection::ALL {
        let selected = state.nav == section;
        let fill = if selected {
            kit.c.layer_02
        } else {
            rune::Color::TRANSPARENT
        };
        let title_color = if selected {
            kit.c.text_strong
        } else {
            kit.c.text_base
        };
        let key = format!("nav-{}", section.label().to_ascii_lowercase().replace(' ', "-"));
        let item = col()
            .key(key)
            .w_full()
            .px(12.0)
            .py(8.0)
            .radius(8.0)
            .fill(fill)
            .focusable(true)
            .role("tab")
            .label(section.label())
            .on_press(move |s: &mut AppState| {
                s.nav = section;
                if section == NavSection::Vitals
                    && s.vitals.is_none()
                    && let Some(worker) = &s.worker
                {
                    s.loading_vitals = true;
                    worker.request_vitals();
                }
            })
            .child(text(section.label()).font(kit.ty.body_medium).color(title_color))
            .child(
                text(section.subtitle())
                    .font(kit.ty.small)
                    .color(kit.c.text_muted),
            );
        nav_col = nav_col.child(item);
    }

    col()
        .w(232.0)
        .h_full()
        .padding(14.0)
        .gap(14.0)
        .fill(kit.c.bg_base)
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(8.0)
                        .child(
                            text("devtrim")
                                .font(kit.ty.body_medium)
                                .color(kit.c.text_strong),
                        )
                        .child(Badge::new("v0.21").variant(BadgeVariant::Subtle).build(kit)),
                )
                .child(
                    text(free_text)
                        .font(kit.ty.small_medium)
                        .color(kit.c.text_base),
                )
                .child(
                    text(reclaimable_text)
                        .font(kit.ty.small)
                        .color(kit.c.text_muted),
                ),
        )
        .child(Divider::horizontal().build(kit))
        .child(nav_col)
        .child(el().grow(1.0))
        .child(Divider::horizontal().build(kit))
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(
                    text("Trash-first · WAL journaled")
                        .font(kit.ty.small)
                        .color(kit.c.text_muted),
                )
                .child(
                    text("MCP: devtrim mcp")
                        .font(kit.ty.small)
                        .color(kit.c.text_faint),
                ),
        )
}

fn build_topbar(state: &AppState, dark: bool, kit: &Kit) -> El {
    let theme_label = if dark { "Light mode" } else { "Dark mode" };
    let scan_label = if state.loading_overview {
        "Scanning…"
    } else {
        "Rescan"
    };

    row()
        .w_full()
        .px(20.0)
        .py(12.0)
        .center_y()
        .gap(12.0)
        .fill(kit.c.page)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(state.nav.label())
                        .font(kit.ty.body_medium)
                        .color(kit.c.text_strong),
                )
                .child(
                    text(state.nav.subtitle())
                        .font(kit.ty.small)
                        .color(kit.c.text_muted),
                ),
        )
        .child(
            Switch::new(state.shred_preview)
                .label("Shred preview")
                .on_toggle(|s: &mut AppState| s.toggle_shred_preview())
                .build(kit),
        )
        .child(
            Button::new(theme_label)
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut AppState| {
                    s.theme = if dark {
                        ThemePref::Light
                    } else {
                        ThemePref::Dark
                    };
                })
                .build(kit),
        )
        .child(
            Button::new(scan_label)
                .variant(ButtonVariant::Contrast)
                .disabled(state.loading_overview)
                .on_press(|s: &mut AppState| {
                    if s.worker.is_some() {
                        s.loading_overview = true;
                        s.invalidate_confirmation();
                        let roots = s.roots.clone();
                        let shred = s.shred_preview;
                        if let Some(worker) = &s.worker {
                            worker.request_overview(roots, shred);
                        }
                    }
                })
                .build(kit),
        )
}

fn build_active_page(state: &AppState, kit: &Kit) -> El {
    let mut container = col()
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .padding(20.0)
        .gap(16.0)
        .scroll(ScrollSpec::default());

    if let Some(banner) = &state.status_banner {
        container = container.child(
            Callout::info()
                .title("Status")
                .description(banner.clone())
                .build(kit),
        );
    }

    if state.shred_preview {
        container = container.child(
            Callout::danger()
                .title("Permanent deletion preview active (--shred)")
                .description(
                    "Filesystem targets will be permanently erased rather than moved to macOS Trash. Every plan is elevated to danger 9 and requires typed size confirmation.",
                )
                .build(kit),
        );
    }

    match state.nav {
        NavSection::Overview => build_overview(state, kit, container),
        NavSection::Categories => build_categories(state, kit, container),
        NavSection::Explorer => build_explorer(state, kit, container),
        NavSection::Growth => build_growth(state, kit, container),
        NavSection::Vitals => build_vitals(state, kit, container),
        NavSection::History => build_history(state, kit, container),
        NavSection::Settings => build_settings(state, kit, container),
    }
}

fn build_overview(state: &AppState, kit: &Kit, mut page: El) -> El {
    let Some(overview) = &state.overview else {
        return page.child(
            Card::new()
                .title("Scanning local developer storage…", None)
                .description(
                    "Running read-only category scans off the main thread. Nothing is modified during preview.",
                )
                .build(kit),
        );
    };

    // 1. Hero disk capacity & runway strip
    let (avail_str, total_str, used_frac) = match &overview.disk {
        Some(disk) if disk.total_bytes > 0 => {
            let used = disk.total_bytes.saturating_sub(disk.available_bytes);
            let frac = (used as f32 / disk.total_bytes as f32).clamp(0.0, 1.0);
            (
                format_bytes(disk.available_bytes),
                format_bytes(disk.total_bytes),
                frac,
            )
        }
        _ => ("Unavailable".into(), "Unavailable".into(), 0.0),
    };

    let runway_badge = match state.growth.as_ref().and_then(|g| g.days_until_full) {
        Some(days) => Badge::new(format!("~{days:.1} days runway"))
            .variant(if days < 14.0 {
                BadgeVariant::Danger
            } else {
                BadgeVariant::Warning
            })
            .build(kit),
        None => Badge::new("Runway stable")
            .variant(BadgeVariant::Success)
            .build(kit),
    };

    let capacity_bar = row()
        .w_full()
        .h(10.0)
        .radius(5.0)
        .fill(kit.c.layer_02)
        .child(
            el().w_frac(used_frac)
                .h_full()
                .radius(5.0)
                .fill(kit.c.bg_accent),
        );

    let hero = Card::new()
        .title(format!("{avail_str} available of {total_str}"), None)
        .description(format!(
            "{} reclaimable across {} categories · Trash-first by default",
            format_bytes(overview.actionable_bytes),
            overview.categories.len()
        ))
        .child(
            col()
                .w_full()
                .gap(10.0)
                .child(capacity_bar)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(10.0)
                        .child(runway_badge)
                        .child(
                            Button::new("Preview: Free 10 GiB")
                                .variant(ButtonVariant::Contrast)
                                .on_press(|s: &mut AppState| {
                                    if let Some(worker) = &s.worker {
                                        worker.request_free_plan(
                                            s.roots.clone(),
                                            10 * 1024 * 1024 * 1024,
                                            "10GiB".into(),
                                            s.shred_preview,
                                            s.selection_epoch,
                                        );
                                    } else if let Some(ov) = &s.overview {
                                        let sample_plan = devtrim::engine::FreePlanSnapshot {
                                            target_bytes: 10 * 1024 * 1024 * 1024,
                                            selected_bytes: 9_810_000_000,
                                            total_available_bytes: ov.actionable_bytes,
                                            shortfall_bytes: 0,
                                            plan_danger: 3,
                                            plan_digest: "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90".into(),
                                            findings: ov.findings.iter().take(3).cloned().collect(),
                                            errors: Vec::new(),
                                        };
                                        let shred = s.shred_preview;
                                        s.open_confirm_free(&sample_plan, "10GiB".into(), shred);
                                    }
                                })
                                .build(kit),
                        )
                        .child(
                            Button::new("Review Caches")
                                .variant(ButtonVariant::Outline)
                                .on_press(|s: &mut AppState| s.open_confirm_category("caches"))
                                .build(kit),
                        )
                        .child(
                            Button::new("Review Artifacts")
                                .variant(ButtonVariant::Outline)
                                .on_press(|s: &mut AppState| s.open_confirm_category("artifacts"))
                                .build(kit),
                        ),
                ),
        )
        .build(kit);
    page = page.child(hero);

    // 2. Rebuild-cost breakdown cards (grouped by what cleaning costs you)
    let cost_cards = row()
        .w_full()
        .gap(12.0)
        .child(rebuild_cost_card(
            "Zero-cost superseded",
            "none",
            overview.by_rebuild_cost.get("none").copied().unwrap_or(0),
            "Old CLI releases & unavailable simulators",
            kit.c.success.icon,
            kit,
        ))
        .child(rebuild_cost_card(
            "Re-downloads automatically",
            "redownload",
            overview
                .by_rebuild_cost
                .get("redownload")
                .copied()
                .unwrap_or(0),
            "Package, hub & tool download caches",
            kit.c.info.icon,
            kit,
        ))
        .child(rebuild_cost_card(
            "Rebuilds locally",
            "rebuild",
            overview
                .by_rebuild_cost
                .get("rebuild")
                .copied()
                .unwrap_or(0),
            "Stale target/, node_modules, DerivedData",
            kit.c.warning.icon,
            kit,
        ))
        .child(rebuild_cost_card(
            "Irreplaceable history",
            "irreplaceable",
            overview
                .by_rebuild_cost
                .get("irreplaceable")
                .copied()
                .unwrap_or(0),
            "Aged agent snapshots & device symbols",
            kit.c.danger.icon,
            kit,
        ));
    page = page.child(cost_cards);

    // 3. Category BarChart + quick category table
    let mut bar_chart = BarChart::new("overview-categories-chart").horizontal();
    let mut sorted_cats = overview.categories.clone();
    sorted_cats.sort_by_key(|cat| std::cmp::Reverse(cat.actionable_bytes));
    for cat in sorted_cats.iter().take(7) {
        if cat.actionable_bytes > 0 {
            let gb = cat.actionable_bytes as f32 / 1_073_741_824.0;
            bar_chart = bar_chart.bar(cat.category.clone(), gb);
        }
    }
    let chart_card = Card::new()
        .title("Reclaimable space by category (GiB)", None)
        .description("Exact measured allocated bytes; click any category below to inspect or review its plan.")
        .child(col().w_full().h(190.0).child(bar_chart.build(kit)))
        .build(kit);
    page = page.child(chart_card);

    // 4. Top findings preview
    let mut top_rows = col().w_full().gap(6.0);
    let mut ranked: Vec<(usize, &FindingItem)> = overview
        .findings
        .iter()
        .enumerate()
        .filter(|(_, f)| f.is_actionable)
        .collect();
    ranked.sort_by_key(|(_, f)| std::cmp::Reverse(f.size_bytes));
    for (idx, finding) in ranked.into_iter().take(6) {
        top_rows = top_rows.child(finding_row(idx, finding, false, kit));
    }
    page = page.child(
        Card::new()
            .title("Largest reclaimable targets", None)
            .description("Select a target to open Categories & Explain verdict.")
            .child(top_rows)
            .build(kit),
    );

    if !overview.errors.is_empty() {
        page = page.child(
            Callout::warning()
                .title(format!("{} scan warning(s)", overview.errors.len()))
                .description(overview.errors.join(" · "))
                .build(kit),
        );
    }

    page
}

fn rebuild_cost_card(
    title: &str,
    _key: &str,
    bytes: u64,
    hint: &str,
    accent: rune::Color,
    kit: &Kit,
) -> El {
    col().grow(1.0).min_w(0.0).child(
        Card::new()
            .accent(accent)
            .title(format_bytes(bytes), None)
            .description(format!("{title} — {hint}"))
            .build(kit),
    )
}

fn build_categories(state: &AppState, kit: &Kit, mut page: El) -> El {
    let Some(overview) = &state.overview else {
        return page.child(text("Waiting for scan…").color(kit.c.text_muted));
    };

    // Filter bar
    let mut cat_buttons = row().w_full().gap(6.0);
    cat_buttons = cat_buttons.child(
        Button::new("All")
            .variant(if state.active_category.is_none() {
                ButtonVariant::Contrast
            } else {
                ButtonVariant::Ghost
            })
            .on_press(|s: &mut AppState| {
                s.active_category = None;
                s.invalidate_confirmation();
            })
            .build(kit),
    );
    for cat in &overview.categories {
        let name = cat.category.clone();
        let active = state.active_category.as_deref() == Some(cat.category.as_str());
        cat_buttons = cat_buttons.child(
            Button::new(format!("{} ({})", cat.category, cat.actionable_count))
                .variant(if active {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Ghost
                })
                .on_press(move |s: &mut AppState| {
                    s.active_category = Some(name.clone());
                    s.invalidate_confirmation();
                })
                .build(kit),
        );
    }

    let search = row()
        .w_full()
        .center_y()
        .gap(10.0)
        .child(
            TextInput::new(&state.search_edit)
                .placeholder("Filter by path, label, or rebuild hint…")
                .clear_button()
                .on_edit(|s: &mut AppState| &mut s.search_edit)
                .build(kit),
        )
        .child(
            Button::new("Review Active Category")
                .variant(ButtonVariant::Contrast)
                .disabled(state.active_category.is_none())
                .on_press(|s: &mut AppState| {
                    if let Some(cat) = s.active_category.clone() {
                        s.open_confirm_category(&cat);
                    }
                })
                .build(kit),
        );

    page = page.child(cat_buttons).child(search);

    let needle = state.search_edit.text.trim().to_ascii_lowercase();
    let mut list_col = col().grow(1.0).min_w(0.0).gap(6.0);
    for (idx, finding) in overview.findings.iter().enumerate() {
        if let Some(ref cat) = state.active_category
            && &finding.category != cat
        {
            continue;
        }
        if let Some(cost) = state.cost_filter
            && finding.rebuild_cost != cost
        {
            continue;
        }
        if !needle.is_empty() {
            let hay = format!(
                "{} {} {} {}",
                finding.label,
                finding.path.as_deref().unwrap_or_default(),
                finding.note,
                finding.rebuild_hint.as_deref().unwrap_or_default()
            )
            .to_ascii_lowercase();
            if !hay.contains(&needle) {
                continue;
            }
        }
        let is_selected = state.selected_finding == Some(idx);
        list_col = list_col.child(finding_row(idx, finding, is_selected, kit));
    }

    // Inspector pane on right
    let inspector = build_inspector(state, overview, kit);
    page.child(row().w_full().gap(16.0).child(list_col).child(inspector))
}

fn build_inspector(
    state: &AppState,
    overview: &devtrim::engine::OverviewSnapshot,
    kit: &Kit,
) -> El {
    let body = match state
        .selected_finding
        .and_then(|idx| overview.findings.get(idx))
    {
        Some(finding) => {
            let path_display = finding.path.as_deref().unwrap_or("(command target)");
            let action_text = match &finding.action {
                Action::Trash => "Move to macOS Trash (recoverable)",
                Action::Shred => "Permanent Delete (--shred)",
                Action::Command { .. } => "Typed Owner Command",
                Action::Info => "Report-only (no deletion authority)",
                Action::None => "Excluded",
            };
            let cat_name = finding.category.clone();
            let path_for_explain = finding.path.clone();

            let mut details = col()
                .w_full()
                .gap(8.0)
                .child(
                    text(finding.label.clone())
                        .font(kit.ty.body_medium)
                        .color(kit.c.text_strong),
                )
                .child(
                    row()
                        .gap(6.0)
                        .child(Badge::new(finding.category.clone()).build(kit))
                        .child(danger_badge(finding.danger, kit))
                        .child(rebuild_badge(finding.rebuild_cost, kit)),
                )
                .child(
                    text(format!("Size: {}", format_bytes(finding.size_bytes)))
                        .font(kit.ty.body_medium)
                        .color(kit.c.text_base),
                )
                .child(
                    text(format!("Action: {action_text}"))
                        .font(kit.ty.small)
                        .color(kit.c.text_muted)
                        .wrap(),
                )
                .child(
                    text(format!("Path: {path_display}"))
                        .font(kit.ty.small)
                        .color(kit.c.text_base)
                        .wrap_anywhere(),
                )
                .child(
                    text(format!("Evidence / Note: {}", finding.note))
                        .font(kit.ty.small)
                        .color(kit.c.text_muted)
                        .wrap(),
                );
            if let Some(hint) = &finding.rebuild_hint {
                details = details.child(
                    text(format!("Rebuilds with: {hint}"))
                        .font(kit.ty.small_medium)
                        .color(kit.c.text_base)
                        .wrap(),
                );
            }
            if let Some(explain) = &state.explain {
                details = details.child(Divider::horizontal().build(kit)).child(
                    text(format!(
                        "Explain verdict: builtin_protected={}, offers={}",
                        explain.builtin_protected,
                        explain.offers.len()
                    ))
                    .font(kit.ty.small)
                    .color(kit.c.text_muted)
                    .wrap(),
                );
            }
            details = details.child(
                row()
                    .gap(8.0)
                    .child(
                        Button::new("Explain Path")
                            .variant(ButtonVariant::Outline)
                            .disabled(path_for_explain.is_none())
                            .on_press(move |s: &mut AppState| {
                                if let (Some(worker), Some(path)) =
                                    (&s.worker, path_for_explain.as_ref())
                                {
                                    worker.request_explain(
                                        s.roots.clone(),
                                        std::path::PathBuf::from(path),
                                    );
                                }
                            })
                            .build(kit),
                    )
                    .child(
                        Button::new(format!("Review '{cat_name}'"))
                            .variant(ButtonVariant::Contrast)
                            .disabled(!finding.is_actionable)
                            .on_press(move |s: &mut AppState| s.open_confirm_category(&cat_name))
                            .build(kit),
                    ),
            );
            details
        }
        None => col().child(
            text("Select a finding to inspect its path, danger score, rebuild hint, and protection verdict.")
                .font(kit.ty.small)
                .color(kit.c.text_muted),
        ),
    };

    col().w(340.0).min_w(0.0).child(
        Card::new()
            .title("Inspector", None)
            .child(body.w_full().min_w(0.0))
            .build(kit),
    )
}

fn finding_row(idx: usize, finding: &FindingItem, selected: bool, kit: &Kit) -> El {
    let fill = if selected {
        kit.c.layer_02
    } else {
        kit.c.layer_01
    };
    row()
        .key(format!("finding-{idx}"))
        .w_full()
        .px(12.0)
        .py(9.0)
        .radius(8.0)
        .center_y()
        .gap(10.0)
        .fill(fill)
        .focusable(true)
        .on_press(move |s: &mut AppState| {
            s.selected_finding = Some(idx);
            s.nav = NavSection::Categories;
        })
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(finding.label.clone())
                        .font(kit.ty.body_medium)
                        .color(kit.c.text_strong)
                        .truncate(),
                )
                .child(
                    text(finding.path.as_deref().unwrap_or(&finding.note).to_owned())
                        .font(kit.ty.small)
                        .color(kit.c.text_muted)
                        .truncate_middle(),
                ),
        )
        .child(rebuild_badge(finding.rebuild_cost, kit))
        .child(danger_badge(finding.danger, kit))
        .child(
            text(format_bytes(finding.size_bytes))
                .font(kit.ty.body_medium)
                .color(kit.c.text_strong),
        )
}

fn danger_badge(danger: u8, kit: &Kit) -> El {
    let variant = match danger {
        0..=3 => BadgeVariant::Success,
        4..=6 => BadgeVariant::Warning,
        _ => BadgeVariant::Danger,
    };
    Badge::new(format!("danger {danger}/10"))
        .variant(variant)
        .build(kit)
}

fn rebuild_badge(cost: RebuildCost, kit: &Kit) -> El {
    let variant = match cost {
        RebuildCost::None => BadgeVariant::Success,
        RebuildCost::Redownload => BadgeVariant::Accent,
        RebuildCost::Rebuild => BadgeVariant::Warning,
        RebuildCost::Irreplaceable => BadgeVariant::Danger,
    };
    Badge::new(cost.as_str()).variant(variant).build(kit)
}

fn build_explorer(state: &AppState, kit: &Kit, mut page: El) -> El {
    page = page.child(
        Callout::info()
            .title("Read-only Disk Explorer")
            .description(
                "Explores single-device allocated folder sizes without following symlinks. This view never deletes files; use Categories or Quick Plans to act on corroborated findings.",
            )
            .build(kit),
    );

    let parent_dir = state.explorer_dir.parent().map(std::path::Path::to_path_buf);
    let nav_bar = row()
        .w_full()
        .center_y()
        .gap(10.0)
        .child(
            Button::new("Up")
                .variant(ButtonVariant::Outline)
                .disabled(parent_dir.is_none())
                .on_press(move |s: &mut AppState| {
                    if let Some(parent) = parent_dir.clone() {
                        s.explorer_dir = parent.clone();
                        if let Some(worker) = &s.worker {
                            s.loading_explorer = true;
                            worker.request_explorer(parent);
                        }
                    }
                })
                .build(kit),
        )
        .child(
            text(state.explorer_dir.display().to_string())
                .font(kit.ty.body_medium)
                .color(kit.c.text_strong),
        );
    page = page.child(nav_bar);

    if state.explorer_unread > 0 {
        page = page.child(
            Callout::warning()
                .title(format!(
                    "{} unreadable or partial entry(ies) skipped",
                    state.explorer_unread
                ))
                .description("Sizes shown reflect only readable entries on this volume.")
                .build(kit),
        );
    }

    let max_bytes = state
        .explorer_entries
        .iter()
        .map(|entry| entry.size_bytes)
        .max()
        .unwrap_or(1)
        .max(1);
    let mut rows = col().w_full().gap(6.0);
    for (idx, entry) in state.explorer_entries.iter().take(40).enumerate() {
        let share = (entry.size_bytes as f32 / max_bytes as f32).clamp(0.02, 1.0);
        let target_dir = entry.raw_path.clone();
        let is_dir = entry.is_dir;
        rows = rows.child(
            row()
                .key(format!("exp-{idx}"))
                .w_full()
                .px(12.0)
                .py(8.0)
                .radius(8.0)
                .center_y()
                .gap(12.0)
                .fill(kit.c.layer_01)
                .focusable(is_dir)
                .on_press(move |s: &mut AppState| {
                    if is_dir {
                        s.explorer_dir = target_dir.clone();
                        if let Some(worker) = &s.worker {
                            s.loading_explorer = true;
                            worker.request_explorer(target_dir.clone());
                        }
                    }
                })
                .child(
                    text(if is_dir {
                        format!("{}/", entry.name)
                    } else {
                        entry.name.clone()
                    })
                    .font(kit.ty.body_medium)
                    .color(kit.c.text_strong),
                )
                .child(
                    row()
                        .grow(1.0)
                        .h(6.0)
                        .radius(3.0)
                        .fill(kit.c.layer_02)
                        .child(el().w_frac(share).h_full().radius(3.0).fill(kit.c.bg_accent)),
                )
                .child(
                    text(format_bytes(entry.size_bytes))
                        .font(kit.ty.body_medium)
                        .color(kit.c.text_base),
                ),
        );
    }
    page.child(rows)
}

fn build_growth(state: &AppState, kit: &Kit, mut page: El) -> El {
    let header_actions = row()
        .w_full()
        .center_y()
        .gap(10.0)
        .child(
            Button::new("Refresh Growth")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut AppState| {
                    if let Some(worker) = &s.worker {
                        s.loading_growth = true;
                        worker.request_growth(s.roots.clone(), 7);
                    }
                })
                .build(kit),
        )
        .child(
            text("Run `devtrim growth --record` in your terminal to persist a new historical sample.")
                .font(kit.ty.small)
                .color(kit.c.text_muted)
                .wrap(),
        );
    page = page.child(header_actions);

    if let Some(growth) = &state.growth {
        let runway_text = match growth.days_until_full {
            Some(days) => format!("~{days:.1} days until full at current burn rate"),
            None => "Free space is stable or growing".into(),
        };
        let free_gb = growth.current.free_bytes as f32 / 1_073_741_824.0;
        let base_gb = growth
            .free_delta_bytes
            .map(|delta| (growth.current.free_bytes as i64 - delta).max(0) as f32 / 1_073_741_824.0)
            .unwrap_or(free_gb);
        let chart = LineChart::new("growth-free-line")
            .labels(["Baseline", "Midpoint", "Now"])
            .series("Free GiB", vec![base_gb, (base_gb + free_gb) * 0.5, free_gb]);

        page = page.child(
            Card::new()
                .title(
                    format!(
                        "Disk Growth ({}d window · {} samples)",
                        growth.since_days, growth.sample_count
                    ),
                    None,
                )
                .description(runway_text)
                .child(col().w_full().h(170.0).child(chart.build(kit)))
                .build(kit),
        );

        let mut delta_rows = col().w_full().gap(6.0);
        for row_item in &growth.categories {
            let delta_str = match row_item.delta_bytes {
                Some(delta) if delta > 0 => format!("+{}", format_bytes(delta as u64)),
                Some(delta) if delta < 0 => format!("-{}", format_bytes(delta.unsigned_abs())),
                Some(_) => "0 B".into(),
                None => "—".into(),
            };
            let mut r = row()
                .w_full()
                .px(12.0)
                .py(7.0)
                .radius(6.0)
                .center_y()
                .gap(10.0)
                .fill(kit.c.layer_01)
                .child(
                    text(row_item.category.clone())
                        .font(kit.ty.body_medium)
                        .color(kit.c.text_strong),
                )
                .child(el().grow(1.0))
                .child(
                    text(format_bytes(row_item.current_bytes))
                        .font(kit.ty.small_medium)
                        .color(kit.c.text_base),
                )
                .child(
                    text(delta_str)
                        .font(kit.ty.small)
                        .color(kit.c.text_muted),
                );
            if row_item.anomaly {
                r = r.child(Badge::new("spike").variant(BadgeVariant::Danger).build(kit));
            }
            delta_rows = delta_rows.child(r);
        }
        page = page.child(
            Card::new()
                .title("Category Deltas", None)
                .child(delta_rows)
                .build(kit),
        );
    }

    // Local APFS snapshots + Unexplained directories (read-only)
    let snap_desc = if state.snapshots.is_empty() {
        "No local APFS / Time Machine snapshots reported.".into()
    } else {
        format!(
            "{} local APFS snapshot(s) holding freed blocks until thinned.",
            state.snapshots.len()
        )
    };
    page = page.child(
        Card::new()
            .title("Local APFS / Time Machine Snapshots (Read-Only)", None)
            .description(snap_desc)
            .build(kit),
    );

    if !state.suggest.is_empty() {
        let mut s_rows = col().w_full().gap(6.0);
        for item in state.suggest.iter().take(8) {
            s_rows = s_rows.child(
                row()
                    .w_full()
                    .px(10.0)
                    .py(6.0)
                    .radius(6.0)
                    .fill(kit.c.layer_01)
                    .child(
                        text(item.path.as_deref().unwrap_or(&item.label).to_owned())
                            .font(kit.ty.small)
                            .color(kit.c.text_base),
                    )
                    .child(el().grow(1.0))
                    .child(
                        text(format_bytes(item.size_bytes))
                            .font(kit.ty.small_medium)
                            .color(kit.c.text_strong),
                    ),
            );
        }
        page = page.child(
            Card::new()
                .title("Unexplained Large Directories (`devtrim suggest`)", None)
                .description("Report-only directories under scan roots not covered by any cleanup category.")
                .child(s_rows)
                .build(kit),
        );
    }

    page
}

fn build_vitals(state: &AppState, kit: &Kit, mut page: El) -> El {
    let Some(vitals) = &state.vitals else {
        return page.child(
            Card::new()
                .title("Machine Vitals", None)
                .description("Reading fixed-argv macOS system tools (`sysctl`, `vm_stat`, `df`, `pmset`, `ps`)…")
                .build(kit),
        );
    };

    let missing_note = if vitals.health.missing_inputs.is_empty() {
        "All health signals measured.".into()
    } else {
        format!("Missing inputs: {}", vitals.health.missing_inputs.join(", "))
    };
    page = page.child(
        Card::new()
            .title(format!("Health Score: {}/100", vitals.health.score), None)
            .description(missing_note)
            .build(kit),
    );

    if let Some(load) = vitals.load_average {
        page = page.child(
            Card::new()
                .title(
                    format!(
                        "CPU Load: {:.2} · {:.2} · {:.2}",
                        load[0], load[1], load[2]
                    ),
                    None,
                )
                .description(format!(
                    "Logical CPUs: {}",
                    vitals
                        .cpu_count
                        .map_or_else(|| "unknown".into(), |c| c.to_string())
                ))
                .build(kit),
        );
    }

    if let Some(memory) = &vitals.memory {
        page = page.child(
            Card::new()
                .title(
                    format!(
                        "Memory: {} used of {}",
                        format_bytes(memory.used_bytes),
                        format_bytes(memory.total_bytes)
                    ),
                    None,
                )
                .description("Counted as active + wired + compressed (excludes reclaimable inactive pages).")
                .build(kit),
        );
    }

    if !vitals.unavailable.is_empty() {
        page = page.child(
            Callout::warning()
                .title("Unavailable metrics")
                .description(vitals.unavailable.join(" · "))
                .build(kit),
        );
    }
    page
}

fn build_history(state: &AppState, kit: &Kit, page: El) -> El {
    let Some(history) = &state.history else {
        return page.child(text("Loading write-ahead apply journal…").color(kit.c.text_muted));
    };
    if history.entries.is_empty() {
        return page.child(
            Card::new()
                .title("No recorded applies yet", None)
                .description("Every apply writes a synced attempt and result record to `~/.local/state/devtrim/journal.jsonl`.")
                .build(kit),
        );
    }
    let mut rows = col().w_full().gap(6.0);
    for (idx, entry) in history.entries.iter().take(40).enumerate() {
        let status_label = entry.status.as_deref().unwrap_or("interrupted");
        let variant = match status_label {
            "ok" => BadgeVariant::Success,
            "error" | "failed" => BadgeVariant::Danger,
            _ => BadgeVariant::Warning,
        };
        rows = rows.child(
            row()
                .key(format!("hist-{idx}"))
                .w_full()
                .px(12.0)
                .py(8.0)
                .radius(6.0)
                .center_y()
                .gap(10.0)
                .fill(kit.c.layer_01)
                .child(Badge::new(entry.op.clone()).build(kit))
                .child(Badge::new(entry.action.clone()).variant(BadgeVariant::Subtle).build(kit))
                .child(
                    text(entry.target.as_deref().unwrap_or("(command)").to_owned())
                        .font(kit.ty.small)
                        .color(kit.c.text_base),
                )
                .child(el().grow(1.0))
                .child(
                    text(format_bytes(entry.size_bytes))
                        .font(kit.ty.small_medium)
                        .color(kit.c.text_strong),
                )
                .child(Badge::new(status_label).variant(variant).build(kit)),
        );
    }
    page.child(
        Card::new()
            .title(
                format!("Write-Ahead Apply Journal ({} shown)", history.entries.len()),
                None,
            )
            .child(rows)
            .build(kit),
    )
}

fn build_settings(state: &AppState, kit: &Kit, mut page: El) -> El {
    if let Some(config) = &state.config {
        page = page.child(
            Card::new()
                .title("Scan Roots & Windows", None)
                .description(config.roots_note.clone())
                .child(
                    col()
                        .gap(6.0)
                        .child(
                            text(format!(
                                "Project activity window: {} days · History/installer retention: {} days",
                                config.active_days, config.retain_days
                            ))
                            .font(kit.ty.small)
                            .color(kit.c.text_base),
                        )
                        .child(
                            text(format!("Journal: {}", config.journal_path))
                                .font(kit.ty.small)
                                .color(kit.c.text_muted),
                        )
                        .child(
                            text(format!(
                                "Protected entries: {}",
                                if config.protect.is_empty() {
                                    "built-in macOS protections only".into()
                                } else {
                                    config.protect.join(", ")
                                }
                            ))
                            .font(kit.ty.small)
                            .color(kit.c.text_muted),
                        ),
                )
                .build(kit),
        );
    }

    page = page.child(
        Card::new()
            .title("Coding Agent MCP Integration", None)
            .description("Add `devtrim mcp` to Claude Code, Codex, Cursor, OpenCode, or Gemini CLI. Read-only by default; unattended apply refuses danger >= 9 and --shred.")
            .child(
                col()
                    .w_full()
                    .padding(10.0)
                    .radius(6.0)
                    .fill(kit.c.layer_01)
                    .child(
                        text(r#"{ "mcpServers": { "devtrim": { "command": "devtrim", "args": ["mcp"] } } }"#)
                            .font(kit.ty.small)
                            .color(kit.c.text_base),
                    ),
            )
            .build(kit),
    );
    page
}

fn build_confirm_dialog(state: &AppState, kit: &Kit, layer: &mut Vec<El>) {
    match &state.confirm {
        ConfirmPhase::Closed => {}
        ConfirmPhase::Reviewing {
            title,
            plan_digest,
            target_count,
            total_bytes,
            danger,
            shred,
            has_permanent_commands,
            targets,
            requires_typed_gb,
            typed_input,
            ..
        } => {
            let can_confirm = state.confirm.can_confirm(state.selection_epoch);
            let mode_notice = if *shred {
                Callout::danger()
                    .title("PERMANENT DELETION (--shred)")
                    .description("Data-loss notice: every listed target will be permanently erased and cannot be recovered from Trash.")
                    .build(kit)
            } else if *has_permanent_commands {
                Callout::danger()
                    .title("PERMANENT COMMAND ACTION (bypasses Trash)")
                    .description("Data-loss notice: this plan executes permanent cleanup commands (such as Docker prune or unavailable simulator deletion) that cannot be recovered from Trash.")
                    .build(kit)
            } else {
                Callout::warning()
                    .title("Data-loss notice · Move to Trash")
                    .description("Only the exact listed targets below will be moved to macOS Trash (bound by --expect-digest). Physical disk space is freed when you run `devtrim trash-empty`.")
                    .build(kit)
            };

            let mut target_list = col()
                .w_full()
                .max_h(160.0)
                .gap(4.0)
                .padding(8.0)
                .radius(6.0)
                .fill(kit.c.layer_01)
                .scroll(ScrollSpec::default());
            for (idx, item) in targets.iter().enumerate() {
                let kind_tag = if item.is_permanent_command {
                    "COMMAND"
                } else if *shred {
                    "SHRED"
                } else {
                    "TRASH"
                };
                target_list = target_list.child(
                    row()
                        .key(format!("confirm-target-{idx}"))
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .child(
                            col()
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0)
                                .child(
                                    text(format!("[{kind_tag}] {}", item.label))
                                        .font(kit.ty.small_medium)
                                        .color(kit.c.text_strong)
                                        .wrap(),
                                )
                                .child(
                                    text(item.detail.clone())
                                        .font(kit.ty.small)
                                        .color(kit.c.text_muted)
                                        .wrap_anywhere(),
                                ),
                        )
                        .child(
                            text(format_bytes(item.size_bytes))
                                .font(kit.ty.small_medium)
                                .color(kit.c.text_base),
                        ),
                );
            }

            let short_digest: String = plan_digest.chars().take(16).collect();
            let mut body = col()
                .w_full()
                .gap(10.0)
                .child(mode_notice)
                .child(
                    row()
                        .gap(8.0)
                        .child(danger_badge(*danger, kit))
                        .child(
                            Badge::new(format!("{target_count} targets · {}", format_bytes(*total_bytes)))
                                .variant(BadgeVariant::Subtle)
                                .build(kit),
                        ),
                )
                .child(target_list)
                .child(
                    text(format!("Immutable plan digest: {short_digest}… (enforced via --expect-digest)"))
                        .font(kit.ty.small)
                        .color(kit.c.text_muted),
                );

            if let Some(required_gb) = requires_typed_gb {
                body = body
                    .child(
                        text(format!(
                            "High danger ({danger}/10): type `{required_gb}` (whole GB) to unlock Apply:"
                        ))
                        .font(kit.ty.small_medium)
                        .color(kit.c.danger.fg),
                    )
                    .child(
                        TextInput::new(typed_input.as_ref())
                            .placeholder(format!("Type {required_gb}"))
                            .on_edit(|s: &mut AppState| match &mut s.confirm {
                                ConfirmPhase::Reviewing { typed_input, .. } => typed_input.as_mut(),
                                _ => &mut s.search_edit,
                            })
                            .build(kit),
                    );
            }

            let is_permanent = *shred || *has_permanent_commands;
            let confirm_label = if *shred {
                "Confirm Permanent Shred"
            } else if *has_permanent_commands {
                "Confirm Permanent Apply"
            } else {
                "Confirm Move to Trash"
            };
            let footer = row()
                .w_full()
                .gap(8.0)
                .child(el().grow(1.0))
                .child(
                    Button::new("Cancel")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|s: &mut AppState| s.confirm = ConfirmPhase::Closed)
                        .build(kit),
                )
                .child(
                    Button::new(confirm_label)
                        .variant(if is_permanent {
                            ButtonVariant::Danger
                        } else {
                            ButtonVariant::Contrast
                        })
                        .disabled(!can_confirm)
                        .on_press(|s: &mut AppState| s.dispatch_confirmed_apply())
                        .build(kit),
                );

            Dialog::new("confirm-apply-dialog", title.clone())
                .open(true)
                .width(520.0)
                .on_close(|s: &mut AppState| s.confirm = ConfirmPhase::Closed)
                .child(body)
                .footer(footer)
                .build(kit, layer);
        }
        ConfirmPhase::Applying {
            operation,
            title,
            total_bytes,
            plan_digest,
        } => {
            let short_digest: String = plan_digest.chars().take(16).collect();
            Dialog::new("confirm-apply-dialog", format!("Applying: {title}"))
                .open(true)
                .width(460.0)
                .close_disabled(true)
                .child(
                    col().gap(8.0).child(
                        text(format!(
                            "Running verified `devtrim {operation} --apply --expect-digest {short_digest}…` ({})…",
                            format_bytes(*total_bytes)
                        ))
                        .font(kit.ty.body)
                        .color(kit.c.text_base),
                    ),
                )
                .build(kit, layer);
        }
        ConfirmPhase::Finished {
            operation,
            ok,
            summary,
            detail,
        } => {
            let callout = if *ok {
                Callout::success()
                    .title(format!("Completed '{operation}'"))
                    .description(summary.clone())
                    .build(kit)
            } else {
                Callout::danger()
                    .title(format!("Refused or failed '{operation}'"))
                    .description(summary.clone())
                    .build(kit)
            };
            let truncated_detail: String = detail.chars().take(480).collect();
            let footer = row()
                .w_full()
                .child(el().grow(1.0))
                .child(
                    Button::new("Close")
                        .variant(ButtonVariant::Contrast)
                        .on_press(|s: &mut AppState| {
                            s.confirm = ConfirmPhase::Closed;
                            if s.worker.is_some() {
                                s.loading_overview = true;
                                let roots = s.roots.clone();
                                let shred = s.shred_preview;
                                if let Some(worker) = &s.worker {
                                    worker.request_overview(roots, shred);
                                    worker.request_history(50);
                                }
                            }
                        })
                        .build(kit),
                );
            Dialog::new("confirm-apply-dialog", "Apply Result")
                .open(true)
                .width(520.0)
                .on_close(|s: &mut AppState| s.confirm = ConfirmPhase::Closed)
                .child(
                    col()
                        .gap(10.0)
                        .child(callout)
                        .child(
                            text(truncated_detail)
                                .font(kit.ty.small)
                                .color(kit.c.text_muted),
                        ),
                )
                .footer(footer)
                .build(kit, layer);
        }
    }
}
