//! Reusable shadcn/ui-inspired `egui` components (Button, Badge, Card, Switch, Slider, Input, Tabs, Alert, Avatar).

use std::ops::RangeInclusive;

use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke, Vec2};

use crate::ui::theme::ShadcnTheme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVariant {
    Default,
    Secondary,
    Outline,
    Ghost,
    Destructive,
    DestructiveSoft,
    SuccessSoft,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonSize {
    Sm,
    Md,
}

impl ButtonSize {
    fn height(self) -> f32 {
        match self {
            Self::Sm => 28.0,
            Self::Md => 32.0,
        }
    }

    fn font_size(self) -> f32 {
        match self {
            Self::Sm => 12.0,
            Self::Md => 12.5,
        }
    }

    fn pad_x(self) -> f32 {
        match self {
            Self::Sm => 10.0,
            Self::Md => 14.0,
        }
    }
}

pub fn shadcn_button(
    ui: &mut egui::Ui,
    theme: &ShadcnTheme,
    label: &str,
    variant: ButtonVariant,
    size: ButtonSize,
) -> egui::Response {
    shadcn_button_enabled(ui, theme, true, label, variant, size)
}

pub fn shadcn_button_enabled(
    ui: &mut egui::Ui,
    theme: &ShadcnTheme,
    enabled: bool,
    label: &str,
    variant: ButtonVariant,
    size: ButtonSize,
) -> egui::Response {
    let (bg, bg_hover, fg, border) = match variant {
        ButtonVariant::Default => (
            theme.primary,
            theme.primary_hover,
            theme.primary_foreground,
            Stroke::NONE,
        ),
        ButtonVariant::Secondary => (
            theme.secondary,
            theme.secondary_hover,
            theme.secondary_foreground,
            Stroke::new(1.0, theme.border),
        ),
        ButtonVariant::Outline => (
            theme.background,
            theme.accent_hover,
            theme.foreground,
            Stroke::new(1.0, theme.border),
        ),
        ButtonVariant::Ghost => (
            Color32::TRANSPARENT,
            theme.accent_hover,
            theme.muted_foreground,
            Stroke::NONE,
        ),
        ButtonVariant::Destructive => (
            theme.destructive,
            theme.destructive_hover,
            theme.destructive_foreground,
            Stroke::NONE,
        ),
        ButtonVariant::DestructiveSoft => (
            theme.destructive_soft,
            theme.destructive_soft.linear_multiply(1.15),
            theme.destructive,
            Stroke::new(1.0, theme.destructive_border),
        ),
        ButtonVariant::SuccessSoft => (
            theme.success_soft,
            theme.success_soft.linear_multiply(1.15),
            theme.success,
            Stroke::new(1.0, theme.success_border),
        ),
    };

    let font = egui::FontId::proportional(size.font_size());
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, fg);
    let desired = Vec2::new(galley.size().x + size.pad_x() * 2.0, size.height());

    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(desired, sense);

    if ui.is_rect_visible(rect) {
        let hovered = enabled && response.hovered();
        let active = enabled && response.is_pointer_button_down_on();

        let fill = if !enabled {
            bg.linear_multiply(0.45)
        } else if active || hovered {
            bg_hover
        } else {
            bg
        };

        let text_col = if !enabled {
            fg.linear_multiply(0.5)
        } else if variant == ButtonVariant::Ghost && hovered {
            theme.foreground
        } else {
            fg
        };

        let stroke = if !enabled && border != Stroke::NONE {
            Stroke::new(border.width, border.color.linear_multiply(0.5))
        } else {
            border
        };

        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same(6), fill);
        if stroke != Stroke::NONE {
            painter.rect_stroke(rect, CornerRadius::same(6), stroke, egui::StrokeKind::Inside);
        }
        let text_pos = rect.center() - galley.size() * 0.5;
        let text_galley =
            painter.layout_no_wrap(label.to_owned(), egui::FontId::proportional(size.font_size()), text_col);
        painter.galley(text_pos, text_galley, text_col);
    }

    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum BadgeVariant {
    Default,
    Secondary,
    Outline,
    Success,
    Warning,
    Destructive,
}

