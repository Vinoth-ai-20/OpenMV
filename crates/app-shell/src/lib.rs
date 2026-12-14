//! Main dockable desktop workbench shell (`WorkbenchApp`) styled with Zed's design system
//! (`One Dark` / `One Light` tokens, command palette, dock rails, and floating HUD).

pub mod calc_setup_ui;
pub mod command_palette;
pub mod editors;
pub mod graph_3d_ui;
pub mod help_system;
pub mod icons;
pub mod jobs_ui;
pub mod log_index;
pub mod menu_bar;
pub mod mo_editor_ui;
pub mod periodic_table_ui;
pub mod prefs_ui;
pub mod results_views_ui;
pub mod spectra_ui;
pub mod surfaces_ui;
pub mod theme;
pub mod viewport_input;
pub mod zed_widgets;

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use calc_setup_ui::{CalcSetupUiState, draw_calc_setup};
use command_palette::{CommandPaletteState, PaletteAction, PaletteMode, draw_command_palette};
use editors::{EditorUiState, draw_structure_editors};
use egui::{Color32, Frame, Margin, RichText, Sense, Stroke, Ui};
use egui_dock::{DockArea, DockState, TabViewer};
use external_engine_adapter::{
    ComputationalEngine, CubegenKind, CubegenQuality, EngineDiscoveryReport, EngineStatus,
    GaussianEngine, OpenQcEngine, OrcaEngine, auto_detect_engines, run_formchk, run_openqc_cube,
};
use gaussian_io::{Link0Directives, load_gjf_file, write_gjf};
use gaussian_output_parser::{
    FchkData, GaussianLogData, parse_esp_file, parse_fchk_file, parse_log_file,
};
use glam::{Quat, Vec3};
use graph_3d_ui::{Graph3DUiState, draw_3d_results_graph};
use help_system::{
    HelpTopic, HelpUiState, draw_help_tutorial_panel, render_sticky_tooltip, with_tip,
};
use icons::{Icon, paint_icon, zed_icon_pill};
use image_export::{
    export_animation_gif_with_device, export_mp4_with_ffmpeg, export_png_sequence_with_device,
    render_scene_rgba_with_device, save_rgba_png, save_rgba_tiff,
};
use job_manager::{JobManager, JobStatus};
use jobs_ui::{JobsUiState, draw_current_jobs_and_prefs};
use mo_editor_ui::{MoEditorUiState, draw_mo_editor};
use molecular_geometry::{
    SymmetryTolerance, angle_deg, clean_structure, detect_chiral_centers, dihedral_deg, distance,
    rebond, reorient_principal_axes, symmetrize_molecule,
};
use molecular_orbitals::{NativeCubeKind, NativeCubeQuality, generate_cube_from_fchk};
use molecular_renderer::{
    ArcballCamera, MoleculeRenderCallback, MoleculeRendererResources, RenderScene,
};
use molecular_visualization::{
    AtomLabelMode, ColorScheme, DisplayOptions, contrast_label_palette, diverging_charge_color,
    format_atom_label, resolve_atom_color, resolve_molecule_charge_profile,
};
use molecule_builder::{
    FragmentCategory, FragmentTemplate, add_valence_hydrogens, built_in_templates, invert_atoms,
    place_centroid_dummy, place_fragment,
};
use molecule_core::Element;
use molecule_editor::{ReplaceMoleculeCommand, SetBondCommand, UndoHistory};
use molecule_model::{BondOrder, ChargeModel, Molecule, MoleculeGroup};
use periodic_table_ui::{CoordinationKind, PeriodicSelection};
use preferences::{AppPreferences, DisplayStyle};
use prefs_ui::{PrefsUiState, draw_preferences_panel};
use project_manager::WorkbenchProject;
use results_views_ui::{
    draw_builder_fragment_preview, draw_molecule_group_table, draw_view_file_panel,
};
use spectra_ui::{SpectraUiState, draw_results_and_spectra};
use structure_io::load_structure_file;
use surfaces_ui::{SurfaceUiState, draw_surfaces_panel};
use theme::ZedTokens;
use tracing::{error, info};
use viewport_input::handle_viewport_interaction;
use volumetric_data::VolumetricGrid;
use zed_widgets::{hud_card_frame, zed_status_dot};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolMode {
    ViewOrbit,
    SelectClick,
    SelectRubberband,
    SelectBrush,
    Inquire,
    BuildFragment,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimationExportFormat {
    AnimatedGif,
    PngSequence,
    Mp4Ffmpeg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DockTab {
    Viewport3D(usize),
    BuilderPalette,
    AtomListEditor,
    StructureEditors,
    SurfacesAndContours,
    MoEditor,
    CalcSetup,
    CurrentJobs,
    InspectorAndGjf,
    ResultsAndSpectra,
    Graph3D,
    MoleculeGroupTable,
    ViewFile,
    Preferences,
    HelpTutorial,
}

#[derive(Debug, Clone)]
pub struct ViewportState {
    pub id: usize,
    pub group_index: usize,
    pub camera: ArcballCamera,
    pub options: DisplayOptions,
    pub linked: bool,
}

impl ViewportState {
    pub fn new(id: usize) -> Self {
        let camera = ArcballCamera {
            distance: 6.5,
            ..Default::default()
        };
        Self {
            id,
            group_index: 0,
            camera,
            options: DisplayOptions::default(),
            linked: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LogViewerMode {
    #[default]
    AutoFollowJob,
    InputDeckPreview,
    OpenedFile,
}

#[derive(Default)]
pub struct SmartSlideSession {
    pub move_group: bool,
    pub dragging_snapshot: Option<Molecule>,
    pub active_value: f64,
}

pub struct WorkbenchState {
    pub project: WorkbenchProject,
    pub prefs: AppPreferences,
    pub history: UndoHistory,
    pub viewports: HashMap<usize, ViewportState>,
    pub next_viewport_id: usize,
    pub primary_viewport_id: usize,
    pub tool_mode: ToolMode,
    pub templates: Vec<FragmentTemplate>,
    pub active_category: FragmentCategory,
    pub active_template_idx: usize,
    pub active_log: Option<GaussianLogData>,
    pub active_fchk: Option<FchkData>,
    pub active_cube: Option<VolumetricGrid>,
    pub selected_mode_index: Option<usize>,
    pub animate_mode: bool,
    pub anim_phase: f32,
    pub status_message: String,
    pub route_draft: String,
    pub ir_fwhm_cm1: f64,
    pub smart_slide: SmartSlideSession,
    pub editor_ui: EditorUiState,
    pub surface_ui: SurfaceUiState,
    pub mo_ui: MoEditorUiState,
    pub spectra_ui: SpectraUiState,
    pub calc_setup_ui: CalcSetupUiState,
    pub jobs_ui: JobsUiState,
    pub job_manager: JobManager,
    pub prefs_ui: PrefsUiState,
    pub help_ui: HelpUiState,
    pub graph_3d_ui: Graph3DUiState,
    pub palette_ui: CommandPaletteState,
    pub theme_tokens: ZedTokens,
    pub active_right_tab: DockTab,
    pub active_bottom_tab: DockTab,
    pub openqc_detected: bool,
    pub armed_custom_fragment: Option<FragmentTemplate>,
    pub periodic_selection: PeriodicSelection,
    pub periodic_coord: CoordinationKind,
    pub context_atom: Option<usize>,
    pub clipboard: Option<Molecule>,
    pub pending_os_clipboard_text: Option<String>,
    pub log_index: log_index::FileLogIndex,
    pub show_stereochemistry: bool,
    pub show_builder_preview: bool,
    pub builder_preview_camera: ArcballCamera,
    pub builder_preview_tpl_name: String,
    pub rubberband_start: Option<egui::Pos2>,
    pub rubberband_current: Option<egui::Pos2>,
    pub brush_cursor: Option<egui::Pos2>,
    pub win_log_viewer_open: bool,
    pub win_builder_open: bool,
    pub win_calc_setup_open: bool,
    pub win_preferences_open: bool,
    pub win_about_open: bool,
    pub win_atom_list_open: bool,
    pub win_job_manager_open: bool,
    pub win_help_open: bool,
    pub win_editors_open: bool,
    pub win_surfaces_open: bool,
    pub win_mo_open: bool,
    pub win_spectra_open: bool,
    pub win_graph3d_open: bool,
    pub win_inspector_open: bool,
    pub win_group_table_open: bool,
    pub alt_drag_snapshot: Option<Molecule>,
    pub last_opened_path: Option<PathBuf>,
    pub file_viewer_text: String,
    pub file_viewer_edit_mode: bool,
    pub file_viewer_line_sig: u64,
    pub file_viewer_line_ranges: Vec<(usize, usize)>,
    pub log_viewer_mode: LogViewerMode,
    pub follow_running_job: bool,
    pub following_job_id: Option<u64>,
    pub last_auto_followed_job_id: Option<u64>,
    pub pending_sibling_repaint: bool,
    pub focus_window_requests: Vec<&'static str>,
    pub scene_cache: HashMap<usize, (u64, Arc<RenderScene>)>,
    pub builder_preview_scene: Option<(String, Arc<RenderScene>)>,
    pub inspector_gjf_cache: Option<(u64, String)>,
    pub export_transparent: bool,
    pub export_width: u32,
    pub export_height: u32,
}

impl Default for WorkbenchState {
    fn default() -> Self {
        let templates = built_in_templates();
        let mut starter = Molecule::new(1, "Methane (Starter)");
        let _ = place_fragment(&mut starter, &templates[0], [0.0, 0.0, 0.0]);

        let mut project = WorkbenchProject::default();
        project
            .groups
            .push(MoleculeGroup::new(1, "Starter", starter));

        let cfg_path = AppPreferences::default_config_path();
        let mut prefs = AppPreferences::load_from_file(&cfg_path).unwrap_or_default();
        let before_engines = prefs.external_engines.clone();
        auto_detect_engines(&mut prefs.external_engines);
        if cfg_path.exists() && prefs.external_engines != before_engines {
            let _ = prefs.save_to_file(&cfg_path);
        }
        let theme_tokens = ZedTokens::resolve(
            prefs.workspace_layout.theme_mode,
            prefs.workspace_layout.custom_theme_path.as_deref(),
        );
        let openqc_detected = matches!(
            OpenQcEngine.probe_installation(&prefs.external_engines),
            EngineStatus::Available { .. }
        );
        let mut calc_setup_ui = CalcSetupUiState::default();
        if matches!(
            GaussianEngine.probe_installation(&prefs.external_engines),
            EngineStatus::Available { .. }
        ) {
            calc_setup_ui.engine_idx = 0;
        } else if matches!(
            OrcaEngine.probe_installation(&prefs.external_engines),
            EngineStatus::Available { .. }
        ) {
            calc_setup_ui.engine_idx = 1;
        } else if openqc_detected {
            calc_setup_ui.engine_idx = 2;
        }

        let mut vp1 = ViewportState::new(1);
        vp1.options.background_rgb = if prefs.workspace_layout.sync_viewport_bg_with_theme {
            theme_tokens.viewport_bg_rgb
        } else {
            prefs.display.background_rgb
        };
        vp1.options.style = prefs.display.default_style;
        vp1.options.show_hydrogens = prefs.display.show_hydrogens;
        vp1.options.show_dummy_atoms = prefs.display.show_dummy_atoms;
        vp1.options.show_xy_plane = prefs.display.show_xy_plane;
        vp1.options.depth_fog = prefs.display.depth_cue_fog;
        vp1.camera.perspective = prefs.display.perspective;

        let mut builder_preview_camera = ArcballCamera::default();
        builder_preview_camera.fit_bounds(Vec3::ZERO, 1.8);

        let mut viewports = HashMap::new();
        viewports.insert(1, vp1);

        Self {
            project,
            prefs,
            history: UndoHistory::new(128),
            viewports,
            next_viewport_id: 2,
            primary_viewport_id: 1,
            tool_mode: ToolMode::ViewOrbit,
            templates,
            active_category: FragmentCategory::ElementHybrid,
            active_template_idx: 0,
            active_log: None,
            active_fchk: None,
            active_cube: None,
            selected_mode_index: None,
            animate_mode: false,
            anim_phase: 0.0,
            status_message: "Ready (Ctrl+Shift+P Palette | F1 Tutorials)".to_string(),
            route_draft: "#P B3LYP/6-31G(d) Opt Freq".to_string(),
            ir_fwhm_cm1: 20.0,
            smart_slide: SmartSlideSession {
                move_group: true,
                ..Default::default()
            },
            editor_ui: EditorUiState::default(),
            surface_ui: SurfaceUiState::default(),
            mo_ui: MoEditorUiState::default(),
            spectra_ui: SpectraUiState::default(),
            calc_setup_ui,
            jobs_ui: JobsUiState::default(),
            job_manager: JobManager::new(),
            prefs_ui: PrefsUiState::default(),
            help_ui: HelpUiState::default(),
            graph_3d_ui: Graph3DUiState::default(),
            palette_ui: CommandPaletteState::default(),
            theme_tokens,
            active_right_tab: DockTab::CalcSetup,
            active_bottom_tab: DockTab::ResultsAndSpectra,
            openqc_detected,
            armed_custom_fragment: None,
            periodic_selection: PeriodicSelection::Element(6),
            periodic_coord: CoordinationKind::TetrahedralSp3,
            context_atom: None,
            clipboard: None,
            pending_os_clipboard_text: None,
            log_index: log_index::FileLogIndex::default(),
            show_stereochemistry: false,
            show_builder_preview: true,
            builder_preview_camera,
            builder_preview_tpl_name: String::new(),
            rubberband_start: None,
            rubberband_current: None,
            brush_cursor: None,
            win_log_viewer_open: true,
            win_builder_open: false,
            win_calc_setup_open: false,
            win_preferences_open: false,
            win_about_open: false,
            win_atom_list_open: false,
            win_job_manager_open: false,
            win_help_open: false,
            win_editors_open: false,
            win_surfaces_open: false,
            win_mo_open: false,
            win_spectra_open: false,
            win_graph3d_open: false,
            win_inspector_open: false,
            win_group_table_open: false,
            alt_drag_snapshot: None,
            last_opened_path: None,
            file_viewer_text: String::new(),
            file_viewer_edit_mode: false,
            file_viewer_line_sig: 0,
            file_viewer_line_ranges: Vec::new(),
            log_viewer_mode: LogViewerMode::AutoFollowJob,
            follow_running_job: true,
            following_job_id: None,
            last_auto_followed_job_id: None,
            pending_sibling_repaint: false,
            focus_window_requests: Vec::new(),
            scene_cache: HashMap::new(),
            builder_preview_scene: None,
            inspector_gjf_cache: None,
            export_transparent: false,
            export_width: 2560,
            export_height: 1440,
        }
    }
}

impl WorkbenchState {
    /// Runs automatic discovery for Gaussian, ORCA, OpenQC-RS, `formchk`, and `cubegen`,
    /// updating unconfigured/missing slots and reporting detected tools cleanly.
    pub fn run_engine_auto_detect(&mut self) -> EngineDiscoveryReport {
        let report = auto_detect_engines(&mut self.prefs.external_engines);
        self.openqc_detected = matches!(
            OpenQcEngine.probe_installation(&self.prefs.external_engines),
            EngineStatus::Available { .. }
        );
        let mut found = Vec::new();
        if report.gaussian.is_some() {
            found.push("Gaussian");
        }
        if report.orca.is_some() {
            found.push("ORCA");
        }
        if report.openqc.is_some() {
            found.push("OpenQC-RS");
        }
        if report.formchk.is_some() {
            found.push("formchk");
        }
        if report.cubegen.is_some() {
            found.push("cubegen");
        }
        if found.is_empty() {
            self.status_message =
                "Auto-Detect found no Gaussian, ORCA, or OpenQC-RS binaries on PATH/standard dirs (configure in Prefs -> External Engines)".into();
        } else {
            self.status_message = format!("Detected engines: {}", found.join(", "));
        }
        report
    }

    pub fn active_group(&self) -> Option<&MoleculeGroup> {
        self.project.groups.get(self.project.active_group_index)
    }

    pub fn active_group_mut(&mut self) -> Option<&mut MoleculeGroup> {
        self.project.groups.get_mut(self.project.active_group_index)
    }

    pub fn active_molecule(&self) -> Option<&Molecule> {
        self.active_group().and_then(|g| g.active())
    }

    pub fn active_molecule_mut(&mut self) -> Option<&mut Molecule> {
        self.active_group_mut().and_then(|g| g.active_mut())
    }

    #[must_use]
    pub fn active_fragment(&self) -> Option<FragmentTemplate> {
        self.armed_custom_fragment
            .clone()
            .or_else(|| self.templates.get(self.active_template_idx).cloned())
    }

    pub fn primary_viewport(&self) -> &ViewportState {
        self.viewports
            .get(&self.primary_viewport_id)
            .or_else(|| self.viewports.values().next())
            .expect("at least one viewport must exist")
    }

    pub fn apply_molecule_edit(&mut self, label: &str, next: Molecule) {
        if let Some(group) = self.project.groups.get_mut(self.project.active_group_index) {
            let _ = self
                .history
                .execute(Box::new(ReplaceMoleculeCommand::new(label, next)), group);
            self.status_message = label.to_string();
        }
    }

    pub fn undo_active(&mut self) {
        if let Some(group) = self.project.groups.get_mut(self.project.active_group_index)
            && let Ok(Some(label)) = self.history.undo(group)
        {
            self.status_message = format!("Undid {label}");
        }
    }

    pub fn redo_active(&mut self) {
        if let Some(group) = self.project.groups.get_mut(self.project.active_group_index)
            && let Ok(Some(label)) = self.history.redo(group)
        {
            self.status_message = format!("Redid {label}");
        }
    }

    pub fn new_molecule_group(&mut self) {
        let id = self.next_id();
        let mol = Molecule::new(id, format!("Molecule {id}"));
        self.push_group(MoleculeGroup::new(id, format!("Group {id}"), mol));
        self.status_message = format!("Created Molecule Group G{id}");
    }

    pub fn add_frame_to_active_group(&mut self) {
        if let Some(mol) = self.active_molecule().cloned()
            && let Some(group) = self.active_group_mut()
        {
            let mut cloned = mol;
            cloned.title = format!("Frame {}", group.frames.len() + 1);
            group.frames.push(cloned);
            group.active_frame = group.frames.len() - 1;
            self.status_message = format!("Added Frame {} to group", group.frames.len());
        }
    }

    pub fn open_file_dialog(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(
                "Chemistry Files",
                &[
                    "gjf", "com", "log", "out", "gz", "chk", "fchk", "fch", "cub", "cube", "xyz",
                    "pdb", "cif", "mol2", "ml2", "mol", "sdf", "oqb",
                ],
            )
            .pick_file()
        {
            self.open_path(&path);
        }
    }

    pub fn save_gjf_dialog(&mut self) {
        if let Some(group) = self.active_group().cloned()
            && let Some(path) = rfd::FileDialog::new().set_file_name("job.gjf").save_file()
        {
            self.calc_setup_ui.spec.general.write_connectivity = true;
            let content = self.calc_setup_ui.spec.render_gjf(&group);
            match std::fs::write(&path, content) {
                Ok(()) => self.status_message = format!("Saved {}", path.display()),
                Err(e) => self.status_message = format!("Save failed: {e}"),
            }
        }
    }

    pub fn find_related_files(&self) -> Vec<PathBuf> {
        let Some(curr) = &self.last_opened_path else {
            return Vec::new();
        };
        let Some(parent) = curr.parent() else {
            return Vec::new();
        };
        let Some(stem) = curr.file_stem().and_then(|s| s.to_str()) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if let Ok(entries) = std::fs::read_dir(parent) {
            for ent in entries.flatten() {
                let p = ent.path();
                if p != *curr && p.file_stem().and_then(|s| s.to_str()) == Some(stem) {
                    out.push(p);
                }
            }
        }
        out
    }

    pub fn copy_selection_to_clipboard(&mut self, cut: bool) {
        let Some(mol) = self.active_molecule().cloned() else {
            return;
        };
        let indices: Vec<usize> = if mol.selection.atoms.is_empty() {
            (0..mol.atoms.len()).collect()
        } else {
            mol.selection.atoms.iter().copied().collect()
        };
        if indices.is_empty() {
            return;
        }
        let mut sub = Molecule::new(9999, format!("Clipboard ({})", indices.len()));
        let mut idx_map = HashMap::with_capacity(indices.len());
        for (new_i, &old_i) in indices.iter().enumerate() {
            idx_map.insert(old_i, new_i);
            sub.add_atom(mol.atoms[old_i].clone());
        }
        for b in &mol.bonds {
            if let (Some(&na), Some(&nb)) = (idx_map.get(&b.a), idx_map.get(&b.b)) {
                let _ = sub.add_bond(na, nb, b.order);
            }
        }
        let xyz = structure_io::write_xyz(&sub);
        self.pending_os_clipboard_text = Some(xyz);
        self.clipboard = Some(sub);
        if cut {
            self.delete_selected_atoms();
            self.status_message = format!("Cut {} atom(s) to clipboard", indices.len());
        } else {
            self.status_message = format!("Copied {} atom(s) to clipboard", indices.len());
        }
    }

    pub fn paste_as_new_group(&mut self) {
        let Some(clip) = self.clipboard.clone() else {
            return;
        };
        let id = self.next_id();
        let mut m = clip;
        m.id = id;
        self.push_group(MoleculeGroup::new(id, format!("Pasted G{id}"), m));
        self.status_message = "Pasted clipboard as new Molecule Group".into();
    }

    pub fn paste_replace_active(&mut self) {
        let Some(clip) = self.clipboard.clone() else {
            return;
        };
        self.apply_molecule_edit("Paste Replace Molecule", clip);
        self.fit_all_cameras();
    }

    pub fn paste_append_to_active(&mut self) {
        let Some(clip) = self.clipboard.clone() else {
            return;
        };
        let Some(mut next) = self.active_molecule().cloned() else {
            return;
        };
        let offset = if next.atoms.is_empty() {
            [0.0, 0.0, 0.0]
        } else {
            let c = next.centroid();
            [c[0] + 3.0, c[1], c[2]]
        };
        let c_clip = clip.centroid();
        let base = next.atoms.len();
        for mut a in clip.atoms {
            a.position = [
                a.position[0] - c_clip[0] + offset[0],
                a.position[1] - c_clip[1] + offset[1],
                a.position[2] - c_clip[2] + offset[2],
            ];
            next.add_atom(a);
        }
        for b in &clip.bonds {
            let _ = next.add_bond(base + b.a, base + b.b, b.order);
        }
        next.selection.atoms = (base..next.atoms.len()).collect();
        self.apply_molecule_edit("Paste Append Molecule", next);
    }

    pub fn delete_selected_atoms(&mut self) {
        let Some(mol) = self.active_molecule() else {
            return;
        };
        if mol.selection.atoms.is_empty() {
            return;
        }
        let mut next = mol.clone();
        let selected: std::collections::HashSet<usize> =
            next.selection.atoms.iter().copied().collect();
        let mut keep_map = HashMap::new();
        let mut kept_atoms = Vec::new();
        for (old_i, atom) in next.atoms.into_iter().enumerate() {
            if !selected.contains(&old_i) {
                keep_map.insert(old_i, kept_atoms.len());
                kept_atoms.push(atom);
            }
        }
        next.atoms = kept_atoms;
        next.bonds.retain_mut(|b| {
            if let (Some(&na), Some(&nb)) = (keep_map.get(&b.a), keep_map.get(&b.b)) {
                b.a = na;
                b.b = nb;
                true
            } else {
                false
            }
        });
        next.selection.clear();
        self.apply_molecule_edit(&format!("Delete {} atom(s)", selected.len()), next);
    }

    pub fn capture_custom_fragment(&mut self) {
        let Some(mol) = self.active_molecule() else {
            return;
        };
        let sel: Vec<usize> = mol.selection.atoms.iter().copied().collect();
        let count = self
            .templates
            .iter()
            .filter(|t| t.category == FragmentCategory::Custom)
            .count()
            + 1;
        let name = format!("Custom #{count} ({})", mol.title);
        if let Some(tpl) = FragmentTemplate::from_molecule(name.clone(), mol, &sel) {
            self.templates.push(tpl);
            self.active_category = FragmentCategory::Custom;
            self.active_template_idx = self.templates.len() - 1;
            self.tool_mode = ToolMode::BuildFragment;
            self.status_message = format!("Saved custom fragment '{name}'");
        }
    }

    pub fn rebond_active(&mut self) {
        let tol = self.prefs.rebond_tolerance_angstrom;
        if let Some(mut next) = self.active_molecule().cloned() {
            rebond(&mut next, tol);
            self.apply_molecule_edit("Rebond", next);
        }
    }

    pub fn clean_active(&mut self) {
        if let Some(mut next) = self.active_molecule().cloned() {
            clean_structure(&mut next, 220);
            self.apply_molecule_edit("Clean Geometry", next);
        }
    }

    pub fn add_valence_active(&mut self) {
        if let Some(mut next) = self.active_molecule().cloned() {
            let added = add_valence_hydrogens(&mut next);
            self.apply_molecule_edit(&format!("Add Valence ({added} H)"), next);
        }
    }

    pub fn align_newman_projection(&mut self) {
        let Some(mol) = self.active_molecule() else {
            return;
        };
        let sel: Vec<usize> = mol.selection.atoms.iter().copied().collect();
        if sel.len() < 2 {
            self.status_message = "Select 2 atoms for Newman projection".into();
            return;
        }
        let pa = Vec3::new(
            mol.atoms[sel[0]].position[0] as f32,
            mol.atoms[sel[0]].position[1] as f32,
            mol.atoms[sel[0]].position[2] as f32,
        );
        let pb = Vec3::new(
            mol.atoms[sel[1]].position[0] as f32,
            mol.atoms[sel[1]].position[1] as f32,
            mol.atoms[sel[1]].position[2] as f32,
        );
        let dir = (pb - pa).normalize_or_zero();
        if dir.length_squared() > 1e-6 {
            if let Some(vp) = self.viewports.get_mut(&self.primary_viewport_id) {
                vp.camera.target = (pa + pb) * 0.5;
                vp.camera.orientation = Quat::from_rotation_arc(Vec3::Z, -dir);
                vp.camera.perspective = false;
            }
            self.status_message = format!("Newman projection along {}-{}", sel[0] + 1, sel[1] + 1);
        }
    }

    pub fn sync_cameras_from(&mut self, source_id: usize) {
        let Some(src) = self.viewports.get(&source_id) else {
            return;
        };
        if !src.linked {
            return;
        }
        let cam = src.camera.clone();
        for (id, vp) in &mut self.viewports {
            if *id != source_id && vp.linked {
                vp.camera = cam.clone();
            }
        }
    }

    pub fn ensure_viewer_line_ranges(&mut self) -> usize {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.file_viewer_text.hash(&mut h);
        let sig = h.finish().max(1);
        if self.file_viewer_line_sig != sig {
            self.file_viewer_line_sig = sig;
            self.file_viewer_line_ranges.clear();
            let bytes = self.file_viewer_text.as_bytes();
            let mut start = 0usize;
            for (i, &b) in bytes.iter().enumerate() {
                if b == b'\n' {
                    let end = if i > start && bytes[i - 1] == b'\r' {
                        i - 1
                    } else {
                        i
                    };
                    self.file_viewer_line_ranges.push((start, end));
                    start = i + 1;
                }
            }
            if start < bytes.len() || self.file_viewer_line_ranges.is_empty() {
                let mut end = bytes.len();
                if end > start && bytes[end - 1] == b'\r' {
                    end -= 1;
                }
                self.file_viewer_line_ranges.push((start, end));
            }
        }
        self.file_viewer_line_ranges.len()
    }

    #[must_use]
    pub fn shared_sync_sig(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.project.active_group_index.hash(&mut h);
        self.project.groups.len().hash(&mut h);
        if let Some(grp) = self.active_group() {
            grp.frames.len().hash(&mut h);
            grp.active_frame.hash(&mut h);
        }
        if let Some(mol) = self.active_molecule() {
            molecule_scene_fingerprint(mol).hash(&mut h);
        }
        std::mem::discriminant(&self.tool_mode).hash(&mut h);
        std::mem::discriminant(&self.active_category).hash(&mut h);
        self.active_template_idx.hash(&mut h);
        self.armed_custom_fragment
            .as_ref()
            .map(|f| &f.name)
            .hash(&mut h);
        std::mem::discriminant(&self.periodic_selection).hash(&mut h);
        if let PeriodicSelection::Element(z) = self.periodic_selection {
            z.hash(&mut h);
        }
        std::mem::discriminant(&self.periodic_coord).hash(&mut h);
        self.theme_tokens.name.hash(&mut h);
        self.theme_tokens.dark_mode.hash(&mut h);
        std::mem::discriminant(&self.prefs.workspace_layout.density).hash(&mut h);
        self.prefs.workspace_layout.show_floating_hud.hash(&mut h);
        self.surface_ui.revision.hash(&mut h);
        self.surface_ui.dirty.hash(&mut h);
        self.surface_ui.show_surface.hash(&mut h);
        self.surface_ui.show_contours.hash(&mut h);
        self.selected_mode_index.hash(&mut h);
        self.animate_mode.hash(&mut h);
        self.status_message.hash(&mut h);
        self.file_viewer_text.len().hash(&mut h);
        self.file_viewer_line_sig.hash(&mut h);
        self.last_opened_path.hash(&mut h);
        std::mem::discriminant(&self.log_viewer_mode).hash(&mut h);
        self.follow_running_job.hash(&mut h);
        self.following_job_id.hash(&mut h);
        self.last_auto_followed_job_id.hash(&mut h);
        self.job_manager.jobs.len().hash(&mut h);
        self.job_manager.stream_revision.hash(&mut h);
        self.active_log.is_some().hash(&mut h);
        if let Some(log) = &self.active_log {
            log.optimization_steps.len().hash(&mut h);
            log.normal_modes.len().hash(&mut h);
        }
        self.active_fchk.is_some().hash(&mut h);
        self.mo_ui.selected_mo.hash(&mut h);
        self.surface_ui.cubes.len().hash(&mut h);
        for spec in SEPARATE_WINDOWS {
            (spec.is_open)(self).hash(&mut h);
        }
        h.finish()
    }

    #[allow(clippy::type_complexity)]
    pub fn current_dipole_and_vib(
        &self,
    ) -> (
        Option<[f64; 3]>,
        Option<&[[f64; 3]]>,
        Option<(&[[f64; 3]], f32)>,
    ) {
        let dipole = self
            .active_log
            .as_ref()
            .and_then(|l| l.dipole_debye)
            .or_else(|| self.active_fchk.as_ref().and_then(|f| f.dipole_moment_au));
        let vib_vecs = self.selected_mode_index.and_then(|idx| {
            self.active_log
                .as_ref()
                .and_then(|l| l.normal_modes.get(idx))
                .map(|m| m.displacements.as_slice())
        });
        let disp = if self.animate_mode {
            vib_vecs.map(|v| (v, self.anim_phase.sin() * 0.45))
        } else {
            None
        };
        (dipole, vib_vecs, disp)
    }

    /// Opens a standalone OS window (if not already open) and queues an immediate focus/repaint request.
    pub fn open_and_focus_window(&mut self, spec_id: &'static str) {
        if let Some(spec) = SEPARATE_WINDOWS.iter().find(|s| s.id == spec_id) {
            (spec.set_open)(self, true);
        }
        self.pending_sibling_repaint = true;
        if !self.focus_window_requests.contains(&spec_id) {
            self.focus_window_requests.push(spec_id);
        }
    }

    /// Binds the Log & Output Viewer to a specific job (live stream if running, or full output log if finished)
    /// and focuses the Log & Output Viewer OS window.
    pub fn open_job_log(&mut self, job_id: u64) {
        let job_info = self
            .job_manager
            .jobs
            .iter()
            .find(|j| j.id == job_id)
            .map(|j| (j.status, j.output_path.clone(), j.name.clone()));
        let Some((status, output_path, name)) = job_info else {
            self.status_message = format!("Job #{job_id} not found");
            return;
        };
        self.jobs_ui.selected_job_id = Some(job_id);
        self.following_job_id = Some(job_id);
        self.last_auto_followed_job_id = Some(job_id);
        self.follow_running_job = true;
        self.log_viewer_mode = LogViewerMode::AutoFollowJob;
        if !matches!(status, JobStatus::Running | JobStatus::Queued) && output_path.exists() {
            self.open_path(&output_path);
            self.log_viewer_mode = LogViewerMode::AutoFollowJob;
        } else {
            self.status_message = format!("Following live stream for job #{job_id} ({name})");
        }
        self.open_and_focus_window("os_win_openqb_log_viewer");
    }

    /// Loads an `.fchk` checkpoint into MO Editor + active molecule state without overwriting the
    /// active `.log` text viewer, and optionally opens/focuses MO Editor.
    pub fn load_fchk_result(&mut self, fchk_path: &Path, open_mo: bool) {
        let file_name = fchk_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Checkpoint")
            .to_string();
        match parse_fchk_file(fchk_path) {
            Ok(fchk) => {
                let mut mol = fchk.to_molecule(self.next_id());
                if mol.title.trim().is_empty() || mol.title == "Methane (Starter)" {
                    mol.title = file_name.clone();
                }
                let stem = fchk_path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                let active_stem_matches = self.active_group().is_some_and(|g| {
                    let g_stem = std::path::Path::new(&g.name)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or(g.name.as_str());
                    g_stem == stem
                });

                self.mo_ui.load_from_fchk(&fchk);
                self.spectra_ui.custom_masses.clear();
                self.spectra_ui.isotopologue_modes.clear();
                let charges = fchk.mulliken_charges.clone();
                self.active_fchk = Some(fchk);

                if active_stem_matches {
                    if let Some(active_mol) = self.active_molecule_mut() {
                        for (i, &q) in charges.iter().enumerate() {
                            if let Some(atom) = active_mol.atoms.get_mut(i) {
                                atom.partial_charges.insert(ChargeModel::Mulliken, q);
                            }
                        }
                    }
                } else {
                    let group = MoleculeGroup::new(self.next_id(), file_name.clone(), mol);
                    self.push_group(group);
                }
                self.pending_sibling_repaint = true;
                self.status_message = format!("Loaded formatted checkpoint: {file_name}");
                if open_mo {
                    self.open_and_focus_window("os_win_openqb_mo");
                }
            }
            Err(e) => self.status_message = format!("Error loading .fchk: {e}"),
        }
    }

    /// Generates an instant 3D HOMO/Density cube for a completed job and opens Surfaces & Contours.
    pub fn generate_and_open_job_cube(&mut self, job_id: u64) {
        let info = self
            .job_manager
            .jobs
            .iter()
            .find(|j| j.id == job_id)
            .map(|j| {
                (
                    j.name.clone(),
                    j.fchk_path.clone(),
                    j.checkpoint_path.clone(),
                )
            });
        let Some((name, fchk_opt, chk_opt)) = info else {
            self.status_message = format!("Job #{job_id} not found");
            return;
        };

        if let Some(fp) = fchk_opt.filter(|p| p.exists()) {
            match parse_fchk_file(&fp) {
                Ok(fchk) => {
                    match generate_cube_from_fchk(
                        &fchk,
                        NativeCubeKind::Homo,
                        NativeCubeQuality::Medium,
                    ) {
                        Ok(grid) => {
                            self.mo_ui.load_from_fchk(&fchk);
                            self.active_fchk = Some(fchk);
                            self.surface_ui.push_cube(grid.clone());
                            self.active_cube = Some(grid);
                            self.jobs_ui.cubegen_fchk_path = fp.to_string_lossy().into_owned();
                            self.status_message =
                                format!("Generated HOMO surface cube for job #{job_id} ({name})");
                            self.open_and_focus_window("os_win_openqb_surfaces");
                        }
                        Err(e) => {
                            self.status_message =
                                format!("Cube generation failed for job #{job_id}: {e}");
                        }
                    }
                }
                Err(e) => {
                    self.status_message = format!("Failed to read .fchk for cube: {e}");
                }
            }
            return;
        }

        if let Some(cp) =
            chk_opt.filter(|p| p.exists() && p.extension().and_then(|e| e.to_str()) == Some("ochk"))
        {
            self.jobs_ui.openqc_ochk_path = cp.to_string_lossy().into_owned();
            let cube_path = cp.with_extension("cub");
            match run_openqc_cube(
                &self.prefs.external_engines,
                &CubegenKind::MoHomo,
                &cp,
                &cube_path,
                CubegenQuality::Medium,
            ) {
                Ok(()) => {
                    if let Ok(grid) = VolumetricGrid::from_file(&cube_path) {
                        self.surface_ui.push_cube(grid.clone());
                        self.active_cube = Some(grid);
                    }
                    self.status_message =
                        format!("Generated & loaded OpenQC HOMO cube for job #{job_id}");
                    self.open_and_focus_window("os_win_openqb_surfaces");
                }
                Err(e) => {
                    self.status_message = format!("OpenQC cube error: {e}");
                }
            }
            return;
        }

        self.status_message =
            format!("No .fchk or .ochk checkpoint file found on disk for job #{job_id}");
    }

    pub fn open_path(&mut self, path: &Path) {
        self.last_opened_path = Some(path.to_path_buf());
        self.pending_sibling_repaint = true;
        let path_str = path.to_string_lossy().into_owned();
        self.prefs.recent_files.retain(|p| p != &path_str);
        self.prefs.recent_files.insert(0, path_str);
        self.prefs.recent_files.truncate(12);

        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(ext.as_str(), "fchk" | "fch" | "chk")
            && path.metadata().is_ok_and(|m| m.len() < 8_000_000)
            && let Ok(txt) = std::fs::read_to_string(path)
        {
            self.file_viewer_text = txt;
        }
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Molecule")
            .to_string();

        if file_name.to_ascii_lowercase().ends_with(".log.gz") || ext == "log" || ext == "out" {
            match parse_log_file(path) {
                Ok(log) => {
                    let mut group = log.group.clone();
                    if !log.optimization_steps.is_empty()
                        && !log.route.as_deref().is_some_and(|r| {
                            let low = r.to_ascii_lowercase();
                            low.contains("irc") || low.contains("scan")
                        })
                        && let Some(src_mol) = self.active_molecule()
                    {
                        for frame in &mut group.frames {
                            if frame.atoms.len() == src_mol.atoms.len()
                                && frame
                                    .atoms
                                    .iter()
                                    .zip(&src_mol.atoms)
                                    .all(|(a, b)| a.element() == b.element())
                            {
                                frame.bonds = src_mol.bonds.clone();
                            }
                        }
                    }
                    if let Some(r) = &log.route {
                        self.route_draft = r.clone();
                    }
                    self.selected_mode_index = (!log.normal_modes.is_empty()).then_some(0);
                    self.animate_mode = false;
                    self.active_log = Some(log);
                    self.push_group(group);
                    self.status_message = format!("Loaded Gaussian log: {file_name}");
                }
                Err(e) => {
                    error!("Failed to load log: {e}");
                    self.status_message = format!("Error loading log: {e}");
                }
            }
            return;
        }

        match ext.as_str() {
            "esp" => match parse_esp_file(path) {
                Ok(esp) => {
                    let pts_len = esp.grid_points.len();
                    let group = MoleculeGroup::new(self.next_id(), file_name.clone(), esp.molecule);
                    self.push_group(group);
                    self.status_message = format!(
                        "Loaded Gaussian ESP ({pts_len} grid points, ESP charges): {file_name}"
                    );
                }
                Err(e) => self.status_message = format!("Error loading .esp: {e}"),
            },
            "gjf" | "com" => match load_gjf_file(path) {
                Ok(job) => {
                    self.route_draft = job.route;
                    self.push_group(job.group);
                    self.status_message = format!("Loaded Gaussian input: {file_name}");
                }
                Err(e) => self.status_message = format!("Error loading .gjf: {e}"),
            },
            "chk" => {
                let fchk_out = path.with_extension("fchk");
                match run_formchk(&self.prefs.external_engines, path, &fchk_out) {
                    Ok(()) => self.open_path(&fchk_out),
                    Err(e) => {
                        self.status_message = format!("Binary .chk requires external formchk: {e}")
                    }
                }
            }
            "fchk" | "fch" => self.load_fchk_result(path, true),
            "cub" | "cube" => match VolumetricGrid::from_file(path) {
                Ok(grid) => {
                    let mol = grid.to_molecule(self.next_id());
                    let group = MoleculeGroup::new(self.next_id(), file_name.clone(), mol);
                    self.surface_ui.push_cube(grid.clone());
                    self.active_cube = Some(grid);
                    self.push_group(group);
                    self.status_message = format!("Loaded Gaussian cube: {file_name}");
                }
                Err(e) => self.status_message = format!("Error loading .cube: {e}"),
            },
            "oqb" => match WorkbenchProject::load_from_file(path) {
                Ok(proj) => {
                    self.project = proj;
                    self.fit_all_cameras();
                    self.status_message = format!("Loaded project: {file_name}");
                }
                Err(e) => self.status_message = format!("Error loading project: {e}"),
            },
            _ => match load_structure_file(path) {
                Ok(group) => {
                    self.push_group(group);
                    self.status_message = format!("Loaded structure: {file_name}");
                }
                Err(e) => self.status_message = format!("Error loading structure: {e}"),
            },
        }
    }

    fn next_id(&self) -> u64 {
        (self.project.groups.len() as u64) + 1
    }

    pub fn push_group(&mut self, group: MoleculeGroup) {
        self.project.groups.push(group);
        let new_idx = self.project.groups.len() - 1;
        self.project.active_group_index = new_idx;
        if let Some(vp) = self.viewports.get_mut(&self.primary_viewport_id) {
            vp.group_index = new_idx;
        }
        self.fit_all_cameras();
    }

    pub fn fit_all_cameras(&mut self) {
        let groups_len = self.project.groups.len();
        if groups_len == 0 {
            return;
        }
        for vp in self.viewports.values_mut() {
            let gi = vp.group_index.min(groups_len - 1);
            if let Some(mol) = self.project.groups.get(gi).and_then(|g| g.active()) {
                let scene =
                    RenderScene::from_options(mol, &DisplayOptions::default(), None, None, None);
                vp.camera.fit_bounds(scene.center, scene.radius);
            }
        }
    }

    pub fn refresh_theme_tokens(&mut self) {
        self.theme_tokens = ZedTokens::resolve(
            self.prefs.workspace_layout.theme_mode,
            self.prefs.workspace_layout.custom_theme_path.as_deref(),
        );
        if self.prefs.workspace_layout.sync_viewport_bg_with_theme {
            self.prefs.display.background_rgb = self.theme_tokens.viewport_bg_rgb;
            for vp in self.viewports.values_mut() {
                vp.options.background_rgb = self.theme_tokens.viewport_bg_rgb;
            }
        }
    }

    pub fn toggle_theme(&mut self) {
        self.prefs.workspace_layout.theme_mode =
            self.prefs.workspace_layout.theme_mode.next_builtin();
        self.refresh_theme_tokens();
        self.pending_sibling_repaint = true;
        self.status_message = format!("Switched theme to {}", self.theme_tokens.name);
    }
}

pub struct WorkbenchApp {
    pub shared_state: Arc<Mutex<WorkbenchState>>,
    pub dock_state: DockState<DockTab>,
    pub win_ever_opened: [bool; SEPARATE_WINDOWS.len()],
}

pub struct WorkbenchFrameCtx<'a> {
    pub state: &'a mut WorkbenchState,
    pub dock_state: &'a mut DockState<DockTab>,
}

impl WorkbenchApp {
    pub fn new(cc: &eframe::CreationContext<'_>, initial_path: Option<&Path>) -> Self {
        if let Some(wgpu_state) = &cc.wgpu_render_state {
            let resources =
                MoleculeRendererResources::new(&wgpu_state.device, wgpu_state.target_format);
            wgpu_state
                .renderer
                .write()
                .callback_resources
                .insert(resources);
        }

        let mut dock_state = DockState::new(vec![DockTab::Viewport3D(1)]);

        let mut state = WorkbenchState::default();
        if state.prefs.workspace_layout.unified_single_window {
            state.win_log_viewer_open = false;
            let _ = dock_state.main_surface_mut().split_right(
                egui_dock::NodeIndex::root(),
                0.65,
                vec![DockTab::ViewFile],
            );
        }
        if let Some(path) = initial_path {
            state.open_path(path);
        } else {
            state.fit_all_cameras();
        }
        info!("OpenQB Zed-styled multi-window workbench initialized");

        Self {
            shared_state: Arc::new(Mutex::new(state)),
            dock_state,
            win_ever_opened: [false; SEPARATE_WINDOWS.len()],
        }
    }
}

impl WorkbenchFrameCtx<'_> {
    pub fn spawn_new_viewport(&mut self) {
        let id = self.state.next_viewport_id;
        self.state.next_viewport_id += 1;
        let mut vp = self.state.primary_viewport().clone();
        vp.id = id;
        vp.group_index = self.state.project.active_group_index;
        self.state.viewports.insert(id, vp);
        self.dock_state
            .push_to_focused_leaf(DockTab::Viewport3D(id));
        self.state.primary_viewport_id = id;
        self.state.status_message = format!("Opened View {id}");
    }

    /// Opens a Molecule Group (`G1..Gn`) immediately in a new `Viewport3D` tab next to the active tab
    /// in the focused dock leaf.
    pub fn open_group_in_new_tab(&mut self, group_idx: usize) {
        if group_idx >= self.state.project.groups.len() {
            return;
        }
        self.state.project.active_group_index = group_idx;

        let id = self.state.next_viewport_id;
        self.state.next_viewport_id += 1;
        let mut vp = self.state.primary_viewport().clone();
        vp.id = id;
        vp.group_index = group_idx;
        if let Some(mol) = self
            .state
            .project
            .groups
            .get(group_idx)
            .and_then(|g| g.active())
        {
            let scene = RenderScene::from_options(mol, &vp.options, None, None, None);
            vp.camera.fit_bounds(scene.center, scene.radius);
        }
        let g_name = self.state.project.groups[group_idx].name.clone();
        self.state.viewports.insert(id, vp);
        self.dock_state
            .push_to_focused_leaf(DockTab::Viewport3D(id));
        self.state.primary_viewport_id = id;
        self.state.pending_sibling_repaint = true;
        self.state.status_message = format!("Opened G{}: {g_name} in new tab V{id}", group_idx + 1);
    }

    pub fn cycle_viewport(&mut self, forward: bool) {
        let mut ids: Vec<usize> = self.state.viewports.keys().copied().collect();
        ids.sort_unstable();
        if ids.is_empty() {
            return;
        }
        let pos = ids
            .iter()
            .position(|&id| id == self.state.primary_viewport_id)
            .unwrap_or(0);
        let next_pos = if forward {
            (pos + 1) % ids.len()
        } else {
            (pos + ids.len() - 1) % ids.len()
        };
        let target_id = ids[next_pos];
        self.state.primary_viewport_id = target_id;
        self.focus_or_open_tab(DockTab::Viewport3D(target_id));
        self.state.status_message = format!("Focused View {target_id}");
    }

    pub fn close_extra_viewports(&mut self) {
        let keep = self.state.primary_viewport_id;
        let to_remove: Vec<usize> = self
            .state
            .viewports
            .keys()
            .copied()
            .filter(|&id| id != keep)
            .collect();
        for id in to_remove {
            self.state.viewports.remove(&id);
            if let Some(loc) = self.dock_state.find_tab(&DockTab::Viewport3D(id)) {
                self.dock_state.remove_tab(loc);
            }
        }
        self.state.status_message = "Closed extra 3D viewports".into();
    }

    pub fn close_active_viewport(&mut self) {
        if self.state.viewports.len() <= 1 {
            self.state.status_message = "Cannot close the last primary viewport".into();
            return;
        }
        let closing = self.state.primary_viewport_id;
        self.state.viewports.remove(&closing);
        if let Some(loc) = self.dock_state.find_tab(&DockTab::Viewport3D(closing)) {
            self.dock_state.remove_tab(loc);
        }
        if let Some(&first_id) = self.state.viewports.keys().min() {
            self.state.primary_viewport_id = first_id;
            self.focus_or_open_tab(DockTab::Viewport3D(first_id));
        }
        self.state.status_message = format!("Closed View {closing}");
    }

    pub fn tile_viewports(&mut self) {
        let mut ids: Vec<usize> = self.state.viewports.keys().copied().collect();
        ids.sort_unstable();
        if ids.len() < 2 {
            self.spawn_new_viewport();
            ids = self.state.viewports.keys().copied().collect();
            ids.sort_unstable();
        }
        if let Some(&second) = ids.get(1)
            && let Some(loc) = self.dock_state.find_tab(&DockTab::Viewport3D(second))
        {
            self.dock_state.remove_tab(loc);
            if let Some(first_loc) = self.dock_state.find_tab(&DockTab::Viewport3D(ids[0])) {
                let _ = self.dock_state.main_surface_mut().split_right(
                    first_loc.node_path().node,
                    0.5,
                    vec![DockTab::Viewport3D(second)],
                );
            }
        }
        self.state.status_message = "Tiled active 3D viewports".into();
    }

    pub fn focus_or_open_tab(&mut self, tab: DockTab) {
        if self.state.prefs.workspace_layout.unified_single_window
            || matches!(tab, DockTab::Viewport3D(_))
        {
            if let Some(loc) = self.dock_state.find_tab(&tab) {
                self.dock_state
                    .set_focused_node_and_surface(loc.node_path());
                if let Ok(leaf) = self.dock_state.leaf_mut(loc.node_path()) {
                    let _ = leaf.set_active_tab(loc.tab);
                }
            } else {
                self.dock_state.push_to_focused_leaf(tab);
            }
            return;
        }
        match tab {
            DockTab::Viewport3D(_) => {}
            DockTab::ViewFile => self.state.win_log_viewer_open = true,
            DockTab::BuilderPalette => self.state.win_builder_open = true,
            DockTab::CalcSetup => self.state.win_calc_setup_open = true,
            DockTab::Preferences => self.state.win_preferences_open = true,
            DockTab::AtomListEditor => self.state.win_atom_list_open = true,
            DockTab::CurrentJobs => self.state.win_job_manager_open = true,
            DockTab::HelpTutorial => self.state.win_help_open = true,
            DockTab::StructureEditors => self.state.win_editors_open = true,
            DockTab::SurfacesAndContours => self.state.win_surfaces_open = true,
            DockTab::MoEditor => self.state.win_mo_open = true,
            DockTab::ResultsAndSpectra => self.state.win_spectra_open = true,
            DockTab::Graph3D => self.state.win_graph3d_open = true,
            DockTab::InspectorAndGjf => self.state.win_inspector_open = true,
            DockTab::MoleculeGroupTable => self.state.win_group_table_open = true,
        }
    }

    fn render_active_export_rgba(&mut self, frame: &eframe::Frame) -> Option<Vec<u8>> {
        let mol = self.state.active_molecule()?.clone();
        let Some(wgpu_state) = frame.wgpu_render_state() else {
            self.state.status_message = "Image export requires wgpu backend".into();
            return None;
        };
        let vp = self.state.primary_viewport().clone();
        let (dipole, vib_vecs, disp) = self.state.current_dipole_and_vib();
        let mut scene = RenderScene::from_options(&mol, &vp.options, dipole, disp, vib_vecs);
        self.state.surface_ui.sync_and_apply_to_scene(&mut scene);
        match render_scene_rgba_with_device(
            &wgpu_state.device,
            &wgpu_state.queue,
            &scene,
            &vp.camera,
            &vp.options,
            self.state.export_width,
            self.state.export_height,
            self.state.export_transparent,
        ) {
            Ok(rgba) => Some(rgba),
            Err(e) => {
                self.state.status_message = format!("Image export failed: {e}");
                None
            }
        }
    }

    pub fn export_png_with_frame(&mut self, frame: &eframe::Frame) {
        let Some(path) = rfd::FileDialog::new()
            .set_file_name("molecule_render.png")
            .save_file()
        else {
            return;
        };
        let Some(rgba) = self.render_active_export_rgba(frame) else {
            return;
        };
        match save_rgba_png(
            &path,
            self.state.export_width,
            self.state.export_height,
            &rgba,
        ) {
            Ok(()) => {
                self.state.status_message = format!(
                    "Exported {}x{} PNG to {}",
                    self.state.export_width,
                    self.state.export_height,
                    path.display()
                );
            }
            Err(e) => self.state.status_message = format!("PNG export failed: {e}"),
        }
    }

    pub fn export_tiff_with_frame(&mut self, frame: &eframe::Frame) {
        let Some(path) = rfd::FileDialog::new()
            .set_file_name("molecule_render.tiff")
            .add_filter("TIFF Image", &["tiff", "tif"])
            .save_file()
        else {
            return;
        };
        let Some(rgba) = self.render_active_export_rgba(frame) else {
            return;
        };
        match save_rgba_tiff(
            &path,
            self.state.export_width,
            self.state.export_height,
            &rgba,
        ) {
            Ok(()) => {
                self.state.status_message = format!(
                    "Exported {}x{} TIFF to {}",
                    self.state.export_width,
                    self.state.export_height,
                    path.display()
                );
            }
            Err(e) => self.state.status_message = format!("TIFF export failed: {e}"),
        }
    }

    /// Exports multi-frame trajectory or active normal-mode harmonic vibration as an
    /// animated GIF89a, numbered PNG sequence, or `.mp4` (via external `ffmpeg`).
    pub fn export_animation_with_frame(
        &mut self,
        frame: &eframe::Frame,
        fmt: AnimationExportFormat,
    ) {
        let Some(group) = self.state.active_group().cloned() else {
            self.state.status_message = "No active molecule to animate".into();
            return;
        };
        let Some(wgpu_state) = frame.wgpu_render_state() else {
            self.state.status_message = "Animation export requires wgpu backend".into();
            return;
        };

        let vp = self.state.primary_viewport().clone();
        let (dipole, vib_vecs_ref, _) = self.state.current_dipole_and_vib();
        let vib_vecs: Option<Vec<[f64; 3]>> = vib_vecs_ref.map(|s| s.to_vec());
        let mut scenes: Vec<RenderScene> = Vec::new();
        if let Some(ref disps) = vib_vecs {
            let Some(mol) = group.active() else {
                return;
            };
            let steps = 16usize;
            for k in 0..steps {
                let phase = (k as f32 / steps as f32) * std::f32::consts::TAU;
                let amp = phase.sin() * 0.45;
                let mut sc = RenderScene::from_options(
                    mol,
                    &vp.options,
                    dipole,
                    Some((disps.as_slice(), amp)),
                    Some(disps.as_slice()),
                );
                self.state.surface_ui.sync_and_apply_to_scene(&mut sc);
                scenes.push(sc);
            }
        } else {
            for frame_mol in &group.frames {
                let mut sc = RenderScene::from_options(frame_mol, &vp.options, dipole, None, None);
                self.state.surface_ui.sync_and_apply_to_scene(&mut sc);
                scenes.push(sc);
            }
        }

        if scenes.is_empty() {
            return;
        }
        // Cap GIF/MP4 resolution cleanly for responsive encoding (max 1280x720)
        let w = self.state.export_width.min(1280);
        let h = self.state.export_height.min(720);

        match fmt {
            AnimationExportFormat::AnimatedGif => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name("molecule_animation.gif")
                    .add_filter("Animated GIF", &["gif"])
                    .save_file()
                {
                    match export_animation_gif_with_device(
                        &wgpu_state.device,
                        &wgpu_state.queue,
                        &scenes,
                        &vp.camera,
                        &vp.options,
                        w,
                        h,
                        12,
                        &path,
                    ) {
                        Ok(()) => {
                            self.state.status_message = format!(
                                "Exported {}-frame Animated GIF ({w}x{h}) to {}",
                                scenes.len(),
                                path.display()
                            );
                        }
                        Err(e) => self.state.status_message = format!("GIF export failed: {e}"),
                    }
                }
            }
            AnimationExportFormat::PngSequence => {
                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                    match export_png_sequence_with_device(
                        &wgpu_state.device,
                        &wgpu_state.queue,
                        &scenes,
                        &vp.camera,
                        &vp.options,
                        w,
                        h,
                        self.state.export_transparent,
                        &dir,
                        "frame",
                    ) {
                        Ok(n) => {
                            self.state.status_message =
                                format!("Exported {n} PNG frames to {}", dir.display());
                        }
                        Err(e) => {
                            self.state.status_message = format!("PNG sequence export failed: {e}")
                        }
                    }
                }
            }
            AnimationExportFormat::Mp4Ffmpeg => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name("molecule_animation.mp4")
                    .add_filter("MP4 Video", &["mp4"])
                    .save_file()
                {
                    match export_mp4_with_ffmpeg(
                        &wgpu_state.device,
                        &wgpu_state.queue,
                        &scenes,
                        &vp.camera,
                        &vp.options,
                        w,
                        h,
                        15,
                        &path,
                    ) {
                        Ok(()) => {
                            self.state.status_message = format!(
                                "Exported {}-frame MP4 video to {}",
                                scenes.len(),
                                path.display()
                            );
                        }
                        Err(e) => {
                            self.state.status_message =
                                format!("MP4 export (requires ffmpeg on PATH) failed: {e}")
                        }
                    }
                }
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let wants_kb = ctx.egui_wants_keyboard_input();
        ctx.input(|i| {
            let ctrl = i.modifiers.ctrl || i.modifiers.command;
            if ctrl && i.modifiers.shift && i.key_pressed(egui::Key::P) {
                if self.state.palette_ui.open && self.state.palette_ui.mode == PaletteMode::Commands
                {
                    self.state.palette_ui.close();
                } else {
                    self.state.palette_ui.open_mode(PaletteMode::Commands);
                }
                return;
            }
            if ctrl && !i.modifiers.shift && i.key_pressed(egui::Key::P) {
                if self.state.palette_ui.open
                    && self.state.palette_ui.mode == PaletteMode::QuickSwitch
                {
                    self.state.palette_ui.close();
                } else {
                    self.state.palette_ui.open_mode(PaletteMode::QuickSwitch);
                }
                return;
            }
            if i.key_pressed(egui::Key::F1) {
                self.state.win_help_open = true;
            }
            if wants_kb || self.state.palette_ui.open {
                return;
            }
            let km = self.state.prefs.keymap.clone();
            if matches_hotkey(i, &km.run_calc) {
                calc_setup_ui::quick_launch_active_setup(self.state);
            } else if ctrl && i.modifiers.alt && i.key_pressed(egui::Key::B) {
                self.state.win_inspector_open = !self.state.win_inspector_open;
            } else if matches_hotkey(i, &km.builder) {
                self.state.win_builder_open = !self.state.win_builder_open;
            } else if matches_hotkey(i, &km.spectra) {
                self.state.win_spectra_open = !self.state.win_spectra_open;
            } else if matches_hotkey(i, &km.atom_list) {
                self.state.win_atom_list_open = !self.state.win_atom_list_open;
            } else if i.modifiers.alt && i.key_pressed(egui::Key::T) {
                self.state.toggle_theme();
            } else if ctrl && i.key_pressed(egui::Key::O) {
                self.state.open_file_dialog();
            } else if ctrl && i.key_pressed(egui::Key::S) {
                self.state.save_gjf_dialog();
            } else if ctrl && i.key_pressed(egui::Key::N) {
                self.state.new_molecule_group();
            } else if ctrl && i.key_pressed(egui::Key::Z) {
                self.state.undo_active();
            } else if ctrl && i.key_pressed(egui::Key::Y) {
                self.state.redo_active();
            } else if i.events.iter().any(|e| matches!(e, egui::Event::Cut))
                || (ctrl && i.key_pressed(egui::Key::X))
            {
                self.state.copy_selection_to_clipboard(true);
            } else if i.events.iter().any(|e| matches!(e, egui::Event::Copy))
                || (ctrl && i.key_pressed(egui::Key::C))
            {
                self.state.copy_selection_to_clipboard(false);
            } else if let Some(text) = i.events.iter().find_map(|e| match e {
                egui::Event::Paste(t) => Some(t.clone()),
                _ => None,
            }) {
                if let Ok(grp) = structure_io::parse_xyz(&text, "Pasted Structure")
                    && let Some(mol) = grp.frames.into_iter().next()
                {
                    self.state.clipboard = Some(mol);
                }
                if i.modifiers.shift {
                    self.state.paste_append_to_active();
                } else {
                    self.state.paste_as_new_group();
                }
            } else if ctrl && i.modifiers.shift && i.key_pressed(egui::Key::V) {
                self.state.paste_append_to_active();
            } else if ctrl && i.key_pressed(egui::Key::V) {
                self.state.paste_as_new_group();
            } else if i.key_pressed(egui::Key::Delete) {
                self.state.delete_selected_atoms();
            } else if matches_hotkey(i, &km.calc_setup) {
                self.state.win_calc_setup_open = !self.state.win_calc_setup_open;
            } else if matches_hotkey(i, &km.log_viewer) {
                self.state.win_log_viewer_open = !self.state.win_log_viewer_open;
            } else if matches_hotkey(i, &km.job_manager) {
                self.state.win_job_manager_open = !self.state.win_job_manager_open;
            } else if matches_hotkey(i, &km.preferences) {
                self.state.win_preferences_open = !self.state.win_preferences_open;
            } else if ctrl && i.key_pressed(egui::Key::I) {
                self.export_png_with_frame(frame);
            }
        });
        if let Some(txt) = self.state.pending_os_clipboard_text.take() {
            ctx.copy_text(txt);
        }
    }

    fn execute_palette_action(&mut self, action: PaletteAction, frame: &eframe::Frame) {
        match action {
            PaletteAction::OpenPanel(tab) => self.focus_or_open_tab(tab),
            PaletteAction::SwitchGroup(idx) => {
                if idx < self.state.project.groups.len() {
                    self.state.project.active_group_index = idx;
                    self.state.fit_all_cameras();
                }
            }
            PaletteAction::SwitchFrame(f_idx) => {
                if let Some(grp) = self.state.active_group_mut()
                    && f_idx < grp.frames.len()
                {
                    grp.active_frame = f_idx;
                }
            }
            PaletteAction::OpenPath(path) => self.state.open_path(&path),
            PaletteAction::SetToolMode(m) => self.state.tool_mode = m,
            PaletteAction::SetDisplayStyle(s) => {
                let pid = self.state.primary_viewport_id;
                if let Some(vp) = self.state.viewports.get_mut(&pid) {
                    vp.options.style = s;
                }
            }
            PaletteAction::SetColorScheme(c) => {
                let pid = self.state.primary_viewport_id;
                if let Some(vp) = self.state.viewports.get_mut(&pid) {
                    vp.options.color_scheme = c;
                }
            }
            PaletteAction::ArmTemplate(idx) => {
                if let Some(tpl) = self.state.templates.get(idx).cloned() {
                    self.state.active_category = tpl.category;
                    self.state.armed_custom_fragment = None;
                    self.state.active_template_idx = idx;
                    self.state.tool_mode = ToolMode::BuildFragment;
                    self.state.win_builder_open = true;
                    self.state.status_message = format!("Armed '{}'", tpl.name);
                }
            }
            PaletteAction::SelectElement(sel) => {
                let coord = periodic_table_ui::default_coord_for(sel);
                let tpl = periodic_table_ui::build_element_geometry_template(sel, coord);
                self.state.active_category = FragmentCategory::ElementHybrid;
                self.state.periodic_selection = sel;
                self.state.periodic_coord = coord;
                self.state.armed_custom_fragment = Some(tpl.clone());
                self.state.tool_mode = ToolMode::BuildFragment;
                self.state.win_builder_open = true;
                self.state.status_message = format!("Armed '{}'", tpl.name);
            }
            PaletteAction::ApplyCalcScheme(idx) => {
                if let Some(sc) = self.state.prefs.schemes.get(idx).cloned() {
                    let mut parsed = gaussian_io::GaussianJobSpec::from_route_hint(&sc.route);
                    parsed.link0.mem = Some(sc.mem_spec);
                    parsed.link0.nprocshared = Some(sc.nproc);
                    self.state.calc_setup_ui.spec = parsed;
                    self.focus_or_open_tab(DockTab::CalcSetup);
                    self.state.status_message = format!("Selected scheme: {}", sc.name);
                }
            }
            PaletteAction::ToggleTheme => self.state.toggle_theme(),
            PaletteAction::ToggleLeftDock => {
                self.state.win_builder_open = !self.state.win_builder_open;
            }
            PaletteAction::ToggleRightDock => {
                self.state.win_inspector_open = !self.state.win_inspector_open;
            }
            PaletteAction::ToggleBottomDock => {
                self.state.win_spectra_open = !self.state.win_spectra_open;
            }
            PaletteAction::ToggleFloatingHud => {
                self.state.prefs.workspace_layout.show_floating_hud =
                    !self.state.prefs.workspace_layout.show_floating_hud;
            }
            PaletteAction::NewGroup => self.state.new_molecule_group(),
            PaletteAction::OpenFile => self.state.open_file_dialog(),
            PaletteAction::SaveGjf => self.state.save_gjf_dialog(),
            PaletteAction::ExportPng => self.export_png_with_frame(frame),
            PaletteAction::Undo => self.state.undo_active(),
            PaletteAction::Redo => self.state.redo_active(),
            PaletteAction::FitCameras => self.state.fit_all_cameras(),
            PaletteAction::SpawnView => self.spawn_new_viewport(),
            PaletteAction::TileViews => self.tile_viewports(),
            PaletteAction::CloseExtraViews => self.close_extra_viewports(),
            PaletteAction::AddValenceH => self.state.add_valence_active(),
            PaletteAction::CleanGeometry => self.state.clean_active(),
            PaletteAction::Rebond => self.state.rebond_active(),
            PaletteAction::Symmetrize => {
                if let Some(mut next) = self.state.active_molecule().cloned() {
                    let pg = symmetrize_molecule(&mut next, SymmetryTolerance::Loose);
                    self.state
                        .apply_molecule_edit(&format!("Symmetrize ({})", pg.symbol), next);
                }
            }
            PaletteAction::Reorient => {
                if let Some(mut next) = self.state.active_molecule().cloned() {
                    reorient_principal_axes(&mut next);
                    self.state
                        .apply_molecule_edit("Reorient Principal Axes", next);
                }
            }
            PaletteAction::InvertAtoms => {
                if let Some(mut next) = self.state.active_molecule().cloned() {
                    let sel: Vec<usize> = next.selection.atoms.iter().copied().collect();
                    invert_atoms(&mut next, &sel);
                    self.state.apply_molecule_edit("Invert Coordinates", next);
                }
            }
            PaletteAction::NewmanProjection => self.state.align_newman_projection(),
            PaletteAction::QuickLaunchJob => {
                calc_setup_ui::quick_launch_active_setup(self.state);
            }
            PaletteAction::OpenSpectraSubTab(sub) => {
                self.state.spectra_ui.subtab = sub;
                self.focus_or_open_tab(DockTab::ResultsAndSpectra);
            }
        }
    }
    fn draw_main_ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let stream_changed = self.state.job_manager.poll_updates_changed();
        let completed_ids = self.state.job_manager.take_completed_jobs();
        if !completed_ids.is_empty() && self.state.jobs_ui.auto_load_completed {
            let mut k8s_pulls = Vec::new();
            let mut local_loads: Vec<(u64, Option<PathBuf>, Option<PathBuf>)> = Vec::new();
            for id in completed_ids {
                if let Some(job) = self.state.job_manager.jobs.iter().find(|j| j.id == id) {
                    if job.backend.starts_with("k8s:") {
                        k8s_pulls.push(id);
                    } else {
                        let out_opt = job.output_path.exists().then(|| job.output_path.clone());
                        let fchk_opt = job.fchk_path.clone().filter(|p| p.exists());
                        local_loads.push((id, out_opt, fchk_opt));
                    }
                }
            }
            let cli = self.state.jobs_ui.cluster_cfg.to_cli_config();
            for id in k8s_pulls {
                if let Err(e) = self
                    .state
                    .job_manager
                    .pull_kubernetes_artifacts(id, cli.clone())
                {
                    self.state.status_message =
                        format!("Cluster artifact auto-pull error (#{id}): {e}");
                }
            }
            for (id, out_opt, fchk_opt) in local_loads {
                if let Some(out_path) = out_opt {
                    self.state.open_path(&out_path);
                    self.state.following_job_id = Some(id);
                    self.state.log_viewer_mode = LogViewerMode::AutoFollowJob;
                }
                if let Some(fp) = fchk_opt {
                    self.state.load_fchk_result(&fp, false);
                }
            }
        }
        for ev in self.state.job_manager.take_pull_events() {
            if let Some(err) = ev.error {
                self.state.status_message =
                    format!("Cluster pull failed for job #{}: {err}", ev.job_id);
            } else {
                self.state.status_message = format!(
                    "Pulled {} cluster artifact(s) for job #{}",
                    ev.copied_files.len(),
                    ev.job_id
                );
                if self.state.jobs_ui.auto_load_completed {
                    let log_file = ev
                        .copied_files
                        .iter()
                        .find(|p| {
                            matches!(
                                p.extension().and_then(|e| e.to_str()),
                                Some("log" | "out" | "esp")
                            )
                        })
                        .cloned();
                    let fchk_file = ev
                        .copied_files
                        .iter()
                        .find(|p| p.extension().and_then(|e| e.to_str()) == Some("fchk"))
                        .cloned();
                    if let Some(lp) = log_file {
                        self.state.open_path(&lp);
                        self.state.following_job_id = Some(ev.job_id);
                        self.state.log_viewer_mode = LogViewerMode::AutoFollowJob;
                    }
                    if let Some(fp) = fchk_file {
                        self.state.load_fchk_result(&fp, false);
                    }
                }
            }
        }
        if stream_changed {
            self.state.pending_sibling_repaint = true;
            ctx.request_repaint();
        }
        if self.state.job_manager.has_running_jobs() {
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        }
        if self.state.animate_mode {
            self.state.anim_phase += ctx.input(|i| i.stable_dt).min(0.05) * 6.0;
            ctx.request_repaint();
        }
        if self.state.spectra_ui.traj_playing {
            let dt = ctx.input(|i| i.stable_dt).min(0.1);
            let period = 1.0 / self.state.spectra_ui.traj_fps.max(1.0);
            self.state.spectra_ui.traj_accum += dt;
            if self.state.spectra_ui.traj_accum >= period {
                self.state.spectra_ui.traj_accum %= period;
                if let Some(group) = self.state.active_group_mut()
                    && group.frames.len() > 1
                {
                    group.active_frame = (group.active_frame + 1) % group.frames.len();
                } else {
                    self.state.spectra_ui.traj_playing = false;
                }
            }
            ctx.request_repaint();
        }

        let tokens = self.state.theme_tokens.clone();
        tokens.apply_egui_visuals(&ctx, self.state.prefs.workspace_layout.density);

        self.handle_shortcuts(&ctx, frame);
        menu_bar::draw_menu_bar(ui, frame, self);

        // 1. Quiet Zed Bottom Status Bar (24px telemetry & separate OS window quick toggles)
        let status_frame = Frame::new()
            .fill(tokens.background)
            .stroke(Stroke::new(1.0, tokens.border))
            .inner_margin(Margin::symmetric(8, 3));
        egui::Panel::bottom("openqb_status_bar")
            .frame(status_frame)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let log_open = self.state.win_log_viewer_open;
                    if zed_icon_pill(ui, &tokens, log_open, Icon::LogFile, "Log")
                        .on_hover_text("Open/Close Separate Log & Output Window (Ctrl+L)")
                        .clicked()
                    {
                        self.state.win_log_viewer_open = !log_open;
                    }
                    let b_open = self.state.win_builder_open;
                    if zed_icon_pill(ui, &tokens, b_open, Icon::PeriodicTable, "Builder")
                        .on_hover_text("Open/Close Molecule Builder & Periodic Table Window (Ctrl+B)")
                        .clicked()
                    {
                        self.state.win_builder_open = !b_open;
                    }
                    let c_open = self.state.win_calc_setup_open;
                    if zed_icon_pill(ui, &tokens, c_open, Icon::CalcSetup, "Calc")
                        .on_hover_text("Open/Close Calculation Setup Window (Ctrl+G)")
                        .clicked()
                    {
                        self.state.win_calc_setup_open = !c_open;
                    }
                    let a_open = self.state.win_atom_list_open;
                    if zed_icon_pill(ui, &tokens, a_open, Icon::AtomList, "Atoms")
                        .on_hover_text("Open/Close Atom List Editor Window (Ctrl+Shift+A)")
                        .clicked()
                    {
                        self.state.win_atom_list_open = !a_open;
                    }
                    let res_open = self.state.win_spectra_open;
                    if zed_icon_pill(ui, &tokens, res_open, Icon::Spectra, "Results")
                        .on_hover_text("Open/Close Results & Spectra Window (Ctrl+Shift+J)")
                        .clicked()
                    {
                        self.state.win_spectra_open = !res_open;
                    }
                    let j_open = self.state.win_job_manager_open;
                    if zed_icon_pill(ui, &tokens, j_open, Icon::JobCluster, "Jobs")
                        .on_hover_text("Open/Close Job Manager & Cluster Window (Ctrl+J)")
                        .clicked()
                    {
                        self.state.win_job_manager_open = !j_open;
                    }
                    let p_open = self.state.win_preferences_open;
                    if zed_icon_pill(ui, &tokens, p_open, Icon::Preferences, "Prefs")
                        .on_hover_text("Open/Close OpenQB Preferences Window (Ctrl+D)")
                        .clicked()
                    {
                        self.state.win_preferences_open = !p_open;
                    }
                    if zed_icon_pill(ui, &tokens, true, Icon::RunCalc, "Run")
                        .on_hover_text("Run Calculation Now (F5)")
                        .clicked()
                    {
                        calc_setup_ui::quick_launch_active_setup(self.state);
                    }
                    ui.separator();

                    let g_idx = self.state.project.active_group_index + 1;
                    let m_idx = self
                        .state
                        .active_group()
                        .map(|g| g.active_frame + 1)
                        .unwrap_or(1);
                    if let Some(mol) = self.state.active_molecule() {
                        let charge_desc = match mol.charge {
                            0 => "neutral".into(),
                            c if c > 0 => format!("+{c}"),
                            c => format!("{c}"),
                        };
                        let mult_desc = match mol.multiplicity {
                            1 => "singlet",
                            2 => "doublet",
                            3 => "triplet",
                            4 => "quartet",
                            _ => "multiplet",
                        };
                        ui.label(
                            RichText::new(format!(
                                "G{g_idx}:M{m_idx} · {} atoms · {} e⁻ · {charge_desc} · {mult_desc}",
                                mol.atoms.len(),
                                mol.electron_count()
                            ))
                            .monospace()
                            .size(11.0)
                            .color(tokens.text_muted),
                        );
                    }

                    ui.separator();
                    let (eng_label, eng_color) = if self.state.job_manager.has_running_jobs() {
                        ("Job Running", tokens.status_warning)
                    } else if self.state.openqc_detected
                        || self.state.prefs.external_engines.openqc_executable.is_some()
                    {
                        ("OpenQC Ready", tokens.status_success)
                    } else if self.state.prefs.external_engines.gaussian_executable.is_some() {
                        ("Gaussian Ready", tokens.status_success)
                    } else if self.state.prefs.external_engines.orca_executable.is_some() {
                        ("ORCA Ready", tokens.status_success)
                    } else {
                        ("Viewer Mode", tokens.text_placeholder)
                    };
                    if zed_status_dot(ui, &tokens, eng_color, eng_label).clicked() {
                        self.state.win_job_manager_open = true;
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let mode_pill = match self.state.tool_mode {
                            ToolMode::ViewOrbit => "Mode: Orbit",
                            ToolMode::SelectClick => "Mode: Select",
                            ToolMode::SelectRubberband => "Mode: Box Select",
                            ToolMode::SelectBrush => "Mode: Brush",
                            ToolMode::Inquire => "Mode: Inquire",
                            ToolMode::BuildFragment => "Mode: Build",
                        };
                        ui.label(
                            RichText::new(mode_pill)
                                .monospace()
                                .size(11.0)
                                .color(tokens.text_accent),
                        );
                        ui.separator();
                        ui.label(
                            RichText::new(&self.state.status_message)
                                .size(11.0)
                                .color(tokens.text_muted),
                        );
                    });
                });
            });

        let mut requested_tab: Option<DockTab> = None;

        // 2. Slim Zed Left Rail (Separate Window Quick Launchers)
        let rail_frame = Frame::new()
            .fill(tokens.background)
            .stroke(Stroke::new(1.0, tokens.border))
            .inner_margin(Margin::symmetric(3, 6));
        egui::Panel::left("zed_left_rail")
            .resizable(false)
            .default_size(34.0)
            .frame(rail_frame)
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    let b_act = self.state.win_builder_open;
                    if zed_icon_pill(ui, &tokens, b_act, Icon::PeriodicTable, "")
                        .on_hover_text("Molecule Builder & Periodic Table Window (Ctrl+B)")
                        .clicked()
                    {
                        self.state.win_builder_open = !b_act;
                    }
                    let l_act = self.state.win_log_viewer_open;
                    if zed_icon_pill(ui, &tokens, l_act, Icon::LogFile, "")
                        .on_hover_text("Log & Output Viewer Window (Ctrl+L)")
                        .clicked()
                    {
                        self.state.win_log_viewer_open = !l_act;
                    }
                    let a_act = self.state.win_atom_list_open;
                    if zed_icon_pill(ui, &tokens, a_act, Icon::AtomList, "")
                        .on_hover_text("Atom List Editor Window (Ctrl+Shift+A)")
                        .clicked()
                    {
                        self.state.win_atom_list_open = !a_act;
                    }
                    let bt_act = self.state.win_spectra_open;
                    if zed_icon_pill(ui, &tokens, bt_act, Icon::Spectra, "")
                        .on_hover_text("Results & Spectra Window (Ctrl+Shift+J)")
                        .clicked()
                    {
                        self.state.win_spectra_open = !bt_act;
                    }
                    let j_act = self.state.win_job_manager_open;
                    if zed_icon_pill(ui, &tokens, j_act, Icon::JobCluster, "")
                        .on_hover_text("Job Manager & Cluster Backends Window (Ctrl+J)")
                        .clicked()
                    {
                        self.state.win_job_manager_open = !j_act;
                    }
                    if zed_icon_pill(ui, &tokens, self.state.palette_ui.open, Icon::Palette, "")
                        .on_hover_text("Command Palette (Ctrl+Shift+P)")
                        .clicked()
                    {
                        self.state.palette_ui.open_mode(PaletteMode::Commands);
                    }
                });
            });

        // 3. Slim Zed Right Rail (Analysis & Compute Tools; Preferences & Help are standalone OS windows)
        egui::Panel::right("zed_right_rail")
            .resizable(false)
            .default_size(34.0)
            .frame(rail_frame)
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    if zed_icon_pill(ui, &tokens, true, Icon::RunCalc, "")
                        .on_hover_text("Run Calculation Now (F5)")
                        .clicked()
                    {
                        calc_setup_ui::quick_launch_active_setup(self.state);
                    }
                    let c_act = self.state.win_calc_setup_open;
                    if zed_icon_pill(ui, &tokens, c_act, Icon::CalcSetup, "")
                        .on_hover_text("Calculation Setup Window (Ctrl+G)")
                        .clicked()
                    {
                        self.state.win_calc_setup_open = !c_act;
                    }
                    let i_act = self.state.win_inspector_open;
                    if zed_icon_pill(ui, &tokens, i_act, Icon::FileSave, "")
                        .on_hover_text("Summary Inspector & .gjf Deck Window")
                        .clicked()
                    {
                        self.state.win_inspector_open = !i_act;
                    }
                    let e_act = self.state.win_editors_open;
                    if zed_icon_pill(ui, &tokens, e_act, Icon::Rebond, "")
                        .on_hover_text("Structure Editors (Z-Matrix / Redundant / PBC) Window")
                        .clicked()
                    {
                        self.state.win_editors_open = !e_act;
                    }
                    let s_act = self.state.win_surfaces_open;
                    if zed_icon_pill(ui, &tokens, s_act, Icon::Surfaces, "")
                        .on_hover_text("Surfaces & Contours Window")
                        .clicked()
                    {
                        self.state.win_surfaces_open = !s_act;
                    }
                    let m_act = self.state.win_mo_open;
                    if zed_icon_pill(ui, &tokens, m_act, Icon::Orbitals, "")
                        .on_hover_text("Molecular Orbital Diagram Window")
                        .clicked()
                    {
                        self.state.win_mo_open = !m_act;
                    }
                    let g3_act = self.state.win_graph3d_open;
                    if zed_icon_pill(ui, &tokens, g3_act, Icon::Graph3D, "")
                        .on_hover_text("3D Results Visualizer Window")
                        .clicked()
                    {
                        self.state.win_graph3d_open = !g3_act;
                    }
                    let gt_act = self.state.win_group_table_open;
                    if zed_icon_pill(ui, &tokens, gt_act, Icon::WindowLayout, "")
                        .on_hover_text("Molecule Group Table Window")
                        .clicked()
                    {
                        self.state.win_group_table_open = !gt_act;
                    }
                });
            });

        // 4. Central Main 3D Molecule Viewport Workspace
        let center_frame = Frame::new()
            .fill(tokens.tab_active_bg)
            .inner_margin(Margin::ZERO);
        egui::CentralPanel::default()
            .frame(center_frame)
            .show(ui, |ui| {
                let dock_style = tokens.egui_dock_style(ui.style().as_ref());
                let mut viewer = WorkbenchTabViewer {
                    state: self.state,
                    requested_tab: &mut requested_tab,
                };
                DockArea::new(self.dock_state)
                    .style(dock_style)
                    .show_inside(ui, &mut viewer);
            });

        // 9. Command Palette & Rich Sticky Tooltips
        if let Some(action) = draw_command_palette(&ctx, self.state, &tokens) {
            self.execute_palette_action(action, frame);
        }

        render_sticky_tooltip(&ctx, &mut self.state.help_ui, &tokens);
        if self.state.help_ui.open_tutorial_requested {
            self.state.help_ui.open_tutorial_requested = false;
            requested_tab = Some(DockTab::HelpTutorial);
        }
        if let Some(tab) = requested_tab {
            self.focus_or_open_tab(tab);
        }
    }
}

