//! Colours and small painter helpers for the single-page interface.

use eframe::egui::{
    self, Align, Align2, Color32, FontId, Painter, Pos2, Stroke, TextStyle, Visuals,
};

#[derive(Clone, Copy)]
#[allow(dead_code)]
pub struct Palette {
    pub dark: bool,
    pub window: Color32,
    pub card: Color32,
    pub card_hi: Color32,
    pub border: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub hero: Color32,
    pub hero_hi: Color32,
    pub hero_border: Color32,
    pub hero_text: Color32,
    pub hero_muted: Color32,
    pub accent: Color32,
    pub btn_bg: Color32,
    pub btn_fg: Color32,
    pub btn_hover: Color32,
    pub toggle_on: Color32,
    pub chart_down: Color32,
    pub chart_up: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub danger: Color32,
    pub track: Color32,
    pub popup: Color32,
    pub popup_border: Color32,
    pub hairline: Color32,
    pub disabled: Color32,
}

fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb(
        ((hex >> 16) & 0xFF) as u8,
        ((hex >> 8) & 0xFF) as u8,
        (hex & 0xFF) as u8,
    )
}

/// Firefox orange accent used in Firefox mode, tuned for each appearance so
/// small text stays readable on light surfaces and warm on dark ones.
pub fn firefox_accent(dark: bool) -> Color32 {
    if dark {
        rgb(0xFF8A4C)
    } else {
        rgb(0xC2410C)
    }
}

pub fn palette_for(dark: bool, firefox: bool) -> Palette {
    if firefox {
        firefox_palette(dark)
    } else {
        palette(dark)
    }
}

fn firefox_palette(dark: bool) -> Palette {
    // Colours from Firefox's own dark and light themes: soft graphite-lavender
    // surfaces that stay easy on the eyes, with Firefox orange for actions.
    let accent = firefox_accent(dark);
    if dark {
        Palette {
            dark,
            window: rgb(0x1C1B22),
            card: rgb(0x2B2A33),
            card_hi: rgb(0x363540),
            border: rgb(0x44424E),
            text: rgb(0xF7F5FA),
            muted: rgb(0xB7B5C0),
            faint: rgb(0x83818D),
            hero: rgb(0x2E2D37),
            hero_hi: rgb(0x393843),
            hero_border: rgb(0x4B4957),
            hero_text: rgb(0xFBF9FC),
            hero_muted: rgb(0xB9B6C2),
            accent,
            btn_bg: rgb(0xFF8A4C),
            btn_fg: rgb(0x1E120C),
            btn_hover: rgb(0xFFA46E),
            toggle_on: accent,
            chart_down: rgb(0xFFB27A),
            chart_up: rgb(0xFFD6A3),
            ok: rgb(0x8EDDB0),
            warn: rgb(0xF4C77F),
            danger: rgb(0xFF9BA5),
            track: rgb(0x44424E),
            popup: rgb(0x3A3944),
            popup_border: rgb(0x575562),
            hairline: rgb(0x34333D),
            disabled: rgb(0x6F6D79),
        }
    } else {
        Palette {
            dark,
            window: rgb(0xF4F4F7),
            card: rgb(0xFFFFFF),
            card_hi: rgb(0xF0F0F4),
            border: rgb(0xD9D8E0),
            text: rgb(0x1B1A20),
            muted: rgb(0x62616C),
            faint: rgb(0x9695A0),
            hero: rgb(0xFFFFFF),
            hero_hi: rgb(0xF3F2F6),
            hero_border: rgb(0xE0DFE6),
            hero_text: rgb(0x1B1A20),
            hero_muted: rgb(0x62616C),
            accent,
            btn_bg: rgb(0xFF7139),
            btn_fg: rgb(0x21120A),
            btn_hover: rgb(0xFF8551),
            toggle_on: rgb(0xD9531C),
            chart_down: rgb(0xB45309),
            chart_up: rgb(0xC2410C),
            ok: rgb(0x1F9D6B),
            warn: rgb(0xB87A1E),
            danger: rgb(0xD14A55),
            track: rgb(0xDEDEE5),
            popup: rgb(0xFFFFFF),
            popup_border: rgb(0xCFCED8),
            hairline: rgb(0xECECF1),
            disabled: rgb(0xA8A7B2),
        }
    }
}

