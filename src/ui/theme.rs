//! shadcn/ui Zinc design tokens (Dark & Light) and native Windows font configuration.

use std::sync::Arc;

use eframe::egui::{self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
}

impl ThemeMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
        }
    }

    pub fn toggled(self) -> Self {
        match self {
            Self::Dark => Self::Light,
            Self::Light => Self::Dark,
        }
    }
}

/// Complete shadcn/ui Zinc semantic color palette for `egui`.
#[derive(Debug, Clone, Copy)]
pub struct ShadcnTheme {
    pub background: Color32,
    pub card: Color32,
    pub popover: Color32,
    pub muted: Color32,
    pub foreground: Color32,
    pub muted_foreground: Color32,
    pub primary: Color32,
    pub primary_hover: Color32,
    pub primary_foreground: Color32,
    pub secondary: Color32,
    pub secondary_hover: Color32,
    pub secondary_foreground: Color32,
    pub accent_hover: Color32,
    pub border: Color32,
    pub input: Color32,
    pub ring: Color32,
    pub destructive: Color32,
    pub destructive_hover: Color32,
    pub destructive_soft: Color32,
    pub destructive_border: Color32,
    pub destructive_foreground: Color32,
    pub success: Color32,
    pub success_soft: Color32,
    pub success_border: Color32,
    pub warning: Color32,
    pub warning_soft: Color32,
    pub warning_border: Color32,
}

impl ShadcnTheme {
    pub fn from_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self {
                background: Color32::from_rgb(9, 9, 11),              // zinc-950 #09090B
                card: Color32::from_rgb(15, 15, 18),                  // elevated zinc-950 #0F0F12
                popover: Color32::from_rgb(12, 12, 15),               // #0C0C0F
                muted: Color32::from_rgb(24, 24, 27),                 // zinc-900 #18181B
                foreground: Color32::from_rgb(250, 250, 250),         // zinc-50 #FAFAFA
                muted_foreground: Color32::from_rgb(161, 161, 170),   // zinc-400 #A1A1AA
                primary: Color32::from_rgb(250, 250, 250),            // zinc-50 #FAFAFA
                primary_hover: Color32::from_rgb(228, 228, 231),      // zinc-200 #E4E4E7
                primary_foreground: Color32::from_rgb(24, 24, 27),    // zinc-900 #18181B
                secondary: Color32::from_rgb(39, 39, 42),             // zinc-800 #27272A
                secondary_hover: Color32::from_rgb(52, 52, 58),
                secondary_foreground: Color32::from_rgb(250, 250, 250),
                accent_hover: Color32::from_rgb(39, 39, 42),          // zinc-800
                border: Color32::from_rgb(39, 39, 42),                // zinc-800 #27272A
                input: Color32::from_rgb(46, 46, 52),
                ring: Color32::from_rgb(212, 212, 216),               // zinc-300 #D4D4D8
                destructive: Color32::from_rgb(220, 38, 38),          // red-600 #DC2626
                destructive_hover: Color32::from_rgb(185, 28, 28),    // red-700
                destructive_soft: Color32::from_rgb(42, 18, 21),      // #2A1215
                destructive_border: Color32::from_rgb(127, 29, 29),   // red-900 #7F1D1D
                destructive_foreground: Color32::from_rgb(250, 250, 250),
                success: Color32::from_rgb(34, 197, 94),              // green-500 #22C55E
                success_soft: Color32::from_rgb(15, 41, 26),          // #0F291A
                success_border: Color32::from_rgb(22, 101, 52),       // green-800
                warning: Color32::from_rgb(245, 158, 11),             // amber-500 #F59E0B
                warning_soft: Color32::from_rgb(43, 31, 11),          // #2B1F0B
                warning_border: Color32::from_rgb(146, 64, 14),       // amber-800
            },
            ThemeMode::Light => Self {
                background: Color32::from_rgb(255, 255, 255),         // #FFFFFF
                card: Color32::from_rgb(255, 255, 255),               // #FFFFFF
                popover: Color32::from_rgb(255, 255, 255),
                muted: Color32::from_rgb(244, 244, 245),              // zinc-100 #F4F4F5
                foreground: Color32::from_rgb(9, 9, 11),              // zinc-950 #09090B
                muted_foreground: Color32::from_rgb(113, 113, 122),   // zinc-500 #71717A
                primary: Color32::from_rgb(24, 24, 27),               // zinc-900 #18181B
                primary_hover: Color32::from_rgb(39, 39, 42),         // zinc-800
                primary_foreground: Color32::from_rgb(250, 250, 250), // zinc-50
                secondary: Color32::from_rgb(244, 244, 245),          // zinc-100
                secondary_hover: Color32::from_rgb(228, 228, 231),    // zinc-200
                secondary_foreground: Color32::from_rgb(24, 24, 27),  // zinc-900
                accent_hover: Color32::from_rgb(244, 244, 245),
                border: Color32::from_rgb(228, 228, 231),             // zinc-200 #E4E4E7
                input: Color32::from_rgb(228, 228, 231),
                ring: Color32::from_rgb(24, 24, 27),
                destructive: Color32::from_rgb(220, 38, 38),
                destructive_hover: Color32::from_rgb(185, 28, 28),
                destructive_soft: Color32::from_rgb(254, 242, 242),   // red-50
                destructive_border: Color32::from_rgb(254, 202, 202), // red-200
                destructive_foreground: Color32::from_rgb(250, 250, 250),
                success: Color32::from_rgb(22, 163, 74),              // green-600
                success_soft: Color32::from_rgb(240, 253, 244),       // green-50
                success_border: Color32::from_rgb(187, 247, 208),     // green-200
                warning: Color32::from_rgb(217, 119, 6),              // amber-600
                warning_soft: Color32::from_rgb(255, 251, 235),       // amber-50
                warning_border: Color32::from_rgb(253, 230, 138),     // amber-200
            },
        }
    }
}

