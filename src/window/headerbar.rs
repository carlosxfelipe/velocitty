use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, CursorStyle, Decorations, Hsla, MouseButton, ResizeEdge,
    SharedString, Stateful, Tiling, Window, WindowButton, div, prelude::*, px, svg,
};

use crate::app_state::{AppState, sp};
use crate::i18n::tr;
use crate::palette::{CustomColor, PaletteScheme};
use crate::shell::SessionKind;
use crate::terminal_view::AgentActivity;

use super::{TermWindow, ViewMode};

#[derive(Clone)]
pub(super) struct DraggedTab {
    pub(super) index: usize,
}

struct DragTabPreview {
    title: SharedString,
    pos: gpui::Point<gpui::Pixels>,
    _idx: usize,
}

impl Render for DragTabPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .pl(self.pos.x - px(60.0))
            .pt(self.pos.y - px(14.0))
            .child(
                div()
                    .w(sp(130.0))
                    .h(sp(28.0))
                    .px_2p5()
                    .rounded_md()
                    .bg(gpui::black().opacity(0.75))
                    .text_color(gpui::white())
                    .text_xs()
                    .flex()
                    .items_center()
                    .justify_center()
                    .shadow_md()
                    .child(self.title.clone()),
            )
    }
}

pub(crate) fn client_tiling(window: &Window) -> Option<Tiling> {
    match window.window_decorations() {
        Decorations::Client { tiling } if !window.is_fullscreen() && !window.is_maximized() => {
            Some(tiling)
        }
        _ => None,
    }
}