impl eframe::App for WorkbenchApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            for (i, spec) in SEPARATE_WINDOWS.iter().enumerate() {
                if self.win_ever_opened[i] {
                    ctx.send_viewport_cmd_to(
                        egui::ViewportId::from_hash_of(spec.id),
                        egui::ViewportCommand::Visible(false),
                    );
                }
            }
        }
        let (open_flags, repaint_children, has_jobs, unified, focus_requests) = {
            let mut guard = self.shared_state.lock().unwrap_or_else(|e| e.into_inner());
            let before_sig = guard.shared_sync_sig();
            let mut fctx = WorkbenchFrameCtx {
                state: &mut guard,
                dock_state: &mut self.dock_state,
            };
            fctx.draw_main_ui(ui, frame);

            if guard.win_about_open {
                let mut open = guard.win_about_open;
                egui::Window::new("About OpenQB")
                    .open(&mut open)
                    .collapsible(false)
                    .resizable(false)
                    .show(&ctx, |ui| {
                        ui.heading(format!("OpenQB v{}", env!("CARGO_PKG_VERSION")));
                        ui.label("Open-Source Molecular Workbench & External QC Visualizer");
                        ui.label("Licensed under MIT");
                        ui.separator();
                        ui.label("Gaussian and GaussView are trademarks of Gaussian, Inc. ORCA and other product names are trademarks of their owners. This project is independent and is not affiliated with, endorsed by or sponsored by any of them. It contains no proprietary software and does not require it.");
                    });
                guard.win_about_open = open;
            }

            // Detect child OS window close requests directly on the parent pass to eliminate roundtrip lag.
            ctx.input(|i| {
                for spec in SEPARATE_WINDOWS {
                    let vp_id = egui::ViewportId::from_hash_of(spec.id);
                    if i.raw
                        .viewports
                        .get(&vp_id)
                        .is_some_and(|v| v.close_requested())
                        && (spec.is_open)(&guard)
                    {
                        (spec.set_open)(&mut guard, false);
                        ctx.send_viewport_cmd_to(vp_id, egui::ViewportCommand::Visible(false));
                    }
                }
            });

            let after_sig = guard.shared_sync_sig();
            let mut flags = [false; SEPARATE_WINDOWS.len()];
            for (i, spec) in SEPARATE_WINDOWS.iter().enumerate() {
                flags[i] = (spec.is_open)(&guard);
                if flags[i] {
                    self.win_ever_opened[i] = true;
                }
            }
            let pending = std::mem::take(&mut guard.pending_sibling_repaint);
            let focuses = std::mem::take(&mut guard.focus_window_requests);
            (
                flags,
                (before_sig != after_sig) || pending,
                guard.job_manager.has_running_jobs(),
                guard.prefs.workspace_layout.unified_single_window,
                focuses,
            )
        };
        if !unified {
            draw_separate_os_windows(
                &ctx,
                &self.shared_state,
                &open_flags,
                &self.win_ever_opened,
                repaint_children,
                has_jobs,
                &focus_requests,
            );
        }
    }
}

