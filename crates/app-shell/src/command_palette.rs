//! Zed-style fuzzy Command Palette (`Ctrl+Shift+P`) and Quick Switcher (`Ctrl+P`).

use std::path::PathBuf;

use egui::{Align2, Color32, CornerRadius, Frame, Key, Margin, Order, RichText, Sense, Stroke, Ui};
use molecular_visualization::ColorScheme;
use molecule_core::Element;
use molecule_model::ChargeModel;
use preferences::DisplayStyle;

use crate::icons::{Icon, paint_icon};
use crate::periodic_table_ui::PeriodicSelection;
use crate::spectra_ui::SpectraSubTab;
use crate::theme::ZedTokens;
use crate::zed_widgets::zed_keycap;
use crate::{DockTab, ToolMode, WorkbenchState};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaletteMode {
    #[default]
    Commands,
    QuickSwitch,
}

#[derive(Debug, Clone)]
pub enum PaletteAction {
    OpenPanel(DockTab),
    SwitchGroup(usize),
    SwitchFrame(usize),
    OpenPath(PathBuf),
    SetToolMode(ToolMode),
    SetDisplayStyle(DisplayStyle),
    SetColorScheme(ColorScheme),
    ArmTemplate(usize),
    SelectElement(PeriodicSelection),
    ApplyCalcScheme(usize),
    ToggleTheme,
    ToggleLeftDock,
    ToggleRightDock,
    ToggleBottomDock,
    ToggleFloatingHud,
    NewGroup,
    OpenFile,
    SaveGjf,
    ExportPng,
    Undo,
    Redo,
    FitCameras,
    SpawnView,
    TileViews,
    CloseExtraViews,
    AddValenceH,
    CleanGeometry,
    Rebond,
    Symmetrize,
    Reorient,
    InvertAtoms,
    NewmanProjection,
    QuickLaunchJob,
    OpenSpectraSubTab(SpectraSubTab),
}

#[derive(Debug, Clone)]
pub struct PaletteEntry {
    pub category: String,
    pub label: String,
    pub shortcut: &'static str,
    pub action: PaletteAction,
}

#[derive(Default)]
pub struct CommandPaletteState {
    pub open: bool,
    pub mode: PaletteMode,
    pub query: String,
    pub selected_idx: usize,
    pub just_opened: bool,
}

impl CommandPaletteState {
    pub fn open_mode(&mut self, mode: PaletteMode) {
        self.open = true;
        self.mode = mode;
        self.query.clear();
        self.selected_idx = 0;
        self.just_opened = true;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.query.clear();
        self.selected_idx = 0;
        self.just_opened = false;
    }
}

/// Scores a fuzzy subsequence query against `target` (case-insensitive) and returns matched char indices.
#[must_use]
pub fn fuzzy_match(query: &str, target: &str) -> Option<(i32, Vec<usize>)> {
    let q_chars: Vec<char> = query.trim().to_lowercase().chars().collect();
    if q_chars.is_empty() {
        return Some((0, Vec::new()));
    }
    let t_chars: Vec<char> = target.chars().collect();
    let t_lower: Vec<char> = target.to_lowercase().chars().collect();

    let mut matched_indices = Vec::with_capacity(q_chars.len());
    let mut qi = 0usize;
    let mut score = 0_i32;
    let mut prev_match: Option<usize> = None;

    for (ti, &ch) in t_lower.iter().enumerate() {
        if qi < q_chars.len() && ch == q_chars[qi] {
            matched_indices.push(ti);
            let mut bonus = 10;
            if ti == 0 {
                bonus += 18;
            } else {
                let prev = t_chars[ti - 1];
                if matches!(prev, ' ' | ':' | '/' | '-' | '_' | '>') {
                    bonus += 14;
                }
            }
            if prev_match == Some(ti.saturating_sub(1)) {
                bonus += 12;
            }
            score += bonus;
            prev_match = Some(ti);
            qi += 1;
        }
    }

    if qi == q_chars.len() {
        // Favor tighter matches cleanly.
        score -= (t_chars.len() as i32) / 4;
        Some((score, matched_indices))
    } else {
        None
    }
}

