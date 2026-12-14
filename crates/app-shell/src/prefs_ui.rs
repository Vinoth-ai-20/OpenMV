//! Zed-styled categorized Preferences panel (`Theme & Appearance`, `Display Format`,
//! `Building & Clean`, `External Engines`, `Calculation Defaults`), persisted to TOML.

use egui::{CornerRadius, Frame, Margin, RichText, Stroke, Ui};
use preferences::{AppPreferences, DisplayStyle, ThemeMode, UiDensity};

use crate::WorkbenchState;
use crate::calc_setup_ui::draw_calc_setup;
use crate::theme::ZedTokens;
use crate::zed_widgets::{zed_pill, zed_status_dot};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrefsCategory {
    ThemeAndLayout,
    DisplayFormat,
    BuildingAndClean,
    ExternalEngines,
    JobDefaults,
}

pub struct PrefsUiState {
    pub category: PrefsCategory,
}

impl Default for PrefsUiState {
    fn default() -> Self {
        Self {
            category: PrefsCategory::ThemeAndLayout,
        }
    }
}

pub fn draw_preferences_panel(ui: &mut Ui, state: &mut WorkbenchState) {
    let tokens = state.theme_tokens.clone();
    let avail_w = ui.available_width();
    let avail_h = ui.available_height().max(460.0);
    let nav_w = 205.0_f32.min(avail_w * 0.30).max(165.0);
    let body_w = (avail_w - nav_w - 12.0).max(300.0);

    ui.horizontal_top(|ui| {
        // Left Category Navigation Sidebar Card
        ui.allocate_ui_with_layout(
            egui::vec2(nav_w, avail_h),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                Frame::new()
                    .fill(tokens.toolbar_bg)
                    .stroke(Stroke::new(1.0, tokens.border_variant))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_min_width(nav_w - 22.0);
                        ui.label(
                            RichText::new("CATEGORIES")
                                .small()
                                .strong()
                                .color(tokens.text_muted),
                        );
                        ui.add_space(6.0);
                        for (cat, lbl) in [
                            (PrefsCategory::ThemeAndLayout, "Theme & Appearance"),
                            (PrefsCategory::DisplayFormat, "Display Format"),
                            (PrefsCategory::BuildingAndClean, "Building & Clean"),
                            (PrefsCategory::ExternalEngines, "External Engines"),
                            (PrefsCategory::JobDefaults, "Calc Defaults & Schemes"),
                        ] {
                            let active = state.prefs_ui.category == cat;
                            let fill = if active {
                                tokens.border_selected
                            } else {
                                tokens.element_bg
                            };
                            let stroke = if active {
                                tokens.border_focused
                            } else {
                                tokens.border_variant
                            };
                            let text_col = if active {
                                tokens.text
                            } else {
                                tokens.text_muted
                            };
                            let btn = egui::Button::new(
                                RichText::new(lbl).small().color(text_col).strong(),
                            )
                            .min_size(egui::vec2(nav_w - 22.0, 26.0))
                            .fill(fill)
                            .stroke(Stroke::new(1.0, stroke))
                            .corner_radius(CornerRadius::same(4));
                            if ui.add(btn).clicked() {
                                state.prefs_ui.category = cat;
                            }
                            ui.add_space(2.0);
                        }

                        ui.add_space(10.0);
                        ui.separator();
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("ACTIONS")
                                .small()
                                .strong()
                                .color(tokens.text_muted),
                        );
                        ui.add_space(4.0);

                        if ui
                            .add(
                                egui::Button::new(RichText::new("Apply Display to Views").small())
                                    .min_size(egui::vec2(nav_w - 22.0, 24.0)),
                            )
                            .clicked()
                        {
                            state.refresh_theme_tokens();
                            for vp in state.viewports.values_mut() {
                                vp.options.style = state.prefs.display.default_style;
                                vp.options.show_hydrogens = state.prefs.display.show_hydrogens;
                                vp.options.show_dummy_atoms = state.prefs.display.show_dummy_atoms;
                                vp.options.show_xy_plane = state.prefs.display.show_xy_plane;
                                if !state.prefs.workspace_layout.sync_viewport_bg_with_theme {
                                    vp.options.background_rgb = state.prefs.display.background_rgb;
                                }
                                vp.options.depth_fog = state.prefs.display.depth_cue_fog;
                                vp.camera.perspective = state.prefs.display.perspective;
                            }
                            state.pending_sibling_repaint = true;
                            state.status_message =
                                "Applied display preferences to open views".into();
                        }
                        ui.add_space(2.0);
                        if ui
                            .add(
                                egui::Button::new(RichText::new("Save Preferences TOML").small())
                                    .min_size(egui::vec2(nav_w - 22.0, 24.0)),
                            )
                            .clicked()
                        {
                            let p = AppPreferences::default_config_path();
                            match state.prefs.save_to_file(&p) {
                                Ok(()) => {
                                    state.status_message =
                                        format!("Saved preferences to {}", p.display());
                                }
                                Err(e) => {
                                    state.status_message = format!("Preferences save error: {e}");
                                }
                            }
                        }
                        ui.add_space(2.0);
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Restore Defaults")
                                        .small()
                                        .color(tokens.status_warning),
                                )
                                .min_size(egui::vec2(nav_w - 22.0, 24.0)),
                            )
                            .clicked()
                        {
                            state.prefs = AppPreferences::default();
                            state.refresh_theme_tokens();
                            state.pending_sibling_repaint = true;
                            state.status_message = "Restored default preferences".into();
                        }
                    });
            },
        );

        ui.add_space(8.0);

        // Right Content Area
        ui.allocate_ui_with_layout(
            egui::vec2(body_w, avail_h),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("prefs_body", state.prefs_ui.category as u8))
                    .auto_shrink([false, false])
                    .show(ui, |ui| match state.prefs_ui.category {
                        PrefsCategory::ThemeAndLayout => draw_theme_and_layout(ui, state, &tokens),
                        PrefsCategory::DisplayFormat => draw_display_format(ui, state, &tokens),
                        PrefsCategory::BuildingAndClean => draw_building_clean(ui, state, &tokens),
                        PrefsCategory::ExternalEngines => draw_external_engines(ui, state, &tokens),
                        PrefsCategory::JobDefaults => draw_calc_setup(ui, state),
                    });
            },
        );
    });
}

