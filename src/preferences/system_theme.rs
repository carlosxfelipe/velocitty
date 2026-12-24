use gpui::{Hsla, WindowAppearance, rgb};

pub fn appearance_is_dark(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

pub(crate) struct UiTheme {
    pub sidebar_bg: Hsla,
    pub content_bg: gpui::Rgba,
    pub card_bg: gpui::Rgba,
    pub input_bg: Hsla,
    pub fg: Hsla,
    pub muted: Hsla,
    pub border: Hsla,
    pub accent: Hsla,
    pub accent_fg: Hsla,
    pub ok: Hsla,
    pub warn: Hsla,
    pub err: Hsla,
}

fn semantic_colors(is_dark: bool) -> (Hsla, Hsla, Hsla) {
    if is_dark {
        (
            rgb(0x2ec27e).into(),
            rgb(0xe5a50a).into(),
            rgb(0xf66151).into(),
        )
    } else {
        (
            rgb(0x18794e).into(),
            rgb(0x9a6700).into(),
            rgb(0xc01c28).into(),
        )
    }
}

#[cfg(target_os = "macos")]
fn rgb_u32(c: (u8, u8, u8)) -> u32 {
    (u32::from(c.0) << 16) | (u32::from(c.1) << 8) | u32::from(c.2)
}

#[cfg(target_os = "macos")]
fn perceived_luma(c: (u8, u8, u8)) -> f32 {
    (0.299 * f32::from(c.0) + 0.587 * f32::from(c.1) + 0.114 * f32::from(c.2)) / 255.0
}

#[cfg(target_os = "macos")]
fn macos_accent_rgb(is_dark: bool) -> Option<(u8, u8, u8)> {
    use std::cell::Cell;
    use std::rc::Rc;

    use block2::RcBlock;
    use objc2_app_kit::{
        NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSColor, NSColorSpace,
    };

    let name = unsafe {
        if is_dark {
            NSAppearanceNameDarkAqua
        } else {
            NSAppearanceNameAqua
        }
    };
    let result = Rc::new(Cell::new(None));
    let read_color = {
        let result = result.clone();
        move || {
            let accent = NSColor::controlAccentColor();
            let srgb = NSColorSpace::sRGBColorSpace();
            if let Some(rgb_color) = accent.colorUsingColorSpace(&srgb) {
                let r = (rgb_color.redComponent().clamp(0.0, 1.0) * 255.0).round() as u8;
                let g = (rgb_color.greenComponent().clamp(0.0, 1.0) * 255.0).round() as u8;
                let b = (rgb_color.blueComponent().clamp(0.0, 1.0) * 255.0).round() as u8;
                result.set(Some((r, g, b)));
            }
        }
    };

    if let Some(appearance) = NSAppearance::appearanceNamed(name) {
        let block = RcBlock::new(move || {
            read_color();
        });
        appearance.performAsCurrentDrawingAppearance(&block);
    } else {
        read_color();
    }

    result.get()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum SystemAppearanceEvent {
    AccentColorChanged,
    TextScaleChanged,
}

#[cfg(target_os = "linux")]
static INITIAL_TEXT_SCALE: std::sync::OnceLock<f32> = std::sync::OnceLock::new();

#[cfg(target_os = "linux")]
static TEXT_SCALE_CACHE: parking_lot::RwLock<Option<f32>> = parking_lot::RwLock::new(None);

#[cfg(target_os = "linux")]
pub fn parse_text_scale_factor(raw: &str) -> Option<f32> {
    let val: f64 = raw.trim().parse().ok()?;
    if !val.is_finite() || val <= 0.0 {
        return None;
    }
    Some((val as f32).clamp(0.5, 3.0))
}

#[cfg(target_os = "linux")]
fn query_system_text_scale_factor() -> Option<f32> {
    let out = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "text-scaling-factor"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let raw = String::from_utf8_lossy(&out.stdout);
    parse_text_scale_factor(&raw)
}

#[cfg(target_os = "linux")]
pub fn initial_text_scale_factor() -> f32 {
    *INITIAL_TEXT_SCALE.get_or_init(|| query_system_text_scale_factor().unwrap_or(1.0))
}

#[cfg(target_os = "linux")]
pub fn current_system_text_scale_factor() -> f32 {
    if let Some(cached) = *TEXT_SCALE_CACHE.read() {
        return cached;
    }
    let scale = initial_text_scale_factor();
    *TEXT_SCALE_CACHE.write() = Some(scale);
    scale
}

#[cfg(target_os = "linux")]
pub fn set_cached_text_scale_factor(scale: f32) {
    if scale.is_finite() && scale > 0.0 {
        *TEXT_SCALE_CACHE.write() = Some(scale.clamp(0.5, 3.0));
    }
}

#[cfg(target_os = "macos")]
pub fn observe_system_colors(tx: async_channel::Sender<SystemAppearanceEvent>) {
    use std::ptr::NonNull;

    use block2::RcBlock;
    use objc2_app_kit::NSSystemColorsDidChangeNotification;
    use objc2_foundation::{NSNotification, NSNotificationCenter, NSOperationQueue};

    let center = NSNotificationCenter::defaultCenter();
    let main_queue = NSOperationQueue::mainQueue();
    let block = RcBlock::new(move |_: NonNull<NSNotification>| {
        let _ = tx.try_send(SystemAppearanceEvent::AccentColorChanged);
    });
    let name = unsafe { NSSystemColorsDidChangeNotification };
    let observer = unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(name),
            None,
            Some(&main_queue),
            &block,
        )
    };
    std::mem::forget(observer);
}