/// Collects live entries matching the current `PaletteMode` (`Commands` vs `QuickSwitch`).
#[must_use]
pub fn build_palette_entries(state: &WorkbenchState, mode: PaletteMode) -> Vec<PaletteEntry> {
    let mut entries = Vec::new();
    match mode {
        PaletteMode::QuickSwitch => {
            for (idx, grp) in state.project.groups.iter().enumerate() {
                entries.push(PaletteEntry {
                    category: "Group".into(),
                    label: format!("G{}: {} ({} frames)", idx + 1, grp.name, grp.frames.len()),
                    shortcut: "",
                    action: PaletteAction::SwitchGroup(idx),
                });
            }
            if let Some(grp) = state.active_group()
                && grp.frames.len() > 1
            {
                for (f_idx, m) in grp.frames.iter().enumerate() {
                    entries.push(PaletteEntry {
                        category: "Frame".into(),
                        label: format!("M{}: {}", f_idx + 1, m.title),
                        shortcut: "",
                        action: PaletteAction::SwitchFrame(f_idx),
                    });
                }
            }
            for (tab, lbl) in dock_panel_catalog() {
                entries.push(PaletteEntry {
                    category: "Panel".into(),
                    label: lbl.into(),
                    shortcut: "",
                    action: PaletteAction::OpenPanel(tab),
                });
            }
            for p in &state.prefs.recent_files {
                entries.push(PaletteEntry {
                    category: "Recent".into(),
                    label: p.clone(),
                    shortcut: "",
                    action: PaletteAction::OpenPath(PathBuf::from(p)),
                });
            }
            for p in state.find_related_files() {
                entries.push(PaletteEntry {
                    category: "Related".into(),
                    label: p.display().to_string(),
                    shortcut: "",
                    action: PaletteAction::OpenPath(p),
                });
            }
        }
        PaletteMode::Commands => {
            let static_cmds: &[(&str, &str, &str, PaletteAction)] = &[
                (
                    "Theme",
                    "Toggle Zed One Dark / One Light Theme",
                    "Alt+T",
                    PaletteAction::ToggleTheme,
                ),
                (
                    "Windows",
                    "Toggle Molecule Builder & Periodic Table Window",
                    "Ctrl+B",
                    PaletteAction::ToggleLeftDock,
                ),
                (
                    "Windows",
                    "Toggle Summary Inspector Window",
                    "Ctrl+Alt+B",
                    PaletteAction::ToggleRightDock,
                ),
                (
                    "Windows",
                    "Toggle Results & Spectra Window",
                    "Ctrl+Shift+J",
                    PaletteAction::ToggleBottomDock,
                ),
                (
                    "View",
                    "Toggle Floating Viewport HUD",
                    "",
                    PaletteAction::ToggleFloatingHud,
                ),
                (
                    "File",
                    "New Molecule Group",
                    "Ctrl+N",
                    PaletteAction::NewGroup,
                ),
                (
                    "File",
                    "Open Structure / Log / Fchk / Cube...",
                    "Ctrl+O",
                    PaletteAction::OpenFile,
                ),
                (
                    "File",
                    "Save Gaussian Input (.gjf)...",
                    "Ctrl+S",
                    PaletteAction::SaveGjf,
                ),
                (
                    "File",
                    "Export High-DPI PNG Render...",
                    "Ctrl+I",
                    PaletteAction::ExportPng,
                ),
                ("Edit", "Undo Molecular Edit", "Ctrl+Z", PaletteAction::Undo),
                ("Edit", "Redo Molecular Edit", "Ctrl+Y", PaletteAction::Redo),
                (
                    "Tools",
                    "Mode: Orbit Camera",
                    "",
                    PaletteAction::SetToolMode(ToolMode::ViewOrbit),
                ),
                (
                    "Tools",
                    "Mode: Select Atoms by Click",
                    "",
                    PaletteAction::SetToolMode(ToolMode::SelectClick),
                ),
                (
                    "Tools",
                    "Mode: Rubberband Box Select",
                    "",
                    PaletteAction::SetToolMode(ToolMode::SelectRubberband),
                ),
                (
                    "Tools",
                    "Mode: Brush Paint Select",
                    "",
                    PaletteAction::SetToolMode(ToolMode::SelectBrush),
                ),
                (
                    "Tools",
                    "Mode: Inquire Distance / Angle / Dihedral",
                    "",
                    PaletteAction::SetToolMode(ToolMode::Inquire),
                ),
                (
                    "Tools",
                    "Mode: Build / Graft Fragment",
                    "",
                    PaletteAction::SetToolMode(ToolMode::BuildFragment),
                ),
                (
                    "Builder",
                    "Add Valence Hydrogens",
                    "",
                    PaletteAction::AddValenceH,
                ),
                (
                    "Builder",
                    "Clean Structure (UFF-style Relaxation)",
                    "",
                    PaletteAction::CleanGeometry,
                ),
                (
                    "Builder",
                    "Rebond Covalent Connectivity",
                    "",
                    PaletteAction::Rebond,
                ),
                (
                    "Builder",
                    "Symmetrize Point Group",
                    "",
                    PaletteAction::Symmetrize,
                ),
                (
                    "Builder",
                    "Reorient to Principal Axes",
                    "",
                    PaletteAction::Reorient,
                ),
                (
                    "Builder",
                    "Invert Selected Coordinates",
                    "",
                    PaletteAction::InvertAtoms,
                ),
                (
                    "Builder",
                    "Align Newman Projection (2 Selected Atoms)",
                    "",
                    PaletteAction::NewmanProjection,
                ),
                (
                    "View",
                    "Style: Ball & Stick",
                    "",
                    PaletteAction::SetDisplayStyle(DisplayStyle::BallAndStick),
                ),
                (
                    "View",
                    "Style: Space-Fill (CPK)",
                    "",
                    PaletteAction::SetDisplayStyle(DisplayStyle::SpaceFill),
                ),
                (
                    "View",
                    "Style: Tube",
                    "",
                    PaletteAction::SetDisplayStyle(DisplayStyle::Tube),
                ),
                (
                    "View",
                    "Style: Wireframe",
                    "",
                    PaletteAction::SetDisplayStyle(DisplayStyle::Wireframe),
                ),
                (
                    "View",
                    "Style: ONIOM Mixed",
                    "",
                    PaletteAction::SetDisplayStyle(DisplayStyle::OniomMixed),
                ),
                (
                    "View",
                    "Color: Element CPK",
                    "",
                    PaletteAction::SetColorScheme(ColorScheme::ElementCpk),
                ),
                (
                    "View",
                    "Color: Mulliken Partial Charge",
                    "",
                    PaletteAction::SetColorScheme(ColorScheme::PartialCharge(
                        ChargeModel::Mulliken,
                    )),
                ),
                (
                    "View",
                    "Color: ONIOM Layer",
                    "",
                    PaletteAction::SetColorScheme(ColorScheme::OniomLayer),
                ),
                (
                    "View",
                    "Center / Fit All Cameras",
                    "",
                    PaletteAction::FitCameras,
                ),
                (
                    "Windows",
                    "Add New 3D Viewport",
                    "",
                    PaletteAction::SpawnView,
                ),
                (
                    "Windows",
                    "Tile 3D Viewports",
                    "Ctrl+T",
                    PaletteAction::TileViews,
                ),
                (
                    "Windows",
                    "Close Extra 3D Viewports",
                    "",
                    PaletteAction::CloseExtraViews,
                ),
                (
                    "Calculate",
                    "Quick Launch Active Setup",
                    "",
                    PaletteAction::QuickLaunchJob,
                ),
                (
                    "Results",
                    "Spectra: Vibrations / IR / Raman",
                    "",
                    PaletteAction::OpenSpectraSubTab(SpectraSubTab::IrRaman),
                ),
                (
                    "Results",
                    "Spectra: GIAO NMR",
                    "",
                    PaletteAction::OpenSpectraSubTab(SpectraSubTab::Nmr),
                ),
                (
                    "Results",
                    "Spectra: TD-DFT UV-Vis",
                    "",
                    PaletteAction::OpenSpectraSubTab(SpectraSubTab::UvVis),
                ),
                (
                    "Results",
                    "Spectra: Optimization / SCF Convergence",
                    "",
                    PaletteAction::OpenSpectraSubTab(SpectraSubTab::ScfOpt),
                ),
                (
                    "Results",
                    "Spectra: Boltzmann Mixture Editor",
                    "",
                    PaletteAction::OpenSpectraSubTab(SpectraSubTab::Mixture),
                ),
                (
                    "Results",
                    "Spectra: Isotopologue Hessian",
                    "",
                    PaletteAction::OpenSpectraSubTab(SpectraSubTab::Isotopologues),
                ),
            ];
            for &(cat, lbl, sc, ref act) in static_cmds {
                entries.push(PaletteEntry {
                    category: cat.into(),
                    label: lbl.into(),
                    shortcut: sc,
                    action: act.clone(),
                });
            }
            for (tab, lbl) in dock_panel_catalog() {
                entries.push(PaletteEntry {
                    category: "Panel".into(),
                    label: format!("Focus {lbl}"),
                    shortcut: "",
                    action: PaletteAction::OpenPanel(tab),
                });
            }
            for (idx, sc) in state.prefs.schemes.iter().enumerate() {
                entries.push(PaletteEntry {
                    category: "Scheme".into(),
                    label: format!("Apply Scheme: {}", sc.name),
                    shortcut: "",
                    action: PaletteAction::ApplyCalcScheme(idx),
                });
            }
            for (idx, tpl) in state.templates.iter().enumerate() {
                entries.push(PaletteEntry {
                    category: "Fragment".into(),
                    label: format!("Arm Fragment: {}", tpl.name),
                    shortcut: "",
                    action: PaletteAction::ArmTemplate(idx),
                });
            }
            for z in [
                1_u8, 5, 6, 7, 8, 9, 14, 15, 16, 17, 26, 27, 28, 29, 30, 35, 46, 53, 78, 79,
            ] {
                if let Ok(el) = Element::from_atomic_number(z) {
                    entries.push(PaletteEntry {
                        category: "Element".into(),
                        label: format!("Build Element: {} ({})", el.name(), el.symbol()),
                        shortcut: "",
                        action: PaletteAction::SelectElement(PeriodicSelection::Element(z)),
                    });
                }
            }
            entries.push(PaletteEntry {
                category: "Element".into(),
                label: "Build Element: Dummy Atom (X)".into(),
                shortcut: "",
                action: PaletteAction::SelectElement(PeriodicSelection::DummyX),
            });
            entries.push(PaletteEntry {
                category: "Element".into(),
                label: "Build Element: Ghost Atom (Bq)".into(),
                shortcut: "",
                action: PaletteAction::SelectElement(PeriodicSelection::GhostBq),
            });
        }
    }
    entries
}

