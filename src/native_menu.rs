use std::borrow::Cow;
#[cfg(target_os = "macos")]
use std::cell::Cell;
#[cfg(target_os = "macos")]
use std::sync::OnceLock;

#[cfg(target_os = "macos")]
use gpui::{Context, Pixels, Point, Window};
#[cfg(not(target_os = "macos"))]
use gpui::{Context, Window};
#[cfg(target_os = "macos")]
use objc2::rc::Retained;
#[cfg(target_os = "macos")]
use objc2::runtime::{AnyClass, AnyObject, ClassBuilder, Sel};
#[cfg(target_os = "macos")]
use objc2::{MainThreadMarker, class, msg_send, sel};
#[cfg(target_os = "macos")]
use objc2_app_kit::{
    NSControlStateValueOff, NSControlStateValueOn, NSEventModifierFlags, NSImage, NSMenu,
    NSMenuItem, NSView,
};
#[cfg(target_os = "macos")]
use objc2_foundation::{NSPoint, NSString};
#[cfg(target_os = "macos")]
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub type MenuCallback<T> = Box<dyn FnOnce(&mut T, &mut Window, &mut Context<T>)>;

pub enum MenuSpecItem<T: 'static> {
    Action {
        label: Cow<'static, str>,
        sf_symbol: Option<&'static str>,
        mac_key: &'static str,
        mac_cmd: bool,
        #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
        mac_shift: bool,
        checked: Option<bool>,
        enabled: bool,
        callback: MenuCallback<T>,
    },
    #[cfg_attr(not(test), allow(dead_code))]
    Submenu {
        label: Cow<'static, str>,
        sf_symbol: Option<&'static str>,
        items: Vec<MenuSpecItem<T>>,
    },
    Divider,
}

impl<T: 'static> MenuSpecItem<T> {
    #[allow(clippy::too_many_arguments)]
    pub fn action(
        label: impl Into<Cow<'static, str>>,
        sf_symbol: Option<&'static str>,
        mac_key: &'static str,
        mac_cmd: bool,
        #[cfg_attr(not(target_os = "macos"), allow(dead_code))] mac_shift: bool,
        enabled: bool,
        callback: impl FnOnce(&mut T, &mut Window, &mut Context<T>) + 'static,
    ) -> Self {
        Self::Action {
            label: label.into(),
            sf_symbol,
            mac_key,
            mac_cmd,
            mac_shift,
            checked: None,
            enabled,
            callback: Box::new(callback),
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn radio(
        label: impl Into<Cow<'static, str>>,
        selected: bool,
        callback: impl FnOnce(&mut T, &mut Window, &mut Context<T>) + 'static,
    ) -> Self {
        Self::Action {
            label: label.into(),
            sf_symbol: None,
            mac_key: "",
            mac_cmd: false,
            mac_shift: false,
            checked: Some(selected),
            enabled: true,
            callback: Box::new(callback),
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn submenu(
        label: impl Into<Cow<'static, str>>,
        sf_symbol: Option<&'static str>,
        items: Vec<MenuSpecItem<T>>,
    ) -> Self {
        Self::Submenu {
            label: label.into(),
            sf_symbol,
            items,
        }
    }
}

#[cfg(target_os = "macos")]
thread_local! {
    static CLICKED_TAG: Cell<Option<isize>> = const { Cell::new(None) };
}

#[cfg(target_os = "macos")]
static TARGET_CLASS: OnceLock<&'static AnyClass> = OnceLock::new();

#[cfg(target_os = "macos")]
fn target_class() -> &'static AnyClass {
    TARGET_CLASS.get_or_init(|| {
        let mut builder = ClassBuilder::new(c"VelocittyNativeMenuTarget", class!(NSObject))
            .expect("VelocittyNativeMenuTarget class already registered");
        unsafe {
            builder.add_method(
                sel!(menuItemClicked:),
                on_menu_item_clicked as extern "C" fn(_, Sel, *mut AnyObject),
            );
        }
        builder.register()
    })
}

#[cfg(target_os = "macos")]
extern "C" fn on_menu_item_clicked(_this: &AnyObject, _cmd: Sel, sender: *mut AnyObject) {
    if sender.is_null() {
        return;
    }
    let tag: isize = unsafe { msg_send![sender, tag] };
    CLICKED_TAG.with(|c| c.set(Some(tag)));
}

#[cfg(target_os = "macos")]
fn set_menu_item_symbol(ns_item: &NSMenuItem, sf_symbol: Option<&str>) {
    let Some(sym) = sf_symbol else {
        return;
    };
    let Some(img) =
        NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(sym), None)
    else {
        return;
    };
    ns_item.setImage(Some(&img));
    unsafe {
        let responds: bool =
            msg_send![ns_item, respondsToSelector: sel!(setPreferredImageVisibility:)];
        if responds {
            // NSMenuItemImageVisibilityVisible = 1 (required on macOS 26+/Tahoe).
            let _: () = msg_send![ns_item, setPreferredImageVisibility: 1isize];
        }
    }
}

#[cfg(target_os = "macos")]
fn populate_menu<T: 'static>(
    menu: &NSMenu,
    items: Vec<MenuSpecItem<T>>,
    target: &AnyObject,
    callbacks: &mut Vec<Option<MenuCallback<T>>>,
    mtm: MainThreadMarker,
) {
    menu.setAutoenablesItems(false);

    for item_spec in items {
        match item_spec {
            MenuSpecItem::Divider => {
                menu.addItem(&NSMenuItem::separatorItem(mtm));
            }
            MenuSpecItem::Submenu {
                label,
                sf_symbol,
                items: sub_items,
            } => {
                let ns_item = unsafe {
                    NSMenuItem::initWithTitle_action_keyEquivalent(
                        mtm.alloc(),
                        &NSString::from_str(&label),
                        None,
                        &NSString::from_str(""),
                    )
                };
                set_menu_item_symbol(&ns_item, sf_symbol);
                let submenu = NSMenu::new(mtm);
                populate_menu(&submenu, sub_items, target, callbacks, mtm);
                ns_item.setSubmenu(Some(&submenu));
                menu.addItem(&ns_item);
            }
            MenuSpecItem::Action {
                label,
                sf_symbol,
                mac_key,
                mac_cmd,
                mac_shift,
                checked,
                enabled,
                callback,
            } => {
                let tag = callbacks.len() as isize;
                callbacks.push(Some(callback));

                let ns_item = unsafe {
                    NSMenuItem::initWithTitle_action_keyEquivalent(
                        mtm.alloc(),
                        &NSString::from_str(&label),
                        Some(sel!(menuItemClicked:)),
                        &NSString::from_str(mac_key),
                    )
                };
                if !mac_key.is_empty() {
                    let mut flags = NSEventModifierFlags::empty();
                    if mac_cmd {
                        flags |= NSEventModifierFlags::Command;
                    }
                    if mac_shift {
                        flags |= NSEventModifierFlags::Shift;
                    }
                    ns_item.setKeyEquivalentModifierMask(flags);
                }
                unsafe { ns_item.setTarget(Some(target)) };
                ns_item.setTag(tag);
                ns_item.setEnabled(enabled);
                if let Some(is_checked) = checked {
                    ns_item.setState(if is_checked {
                        NSControlStateValueOn
                    } else {
                        NSControlStateValueOff
                    });
                } else {
                    set_menu_item_symbol(&ns_item, sf_symbol);
                }
                menu.addItem(&ns_item);
            }
        }
    }
}

