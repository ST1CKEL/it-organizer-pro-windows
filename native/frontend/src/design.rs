//! Native workspace colors, typography and shared controls.
use crate::preferences::Density;
use eframe::egui::{self, Color32, RichText, Stroke};

#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub canvas: Color32,
    pub navigation: Color32,
    pub surface: Color32,
    pub text: Color32,
    pub secondary: Color32,
    pub border: Color32,
    pub hover: Color32,
    pub selected: Color32,
    pub accent: Color32,
    pub danger: Color32,
    pub warning: Color32,
}
pub(super) const COMMAND_BAR: Color32 = Color32::from_rgb(24, 45, 65);
impl Palette {
    pub fn new(dark: bool) -> Self {
        if dark {
            Self {
                canvas: Color32::from_rgb(23, 32, 42),
                navigation: Color32::from_rgb(28, 39, 51),
                surface: Color32::from_rgb(34, 47, 60),
                text: Color32::from_rgb(237, 242, 247),
                secondary: Color32::from_rgb(170, 186, 202),
                border: Color32::from_rgb(60, 76, 92),
                hover: Color32::from_rgb(45, 62, 79),
                selected: Color32::from_rgb(34, 61, 86),
                accent: Color32::from_rgb(118, 188, 249),
                danger: Color32::from_rgb(255, 142, 152),
                warning: Color32::from_rgb(250, 188, 111),
            }
        } else {
            Self {
                canvas: Color32::from_rgb(251, 252, 253),
                navigation: Color32::from_rgb(243, 246, 249),
                surface: Color32::WHITE,
                text: Color32::from_rgb(27, 43, 59),
                secondary: Color32::from_rgb(77, 97, 116),
                border: Color32::from_rgb(211, 221, 229),
                hover: Color32::from_rgb(232, 238, 244),
                selected: Color32::from_rgb(220, 235, 248),
                accent: Color32::from_rgb(14, 89, 154),
                danger: Color32::from_rgb(177, 14, 28),
                warning: Color32::from_rgb(138, 69, 0),
            }
        }
    }
}
pub(super) fn apply(ctx: &egui::Context, dark: bool, density: Density, reduce_motion: bool) {
    ctx.set_theme(if dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });
    let mut style = egui::Style::default();
    style.visuals = visuals(dark);
    style.spacing.item_spacing = egui::vec2(
        8.0,
        if density == Density::Compact {
            6.0
        } else {
            8.0
        },
    );
    style.spacing.button_padding = egui::vec2(
        12.0,
        if density == Density::Compact {
            4.0
        } else {
            6.0
        },
    );
    style.spacing.interact_size.y = if density == Density::Compact {
        28.0
    } else {
        34.0
    };
    style.spacing.window_margin = egui::Margin::same(24);
    style.spacing.menu_margin = egui::Margin::same(8);
    style.animation_time = if reduce_motion { 0.0 } else { 0.12 };
    for (name, size) in [
        (egui::TextStyle::Body, 16.0),
        (egui::TextStyle::Small, 13.0),
        (egui::TextStyle::Monospace, 14.0),
    ] {
        style.text_styles.insert(
            name.clone(),
            if name == egui::TextStyle::Monospace {
                egui::FontId::monospace(size)
            } else {
                egui::FontId::proportional(size)
            },
        );
    }
    let medium = egui::FontFamily::Name("Red Hat Medium".into());
    style.text_styles.insert(
        egui::TextStyle::Button,
        egui::FontId::new(15.0, medium.clone()),
    );
    style
        .text_styles
        .insert(egui::TextStyle::Heading, egui::FontId::new(28.0, medium));
    ctx.set_global_style(style);
}
pub(super) fn visuals(dark: bool) -> egui::Visuals {
    let p = Palette::new(dark);
    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.override_text_color = Some(p.text);
    visuals.weak_text_color = Some(p.secondary);
    visuals.panel_fill = p.canvas;
    visuals.window_fill = p.surface;
    visuals.faint_bg_color = p.navigation;
    visuals.extreme_bg_color = p.surface;
    visuals.text_edit_bg_color = Some(p.surface);
    visuals.code_bg_color = p.navigation;
    visuals.hyperlink_color = p.accent;
    visuals.error_fg_color = p.danger;
    visuals.warn_fg_color = p.warning;
    visuals.selection.bg_fill = p.selected;
    visuals.selection.stroke = Stroke::new(1.5, p.accent);
    visuals.window_corner_radius = egui::CornerRadius::same(8);
    visuals.menu_corner_radius = egui::CornerRadius::same(4);
    visuals.window_stroke = Stroke::new(1.0, p.border);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(4);
    for (widget, fill) in [
        (&mut visuals.widgets.inactive, p.surface),
        (&mut visuals.widgets.hovered, p.hover),
        (&mut visuals.widgets.active, p.selected),
        (&mut visuals.widgets.open, p.selected),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.fg_stroke = Stroke::new(1.0, p.text);
        widget.bg_stroke = Stroke::new(1.0, p.border);
        widget.corner_radius = egui::CornerRadius::same(4);
        widget.expansion = 0.0;
    }
    visuals.widgets.active.bg_stroke = Stroke::new(2.0, p.accent);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, p.secondary);
    visuals
}
pub(super) fn primary(ui: &mut egui::Ui, label: &str) -> egui::Response {
    primary_sized(ui, label, egui::Vec2::ZERO)
}
pub(super) fn primary_sized(ui: &mut egui::Ui, label: &str, size: egui::Vec2) -> egui::Response {
    ui.scope(|ui| {
        let widget = &mut ui.style_mut().visuals.widgets.inactive;
        widget.weak_bg_fill = Color32::from_rgb(15, 108, 189);
        widget.bg_fill = widget.weak_bg_fill;
        widget.bg_stroke = Stroke::NONE;
        ui.style_mut().visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(17, 94, 163);
        ui.style_mut().visuals.widgets.active.weak_bg_fill = Color32::from_rgb(12, 59, 94);
        ui.add(egui::Button::new(RichText::new(label).color(Color32::WHITE)).min_size(size))
    })
    .inner
}
pub(super) fn home_glyph(painter: &egui::Painter, rect: egui::Rect, color: Color32) {
    let scale = rect.width().min(rect.height()) / 20.0;
    let point = |x, y| rect.center() + egui::vec2(x, y) * scale;
    let stroke = Stroke::new(1.7 * scale, color);
    painter.add(egui::Shape::line(vec![point(-9.0, -0.5), point(0.0, -8.0), point(9.0, -0.5)], stroke));
    painter.add(egui::Shape::line(vec![
        point(-6.5, -2.0), point(-6.5, 7.5), point(-2.0, 7.5), point(-2.0, 2.0),
        point(2.0, 2.0), point(2.0, 7.5), point(6.5, 7.5), point(6.5, -2.0),
    ], stroke));
}

