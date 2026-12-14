//! GaussView-style Results helpers (`Molecule Group Table`, `View / Edit File`)
//! and live 3D `Builder Fragment` preview widget.

use std::sync::Arc;

use egui::{RichText, Sense, Ui};
use egui_extras::{Column, TableBuilder};
use molecular_renderer::{MoleculeRenderCallback, RenderScene};
use molecular_visualization::DisplayOptions;
use molecule_builder::place_fragment;
use molecule_model::Molecule;

use crate::WorkbenchState;
use crate::help_system::{HelpTopic, with_tip};

pub fn draw_builder_fragment_preview(ui: &mut Ui, state: &mut WorkbenchState) {
    let Some(tpl) = state.active_fragment() else {
        return;
    };

    let scene = if let Some((cached_name, cached_scene)) = &state.builder_preview_scene
        && cached_name == &tpl.name
    {
        Arc::clone(cached_scene)
    } else {
        let mut preview_mol = Molecule::new(0, tpl.name.clone());
        let _ = place_fragment(&mut preview_mol, &tpl, [0.0, 0.0, 0.0]);
        if tpl.id == "el_ghost" {
            for atom in &mut preview_mol.atoms {
                if atom.kind == molecule_model::AtomKind::Dummy {
                    atom.kind = molecule_model::AtomKind::Ghost;
                }
            }
        }
        let opts = DisplayOptions::default();
        let built = Arc::new(RenderScene::from_options(
            &preview_mol,
            &opts,
            None,
            None,
            None,
        ));
        state.builder_preview_scene = Some((tpl.name.clone(), Arc::clone(&built)));
        built
    };

    if state.builder_preview_tpl_name != tpl.name {
        state.builder_preview_tpl_name = tpl.name.clone();
        state.builder_preview_camera.set_isometric();
        state
            .builder_preview_camera
            .fit_bounds(scene.center, scene.radius.max(1.25));
    }

    ui.horizontal(|ui| {
        ui.strong("3D Preview");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .small_button("Reset")
                .on_hover_text("Reset Isometric View")
                .clicked()
            {
                state.builder_preview_camera.set_isometric();
                state
                    .builder_preview_camera
                    .fit_bounds(scene.center, scene.radius.max(1.25));
            }
            ui.add(
                egui::Label::new(
                    RichText::new(&tpl.name)
                        .color(state.theme_tokens.text_accent)
                        .small(),
                )
                .truncate(),
            );
        });
    });

    let width = ui.available_width().max(120.0);
    let preview_h = if width >= 260.0 && ui.available_height() >= 250.0 {
        220.0
    } else {
        172.0
    };
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(width, preview_h), Sense::click_and_drag());
    with_tip(&resp, ui, HelpTopic::BuilderFragments, &mut state.help_ui);

    if resp.dragged_by(egui::PointerButton::Primary)
        || resp.dragged_by(egui::PointerButton::Secondary)
    {
        let d = resp.drag_delta();
        state.builder_preview_camera.orbit(d.x, d.y);
    }
    if resp.hovered() {
        let scroll = ui.ctx().input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.5 {
            state
                .builder_preview_camera
                .zoom((1.0 - scroll * 0.0025).clamp(0.7, 1.4));
        }
    }
    if resp.double_clicked() {
        state.builder_preview_camera.set_isometric();
        state
            .builder_preview_camera
            .fit_bounds(scene.center, scene.radius.max(1.25));
    }

    let bg = state.theme_tokens.toolbar_bg;
    ui.painter().rect_filled(rect, 4.0, bg);
    ui.painter().rect_stroke(
        rect,
        4.0,
        egui::Stroke::new(1.0, state.theme_tokens.border_variant),
        egui::StrokeKind::Inside,
    );
    ui.painter().add(egui_wgpu::Callback::new_paint_callback(
        rect,
        MoleculeRenderCallback {
            slot_id: 100_001,
            scene,
            camera: state.builder_preview_camera.clone(),
            viewport_size: [rect.width(), rect.height()],
            fog_color_density: [
                f32::from(bg.r()) / 255.0,
                f32::from(bg.g()) / 255.0,
                f32::from(bg.b()) / 255.0,
                0.0,
            ],
            clip_params: [0.0, -0.5, -80.0, 5.0],
        },
    ));
    let hint = if rect.width() < 235.0 {
        "Drag | Scroll | Dbl-click"
    } else {
        "Drag to rotate | Scroll to zoom | Dbl-click reset"
    };
    ui.painter()
        .with_clip_rect(rect.shrink2(egui::vec2(4.0, 2.0)))
        .text(
            rect.left_bottom() + egui::vec2(6.0, -4.0),
            egui::Align2::LEFT_BOTTOM,
            hint,
            egui::FontId::proportional(9.5),
            state.theme_tokens.text_muted,
        );
}

