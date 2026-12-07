//! Zed-inspired design token system (`One Dark`, `One Light`, and official Zed `.json` theme import)
//! mapping semantic UI tokens cleanly to `egui::Visuals` and `egui_dock::Style`.

use egui::{Color32, CornerRadius, Margin, Stroke};
use preferences::{ThemeMode, UiDensity};

/// Complete semantic color palette matching Zed's `assets/themes/one/one.json` design system.
#[derive(Debug, Clone, PartialEq)]
pub struct ZedTokens {
    pub name: String,
    pub dark_mode: bool,
    /// Outer window, title/header bar, and bottom status bar background.
    pub background: Color32,
    /// Dock panels, sidebars, and elevated popups.
    pub panel_bg: Color32,
    pub elevated_surface_bg: Color32,
    /// Tab strip & inactive tab fill.
    pub tab_bar_bg: Color32,
    pub tab_inactive_bg: Color32,
    /// Active editor/pane background and active tab fill.
    pub tab_active_bg: Color32,
    pub toolbar_bg: Color32,
    /// Subtle backdrop behind the 3D molecular canvas & 3D graph.
    pub viewport_bg_rgb: [f32; 3],
    /// Hairline borders.
    pub border: Color32,
    pub border_variant: Color32,
    pub border_focused: Color32,
    pub border_selected: Color32,
    /// Interactive element backgrounds.
    pub element_bg: Color32,
    pub element_hover: Color32,
    pub element_active: Color32,
    pub element_selected: Color32,
    /// Typography & icons.
    pub text: Color32,
    pub text_muted: Color32,
    pub text_placeholder: Color32,
    pub text_accent: Color32,
    /// Search / fuzzy-match highlight fills.
    pub search_match_bg: Color32,
    pub search_active_match_bg: Color32,
    /// Semantic status colors.
    pub status_success: Color32,
    pub status_warning: Color32,
    pub status_error: Color32,
}

impl Default for ZedTokens {
    fn default() -> Self {
        Self::one_dark()
    }
}

impl ZedTokens {
    /// Authentic Zed `One Dark` palette from `zed-industries/zed` (`assets/themes/one/one.json`).
    #[must_use]
    pub fn one_dark() -> Self {
        Self {
            name: "One Dark".to_string(),
            dark_mode: true,
            background: hex_rgba("#3b414dff").unwrap(),
            panel_bg: hex_rgba("#2f343eff").unwrap(),
            elevated_surface_bg: hex_rgba("#2f343eff").unwrap(),
            tab_bar_bg: hex_rgba("#2f343eff").unwrap(),
            tab_inactive_bg: hex_rgba("#2f343eff").unwrap(),
            tab_active_bg: hex_rgba("#282c33ff").unwrap(),
            toolbar_bg: hex_rgba("#282c33ff").unwrap(),
            viewport_bg_rgb: [0.125, 0.141, 0.169],
            border: hex_rgba("#464b57ff").unwrap(),
            border_variant: hex_rgba("#363c46ff").unwrap(),
            border_focused: hex_rgba("#47679eff").unwrap(),
            border_selected: hex_rgba("#293b5bff").unwrap(),
            element_bg: hex_rgba("#2e343eff").unwrap(),
            element_hover: hex_rgba("#363c46ff").unwrap(),
            element_active: hex_rgba("#454a56ff").unwrap(),
            element_selected: hex_rgba("#454a56ff").unwrap(),
            text: hex_rgba("#dce0e5ff").unwrap(),
            text_muted: hex_rgba("#a9afbcff").unwrap(),
            text_placeholder: hex_rgba("#878a98ff").unwrap(),
            text_accent: hex_rgba("#74ade8ff").unwrap(),
            search_match_bg: hex_rgba("#74ade866").unwrap(),
            search_active_match_bg: hex_rgba("#e8af7466").unwrap(),
            status_success: hex_rgba("#89ca78ff").unwrap(),
            status_warning: hex_rgba("#e5c07bff").unwrap(),
            status_error: hex_rgba("#ef596fff").unwrap(),
        }
    }

