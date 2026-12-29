//! All UI views for `devtrim-desktop` built on `rune` + `rune-kit`.
//!
//! Visual standards:
//! - Follows system light/dark appearance (with manual toggle), zero cream
//!   backgrounds, crisp hierarchy, tabular numeric alignment, color never the
//!   sole signal (explicit text labels alongside semantic danger badges).
//! - Confirm modal always shows the data-loss notice, Trash vs Shred mode,
//!   exact SHA-256 `plan_digest`, and typed-GB gate for danger >= 9.

use devtrim::engine::{Action, FindingItem, GrowthReport, RebuildCost, format_bytes};
use rune::{Align, Color, Cx, El, ScrollSpec, TextStyle, col, el, row};
use rune_kit::{
    Badge, BadgeVariant, BarChart, Button, ButtonVariant, Callout, DescriptionList, Dialog,
    Divider, Kit, LineChart, Switch, TextInput, root,
};

use crate::model::{
    AppState, ConfirmPhase, ExplorerPhase, GrowthDetails, NavSection, ThemePref, WorkerState,
};

/// OpenType tabular figures, so sizes in a column line up digit for digit.
const TNUM: &str = "'tnum' 1";
const BYTES_PER_GB: f32 = 1_073_741_824.0;

/// A scanned name, a journal record or CLI output as it is safe to draw: the
/// escaping the CLI applies at its terminal. Rune reorders text after a
/// bidirectional override and breaks a line at a newline, so a hostile name
/// drawn raw could show a row other than the target it stands for. Paths stay
/// raw in the model, which hands them back to the engine; they pass through
/// here on their way to the screen, kit components and accessibility labels
/// included.
fn shown(value: &str) -> String {
    devtrim::engine::display_text(value)
}

/// Every plain text element in this file, so no call site can skip `shown`.
/// Fixed copy has nothing to escape.
fn text(value: impl Into<String>) -> El {
    rune::text(shown(&value.into()))
}

/// A plain grouped surface one step above the page: hairline border, no accent rule and no
/// title glyph. Callers append the body with `.child(...)`.
fn panel(kit: &Kit, title: Option<String>, trailing: Option<El>) -> El {
    let mut panel = col()
        .role("group")
        .w_full()
        .min_w(0.0)
        .padding(16.0)
        .gap(12.0)
        .radius(kit.radius.lg)
        .fill(kit.c.bg_base)
        .border(1.0, kit.c.border_base);
    if let Some(title) = title {
        let mut head = row().w_full().min_w(0.0).center_y().gap(8.0).child(
            text(title.clone())
                .font(kit.ty.body_medium)
                .color(kit.c.text_strong)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .truncate(),
        );
        if let Some(trailing) = trailing {
            head = head.child(trailing);
        }
        panel = panel.label(shown(&title)).child(head);
    }
    panel
}

/// The kit's mono face one step down, for paths and digests inside dense rows.
fn small_mono(kit: &Kit) -> TextStyle {
    TextStyle {
        size: 11.0,
        ..kit.ty.mono
    }
    .lh(16.0)
}

/// A command or snippet in the mono face on a recessed surface.
fn code_block(kit: &Kit, code: impl Into<String>) -> El {
    col()
        .w_full()
        .min_w(0.0)
        .px(10.0)
        .py(8.0)
        .radius(kit.radius.md)
        .fill(kit.c.layer_02)
        .child(
            text(code.into())
                .font(kit.ty.mono)
                .color(kit.c.text_base)
                .wrap_anywhere()
                .w_full(),
        )
}

/// A muted line of secondary text that wraps to its container.
fn muted(kit: &Kit, line: impl Into<String>) -> El {
    text(line.into())
        .font(kit.ty.text_small)
        .color(kit.c.text_muted)
        .wrap()
        .w_full()
}

/// A size in tabular figures, right-aligned in a fixed column.
fn size_cell(kit: &Kit, bytes: u64, width: f32) -> El {
    text(format_bytes(bytes))
        .font(kit.ty.ui_medium.features(TNUM))
        .color(kit.c.text_strong)
        .align(Align::End)
        .single_line()
        .w(width)
        .shrink_by(0.0)
}

/// "node-modules" -> "Node Modules", for button labels.
fn title_case(id: &str) -> String {
    id.split(['-', '_', ' '])
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars).collect::<String>()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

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
    // Below this width the Categories inspector stacks under the list instead of beside it.
    let wide = cx.window_size().0 >= 1080.0;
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
        .child(build_active_page(state, &kit, wide));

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
    let locale = state.locale;
    let free_text = state
        .overview
        .as_ref()
        .and_then(|overview| overview.disk.as_ref())
        .map(|disk| {
            format!(
                "{} {}",
                format_bytes(disk.available_bytes),
                locale.text("free", "livres")
            )
        })
        .unwrap_or_else(|| {
            if state.loading_overview {
                locale.text("Scanning disk…", "Lendo disco…").into()
            } else {
                locale.text("Disk not measured", "Disco não medido").into()
            }
        });

    let measured_text = state
        .overview
        .as_ref()
        .map(|overview| {
            format!(
                "{} {}",
                format_bytes(overview.actionable_bytes),
                locale.text("in scope", "no escopo")
            )
        })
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
        let key = format!(
            "nav-{}",
            section.label().to_ascii_lowercase().replace(' ', "-")
        );
        let section_label = section.label_for(locale);
        let section_subtitle = section.subtitle_for(locale);
        let item = col()
            .key(key)
            .w_full()
            .px(12.0)
            .py(8.0)
            .radius(8.0)
            .fill(fill)
            .focusable(true)
            .role("tab")
            .label(section_label)
            .on_press(move |s: &mut AppState| {
                s.nav = section;
                if section == NavSection::Vitals && s.vitals.is_none() && !s.loading_vitals {
                    s.ask_vitals();
                }
            })
            .child(
                text(section_label)
                    .font(kit.ty.body_medium)
                    .color(title_color),
            )
            .child(
                text(section_subtitle)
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
                        .child(
                            Badge::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                                .variant(BadgeVariant::Subtle)
                                .build(kit),
                        ),
                )
                .child(
                    text(free_text)
                        .font(kit.ty.small_medium)
                        .color(kit.c.text_base),
                )
                .child(
                    text(measured_text)
                        .font(kit.ty.small)
                        .color(kit.c.text_muted),
                ),
        )
        .child(Divider::horizontal().build(kit))
        .child(nav_col)
}

