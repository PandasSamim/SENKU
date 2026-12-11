//! Shared visual language for SenkuStudio — the Obsidian glass design system.
//!
//! Every surface, control, icon and label in the application is painted from
//! this module, so the whole workspace keeps one coherent, flagship-desk look:
//! deep obsidian canvas, elevated glass panels, hairline borders, crisp
//! typography and a single electric accent.

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Margin, Painter, Pos2,
    Rect, RichText, Stroke, StrokeKind, Ui, Vec2,
};
use std::sync::{Arc, OnceLock};

// ---------------------------------------------------------------------------
// Palette
// ---------------------------------------------------------------------------

/// Deep obsidian canvas — `#0D1117`.
pub const BG: Color32 = Color32::from_rgb(13, 17, 23);
/// Elevated panel surface — `#161B22`.
pub const SURFACE: Color32 = Color32::from_rgb(22, 27, 34);
/// Alias kept for the panel surfaces used across the views.
pub const PANEL: Color32 = SURFACE;
/// Raised card surface — `#1C2128`.
pub const CARD: Color32 = Color32::from_rgb(28, 33, 40);
/// Slightly brighter card used for nested rows and inputs.
pub const CARD_ALT: Color32 = Color32::from_rgb(35, 42, 51);
/// Hover state for clickable rows.
pub const HOVER: Color32 = Color32::from_rgb(45, 54, 66);
/// Subtle 1 px hairline border — `#30363D`.
pub const BORDER: Color32 = Color32::from_rgb(48, 54, 61);
/// Crisp primary text — `#F0F6FC`.
pub const TEXT: Color32 = Color32::from_rgb(240, 246, 252);
/// Muted secondary text — `#8B949E`.
pub const MUTED: Color32 = Color32::from_rgb(139, 148, 158);
/// Electric teal primary accent — `#00D1B2`.
pub const ACCENT: Color32 = Color32::from_rgb(0, 209, 178);
/// Cool blue secondary accent — `#2F81F7`.
pub const BLUE: Color32 = Color32::from_rgb(47, 129, 247);
/// Emerald success state — `#3FB950`.
pub const OK: Color32 = Color32::from_rgb(63, 185, 80);
/// Soft coral error state — `#F85149`.
pub const DANGER: Color32 = Color32::from_rgb(248, 81, 73);
/// Warm amber, used for weak entities and warnings — `#D29922`.
pub const AMBER: Color32 = Color32::from_rgb(210, 153, 34);
/// Violet, used for ISA hierarchies and system objects — `#A371F7`.
pub const VIOLET: Color32 = Color32::from_rgb(163, 113, 247);

/// Corner radius for cards and large surfaces.
pub const RADIUS_CARD: u8 = 8;
/// Corner radius for buttons and inputs.
pub const RADIUS_CONTROL: u8 = 6;

/// Typography sizes.
pub const SIZE_DISPLAY: f32 = 18.0;
pub const SIZE_BODY: f32 = 14.0;
pub const SIZE_BUTTON: f32 = 13.0;
pub const SIZE_LABEL: f32 = 12.0;
pub const SIZE_MONO: f32 = 13.5;

/// Monospace line height multiplier used for code and result surfaces.
pub const MONO_LINE_SPACING: f32 = 1.4;

// ---------------------------------------------------------------------------
// Typography
// ---------------------------------------------------------------------------

/// The font stack that was resolved at start-up.
struct Loaded {
    defs: egui::FontDefinitions,
    /// Semibold family used for headers.
    display: FontFamily,
    /// Regular proportional family used for body copy.
    body: FontFamily,
    /// Strict monospace family used for SQL, grids and terminal output.
    mono: FontFamily,
    /// True when a system font was found and installed.
    system: bool,
}

static LOADED: OnceLock<Loaded> = OnceLock::new();

fn loaded() -> &'static Loaded {
    LOADED.get_or_init(load_fonts)
}

/// Read the first font file that exists on this machine.
fn first_existing(paths: &[&str]) -> Option<Vec<u8>> {
    for path in paths {
        if let Ok(bytes) = std::fs::read(path) {
            if !bytes.is_empty() {
                return Some(bytes);
            }
        }
    }
    None
}