pub fn shadcn_badge(
    ui: &mut egui::Ui,
    theme: &ShadcnTheme,
    label: &str,
    dot: bool,
    variant: BadgeVariant,
) {
    let (fill, fg, border, dot_col) = match variant {
        BadgeVariant::Default => (theme.primary, theme.primary_foreground, theme.primary, theme.primary_foreground),
        BadgeVariant::Secondary => (theme.secondary, theme.secondary_foreground, theme.border, theme.muted_foreground),
        BadgeVariant::Outline => (Color32::TRANSPARENT, theme.muted_foreground, theme.border, theme.muted_foreground),
        BadgeVariant::Success => (theme.success_soft, theme.success, theme.success_border, theme.success),
        BadgeVariant::Warning => (theme.warning_soft, theme.warning, theme.warning_border, theme.warning),
        BadgeVariant::Destructive => (theme.destructive_soft, theme.destructive, theme.destructive_border, theme.destructive),
    };

    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                if dot {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(6.0), egui::Sense::hover());
                    ui.painter().circle_filled(r.center(), 3.0, dot_col);
                }
                ui.label(RichText::new(label).size(11.0).strong().color(fg));
            });
        });
}

pub fn shadcn_card<R>(
    ui: &mut egui::Ui,
    theme: &ShadcnTheme,
    stroke_override: Option<Color32>,
    padding: Margin,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    let border_col = stroke_override.unwrap_or(theme.border);
    let border_w = if stroke_override.is_some() { 1.5 } else { 1.0 };

    egui::Frame::new()
        .fill(theme.card)
        .stroke(Stroke::new(border_w, border_col))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(padding)
        .show(ui, add_contents)
}

pub fn shadcn_alert(
    ui: &mut egui::Ui,
    theme: &ShadcnTheme,
    message: &str,
    destructive: bool,
) -> bool {
    let (fill, border, text_col) = if destructive {
        (theme.destructive_soft, theme.destructive_border, theme.destructive)
    } else {
        (theme.muted, theme.border, theme.foreground)
    };

    let mut dismissed = false;
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), egui::Sense::hover());
                ui.painter().circle_filled(
                    dot_rect.center(),
                    3.5,
                    if destructive {
                        theme.destructive
                    } else {
                        theme.success
                    },
                );
                ui.label(RichText::new(message).color(text_col).size(12.5));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if shadcn_button(ui, theme, "X", ButtonVariant::Ghost, ButtonSize::Sm).clicked() {
                        dismissed = true;
                    }
                });
            });
        });
    dismissed
}

pub fn shadcn_switch(ui: &mut egui::Ui, theme: &ShadcnTheme, checked: &mut bool) -> egui::Response {
    let desired = Vec2::new(38.0, 20.0);
    let (rect, mut response) = ui.allocate_exact_size(desired, egui::Sense::click());
    if response.clicked() {
        *checked = !*checked;
        response.mark_changed();
    }

    if ui.is_rect_visible(rect) {
        let how_on = ui.ctx().animate_bool_responsive(response.id, *checked);
        let painter = ui.painter();

        let track_col = if *checked {
            theme.primary
        } else if response.hovered() {
            theme.secondary_hover
        } else {
            theme.secondary
        };

        painter.rect_filled(rect, CornerRadius::same(10), track_col);
        if !*checked {
            painter.rect_stroke(
                rect,
                CornerRadius::same(10),
                Stroke::new(1.0, theme.border),
                egui::StrokeKind::Inside,
            );
        }

        let thumb_r = 7.5;
        let min_x = rect.min.x + 2.5 + thumb_r;
        let max_x = rect.max.x - 2.5 - thumb_r;
        let thumb_x = egui::lerp(min_x..=max_x, how_on);
        let thumb_col = if *checked {
            theme.primary_foreground
        } else {
            theme.foreground
        };
        painter.circle_filled(egui::pos2(thumb_x, rect.center().y), thumb_r, thumb_col);
    }

    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn shadcn_setting_row(
    ui: &mut egui::Ui,
    theme: &ShadcnTheme,
    title: &str,
    description: &str,
    checked: &mut bool,
) -> egui::Response {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(title).size(13.0).strong().color(theme.foreground));
            ui.label(
                RichText::new(description)
                    .size(11.5)
                    .color(theme.muted_foreground),
            );
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            shadcn_switch(ui, theme, checked)
        })
        .inner
    })
    .inner
}

