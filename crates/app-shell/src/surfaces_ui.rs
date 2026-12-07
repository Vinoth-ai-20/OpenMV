//! Volumetric surfaces (Marching Cubes isosurfaces, dual-lobe MOs, mapped ESP surfaces),
//! cube subtraction (`A - B`), and 2D contour plane slicer UI.

use egui::Ui;
use molecular_orbitals::{NativeCubeKind, NativeCubeQuality, generate_cube_from_fchk};
use molecular_renderer::{RenderScene, SurfaceDisplayMode, SurfaceRenderMesh};
use volumetric_data::{
    ContourSegment, PcmSolventPreset, SliceAxis, VolumetricGrid, extract_isosurface,
    extract_plane_contours, generate_pcm_cavity_grids,
};

use crate::WorkbenchState;
use crate::help_system::{HelpTopic, with_tip};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiSurfaceMode {
    Solid,
    Transparent,
    Wireframe,
}

pub struct SurfaceUiState {
    pub cubes: Vec<VolumetricGrid>,
    pub primary_idx: usize,
    pub mapped_idx: Option<usize>,
    pub sub_a_idx: usize,
    pub sub_b_idx: usize,
    pub show_surface: bool,
    pub isovalue: f32,
    pub dual_lobe: bool,
    pub mode: UiSurfaceMode,
    pub opacity: f32,
    pub mapped_min: f32,
    pub mapped_max: f32,
    pub show_contours: bool,
    pub contour_axis: SliceAxis,
    pub contour_fraction: f32,
    pub contour_levels: usize,
    pub dirty: bool,
    pub revision: u64,
    pub pcm_solvent_idx: usize,
    pub cached_surfaces: Vec<SurfaceRenderMesh>,
    pub cached_contours: Vec<ContourSegment>,
}

impl Default for SurfaceUiState {
    fn default() -> Self {
        Self {
            cubes: Vec::new(),
            primary_idx: 0,
            mapped_idx: None,
            sub_a_idx: 0,
            sub_b_idx: 0,
            show_surface: true,
            isovalue: 0.02,
            dual_lobe: true,
            mode: UiSurfaceMode::Transparent,
            opacity: 0.72,
            mapped_min: -0.05,
            mapped_max: 0.05,
            show_contours: false,
            contour_axis: SliceAxis::Z,
            contour_fraction: 0.5,
            contour_levels: 5,
            dirty: true,
            revision: 0,
            pcm_solvent_idx: 0,
            cached_surfaces: Vec::new(),
            cached_contours: Vec::new(),
        }
    }
}

impl SurfaceUiState {
    pub fn push_cube(&mut self, grid: VolumetricGrid) {
        self.cubes.push(grid);
        self.primary_idx = self.cubes.len() - 1;
        self.dirty = true;
    }

    pub fn sync_and_apply_to_scene(&mut self, scene: &mut RenderScene) {
        if self.dirty {
            self.rebuild_caches();
            self.dirty = false;
        }
        if self.show_surface {
            for mesh in &self.cached_surfaces {
                scene.add_surface(mesh.clone());
            }
        }
        if self.show_contours && !self.cached_contours.is_empty() {
            scene.add_contour_segments(&self.cached_contours);
        }
    }

    fn rebuild_caches(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.cached_surfaces.clear();
        self.cached_contours.clear();

        let Some(primary) = self.cubes.get(self.primary_idx) else {
            return;
        };

        let render_mode = match self.mode {
            UiSurfaceMode::Solid => SurfaceDisplayMode::Solid,
            UiSurfaceMode::Transparent => SurfaceDisplayMode::Transparent(self.opacity),
            UiSurfaceMode::Wireframe => SurfaceDisplayMode::Wireframe,
        };
        let mapped = self
            .mapped_idx
            .and_then(|i| self.cubes.get(i))
            .map(|g| (g, self.mapped_min, self.mapped_max));

        if self.show_surface {
            let pos = extract_isosurface(
                primary,
                self.isovalue,
                [0.18, 0.52, 0.92, self.opacity],
                false,
                mapped,
            );
            if !pos.indices.is_empty() {
                self.cached_surfaces
                    .push(SurfaceRenderMesh::from_isosurface(&pos, render_mode));
            }
            if self.dual_lobe && mapped.is_none() {
                let neg = extract_isosurface(
                    primary,
                    -self.isovalue,
                    [0.92, 0.34, 0.22, self.opacity],
                    true,
                    None,
                );
                if !neg.indices.is_empty() {
                    self.cached_surfaces
                        .push(SurfaceRenderMesh::from_isosurface(&neg, render_mode));
                }
            }
        }

        if self.show_contours {
            let n = self.contour_levels.max(1);
            let mut levels = Vec::with_capacity(n * 2);
            for k in 1..=n {
                let lv = self.isovalue * (k as f32 / n as f32) * 2.0;
                levels.push(lv);
                levels.push(-lv);
            }
            self.cached_contours =
                extract_plane_contours(primary, self.contour_axis, self.contour_fraction, &levels);
        }
    }
}