/// Resolve the UI font stack: a clean proportional sans for the chrome and a
/// strict monospace face for code. Falls back to the bundled egui fonts.
fn load_fonts() -> Loaded {
    let mut defs = egui::FontDefinitions::default();

    let regular = first_existing(&[
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\arial.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
        "/Library/Fonts/Arial.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
    ]);
    let semibold = first_existing(&[
        r"C:\Windows\Fonts\seguisb.ttf",
        r"C:\Windows\Fonts\segoeuib.ttf",
        r"C:\Windows\Fonts\arialbd.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
        "/Library/Fonts/Arial Bold.ttf",
    ]);
    let mono = first_existing(&[
        r"C:\Windows\Fonts\consola.ttf",
        r"C:\Windows\Fonts\cour.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf",
        "/Library/Fonts/Menlo.ttc",
    ]);

    let mut system = false;
    let body_family = FontFamily::Proportional;
    let mut display_family = FontFamily::Proportional;

    if let Some(bytes) = regular {
        defs.font_data.insert(
            "Senku Sans".to_string(),
            Arc::new(egui::FontData::from_owned(bytes)),
        );
        defs.families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "Senku Sans".to_string());
        system = true;
    }

    if let Some(bytes) = semibold {
        defs.font_data.insert(
            "Senku Sans Display".to_string(),
            Arc::new(egui::FontData::from_owned(bytes)),
        );
        let mut chain = vec!["Senku Sans Display".to_string()];
        if defs.font_data.contains_key("Senku Sans") {
            chain.push("Senku Sans".to_string());
        }
        display_family = FontFamily::Name("Senku Display".into());
        defs.families.insert(display_family.clone(), chain);
        system = true;
    }

    let mut mono_family = FontFamily::Monospace;
    if let Some(bytes) = mono {
        defs.font_data.insert(
            "Senku Mono".to_string(),
            Arc::new(egui::FontData::from_owned(bytes)),
        );
        defs.families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, "Senku Mono".to_string());
        mono_family = FontFamily::Monospace;
        system = true;
    }

    Loaded {
        defs,
        display: display_family,
        body: body_family,
        mono: mono_family,
        system,
    }
}

/// Semibold display font (18 px headers).
pub fn display_font() -> FontId {
    FontId {
        family: loaded().display.clone(),
        size: SIZE_DISPLAY,
    }
}

/// Regular proportional font (14 px body copy).
pub fn body_font() -> FontId {
    FontId {
        family: loaded().body.clone(),
        size: SIZE_BODY,
    }
}

/// Strict monospace font (13.5 px, code and grids).
pub fn mono_font() -> FontId {
    FontId {
        family: loaded().mono.clone(),
        size: SIZE_MONO,
    }
}

/// Row height of the monospace face, used to align the code gutter.
pub fn mono_row_height(ui: &Ui) -> f32 {
    let font = mono_font();
    ui.fonts(|f| f.row_height(&font))
}

/// True when a system font stack was installed.
pub fn has_system_fonts() -> bool {
    loaded().system
}

// ---------------------------------------------------------------------------
// Theme installation
// ---------------------------------------------------------------------------

/// Install the Obsidian glass theme and the resolved font stack.
pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(loaded().defs.clone());

    let mut style = (*ctx.style()).clone();
    let mut visuals = egui::Visuals::dark();

    visuals.panel_fill = BG;
    visuals.window_fill = SURFACE;
    visuals.window_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.menu_corner_radius = CornerRadius::same(8);
    visuals.extreme_bg_color = Color32::from_rgb(9, 12, 17);
    visuals.faint_bg_color = CARD;
    visuals.override_text_color = None;
    visuals.selection.bg_fill = ACCENT.gamma_multiply(0.24);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.hyperlink_color = ACCENT;
    visuals.warn_fg_color = AMBER;
    visuals.error_fg_color = DANGER;

    let radius = CornerRadius::same(RADIUS_CONTROL);
    visuals.widgets.noninteractive.bg_fill = CARD;
    visuals.widgets.noninteractive.weak_bg_fill = CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.noninteractive.corner_radius = radius;

    visuals.widgets.inactive.bg_fill = CARD_ALT;
    visuals.widgets.inactive.weak_bg_fill = CARD_ALT;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.inactive.corner_radius = radius;

    visuals.widgets.hovered.bg_fill = HOVER;
    visuals.widgets.hovered.weak_bg_fill = HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(72, 82, 94));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.hovered.corner_radius = radius;

    visuals.widgets.active.bg_fill = ACCENT.gamma_multiply(0.28);
    visuals.widgets.active.weak_bg_fill = ACCENT.gamma_multiply(0.28);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.active.corner_radius = radius;

    visuals.widgets.open.bg_fill = CARD_ALT;
    visuals.widgets.open.weak_bg_fill = CARD_ALT;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, BORDER);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.open.corner_radius = radius;

    style.visuals = visuals;
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 7.0);
    style.spacing.interact_size.y = 28.0;
    style.spacing.scroll.bar_width = 10.0;
    style.spacing.scroll.floating_width = 6.0;
    style.spacing.menu_margin = Margin::same(8);
    style.spacing.slider_width = 12.0;
    style.spacing.window_margin = Margin::same(12);
    style.spacing.indent = 14.0;

    style
        .text_styles
        .insert(egui::TextStyle::Heading, display_font());
    style.text_styles.insert(egui::TextStyle::Body, body_font());
    style.text_styles.insert(
        egui::TextStyle::Button,
        FontId {
            family: loaded().body.clone(),
            size: SIZE_BUTTON,
        },
    );
    style.text_styles.insert(
        egui::TextStyle::Small,
        FontId {
            family: loaded().body.clone(),
            size: SIZE_LABEL,
        },
    );
    style
        .text_styles
        .insert(egui::TextStyle::Monospace, mono_font());

    ctx.set_style(style);
}

