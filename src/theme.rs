//! Shared colours, fonts and small painting helpers.

use egui::{
    Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Painter, Pos2,
    Rect, RichText, Stroke, StrokeKind, Vec2,
};

use crate::stats::Settings;

#[derive(Clone, Copy)]
pub struct Palette {
    pub felt1: Color32,
    pub felt2: Color32,
    pub felt3: Color32,
    pub board: Color32,
    pub board_line: Color32,
    pub paper: Color32,
    pub paper2: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub line: Color32,
    pub line_strong: Color32,
    pub gold: Color32,
    pub gold_soft: Color32,
    pub red: Color32,
    pub green: Color32,
    pub green_soft: Color32,
    pub amber: Color32,
    pub amber_soft: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub card: Color32,
    pub card_back: Color32,
    pub card_back_line: Color32,
    pub overlay: Color32,
    pub shadow: Color32,
}

pub fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            felt1: Color32::from_rgb(0x0b, 0x22, 0x1a),
            felt2: Color32::from_rgb(0x07, 0x17, 0x12),
            felt3: Color32::from_rgb(0x05, 0x12, 0x0e),
            board: Color32::from_rgb(0x0f, 0x30, 0x24),
            board_line: Color32::from_rgb(0x2b, 0x54, 0x43),
            paper: Color32::from_rgb(0x1b, 0x28, 0x22),
            paper2: Color32::from_rgb(0x22, 0x32, 0x2a),
            ink: Color32::from_rgb(0xf1, 0xea, 0xdb),
            muted: Color32::from_rgb(0xaa, 0xb3, 0xa9),
            line: Color32::from_rgb(0x33, 0x45, 0x3b),
            line_strong: Color32::from_rgb(0x4b, 0x63, 0x54),
            gold: Color32::from_rgb(0xd8, 0xb1, 0x68),
            gold_soft: Color32::from_rgb(0xef, 0xd9, 0xa7),
            red: Color32::from_rgb(0xe0, 0x6b, 0x6b),
            green: Color32::from_rgb(0x9c, 0xc9, 0xae),
            green_soft: Color32::from_rgb(0x22, 0x39, 0x2d),
            amber: Color32::from_rgb(0xe0, 0xb3, 0x71),
            amber_soft: Color32::from_rgb(0x3a, 0x2d, 0x18),
            danger: Color32::from_rgb(0xe8, 0x8b, 0x84),
            danger_soft: Color32::from_rgb(0x3d, 0x23, 0x21),
            card: Color32::from_rgb(0xf4, 0xee, 0xe2),
            card_back: Color32::from_rgb(0x1d, 0x3b, 0x52),
            card_back_line: Color32::from_rgb(0x3f, 0x68, 0x86),
            overlay: Color32::from_black_alpha(170),
            shadow: Color32::from_black_alpha(80),
        }
    } else {
        Palette {
            felt1: Color32::from_rgb(0x12, 0x3f, 0x30),
            felt2: Color32::from_rgb(0x0a, 0x2a, 0x20),
            felt3: Color32::from_rgb(0x08, 0x22, 0x19),
            board: Color32::from_rgb(0x10, 0x38, 0x2a),
            board_line: Color32::from_rgb(0x2e, 0x62, 0x4e),
            paper: Color32::from_rgb(0xf4, 0xee, 0xe2),
            paper2: Color32::from_rgb(0xff, 0xfd, 0xf8),
            ink: Color32::from_rgb(0x1c, 0x24, 0x1f),
            muted: Color32::from_rgb(0x6d, 0x74, 0x6d),
            line: Color32::from_rgb(0xe2, 0xd8, 0xc6),
            line_strong: Color32::from_rgb(0xcd, 0xbf, 0xa5),
            gold: Color32::from_rgb(0xc9, 0x9a, 0x45),
            gold_soft: Color32::from_rgb(0xef, 0xd9, 0xa7),
            red: Color32::from_rgb(0xb3, 0x20, 0x2f),
            green: Color32::from_rgb(0x2f, 0x6b, 0x4f),
            green_soft: Color32::from_rgb(0xe6, 0xf0, 0xe9),
            amber: Color32::from_rgb(0xa6, 0x6b, 0x1f),
            amber_soft: Color32::from_rgb(0xff, 0xf2, 0xd9),
            danger: Color32::from_rgb(0xa9, 0x2e, 0x2e),
            danger_soft: Color32::from_rgb(0xfd, 0xe7, 0xe4),
            card: Color32::from_rgb(0xf8, 0xf3, 0xe7),
            card_back: Color32::from_rgb(0x24, 0x4d, 0x6b),
            card_back_line: Color32::from_rgb(0x4d, 0x7c, 0x9e),
            overlay: Color32::from_black_alpha(140),
            shadow: Color32::from_black_alpha(48),
        }
    }
}

