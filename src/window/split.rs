use gpui::{
    AnyElement, Context, CursorStyle, Decorations, Entity, MouseButton, Pixels, Window, div,
    prelude::*, px,
};

use crate::app_state::{
    AppState, notify_all_windows_custom_tabs, reattach_tab_to_main_window, sp,
    spawn_detached_tty_window, ui_scale,
};
use crate::i18n::tr;
use crate::split_pane::{PaneDirection, SplitAxis, SplitNode, TabSplitState};
use crate::terminal_view::{AgentActivity, TermTab};

use super::headerbar::DraggedTab;
use super::{TermWindow, ViewMode};

#[derive(Clone)]
pub(super) struct SplitResizeDrag {
    pub(super) primary_id: u64,
    pub(super) path: Vec<bool>,
    pub(super) axis: SplitAxis,
    pub(super) start_pos: f32,
    pub(super) start_ratio: f32,
    pub(super) container_extent: f32,
}

fn activity_priority(activity: AgentActivity) -> u8 {
    match activity {
        AgentActivity::Error => 4,
        AgentActivity::Waiting => 3,
        AgentActivity::Working => 2,
        AgentActivity::Done => 1,
        AgentActivity::Idle => 0,
    }
}

#[cfg(target_os = "macos")]
fn macos_window_corner_radius() -> f32 {
    use std::ffi::CStr;
    use std::sync::OnceLock;

    static RADIUS: OnceLock<f32> = OnceLock::new();
    *RADIUS.get_or_init(|| {
        let mut buf = [0u8; 32];
        let mut len = buf.len();
        // SAFETY: sysctlbyname reads the null-terminated OS version string into `buf`.
        let rc = unsafe {
            libc::sysctlbyname(
                c"kern.osproductversion".as_ptr(),
                buf.as_mut_ptr().cast(),
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        };
        let major = if rc == 0 {
            CStr::from_bytes_until_nul(&buf)
                .ok()
                .and_then(|s| s.to_str().ok())
                .and_then(|s| s.split('.').next())
                .and_then(|m| m.parse::<u32>().ok())
                .unwrap_or(0)
        } else {
            0
        };
        if major >= 26 { 16.0 } else { 10.0 }
    })
}

fn window_bottom_corner_radii(window: &Window, show_sidebar: bool) -> (Pixels, Pixels) {
    if window.is_fullscreen() || window.is_maximized() {
        return (px(0.0), px(0.0));
    }
    match window.window_decorations() {
        Decorations::Client { tiling } => {
            let r = px(11.0);
            let bl = if !show_sidebar && !tiling.bottom && !tiling.left {
                r
            } else {
                px(0.0)
            };
            let br = if !tiling.bottom && !tiling.right {
                r
            } else {
                px(0.0)
            };
            (bl, br)
        }
        _ => {
            #[cfg(target_os = "macos")]
            {
                let r = px(macos_window_corner_radius());
                let bl = if show_sidebar { px(0.0) } else { r };
                (bl, r)
            }
            #[cfg(not(target_os = "macos"))]
            {
                let _ = show_sidebar;
                (px(0.0), px(0.0))
            }
        }
    }
}

impl TermWindow {
    pub(super) fn pane_count_for_tab(&self, tab_id: u64) -> usize {
        self.tab_splits
            .get(&tab_id)
            .map_or(1, |s| s.root.pane_count())
    }

    pub(super) fn all_panes_for_tab(
        &self,
        primary: &Entity<TermTab>,
        cx: &gpui::App,
    ) -> Vec<Entity<TermTab>> {
        let id = primary.read(cx).id;
        if let Some(split) = self.tab_splits.get(&id) {
            let mut out = Vec::new();
            split.root.collect_leaves(&mut out);
            out
        } else {
            vec![primary.clone()]
        }
    }

    pub(super) fn tab_aggregated_activity(
        &self,
        primary: &Entity<TermTab>,
        cx: &gpui::App,
    ) -> AgentActivity {
        let mut best = AgentActivity::Idle;
        for pane in self.all_panes_for_tab(primary, cx) {
            let act = pane.read(cx).displayed_activity();
            if activity_priority(act) > activity_priority(best) {
                best = act;
            }
        }
        best
    }

    pub(super) fn active_focused_pane(&self, cx: &gpui::App) -> Option<&Entity<TermTab>> {
        let primary = self.current_tab()?;
        let primary_id = primary.read(cx).id;
        if let Some(split) = self.tab_splits.get(&primary_id)
            && let Some(leaf) = split
                .root
                .find_by(&|t| t.read(cx).id == split.focused_pane_id)
        {
            return Some(leaf);
        }
        Some(primary)
    }

    pub(super) fn tab_index_for_pane(&self, pane_id: u64, cx: &gpui::App) -> Option<usize> {
        self.tabs.iter().position(|primary| {
            let pid = primary.read(cx).id;
            if pid == pane_id {
                return true;
            }
            self.tab_splits
                .get(&pid)
                .is_some_and(|s| s.root.find_by(&|t| t.read(cx).id == pane_id).is_some())
        })
    }

    pub(super) fn split_active_pane(
        &mut self,
        axis: SplitAxis,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab_idx = self.active_index;
        let Some(primary) = self.tabs.get(tab_idx).cloned() else {
            return;
        };
        let primary_id = primary.read(cx).id;
        let target_pane = self.active_focused_pane(cx).cloned().unwrap_or(primary);
        let (target_id, cwd) = {
            let t = target_pane.read(cx);
            (t.id, t.current_directory().to_string_lossy().into_owned())
        };

        let (pane_id, settings) = {
            let state = cx.global_mut::<AppState>();
            (state.alloc_tab_id(), state.settings.clone())
        };
        let scheme = self.scheme.clone();
        let new_pane = cx.new(|cx| {
            TermTab::new(pane_id, settings, scheme, None, Some(&cwd), None, None, cx)
                .expect("failed to create split pane")
        });
        let sub = cx.subscribe_in(&new_pane, window, move |this, entity, event, window, cx| {
            this.on_tab_event(entity, event, window, cx);
        });
        self.tab_subscriptions.push((pane_id, sub));

        let split = self
            .tab_splits
            .entry(primary_id)
            .or_insert_with(|| TabSplitState {
                root: SplitNode::Leaf(target_pane),
                focused_pane_id: target_id,
            });
        split
            .root
            .split_leaf(&|p| p.read(cx).id == target_id, axis, new_pane);
        split.focused_pane_id = pane_id;

        self.view_mode = ViewMode::Terminal;
        self.focus_active_terminal(window, cx);
        self.update_window_title(window, cx);
        cx.notify();
    }

    pub(super) fn close_pane_by_id(
        &mut self,
        pane_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(tab_idx) = self.tab_index_for_pane(pane_id, cx) else {
            return false;
        };
        let primary_id = self.tabs[tab_idx].read(cx).id;
        let Some(split) = self.tab_splits.remove(&primary_id) else {
            return false;
        };
        if split.root.pane_count() <= 1 {
            self.tab_splits.insert(primary_id, split);
            return false;
        }
        let Some(removed) = split.root.find_by(&|p| p.read(cx).id == pane_id).cloned() else {
            self.tab_splits.insert(primary_id, split);
            return false;
        };

        let focused_pane_id = split.focused_pane_id;
        let (remaining, removed_ok) = split.root.remove_leaf(&|p| p.read(cx).id == pane_id);
        let Some(new_root) = remaining.filter(|_| removed_ok) else {
            return false;
        };

        self.tab_subscriptions.retain(|(id, _)| *id != pane_id);
        self.sync_entity_to_ai_sessions(&removed, cx);

        let entry_id_and_snap = removed.update(cx, |t, _| {
            t.closing = true;
            t.cleanup_hook_status();
            let eid = t.custom_entry_id.take();
            let snap = eid.map(|_| t.snapshot());
            t.backend.hangup();
            (eid, snap)
        });
        if let (Some(eid), Some(snap)) = entry_id_and_snap {
            cx.global_mut::<AppState>()
                .custom_tabs
                .close(Some(eid), snap);
            notify_all_windows_custom_tabs(cx);
        }

        if let Some(cust) = &self.customize
            && cust.tab_id == pane_id
        {
            self.customize = None;
        }

        let next_primary = new_root.first_leaf().clone();
        let next_primary_id = next_primary.read(cx).id;
        let next_focus_id = if focused_pane_id != pane_id
            && new_root
                .find_by(&|p| p.read(cx).id == focused_pane_id)
                .is_some()
        {
            focused_pane_id
        } else {
            next_primary_id
        };
        self.tabs[tab_idx] = next_primary;

        if new_root.pane_count() > 1 {
            self.tab_splits.insert(
                next_primary_id,
                TabSplitState {
                    root: new_root,
                    focused_pane_id: next_focus_id,
                },
            );
        }

        if tab_idx == self.active_index {
            self.focus_active_terminal(window, cx);
            self.update_window_title(window, cx);
        }
        cx.notify();
        true
    }

    pub(super) fn focus_pane_in_direction(
        &mut self,
        dir: PaneDirection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(primary_id) = self.current_tab().map(|t| t.read(cx).id) else {
            return;
        };
        let Some(target_id) = self.tab_splits.get(&primary_id).and_then(|s| {
            s.root
                .neighbor_in_direction(&|p| p.read(cx).id == s.focused_pane_id, dir)
                .map(|p| p.read(cx).id)
        }) else {
            return;
        };
        if let Some(split) = self.tab_splits.get_mut(&primary_id) {
            split.focused_pane_id = target_id;
        }
        if let Some(pane) = self.active_focused_pane(cx).cloned() {
            pane.update(cx, |t, _| t.needs_attention = false);
        }
        self.focus_active_terminal(window, cx);
        self.update_window_title(window, cx);
        cx.notify();
    }

    pub(super) fn cycle_split_pane(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(primary_id) = self.current_tab().map(|t| t.read(cx).id) else {
            return;
        };
        let Some(next_id) = self.tab_splits.get(&primary_id).and_then(|s| {
            s.root
                .cycle_pane(&|p| p.read(cx).id == s.focused_pane_id, forward)
                .map(|p| p.read(cx).id)
        }) else {
            return;
        };
        if let Some(split) = self.tab_splits.get_mut(&primary_id) {
            split.focused_pane_id = next_id;
        }
        if let Some(pane) = self.active_focused_pane(cx).cloned() {
            pane.update(cx, |t, _| t.needs_attention = false);
        }
        self.focus_active_terminal(window, cx);
        self.update_window_title(window, cx);
        cx.notify();
    }

    pub(super) fn close_active_pane_or_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.view_mode == ViewMode::Terminal
            && let Some(primary) = self.current_tab()
            && self.pane_count_for_tab(primary.read(cx).id) > 1
            && let Some(pane) = self.active_focused_pane(cx).cloned()
        {
            self.close_pane_by_id(pane.read(cx).id, window, cx);
            return;
        }
        self.request_close_tab(self.active_index, window, cx);
    }

    pub(super) fn drop_tab_onto_canvas(
        &mut self,
        dragged_idx: usize,
        zone: PaneDirection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if dragged_idx >= self.tabs.len() {
            return;
        }
        let axis = match zone {
            PaneDirection::Left | PaneDirection::Right => SplitAxis::Vertical,
            PaneDirection::Up | PaneDirection::Down => SplitAxis::Horizontal,
        };
        let dragged_first = matches!(zone, PaneDirection::Left | PaneDirection::Up);

        if self.tabs.len() <= 1 {
            let primary = self.tabs[dragged_idx].clone();
            let primary_id = primary.read(cx).id;
            let cwd = self
                .active_focused_pane(cx)
                .unwrap_or(&primary)
                .read(cx)
                .current_directory()
                .to_string_lossy()
                .into_owned();

            let (pane_id, settings) = {
                let state = cx.global_mut::<AppState>();
                (state.alloc_tab_id(), state.settings.clone())
            };
            let scheme = self.scheme.clone();
            let new_pane = cx.new(|cx| {
                TermTab::new(pane_id, settings, scheme, None, Some(&cwd), None, None, cx)
                    .expect("failed to create companion split pane")
            });
            let sub = cx.subscribe_in(&new_pane, window, move |this, entity, event, window, cx| {
                this.on_tab_event(entity, event, window, cx);
            });
            self.tab_subscriptions.push((pane_id, sub));

            let dragged_node = self
                .tab_splits
                .remove(&primary_id)
                .map_or_else(|| SplitNode::Leaf(primary), |s| s.root);
            let new_node = SplitNode::Leaf(new_pane);
            let (first, second) = if dragged_first {
                (dragged_node, new_node)
            } else {
                (new_node, dragged_node)
            };
            let root = SplitNode::Split {
                axis,
                ratio: 0.5,
                first: Box::new(first),
                second: Box::new(second),
            };
            let next_primary = root.first_leaf().clone();
            let next_primary_id = next_primary.read(cx).id;
            self.tabs[dragged_idx] = next_primary;
            self.tab_splits.insert(
                next_primary_id,
                TabSplitState {
                    root,
                    focused_pane_id: pane_id,
                },
            );
            self.view_mode = ViewMode::Terminal;
            self.select_tab(dragged_idx, window, cx);
            cx.notify();
            return;
        }

        let partner_idx = if dragged_idx != self.active_index {
            self.active_index
        } else {
            (dragged_idx + 1) % self.tabs.len()
        };
        if partner_idx == dragged_idx {
            return;
        }

        let lo = dragged_idx.min(partner_idx);
        let hi = dragged_idx.max(partner_idx);
        let hi_tab = self.tabs.remove(hi);
        let lo_tab = self.tabs.remove(lo);
        let (dragged_tab, partner_tab) = if dragged_idx < partner_idx {
            (lo_tab, hi_tab)
        } else {
            (hi_tab, lo_tab)
        };
        let dragged_id = dragged_tab.read(cx).id;
        let partner_id = partner_tab.read(cx).id;
        let dragged_focus_id = self
            .tab_splits
            .get(&dragged_id)
            .map_or(dragged_id, |s| s.focused_pane_id);

        let dragged_node = self
            .tab_splits
            .remove(&dragged_id)
            .map_or_else(|| SplitNode::Leaf(dragged_tab), |s| s.root);
        let partner_node = self
            .tab_splits
            .remove(&partner_id)
            .map_or_else(|| SplitNode::Leaf(partner_tab), |s| s.root);

        let (first, second) = if dragged_first {
            (dragged_node, partner_node)
        } else {
            (partner_node, dragged_node)
        };
        let root = SplitNode::Split {
            axis,
            ratio: 0.5,
            first: Box::new(first),
            second: Box::new(second),
        };
        let new_primary = root.first_leaf().clone();
        let new_primary_id = new_primary.read(cx).id;
        self.tabs.insert(lo, new_primary);
        self.tab_splits.insert(
            new_primary_id,
            TabSplitState {
                root,
                focused_pane_id: dragged_focus_id,
            },
        );
        self.view_mode = ViewMode::Terminal;
        self.select_tab(lo, window, cx);
        cx.notify();
    }

    pub(super) fn handle_split_mouse_move(
        &mut self,
        event: &gpui::MouseMoveEvent,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = self.split_drag.as_ref() else {
            return;
        };
        let pos = match drag.axis {
            SplitAxis::Vertical => f32::from(event.position.x),
            SplitAxis::Horizontal => f32::from(event.position.y),
        };
        let delta = pos - drag.start_pos;
        if let Some(split) = self.tab_splits.get_mut(&drag.primary_id) {
            let local_extent = (drag.container_extent
                * split.root.extent_fraction_at_path(&drag.path, drag.axis))
            .max(120.0);
            let ratio = (drag.start_ratio + delta / local_extent).clamp(0.15, 0.85);
            split.root.set_ratio_at_path(&drag.path, ratio);
        }
        cx.notify();
    }

    pub(super) fn render_active_terminal_canvas(
        &mut self,
        show_sidebar: bool,
        show_tab_bar: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let accent = self.scheme.remote.to_hsla();
        let window_opacity = cx.global::<AppState>().settings.effective_window_opacity();
        let canvas_bg = self.scheme.background.to_rgba(window_opacity);
        let scale = ui_scale(window);
        let vp_w = f32::from(window.viewport_size().width);
        let vp_h = f32::from(window.viewport_size().height);
        let sidebar_w = if show_sidebar {
            let logical_vp = vp_w / scale.max(0.5);
            let max_w = (logical_vp - 280.0).clamp(200.0, 420.0);
            self.projects_sidebar.width.clamp(200.0, max_w) * scale
        } else {
            0.0
        };
        let header_h = 44.0 * scale;
        let tab_bar_h = if show_tab_bar { 32.0 * scale } else { 0.0 };
        let canvas_w = (vp_w - sidebar_w).max(200.0);
        let canvas_h = (vp_h - header_h - tab_bar_h).max(160.0);

        let content: AnyElement = if let Some(primary) = self.current_tab().cloned() {
            let primary_id = primary.read(cx).id;
            if let Some(split) = self.tab_splits.get(&primary_id).cloned() {
                let corner_radii = window_bottom_corner_radii(window, show_sidebar);
                self.render_split_node(
                    primary_id,
                    split.focused_pane_id,
                    Vec::new(),
                    &split.root,
                    canvas_w,
                    canvas_h,
                    scale,
                    corner_radii,
                    true,
                    cx,
                )
            } else {
                div().size_full().child(primary).into_any_element()
            }
        } else {
            div().size_full().into_any_element()
        };

        let drop_zone = self.canvas_drop_zone;
        let single_tab = self.tabs.len() <= 1;

        div()
            .id("terminal-canvas")
            .flex_1()
            .w_full()
            .min_h_0()
            .relative()
            .bg(canvas_bg)
            .on_drag_move::<DraggedTab>(cx.listener(
                |this, ev: &gpui::DragMoveEvent<DraggedTab>, _, cx| {
                    let b = ev.bounds;
                    let w = f32::from(b.size.width).max(1.0);
                    let h = f32::from(b.size.height).max(1.0);
                    let x = f32::from(ev.event.position.x);
                    let y = f32::from(ev.event.position.y);
                    let left = f32::from(b.origin.x);
                    let top = f32::from(b.origin.y);
                    let inside = x >= left && x <= left + w && y >= top && y <= top + h;
                    let next = if inside {
                        let rx = (x - left) / w;
                        let ry = (y - top) / h;
                        let candidates = [
                            (rx, PaneDirection::Left),
                            (1.0 - rx, PaneDirection::Right),
                            (ry, PaneDirection::Up),
                            (1.0 - ry, PaneDirection::Down),
                        ];
                        candidates
                            .into_iter()
                            .min_by(|a, b| {
                                a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal)
                            })
                            .map(|(_, d)| d)
                    } else {
                        None
                    };
                    if next != this.canvas_drop_zone {
                        this.canvas_drop_zone = next;
                        cx.notify();
                    }
                },
            ))
            .on_drop(cx.listener(|this, dragged: &DraggedTab, window, cx| {
                let zone = this.canvas_drop_zone.take().unwrap_or(PaneDirection::Right);
                this.drop_tab_onto_canvas(dragged.index, zone, window, cx);
            }))
            .child(content)
            .when_some(drop_zone, |d, zone| {
                let (pill_label, is_left, is_right, is_top, is_bottom) = match zone {
                    PaneDirection::Left => (tr("Drop Left"), true, false, false, false),
                    PaneDirection::Right => (tr("Drop Right"), false, true, false, false),
                    PaneDirection::Up => (tr("Drop Above"), false, false, true, false),
                    PaneDirection::Down => (tr("Drop Below"), false, false, false, true),
                };
                let hint = if single_tab {
                    tr("New Split Pane")
                } else {
                    tr("Split Tabs")
                };
                let label = format!("{pill_label} · {hint}");
                d.child(
                    div()
                        .absolute()
                        .when(is_left, |p| {
                            p.top_0().bottom_0().left_0().w(gpui::relative(0.5))
                        })
                        .when(is_right, |p| {
                            p.top_0().bottom_0().right_0().w(gpui::relative(0.5))
                        })
                        .when(is_top, |p| {
                            p.left_0().right_0().top_0().h(gpui::relative(0.5))
                        })
                        .when(is_bottom, |p| {
                            p.left_0().right_0().bottom_0().h(gpui::relative(0.5))
                        })
                        .bg(accent.opacity(0.18))
                        .border_2()
                        .border_color(accent.opacity(0.85))
                        .rounded_md()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .px_3()
                                .py_1p5()
                                .rounded_md()
                                .bg(self.scheme.titlebar.to_hsla().opacity(0.95))
                                .border_1()
                                .border_color(accent)
                                .text_xs()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(self.scheme.titlebar_text.to_hsla())
                                .child(label),
                        ),
                )
            })
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn render_split_node(
        &self,
        primary_id: u64,
        focused_pane_id: u64,
        path: Vec<bool>,
        node: &SplitNode<Entity<TermTab>>,
        root_w: f32,
        root_h: f32,
        scale: f32,
        (bl_radius, br_radius): (Pixels, Pixels),
        is_root: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        match node {
            SplitNode::Leaf(pane) => {
                let leaf_id = pane.read(cx).id;
                let is_focused = leaf_id == focused_pane_id;
                let pane_accent = pane
                    .read(cx)
                    .accent_color()
                    .map(|(b, _)| b.to_hsla())
                    .unwrap_or_else(|| self.scheme.remote.to_hsla());
                let border_col = if is_focused {
                    pane_accent.opacity(0.65)
                } else {
                    self.scheme.foreground.to_rgba(0.10)
                };
                div()
                    .id(("split-leaf", leaf_id))
                    .size_full()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .relative()
                    .border_1()
                    .border_color(border_col)
                    .when(bl_radius > px(0.0), |d| d.rounded_bl(bl_radius))
                    .when(br_radius > px(0.0), |d| d.rounded_br(br_radius))
                    .when(is_focused && !is_root, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .right_0()
                                .h(sp(2.0))
                                .bg(pane_accent),
                        )
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            let mut changed = false;
                            if let Some(split) = this.tab_splits.get_mut(&primary_id)
                                && split.focused_pane_id != leaf_id
                            {
                                split.focused_pane_id = leaf_id;
                                changed = true;
                            }
                            if let Some(p) = this.active_focused_pane(cx).cloned() {
                                p.update(cx, |t, _| t.needs_attention = false);
                            }
                            if changed {
                                this.update_window_title(window, cx);
                                cx.notify();
                            }
                        }),
                    )
                    .child(pane.clone())
                    .into_any_element()
            }
            SplitNode::Split {
                axis,
                ratio,
                first,
                second,
            } => {
                let ratio = (*ratio).clamp(0.15, 0.85);
                let first_grow = ratio;
                let second_grow = (1.0 - ratio).max(0.15);
                let divider_hit_px = 5.0 * scale;
                let container_extent = match axis {
                    SplitAxis::Vertical => root_w.max(120.0),
                    SplitAxis::Horizontal => root_h.max(120.0),
                };

                let mut first_path = path.clone();
                first_path.push(false);
                let mut second_path = path.clone();
                second_path.push(true);

                let (first_radii, second_radii) = match axis {
                    SplitAxis::Vertical => ((bl_radius, px(0.0)), (px(0.0), br_radius)),
                    SplitAxis::Horizontal => ((px(0.0), px(0.0)), (bl_radius, br_radius)),
                };

                let first_el = self.render_split_node(
                    primary_id,
                    focused_pane_id,
                    first_path,
                    first,
                    root_w,
                    root_h,
                    scale,
                    first_radii,
                    false,
                    cx,
                );
                let second_el = self.render_split_node(
                    primary_id,
                    focused_pane_id,
                    second_path,
                    second,
                    root_w,
                    root_h,
                    scale,
                    second_radii,
                    false,
                    cx,
                );

                let divider_hover = self.scheme.remote.to_hsla().opacity(0.65);
                let path_drag = path.clone();
                let path_dbl = path;
                let axis_val = *axis;
                let div_id_hash = path_drag.iter().fold(primary_id, |acc, &b| {
                    acc.wrapping_mul(31).wrapping_add(u64::from(b) + 1)
                });

                let divider = div()
                    .id(("split-div", div_id_hash))
                    .absolute()
                    .hover(move |s| s.bg(divider_hover))
                    .map(|d| match axis_val {
                        SplitAxis::Vertical => d
                            .top_0()
                            .bottom_0()
                            .left(gpui::relative(ratio))
                            .ml(px(-divider_hit_px * 0.5))
                            .w(px(divider_hit_px))
                            .cursor(CursorStyle::ResizeLeftRight),
                        SplitAxis::Horizontal => d
                            .left_0()
                            .right_0()
                            .top(gpui::relative(ratio))
                            .mt(px(-divider_hit_px * 0.5))
                            .h(px(divider_hit_px))
                            .cursor(CursorStyle::ResizeUpDown),
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            if event.click_count == 2 {
                                if let Some(split) = this.tab_splits.get_mut(&primary_id) {
                                    split.root.set_ratio_at_path(&path_dbl, 0.5);
                                    cx.notify();
                                }
                                return;
                            }
                            let start_pos = match axis_val {
                                SplitAxis::Vertical => f32::from(event.position.x),
                                SplitAxis::Horizontal => f32::from(event.position.y),
                            };
                            this.split_drag = Some(SplitResizeDrag {
                                primary_id,
                                path: path_drag.clone(),
                                axis: axis_val,
                                start_pos,
                                start_ratio: ratio,
                                container_extent,
                            });
                        }),
                    );

                let container = match axis_val {
                    SplitAxis::Vertical => div()
                        .relative()
                        .flex()
                        .flex_row()
                        .size_full()
                        .min_w_0()
                        .min_h_0(),
                    SplitAxis::Horizontal => div()
                        .relative()
                        .flex()
                        .flex_col()
                        .size_full()
                        .min_w_0()
                        .min_h_0(),
                };
                container
                    .child(
                        div()
                            .flex_basis(px(0.0))
                            .flex_grow(first_grow)
                            .min_w_0()
                            .min_h_0()
                            .overflow_hidden()
                            .child(first_el),
                    )
                    .child(
                        div()
                            .flex_basis(px(0.0))
                            .flex_grow(second_grow)
                            .min_w_0()
                            .min_h_0()
                            .overflow_hidden()
                            .child(second_el),
                    )
                    .child(divider)
                    .into_any_element()
            }
        }
    }

    pub fn attach_detached_tab(
        &mut self,
        primary: Entity<TermTab>,
        split_state: Option<TabSplitState<Entity<TermTab>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let primary_id = primary.read(cx).id;
        let panes = if let Some(split) = split_state {
            let mut list = Vec::new();
            split.root.collect_leaves(&mut list);
            self.tab_splits.insert(primary_id, split);
            list
        } else {
            vec![primary.clone()]
        };
        for pane in panes {
            let pane_id = pane.read(cx).id;
            let sub = cx.subscribe_in(&pane, window, move |this, entity, event, window, cx| {
                this.on_tab_event(entity, event, window, cx);
            });
            self.tab_subscriptions.push((pane_id, sub));
        }
        self.tabs.push(primary);
        self.view_mode = ViewMode::Terminal;
        self.select_tab(self.tabs.len() - 1, window, cx);
    }

    pub(super) fn detach_tab_to_tty_window(
        &mut self,
        idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if idx >= self.tabs.len() || self.tabs.len() <= 1 {
            return;
        }
        let primary = self.tabs.remove(idx);
        let primary_id = primary.read(cx).id;
        let split_state = self.tab_splits.remove(&primary_id);
        let mut moved_ids = vec![primary_id];
        if let Some(split) = &split_state {
            let mut leaves = Vec::new();
            split.root.collect_leaves(&mut leaves);
            moved_ids = leaves.into_iter().map(|p| p.read(cx).id).collect();
        }
        self.tab_subscriptions
            .retain(|(id, _)| !moved_ids.contains(id));
        if let Some(cust) = &self.customize
            && moved_ids.contains(&cust.tab_id)
        {
            self.customize = None;
        }

        spawn_detached_tty_window(primary, split_state, cx);

        let next_idx = idx.min(self.tabs.len() - 1);
        self.select_tab(next_idx, window, cx);
        cx.notify();
    }

    pub(super) fn reattach_tab_to_main(
        &mut self,
        idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.tty_only || idx >= self.tabs.len() {
            return;
        }
        let primary = self.tabs.remove(idx);
        let primary_id = primary.read(cx).id;
        let split_state = self.tab_splits.remove(&primary_id);
        let mut moved_ids = vec![primary_id];
        if let Some(split) = &split_state {
            let mut leaves = Vec::new();
            split.root.collect_leaves(&mut leaves);
            moved_ids = leaves.into_iter().map(|p| p.read(cx).id).collect();
        }
        self.tab_subscriptions
            .retain(|(id, _)| !moved_ids.contains(id));
        if let Some(cust) = &self.customize
            && moved_ids.contains(&cust.tab_id)
        {
            self.customize = None;
        }

        reattach_tab_to_main_window(primary, split_state, cx);

        if self.tabs.is_empty() {
            self.force_close = true;
            window.remove_window();
            return;
        }

        let next_idx = idx.min(self.tabs.len() - 1);
        self.select_tab(next_idx, window, cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui::{px, size};

    use super::*;
    use crate::app_state::{
        CloseTab, DetachTabToWindow, ReattachTabToMainWindow, SplitVertical, register_keybindings,
    };

    fn setup_test_app(cx: &mut gpui::TestAppContext) {
        cx.executor().allow_parking();
        cx.update(|cx| {
            let mut state = AppState::new();
            state.settings.shell = "/bin/sh".to_string();
            state.settings.ai_workspace_roots.clear();
            cx.set_global(state);
            crate::fonts::setup(cx);
            register_keybindings(cx);
        });
    }

    #[cfg(unix)]
    #[gpui::test]
    async fn program_copy_in_background_tab_is_announced_in_visible_tab(
        cx: &mut gpui::TestAppContext,
    ) {
        setup_test_app(cx);
        let command = [
            "/bin/sh".to_string(),
            "-c".to_string(),
            r"printf '\033]52;c;aGVsbG8=\007'; sleep 20".to_string(),
        ];
        let handle = cx.open_window(size(px(900.0), px(600.0)), |window, cx| {
            let mut win = TermWindow::new(1, window, cx);
            win.new_tab(Some(&command), Some("/tmp"), None, true, window, cx);
            win.new_tab(None, Some("/tmp"), None, true, window, cx);
            win.select_tab(1, window, cx);
            win
        });

        let copied = || cx.read_from_clipboard().and_then(|item| item.text());
        for _ in 0..100 {
            cx.executor().advance_clock(Duration::from_millis(20));
            cx.run_until_parked();
            if copied().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(copied().as_deref(), Some("hello"));

        handle
            .update(cx, |win, window, cx| {
                assert_eq!(
                    win.tabs[1].read(cx).hud_text.as_deref(),
                    Some(tr("A program copied text to the clipboard"))
                );
                win.hangup_all_tabs(cx);
                win.force_close = true;
                window.remove_window();
            })
            .unwrap();
    }

    #[gpui::test]
    async fn split_pane_actions_create_and_close_panes(cx: &mut gpui::TestAppContext) {
        setup_test_app(cx);
        let handle = cx.open_window(size(px(900.0), px(600.0)), |window, cx| {
            let mut win = TermWindow::new(1, window, cx);
            win.open_initial_tab(None, Some("/tmp".into()), None, window, cx);
            win
        });
        cx.run_until_parked();

        handle
            .update(cx, |win, window, cx| {
                let primary_id = win.tabs[0].read(cx).id;
                assert_eq!(win.pane_count_for_tab(primary_id), 1);
                window.dispatch_action(Box::new(SplitVertical), cx);
            })
            .unwrap();
        cx.run_until_parked();

        handle
            .update(cx, |win, window, cx| {
                let primary_id = win.tabs[0].read(cx).id;
                assert_eq!(win.pane_count_for_tab(primary_id), 2);
                window.dispatch_action(Box::new(CloseTab), cx);
            })
            .unwrap();
        cx.run_until_parked();

        handle
            .update(cx, |win, window, cx| {
                let primary_id = win.tabs[0].read(cx).id;
                assert_eq!(win.pane_count_for_tab(primary_id), 1);
                win.hangup_all_tabs(cx);
                win.force_close = true;
                window.remove_window();
            })
            .unwrap();
    }

    #[gpui::test]
    async fn detach_and_reattach_tab_moves_between_main_and_tty_window(
        cx: &mut gpui::TestAppContext,
    ) {
        setup_test_app(cx);
        let main_handle = cx.open_window(size(px(900.0), px(600.0)), |window, cx| {
            let mut win = TermWindow::new(1, window, cx);
            win.open_initial_tab(None, Some("/tmp".into()), None, window, cx);
            win.new_tab(None, Some("/tmp"), None, true, window, cx);
            win
        });
        cx.run_until_parked();

        main_handle
            .update(cx, |win, window, cx| {
                assert_eq!(win.tabs.len(), 2);
                window.dispatch_action(Box::new(DetachTabToWindow), cx);
            })
            .unwrap();
        cx.run_until_parked();

        let tty_handle = cx.update(|cx| {
            let main = main_handle.read(cx).unwrap();
            assert_eq!(main.tabs.len(), 1);
            cx.windows()
                .into_iter()
                .filter_map(|w| w.downcast::<TermWindow>())
                .find(|w| w.read(cx).ok().is_some_and(|t| t.is_tty_only()))
                .expect("detached tty_only window")
        });

        tty_handle
            .update(cx, |win, window, cx| {
                assert_eq!(win.tabs.len(), 1);
                window.dispatch_action(Box::new(ReattachTabToMainWindow), cx);
            })
            .unwrap();
        cx.run_until_parked();

        main_handle
            .update(cx, |win, window, cx| {
                assert_eq!(win.tabs.len(), 2);
                win.hangup_all_tabs(cx);
                win.force_close = true;
                window.remove_window();
            })
            .unwrap();
    }

    #[gpui::test]
    async fn split_divider_drag_handle_is_centered_on_seam(cx: &mut gpui::TestAppContext) {
        setup_test_app(cx);
        cx.update(|cx| {
            let state = cx.global_mut::<AppState>();
            state.settings.window_blur = true;
            state.settings.ai_sidebar_open = false;
        });
        let handle = cx.open_window(size(px(900.0), px(600.0)), |window, cx| {
            let mut win = TermWindow::new(1, window, cx);
            win.open_initial_tab(None, Some("/tmp".into()), None, window, cx);
            win
        });
        let mut vcx = gpui::VisualTestContext::from_window(handle.into(), cx);
        vcx.run_until_parked();

        handle
            .update(&mut vcx, |_, window, cx| {
                window.dispatch_action(Box::new(SplitVertical), cx);
            })
            .unwrap();
        vcx.run_until_parked();

        // Drag from the exact center seam (x=450) to x=540 (+90px on 900px -> ratio ~0.6)
        vcx.simulate_mouse_down(
            gpui::point(px(450.0), px(300.0)),
            MouseButton::Left,
            gpui::Modifiers::default(),
        );
        vcx.simulate_mouse_move(
            gpui::point(px(540.0), px(300.0)),
            Some(MouseButton::Left),
            gpui::Modifiers::default(),
        );
        vcx.simulate_mouse_up(
            gpui::point(px(540.0), px(300.0)),
            MouseButton::Left,
            gpui::Modifiers::default(),
        );
        vcx.run_until_parked();

        handle
            .update(&mut vcx, |win, window, cx| {
                let primary_id = win.tabs[0].read(cx).id;
                let ratio = win
                    .tab_splits
                    .get(&primary_id)
                    .and_then(|s| s.root.ratio_at_path(&[]))
                    .expect("split ratio");
                assert!(
                    (ratio - 0.6).abs() < 0.02,
                    "expected split ratio near 0.6 after dragging center seam, got {ratio}"
                );
                win.hangup_all_tabs(cx);
                win.force_close = true;
                window.remove_window();
            })
            .unwrap();
    }
}