// ---------------------------------------------------------------------------
// Text helpers
// ---------------------------------------------------------------------------

/// 18 px semibold page title.
pub fn title(text: impl Into<String>) -> RichText {
    RichText::new(text)
        .font(display_font())
        .size(SIZE_DISPLAY)
        .color(TEXT)
}

/// 15 px semibold section heading.
pub fn heading(text: impl Into<String>) -> RichText {
    RichText::new(text)
        .font(display_font())
        .size(15.0)
        .color(TEXT)
}

/// 14 px body copy.
pub fn body(text: impl Into<String>) -> RichText {
    RichText::new(text)
        .font(body_font())
        .size(SIZE_BODY)
        .color(TEXT)
}

/// 12 px muted secondary text.
pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text)
        .font(body_font())
        .size(SIZE_LABEL)
        .color(MUTED)
}

/// 11 px faint caption.
pub fn caption(text: impl Into<String>) -> RichText {
    RichText::new(text)
        .font(body_font())
        .size(11.0)
        .color(MUTED)
}

/// Strict monospace text.
pub fn mono(text: impl Into<String>) -> RichText {
    RichText::new(text)
        .font(mono_font())
        .size(SIZE_MONO)
        .color(TEXT)
}

/// Monospace text in a given colour.
pub fn mono_colored(text: impl Into<String>, color: Color32) -> RichText {
    RichText::new(text)
        .font(mono_font())
        .size(SIZE_MONO)
        .color(color)
}

// ---------------------------------------------------------------------------
// Frames
// ---------------------------------------------------------------------------

/// Flat panel frame used by side panels.
pub fn panel_frame() -> Frame {
    Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .inner_margin(Margin::symmetric(14, 12))
}

/// Elevated glass card with hairline border, rounded corners and soft shadow.
pub fn card() -> Frame {
    Frame::new()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(RADIUS_CARD))
        .shadow(egui::epaint::Shadow {
            offset: [0, 2],
            blur: 10,
            spread: 0,
            color: Color32::from_black_alpha(48),
        })
        .inner_margin(Margin::symmetric(14, 12))
}

/// Flat recessed surface used for code, trees and result grids.
pub fn surface_frame() -> Frame {
    Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(RADIUS_CARD))
        .inner_margin(Margin::symmetric(10, 8))
}

/// Recessed code surface (editor and terminal output).
pub fn code_frame() -> Frame {
    Frame::new()
        .fill(Color32::from_rgb(10, 14, 20))
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(CornerRadius::same(RADIUS_CARD))
        .inner_margin(Margin::symmetric(10, 8))
}

/// A 1 px hairline stroke in the border colour.
pub fn hairline() -> Stroke {
    Stroke::new(1.0_f32, BORDER)
}

/// Paint a soft shadow beneath a rounded rectangle.
pub fn shadow(painter: &Painter, rect: Rect, radius: f32, strength: f32) {
    let mut offset = Rect::from_min_size(rect.min + Vec2::new(0.0, 3.0), rect.size());
    offset = offset.expand(1.0);
    painter.rect_filled(
        offset,
        CornerRadius::same(radius as u8),
        Color32::from_black_alpha((70.0 * strength) as u8),
    );
}

// ---------------------------------------------------------------------------
// Badges, pills and dots
// ---------------------------------------------------------------------------

/// A small coloured label used for object kinds and status chips.
pub fn pill(ui: &mut Ui, text: &str, color: Color32) {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), FontId::proportional(10.5), color);
    let padding = Vec2::new(8.0, 3.0);
    let (rect, _) = ui.allocate_exact_size(galley.size() + padding * 2.0, egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(20), color.gamma_multiply(0.16));
    ui.painter().galley(rect.min + padding, galley, color);
}

/// A bordered badge, used for roles, normal forms and object kinds.
pub fn badge(ui: &mut Ui, text: &str, color: Color32) {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), FontId::proportional(11.0), color);
    let padding = Vec2::new(7.0, 3.0);
    let (rect, _) = ui.allocate_exact_size(galley.size() + padding * 2.0, egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(5), color.gamma_multiply(0.14));
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(5),
        Stroke::new(1.0_f32, color.gamma_multiply(0.45)),
        StrokeKind::Inside,
    );
    ui.painter().galley(rect.min + padding, galley, color);
}

