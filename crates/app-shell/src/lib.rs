//! Main dockable desktop workbench shell (`WorkbenchApp`) implementing GaussView 6 workflows,
//! mouse bindings, rich hover tooltips with tutorial links, and 3D scientific/graph rendering.

pub mod calc_setup_ui;
pub mod editors;
pub mod graph_3d_ui;
pub mod help_system;
pub mod jobs_ui;
pub mod menu_bar;
pub mod mo_editor_ui;
pub mod periodic_table_ui;
pub mod prefs_ui;
pub mod results_views_ui;
pub mod spectra_ui;
pub mod surfaces_ui;
pub mod viewport_input;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use calc_setup_ui::{CalcSetupUiState, draw_calc_setup};
use editors::{EditorUiState, draw_structure_editors};
use egui::{Color32, RichText, Sense, Ui};
use egui_dock::{DockArea, DockState, NodeIndex, Style, TabViewer};
use external_engine_adapter::run_formchk;
use gaussian_io::{Link0Directives, load_gjf_file, write_gjf};
use gaussian_output_parser::{FchkData, GaussianLogData, parse_fchk_file, parse_log_file};
use glam::{Quat, Vec3};
use graph_3d_ui::{Graph3DUiState, draw_3d_results_graph};
use help_system::{HelpTopic, HelpUiState, draw_help_tutorial_panel, render_sticky_tooltip, with_tip};
use image_export::{render_scene_rgba_with_device, save_rgba_png};
use job_manager::JobManager;
use jobs_ui::{JobsUiState, draw_current_jobs_and_prefs};
use mo_editor_ui::{MoEditorUiState, draw_mo_editor};
use periodic_table_ui::{CoordinationKind, PeriodicSelection, draw_periodic_table_selector};
use molecular_geometry::{
    SymmetryTolerance, angle_deg, clean_structure, detect_chiral_centers, dihedral_deg, distance,
    rebond, reorient_principal_axes, symmetrize_molecule,
};
use molecular_renderer::{ArcballCamera, MoleculeRenderCallback, MoleculeRendererResources, RenderScene};
use molecular_visualization::{
    AtomLabelMode, ColorScheme, DisplayOptions, diverging_charge_color, format_atom_label,
};
use molecule_builder::{
    FragmentCategory, FragmentTemplate, add_valence_hydrogens, built_in_templates, invert_atoms,
    place_centroid_dummy, place_fragment,
};
use molecule_core::Element;
use molecule_editor::{ReplaceMoleculeCommand, SetBondCommand, UndoHistory};
use molecule_model::{BondOrder, ChargeModel, Molecule, MoleculeGroup};
use preferences::{AppPreferences, DisplayStyle};
use prefs_ui::{PrefsUiState, draw_preferences_panel};
use project_manager::WorkbenchProject;
use results_views_ui::{draw_builder_fragment_preview, draw_molecule_group_table, draw_view_file_panel};
use spectra_ui::{SpectraUiState, draw_results_and_spectra};
use structure_io::load_structure_file;
use surfaces_ui::{SurfaceUiState, draw_surfaces_panel};
use tracing::{error, info};
use viewport_input::handle_viewport_interaction;
use volumetric_data::VolumetricGrid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolMode {
    ViewOrbit,
    SelectClick,
    SelectRubberband,
    SelectBrush,
    Inquire,
    BuildFragment,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DockTab {
    Viewport3D(usize),
    BuilderPalette,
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
            camera,
            options: DisplayOptions::default(),
            linked: true,
        }
    }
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
    pub armed_custom_fragment: Option<FragmentTemplate>,
    pub periodic_selection: PeriodicSelection,
    pub periodic_coord: CoordinationKind,
    pub context_atom: Option<usize>,
    pub clipboard: Option<Molecule>,
    pub show_stereochemistry: bool,
    pub show_builder_preview: bool,
    pub rubberband_start: Option<egui::Pos2>,
    pub alt_drag_snapshot: Option<Molecule>,
    pub last_opened_path: Option<PathBuf>,
    pub file_viewer_text: String,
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
        project.groups.push(MoleculeGroup::new(1, "Starter", starter));

        let cfg_path = AppPreferences::default_config_path();
        let prefs = AppPreferences::load_from_file(&cfg_path).unwrap_or_default();

        let mut vp1 = ViewportState::new(1);
        vp1.options.background_rgb = prefs.display.background_rgb;
        vp1.options.style = prefs.display.default_style;
        vp1.options.show_hydrogens = prefs.display.show_hydrogens;
        vp1.options.show_dummy_atoms = prefs.display.show_dummy_atoms;
        vp1.options.depth_fog = prefs.display.depth_cue_fog;
        vp1.camera.perspective = prefs.display.perspective;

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
            status_message: "Ready (Hover any control -> F1 for Details & Tutorials)".to_string(),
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
            calc_setup_ui: CalcSetupUiState::default(),
            jobs_ui: JobsUiState::default(),
            job_manager: JobManager::new(),
            prefs_ui: PrefsUiState::default(),
            help_ui: HelpUiState::default(),
            graph_3d_ui: Graph3DUiState::default(),
            armed_custom_fragment: None,
            periodic_selection: PeriodicSelection::Element(6),
            periodic_coord: CoordinationKind::TetrahedralSp3,
            context_atom: None,
            clipboard: None,
            show_stereochemistry: false,
            show_builder_preview: true,
            rubberband_start: None,
            alt_drag_snapshot: None,
            last_opened_path: None,
            file_viewer_text: String::new(),
            export_transparent: false,
            export_width: 2560,
            export_height: 1440,
        }
    }
}

