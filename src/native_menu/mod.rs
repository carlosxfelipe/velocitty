use std::borrow::Cow;

use gpui::{Context, Window};

#[cfg(not(target_os = "macos"))]
mod desktop;
#[cfg(target_os = "macos")]
mod macos;

#[cfg(not(target_os = "macos"))]
pub use desktop::{
    FallbackMenuState, MenuTheme, dismiss_active_native_menu, is_active_native_menu,
    render_fallback_menu, show_popup_menu,
};
#[cfg(target_os = "macos")]
pub use macos::show_native_menu;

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
    #[cfg_attr(any(not(test), target_os = "macos"), allow(dead_code))]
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

    #[cfg_attr(any(not(test), target_os = "macos"), allow(dead_code))]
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

    #[cfg_attr(any(not(test), target_os = "macos"), allow(dead_code))]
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