fn build_topbar(state: &AppState, dark: bool, kit: &Kit) -> El {
    let locale = state.locale;
    let theme_label = if dark {
        locale.text("Light mode", "Modo claro")
    } else {
        locale.text("Dark mode", "Modo escuro")
    };
    let scan_label = if state.loading_overview {
        locale.text("Scanning…", "Escaneando…")
    } else {
        locale.text("Rescan", "Reescanear")
    };
    let shred_label = locale.text("Shred preview", "Prévia permanente");

    row()
        .w_full()
        .px(20.0)
        .py(12.0)
        .center_y()
        .gap(12.0)
        .fill(kit.c.page)
        .child(
            text(state.nav.label_for(locale))
                .role("heading")
                .level(1)
                .font(kit.ty.body_medium)
                .color(kit.c.text_strong)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .truncate(),
        )
        .child(
            row()
                .center_y()
                .gap(8.0)
                .child(
                    text(shred_label)
                        .font(kit.ty.text_small)
                        .color(if state.shred_preview {
                            kit.c.text_strong
                        } else {
                            kit.c.text_base
                        })
                        .single_line(),
                )
                .child(
                    Switch::new(state.shred_preview)
                        .standard()
                        .label(shred_label)
                        .hide_label()
                        .on_toggle(|s: &mut AppState| s.toggle_shred_preview())
                        .build(kit),
                ),
        )
        .child(
            Button::new(locale.short_label())
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut AppState| {
                    s.locale = s.locale.toggle();
                })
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
                .disabled(state.loading_overview || matches!(state.worker, WorkerState::Stopped))
                .on_press(|s: &mut AppState| {
                    s.invalidate_confirmation();
                    s.rescan();
                })
                .build(kit),
        )
}

fn build_active_page(state: &AppState, kit: &Kit, wide: bool) -> El {
    let mut container = col()
        .grow(1.0)
        .w_full()
        .min_h(0.0)
        .padding(20.0)
        .gap(16.0)
        .scroll(ScrollSpec::default());

    if matches!(state.worker, WorkerState::Stopped) {
        return container.child(
            Callout::danger()
                .title(state.locale.text("Worker stopped", "Processo interrompido"))
                .description(state.locale.text(
                    "Reopen devtrim to scan again. If a cleanup was in progress, check devtrim history before retrying.",
                    "Reabra o devtrim para escanear de novo. Se havia uma limpeza em andamento, consulte devtrim history antes de tentar novamente.",
                ))
                .build(kit),
        );
    }

    if let Some(banner) = &state.status_banner {
        container = container.child(
            Callout::info()
                .title("Status")
                .description(shown(banner))
                .on_close(|s: &mut AppState| s.status_banner = None)
                .build(kit),
        );
    }

    if state.shred_preview {
        container = container.child(
            Callout::danger()
                .title("Permanent deletion preview active (--shred)")
                .description(
                    "Filesystem targets will be permanently erased rather than moved to macOS Trash. A plan reviewed from this window is raised to danger 9 and needs its size typed. The menu bar's Free plan never uses Shred, but its Docker and simulator items are permanent.",
                )
                .build(kit),
        );
    }

    match state.nav {
        NavSection::Overview => build_overview(state, kit, container),
        NavSection::Categories => build_categories(state, kit, container, wide),
        NavSection::Explorer => build_explorer(state, kit, container),
        NavSection::Growth => build_growth(state, kit, container),
        NavSection::Vitals => build_vitals(state, kit, container),
        NavSection::History => build_history(state, kit, container),
        NavSection::Settings => build_settings(state, kit, container),
    }
}

/// Stands in for the last scan's rows on the pages that list them.
fn scan_failed(locale: devtrim::engine::Locale) -> &'static str {
    locale.text(
        "The last scan failed. Rescan to try again.",
        "A última varredura falhou. Reescaneie para tentar de novo.",
    )
}