pub(crate) fn sync_linux_client_corners(window: &mut Window, tiling: Option<Tiling>) {
    #[cfg(target_os = "linux")]
    {
        window.set_client_inset(px(0.0));
        let corner_r = if tiling.is_some() { px(12.0) } else { px(0.0) };
        window.set_client_corner_radii(gpui::Corners::all(corner_r));
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (window, tiling);
}

pub(crate) fn apply_csd_border_and_radii(
    d: Stateful<gpui::Div>,
    tiling: Tiling,
    border_col: Hsla,
) -> Stateful<gpui::Div> {
    let r = px(12.0);
    d.border_color(border_col)
        .when(!tiling.top, |d| d.border_t_1())
        .when(!tiling.bottom, |d| d.border_b_1())
        .when(!tiling.left, |d| d.border_l_1())
        .when(!tiling.right, |d| d.border_r_1())
        .when(!tiling.top && !tiling.left, |d| d.rounded_tl(r))
        .when(!tiling.top && !tiling.right, |d| d.rounded_tr(r))
        .when(!tiling.bottom && !tiling.left, |d| d.rounded_bl(r))
        .when(!tiling.bottom && !tiling.right, |d| d.rounded_br(r))
}

pub(crate) fn render_csd_drag_layer(id: &'static str) -> AnyElement {
    div()
        .id(id)
        .absolute()
        .inset_0()
        .on_mouse_down(MouseButton::Left, |event, window, _| {
            if event.click_count == 2 {
                window.zoom_window();
            } else {
                window.start_window_move();
            }
        })
        .on_mouse_down(MouseButton::Right, |event, window, _| {
            window.show_window_menu(event.position);
        })
        .into_any_element()
}

pub(crate) fn render_window_control_buttons(
    buttons: &[Option<WindowButton>],
    header_fg: Hsla,
    window: &Window,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
) -> Vec<AnyElement> {
    let controls = window.window_controls();
    let is_maximized = window.is_maximized();
    let close_cb = Rc::new(on_close);
    let win_btn = |id: &'static str, icon_path: &'static str| {
        div()
            .id(id)
            .occlude()
            .h(sp(28.0))
            .w(sp(28.0))
            .rounded_md()
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .hover(|s| s.bg(header_fg.opacity(0.14)))
            .child(svg().path(icon_path).size(sp(15.0)).text_color(header_fg))
    };
    let mut out = Vec::new();

    for btn in buttons.iter().flatten() {
        match btn {
            WindowButton::Minimize => {
                if !controls.minimize || !window.is_minimizable() {
                    continue;
                }
                out.push(
                    win_btn("win-ctrl-minimize", "icons/window-minimize.svg")
                        .on_click(|_, window, _| {
                            window.minimize_window();
                        })
                        .into_any_element(),
                );
            }
            WindowButton::Maximize => {
                if !controls.maximize || !window.is_resizable() {
                    continue;
                }
                let icon = if is_maximized {
                    "icons/window-restore.svg"
                } else {
                    "icons/window-maximize.svg"
                };
                out.push(
                    win_btn("win-ctrl-maximize", icon)
                        .on_click(|_, window, _| {
                            window.zoom_window();
                        })
                        .into_any_element(),
                );
            }
            WindowButton::Close => {
                let close_cb = close_cb.clone();
                out.push(
                    win_btn("win-ctrl-close", "icons/close.svg")
                        .on_click(move |_, window, cx| {
                            close_cb(window, cx);
                        })
                        .into_any_element(),
                );
            }
        }
    }
    out
}

pub(crate) fn render_resize_handles(tiling: Tiling) -> Vec<AnyElement> {
    let edge_size = px(4.0);
    let corner_size = px(8.0);

    let make_handle = |id: &'static str, edge: ResizeEdge, cursor: CursorStyle| {
        div()
            .id(id)
            .occlude()
            .absolute()
            .cursor(cursor)
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                window.start_window_resize(edge);
            })
    };

    let mut handles = Vec::new();
    if !tiling.top {
        handles.push(
            make_handle("win-resize-top", ResizeEdge::Top, CursorStyle::ResizeUpDown)
                .top_0()
                .left(corner_size)
                .right(corner_size)
                .h(edge_size)
                .into_any_element(),
        );
    }
    if !tiling.bottom {
        handles.push(
            make_handle(
                "win-resize-bottom",
                ResizeEdge::Bottom,
                CursorStyle::ResizeUpDown,
            )
            .bottom_0()
            .left(corner_size)
            .right(corner_size)
            .h(edge_size)
            .into_any_element(),
        );
    }
    if !tiling.left {
        handles.push(
            make_handle(
                "win-resize-left",
                ResizeEdge::Left,
                CursorStyle::ResizeLeftRight,
            )
            .left_0()
            .top(corner_size)
            .bottom(corner_size)
            .w(edge_size)
            .into_any_element(),
        );
    }
    if !tiling.right {
        handles.push(
            make_handle(
                "win-resize-right",
                ResizeEdge::Right,
                CursorStyle::ResizeLeftRight,
            )
            .right_0()
            .top(corner_size)
            .bottom(corner_size)
            .w(edge_size)
            .into_any_element(),
        );
    }
    if !tiling.top && !tiling.left {
        handles.push(
            make_handle(
                "win-resize-top-left",
                ResizeEdge::TopLeft,
                CursorStyle::ResizeUpLeftDownRight,
            )
            .top_0()
            .left_0()
            .w(corner_size)
            .h(corner_size)
            .into_any_element(),
        );
    }
    if !tiling.top && !tiling.right {
        handles.push(
            make_handle(
                "win-resize-top-right",
                ResizeEdge::TopRight,
                CursorStyle::ResizeUpRightDownLeft,
            )
            .top_0()
            .right_0()
            .w(corner_size)
            .h(corner_size)
            .into_any_element(),
        );
    }
    if !tiling.bottom && !tiling.left {
        handles.push(
            make_handle(
                "win-resize-bottom-left",
                ResizeEdge::BottomLeft,
                CursorStyle::ResizeUpRightDownLeft,
            )
            .bottom_0()
            .left_0()
            .w(corner_size)
            .h(corner_size)
            .into_any_element(),
        );
    }
    if !tiling.bottom && !tiling.right {
        handles.push(
            make_handle(
                "win-resize-bottom-right",
                ResizeEdge::BottomRight,
                CursorStyle::ResizeUpLeftDownRight,
            )
            .bottom_0()
            .right_0()
            .w(corner_size)
            .h(corner_size)
            .into_any_element(),
        );
    }
    handles
}