/// Paint a connected poly-line through a list of points.
fn polyline(painter: &Painter, points: Vec<Pos2>, color: Color32, width: f32) {
    if points.len() < 2 {
        return;
    }
    painter.add(egui::epaint::Shape::line(
        points,
        egui::epaint::PathStroke::new(width, color),
    ));
}

/// A coloured status dot.
pub fn dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(8.0, 8.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.0, color);
}

/// A small ring used for the collapsed/expanded state of a tree node.
pub fn chevron(ui: &mut Ui, expanded: bool, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(12.0, 12.0), egui::Sense::hover());
    let painter = ui.painter();
    let center = rect.center();
    let r = 3.0;
    if expanded {
        polyline(
            painter,
            vec![
                center + Vec2::new(-r, 0.0),
                center + Vec2::new(0.0, r),
                center + Vec2::new(r, 0.0),
            ],
            color,
            1.4,
        );
    } else {
        polyline(
            painter,
            vec![
                center + Vec2::new(0.0, -r),
                center + Vec2::new(r, 0.0),
                center + Vec2::new(0.0, r),
            ],
            color,
            1.4,
        );
    }
}

// ---------------------------------------------------------------------------
// Buttons
// ---------------------------------------------------------------------------

/// Neutral secondary button.
pub fn subtle_button(label: &str) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(label)
            .font(body_font())
            .size(SIZE_BUTTON)
            .color(TEXT),
    )
    .fill(CARD_ALT)
    .stroke(Stroke::new(1.0_f32, BORDER))
    .corner_radius(CornerRadius::same(RADIUS_CONTROL))
}

/// Primary accent button with dark label.
pub fn accent_button(label: &str) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(label)
            .font(body_font())
            .size(SIZE_BUTTON)
            .color(Color32::from_rgb(4, 20, 18)),
    )
    .fill(ACCENT)
    .stroke(Stroke::new(1.0_f32, ACCENT))
    .corner_radius(CornerRadius::same(RADIUS_CONTROL))
}

/// Ghost button with no fill, used inside dense toolbars.
pub fn ghost_button(label: &str) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(label)
            .font(body_font())
            .size(SIZE_BUTTON)
            .color(MUTED),
    )
    .fill(Color32::TRANSPARENT)
    .stroke(Stroke::NONE)
    .corner_radius(CornerRadius::same(RADIUS_CONTROL))
}

/// A vertical hairline between toolbar groups.
pub fn toolbar_divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(1.0, 18.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, BORDER);
}

// ---------------------------------------------------------------------------
// Icons
// ---------------------------------------------------------------------------

/// The geometric icon set used by the activity rail and toolbars.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Database,
    Editor,
    Diagram,
    Algebra,
    Normalize,
    Storage,
    Labs,
    Search,
    Run,
    Download,
    Upload,
    Plus,
    Close,
    Refresh,
    Panel,
    Key,
    Table,
    View,
    Index,
    User,
    Terminal,
    Check,
    Warning,
    Grid,
    Filter,
    Bolt,
}