struct WorkbenchTabViewer<'a> {
    state: &'a mut WorkbenchState,
    requested_tab: &'a mut Option<DockTab>,
}

impl TabViewer for WorkbenchTabViewer<'_> {
    type Tab = DockTab;

    fn id(&mut self, tab: &mut Self::Tab) -> egui::Id {
        match tab {
            DockTab::Viewport3D(id) => egui::Id::unique(("tab_viewport_3d", *id)),
            DockTab::BuilderPalette => egui::Id::unique("tab_builder_palette"),
            DockTab::AtomListEditor => egui::Id::unique("tab_atom_list_editor"),
            DockTab::StructureEditors => egui::Id::unique("tab_structure_editors"),
            DockTab::SurfacesAndContours => egui::Id::unique("tab_surfaces_contours"),
            DockTab::MoEditor => egui::Id::unique("tab_mo_editor"),
            DockTab::CalcSetup => egui::Id::unique("tab_calc_setup"),
            DockTab::CurrentJobs => egui::Id::unique("tab_current_jobs"),
            DockTab::InspectorAndGjf => egui::Id::unique("tab_inspector_gjf"),
            DockTab::ResultsAndSpectra => egui::Id::unique("tab_results_spectra"),
            DockTab::Graph3D => egui::Id::unique("tab_graph_3d"),
            DockTab::MoleculeGroupTable => egui::Id::unique("tab_group_table"),
            DockTab::ViewFile => egui::Id::unique("tab_view_file"),
            DockTab::Preferences => egui::Id::unique("tab_preferences"),
            DockTab::HelpTutorial => egui::Id::unique("tab_help_tutorial"),
        }
    }

    fn title(&mut self, tab: &mut Self::Tab) -> egui::WidgetText {
        match tab {
            DockTab::Viewport3D(id) => {
                let groups_len = self.state.project.groups.len();
                let g_idx = self
                    .state
                    .viewports
                    .get(id)
                    .map(|v| v.group_index)
                    .unwrap_or(self.state.project.active_group_index)
                    .min(groups_len.saturating_sub(1));
                let grp = self.state.project.groups.get(g_idx);
                let m = grp.map(|gr| gr.active_frame + 1).unwrap_or(1);
                let grp_name = grp.map(|gr| gr.name.as_str()).unwrap_or("View");
                format!("G{}:M{m}:V{id} - {grp_name}", g_idx + 1).into()
            }
            DockTab::BuilderPalette => "Builder & Groups".into(),
            DockTab::AtomListEditor => "Atom List Editor".into(),
            DockTab::StructureEditors => "Structure Editors".into(),
            DockTab::SurfacesAndContours => "Surfaces & Contours".into(),
            DockTab::MoEditor => "MO Editor".into(),
            DockTab::CalcSetup => "Calculation Setup".into(),
            DockTab::CurrentJobs => "Job Manager".into(),
            DockTab::InspectorAndGjf => "Inspector & .gjf".into(),
            DockTab::ResultsAndSpectra => "Results & Spectra".into(),
            DockTab::Graph3D => "3D Results Graph".into(),
            DockTab::MoleculeGroupTable => "Molecule Group Table".into(),
            DockTab::ViewFile => "Log & Output Viewer".into(),
            DockTab::Preferences => "Preferences".into(),
            DockTab::HelpTutorial => "Tutorials & Help (F1)".into(),
        }
    }

    fn ui(&mut self, ui: &mut Ui, tab: &mut Self::Tab) {
        if let DockTab::Viewport3D(id) = *tab {
            self.draw_viewport(ui, id);
        } else {
            draw_non_viewport_tab(self.state, *tab, ui);
        }
    }
}

