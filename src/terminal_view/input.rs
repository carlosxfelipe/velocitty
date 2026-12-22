use std::time::{Duration, Instant};

use alacritty_terminal::index::{Column, Point as TermPoint, Side};
use alacritty_terminal::selection::SelectionType;
use alacritty_terminal::term::{TermMode, point_to_viewport, viewport_to_point};
use gpui::{
    Context, ExternalPaths, KeyDownEvent, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, ScrollDelta, ScrollEvent, Window, px,
};

#[cfg(not(target_os = "macos"))]
use crate::native_menu::{MenuTheme, dismiss_active_native_menu, show_popup_menu};
use crate::shell::quote_shell_path;

use super::{TermTab, TermTabEvent};

const SELECTION_SCROLL_INTERVAL: Duration = Duration::from_millis(40);

impl TermTab {
    pub(super) fn grid_point_from_mouse(
        &self,
        pos: Point<Pixels>,
    ) -> Option<(TermPoint, Side, usize, usize)> {
        let bounds = self.last_bounds?;
        let (cell_w, line_h) = self.last_cell_size;
        if cell_w <= px(0.0) || line_h <= px(0.0) {
            return None;
        }
        let rel_x = (pos.x - bounds.left()).max(px(0.0));
        let rel_y = (pos.y - bounds.top()).max(px(0.0));
        let col =
            ((rel_x / cell_w).floor() as usize).min(self.backend.cols.saturating_sub(1) as usize);
        let row =
            ((rel_y / line_h).floor() as usize).min(self.backend.rows.saturating_sub(1) as usize);
        let side = if (rel_x - cell_w * col as f32) < cell_w * 0.5 {
            Side::Left
        } else {
            Side::Right
        };
        let display_offset = self.backend.display_offset();
        let term_point = viewport_to_point(display_offset, TermPoint::new(row, Column(col)));
        Some((term_point, side, col, row))
    }

