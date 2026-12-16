//! The look of the installer: the colours of the original game's box art (measured as the average
//! of its most common tones), Windows' own Segoe UI fonts, and an "OPEN TDLM" wordmark drawn in
//! the style of the game's logo (heavy italic white letters with a blue drop shadow and a swoosh).
//!
//! No image or font ships with the project: the fonts are read from `C:\Windows\Fonts` at run
//! time, and egui's own font is used if they are missing.

use eframe::egui::{
    self, epaint::Mesh, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect,
    Shape, Stroke, Vec2,
};
use std::sync::Arc;

/// The red of the big "24".
pub const RED: Color32 = Color32::from_rgb(0xD3, 0x3B, 0x2A);
/// A lighter red, for hovered buttons.
pub const RED_LIGHT: Color32 = Color32::from_rgb(0xE5, 0x55, 0x40);
/// The dark blue outline of the "24".
pub const BLUE: Color32 = Color32::from_rgb(0x32, 0x34, 0x70);
/// The night blue of the dial behind it.
pub const NIGHT: Color32 = Color32::from_rgb(0x2E, 0x36, 0x4B);
/// The almost black of the shadows.
pub const INK: Color32 = Color32::from_rgb(0x2C, 0x2C, 0x34);
/// The darkest background (under text fields).
pub const DEEP: Color32 = Color32::from_rgb(0x1E, 0x21, 0x2C);
/// The drop shadow of the wordmark.
const SHADOW: Color32 = Color32::from_rgb(0x0E, 0x10, 0x18);
/// The sky blue of the dial's markings.
pub const SKY: Color32 = Color32::from_rgb(0x6D, 0x8A, 0xCB);
/// The green of the track side.
pub const GREEN: Color32 = Color32::from_rgb(0x4E, 0x6E, 0x4D);
/// The cream of the headlights.
pub const CREAM: Color32 = Color32::from_rgb(0xF7, 0xF3, 0xD3);
/// The white of the letters.
pub const WHITE: Color32 = Color32::from_rgb(0xFB, 0xFB, 0xFA);

/// The font family of the wordmark and the headings (Segoe UI Black Italic).
pub fn heavy() -> FontFamily {
    FontFamily::Name("heavy".into())
}

/// The font family of the strong labels (Segoe UI Semibold).
pub fn strong() -> FontFamily {
    FontFamily::Name("strong".into())
}

fn system_font(file: &str) -> Option<Vec<u8>> {
    let windir = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
    std::fs::read(std::path::Path::new(&windir).join("Fonts").join(file)).ok()
}

/// Fonts and colours.
pub fn apply(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mut put = |name: &str, file: &str, family: Option<FontFamily>| {
        let Some(bytes) = system_font(file) else { return };
        fonts.font_data.insert(name.to_owned(), Arc::new(FontData::from_owned(bytes)));
        match family {
            // The body font goes first in the proportional family; egui's fonts stay as fallback.
            None => fonts.families.entry(FontFamily::Proportional).or_default().insert(0, name.to_owned()),
            Some(f) => fonts.families.entry(f).or_default().insert(0, name.to_owned()),
        }
    };
    put("segoe", "segoeui.ttf", None);
    put("segoe-black-italic", "seguibli.ttf", Some(heavy()));
    put("segoe-semibold", "seguisb.ttf", Some(strong()));
    // A family without any font would panic when used: fall back to the default one.
    for f in [heavy(), strong()] {
        let fallback = fonts.families[&FontFamily::Proportional].clone();
        fonts.families.entry(f).or_default().extend(fallback);
    }
    ctx.set_fonts(fonts);

    ctx.global_style_mut(|style| {
        style.spacing.item_spacing = Vec2::new(8.0, 7.0);
        style.spacing.button_padding = Vec2::new(14.0, 6.0);
        style.spacing.interact_size.y = 26.0;
        for (text_style, size) in [
            (egui::TextStyle::Body, 14.5),
            (egui::TextStyle::Button, 14.5),
            (egui::TextStyle::Small, 12.0),
            (egui::TextStyle::Heading, 24.0),
        ] {
            let family = if text_style == egui::TextStyle::Heading { heavy() } else { FontFamily::Proportional };
            style.text_styles.insert(text_style, FontId::new(size, family));
        }
        let v = &mut style.visuals;
        *v = egui::Visuals::dark();
        v.panel_fill = INK;
        v.window_fill = INK;
        v.extreme_bg_color = DEEP;
        v.faint_bg_color = NIGHT;
        v.hyperlink_color = SKY;
        v.override_text_color = Some(WHITE);
        v.selection.bg_fill = RED;
        v.selection.stroke = Stroke::new(1.0, WHITE);
        let r = CornerRadius::same(3);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, NIGHT);
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, WHITE);
        v.widgets.inactive.weak_bg_fill = NIGHT;
        // `bg_fill` is the inside of radio buttons and check boxes: darker than the boxes they sit in.
        v.widgets.inactive.bg_fill = DEEP;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, SKY.gamma_multiply(0.6));
        v.widgets.inactive.fg_stroke = Stroke::new(1.0, WHITE);
        v.widgets.inactive.corner_radius = r;
        v.widgets.hovered.weak_bg_fill = BLUE;
        v.widgets.hovered.bg_fill = DEEP;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, SKY);
        v.widgets.hovered.fg_stroke = Stroke::new(1.5, WHITE);
        v.widgets.hovered.corner_radius = r;
        v.widgets.active.weak_bg_fill = RED;
        v.widgets.active.bg_fill = RED;
        v.widgets.active.bg_stroke = Stroke::new(1.0, WHITE);
        v.widgets.active.fg_stroke = Stroke::new(2.0, WHITE);
        v.widgets.active.corner_radius = r;
    });
}

