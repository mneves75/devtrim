//! Explicit state machine and view-model types for `devtrim-desktop`.
//!
//! Safety invariants enforced in types:
//! - Selection or mode changes increment `selection_epoch` and invalidate any
//!   open confirmation review (`ConfirmPhase::Closed`).
//! - Plans with `danger >= 9` require typing the exact GB floor before the
//!   final Apply action becomes enabled.
//! - Mutations carry an immutable SHA-256 `plan_digest` forwarded to the
//!   `devtrim` subprocess via `--expect-digest`.

use crate::worker::{Probe, WorkerBridge, WorkerCmd};
use devtrim::engine::{
    Action, CategoryOverview, ConfigSummary, DirEntryItem, DirListing, ExplainSnapshot,
    FindingItem, FreePlanSnapshot, GrowthReport, HistorySnapshot, Locale, OverviewSnapshot,
    RebuildCost, StatusReport, VolumeSpace, format_bytes, reads_left_to_right,
};
use rune::TextEdit;
use std::path::{Path, PathBuf};

/// Shown until the preview for the chosen mode arrives.
const AWAITING_PREVIEW: &str = "Waiting for fresh preview matching the selected Trash/Shred mode…";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavSection {
    Overview,
    Categories,
    Explorer,
    Growth,
    Vitals,
    History,
    Settings,
}

impl NavSection {
    pub const ALL: [Self; 7] = [
        Self::Overview,
        Self::Categories,
        Self::Explorer,
        Self::Growth,
        Self::Vitals,
        Self::History,
        Self::Settings,
    ];