    /// Authentic Zed `One Light` palette from `zed-industries/zed` (`assets/themes/one/one.json`).
    #[must_use]
    pub fn one_light() -> Self {
        Self {
            name: "One Light".to_string(),
            dark_mode: false,
            background: hex_rgba("#dcdcddff").unwrap(),
            panel_bg: hex_rgba("#ebebecff").unwrap(),
            elevated_surface_bg: hex_rgba("#f5f5f6ff").unwrap(),
            tab_bar_bg: hex_rgba("#ebebecff").unwrap(),
            tab_inactive_bg: hex_rgba("#ebebecff").unwrap(),
            tab_active_bg: hex_rgba("#fafafaff").unwrap(),
            toolbar_bg: hex_rgba("#fafafaff").unwrap(),
            viewport_bg_rgb: [0.953, 0.957, 0.965],
            border: hex_rgba("#c8c9ceff").unwrap(),
            border_variant: hex_rgba("#dcdde0ff").unwrap(),
            border_focused: hex_rgba("#5c78e2ff").unwrap(),
            border_selected: hex_rgba("#d3ddfaff").unwrap(),
            element_bg: hex_rgba("#e4e5e7ff").unwrap(),
            element_hover: hex_rgba("#d6d7daff").unwrap(),
            element_active: hex_rgba("#c8c9ceff").unwrap(),
            element_selected: hex_rgba("#d3ddfaff").unwrap(),
            text: hex_rgba("#242529ff").unwrap(),
            text_muted: hex_rgba("#7e8087ff").unwrap(),
            text_placeholder: hex_rgba("#90939bff").unwrap(),
            text_accent: hex_rgba("#3b6de0ff").unwrap(),
            search_match_bg: hex_rgba("#3b6de033").unwrap(),
            search_active_match_bg: hex_rgba("#e8af7466").unwrap(),
            status_success: hex_rgba("#2d8a4eff").unwrap(),
            status_warning: hex_rgba("#b7791fff").unwrap(),
            status_error: hex_rgba("#d13b4bff").unwrap(),
        }
    }

    /// Resolves tokens from `ThemeMode` and an optional Zed `.json` theme file path.
    #[must_use]
    pub fn resolve(mode: ThemeMode, custom_path: Option<&str>) -> Self {
        match mode {
            ThemeMode::OneDark => Self::one_dark(),
            ThemeMode::OneLight => Self::one_light(),
            ThemeMode::CustomJson => custom_path
                .and_then(|p| std::fs::read_to_string(p).ok())
                .and_then(|raw| Self::from_zed_json(&raw, true).ok())
                .unwrap_or_else(Self::one_dark),
        }
    }

    /// Parses an official Zed theme JSON (`{ "themes": [{ "appearance": "dark"|"light", "style": { ... } }] }`).
    pub fn from_zed_json(raw: &str, dark_fallback: bool) -> Result<Self, String> {
        let root: serde_json::Value =
            serde_json::from_str(raw).map_err(|e| format!("Invalid theme JSON: {e}"))?;
        let theme_obj = root
            .get("themes")
            .and_then(|t| t.as_array())
            .and_then(|arr| arr.first())
            .unwrap_or(&root);

        let dark = match theme_obj
            .get("appearance")
            .and_then(|a| a.as_str())
            .unwrap_or("")
        {
            "light" => false,
            "dark" => true,
            _ => dark_fallback,
        };

        let mut tokens = if dark { Self::one_dark() } else { Self::one_light() };
        if let Some(n) = theme_obj.get("name").and_then(|v| v.as_str()) {
            tokens.name = n.to_string();
        }
        let style = theme_obj.get("style").unwrap_or(theme_obj);

        let pick = |key: &str| -> Option<Color32> {
            style.get(key).and_then(|v| v.as_str()).and_then(hex_rgba)
        };

        if let Some(c) = pick("background") {
            tokens.background = c;
        }
        if let Some(c) = pick("panel.background").or_else(|| pick("surface.background")) {
            tokens.panel_bg = c;
        }
        if let Some(c) = pick("elevated_surface.background") {
            tokens.elevated_surface_bg = c;
        }
        if let Some(c) = pick("tab_bar.background") {
            tokens.tab_bar_bg = c;
        }
        if let Some(c) = pick("tab.inactive_background") {
            tokens.tab_inactive_bg = c;
        }
        if let Some(c) = pick("tab.active_background") {
            tokens.tab_active_bg = c;
        }
        if let Some(c) = pick("toolbar.background").or_else(|| pick("editor.background")) {
            tokens.toolbar_bg = c;
            tokens.viewport_bg_rgb = [
                f32::from(c.r()) / 255.0,
                f32::from(c.g()) / 255.0,
                f32::from(c.b()) / 255.0,
            ];
        }
        if let Some(c) = pick("border") {
            tokens.border = c;
        }
        if let Some(c) = pick("border.variant") {
            tokens.border_variant = c;
        }
        if let Some(c) = pick("border.focused") {
            tokens.border_focused = c;
        }
        if let Some(c) = pick("border.selected") {
            tokens.border_selected = c;
        }
        if let Some(c) = pick("element.background") {
            tokens.element_bg = c;
        }
        if let Some(c) = pick("element.hover") {
            tokens.element_hover = c;
        }
        if let Some(c) = pick("element.active") {
            tokens.element_active = c;
        }
        if let Some(c) = pick("element.selected") {
            tokens.element_selected = c;
        }
        if let Some(c) = pick("text") {
            tokens.text = c;
        }
        if let Some(c) = pick("text.muted") {
            tokens.text_muted = c;
        }
        if let Some(c) = pick("text.placeholder") {
            tokens.text_placeholder = c;
        }
        if let Some(c) = pick("text.accent") {
            tokens.text_accent = c;
        }
        if let Some(c) = pick("search.match_background") {
            tokens.search_match_bg = c;
        }
        if let Some(c) = pick("search.active_match_background") {
            tokens.search_active_match_bg = c;
        }

        Ok(tokens)
    }