/// Installs Windows Segoe UI & Consolas fonts if available, keeping egui defaults as fallback.
pub fn install_system_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mut changed = false;

    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        fonts
            .font_data
            .insert("segoe_ui".to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "segoe_ui".to_owned());
        changed = true;
    }

    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\consola.ttf") {
        fonts
            .font_data
            .insert("consolas".to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, "consolas".to_owned());
        changed = true;
    }

    if changed {
        ctx.set_fonts(fonts);
    }
}

/// Applies the selected `ShadcnTheme` tokens globally to `egui::Context`.
pub fn apply_shadcn_theme(ctx: &egui::Context, mode: ThemeMode) -> ShadcnTheme {
    let theme = ShadcnTheme::from_mode(mode);

    let mut style = (*ctx.global_style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.combo_height = 240.0;

    let mut visuals = match mode {
        ThemeMode::Dark => egui::Visuals::dark(),
        ThemeMode::Light => egui::Visuals::light(),
    };

    visuals.panel_fill = theme.background;
    visuals.window_fill = theme.popover;
    visuals.extreme_bg_color = theme.background;
    visuals.faint_bg_color = theme.muted;

    visuals.widgets.noninteractive.bg_fill = theme.card;
    visuals.widgets.noninteractive.weak_bg_fill = theme.muted;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, theme.foreground);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, theme.border);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);

    visuals.widgets.inactive.bg_fill = theme.secondary;
    visuals.widgets.inactive.weak_bg_fill = theme.secondary;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, theme.foreground);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, theme.border);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);

    visuals.widgets.hovered.bg_fill = theme.secondary_hover;
    visuals.widgets.hovered.weak_bg_fill = theme.secondary_hover;
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, theme.foreground);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, theme.ring);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);

    visuals.widgets.active.bg_fill = theme.primary;
    visuals.widgets.active.weak_bg_fill = theme.primary;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, theme.primary_foreground);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, theme.ring);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);

    visuals.selection.bg_fill = theme.primary.linear_multiply(0.18);
    visuals.selection.stroke = Stroke::new(1.0, theme.ring);
    visuals.window_corner_radius = CornerRadius::same(12);
    visuals.window_stroke = Stroke::new(1.0, theme.border);

    style.visuals = visuals;
    ctx.set_global_style(style);
    theme
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shadcn_dark_and_light_tokens_have_distinct_contrast() {
        let dark = ShadcnTheme::from_mode(ThemeMode::Dark);
        assert_ne!(dark.background, dark.foreground);
        assert_ne!(dark.primary, dark.primary_foreground);
        assert_ne!(dark.background, dark.card);

        let light = ShadcnTheme::from_mode(ThemeMode::Light);
        assert_ne!(light.background, light.foreground);
        assert_ne!(light.primary, light.primary_foreground);
        assert_ne!(dark.background, light.background);
    }
}