fn draw_non_viewport_tab(state: &mut WorkbenchState, tab: DockTab, ui: &mut Ui) {
    match tab {
        DockTab::Viewport3D(_) => {}
        DockTab::BuilderPalette => draw_builder_panel(state, ui),
        DockTab::AtomListEditor => editors::draw_atom_list_editor(ui, state),
        DockTab::StructureEditors => {
            let mut editor_ui = std::mem::take(&mut state.editor_ui);
            draw_structure_editors(ui, state, &mut editor_ui);
            state.editor_ui = editor_ui;
        }
        DockTab::SurfacesAndContours => draw_surfaces_panel(ui, state),
        DockTab::MoEditor => draw_mo_editor(ui, state),
        DockTab::CalcSetup => draw_calc_setup(ui, state),
        DockTab::CurrentJobs => draw_current_jobs_and_prefs(ui, state),
        DockTab::InspectorAndGjf => draw_inspector_panel(state, ui),
        DockTab::ResultsAndSpectra => draw_results_and_spectra(ui, state),
        DockTab::Graph3D => draw_3d_results_graph(ui, state),
        DockTab::MoleculeGroupTable => draw_molecule_group_table(ui, state),
        DockTab::ViewFile => draw_view_file_panel(ui, state),
        DockTab::Preferences => draw_preferences_panel(ui, state),
        DockTab::HelpTutorial => draw_help_tutorial_panel(ui, &mut state.help_ui),
    }
}