    /// Applies the Zed palette and spacing density globally to `egui` (cached per context).
    pub fn apply_egui_visuals(&self, ctx: &egui::Context, density: UiDensity) {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        self.name.hash(&mut hasher);
        self.dark_mode.hash(&mut hasher);
        self.background.to_array().hash(&mut hasher);
        self.text_accent.to_array().hash(&mut hasher);
        (density as u8).hash(&mut hasher);
        let style_sig = hasher.finish();
        let cache_id = egui::Id::unique("openmv_theme_cache_sig");
        if ctx.data(|d| d.get_temp::<u64>(cache_id)) == Some(style_sig) {
            return;
        }
        ctx.data_mut(|d| d.insert_temp(cache_id, style_sig));

        let mut style = (*ctx.global_style()).clone();
        let mut visuals = if self.dark_mode {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };

        visuals.dark_mode = self.dark_mode;
        visuals.override_text_color = Some(self.text);
        visuals.weak_text_color = Some(self.text_muted);
        visuals.hyperlink_color = self.text_accent;
        visuals.panel_fill = self.panel_bg;
        visuals.window_fill = self.elevated_surface_bg;
        visuals.window_stroke = Stroke::new(1.0, self.border);
        visuals.window_corner_radius = CornerRadius::same(6);
        visuals.menu_corner_radius = CornerRadius::same(5);
        visuals.faint_bg_color = self.element_bg;
        visuals.extreme_bg_color = self.toolbar_bg;
        visuals.text_edit_bg_color = Some(self.toolbar_bg);
        visuals.code_bg_color = self.element_bg;
        visuals.warn_fg_color = self.status_warning;
        visuals.error_fg_color = self.status_error;

        visuals.selection.bg_fill = self.border_selected;
        visuals.selection.stroke = Stroke::new(1.0, self.border_focused);

        let r = CornerRadius::same(4);
        visuals.widgets.noninteractive.bg_fill = self.panel_bg;
        visuals.widgets.noninteractive.weak_bg_fill = self.panel_bg;
        visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, self.border_variant);
        visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, self.text_muted);
        visuals.widgets.noninteractive.corner_radius = r;

        visuals.widgets.inactive.bg_fill = self.element_bg;
        visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, self.border_variant);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, self.text);
        visuals.widgets.inactive.corner_radius = r;

        visuals.widgets.hovered.bg_fill = self.element_hover;
        visuals.widgets.hovered.weak_bg_fill = self.element_hover;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, self.border);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, self.text);
        visuals.widgets.hovered.corner_radius = r;
        visuals.widgets.hovered.expansion = 0.0;

        visuals.widgets.active.bg_fill = self.element_active;
        visuals.widgets.active.weak_bg_fill = self.element_active;
        visuals.widgets.active.bg_stroke = Stroke::new(1.0, self.border_focused);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0, self.text);
        visuals.widgets.active.corner_radius = r;
        visuals.widgets.active.expansion = 0.0;

        visuals.widgets.open.bg_fill = self.element_selected;
        visuals.widgets.open.weak_bg_fill = self.element_selected;
        visuals.widgets.open.bg_stroke = Stroke::new(1.0, self.border_focused);
        visuals.widgets.open.fg_stroke = Stroke::new(1.0, self.text);
        visuals.widgets.open.corner_radius = r;

        style.visuals = visuals;
        match density {
            UiDensity::Compact => {
                style.spacing.item_spacing = egui::vec2(6.0, 4.0);
                style.spacing.button_padding = egui::vec2(7.0, 3.0);
                style.spacing.window_margin = Margin::same(8);
            }
            UiDensity::Comfortable => {
                style.spacing.item_spacing = egui::vec2(8.0, 6.0);
                style.spacing.button_padding = egui::vec2(10.0, 5.0);
                style.spacing.window_margin = Margin::same(10);
            }
        }
        let egui_theme = if self.dark_mode {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        };
        ctx.set_theme(egui_theme);
        ctx.set_style_of(egui_theme, style);
    }

    /// Generates an `egui_dock::Style` with crisp Zed `1px` hairlines and flat active tabs.
    #[must_use]
    pub fn egui_dock_style(&self, base: &egui::Style) -> egui_dock::Style {
        let mut style = egui_dock::Style::from_egui(base);
        style.main_surface_border_stroke = Stroke::new(1.0, self.border);
        style.main_surface_border_rounding = CornerRadius::ZERO;

        style.separator.width = 1.0;
        style.separator.extra_interact_width = 5.0;
        style.separator.color_idle = self.border;
        style.separator.color_hovered = self.text_accent;
        style.separator.color_dragged = self.border_focused;

        style.tab_bar.bg_fill = self.tab_bar_bg;
        style.tab_bar.height = 28.0;
        style.tab_bar.inner_margin = Margin::symmetric(4, 0);
        style.tab_bar.hline_color = self.border;
        style.tab_bar.corner_radius = CornerRadius::ZERO;

        let tab_round = CornerRadius {
            nw: 4,
            ne: 4,
            sw: 0,
            se: 0,
        };
        style.tab.spacing = 2.0;
        style.tab.hline_below_active_tab_name = false;

        style.tab.active.bg_fill = self.tab_active_bg;
        style.tab.active.text_color = self.text;
        style.tab.active.outline_color = self.border_variant;
        style.tab.active.corner_radius = tab_round;

        style.tab.focused.bg_fill = self.tab_active_bg;
        style.tab.focused.text_color = self.text;
        style.tab.focused.outline_color = self.border_focused;
        style.tab.focused.corner_radius = tab_round;

        style.tab.inactive.bg_fill = self.tab_inactive_bg;
        style.tab.inactive.text_color = self.text_muted;
        style.tab.inactive.outline_color = Color32::TRANSPARENT;
        style.tab.inactive.corner_radius = tab_round;

        style.tab.hovered.bg_fill = self.element_hover;
        style.tab.hovered.text_color = self.text;
        style.tab.hovered.outline_color = self.border_variant;
        style.tab.hovered.corner_radius = tab_round;

        style.tab.tab_body.bg_fill = self.panel_bg;
        style.tab.tab_body.stroke = Stroke::new(1.0, self.border_variant);
        style.tab.tab_body.corner_radius = CornerRadius::ZERO;
        style.tab.tab_body.inner_margin = Margin::same(6);

        style.buttons.close_tab_color = self.text_muted;
        style.buttons.close_tab_active_color = self.text;
        style.buttons.close_tab_bg_fill = self.element_hover;
        style
    }
}