pub fn palette(dark: bool) -> Palette {
    // Every card follows the chosen appearance; the hero card is light in
    // light mode and dark in dark mode.
    let base = Palette {
        dark,
        window: rgb(0x10121A),
        card: rgb(0x191C27),
        card_hi: rgb(0x222635),
        border: rgb(0x292E40),
        text: rgb(0xF3F1EC),
        muted: rgb(0x969DB3),
        faint: rgb(0x636A80),
        hero: rgb(0x1B1F30),
        hero_hi: rgb(0x242A42),
        hero_border: rgb(0x2E3552),
        hero_text: rgb(0xF8F6F0),
        hero_muted: rgb(0x9AA2C0),
        accent: rgb(0xB9C6FF),
        btn_bg: rgb(0xF2EFE8),
        btn_fg: rgb(0x151825),
        btn_hover: rgb(0xFFFFFF),
        toggle_on: rgb(0x8FA8FF),
        chart_down: rgb(0xA9C0FF),
        chart_up: rgb(0xF3C993),
        ok: rgb(0x8EE3B4),
        warn: rgb(0xF1CC8B),
        danger: rgb(0xFF9AA5),
        track: rgb(0x30364C),
        popup: rgb(0x222738),
        popup_border: rgb(0x3A4160),
        hairline: rgb(0x262B3C),
        disabled: rgb(0x5F667D),
    };

    if dark {
        return base;
    }

    Palette {
        dark,
        window: rgb(0xEEF1F8),
        card: rgb(0xFFFFFF),
        card_hi: rgb(0xF3F5FB),
        border: rgb(0xDFE4EF),
        text: rgb(0x1C1F2E),
        muted: rgb(0x6B7289),
        faint: rgb(0x9AA1B5),
        hero: rgb(0xFFFFFF),
        hero_hi: rgb(0xF3F5FB),
        hero_border: rgb(0xDFE4EF),
        hero_text: rgb(0x1C1F2E),
        hero_muted: rgb(0x6B7289),
        accent: rgb(0x5568C8),
        btn_bg: rgb(0x1B1F30),
        btn_fg: rgb(0xF8F6F0),
        btn_hover: rgb(0x2A3050),
        toggle_on: rgb(0x5568C8),
        chart_down: rgb(0x4F63C8),
        chart_up: rgb(0xC07D32),
        ok: rgb(0x1F9D6B),
        warn: rgb(0xB87A1E),
        danger: rgb(0xD14A55),
        track: rgb(0xD9DFEB),
        popup: rgb(0xFFFFFF),
        popup_border: rgb(0xD8DEEB),
        hairline: rgb(0xE7EAF2),
        disabled: rgb(0xA8AEC0),
    }
}

pub fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

pub fn mix(first: Color32, second: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let blend = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
    Color32::from_rgb(
        blend(first.r(), second.r()),
        blend(first.g(), second.g()),
        blend(first.b(), second.b()),
    )
}

/// The built-in proportional face is light and clean, which matches the thin
/// typography of the reference. Kept behind helpers so weights stay easy to
/// change in one place.
pub fn regular(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Proportional)
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Proportional)
}