/// Paint a crisp vector icon centred on `center` inside a `size` box.
pub fn draw_icon(painter: &Painter, icon: Icon, center: Pos2, size: f32, color: Color32) {
    let stroke = Stroke::new(1.5_f32, color);
    let half = size * 0.5;
    let left = center.x - half;
    let right = center.x + half;
    let top = center.y - half;
    let bottom = center.y + half;

    match icon {
        Icon::Database => {
            painter.add(egui::epaint::Shape::Ellipse(
                egui::epaint::EllipseShape::filled(
                    center + Vec2::new(0.0, -half * 0.55),
                    Vec2::new(half * 0.92, half * 0.34),
                    color.gamma_multiply(0.22),
                ),
            ));
            painter.add(egui::epaint::Shape::Ellipse(
                egui::epaint::EllipseShape::stroke(
                    center + Vec2::new(0.0, -half * 0.55),
                    Vec2::new(half * 0.92, half * 0.34),
                    stroke,
                ),
            ));
            painter.line_segment(
                [
                    Pos2::new(left, center.y - half * 0.55),
                    Pos2::new(left, bottom - half * 0.25),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(right, center.y - half * 0.55),
                    Pos2::new(right, bottom - half * 0.25),
                ],
                stroke,
            );
            painter.add(egui::epaint::Shape::Ellipse(
                egui::epaint::EllipseShape::stroke(
                    center + Vec2::new(0.0, bottom - half * 0.25),
                    Vec2::new(half * 0.92, half * 0.34),
                    stroke,
                ),
            ));
        }
        Icon::Editor => {
            painter.rect_stroke(
                Rect::from_center_size(center, Vec2::new(size, size * 0.86)),
                CornerRadius::same(4),
                stroke,
                StrokeKind::Middle,
            );
            polyline(
                painter,
                vec![
                    Pos2::new(left + size * 0.18, center.y - size * 0.14),
                    Pos2::new(left + size * 0.34, center.y),
                    Pos2::new(left + size * 0.18, center.y + size * 0.14),
                ],
                color,
                1.5,
            );
            painter.line_segment(
                [
                    Pos2::new(left + size * 0.46, center.y + size * 0.16),
                    Pos2::new(right - size * 0.16, center.y + size * 0.16),
                ],
                stroke,
            );
        }
        Icon::Diagram => {
            let a = Pos2::new(center.x - half * 0.62, center.y - half * 0.52);
            let b = Pos2::new(center.x + half * 0.62, center.y - half * 0.52);
            let c = Pos2::new(center.x, center.y + half * 0.58);
            painter.line_segment([a, c], stroke);
            painter.line_segment([b, c], stroke);
            painter.circle_filled(a, size * 0.15, color);
            painter.circle_filled(b, size * 0.15, color);
            painter.circle_filled(c, size * 0.15, color);
        }
        Icon::Algebra => {
            painter.circle_stroke(center + Vec2::new(-size * 0.14, 0.0), half * 0.62, stroke);
            painter.circle_stroke(center + Vec2::new(size * 0.14, 0.0), half * 0.62, stroke);
        }
        Icon::Normalize => {
            let widths = [size, size * 0.72, size * 0.46];
            for (index, width) in widths.iter().enumerate() {
                let y = top + size * 0.28 + index as f32 * size * 0.24;
                painter.rect_filled(
                    Rect::from_center_size(Pos2::new(center.x, y), Vec2::new(*width, size * 0.13)),
                    CornerRadius::same(2),
                    color.gamma_multiply(1.0 - index as f32 * 0.18),
                );
            }
        }
        Icon::Storage => {
            for index in 0..3 {
                let y = top + size * 0.24 + index as f32 * size * 0.26;
                painter.rect_stroke(
                    Rect::from_center_size(
                        Pos2::new(center.x, y),
                        Vec2::new(size * 0.86, size * 0.2),
                    ),
                    CornerRadius::same(2),
                    stroke,
                    StrokeKind::Middle,
                );
            }
        }
        Icon::Labs => {
            let cell = size * 0.36;
            for column in 0..2 {
                for row in 0..2 {
                    let x = center.x - half + cell * 0.55 + column as f32 * cell;
                    let y = center.y - half + cell * 0.55 + row as f32 * cell;
                    painter.rect_filled(
                        Rect::from_center_size(Pos2::new(x, y), Vec2::new(cell * 0.8, cell * 0.8)),
                        CornerRadius::same(2),
                        color.gamma_multiply(0.85),
                    );
                }
            }
        }
        Icon::Search => {
            painter.circle_stroke(
                center + Vec2::new(-size * 0.08, -size * 0.08),
                half * 0.55,
                stroke,
            );
            painter.line_segment(
                [
                    center + Vec2::new(size * 0.22, size * 0.22),
                    center + Vec2::new(size * 0.46, size * 0.46),
                ],
                stroke,
            );
        }
        Icon::Run => {
            let mut points = vec![
                Pos2::new(center.x - size * 0.22, center.y - size * 0.34),
                Pos2::new(center.x + size * 0.34, center.y),
                Pos2::new(center.x - size * 0.22, center.y + size * 0.34),
            ];
            points.push(points[0]);
            painter.add(egui::epaint::Shape::convex_polygon(
                points,
                color,
                Stroke::NONE,
            ));
        }
        Icon::Download => {
            painter.line_segment(
                [
                    Pos2::new(center.x, top + size * 0.06),
                    Pos2::new(center.x, center.y + size * 0.2),
                ],
                stroke,
            );
            polyline(
                painter,
                vec![
                    Pos2::new(center.x - size * 0.22, center.y),
                    Pos2::new(center.x, center.y + size * 0.22),
                    Pos2::new(center.x + size * 0.22, center.y),
                ],
                color,
                1.5,
            );
            painter.line_segment(
                [
                    Pos2::new(left, bottom - size * 0.08),
                    Pos2::new(right, bottom - size * 0.08),
                ],
                stroke,
            );
        }
        Icon::Upload => {
            painter.line_segment(
                [
                    Pos2::new(center.x, center.y + size * 0.26),
                    Pos2::new(center.x, top + size * 0.06),
                ],
                stroke,
            );
            polyline(
                painter,
                vec![
                    Pos2::new(center.x - size * 0.22, center.y - size * 0.06),
                    Pos2::new(center.x, top - size * 0.16),
                    Pos2::new(center.x + size * 0.22, center.y - size * 0.06),
                ],
                color,
                1.5,
            );
            painter.line_segment(
                [
                    Pos2::new(left, bottom - size * 0.08),
                    Pos2::new(right, bottom - size * 0.08),
                ],
                stroke,
            );
        }
        Icon::Plus => {
            painter.line_segment(
                [
                    Pos2::new(center.x - half * 0.7, center.y),
                    Pos2::new(center.x + half * 0.7, center.y),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x, center.y - half * 0.7),
                    Pos2::new(center.x, center.y + half * 0.7),
                ],
                stroke,
            );
        }
        Icon::Close => {
            painter.line_segment(
                [
                    Pos2::new(center.x - half * 0.6, center.y - half * 0.6),
                    Pos2::new(center.x + half * 0.6, center.y + half * 0.6),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x + half * 0.6, center.y - half * 0.6),
                    Pos2::new(center.x - half * 0.6, center.y + half * 0.6),
                ],
                stroke,
            );
        }
        Icon::Refresh => {
            let points: Vec<Pos2> = (0..18)
                .map(|index| {
                    let angle = -0.6 + index as f32 * 0.26;
                    Pos2::new(
                        center.x + angle.cos() * half * 0.7,
                        center.y + angle.sin() * half * 0.7,
                    )
                })
                .collect();
            painter.add(egui::epaint::Shape::line(
                points,
                egui::epaint::PathStroke::new(stroke.width, color),
            ));
            polyline(
                painter,
                vec![
                    Pos2::new(center.x + half * 0.28, center.y - half * 0.86),
                    Pos2::new(center.x + half * 0.74, center.y - half * 0.6),
                    Pos2::new(center.x + half * 0.36, center.y - half * 0.3),
                ],
                color,
                1.5,
            );
        }
        Icon::Panel => {
            painter.rect_stroke(
                Rect::from_center_size(center, Vec2::new(size, size * 0.86)),
                CornerRadius::same(4),
                stroke,
                StrokeKind::Middle,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x - size * 0.18, top),
                    Pos2::new(center.x - size * 0.18, bottom),
                ],
                stroke,
            );
        }
        Icon::Key => {
            painter.circle_stroke(center + Vec2::new(-size * 0.22, 0.0), half * 0.4, stroke);
            painter.line_segment(
                [center + Vec2::new(0.0, 0.0), Pos2::new(right, center.y)],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(right - size * 0.22, center.y),
                    Pos2::new(right - size * 0.22, center.y + size * 0.22),
                ],
                stroke,
            );
        }
        Icon::Table => {
            painter.rect_stroke(
                Rect::from_center_size(center, Vec2::new(size * 0.92, size * 0.8)),
                CornerRadius::same(3),
                stroke,
                StrokeKind::Middle,
            );
            painter.line_segment(
                [
                    Pos2::new(left + size * 0.04, center.y),
                    Pos2::new(right - size * 0.04, center.y),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x, center.y),
                    Pos2::new(center.x, bottom - size * 0.06),
                ],
                stroke,
            );
        }
        Icon::View => {
            painter.add(egui::epaint::Shape::Ellipse(
                egui::epaint::EllipseShape::stroke(
                    center,
                    Vec2::new(half * 0.95, half * 0.55),
                    stroke,
                ),
            ));
            painter.circle_filled(center, half * 0.24, color);
        }
        Icon::Index => {
            let root = Pos2::new(center.x, center.y - half * 0.62);
            let left = Pos2::new(center.x - half * 0.62, center.y + half * 0.5);
            let right = Pos2::new(center.x + half * 0.62, center.y + half * 0.5);
            painter.line_segment([root, left], stroke);
            painter.line_segment([root, right], stroke);
            painter.circle_filled(root, size * 0.14, color);
            painter.circle_filled(left, size * 0.14, color);
            painter.circle_filled(right, size * 0.14, color);
        }
        Icon::User => {
            painter.circle_stroke(center + Vec2::new(0.0, -half * 0.34), half * 0.34, stroke);
            painter.add(egui::epaint::Shape::Ellipse(
                egui::epaint::EllipseShape::stroke(
                    center + Vec2::new(0.0, half * 0.52),
                    Vec2::new(half * 0.72, half * 0.46),
                    stroke,
                ),
            ));
        }
        Icon::Terminal => {
            painter.rect_stroke(
                Rect::from_center_size(center, Vec2::new(size * 0.94, size * 0.74)),
                CornerRadius::same(4),
                stroke,
                StrokeKind::Middle,
            );
            polyline(
                painter,
                vec![
                    Pos2::new(left + size * 0.18, center.y - size * 0.12),
                    Pos2::new(left + size * 0.34, center.y),
                    Pos2::new(left + size * 0.18, center.y + size * 0.12),
                ],
                color,
                1.5,
            );
            painter.line_segment(
                [
                    Pos2::new(center.x + size * 0.04, center.y + size * 0.14),
                    Pos2::new(right - size * 0.16, center.y + size * 0.14),
                ],
                stroke,
            );
        }
        Icon::Check => {
            polyline(
                painter,
                vec![
                    Pos2::new(left + size * 0.12, center.y),
                    Pos2::new(center.x - size * 0.04, center.y + size * 0.24),
                    Pos2::new(right - size * 0.08, top + size * 0.22),
                ],
                color,
                1.6,
            );
        }
        Icon::Warning => {
            painter.add(egui::epaint::Shape::convex_polygon(
                vec![
                    Pos2::new(center.x, top),
                    Pos2::new(right, bottom),
                    Pos2::new(left, bottom),
                ],
                color.gamma_multiply(0.18),
                stroke,
            ));
            painter.line_segment(
                [
                    Pos2::new(center.x, center.y - size * 0.18),
                    Pos2::new(center.x, center.y + size * 0.1),
                ],
                stroke,
            );
            painter.circle_filled(
                Pos2::new(center.x, center.y + size * 0.26),
                size * 0.06,
                color,
            );
        }
        Icon::Grid => {
            let cell = size * 0.4;
            for column in 0..2 {
                for row in 0..2 {
                    let x = center.x - half + cell * 0.55 + column as f32 * cell;
                    let y = center.y - half + cell * 0.55 + row as f32 * cell;
                    painter.rect_stroke(
                        Rect::from_center_size(
                            Pos2::new(x, y),
                            Vec2::new(cell * 0.78, cell * 0.78),
                        ),
                        CornerRadius::same(2),
                        stroke,
                        StrokeKind::Middle,
                    );
                }
            }
        }
        Icon::Filter => {
            polyline(
                painter,
                vec![
                    Pos2::new(left, top + size * 0.12),
                    Pos2::new(right, top + size * 0.12),
                    Pos2::new(center.x + size * 0.1, center.y),
                    Pos2::new(center.x + size * 0.1, bottom - size * 0.12),
                    Pos2::new(center.x - size * 0.1, bottom - size * 0.02),
                    Pos2::new(center.x - size * 0.1, center.y),
                ],
                color,
                1.5,
            );
        }
        Icon::Bolt => {
            painter.add(egui::epaint::Shape::convex_polygon(
                vec![
                    Pos2::new(center.x + size * 0.16, top),
                    Pos2::new(center.x - size * 0.24, center.y + size * 0.08),
                    Pos2::new(center.x + size * 0.02, center.y + size * 0.08),
                    Pos2::new(center.x - size * 0.12, bottom),
                    Pos2::new(center.x + size * 0.26, center.y - size * 0.12),
                    Pos2::new(center.x, center.y - size * 0.12),
                ],
                color,
                Stroke::NONE,
            ));
        }
    }
}