    pub fn label(self) -> &'static str {
        self.label_for(Locale::EnUs)
    }

    pub fn label_for(self, locale: Locale) -> &'static str {
        match self {
            Self::Overview => locale.text("Overview", "Visão geral"),
            Self::Categories => locale.text("Categories", "Categorias"),
            Self::Explorer => locale.text("Disk Explorer", "Explorador de disco"),
            Self::Growth => locale.text("Growth & Runway", "Crescimento e projeção"),
            Self::Vitals => locale.text("Machine Vitals", "Saúde do Mac"),
            Self::History => locale.text("History", "Histórico"),
            Self::Settings => locale.text("Settings & MCP", "Ajustes e MCP"),
        }
    }

    pub fn subtitle_for(self, locale: Locale) -> &'static str {
        match self {
            Self::Overview => locale.text("Disk health & quick plans", "Espaço e planos rápidos"),
            Self::Categories => locale.text("Findings & explain", "Itens e explicações"),
            Self::Explorer => locale.text("Read-only folder sizes", "Pastas somente leitura"),
            Self::Growth => locale.text("Deltas, snapshots & suggest", "Variações e sugestões"),
            Self::Vitals => locale.text("CPU, memory & thermals", "CPU, memória e térmica"),
            Self::History => locale.text("Write-ahead apply journal", "Diário de aplicações"),
            Self::Settings => locale.text("Roots, protect & agents", "Raízes, proteção e agentes"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemePref {
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone)]
pub struct ConfirmTarget {
    pub label: String,
    pub detail: String,
    pub size_bytes: u64,
    pub is_permanent_command: bool,
}

#[derive(Debug)]
pub enum ConfirmPhase {
    Closed,
    Reviewing {
        operation: String,
        size_arg: Option<String>,
        title: String,
        plan_digest: String,
        target_count: usize,
        total_bytes: u64,
        danger: u8,
        shred: bool,
        has_permanent_commands: bool,
        targets: Vec<ConfirmTarget>,
        /// What the plan does not cover.
        gaps: Option<String>,
        requires_typed_gb: Option<u64>,
        typed_input: Box<TextEdit>,
        selection_epoch: u64,
    },
    Applying {
        operation: String,
        title: String,
        plan_digest: String,
        total_bytes: u64,
    },
    Finished {
        operation: String,
        ok: bool,
        summary: String,
        detail: String,
    },
}

impl ConfirmPhase {
    pub fn is_open(&self) -> bool {
        !matches!(self, Self::Closed)
    }

    /// Whether the final Apply button may fire in the current review state.
    pub fn can_confirm(&self, current_epoch: u64) -> bool {
        match self {
            Self::Reviewing {
                requires_typed_gb,
                typed_input,
                selection_epoch,
                target_count,
                plan_digest,
                ..
            } => {
                if *selection_epoch != current_epoch
                    || *target_count == 0
                    || plan_digest.len() != 64
                {
                    return false;
                }
                match requires_typed_gb {
                    Some(required_gb) => typed_input.text.trim() == required_gb.to_string(),
                    None => true,
                }
            }
            _ => false,
        }
    }
}

pub enum ExplorerPhase {
    Dormant,
    Loading,
    Ready(DirListing),
    Failed(String),
}

pub struct Explorer {
    pub dir: PathBuf,
    pub phase: ExplorerPhase,
}

impl Explorer {
    pub fn navigate(&mut self, dir: PathBuf) {
        self.dir = dir;
        // Keep one request in flight. Up clicks only change the next destination.
        if !matches!(self.phase, ExplorerPhase::Loading) {
            self.phase = ExplorerPhase::Dormant;
        }
    }

    pub fn take_request(&mut self, visible: bool) -> Option<PathBuf> {
        if !visible || !matches!(self.phase, ExplorerPhase::Dormant) {
            return None;
        }
        self.phase = ExplorerPhase::Loading;
        Some(self.dir.clone())
    }

    pub fn finish(&mut self, dir: PathBuf, result: Result<DirListing, String>) {
        if !matches!(self.phase, ExplorerPhase::Loading) {
            return;
        }
        self.phase = if dir != self.dir {
            ExplorerPhase::Dormant
        } else {
            match result {
                Ok(listing) => ExplorerPhase::Ready(listing),
                Err(error) => ExplorerPhase::Failed(error),
            }
        };
    }
}

pub enum WorkerState {
    Fixture,
    Starting,
    Running(WorkerBridge),
    Stopped,
}

pub enum GrowthDetails {
    Dormant,
    Loading,
    Ready { snapshots: Probe, suggest: Probe },
}

pub struct AppState {
    pub nav: NavSection,
    pub theme: ThemePref,
    pub locale: Locale,
    pub frame_saved: bool,
    pub loading_overview: bool,
    pub loading_vitals: bool,
    pub loading_free: bool,
    pub status_banner: Option<String>,

    pub roots: Vec<String>,
    pub overview: Option<OverviewSnapshot>,
    /// The latest overview request; a reply to an older one is dropped.
    pub overview_request: u64,
    pub growth: Option<GrowthReport>,
    pub growth_details: GrowthDetails,
    pub vitals: Option<StatusReport>,
    pub history: Option<HistorySnapshot>,
    pub config: Option<ConfigSummary>,

    // Categories & Findings view state
    pub active_category: Option<String>,
    pub cost_filter: Option<RebuildCost>,
    pub search_edit: TextEdit,
    pub selected_finding: Option<usize>,
    pub explain: Option<ExplainSnapshot>,
    pub shred_preview: bool,
    pub selection_epoch: u64,

    // Read-only Disk Explorer state
    pub explorer: Explorer,

    // Confirmation & Apply state machine
    pub confirm: ConfirmPhase,

    pub worker: WorkerState,
    pub tray: Option<crate::tray::TrayHandle>,
}

impl AppState {
    pub fn new_live() -> Self {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/"));
        Self {
            nav: NavSection::Overview,
            theme: ThemePref::System,
            locale: Locale::detect_macos_gui(),
            frame_saved: false,
            loading_overview: true,
            loading_vitals: false,
            loading_free: false,
            status_banner: None,
            roots: Vec::new(),
            overview: None,
            overview_request: 0,
            growth: None,
            growth_details: GrowthDetails::Dormant,
            vitals: None,
            history: None,
            config: None,
            active_category: None,
            cost_filter: None,
            search_edit: TextEdit::new(""),
            selected_finding: None,
            explain: None,
            shred_preview: false,
            selection_epoch: 1,
            explorer: Explorer {
                dir: home,
                phase: ExplorerPhase::Dormant,
            },
            confirm: ConfirmPhase::Closed,
            worker: WorkerState::Starting,
            tray: None,
        }
    }

    pub fn ensure_live_started(&mut self) {
        if !matches!(self.worker, WorkerState::Starting) {
            return;
        }
        self.worker = WorkerState::Running(WorkerBridge::spawn());
        self.rescan();
        self.send(WorkerCmd::History);
        self.send(WorkerCmd::Config(self.roots.clone()));
    }

    fn send(&self, command: WorkerCmd) -> bool {
        matches!(&self.worker, WorkerState::Running(worker) if worker.send(command))
    }

    /// A closed reply channel says nothing about the subprocess. Keep any
    /// delivered result and never retry a request whose outcome is unknown.
    pub fn worker_stopped(&mut self) {
        self.worker = WorkerState::Stopped;
        self.loading_overview = false;
        self.loading_free = false;
        self.loading_vitals = false;
        self.growth_details = GrowthDetails::Dormant;
        self.overview = None;
        self.invalidate_confirmation();
        if let ConfirmPhase::Applying { operation, .. } = &self.confirm {
            self.confirm = ConfirmPhase::Finished {
                operation: operation.clone(),
                ok: false,
                summary: self.locale.text(
                    "Cleanup outcome unknown. The worker stopped before reporting a result.",
                    "Resultado da limpeza desconhecido. O processo parou antes de informar o resultado.",
                ).into(),
                detail: self.locale.text(
                    "The command may still be running. Check devtrim history and the Trash before trying again.",
                    "O comando pode estar em execução. Confira devtrim history e a Lixeira antes de tentar de novo.",
                ).into(),
            };
        }
    }

    pub fn ask_vitals(&mut self) {
        self.loading_vitals = self.send(WorkerCmd::Vitals);
    }

    /// The whole-home walk is only needed on the Growth page. Both the
    /// sidebar and tray can open it, so request once per accepted overview.
    pub fn start_growth_if_visible(&mut self) -> bool {
        if self.nav != NavSection::Growth
            || self.loading_overview
            || self.overview.is_none()
            || !matches!(self.growth_details, GrowthDetails::Dormant)
        {
            return false;
        }
        if !self.send(WorkerCmd::Growth {
            request: self.overview_request,
        }) {
            return false;
        }
        self.growth_details = GrowthDetails::Loading;
        true
    }

    pub fn ask_explain(&self, path: PathBuf) {
        self.send(WorkerCmd::Explain(path));
    }

    /// Asks for a plan, a scan of its own, unless one is already on its way.
    pub fn ask_free_plan(&mut self, gib: u64, shred: bool) {
        if !self.loading_free {
            self.loading_free = self.send(WorkerCmd::FreePlan {
                roots: self.roots.clone(),
                gib,
                shred,
                selection_epoch: self.selection_epoch,
            });
        }
    }

    /// Opens a plan for review, unless the selection it was asked for has changed.
    pub fn show_free_plan(
        &mut self,
        gib: u64,
        shred: bool,
        selection_epoch: u64,
        result: Result<FreePlanSnapshot, String>,
    ) {
        self.loading_free = false;
        if selection_epoch != self.selection_epoch {
            return;
        }
        let size = format!("{gib}GiB");
        match result {
            Ok(plan) => self.open_confirm_free(&plan, size, shred),
            Err(error) => {
                self.status_banner = Some(format!("Cannot build Free {size} plan: {error}"));
            }
        }
    }

    /// Asks for a fresh overview in the chosen mode.
    pub fn rescan(&mut self) {
        // Invalidate both an open review and a Free request still in the queue.
        self.invalidate_confirmation();
        if !matches!(self.worker, WorkerState::Running(_)) {
            return;
        }
        self.overview_request += 1;
        self.growth = None;
        self.growth_details = GrowthDetails::Dormant;
        self.status_banner = None;
        self.loading_overview = self.send(WorkerCmd::Overview {
            roots: self.roots.clone(),
            shred: self.shred_preview,
            request: self.overview_request,
        });
        self.update_tray();
    }

    /// Shows the reply to the latest request. Its rows are new, so none is selected; a scan that
    /// failed leaves none, because the previous ones no longer describe the disk.
    pub fn show_overview(&mut self, request: u64, result: Result<OverviewSnapshot, String>) {
        if request != self.overview_request {
            return;
        }
        self.loading_overview = false;
        self.overview = None;
        self.select_finding(None);
        match result {
            Ok(overview) => {
                self.overview = Some(overview);
                if self.status_banner.as_deref() == Some(AWAITING_PREVIEW) {
                    self.status_banner = None;
                }
            }
            Err(error) => self.status_banner = Some(format!("Scan failed: {error}")),
        }
        self.update_tray();
    }

    pub fn update_tray(&self) {
        if let Some(tray) = &self.tray {
            let (title, summary) = self.tray_status();
            tray.update_status(&title, &summary);
        }
    }

    /// The menu bar's title and summary, with no figure from before a scan that failed.
    pub fn tray_status(&self) -> (String, String) {
        let unmeasured = || "devtrim".to_owned();
        let status = |en, pt| (unmeasured(), self.locale.text(en, pt).to_owned());
        if matches!(self.worker, WorkerState::Stopped) {
            return status("Worker stopped", "Processo interrompido");
        }
        if self.loading_overview {
            return status("Scanning…", "Analisando…");
        }
        let Some(overview) = &self.overview else {
            return status("Last scan failed", "Falha na última análise");
        };
        if !overview.errors.is_empty() {
            return status("Scan incomplete", "Análise incompleta");
        }
        let title = overview.disk.as_ref().map_or_else(unmeasured, |disk| {
            format!(
                "{} {}",
                format_bytes(disk.available_bytes),
                self.locale.text("free", "livres")
            )
        });
        let reclaimable = format_bytes(overview.actionable_bytes);
        let summary = match self.locale {
            Locale::EnUs => format!("{title} · up to {reclaimable} reclaimable"),
            Locale::PtBr => format!("{title} · até {reclaimable} recuperáveis"),
        };
        (title, summary)
    }

    /// The engine emits one contiguous run of findings per category. Inspect
    /// each run once and keep the first category on a tie, as in the TUI.
    pub fn trash_review(&self) -> Option<&CategoryOverview> {
        let overview = self.overview.as_ref()?;
        if self.loading_overview
            || self.shred_preview
            || overview.shred
            || !overview.errors.is_empty()
        {
            return None;
        }
        let mut rows = overview.findings.as_slice();
        let mut largest = None;
        let mut bytes = 0;
        for category in &overview.categories {
            let (section, rest) = rows.split_at_checked(category.total_findings)?;
            rows = rest;
            if category.actionable_bytes <= bytes || category.actionable_count == 0 {
                continue;
            }
            let mut count = 0;
            let all_trash = section
                .iter()
                .filter(|item| item.is_actionable)
                .all(|item| {
                    count += 1;
                    item.category == category.category
                        && item.action == Action::Trash
                        && (item.exact_target.is_some() || (item.path_exact && item.path.is_some()))
                });
            if all_trash && count == category.actionable_count {
                largest = Some(category);
                bytes = category.actionable_bytes;
            }
        }
        largest
    }

    pub fn select_finding(&mut self, index: Option<usize>) {
        self.selected_finding = index;
        self.explain = None;
    }

    pub fn finding(&self) -> Option<&FindingItem> {
        self.overview.as_ref()?.findings.get(self.selected_finding?)
    }

    /// Shows an explanation only beside the finding it was asked for.
    pub fn show_explain(&mut self, path: &Path, result: Result<ExplainSnapshot, String>) {
        let selected = self.finding().and_then(|finding| finding.path.as_deref());
        if selected.map(Path::new) != Some(path) {
            return;
        }
        match result {
            Ok(explain) => self.explain = Some(explain),
            Err(error) => self.status_banner = Some(format!("Explain failed: {error}")),
        }
    }

    /// Shows how an apply ended and reads the disk again, however the dialog is closed.
    pub fn finish_apply(&mut self, operation: String, ok: bool, summary: String, detail: String) {
        self.confirm = ConfirmPhase::Finished {
            operation,
            ok,
            summary,
            detail,
        };
        self.rescan();
        self.send(WorkerCmd::History);
    }

    pub fn invalidate_confirmation(&mut self) {
        self.selection_epoch = self.selection_epoch.saturating_add(1);
        if matches!(self.confirm, ConfirmPhase::Reviewing { .. }) {
            self.confirm = ConfirmPhase::Closed;
        }
    }

    pub fn toggle_shred_preview(&mut self) {
        self.shred_preview = !self.shred_preview;
        self.rescan();
    }

    pub fn open_confirm_category(&mut self, category: &str) {
        // An apply in flight owns the dialog. A review opened over it would replace its state,
        // let the app quit mid-apply and queue a second apply behind the first.
        if self.loading_overview || matches!(self.confirm, ConfirmPhase::Applying { .. }) {
            return;
        }
        let Some(overview) = &self.overview else {
            return;
        };
        let supports_shred = !matches!(category, "docker" | "simulators" | "leftovers");
        let effective_shred = self.shred_preview && supports_shred;
        if overview.shred != effective_shred && matches!(self.worker, WorkerState::Running(_)) {
            // The overview follows the Shred preview switch, so for a category with no
            // permanent mode no matching preview will ever arrive while the switch is on.
            self.status_banner = Some(if supports_shred || !self.shred_preview {
                AWAITING_PREVIEW.into()
            } else {
                format!(
                    "'{category}' has no permanent-delete mode. Turn off Shred preview to review it."
                )
            });
            return;
        }
        let Some(cat) = overview.categories.iter().find(|c| c.category == category) else {
            return;
        };
        if cat.actionable_count == 0 {
            self.status_banner = Some(format!("Nothing actionable to clean in '{category}'."));
            return;
        }
        if overview.findings.iter().any(|f| {
            f.category == category && f.is_actionable && !f.path_exact && f.exact_target.is_none()
        }) {
            self.status_banner = Some(INEXACT_PATH.into());
            return;
        }
        let targets: Vec<ConfirmTarget> = overview
            .findings
            .iter()
            .filter(|f| f.category == category && f.is_actionable)
            .map(confirm_target_from_finding)
            .collect();
        if targets
            .iter()
            .any(|t| !reads_left_to_right(&t.label) || !reads_left_to_right(&t.detail))
        {
            self.status_banner = Some(INEXACT_PATH.into());
            return;
        }
        let has_permanent_commands = targets.iter().any(|target| target.is_permanent_command);
        let danger = if effective_shred {
            cat.max_danger.max(9)
        } else {
            cat.max_danger
        };
        let requires_typed_gb = (danger >= 9).then_some(cat.actionable_bytes / 1_073_741_824);
        self.confirm = ConfirmPhase::Reviewing {
            operation: category.to_owned(),
            size_arg: None,
            title: format!("Clean {category}"),
            plan_digest: cat.plan_digest.clone(),
            target_count: cat.actionable_count,
            total_bytes: cat.actionable_bytes,
            danger,
            shred: effective_shred,
            has_permanent_commands,
            targets,
            gaps: None,
            requires_typed_gb,
            typed_input: Box::new(TextEdit::new("")),
            selection_epoch: self.selection_epoch,
        };
    }

    pub fn open_confirm_free(&mut self, plan: &FreePlanSnapshot, size_arg: String, shred: bool) {
        // A plan arrives from the worker whenever it is ready. Opening it over a review, an
        // apply or a result would put its enabled Apply button under a click meant for that
        // dialog, so it opens only when nothing else is.
        if self.confirm.is_open() {
            self.status_banner = Some(format!(
                "The Free {size_arg} plan arrived while another dialog was open. Ask for it again."
            ));
            return;
        }
        let unread = plan.errors.first().map(|first| {
            let more = match plan.errors.len() - 1 {
                0 => String::new(),
                count => format!(" (and {count} more)"),
            };
            format!("Part of the disk could not be scanned: {first}{more}")
        });
        if plan.findings.is_empty() {
            self.status_banner = Some(match unread {
                Some(unread) => format!("Nothing to free was found. {unread}"),
                None => "No actionable items match this free plan.".into(),
            });
            return;
        }
        let short = (plan.shortfall_bytes > 0).then(|| {
            format!(
                "All there is to clean comes to {} of the {size_arg} you asked for.",
                format_bytes(plan.selected_bytes)
            )
        });
        let gaps: Vec<String> = short.into_iter().chain(unread).collect();
        if plan
            .findings
            .iter()
            .any(|f| f.is_actionable && !f.path_exact && f.exact_target.is_none())
        {
            self.status_banner = Some(INEXACT_PATH.into());
            return;
        }
        let targets: Vec<ConfirmTarget> = plan
            .findings
            .iter()
            .filter(|f| f.is_actionable)
            .map(confirm_target_from_finding)
            .collect();
        if targets
            .iter()
            .any(|t| !reads_left_to_right(&t.label) || !reads_left_to_right(&t.detail))
        {
            self.status_banner = Some(INEXACT_PATH.into());
            return;
        }
        let has_permanent_commands = targets.iter().any(|target| target.is_permanent_command);
        let danger = if shred {
            plan.plan_danger.max(9)
        } else {
            plan.plan_danger
        };
        let requires_typed_gb = (danger >= 9).then_some(plan.selected_bytes / 1_073_741_824);
        self.confirm = ConfirmPhase::Reviewing {
            operation: "free".into(),
            size_arg: Some(size_arg.clone()),
            title: format!("Least-regret plan: Free {size_arg}"),
            plan_digest: plan.plan_digest.clone(),
            target_count: targets.len(),
            total_bytes: plan.selected_bytes,
            danger,
            shred,
            has_permanent_commands,
            targets,
            gaps: (!gaps.is_empty()).then(|| gaps.join(" ")),
            requires_typed_gb,
            typed_input: Box::new(TextEdit::new("")),
            selection_epoch: self.selection_epoch,
        };
    }

    pub fn dispatch_confirmed_apply(&mut self) {
        if !self.confirm.can_confirm(self.selection_epoch) {
            return;
        }
        let ConfirmPhase::Reviewing {
            operation,
            size_arg,
            title,
            plan_digest,
            total_bytes,
            danger,
            shred,
            ..
        } = std::mem::replace(&mut self.confirm, ConfirmPhase::Closed)
        else {
            return;
        };
        let accepted = self.send(WorkerCmd::Apply(crate::worker::ApplyRequest {
            operation: operation.clone(),
            size_arg,
            plan_digest: plan_digest.clone(),
            danger,
            shred,
            roots: self.roots.clone(),
        }));
        self.confirm = if accepted {
            ConfirmPhase::Applying {
                operation,
                title,
                plan_digest,
                total_bytes,
            }
        } else {
            ConfirmPhase::Finished {
                operation,
                ok: false,
                summary: self
                    .locale
                    .text(
                        "Cleanup did not start. The worker could not receive the request.",
                        "A limpeza não começou. O processo não recebeu a solicitação.",
                    )
                    .into(),
                detail: self
                    .locale
                    .text(
                        "Reopen devtrim and review a fresh scan.",
                        "Reabra o devtrim e revise uma nova varredura.",
                    )
                    .into(),
            }
        };
    }

    /// Deterministic offline fixture state for headless visual snapshots,
    /// AccessKit golden checks, and scripted UI tests. Never touches real HOME.
    pub fn sample_fixture() -> Self {
        use std::collections::BTreeMap;

        let mut by_cost = BTreeMap::new();
        by_cost.insert("none".into(), 1_250_000_000);
        by_cost.insert("redownload".into(), 9_400_000_000);
        by_cost.insert("rebuild".into(), 14_800_000_000);
        by_cost.insert("irreplaceable".into(), 620_000_000);

        let digest_caches =
            "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90".to_owned();
        let digest_artifacts =
            "f0e1d2c3b4a5968778695a4b3c2d1e0ff0e1d2c3b4a5968778695a4b3c2d1e0f".to_owned();
        let digest_agents =
            "11223344556677889900aabbccddeeff11223344556677889900aabbccddeeff".to_owned();

        let categories = vec![
            CategoryOverview {
                category: "artifacts".into(),
                actionable_bytes: 11_600_000_000,
                actionable_count: 3,
                total_findings: 3,
                max_danger: 5,
                plan_digest: digest_artifacts,
            },
            CategoryOverview {
                category: "caches".into(),
                actionable_bytes: 9_400_000_000,
                actionable_count: 2,
                total_findings: 2,
                max_danger: 3,
                plan_digest: digest_caches,
            },
            CategoryOverview {
                category: "node-modules".into(),
                actionable_bytes: 3_200_000_000,
                actionable_count: 1,
                total_findings: 1,
                max_danger: 4,
                plan_digest: "22334455667788990011aabbccddeeff22334455667788990011aabbccddeeff"
                    .into(),
            },
            CategoryOverview {
                category: "agents".into(),
                actionable_bytes: 1_870_000_000,
                actionable_count: 3,
                total_findings: 3,
                max_danger: 6,
                plan_digest: digest_agents,
            },
        ];

        let findings = vec![
            FindingItem {
                category: "artifacts".into(),
                label: "stale target artifacts".into(),
                path: Some("/Users/dev/Projects/analytics/target".into()),
                size_bytes: 6_800_000_000,
                frees_at_least_bytes: Some(6_800_000_000),
                note: "repo last active 2026-10-12 UTC; corroboration: sibling Cargo.toml".into(),
                danger: 5,
                rebuild_cost: RebuildCost::Rebuild,
                rebuild_hint: Some("cargo build".into()),
                action: Action::Trash,
                project: Some("/Users/dev/Projects/analytics".into()),
                is_actionable: true,
                path_exact: true,
                exact_target: None,
            },
            FindingItem {
                category: "artifacts".into(),
                label: "stale target artifacts".into(),
                path: Some("/Users/dev/Projects/atlas/target".into()),
                size_bytes: 2_900_000_000,
                frees_at_least_bytes: Some(2_900_000_000),
                note: "repo last active 2026-09-02 UTC; corroboration: sibling Cargo.toml".into(),
                danger: 5,
                rebuild_cost: RebuildCost::Rebuild,
                rebuild_hint: Some("cargo build".into()),
                action: Action::Trash,
                project: Some("/Users/dev/Projects/atlas".into()),
                is_actionable: true,
                path_exact: true,
                exact_target: None,
            },
            FindingItem {
                category: "artifacts".into(),
                label: "stale .next artifacts".into(),
                path: Some("/Users/dev/Projects/landing/.next".into()),
                size_bytes: 1_900_000_000,
                frees_at_least_bytes: Some(1_900_000_000),
                note: "repo last active 2026-09-30 UTC; corroboration: sibling package.json".into(),
                danger: 5,
                rebuild_cost: RebuildCost::Rebuild,
                rebuild_hint: Some("npm run build".into()),
                action: Action::Trash,
                project: Some("/Users/dev/Projects/landing".into()),
                is_actionable: true,
                path_exact: true,
                exact_target: None,
            },
            FindingItem {
                category: "caches".into(),
                label: "Hugging Face Hub cache".into(),
                path: Some("/Users/dev/.cache/huggingface/hub".into()),
                size_bytes: 5_400_000_000,
                frees_at_least_bytes: Some(5_400_000_000),
                note: "re-downloaded on demand from Hugging Face Hub".into(),
                danger: 2,
                rebuild_cost: RebuildCost::Redownload,
                rebuild_hint: Some("re-fetched automatically".into()),
                action: Action::Trash,
                project: None,
                is_actionable: true,
                path_exact: true,
                exact_target: None,
            },
            FindingItem {
                category: "caches".into(),
                label: "uv package cache".into(),
                path: Some("/Users/dev/.cache/uv".into()),
                size_bytes: 4_000_000_000,
                frees_at_least_bytes: Some(4_000_000_000),
                note: "verified CACHEDIR.TAG; locked across apply".into(),
                danger: 2,
                rebuild_cost: RebuildCost::Redownload,
                rebuild_hint: Some("uv sync".into()),
                action: Action::Trash,
                project: None,
                is_actionable: true,
                path_exact: true,
                exact_target: None,
            },
            FindingItem {
                category: "node-modules".into(),
                label: "stale node_modules".into(),
                path: Some("/Users/dev/Projects/landing/node_modules".into()),
                size_bytes: 3_200_000_000,
                frees_at_least_bytes: Some(3_200_000_000),
                note: "repo last active 2026-10-04 UTC; adjacent package.json".into(),
                danger: 4,
                rebuild_cost: RebuildCost::Rebuild,
                rebuild_hint: Some("npm ci".into()),
                action: Action::Trash,
                project: Some("/Users/dev/Projects/landing".into()),
                is_actionable: true,
                path_exact: true,
                exact_target: None,
            },
            FindingItem {
                category: "agents".into(),
                label: "Claude Code native version 2.1.334".into(),
                path: Some("/Users/dev/.local/share/claude/versions/2.1.334".into()),
                size_bytes: 410_000_000,
                frees_at_least_bytes: Some(410_000_000),
                note: "superseded Claude Code binary (active and newest rollback stay)".into(),
                danger: 2,
                rebuild_cost: RebuildCost::None,
                rebuild_hint: Some("claude install <version>".into()),
                action: Action::Trash,
                project: None,
                is_actionable: true,
                path_exact: true,
                exact_target: None,
            },
            FindingItem {
                category: "agents".into(),
                label: "Claude Code native version 2.1.329".into(),
                path: Some("/Users/dev/.local/share/claude/versions/2.1.329".into()),
                size_bytes: 840_000_000,
                frees_at_least_bytes: Some(840_000_000),
                note: "superseded Claude Code binary (active and newest rollback stay)".into(),
                danger: 2,
                rebuild_cost: RebuildCost::None,
                rebuild_hint: Some("claude install <version>".into()),
                action: Action::Trash,
                project: None,
                is_actionable: true,
                path_exact: true,
                exact_target: None,
            },
            FindingItem {
                category: "agents".into(),
                label: "Codex session transcripts: 2026/09/14".into(),
                path: Some("/Users/dev/.codex/sessions/2026/09/14".into()),
                size_bytes: 620_000_000,
                frees_at_least_bytes: Some(620_000_000),
                note: "untouched for 83 days; agent history is not regenerable".into(),
                danger: 6,
                rebuild_cost: RebuildCost::Irreplaceable,
                rebuild_hint: Some("session history does not come back".into()),
                action: Action::Trash,
                project: None,
                is_actionable: true,
                path_exact: true,
                exact_target: None,
            },
        ];

        let overview = OverviewSnapshot {
            home: "/Users/dev".into(),
            roots: vec![
                "/Users/dev/Projects".into(),
                "/Users/dev/.codex/worktrees".into(),
            ],
            shred: false,
            disk: Some(VolumeSpace {
                available_bytes: 94_000_000_000,
                total_bytes: 1_000_000_000_000,
            }),
            actionable_bytes: 26_070_000_000,
            by_rebuild_cost: by_cost,
            categories,
            findings,
            errors: Vec::new(),
        };

        let mut cat_map = BTreeMap::new();
        cat_map.insert("artifacts".into(), 11_600_000_000);
        cat_map.insert("caches".into(), 9_400_000_000);
        cat_map.insert("node-modules".into(), 3_200_000_000);
        cat_map.insert("agents".into(), 1_870_000_000);

        let growth = GrowthReport {
            operation: "growth",
            since_days: 7,
            recorded: true,
            sample_count: 14,
            baseline_ts: Some(1_795_900_000),
            current: devtrim::engine::GrowthSnapshot {
                ts: 1_796_504_800,
                free_bytes: 94_000_000_000,
                total_bytes: 1_000_000_000_000,
                categories: cat_map,
            },
            free_delta_bytes: Some(-28_000_000_000),
            daily_burn_bytes: Some(4_000_000_000),
            days_until_full: Some(23.5),
            categories: vec![
                devtrim::engine::CategoryDelta {
                    category: "artifacts".into(),
                    current_bytes: 11_600_000_000,
                    delta_bytes: Some(3_400_000_000),
                    anomaly: true,
                },
                devtrim::engine::CategoryDelta {
                    category: "caches".into(),
                    current_bytes: 9_400_000_000,
                    delta_bytes: Some(1_200_000_000),
                    anomaly: false,
                },
                devtrim::engine::CategoryDelta {
                    category: "node-modules".into(),
                    current_bytes: 3_200_000_000,
                    delta_bytes: Some(0),
                    anomaly: false,
                },
            ],
            errors: Vec::new(),
        };

        let explorer_entries = vec![
            DirEntryItem {
                name: "Projects".into(),
                path: "/Users/dev/Projects".into(),
                raw_path: PathBuf::from("/Users/dev/Projects"),
                is_dir: true,
                size_bytes: 48_200_000_000,
                partial: false,
            },
            DirEntryItem {
                name: "Library".into(),
                path: "/Users/dev/Library".into(),
                raw_path: PathBuf::from("/Users/dev/Library"),
                is_dir: true,
                size_bytes: 34_600_000_000,
                partial: false,
            },
            DirEntryItem {
                name: ".cache".into(),
                path: "/Users/dev/.cache".into(),
                raw_path: PathBuf::from("/Users/dev/.cache"),
                is_dir: true,
                size_bytes: 11_100_000_000,
                partial: false,
            },
        ];

        let history = HistorySnapshot {
            entries: vec![devtrim::engine::HistoryEntryItem {
                ts: 1_796_480_000,
                op: "caches".into(),
                action: "trash".into(),
                target: Some("/Users/dev/.cache/uv".into()),
                size_bytes: 4_120_000_000,
                status: Some("ok".into()),
                error: None,
            }],
            truncated: false,
            errors: Vec::new(),
        };

        let config = ConfigSummary {
            home: "/Users/dev".into(),
            roots: vec![
                "/Users/dev/Projects".into(),
                "/Users/dev/.codex/worktrees".into(),
            ],
            roots_note: "scan roots: ~/Projects, ~/.codex/worktrees (default project folders)"
                .into(),
            protect: vec!["/Users/dev/Projects/keep-forever".into()],
            active_days: 7,
            retain_days: 30,
            journal_path: "/Users/dev/.local/state/devtrim/journal.jsonl".into(),
        };

        Self {
            nav: NavSection::Overview,
            theme: ThemePref::Dark,
            locale: Locale::EnUs,
            frame_saved: true,
            loading_overview: false,
            loading_vitals: false,
            loading_free: false,
            status_banner: None,
            roots: Vec::new(),
            overview: Some(overview),
            overview_request: 0,
            growth: Some(growth),
            growth_details: GrowthDetails::Ready {
                snapshots: Probe::default(),
                suggest: Probe::default(),
            },
            vitals: None,
            history: Some(history),
            config: Some(config),
            active_category: None,
            cost_filter: None,
            search_edit: TextEdit::new(""),
            selected_finding: Some(0),
            explain: None,
            shred_preview: false,
            selection_epoch: 1,
            explorer: Explorer {
                dir: PathBuf::from("/Users/dev"),
                phase: ExplorerPhase::Ready(DirListing {
                    entries: explorer_entries,
                    unread_entries: 0,
                }),
            },
            confirm: ConfirmPhase::Closed,
            worker: WorkerState::Fixture,
            tray: None,
        }
    }
}

/// The dialog is the apply's only consent and the digest binds the real bytes,
/// so a target this window cannot show exactly is never offered for review.
/// The second check runs on the very strings the rows draw, typed commands
/// and their socket paths included.
const INEXACT_PATH: &str = "A target's name or command is not valid UTF-8 or holds right-to-left letters, so this window cannot show it exactly. Review this plan with the devtrim CLI.";

fn confirm_target_from_finding(finding: &FindingItem) -> ConfirmTarget {
    let label = devtrim::engine::byte_exact_label(&finding.label);
    match &finding.action {
        Action::Command { program, args } => ConfirmTarget {
            label,
            detail: format!("argv: {}", devtrim::engine::byte_exact_argv(program, args)),
            size_bytes: finding.size_bytes,
            is_permanent_command: true,
        },
        _ => ConfirmTarget {
            label,
            detail: finding.exact_target.clone().unwrap_or_else(|| {
                devtrim::engine::byte_exact_bytes(
                    finding.path.as_deref().unwrap_or(&finding.note).as_bytes(),
                )
            }),
            size_bytes: finding.size_bytes,
            is_permanent_command: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing() -> DirListing {
        DirListing {
            entries: Vec::new(),
            unread_entries: 3,
        }
    }

    #[test]
    fn review_follows_the_largest_complete_trash_only_category() {
        let mut state = AppState::sample_fixture();
        assert_eq!(state.trash_review().unwrap().category, "artifacts");
        for action in [
            Action::Shred,
            Action::Command {
                program: "test".into(),
                args: vec![],
            },
        ] {
            state.overview.as_mut().unwrap().findings[0].action = action;
            let category = state.trash_review().unwrap();
            assert_eq!(category.category, "caches");
            let digest = category.plan_digest.clone();
            state.open_confirm_category("caches");
            assert!(
                matches!(&state.confirm, ConfirmPhase::Reviewing { plan_digest, shred: false, .. } if *plan_digest == digest)
            );
            state.invalidate_confirmation();
        }
        state.loading_overview = true;
        assert!(state.trash_review().is_none());
        state.loading_overview = false;
        state.shred_preview = true;
        assert!(state.trash_review().is_none());
        state.shred_preview = false;
        state
            .overview
            .as_mut()
            .unwrap()
            .errors
            .push("partial scan".into());
        assert!(state.trash_review().is_none());
    }

    #[test]
    fn explorer_defers_until_visible_and_coalesces_navigation() {
        for stale in [Ok(listing()), Err("old failure".into())] {
            let mut explorer = Explorer {
                dir: "/a/b".into(),
                phase: ExplorerPhase::Dormant,
            };
            assert_eq!(explorer.take_request(false), None);
            let old = explorer.take_request(true).unwrap();
            assert_eq!(old, PathBuf::from("/a/b"));
            explorer.navigate("/a".into());
            assert_eq!(explorer.take_request(true), None);
            explorer.navigate("/".into());
            explorer.finish(old, stale);
            assert!(matches!(explorer.phase, ExplorerPhase::Dormant));
            assert_eq!(explorer.take_request(false), None);
            let latest = explorer.take_request(true).unwrap();
            assert_eq!(latest, PathBuf::from("/"));
            explorer.finish(latest, Ok(listing()));
            assert!(matches!(explorer.phase, ExplorerPhase::Ready(_)));
            assert_eq!(explorer.take_request(true), None);
        }
    }

    #[test]
    fn explorer_discards_rows_before_a_failed_navigation_and_waits_for_retry() {
        let mut explorer = Explorer {
            dir: "/old".into(),
            phase: ExplorerPhase::Ready(listing()),
        };
        explorer.navigate("/new".into());
        assert!(matches!(explorer.phase, ExplorerPhase::Dormant));
        let next = explorer.take_request(true).unwrap();
        assert!(matches!(explorer.phase, ExplorerPhase::Loading));
        explorer.finish(next, Err("unreadable".into()));
        assert!(matches!(&explorer.phase, ExplorerPhase::Failed(error) if error == "unreadable"));
        assert_eq!(explorer.take_request(true), None);
        explorer.navigate("/new".into());
        assert_eq!(explorer.take_request(true), Some("/new".into()));
    }

    #[test]
    fn confirm_phase_and_free_plan_reject_stale_epochs_and_invalid_digests() {
        let mut state = AppState::sample_fixture();
        state.open_confirm_category("caches");
        let original_epoch = state.selection_epoch;
        assert!(state.confirm.can_confirm(original_epoch));
        assert!(
            !state.confirm.can_confirm(original_epoch + 1),
            "mismatched selection_epoch must block confirmation"
        );

        if let ConfirmPhase::Reviewing { plan_digest, .. } = &mut state.confirm {
            *plan_digest = "short".into();
        }
        assert!(
            !state.confirm.can_confirm(original_epoch),
            "truncated plan_digest must block confirmation"
        );

        state.invalidate_confirmation();
        assert!(!state.confirm.is_open());

        let stale_plan = FreePlanSnapshot {
            target_bytes: 1_073_741_824,
            selected_bytes: 1_073_741_824,
            total_available_bytes: 1_073_741_824,
            shortfall_bytes: 0,
            plan_danger: 2,
            plan_digest: "a".repeat(64),
            findings: vec![devtrim::engine::FindingItem {
                category: "caches".into(),
                label: "uv cache".into(),
                path: Some("/Users/dev/.cache/uv".into()),
                size_bytes: 1_073_741_824,
                frees_at_least_bytes: Some(1_073_741_824),
                note: "cache".into(),
                danger: 2,
                rebuild_cost: RebuildCost::Redownload,
                rebuild_hint: None,
                action: Action::Trash,
                project: None,
                is_actionable: true,
                path_exact: true,
                exact_target: None,
            }],
            errors: Vec::new(),
        };
        state.show_free_plan(1, false, original_epoch, Ok(stale_plan));
        assert!(
            !state.confirm.is_open(),
            "stale free plan reply must not open a confirmation modal"
        );
    }
}
