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
    (
        "icons/prefs-ai.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M6.5 1.5a.6.6 0 0 1 .56.39l1.02 2.73 2.73 1.02a.6.6 0 0 1 0 1.12l-2.73 1.02-1.02 2.73a.6.6 0 0 1-1.12 0L4.92 7.78 2.19 6.76a.6.6 0 0 1 0-1.12l2.73-1.02 1.02-2.73A.6.6 0 0 1 6.5 1.5zm5.75 7.5a.5.5 0 0 1 .47.33l.52 1.43 1.43.52a.5.5 0 0 1 0 .94l-1.43.52-.52 1.43a.5.5 0 0 1-.94 0l-.52-1.43-1.43-.52a.5.5 0 0 1 0-.94l1.43-.52.52-1.43a.5.5 0 0 1 .47-.33z"/></svg>"#,
    ),
    (
        "icons/prefs-about.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M8 1.5a6.5 6.5 0 1 0 0 13 6.5 6.5 0 0 0 0-13zm0 1.5a5 5 0 1 1 0 10 5 5 0 0 1 0-10zm0 1.4a.85.85 0 1 0 0 1.7.85.85 0 0 0 0-1.7zM7.25 7.25h1.5v4.25h-1.5v-4.25z"/></svg>"#,
    ),
    (
        "icons/refresh.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M13.5 2.5a.75.75 0 0 0-1.5 0v1.69A5.75 5.75 0 1 0 13.56 9.5a.75.75 0 0 0-1.46-.36A4.25 4.25 0 1 1 10.95 5H9.25a.75.75 0 0 0 0 1.5h3.5a.75.75 0 0 0 .75-.75v-3.25z"/></svg>"#,
    ),
    (
        "icons/pin.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M9.82 1.72a.75.75 0 0 1 1.06 0l3.4 3.4a.75.75 0 0 1-.44 1.27l-2.08.28-2.37 2.37.24 2.26a.75.75 0 0 1-1.28.6L6.03 9.58 2.78 12.83a.75.75 0 0 1-1.06-1.06l3.25-3.25-2.32-2.32a.75.75 0 0 1 .6-1.28l2.26.24 2.37-2.37.28-2.08a.75.75 0 0 1 1.66.01z"/></svg>"#,
    ),
    (
        "icons/fork.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M5 3.25a1.25 1.25 0 1 1-2.5 0 1.25 1.25 0 0 1 2.5 0zm0 9.5a1.25 1.25 0 1 1-2.5 0 1.25 1.25 0 0 1 2.5 0zm8.5-9.5a1.25 1.25 0 1 1-2.5 0 1.25 1.25 0 0 1 2.5 0zM4.5 5.45v4.1a2.75 2.75 0 1 1-1.5 0v-4.1a2.75 2.75 0 1 1 1.5 0zm7.75.2a2.75 2.75 0 0 1-2.41-1.43L9.35 5.3a2.75 2.75 0 0 1-2.53 1.65H4.5V5.45h2.32c.5 0 .95-.3 1.15-.76l.53-1.15a2.75 2.75 0 1 1 3.75 2.11z"/></svg>"#,
    ),
    (
        "icons/play.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M4.5 3.1a.75.75 0 0 1 1.14-.64l7.5 4.4a.75.75 0 0 1 0 1.28l-7.5 4.4A.75.75 0 0 1 4.5 11.9V3.1z"/></svg>"#,
    ),
    (
        "icons/sidebar.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M2.5 2A1.5 1.5 0 0 0 1 3.5v9A1.5 1.5 0 0 0 2.5 14h11a1.5 1.5 0 0 0 1.5-1.5v-9A1.5 1.5 0 0 0 13.5 2h-11zm0 1.5h3v9h-3v-9zm4.5 0h6.5v9H7v-9z"/></svg>"#,
    ),
    (
        "icons/check.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M13.28 4.22a.75.75 0 0 1 0 1.06l-6.5 6.5a.75.75 0 0 1-1.06 0l-3-3a.75.75 0 1 1 1.06-1.06L6.25 10.19l5.97-5.97a.75.75 0 0 1 1.06 0z"/></svg>"#,
    ),
    (
        "icons/chevron-right.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M6.22 3.22a.75.75 0 0 1 1.06 0l4.25 4.25a.75.75 0 0 1 0 1.06l-4.25 4.25a.75.75 0 1 1-1.06-1.06L9.94 8 6.22 4.28a.75.75 0 0 1 0-1.06z"/></svg>"#,
    ),
    (
        "icons/zoom-in.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M6.75 2a4.75 4.75 0 1 0 2.9 8.51l3.42 3.42a.75.75 0 1 0 1.06-1.06l-3.42-3.42A4.75 4.75 0 0 0 6.75 2zm-3.25 4.75a3.25 3.25 0 1 1 6.5 0 3.25 3.25 0 0 1-6.5 0zm3.25-2a.65.65 0 0 1 .65.65v.7h.7a.65.65 0 1 1 0 1.3h-.7v.7a.65.65 0 1 1-1.3 0v-.7h-.7a.65.65 0 1 1 0-1.3h.7v-.7a.65.65 0 0 1 .65-.65z"/></svg>"#,
    ),
    (
        "icons/zoom-out.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M6.75 2a4.75 4.75 0 1 0 2.9 8.51l3.42 3.42a.75.75 0 1 0 1.06-1.06l-3.42-3.42A4.75 4.75 0 0 0 6.75 2zm-3.25 4.75a3.25 3.25 0 1 1 6.5 0 3.25 3.25 0 0 1-6.5 0zm1.25-.65h4a.65.65 0 1 1 0 1.3h-4a.65.65 0 1 1 0-1.3z"/></svg>"#,
    ),
    (
        "icons/zoom-reset.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M6.75 2a4.75 4.75 0 1 0 2.9 8.51l3.42 3.42a.75.75 0 1 0 1.06-1.06l-3.42-3.42A4.75 4.75 0 0 0 6.75 2zm-3.25 4.75a3.25 3.25 0 1 1 6.5 0 3.25 3.25 0 0 1-6.5 0zm2.4-.75h1.7v1.5H5.9V6z"/></svg>"#,
    ),
    (
        "icons/new-window.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M2.5 2A1.5 1.5 0 0 0 1 3.5v9A1.5 1.5 0 0 0 2.5 14h6.25a.75.75 0 0 0 0-1.5H2.5V5.5h11v2.25a.75.75 0 0 0 1.5 0V3.5A1.5 1.5 0 0 0 13.5 2h-11zM12 9.5a.75.75 0 0 1 .75.75v1.5h1.5a.75.75 0 0 1 0 1.5h-1.5v1.5a.75.75 0 0 1-1.5 0v-1.5h-1.5a.75.75 0 0 1 0-1.5h1.5v-1.5A.75.75 0 0 1 12 9.5z"/></svg>"#,
    ),
    (
        "icons/settings.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M9.1 1.3a.75.75 0 0 0-.7-.5h-.8a.75.75 0 0 0-.7.5l-.32 1.12a5.3 5.3 0 0 0-1.24.51L4.38 2.38a.75.75 0 0 0-.88.14l-.56.56a.75.75 0 0 0-.14.88l.55.96c-.21.39-.39.8-.51 1.24L1.72 6.48a.75.75 0 0 0-.5.7v.8c0 .33.22.62.53.71l1.1.32c.12.44.3.85.51 1.24l-.55.96a.75.75 0 0 0 .14.88l.56.56c.24.24.6.29.88.14l.96-.55c.39.21.8.39 1.24.51l.32 1.12c.09.3.37.51.7.51h.8c.33 0 .61-.21.7-.51l.32-1.12c.44-.12.85-.3 1.24-.51l.96.55c.28.15.64.1.88-.14l.56-.56c.24-.24.29-.6.14-.88l-.55-.96c.21-.39.39-.8.51-1.24l1.1-.32a.75.75 0 0 0 .53-.71v-.8a.75.75 0 0 0-.5-.7l-1.12-.32a5.3 5.3 0 0 0-.51-1.24l.55-.96a.75.75 0 0 0-.14-.88l-.56-.56a.75.75 0 0 0-.88-.14l-.96.55a5.3 5.3 0 0 0-1.24-.51L9.1 1.3zM8 10.25a2.25 2.25 0 1 1 0-4.5 2.25 2.25 0 0 1 0 4.5z"/></svg>"#,
    ),
    (
        "icons/shortcuts.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M2 3.5A1.5 1.5 0 0 0 .5 5v6A1.5 1.5 0 0 0 2 12.5h12a1.5 1.5 0 0 0 1.5-1.5V5A1.5 1.5 0 0 0 14 3.5H2zm1 2.25h1.5v1.5H3v-1.5zm2.5 0H7v1.5H5.5v-1.5zm2.5 0h1.5v1.5H8v-1.5zm2.5 0H12v1.5h-1.5v-1.5zm-7.5 2.5h2.5v1.5H3v-1.5zm3.5 0h4v1.5h-4v-1.5zm5 0H13v1.5h-1.5v-1.5z"/></svg>"#,
    ),
    (
        "icons/info.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M8 1.5a6.5 6.5 0 1 0 0 13 6.5 6.5 0 0 0 0-13zM0 8a8 8 0 1 1 16 0A8 8 0 0 1 0 8zm8.75-1.25v4.5a.75.75 0 0 1-1.5 0v-4.5a.75.75 0 0 1 1.5 0zM8 4.25a.9.9 0 1 1 0 1.8.9.9 0 0 1 0-1.8z"/></svg>"#,
    ),
    (
        "icons/open-link.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M9.5 2a.75.75 0 0 0 0 1.5h1.94L6.72 8.22a.75.75 0 1 0 1.06 1.06l4.72-4.72V6.5a.75.75 0 0 0 1.5 0V2.75A.75.75 0 0 0 13.25 2H9.5zM3.5 4A1.5 1.5 0 0 0 2 5.5v7A1.5 1.5 0 0 0 3.5 14h7a1.5 1.5 0 0 0 1.5-1.5V9.25a.75.75 0 0 0-1.5 0v3.25h-7v-7h3.25a.75.75 0 0 0 0-1.5H3.5z"/></svg>"#,
    ),
    (
        "icons/copy.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M5.5 2A1.5 1.5 0 0 0 4 3.5v7A1.5 1.5 0 0 0 5.5 12h6a1.5 1.5 0 0 0 1.5-1.5v-7A1.5 1.5 0 0 0 11.5 2h-6zM5.5 3.5h6v7h-6v-7zM2 5.75a.75.75 0 0 1 .75.75v6.25h5.75a.75.75 0 0 1 0 1.5H2.5A1.25 1.25 0 0 1 1.25 13V6.5A.75.75 0 0 1 2 5.75z"/></svg>"#,
    ),
    (
        "icons/copy-output.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M2.5 3.25h11v1.5h-11v-1.5zm0 3.5h8v1.5h-8v-1.5zm0 3.5h11v1.5h-11v-1.5zm0 3.5h6.5v1.5h-6.5v-1.5z"/></svg>"#,
    ),
    (
        "icons/paste.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M6.25 1.5a1.25 1.25 0 0 0-1.18.84H3.5A1.5 1.5 0 0 0 2 3.84v9.66A1.5 1.5 0 0 0 3.5 15h9a1.5 1.5 0 0 0 1.5-1.5V3.84a1.5 1.5 0 0 0-1.5-1.5h-1.57a1.25 1.25 0 0 0-1.18-.84h-3.5zm0 1.4h3.5v.85h-3.5V2.9zm-2.75.94h1.32a1.25 1.25 0 0 0 1.18.85h4a1.25 1.25 0 0 0 1.18-.85h1.32v9.66h-9V3.84z"/></svg>"#,
    ),
    (
        "icons/select-all.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M2 2.75A.75.75 0 0 1 2.75 2h2a.75.75 0 0 1 0 1.5h-1.25v1.25a.75.75 0 0 1-1.5 0v-2zm9.25-.75a.75.75 0 0 0 0 1.5h1.25v1.25a.75.75 0 0 0 1.5 0v-2A.75.75 0 0 0 13.25 2h-2zM2.75 10.5a.75.75 0 0 1 .75.75v1.25h1.25a.75.75 0 0 1 0 1.5h-2a.75.75 0 0 1-.75-.75v-2a.75.75 0 0 1 .75-.75zm11.25.75a.75.75 0 0 0-1.5 0v1.25h-1.25a.75.75 0 0 0 0 1.5h2a.75.75 0 0 0 .75-.75v-2zM5 5.5A.5.5 0 0 1 5.5 5h5a.5.5 0 0 1 .5.5v5a.5.5 0 0 1-.5.5h-5a.5.5 0 0 1-.5-.5v-5z"/></svg>"#,
    ),
    (
        "icons/find.svg",
        br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="currentColor" d="M6.75 2a4.75 4.75 0 1 0 2.9 8.51l3.42 3.42a.75.75 0 1 0 1.06-1.06l-3.42-3.42A4.75 4.75 0 0 0 6.75 2zm-3.25 4.75a3.25 3.25 0 1 1 6.5 0 3.25 3.25 0 0 1-6.5 0z"/></svg>"#,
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
