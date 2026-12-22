#[cfg(any(not(target_os = "macos"), test))]
use gpui::{
    App, AppContext as _, Entity, EventEmitter, MouseButton, PromptButton, PromptHandle,
    PromptLevel, PromptResponse, RenderablePromptHandle,
};
use gpui::{Context, FocusHandle, Focusable, KeyDownEvent, Window, div, img, prelude::*};

use crate::app_state::{AppState, sp};
use crate::preferences::ui_theme;

pub struct AboutWindow {
    focus_handle: FocusHandle,
}

impl AboutWindow {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus_handle = cx.focus_handle();
        focus_handle.focus(window, cx);
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();
        Self { focus_handle }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, _cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            window.remove_window();
        }
    }
}

impl Focusable for AboutWindow {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for AboutWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_dark = cx.global::<AppState>().is_dark_for(window.appearance());
        let theme = ui_theme(is_dark);
        let bg = theme.content_bg;
        let fg = theme.fg;
        let muted = theme.muted;
        let accent = theme.accent;

        div()
            .id("about-window")
            .size_full()
            .bg(bg)
            .text_color(fg)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .p_6()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .child(
                img("icons/velocitty.svg")
                    .size(sp(72.0)),
            )
            .child(
                div()
                    .text_xl()
                    .font_weight(gpui::FontWeight::BOLD)
                    .child("Velocitty"),
            )
            .child(
                div()
                    .px_2p5()
                    .py_0p5()
                    .rounded_full()
                    .bg(accent.opacity(0.18))
                    .text_xs()
                    .text_color(accent)
                    .child(format!("v{} · Rust + GPUI", env!("CARGO_PKG_VERSION"))),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .text_center()
                    .child("Rust fork of Linux Mint's Velocitty.\nFast, intuitive, and built to organize your tabs."),
            )
            .child(
                div()
                    .id("about-repo")
                    .mt_1()
                    .px_3()
                    .py_1()
                    .rounded_md()
                    .bg(fg.opacity(0.08))
                    .hover(|s| s.bg(fg.opacity(0.14)))
                    .cursor_pointer()
                    .text_xs()
                    .text_color(accent)
                    .child("github.com/carlosxfelipe/velocitty")
                    .on_click(|_, _, _| {
                        let _ = open::that_detached("https://github.com/carlosxfelipe/velocitty");
                    }),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child("License: GPL-3.0-or-later"),
            )
    }
}

#[cfg(any(not(target_os = "macos"), test))]
struct ThemedPrompt {
    level: PromptLevel,
    message: String,
    detail: Option<String>,
    actions: Vec<PromptButton>,
    focus_handle: FocusHandle,
}

#[cfg(any(not(target_os = "macos"), test))]
impl ThemedPrompt {
    fn cancel_index(&self) -> Option<usize> {
        self.actions
            .iter()
            .position(PromptButton::is_cancel)
            .or_else(|| (self.actions.len() > 1).then_some(self.actions.len() - 1))
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "escape" => {
                if let Some(ix) = self.cancel_index() {
                    cx.emit(PromptResponse(ix));
                    cx.stop_propagation();
                }
            }
            "enter" => {
                if !self.actions.is_empty() {
                    cx.emit(PromptResponse(0));
                    cx.stop_propagation();
                }
            }
            _ => {}
        }
    }
}

#[cfg(any(not(target_os = "macos"), test))]
impl EventEmitter<PromptResponse> for ThemedPrompt {}

#[cfg(any(not(target_os = "macos"), test))]
impl Focusable for ThemedPrompt {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

#[cfg(any(not(target_os = "macos"), test))]
impl Render for ThemedPrompt {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_dark = cx.global::<AppState>().is_dark_for(window.appearance());
        let theme = ui_theme(is_dark);

        // Put cancel buttons on the left and the primary action on the right, preserving
        // each button's original response index.
        let mut ordered_indices: Vec<usize> = (0..self.actions.len()).collect();
        ordered_indices.sort_by_key(|&ix| usize::from(!self.actions[ix].is_cancel()));

        let badge_color = match self.level {
            PromptLevel::Critical => gpui::rgb(0xe05252).into(),
            PromptLevel::Warning => gpui::rgb(0xe5a50a).into(),
            PromptLevel::Info => theme.accent,
        };