/// Parses `#RRGGBB` or `#RRGGBBAA` hex color strings into `Color32`.
#[must_use]
pub fn hex_rgba(s: &str) -> Option<Color32> {
    let raw = s.trim().strip_prefix('#')?;
    let bytes = raw.as_bytes();
    let byte_at = |idx: usize| -> Option<u8> {
        let slice = std::str::from_utf8(&bytes[idx..idx + 2]).ok()?;
        u8::from_str_radix(slice, 16).ok()
    };
    match bytes.len() {
        6 => Some(Color32::from_rgb(byte_at(0)?, byte_at(2)?, byte_at(4)?)),
        8 => Some(Color32::from_rgba_unmultiplied(
            byte_at(0)?,
            byte_at(2)?,
            byte_at(4)?,
            byte_at(6)?,
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_zed_one_dark_json_and_switches_appearances() {
        let json = r##"{
            "name": "Zed Test Dark",
            "themes": [{
                "name": "Custom Midnight",
                "appearance": "dark",
                "style": {
                    "background": "#111317ff",
                    "panel.background": "#181b21ff",
                    "tab.active_background": "#1e222aff",
                    "text": "#e2e6edff",
                    "text.accent": "#61afefff"
                }
            }]
        }"##;
        let parsed = ZedTokens::from_zed_json(json, false).unwrap();
        assert!(parsed.dark_mode);
        assert_eq!(parsed.name, "Custom Midnight");
        assert_eq!(parsed.background, Color32::from_rgb(0x11, 0x13, 0x17));
        assert_eq!(parsed.panel_bg, Color32::from_rgb(0x18, 0x1b, 0x21));
        assert_eq!(parsed.text_accent, Color32::from_rgb(0x61, 0xaf, 0xef));

        let light = ZedTokens::one_light();
        assert!(!light.dark_mode);
        assert_ne!(light.panel_bg, ZedTokens::one_dark().panel_bg);
    }
}