fn build_overview(state: &AppState, kit: &Kit, mut page: El) -> El {
    let locale = state.locale;
    let Some(overview) = &state.overview else {
        if !state.loading_overview {
            return page.child(muted(kit, scan_failed(locale)));
        }
        return page.child(
            panel(
                kit,
                Some(
                    locale
                        .text(
                            "Scanning local developer storage…",
                            "Escaneando armazenamento local…",
                        )
                        .into(),
                ),
                None,
            )
            .child(muted(
                kit,
                locale.text(
                    "Read-only category scans run off the main thread. Nothing is modified during preview.",
                    "As varreduras somente leitura rodam em segundo plano. Nada é modificado na prévia.",
                ),
            )),
        );
    };

    // 1. Hero: free space, usage bar and runway.
    let disk = overview.disk.as_ref().filter(|disk| disk.total_bytes > 0);
    let used_frac = disk.map_or(0.0, |disk| {
        let used = disk.total_bytes.saturating_sub(disk.available_bytes);
        (used as f32 / disk.total_bytes as f32).clamp(0.0, 1.0)
    });
    // Colour follows how full the disk is; the "% used" label carries the same fact in text.
    let usage_color = if used_frac >= 0.95 {
        kit.c.danger.icon
    } else if used_frac >= 0.85 {
        kit.c.warning.icon
    } else {
        kit.c.bg_accent
    };

    let runway_badge = match Runway::of(state.growth.as_ref()) {
        Runway::Days(days) => Badge::new(match locale {
            devtrim::engine::Locale::EnUs => format!("~{days:.1} days runway"),
            devtrim::engine::Locale::PtBr => format!("~{days:.1} dias restantes"),
        })
        .variant(if days < 14.0 {
            BadgeVariant::Danger
        } else {
            BadgeVariant::Warning
        })
        .build(kit),
        Runway::Stable => Badge::new(locale.text("Runway stable", "Projeção estável"))
            .variant(BadgeVariant::Success)
            .build(kit),
        Runway::Unknown => Badge::new(locale.text("Runway not measured", "Projeção não medida"))
            .variant(BadgeVariant::Subtle)
            .build(kit),
    };

    let headline_font = TextStyle::new(28.0, 600.0).lh(34.0).features(TNUM);
    let mut headline = row().w_full().items_end().gap(8.0);
    match disk {
        Some(disk) => {
            headline = headline
                .child(
                    text(format!(
                        "{} {}",
                        format_bytes(disk.available_bytes),
                        locale.text("available", "disponíveis")
                    ))
                    .font(headline_font)
                    .color(kit.c.text_strong)
                    .single_line(),
                )
                .child(
                    text(format!(
                        "{} {}",
                        locale.text("of", "de"),
                        format_bytes(disk.total_bytes)
                    ))
                    .font(kit.ty.body.features(TNUM))
                    .color(kit.c.text_muted)
                    .single_line()
                    .mb(3.0),
                );
        }
        None => {
            headline = headline.child(
                text(locale.text(
                    "Disk capacity unavailable",
                    "Capacidade do disco indisponível",
                ))
                .font(headline_font)
                .color(kit.c.text_strong),
            );
        }
    }

    let mut usage = row().w_full().center_y().gap(12.0).child(
        row()
            .grow(1.0)
            .min_w(0.0)
            .h(8.0)
            .radius(4.0)
            .fill(kit.c.layer_02)
            .child(
                el().w_frac(used_frac)
                    .h_full()
                    .radius(4.0)
                    .fill(usage_color),
            ),
    );
    if disk.is_some() {
        usage = usage.child(
            text(format!(
                "{:.0}% {}",
                used_frac * 100.0,
                locale.text("used", "em uso")
            ))
            .font(kit.ty.ui_medium.features(TNUM))
            .color(kit.c.text_base)
            .single_line(),
        );
    }

    let (actions, hint) = review_actions(state, overview, kit, runway_badge);
    let scope = format_bytes(overview.actionable_bytes);
    let hero = panel(kit, None, None)
        .gap(14.0)
        .child(col().w_full().gap(4.0).child(headline).child(muted(
            kit,
            format!("{scope} {} · {hint}", locale.text("in scope", "no escopo")),
        )))
        .child(usage)
        .child(actions);
    page = page.child(hero);

    // 2. Rebuild-cost tiers: what cleaning costs you.
    let tier_bytes = |key: &str| overview.by_rebuild_cost.get(key).copied().unwrap_or(0);
    let tiers = el()
        .w_full()
        .equal_columns(4)
        .gap(12.0)
        .child(rebuild_cost_card(
            "Zero-cost",
            tier_bytes("none"),
            "Old CLI releases, unavailable simulators",
            kit.c.success.icon,
            kit,
        ))
        .child(rebuild_cost_card(
            "Re-download",
            tier_bytes("redownload"),
            "Package, hub and tool caches",
            kit.c.info.icon,
            kit,
        ))
        .child(rebuild_cost_card(
            "Rebuild",
            tier_bytes("rebuild"),
            "target/, node_modules, DerivedData",
            kit.c.warning.icon,
            kit,
        ))
        .child(rebuild_cost_card(
            "Irreplaceable",
            tier_bytes("irreplaceable"),
            "Aged agent history, device symbols",
            kit.c.danger.icon,
            kit,
        ));
    page = page.child(tiers);

    // 3. Measured space by category.
    let mut bar_chart = BarChart::new("overview-categories-chart")
        .horizontal()
        .label(locale.text("Measured by category, GB", "Medido por categoria, GB"))
        .format(|gb| format!("{gb:.1} GB"));
    let mut sorted_cats: Vec<_> = overview.categories.iter().collect();
    sorted_cats.sort_by_key(|cat| std::cmp::Reverse(cat.actionable_bytes));
    for cat in sorted_cats.iter().take(7) {
        if cat.actionable_bytes > 0 {
            let gb = cat.actionable_bytes as f32 / BYTES_PER_GB;
            bar_chart = bar_chart.bar(shown(&cat.category), gb);
        }
    }
    page = page.child(
        panel(
            kit,
            Some(
                locale
                    .text("Measured by category", "Medido por categoria")
                    .into(),
            ),
            None,
        )
        .child(bar_chart.build(kit)),
    );

    let mut top_rows = col().w_full().gap(2.0);
    for (idx, finding) in largest_rows(&overview.findings) {
        top_rows = top_rows.child(finding_row(idx, finding, false, kit));
    }
    page = page.child(
        panel(
            kit,
            Some(
                locale
                    .text("Largest items in scope", "Maiores itens no escopo")
                    .into(),
            ),
            None,
        )
        .child(top_rows),
    );

    with_warnings(page, kit, &overview.errors)
}

fn review_actions(
    state: &AppState,
    overview: &devtrim::engine::OverviewSnapshot,
    kit: &Kit,
    runway_badge: El,
) -> (El, &'static str) {
    let locale = state.locale;
    let mut actions = row()
        .w_full()
        .flex_wrap()
        .center_y()
        .gap(8.0)
        .child(runway_badge)
        .child(el().grow(1.0));
    let hint = if state.loading_overview {
        locale.text(
            "Refreshing the previous scan…",
            "Atualizando a varredura anterior…",
        )
    } else if !overview.errors.is_empty() {
        locale.text(
            "Incomplete scan. Check the warnings below before choosing a category.",
            "Varredura incompleta. Confira os avisos abaixo antes de escolher uma categoria.",
        )
    } else if overview.actionable_bytes == 0 {
        locale.text(
            "Nothing to clean in this scan.",
            "Nada para limpar nesta varredura.",
        )
    } else {
        actions = actions.child(
            Button::new(locale.text("Preview 10 GiB plan", "Ver plano de 10 GiB"))
                .variant(ButtonVariant::Outline)
                .disabled(state.loading_free)
                .on_press(|s: &mut AppState| s.ask_free_plan(10, s.shred_preview))
                .build(kit),
        );
        if let Some(category) = state.trash_review() {
            let name = category.category.clone();
            actions = actions.child(
                Button::new(shown(&format!(
                    "{} {} · {}",
                    locale.text("Review", "Revisar"),
                    title_case(&name),
                    format_bytes(category.actionable_bytes)
                )))
                .variant(ButtonVariant::Contrast)
                .disabled(state.loading_free)
                .on_press(move |s: &mut AppState| s.open_confirm_category(&name))
                .build(kit),
            );
            locale.text(
                "Review the largest Trash-only category. Space may stay in use until you empty the Trash.",
                "Revise a maior categoria que só usa a Lixeira. O espaço pode continuar ocupado até esvaziá-la.",
            )
        } else {
            locale.text(
                "No Trash-only plan in this preview. Check the actions in Categories.",
                "Nenhum plano usa só a Lixeira nesta prévia. Confira as ações em Categorias.",
            )
        }
    };
    (actions, hint)
}