fn dock_panel_catalog() -> [(DockTab, &'static str); 14] {
    [
        (
            DockTab::BuilderPalette,
            "Molecule Builder & Periodic Table (Window)",
        ),
        (
            DockTab::AtomListEditor,
            "Atom List Editor (Separate Window)",
        ),
        (
            DockTab::StructureEditors,
            "Structure Editors (Z-Matrix / Redundant / PBC)",
        ),
        (DockTab::SurfacesAndContours, "Surfaces & 2D Contours"),
        (DockTab::MoEditor, "Molecular Orbital (MO) Editor"),
        (
            DockTab::CalcSetup,
            "Calculation Setup (Gaussian / ORCA / OpenQC)",
        ),
        (
            DockTab::CurrentJobs,
            "Job Manager & Cluster Backends (Window)",
        ),
        (DockTab::InspectorAndGjf, "Summary Inspector & .gjf Deck"),
        (
            DockTab::ResultsAndSpectra,
            "Results & Spectra (IR / NMR / UV-Vis)",
        ),
        (DockTab::Graph3D, "3D Results Visualizer (PES / Waterfall)"),
        (DockTab::MoleculeGroupTable, "Molecule Group Table"),
        (DockTab::ViewFile, "Log & Output Viewer (File)"),
        (DockTab::Preferences, "OpenQB Preferences (Window)"),
        (DockTab::HelpTutorial, "Reference Guide & Tutorials (F1)"),
    ]
}

/// Draws the centered Zed Command Palette / Quick Switcher overlay and returns a triggered action.
pub fn draw_command_palette(
    ctx: &egui::Context,
    state: &mut WorkbenchState,
    tokens: &ZedTokens,
) -> Option<PaletteAction> {
    if !state.palette_ui.open {
        return None;
    }

    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        state.palette_ui.close();
        return None;
    }

    let all_entries = build_palette_entries(state, state.palette_ui.mode);
    let query = state.palette_ui.query.clone();
    let mut ranked: Vec<(i32, PaletteEntry, Vec<usize>)> = all_entries
        .into_iter()
        .filter_map(|e| {
            let full = format!("{}: {}", e.category, e.label);
            let cat_prefix_len = e.category.chars().count() + 2;
            fuzzy_match(&query, &full).map(|(score, indices)| {
                let label_indices: Vec<usize> = indices
                    .into_iter()
                    .filter(|&i| i >= cat_prefix_len)
                    .map(|i| i - cat_prefix_len)
                    .collect();
                (score, e, label_indices)
            })
        })
        .collect();
    ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.label.cmp(&b.1.label)));
    ranked.truncate(14);

    if ranked.is_empty() {
        state.palette_ui.selected_idx = 0;
    } else if state.palette_ui.selected_idx >= ranked.len() {
        state.palette_ui.selected_idx = ranked.len() - 1;
    }

    if ctx.input(|i| i.key_pressed(Key::ArrowDown)) && !ranked.is_empty() {
        state.palette_ui.selected_idx = (state.palette_ui.selected_idx + 1) % ranked.len();
    }
    if ctx.input(|i| i.key_pressed(Key::ArrowUp)) && !ranked.is_empty() {
        state.palette_ui.selected_idx =
            (state.palette_ui.selected_idx + ranked.len() - 1) % ranked.len();
    }

    let mut triggered: Option<PaletteAction> = None;
    if ctx.input(|i| i.key_pressed(Key::Enter))
        && let Some((_, entry, _)) = ranked.get(state.palette_ui.selected_idx)
    {
        triggered = Some(entry.action.clone());
    }

    let width = (ctx.content_rect().width() * 0.52).clamp(440.0, 680.0);
    let mut close_requested = false;

    egui::Area::new(egui::Id::unique("openqb_zed_command_palette"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_TOP, [0.0, 52.0])
        .show(ctx, |ui| {
            Frame::new()
                .fill(tokens.elevated_surface_bg)
                .stroke(Stroke::new(1.0, tokens.border_focused))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::same(8))
                .shadow(egui::Shadow {
                    offset: [0, 8],
                    blur: 24,
                    spread: 0,
                    color: Color32::from_black_alpha(120),
                })
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.horizontal(|ui| {
                        let prompt_tag = match state.palette_ui.mode {
                            PaletteMode::Commands => ">",
                            PaletteMode::QuickSwitch => "Go",
                        };
                        ui.label(
                            RichText::new(prompt_tag)
                                .monospace()
                                .strong()
                                .color(tokens.text_accent),
                        );
                        let hint = match state.palette_ui.mode {
                            PaletteMode::Commands => {
                                "Type a command, element, fragment, or panel..."
                            }
                            PaletteMode::QuickSwitch => {
                                "Switch molecule group, frame, panel, or file..."
                            }
                        };
                        let te = egui::TextEdit::singleline(&mut state.palette_ui.query)
                            .hint_text(hint)
                            .frame(Frame::NONE)
                            .desired_width(width - 90.0);
                        let resp = ui.add(te);
                        if state.palette_ui.just_opened {
                            resp.request_focus();
                            state.palette_ui.just_opened = false;
                        }
                        if resp.changed() {
                            state.palette_ui.selected_idx = 0;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Esc").clicked() {
                                close_requested = true;
                            }
                        });
                    });

                    ui.separator();

                    egui::ScrollArea::vertical()
                        .max_height(340.0)
                        .show(ui, |ui| {
                            if ranked.is_empty() {
                                ui.label(
                                    RichText::new("No matching commands or items")
                                        .color(tokens.text_muted)
                                        .small(),
                                );
                            }
                            for (row_idx, (_, entry, hl_indices)) in ranked.iter().enumerate() {
                                let is_sel = row_idx == state.palette_ui.selected_idx;
                                let clicked =
                                    draw_palette_row(ui, tokens, entry, hl_indices, is_sel);
                                if clicked {
                                    triggered = Some(entry.action.clone());
                                }
                            }
                        });
                });
        });

    if close_requested || triggered.is_some() {
        state.palette_ui.close();
    }
    triggered
}