/// A vertical gradient filling `rect`.
pub fn vertical_gradient(painter: &egui::Painter, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    painter.add(Shape::mesh(mesh));
}

/// A stripe across `rect` that rises by `rise` from left to right, `h` tall, its left end at `y`.
fn stripe(painter: &egui::Painter, rect: Rect, y: f32, h: f32, rise: f32, color: Color32) {
    let (l, r) = (rect.left() - 2.0, rect.right() + 2.0);
    let points = vec![Pos2::new(l, y), Pos2::new(r, y - rise), Pos2::new(r, y - rise + h), Pos2::new(l, y + h)];
    painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
}

/// The race stripes of the sidebar: white, red and blue, rising like the box art's "24".
pub fn stripes(painter: &egui::Painter, rect: Rect) {
    let clip = painter.with_clip_rect(rect);
    let (y, rise) = (rect.bottom() - 52.0, 70.0);
    stripe(&clip, rect, y, 9.0, rise, WHITE);
    stripe(&clip, rect, y + 13.0, 15.0, rise, RED);
    stripe(&clip, rect, y + 32.0, 7.0, rise, BLUE);
}

/// A page title in the heavy italic, with a short red bar under it.
pub fn heading(ui: &mut egui::Ui, text: &str) {
    ui.heading(text);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(56.0, 4.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, RED);
    ui.add_space(8.0);
}

/// The "OPEN TDLM" wordmark with its top-left corner at `pos`; returns the space it takes.
pub fn wordmark(painter: &egui::Painter, pos: Pos2, size: f32) -> Vec2 {
    let font = FontId::new(size, heavy());
    let text = "OPEN TDLM";
    let galley = painter.layout_no_wrap(text.to_owned(), font.clone(), WHITE);
    let w = galley.size().x;
    let h = galley.size().y;
    // The swoosh above the letters, thick on the left and thin on the right, as on the logo.
    let sw = vec![
        Pos2::new(pos.x + 6.0, pos.y + 4.0),
        Pos2::new(pos.x + w + 10.0, pos.y),
        Pos2::new(pos.x + w + 10.0, pos.y + 1.5),
        Pos2::new(pos.x + 2.0, pos.y + 9.0),
    ];
    painter.add(Shape::convex_polygon(sw, WHITE, Stroke::NONE));
    let top = pos.y + 8.0;
    // Drop shadow, then a dark outline, then the white letters.
    painter.text(Pos2::new(pos.x + 3.0, top + 3.0), Align2::LEFT_TOP, text, font.clone(), SHADOW);
    for d in [Vec2::new(-1.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, -1.0), Vec2::new(0.0, 1.0)] {
        painter.text(Pos2::new(pos.x, top) + d, Align2::LEFT_TOP, text, font.clone(), INK);
    }
    painter.text(Pos2::new(pos.x, top), Align2::LEFT_TOP, text, font, WHITE);
    Vec2::new(w + 12.0, h + 10.0)
}

/// A filled red button (the main action of a page).
pub fn primary(text: &str) -> egui::Button<'_> {
    egui::Button::new(egui::RichText::new(text).color(WHITE).family(strong()))
        .fill(RED)
        .stroke(Stroke::new(1.0, RED_LIGHT))
        .corner_radius(CornerRadius::same(3))
        .min_size(Vec2::new(96.0, 30.0))
}

/// A plain button (Back, Cancel).
pub fn secondary(text: &str) -> egui::Button<'_> {
    egui::Button::new(text).min_size(Vec2::new(84.0, 30.0))
}