pub fn draw_surfaces_panel(ui: &mut Ui, state: &mut WorkbenchState) {
    let mut dirty = false;
    ui.heading("Surfaces & Volumetric Contours");

    ui.horizontal(|ui| {
        let r_load = ui.button("Load .cub / .cube...");
        with_tip(&r_load, ui, HelpTopic::SurfacesAndContours, &mut state.help_ui);
        if r_load.clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("Gaussian Cube", &["cub", "cube"])
                .pick_file()
            {
                state.open_path(&path);
            }
        if !state.surface_ui.cubes.is_empty() && ui.button("Save Active .cub...").clicked()
            && let Some(grid) = state.surface_ui.cubes.get(state.surface_ui.primary_idx)
                && let Some(path) = rfd::FileDialog::new()
                    .set_file_name("surface.cub")
                    .save_file()
                    && std::fs::write(&path, grid.to_cube_string()).is_ok() {
                        state.status_message = format!("Saved cube to {}", path.display());
                    }
        if !state.surface_ui.cubes.is_empty() && ui.button("Clear All Cubes").clicked() {
            state.surface_ui.cubes.clear();
            state.surface_ui.primary_idx = 0;
            state.surface_ui.mapped_idx = None;
            dirty = true;
        }
    });

    ui.horizontal_wrapped(|ui| {
        ui.label("PCM Cavity Solvent:");
        let presets = [
            PcmSolventPreset::Water,
            PcmSolventPreset::Methanol,
            PcmSolventPreset::Dmso,
            PcmSolventPreset::Chloroform,
            PcmSolventPreset::GasPhaseVdw,
        ];
        egui::ComboBox::from_id_salt("pcm_solvent_combo")
            .selected_text(presets[state.surface_ui.pcm_solvent_idx.min(4)].label())
            .show_ui(ui, |ui| {
                for (idx, pr) in presets.iter().enumerate() {
                    ui.selectable_value(&mut state.surface_ui.pcm_solvent_idx, idx, pr.label());
                }
            });
        if ui.button("Generate PCM Cavity Surface").clicked()
            && let Some(mol) = state.active_molecule().cloned()
        {
            let preset = presets[state.surface_ui.pcm_solvent_idx.min(4)];
            let pcm = generate_pcm_cavity_grids(&mol, preset, 0.28);
            let pot_idx = state.surface_ui.cubes.len();
            state.surface_ui.cubes.push(pcm.potential_grid);
            state.surface_ui.push_cube(pcm.cavity_grid);
            state.surface_ui.mapped_idx = Some(pot_idx);
            state.surface_ui.dual_lobe = false;
            state.surface_ui.isovalue = 0.02;
            state.surface_ui.mapped_min = -0.15;
            state.surface_ui.mapped_max = 0.15;
            dirty = true;
            state.status_message = format!("Generated pure-Rust PCM cavity surface ({})", preset.label());
        }
        if let Some(pcm_log) = state.active_log.as_ref().and_then(|l| l.pcm_summary.as_ref()) {
            let area = pcm_log
                .cavity_surface_area_a2
                .map(|a| format!("Area={a:.1} A^2"))
                .unwrap_or_default();
            let vol = pcm_log
                .cavity_volume_a3
                .map(|v| format!("Vol={v:.1} A^3"))
                .unwrap_or_default();
            ui.label(format!("Log PCM: {area} {vol}"));
        }
    });

    if let Some(fchk) = state.active_fchk.clone() {
        ui.horizontal_wrapped(|ui| {
            ui.label("Native .fchk Evaluator:");
            for (lbl, kind, dual, iso) in [
                ("HOMO", NativeCubeKind::Homo, true, 0.03_f32),
                ("LUMO", NativeCubeKind::Lumo, true, 0.03_f32),
                ("Total Density", NativeCubeKind::Density, false, 0.02_f32),
                ("ESP", NativeCubeKind::ElectrostaticPotential, false, 0.02_f32),
            ] {
                if ui.small_button(lbl).clicked() {
                    match generate_cube_from_fchk(&fchk, kind, NativeCubeQuality::Medium) {
                        Ok(grid) => {
                            state.surface_ui.push_cube(grid);
                            state.surface_ui.mapped_idx = None;
                            state.surface_ui.dual_lobe = dual;
                            state.surface_ui.isovalue = iso;
                            dirty = true;
                            state.status_message = format!("Evaluated native {lbl} cube from .fchk");
                        }
                        Err(e) => state.status_message = format!("Native .fchk cube error: {e}"),
                    }
                }
            }
        });
    }

    if state.surface_ui.cubes.is_empty() {
        ui.separator();
        ui.label("No volumetric cube files loaded. Load a Gaussian `.cub`/`.cube` file (such as `Sample Files/test0257-ref.cube`) to generate Marching Cubes isosurfaces, ESP maps, or 2D contour slices.");
        return;
    }

    let cube_labels: Vec<String> = state
        .surface_ui
        .cubes
        .iter()
        .enumerate()
        .map(|(i, c)| {
            format!(
                "#{} {} ({}x{}x{})",
                i + 1,
                c.title.trim(),
                c.dimensions[0],
                c.dimensions[1],
                c.dimensions[2]
            )
        })
        .collect();

    ui.separator();
    ui.horizontal(|ui| {
        ui.label("Primary Grid:");
        let sel_text = cube_labels
            .get(state.surface_ui.primary_idx)
            .cloned()
            .unwrap_or_default();
        egui::ComboBox::from_id_salt("primary_cube_combo")
            .selected_text(sel_text)
            .show_ui(ui, |ui| {
                for (i, lbl) in cube_labels.iter().enumerate() {
                    if ui
                        .selectable_value(&mut state.surface_ui.primary_idx, i, lbl)
                        .clicked()
                    {
                        dirty = true;
                    }
                }
            });
    });

    if let Some(g) = state.surface_ui.cubes.get(state.surface_ui.primary_idx) {
        let (lo, hi) = g.min_max();
        ui.label(format!(
            "Scalar Range: [{lo:.4e}, {hi:.4e}] | Atoms: {} | Triangles: {}",
            g.atoms.len(),
            state
                .surface_ui
                .cached_surfaces
                .iter()
                .map(|m| m.indices.len() / 3)
                .sum::<usize>()
        ));
    }

    ui.separator();
    ui.strong("3D Isosurface (Marching Cubes)");
    let r_show = ui.checkbox(&mut state.surface_ui.show_surface, "Show 3D Isosurface");
    with_tip(&r_show, ui, HelpTopic::SurfacesAndContours, &mut state.help_ui);
    if r_show.changed() {
        dirty = true;
    }
    ui.horizontal(|ui| {
        ui.label("Isovalue:");
        let r_iso = ui.add(
            egui::Slider::new(&mut state.surface_ui.isovalue, 0.0005..=0.5).logarithmic(true),
        );
        with_tip(&r_iso, ui, HelpTopic::SurfacesAndContours, &mut state.help_ui);
        if r_iso.changed() {
            dirty = true;
        }
    });
    let r_dual = ui.checkbox(&mut state.surface_ui.dual_lobe, "Dual-Lobe (+/- Isovalue for MOs)");
    with_tip(&r_dual, ui, HelpTopic::SurfacesAndContours, &mut state.help_ui);
    if r_dual.changed() {
        dirty = true;
    }

    ui.horizontal(|ui| {
        ui.label("Style:");
        for (m, lbl) in [
            (UiSurfaceMode::Solid, "Solid"),
            (UiSurfaceMode::Transparent, "Transparent"),
            (UiSurfaceMode::Wireframe, "Wireframe"),
        ] {
            if ui
                .selectable_value(&mut state.surface_ui.mode, m, lbl)
                .clicked()
            {
                dirty = true;
            }
        }
    });
    if state.surface_ui.mode == UiSurfaceMode::Transparent
        && ui
            .add(egui::Slider::new(&mut state.surface_ui.opacity, 0.10..=0.95).text("Opacity"))
            .changed()
        {
            dirty = true;
        }

    ui.separator();
    ui.strong("Property-Mapped Surface (e.g. ESP on Density)");
    ui.horizontal(|ui| {
        ui.label("Mapped Grid:");
        let mapped_txt = state
            .surface_ui
            .mapped_idx
            .and_then(|i| cube_labels.get(i))
            .cloned()
            .unwrap_or_else(|| "None (Solid Lobe Colors)".into());
        egui::ComboBox::from_id_salt("mapped_cube_combo")
            .selected_text(mapped_txt)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_value(&mut state.surface_ui.mapped_idx, None, "None")
                    .clicked()
                {
                    dirty = true;
                }
                for (i, lbl) in cube_labels.iter().enumerate() {
                    if ui
                        .selectable_value(&mut state.surface_ui.mapped_idx, Some(i), lbl)
                        .clicked()
                    {
                        dirty = true;
                    }
                }
            });
    });
    if state.surface_ui.mapped_idx.is_some() {
        ui.horizontal(|ui| {
            ui.label("Color Scale Min/Max:");
            if ui
                .add(
                    egui::DragValue::new(&mut state.surface_ui.mapped_min)
                        .speed(0.002)
                        .range(-5.0..=5.0),
                )
                .changed()
                | ui.add(
                    egui::DragValue::new(&mut state.surface_ui.mapped_max)
                        .speed(0.002)
                        .range(-5.0..=5.0),
                )
                .changed()
            {
                dirty = true;
            }
        });
    }

    ui.separator();
    ui.strong("2D Contour Plane Slicer (Marching Squares)");
    let r_c = ui.checkbox(&mut state.surface_ui.show_contours, "Show 2D Contours");
    with_tip(&r_c, ui, HelpTopic::SurfacesAndContours, &mut state.help_ui);
    if r_c.changed() {
        dirty = true;
    }
    if state.surface_ui.show_contours {
        ui.horizontal(|ui| {
            ui.label("Plane:");
            for (ax, lbl) in [
                (SliceAxis::X, "YZ (X)"),
                (SliceAxis::Y, "XZ (Y)"),
                (SliceAxis::Z, "XY (Z)"),
            ] {
                if ui
                    .selectable_value(&mut state.surface_ui.contour_axis, ax, lbl)
                    .clicked()
                {
                    dirty = true;
                }
            }
        });
        if ui
            .add(
                egui::Slider::new(&mut state.surface_ui.contour_fraction, 0.0..=1.0)
                    .text("Slice Position"),
            )
            .changed()
        {
            dirty = true;
        }
        if ui
            .add(egui::Slider::new(&mut state.surface_ui.contour_levels, 1..=12).text("Levels"))
            .changed()
        {
            dirty = true;
        }
    }

    ui.separator();
    ui.strong("Cube Arithmetic (Difference Density A - B)");
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt("sub_a_combo")
            .selected_text(format!("A: #{}", state.surface_ui.sub_a_idx + 1))
            .show_ui(ui, |ui| {
                for (i, lbl) in cube_labels.iter().enumerate() {
                    ui.selectable_value(&mut state.surface_ui.sub_a_idx, i, lbl);
                }
            });
        ui.label("-");
        egui::ComboBox::from_id_salt("sub_b_combo")
            .selected_text(format!("B: #{}", state.surface_ui.sub_b_idx + 1))
            .show_ui(ui, |ui| {
                for (i, lbl) in cube_labels.iter().enumerate() {
                    ui.selectable_value(&mut state.surface_ui.sub_b_idx, i, lbl);
                }
            });
        let r_sub = ui.button("Compute A - B");
        with_tip(&r_sub, ui, HelpTopic::CubeArithmetic, &mut state.help_ui);
        if r_sub.clicked()
            && let (Some(a), Some(b)) = (
                state.surface_ui.cubes.get(state.surface_ui.sub_a_idx),
                state.surface_ui.cubes.get(state.surface_ui.sub_b_idx),
            ) {
                match a.subtract(b) {
                    Ok(mut diff) => {
                        diff.title = format!(
                            "Diff (#{} - #{})",
                            state.surface_ui.sub_a_idx + 1,
                            state.surface_ui.sub_b_idx + 1
                        );
                        state.surface_ui.push_cube(diff);
                        state.status_message = "Created difference density cube (A - B)".into();
                        dirty = true;
                    }
                    Err(e) => {
                        state.status_message = format!("Cube subtraction error: {e}");
                    }
                }
            }
    });

    if dirty {
        state.surface_ui.dirty = true;
    }
}
