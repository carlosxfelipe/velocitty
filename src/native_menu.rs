use std::borrow::Cow;
use std::cell::Cell;
use std::sync::OnceLock;

use gpui::{Context, Pixels, Point, Window};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, ClassBuilder, Sel};
use objc2::{MainThreadMarker, class, msg_send, sel};
use objc2_app_kit::{
    NSControlStateValueOff, NSControlStateValueOn, NSEventModifierFlags, NSImage, NSMenu,
    NSMenuItem, NSView,
};
use objc2_foundation::{NSPoint, NSString};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub type MenuCallback<T> = Box<dyn FnOnce(&mut T, &mut Window, &mut Context<T>)>;

pub enum MenuSpecItem<T: 'static> {
    Action {
        label: Cow<'static, str>,
        sf_symbol: Option<&'static str>,
        mac_key: &'static str,
        mac_cmd: bool,
        mac_shift: bool,
        checked: Option<bool>,
        enabled: bool,
        callback: MenuCallback<T>,
    },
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
        mac_shift: bool,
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

thread_local! {
    static CLICKED_TAG: Cell<Option<isize>> = const { Cell::new(None) };
}

static TARGET_CLASS: OnceLock<&'static AnyClass> = OnceLock::new();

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

extern "C" fn on_menu_item_clicked(_this: &AnyObject, _cmd: Sel, sender: *mut AnyObject) {
    if sender.is_null() {
        return;
    }
    let tag: isize = unsafe { msg_send![sender, tag] };
    CLICKED_TAG.with(|c| c.set(Some(tag)));
}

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