pub fn shadcn_slider(
    ui: &mut egui::Ui,
    theme: &ShadcnTheme,
    value: &mut f32,
    range: RangeInclusive<f32>,
    step: f32,
    width: f32,
    default_reset: Option<f32>,
) -> egui::Response {
    let desired = Vec2::new(width, 20.0);
    let (rect, mut response) = ui.allocate_exact_size(desired, egui::Sense::click_and_drag());

    let min = *range.start();
    let max = *range.end();
    let span = (max - min).max(1e-6);

    if let Some(def) = default_reset {
        if response.double_clicked() {
            *value = def.clamp(min, max);
            response.mark_changed();
        }
    }

    let pad_x = 7.0;
    let track_min_x = rect.min.x + pad_x;
    let track_max_x = rect.max.x - pad_x;
    let track_w = (track_max_x - track_min_x).max(1.0);

    if (response.dragged() || response.clicked()) && !response.double_clicked() {
        if let Some(pointer) = response.interact_pointer_pos() {
            let norm = ((pointer.x - track_min_x) / track_w).clamp(0.0, 1.0);
            let mut next = min + norm * span;
            if step > 0.0 {
                next = (next / step).round() * step;
            }
            next = next.clamp(min, max);
            if (next - *value).abs() > 1e-5 {
                *value = next;
                response.mark_changed();
            }
        }
    }

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let cy = rect.center().y;
        let track_rect = egui::Rect::from_min_max(
            egui::pos2(track_min_x, cy - 3.0),
            egui::pos2(track_max_x, cy + 3.0),
        );
        painter.rect_filled(track_rect, CornerRadius::same(3), theme.secondary);

        let frac = ((*value - min) / span).clamp(0.0, 1.0);
        let knob_x = track_min_x + track_w * frac;
        let active_rect = egui::Rect::from_min_max(
            egui::pos2(track_min_x, cy - 3.0),
            egui::pos2(knob_x, cy + 3.0),
        );
        painter.rect_filled(active_rect, CornerRadius::same(3), theme.primary);

        let center = egui::pos2(knob_x, cy);
        if response.hovered() || response.dragged() {
            painter.circle_filled(center, 10.0, theme.ring.linear_multiply(0.22));
        }
        painter.circle_filled(center, 7.0, theme.background);
        painter.circle_stroke(center, 7.0, Stroke::new(2.0, theme.primary));
    }

    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

pub fn shadcn_input(
    ui: &mut egui::Ui,
    theme: &ShadcnTheme,
    text: &mut String,
    hint: &str,
    width: f32,
    char_limit: Option<usize>,
) -> egui::Response {
    let input_frame = egui::Frame::new()
        .fill(theme.background)
        .stroke(Stroke::new(1.0, theme.input))
        .corner_radius(CornerRadius::same(6));
    let mut edit = egui::TextEdit::singleline(text)
        .desired_width(width)
        .hint_text(RichText::new(hint).color(theme.muted_foreground))
        .margin(Margin::symmetric(10, 6))
        .frame(input_frame);
    if let Some(limit) = char_limit {
        edit = edit.char_limit(limit);
    }

    ui.add(edit)
}