pub const RADIUS: u8 = 18;
pub const RADIUS_SM: u8 = 10;
pub const RADIUS_XS: u8 = 7;

pub fn serif(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("serif".into()))
}

pub fn sans(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn heading(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text)
        .font(serif(size))
        .color(color)
        .strong()
}

pub fn body(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text).font(sans(size)).color(color)
}

pub fn small_caps(text: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(text.into().to_uppercase())
        .font(sans(size))
        .color(color)
        .strong()
}

pub fn apply_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let windows = std::path::Path::new("C:\\Windows\\Fonts");
    let candidates = [
        ("georgia", "georgia.ttf"),
        ("georgia_bold", "georgiab.ttf"),
        ("georgia_italic", "georgiai.ttf"),
    ];
    let mut loaded = Vec::new();
    for (name, file) in candidates {
        let path = windows.join(file);
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert(name.to_string(), FontData::from_owned(bytes).into());
            loaded.push(name.to_string());
        }
    }
    if !loaded.is_empty() {
        let mut serif_family = loaded;
        // A symbol font keeps the suit glyphs available in headings.
        if let Ok(bytes) = std::fs::read(windows.join("seguisym.ttf")) {
            fonts
                .font_data
                .insert("seguisym".into(), FontData::from_owned(bytes).into());
            serif_family.push("seguisym".into());
        }
        fonts
            .families
            .insert(FontFamily::Name("serif".into()), serif_family);
    } else {
        // On systems without Georgia, headings still render with the default
        // family under the "serif" name.
        let fallback = fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        fonts
            .families
            .entry(FontFamily::Name("serif".into()))
            .or_insert(fallback);
    }
    // Make sure the suits are available in normal text too.
    if let Ok(bytes) = std::fs::read(windows.join("seguisym.ttf")) {
        fonts
            .font_data
            .insert("seguisym_body".into(), FontData::from_owned(bytes).into());
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .push("seguisym_body".into());
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push("seguisym_body".into());
    }
    ctx.set_fonts(fonts);
}

pub fn apply_visuals(ctx: &egui::Context, settings: &Settings) {
    let p = palette(settings.dark);
    let mut visuals = if settings.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.panel_fill = Color32::TRANSPARENT;
    visuals.window_fill = p.paper;
    visuals.window_stroke = Stroke::new(1.0_f32, p.line);
    visuals.override_text_color = Some(p.ink);
    visuals.widgets.noninteractive.bg_fill = p.paper;
    visuals.widgets.inactive.bg_fill = p.paper2;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.ink);
    visuals.widgets.hovered.bg_fill = p.amber_soft;
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.ink);
    visuals.widgets.active.bg_fill = p.gold_soft;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.ink);
    visuals.selection.bg_fill = p.gold_soft;
    visuals.selection.stroke = Stroke::new(1.0_f32, p.ink);
    visuals.extreme_bg_color = p.paper2;
    visuals.faint_bg_color = p.paper2;
    visuals.window_corner_radius = CornerRadius::same(RADIUS);
    visuals.menu_corner_radius = CornerRadius::same(RADIUS_SM);
    ctx.set_visuals(visuals);
}