/// Keep only the visible rows. Equal sizes retain their original scan order.
fn largest_rows(findings: &[FindingItem]) -> Vec<(usize, &FindingItem)> {
    let mut ranked: Vec<(usize, &FindingItem)> = Vec::with_capacity(6);
    for (idx, finding) in findings.iter().enumerate().filter(|(_, f)| f.is_actionable) {
        let at = ranked.partition_point(|(_, f)| f.size_bytes >= finding.size_bytes);
        if at < 6 {
            if ranked.len() == 6 {
                ranked.pop();
            }
            ranked.insert(at, (idx, finding));
        }
    }
    ranked
}

/// Adds what a probe could not read, so an empty list never passes for "nothing there".
fn with_warnings<'a>(page: El, kit: &Kit, errors: impl IntoIterator<Item = &'a String>) -> El {
    let errors: Vec<&str> = errors.into_iter().map(String::as_str).collect();
    if errors.is_empty() {
        return page;
    }
    page.child(
        Callout::warning()
            .title(format!("{} scan warning(s)", errors.len()))
            .description(shown(&errors.join(" · ")))
            .build(kit),
    )
}

/// How long the free space lasts. Having no earlier sample is not the same as no growth.
enum Runway {
    Unknown,
    Stable,
    Days(f64),
}

impl Runway {
    fn of(growth: Option<&GrowthReport>) -> Self {
        let burn = growth.and_then(|growth| growth.daily_burn_bytes);
        match (growth.and_then(|growth| growth.days_until_full), burn) {
            (Some(days), _) => Self::Days(days),
            (None, Some(burn)) if burn <= 1 => Self::Stable,
            // A known loss without a prediction: nothing is free any more.
            (None, Some(_)) => Self::Days(0.0),
            (None, None) => Self::Unknown,
        }
    }
}

fn rebuild_cost_card(name: &str, bytes: u64, caption: &str, tier: Color, kit: &Kit) -> El {
    col()
        .w_full()
        .min_w(0.0)
        .padding(14.0)
        .gap(6.0)
        .radius(kit.radius.lg)
        .fill(kit.c.bg_base)
        .border(1.0, kit.c.border_base)
        .role("group")
        .label(format!("{name}: {}", format_bytes(bytes)))
        .child(
            row()
                .w_full()
                .center_y()
                .gap(6.0)
                .child(
                    el().size(8.0, 8.0)
                        .radius(2.0)
                        .fill(tier)
                        .shrink_by(0.0)
                        .a11y_hidden(),
                )
                .child(
                    text(name.to_owned())
                        .font(kit.ty.text_small_medium)
                        .color(kit.c.text_strong)
                        .truncate(),
                ),
        )
        .child(
            text(format_bytes(bytes))
                .font(TextStyle::new(20.0, 600.0).lh(26.0).features(TNUM))
                .color(kit.c.text_strong)
                .single_line(),
        )
        .child(
            text(caption.to_owned())
                .font(kit.ty.caption())
                .color(kit.c.text_muted)
                .wrap()
                .w_full(),
        )
}

fn build_categories(state: &AppState, kit: &Kit, mut page: El, wide: bool) -> El {
    let Some(overview) = &state.overview else {
        let waiting = if state.loading_overview {
            "Waiting for scan…"
        } else {
            scan_failed(state.locale)
        };
        return page.child(muted(kit, waiting));
    };

    // Filter bar
    let mut cat_buttons = row().w_full().flex_wrap().gap(6.0);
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
            Button::new(shown(&format!(
                "{} ({})",
                cat.category, cat.actionable_count
            )))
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

    let mut search = row().w_full().center_y().gap(10.0).child(
        col().grow(1.0).min_w(0.0).child(
            TextInput::new(&state.search_edit)
                .placeholder("Filter by path, label, or rebuild hint…")
                .width(None)
                .clear_button()
                .on_edit(|s: &mut AppState| &mut s.search_edit)
                .build(kit),
        ),
    );
    // Reviewing needs one category; with "All" selected there is nothing to name, so no button.
    if let Some(active) = &state.active_category {
        search = search.child(
            Button::new(shown(&format!("Review {} Plan", title_case(active))))
                .variant(ButtonVariant::Contrast)
                .on_press(|s: &mut AppState| {
                    if let Some(cat) = s.active_category.clone() {
                        s.open_confirm_category(&cat);
                    }
                })
                .build(kit),
        );
    }

    page = page.child(cat_buttons).child(search);

    let needle = state.search_edit.text.trim().to_ascii_lowercase();
    let mut list_col = col().w_full().gap(2.0);
    let mut shown = 0usize;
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
        shown += 1;
    }
    if shown == 0 {
        list_col = list_col.child(muted(kit, "No findings match this filter."));
    }

    let list = panel(kit, None, None)
        .padding(6.0)
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(list_col);

    let inspector = build_inspector(state, kit);
    if wide {
        page.child(
            row()
                .w_full()
                .items_start()
                .gap(16.0)
                .child(list)
                .child(col().w(320.0).shrink_by(0.0).min_w(0.0).child(inspector)),
        )
    } else {
        page.child(list.w_full()).child(inspector)
    }
}

fn build_inspector(state: &AppState, kit: &Kit) -> El {
    match state.finding() {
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
            let review_label = format!("Review {} Plan", title_case(&cat_name));
            // A name shown with replaced bytes would explain some other path.
            let path_for_explain = finding.path.clone().filter(|_| finding.path_exact);

            let mut facts = DescriptionList::new()
                .label("Finding details")
                .label_width(84.0)
                .item("Size", format_bytes(finding.size_bytes))
                .item("Action", action_text)
                .item_el(
                    "Path",
                    text(path_display.to_owned())
                        .font(small_mono(kit))
                        .color(kit.c.text_base)
                        .wrap_anywhere()
                        .selectable(true)
                        .w_full(),
                )
                .item("Evidence", shown(&finding.note));
            if let Some(hint) = &finding.rebuild_hint {
                facts = facts.item("Rebuilds with", shown(hint));
            }
            if let Some(explain) = &state.explain {
                facts = facts
                    .item(
                        "Protected",
                        if explain.builtin_protected {
                            "Yes, built-in protection"
                        } else if explain.config_protected.is_some() {
                            "Yes, by your config"
                        } else if explain.project_keep.is_some() {
                            "Yes, its project is kept"
                        } else if explain.project_keep_unknown {
                            "Unknown, its project cannot be read"
                        } else {
                            "No"
                        },
                    )
                    .item("Offers", explain.offers.len().to_string());
            }

            panel(kit, Some(finding.label.clone()), None)
                .child(
                    row()
                        .w_full()
                        .flex_wrap()
                        .gap(6.0)
                        .child(Badge::new(shown(&finding.category)).build(kit))
                        .child(danger_badge(finding.danger, kit))
                        .child(rebuild_badge(finding.rebuild_cost, kit)),
                )
                .child(facts.build(kit))
                .child(
                    row()
                        .w_full()
                        .flex_wrap()
                        .gap(8.0)
                        .child(
                            Button::new("Explain Path")
                                .variant(ButtonVariant::Outline)
                                .disabled(path_for_explain.is_none())
                                .on_press(move |s: &mut AppState| {
                                    if let Some(path) = &path_for_explain {
                                        s.ask_explain(path.into());
                                    }
                                })
                                .build(kit),
                        )
                        .child(
                            Button::new(review_label)
                                .variant(ButtonVariant::Contrast)
                                .disabled(!finding.is_actionable)
                                .on_press(move |s: &mut AppState| {
                                    s.open_confirm_category(&cat_name)
                                })
                                .build(kit),
                        ),
                )
        }
        None => panel(kit, Some("Inspector".into()), None)
            .child(muted(kit, "Select a finding to inspect it.")),
    }
}