    pub(super) fn on_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(not(target_os = "macos"))]
        if self.fallback_context_menu.is_some() {
            if event.keystroke.key == "escape" {
                self.fallback_context_menu = None;
                cx.notify();
            }
            return;
        }

        let ks = &event.keystroke;
        // Platform command shortcuts on macOS (Cmd+*) are handled by GPUI actions,
        // except Natural Text Editing line shortcuts (Cmd+Left/Right/Backspace/Delete).
        let is_mac_line_edit = cfg!(target_os = "macos")
            && ks.modifiers.platform
            && !ks.modifiers.alt
            && !ks.modifiers.control
            && !ks.modifiers.shift
            && matches!(ks.key.as_str(), "left" | "right" | "backspace" | "delete");
        if cfg!(target_os = "macos") && ks.modifiers.platform && !is_mac_line_edit {
            return;
        }

        let mode = self.backend.mode();
        if let Some(bytes) = encode_keystroke(ks, mode) {
            self.pending_command = None;
            if ks.key == "enter" {
                self.used = true;
                self.last_user_input_at = Some(Instant::now());
                self.clear_terminal_hook_done();
                let line_num = self.backend.cursor_grid_point().line.0;
                self.command_started_line = Some(line_num);
                self.refresh_activity(cx);
            }
            if self.settings.scroll_on_keystroke {
                self.backend.scroll_to_bottom();
            }
            self.cursor_blink_on = true;
            self.backend.write_bytes(&bytes);
            cx.stop_propagation();
            cx.notify();
        }
    }

    pub(super) fn on_mouse_down_left(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(not(target_os = "macos"))]
        {
            self.fallback_context_menu = None;
            dismiss_active_native_menu(cx);
        }
        self.focus_handle.focus(window, cx);
        let Some((term_point, side, col, row)) = self.grid_point_from_mouse(event.position) else {
            return;
        };

        let link_mod = if cfg!(target_os = "macos") {
            event.modifiers.platform
        } else {
            event.modifiers.control
        };
        if link_mod && let Some(link) = self.link_at_point(term_point) {
            self.open_link(&link, window, cx);
            return;
        }

        let mode = self.backend.mode();
        if mode.intersects(TermMode::MOUSE_MODE) && !event.modifiers.shift {
            self.mouse_pressed_button = Some(0);
            self.last_mouse_cell = Some((col, row));
            self.send_mouse_report(0, col, row, true, event.modifiers, mode);
            return;
        }

        if event.modifiers.alt && !mode.contains(TermMode::ALT_SCREEN) {
            let vp_cursor = {
                let term = self.backend.term.lock();
                let content = term.renderable_content();
                point_to_viewport(content.display_offset, content.cursor.point)
                    .map(|vp| (vp.column.0, vp.line))
            };
            if let Some((cursor_col, cursor_row)) = vp_cursor
                && row == cursor_row
                && col != cursor_col
            {
                let app_cursor = mode.contains(TermMode::APP_CURSOR);
                let seq: &[u8] = if col > cursor_col {
                    if app_cursor { b"\x1bOC" } else { b"\x1b[C" }
                } else if app_cursor {
                    b"\x1bOD"
                } else {
                    b"\x1b[D"
                };
                let steps = cursor_col.abs_diff(col).min(256);
                let mut payload = Vec::with_capacity(steps * seq.len());
                for _ in 0..steps {
                    payload.extend_from_slice(seq);
                }
                self.backend.write_bytes(&payload);
                return;
            }
        }

        let sel_ty = match event.click_count {
            2 => SelectionType::Semantic,
            3 => SelectionType::Lines,
            _ => SelectionType::Simple,
        };
        self.stop_selection_autoscroll();
        self.selection_drag_pos = None;
        self.is_selecting = true;
        self.backend.start_selection(term_point, side, sel_ty);
        cx.notify();
    }

    pub(super) fn on_mouse_down_right(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window, cx);
        let mode = self.backend.mode();
        if mode.intersects(TermMode::MOUSE_MODE)
            && !event.modifiers.shift
            && let Some((_, _, col, row)) = self.grid_point_from_mouse(event.position)
        {
            #[cfg(not(target_os = "macos"))]
            {
                self.fallback_context_menu = None;
                dismiss_active_native_menu(cx);
            }
            self.mouse_pressed_button = Some(2);
            self.last_mouse_cell = Some((col, row));
            self.send_mouse_report(2, col, row, true, event.modifiers, mode);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let link = self
            .grid_point_from_mouse(event.position)
            .and_then(|(pt, _, _, _)| self.link_at_point(pt));
        let has_selection = self.backend.selection_text().is_some_and(|s| !s.is_empty());
        #[cfg(target_os = "macos")]
        {
            cx.stop_propagation();
            self.open_native_context_menu(event.position, link, has_selection, window, cx);
        }
        #[cfg(not(target_os = "macos"))]
        {
            cx.stop_propagation();
            self.fallback_context_menu = None;
            let theme = MenuTheme::from_scheme(&self.scheme);
            let items = self.build_context_menu_items(link, has_selection);
            show_popup_menu(
                "context-menu",
                event.position,
                false,
                theme,
                items,
                |this, state, cx| {
                    this.fallback_context_menu = Some(state);
                    cx.notify();
                },
                window,
                cx,
            );
        }
    }

    pub(super) fn on_mouse_up_right(
        &mut self,
        event: &MouseUpEvent,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        if self.mouse_pressed_button != Some(2) {
            return;
        }
        self.mouse_pressed_button = None;
        self.last_mouse_cell = None;
        let mode = self.backend.mode();
        if mode.intersects(TermMode::MOUSE_MODE)
            && let Some((_, _, col, row)) = self.grid_point_from_mouse(event.position)
        {
            self.send_mouse_report(2, col, row, false, event.modifiers, mode);
        }
    }

    pub(super) fn on_mouse_down_middle(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(not(target_os = "macos"))]
        {
            self.fallback_context_menu = None;
            dismiss_active_native_menu(cx);
        }
        self.focus_handle.focus(window, cx);
        let mode = self.backend.mode();
        if mode.intersects(TermMode::MOUSE_MODE)
            && !event.modifiers.shift
            && let Some((_, _, col, row)) = self.grid_point_from_mouse(event.position)
        {
            self.mouse_pressed_button = Some(1);
            self.last_mouse_cell = Some((col, row));
            self.send_mouse_report(1, col, row, true, event.modifiers, mode);
            return;
        }
        self.paste_clipboard(cx);
        cx.notify();
    }

    pub(super) fn on_mouse_up_middle(
        &mut self,
        event: &MouseUpEvent,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        if self.mouse_pressed_button != Some(1) {
            return;
        }
        self.mouse_pressed_button = None;
        self.last_mouse_cell = None;
        let mode = self.backend.mode();
        if mode.intersects(TermMode::MOUSE_MODE)
            && let Some((_, _, col, row)) = self.grid_point_from_mouse(event.position)
        {
            self.send_mouse_report(1, col, row, false, event.modifiers, mode);
        }
    }

    pub(super) fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_selecting {
            return;
        }
        let Some((term_point, _, col, row)) = self.grid_point_from_mouse(event.position) else {
            return;
        };

        let mode = self.backend.mode();
        if !event.modifiers.shift {
            if mode.contains(TermMode::MOUSE_DRAG)
                && let Some(btn) = self.mouse_pressed_button
            {
                if self.last_mouse_cell != Some((col, row)) {
                    self.last_mouse_cell = Some((col, row));
                    self.send_mouse_report(btn + 32, col, row, true, event.modifiers, mode);
                }
            } else if mode.contains(TermMode::MOUSE_MOTION)
                && self.last_mouse_cell != Some((col, row))
            {
                self.last_mouse_cell = Some((col, row));
                let btn = self.mouse_pressed_button.map_or(35, |b| b + 32);
                self.send_mouse_report(btn, col, row, true, event.modifiers, mode);
            }
        }

        let link_mod = if cfg!(target_os = "macos") {
            event.modifiers.platform
        } else {
            event.modifiers.control
        };
        let next_link = if link_mod {
            self.link_at_point(term_point)
        } else {
            None
        };
        if next_link != self.hovered_link {
            self.hovered_link = next_link;
            cx.notify();
        }
    }

    pub(super) fn on_mouse_up_left(
        &mut self,
        event: &MouseUpEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_selecting {
            self.finish_selection(cx);
            return;
        }
        let was_pressed = self.mouse_pressed_button.take();
        self.last_mouse_cell = None;
        let mode = self.backend.mode();
        if was_pressed == Some(0)
            && mode.intersects(TermMode::MOUSE_MODE)
            && !event.modifiers.shift
            && let Some((_, _, col, row)) = self.grid_point_from_mouse(event.position)
        {
            self.send_mouse_report(0, col, row, false, event.modifiers, mode);
        }
    }

    pub(super) fn on_scroll_wheel(
        &mut self,
        event: &ScrollEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dy = match event.delta {
            ScrollDelta::Lines(delta) => delta.y,
            ScrollDelta::Pixels(delta) => {
                let lh = f32::from(self.last_cell_size.1).max(16.0);
                f32::from(delta.y) / lh
            }
        };
        if dy.abs() < 0.01 {
            return;
        }
        let zoom_mod = if cfg!(target_os = "macos") {
            event.modifiers.platform
        } else {
            event.modifiers.control
        };
        if zoom_mod {
            cx.emit(TermTabEvent::ZoomStep(if dy > 0.0 { 1 } else { -1 }));
            return;
        }

        let mode = self.backend.mode();
        if mode.intersects(TermMode::MOUSE_MODE)
            && let Some((_, _, col, row)) = self.grid_point_from_mouse(event.position)
        {
            let btn = if dy > 0.0 { 64 } else { 65 };
            let ticks = dy.abs().round().clamp(1.0, 5.0) as usize;
            for _ in 0..ticks {
                self.send_mouse_report(btn, col, row, true, event.modifiers, mode);
            }
            return;
        }
        if mode.contains(TermMode::ALT_SCREEN) && mode.contains(TermMode::ALTERNATE_SCROLL) {
            let lines = dy.abs().round().max(1.0) as usize;
            let seq = if dy > 0.0 {
                if mode.contains(TermMode::APP_CURSOR) {
                    b"\x1bOA"
                } else {
                    b"\x1b[A"
                }
            } else if mode.contains(TermMode::APP_CURSOR) {
                b"\x1bOB"
            } else {
                b"\x1b[B"
            };
            for _ in 0..lines {
                self.backend.write_bytes(seq);
            }
            return;
        }

        let lines = (dy * 3.0).round() as i32;
        if lines != 0 {
            self.backend.scroll_display(lines);
            if self.is_selecting
                && let Some((term_point, side, _, _)) = self.grid_point_from_mouse(event.position)
            {
                self.backend.update_selection(term_point, side);
            }
            cx.notify();
        }
    }

    pub(super) fn handle_selection_drag(&mut self, pos: Point<Pixels>, cx: &mut Context<Self>) {
        self.selection_drag_pos = Some(pos);
        let Some(delta) = self.selection_scroll_delta(pos) else {
            self.stop_selection_autoscroll();
            if let Some((term_point, side, _, _)) = self.grid_point_from_mouse(pos) {
                self.backend.update_selection(term_point, side);
                cx.notify();
            }
            return;
        };

        if !self.selection_scroll_active {
            self.selection_scroll_active = true;
            self.selection_scroll_gen = self.selection_scroll_gen.wrapping_add(1);
            let scroll_gen = self.selection_scroll_gen;
            self.step_selection_autoscroll(delta, pos, true, cx);

            cx.spawn(async move |weak, cx| {
                loop {
                    cx.background_executor()
                        .timer(SELECTION_SCROLL_INTERVAL)
                        .await;
                    let keep_going = weak.update(cx, |this, cx| {
                        if this.closing
                            || !this.is_selecting
                            || !this.selection_scroll_active
                            || this.selection_scroll_gen != scroll_gen
                        {
                            return false;
                        }
                        let Some(pos) = this.selection_drag_pos else {
                            this.stop_selection_autoscroll();
                            return false;
                        };
                        let Some(delta) = this.selection_scroll_delta(pos) else {
                            this.stop_selection_autoscroll();
                            return false;
                        };
                        this.step_selection_autoscroll(delta, pos, false, cx);
                        true
                    });
                    if !matches!(keep_going, Ok(true)) {
                        break;
                    }
                }
            })
            .detach();
        } else if let Some((term_point, side, _, _)) = self.grid_point_from_mouse(pos) {
            self.backend.update_selection(term_point, side);
            cx.notify();
        }
    }

    pub(super) fn finish_selection(&mut self, cx: &mut Context<Self>) {
        if !self.is_selecting {
            return;
        }
        self.is_selecting = false;
        self.selection_drag_pos = None;
        self.stop_selection_autoscroll();
        if self.settings.copy_on_select {
            self.copy_selection(cx);
        }
    }

    fn stop_selection_autoscroll(&mut self) {
        if self.selection_scroll_active {
            self.selection_scroll_active = false;
            self.selection_scroll_gen = self.selection_scroll_gen.wrapping_add(1);
        }
    }

    fn selection_scroll_delta(&self, pos: Point<Pixels>) -> Option<i32> {
        let bounds = self.last_bounds?;
        let (_, line_h) = self.last_cell_size;
        if line_h <= px(0.0) {
            return None;
        }
        let grid_top = bounds.top();
        let grid_bottom = bounds.top() + line_h * (self.backend.rows as f32);
        if pos.y < grid_top {
            Some(scroll_lines_for_overshoot(grid_top - pos.y, line_h))
        } else if pos.y >= grid_bottom {
            Some(-scroll_lines_for_overshoot(pos.y - grid_bottom, line_h))
        } else {
            None
        }
    }

    fn step_selection_autoscroll(
        &mut self,
        delta: i32,
        pos: Point<Pixels>,
        force_notify: bool,
        cx: &mut Context<Self>,
    ) {
        let prev_offset = self.backend.display_offset();
        self.backend.scroll_display(delta);
        let new_offset = self.backend.display_offset();
        if force_notify || new_offset != prev_offset {
            if let Some((term_point, side, _, _)) = self.grid_point_from_mouse(pos) {
                self.backend.update_selection(term_point, side);
            }
            cx.notify();
        }
    }

    fn send_mouse_report(
        &self,
        button: u8,
        col: usize,
        row: usize,
        pressed: bool,
        mods: gpui::Modifiers,
        mode: TermMode,
    ) {
        if let Some(seq) = encode_mouse_report(button, col, row, pressed, mods, mode) {
            self.backend.write_bytes(&seq);
        }
    }

    pub(super) fn on_drop_paths(
        &mut self,
        paths: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if paths.0.is_empty() {
            return;
        }
        let quoted: Vec<String> = paths.0.iter().map(|p| quote_shell_path(p)).collect();
        let mut text = quoted.join(" ");
        if paths.0.len() == 1 && paths.0[0].is_dir() && self.prompt_looks_empty() {
            text = format!("cd {text}");
        }
        self.paste_text(&text);
        self.focus_handle.focus(window, cx);
        cx.notify();
    }
}