#[cfg(target_os = "linux")]
pub fn observe_system_colors(tx: async_channel::Sender<SystemAppearanceEvent>) {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};

    // Capture the baseline Xft.dpi / text-scaling-factor before any live changes happen.
    let _ = initial_text_scale_factor();

    std::thread::spawn(move || {
        let Ok(mut child) = Command::new("gsettings")
            .args(["monitor", "org.gnome.desktop.interface"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        else {
            return;
        };
        let Some(stdout) = child.stdout.take() else {
            return;
        };
        let reader = BufReader::new(stdout);
        for line in reader.lines() {
            let Ok(line) = line else {
                break;
            };
            if let Some(rest) = line.trim().strip_prefix("text-scaling-factor:")
                && let Some(scale) = parse_text_scale_factor(rest)
            {
                set_cached_text_scale_factor(scale);
                if tx
                    .try_send(SystemAppearanceEvent::TextScaleChanged)
                    .is_err()
                {
                    break;
                }
            }
        }
        let _ = child.kill();
        let _ = child.wait();
    });
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn observe_system_colors(_tx: async_channel::Sender<SystemAppearanceEvent>) {}

pub(crate) fn ui_theme(is_dark: bool) -> UiTheme {
    #[cfg(target_os = "macos")]
    {
        let fg: Hsla = if is_dark {
            rgb(0xf5f5f7).into()
        } else {
            rgb(0x1d1d1f).into()
        };
        let fallback = if is_dark {
            (0x0a, 0x84, 0xff)
        } else {
            (0x00, 0x7a, 0xff)
        };
        let accent_tuple = macos_accent_rgb(is_dark).unwrap_or(fallback);
        let accent: Hsla = rgb(rgb_u32(accent_tuple)).into();
        let accent_fg: Hsla = if perceived_luma(accent_tuple) > 0.68 {
            rgb(0x1e1e22).into()
        } else {
            gpui::white()
        };
        let (sidebar_bg, content_bg, card_bg, input_bg) = if is_dark {
            (
                Hsla::from(rgb(0x262626)).opacity(0.68),
                rgb(0x1e1e1e),
                rgb(0x2c2c2e),
                rgb(0x1c1c1e).into(),
            )
        } else {
            (
                Hsla::from(rgb(0xececef)).opacity(0.68),
                rgb(0xf5f5f7),
                rgb(0xffffff),
                rgb(0xefeff1).into(),
            )
        };
        let (ok, warn, err) = semantic_colors(is_dark);
        return UiTheme {
            sidebar_bg,
            content_bg,
            card_bg,
            input_bg,
            fg,
            muted: fg.opacity(0.58),
            border: fg.opacity(if is_dark { 0.09 } else { 0.08 }),
            accent,
            accent_fg,
            ok,
            warn,
            err,
        };
    }

    #[cfg(not(target_os = "macos"))]
    {
        let fg: Hsla = if is_dark {
            rgb(0xf3f3f5).into()
        } else {
            rgb(0x2e2e32).into()
        };
        let (sidebar_bg, content_bg, card_bg, input_bg) = if is_dark {
            (
                rgb(0x28282c).into(),
                rgb(0x1e1e22),
                rgb(0x2c2c32),
                rgb(0x1e1e22).into(),
            )
        } else {
            (
                rgb(0xf2f2f4).into(),
                rgb(0xfafafb),
                rgb(0xffffff),
                rgb(0xf2f2f4).into(),
            )
        };
        let (ok, warn, err) = semantic_colors(is_dark);
        UiTheme {
            sidebar_bg,
            content_bg,
            card_bg,
            input_bg,
            fg,
            muted: fg.opacity(0.6),
            border: fg.opacity(0.11),
            accent: rgb(0x3584e4).into(),
            accent_fg: gpui::white(),
            ok,
            warn,
            err,
        }
    }
}

/// Returns an opaque sidebar color in macOS fullscreen so `WindowBackgroundAppearance::Blurred`
/// does not blend a translucent sidebar against the black fullscreen Space backdrop.
pub(crate) fn effective_sidebar_bg(mut bg: Hsla, is_fullscreen: bool) -> Hsla {
    if cfg!(target_os = "macos") && is_fullscreen {
        bg.a = 1.0;
    }
    bg
}

#[cfg(test)]
mod tests {
    use super::{effective_sidebar_bg, ui_theme};

    #[test]
    fn semantic_colors_adapt_between_light_and_dark() {
        let light = ui_theme(false);
        let dark = ui_theme(true);
        assert_ne!(light.ok, dark.ok);
        assert_ne!(light.warn, dark.warn);
        assert_ne!(light.err, dark.err);
        assert!(light.warn.l < dark.warn.l);
    }

    #[test]
    fn effective_sidebar_bg_becomes_opaque_in_macos_fullscreen() {
        let light = ui_theme(false);
        let fullscreen_bg = effective_sidebar_bg(light.sidebar_bg, true);
        let windowed_bg = effective_sidebar_bg(light.sidebar_bg, false);
        assert_eq!(windowed_bg.a, light.sidebar_bg.a);
        if cfg!(target_os = "macos") {
            assert_eq!(fullscreen_bg.a, 1.0);
        } else {
            assert_eq!(fullscreen_bg.a, light.sidebar_bg.a);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn text_scale_factor_parsing_validates_and_clamps() {
        use super::parse_text_scale_factor;
        assert_eq!(parse_text_scale_factor("1.0\n"), Some(1.0));
        assert_eq!(parse_text_scale_factor(" 1.25 "), Some(1.25));
        assert_eq!(parse_text_scale_factor("0.1"), Some(0.5));
        assert_eq!(parse_text_scale_factor("8.0"), Some(3.0));
        assert_eq!(parse_text_scale_factor("0.0"), None);
        assert_eq!(parse_text_scale_factor("-1.5"), None);
        assert_eq!(parse_text_scale_factor("NaN"), None);
        assert_eq!(parse_text_scale_factor("abc"), None);
    }
}