fn molecule_scene_fingerprint(mol: &Molecule) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    mol.id.hash(&mut h);
    mol.atoms.len().hash(&mut h);
    mol.bonds.len().hash(&mut h);
    for a in &mol.atoms {
        a.kind.hash(&mut h);
        for c in a.position {
            c.to_bits().hash(&mut h);
        }
        a.oniom_layer.hash(&mut h);
        a.partial_charges.len().hash(&mut h);
        for (m, v) in &a.partial_charges {
            m.hash(&mut h);
            v.to_bits().hash(&mut h);
        }
    }
    for b in &mol.bonds {
        b.a.hash(&mut h);
        b.b.hash(&mut h);
        b.order.numeric().to_bits().hash(&mut h);
    }
    mol.selection.atoms.len().hash(&mut h);
    for &idx in &mol.selection.atoms {
        idx.hash(&mut h);
    }
    if let Some(uc) = &mol.unit_cell {
        true.hash(&mut h);
        uc.dimension.hash(&mut h);
        uc.display_supercell.hash(&mut h);
        for row in uc.vectors {
            for v in row {
                v.to_bits().hash(&mut h);
            }
        }
    } else {
        false.hash(&mut h);
    }
    h.finish()
}

fn compute_viewport_scene_sig(
    state: &WorkbenchState,
    mol: &Molecule,
    opts: &DisplayOptions,
) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    molecule_scene_fingerprint(mol).hash(&mut h);
    std::mem::discriminant(&opts.style).hash(&mut h);
    match opts.color_scheme {
        ColorScheme::ElementCpk => 0u8.hash(&mut h),
        ColorScheme::PartialCharge(cm) => {
            1u8.hash(&mut h);
            cm.hash(&mut h);
        }
        ColorScheme::OniomLayer => 2u8.hash(&mut h),
    }
    opts.show_hydrogens.hash(&mut h);
    opts.show_dummy_atoms.hash(&mut h);
    opts.show_bond_lengths.hash(&mut h);
    opts.show_unit_cell.hash(&mut h);
    opts.show_xy_plane.hash(&mut h);
    opts.show_dipole_vector.hash(&mut h);
    opts.show_displacement_vectors.hash(&mut h);
    opts.charge_color_range.to_bits().hash(&mut h);
    state.project.active_group_index.hash(&mut h);
    if let Some(d) = state
        .active_log
        .as_ref()
        .and_then(|l| l.dipole_debye)
        .or_else(|| state.active_fchk.as_ref().and_then(|f| f.dipole_moment_au))
    {
        true.hash(&mut h);
        for v in d {
            v.to_bits().hash(&mut h);
        }
    } else {
        false.hash(&mut h);
    }
    state.selected_mode_index.hash(&mut h);
    state.animate_mode.hash(&mut h);
    if state.animate_mode {
        state.anim_phase.to_bits().hash(&mut h);
    }
    state.surface_ui.revision.hash(&mut h);
    state.surface_ui.show_surface.hash(&mut h);
    state.surface_ui.show_contours.hash(&mut h);
    h.finish()
}

struct OsWindowSpec {
    id: &'static str,
    title: &'static str,
    subtitle: &'static str,
    icon: Icon,
    size: [f32; 2],
    resizable: bool,
    scrollable: bool,
    is_open: fn(&WorkbenchState) -> bool,
    set_open: fn(&mut WorkbenchState, bool),
    draw_fn: fn(&mut Ui, &mut WorkbenchState),
}

const SEPARATE_WINDOWS: &[OsWindowSpec] = &[
    OsWindowSpec {
        id: "os_win_openqb_log_viewer",
        title: "OpenQB - Log & Output Viewer",
        subtitle: "Quantum Chemistry Log, Route Deck & Output File Viewer",
        icon: Icon::LogFile,
        size: [660.0, 680.0],
        resizable: true,
        scrollable: true,
        is_open: |s| s.win_log_viewer_open,
        set_open: |s, v| s.win_log_viewer_open = v,
        draw_fn: draw_view_file_panel,
    },
    OsWindowSpec {
        id: "os_win_openqb_builder",
        title: "OpenQB - Element Fragments & Molecule Builder",
        subtitle: "Periodic Table, Fragment Geometries & Rotatable 3D Preview",
        icon: Icon::PeriodicTable,
        size: [900.0, 650.0],
        resizable: true,
        scrollable: false,
        is_open: |s| s.win_builder_open,
        set_open: |s, v| s.win_builder_open = v,
        draw_fn: |ui, st| {
            let prev = st.show_builder_preview;
            st.show_builder_preview = true;
            draw_builder_panel(st, ui);
            st.show_builder_preview = prev;
        },
    },
    OsWindowSpec {
        id: "os_win_openqb_calc_setup",
        title: "OpenQB - Calculation Setup",
        subtitle: "Gaussian / ORCA / OpenQC Calculation Setup",
        icon: Icon::CalcSetup,
        size: [920.0, 620.0],
        resizable: true,
        scrollable: true,
        is_open: |s| s.win_calc_setup_open,
        set_open: |s, v| s.win_calc_setup_open = v,
        draw_fn: draw_calc_setup,
    },
    OsWindowSpec {
        id: "os_win_openqb_preferences",
        title: "OpenQB - Preferences",
        subtitle: "OpenQB Application, Appearance & Engine Preferences",
        icon: Icon::Preferences,
        size: [840.0, 580.0],
        resizable: true,
        scrollable: true,
        is_open: |s| s.win_preferences_open,
        set_open: |s, v| s.win_preferences_open = v,
        draw_fn: draw_preferences_panel,
    },
    OsWindowSpec {
        id: "os_win_openqb_atom_list",
        title: "OpenQB - Atom List Editor",
        subtitle: "Atom Coordinates, Elements, Charges & Selection Editor",
        icon: Icon::AtomList,
        size: [780.0, 540.0],
        resizable: true,
        scrollable: true,
        is_open: |s| s.win_atom_list_open,
        set_open: |s, v| s.win_atom_list_open = v,
        draw_fn: editors::draw_atom_list_editor,
    },
    OsWindowSpec {
        id: "os_win_openqb_job_manager",
        title: "OpenQB - Job Manager & Cluster Backends",
        subtitle: "Execution Queue | Local Workstation / Kubernetes / Slurm HPC Parallel",
        icon: Icon::JobCluster,
        size: [920.0, 640.0],
        resizable: true,
        scrollable: true,
        is_open: |s| s.win_job_manager_open,
        set_open: |s, v| s.win_job_manager_open = v,
        draw_fn: draw_current_jobs_and_prefs,
    },
    OsWindowSpec {
        id: "os_win_openqb_help",
        title: "OpenQB - Help & Interactive Tutorials",
        subtitle: "OpenQB Reference Manual, Keybindings & Guided Workflows",
        icon: Icon::Help,
        size: [720.0, 560.0],
        resizable: true,
        scrollable: true,
        is_open: |s| s.win_help_open,
        set_open: |s, v| s.win_help_open = v,
        draw_fn: |ui, st| draw_help_tutorial_panel(ui, &mut st.help_ui),
    },
    OsWindowSpec {
        id: "os_win_openqb_editors",
        title: "OpenQB - Structure Editors",
        subtitle: "Z-Matrix, Redundant Coordinates, Connection (QST), Symmetry & PBC",
        icon: Icon::Rebond,
        size: [760.0, 560.0],
        resizable: true,
        scrollable: true,
        is_open: |s| s.win_editors_open,
        set_open: |s, v| s.win_editors_open = v,
        draw_fn: |ui, st| {
            let mut eui = std::mem::take(&mut st.editor_ui);
            draw_structure_editors(ui, st, &mut eui);
            st.editor_ui = eui;
        },
    },
    OsWindowSpec {
        id: "os_win_openqb_surfaces",
        title: "OpenQB - Surfaces & Contours",
        subtitle: "Volumetric Density, Electrostatic Potential & 2D Contours",
        icon: Icon::Surfaces,
        size: [840.0, 580.0],
        resizable: true,
        scrollable: true,
        is_open: |s| s.win_surfaces_open,
        set_open: |s, v| s.win_surfaces_open = v,
        draw_fn: draw_surfaces_panel,
    },
    OsWindowSpec {
        id: "os_win_openqb_mo",
        title: "OpenQB - Molecular Orbital (MO) Editor",
        subtitle: "Alpha / Beta Molecular Orbitals & Occupancies",
        icon: Icon::Orbitals,
        size: [720.0, 580.0],
        resizable: true,
        scrollable: true,
        is_open: |s| s.win_mo_open,
        set_open: |s, v| s.win_mo_open = v,
        draw_fn: draw_mo_editor,
    },
    OsWindowSpec {
        id: "os_win_openqb_spectra",
        title: "OpenQB - Results & Spectra",
        subtitle: "Vibrational IR/Raman, NMR, UV-Vis, SCF Plot, Mixture & Isotopologues",
        icon: Icon::Spectra,
        size: [820.0, 600.0],
        resizable: true,
        scrollable: true,
        is_open: |s| s.win_spectra_open,
        set_open: |s, v| s.win_spectra_open = v,
        draw_fn: draw_results_and_spectra,
    },
    OsWindowSpec {
        id: "os_win_openqb_graph3d",
        title: "OpenQB - 3D Results Visualizer",
        subtitle: "3D Scan Surface & Multi-Frame Waterfall Visualizer",
        icon: Icon::Graph3D,
        size: [740.0, 580.0],
        resizable: true,
        scrollable: true,
        is_open: |s| s.win_graph3d_open,
        set_open: |s, v| s.win_graph3d_open = v,
        draw_fn: draw_3d_results_graph,
    },
    OsWindowSpec {
        id: "os_win_openqb_inspector",
        title: "OpenQB - Inspector & .gjf Deck",
        subtitle: "Molecule Summary, Electronic State & Live Gaussian Deck",
        icon: Icon::FileSave,
        size: [620.0, 560.0],
        resizable: true,
        scrollable: true,
        is_open: |s| s.win_inspector_open,
        set_open: |s, v| s.win_inspector_open = v,
        draw_fn: |ui, st| draw_inspector_panel(st, ui),
    },
    OsWindowSpec {
        id: "os_win_openqb_group_table",
        title: "OpenQB - Molecule Group Table",
        subtitle: "Multi-Frame Conformer / IRC / Scan Group Comparison Table",
        icon: Icon::WindowLayout,
        size: [700.0, 500.0],
        resizable: true,
        scrollable: true,
        is_open: |s| s.win_group_table_open,
        set_open: |s, v| s.win_group_table_open = v,
        draw_fn: draw_molecule_group_table,
    },
];