impl WorkbenchState {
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
                    "pdb", "cif", "mol2", "ml2", "mol", "sdf", "gvos",
                ],
            )
            .pick_file()
        {
            self.open_path(&path);
        }
    }

    pub fn save_gjf_dialog(&mut self) {
        if let Some(group) = self.active_group()
            && let Some(path) = rfd::FileDialog::new().set_file_name("job.gjf").save_file()
        {
            let content = self.calc_setup_ui.spec.render_gjf(group);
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
        let selected: std::collections::HashSet<usize> = next.selection.atoms.iter().copied().collect();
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
        let count = self.templates.iter().filter(|t| t.category == FragmentCategory::Custom).count() + 1;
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

    #[allow(clippy::type_complexity)]
    pub fn current_dipole_and_vib(&self) -> (Option<[f64; 3]>, Option<&[[f64; 3]]>, Option<(&[[f64; 3]], f32)>) {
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

    pub fn open_path(&mut self, path: &Path) {
        self.last_opened_path = Some(path.to_path_buf());
        let path_str = path.to_string_lossy().into_owned();
        self.prefs.recent_files.retain(|p| p != &path_str);
        self.prefs.recent_files.insert(0, path_str);
        self.prefs.recent_files.truncate(12);
        if path.metadata().is_ok_and(|m| m.len() < 1_000_000) {
            self.file_viewer_text = std::fs::read_to_string(path).unwrap_or_default();
        }

        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("Molecule")
            .to_string();

        if file_name.to_ascii_lowercase().ends_with(".log.gz")
            || ext == "log"
            || ext == "out"
        {
            match parse_log_file(path) {
                Ok(log) => {
                    let group = log.group.clone();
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
                    Err(e) => self.status_message = format!("Binary .chk requires external formchk: {e}"),
                }
            }
            "fchk" | "fch" => match parse_fchk_file(path) {
                Ok(fchk) => {
                    let mol = fchk.to_molecule(self.next_id());
                    let group = MoleculeGroup::new(self.next_id(), file_name.clone(), mol);
                    self.mo_ui.load_from_fchk(&fchk);
                    self.spectra_ui.custom_masses.clear();
                    self.spectra_ui.isotopologue_modes.clear();
                    self.active_fchk = Some(fchk);
                    self.push_group(group);
                    self.status_message = format!("Loaded formatted checkpoint: {file_name}");
                }
                Err(e) => self.status_message = format!("Error loading .fchk: {e}"),
            },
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
            "gvos" => match WorkbenchProject::load_from_file(path) {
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
        self.project.active_group_index = self.project.groups.len() - 1;
        self.fit_all_cameras();
    }

    pub fn fit_all_cameras(&mut self) {
        let Some(mol) = self.active_molecule() else {
            return;
        };
        let scene = RenderScene::from_options(mol, &DisplayOptions::default(), None, None, None);
        for vp in self.viewports.values_mut() {
            vp.camera.fit_bounds(scene.center, scene.radius);
        }
    }
}

pub struct WorkbenchApp {
    pub state: WorkbenchState,
    pub dock_state: DockState<DockTab>,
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
        let root = dock_state.main_surface_mut();
        let [center, _right] = root.split_right(
            NodeIndex::root(),
            0.70,
            vec![
                DockTab::CalcSetup,
                DockTab::InspectorAndGjf,
                DockTab::StructureEditors,
                DockTab::SurfacesAndContours,
                DockTab::MoEditor,
                DockTab::MoleculeGroupTable,
                DockTab::ViewFile,
                DockTab::Preferences,
                DockTab::HelpTutorial,
            ],
        );
        let [center, _left] = root.split_left(center, 0.24, vec![DockTab::BuilderPalette]);
        let [_center, _bottom] = root.split_below(
            center,
            0.73,
            vec![DockTab::ResultsAndSpectra, DockTab::Graph3D, DockTab::CurrentJobs],
        );

        let mut state = WorkbenchState::default();
        if let Some(path) = initial_path {
            state.open_path(path);
        } else {
            state.fit_all_cameras();
        }
        info!("GaussView-OSS workbench initialized");

        Self { state, dock_state }
    }

    pub fn spawn_new_viewport(&mut self) {
        let id = self.state.next_viewport_id;
        self.state.next_viewport_id += 1;
        let mut vp = self.state.primary_viewport().clone();
        vp.id = id;
        self.state.viewports.insert(id, vp);
        self.dock_state.main_surface_mut().push_to_first_leaf(DockTab::Viewport3D(id));
        self.state.status_message = format!("Opened View {id}");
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
        if let Some(loc) = self.dock_state.find_tab(&tab) {
            self.dock_state.set_focused_node_and_surface(loc.node_path());
            if let Ok(leaf) = self.dock_state.leaf_mut(loc.node_path()) {
                let _ = leaf.set_active_tab(loc.tab);
            }
        } else {
            self.dock_state.push_to_focused_leaf(tab);
        }
    }

    pub fn export_png_with_frame(&mut self, frame: &eframe::Frame) {
        let Some(mol) = self.state.active_molecule() else {
            return;
        };
        let Some(path) = rfd::FileDialog::new()
            .set_file_name("molecule_render.png")
            .save_file()
        else {
            return;
        };
        let Some(wgpu_state) = frame.wgpu_render_state() else {
            self.state.status_message = "PNG export requires wgpu backend".into();
            return;
        };

        let vp = self.state.primary_viewport().clone();
        let (dipole, vib_vecs, disp) = self.state.current_dipole_and_vib();
        let mut scene = RenderScene::from_options(mol, &vp.options, dipole, disp, vib_vecs);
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
        )
        .and_then(|rgba| save_rgba_png(&path, self.state.export_width, self.state.export_height, &rgba))
        {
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

    fn handle_shortcuts(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let wants_kb = ctx.egui_wants_keyboard_input();
        ctx.input(|i| {
            if i.key_pressed(egui::Key::F1) {
                self.state.help_ui.open_tutorial_requested = true;
            }
            if wants_kb {
                return;
            }
            let ctrl = i.modifiers.ctrl || i.modifiers.command;
            if ctrl && i.key_pressed(egui::Key::O) {
                self.state.open_file_dialog();
            } else if ctrl && i.key_pressed(egui::Key::S) {
                self.state.save_gjf_dialog();
            } else if ctrl && i.key_pressed(egui::Key::N) {
                self.state.new_molecule_group();
            } else if ctrl && i.key_pressed(egui::Key::Z) {
                self.state.undo_active();
            } else if ctrl && i.key_pressed(egui::Key::Y) {
                self.state.redo_active();
            } else if ctrl && i.key_pressed(egui::Key::X) {
                self.state.copy_selection_to_clipboard(true);
            } else if ctrl && i.key_pressed(egui::Key::C) {
                self.state.copy_selection_to_clipboard(false);
            } else if ctrl && i.modifiers.shift && i.key_pressed(egui::Key::V) {
                self.state.paste_append_to_active();
            } else if ctrl && i.key_pressed(egui::Key::V) {
                self.state.paste_as_new_group();
            } else if i.key_pressed(egui::Key::Delete) {
                self.state.delete_selected_atoms();
            } else if ctrl && i.key_pressed(egui::Key::G) {
                self.focus_or_open_tab(DockTab::CalcSetup);
            } else if ctrl && i.key_pressed(egui::Key::J) {
                self.focus_or_open_tab(DockTab::CurrentJobs);
            } else if ctrl && i.key_pressed(egui::Key::D) {
                self.focus_or_open_tab(DockTab::Preferences);
            } else if ctrl && i.key_pressed(egui::Key::I) {
                self.export_png_with_frame(frame);
            }
        });
    }
}

impl eframe::App for WorkbenchApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.state.job_manager.poll_updates();
        if self.state.job_manager.has_running_jobs() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        if self.state.animate_mode {
            self.state.anim_phase += ctx.input(|i| i.stable_dt).min(0.05) * 6.0;
            ctx.request_repaint();
        }
        self.handle_shortcuts(&ctx, frame);
        menu_bar::draw_menu_bar(ui, frame, self);

        // GaussView-style Bottom Status Bar
        egui::Panel::bottom("gaussview_status_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                let g_idx = self.state.project.active_group_index + 1;
                let m_idx = self.state.active_group().map(|g| g.active_frame + 1).unwrap_or(1);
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
                            "G{g_idx}:M{m_idx} | {} atoms, {} electrons, {charge_desc}, {mult_desc}",
                            mol.atoms.len(),
                            mol.electron_count()
                        ))
                        .small(),
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mode_label = match self.state.tool_mode {
                        ToolMode::ViewOrbit => "View (LMB: Rotate | RMB: Zoom/Z-Roll | MMB/Shift+LMB: Pan | Alt+Drag: Move Sel)",
                        ToolMode::SelectClick => "Select Click (Click: Toggle | Dbl-Click: Fragment | Alt+Drag: Move)",
                        ToolMode::SelectRubberband => "Rubberband Select (Drag Box: Select | Shift: Add | Ctrl: Remove)",
                        ToolMode::SelectBrush => "Brush Select (Drag Paint: Select | Ctrl: Erase)",
                        ToolMode::Inquire => "Inquire Geometry (Click 2..4 Atoms)",
                        ToolMode::BuildFragment => "Build Fragment (Click Atom: Graft | Click Space: Place | RMB: Zoom/Roll)",
                    };
                    ui.label(RichText::new(mode_label).small().color(Color32::from_rgb(175, 210, 250)));
                });
            });
        });

        let mut requested_tab: Option<DockTab> = None;
        egui::CentralPanel::default().show(ui, |ui| {
            let mut viewer = WorkbenchTabViewer {
                state: &mut self.state,
                requested_tab: &mut requested_tab,
            };
            DockArea::new(&mut self.dock_state)
                .style(Style::from_egui(ui.style().as_ref()))
                .show_inside(ui, &mut viewer);
        });

        render_sticky_tooltip(&ctx, &mut self.state.help_ui);
        if self.state.help_ui.open_tutorial_requested {
            self.state.help_ui.open_tutorial_requested = false;
            requested_tab = Some(DockTab::HelpTutorial);
        }
        if let Some(tab) = requested_tab {
            self.focus_or_open_tab(tab);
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
                let g = self.state.project.active_group_index + 1;
                let m = self.state.active_group().map(|gr| gr.active_frame + 1).unwrap_or(1);
                let title = self.state.active_molecule().map(|mol| mol.title.as_str()).unwrap_or("View");
                format!("G{g}:M{m}:V{id} - {title}").into()
            }
            DockTab::BuilderPalette => "Builder & Groups".into(),
            DockTab::StructureEditors => "Structure Editors".into(),
            DockTab::SurfacesAndContours => "Surfaces & Contours".into(),
            DockTab::MoEditor => "MO Editor".into(),
            DockTab::CalcSetup => "Calculation Setup".into(),
            DockTab::CurrentJobs => "Current Jobs".into(),
            DockTab::InspectorAndGjf => "Inspector & .gjf".into(),
            DockTab::ResultsAndSpectra => "Results & Spectra".into(),
            DockTab::Graph3D => "3D Results Graph".into(),
            DockTab::MoleculeGroupTable => "Molecule Group Table".into(),
            DockTab::ViewFile => "View / Edit File".into(),
            DockTab::Preferences => "Preferences".into(),
            DockTab::HelpTutorial => "Tutorials & Help (F1)".into(),
        }
    }

    fn ui(&mut self, ui: &mut Ui, tab: &mut Self::Tab) {
        match tab {
            DockTab::Viewport3D(id) => self.draw_viewport(ui, *id),
            DockTab::BuilderPalette => self.draw_builder(ui),
            DockTab::StructureEditors => {
                let mut editor_ui = std::mem::take(&mut self.state.editor_ui);
                draw_structure_editors(ui, self.state, &mut editor_ui);
                self.state.editor_ui = editor_ui;
            }
            DockTab::SurfacesAndContours => draw_surfaces_panel(ui, self.state),
            DockTab::MoEditor => draw_mo_editor(ui, self.state),
            DockTab::CalcSetup => draw_calc_setup(ui, self.state),
            DockTab::CurrentJobs => draw_current_jobs_and_prefs(ui, self.state),
            DockTab::InspectorAndGjf => self.draw_inspector(ui),
            DockTab::ResultsAndSpectra => draw_results_and_spectra(ui, self.state),
            DockTab::Graph3D => draw_3d_results_graph(ui, self.state),
            DockTab::MoleculeGroupTable => draw_molecule_group_table(ui, self.state),
            DockTab::ViewFile => draw_view_file_panel(ui, self.state),
            DockTab::Preferences => draw_preferences_panel(ui, self.state),
            DockTab::HelpTutorial => draw_help_tutorial_panel(ui, &mut self.state.help_ui),
        }
    }
}

