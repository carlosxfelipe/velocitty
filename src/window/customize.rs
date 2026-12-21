use gpui::{Context, Entity, MouseButton, Window, div, prelude::*, svg};

use crate::app_state::{AppState, notify_all_windows_custom_tabs, sp};
use crate::i18n::tr;
use crate::palette::CustomColor;
use crate::text_input::TextInput;

use super::TermWindow;

pub(super) struct CustomizeState {
    pub(super) tab_id: u64,
    name_input: Entity<TextInput>,
    command_input: Entity<TextInput>,
}

impl TermWindow {
    pub(super) fn save_tab_customization(&mut self, tab_id: u64, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.iter().find(|t| t.read(cx).id == tab_id).cloned() else {
            return;
        };
        let (should_save, eid, snap) = tab.update(cx, |t, _| {
            let should = t.custom_entry_id.is_some()
                || t.custom_title.is_some()
                || t.custom_color.is_some()
                || t.run_command.is_some()
                || t.startup;
            (should, t.custom_entry_id, t.snapshot())
        });
        if should_save {
            let new_id = cx.global_mut::<AppState>().custom_tabs.save_open(eid, snap);
            tab.update(cx, |t, _| t.custom_entry_id = Some(new_id));
            notify_all_windows_custom_tabs(cx);
        }
        self.sync_entity_to_ai_sessions(&tab, cx);
    }