/// Presents a native AppKit `NSMenu` anchored inside `window` at `position`.
#[cfg(target_os = "macos")]
pub fn show_native_menu<T: 'static>(
    position: Point<Pixels>,
    align_right: bool,
    items: Vec<MenuSpecItem<T>>,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return;
    };
    // SAFETY: GPUI's AppKitWindowHandle.ns_view points to a valid NSView on the main thread.
    let Some(ns_view_retained) =
        (unsafe { Retained::retain(appkit.ns_view.as_ptr().cast::<NSView>()) })
    else {
        return;
    };
    let ns_view: &NSView = &ns_view_retained;
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };

    let target: Retained<AnyObject> = unsafe { msg_send![target_class(), new] };
    let menu = NSMenu::new(mtm);
    let mut callbacks: Vec<Option<MenuCallback<T>>> = Vec::with_capacity(items.len());
    populate_menu(&menu, items, &target, &mut callbacks, mtm);

    let bounds = ns_view.bounds();
    let mut x = f64::from(f32::from(position.x));
    if align_right {
        let menu_w = menu.size().width;
        x = (x - menu_w).max(8.0);
    }
    let raw_y = f64::from(f32::from(position.y));
    let y = if ns_view.isFlipped() {
        raw_y
    } else {
        bounds.size.height - raw_y
    };
    let ns_point = NSPoint::new(x, y);

    let entity = cx.entity();
    window
        .spawn(cx, async move |async_win| {
            CLICKED_TAG.with(|c| c.set(None));
            let _ = menu.popUpMenuPositioningItem_atLocation_inView(
                None,
                ns_point,
                Some(&ns_view_retained),
            );
            let clicked = CLICKED_TAG.with(|c| c.take());
            drop(target);

            if let Some(idx) = clicked.and_then(|t| usize::try_from(t).ok())
                && let Some(slot) = callbacks.get_mut(idx)
                && let Some(cb) = slot.take()
            {
                let _ = async_win.update(|window, cx| {
                    entity.update(cx, |this, cx| {
                        cb(this, window, cx);
                        cx.notify();
                    });
                });
            }
        })
        .detach();
}

#[cfg(not(target_os = "macos"))]
mod desktop_menu {
    use std::borrow::Cow;
    use std::cell::RefCell;
    use std::sync::Arc;