fn finding_row(idx: usize, finding: &FindingItem, selected: bool, kit: &Kit) -> El {
    let fill = if selected {
        kit.c.layer_02
    } else {
        Color::TRANSPARENT
    };
    row()
        .key(format!("finding-{idx}"))
        .w_full()
        .min_w(0.0)
        .px(10.0)
        .py(7.0)
        .radius(kit.radius.md)
        .center_y()
        .gap(10.0)
        .fill(fill)
        .focusable(true)
        .label(shown(&format!(
            "{}, {}",
            finding.label,
            format_bytes(finding.size_bytes)
        )))
        .on_press(move |s: &mut AppState| {
            s.select_finding(Some(idx));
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
                        .font(kit.ty.ui_medium)
                        .color(kit.c.text_strong)
                        .truncate(),
                )
                .child(
                    text(finding.path.as_deref().unwrap_or(&finding.note).to_owned())
                        .font(small_mono(kit))
                        .color(kit.c.text_muted)
                        .truncate_middle(),
                ),
        )
        .child(rebuild_badge(finding.rebuild_cost, kit))
        .child(danger_badge(finding.danger, kit))
        .child(size_cell(kit, finding.size_bytes, 72.0))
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
    let (variant, label) = match cost {
        RebuildCost::None => (BadgeVariant::Success, "no rebuild"),
        RebuildCost::Redownload => (BadgeVariant::Accent, "re-download"),
        RebuildCost::Rebuild => (BadgeVariant::Warning, "rebuild"),
        RebuildCost::Irreplaceable => (BadgeVariant::Danger, "irreplaceable"),
    };
    Badge::new(label).variant(variant).build(kit)
}

const EXPLORER_ROWS: usize = 40;

fn build_explorer(state: &AppState, kit: &Kit, mut page: El) -> El {
    let parent_dir = state
        .explorer
        .dir
        .parent()
        .map(std::path::Path::to_path_buf);
    let nav_bar = row()
        .w_full()
        .center_y()
        .gap(12.0)
        .child(
            Button::new("Up")
                .variant(ButtonVariant::Outline)
                .disabled(parent_dir.is_none())
                .on_press(move |s: &mut AppState| {
                    if let Some(parent) = parent_dir.clone() {
                        s.explorer.navigate(parent);
                    }
                })
                .build(kit),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(state.explorer.dir.display().to_string())
                        .font(kit.ty.body_medium)
                        .color(kit.c.text_strong)
                        .truncate_middle(),
                )
                .child(
                    text("Read-only. Allocated sizes on this volume; links are not followed.")
                        .font(kit.ty.caption())
                        .color(kit.c.text_muted)
                        .truncate(),
                ),
        );
    page = page.child(nav_bar);

    let listing = match &state.explorer.phase {
        ExplorerPhase::Dormant | ExplorerPhase::Loading => {
            return page.child(text("Measuring folder sizes…").color(kit.c.text_muted));
        }
        ExplorerPhase::Failed(error) => {
            return page
                .child(
                    Callout::warning()
                        .title("Could not read this folder")
                        .description(shown(error))
                        .build(kit),
                )
                .child(
                    Button::new("Retry")
                        .on_press(|s: &mut AppState| s.explorer.navigate(s.explorer.dir.clone()))
                        .build(kit),
                );
        }
        ExplorerPhase::Ready(listing) => listing,
    };
    if listing.unread_entries > 0 {
        page = page.child(
            Callout::warning()
                .title(format!(
                    "{} unreadable or partial entry(ies) skipped",
                    listing.unread_entries
                ))
                .description("Sizes shown reflect only readable entries on this volume.")
                .build(kit),
        );
    }

    let visible = listing.entries.iter().take(EXPLORER_ROWS);
    let max_bytes = visible
        .clone()
        .map(|entry| entry.size_bytes)
        .max()
        .unwrap_or(1)
        .max(1);
    let mut rows = col().w_full().gap(2.0);
    for (idx, entry) in visible.enumerate() {
        let share = (entry.size_bytes as f32 / max_bytes as f32).clamp(0.02, 1.0);
        let target_dir = entry.raw_path.clone();
        let is_dir = entry.is_dir;
        let name = if is_dir {
            format!("{}/", entry.name)
        } else {
            entry.name.clone()
        };
        rows = rows.child(
            row()
                .key(format!("exp-{idx}"))
                .w_full()
                .min_w(0.0)
                .px(10.0)
                .py(7.0)
                .radius(kit.radius.md)
                .center_y()
                .gap(12.0)
                .focusable(is_dir)
                .label(shown(&format!(
                    "{name}, {}",
                    format_bytes(entry.size_bytes)
                )))
                .on_press(move |s: &mut AppState| {
                    if is_dir {
                        s.explorer.navigate(target_dir.clone());
                    }
                })
                .child(
                    text(name)
                        .font(kit.ty.ui_medium)
                        .color(kit.c.text_strong)
                        .truncate()
                        .w(200.0)
                        .shrink_by(0.0),
                )
                .child(
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .h(6.0)
                        .radius(3.0)
                        .fill(kit.c.layer_02)
                        .child(
                            el().w_frac(share)
                                .h_full()
                                .radius(3.0)
                                .fill(kit.c.bg_accent),
                        ),
                )
                .child(size_cell(kit, entry.size_bytes, 76.0)),
        );
    }
    let total = listing.entries.len();
    if total > EXPLORER_ROWS {
        let note = format!("The {EXPLORER_ROWS} largest of {total} entries.");
        rows = rows.child(muted(kit, note).px(10.0).py(7.0));
    }
    page.child(panel(kit, None, None).padding(6.0).child(rows))
}

