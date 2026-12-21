use gpui::{Context, Window};
#[cfg(not(target_os = "macos"))]
use gpui::{MouseButton, div, prelude::*};

#[cfg(not(target_os = "macos"))]
use crate::app_state::sp;

use crate::i18n::tr;
use crate::shell::SessionKind;
use crate::terminal_view::TermTab;

use super::TermWindow;

#[derive(Clone)]
pub(super) enum CloseConfirm {
    Tab(u64),
    Window,
}

fn tab_process_label(tab: &TermTab) -> String {
    if !tab.session_state.command_line.is_empty() {
        tab.session_state.command_line.clone()
    } else {
        tab.title.clone()
    }
}

impl TermWindow {
    fn close_confirm_details(
        &self,
        confirm: &CloseConfirm,
        cx: &gpui::App,
    ) -> (&'static str, Vec<usize>) {
        match confirm {
            CloseConfirm::Tab(tab_id) => (
                tr("Close Tab?"),
                self.tabs
                    .iter()
                    .position(|t| t.read(cx).id == *tab_id)
                    .into_iter()
                    .collect(),
            ),
            CloseConfirm::Window => (
                tr("Close Window?"),
                self.tabs
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| {
                        self.all_panes_for_tab(t, cx)
                            .iter()
                            .any(|p| p.read(cx).session_state.kind != SessionKind::Idle)
                    })
                    .map(|(i, _)| i)
                    .collect(),
            ),
        }
    }

    pub(super) fn present_close_confirm(
        &mut self,
        confirm: CloseConfirm,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.close_confirm.is_some() {
            return;
        }
        self.dismiss_main_menu(cx);
        self.customize = None;

        #[cfg(target_os = "macos")]
        {
            self.show_native_close_confirm(confirm, window, cx);
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = window;
            self.close_confirm = Some(confirm);
            cx.notify();
        }
    }

    pub(super) fn finish_close_confirm(
        &mut self,
        confirmed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let action = self.close_confirm.take();
        if !confirmed {
            self.focus_active_terminal(window, cx);
            cx.notify();
            return;
        }
        match action {
            Some(CloseConfirm::Tab(tab_id)) => {
                if let Some(idx) = self.tabs.iter().position(|t| t.read(cx).id == tab_id) {
                    self.finalize_close_tab(idx, window, cx);
                }
            }
            Some(CloseConfirm::Window) => {
                self.force_close = true;
                self.record_all_tabs(cx);
                self.hangup_all_tabs(cx);
                window.remove_window();
            }
            None => {}
        }
    }

    #[cfg(target_os = "macos")]
    fn show_native_close_confirm(
        &mut self,
        confirm: CloseConfirm,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use block2::RcBlock;
        use objc2::MainThreadMarker;
        use objc2::rc::Retained;
        use objc2_app_kit::{
            NSAlert, NSAlertFirstButtonReturn, NSAlertStyle, NSModalResponse, NSView,
        };
        use objc2_foundation::NSString;
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};

        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let Ok(handle) = window.window_handle() else {
            return;
        };
        let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
            return;
        };
        // SAFETY: GPUI's AppKitWindowHandle.ns_view points to a valid NSView on the main thread.
        let Some(ns_view) = (unsafe { Retained::retain(appkit.ns_view.as_ptr().cast::<NSView>()) })
        else {
            return;
        };

        let (heading, busy_indices) = self.close_confirm_details(&confirm, cx);
        let processes: Vec<String> = busy_indices
            .iter()
            .filter_map(|&idx| self.tabs.get(idx).map(|t| tab_process_label(t.read(cx))))
            .collect();

        let summary = tr("Some processes are still running.");
        let informative = if processes.is_empty() {
            summary.to_string()
        } else {
            const MAX_SHOWN: usize = 8;
            let mut lines: Vec<String> = processes
                .iter()
                .take(MAX_SHOWN)
                .map(|p| format!("• {p}"))
                .collect();
            if processes.len() > MAX_SHOWN {
                lines.push(format!("• +{}", processes.len() - MAX_SHOWN));
            }
            format!("{summary}\n\n{}", lines.join("\n"))
        };

        let alert = NSAlert::new(mtm);
        alert.setAlertStyle(NSAlertStyle::Warning);
        alert.setMessageText(&NSString::from_str(heading));
        alert.setInformativeText(&NSString::from_str(&informative));

        let close_btn = alert.addButtonWithTitle(&NSString::from_str(tr("_Close")));
        close_btn.setHasDestructiveAction(true);

        let cancel_btn = alert.addButtonWithTitle(&NSString::from_str(tr("_Cancel")));
        cancel_btn.setKeyEquivalent(&NSString::from_str("\u{1b}"));

        self.close_confirm = Some(confirm);

        let Some(ns_window) = ns_view.window() else {
            let response = alert.runModal();
            self.finish_close_confirm(response == NSAlertFirstButtonReturn, window, cx);
            return;
        };

        let (tx, rx) = async_channel::bounded::<NSModalResponse>(1);
        let block = RcBlock::new(move |response: NSModalResponse| {
            let _ = tx.try_send(response);
        });
        alert.beginSheetModalForWindow_completionHandler(&ns_window, Some(&block));

        let entity = cx.entity();
        window
            .spawn(cx, async move |async_win| {
                // Keep `alert` alive for the full lifetime of the sheet.
                let _alert = alert;
                let Ok(response) = rx.recv().await else {
                    return;
                };
                drop(_alert);
                let confirmed = response == NSAlertFirstButtonReturn;
                let _ = async_win.update(|window, cx| {
                    entity.update(cx, |this, cx| {
                        this.finish_close_confirm(confirmed, window, cx);
                    });
                });
            })
            .detach();
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn render_close_confirm(
        &self,
        confirm: &CloseConfirm,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let bg = self.scheme.titlebar.to_hsla();
        let fg = self.scheme.titlebar_text.to_hsla();
        let muted = fg.opacity(0.65);
        let border = fg.opacity(0.16);
        let danger = self.scheme.admin.to_hsla();

        let (heading, busy_indices) = self.close_confirm_details(confirm, cx);

        div()
            .id("close-confirm-backdrop")
            .absolute()
            .inset_0()
            .bg(gpui::black().opacity(0.45))
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .w(sp(380.0))
                    .p_5()
                    .rounded_xl()
                    .bg(bg)
                    .border_1()
                    .border_color(border)
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_base()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(fg)
                            .child(heading),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(tr("Some processes are still running.")),
                    )
                    .child(
                        div()
                            .rounded_md()
                            .bg(self.scheme.background.to_hsla())
                            .border_1()
                            .border_color(border)
                            .overflow_hidden()
                            .children(busy_indices.iter().enumerate().filter_map(|(pos, &idx)| {
                                let tab = self.tabs.get(idx)?.read(cx);
                                let label = tab_process_label(tab);
                                let bar_col = tab
                                    .accent_color()
                                    .map(|(c, _)| c.to_hsla())
                                    .unwrap_or(self.scheme.remote.to_hsla());
                                Some(
                                    div()
                                        .px_3()
                                        .py_2()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .when(pos > 0, |d| d.border_t_1().border_color(border))
                                        .child(div().w(sp(3.0)).h(sp(16.0)).bg(bar_col))
                                        .child(
                                            div().text_xs().text_color(fg).truncate().child(label),
                                        ),
                                )
                            })),
                    )
                    .child(
                        div()
                            .mt_2()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                div()
                                    .id("confirm-cancel")
                                    .px_4()
                                    .py_1p5()
                                    .rounded_md()
                                    .bg(fg.opacity(0.10))
                                    .hover(|s| s.bg(fg.opacity(0.18)))
                                    .cursor_pointer()
                                    .text_xs()
                                    .text_color(fg)
                                    .child(tr("_Cancel"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.finish_close_confirm(false, window, cx);
                                    })),
                            )
                            .child(
                                div()
                                    .id("confirm-close")
                                    .px_4()
                                    .py_1p5()
                                    .rounded_md()
                                    .bg(danger)
                                    .cursor_pointer()
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(gpui::white())
                                    .child(tr("_Close"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.finish_close_confirm(true, window, cx);
                                    })),
                            ),
                    ),
            )
    }
}