pub fn shadcn_tabs<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    theme: &ShadcnTheme,
    current: &mut T,
    items: &[(T, &str)],
) {
    egui::Frame::new()
        .fill(theme.muted)
        .stroke(Stroke::new(1.0, theme.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for &(val, label) in items {
                    let active = *current == val;
                    let fill = if active {
                        theme.background
                    } else {
                        Color32::TRANSPARENT
                    };
                    let fg = if active {
                        theme.foreground
                    } else {
                        theme.muted_foreground
                    };
                    let btn = egui::Button::new(RichText::new(label).size(12.0).strong().color(fg))
                        .fill(fill)
                        .stroke(if active {
                            Stroke::new(1.0, theme.border)
                        } else {
                            Stroke::NONE
                        })
                        .corner_radius(CornerRadius::same(6))
                        .min_size(Vec2::new(72.0, 26.0));
                    if ui.add(btn).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        *current = val;
                    }
                }
            });
        });
}

pub fn shadcn_avatar(
    ui: &mut egui::Ui,
    theme: &ShadcnTheme,
    nickname: &str,
    speaking: bool,
    muted: bool,
) {
    let size = Vec2::splat(40.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let center = rect.center();
    let painter = ui.painter();

    if speaking {
        painter.circle_filled(center, 19.5, theme.success.linear_multiply(0.18));
    }

    let bg = if muted {
        theme.destructive_soft
    } else {
        theme.muted
    };
    painter.circle_filled(center, 16.5, bg);

    if speaking {
        painter.circle_stroke(center, 18.0, Stroke::new(2.5, theme.success));
    } else if muted {
        painter.circle_stroke(center, 17.5, Stroke::new(1.5, theme.destructive));
    } else {
        painter.circle_stroke(center, 17.0, Stroke::new(1.0, theme.border));
    }

    let initial = nickname
        .chars()
        .next()
        .unwrap_or('?')
        .to_uppercase()
        .to_string();
    painter.text(
        center,
        egui::Align2::CENTER_CENTER,
        initial,
        egui::FontId::proportional(14.5),
        if muted {
            theme.destructive
        } else {
            theme.foreground
        },
    );
}

pub fn shadcn_mic_meter(
    ui: &mut egui::Ui,
    theme: &ShadcnTheme,
    level: f32,
    vad_threshold: f32,
    speaking: bool,
    show_threshold: bool,
    width: f32,
    height: f32,
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), egui::Sense::hover());
    let painter = ui.painter();

    painter.rect_filled(rect, CornerRadius::same(4), theme.muted);
    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0, theme.border),
        egui::StrokeKind::Inside,
    );

    let fill_frac = level.clamp(0.0, 1.0);
    if fill_frac > 0.005 {
        let mut fill_rect = rect.shrink(1.5);
        fill_rect.max.x = fill_rect.min.x + fill_rect.width() * fill_frac;
        let bar_color = if speaking {
            theme.success
        } else {
            theme.primary.linear_multiply(0.8)
        };
        painter.rect_filled(fill_rect, CornerRadius::same(3), bar_color);
    }

    if show_threshold {
        let tx = rect.min.x + rect.width() * vad_threshold.clamp(0.0, 1.0);
        painter.line_segment(
            [egui::pos2(tx, rect.min.y + 1.0), egui::pos2(tx, rect.max.y - 1.0)],
            Stroke::new(2.0, theme.warning),
        );
    }
}

pub fn shadcn_separator(ui: &mut egui::Ui, theme: &ShadcnTheme) {
    let width = ui.available_width().max(1.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), egui::Sense::hover());
    ui.painter()
        .line_segment([rect.left_center(), rect.right_center()], Stroke::new(1.0, theme.border));
}

pub fn shadcn_brand_mark(ui: &mut egui::Ui, theme: &ShadcnTheme, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(6), theme.muted);
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0, theme.border),
        egui::StrokeKind::Inside,
    );

    let cx = rect.center().x;
    let cy = rect.center().y;
    let bw = (size * 0.13).max(2.0);
    let gap = size * 0.22;
    let bars = [
        (cx - gap, size * 0.26, theme.foreground),
        (cx, size * 0.46, theme.success),
        (cx + gap, size * 0.30, theme.foreground),
    ];
    for (x, h, col) in bars {
        painter.line_segment(
            [egui::pos2(x, cy - h * 0.5), egui::pos2(x, cy + h * 0.5)],
            Stroke::new(bw, col),
        );
    }
}