fn draw_separate_os_windows(
    ctx: &egui::Context,
    shared: &Arc<Mutex<WorkbenchState>>,
    open_flags: &[bool; SEPARATE_WINDOWS.len()],
    ever_opened: &[bool; SEPARATE_WINDOWS.len()],
    repaint_children: bool,
    has_jobs: bool,
    focus_requests: &[&'static str],
) {
    for (idx, spec) in SEPARATE_WINDOWS.iter().enumerate() {
        let is_open = open_flags[idx];
        if !is_open && !ever_opened[idx] {
            continue;
        }
        let vp_id = egui::ViewportId::from_hash_of(spec.id);
        let builder = egui::ViewportBuilder::default()
            .with_title(spec.title)
            .with_inner_size(spec.size)
            .with_min_inner_size([480.0, 420.0])
            .with_resizable(spec.resizable)
            .with_minimize_button(true)
            .with_maximize_button(spec.resizable)
            .with_close_button(true)
            .with_visible(is_open);

        if is_open {
            let wants_focus = focus_requests.contains(&spec.id);
            if wants_focus {
                ctx.send_viewport_cmd_to(vp_id, egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd_to(vp_id, egui::ViewportCommand::Focus);
            }
            let should_wake = repaint_children
                || wants_focus
                || (has_jobs
                    && matches!(
                        spec.id,
                        "os_win_openqb_job_manager" | "os_win_openqb_log_viewer"
                    ));
            if should_wake {
                ctx.request_repaint_of(vp_id);
            }
        }

        let parent_ctx = ctx.clone();
        let shared = Arc::clone(shared);
        ctx.show_viewport_deferred(vp_id, builder, move |ui, _| {
            let mut guard = shared.lock().unwrap_or_else(|e| e.into_inner());
            if ui.ctx().input(|i| i.viewport().close_requested()) || !(spec.is_open)(&guard) {
                (spec.set_open)(&mut guard, false);
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Visible(false));
                parent_ctx.request_repaint();
                return;
            }
            let before_sig = guard.shared_sync_sig();
            let tokens = guard.theme_tokens.clone();
            let density = guard.prefs.workspace_layout.density;
            tokens.apply_egui_visuals(ui.ctx(), density);
            let bg = tokens.panel_bg;
            egui::CentralPanel::default()
                .frame(Frame::new().fill(bg).inner_margin(Margin::same(10)))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), Sense::hover());
                        paint_icon(ui.painter(), r, spec.icon, tokens.text_accent);
                        ui.label(RichText::new(spec.subtitle).strong().color(tokens.text));
                    });
                    ui.separator();
                    if spec.scrollable {
                        egui::ScrollArea::both()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                (spec.draw_fn)(ui, &mut guard);
                            });
                    } else {
                        (spec.draw_fn)(ui, &mut guard);
                    }
                });
            render_sticky_tooltip(ui.ctx(), &mut guard.help_ui, &tokens);
            if guard.help_ui.open_tutorial_requested {
                guard.help_ui.open_tutorial_requested = false;
                guard.win_help_open = true;
            }
            let after_sig = guard.shared_sync_sig();
            if before_sig != after_sig || !guard.focus_window_requests.is_empty() {
                guard.pending_sibling_repaint = true;
                parent_ctx.request_repaint();
            }
        });
    }
}

impl WorkbenchTabViewer<'_> {
    fn draw_viewport(&mut self, ui: &mut Ui, view_id: usize) {
        self.state.primary_viewport_id = view_id;
        let fallback_group = self
            .state
            .project
            .active_group_index
            .min(self.state.project.groups.len().saturating_sub(1));
        self.state.viewports.entry(view_id).or_insert_with(|| {
            let mut v = ViewportState::new(view_id);
            v.group_index = fallback_group;
            v
        });
        let mut vp = self.state.viewports.get(&view_id).unwrap().clone();
        if !self.state.project.groups.is_empty() {
            vp.group_index = vp.group_index.min(self.state.project.groups.len() - 1);
            self.state.project.active_group_index = vp.group_index;
        }
        let tokens = self.state.theme_tokens.clone();

        // Compact Zed Viewport Toolbar Strip
        Frame::new()
            .fill(tokens.toolbar_bg)
            .stroke(Stroke::new(1.0, tokens.border_variant))
            .inner_margin(Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (mode, icon, lbl, topic) in [
                        (
                            ToolMode::ViewOrbit,
                            Icon::Orbit,
                            "Orbit",
                            HelpTopic::MouseNavigation,
                        ),
                        (
                            ToolMode::SelectClick,
                            Icon::SelectClick,
                            "Select",
                            HelpTopic::ToolSelectClick,
                        ),
                        (
                            ToolMode::SelectRubberband,
                            Icon::BoxSelect,
                            "Box",
                            HelpTopic::ToolSelectRubberband,
                        ),
                        (
                            ToolMode::SelectBrush,
                            Icon::BrushSelect,
                            "Brush",
                            HelpTopic::ToolSelectBrush,
                        ),
                        (
                            ToolMode::Inquire,
                            Icon::Inquire,
                            "Inquire",
                            HelpTopic::ToolInquire,
                        ),
                        (
                            ToolMode::BuildFragment,
                            Icon::BuildAtom,
                            "Build",
                            HelpTopic::ToolBuildFragment,
                        ),
                    ] {
                        let r = zed_icon_pill(ui, &tokens, self.state.tool_mode == mode, icon, lbl);
                        with_tip(&r, ui, topic, &mut self.state.help_ui);
                        if r.clicked() {
                            self.state.tool_mode = mode;
                        }
                    }
                    ui.separator();

                    let style_resp = egui::ComboBox::from_id_salt(("style_combo", view_id))
                        .selected_text(format!("{:?}", vp.options.style))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut vp.options.style,
                                DisplayStyle::BallAndStick,
                                "Ball & Stick",
                            );
                            ui.selectable_value(
                                &mut vp.options.style,
                                DisplayStyle::SpaceFill,
                                "Space-Fill (CPK)",
                            );
                            ui.selectable_value(&mut vp.options.style, DisplayStyle::Tube, "Tube");
                            ui.selectable_value(
                                &mut vp.options.style,
                                DisplayStyle::Wireframe,
                                "Wireframe",
                            );
                            ui.selectable_value(
                                &mut vp.options.style,
                                DisplayStyle::OniomMixed,
                                "ONIOM Mixed",
                            );
                        });
                    with_tip(
                        &style_resp.response,
                        ui,
                        HelpTopic::DisplayStyle,
                        &mut self.state.help_ui,
                    );

                    let color_resp = egui::ComboBox::from_id_salt(("color_combo", view_id))
                        .selected_text(match vp.options.color_scheme {
                            ColorScheme::ElementCpk => "CPK",
                            ColorScheme::PartialCharge(_) => "Charge",
                            ColorScheme::OniomLayer => "ONIOM",
                        })
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut vp.options.color_scheme,
                                ColorScheme::ElementCpk,
                                "Element CPK",
                            );
                            ui.selectable_value(
                                &mut vp.options.color_scheme,
                                ColorScheme::PartialCharge(ChargeModel::Mulliken),
                                "Partial Charge",
                            );
                            ui.selectable_value(
                                &mut vp.options.color_scheme,
                                ColorScheme::OniomLayer,
                                "ONIOM Layer",
                            );
                        });
                    with_tip(
                        &color_resp.response,
                        ui,
                        HelpTopic::ColorScheme,
                        &mut self.state.help_ui,
                    );

                    let lbl_resp = egui::ComboBox::from_id_salt(("label_combo", view_id))
                        .selected_text(format!("Labels: {:?}", vp.options.label_mode))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut vp.options.label_mode,
                                AtomLabelMode::None,
                                "None",
                            );
                            ui.selectable_value(
                                &mut vp.options.label_mode,
                                AtomLabelMode::Symbol,
                                "Element",
                            );
                            ui.selectable_value(
                                &mut vp.options.label_mode,
                                AtomLabelMode::Index,
                                "Index",
                            );
                            ui.selectable_value(
                                &mut vp.options.label_mode,
                                AtomLabelMode::SymbolAndIndex,
                                "El+Idx",
                            );
                            ui.selectable_value(
                                &mut vp.options.label_mode,
                                AtomLabelMode::PartialCharge,
                                "Charge",
                            );
                        });
                    with_tip(
                        &lbl_resp.response,
                        ui,
                        HelpTopic::AtomLabels,
                        &mut self.state.help_ui,
                    );

                    let disp_resp = ui.menu_button("Display", |ui| {
                        ui.checkbox(
                            &mut vp.options.show_xy_plane,
                            "Show XY Reference Plane Grid",
                        );
                        let mut iso = !vp.camera.perspective;
                        if ui
                            .checkbox(&mut iso, "Isometric / Orthographic Projection")
                            .changed()
                        {
                            vp.camera.perspective = !iso;
                        }
                        ui.separator();
                        ui.checkbox(&mut vp.options.show_hydrogens, "Show Hydrogens");
                        ui.checkbox(&mut vp.options.show_dummy_atoms, "Show Dummy / Tv");
                        ui.checkbox(&mut vp.options.show_bond_lengths, "Show Bond Lengths");
                        ui.checkbox(
                            &mut self.state.show_stereochemistry,
                            "Show Stereochemistry (R/S)",
                        );
                        ui.checkbox(&mut vp.options.show_unit_cell, "Show PBC Unit Cell");
                        ui.checkbox(&mut vp.options.show_dipole_vector, "Show Dipole Vector");
                        ui.checkbox(
                            &mut vp.options.show_displacement_vectors,
                            "Show Vib Vectors",
                        );
                        ui.separator();
                        ui.checkbox(&mut vp.linked, "Link Camera Across Views");
                        ui.checkbox(
                            &mut self.state.prefs.workspace_layout.show_floating_hud,
                            "Show Floating HUD",
                        );
                        ui.checkbox(&mut vp.options.depth_fog, "Depth Cueing (Fog)");
                        if vp.options.depth_fog {
                            ui.add(
                                egui::Slider::new(&mut vp.options.fog_density, 0.05..=2.0)
                                    .text("Fog"),
                            );
                        }
                        ui.checkbox(&mut vp.options.clip_enabled, "Slab Clipping");
                        if vp.options.clip_enabled {
                            ui.add(
                                egui::Slider::new(&mut vp.options.clip_near, 0.1..=40.0)
                                    .text("Near Z"),
                            );
                            ui.add(
                                egui::Slider::new(&mut vp.options.clip_far, 1.0..=120.0)
                                    .text("Far Z"),
                            );
                        }
                    });
                    with_tip(
                        &disp_resp.response,
                        ui,
                        HelpTopic::ViewOptions,
                        &mut self.state.help_ui,
                    );

                    let r_iso =
                        zed_icon_pill(ui, &tokens, !vp.camera.perspective, Icon::Orbit, "Iso")
                            .on_hover_text("Snap Camera to True Isometric View (Orthographic)");
                    if r_iso.clicked() {
                        vp.camera.set_isometric();
                        if let Some(mol) = self.state.active_molecule() {
                            let s = RenderScene::from_options(mol, &vp.options, None, None, None);
                            vp.camera.fit_bounds(s.center, s.radius);
                        }
                    }

                    let proj_lbl = if vp.camera.perspective {
                        "Persp"
                    } else {
                        "Ortho"
                    };
                    let r_proj = zed_icon_pill(
                        ui,
                        &tokens,
                        !vp.camera.perspective,
                        Icon::WindowLayout,
                        proj_lbl,
                    )
                    .on_hover_text("Toggle Orthographic (Isometric) / Perspective Projection");
                    if r_proj.clicked() {
                        vp.camera.perspective = !vp.camera.perspective;
                    }

                    let r_xy = zed_icon_pill(
                        ui,
                        &tokens,
                        vp.options.show_xy_plane,
                        Icon::Graph3D,
                        "XY Plane",
                    )
                    .on_hover_text("Show/Hide 3D XY Reference Plane Grid (z = 0)");
                    if r_xy.clicked() {
                        vp.options.show_xy_plane = !vp.options.show_xy_plane;
                    }

                    ui.menu_button("Snap", |ui| {
                        if ui.button("Isometric (3D)").clicked() {
                            ui.close();
                            vp.camera.set_isometric();
                        }
                        if ui.button("XY Plane (+Z Front)").clicked() {
                            ui.close();
                            vp.camera.snap_xy();
                        }
                        if ui.button("XZ Plane (+Y Top)").clicked() {
                            ui.close();
                            vp.camera.snap_xz();
                        }
                        if ui.button("YZ Plane (+X Side)").clicked() {
                            ui.close();
                            vp.camera.snap_yz();
                        }
                    });

                    let r_fit = zed_icon_pill(ui, &tokens, false, Icon::Orbit, "Fit");
                    with_tip(
                        &r_fit,
                        ui,
                        HelpTopic::MouseNavigation,
                        &mut self.state.help_ui,
                    );
                    if r_fit.clicked()
                        && let Some(mol) = self.state.active_molecule()
                    {
                        let s = RenderScene::from_options(mol, &vp.options, None, None, None);
                        vp.camera.fit_bounds(s.center, s.radius);
                    }
                    let r_cln = zed_icon_pill(ui, &tokens, false, Icon::Clean, "Clean");
                    with_tip(
                        &r_cln,
                        ui,
                        HelpTopic::CleanStructure,
                        &mut self.state.help_ui,
                    );
                    if r_cln.clicked() {
                        self.state.clean_active();
                    }
                    let r_ah = zed_icon_pill(ui, &tokens, false, Icon::AddH, "+H");
                    with_tip(&r_ah, ui, HelpTopic::AddValence, &mut self.state.help_ui);
                    if r_ah.clicked() {
                        self.state.add_valence_active();
                    }
                    ui.separator();
                    let r_bld = zed_icon_pill(
                        ui,
                        &tokens,
                        self.state.win_builder_open,
                        Icon::PeriodicTable,
                        "Builder",
                    );
                    with_tip(
                        &r_bld,
                        ui,
                        HelpTopic::BuilderFragments,
                        &mut self.state.help_ui,
                    );
                    if r_bld.clicked() {
                        self.state.win_builder_open = !self.state.win_builder_open;
                    }
                    let r_atm = zed_icon_pill(
                        ui,
                        &tokens,
                        self.state.win_atom_list_open,
                        Icon::AtomList,
                        "Atoms",
                    );
                    if r_atm.clicked() {
                        self.state.win_atom_list_open = !self.state.win_atom_list_open;
                    }
                });
            });

        let avail = ui.available_size();
        let (rect, response) = ui.allocate_exact_size(avail, Sense::click_and_drag());
        let camera_moved = handle_viewport_interaction(
            ui,
            rect,
            &response,
            &mut vp,
            self.state,
            self.requested_tab,
        );

        self.state.viewports.insert(view_id, vp.clone());
        if camera_moved {
            self.state.sync_cameras_from(view_id);
        }

        if let Some(mol) = self
            .state
            .project
            .groups
            .get(vp.group_index)
            .and_then(|g| g.active())
        {
            let scene = {
                let base_sig = compute_viewport_scene_sig(self.state, mol, &vp.options);
                if !self.state.surface_ui.dirty
                    && let Some((cached_sig, cached_scene)) = self.state.scene_cache.get(&view_id)
                    && *cached_sig == base_sig
                {
                    Arc::clone(cached_scene)
                } else {
                    let mut raw_scene = {
                        let (dipole, vib_vecs, disp) = self.state.current_dipole_and_vib();
                        RenderScene::from_options(mol, &vp.options, dipole, disp, vib_vecs)
                    };
                    self.state
                        .surface_ui
                        .sync_and_apply_to_scene(&mut raw_scene);
                    let built = Arc::new(raw_scene);
                    let synced_sig = compute_viewport_scene_sig(self.state, mol, &vp.options);
                    self.state
                        .scene_cache
                        .insert(view_id, (synced_sig, Arc::clone(&built)));
                    built
                }
            };

            let bg = vp.options.background_rgb;
            let fog_density = if vp.options.depth_fog {
                vp.options.fog_density
            } else {
                0.0
            };
            let clip_params = [
                if vp.options.clip_enabled { 1.0 } else { 0.0 },
                -vp.options.clip_near,
                -vp.options.clip_far,
                vp.camera.distance,
            ];

            ui.painter().rect_filled(
                rect,
                0.0,
                Color32::from_rgb(
                    (bg[0] * 255.0) as u8,
                    (bg[1] * 255.0) as u8,
                    (bg[2] * 255.0) as u8,
                ),
            );
            ui.painter().add(egui_wgpu::Callback::new_paint_callback(
                rect,
                MoleculeRenderCallback {
                    slot_id: view_id as u64,
                    scene,
                    camera: vp.camera.clone(),
                    viewport_size: [rect.width(), rect.height()],
                    fog_color_density: [bg[0], bg[1], bg[2], fog_density],
                    clip_params,
                },
            ));

            if vp.options.label_mode != AtomLabelMode::None
                || self.state.show_stereochemistry
                || vp.options.show_bond_lengths
            {
                let vp_mat = vp.camera.view_proj_matrix(rect);
                let mut mol_center_2d = rect.center();
                if let Some(sp_c) = ArcballCamera::project_point_with_vp(
                    &vp_mat,
                    Vec3::new(
                        mol.centroid()[0] as f32,
                        mol.centroid()[1] as f32,
                        mol.centroid()[2] as f32,
                    ),
                    rect,
                ) {
                    mol_center_2d = sp_c;
                }

                if vp.options.label_mode != AtomLabelMode::None {
                    let charge_profile =
                        if let ColorScheme::PartialCharge(model) = vp.options.color_scheme {
                            Some(resolve_molecule_charge_profile(
                                mol,
                                model,
                                vp.options.charge_color_range,
                            ))
                        } else {
                            None
                        };
                    for (i, atom) in mol.atoms.iter().enumerate() {
                        if (!vp.options.show_hydrogens && atom.element() == Element::H)
                            || (!vp.options.show_dummy_atoms && atom.kind.is_virtual())
                        {
                            continue;
                        }
                        if let Some(txt) = format_atom_label(atom, i, vp.options.label_mode) {
                            let w = Vec3::new(
                                atom.position[0] as f32,
                                atom.position[1] as f32,
                                atom.position[2] as f32,
                            );
                            if let Some(sp) = ArcballCamera::project_point_with_vp(&vp_mat, w, rect)
                                && rect.contains(sp)
                            {
                                let atom_rgba = if let Some(ref prof) = charge_profile {
                                    diverging_charge_color(prof.charges[i], prof.scale_range)
                                } else {
                                    resolve_atom_color(
                                        atom,
                                        vp.options.color_scheme,
                                        vp.options.charge_color_range,
                                    )
                                };
                                let pal = contrast_label_palette(atom_rgba);
                                let radial = sp - mol_center_2d;
                                let dir_2d = if radial.length_sq() > 9.0 {
                                    radial.normalized()
                                } else {
                                    egui::vec2(0.707, -0.707)
                                };
                                let anchor = sp + dir_2d * 14.0;

                                let fg =
                                    Color32::from_rgb(pal.fg_rgb[0], pal.fg_rgb[1], pal.fg_rgb[2]);
                                let bg = Color32::from_rgba_unmultiplied(
                                    pal.bg_rgb[0],
                                    pal.bg_rgb[1],
                                    pal.bg_rgb[2],
                                    232,
                                );
                                let rim = Color32::from_rgb(
                                    pal.rim_rgb[0],
                                    pal.rim_rgb[1],
                                    pal.rim_rgb[2],
                                );
                                let galley = ui.painter().layout_no_wrap(
                                    txt,
                                    egui::FontId::new(14.5, egui::FontFamily::Proportional),
                                    fg,
                                );
                                let pill_pos = (anchor - galley.size() * 0.5).clamp(
                                    rect.min + egui::vec2(4.0, 4.0),
                                    rect.max - galley.size() - egui::vec2(4.0, 4.0),
                                );
                                let pill_rect = egui::Rect::from_min_size(pill_pos, galley.size())
                                    .expand2(egui::vec2(5.0, 2.0));
                                ui.painter().rect(
                                    pill_rect,
                                    4.0,
                                    bg,
                                    Stroke::new(1.25, rim),
                                    egui::StrokeKind::Outside,
                                );
                                ui.painter()
                                    .galley(pill_pos, std::sync::Arc::clone(&galley), fg);
                                ui.painter()
                                    .galley(pill_pos + egui::vec2(0.55, 0.0), galley, fg);
                            }
                        }
                    }
                }

                if self.state.show_stereochemistry {
                    for (idx, rs) in detect_chiral_centers(mol) {
                        let p = mol.atoms[idx].position;
                        let w = Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32);
                        if let Some(sp) = ArcballCamera::project_point_with_vp(&vp_mat, w, rect)
                            && rect.contains(sp)
                        {
                            let pos = sp + egui::vec2(-14.0, 12.0);
                            let g = ui.painter().layout_no_wrap(
                                format!("({rs})"),
                                egui::FontId::new(13.5, egui::FontFamily::Proportional),
                                Color32::from_rgb(255, 208, 92),
                            );
                            let r_pill = egui::Rect::from_min_size(pos, g.size())
                                .expand2(egui::vec2(4.0, 1.5));
                            ui.painter().rect(
                                r_pill,
                                3.0,
                                Color32::from_rgba_unmultiplied(18, 22, 30, 225),
                                Stroke::new(1.0, Color32::from_rgb(255, 195, 75)),
                                egui::StrokeKind::Outside,
                            );
                            ui.painter().galley(pos, g, Color32::from_rgb(255, 208, 92));
                        }
                    }
                }

                if vp.options.show_bond_lengths {
                    for bond in &mol.bonds {
                        let pa = mol.atoms[bond.a].position;
                        let pb = mol.atoms[bond.b].position;
                        let mid = Vec3::new(
                            ((pa[0] + pb[0]) * 0.5) as f32,
                            ((pa[1] + pb[1]) * 0.5) as f32,
                            ((pa[2] + pb[2]) * 0.5) as f32,
                        );
                        if let Some(sp) = ArcballCamera::project_point_with_vp(&vp_mat, mid, rect)
                            && rect.contains(sp)
                        {
                            let d = distance(pa, pb);
                            let g = ui.painter().layout_no_wrap(
                                format!("{d:.2}"),
                                egui::FontId::monospace(12.0),
                                Color32::from_rgb(175, 232, 255),
                            );
                            let pos = sp - g.size() * 0.5;
                            let r_pill = egui::Rect::from_min_size(pos, g.size())
                                .expand2(egui::vec2(4.0, 1.5));
                            ui.painter().rect_filled(
                                r_pill,
                                3.0,
                                Color32::from_rgba_unmultiplied(12, 16, 24, 215),
                            );
                            ui.painter()
                                .galley(pos, g, Color32::from_rgb(175, 232, 255));
                        }
                    }
                }
            }

            if let ColorScheme::PartialCharge(model) = vp.options.color_scheme {
                let prof =
                    resolve_molecule_charge_profile(mol, model, vp.options.charge_color_range);
                let r = prof.scale_range;
                let source_lbl = if prof.is_estimated {
                    "Partial Charge (Est. Pauling)"
                } else {
                    match model {
                        ChargeModel::Mulliken => "Partial Charge (Mulliken)",
                        ChargeModel::Apt => "Partial Charge (APT)",
                        ChargeModel::Esp => "Partial Charge (ESP)",
                        ChargeModel::Hirshfeld => "Partial Charge (Hirshfeld)",
                        ChargeModel::Nbo => "Partial Charge (NBO)",
                        ChargeModel::Cm5 => "Partial Charge (CM5)",
                        ChargeModel::User => "Partial Charge (User)",
                    }
                };
                let bar_rect = egui::Rect::from_min_size(
                    rect.right_top() + egui::vec2(-168.0, 12.0),
                    egui::vec2(150.0, 14.0),
                );
                let card = egui::Rect::from_min_size(
                    rect.right_top() + egui::vec2(-176.0, 6.0),
                    egui::vec2(166.0, 52.0),
                );
                ui.painter().rect(
                    card,
                    5.0,
                    Color32::from_rgba_unmultiplied(14, 18, 26, 220),
                    Stroke::new(1.0, tokens.border),
                    egui::StrokeKind::Outside,
                );
                ui.painter().text(
                    card.left_top() + egui::vec2(8.0, 4.0),
                    egui::Align2::LEFT_TOP,
                    source_lbl,
                    egui::FontId::proportional(10.5),
                    tokens.text,
                );
                let bar = egui::Rect::from_min_size(
                    bar_rect.left_top() + egui::vec2(0.0, 14.0),
                    egui::vec2(150.0, 12.0),
                );
                for step in 0..30 {
                    let t = -r + (2.0 * r) * (step as f64 / 29.0);
                    let c = diverging_charge_color(t, r);
                    let sub = egui::Rect::from_min_size(
                        egui::pos2(bar.left() + step as f32 * 5.0, bar.top()),
                        egui::vec2(5.0, 12.0),
                    );
                    ui.painter().rect_filled(
                        sub,
                        0.0,
                        Color32::from_rgb(
                            (c[0].clamp(0.0, 1.0) * 255.0) as u8,
                            (c[1].clamp(0.0, 1.0) * 255.0) as u8,
                            (c[2].clamp(0.0, 1.0) * 255.0) as u8,
                        ),
                    );
                }
                ui.painter().text(
                    bar.left_bottom() + egui::vec2(0.0, 2.0),
                    egui::Align2::LEFT_TOP,
                    format!("-{r:.2}      0      +{r:.2}"),
                    egui::FontId::monospace(10.0),
                    tokens.text,
                );
            } else if vp.options.color_scheme == ColorScheme::OniomLayer
                || vp.options.style == DisplayStyle::OniomMixed
            {
                let card = egui::Rect::from_min_size(
                    rect.right_top() + egui::vec2(-188.0, 6.0),
                    egui::vec2(178.0, 66.0),
                );
                ui.painter().rect(
                    card,
                    5.0,
                    Color32::from_rgba_unmultiplied(14, 18, 26, 220),
                    Stroke::new(1.0, tokens.border),
                    egui::StrokeKind::Outside,
                );
                ui.painter().text(
                    card.left_top() + egui::vec2(8.0, 4.0),
                    egui::Align2::LEFT_TOP,
                    "ONIOM Layers",
                    egui::FontId::proportional(11.0),
                    tokens.text,
                );
                for (row, (dot_col, lbl)) in [
                    (Color32::from_rgb(235, 178, 45), "High: Ball & Stick (CPK)"),
                    (Color32::from_rgb(45, 188, 225), "Medium: Tube (Teal)"),
                    (Color32::from_rgb(108, 118, 178), "Low: Wireframe (Indigo)"),
                ]
                .into_iter()
                .enumerate()
                {
                    let y = card.top() + 22.0 + row as f32 * 14.0;
                    ui.painter().circle_filled(
                        egui::pos2(card.left() + 14.0, y + 5.0),
                        4.0,
                        dot_col,
                    );
                    ui.painter().text(
                        egui::pos2(card.left() + 24.0, y),
                        egui::Align2::LEFT_TOP,
                        lbl,
                        egui::FontId::proportional(10.5),
                        tokens.text_muted,
                    );
                }
            }

            // Crisp Selection Outlines painted AFTER the 3D scene pass so background fill never occludes them
            if self.state.tool_mode == ToolMode::SelectRubberband
                && let (Some(p0), Some(p1)) =
                    (self.state.rubberband_start, self.state.rubberband_current)
            {
                let sel_rect = egui::Rect::from_two_pos(p0, p1).intersect(rect);
                if sel_rect.width() > 2.0 || sel_rect.height() > 2.0 {
                    let ov = ui.painter().with_clip_rect(rect);
                    let accent = tokens.text_accent;
                    let fill =
                        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 34);
                    ov.rect_filled(sel_rect, 2.0, fill);
                    paint_dashed_rect(&ov, sel_rect, Stroke::new(1.5, accent), 6.0, 4.0);

                    // Solid corner L-brackets for sharp CAD/IDE marquee readability
                    let tk = 8.0_f32
                        .min(sel_rect.width() * 0.45)
                        .min(sel_rect.height() * 0.45);
                    let corner_stroke = Stroke::new(2.0, Color32::from_rgb(160, 225, 255));
                    for &(cx, sx) in &[(sel_rect.min.x, 1.0), (sel_rect.max.x, -1.0)] {
                        for &(cy, sy) in &[(sel_rect.min.y, 1.0), (sel_rect.max.y, -1.0)] {
                            let c = egui::pos2(cx, cy);
                            ov.line_segment([c, c + egui::vec2(tk * sx, 0.0)], corner_stroke);
                            ov.line_segment([c, c + egui::vec2(0.0, tk * sy)], corner_stroke);
                        }
                    }

                    // Live projected highlight rings on atoms inside the marquee box
                    let mut hit_count = 0usize;
                    for atom in &mol.atoms {
                        let w = Vec3::new(
                            atom.position[0] as f32,
                            atom.position[1] as f32,
                            atom.position[2] as f32,
                        );
                        if let Some(sp) = vp.camera.project_to_screen(w, rect)
                            && sel_rect.contains(sp)
                        {
                            hit_count += 1;
                            ov.circle_stroke(sp, 9.0, Stroke::new(1.5, tokens.status_success));
                        }
                    }

                    let badge_pos = (sel_rect.left_top() + egui::vec2(4.0, -18.0)).clamp(
                        rect.min + egui::vec2(4.0, 4.0),
                        rect.max - egui::vec2(110.0, 20.0),
                    );
                    let badge_rect = egui::Rect::from_min_size(badge_pos, egui::vec2(96.0, 16.0));
                    ov.rect_filled(
                        badge_rect,
                        4.0,
                        Color32::from_rgba_unmultiplied(15, 20, 30, 210),
                    );
                    ov.rect_stroke(
                        badge_rect,
                        4.0,
                        Stroke::new(1.0, accent),
                        egui::StrokeKind::Inside,
                    );
                    ov.text(
                        badge_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        format!("Box: {hit_count} atoms"),
                        egui::FontId::monospace(10.0),
                        Color32::WHITE,
                    );
                }
            } else if self.state.tool_mode == ToolMode::SelectBrush
                && let Some(bpos) = self.state.brush_cursor
                && rect.contains(bpos)
            {
                let ov = ui.painter().with_clip_rect(rect);
                ov.circle_filled(
                    bpos,
                    24.0,
                    Color32::from_rgba_unmultiplied(110, 225, 160, 24),
                );
                ov.circle_stroke(bpos, 24.0, Stroke::new(1.5, tokens.status_success));
            }

            // Crisp 3D XYZ Orientation Triad Gizmo in bottom-right of Main View
            paint_orientation_triad(ui, rect, &vp.camera, &tokens);
            ui.painter().rect_stroke(
                rect,
                0.0,
                Stroke::new(1.0, tokens.border_variant),
                egui::StrokeKind::Inside,
            );

            if self.state.prefs.workspace_layout.show_floating_hud {
                // Bottom-left translucent Zed Selection / Inquire Telemetry HUD
                let sel: Vec<usize> = mol.selection.atoms.iter().copied().collect();
                let readout = match sel.as_slice() {
                    [a] => format!(
                        "Atom {}: {} ({:.3}, {:.3}, {:.3}) Å",
                        a + 1,
                        mol.atoms[*a].kind.symbol(),
                        mol.atoms[*a].position[0],
                        mol.atoms[*a].position[1],
                        mol.atoms[*a].position[2]
                    ),
                    [a, b] => format!(
                        "Bond ({}-{}): {:.4} Å",
                        a + 1,
                        b + 1,
                        distance(mol.atoms[*a].position, mol.atoms[*b].position)
                    ),
                    [a, b, c] => format!(
                        "Angle ({}-{}-{}): {:.2}°",
                        a + 1,
                        b + 1,
                        c + 1,
                        angle_deg(
                            mol.atoms[*a].position,
                            mol.atoms[*b].position,
                            mol.atoms[*c].position
                        )
                        .unwrap_or(0.0)
                    ),
                    [a, b, c, d] => format!(
                        "Dihedral ({}-{}-{}-{}): {:.2}°",
                        a + 1,
                        b + 1,
                        c + 1,
                        d + 1,
                        dihedral_deg(
                            mol.atoms[*a].position,
                            mol.atoms[*b].position,
                            mol.atoms[*c].position,
                            mol.atoms[*d].position
                        )
                        .unwrap_or(0.0)
                    ),
                    [] => format!("{} atoms · {} bonds", mol.atoms.len(), mol.bonds.len()),
                    many => format!("{} atoms selected", many.len()),
                };

                egui::Area::new(egui::Id::unique(("vp_hud_telemetry", view_id)))
                    .order(egui::Order::Middle)
                    .pivot(egui::Align2::LEFT_BOTTOM)
                    .fixed_pos(rect.left_bottom() + egui::vec2(10.0, -10.0))
                    .constrain_to(rect.shrink(4.0))
                    .show(ui.ctx(), |ui| {
                        hud_card_frame(&tokens).show(ui, |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(readout)
                                        .monospace()
                                        .size(11.5)
                                        .color(tokens.text),
                                )
                                .extend(),
                            );
                        });
                    });

                // Top-left floating SmartSlide Pill when 2..=4 atoms are selected
                draw_smart_slide_hud(
                    self.state,
                    ui.ctx(),
                    view_id,
                    rect.min + egui::vec2(10.0, 10.0),
                    &tokens,
                );
            }
        }
    }
}