fn draw_theme_and_layout(ui: &mut Ui, state: &mut WorkbenchState, tokens: &ZedTokens) {
    // Card 1: Theme Gallery & Appearance
    Frame::new()
        .fill(tokens.elevated_surface_bg)
        .stroke(Stroke::new(1.0, tokens.border_variant))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.strong("System Theme & Appearance");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if zed_pill(ui, tokens, false, "Import Zed JSON...", None).clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .add_filter("Zed Theme JSON", &["json"])
                            .pick_file()
                    {
                        state.prefs.workspace_layout.custom_theme_path =
                            Some(path.to_string_lossy().into_owned());
                        state.prefs.workspace_layout.theme_mode = ThemeMode::CustomJson;
                        state.refresh_theme_tokens();
                        state.pending_sibling_repaint = true;
                    }
                });
            });
            ui.add_space(6.0);

            ui.horizontal_wrapped(|ui| {
                for mode in ThemeMode::BUILTIN {
                    let t = ZedTokens::resolve(mode, None);
                    let selected = state.prefs.workspace_layout.theme_mode == mode;
                    let fill = if selected {
                        tokens.border_selected
                    } else {
                        tokens.toolbar_bg
                    };
                    let stroke = if selected {
                        tokens.border_focused
                    } else {
                        tokens.border_variant
                    };
                    let card_resp = Frame::new()
                        .fill(fill)
                        .stroke(Stroke::new(1.0, stroke))
                        .corner_radius(CornerRadius::same(5))
                        .inner_margin(Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                for swatch in [t.background, t.elevated_surface_bg, t.text_accent] {
                                    let (r, _) = ui.allocate_exact_size(
                                        egui::vec2(10.0, 10.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().rect_filled(r, 2.0, swatch);
                                }
                                let mut rt =
                                    RichText::new(mode.label()).small().color(if selected {
                                        tokens.text
                                    } else {
                                        tokens.text_muted
                                    });
                                if selected {
                                    rt = rt.strong();
                                }
                                ui.label(rt);
                            });
                        })
                        .response
                        .interact(egui::Sense::click());
                    if card_resp.clicked() {
                        state.prefs.workspace_layout.theme_mode = mode;
                        state.refresh_theme_tokens();
                        state.pending_sibling_repaint = true;
                        state.status_message = format!("Applied theme: {}", mode.label());
                    }
                }
                if state.prefs.workspace_layout.custom_theme_path.is_some()
                    && zed_pill(
                        ui,
                        tokens,
                        state.prefs.workspace_layout.theme_mode == ThemeMode::CustomJson,
                        "Custom JSON",
                        None,
                    )
                    .clicked()
                {
                    state.prefs.workspace_layout.theme_mode = ThemeMode::CustomJson;
                    state.refresh_theme_tokens();
                    state.pending_sibling_repaint = true;
                }
            });

            if let Some(custom_path) = &state.prefs.workspace_layout.custom_theme_path {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!("Custom Theme File: {custom_path}"))
                        .small()
                        .color(tokens.text_muted),
                );
            }

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);

            egui::Grid::new("prefs_layout_grid")
                .num_columns(2)
                .spacing([14.0, 6.0])
                .show(ui, |ui| {
                    ui.label("UI Density:");
                    ui.horizontal(|ui| {
                        for (d, lbl) in [
                            (UiDensity::Compact, "Compact"),
                            (UiDensity::Comfortable, "Comfortable"),
                        ] {
                            if zed_pill(
                                ui,
                                tokens,
                                state.prefs.workspace_layout.density == d,
                                lbl,
                                None,
                            )
                            .clicked()
                            {
                                state.prefs.workspace_layout.density = d;
                                state.pending_sibling_repaint = true;
                            }
                        }
                    });
                    ui.end_row();

                    ui.label("3D Backdrop:");
                    if ui
                        .checkbox(
                            &mut state.prefs.workspace_layout.sync_viewport_bg_with_theme,
                            "Sync 3D Viewport Background with Active Theme",
                        )
                        .changed()
                    {
                        state.refresh_theme_tokens();
                        state.pending_sibling_repaint = true;
                    }
                    ui.end_row();

                    ui.label("Canvas HUD:");
                    ui.checkbox(
                        &mut state.prefs.workspace_layout.show_floating_hud,
                        "Show Translucent 3D Viewport HUD & Floating SmartSlide",
                    );
                    ui.end_row();

                    ui.label("Window Mode:");
                    ui.checkbox(
                        &mut state.prefs.workspace_layout.unified_single_window,
                        "Unified Single-Window Dock Workspace (Wayland-Safe)",
                    );
                    ui.end_row();
                });
        });

    ui.add_space(8.0);

    // Card 2: Keyboard Shortcuts
    Frame::new()
        .fill(tokens.elevated_surface_bg)
        .stroke(Stroke::new(1.0, tokens.border_variant))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.strong("Keyboard Shortcuts (Keymap)");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if zed_pill(ui, tokens, false, "Reset Defaults", None).clicked() {
                        state.prefs.keymap = preferences::KeymapPrefs::default();
                        state.status_message = "Reset keyboard shortcuts to defaults".into();
                    }
                });
            });
            ui.add_space(6.0);
            let km = &mut state.prefs.keymap;
            egui::Grid::new("prefs_keymap_grid")
                .num_columns(4)
                .spacing([14.0, 6.0])
                .show(ui, |ui| {
                    let entries = [
                        ("Run Calculation", &mut km.run_calc),
                        ("Calculation Setup", &mut km.calc_setup),
                        ("Molecule Builder", &mut km.builder),
                        ("Job Manager", &mut km.job_manager),
                        ("Log Viewer", &mut km.log_viewer),
                        ("Preferences", &mut km.preferences),
                        ("Atom List Editor", &mut km.atom_list),
                        ("Results & Spectra", &mut km.spectra),
                    ];
                    for (idx, (lbl, binding)) in entries.into_iter().enumerate() {
                        ui.label(RichText::new(lbl).small().color(tokens.text_muted));
                        ui.add(egui::TextEdit::singleline(binding).desired_width(105.0));
                        if idx % 2 == 1 {
                            ui.end_row();
                        }
                    }
                });
        });

    ui.add_space(8.0);

    // Card 3: Separate OS Tool Windows
    Frame::new()
        .fill(tokens.elevated_surface_bg)
        .stroke(Stroke::new(1.0, tokens.border_variant))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.strong("Separate OS Tool Windows");
            ui.add_space(6.0);
            egui::Grid::new("prefs_os_windows_grid")
                .num_columns(2)
                .spacing([24.0, 6.0])
                .show(ui, |ui| {
                    ui.checkbox(
                        &mut state.win_log_viewer_open,
                        "Log & Output Viewer (Ctrl+L)",
                    );
                    ui.checkbox(&mut state.win_builder_open, "Molecule Builder (Ctrl+B)");
                    ui.end_row();
                    ui.checkbox(&mut state.win_calc_setup_open, "Calculation Setup (Ctrl+G)");
                    ui.checkbox(
                        &mut state.win_atom_list_open,
                        "Atom List Editor (Ctrl+Shift+A)",
                    );
                    ui.end_row();
                    ui.checkbox(
                        &mut state.win_job_manager_open,
                        "Job Manager & Clusters (Ctrl+J)",
                    );
                    ui.checkbox(&mut state.win_help_open, "Help & Tutorials (F1)");
                    ui.end_row();
                });
        });
}

