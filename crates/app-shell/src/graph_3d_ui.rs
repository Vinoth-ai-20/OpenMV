//! Interactive 3D Results Graph Visualizer (`wgpu`): 2D PES Scan heightfields (`kcal/mol`)
//! and 3D Multi-Spectrum Conformational Waterfalls.

use std::hash::{Hash, Hasher};
use std::sync::Arc;

use egui::{Color32, RichText, Sense, Ui};
use molecular_renderer::{
    ArcballCamera, LineVertex, MoleculeRenderCallback, RenderScene, SurfaceDisplayMode,
    SurfaceRenderMesh, SurfaceVertex, next_scene_id,
};
use spectra_viewer::{
    LineShape, SpectrumSeries, build_pes_3d_surface, build_waterfall_3d_surface,
    ir_spectrum_from_modes, sample_demo_pes_2d,
};
use vibration_viewer::scale_modes;

use crate::WorkbenchState;
use crate::help_system::{HelpTopic, with_tip};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Graph3DMode {
    PesSurface2D,
    SpectraWaterfall,
}

pub struct CachedGraph3D {
    pub sig: u64,
    pub scene: Arc<RenderScene>,
    pub x_label: String,
    pub y_label: String,
    pub z_label: String,
    pub val_min: f64,
    pub val_max: f64,
}

pub struct Graph3DUiState {
    pub mode: Graph3DMode,
    pub camera: ArcballCamera,
    pub show_wireframe: bool,
    pub use_demo_pes: bool,
    pub surface_alpha: f32,
    pub cached: Option<CachedGraph3D>,
}

impl Default for Graph3DUiState {
    fn default() -> Self {
        let mut camera = ArcballCamera {
            distance: 10.5,
            ..Default::default()
        };
        camera.fit_bounds(glam::Vec3::ZERO, 5.2);
        Self {
            mode: Graph3DMode::PesSurface2D,
            camera,
            show_wireframe: true,
            use_demo_pes: false,
            surface_alpha: 0.96,
            cached: None,
        }
    }
}

