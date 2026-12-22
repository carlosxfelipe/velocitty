use gpui::{Context, MouseButton, SharedString, div, font, prelude::*, px, svg};

use crate::app_state::{AppState, notify_all_windows_settings, sp};
use crate::config::ColorScheme;
use crate::i18n::tr;

use super::PreferencesWindow;
use super::system_theme::ui_theme;
use super::widgets::{
    adjust_opacity_step, choice_row, render_palette_card, section_header, stepper_row, switch_row,
};

impl PreferencesWindow {
    pub(super) fn render_appearance(
        &self,
        is_dark: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let state = cx.global::<AppState>();
        let settings = state.settings.clone();
        let palettes = state.palettes.clone();
        let theme = ui_theme(is_dark);
        let (card_bg, fg, muted, border, accent, accent_fg) = (
            theme.card_bg,
            theme.fg,
            theme.muted,
            theme.border,
            theme.accent,
            theme.accent_fg,
        );
        let system_dark = is_dark;

        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(section_header(tr("Palette"), muted))
            .child(
                div()
                    .p_3()
                    .rounded_lg()
                    .bg(card_bg)
                    .border_1()
                    .border_color(border)
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(choice_row(
                        "scheme",
                        tr("Follow System Style"),
                        &[
                            (ColorScheme::System, tr("Follow System")),
                            (ColorScheme::Light, tr("Light Style")),
                            (ColorScheme::Dark, tr("Dark Style")),
                        ],
                        settings.color_scheme,
                        fg,
                        muted,
                        (accent, accent_fg),
                        cx,
                        |val, cx| {
                            cx.global_mut::<AppState>().settings.color_scheme = val;
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .child(div().h(px(1.0)).bg(border))
                    .child({
                        let mut grid = div().w_full().grid().grid_cols(3).gap_3();
                        for palette in palettes {
                            let selected = palette.id == settings.palette;
                            let scheme = palette.variant(settings.color_scheme, system_dark);
                            grid = grid.child(render_palette_card(
                                &palette, scheme, selected, fg, accent, cx,
                            ));
                        }
                        grid
                    }),
            )
            .child(section_header(tr("Window"), muted))
            .child(
                div()
                    .rounded_lg()
                    .bg(card_bg)
                    .border_1()
                    .border_color(border)
                    .flex()
                    .flex_col()
                    .child(switch_row(
                        "window-blur",
                        tr("Window Blur"),
                        Some(tr(
                            "Apply a translucent blur effect behind the terminal window",
                        )),
                        settings.window_blur,
                        fg,
                        muted,
                        accent,
                        cx,
                        |val, cx| {
                            cx.global_mut::<AppState>().settings.window_blur = val;
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .when(settings.window_blur, |d| {
                        d.child(div().h(px(1.0)).bg(border))
                            .child(stepper_row(
                                "header-opacity",
                                tr("Header Opacity"),
                                format!("{:.0}%", (settings.header_opacity * 100.0).round()),
                                fg,
                                muted,
                                cx,
                                |delta, cx| {
                                    adjust_opacity_step(cx, delta, |s| &mut s.header_opacity);
                                },
                            ))
                            .child(div().h(px(1.0)).bg(border))
                            .child(stepper_row(
                                "window-opacity",
                                tr("Background Opacity"),
                                format!("{:.0}%", (settings.window_opacity * 100.0).round()),
                                fg,
                                muted,
                                cx,
                                |delta, cx| {
                                    adjust_opacity_step(cx, delta, |s| &mut s.window_opacity);
                                },
                            ))
                    }),
            )
            .child(section_header(tr("Text"), muted))
            .child(
                div()
                    .rounded_lg()
                    .bg(card_bg)
                    .border_1()
                    .border_color(border)
                    .flex()
                    .flex_col()
                    .child(switch_row(
                        "use-sys-font",
                        tr("Use System _Font"),
                        None,
                        settings.use_system_font,
                        fg,
                        muted,
                        accent,
                        cx,
                        |val, cx| {
                            cx.global_mut::<AppState>().settings.use_system_font = val;
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .when(!settings.use_system_font, |d| {
                        let current_font = settings.font_family.clone();
                        let display_font: SharedString = if current_font.trim().is_empty() {
                            crate::config::default_monospace_family().into()
                        } else {
                            current_font.clone().into()
                        };
                        d.child(div().h(px(1.0)).bg(border))
                            .child(
                                div()
                                    .px_4()
                                    .py_2p5()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_4()
                                    .child(div().text_sm().child(tr("Font")))
                                    .child(
                                        div()
                                            .id("font-dropdown-btn")
                                            .w(sp(240.0))
                                            .h(sp(30.0))
                                            .px_2p5()
                                            .rounded_md()
                                            .bg(fg.opacity(0.08))
                                            .hover(|s| s.bg(fg.opacity(0.14)))
                                            .border_1()
                                            .border_color(if self.font_picker_open {
                                                accent
                                            } else {
                                                border
                                            })
                                            .cursor_pointer()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap_2()
                                            .child(
                                                div()
                                                    .text_sm()
                                                    .font(font(display_font.clone()))
                                                    .truncate()
                                                    .child(display_font),
                                            )
                                            .child(
                                                svg()
                                                    .path("icons/down.svg")
                                                    .size(sp(12.0))
                                                    .text_color(muted),
                                            )
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.font_picker_open = !this.font_picker_open;
                                                if this.font_picker_open {
                                                    this.font_search_query.clear();
                                                    this.font_search_input
                                                        .update(cx, |inp, cx| inp.set_text("", cx));
                                                    let focus = this
                                                        .font_search_input
                                                        .read(cx)
                                                        .focus_handle
                                                        .clone();
                                                    focus.focus(window, cx);
                                                }
                                                cx.notify();
                                            })),
                                    ),
                            )
                            .child(div().h(px(1.0)).bg(border))
                            .child(stepper_row(
                                "font-size",
                                "Font Size",
                                format!("{:.0} pt", settings.font_size),
                                fg,
                                muted,
                                cx,
                                |delta, cx| {
                                    let s = &mut cx.global_mut::<AppState>().settings;
                                    s.font_size = (s.font_size + delta as f32).clamp(6.0, 48.0);
                                    notify_all_windows_settings(cx);
                                },
                            ))
                    })
                    .child(div().h(px(1.0)).bg(border))
                    .child(stepper_row(
                        "line-spacing",
                        tr("Line Spacing"),
                        format!("{:.1}", settings.line_spacing),
                        fg,
                        muted,
                        cx,
                        |delta, cx| {
                            let s = &mut cx.global_mut::<AppState>().settings;
                            s.line_spacing =
                                ((s.line_spacing + delta as f32 * 0.1) * 10.0).round() / 10.0;
                            s.clamp();
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .child(div().h(px(1.0)).bg(border))
                    .child(stepper_row(
                        "col-spacing",
                        tr("Column Spacing"),
                        format!("{:.1}", settings.column_spacing),
                        fg,
                        muted,
                        cx,
                        |delta, cx| {
                            let s = &mut cx.global_mut::<AppState>().settings;
                            s.column_spacing =
                                ((s.column_spacing + delta as f32 * 0.1) * 10.0).round() / 10.0;
                            s.clamp();
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .child(div().h(px(1.0)).bg(border))
                    .child(switch_row(
                        "disable-ligatures",
                        tr("Disable Ligatures"),
                        Some(tr(
                            "Turn off programming font ligatures such as -> and != in the terminal",
                        )),
                        settings.disable_ligatures,
                        fg,
                        muted,
                        accent,
                        cx,
                        |val, cx| {
                            cx.global_mut::<AppState>().settings.disable_ligatures = val;
                            notify_all_windows_settings(cx);
                        },
                    ))
                    .child(div().h(px(1.0)).bg(border))
                    .child(switch_row(
                        "bold-bright",
                        tr("Bright Colors for Bold"),
                        None,
                        settings.bold_is_bright,
                        fg,
                        muted,
                        accent,
                        cx,
                        |val, cx| {
                            cx.global_mut::<AppState>().settings.bold_is_bright = val;
                            notify_all_windows_settings(cx);
                        },
                    )),
            )
    }

    pub(super) fn render_font_picker(
        &self,
        is_dark: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = ui_theme(is_dark);
        let (card_bg, fg, muted, border, accent) = (
            theme.card_bg,
            theme.fg,
            theme.muted,
            theme.border,
            theme.accent,
        );
        let current = cx.global::<AppState>().settings.font_family.clone();
        let query = self.font_search_query.trim().to_ascii_lowercase();
        let filtered: Vec<&String> = self
            .available_fonts
            .iter()
            .filter(|name| query.is_empty() || name.to_ascii_lowercase().contains(&query))
            .take(150)
            .collect();

        div()
            .id("font-picker-popover")
            .absolute()
            .right(sp(24.0))
            .bottom(sp(56.0))
            .w(sp(300.0))
            .h(sp(320.0))
            .p_2p5()
            .rounded_xl()
            .bg(card_bg)
            .border_1()
            .border_color(border)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap_2()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(self.font_search_input.clone())
            .child(
                div()
                    .id("font-picker-list")
                    .flex_1()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .children(filtered.into_iter().enumerate().map(|(idx, family)| {
                        let selected = *family == current;
                        let family_owned = family.clone();
                        let label: SharedString = family.clone().into();
                        let is_mono = looks_monospace(family);
                        div()
                            .id(("font-opt", idx))
                            .px_2p5()
                            .py_1p5()
                            .rounded_md()
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .bg(if selected {
                                accent.opacity(0.22)
                            } else {
                                gpui::transparent_black()
                            })
                            .hover(|s| s.bg(fg.opacity(0.08)))
                            .child(
                                div()
                                    .text_sm()
                                    .font(font(label.clone()))
                                    .text_color(fg)
                                    .truncate()
                                    .child(label),
                            )
                            .when(is_mono, |d| {
                                d.child(
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded_sm()
                                        .bg(fg.opacity(0.08))
                                        .text_xs()
                                        .text_color(muted)
                                        .child("mono"),
                                )
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.global_mut::<AppState>().settings.font_family =
                                    family_owned.clone();
                                this.font_picker_open = false;
                                this.focus_handle.focus(window, cx);
                                notify_all_windows_settings(cx);
                                cx.notify();
                            }))
                    })),
            )
    }
}

pub(super) fn looks_monospace(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    const HINTS: &[&str] = &[
        "mono",
        "code",
        "console",
        "courier",
        "menlo",
        "monaco",
        "hack",
        "iosevka",
        "fira",
        "jetbrains",
        "meslo",
        "consolas",
        "cascadia",
        "inconsolata",
        "fantasque",
        "andale",
        "terminus",
        "fixed",
        "victor",
        "geist",
        "berkeley",
        "ibm plex",
        "recursive",
    ];
    HINTS.iter().any(|h| lower.contains(h))
}