pub(crate) fn encode_mouse_report(
    button: u8,
    col: usize,
    row: usize,
    pressed: bool,
    mods: gpui::Modifiers,
    mode: TermMode,
) -> Option<Vec<u8>> {
    let mut cb = button;
    if mods.shift {
        cb |= 4;
    }
    if mods.alt {
        cb |= 8;
    }
    if mods.control {
        cb |= 16;
    }
    let c = col + 1;
    let r = row + 1;

    if mode.contains(TermMode::SGR_MOUSE) {
        let suffix = if pressed { 'M' } else { 'm' };
        return Some(format!("\x1b[<{cb};{c};{r}{suffix}").into_bytes());
    }

    let btn_code = if pressed { cb } else { (cb & !0x03) | 3 };
    if mode.contains(TermMode::UTF8_MOUSE) {
        if c > 2015 || r > 2015 {
            return None;
        }
        let mut out = Vec::with_capacity(12);
        out.extend_from_slice(b"\x1b[M");
        for code in [btn_code as u32 + 32, c as u32 + 32, r as u32 + 32] {
            let ch = char::from_u32(code)?;
            let mut buf = [0u8; 4];
            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
        }
        return Some(out);
    }

    if c < 223 && r < 223 {
        Some(vec![
            27u8,
            b'[',
            b'M',
            btn_code.saturating_add(32),
            (c as u8) + 32,
            (r as u8) + 32,
        ])
    } else {
        None
    }
}