pub fn paint_background(painter: &Painter, rect: Rect, p: &Palette) {
    const STEPS: usize = 48;
    for i in 0..STEPS {
        let t = i as f32 / (STEPS - 1) as f32;
        let color = if t < 0.55 {
            lerp_color(p.felt1, p.felt2, t / 0.55)
        } else {
            lerp_color(p.felt2, p.felt3, (t - 0.55) / 0.45)
        };
        let y0 = rect.top() + rect.height() * i as f32 / STEPS as f32;
        let y1 = rect.top() + rect.height() * (i + 1) as f32 / STEPS as f32 + 1.0;
        painter.rect_filled(
            Rect::from_min_max(Pos2::new(rect.left(), y0), Pos2::new(rect.right(), y1)),
            0.0,
            color,
        );
    }
    // Soft gold glow in the upper left, like felt under a lamp.
    let center = Pos2::new(rect.left() + rect.width() * 0.18, rect.top() + rect.height() * 0.02);
    for i in (1..=8).rev() {
        let r = rect.width() * 0.05 * i as f32;
        let alpha = (10.0 / i as f32) as u8;
        painter.circle_filled(center, r, Color32::from_rgba_unmultiplied(201, 154, 69, alpha));
    }
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()))
}

pub fn panel(painter: &Painter, rect: Rect, fill: Color32, line: Color32, radius: u8) {
    let shadow = Rect::from_min_max(
        Pos2::new(rect.left() + 1.0, rect.top() + 4.0),
        Pos2::new(rect.right() + 1.0, rect.bottom() + 5.0),
    );
    painter.rect_filled(shadow, CornerRadius::same(radius), Color32::from_black_alpha(28));
    painter.rect(
        rect,
        CornerRadius::same(radius),
        fill,
        Stroke::new(1.0_f32, line),
        StrokeKind::Inside,
    );
}

pub fn dashed_rect(painter: &Painter, rect: Rect, color: Color32, radius: f32) {
    let stroke = Stroke::new(1.0_f32, color);
    // egui has no dashed rect; a light outline plus corner ticks reads well.
    painter.rect_stroke(
        rect,
        CornerRadius::same(radius as u8),
        stroke,
        StrokeKind::Inside,
    );
    let tick = 6.0;
    let c = color;
    let s = Stroke::new(1.5_f32, c);
    for (corner, dx, dy) in [
        (rect.left_top(), 1.0, 1.0),
        (rect.right_top(), -1.0, 1.0),
        (rect.left_bottom(), 1.0, -1.0),
        (rect.right_bottom(), -1.0, -1.0),
    ] {
        painter.line_segment(
            [corner, Pos2::new(corner.x + tick * dx, corner.y)],
            s,
        );
        painter.line_segment(
            [corner, Pos2::new(corner.x, corner.y + tick * dy)],
            s,
        );
    }
}

pub fn wrapped_text(
    painter: &Painter,
    pos: Pos2,
    width: f32,
    text: &str,
    font: FontId,
    color: Color32,
) -> Rect {
    let galley = painter.layout(text.to_string(), font, color, width);
    let rect = Rect::from_min_size(pos, galley.size());
    painter.galley(pos, galley, color);
    rect
}

pub fn centered_text(
    painter: &Painter,
    rect: Rect,
    text: &str,
    font: FontId,
    color: Color32,
) -> Rect {
    let galley = painter.layout_no_wrap(text.to_string(), font, color);
    let pos = rect.center() - galley.size() / 2.0;
    let out = Rect::from_min_size(pos, galley.size());
    painter.galley(pos, galley, color);
    out
}

pub fn text_size(painter: &Painter, text: &str, font: FontId) -> Vec2 {
    painter
        .layout_no_wrap(text.to_string(), font, Color32::WHITE)
        .size()
}

pub fn align_center(painter: &Painter, rect: Rect, text: &str, font: FontId, color: Color32) {
    painter.text(rect.center(), Align2::CENTER_CENTER, text, font, color);
}
