//! Shared visual language for SenkuStudio.

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Margin, RichText, Stroke, Ui};

pub const BG: Color32 = Color32::from_rgb(12, 16, 22);
pub const PANEL: Color32 = Color32::from_rgb(18, 24, 32);
pub const CARD: Color32 = Color32::from_rgb(24, 32, 43);
pub const CARD_ALT: Color32 = Color32::from_rgb(29, 38, 51);
pub const BORDER: Color32 = Color32::from_rgb(47, 61, 78);
pub const TEXT: Color32 = Color32::from_rgb(226, 232, 240);
pub const MUTED: Color32 = Color32::from_rgb(139, 153, 171);
pub const ACCENT: Color32 = Color32::from_rgb(94, 234, 212);
pub const VIOLET: Color32 = Color32::from_rgb(167, 139, 250);
pub const AMBER: Color32 = Color32::from_rgb(251, 191, 36);
pub const OK: Color32 = Color32::from_rgb(74, 222, 128);
pub const DANGER: Color32 = Color32::from_rgb(248, 113, 113);
pub const BLUE: Color32 = Color32::from_rgb(96, 165, 250);

/// Install the compact dark theme once at start-up.
pub fn install(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.window_fill = PANEL;
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.extreme_bg_color = Color32::from_rgb(9, 12, 17);
    visuals.faint_bg_color = CARD;
    visuals.selection.bg_fill = ACCENT.gamma_multiply(0.22);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.hyperlink_color = ACCENT;
    visuals.warn_fg_color = AMBER;
    visuals.error_fg_color = DANGER;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.inactive.bg_fill = CARD_ALT;
    visuals.widgets.inactive.weak_bg_fill = CARD_ALT;
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(39, 51, 66);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(39, 51, 66);
    visuals.widgets.active.bg_fill = ACCENT.gamma_multiply(0.35);
    visuals.widgets.active.weak_bg_fill = ACCENT.gamma_multiply(0.35);
    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    style.spacing.interact_size.y = 24.0;
    style.spacing.scroll.bar_width = 8.0;
    style
        .text_styles
        .insert(egui::TextStyle::Heading, FontId::proportional(20.0));
    style
        .text_styles
        .insert(egui::TextStyle::Body, FontId::proportional(14.0));
    style
        .text_styles
        .insert(egui::TextStyle::Button, FontId::proportional(13.5));
    style
        .text_styles
        .insert(egui::TextStyle::Small, FontId::proportional(11.5));
    style
        .text_styles
        .insert(egui::TextStyle::Monospace, FontId::monospace(13.0));
    ctx.set_style(style);
}

pub fn title(text: impl Into<String>) -> RichText {
    RichText::new(text).size(22.0).strong().color(TEXT)
}

pub fn heading(text: impl Into<String>) -> RichText {
    RichText::new(text).size(15.0).strong().color(TEXT)
}

pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text).size(12.0).color(MUTED)
}

pub fn mono(text: impl Into<String>) -> RichText {
    RichText::new(text).monospace().color(TEXT)
}

pub fn panel_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(PANEL)
        .inner_margin(Margin::symmetric(12, 10))
}

pub fn card() -> egui::Frame {
    egui::Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(12))
}

/// A small coloured label used for object kinds and status chips.
pub fn pill(ui: &mut Ui, text: &str, color: Color32) {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), FontId::proportional(10.5), color);
    let padding = egui::vec2(8.0, 3.0);
    let (rect, _) = ui.allocate_exact_size(galley.size() + padding * 2.0, egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(20), color.gamma_multiply(0.15));
    ui.painter().galley(rect.min + padding, galley, color);
}

/// Full-width selectable row with a right-aligned metadata badge.
pub fn list_row(ui: &mut Ui, selected: bool, title: &str, meta: &str) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 25.0), egui::Sense::click());
    if selected {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), ACCENT.gamma_multiply(0.14));
        ui.painter().rect_filled(
            egui::Rect::from_min_size(rect.min, egui::vec2(3.0, rect.height())),
            CornerRadius::same(2),
            ACCENT,
        );
    } else if response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), CARD_ALT);
    }
    let painter = ui.painter().with_clip_rect(rect);
    let color = if selected { ACCENT } else { TEXT };
    painter.text(
        rect.left_center() + egui::vec2(9.0, 0.0),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(13.0),
        color,
    );
    if !meta.is_empty() {
        painter.text(
            rect.right_center() - egui::vec2(8.0, 0.0),
            Align2::RIGHT_CENTER,
            meta,
            FontId::proportional(10.5),
            if selected { ACCENT } else { MUTED },
        );
    }
    response
}

/// A navigation entry in the left rail.
pub fn nav_item(ui: &mut Ui, selected: bool, label: &str, hint: &str) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 32.0), egui::Sense::click());
    let fill = if selected {
        ACCENT.gamma_multiply(0.16)
    } else if response.hovered() {
        CARD_ALT
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
    }
    ui.painter().text(
        rect.left_center() + egui::vec2(10.0, 0.0),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.5),
        if selected { ACCENT } else { TEXT },
    );
    ui.painter().text(
        rect.right_center() - egui::vec2(10.0, 0.0),
        Align2::RIGHT_CENTER,
        hint,
        FontId::proportional(10.0),
        MUTED,
    );
    response
}

/// Section caption used above cards and groups.
pub fn section(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text.to_ascii_uppercase())
            .size(10.5)
            .strong()
            .color(MUTED),
    );
}

pub fn layer_label(ui: &mut Ui, text: &str, color: Color32, count: usize) {
    ui.horizontal(|ui| {
        let (dot, _) = ui.allocate_exact_size(egui::vec2(7.0, 7.0), egui::Sense::hover());
        ui.painter().circle_filled(dot.center(), 3.5, color);
        ui.label(RichText::new(text).size(11.0).strong().color(color));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(count.to_string()).size(10.5).color(MUTED));
        });
    });
}

pub fn key_value(ui: &mut Ui, key: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.add_sized(
            [104.0, 18.0],
            egui::Label::new(RichText::new(key).size(11.5).color(MUTED)),
        );
        ui.label(RichText::new(value).size(12.5).color(TEXT));
    });
}

pub fn stat_card(ui: &mut Ui, label: &str, value: String, color: Color32) {
    card()
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_min_width(104.0);
            ui.label(RichText::new(value).size(21.0).strong().color(color));
            ui.label(RichText::new(label).size(10.5).color(MUTED));
        });
}

pub fn dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.0, color);
}

pub fn subtle_button(label: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(label).size(12.0).color(TEXT))
        .fill(CARD_ALT)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(6))
}

pub fn accent_button(label: &str) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(label)
            .size(12.5)
            .strong()
            .color(Color32::from_rgb(7, 18, 20)),
    )
    .fill(ACCENT)
    .corner_radius(CornerRadius::same(6))
}