fn encode_keystroke(ks: &gpui::Keystroke, mode: TermMode) -> Option<Vec<u8>> {
    encode_keystroke_for_os(ks, mode, cfg!(target_os = "macos"))
}

fn encode_keystroke_for_os(
    ks: &gpui::Keystroke,
    mode: TermMode,
    is_macos: bool,
) -> Option<Vec<u8>> {
    let app_cursor = mode.contains(TermMode::APP_CURSOR);
    let mods = &ks.modifiers;
    let mod_param = 1 + (mods.shift as u8) + ((mods.alt as u8) * 2) + ((mods.control as u8) * 4);

    let key = ks.key.as_str();

    if is_macos && mods.platform && !mods.alt && !mods.control && !mods.shift {
        return match key {
            "left" => Some(vec![0x01]),
            "right" => Some(vec![0x05]),
            "backspace" => Some(vec![0x15]),
            "delete" => Some(vec![0x0b]),
            _ => None,
        };
    }

    if mods.control && !mods.platform && key.len() == 1 {
        let b = key.as_bytes()[0];
        let ctrl_byte = match b {
            b'a'..=b'z' => Some(b - b'a' + 1),
            b'A'..=b'Z' => Some(b - b'A' + 1),
            b'@' | b' ' => Some(0),
            b'[' => Some(27),
            b'\\' => Some(28),
            b']' => Some(29),
            b'^' | b'6' => Some(30),
            b'_' | b'-' => Some(31),
            _ => None,
        };
        if let Some(byte) = ctrl_byte {
            return if mods.alt {
                Some(vec![0x1b, byte])
            } else {
                Some(vec![byte])
            };
        }
    }

    let csi_dir = |letter: u8| -> Vec<u8> {
        if mod_param > 1 {
            format!("\x1b[1;{mod_param}{}", letter as char).into_bytes()
        } else if app_cursor {
            vec![0x1b, b'O', letter]
        } else {
            vec![0x1b, b'[', letter]
        }
    };

    let csi_tilde = |code: u8| -> Vec<u8> {
        if mod_param > 1 {
            format!("\x1b[{code};{mod_param}~").into_bytes()
        } else {
            format!("\x1b[{code}~").into_bytes()
        }
    };

    let fkey = |prefix: &str, code: u8| -> Vec<u8> {
        if mod_param > 1 {
            format!("\x1b[{code};{mod_param}~").into_bytes()
        } else {
            prefix.as_bytes().to_vec()
        }
    };

    let seq = match key {
        "enter" => {
            if mods.alt {
                vec![0x1b, b'\r']
            } else {
                vec![b'\r']
            }
        }
        "backspace" => {
            let del = if mods.control { 0x08 } else { 0x7f };
            if mods.alt { vec![0x1b, del] } else { vec![del] }
        }
        "tab" => {
            if mods.shift {
                b"\x1b[Z".to_vec()
            } else {
                vec![b'\t']
            }
        }
        "escape" => vec![0x1b],
        "up" => csi_dir(b'A'),
        "down" => csi_dir(b'B'),
        "right" => csi_dir(b'C'),
        "left" => csi_dir(b'D'),
        "home" => csi_dir(b'H'),
        "end" => csi_dir(b'F'),
        "insert" => csi_tilde(2),
        "delete" => csi_tilde(3),
        "pageup" => csi_tilde(5),
        "pagedown" => csi_tilde(6),
        "f1" => {
            if mod_param > 1 {
                format!("\x1b[1;{mod_param}P").into_bytes()
            } else {
                b"\x1bOP".to_vec()
            }
        }
        "f2" => {
            if mod_param > 1 {
                format!("\x1b[1;{mod_param}Q").into_bytes()
            } else {
                b"\x1bOQ".to_vec()
            }
        }
        "f3" => {
            if mod_param > 1 {
                format!("\x1b[1;{mod_param}R").into_bytes()
            } else {
                b"\x1bOR".to_vec()
            }
        }
        "f4" => {
            if mod_param > 1 {
                format!("\x1b[1;{mod_param}S").into_bytes()
            } else {
                b"\x1bOS".to_vec()
            }
        }
        "f5" => fkey("\x1b[15~", 15),
        "f6" => fkey("\x1b[17~", 17),
        "f7" => fkey("\x1b[18~", 18),
        "f8" => fkey("\x1b[19~", 19),
        "f9" => fkey("\x1b[20~", 20),
        "f10" => fkey("\x1b[21~", 21),
        "f11" => fkey("\x1b[23~", 23),
        "f12" => fkey("\x1b[24~", 24),
        _ => {
            if mods.alt && !cfg!(target_os = "macos") {
                if let Some(ch) = ks.key_char.as_deref()
                    && !ch.is_empty()
                {
                    let mut out = vec![0x1b];
                    out.extend_from_slice(ch.as_bytes());
                    return Some(out);
                }
                if key.len() == 1 {
                    let mut out = vec![0x1b];
                    out.extend_from_slice(key.as_bytes());
                    return Some(out);
                }
            }
            return None;
        }
    };

    Some(seq)
}