fn draw_palette_row(
    ui: &mut Ui,
    tokens: &ZedTokens,
    entry: &PaletteEntry,
    hl_indices: &[usize],
    selected: bool,
) -> bool {
    let fill = if selected {
        tokens.element_selected
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if selected {
        Stroke::new(1.0, tokens.border_focused)
    } else {
        Stroke::NONE
    };
    let row_resp = Frame::new()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let icon = match entry.category.as_str() {
                    "Theme" => Icon::ThemeToggle,
                    "File" | "Recent" | "Related" => Icon::FileOpen,
                    "Edit" => Icon::Cut,
                    "Tools" => Icon::SelectClick,
                    "Builder" | "Fragment" => Icon::BuildAtom,
                    "Element" => Icon::PeriodicTable,
                    "View" => Icon::Orbit,
                    "Windows" | "Panel" => Icon::WindowLayout,
                    "Calculate" | "Scheme" => Icon::JobCluster,
                    "Results" => Icon::Spectra,
                    _ => Icon::QuickGo,
                };
                let (icon_rect, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), Sense::hover());
                paint_icon(ui.painter(), icon_rect, icon, tokens.text_accent);
                ui.label(
                    RichText::new(format!("[{}]", entry.category))
                        .monospace()
                        .size(11.0)
                        .color(tokens.text_accent),
                );
                let job = build_highlighted_job(&entry.label, hl_indices, tokens);
                ui.label(job);
                if !entry.shortcut.is_empty() {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        zed_keycap(ui, tokens, entry.shortcut);
                    });
                }
            });
        })
        .response
        .interact(egui::Sense::click());
    row_resp.clicked()
}

fn build_highlighted_job(
    text: &str,
    hl_indices: &[usize],
    tokens: &ZedTokens,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    let font_id = egui::FontId::proportional(13.0);
    for (ci, ch) in text.chars().enumerate() {
        let is_match = hl_indices.contains(&ci);
        let mut buf = [0_u8; 4];
        let s = ch.encode_utf8(&mut buf);
        job.append(
            s,
            0.0,
            egui::TextFormat {
                font_id: font_id.clone(),
                color: if is_match {
                    tokens.text_accent
                } else {
                    tokens.text
                },
                background: if is_match {
                    tokens.search_match_bg
                } else {
                    Color32::TRANSPARENT
                },
                ..Default::default()
            },
        );
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_matcher_ranks_prefix_and_boundary_matches() {
        let (s_exact, idx_exact) = fuzzy_match("benz", "Arm Fragment: Benzene (C6H6)").unwrap();
        let (s_loose, _) =
            fuzzy_match("benz", "Build Element: Beryllium (Be)").unwrap_or((i32::MIN, vec![]));
        assert!(s_exact > s_loose);
        assert_eq!(idx_exact.len(), 4);
        assert!(fuzzy_match("xyzzy9", "Clean Structure").is_none());
    }
}