fn paint_orientation_triad(
    ui: &mut Ui,
    viewport_rect: egui::Rect,
    camera: &ArcballCamera,
    tokens: &ZedTokens,
) {
    if viewport_rect.width() < 120.0 || viewport_rect.height() < 120.0 {
        return;
    }
    let center = viewport_rect.right_bottom() + egui::vec2(-38.0, -38.0);
    let painter = ui.painter().with_clip_rect(viewport_rect);
    painter.circle_filled(
        center,
        28.0,
        Color32::from_rgba_unmultiplied(
            tokens.background.r(),
            tokens.background.g(),
            tokens.background.b(),
            165,
        ),
    );
    painter.circle_stroke(center, 28.0, Stroke::new(1.0, tokens.border_variant));

    let inv_rot = camera.orientation.conjugate();
    let arm = 21.0_f32;
    let mut axes = [
        ("X", Vec3::X, Color32::from_rgb(235, 95, 95)),
        ("Y", Vec3::Y, Color32::from_rgb(110, 215, 115)),
        ("Z", Vec3::Z, Color32::from_rgb(95, 165, 245)),
    ];
    axes.sort_by(|a, b| {
        let za = (inv_rot * a.1).z;
        let zb = (inv_rot * b.1).z;
        za.total_cmp(&zb)
    });
    for (lbl, dir, col) in axes {
        let v = inv_rot * dir;
        let end = center + egui::vec2(v.x * arm, -v.y * arm);
        painter.line_segment([center, end], Stroke::new(1.8, col));
        painter.circle_filled(end, 2.5, col);
        let txt_pos = center + egui::vec2(v.x * (arm + 7.0), -v.y * (arm + 7.0));
        painter.text(
            txt_pos,
            egui::Align2::CENTER_CENTER,
            lbl,
            egui::FontId::monospace(9.5),
            col,
        );
    }
}

fn paint_dashed_rect(
    painter: &egui::Painter,
    rect: egui::Rect,
    stroke: Stroke,
    dash: f32,
    gap: f32,
) {
    let corners = [
        (rect.left_top(), rect.right_top()),
        (rect.right_top(), rect.right_bottom()),
        (rect.right_bottom(), rect.left_bottom()),
        (rect.left_bottom(), rect.left_top()),
    ];
    let step = (dash + gap).max(1.0);
    for (a, b) in corners {
        let delta = b - a;
        let len = delta.length();
        if len < 0.5 {
            continue;
        }
        let dir = delta / len;
        let mut t = 0.0_f32;
        while t < len {
            let t_end = (t + dash).min(len);
            painter.line_segment([a + dir * t, a + dir * t_end], stroke);
            t += step;
        }
    }
}

fn draw_smart_slide_hud(
    state: &mut WorkbenchState,
    ctx: &egui::Context,
    view_id: usize,
    pos: egui::Pos2,
    tokens: &ZedTokens,
) {
    let Some(mol_snapshot) = state.active_molecule().cloned() else {
        return;
    };
    let sel: Vec<usize> = mol_snapshot.selection.atoms.iter().copied().collect();
    if !(2..=4).contains(&sel.len()) {
        state.smart_slide.dragging_snapshot = None;
        return;
    }

    let current_val = match sel.as_slice() {
        [a, b] => distance(
            mol_snapshot.atoms[*a].position,
            mol_snapshot.atoms[*b].position,
        ),
        [a, b, c] => angle_deg(
            mol_snapshot.atoms[*a].position,
            mol_snapshot.atoms[*b].position,
            mol_snapshot.atoms[*c].position,
        )
        .unwrap_or(109.5),
        [a, b, c, d] => dihedral_deg(
            mol_snapshot.atoms[*a].position,
            mol_snapshot.atoms[*b].position,
            mol_snapshot.atoms[*c].position,
            mol_snapshot.atoms[*d].position,
        )
        .unwrap_or(0.0),
        _ => return,
    };

    if state.smart_slide.dragging_snapshot.is_none() {
        state.smart_slide.active_value = current_val;
    }

    let mut slider_resp_opt = None;
    let mut bond_order_change: Option<Option<BondOrder>> = None;

    egui::Area::new(egui::Id::unique(("vp_smart_slide_hud", view_id)))
        .order(egui::Order::Middle)
        .fixed_pos(pos)
        .constrain_to(ctx.content_rect())
        .show(ctx, |ui| {
            hud_card_frame(tokens).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("SmartSlide")
                            .small()
                            .strong()
                            .color(tokens.text_accent),
                    );
                    let r_mg = ui.checkbox(&mut state.smart_slide.move_group, "Move Group");
                    with_tip(&r_mg, ui, HelpTopic::SmartSlideModify, &mut state.help_ui);

                    let resp = match sel.len() {
                        2 => ui.add(
                            egui::Slider::new(&mut state.smart_slide.active_value, 0.5..=5.0)
                                .suffix(" Å"),
                        ),
                        3 => ui.add(
                            egui::Slider::new(&mut state.smart_slide.active_value, 5.0..=179.5)
                                .suffix(" °"),
                        ),
                        _ => ui.add(
                            egui::Slider::new(&mut state.smart_slide.active_value, -180.0..=180.0)
                                .suffix(" °"),
                        ),
                    };
                    with_tip(&resp, ui, HelpTopic::SmartSlideModify, &mut state.help_ui);
                    slider_resp_opt = Some(resp);

                    if sel.len() == 2 {
                        ui.separator();
                        if ui.small_button("1").clicked() {
                            bond_order_change = Some(Some(BondOrder::Single));
                        }
                        if ui.small_button("2").clicked() {
                            bond_order_change = Some(Some(BondOrder::Double));
                        }
                        if ui.small_button("3").clicked() {
                            bond_order_change = Some(Some(BondOrder::Triple));
                        }
                        if ui.small_button("Ar").clicked() {
                            bond_order_change = Some(Some(BondOrder::Aromatic));
                        }
                        if ui.small_button("Del").clicked() {
                            bond_order_change = Some(None);
                        }
                    }
                });
            });
        });

    if let Some(new_order) = bond_order_change {
        let active_idx = state.project.active_group_index;
        if let Some(group) = state.project.groups.get_mut(active_idx) {
            let _ = state.history.execute(
                Box::new(SetBondCommand::new(sel[0], sel[1], new_order)),
                group,
            );
        }
    }

    if let Some(resp) = slider_resp_opt {
        if resp.drag_started() {
            state.smart_slide.dragging_snapshot = Some(mol_snapshot.clone());
        }
        if resp.changed() {
            let move_grp = state.smart_slide.move_group;
            let target_val = state.smart_slide.active_value;
            if let Some(mol) = state.active_molecule_mut() {
                match sel.as_slice() {
                    [a, b] => {
                        let _ =
                            molecular_geometry::set_bond_length(mol, *a, *b, target_val, move_grp);
                    }
                    [a, b, c] => {
                        let _ = molecular_geometry::set_valence_angle(
                            mol, *a, *b, *c, target_val, move_grp,
                        );
                    }
                    [a, b, c, d] => {
                        let _ = molecular_geometry::set_dihedral_angle(
                            mol, *a, *b, *c, *d, target_val, move_grp,
                        );
                    }
                    _ => {}
                }
            }
        }
        if resp.drag_stopped()
            && let (Some(prev), Some(next)) = (
                state.smart_slide.dragging_snapshot.take(),
                state.active_molecule().cloned(),
            )
        {
            if let Some(mol) = state.active_molecule_mut() {
                *mol = prev;
            }
            state.apply_molecule_edit("SmartSlide Geometry", next);
        }
    }
}