/// Apply egui's widget colours so tooltips and built-in elements match the UI.
pub fn apply(ctx: &egui::Context, dark: bool, firefox: bool) {
    let c = palette_for(dark, firefox);
    let mut visuals = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    visuals.override_text_color = Some(c.text);
    visuals.panel_fill = c.window;
    visuals.window_fill = c.popup;
    visuals.window_stroke = Stroke::new(1.0_f32, c.popup_border);
    visuals.window_rounding = egui::Rounding::same(10.0);
    visuals.menu_rounding = egui::Rounding::same(10.0);
    visuals.extreme_bg_color = c.card;
    visuals.faint_bg_color = c.card_hi;
    visuals.selection.bg_fill = c.toggle_on;
    visuals.selection.stroke = Stroke::new(1.0_f32, c.btn_fg);
    visuals.hyperlink_color = c.toggle_on;

    let widgets = &mut visuals.widgets;
    widgets.noninteractive.bg_fill = c.card;
    widgets.noninteractive.weak_bg_fill = c.card;
    widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, c.border);
    widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, c.text);
    widgets.inactive.bg_fill = c.card_hi;
    widgets.inactive.weak_bg_fill = c.card_hi;
    widgets.inactive.bg_stroke = Stroke::new(1.0_f32, c.border);
    widgets.inactive.fg_stroke = Stroke::new(1.0_f32, c.text);
    widgets.hovered.bg_fill = c.card_hi;
    widgets.hovered.weak_bg_fill = c.card_hi;
    widgets.hovered.bg_stroke = Stroke::new(1.0_f32, c.border);
    widgets.hovered.fg_stroke = Stroke::new(1.0_f32, c.text);
    widgets.active.bg_fill = c.border;
    widgets.active.weak_bg_fill = c.border;
    widgets.active.bg_stroke = Stroke::new(1.0_f32, c.toggle_on);
    widgets.active.fg_stroke = Stroke::new(1.0_f32, c.text);
    widgets.open.bg_fill = c.card_hi;
    widgets.open.weak_bg_fill = c.card_hi;
    widgets.open.bg_stroke = Stroke::new(1.0_f32, c.border);
    widgets.open.fg_stroke = Stroke::new(1.0_f32, c.text);

    let mut style = (*ctx.style()).clone();
    style.visuals = visuals;
    style.text_styles = [
        (TextStyle::Heading, medium(15.0)),
        (TextStyle::Body, regular(11.0)),
        (TextStyle::Button, medium(11.0)),
        (TextStyle::Small, regular(9.5)),
        (TextStyle::Monospace, regular(10.5)),
    ]
    .into();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(8.0, 4.0);
    style.spacing.interact_size.y = 24.0;
    style.animation_time = 0.12;
    ctx.set_style(style);

    ctx.tessellation_options_mut(|options| {
        // Smooth every curved edge with a full-pixel soft edge.
        options.feathering = true;
        options.feathering_size_in_pixels = 1.0;
    });
}

pub fn text_width(painter: &Painter, text: &str, font: FontId) -> f32 {
    painter
        .layout_no_wrap(text.to_string(), font, Color32::WHITE)
        .size()
        .x
}

/// Draw uppercase text with letter spacing, anchored horizontally at `pos.x`
/// and vertically centred on `pos.y`.
pub fn paint_tracked(
    painter: &Painter,
    pos: Pos2,
    align: Align2,
    text: &str,
    font: FontId,
    color: Color32,
    tracking: f32,
) {
    let galleys: Vec<_> = text
        .chars()
        .map(|ch| painter.layout_no_wrap(ch.to_string(), font.clone(), color))
        .collect();
    if galleys.is_empty() {
        return;
    }
    let width: f32 = galleys.iter().map(|g| g.size().x).sum::<f32>()
        + tracking * (galleys.len().saturating_sub(1)) as f32;
    let line_height = galleys
        .iter()
        .map(|g| g.size().y)
        .fold(0.0_f32, f32::max);
    let start_x = match align.x() {
        Align::Min => pos.x,
        Align::Center => pos.x - width * 0.5,
        Align::Max => pos.x - width,
    };
    let top = pos.y - line_height * 0.5;
    let mut x = start_x;
    for galley in galleys {
        let advance = galley.size().x;
        painter.galley(Pos2::new(x, top), galley, color);
        x += advance + tracking;
    }
}

pub fn tracked_width(painter: &Painter, text: &str, font: FontId, tracking: f32) -> f32 {
    let widths: f32 = text
        .chars()
        .map(|ch| {
            painter
                .layout_no_wrap(ch.to_string(), font.clone(), Color32::WHITE)
                .size()
                .x
        })
        .sum();
    widths + tracking * text.chars().count().saturating_sub(1) as f32
}

pub fn paint_wrapped_centered(
    painter: &Painter,
    center_x: f32,
    center_y: f32,
    text: &str,
    font: FontId,
    color: Color32,
    wrap_width: f32,
) {
    let galley = painter.layout(text.to_string(), font, color, wrap_width);
    let pos = Pos2::new(
        center_x - galley.size().x * 0.5,
        center_y - galley.size().y * 0.5,
    );
    painter.galley(pos, galley, color);
}
