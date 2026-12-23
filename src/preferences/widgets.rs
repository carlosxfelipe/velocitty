use gpui::{Context, SharedString, div, font, prelude::*, rems};

use crate::app_state::{AppState, notify_all_windows_settings, sp};
use crate::palette::{CustomColor, Palette, PaletteScheme};

use super::PreferencesWindow;
use super::system_theme::ui_theme;

pub(super) fn input_theme(is_dark: bool) -> (gpui::Hsla, gpui::Hsla, gpui::Hsla, gpui::Hsla) {
    let t = ui_theme(is_dark);
    (t.fg, t.input_bg, t.fg.opacity(0.16), t.accent)
}

pub(super) fn section_header(title: &'static str, color: gpui::Hsla) -> impl IntoElement {
    div()
        .text_xs()
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(color)
        .child(title)
}

pub(super) fn switch_row(
    id: &'static str,
    title: &'static str,
    subtitle: Option<&'static str>,
    value: bool,
    fg: gpui::Hsla,
    muted: gpui::Hsla,
    accent: gpui::Hsla,
    cx: &mut Context<PreferencesWindow>,
    on_toggle: impl Fn(bool, &mut gpui::App) + 'static,
) -> impl IntoElement {
    div()
        .px_4()
        .py_2p5()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().text_sm().text_color(fg).child(title))
                .when_some(subtitle, |d, sub| {
                    d.child(div().text_xs().text_color(muted).child(sub))
                }),
        )
        .child(
            div()
                .id(id)
                .flex_shrink_0()
                .w(sp(40.0))
                .h(sp(22.0))
                .p(sp(2.0))
                .rounded_full()
                .cursor_pointer()
                .bg(if value { accent } else { fg.opacity(0.20) })
                .when(!value, |d| d.hover(|s| s.bg(fg.opacity(0.28))))
                .when(value, |d| d.hover(|s| s.bg(accent.opacity(0.88))))
                .flex()
                .items_center()
                .when(value, |d| d.justify_end())
                .child(
                    div()
                        .w(sp(18.0))
                        .h(sp(18.0))
                        .rounded_full()
                        .bg(gpui::white()),
                )
                .on_click(cx.listener(move |_, _, _, cx| {
                    on_toggle(!value, cx);
                })),
        )
}

pub(super) fn adjust_opacity_step(
    cx: &mut gpui::App,
    delta: i32,
    field: impl FnOnce(&mut crate::config::Settings) -> &mut f32,
) {
    let s = &mut cx.global_mut::<AppState>().settings;
    let val = field(s);
    *val = ((*val + delta as f32 * 0.05) * 20.0).round() / 20.0;
    s.clamp();
    notify_all_windows_settings(cx);
}

pub(super) fn stepper_row(
    id: &'static str,
    title: &'static str,
    display: String,
    fg: gpui::Hsla,
    muted: gpui::Hsla,
    cx: &mut Context<PreferencesWindow>,
    on_step: impl Fn(i32, &mut gpui::App) + Clone + 'static,
) -> impl IntoElement {
    let on_minus = on_step.clone();
    let on_plus = on_step;
    div()
        .px_4()
        .py_2p5()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_sm()
                .text_color(fg)
                .child(title),
        )
        .child(
            div()
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .id((id, 0u64))
                        .w(sp(24.0))
                        .h(sp(24.0))
                        .rounded_md()
                        .bg(fg.opacity(0.08))
                        .hover(|s| s.bg(fg.opacity(0.16)))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_sm()
                        .child("−")
                        .on_click(cx.listener(move |_, _, _, cx| on_minus(-1, cx))),
                )
                .child(
                    div()
                        .min_w(sp(64.0))
                        .text_center()
                        .text_xs()
                        .text_color(muted)
                        .child(display),
                )
                .child(
                    div()
                        .id((id, 1u64))
                        .w(sp(24.0))
                        .h(sp(24.0))
                        .rounded_md()
                        .bg(fg.opacity(0.08))
                        .hover(|s| s.bg(fg.opacity(0.16)))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_sm()
                        .child("+")
                        .on_click(cx.listener(move |_, _, _, cx| on_plus(1, cx))),
                ),
        )
}