        div()
            .id("themed-prompt-backdrop")
            .absolute()
            .inset_0()
            .bg(gpui::black().opacity(0.45))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .id("themed-prompt-card")
                    .w(sp(420.0))
                    .max_w(gpui::relative(0.9))
                    .p_5()
                    .rounded_xl()
                    .bg(theme.card_bg)
                    .border_1()
                    .border_color(theme.border)
                    .shadow_lg()
                    .track_focus(&self.focus_handle)
                    .on_key_down(cx.listener(Self::on_key_down))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2p5()
                            .child(div().w(sp(4.0)).h(sp(18.0)).rounded_full().bg(badge_color))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(theme.fg)
                                    .child(self.message.clone()),
                            ),
                    )
                    .children(self.detail.clone().map(|detail| {
                        div()
                            .p_3()
                            .rounded_md()
                            .bg(theme.input_bg)
                            .border_1()
                            .border_color(theme.border)
                            .overflow_hidden()
                            .text_xs()
                            .text_color(theme.muted)
                            .child(detail)
                    }))
                    .child(div().mt_1().flex().justify_end().gap_2().children(
                        ordered_indices.into_iter().map(|ix| {
                            let button = &self.actions[ix];
                            let is_primary = ix == 0 && !button.is_cancel();
                            div()
                                .id(("prompt-action", ix))
                                .px_4()
                                .py_1p5()
                                .rounded_md()
                                .cursor_pointer()
                                .text_xs()
                                .when(is_primary, |d| {
                                    d.bg(theme.accent)
                                        .hover(|s| s.opacity(0.9))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(theme.accent_fg)
                                })
                                .when(!is_primary, |d| {
                                    d.bg(theme.fg.opacity(0.10))
                                        .hover(|s| s.bg(theme.fg.opacity(0.18)))
                                        .text_color(theme.fg)
                                })
                                .child(button.label().clone())
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.emit(PromptResponse(ix));
                                    cx.stop_propagation();
                                }))
                        }),
                    )),
            )
    }
}

#[cfg(any(not(target_os = "macos"), test))]
pub(crate) fn render_themed_prompt(
    level: PromptLevel,
    message: &str,
    detail: Option<&str>,
    actions: &[PromptButton],
    handle: PromptHandle,
    window: &mut Window,
    cx: &mut App,
) -> RenderablePromptHandle {
    let view: Entity<ThemedPrompt> = cx.new(|cx| ThemedPrompt {
        level,
        message: message.to_string(),
        detail: detail.map(ToString::to_string),
        actions: actions.to_vec(),
        focus_handle: cx.focus_handle(),
    });
    handle.with_view(view, window, cx)
}

#[cfg(test)]
mod tests {
    use gpui::VisualTestContext;

    use super::*;

    #[gpui::test]
    async fn themed_prompt_handles_escape_and_enter(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let mut state = AppState::new();
            state.settings.ai_workspace_roots.clear();
            cx.set_global(state);
            crate::fonts::setup(cx);
            cx.set_prompt_builder(render_themed_prompt);
        });

        let handle = cx.open_window(gpui::size(gpui::px(600.0), gpui::px(400.0)), |_, cx| {
            AboutWindow {
                focus_handle: cx.focus_handle(),
            }
        });
        let mut vcx = VisualTestContext::from_window(handle.into(), cx);

        let rx_cancel = handle
            .update(&mut vcx, |_, window, cx| {
                window.prompt(
                    PromptLevel::Warning,
                    "Open link?",
                    Some("https://example.com"),
                    &[PromptButton::ok("Open"), PromptButton::cancel("Cancel")],
                    cx,
                )
            })
            .unwrap();
        vcx.run_until_parked();
        vcx.simulate_keystrokes("escape");
        vcx.run_until_parked();
        assert_eq!(rx_cancel.await, Ok(1));

        let rx_confirm = handle
            .update(&mut vcx, |_, window, cx| {
                window.prompt(
                    PromptLevel::Warning,
                    "Open link?",
                    Some("https://example.com"),
                    &[PromptButton::ok("Open"), PromptButton::cancel("Cancel")],
                    cx,
                )
            })
            .unwrap();
        vcx.run_until_parked();
        vcx.simulate_keystrokes("enter");
        vcx.run_until_parked();
        assert_eq!(rx_confirm.await, Ok(0));
    }
}
