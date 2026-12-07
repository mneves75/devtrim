//! Native macOS Menu Bar companion (`NSStatusBar` / `NSStatusItem`) via `rune::Tray`.

use rune::{Tray, TrayEvent, TrayIcon, TrayItem, TraySpec};
use std::sync::mpsc::{self, Receiver};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayAction {
    Activate,
    Rescan,
    Free20G,
    OpenExplorer,
    OpenGrowth,
    Quit,
}

pub struct TrayHandle {
    tray: Tray,
    rx: Receiver<TrayAction>,
}

impl TrayHandle {
    pub fn start(initial_free_label: &str) -> Option<Self> {
        let (tx, rx) = mpsc::channel();
        let icon = build_template_icon();
        let spec = TraySpec::new("com.mneves75.devtrim", initial_free_label, icon)
            .tooltip("devtrim — macOS developer disk hygiene")
            .menu(default_menu_items(initial_free_label))
            .menu_on_primary_click(true);
        let tray = Tray::new(spec, move |event| match event {
            TrayEvent::Activate { .. } => {
                let _ = tx.send(TrayAction::Activate);
            }
            TrayEvent::Menu(id) => {
                let action = match id.as_str() {
                    "open" => Some(TrayAction::Activate),
                    "rescan" => Some(TrayAction::Rescan),
                    "free20" => Some(TrayAction::Free20G),
                    "explorer" => Some(TrayAction::OpenExplorer),
                    "growth" => Some(TrayAction::OpenGrowth),
                    "quit" => Some(TrayAction::Quit),
                    _ => None,
                };
                if let Some(action) = action {
                    let _ = tx.send(action);
                }
            }
            _ => {}
        })
        .ok()?;
        Some(Self { tray, rx })
    }

    pub fn update_status(&self, free_label: &str, reclaimable_label: &str) {
        self.tray.set_title(free_label);
        self.tray.set_tooltip(format!(
            "devtrim · {free_label} · {reclaimable_label} reclaimable"
        ));
        self.tray.set_menu(default_menu_items(&format!(
            "{free_label} · {reclaimable_label} reclaimable"
        )));
    }

    pub fn try_recv(&self) -> Option<TrayAction> {
        self.rx.try_recv().ok()
    }
}

fn default_menu_items(summary: &str) -> Vec<TrayItem> {
    vec![
        TrayItem::action("status", summary).enabled(false),
        TrayItem::Separator,
        TrayItem::action("open", "Open devtrim Window"),
        TrayItem::action("rescan", "Rescan Now"),
        TrayItem::action("free20", "Preview: Free 20 GiB"),
        TrayItem::Separator,
        TrayItem::action("explorer", "Disk Explorer (Read-Only)"),
        TrayItem::action("growth", "Growth & Runway"),
        TrayItem::Separator,
        TrayItem::action("quit", "Quit devtrim"),
    ]
}

/// Crisp 22×22 monochrome template glyph (a minimal geometric disk ring with
/// trim notch) rendered in pure Rust RGBA — no external image files needed.
fn build_template_icon() -> TrayIcon {
    const SIDE: u32 = 22;
    let mut rgba = vec![0u8; (SIDE * SIDE * 4) as usize];
    let center = (SIDE as f32 - 1.0) * 0.5;
    for y in 0..SIDE {
        for x in 0..SIDE {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt();
            let on_ring = (5.4..=8.4).contains(&dist) && !(dx > 1.5 && dy < -1.5);
            let on_core = dist <= 2.3;
            if on_ring || on_core {
                let idx = ((y * SIDE + x) * 4) as usize;
                rgba[idx] = 255;
                rgba[idx + 1] = 255;
                rgba[idx + 2] = 255;
                rgba[idx + 3] = 255;
            }
        }
    }
    TrayIcon::rgba(SIDE, SIDE, rgba).template(true)
}