    use gpui::popup::{PopupAnchor, PopupConstraintAdjustment, PopupGravity, PopupOptions};
    use gpui::{
        AnyElement, AnyWindowHandle, App, Bounds, Context, Entity, FocusHandle, Focusable, Hsla,
        KeyDownEvent, MouseButton, Pixels, Point, Render, SharedString, Size, Window,
        WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, anchored, div,
        prelude::*, px, rems, size, svg,
    };
    use parking_lot::Mutex;

    use crate::app_state::{apply_window_text_scale, base_window_options, sp, ui_scale};
    use crate::palette::PaletteScheme;

    use super::{MenuCallback, MenuSpecItem};

    const ROW_HEIGHT: f32 = 28.0;
    const DIVIDER_HEIGHT: f32 = 9.0;
    const PANEL_PAD_Y: f32 = 5.0;

    #[derive(Clone, Copy)]
    pub struct MenuTheme {
        pub bg: Hsla,
        pub fg: Hsla,
        pub border: Hsla,
        pub hover_bg: Hsla,
    }

    impl MenuTheme {
        pub fn from_scheme(scheme: &PaletteScheme) -> Self {
            Self {
                bg: scheme.titlebar.to_hsla(),
                fg: scheme.titlebar_text.to_hsla(),
                border: scheme.titlebar_text.to_rgba(0.18),
                hover_bg: scheme.titlebar_text.to_rgba(0.11),
            }
        }
    }