pub(super) fn activity_color(scheme: &PaletteScheme, activity: AgentActivity) -> Option<Hsla> {
    match activity {
        AgentActivity::Working => Some(scheme.custom_color(CustomColor::Blue).0.to_hsla()),
        AgentActivity::Waiting => Some(scheme.custom_color(CustomColor::Yellow).0.to_hsla()),
        AgentActivity::Done => Some(scheme.custom_color(CustomColor::Green).0.to_hsla()),
        AgentActivity::Error => Some(scheme.custom_color(CustomColor::Red).0.to_hsla()),
        AgentActivity::Idle => None,
    }
}

impl TermWindow {
    pub(super) fn render_headerbar(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active_tab = self.active_focused_pane(cx).map(|t| t.read(cx));
        let (base_bg, base_fg) = if self.view_mode == ViewMode::Terminal {
            active_tab
                .and_then(|t| t.accent_color())
                .unwrap_or((self.scheme.titlebar, self.scheme.titlebar_text))
        } else {
            (self.scheme.overview_bg, self.scheme.foreground)
        };
        let header_opacity = cx.global::<AppState>().settings.effective_header_opacity();
        let header_bg = base_bg.to_rgba(header_opacity);
        let header_fg = base_fg.to_hsla();
        let is_running = self.view_mode == ViewMode::Terminal
            && active_tab.is_some_and(|t| t.is_running_highlighted());
        let wash = self.scheme.active_wash();

        let title: SharedString = match self.view_mode {
            ViewMode::Terminal => active_tab
                .map(|t| t.window_title.clone())
                .unwrap_or_else(|| tr("Terminal").into())
                .into(),
            ViewMode::Overview => tr("View All Tabs").into(),
            ViewMode::CustomTabs => tr("Custom Tabs").into(),
        };

        let session_badge = if self.view_mode == ViewMode::Terminal {
            active_tab.and_then(|t| match t.session_state.kind {
                SessionKind::Remote => Some("SSH"),
                SessionKind::Admin => Some("ROOT"),
                _ => None,
            })
        } else {
            None
        };
        let activity_badge = if self.view_mode == ViewMode::Terminal {
            active_tab.and_then(|t| {
                let activity = t.displayed_activity();
                let color = activity_color(&self.scheme, activity)?;
                let key = activity.label_key()?;
                Some((color, tr(key)))
            })
        } else {
            None
        };

        let (show_sidebar_toggle, sidebar_open) = {
            let s = &cx.global::<AppState>().settings;
            (
                s.ai_enabled && s.ai_sidebar_enabled,
                self.projects_sidebar.open,
            )
        };
        let has_custom_tabs = !cx.global::<AppState>().custom_tabs.entries.is_empty();
        let is_mac = cfg!(target_os = "macos");
        let hdr_btn_size = sp(if is_mac { 32.0 } else { 30.0 });
        let hdr_icon_size = sp(if is_mac { 20.0 } else { 18.0 });
        let tab_count = self.tabs.len();
        let tab_count_label = if tab_count >= 100 {
            "99+".to_string()
        } else {
            format!("{tab_count}")
        };
        let tab_count_font_size = if tab_count >= 100 {
            sp(if is_mac { 8.5 } else { 7.5 })
        } else if tab_count >= 10 {
            sp(if is_mac { 9.5 } else { 8.5 })
        } else {
            sp(if is_mac { 11.5 } else { 10.5 })
        };
        let tab_count_line_height = sp(if is_mac { 12.0 } else { 11.0 });
        let is_fullscreen = window.is_fullscreen();
        let is_client_decorated = matches!(window.window_decorations(), Decorations::Client { .. });
        let button_layout = if is_client_decorated && !is_fullscreen {
            cx.button_layout()
        } else {
            None
        };
        let close_entity = cx.entity().downgrade();
        let make_win_buttons = |buttons: &[Option<WindowButton>]| {
            let close_entity = close_entity.clone();
            render_window_control_buttons(buttons, header_fg, window, move |window, cx| {
                let allow = close_entity
                    .update(cx, |this, cx| this.handle_window_close_request(window, cx))
                    .unwrap_or(true);
                if allow {
                    window.remove_window();
                }
            })
        };
        let left_win_buttons = button_layout
            .as_ref()
            .map(|l| make_win_buttons(&l.left))
            .unwrap_or_default();
        let right_win_buttons = button_layout
            .as_ref()
            .map(|l| make_win_buttons(&l.right))
            .unwrap_or_default();
        let left_pad = if is_mac && !is_fullscreen {
            gpui::DefiniteLength::from(px(78.0))
        } else {
            gpui::DefiniteLength::from(sp(10.0))
        };

        let icon_btn = |id: &'static str, icon_path: &'static str| {
            div()
                .id(id)
                .occlude()
                .h(hdr_btn_size)
                .w(hdr_btn_size)
                .rounded_md()
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .hover(|s| s.bg(header_fg.opacity(0.14)))
                .child(
                    svg()
                        .path(icon_path)
                        .size(hdr_icon_size)
                        .text_color(header_fg),
                )
        };

        let (hdr_tl, hdr_tr) = match window.window_decorations() {
            Decorations::Client { tiling } if !is_fullscreen && !window.is_maximized() => {
                let r = px(12.0);
                (
                    if !tiling.top && !tiling.left {
                        r
                    } else {
                        px(0.0)
                    },
                    if !tiling.top && !tiling.right {
                        r
                    } else {
                        px(0.0)
                    },
                )
            }
            _ => (px(0.0), px(0.0)),
        };

        div()
            .id("headerbar")
            .w_full()
            .h(sp(40.0))
            .relative()
            .bg(header_bg)
            .rounded_tl(hdr_tl)
            .rounded_tr(hdr_tr)
            .border_b_1()
            .border_color(header_fg.opacity(0.10))
            .flex()
            .items_center()
            .justify_between()
            .pl(left_pad)
            .pr_2p5()
            .when(is_running, |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded_tl(hdr_tl)
                        .rounded_tr(hdr_tr)
                        .bg(wash),
                )
            })
            .when(self.bell_flash, |d| {
                d.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded_tl(hdr_tl)
                        .rounded_tr(hdr_tr)
                        .bg(wash),
                )
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded_tl(hdr_tl)
                        .rounded_tr(hdr_tr)
                        .bg(wash),
                )
            })
            .when(is_client_decorated, |d| {
                d.child(render_csd_drag_layer("hdr-drag-bg"))
            })
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap_1()
                    .when(!left_win_buttons.is_empty(), |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_0p5()
                                .mr_1()
                                .children(left_win_buttons),
                        )
                    })
                    .when(self.view_mode != ViewMode::Terminal, |d| {
                        d.child(icon_btn("hdr-back", "icons/back.svg").on_click(cx.listener(
                            |this, _, window, cx| {
                                this.view_mode = ViewMode::Terminal;
                                this.focus_active_terminal(window, cx);
                                cx.notify();
                            },
                        )))
                    })
                    .child(
                        icon_btn("hdr-new-tab", "icons/tab-new.svg").on_click(cx.listener(
                            |this, _, window, cx| {
                                this.new_tab(None, None, None, false, window, cx);
                            },
                        )),
                    )
                    .when(show_sidebar_toggle, |d| {
                        d.child(
                            icon_btn("hdr-projects-sidebar", "icons/sidebar.svg")
                                .when(sidebar_open, |b| b.bg(header_fg.opacity(0.18)))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.toggle_projects_sidebar(window, cx);
                                })),
                        )
                    })
                    .when(has_custom_tabs, |d| {
                        d.child(
                            icon_btn("hdr-custom-tabs", "icons/bookmarks.svg")
                                .when(self.view_mode == ViewMode::CustomTabs, |b| {
                                    b.bg(header_fg.opacity(0.18))
                                })
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.toggle_custom_tabs(window, cx);
                                })),
                        )
                    }),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .px_3()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .overflow_hidden()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(header_fg)
                            .truncate()
                            .child(title),
                    )
                    .when_some(session_badge, |d, badge| {
                        d.child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded_sm()
                                .bg(header_fg.opacity(0.18))
                                .text_xs()
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(header_fg)
                                .child(badge),
                        )
                    })
                    .when_some(activity_badge, |d, (dot_col, label)| {
                        d.child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded_full()
                                .bg(header_fg.opacity(0.12))
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(div().w(sp(6.0)).h(sp(6.0)).rounded_full().bg(dot_col))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .text_color(header_fg)
                                        .child(label),
                                ),
                        )
                    }),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .id("hdr-overview")
                            .occlude()
                            .h(hdr_btn_size)
                            .w(hdr_btn_size)
                            .rounded_md()
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(self.view_mode == ViewMode::Overview, |b| {
                                b.bg(header_fg.opacity(0.18))
                            })
                            .hover(|s| s.bg(header_fg.opacity(0.14)))
                            .child(
                                div()
                                    .relative()
                                    .size(hdr_icon_size)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        svg()
                                            .path("icons/overview.svg")
                                            .size(hdr_icon_size)
                                            .text_color(header_fg),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .inset_0()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(tab_count_font_size)
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .line_height(tab_count_line_height)
                                            .text_color(header_fg)
                                            .child(tab_count_label),
                                    ),
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_overview(window, cx);
                            })),
                    )
                    .child({
                        let btn = icon_btn("hdr-menu", "icons/menu.svg");
                        #[cfg(target_os = "macos")]
                        let btn = btn
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.menu_open = false;
                                this.customize = None;
                                let anchor_x = window.viewport_size().width - px(10.0);
                                this.open_native_main_menu(
                                    gpui::point(anchor_x, px(42.0)),
                                    window,
                                    cx,
                                );
                            }));
                        #[cfg(not(target_os = "macos"))]
                        let btn = btn.on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                cx.stop_propagation();
                                this.customize = None;
                                let anchor_x = window.viewport_size().width - px(10.0);
                                this.toggle_desktop_main_menu(
                                    gpui::point(anchor_x, px(42.0)),
                                    window,
                                    cx,
                                );
                            }),
                        );
                        btn
                    })
                    .when(is_fullscreen, |d| {
                        d.child(
                            icon_btn("hdr-unfullscreen", "icons/fullscreen-exit.svg").on_click(
                                cx.listener(|_, _, window, _| {
                                    window.toggle_fullscreen();
                                }),
                            ),
                        )
                    })
                    .when(!right_win_buttons.is_empty(), |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_0p5()
                                .ml_1()
                                .children(right_win_buttons),
                        )
                    }),
            )
    }

    pub(super) fn render_tab_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (window_blur, window_opacity, header_opacity) = {
            let s = &cx.global::<AppState>().settings;
            (
                s.window_blur,
                s.effective_window_opacity(),
                s.effective_header_opacity(),
            )
        };
        let tb = self.scheme.titlebar.to_rgba(header_opacity);
        let tf = self.scheme.titlebar_text.to_hsla();
        let wash = self.scheme.active_wash();

        div()
            .id("tab-bar")
            .w_full()
            .h(sp(32.0))
            .when(!window_blur, |d| d.bg(tb))
            .flex()
            .items_stretch()
            .overflow_hidden()
            .children(self.tabs.iter().enumerate().map(|(idx, entity)| {
                let tab = entity.read(cx);
                let tab_id = tab.id;
                let active = idx == self.active_index;
                let panes = self.all_panes_for_tab(entity, cx);
                let pane_count = panes.len();
                let title_text = if active {
                    self.active_focused_pane(cx)
                        .map(|p| p.read(cx).title.clone())
                        .unwrap_or_else(|| tab.title.clone())
                } else {
                    tab.title.clone()
                };
                let title: SharedString = title_text.clone().into();
                let startup = tab.startup;
                let activity_dot =
                    activity_color(&self.scheme, self.tab_aggregated_activity(entity, cx));
                let attention = panes.iter().any(|p| p.read(cx).needs_attention);
                let status_dot =
                    activity_dot.or_else(|| attention.then(|| self.scheme.remote.to_hsla()));
                let accent = tab.accent_color().map(|(bg, _)| bg.to_hsla());
                let running = panes.iter().any(|p| p.read(cx).is_running_highlighted());
                let drag_info = DraggedTab { index: idx };

                let tab_base = if active {
                    self.scheme.background
                } else {
                    self.scheme.titlebar
                };
                let tab_alpha = if active {
                    window_opacity
                } else {
                    header_opacity
                };
                let tab_bg = tab_base.to_rgba(tab_alpha);
                let tab_hover_bg = tab_base
                    .mix(self.scheme.titlebar_text, 0.92)
                    .to_rgba(tab_alpha);

                div()
                    .id(("tab-item", tab_id))
                    .flex_1()
                    .min_w(sp(90.0))
                    .relative()
                    .px_2p5()
                    .cursor_pointer()
                    .bg(tab_bg)
                    .hover(move |s| s.bg(tab_hover_bg))
                    .border_b_1()
                    .border_r_1()
                    .border_color(tf.opacity(0.10))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_1p5()
                    .when(running, |d| d.child(div().absolute().inset_0().bg(wash)))
                    .when_some(accent, |d, col| {
                        d.child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .bottom_0()
                                .h(sp(3.0))
                                .bg(col),
                        )
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select_tab(idx, window, cx);
                    }))
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |this, _, window, cx| {
                            this.request_close_tab(idx, window, cx);
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, _, window, cx| {
                            this.open_customize_for_tab(tab_id, window, cx);
                        }),
                    )
                    .on_drag(drag_info, move |info, pos, _, cx| {
                        let label = title.clone();
                        cx.new(move |_| DragTabPreview {
                            title: label,
                            pos,
                            _idx: info.index,
                        })
                    })
                    .on_drop(cx.listener(move |this, dragged: &DraggedTab, _, cx| {
                        this.move_tab(dragged.index, idx, cx);
                    }))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap_1p5()
                            .overflow_hidden()
                            .when_some(status_dot, |d, dot_col| {
                                d.child(
                                    div()
                                        .w(sp(6.0))
                                        .h(sp(6.0))
                                        .rounded_full()
                                        .flex_shrink_0()
                                        .bg(dot_col),
                                )
                            })
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(if active {
                                        self.scheme.foreground.to_hsla()
                                    } else {
                                        tf.opacity(0.8)
                                    })
                                    .font_weight(if startup {
                                        gpui::FontWeight::BOLD
                                    } else {
                                        gpui::FontWeight::NORMAL
                                    })
                                    .truncate()
                                    .child(title_text),
                            )
                            .when(pane_count > 1, |d| {
                                d.child(
                                    div()
                                        .px_1()
                                        .rounded_sm()
                                        .bg(tf.opacity(0.14))
                                        .text_size(sp(10.0))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(tf.opacity(0.85))
                                        .flex_shrink_0()
                                        .child(format!("{pane_count}")),
                                )
                            }),
                    )
                    .child(
                        div()
                            .id(("tab-close", tab_id))
                            .relative()
                            .w(sp(18.0))
                            .h(sp(18.0))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .hover(|s| s.bg(tf.opacity(0.18)))
                            .child(svg().path("icons/close.svg").size(sp(11.0)).text_color(tf))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.request_close_tab(idx, window, cx);
                            })),
                    )
            }))
    }
}