/// A square icon-only button used in dense toolbars.
pub fn icon_button(ui: &mut Ui, icon: Icon, tooltip: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(28.0, 28.0), egui::Sense::click());
    let painter = ui.painter();
    if response.hovered() {
        painter.rect_filled(rect, CornerRadius::same(RADIUS_CONTROL), HOVER);
    }
    draw_icon(
        painter,
        icon,
        rect.center(),
        15.0,
        if response.hovered() { TEXT } else { MUTED },
    );
    response.on_hover_text(tooltip)
}

/// A square icon-only button painted with the accent colour.
pub fn accent_icon_button(ui: &mut Ui, icon: Icon, tooltip: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(28.0, 28.0), egui::Sense::click());
    let painter = ui.painter();
    let fill = if response.hovered() {
        ACCENT.gamma_multiply(0.3)
    } else {
        ACCENT.gamma_multiply(0.16)
    };
    painter.rect_filled(rect, CornerRadius::same(RADIUS_CONTROL), fill);
    draw_icon(painter, icon, rect.center(), 15.0, ACCENT);
    response.on_hover_text(tooltip)
}

/// An entry of the compact left activity rail.
pub fn rail_item(ui: &mut Ui, selected: bool, icon: Icon, tooltip: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(36.0, 36.0), egui::Sense::click());
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, CornerRadius::same(8), ACCENT.gamma_multiply(0.16));
        painter.rect_filled(
            Rect::from_min_size(rect.min, Vec2::new(2.5, rect.height())),
            CornerRadius::same(2),
            ACCENT,
        );
    } else if response.hovered() {
        painter.rect_filled(rect, CornerRadius::same(8), HOVER);
    }
    let color = if selected { ACCENT } else { MUTED };
    draw_icon(painter, icon, rect.center(), 18.0, color);
    response.on_hover_text(tooltip)
}