    pub(super) fn open_customize_for_tab(
        &mut self,
        tab_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(existing) = &self.customize
            && existing.tab_id == tab_id
        {
            self.customize = None;
            self.focus_active_terminal(window, cx);
            cx.notify();
            return;
        }
        let Some(tab) = self.tabs.iter().find(|t| t.read(cx).id == tab_id).cloned() else {
            return;
        };
        let (title_val, cmd_val) = {
            let t = tab.read(cx);
            (
                t.custom_title.clone().unwrap_or_default(),
                t.run_command.clone().unwrap_or_default(),
            )
        };
        let weak = cx.weak_entity();
        let fg = self.scheme.titlebar_text.to_hsla();
        let bg = self.scheme.background.to_hsla();
        let border = self.scheme.titlebar_text.to_rgba(0.22);
        let focus_border = self.scheme.remote.to_hsla();

        let name_input = cx.new(|cx| {
            let mut input = TextInput::new(tr("Name"), cx).with_text(title_val);
            input.apply_colors(fg, bg, border, focus_border);
            input
                .on_change({
                    let weak = weak.clone();
                    move |text, _, cx| {
                        let text = text.to_string();
                        let _ = weak.update(cx, |this, cx| {
                            if let Some(tab) =
                                this.tabs.iter().find(|t| t.read(cx).id == tab_id).cloned()
                            {
                                tab.update(cx, |t, cx| {
                                    t.custom_title = if text.trim().is_empty() {
                                        None
                                    } else {
                                        Some(text)
                                    };
                                    t.recompute_titles(cx);
                                });
                                this.save_tab_customization(tab_id, cx);
                                cx.notify();
                            }
                        });
                    }
                })
                .on_submit({
                    let weak = weak.clone();
                    move |_, _, window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.customize = None;
                            this.focus_active_terminal(window, cx);
                            cx.notify();
                        });
                    }
                })
                .on_escape({
                    let weak = weak.clone();
                    move |window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.customize = None;
                            this.focus_active_terminal(window, cx);
                            cx.notify();
                        });
                    }
                })
        });

        let command_input = cx.new(|cx| {
            let mut input = TextInput::new(tr("Command to run"), cx).with_text(cmd_val);
            input.apply_colors(fg, bg, border, focus_border);
            input
                .on_change({
                    let weak = weak.clone();
                    move |text, _, cx| {
                        let text = text.trim().to_string();
                        let _ = weak.update(cx, |this, cx| {
                            if let Some(tab) =
                                this.tabs.iter().find(|t| t.read(cx).id == tab_id).cloned()
                            {
                                tab.update(cx, |t, _| {
                                    t.run_command = if text.is_empty() { None } else { Some(text) };
                                });
                                this.save_tab_customization(tab_id, cx);
                                cx.notify();
                            }
                        });
                    }
                })
                .on_submit({
                    let weak = weak.clone();
                    move |_, _, window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.customize = None;
                            this.focus_active_terminal(window, cx);
                            cx.notify();
                        });
                    }
                })
                .on_escape({
                    let weak = weak.clone();
                    move |window, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.customize = None;
                            this.focus_active_terminal(window, cx);
                            cx.notify();
                        });
                    }
                })
        });

        let focus = name_input.read(cx).focus_handle.clone();
        self.dismiss_main_menu(cx);
        self.customize = Some(CustomizeState {
            tab_id,
            name_input,
            command_input,
        });
        focus.focus(window, cx);
        cx.notify();
    }

    pub(super) fn render_customize_popover(
        &self,
        cust: &CustomizeState,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some(tab) = self.tabs.iter().find(|t| t.read(cx).id == cust.tab_id) else {
            return div().into_any_element();
        };
        let tab_read = tab.read(cx);
        let active_color = tab_read.custom_color;
        let startup = tab_read.startup;
        let tab_id = cust.tab_id;

        let bg = self.scheme.titlebar.to_hsla();
        let fg = self.scheme.titlebar_text.to_hsla();
        let muted = fg.opacity(0.6);
        let border = self.scheme.titlebar_text.to_rgba(0.18);
        let accent = self.scheme.remote.to_hsla();

        div()
            .id("customize-popover")
            .absolute()
            .top(sp(74.0))
            .left(sp(16.0))
            .w(sp(290.0))
            .p_3()
            .rounded_lg()
            .bg(bg)
            .border_1()
            .border_color(border)
            .shadow_lg()
            .flex()
            .flex_col()
            .gap_3()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(cust.name_input.clone())
            .child(cust.command_input.clone())
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        div()
                            .id("cust-color-none")
                            .w(sp(24.0))
                            .h(sp(24.0))
                            .rounded_full()
                            .cursor_pointer()
                            .bg(fg.opacity(0.10))
                            .border_2()
                            .border_color(if active_color.is_none() {
                                fg
                            } else {
                                gpui::transparent_black()
                            })
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(svg().path("icons/close.svg").size(sp(11.0)).text_color(fg))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(t) =
                                    this.tabs.iter().find(|t| t.read(cx).id == tab_id).cloned()
                                {
                                    t.update(cx, |t, _| t.custom_color = None);
                                    this.save_tab_customization(tab_id, cx);
                                    cx.notify();
                                }
                            })),
                    )
                    .children(CustomColor::ALL.iter().enumerate().map(|(i, color)| {
                        let color = *color;
                        let (swatch, _) = self.scheme.custom_color(color);
                        let selected = active_color == Some(color);
                        div()
                            .id(("cust-swatch", i))
                            .w(sp(24.0))
                            .h(sp(24.0))
                            .rounded_full()
                            .cursor_pointer()
                            .bg(swatch.to_hsla())
                            .border_2()
                            .border_color(if selected {
                                fg
                            } else {
                                gpui::transparent_black()
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(t) =
                                    this.tabs.iter().find(|t| t.read(cx).id == tab_id).cloned()
                                {
                                    t.update(cx, |t, _| t.custom_color = Some(color));
                                    this.save_tab_customization(tab_id, cx);
                                    cx.notify();
                                }
                            }))
                    })),
            )
            .child(div().h(gpui::px(1.0)).bg(border))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(div().text_xs().text_color(fg).child(tr("Startup Tab")))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(tr("Opens when the terminal launches")),
                            ),
                    )
                    .child(
                        div()
                            .id("cust-startup-switch")
                            .w(sp(38.0))
                            .h(sp(20.0))
                            .p(sp(2.0))
                            .rounded_full()
                            .cursor_pointer()
                            .bg(if startup { accent } else { fg.opacity(0.20) })
                            .flex()
                            .items_center()
                            .when(startup, |d| d.justify_end())
                            .child(
                                div()
                                    .w(sp(16.0))
                                    .h(sp(16.0))
                                    .rounded_full()
                                    .bg(gpui::white()),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(t) =
                                    this.tabs.iter().find(|t| t.read(cx).id == tab_id).cloned()
                                {
                                    t.update(cx, |t, _| t.startup = !startup);
                                    this.save_tab_customization(tab_id, cx);
                                    cx.notify();
                                }
                            })),
                    ),
            )
            .into_any_element()
    }
}