impl WorkbenchTabViewer<'_> {
    fn draw_viewport(&mut self, ui: &mut Ui, view_id: usize) {
        self.state.primary_viewport_id = view_id;
        self.state.viewports.entry(view_id).or_insert_with(|| ViewportState::new(view_id));
        let mut vp = self.state.viewports.get(&view_id).unwrap().clone();

        ui.horizontal_wrapped(|ui| {
            for (mode, lbl, topic) in [
                (ToolMode::ViewOrbit, "Orbit", HelpTopic::MouseNavigation),
                (ToolMode::SelectClick, "Select", HelpTopic::ToolSelectClick),
                (ToolMode::SelectRubberband, "Box", HelpTopic::ToolSelectRubberband),
                (ToolMode::SelectBrush, "Brush", HelpTopic::ToolSelectBrush),
                (ToolMode::Inquire, "Inquire", HelpTopic::ToolInquire),
                (ToolMode::BuildFragment, "Build", HelpTopic::ToolBuildFragment),
            ] {
                let r = ui.selectable_value(&mut self.state.tool_mode, mode, lbl);
                with_tip(&r, ui, topic, &mut self.state.help_ui);
            }
            ui.separator();

            let style_resp = egui::ComboBox::from_id_salt(("style_combo", view_id))
                .selected_text(format!("{:?}", vp.options.style))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut vp.options.style, DisplayStyle::BallAndStick, "Ball & Stick");
                    ui.selectable_value(&mut vp.options.style, DisplayStyle::SpaceFill, "Space-Fill (CPK)");
                    ui.selectable_value(&mut vp.options.style, DisplayStyle::Tube, "Tube");
                    ui.selectable_value(&mut vp.options.style, DisplayStyle::Wireframe, "Wireframe");
                    ui.selectable_value(&mut vp.options.style, DisplayStyle::OniomMixed, "ONIOM Mixed");
                });
            with_tip(&style_resp.response, ui, HelpTopic::DisplayStyle, &mut self.state.help_ui);

            let color_resp = egui::ComboBox::from_id_salt(("color_combo", view_id))
                .selected_text(match vp.options.color_scheme {
                    ColorScheme::ElementCpk => "Color: CPK",
                    ColorScheme::PartialCharge(_) => "Color: Charge",
                    ColorScheme::OniomLayer => "Color: ONIOM",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut vp.options.color_scheme, ColorScheme::ElementCpk, "Element CPK");
                    ui.selectable_value(&mut vp.options.color_scheme, ColorScheme::PartialCharge(ChargeModel::Mulliken), "Partial Charge");
                    ui.selectable_value(&mut vp.options.color_scheme, ColorScheme::OniomLayer, "ONIOM Layer");
                });
            with_tip(&color_resp.response, ui, HelpTopic::ColorScheme, &mut self.state.help_ui);

            let lbl_resp = egui::ComboBox::from_id_salt(("label_combo", view_id))
                .selected_text(format!("Labels: {:?}", vp.options.label_mode))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut vp.options.label_mode, AtomLabelMode::None, "None");
                    ui.selectable_value(&mut vp.options.label_mode, AtomLabelMode::Symbol, "Element");
                    ui.selectable_value(&mut vp.options.label_mode, AtomLabelMode::Index, "Index");
                    ui.selectable_value(&mut vp.options.label_mode, AtomLabelMode::SymbolAndIndex, "El+Idx");
                    ui.selectable_value(&mut vp.options.label_mode, AtomLabelMode::PartialCharge, "Charge");
                });
            with_tip(&lbl_resp.response, ui, HelpTopic::AtomLabels, &mut self.state.help_ui);

            let disp_resp = ui.menu_button("Display", |ui| {
                ui.checkbox(&mut vp.options.show_hydrogens, "Show Hydrogens");
                ui.checkbox(&mut vp.options.show_dummy_atoms, "Show Dummy / Tv");
                ui.checkbox(&mut vp.options.show_bond_lengths, "Show Bond Lengths");
                ui.checkbox(&mut self.state.show_stereochemistry, "Show Stereochemistry (R/S)");
                ui.checkbox(&mut vp.options.show_unit_cell, "Show PBC Unit Cell");
                ui.checkbox(&mut vp.options.show_dipole_vector, "Show Dipole Vector");
                ui.checkbox(&mut vp.options.show_displacement_vectors, "Show Vib Vectors");
                ui.separator();
                ui.checkbox(&mut vp.camera.perspective, "Perspective Projection");
                ui.checkbox(&mut vp.linked, "Link Camera Across Views");
                ui.checkbox(&mut vp.options.depth_fog, "Depth Cueing (Fog)");
                if vp.options.depth_fog {
                    ui.add(egui::Slider::new(&mut vp.options.fog_density, 0.05..=2.0).text("Fog"));
                }
                ui.checkbox(&mut vp.options.clip_enabled, "Slab Clipping");
                if vp.options.clip_enabled {
                    ui.add(egui::Slider::new(&mut vp.options.clip_near, 0.1..=40.0).text("Near Z"));
                    ui.add(egui::Slider::new(&mut vp.options.clip_far, 1.0..=120.0).text("Far Z"));
                }
            });
            with_tip(&disp_resp.response, ui, HelpTopic::ViewOptions, &mut self.state.help_ui);

            let r_fit = ui.button("Center");
            with_tip(&r_fit, ui, HelpTopic::MouseNavigation, &mut self.state.help_ui);
            if r_fit.clicked() && let Some(mol) = self.state.active_molecule() {
                let s = RenderScene::from_options(mol, &vp.options, None, None, None);
                vp.camera.fit_bounds(s.center, s.radius);
            }
            let r_cln = ui.button("Clean");
            with_tip(&r_cln, ui, HelpTopic::CleanStructure, &mut self.state.help_ui);
            if r_cln.clicked() {
                self.state.clean_active();
            }
            let r_ah = ui.button("+H");
            with_tip(&r_ah, ui, HelpTopic::AddValence, &mut self.state.help_ui);
            if r_ah.clicked() {
                self.state.add_valence_active();
            }
        });

        self.draw_smart_slide_bar(ui);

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

        let (dipole, vib_vecs, disp) = self.state.current_dipole_and_vib();
        if let Some(mol) = self.state.active_molecule().cloned() {
            let mut raw_scene = RenderScene::from_options(&mol, &vp.options, dipole, disp, vib_vecs);
            self.state.surface_ui.sync_and_apply_to_scene(&mut raw_scene);
            let scene = Arc::new(raw_scene);

            let bg = vp.options.background_rgb;
            let fog_density = if vp.options.depth_fog { vp.options.fog_density } else { 0.0 };
            let clip_params = [
                if vp.options.clip_enabled { 1.0 } else { 0.0 },
                -vp.options.clip_near,
                -vp.options.clip_far,
                vp.camera.distance,
            ];

            ui.painter().rect_filled(
                rect,
                0.0,
                Color32::from_rgb((bg[0] * 255.0) as u8, (bg[1] * 255.0) as u8, (bg[2] * 255.0) as u8),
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

            if vp.options.label_mode != AtomLabelMode::None {
                for (i, atom) in mol.atoms.iter().enumerate() {
                    if (!vp.options.show_hydrogens && atom.element() == Element::H)
                        || (!vp.options.show_dummy_atoms && atom.kind.is_virtual())
                    {
                        continue;
                    }
                    if let Some(txt) = format_atom_label(atom, i, vp.options.label_mode) {
                        let w = Vec3::new(atom.position[0] as f32, atom.position[1] as f32, atom.position[2] as f32);
                        if let Some(sp) = vp.camera.project_to_screen(w, rect) && rect.contains(sp) {
                            ui.painter().text(
                                sp + egui::vec2(8.0, -8.0),
                                egui::Align2::LEFT_BOTTOM,
                                txt,
                                egui::FontId::monospace(11.0),
                                Color32::from_rgb(245, 240, 190),
                            );
                        }
                    }
                }
            }

            if self.state.show_stereochemistry {
                for (idx, rs) in detect_chiral_centers(&mol) {
                    let p = mol.atoms[idx].position;
                    let w = Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32);
                    if let Some(sp) = vp.camera.project_to_screen(w, rect) && rect.contains(sp) {
                        ui.painter().text(
                            sp + egui::vec2(-10.0, 10.0),
                            egui::Align2::RIGHT_TOP,
                            format!("({rs})"),
                            egui::FontId::proportional(12.0),
                            Color32::from_rgb(255, 195, 75),
                        );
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
                    if let Some(sp) = vp.camera.project_to_screen(mid, rect) && rect.contains(sp) {
                        let d = distance(pa, pb);
                        ui.painter().text(
                            sp,
                            egui::Align2::CENTER_CENTER,
                            format!("{d:.2}"),
                            egui::FontId::monospace(10.0),
                            Color32::from_rgb(160, 225, 255),
                        );
                    }
                }
            }

            if let ColorScheme::PartialCharge(_) = vp.options.color_scheme {
                let r = vp.options.charge_color_range;
                let bar_rect = egui::Rect::from_min_size(
                    rect.right_top() + egui::vec2(-135.0, 12.0),
                    egui::vec2(120.0, 14.0),
                );
                for step in 0..24 {
                    let t = -r + (2.0 * r) * (step as f64 / 23.0);
                    let c = diverging_charge_color(t, r);
                    let sub = egui::Rect::from_min_size(
                        egui::pos2(bar_rect.left() + step as f32 * 5.0, bar_rect.top()),
                        egui::vec2(5.0, 14.0),
                    );
                    ui.painter().rect_filled(
                        sub,
                        0.0,
                        Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8),
                    );
                }
                ui.painter().text(
                    bar_rect.left_bottom() + egui::vec2(0.0, 4.0),
                    egui::Align2::LEFT_TOP,
                    format!("-{r:.2}     0     +{r:.2}"),
                    egui::FontId::monospace(10.0),
                    Color32::from_gray(230),
                );
            }

            // Inquire / Selection HUD readout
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
                    angle_deg(mol.atoms[*a].position, mol.atoms[*b].position, mol.atoms[*c].position)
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
                [] => format!("{} atoms, {} bonds", mol.atoms.len(), mol.bonds.len()),
                many => format!("{} atoms selected", many.len()),
            };
            ui.painter().text(
                rect.left_bottom() + egui::vec2(10.0, -10.0),
                egui::Align2::LEFT_BOTTOM,
                readout,
                egui::FontId::monospace(12.0),
                Color32::from_gray(225),
            );
        }
    }

    fn draw_smart_slide_bar(&mut self, ui: &mut Ui) {
        let Some(mol_snapshot) = self.state.active_molecule().cloned() else {
            return;
        };
        let sel: Vec<usize> = mol_snapshot.selection.atoms.iter().copied().collect();
        if !(2..=4).contains(&sel.len()) {
            self.state.smart_slide.dragging_snapshot = None;
            return;
        }

        let current_val = match sel.as_slice() {
            [a, b] => distance(mol_snapshot.atoms[*a].position, mol_snapshot.atoms[*b].position),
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

        if self.state.smart_slide.dragging_snapshot.is_none() {
            self.state.smart_slide.active_value = current_val;
        }

        let mut slider_resp_opt = None;
        let mut bond_order_change: Option<Option<BondOrder>> = None;

        ui.horizontal(|ui| {
            ui.strong("SmartSlide:");
            let r_mg = ui.checkbox(&mut self.state.smart_slide.move_group, "Move Group");
            with_tip(&r_mg, ui, HelpTopic::SmartSlideModify, &mut self.state.help_ui);

            let resp = match sel.len() {
                2 => ui.add(egui::Slider::new(&mut self.state.smart_slide.active_value, 0.5..=5.0).suffix(" Å")),
                3 => ui.add(egui::Slider::new(&mut self.state.smart_slide.active_value, 5.0..=179.5).suffix(" °")),
                _ => ui.add(egui::Slider::new(&mut self.state.smart_slide.active_value, -180.0..=180.0).suffix(" °")),
            };
            with_tip(&resp, ui, HelpTopic::SmartSlideModify, &mut self.state.help_ui);
            slider_resp_opt = Some(resp);

            if sel.len() == 2 {
                ui.separator();
                if ui.small_button("1").clicked() { bond_order_change = Some(Some(BondOrder::Single)); }
                if ui.small_button("2").clicked() { bond_order_change = Some(Some(BondOrder::Double)); }
                if ui.small_button("3").clicked() { bond_order_change = Some(Some(BondOrder::Triple)); }
                if ui.small_button("Ar").clicked() { bond_order_change = Some(Some(BondOrder::Aromatic)); }
                if ui.small_button("Del").clicked() { bond_order_change = Some(None); }
            }
        });

        if let Some(new_order) = bond_order_change {
            let active_idx = self.state.project.active_group_index;
            if let Some(group) = self.state.project.groups.get_mut(active_idx) {
                let _ = self.state.history.execute(Box::new(SetBondCommand::new(sel[0], sel[1], new_order)), group);
            }
        }

        if let Some(resp) = slider_resp_opt {
            if resp.drag_started() {
                self.state.smart_slide.dragging_snapshot = Some(mol_snapshot.clone());
            }
            if resp.changed() {
                let move_grp = self.state.smart_slide.move_group;
                let target_val = self.state.smart_slide.active_value;
                if let Some(mol) = self.state.active_molecule_mut() {
                    match sel.as_slice() {
                        [a, b] => {
                            let _ = molecular_geometry::set_bond_length(mol, *a, *b, target_val, move_grp);
                        }
                        [a, b, c] => {
                            let _ = molecular_geometry::set_valence_angle(mol, *a, *b, *c, target_val, move_grp);
                        }
                        [a, b, c, d] => {
                            let _ = molecular_geometry::set_dihedral_angle(mol, *a, *b, *c, *d, target_val, move_grp);
                        }
                        _ => {}
                    }
                }
            }
            if resp.drag_stopped()
                && let (Some(prev), Some(next)) = (
                    self.state.smart_slide.dragging_snapshot.take(),
                    self.state.active_molecule().cloned(),
                )
            {
                if let Some(mol) = self.state.active_molecule_mut() {
                    *mol = prev;
                }
                self.state.apply_molecule_edit("SmartSlide Geometry", next);
            }
        }
    }

    fn draw_builder(&mut self, ui: &mut Ui) {
        ui.heading("Molecule Groups");
        for i in 0..self.state.project.groups.len() {
            let name = self.state.project.groups[i].name.clone();
            let selected = i == self.state.project.active_group_index;
            let r = ui.selectable_label(selected, format!("G{}: {name}", i + 1));
            with_tip(&r, ui, HelpTopic::ClipboardAndGroups, &mut self.state.help_ui);
            if r.clicked() {
                self.state.project.active_group_index = i;
                self.state.fit_all_cameras();
            }
        }
        if let Some(group) = self.state.active_group_mut() && group.frames.len() > 1 {
            ui.separator();
            ui.label(format!("Frame {} / {}", group.active_frame + 1, group.frames.len()));
            let max_idx = group.frames.len() - 1;
            ui.add(egui::Slider::new(&mut group.active_frame, 0..=max_idx));
        }

        if self.state.show_builder_preview {
            ui.separator();
            draw_builder_fragment_preview(ui, self.state);
        }

        ui.separator();
        ui.horizontal(|ui| {
            ui.heading("Fragment Palette");
            let r_cap = ui.small_button("+ Custom");
            with_tip(&r_cap, ui, HelpTopic::CustomFragment, &mut self.state.help_ui);
            if r_cap.clicked() {
                self.state.capture_custom_fragment();
            }
        });
        ui.horizontal_wrapped(|ui| {
            for (cat, lbl) in [
                (FragmentCategory::ElementHybrid, "Elements"),
                (FragmentCategory::Ring, "Rings"),
                (FragmentCategory::RGroup, "R-Groups"),
                (FragmentCategory::Biological, "Bio"),
                (FragmentCategory::Custom, "Custom"),
            ] {
                let selected = self.state.active_category == cat;
                let r = ui.selectable_label(selected, lbl);
                with_tip(&r, ui, HelpTopic::BuilderFragments, &mut self.state.help_ui);
                if r.clicked() && !selected {
                    self.state.active_category = cat;
                    self.state.armed_custom_fragment = None;
                    if let Some(first_idx) =
                        self.state.templates.iter().position(|t| t.category == cat)
                    {
                        self.state.active_template_idx = first_idx;
                    }
                    if cat == FragmentCategory::ElementHybrid {
                        let tpl = periodic_table_ui::build_element_geometry_template(
                            self.state.periodic_selection,
                            self.state.periodic_coord,
                        );
                        self.state.armed_custom_fragment = Some(tpl);
                    }
                }
            }
        });

        let cat = self.state.active_category;
        if cat == FragmentCategory::ElementHybrid {
            if let Some(tpl) = draw_periodic_table_selector(
                ui,
                &mut self.state.periodic_selection,
                &mut self.state.periodic_coord,
                &mut self.state.help_ui,
            ) {
                self.state.tool_mode = ToolMode::BuildFragment;
                self.state.status_message = format!(
                    "Armed '{}' — click atom to graft or empty space to place",
                    tpl.name
                );
                self.state.armed_custom_fragment = Some(tpl);
            }
        } else {
            let mut any_in_cat = false;
            egui::ScrollArea::vertical().max_height(185.0).show(ui, |ui| {
                for (idx, tpl) in self.state.templates.iter().enumerate() {
                    if tpl.category != cat {
                        continue;
                    }
                    any_in_cat = true;
                    let selected = self.state.armed_custom_fragment.is_none()
                        && self.state.active_template_idx == idx
                        && self.state.tool_mode == ToolMode::BuildFragment;
                    let r = ui.selectable_label(selected, &tpl.name);
                    with_tip(&r, ui, HelpTopic::ToolBuildFragment, &mut self.state.help_ui);
                    if r.clicked() {
                        self.state.armed_custom_fragment = None;
                        self.state.active_template_idx = idx;
                        self.state.tool_mode = ToolMode::BuildFragment;
                        self.state.status_message = format!(
                            "Armed '{}' — click atom to graft or empty space to place",
                            tpl.name
                        );
                    }
                }
                if !any_in_cat {
                    ui.label(
                        RichText::new("No custom fragments captured yet. Click '+ Custom' above.")
                            .small()
                            .color(Color32::GRAY),
                    );
                }
            });
        }

        ui.separator();
        ui.strong("Structure Actions");
        ui.horizontal_wrapped(|ui| {
            let r1 = ui.button("Add Valence H");
            with_tip(&r1, ui, HelpTopic::AddValence, &mut self.state.help_ui);
            if r1.clicked() {
                self.state.add_valence_active();
            }

            let r2 = ui.button("Clean");
            with_tip(&r2, ui, HelpTopic::CleanStructure, &mut self.state.help_ui);
            if r2.clicked() {
                self.state.clean_active();
            }

            let r3 = ui.button("Rebond");
            with_tip(&r3, ui, HelpTopic::RebondAndWeakBonds, &mut self.state.help_ui);
            if r3.clicked() {
                self.state.rebond_active();
            }

            let r_sym = ui.button("Symmetrize");
            with_tip(&r_sym, ui, HelpTopic::ReorientAndSymmetrize, &mut self.state.help_ui);
            if r_sym.clicked() && let Some(mut next) = self.state.active_molecule().cloned() {
                let pg = symmetrize_molecule(&mut next, SymmetryTolerance::Loose);
                self.state.apply_molecule_edit(&format!("Symmetrize ({})", pg.symbol), next);
            }

            let r_reo = ui.button("Reorient");
            with_tip(&r_reo, ui, HelpTopic::ReorientAndSymmetrize, &mut self.state.help_ui);
            if r_reo.clicked() && let Some(mut next) = self.state.active_molecule().cloned() {
                reorient_principal_axes(&mut next);
                self.state.apply_molecule_edit("Reorient Principal Axes", next);
            }

            let r4 = ui.button("Centroid X");
            with_tip(&r4, ui, HelpTopic::PlaceAtCentroid, &mut self.state.help_ui);
            if r4.clicked() && let Some(mut next) = self.state.active_molecule().cloned() {
                let sel: Vec<usize> = next.selection.atoms.iter().copied().collect();
                place_centroid_dummy(&mut next, &sel);
                self.state.apply_molecule_edit("Place Centroid Dummy", next);
            }

            let r5 = ui.button("Invert");
            with_tip(&r5, ui, HelpTopic::DeleteAndInvertAtom, &mut self.state.help_ui);
            if r5.clicked() && let Some(mut next) = self.state.active_molecule().cloned() {
                let sel: Vec<usize> = next.selection.atoms.iter().copied().collect();
                invert_atoms(&mut next, &sel);
                self.state.apply_molecule_edit("Invert Coordinates", next);
            }

            let r6 = ui.button("Newman");
            with_tip(&r6, ui, HelpTopic::NewmanProjection, &mut self.state.help_ui);
            if r6.clicked() {
                self.state.align_newman_projection();
            }
        });
    }

    fn draw_inspector(&mut self, ui: &mut Ui) {
        let active_idx = self.state.project.active_group_index;
        let Some(mol) = self
            .state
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
            if mol.is_spin_multiplicity_valid() { "valid parity" } else { "INVALID spin parity" }
        ));
        if let Some(e) = mol.metadata.energy_hartree {
            ui.label(format!("Energy: {e:.8} Hartree"));
        }
        if let Some(cube) = &self.state.active_cube {
            let (lo, hi) = cube.min_max();
            ui.separator();
            ui.strong("Volumetric Cube");
            ui.label(format!(
                "Grid: {} x {} x {} | Range: [{lo:.3e}, {hi:.3e}]",
                cube.dimensions[0], cube.dimensions[1], cube.dimensions[2]
            ));
        }
        if let Some(fchk) = &self.state.active_fchk {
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
        ui.text_edit_singleline(&mut self.state.route_draft);
        let preview = write_gjf(&Link0Directives::default(), &self.state.route_draft, mol, "");
        egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
            ui.monospace(preview);
        });
    }
}