fn build_growth(state: &AppState, kit: &Kit, mut page: El) -> El {
    let refresh = Button::new("Refresh Growth")
        .variant(ButtonVariant::Outline)
        .disabled(state.loading_overview || matches!(state.growth_details, GrowthDetails::Loading))
        .on_press(|s: &mut AppState| s.rescan())
        .build(kit);
    let record_hint = col()
        .w_full()
        .gap(6.0)
        .child(muted(kit, "Record a new sample from a terminal:"))
        .child(code_block(kit, "devtrim growth --record"));

    match &state.growth {
        Some(growth) => {
            let runway_text = match Runway::of(Some(growth)) {
                Runway::Days(days) => format!("~{days:.1} days until full at current burn rate"),
                Runway::Stable => "Free space is stable or growing".into(),
                Runway::Unknown if growth.baseline_ts.is_some() => {
                    "No rate yet from the earlier sample".into()
                }
                Runway::Unknown => "No earlier sample to compare with yet".into(),
            };
            let mut free_space =
                panel(kit, Some("Free space (GB)".into()), Some(refresh)).child(muted(
                    kit,
                    format!(
                        "{} · {}-day window · {} samples",
                        runway_text, growth.since_days, growth.sample_count
                    ),
                ));
            if let Some(delta) = growth.free_delta_bytes {
                let now = growth.current.free_bytes;
                let baseline = (now as i64 - delta).max(0);
                let chart = LineChart::new("growth-free-line")
                    .label("Free space, GB")
                    .labels(["Baseline", "Now"])
                    .format(|gb| format!("{gb:.0} GB"))
                    .series(
                        "Free GB",
                        vec![baseline as f32 / BYTES_PER_GB, now as f32 / BYTES_PER_GB],
                    );
                free_space = free_space.child(col().w_full().h(170.0).child(chart.build(kit)));
            }
            page = page.child(free_space.child(record_hint));

            let mut delta_rows = col().w_full().gap(2.0);
            for row_item in &growth.categories {
                let delta_str = match row_item.delta_bytes {
                    Some(delta) if delta > 0 => format!("+{}", format_bytes(delta as u64)),
                    Some(delta) if delta < 0 => {
                        format!("-{}", format_bytes(delta.unsigned_abs()))
                    }
                    Some(_) => "0 B".into(),
                    None => "—".into(),
                };
                let mut r = row()
                    .w_full()
                    .min_w(0.0)
                    .py(6.0)
                    .center_y()
                    .gap(12.0)
                    .child(
                        text(row_item.category.clone())
                            .font(kit.ty.ui_medium)
                            .color(kit.c.text_strong)
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .truncate(),
                    );
                if row_item.anomaly {
                    r = r.child(Badge::new("spike").variant(BadgeVariant::Danger).build(kit));
                }
                r = r.child(size_cell(kit, row_item.current_bytes, 76.0)).child(
                    text(delta_str)
                        .font(kit.ty.ui.features(TNUM))
                        .color(kit.c.text_muted)
                        .align(Align::End)
                        .single_line()
                        .w(84.0)
                        .shrink_by(0.0),
                );
                delta_rows = delta_rows.child(r);
            }
            page = page.child(panel(kit, Some("Category deltas".into()), None).child(delta_rows));
        }
        None => {
            page = page.child(
                panel(kit, Some("Free space (GB)".into()), Some(refresh))
                    .child(muted(
                        kit,
                        if state.overview.is_none() && !state.loading_overview {
                            scan_failed(state.locale)
                        } else {
                            state
                                .locale
                                .text("Reading growth samples…", "Lendo amostras de crescimento…")
                        },
                    ))
                    .child(record_hint),
            );
        }
    }

    let growth_errors = state.growth.iter().flat_map(|growth| &growth.errors);
    let GrowthDetails::Ready { snapshots, suggest } = &state.growth_details else {
        page = with_warnings(page, kit, growth_errors);
        if state.overview.is_some() && !state.loading_overview {
            page = page.child(muted(
                kit,
                state.locale.text(
                    "Reading local snapshots and looking for unexplained folders…",
                    "Lendo snapshots locais e buscando pastas sem categoria…",
                ),
            ));
        }
        return page;
    };
    page = with_warnings(
        page,
        kit,
        growth_errors
            .chain(&snapshots.errors)
            .chain(&suggest.errors),
    );

    // Local APFS snapshots + Unexplained directories (read-only)
    let snap_desc = match snapshots.items.len() {
        0 if !snapshots.errors.is_empty() => "Local snapshots could not be read.".into(),
        0 => "No local APFS / Time Machine snapshots reported.".into(),
        count => format!("{count} local APFS snapshot(s) holding freed blocks until thinned."),
    };
    page =
        page.child(panel(kit, Some("Local snapshots".into()), None).child(muted(kit, snap_desc)));

    if !suggest.items.is_empty() {
        let mut s_rows = col().w_full().gap(2.0);
        for item in suggest.items.iter().take(8) {
            s_rows = s_rows.child(
                row()
                    .w_full()
                    .min_w(0.0)
                    .py(6.0)
                    .center_y()
                    .gap(12.0)
                    .child(
                        text(item.path.as_deref().unwrap_or(&item.label).to_owned())
                            .font(small_mono(kit))
                            .color(kit.c.text_base)
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0)
                            .truncate_middle(),
                    )
                    .child(size_cell(kit, item.size_bytes, 76.0)),
            );
        }
        page = page.child(
            panel(kit, Some("Unexplained large directories".into()), None)
                .child(muted(
                    kit,
                    "Not covered by any cleanup category. Report-only.",
                ))
                .child(s_rows),
        );
    }

    page
}