// ---------------------------------------------------------------------------
// Rows, sections and cards
// ---------------------------------------------------------------------------

/// Full-width selectable row with a right-aligned metadata badge.
pub fn list_row(ui: &mut Ui, selected: bool, title: &str, meta: &str) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), egui::Sense::click());
    if selected {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), ACCENT.gamma_multiply(0.15));
        ui.painter().rect_filled(
            Rect::from_min_size(rect.min, Vec2::new(3.0, rect.height())),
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
        rect.left_center() + Vec2::new(9.0, 0.0),
        Align2::LEFT_CENTER,
        title,
        FontId {
            family: loaded().body.clone(),
            size: SIZE_BUTTON,
        },
        color,
    );
    if !meta.is_empty() {
        painter.text(
            rect.right_center() - Vec2::new(9.0, 0.0),
            Align2::RIGHT_CENTER,
            meta,
            FontId {
                family: loaded().body.clone(),
                size: 10.5,
            },
            if selected { ACCENT } else { MUTED },
        );
    }
    response
}

/// Section caption used above cards and groups.
pub fn section(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text.to_ascii_uppercase())
            .font(body_font())
            .size(10.5)
            .color(MUTED),
    );
}

/// A three-layer architecture caption with a coloured dot and a count.
pub fn layer_label(ui: &mut Ui, text: &str, color: Color32, count: usize) {
    ui.horizontal(|ui| {
        let (dot, _) = ui.allocate_exact_size(Vec2::new(7.0, 7.0), egui::Sense::hover());
        ui.painter().circle_filled(dot.center(), 3.5, color);
        ui.label(
            RichText::new(text)
                .font(body_font())
                .size(11.0)
                .color(color),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(caption(count.to_string()));
        });
    });
}

