use std::borrow::Cow;

use anyhow::Result;
use gpui::{AssetSource, SharedString};

pub struct VelocittyAssets;

const ICONS: &[(&str, &[u8])] = &[
    ("icons/velocitty.svg", include_bytes!("../data/velocitty.svg")),
    (
        "icons/tab-new.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M4 1.5h8A2.5 2.5 0 0 1 14.5 4v8a2.5 2.5 0 0 1-2.5 2.5H4A2.5 2.5 0 0 1 1.5 12V4A2.5 2.5 0 0 1 4 1.5zm0 1.5a1 1 0 0 0-1 1v8a1 1 0 0 0 1 1h8a1 1 0 0 0 1-1V4a1 1 0 0 0-1-1H4zm3.25 2h1.5v2.25H11v1.5H8.75V11h-1.5V8.75H5v-1.5h2.25V5z"/></svg>"#,
    ),
    (
        "icons/bookmarks.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M5 1.5h6A1.75 1.75 0 0 1 12.75 3.25v11.25L8 10.9 3.25 14.5V3.25A1.75 1.75 0 0 1 5 1.5zM5 3a.25.25 0 0 0-.25.25v8.23L8 9.02l3.25 2.46V3.25A.25.25 0 0 0 11 3H5z"/></svg>"#,
    ),
    (
        "icons/overview.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M4 1.5h8A2.5 2.5 0 0 1 14.5 4v8a2.5 2.5 0 0 1-2.5 2.5H4A2.5 2.5 0 0 1 1.5 12V4A2.5 2.5 0 0 1 4 1.5zm0 1.5a1 1 0 0 0-1 1v8a1 1 0 0 0 1 1h8a1 1 0 0 0 1-1V4a1 1 0 0 0-1-1H4z"/></svg>"#,
    ),
    (
        "icons/menu.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M2.5 3.75h11v1.5h-11v-1.5zm0 3.5h11v1.5h-11v-1.5zm0 3.5h11v1.5h-11v-1.5z"/></svg>"#,
    ),
    (
        "icons/close.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M4.22 3.16L8 6.94l3.78-3.78 1.06 1.06L9.06 8l3.78 3.78-1.06 1.06L8 9.06l-3.78 3.78-1.06-1.06L6.94 8 3.16 4.22l1.06-1.06z"/></svg>"#,
    ),
    (
        "icons/window-minimize.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M3.5 11.25h9v1.25h-9z"/></svg>"#,
    ),
    (
        "icons/window-maximize.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M3.5 3.5h9v9h-9v-9zm1.25 1.25v6.5h6.5v-6.5h-6.5z"/></svg>"#,
    ),
    (
        "icons/window-restore.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M5.5 2.5h8v8H12V3.75H5.5V2.5zm-3 3h8v8h-8v-8zm1.25 1.25v5.5h5.5v-5.5h-5.5z"/></svg>"#,
    ),
    (
        "icons/up.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M8 4.2L2.5 9.7l1.06 1.06L8 6.32l4.44 4.44L13.5 9.7 8 4.2z"/></svg>"#,
    ),
    (
        "icons/down.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M8 11.8L2.5 6.3l1.06-1.06L8 9.68l4.44-4.44L13.5 6.3 8 11.8z"/></svg>"#,
    ),
    (
        "icons/back.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M9.7 2.5L4.2 8l5.5 5.5 1.06-1.06L6.32 8l4.44-4.44L9.7 2.5z"/></svg>"#,
    ),
    (
        "icons/fullscreen-exit.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M6 2v4H2V4.5h2.5V2H6zm4 0h1.5v2.5H14V6h-4V2zM2 10h4v4H4.5v-2.5H2V10zm8 0h4v1.5h-2.5V14H10v-4z"/></svg>"#,
    ),
    (
        "icons/system-style.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M2 3a1 1 0 0 1 1-1h10a1 1 0 0 1 1 1v7a1 1 0 0 1-1 1H9v1.5h2V14H5v-1.5h2V11H3a1 1 0 0 1-1-1V3zm1.5.5v6h9v-6h-9z"/></svg>"#,
    ),
    (
        "icons/light-style.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M8 1.5a.75.75 0 0 1 .75.75v1.5a.75.75 0 0 1-1.5 0v-1.5A.75.75 0 0 1 8 1.5zm0 10a.75.75 0 0 1 .75.75v1.5a.75.75 0 0 1-1.5 0v-1.5A.75.75 0 0 1 8 11.5zM1.5 8a.75.75 0 0 1 .75-.75h1.5a.75.75 0 0 1 0 1.5h-1.5A.75.75 0 0 1 1.5 8zm10 0a.75.75 0 0 1 .75-.75h1.5a.75.75 0 0 1 0 1.5h-1.5A.75.75 0 0 1 11.5 8zM8 4.5a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7z"/></svg>"#,
    ),
    (
        "icons/dark-style.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M6.2 2.1a6 6 0 1 0 7.7 7.7 5.2 5.2 0 0 1-7.7-7.7z"/></svg>"#,
    ),
    (
        "icons/prefs-appearance.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M8 1.5a6.5 6.5 0 1 0 0 13 1.75 1.75 0 0 0 1.65-2.33 1.25 1.25 0 0 1 1.18-1.67H12a2.5 2.5 0 0 0 2.5-2.5A6.5 6.5 0 0 0 8 1.5zm-3.25 6a1 1 0 1 1 0-2 1 1 0 0 1 0 2zm2-2.75a1 1 0 1 1 0-2 1 1 0 0 1 0 2zm3.25 0a1 1 0 1 1 0-2 1 1 0 0 1 0 2zm2 2.75a1 1 0 1 1 0-2 1 1 0 0 1 0 2z"/></svg>"#,
    ),
    (
        "icons/prefs-windows.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M2.5 2A1.5 1.5 0 0 0 1 3.5v9A1.5 1.5 0 0 0 2.5 14h11a1.5 1.5 0 0 0 1.5-1.5v-9A1.5 1.5 0 0 0 13.5 2h-11zm0 1.5h11v2h-11v-2zm0 3.5h11v5.5h-11V7z"/></svg>"#,
    ),
    (
        "icons/prefs-scrolling.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M8 1.5l3 3H5l3-3zm0 13l-3-3h6l-3 3zM3 7.25h7.5v1.5H3v-1.5zm10-1.75a1 1 0 0 1 1 1v3a1 1 0 0 1-2 0v-3a1 1 0 0 1 1-1z"/></svg>"#,
    ),
    (
        "icons/prefs-shell.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M2.5 2A1.5 1.5 0 0 0 1 3.5v9A1.5 1.5 0 0 0 2.5 14h11a1.5 1.5 0 0 0 1.5-1.5v-9A1.5 1.5 0 0 0 13.5 2h-11zm0 1.5h11v9h-11v-9zm1.72 2.22a.75.75 0 0 1 1.06 0l2 2a.75.75 0 0 1 0 1.06l-2 2a.75.75 0 1 1-1.06-1.06L5.69 8.25 4.22 6.78a.75.75 0 0 1 0-1.06zM8.25 10h3.5a.75.75 0 0 1 0 1.5h-3.5a.75.75 0 0 1 0-1.5z"/></svg>"#,
    ),
];

impl AssetSource for VelocittyAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(ICONS
            .iter()
            .find(|(p, _)| *p == path)
            .map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(ICONS
            .iter()
            .filter(|(p, _)| p.starts_with(path))
            .map(|(p, _)| SharedString::from(*p))
            .collect())
    }
}