fn draw_display_format(ui: &mut Ui, state: &mut WorkbenchState, tokens: &ZedTokens) {
    let d = &mut state.prefs.display;
    Frame::new()
        .fill(tokens.elevated_surface_bg)
        .stroke(Stroke::new(1.0, tokens.border_variant))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.strong("3D Viewport Display Defaults");
            ui.add_space(8.0);
            egui::Grid::new("prefs_display_grid")
                .num_columns(2)
                .spacing([16.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Background Presets:");
                    ui.horizontal_wrapped(|ui| {
                        for (lbl, rgb) in [
                            ("Slate Dark", [0.09_f32, 0.11, 0.14]),
                            ("Periwinkle", [0.47, 0.47, 0.78]),
                            ("Neutral Gray", [0.55, 0.55, 0.55]),
                            ("Publication White", [0.98, 0.98, 0.99]),
                            ("Obsidian", [0.02, 0.02, 0.03]),
                        ] {
                            if zed_pill(ui, tokens, d.background_rgb == rgb, lbl, None).clicked() {
                                d.background_rgb = rgb;
                                for vp in state.viewports.values_mut() {
                                    vp.options.background_rgb = rgb;
                                }
                                state.pending_sibling_repaint = true;
                            }
                        }
                    });
                    ui.end_row();

                    ui.label("Custom Color:");
                    let mut bg = d.background_rgb;
                    if ui.color_edit_button_rgb(&mut bg).changed() {
                        d.background_rgb = bg;
                        for vp in state.viewports.values_mut() {
                            vp.options.background_rgb = bg;
                        }
                        state.pending_sibling_repaint = true;
                    }
                    ui.end_row();

                    ui.label("Default Style:");
                    ui.horizontal_wrapped(|ui| {
                        for (st, lbl) in [
                            (DisplayStyle::BallAndStick, "Ball & Stick"),
                            (DisplayStyle::SpaceFill, "CPK"),
                            (DisplayStyle::Tube, "Tube"),
                            (DisplayStyle::Wireframe, "Wireframe"),
                            (DisplayStyle::OniomMixed, "ONIOM Mixed"),
                        ] {
                            if zed_pill(ui, tokens, d.default_style == st, lbl, None).clicked() {
                                d.default_style = st;
                            }
                        }
                    });
                    ui.end_row();

                    ui.label("Visibility:");
                    ui.vertical(|ui| {
                        ui.checkbox(&mut d.show_hydrogens, "Show Hydrogens");
                        ui.checkbox(&mut d.show_dummy_atoms, "Show Dummy / Tv Atoms");
                        ui.checkbox(&mut d.show_xy_plane, "Show XY Reference Plane Grid");
                        ui.checkbox(&mut d.depth_cue_fog, "Use Fog for Depth Perception");
                        ui.checkbox(
                            &mut d.perspective,
                            "Perspective Projection (Uncheck for Isometric)",
                        );
                    });
                    ui.end_row();
                });
        });
}