    pub enum MenuEntry<T: 'static> {
        Action {
            label: Cow<'static, str>,
            icon: Option<&'static str>,
            shortcut: Option<&'static str>,
            checked: Option<bool>,
            enabled: bool,
            callback: Arc<Mutex<Option<MenuCallback<T>>>>,
        },
        Submenu {
            label: Cow<'static, str>,
            icon: Option<&'static str>,
            items: Vec<MenuEntry<T>>,
        },
        Divider,
    }

    impl<T: 'static> Clone for MenuEntry<T> {
        fn clone(&self) -> Self {
            match self {
                Self::Action {
                    label,
                    icon,
                    shortcut,
                    checked,
                    enabled,
                    callback,
                } => Self::Action {
                    label: label.clone(),
                    icon: *icon,
                    shortcut: *shortcut,
                    checked: *checked,
                    enabled: *enabled,
                    callback: callback.clone(),
                },
                Self::Submenu { label, icon, items } => Self::Submenu {
                    label: label.clone(),
                    icon: *icon,
                    items: items.clone(),
                },
                Self::Divider => Self::Divider,
            }
        }
    }

    fn map_sf_symbol(sym: Option<&str>) -> Option<&'static str> {
        match sym? {
            "circle.lefthalf.filled" => Some("icons/prefs-appearance.svg"),
            "plus.magnifyingglass" => Some("icons/zoom-in.svg"),
            "minus.magnifyingglass" => Some("icons/zoom-out.svg"),
            "1.magnifyingglass" => Some("icons/zoom-reset.svg"),
            "plus.square.on.square" => Some("icons/tab-new.svg"),
            "macwindow.badge.plus" => Some("icons/new-window.svg"),
            "gearshape" => Some("icons/settings.svg"),
            "sparkles" => Some("icons/prefs-ai.svg"),
            "keyboard" => Some("icons/shortcuts.svg"),
            "info.circle" => Some("icons/info.svg"),
            "arrow.up.right.square" => Some("icons/open-link.svg"),
            "doc.on.doc" => Some("icons/copy.svg"),
            "text.quote" => Some("icons/copy-output.svg"),
            "doc.on.clipboard" => Some("icons/paste.svg"),
            "checkmark.square" => Some("icons/select-all.svg"),
            "magnifyingglass" => Some("icons/find.svg"),
            _ => None,
        }
    }

    fn format_desktop_shortcut(mac_key: &str, mac_cmd: bool) -> Option<&'static str> {
        if !mac_cmd || mac_key.is_empty() {
            return None;
        }
        match mac_key {
            "+" => Some("Ctrl++"),
            "-" => Some("Ctrl+-"),
            "0" => Some("Ctrl+0"),
            "," => Some("Ctrl+,"),
            "/" => Some("Ctrl+Shift+?"),
            "t" => Some("Ctrl+Shift+T"),
            "n" => Some("Ctrl+Shift+N"),
            "c" => Some("Ctrl+Shift+C"),
            "v" => Some("Ctrl+Shift+V"),
            "a" => Some("Ctrl+Shift+A"),
            "f" => Some("Ctrl+Shift+F"),
            "s" => Some("Ctrl+Shift+S"),
            "b" => Some("Ctrl+Shift+B"),
            _ => None,
        }
    }

    fn convert_items<T: 'static>(items: Vec<MenuSpecItem<T>>) -> Vec<MenuEntry<T>> {
        items
            .into_iter()
            .map(|item| match item {
                MenuSpecItem::Divider => MenuEntry::Divider,
                MenuSpecItem::Submenu {
                    label,
                    sf_symbol,
                    items,
                } => MenuEntry::Submenu {
                    label,
                    icon: map_sf_symbol(sf_symbol),
                    items: convert_items(items),
                },
                MenuSpecItem::Action {
                    label,
                    sf_symbol,
                    mac_key,
                    mac_cmd,
                    mac_shift: _,
                    checked,
                    enabled,
                    callback,
                } => MenuEntry::Action {
                    label,
                    icon: map_sf_symbol(sf_symbol),
                    shortcut: format_desktop_shortcut(mac_key, mac_cmd),
                    checked,
                    enabled,
                    callback: Arc::new(Mutex::new(Some(callback))),
                },
            })
            .collect()
    }

    fn measure_menu_size<T: 'static>(entries: &[MenuEntry<T>], scale: f32) -> (f32, Size<Pixels>) {
        let has_leading = entries.iter().any(|e| match e {
            MenuEntry::Action { icon, checked, .. } => icon.is_some() || checked.is_some(),
            MenuEntry::Submenu { icon, .. } => icon.is_some(),
            MenuEntry::Divider => false,
        });
        let has_trailing = entries.iter().any(|e| match e {
            MenuEntry::Action { shortcut, .. } => shortcut.is_some(),
            MenuEntry::Submenu { .. } => true,
            MenuEntry::Divider => false,
        });

        let mut max_w: f32 = 190.0;
        let mut total_h: f32 = PANEL_PAD_Y * 2.0 + 2.0;

        for entry in entries {
            match entry {
                MenuEntry::Divider => total_h += DIVIDER_HEIGHT,
                MenuEntry::Action {
                    label, shortcut, ..
                } => {
                    total_h += ROW_HEIGHT;
                    let label_w = label.chars().count() as f32 * 7.6;
                    let shortcut_w = shortcut
                        .map(|s| s.chars().count() as f32 * 6.8 + 18.0)
                        .unwrap_or(if has_trailing { 18.0 } else { 0.0 });
                    let leading_w = if has_leading { 24.0 } else { 0.0 };
                    max_w = max_w.max(24.0 + leading_w + label_w + shortcut_w);
                }
                MenuEntry::Submenu { label, .. } => {
                    total_h += ROW_HEIGHT;
                    let label_w = label.chars().count() as f32 * 7.6;
                    let leading_w = if has_leading { 24.0 } else { 0.0 };
                    max_w = max_w.max(24.0 + leading_w + label_w + 26.0);
                }
            }
        }

        let width_design = max_w.clamp(196.0, 310.0);
        (
            width_design,
            size(px(width_design * scale), px(total_h * scale)),
        )
    }

    fn row_y_offset<T: 'static>(entries: &[MenuEntry<T>], target_idx: usize) -> f32 {
        let mut y = PANEL_PAD_Y;
        for entry in entries.iter().take(target_idx) {
            y += match entry {
                MenuEntry::Divider => DIVIDER_HEIGHT,
                _ => ROW_HEIGHT,
            };
        }
        y
    }

    struct ActivePopup {
        tag: &'static str,
        root: AnyWindowHandle,
        submenu: Option<AnyWindowHandle>,
    }

    thread_local! {
        static ACTIVE_POPUP: RefCell<Option<ActivePopup>> = const { RefCell::new(None) };
    }

    pub fn is_active_native_menu(tag: &str) -> bool {
        ACTIVE_POPUP.with(|slot| slot.borrow().as_ref().is_some_and(|p| p.tag == tag))
    }

    pub fn dismiss_active_native_menu(cx: &mut App) {
        let active = ACTIVE_POPUP.with(|slot| slot.borrow_mut().take());
        let Some(active) = active else {
            return;
        };
        if let Some(sub) = active.submenu {
            let _ = sub.update(cx, |_, win, _| win.remove_window());
        }
        let _ = active.root.update(cx, |_, win, _| win.remove_window());
    }

    fn register_active_root(tag: &'static str, root: AnyWindowHandle) {
        ACTIVE_POPUP.with(|slot| {
            *slot.borrow_mut() = Some(ActivePopup {
                tag,
                root,
                submenu: None,
            });
        });
    }

    fn set_active_submenu(root: AnyWindowHandle, submenu: Option<AnyWindowHandle>) {
        ACTIVE_POPUP.with(|slot| {
            if let Some(active) = slot.borrow_mut().as_mut()
                && active.root == root
            {
                active.submenu = submenu;
            }
        });
    }

    fn clear_active_if_root(root: AnyWindowHandle) {
        ACTIVE_POPUP.with(|slot| {
            if slot.borrow().as_ref().is_some_and(|p| p.root == root) {
                *slot.borrow_mut() = None;
            }
        });
    }

    pub struct FallbackMenuState<T: 'static> {
        pub entries: Vec<MenuEntry<T>>,
        pub position: Point<Pixels>,
        pub align_right: bool,
        pub theme: MenuTheme,
        pub width_design: f32,
        pub open_submenu: Option<usize>,
    }

    struct PopupMenuWindow<T: 'static> {
        focus_handle: FocusHandle,
        parent_window: AnyWindowHandle,
        parent_entity: Entity<T>,
        entries: Vec<MenuEntry<T>>,
        theme: MenuTheme,
        width_design: f32,
        is_root: bool,
        root_handle: Option<AnyWindowHandle>,
        open_submenu_idx: Option<usize>,
        submenu_handle: Option<AnyWindowHandle>,
    }

    impl<T: 'static> Focusable for PopupMenuWindow<T> {
        fn focus_handle(&self, _cx: &App) -> FocusHandle {
            self.focus_handle.clone()
        }
    }

    impl<T: 'static> PopupMenuWindow<T> {
        fn close_submenu(&mut self, cx: &mut App) {
            if let Some(sub) = self.submenu_handle.take() {
                if let Some(root) = self.root_handle {
                    set_active_submenu(root, None);
                }
                let _ = sub.update(cx, |_, win, _| win.remove_window());
            }
            self.open_submenu_idx = None;
        }

        fn close_menu_tree(&mut self, window: &mut Window, cx: &mut App) {
            if self.is_root {
                self.close_submenu(cx);
                clear_active_if_root(window.window_handle());
                window.remove_window();
            } else {
                dismiss_active_native_menu(cx);
            }
            let _ = self
                .parent_window
                .update(cx, |_, parent_win, _| parent_win.activate_window());
        }

        fn open_submenu_at(
            &mut self,
            idx: usize,
            sub_entries: Vec<MenuEntry<T>>,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) {
            if self.open_submenu_idx == Some(idx) && self.submenu_handle.is_some() {
                return;
            }
            self.close_submenu(cx);
            self.open_submenu_idx = Some(idx);

            let scale = ui_scale(window);
            let row_y = row_y_offset(&self.entries, idx) * scale;
            let (sub_width_design, sub_size) = measure_menu_size(&sub_entries, scale);
            let anchor_rect = Bounds::new(
                gpui::point(px(0.0), px(row_y)),
                size(px(self.width_design * scale), px(ROW_HEIGHT * scale)),
            );

            let popup_opts = PopupOptions {
                parent: window.window_handle(),
                anchor_rect,
                anchor: PopupAnchor::TopRight,
                gravity: PopupGravity::BottomRight,
                constraint_adjustment: PopupConstraintAdjustment::FLIP_X
                    | PopupConstraintAdjustment::FLIP_Y
                    | PopupConstraintAdjustment::SLIDE_X
                    | PopupConstraintAdjustment::SLIDE_Y,
                offset: gpui::point(px(-2.0 * scale), px(-PANEL_PAD_Y * scale)),
                grab: false,
            };

            let parent_window = self.parent_window;
            let parent_entity = self.parent_entity.clone();
            let theme = self.theme;
            let root_handle = self.root_handle.or(Some(window.window_handle()));
            let self_entity = cx.entity();

            let task = cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                        Point::default(),
                        sub_size,
                    ))),
                    kind: WindowKind::AnchoredPopup(popup_opts),
                    window_background: WindowBackgroundAppearance::Transparent,
                    focus: false,
                    show: true,
                    is_movable: false,
                    is_resizable: false,
                    ..base_window_options()
                },
                move |sub_win, cx| {
                    apply_window_text_scale(sub_win, cx);
                    cx.new(|cx| Self {
                        focus_handle: cx.focus_handle(),
                        parent_window,
                        parent_entity,
                        entries: sub_entries,
                        theme,
                        width_design: sub_width_design,
                        is_root: false,
                        root_handle,
                        open_submenu_idx: None,
                        submenu_handle: None,
                    })
                },
            );

            cx.spawn(async move |_, async_cx| {
                if let Ok(handle) = task.await {
                    let any_handle: AnyWindowHandle = handle.into();
                    let _ = async_cx.update(|cx| {
                        let keep = self_entity.update(cx, |this, _| {
                            if this.open_submenu_idx == Some(idx) {
                                this.submenu_handle = Some(any_handle);
                                if let Some(root) = this.root_handle {
                                    set_active_submenu(root, Some(any_handle));
                                }
                                true
                            } else {
                                false
                            }
                        });
                        if !keep {
                            let _ = any_handle.update(cx, |_, win, _| win.remove_window());
                        }
                    });
                }
            })
            .detach();
        }
    }

    impl<T: 'static> Render for PopupMenuWindow<T> {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let entries = self.entries.clone();
            let theme = self.theme;
            let parent_window = self.parent_window;
            let parent_entity = self.parent_entity.clone();
            let has_leading = entries_have_leading(&entries);

            let mut container = div()
                .id("native-popup-menu")
                .track_focus(&self.focus_handle)
                .size_full()
                .py(sp(PANEL_PAD_Y))
                .rounded_lg()
                .bg(theme.bg)
                .border_1()
                .border_color(theme.border)
                .flex()
                .flex_col()
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        this.close_menu_tree(window, cx);
                    }
                }));

            for (idx, entry) in entries.into_iter().enumerate() {
                match entry {
                    MenuEntry::Divider => {
                        container = container.child(render_divider(theme));
                    }
                    MenuEntry::Submenu { label, icon, items } => {
                        let is_open = self.open_submenu_idx == Some(idx);
                        let row = render_row_shell(
                            ("popup-sub", idx),
                            label,
                            icon,
                            None,
                            None,
                            true,
                            true,
                            is_open,
                            has_leading,
                            theme,
                        )
                        .on_hover(cx.listener(
                            move |this, hovered, window, cx| {
                                if *hovered {
                                    this.open_submenu_at(idx, items.clone(), window, cx);
                                }
                            },
                        ));
                        container = container.child(row);
                    }
                    MenuEntry::Action {
                        label,
                        icon,
                        shortcut,
                        checked,
                        enabled,
                        callback,
                    } => {
                        let mut row = render_row_shell(
                            ("popup-act", idx),
                            label,
                            icon,
                            shortcut,
                            checked,
                            false,
                            enabled,
                            false,
                            has_leading,
                            theme,
                        )
                        .on_hover(cx.listener(|this, hovered, _, cx| {
                            if *hovered {
                                this.close_submenu(cx);
                            }
                        }));

                        if enabled {
                            let parent_entity = parent_entity.clone();
                            row = row.on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, window, cx| {
                                    cx.stop_propagation();
                                    this.close_menu_tree(window, cx);
                                    if let Some(cb) = callback.lock().take() {
                                        let _ = parent_window.update(cx, |_, pwin, cx| {
                                            parent_entity.update(cx, |entity, cx| {
                                                cb(entity, pwin, cx);
                                                cx.notify();
                                            });
                                        });
                                    }
                                }),
                            );
                        }
                        container = container.child(row);
                    }
                }
            }

            let _ = window;
            container
        }
    }

    fn entries_have_leading<T: 'static>(entries: &[MenuEntry<T>]) -> bool {
        entries.iter().any(|e| match e {
            MenuEntry::Action { icon, checked, .. } => icon.is_some() || checked.is_some(),
            MenuEntry::Submenu { icon, .. } => icon.is_some(),
            MenuEntry::Divider => false,
        })
    }

    fn render_divider(theme: MenuTheme) -> AnyElement {
        div()
            .h(sp(DIVIDER_HEIGHT))
            .w_full()
            .flex()
            .items_center()
            .px_2()
            .child(div().h(px(1.0)).w_full().bg(theme.border))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_row_shell(
        id: (&'static str, usize),
        label: Cow<'static, str>,
        icon: Option<&'static str>,
        shortcut: Option<&'static str>,
        checked: Option<bool>,
        is_submenu: bool,
        enabled: bool,
        highlighted: bool,
        has_leading: bool,
        theme: MenuTheme,
    ) -> gpui::Stateful<gpui::Div> {
        let text_col = if enabled {
            theme.fg
        } else {
            theme.fg.opacity(0.38)
        };
        let muted_col = if enabled {
            theme.fg.opacity(0.55)
        } else {
            theme.fg.opacity(0.28)
        };

        let leading_icon = match checked {
            Some(true) => Some("icons/check.svg"),
            Some(false) => None,
            None => icon,
        };

        div()
            .id(id)
            .h(sp(ROW_HEIGHT))
            .mx_1()
            .px_2()
            .rounded_md()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .when(highlighted, |d| d.bg(theme.hover_bg))
            .when(enabled, |d| {
                d.cursor_pointer().hover(move |s| s.bg(theme.hover_bg))
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .when(has_leading, |d| {
                        d.child(
                            div()
                                .w(sp(15.0))
                                .h(sp(15.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .when_some(leading_icon, |slot, path| {
                                    slot.child(svg().path(path).size(sp(14.0)).text_color(text_col))
                                }),
                        )
                    })
                    .child(
                        div()
                            .text_size(rems(13.0 / 16.0))
                            .text_color(text_col)
                            .truncate()
                            .child(SharedString::from(label)),
                    ),
            )
            .when(is_submenu, |d| {
                d.child(
                    svg()
                        .path("icons/chevron-right.svg")
                        .size(sp(12.0))
                        .text_color(muted_col),
                )
            })
            .when(!is_submenu && shortcut.is_some(), |d| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(muted_col)
                        .child(shortcut.unwrap_or_default()),
                )
            })
    }

    pub fn show_popup_menu<T: 'static>(
        tag: &'static str,
        position: Point<Pixels>,
        align_right: bool,
        theme: MenuTheme,
        items: Vec<MenuSpecItem<T>>,
        on_fallback: impl FnOnce(&mut T, FallbackMenuState<T>, &mut Context<T>) + 'static,
        window: &mut Window,
        cx: &mut Context<T>,
    ) {
        let was_open_same = is_active_native_menu(tag);
        dismiss_active_native_menu(cx);
        if was_open_same {
            return;
        }

        let entries = convert_items(items);
        let scale = ui_scale(window);
        let (width_design, menu_size) = measure_menu_size(&entries, scale);

        let anchor_rect = Bounds::new(
            gpui::point(
                (position.x - px(1.0)).max(px(0.0)),
                (position.y - px(1.0)).max(px(0.0)),
            ),
            size(px(1.0), px(1.0)),
        );
        let (anchor, gravity) = if align_right {
            (PopupAnchor::TopRight, PopupGravity::BottomLeft)
        } else {
            (PopupAnchor::TopLeft, PopupGravity::BottomRight)
        };
        let popup_opts = PopupOptions {
            parent: window.window_handle(),
            anchor_rect,
            anchor,
            gravity,
            constraint_adjustment: PopupConstraintAdjustment::FLIP_X
                | PopupConstraintAdjustment::FLIP_Y
                | PopupConstraintAdjustment::SLIDE_X
                | PopupConstraintAdjustment::SLIDE_Y,
            offset: Point::default(),
            grab: true,
        };

        let parent_window = window.window_handle();
        let parent_entity = cx.entity();
        let entries_slot = Arc::new(Mutex::new(Some(entries)));
        let entries_for_open = entries_slot.clone();

        let task = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    Point::default(),
                    menu_size,
                ))),
                kind: WindowKind::AnchoredPopup(popup_opts),
                window_background: WindowBackgroundAppearance::Transparent,
                focus: true,
                show: true,
                is_movable: false,
                is_resizable: false,
                ..base_window_options()
            },
            move |popup_win, cx| {
                apply_window_text_scale(popup_win, cx);
                let entries = entries_for_open.lock().take().unwrap_or_default();
                let popup_handle = popup_win.window_handle();
                let entity = cx.new(|cx| {
                    let focus_handle = cx.focus_handle();
                    focus_handle.focus(popup_win, cx);
                    PopupMenuWindow {
                        focus_handle,
                        parent_window,
                        parent_entity,
                        entries,
                        theme,
                        width_design,
                        is_root: true,
                        root_handle: Some(popup_handle),
                        open_submenu_idx: None,
                        submenu_handle: None,
                    }
                });

                let weak = entity.downgrade();
                popup_win.on_window_should_close(cx, move |_, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.close_submenu(cx);
                    });
                    clear_active_if_root(popup_handle);
                    true
                });

                entity
            },
        );

        let fallback_entity = cx.entity();
        window
            .spawn(cx, async move |async_win| match task.await {
                Ok(handle) => {
                    register_active_root(tag, handle.into());
                }
                Err(_) => {
                    let Some(entries) = entries_slot.lock().take() else {
                        return;
                    };
                    let state = FallbackMenuState {
                        entries,
                        position,
                        align_right,
                        theme,
                        width_design,
                        open_submenu: None,
                    };
                    let _ = async_win.update(|_, cx| {
                        fallback_entity.update(cx, |this, cx| {
                            on_fallback(this, state, cx);
                        });
                    });
                }
            })
            .detach();
    }

    fn build_fallback_panel<T: 'static>(
        entries: &[MenuEntry<T>],
        is_sub: bool,
        open_sub: Option<usize>,
        width_design: f32,
        theme: MenuTheme,
        get_state: impl Fn(&mut T) -> &mut Option<FallbackMenuState<T>> + Copy + 'static,
        on_after_action: impl Fn(&mut T, &mut Window, &mut Context<T>) + Copy + 'static,
        cx: &mut Context<T>,
    ) -> gpui::Stateful<gpui::Div> {
        let panel_has_leading = entries_have_leading(entries);
        let w_design = if is_sub {
            let mut w: f32 = 175.0;
            for e in entries {
                if let MenuEntry::Action { label, .. } = e {
                    w = w.max(48.0 + label.chars().count() as f32 * 7.6);
                }
            }
            w.clamp(175.0, 260.0)
        } else {
            width_design
        };

        let mut panel = div()
            .id(if is_sub {
                "fb-menu-sub-panel"
            } else {
                "fb-menu-main-panel"
            })
            .w(sp(w_design))
            .py(sp(PANEL_PAD_Y))
            .rounded_lg()
            .bg(theme.bg)
            .border_1()
            .border_color(theme.border)
            .shadow_lg()
            .flex()
            .flex_col()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation());

        for (idx, entry) in entries.iter().enumerate() {
            match entry {
                MenuEntry::Divider => {
                    panel = panel.child(render_divider(theme));
                }
                MenuEntry::Submenu { label, icon, .. } => {
                    let row = render_row_shell(
                        ("fb-sub", idx),
                        label.clone(),
                        *icon,
                        None,
                        None,
                        true,
                        true,
                        open_sub == Some(idx),
                        panel_has_leading,
                        theme,
                    )
                    .on_hover(cx.listener(move |this, hovered, _, cx| {
                        if *hovered && let Some(st) = get_state(this).as_mut() {
                            st.open_submenu = Some(idx);
                            cx.notify();
                        }
                    }));
                    panel = panel.child(row);
                }
                MenuEntry::Action {
                    label,
                    icon,
                    shortcut,
                    checked,
                    enabled,
                    callback,
                } => {
                    let cb_arc = callback.clone();
                    let row_id = (if is_sub { "fb-sub-act" } else { "fb-act" }, idx);
                    let mut row = render_row_shell(
                        row_id,
                        label.clone(),
                        *icon,
                        *shortcut,
                        *checked,
                        false,
                        *enabled,
                        false,
                        panel_has_leading,
                        theme,
                    );
                    if !is_sub {
                        row = row.on_hover(cx.listener(move |this, hovered, _, cx| {
                            if *hovered
                                && let Some(st) = get_state(this).as_mut()
                                && st.open_submenu.take().is_some()
                            {
                                cx.notify();
                            }
                        }));
                    }
                    if *enabled {
                        row = row.on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                *get_state(this) = None;
                                if let Some(cb) = cb_arc.lock().take() {
                                    cb(this, window, cx);
                                }
                                on_after_action(this, window, cx);
                                cx.notify();
                            }),
                        );
                    }
                    panel = panel.child(row);
                }
            }
        }
        panel
    }

    pub fn render_fallback_menu<T: 'static>(
        state: &FallbackMenuState<T>,
        get_state: impl Fn(&mut T) -> &mut Option<FallbackMenuState<T>> + Copy + 'static,
        on_after_action: impl Fn(&mut T, &mut Window, &mut Context<T>) + Copy + 'static,
        cx: &mut Context<T>,
    ) -> AnyElement {
        let theme = state.theme;
        let width_design = state.width_design;

        let submenu_el = state.open_submenu.and_then(|sub_idx| {
            let Some(MenuEntry::Submenu { items, .. }) = state.entries.get(sub_idx) else {
                return None;
            };
            let y_offset = row_y_offset(&state.entries, sub_idx) - PANEL_PAD_Y;
            let panel = build_fallback_panel(
                items,
                true,
                None,
                width_design,
                theme,
                get_state,
                on_after_action,
                cx,
            );
            Some(
                div()
                    .absolute()
                    .top(sp(y_offset))
                    .when(state.align_right, |d| d.right(sp(width_design + 4.0)))
                    .when(!state.align_right, |d| d.left(sp(width_design + 4.0)))
                    .child(panel),
            )
        });

        let main_panel = build_fallback_panel(
            &state.entries,
            false,
            state.open_submenu,
            width_design,
            theme,
            get_state,
            on_after_action,
            cx,
        );
        let container = div()
            .relative()
            .child(main_panel)
            .when_some(submenu_el, |d, sub| d.child(sub));

        if state.align_right {
            div()
                .absolute()
                .top(state.position.y)
                .right(px(10.0))
                .child(container)
                .into_any_element()
        } else {
            anchored()
                .position(state.position)
                .child(container)
                .into_any_element()
        }
    }

    #[cfg(test)]
    mod tests {
        use super::{
            MenuSpecItem, convert_items, format_desktop_shortcut, map_sf_symbol, measure_menu_size,
        };

        #[test]
        fn menu_spec_converts_shortcuts_and_icons_for_desktop() {
            assert_eq!(format_desktop_shortcut("t", true), Some("Ctrl+Shift+T"));
            assert_eq!(format_desktop_shortcut("s", true), Some("Ctrl+Shift+S"));
            assert_eq!(format_desktop_shortcut("b", true), Some("Ctrl+Shift+B"));
            assert_eq!(format_desktop_shortcut("+", true), Some("Ctrl++"));
            assert_eq!(format_desktop_shortcut(",", true), Some("Ctrl+,"));
            assert_eq!(format_desktop_shortcut("", true), None);
            assert_eq!(map_sf_symbol(Some("gearshape")), Some("icons/settings.svg"));

            let items: Vec<MenuSpecItem<()>> = vec![
                MenuSpecItem::submenu(
                    "Appearance",
                    Some("circle.lefthalf.filled"),
                    vec![MenuSpecItem::radio("Dark Style", true, |_, _, _| {})],
                ),
                MenuSpecItem::Divider,
                MenuSpecItem::action(
                    "New Tab",
                    Some("plus.square.on.square"),
                    "t",
                    true,
                    false,
                    true,
                    |_, _, _| {},
                ),
            ];
            let entries = convert_items(items);
            let (w, sz) = measure_menu_size(&entries, 1.0);
            assert!(w >= 196.0);
            assert!(f32::from(sz.height) > 60.0);
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub use desktop_menu::{
    FallbackMenuState, MenuTheme, dismiss_active_native_menu, is_active_native_menu,
    render_fallback_menu, show_popup_menu,
};