pub fn draw_molecule_group_table(ui: &mut Ui, state: &mut WorkbenchState) {
    let Some(group) = state.active_group().cloned() else {
        ui.label("No active Molecule Group.");
        return;
    };
    ui.heading(format!(
        "Molecule Group Table: {} ({} frames)",
        group.name,
        group.frames.len()
    ));
    let min_e = group
        .frames
        .iter()
        .filter_map(|m| m.metadata.energy_hartree)
        .fold(f64::INFINITY, f64::min);

    let mut select_frame: Option<usize> = None;
    TableBuilder::new(ui)
        .striped(true)
        .column(Column::auto().at_least(50.0))
        .column(Column::auto().at_least(150.0))
        .column(Column::auto().at_least(55.0))
        .column(Column::auto().at_least(125.0))
        .column(Column::remainder())
        .header(20.0, |mut h| {
            h.col(|ui| {
                ui.strong("Frame");
            });
            h.col(|ui| {
                ui.strong("Title");
            });
            h.col(|ui| {
                ui.strong("Atoms");
            });
            h.col(|ui| {
                ui.strong("Energy (Ha)");
            });
            h.col(|ui| {
                ui.strong("Rel (kcal/mol)");
            });
        })
        .body(|body| {
            body.rows(20.0, group.frames.len(), |mut row| {
                let idx = row.index();
                let m = &group.frames[idx];
                let active = idx == group.active_frame;
                row.col(|ui| {
                    let r = ui.selectable_label(active, format!("M{}", idx + 1));
                    with_tip(&r, ui, HelpTopic::MoleculeGroupTable, &mut state.help_ui);
                    if r.clicked() {
                        select_frame = Some(idx);
                    }
                });
                row.col(|ui| {
                    ui.label(&m.title);
                });
                row.col(|ui| {
                    ui.label(format!("{}", m.atoms.len()));
                });
                row.col(|ui| {
                    if let Some(e) = m.metadata.energy_hartree {
                        ui.monospace(format!("{e:.6}"));
                    } else {
                        ui.label("-");
                    }
                });
                row.col(|ui| {
                    if let Some(e) = m.metadata.energy_hartree
                        && min_e.is_finite()
                    {
                        ui.monospace(format!("{:.2}", (e - min_e) * 627.509_474_063_1));
                    } else {
                        ui.label("-");
                    }
                });
            });
        });

    if let Some(f) = select_frame
        && let Some(g) = state.active_group_mut()
    {
        g.active_frame = f;
        state.fit_all_cameras();
    }
}