fn draw_building_clean(ui: &mut Ui, state: &mut WorkbenchState, tokens: &ZedTokens) {
    Frame::new()
        .fill(tokens.elevated_surface_bg)
        .stroke(Stroke::new(1.0, tokens.border_variant))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.strong("Molecular Builder & Clean Controls");
            ui.add_space(8.0);
            egui::Grid::new("prefs_clean_grid")
                .num_columns(2)
                .spacing([16.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Rebond Tolerance (Å):");
                    ui.add(
                        egui::Slider::new(&mut state.prefs.rebond_tolerance_angstrom, 0.15..=0.90)
                            .suffix(" Å"),
                    );
                    ui.end_row();
                });
            ui.add_space(4.0);
            ui.label(
                RichText::new("Clean performs fast geometric UFF-style relaxation (non-quantum).")
                    .small()
                    .color(tokens.text_muted),
            );
        });
}

fn draw_external_engines(ui: &mut Ui, state: &mut WorkbenchState, tokens: &ZedTokens) {
    Frame::new()
        .fill(tokens.elevated_surface_bg)
        .stroke(Stroke::new(1.0, tokens.border_variant))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.strong("External Computational Engines & Utilities");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if zed_pill(
                        ui,
                        tokens,
                        true,
                        "Auto-Detect All (Gaussian / ORCA / OpenQC)",
                        None,
                    )
                    .clicked()
                    {
                        state.run_engine_auto_detect();
                    }
                });
            });
            ui.add_space(8.0);
            let cfg = &mut state.prefs.external_engines;
            egui::Grid::new("prefs_engines_grid")
                .num_columns(3)
                .spacing([10.0, 6.0])
                .show(ui, |ui| {
                    for (lbl, field, is_dir) in [
                        ("OpenQC-RS (openqc):", &mut cfg.openqc_executable, false),
                        (
                            "Gaussian (external; not included):",
                            &mut cfg.gaussian_executable,
                            false,
                        ),
                        ("formchk:", &mut cfg.formchk_executable, false),
                        ("cubegen:", &mut cfg.cubegen_executable, false),
                        ("ORCA (orca):", &mut cfg.orca_executable, false),
                        ("GAUSS_EXEDIR:", &mut cfg.gauss_exedir, true),
                        ("GAUSS_SCRDIR:", &mut cfg.scratch_dir, true),
                    ] {
                        ui.label(lbl);
                        let exists = field
                            .as_deref()
                            .is_some_and(|p| std::path::Path::new(p.trim()).exists());
                        let dot_col = if exists {
                            tokens.status_success
                        } else if field.is_some() {
                            tokens.status_error
                        } else {
                            tokens.text_placeholder
                        };
                        let status_lbl = if exists {
                            "Ready"
                        } else if field.is_some() {
                            "Missing"
                        } else {
                            "Unset"
                        };
                        zed_status_dot(ui, tokens, dot_col, status_lbl);

                        let mut val = field.clone().unwrap_or_default();
                        ui.horizontal(|ui| {
                            if ui
                                .add(egui::TextEdit::singleline(&mut val).desired_width(240.0))
                                .changed()
                            {
                                *field = (!val.trim().is_empty()).then_some(val);
                            }
                            if ui.small_button("Browse...").clicked() {
                                let picked = if is_dir {
                                    rfd::FileDialog::new().pick_folder()
                                } else {
                                    rfd::FileDialog::new().pick_file()
                                };
                                if let Some(p) = picked {
                                    *field = Some(p.to_string_lossy().into_owned());
                                }
                            }
                        });
                        ui.end_row();
                    }
                });
        });
}