fn build_vitals(state: &AppState, kit: &Kit, mut page: El) -> El {
    let Some(vitals) = &state.vitals else {
        return page.child(panel(kit, Some("Machine vitals".into()), None).child(muted(
            kit,
            "Reading fixed-argv macOS system tools: sysctl, vm_stat, df, pmset, ps…",
        )));
    };

    let mut facts = DescriptionList::new()
        .label("Machine vitals")
        .label_width(132.0)
        .item("Health score", format!("{}/100", vitals.health.score))
        .item(
            "Signals",
            if vitals.health.missing_inputs.is_empty() {
                "All health signals measured".into()
            } else {
                format!("Missing: {}", vitals.health.missing_inputs.join(", "))
            },
        );
    if let Some(load) = vitals.load_average {
        facts = facts.item(
            "CPU load",
            format!("{:.2} · {:.2} · {:.2}", load[0], load[1], load[2]),
        );
    }
    facts = facts.item(
        "Logical CPUs",
        vitals
            .cpu_count
            .map_or_else(|| "unknown".into(), |c| c.to_string()),
    );
    if let Some(memory) = &vitals.memory {
        facts = facts.item(
            "Memory used",
            format!(
                "{} of {} (active + wired + compressed)",
                format_bytes(memory.used_bytes),
                format_bytes(memory.total_bytes)
            ),
        );
    }
    page = page.child(panel(kit, Some("Machine vitals".into()), None).child(facts.build(kit)));

    if !vitals.unavailable.is_empty() {
        page = page.child(
            Callout::warning()
                .title("Unavailable metrics")
                .description(shown(&vitals.unavailable.join(" · ")))
                .build(kit),
        );
    }
    page
}

fn build_history(state: &AppState, kit: &Kit, page: El) -> El {
    let Some(history) = &state.history else {
        return page.child(text("Loading write-ahead apply journal…").color(kit.c.text_muted));
    };
    let page = with_warnings(page, kit, &history.errors);
    if history.entries.is_empty() {
        if !history.errors.is_empty() {
            return page;
        }
        return page.child(
            panel(kit, Some("No recorded applies yet".into()), None)
                .child(muted(
                    kit,
                    "Every apply writes a synced attempt and result record to:",
                ))
                .child(code_block(kit, "~/.local/state/devtrim/journal.jsonl")),
        );
    }
    let mut rows = col().w_full().gap(2.0);
    for (idx, entry) in history.entries.iter().enumerate() {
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
                .min_w(0.0)
                .py(6.0)
                .center_y()
                .gap(10.0)
                .child(Badge::new(shown(&entry.op)).build(kit))
                .child(
                    Badge::new(shown(&entry.action))
                        .variant(BadgeVariant::Subtle)
                        .build(kit),
                )
                .child(
                    text(entry.target.as_deref().unwrap_or("(command)").to_owned())
                        .font(small_mono(kit))
                        .color(kit.c.text_base)
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0)
                        .truncate_middle(),
                )
                .child(size_cell(kit, entry.size_bytes, 76.0))
                .child(Badge::new(shown(status_label)).variant(variant).build(kit)),
        );
    }
    page.child(
        panel(
            kit,
            Some("Apply journal".into()),
            Some(
                text(format!(
                    "{}{} shown",
                    if history.truncated { "newest " } else { "" },
                    history.entries.len()
                ))
                .font(kit.ty.text_small)
                .color(kit.c.text_muted)
                .single_line(),
            ),
        )
        .child(rows),
    )
}

fn build_settings(state: &AppState, kit: &Kit, mut page: El) -> El {
    let locale = state.locale;
    if let Some(config) = &state.config {
        page = page.child(
            panel(
                kit,
                Some(
                    locale
                        .text("Scan roots and windows", "Raízes e janelas de varredura")
                        .into(),
                ),
                Some(
                    Button::new(locale.code())
                        .variant(ButtonVariant::Ghost)
                        .on_press(|s: &mut AppState| {
                            s.locale = s.locale.toggle();
                        })
                        .build(kit),
                ),
            )
            .child(muted(kit, config.roots_note.clone()))
            .child(
                DescriptionList::new()
                    .label(locale.text("Scan settings", "Configurações"))
                    .label_width(160.0)
                    .item(
                        locale.text("Language", "Idioma"),
                        locale.text("English (en-US)", "Português (pt-BR)"),
                    )
                    .item(
                        locale.text("Project activity", "Atividade de projetos"),
                        format!("{} {}", config.active_days, locale.text("days", "dias")),
                    )
                    .item(
                        locale.text("History retention", "Retenção do histórico"),
                        format!(
                            "{} {}",
                            config.retain_days,
                            locale.text(
                                "days (history and installers)",
                                "dias (histórico e instaladores)"
                            )
                        ),
                    )
                    .item_mono(
                        locale.text("Journal", "Diário"),
                        shown(&config.journal_path),
                    )
                    .item(
                        locale.text("Protected entries", "Entradas protegidas"),
                        if config.protect.is_empty() {
                            locale
                                .text(
                                    "Built-in macOS protections only",
                                    "Somente proteções nativas do macOS",
                                )
                                .into()
                        } else {
                            shown(&config.protect.join(", "))
                        },
                    )
                    .build(kit),
            ),
        );
    }

    page = page.child(
        panel(
            kit,
            Some(
                locale
                    .text("Coding agent MCP integration", "Integração MCP para agentes")
                    .into(),
            ),
            None,
        )
        .child(muted(
            kit,
            locale.text(
                "Add the devtrim MCP server to Claude Code, Codex, Cursor, OpenCode, or Gemini CLI. Read-only by default. Started with --allow-apply, it only moves items to the Trash, in plans of danger 8 or less; it never deletes permanently and never runs Docker or simulator cleanup.",
                "Adicione o servidor MCP do devtrim ao Claude Code, Codex, Cursor, OpenCode ou Gemini CLI. Somente leitura por padrão. Com --allow-apply, apenas move itens para o Lixo em planos de perigo até 8; nunca exclui permanentemente nem limpa Docker ou simuladores.",
            ),
        ))
        .child(code_block(
            kit,
            r#"{ "mcpServers": { "devtrim": { "command": "devtrim", "args": ["mcp"] } } }"#,
        )),
    );
    page
}

/// The dialog body's own inset; the kit pads the header and footer but not the body.
const DIALOG_INSET: f32 = 16.0;