pub fn draw_view_file_panel(ui: &mut Ui, state: &mut WorkbenchState) {
    let tokens = state.theme_tokens.clone();

    // Only auto-switch to Live Job Log once when a NEW running job ID starts,
    // so the user can freely inspect `Input Deck` or `Opened File` while jobs run!
    let active_running_id = state
        .job_manager
        .jobs
        .iter()
        .rev()
        .find(|j| {
            matches!(
                j.status,
                job_manager::JobStatus::Running | job_manager::JobStatus::Queued
            )
        })
        .map(|j| j.id);
    if state.follow_running_job
        && let Some(run_id) = active_running_id
        && state.last_auto_followed_job_id != Some(run_id)
    {
        state.last_auto_followed_job_id = Some(run_id);
        state.following_job_id = Some(run_id);
        state.log_viewer_mode = crate::LogViewerMode::AutoFollowJob;
    }

    let bound_job = state
        .following_job_id
        .and_then(|id| state.job_manager.jobs.iter().find(|j| j.id == id))
        .or_else(|| state.job_manager.jobs.last())
        .cloned();

    // Top Zed Controls Bar (No duplicate heading; OS window header already shows subtitle)
    egui::Frame::new()
        .fill(tokens.toolbar_bg)
        .stroke(egui::Stroke::new(1.0, tokens.border_variant))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (mode, lbl) in [
                    (crate::LogViewerMode::AutoFollowJob, "Live Job Log"),
                    (crate::LogViewerMode::InputDeckPreview, "Input Deck"),
                    (crate::LogViewerMode::OpenedFile, "Opened File"),
                ] {
                    if crate::zed_widgets::zed_pill(
                        ui,
                        &tokens,
                        state.log_viewer_mode == mode,
                        lbl,
                        None,
                    )
                    .clicked()
                    {
                        state.log_viewer_mode = mode;
                        state.file_viewer_edit_mode = false;
                    }
                }
                ui.separator();
                ui.checkbox(&mut state.follow_running_job, "Follow Running Job")
                    .on_hover_text("Automatically track any running or newly launched job live.");

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if state.log_viewer_mode != crate::LogViewerMode::AutoFollowJob {
                        ui.toggle_value(&mut state.file_viewer_edit_mode, "Edit Text");
                    }
                    if crate::icons::icon_button(
                        ui,
                        crate::icons::Icon::FileSave,
                        "Save Text...",
                        tokens.text,
                    )
                    .clicked()
                    {
                        let save_body = match state.log_viewer_mode {
                            crate::LogViewerMode::AutoFollowJob => bound_job
                                .as_ref()
                                .map(|j| {
                                    if !matches!(
                                        j.status,
                                        job_manager::JobStatus::Running
                                            | job_manager::JobStatus::Queued
                                    ) && j.output_path.exists()
                                    {
                                        std::fs::read_to_string(&j.output_path).unwrap_or_else(
                                            |_| {
                                                j.live_lines
                                                    .iter()
                                                    .cloned()
                                                    .collect::<Vec<_>>()
                                                    .join("\n")
                                            },
                                        )
                                    } else {
                                        j.live_lines.iter().cloned().collect::<Vec<_>>().join("\n")
                                    }
                                })
                                .unwrap_or_else(|| state.file_viewer_text.clone()),
                            crate::LogViewerMode::InputDeckPreview => state
                                .active_group()
                                .map(|g| state.calc_setup_ui.spec.render_gjf(g))
                                .unwrap_or_default(),
                            crate::LogViewerMode::OpenedFile => state.file_viewer_text.clone(),
                        };
                        if let Some(path) = rfd::FileDialog::new()
                            .set_file_name("openqb_output.log")
                            .save_file()
                            && std::fs::write(&path, save_body).is_ok()
                        {
                            state.status_message = format!("Saved {}", path.display());
                        }
                    }
                });
            });
        });

    ui.add_space(6.0);

    // Status & Telemetry Strip
    if state.log_viewer_mode == crate::LogViewerMode::AutoFollowJob
        && let Some(job) = &bound_job
    {
        let (st_txt, st_col) = match job.status {
            job_manager::JobStatus::Queued => ("Queued", tokens.text_muted),
            job_manager::JobStatus::Running => ("Streaming Live", tokens.status_warning),
            job_manager::JobStatus::Cancelling => ("Cancelling...", tokens.status_warning),
            job_manager::JobStatus::Completed => ("Completed", tokens.status_success),
            job_manager::JobStatus::Failed(c) => {
                let _ = c;
                ("Failed", tokens.status_error)
            }
            job_manager::JobStatus::Cancelled => ("Cancelled", tokens.status_warning),
        };
        ui.horizontal_wrapped(|ui| {
            crate::zed_widgets::zed_status_dot(ui, &tokens, st_col, st_txt);
            ui.label(
                RichText::new(format!(
                    "#{} {} · {} ({}) · {:.1}s",
                    job.id, job.name, job.engine_id, job.backend, job.elapsed_secs
                ))
                .small()
                .strong()
                .color(tokens.text),
            );
            if let Some(e) = job.scf_energies_ha.last() {
                ui.label(
                    RichText::new(format!("· SCF = {e:.8} Ha"))
                        .monospace()
                        .small()
                        .color(tokens.text_accent),
                );
            }
            if let Some(opt_e) = job.opt_energies_ha.last() {
                ui.label(
                    RichText::new(format!(
                        "· Opt ({} steps) = {opt_e:.8} Ha",
                        job.opt_energies_ha.len()
                    ))
                    .monospace()
                    .small()
                    .color(tokens.status_success),
                );
            }
            if !matches!(
                job.status,
                job_manager::JobStatus::Running | job_manager::JobStatus::Queued
            ) && job.output_path.exists()
                && ui.small_button("Load Full Output into Workspace").clicked()
            {
                state.open_path(&job.output_path);
            }
        });
    } else if state.log_viewer_mode == crate::LogViewerMode::OpenedFile {
        if let Some(log) = &state.active_log {
            let term_badge = if log.normal_termination {
                ("Normal termination", tokens.status_success)
            } else {
                ("Incomplete / Warning", tokens.status_warning)
            };
            ui.horizontal_wrapped(|ui| {
                crate::zed_widgets::zed_status_dot(ui, &tokens, term_badge.1, term_badge.0);
                ui.label(
                    RichText::new(format!(
                        "Opt steps: {} | Modes: {}",
                        log.optimization_steps.len(),
                        log.normal_modes.len()
                    ))
                    .small()
                    .color(tokens.text_muted),
                );
            });
        }
        if let Some(path) = state.last_opened_path.clone() {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("File: {}", path.display()))
                        .small()
                        .color(tokens.text_muted),
                );
                if ui.small_button("Reload").clicked() {
                    state.open_path(&path);
                }
            });
        }
    } else if let Some(group) = state.active_group() {
        ui.label(
            RichText::new(format!(
                "Active Molecule Deck Preview: {} ({} atoms)",
                group.name,
                group.active().map(|m| m.atoms.len()).unwrap_or(0)
            ))
            .small()
            .color(tokens.text_muted),
        );
    }

    ui.add_space(4.0);

    // Show verbatim OpenQC / execution telemetry block (when present in the log) without recalculating
    if state.log_viewer_mode != crate::LogViewerMode::InputDeckPreview {
        let telem_lines = if state.log_viewer_mode == crate::LogViewerMode::AutoFollowJob
            && let Some(job) = &bound_job
            && !job.telemetry_lines.is_empty()
        {
            job.telemetry_lines.clone()
        } else {
            job_manager::telemetry::extract_telemetry_report_lines(&state.file_viewer_text)
        };
        if !telem_lines.is_empty() {
            egui::Frame::new()
                .fill(tokens.toolbar_bg)
                .stroke(egui::Stroke::new(1.0, tokens.border_variant))
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::symmetric(8, 6))
                .show(ui, |ui| {
                    egui::CollapsingHeader::new(
                        RichText::new("Execution Telemetry & Benchmark Report")
                            .strong()
                            .small()
                            .color(tokens.text_accent),
                    )
                    .default_open(true)
                    .show(ui, |ui| {
                        egui::ScrollArea::horizontal()
                            .id_salt("log_viewer_telemetry_hscroll")
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(telem_lines.join("\n"))
                                            .monospace()
                                            .size(11.0)
                                            .color(tokens.text),
                                    )
                                    .extend(),
                                );
                            });
                    });
                });
            ui.add_space(4.0);
        }
    }

    // Prepare display buffer cleanly without getting stuck on a stale starter `.gjf`.
    let mut stick_bottom = false;
    let is_streaming_job = state.log_viewer_mode == crate::LogViewerMode::AutoFollowJob
        && bound_job.as_ref().is_some_and(|j| {
            matches!(
                j.status,
                job_manager::JobStatus::Running | job_manager::JobStatus::Queued
            )
        });

    if state.log_viewer_mode == crate::LogViewerMode::AutoFollowJob {
        if let Some(job) = &bound_job {
            if is_streaming_job {
                stick_bottom = true;
            } else if job.output_path.exists()
                && state.last_opened_path.as_ref() == Some(&job.output_path)
                && !state.file_viewer_text.is_empty()
            {
                // Show loaded completed disk log in `state.file_viewer_text`.
            } else if job.output_path.exists()
                && job
                    .output_path
                    .metadata()
                    .is_ok_and(|m| m.len() < 8_000_000)
                && let Ok(disk_txt) = std::fs::read_to_string(&job.output_path)
                && !disk_txt.trim().is_empty()
            {
                state.last_opened_path = Some(job.output_path.clone());
                state.file_viewer_text = disk_txt;
            }
        } else if let Some(group) = state.active_group() {
            state.file_viewer_text = state.calc_setup_ui.spec.render_gjf(group);
        }
    } else if state.log_viewer_mode == crate::LogViewerMode::InputDeckPreview
        && let Some(group) = state.active_group()
    {
        state.file_viewer_text = state.calc_setup_ui.spec.render_gjf(group);
    }

    egui::Frame::new()
        .fill(tokens.elevated_surface_bg)
        .stroke(egui::Stroke::new(1.0, tokens.border_variant))
        .corner_radius(egui::CornerRadius::same(6))
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            if is_streaming_job && let Some(job) = &bound_job {
                let total = job.live_lines.len().max(1);
                let row_h = 16.0_f32;
                egui::ScrollArea::both()
                    .auto_shrink([false, false])
                    .stick_to_bottom(stick_bottom)
                    .show_rows(ui, row_h, total, |ui, row_range| {
                        for idx in row_range {
                            let line = job
                                .live_lines
                                .get(idx)
                                .map(String::as_str)
                                .unwrap_or("Waiting for engine output...");
                            ui.add(
                                egui::Label::new(
                                    RichText::new(line)
                                        .monospace()
                                        .size(12.0)
                                        .color(tokens.text),
                                )
                                .extend(),
                            );
                        }
                    });
            } else if state.log_viewer_mode == crate::LogViewerMode::AutoFollowJob
                && let Some(job) = &bound_job
                && (state.last_opened_path.as_ref() != Some(&job.output_path)
                    || state.file_viewer_text.is_empty())
            {
                let total = job.live_lines.len().max(1);
                let row_h = 16.0_f32;
                egui::ScrollArea::both()
                    .auto_shrink([false, false])
                    .show_rows(ui, row_h, total, |ui, row_range| {
                        for idx in row_range {
                            let line = job
                                .live_lines
                                .get(idx)
                                .map(String::as_str)
                                .unwrap_or("No log output recorded.");
                            ui.add(
                                egui::Label::new(
                                    RichText::new(line)
                                        .monospace()
                                        .size(12.0)
                                        .color(tokens.text),
                                )
                                .extend(),
                            );
                        }
                    });
            } else if state.file_viewer_edit_mode
                && state.log_viewer_mode != crate::LogViewerMode::AutoFollowJob
            {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut state.file_viewer_text)
                            .code_editor()
                            .desired_width(f32::INFINITY)
                            .desired_rows(28),
                    );
                });
            } else {
                let total_lines = state.ensure_viewer_line_ranges();
                let row_h = 16.0_f32;
                egui::ScrollArea::both()
                    .auto_shrink([false, false])
                    .show_rows(ui, row_h, total_lines, |ui, row_range| {
                        for idx in row_range {
                            let (start, end) = state.file_viewer_line_ranges[idx];
                            let line = &state.file_viewer_text[start..end];
                            ui.add(
                                egui::Label::new(
                                    RichText::new(line)
                                        .monospace()
                                        .size(12.0)
                                        .color(tokens.text),
                                )
                                .extend(),
                            );
                        }
                    });
            }
        });
}