fn draw_builder_panel(state: &mut WorkbenchState, ui: &mut Ui) {
    let tokens = state.theme_tokens.clone();
    let card_frame = || {
        Frame::new()
            .fill(tokens.elevated_surface_bg)
            .stroke(Stroke::new(1.0, tokens.border))
            .corner_radius(egui::CornerRadius::same(6))
            .inner_margin(Margin::same(8))
    };

    egui::ScrollArea::vertical()
        .id_salt("builder_panel_vscroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Top strip card: Category selector + Capture Custom + Active Molecule Group
            card_frame()
                .inner_margin(Margin::symmetric(10, 7))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(6.0, 5.0);
                        for (cat, icon, lbl) in [
                            (FragmentCategory::ElementHybrid, Icon::PeriodicTable, "Elements"),
                            (FragmentCategory::Ring, Icon::Clean, "Rings"),
                            (FragmentCategory::RGroup, Icon::Rebond, "R-Groups"),
                            (FragmentCategory::Biological, Icon::Symmetrize, "Bio"),
                            (FragmentCategory::Custom, Icon::BuildAtom, "Custom"),
                        ] {
                            let selected = state.active_category == cat;
                            let r = zed_icon_pill(ui, &tokens, selected, icon, lbl);
                            with_tip(&r, ui, HelpTopic::BuilderFragments, &mut state.help_ui);
                            if r.clicked() && !selected {
                                state.active_category = cat;
                                state.armed_custom_fragment = None;
                                if let Some(first_idx) =
                                    state.templates.iter().position(|t| t.category == cat)
                                {
                                    state.active_template_idx = first_idx;
                                }
                                if cat == FragmentCategory::ElementHybrid {
                                    let tpl = periodic_table_ui::build_element_geometry_template(
                                        state.periodic_selection,
                                        state.periodic_coord,
                                    );
                                    state.armed_custom_fragment = Some(tpl);
                                }
                            }
                        }
                        let r_cap = zed_icon_pill(ui, &tokens, false, Icon::BuildAtom, "+ Custom");
                        with_tip(&r_cap, ui, HelpTopic::CustomFragment, &mut state.help_ui);
                        if r_cap.clicked() {
                            state.capture_custom_fragment();
                        }
                        ui.separator();
                        let active_grp_name = state
                            .active_group()
                            .map(|g| format!("G{}: {}", state.project.active_group_index + 1, g.name))
                            .unwrap_or_else(|| "Group".into());
                        egui::ComboBox::from_id_salt("builder_group_select")
                            .selected_text(active_grp_name)
                            .show_ui(ui, |ui| {
                                for i in 0..state.project.groups.len() {
                                    let name = format!("G{}: {}", i + 1, state.project.groups[i].name);
                                    if ui
                                        .selectable_label(i == state.project.active_group_index, name)
                                        .clicked()
                                    {
                                        state.project.active_group_index = i;
                                        state.fit_all_cameras();
                                    }
                                }
                            });
                    });
                });

            ui.add_space(6.0);

            let cat = state.active_category;
            let avail_w = ui.available_width();

            let draw_primary_selector = |ui: &mut Ui, state: &mut WorkbenchState, tokens: &ZedTokens| {
                card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if cat == FragmentCategory::ElementHybrid {
                        if let Some(tpl) = periodic_table_ui::draw_periodic_table_grid(
                            ui,
                            &mut state.periodic_selection,
                            &mut state.periodic_coord,
                            &mut state.help_ui,
                            tokens,
                        ) {
                            state.tool_mode = ToolMode::BuildFragment;
                            state.status_message = format!(
                                "Armed '{}' - click atom to graft or empty space to place",
                                tpl.name
                            );
                            state.armed_custom_fragment = Some(tpl);
                        }
                    } else {
                        ui.label(
                            RichText::new("Available Templates")
                                .strong()
                                .small()
                                .color(tokens.text),
                        );
                        ui.add_space(4.0);
                        let mut any_in_cat = false;
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(5.0, 5.0);
                            for (idx, tpl) in state.templates.iter().enumerate() {
                                if tpl.category != cat {
                                    continue;
                                }
                                any_in_cat = true;
                                let selected = state.armed_custom_fragment.is_none()
                                    && state.active_template_idx == idx
                                    && state.tool_mode == ToolMode::BuildFragment;
                                let r = ui.add(
                                    egui::Button::new(
                                        RichText::new(&tpl.name)
                                            .small()
                                            .color(if selected { tokens.text } else { tokens.text_muted }),
                                    )
                                    .fill(if selected {
                                        tokens.border_selected
                                    } else {
                                        tokens.element_bg
                                    })
                                    .stroke(Stroke::new(
                                        1.0,
                                        if selected {
                                            tokens.border_focused
                                        } else {
                                            tokens.border_variant
                                        },
                                    ))
                                    .corner_radius(egui::CornerRadius::same(4)),
                                );
                                with_tip(&r, ui, HelpTopic::ToolBuildFragment, &mut state.help_ui);
                                if r.clicked() {
                                    state.armed_custom_fragment = None;
                                    state.active_template_idx = idx;
                                    state.tool_mode = ToolMode::BuildFragment;
                                    state.status_message = format!(
                                        "Armed '{}' - click atom to graft or empty space to place",
                                        tpl.name
                                    );
                                }
                            }
                            if !any_in_cat {
                                ui.label(
                                    RichText::new(
                                        "No custom fragments captured yet. Click '+ Custom' above.",
                                    )
                                    .small()
                                    .color(tokens.text_muted),
                                );
                            }
                        });
                    }
                });
            };

            let draw_coord_card = |ui: &mut Ui, state: &mut WorkbenchState, tokens: &ZedTokens| {
                card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if let Some(tpl) = periodic_table_ui::draw_periodic_coord_cards(
                        ui,
                        &mut state.periodic_selection,
                        &mut state.periodic_coord,
                        &mut state.help_ui,
                        tokens,
                    ) {
                        state.tool_mode = ToolMode::BuildFragment;
                        state.status_message = format!(
                            "Armed '{}' - click atom to graft or empty space to place",
                            tpl.name
                        );
                        state.armed_custom_fragment = Some(tpl);
                    }
                });
            };

            let draw_preview_card = |ui: &mut Ui, state: &mut WorkbenchState| {
                card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    draw_builder_fragment_preview(ui, state);
                    if let Some(group) = state.active_group_mut()
                        && group.frames.len() > 1
                    {
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "Frame {}/{}",
                                    group.active_frame + 1,
                                    group.frames.len()
                                ))
                                .small(),
                            );
                            let max_idx = group.frames.len() - 1;
                            ui.add(egui::Slider::new(&mut group.active_frame, 0..=max_idx));
                        });
                    }
                });
            };

            let draw_actions_card = |ui: &mut Ui, state: &mut WorkbenchState| {
                card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    draw_compact_structure_actions(state, ui);
                });
            };

            if avail_w >= 1080.0 {
                // Wide / Fullscreen layout: balanced 2-column workspace (Table+Frags on left, 3D Preview+Actions sidebar on right)
                let sidebar_w = (avail_w * 0.31).clamp(300.0, 390.0);
                let main_w = (avail_w - sidebar_w - 8.0).max(620.0);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.vertical(|ui| {
                        ui.set_width(main_w);
                        ui.set_max_width(main_w);
                        draw_primary_selector(ui, state, &tokens);
                        if cat == FragmentCategory::ElementHybrid {
                            ui.add_space(6.0);
                            draw_coord_card(ui, state, &tokens);
                        }
                    });
                    ui.vertical(|ui| {
                        ui.set_width(sidebar_w);
                        ui.set_max_width(sidebar_w);
                        draw_preview_card(ui, state);
                        ui.add_space(6.0);
                        draw_actions_card(ui, state);
                    });
                });
            } else if avail_w >= 680.0 {
                // Standard windowed layout: Periodic Table / Library on top, strictly bounded 2-col bottom (Frags+Actions | 3D Preview)
                draw_primary_selector(ui, state, &tokens);
                ui.add_space(6.0);
                let right_w = (avail_w * 0.34).clamp(220.0, 300.0);
                let left_w = (avail_w - right_w - 8.0).max(260.0);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.vertical(|ui| {
                        ui.set_width(left_w);
                        ui.set_max_width(left_w);
                        if cat == FragmentCategory::ElementHybrid {
                            draw_coord_card(ui, state, &tokens);
                            ui.add_space(6.0);
                        }
                        draw_actions_card(ui, state);
                    });
                    ui.vertical(|ui| {
                        ui.set_width(right_w);
                        ui.set_max_width(right_w);
                        draw_preview_card(ui, state);
                    });
                });
            } else {
                // Compact / narrow / minimized window layout: clean full-width stack with zero clipping
                draw_primary_selector(ui, state, &tokens);
                ui.add_space(6.0);
                if cat == FragmentCategory::ElementHybrid {
                    draw_coord_card(ui, state, &tokens);
                    ui.add_space(6.0);
                }
                draw_preview_card(ui, state);
                ui.add_space(6.0);
                draw_actions_card(ui, state);
            }
        });
}

fn draw_compact_structure_actions(state: &mut WorkbenchState, ui: &mut Ui) {
    let tokens = state.theme_tokens.clone();
    ui.label(
        RichText::new("Structure Actions")
            .strong()
            .small()
            .color(tokens.text),
    );
    ui.add_space(4.0);

    let avail = ui.available_width();
    let cols = ((avail + 5.0) / 112.0).floor().clamp(2.0, 4.0) as usize;
    let cell_w = ((avail - (cols as f32 - 1.0) * 5.0) / cols as f32).max(84.0);

    #[derive(Clone, Copy)]
    enum BuilderAction {
        ValenceH,
        Clean,
        Rebond,
        Symmetrize,
        Reorient,
        CentroidX,
        Invert,
        Newman,
    }

    let items = [
        (
            Icon::AddH,
            "+ Valence H",
            HelpTopic::AddValence,
            BuilderAction::ValenceH,
        ),
        (
            Icon::Clean,
            "Clean",
            HelpTopic::CleanStructure,
            BuilderAction::Clean,
        ),
        (
            Icon::Rebond,
            "Rebond",
            HelpTopic::RebondAndWeakBonds,
            BuilderAction::Rebond,
        ),
        (
            Icon::Symmetrize,
            "Symmetrize",
            HelpTopic::ReorientAndSymmetrize,
            BuilderAction::Symmetrize,
        ),
        (
            Icon::Orbit,
            "Reorient",
            HelpTopic::ReorientAndSymmetrize,
            BuilderAction::Reorient,
        ),
        (
            Icon::SelectClick,
            "Centroid X",
            HelpTopic::PlaceAtCentroid,
            BuilderAction::CentroidX,
        ),
        (
            Icon::Delete,
            "Invert",
            HelpTopic::DeleteAndInvertAtom,
            BuilderAction::Invert,
        ),
        (
            Icon::Orbit,
            "Newman",
            HelpTopic::NewmanProjection,
            BuilderAction::Newman,
        ),
    ];

    let mut triggered: Option<BuilderAction> = None;
    egui::Grid::new("builder_structure_actions_grid")
        .spacing([5.0, 5.0])
        .min_col_width(cell_w)
        .show(ui, |ui| {
            for (idx, (icon, label, topic, act)) in items.iter().enumerate() {
                ui.allocate_ui_with_layout(
                    egui::vec2(cell_w, 26.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        let r = Frame::new()
                            .fill(tokens.element_bg)
                            .stroke(Stroke::new(1.0, tokens.border_variant))
                            .corner_radius(egui::CornerRadius::same(4))
                            .inner_margin(Margin::symmetric(7, 4))
                            .show(ui, |ui| {
                                ui.set_width((cell_w - 16.0).max(60.0));
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 5.0;
                                    let (ir, _) = ui.allocate_exact_size(
                                        egui::vec2(12.0, 12.0),
                                        Sense::hover(),
                                    );
                                    paint_icon(ui.painter(), ir, *icon, tokens.text_accent);
                                    ui.label(RichText::new(*label).small().color(tokens.text));
                                });
                            })
                            .response
                            .interact(Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if r.hovered() {
                            ui.painter().rect_stroke(
                                r.rect,
                                4.0,
                                Stroke::new(1.0, tokens.border_focused),
                                egui::StrokeKind::Inside,
                            );
                        }
                        with_tip(&r, ui, *topic, &mut state.help_ui);
                        if r.clicked() {
                            triggered = Some(*act);
                        }
                    },
                );
                if (idx + 1) % cols == 0 {
                    ui.end_row();
                }
            }
        });

    if let Some(act) = triggered {
        match act {
            BuilderAction::ValenceH => state.add_valence_active(),
            BuilderAction::Clean => state.clean_active(),
            BuilderAction::Rebond => state.rebond_active(),
            BuilderAction::Symmetrize => {
                if let Some(mut next) = state.active_molecule().cloned() {
                    let pg = symmetrize_molecule(&mut next, SymmetryTolerance::Loose);
                    state.apply_molecule_edit(&format!("Symmetrize ({})", pg.symbol), next);
                }
            }
            BuilderAction::Reorient => {
                if let Some(mut next) = state.active_molecule().cloned() {
                    reorient_principal_axes(&mut next);
                    state.apply_molecule_edit("Reorient Principal Axes", next);
                }
            }
            BuilderAction::CentroidX => {
                if let Some(mut next) = state.active_molecule().cloned() {
                    let sel: Vec<usize> = next.selection.atoms.iter().copied().collect();
                    place_centroid_dummy(&mut next, &sel);
                    state.apply_molecule_edit("Place Centroid Dummy", next);
                }
            }
            BuilderAction::Invert => {
                if let Some(mut next) = state.active_molecule().cloned() {
                    let sel: Vec<usize> = next.selection.atoms.iter().copied().collect();
                    invert_atoms(&mut next, &sel);
                    state.apply_molecule_edit("Invert Coordinates", next);
                }
            }
            BuilderAction::Newman => state.align_newman_projection(),
        }
    }
}

fn draw_inspector_panel(state: &mut WorkbenchState, ui: &mut Ui) {
    let active_idx = state.project.active_group_index;
    let Some(mol) = state
        .project
        .groups
        .get(active_idx)
        .and_then(|g| g.active())
    else {
        return;
    };
    ui.heading(&mol.title);
    ui.label(format!(
        "Atoms: {} | Bonds: {} | Electrons: {}",
        mol.atoms.len(),
        mol.bonds.len(),
        mol.electron_count()
    ));
    ui.label(format!(
        "Charge: {} | Multiplicity: {} ({})",
        mol.charge,
        mol.multiplicity,
        if mol.is_spin_multiplicity_valid() {
            "valid parity"
        } else {
            "INVALID spin parity"
        }
    ));
    if let Some(e) = mol.metadata.energy_hartree {
        ui.label(format!("Energy: {e:.8} Hartree"));
    }
    if let Some(cube) = &state.active_cube {
        let (lo, hi) = cube.min_max();
        ui.separator();
        ui.strong("Volumetric Cube");
        ui.label(format!(
            "Grid: {} x {} x {} | Range: [{lo:.3e}, {hi:.3e}]",
            cube.dimensions[0], cube.dimensions[1], cube.dimensions[2]
        ));
    }
    if let Some(fchk) = &state.active_fchk {
        ui.separator();
        ui.strong("FCHK Orbitals");
        ui.label(format!(
            "Basis: {} | Alpha MOs: {} | Occ: {}",
            fchk.num_basis_functions,
            fchk.alpha_orbital_energies_ha.len(),
            fchk.num_alpha
        ));
    }
    ui.separator();
    ui.strong("Gaussian Input (.gjf) Route & Preview");
    ui.text_edit_singleline(&mut state.route_draft);
    let mut gjf_h = std::collections::hash_map::DefaultHasher::new();
    molecule_scene_fingerprint(mol).hash(&mut gjf_h);
    state.route_draft.hash(&mut gjf_h);
    let gjf_sig = gjf_h.finish();
    if state
        .inspector_gjf_cache
        .as_ref()
        .is_none_or(|(s, _)| *s != gjf_sig)
    {
        let preview = write_gjf(&Link0Directives::default(), &state.route_draft, mol, "");
        state.inspector_gjf_cache = Some((gjf_sig, preview));
    }
    let preview = &state.inspector_gjf_cache.as_ref().unwrap().1;
    egui::ScrollArea::vertical()
        .max_height(240.0)
        .show(ui, |ui| {
            ui.monospace(preview);
        });
}

fn parse_hotkey_spec(spec: &str) -> Option<(bool, bool, bool, egui::Key)> {
    let mut need_ctrl = false;
    let mut need_shift = false;
    let mut need_alt = false;
    let mut key_tok: Option<&str> = None;
    for part in spec.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        if part.eq_ignore_ascii_case("Ctrl") || part.eq_ignore_ascii_case("Cmd") {
            need_ctrl = true;
        } else if part.eq_ignore_ascii_case("Shift") {
            need_shift = true;
        } else if part.eq_ignore_ascii_case("Alt") {
            need_alt = true;
        } else {
            key_tok = Some(part);
        }
    }
    let key = egui::Key::from_name(key_tok?)?;
    Some((need_ctrl, need_shift, need_alt, key))
}

fn matches_hotkey(i: &egui::InputState, spec: &str) -> bool {
    let Some((need_ctrl, need_shift, need_alt, key)) = parse_hotkey_spec(spec) else {
        return false;
    };
    let has_ctrl = i.modifiers.ctrl || i.modifiers.command;
    has_ctrl == need_ctrl
        && i.modifiers.shift == need_shift
        && i.modifiers.alt == need_alt
        && i.key_pressed(key)
}

#[cfg(test)]
mod hotkey_tests {
    use super::*;

    #[test]
    fn parses_custom_keymap_specs() {
        assert_eq!(
            parse_hotkey_spec("F5"),
            Some((false, false, false, egui::Key::F5))
        );
        assert_eq!(
            parse_hotkey_spec("Ctrl+G"),
            Some((true, false, false, egui::Key::G))
        );
        assert_eq!(
            parse_hotkey_spec("Ctrl+Shift+A"),
            Some((true, true, false, egui::Key::A))
        );
        assert_eq!(
            parse_hotkey_spec("Alt+T"),
            Some((false, false, true, egui::Key::T))
        );
    }
}