/// A `key: value` row with a muted key.
pub fn key_value(ui: &mut Ui, key: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.add_sized([112.0, 18.0], egui::Label::new(muted(key)));
        ui.label(
            RichText::new(value)
                .font(body_font())
                .size(12.5)
                .color(TEXT),
        );
    });
}

/// A compact statistic card.
pub fn stat_card(ui: &mut Ui, label: &str, value: String, color: Color32) {
    card()
        .inner_margin(Margin::symmetric(12, 9))
        .show(ui, |ui| {
            ui.set_min_width(108.0);
            ui.label(
                RichText::new(value)
                    .font(display_font())
                    .size(20.0)
                    .color(color),
            );
            ui.label(muted(label));
        });
}

/// A page header with title, subtitle and a right aligned action area.
pub fn page_header(ui: &mut Ui, text: &str, subtitle: &str) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.add_space(2.0);
            ui.label(title(text));
            ui.label(muted(subtitle));
        });
    });
}

/// Paint a faint dot grid, used as the ER diagram canvas background.
pub fn dot_grid(painter: &Painter, rect: Rect, spacing: f32, offset: Vec2, color: Color32) {
    let mut x = rect.left() - (offset.x % spacing);
    while x < rect.right() {
        let mut y = rect.top() - (offset.y % spacing);
        while y < rect.bottom() {
            painter.circle_filled(Pos2::new(x, y) + offset, 1.0, color);
            y += spacing;
        }
        x += spacing;
    }
}

/// The zebra stripe colour for a result row.
pub fn stripe(index: usize) -> Color32 {
    if index.is_multiple_of(2) {
        Color32::TRANSPARENT
    } else {
        Color32::from_rgb(255, 255, 255).gamma_multiply(0.022)
    }
}

/// Draw a cubic bezier connector between two points.
pub fn connector(
    painter: &Painter,
    from: Pos2,
    to: Pos2,
    color: Color32,
    width: f32,
    horizontal: bool,
) {
    let bend = if horizontal {
        let dx = (to.x - from.x).abs().max(30.0) * 0.5;
        [
            from,
            Pos2::new(from.x + dx, from.y),
            Pos2::new(to.x - dx, to.y),
            to,
        ]
    } else {
        let dy = (to.y - from.y).abs().max(30.0) * 0.5;
        [
            from,
            Pos2::new(from.x, from.y + dy),
            Pos2::new(to.x, to.y - dy),
            to,
        ]
    };
    painter.add(egui::epaint::Shape::CubicBezier(
        egui::epaint::CubicBezierShape::from_points_stroke(
            bend,
            false,
            Color32::TRANSPARENT,
            egui::epaint::PathStroke::new(width, color),
        ),
    ));
}

/// Draw a vertical resize handle between two stacked panes.
pub fn split_handle(ui: &mut Ui, state: &mut f32) {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 7.0), egui::Sense::drag());
    let painter = ui.painter();
    if response.hovered() || response.dragged() {
        painter.rect_filled(
            rect,
            CornerRadius::same(3),
            ACCENT.gamma_multiply(if response.dragged() { 0.35 } else { 0.18 }),
        );
    }
    painter.rect_filled(
        Rect::from_center_size(rect.center(), Vec2::new(44.0, 3.0)),
        CornerRadius::same(2),
        if response.dragged() { ACCENT } else { BORDER },
    );
    if response.dragged() {
        *state = (*state + response.drag_delta().y).clamp(0.15, 0.85);
    }
}

/// Convenience wrapper for a right aligned horizontal group.
pub fn toolbar(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    ui.with_layout(egui::Layout::right_to_left(Align::Center), add_contents);
}
