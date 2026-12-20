use std::fs;
use std::path::Path;

use arabizer_core::arabic::shape_and_reverse_rtl;
use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, Margin, Rounding, Stroke, Vec2, Visuals,
};

pub const BG_DARK: Color32 = Color32::from_rgb(0x12, 0x14, 0x1a);
pub const BG_CARD: Color32 = Color32::from_rgb(0x1a, 0x1d, 0x26);
pub const BG_SIDEBAR: Color32 = Color32::from_rgb(0x15, 0x18, 0x21);
pub const ACCENT: Color32 = Color32::from_rgb(0x22, 0xd3, 0xee);
pub const ACCENT_DIM: Color32 = Color32::from_rgb(0x16, 0x4e, 0x63);
pub const SUCCESS: Color32 = Color32::from_rgb(0x10, 0xb9, 0x81);
pub const WARNING: Color32 = Color32::from_rgb(0xf5, 0x9e, 0x0b);
pub const DANGER: Color32 = Color32::from_rgb(0xef, 0x44, 0x44);
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xf1, 0xf5, 0xf9);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x94, 0xa3, 0xb8);

const BORDER_SUBTLE: Color32 = Color32::from_rgb(0x2a, 0x2f, 0x3d);
const BG_ELEVATED: Color32 = Color32::from_rgb(0x22, 0x26, 0x32);
const BG_HOVER: Color32 = Color32::from_rgb(0x28, 0x2d, 0x3b);
const BG_EXTREME: Color32 = Color32::from_rgb(0x0c, 0x0e, 0x13);
const CORNER_RADIUS: f32 = 8.0;

pub fn apply_theme(ctx: &egui::Context) {
    let mut visuals = Visuals::dark();

    visuals.dark_mode = true;
    visuals.panel_fill = BG_DARK;
    visuals.window_fill = BG_CARD;
    visuals.extreme_bg_color = BG_EXTREME;
    visuals.faint_bg_color = Color32::from_rgb(0x1f, 0x23, 0x2e);
    visuals.code_bg_color = BG_SIDEBAR;

    visuals.override_text_color = Some(TEXT_PRIMARY);
    visuals.hyperlink_color = ACCENT;
    visuals.warn_fg_color = WARNING;
    visuals.error_fg_color = DANGER;

    visuals.window_rounding = Rounding::same(CORNER_RADIUS);
    visuals.menu_rounding = Rounding::same(CORNER_RADIUS);
    visuals.window_stroke = Stroke::new(1.0, BORDER_SUBTLE);

    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(0x22, 0xd3, 0xee, 48);
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    visuals.slider_trailing_fill = true;

    let rounding = Rounding::same(CORNER_RADIUS);

    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.weak_bg_fill = BG_CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_MUTED);
    visuals.widgets.noninteractive.rounding = rounding;

    visuals.widgets.inactive.bg_fill = BG_ELEVATED;
    visuals.widgets.inactive.weak_bg_fill = BG_CARD;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER_SUBTLE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.widgets.inactive.rounding = rounding;

    visuals.widgets.hovered.bg_fill = BG_HOVER;
    visuals.widgets.hovered.weak_bg_fill = BG_ELEVATED;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.5, TEXT_PRIMARY);
    visuals.widgets.hovered.rounding = rounding;
    visuals.widgets.hovered.expansion = 1.0;

    visuals.widgets.active.bg_fill = ACCENT_DIM;
    visuals.widgets.active.weak_bg_fill = ACCENT_DIM;
    visuals.widgets.active.bg_stroke = Stroke::new(1.5, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.5, Color32::WHITE);
    visuals.widgets.active.rounding = rounding;
    visuals.widgets.active.expansion = 1.0;

    visuals.widgets.open.bg_fill = BG_CARD;
    visuals.widgets.open.weak_bg_fill = BG_ELEVATED;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    visuals.widgets.open.rounding = rounding;

    ctx.style_mut(|style| {
        style.visuals = visuals;
        style.spacing.item_spacing = Vec2::new(10.0, 8.0);
        style.spacing.button_padding = Vec2::new(14.0, 8.0);
        style.spacing.window_margin = Margin::same(14.0);
        style.spacing.menu_margin = Margin::same(8.0);
        style.spacing.indent = 18.0;
        style.spacing.interact_size = Vec2::new(44.0, 28.0);
    });
}

pub fn load_arabic_fonts(ctx: &egui::Context) {
    let candidates = [
        "assets/IBMPlexSansArabic-Regular.ttf",
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\tahoma.ttf",
        r"C:\Windows\Fonts\arial.ttf",
    ];

    for path_str in candidates {
        let path = Path::new(path_str);
        if let Ok(bytes) = fs::read(path) {
            let mut fonts = FontDefinitions::default();
            let font_name = "arabic_primary".to_owned();

            fonts
                .font_data
                .insert(font_name.clone(), FontData::from_owned(bytes));

            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .insert(0, font_name.clone());

            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .push(font_name);

            ctx.set_fonts(fonts);
            return;
        }
    }
}

pub fn ar(text: &str) -> String {
    if !text.chars().any(is_arabic_char) {
        return text.to_owned();
    }
    let shaped = shape_and_reverse_rtl(text);
    // Keep contiguous ASCII alphanumeric/dot/dash runs (e.g. v2.1, RTL, API, #12) readable LTR.
    let chars: Vec<char> = shaped.chars().collect();
    let mut out = String::with_capacity(shaped.len());
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch.is_ascii_alphanumeric() {
            let start = i;
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric() || matches!(chars[i], '.' | '_' | '-' | ':' | '/'))
            {
                i += 1;
            }
            // Trim trailing punctuation that doesn't belong to the token
            let mut end = i;
            while end > start && matches!(chars[end - 1], '.' | ':' | '-' | '/') {
                end -= 1;
            }
            for k in (start..end).rev() {
                out.push(chars[k]);
            }
            for k in end..i {
                out.push(chars[k]);
            }
        } else {
            out.push(match ch {
                '(' => ')',
                ')' => '(',
                '[' => ']',
                ']' => '[',
                _ => ch,
            });
            i += 1;
        }
    }
    out
}

#[inline]
fn is_arabic_char(c: char) -> bool {
    matches!(
        c as u32,
        0x0600..=0x06FF
            | 0x0750..=0x077F
            | 0x08A0..=0x08FF
            | 0xFB50..=0xFDFF
            | 0xFE70..=0xFEFF
    )
}