pub(super) fn choice_row<T: Copy + PartialEq + 'static>(
    id: &'static str,
    title: &'static str,
    choices: &[(T, &'static str)],
    current: T,
    fg: gpui::Hsla,
    _muted: gpui::Hsla,
    (accent, accent_fg): (gpui::Hsla, gpui::Hsla),
    cx: &mut Context<PreferencesWindow>,
    on_pick: impl Fn(T, &mut gpui::App) + Clone + 'static,
) -> impl IntoElement {
    div()
        .px_4()
        .py_2p5()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_4()
        .child(div().text_sm().text_color(fg).child(title))
        .child(
            div()
                .flex()
                .flex_wrap()
                .justify_end()
                .max_w_full()
                .gap_1p5()
                .children(choices.iter().enumerate().map(|(idx, (val, label))| {
                    let active = *val == current;
                    let val = *val;
                    let cb = on_pick.clone();
                    div()
                        .id((id, idx as u64))
                        .px_2p5()
                        .py_1()
                        .rounded_md()
                        .cursor_pointer()
                        .text_xs()
                        .bg(if active { accent } else { fg.opacity(0.08) })
                        .when(!active, |d| d.hover(|s| s.bg(fg.opacity(0.16))))
                        .when(active, |d| d.hover(|s| s.bg(accent.opacity(0.88))))
                        .text_color(if active { accent_fg } else { fg })
                        .child(*label)
                        .on_click(cx.listener(move |_, _, _, cx| cb(val, cx)))
                })),
        )
}

pub(super) fn render_palette_card(
    palette: &Palette,
    scheme: &PaletteScheme,
    selected: bool,
    fg: gpui::Hsla,
    accent: gpui::Hsla,
    cx: &mut Context<PreferencesWindow>,
) -> impl IntoElement {
    let id_str = palette.id.clone();
    let display_name: SharedString = palette.display_name.clone().into();
    let bg = scheme.background.to_hsla();
    let text_fg = scheme.foreground.to_hsla();
    let remote = scheme.remote.to_hsla();
    let admin = scheme.admin.to_hsla();
    let c11 = scheme.ansi[10].to_hsla();
    let c13 = scheme.ansi[12].to_hsla();
    let c10 = scheme.ansi[9].to_hsla();
    let c12 = scheme.ansi[11].to_hsla();
    let c15 = scheme.ansi[14].to_hsla();
    let mono = font(crate::config::default_monospace_family());

    div()
        .id(SharedString::from(format!("pal-{}", palette.id)))
        .p_1p5()
        .rounded_lg()
        .cursor_pointer()
        .border_2()
        .border_color(if selected { accent } else { fg.opacity(0.10) })
        .when(!selected, |d| {
            d.hover(|s| s.border_color(accent.opacity(0.6)))
        })
        .flex()
        .flex_col()
        .gap_1p5()
        .on_click(cx.listener(move |_, _, _, cx| {
            cx.global_mut::<AppState>().settings.palette = id_str.clone();
            notify_all_windows_settings(cx);
        }))
        .child(
            div()
                .w_full()
                .h(sp(112.0))
                .p_2()
                .rounded_md()
                .bg(bg)
                .flex()
                .flex_col()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .items_center()
                        .gap_1()
                        .child(div().w(sp(9.0)).h(sp(5.0)).bg(remote))
                        .child(div().w(sp(9.0)).h(sp(5.0)).mr_1().bg(admin))
                        .children(CustomColor::ALL.iter().map(|c| {
                            let (col, _) = scheme.custom_color(*c);
                            div().w(sp(9.0)).h(sp(5.0)).bg(col.to_hsla())
                        })),
                )
                .child(
                    div()
                        .font(mono)
                        .text_size(rems(10.0 / 16.0))
                        .line_height(rems(13.0 / 16.0))
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .child(div().text_color(c11).child("user@host"))
                                .child(div().text_color(text_fg).child(":"))
                                .child(div().text_color(c13).child("~"))
                                .child(div().text_color(text_fg).child("$ ls")),
                        )
                        .child(
                            div()
                                .flex()
                                .gap_1()
                                .child(div().text_color(c13).child("Docs"))
                                .child(div().text_color(c11).child("run.sh"))
                                .child(div().text_color(text_fg).child("notes.txt")),
                        )
                        .child(
                            div()
                                .flex()
                                .gap_1p5()
                                .child(div().text_color(c10).child("err"))
                                .child(div().text_color(c12).child("warn"))
                                .child(div().text_color(c15).child("info")),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().flex().gap_1().children(
                            (0..8).map(|i| {
                                div().w(sp(12.0)).h(sp(12.0)).bg(scheme.ansi[i].to_hsla())
                            }),
                        ))
                        .child(div().flex().gap_1().children(
                            (8..16).map(|i| {
                                div().w(sp(12.0)).h(sp(12.0)).bg(scheme.ansi[i].to_hsla())
                            }),
                        )),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_center()
                .text_color(fg)
                .child(display_name),
        )
}
