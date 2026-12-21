use std::borrow::Cow;
use std::collections::HashSet;
use std::sync::OnceLock;

use gpui::{App, Font, FontFallbacks, FontFeatures, font};

pub const TERMINAL_FAMILY: &str = "Fira Code";
const UI_FAMILY: &str = "Geist";

const TERMINAL_FALLBACKS: &[&str] = &[
    "GeistMono Nerd Font Mono",
    "FiraCode Nerd Font Mono",
    "FiraCode Nerd Font",
    "Symbols Nerd Font Mono",
    "DejaVu Sans Mono",
    "Noto Sans Mono",
];
const UI_FALLBACKS: &[&str] = &["Adwaita Sans", "Inter", "DejaVu Sans"];

static INSTALLED_FAMILIES: OnceLock<HashSet<String>> = OnceLock::new();

const BUNDLED_FONTS: &[&[u8]] = &[
    include_bytes!("../data/fonts/FiraCode-Regular.ttf"),
    include_bytes!("../data/fonts/FiraCode-Medium.ttf"),
    include_bytes!("../data/fonts/FiraCode-SemiBold.ttf"),
    include_bytes!("../data/fonts/FiraCode-Bold.ttf"),
    include_bytes!("../data/fonts/FiraCode-Light.ttf"),
    include_bytes!("../data/fonts/Geist-Regular.ttf"),
    include_bytes!("../data/fonts/Geist-Medium.ttf"),
    include_bytes!("../data/fonts/Geist-SemiBold.ttf"),
    include_bytes!("../data/fonts/Geist-Bold.ttf"),
    include_bytes!("../data/fonts/GeistMono-Regular.ttf"),
    include_bytes!("../data/fonts/GeistMono-Bold.ttf"),
    include_bytes!("../data/fonts/GeistMono-Italic.ttf"),
    include_bytes!("../data/fonts/GeistMono-BoldItalic.ttf"),
    include_bytes!("../data/fonts/GeistMonoNerdFontMono-Regular.otf"),
];

pub fn setup(cx: &mut App) {
    let text_system = cx.text_system().clone();
    let fonts = BUNDLED_FONTS.iter().copied().map(Cow::Borrowed).collect();
    if let Err(err) = text_system.add_fonts(fonts) {
        eprintln!("velocitty: failed to load bundled fonts: {err}");
    }
    let _ = INSTALLED_FAMILIES.set(text_system.all_font_names().into_iter().collect());
    #[cfg(target_os = "linux")]
    cx.set_text_rendering_mode(gpui::TextRenderingMode::Grayscale);
}

fn fallbacks(families: &[&str]) -> Option<FontFallbacks> {
    Some(FontFallbacks::from_fonts(
        families.iter().map(|s| s.to_string()).collect(),
    ))
}

pub fn ui_font() -> Font {
    if cfg!(target_os = "linux") {
        Font {
            fallbacks: fallbacks(UI_FALLBACKS),
            ..font(UI_FAMILY)
        }
    } else {
        font(".SystemUIFont")
    }
}

pub fn terminal_font(family: &str, disable_ligatures: bool) -> Font {
    let features = if disable_ligatures {
        FontFeatures::disable_ligatures()
    } else {
        FontFeatures::default()
    };

    let resolved = match INSTALLED_FAMILIES.get() {
        Some(installed) => installed_or_default(family, installed),
        None => family,
    };
    Font {
        features,
        fallbacks: fallbacks(TERMINAL_FALLBACKS),
        ..font(resolved.to_string())
    }
}

fn installed_or_default<'a>(family: &'a str, installed: &HashSet<String>) -> &'a str {
    if installed.contains(family) {
        family
    } else {
        TERMINAL_FAMILY
    }
}

/// Returns `(cell_width, font_size)` with the glyph advance snapped on whole device pixels.
pub fn snap_cell(advance: f32, font_size: f32, column_spacing: f32, scale: f32) -> (f32, f32) {
    if advance <= 0.0 || scale <= 0.0 {
        return (advance * column_spacing, font_size);
    }
    let snap = |value: f32| (value * scale).round().max(1.0) / scale;
    let snapped = snap(advance);
    (
        snap(snapped * column_spacing),
        font_size * snapped / advance,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(actual: f32, expected: f32) {
        assert!((actual - expected).abs() < 1e-3, "{actual} != {expected}");
    }

    #[test]
    fn snap_cell_rounds_advance_and_scales_font() {
        let (cell, size) = snap_cell(7.8, 13.0, 1.0, 1.0);
        assert_close(cell, 8.0);
        assert_close(size, 13.333);
        assert_close(size * 0.6, cell);
    }

    #[test]
    fn snap_cell_uses_device_pixels() {
        let (cell, size) = snap_cell(7.8, 13.0, 1.0, 1.25);
        assert_close(cell * 1.25, 10.0);
        assert_close(size * 0.6, cell);
        assert_close(snap_cell(7.8, 13.0, 1.0, 2.0).0, 8.0);
        assert_close(snap_cell(7.2, 12.0, 1.0, 2.0).0, 7.0);
    }

    #[test]
    fn snap_cell_rounds_column_spacing() {
        let (cell, size) = snap_cell(7.8, 13.0, 1.2, 1.0);
        assert_close(cell, 10.0);
        assert_close(size, 13.333);
    }

    #[test]
    fn snap_cell_keeps_invalid_metrics() {
        assert_eq!(snap_cell(0.0, 13.0, 1.0, 1.0), (0.0, 13.0));
        assert_eq!(snap_cell(8.0, 13.0, 1.0, 0.0), (8.0, 13.0));
    }

    #[test]
    fn missing_family_uses_fira_code() {
        let installed = HashSet::from(["Hack".to_string()]);
        assert_eq!(installed_or_default("Hack", &installed), "Hack");
        assert_eq!(installed_or_default("Gone", &installed), TERMINAL_FAMILY);
    }

    #[test]
    fn terminal_font_respects_disable_ligatures() {
        let no_ligs = terminal_font(TERMINAL_FAMILY, true);
        assert_eq!(no_ligs.family.as_ref(), TERMINAL_FAMILY);
        assert_eq!(no_ligs.features.is_calt_enabled(), Some(false));

        let with_ligs = terminal_font(TERMINAL_FAMILY, false);
        assert_eq!(with_ligs.features.is_calt_enabled(), None);
        assert!(with_ligs.fallbacks.is_some());
    }

    #[test]
    fn ui_font_matches_platform() {
        let f = ui_font();
        if cfg!(target_os = "linux") {
            assert_eq!(f.family.as_ref(), UI_FAMILY);
            assert!(f.fallbacks.is_some());
        } else {
            assert_eq!(f.family.as_ref(), ".SystemUIFont");
        }
    }
}