fn scroll_lines_for_overshoot(overshoot: Pixels, line_height: Pixels) -> i32 {
    let lines_out = (f32::from(overshoot) / f32::from(line_height).max(1.0)).max(0.0);
    if lines_out < 1.5 {
        1
    } else if lines_out < 4.0 {
        2
    } else if lines_out < 8.0 {
        4
    } else {
        8
    }
}

/// Bytes to send to the PTY for pasted, dropped or drafted text.
///
/// Control characters other than tab and line breaks are dropped: an embedded
/// `ESC[201~` would end the bracketed paste early, and a raw Ctrl-C would reach
/// the shell as if it had been typed, letting the rest of the text run.
pub(super) fn paste_payload(text: &str, bracketed: bool) -> Vec<u8> {
    const PREFIX: &[u8] = b"\x1b[200~";
    const SUFFIX: &[u8] = b"\x1b[201~";
    let extra = if bracketed {
        PREFIX.len() + SUFFIX.len()
    } else {
        0
    };
    let mut out = Vec::with_capacity(text.len() + extra);
    if bracketed {
        out.extend_from_slice(PREFIX);
    }
    let mut buf = [0u8; 4];
    for c in text.chars() {
        if !c.is_control() || matches!(c, '\t' | '\n' | '\r') {
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
        }
    }
    if bracketed {
        out.extend_from_slice(SUFFIX);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::grid::Dimensions;

    #[test]
    fn paste_payload_cannot_end_bracketed_paste_early() {
        for text in [
            "a\x1b[201~\rid\r",
            "a\x1b[20\x1b[201~1~\rid\r",
            "a\u{9b}201~\rid\r",
        ] {
            let payload = String::from_utf8(paste_payload(text, true)).unwrap();
            let body = payload
                .strip_prefix("\x1b[200~")
                .and_then(|p| p.strip_suffix("\x1b[201~"))
                .unwrap();
            assert!(!body.contains(['\x1b', '\u{9b}']), "{body:?}");
        }
    }

    #[test]
    fn paste_payload_drops_control_characters() {
        assert_eq!(paste_payload("a\x03\x04\x1a\x7f\0b", false), b"ab");
        assert_eq!(paste_payload("a\x03\rb", true), b"\x1b[200~a\rb\x1b[201~");
    }

    #[test]
    fn paste_payload_keeps_regular_text() {
        let text = "ação 日本語 👩‍💻\n\tindented\r\nend";
        assert_eq!(paste_payload(text, false), text.as_bytes());
        assert_eq!(
            paste_payload(text, true),
            format!("\x1b[200~{text}\x1b[201~").into_bytes()
        );
    }

    #[test]
    fn encode_mouse_report_supports_sgr_utf8_and_normal() {
        let none = gpui::Modifiers::default();
        assert_eq!(
            encode_mouse_report(
                0,
                4,
                9,
                true,
                none,
                TermMode::MOUSE_REPORT_CLICK | TermMode::SGR_MOUSE
            ),
            Some(b"\x1b[<0;5;10M".to_vec())
        );
        assert_eq!(
            encode_mouse_report(
                2,
                4,
                9,
                false,
                none,
                TermMode::MOUSE_REPORT_CLICK | TermMode::SGR_MOUSE
            ),
            Some(b"\x1b[<2;5;10m".to_vec())
        );
        assert_eq!(
            encode_mouse_report(0, 0, 0, false, none, TermMode::MOUSE_REPORT_CLICK),
            Some(vec![27, b'[', b'M', 35, 33, 33])
        );
        assert!(
            encode_mouse_report(
                0,
                300,
                10,
                true,
                none,
                TermMode::MOUSE_REPORT_CLICK | TermMode::UTF8_MOUSE
            )
            .is_some()
        );
    }

    #[test]
    fn macos_natural_line_editing_shortcuts_encode_control_sequences() {
        let ks = |key: &str| gpui::Keystroke {
            modifiers: gpui::Modifiers {
                platform: true,
                ..Default::default()
            },
            key: key.to_string(),
            key_char: None,
        };
        assert_eq!(
            encode_keystroke_for_os(&ks("left"), TermMode::NONE, true),
            Some(vec![0x01])
        );
        assert_eq!(
            encode_keystroke_for_os(&ks("right"), TermMode::NONE, true),
            Some(vec![0x05])
        );
        assert_eq!(
            encode_keystroke_for_os(&ks("backspace"), TermMode::NONE, true),
            Some(vec![0x15])
        );
        assert_eq!(
            encode_keystroke_for_os(&ks("delete"), TermMode::NONE, true),
            Some(vec![0x0b])
        );
    }

    #[test]
    fn scroll_lines_for_overshoot_scales_with_distance() {
        let lh = px(20.0);
        assert_eq!(scroll_lines_for_overshoot(px(0.0), lh), 1);
        assert_eq!(scroll_lines_for_overshoot(px(29.0), lh), 1);
        assert_eq!(scroll_lines_for_overshoot(px(30.0), lh), 2);
        assert_eq!(scroll_lines_for_overshoot(px(80.0), lh), 4);
        assert_eq!(scroll_lines_for_overshoot(px(160.0), lh), 8);
    }

    #[cfg(unix)]
    #[gpui::test]
    async fn drag_selection_above_and_below_scrolls_and_extends_selection(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.executor().allow_parking();
        cx.update(|cx| {
            let mut state = crate::app_state::AppState::new();
            state.settings.shell = "/bin/sh".to_string();
            state.settings.ai_workspace_roots.clear();
            cx.set_global(state);
            crate::fonts::setup(cx);
        });

        let command = [
            "/bin/sh".to_string(),
            "-c".to_string(),
            "i=1; while [ $i -le 120 ]; do printf 'line-%03d\\n' $i; i=$((i+1)); done; sleep 20"
                .to_string(),
        ];
        let handle = cx.open_window(gpui::size(px(800.0), px(300.0)), |_, cx| {
            let state = cx.global::<crate::app_state::AppState>();
            let settings = state.settings.clone();
            let scheme = state.palettes[0].dark.clone();
            TermTab::new(
                u64::MAX - 1,
                settings,
                scheme,
                Some(&command),
                Some("/tmp"),
                None,
                None,
                cx,
            )
            .unwrap()
        });
        let mut vcx = gpui::VisualTestContext::from_window(handle.into(), cx);
        vcx.run_until_parked();

        // Wait until all 120 lines are printed into scrollback + viewport.
        let mut ready = false;
        for _ in 0..100 {
            vcx.run_until_parked();
            ready = handle
                .update(&mut vcx, |tab, _, _| {
                    let term = tab.backend.term.lock();
                    term.history_size() >= 80
                })
                .unwrap();
            if ready {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(ready, "expected terminal history to fill with 120 lines");

        let (bounds, cell_w, line_h, rows) = handle
            .update(&mut vcx, |tab, _, _| {
                (
                    tab.last_bounds.expect("bounds recorded"),
                    tab.last_cell_size.0,
                    tab.last_cell_size.1,
                    tab.backend.rows as usize,
                )
            })
            .unwrap();
        assert_eq!(
            handle
                .update(&mut vcx, |tab, _, _| tab.backend.display_offset())
                .unwrap(),
            0
        );

        // Start selection near the bottom of the visible viewport and drag above the top edge.
        let start_pos = Point::new(
            bounds.left() + cell_w * 7.0,
            bounds.top() + line_h * ((rows.saturating_sub(2)) as f32) + line_h * 0.5,
        );
        let above_top = Point::new(bounds.left() + cell_w * 0.2, bounds.top() - line_h * 2.0);
        vcx.simulate_mouse_down(
            start_pos,
            gpui::MouseButton::Left,
            gpui::Modifiers::default(),
        );
        vcx.run_until_parked();

        vcx.simulate_mouse_move(
            above_top,
            Some(gpui::MouseButton::Left),
            gpui::Modifiers::default(),
        );
        vcx.run_until_parked();

        // Holding outside the top edge continues scrolling up across timer ticks.
        vcx.executor().advance_clock(Duration::from_millis(200));
        vcx.run_until_parked();

        let (offset_after_up, sel_after_up) = handle
            .update(&mut vcx, |tab, _, _| {
                (
                    tab.backend.display_offset(),
                    tab.backend.selection_text().unwrap_or_default(),
                )
            })
            .unwrap();
        assert!(
            offset_after_up > 1,
            "expected dragging above top to scroll up, got offset {offset_after_up}"
        );
        let up_line_count = sel_after_up.lines().count();
        assert!(
            up_line_count > rows,
            "expected selection to span more than {rows} visible rows, got {up_line_count}: {sel_after_up:?}"
        );

        // Now drag below the bottom edge to scroll back down and shrink/move the selection.
        let below_bottom = Point::new(
            bounds.left() + cell_w * 7.0,
            bounds.top() + line_h * (rows as f32) + line_h * 2.0,
        );
        vcx.simulate_mouse_move(
            below_bottom,
            Some(gpui::MouseButton::Left),
            gpui::Modifiers::default(),
        );
        vcx.executor().advance_clock(Duration::from_millis(120));
        vcx.run_until_parked();

        let offset_after_down = handle
            .update(&mut vcx, |tab, _, _| tab.backend.display_offset())
            .unwrap();
        assert!(
            offset_after_down < offset_after_up,
            "expected dragging below bottom to scroll down from {offset_after_up}, got {offset_after_down}"
        );

        // Releasing outside the terminal surface must stop selection and autoscroll.
        vcx.simulate_mouse_up(
            below_bottom,
            gpui::MouseButton::Left,
            gpui::Modifiers::default(),
        );
        vcx.run_until_parked();

        let is_selecting = handle
            .update(&mut vcx, |tab, window, _| {
                let selecting = tab.is_selecting;
                tab.closing = true;
                tab.cleanup_hook_status();
                tab.backend.hangup();
                window.remove_window();
                selecting
            })
            .unwrap();
        assert!(
            !is_selecting,
            "mouse up outside terminal must stop selection"
        );
    }
}