fn build_confirm_dialog(state: &AppState, kit: &Kit, layer: &mut Vec<El>) {
    // A stronger scrim than the kit default, so the page behind a destructive review recedes.
    let mut dialog_kit = kit.clone();
    dialog_kit.c.scrim = kit.c.black.alpha(0.55);
    let kit = &dialog_kit;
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
            gaps,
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
                    .description("Only the exact listed targets below will be moved to macOS Trash (bound by --expect-digest). Disk space is freed only when the Trash is emptied with devtrim trash-empty.")
                    .build(kit)
            };

            let mut target_list = col()
                .w_full()
                .max_h(184.0)
                .shrink()
                .min_h(0.0)
                .gap(2.0)
                .padding(4.0)
                .radius(kit.radius.md)
                .border(1.0, kit.c.border_base)
                .scroll(ScrollSpec::default());
            for (idx, item) in targets.iter().enumerate() {
                let (mode, mode_variant) = if item.is_permanent_command {
                    (
                        state.locale.text("Command", "Comando"),
                        BadgeVariant::Danger,
                    )
                } else if *shred {
                    (
                        state.locale.text("Shred", "Permanente"),
                        BadgeVariant::Danger,
                    )
                } else {
                    (state.locale.text("Trash", "Lixo"), BadgeVariant::Subtle)
                };
                target_list = target_list.child(
                    row()
                        .key(format!("confirm-target-{idx}"))
                        .w_full()
                        .min_w(0.0)
                        .px(8.0)
                        .py(6.0)
                        .gap(10.0)
                        .center_y()
                        .child(Badge::new(mode).variant(mode_variant).build(kit))
                        .child(
                            col()
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0)
                                .gap(2.0)
                                .child(
                                    rune::text(devtrim::engine::display_block(&item.label))
                                        .font(kit.ty.ui_medium)
                                        .color(kit.c.text_strong)
                                        .truncate(),
                                )
                                .child(
                                    // Byte-exact printable-ASCII target (quoted path or explicit argv array):
                                    // rendered via display_block so backslashes in `\u{...}`/`\xNN` stay exact
                                    // without doubling, while still passing the root escape audit.
                                    rune::text(devtrim::engine::display_block(&item.detail))
                                        .key(format!("confirm-target-path-{idx}"))
                                        .font(small_mono(kit))
                                        .color(kit.c.text_muted)
                                        .wrap_anywhere(),
                                ),
                        )
                        .child(size_cell(kit, item.size_bytes, 72.0)),
                );
            }

            let short_digest: String = plan_digest.chars().take(16).collect();
            let mut body = col()
                .w_full()
                .shrink()
                .min_h(0.0)
                .px(DIALOG_INSET)
                .pb(DIALOG_INSET)
                .gap(12.0)
                .child(mode_notice)
                .children(gaps.as_ref().map(|gaps| {
                    Callout::warning()
                        .title("This plan leaves something out")
                        .description(shown(gaps))
                        .build(kit)
                }))
                .child(
                    row()
                        .w_full()
                        .flex_wrap()
                        .gap(8.0)
                        .child(danger_badge(*danger, kit))
                        .child(
                            Badge::new(format!(
                                "{target_count} targets · {}",
                                format_bytes(*total_bytes)
                            ))
                            .variant(BadgeVariant::Subtle)
                            .build(kit),
                        ),
                )
                .child(target_list)
                .child(
                    row()
                        .w_full()
                        .min_w(0.0)
                        .center_y()
                        .gap(8.0)
                        .child(
                            text("Plan digest")
                                .font(kit.ty.caption())
                                .color(kit.c.text_muted)
                                .single_line(),
                        )
                        .child(
                            text(format!("{short_digest}…"))
                                .font(small_mono(kit))
                                .color(kit.c.text_base)
                                .single_line(),
                        )
                        .child(
                            text("enforced via --expect-digest")
                                .font(kit.ty.caption())
                                .color(kit.c.text_muted)
                                .truncate(),
                        ),
                );

            if let Some(required_gb) = requires_typed_gb {
                body = body.child(
                    col()
                        .w_full()
                        .gap(6.0)
                        .child(
                            text(format!(
                                "High danger ({danger}/10). Type {required_gb} (whole GB) to unlock Apply."
                            ))
                            .font(kit.ty.text_small_medium)
                            .color(kit.c.text_strong)
                            .wrap()
                            .w_full(),
                        )
                        .child(
                            TextInput::new(typed_input.as_ref())
                                .placeholder(format!("Type {required_gb}"))
                                .on_edit(|s: &mut AppState| match &mut s.confirm {
                                    ConfirmPhase::Reviewing { typed_input, .. } => {
                                        typed_input.as_mut()
                                    }
                                    _ => &mut s.search_edit,
                                })
                                .build(kit),
                        ),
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

            Dialog::new("confirm-apply-dialog", shown(title))
                .open(true)
                .fit()
                .width(540.0)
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
            Dialog::new("confirm-apply-dialog", shown(&format!("Applying: {title}")))
                .open(true)
                .fit()
                .width(460.0)
                .close_disabled(true)
                .child(
                    col()
                        .w_full()
                        .px(DIALOG_INSET)
                        .pb(DIALOG_INSET)
                        .gap(8.0)
                        .child(
                            text(format!(
                                "Running the verified plan ({})…",
                                format_bytes(*total_bytes)
                            ))
                            .font(kit.ty.ui)
                            .color(kit.c.text_base)
                            .wrap()
                            .w_full(),
                        )
                        .child(code_block(
                            kit,
                            format!("devtrim {operation} --apply --expect-digest {short_digest}…"),
                        )),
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
                    .title(shown(&format!("Completed '{operation}'")))
                    .description(shown(summary))
                    .build(kit)
            } else {
                Callout::danger()
                    .title(shown(&format!(
                        "{} {operation}",
                        state.locale.text("Check cleanup", "Confira a limpeza de")
                    )))
                    .description(shown(summary))
                    .build(kit)
            };
            let footer = row().w_full().child(el().grow(1.0)).child(
                Button::new(state.locale.text("Close", "Fechar"))
                    .variant(ButtonVariant::Contrast)
                    .on_press(|s: &mut AppState| s.confirm = ConfirmPhase::Closed)
                    .build(kit),
            );
            Dialog::new(
                "confirm-apply-dialog",
                state.locale.text("Apply Result", "Resultado da limpeza"),
            )
            .open(true)
            .fit()
            .width(520.0)
            .on_close(|s: &mut AppState| s.confirm = ConfirmPhase::Closed)
            .child(
                col()
                    .w_full()
                    .px(DIALOG_INSET)
                    .pb(DIALOG_INSET)
                    .gap(10.0)
                    .child(callout)
                    .child(
                        col()
                            .key("apply-result-list")
                            .w_full()
                            .max_h(240.0)
                            .shrink()
                            .min_h(0.0)
                            .scroll(ScrollSpec::default())
                            .child(
                                // CLI output arrives as lines, so line breaks stay.
                                rune::text(devtrim::engine::display_block(detail))
                                    .key("apply-result-detail")
                                    .font(small_mono(kit))
                                    .color(kit.c.text_muted)
                                    .wrap_anywhere()
                                    .w_full(),
                            ),
                    ),
            )
            .footer(footer)
            .build(kit, layer);
        }
    }
}