pub(super) fn favorite_glyph(painter: &egui::Painter, center: egui::Pos2, color: Color32) {
    let points = (0..10).map(|i| {
        let angle = std::f32::consts::PI * (i as f32 / 5.0 - 0.5);
        let radius = if i % 2 == 0 { 7.0 } else { 3.3 };
        center + egui::Vec2::angled(angle) * radius
    }).collect();
    painter.add(egui::Shape::closed_line(points, Stroke::new(1.5, color)));
}

pub(super) fn server_glyph(painter: &egui::Painter, rect: egui::Rect, color: Color32) {
    let size = rect.width().min(rect.height() * 1.17);
    let stroke = Stroke::new((size * 0.085).clamp(1.0, 2.0), color);
    for offset in [-0.24, 0.24] {
        let center = rect.center() + egui::vec2(0.0, size * offset);
        let unit = egui::Rect::from_center_size(center, egui::vec2(size, size * 0.35));
        painter.rect_stroke(unit, 1, stroke, egui::StrokeKind::Inside);
        painter.circle_filled(center + egui::vec2(size * 0.25, 0.0), size * 0.06, color);
    }
}

pub(super) fn nav<'a>(
    ui: &mut egui::Ui,
    selected: bool,
    label: impl egui::IntoAtoms<'a>,
    height: f32,
) -> egui::Response {
    let response = ui.add_sized(
        [ui.available_width(), height],
        egui::Button::selectable(selected, label)
            .right_text("")
            .wrap(),
    );
    if selected {
        let p = Palette::new(ui.visuals().dark_mode);
        let rect = egui::Rect::from_min_max(
            response.rect.left_top() + egui::vec2(0.0, 10.0),
            response.rect.left_bottom() + egui::vec2(3.0, -10.0),
        );
        ui.painter().rect_filled(rect, 2.0, p.accent);
    }
    response
}
pub(super) fn tab(ui: &mut egui::Ui, selected: bool, label: &str) -> egui::Response {
    tab_with_width(ui, selected, label, None)
}
pub(super) fn tab_with_width(
    ui: &mut egui::Ui,
    selected: bool,
    label: &str,
    width: Option<f32>,
) -> egui::Response {
    let palette = Palette::new(ui.visuals().dark_mode);
    let text = RichText::new(label).color(if selected {
        palette.accent
    } else {
        palette.secondary
    });
    let button = egui::Button::selectable(selected, text).frame_when_inactive(false);
    let response = if let Some(width) = width {
        let text_width = ui
            .painter()
            .layout_no_wrap(
                label.to_owned(),
                egui::TextStyle::Button.resolve(ui.style()),
                palette.text,
            )
            .size()
            .x;
        if text_width + 2.0 * ui.spacing().button_padding.x <= width {
            ui.add(button)
        } else {
            ui.add_sized([width, 28.0], button.truncate())
        }
    } else {
        ui.add(button)
    };
    if selected {
        let y = response.rect.bottom() - 1.0;
        ui.painter().line_segment(
            [
                egui::pos2(response.rect.left() + 8.0, y),
                egui::pos2(response.rect.right() - 8.0, y),
            ],
            Stroke::new(2.0, palette.accent),
        );
    }
    response
}
pub(super) fn surface(ui: &egui::Ui) -> egui::Frame {
    let p = Palette::new(ui.visuals().dark_mode);
    egui::Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(8)
        .inner_margin(20)
}
pub(super) fn section_title(ui: &mut egui::Ui, text: impl Into<String>) {
    ui.label(RichText::new(text).font(egui::FontId::new(
        20.0,
        egui::FontFamily::Name("Red Hat Medium".into()),
    )));
}
#[cfg(test)]
mod tests {
    use super::*;
    fn luminance(c: Color32) -> f64 {
        let v = [c.r(), c.g(), c.b()].map(|x| {
            let x = x as f64 / 255.0;
            if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        });
        v[0] * 0.2126 + v[1] * 0.7152 + v[2] * 0.0722
    }
    fn contrast(a: Color32, b: Color32) -> f64 {
        let a = luminance(a);
        let b = luminance(b);
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
    #[test]
    fn text_status_and_action_tokens_are_readable_in_both_themes() {
        for dark in [false, true] {
            let p = Palette::new(dark);
            for bg in [p.canvas, p.navigation, p.surface, p.selected] {
                for fg in [p.text, p.secondary, p.accent, p.danger, p.warning] {
                    assert!(contrast(fg, bg) >= 4.5, "{fg:?} on {bg:?}");
                }
            }
        }
        for bg in [
            Color32::from_rgb(15, 108, 189),
            Color32::from_rgb(17, 94, 163),
            Color32::from_rgb(12, 59, 94),
        ] {
            assert!(contrast(Color32::WHITE, bg) >= 4.5);
        }
    }
}

pub(super) fn modal(ctx: &egui::Context, key: &'static str) -> egui::Modal {
    #[cfg(feature = "ui-test")]
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("test-current-dialog"), key));
    let style = ctx.global_style();
    let palette = Palette::new(style.visuals.dark_mode);
    let dim = if style.visuals.dark_mode { 155 } else { 82 };
    let frame = egui::Frame::popup(&style)
        .fill(palette.surface)
        .stroke(Stroke::new(1.0, palette.border))
        .inner_margin(egui::Margin::symmetric(20, 16))
        .corner_radius(10);
    egui::Modal::new(egui::Id::unique(key))
        .frame(frame)
        .backdrop_color(Color32::from_rgba_unmultiplied(15, 28, 41, dim))
}

pub(super) fn dialog_width(ctx: &egui::Context, preferred: f32) -> f32 {
    (ctx.content_rect().width() - 64.0).clamp(1.0, preferred)
}

pub(super) fn dialog_header(ui: &mut egui::Ui, title: &str) {
    ui.heading(RichText::new(title).size(24.0));
    ui.add_space(4.0);
}

/// Put the first action at the trailing edge. Let long actions wrap on compact windows.
pub(super) fn dialog_footer<T>(ui: &mut egui::Ui, actions: impl FnOnce(&mut egui::Ui) -> T) -> T {
    ui.add_space(4.0);
    ui.separator();
    let size = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
    let layout = egui::Layout::right_to_left(egui::Align::Center).with_main_wrap(true);
    let row = ui.allocate_ui_with_layout(size, layout, actions);
    #[cfg(feature = "ui-test")]
    ui.ctx().data_mut(|d| d.insert_temp(
        egui::Id::unique("test-dialog-footer-visible"),
        ui.clip_rect().contains_rect(row.response.rect),
    ));
    row.inner
}