pub fn draw_3d_results_graph(ui: &mut Ui, state: &mut WorkbenchState) {
    ui.horizontal_wrapped(|ui| {
        ui.strong("3D Results Graph Visualizer");
        let r1 = ui.selectable_value(
            &mut state.graph_3d_ui.mode,
            Graph3DMode::PesSurface2D,
            "2D PES Scan Surface",
        );
        with_tip(&r1, ui, HelpTopic::Graph3DResults, &mut state.help_ui);

        let r2 = ui.selectable_value(
            &mut state.graph_3d_ui.mode,
            Graph3DMode::SpectraWaterfall,
            "3D Spectra Waterfall",
        );
        with_tip(&r2, ui, HelpTopic::Graph3DResults, &mut state.help_ui);

        ui.checkbox(&mut state.graph_3d_ui.show_wireframe, "Grid Wireframe");
        if state.graph_3d_ui.mode == Graph3DMode::PesSurface2D {
            ui.checkbox(&mut state.graph_3d_ui.use_demo_pes, "Demo 2D PES");
        }
        if ui.small_button("Reset Camera").clicked() {
            state.graph_3d_ui.camera = ArcballCamera::default();
            state.graph_3d_ui.camera.fit_bounds(glam::Vec3::ZERO, 5.2);
        }
    });

    let mut sig_h = std::collections::hash_map::DefaultHasher::new();
    (state.graph_3d_ui.mode as u8).hash(&mut sig_h);
    state.graph_3d_ui.show_wireframe.hash(&mut sig_h);
    state.graph_3d_ui.use_demo_pes.hash(&mut sig_h);
    state.graph_3d_ui.surface_alpha.to_bits().hash(&mut sig_h);
    state.spectra_ui.freq_scale.to_bits().hash(&mut sig_h);
    state.spectra_ui.mixture.len().hash(&mut sig_h);
    for comp in &state.spectra_ui.mixture {
        comp.label.hash(&mut sig_h);
        comp.series.curve.len().hash(&mut sig_h);
    }
    if let Some(log) = &state.active_log {
        true.hash(&mut sig_h);
        log.pes_scan_points.len().hash(&mut sig_h);
        log.normal_modes.len().hash(&mut sig_h);
        log.scf_energies_ha.len().hash(&mut sig_h);
        if let Some(e) = log.scf_energies_ha.last() {
            e.to_bits().hash(&mut sig_h);
        }
        if let Some(m) = log.normal_modes.first() {
            m.frequency_cm1.to_bits().hash(&mut sig_h);
        }
    } else {
        false.hash(&mut sig_h);
    }
    let sig = sig_h.finish();

    let need_pes_banner = state.graph_3d_ui.mode == Graph3DMode::PesSurface2D
        && !state.graph_3d_ui.use_demo_pes
        && !state.active_log.as_ref().is_some_and(|l| {
            l.pes_scan_points.len() >= 4 && l.pes_scan_points[0].coord_values.len() >= 2
        });
    if need_pes_banner {
        ui.label(
            RichText::new("No 2D Gaussian Scan in active log -> showing Synthetic Demo 2D PES landscape (load a 2D Scan `.log` to plot real computed surfaces).")
                .small()
                .color(Color32::LIGHT_GRAY),
        );
    }

    if state
        .graph_3d_ui
        .cached
        .as_ref()
        .is_none_or(|c| c.sig != sig)
    {
        let graph_mesh = match state.graph_3d_ui.mode {
            Graph3DMode::PesSurface2D => {
                if !state.graph_3d_ui.use_demo_pes
                    && let Some(log) = &state.active_log
                    && log.pes_scan_points.len() >= 4
                    && log.pes_scan_points[0].coord_values.len() >= 2
                {
                    let mut xs: Vec<f64> = log
                        .pes_scan_points
                        .iter()
                        .map(|p| p.coord_values[0])
                        .collect();
                    let mut ys: Vec<f64> = log
                        .pes_scan_points
                        .iter()
                        .map(|p| p.coord_values[1])
                        .collect();
                    xs.sort_by(f64::total_cmp);
                    xs.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
                    ys.sort_by(f64::total_cmp);
                    ys.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
                    let nx = xs.len();
                    let ny = ys.len();
                    if nx >= 2 && ny >= 2 {
                        let mut grid_e = vec![log.pes_scan_points[0].scf_energy_ha; nx * ny];
                        for pt in &log.pes_scan_points {
                            if let (Some(ix), Some(iy)) = (
                                xs.iter()
                                    .position(|x| (*x - pt.coord_values[0]).abs() < 1e-3),
                                ys.iter()
                                    .position(|y| (*y - pt.coord_values[1]).abs() < 1e-3),
                            ) {
                                grid_e[iy * nx + ix] = pt.scf_energy_ha;
                            }
                        }
                        build_pes_3d_surface(&xs, &ys, &grid_e, "Scan Coord 1", "Scan Coord 2")
                    } else {
                        let (xs, ys, es) = sample_demo_pes_2d(28, 28);
                        build_pes_3d_surface(&xs, &ys, &es, "Phi (deg)", "Psi (deg)")
                    }
                } else {
                    let (xs, ys, es) = sample_demo_pes_2d(32, 32);
                    build_pes_3d_surface(&xs, &ys, &es, "Dihedral Phi (deg)", "Dihedral Psi (deg)")
                }
            }
            Graph3DMode::SpectraWaterfall => {
                if state.spectra_ui.mixture.len() >= 2 {
                    let refs: Vec<&SpectrumSeries> =
                        state.spectra_ui.mixture.iter().map(|c| &c.series).collect();
                    build_waterfall_3d_surface(&refs, "Conformer / Species")
                } else if let Some(log) = &state.active_log
                    && !log.normal_modes.is_empty()
                {
                    let scaled = scale_modes(&log.normal_modes, state.spectra_ui.freq_scale);
                    let s1 = ir_spectrum_from_modes(
                        "FWHM 10 cm^-1",
                        &scaled,
                        10.0,
                        LineShape::Lorentzian,
                    );
                    let s2 = ir_spectrum_from_modes(
                        "FWHM 20 cm^-1",
                        &scaled,
                        20.0,
                        LineShape::Lorentzian,
                    );
                    let s3 = ir_spectrum_from_modes(
                        "FWHM 35 cm^-1",
                        &scaled,
                        35.0,
                        LineShape::Lorentzian,
                    );
                    build_waterfall_3d_surface(&[&s1, &s2, &s3], "Broadening Slices")
                } else {
                    ui.label(
                        RichText::new("Open a frequency `.log` or add conformers to Mixture Editor to render a 3D Spectra Waterfall.")
                            .small(),
                    );
                    return;
                }
            }
        };

        let vertices: Vec<SurfaceVertex> = graph_mesh
            .vertices
            .iter()
            .zip(&graph_mesh.normals)
            .zip(&graph_mesh.colors)
            .map(|((&position, &normal), &color)| SurfaceVertex {
                position,
                normal,
                color: [
                    color[0],
                    color[1],
                    color[2],
                    state.graph_3d_ui.surface_alpha,
                ],
            })
            .collect();
        let mut lines = Vec::new();
        for &(a, b, col) in &graph_mesh.grid_lines {
            if !state.graph_3d_ui.show_wireframe && col[3] < 0.8 {
                continue;
            }
            lines.push(LineVertex {
                position: a,
                color: col,
            });
            lines.push(LineVertex {
                position: b,
                color: col,
            });
        }
        let scene = Arc::new(RenderScene {
            scene_id: next_scene_id(),
            lines,
            surfaces: vec![SurfaceRenderMesh {
                vertices,
                indices: graph_mesh.indices,
                mode: SurfaceDisplayMode::Solid,
            }],
            radius: 5.2,
            ..Default::default()
        });
        state.graph_3d_ui.cached = Some(CachedGraph3D {
            sig,
            scene,
            x_label: graph_mesh.x_label,
            y_label: graph_mesh.y_label,
            z_label: graph_mesh.z_label,
            val_min: graph_mesh.val_min,
            val_max: graph_mesh.val_max,
        });
    }

    let Some(cached) = &state.graph_3d_ui.cached else {
        return;
    };

    ui.label(
        RichText::new(format!(
            "Axes: X = {} | Y = {} | Z = {} | Range: [{:.2}, {:.2}]",
            cached.x_label, cached.y_label, cached.z_label, cached.val_min, cached.val_max
        ))
        .small()
        .color(Color32::from_rgb(175, 215, 255)),
    );

    let avail = ui.available_size();
    let plot_h = avail.y.clamp(220.0, 520.0);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(avail.x, plot_h), Sense::click_and_drag());
    with_tip(&resp, ui, HelpTopic::Graph3DResults, &mut state.help_ui);

    // GaussView-style 3D graph navigation
    if resp.dragged_by(egui::PointerButton::Primary) {
        let d = resp.drag_delta();
        if ui.input(|i| i.modifiers.shift) {
            state.graph_3d_ui.camera.pan(d.x, d.y, rect.height());
        } else {
            state.graph_3d_ui.camera.orbit(d.x, d.y);
        }
    }
    if resp.dragged_by(egui::PointerButton::Middle) {
        let d = resp.drag_delta();
        state.graph_3d_ui.camera.pan(d.x, d.y, rect.height());
    }
    if resp.dragged_by(egui::PointerButton::Secondary) {
        let d = resp.drag_delta();
        let zoom_f = (1.0 + d.y * 0.008).clamp(0.8, 1.25);
        state.graph_3d_ui.camera.zoom(zoom_f);
        if d.x.abs() > 0.01 {
            let fwd = state.graph_3d_ui.camera.orientation * glam::Vec3::Z;
            state.graph_3d_ui.camera.orientation =
                (glam::Quat::from_axis_angle(fwd.normalize(), -d.x * 0.008)
                    * state.graph_3d_ui.camera.orientation)
                    .normalize();
        }
    }
    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.1 {
            state
                .graph_3d_ui
                .camera
                .zoom((1.0 - scroll * 0.0015).clamp(0.75, 1.35));
        }
    }

    let bg = state.theme_tokens.viewport_bg_rgb;
    ui.painter().rect_filled(
        rect,
        4.0,
        Color32::from_rgb(
            (bg[0] * 255.0) as u8,
            (bg[1] * 255.0) as u8,
            (bg[2] * 255.0) as u8,
        ),
    );
    ui.painter().add(egui_wgpu::Callback::new_paint_callback(
        rect,
        MoleculeRenderCallback {
            slot_id: 100_002,
            scene: Arc::clone(&cached.scene),
            camera: state.graph_3d_ui.camera.clone(),
            viewport_size: [rect.width(), rect.height()],
            fog_color_density: [bg[0], bg[1], bg[2], 0.0],
            clip_params: [0.0, -0.5, -80.0, state.graph_3d_ui.camera.distance],
        },
    ));

    if let Some(hover_pos) = resp.hover_pos()
        && let Some(surface) = cached.scene.surfaces.first()
        && !surface.vertices.is_empty()
    {
        let vp = state.graph_3d_ui.camera.view_proj_matrix(rect);
        let mut best_dist2 = 18.0_f32 * 18.0_f32;
        let mut best_pos: Option<[f32; 3]> = None;
        for v in &surface.vertices {
            let p = vp * glam::Vec4::new(v.position[0], v.position[1], v.position[2], 1.0);
            if p.w > 0.001 {
                let ndc_x = p.x / p.w;
                let ndc_y = p.y / p.w;
                let sx = rect.left() + (ndc_x * 0.5 + 0.5) * rect.width();
                let sy = rect.top() + (0.5 - ndc_y * 0.5) * rect.height();
                let d2 = (sx - hover_pos.x).powi(2) + (sy - hover_pos.y).powi(2);
                if d2 < best_dist2 {
                    best_dist2 = d2;
                    best_pos = Some(v.position);
                }
            }
        }
        if let Some([vx, vy, vz]) = best_pos {
            let msg = format!(
                "{}: {:.2} | {}: {:.2} | {}: {:.3}",
                cached.x_label, vx, cached.z_label, vz, cached.y_label, vy
            );
            resp.clone().on_hover_text(msg);
        }
    }
}
