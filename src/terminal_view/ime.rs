use gpui::{Bounds, Context, EntityInputHandler, Pixels, Point, UTF16Selection, Window};

use super::TermTab;

impl TermTab {
    fn write_ime_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if text.is_empty() {
            return;
        }
        self.pending_command = None;
        if self.settings.scroll_on_keystroke {
            self.backend.scroll_to_bottom();
        }
        self.cursor_blink_on = true;
        self.backend.write_bytes(text.as_bytes());
        cx.notify();
    }

    fn ime_utf16_slice(
        s: &str,
        range_utf16: &std::ops::Range<usize>,
    ) -> (std::ops::Range<usize>, String) {
        let mut utf8_start = 0;
        let mut utf8_end = 0;
        let mut utf16_pos = 0;
        for ch in s.chars() {
            if utf16_pos < range_utf16.start {
                utf8_start += ch.len_utf8();
            }
            if utf16_pos < range_utf16.end {
                utf8_end += ch.len_utf8();
            } else {
                break;
            }
            utf16_pos += ch.len_utf16();
        }
        let clamped_start = range_utf16.start.min(utf16_pos);
        let clamped_end = range_utf16.end.min(utf16_pos).max(clamped_start);
        (
            clamped_start..clamped_end,
            s[utf8_start..utf8_end].to_string(),
        )
    }
}

impl EntityInputHandler for TermTab {
    fn text_for_range(
        &mut self,
        range_utf16: std::ops::Range<usize>,
        actual_range: &mut Option<std::ops::Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let marked = self.ime_marked_text.as_deref()?;
        let (clamped, slice) = Self::ime_utf16_slice(marked, &range_utf16);
        actual_range.replace(clamped);
        Some(slice)
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let len = self
            .ime_marked_text
            .as_ref()
            .map_or(0, |s| s.encode_utf16().count());
        Some(UTF16Selection {
            range: len..len,
            reversed: false,
        })
    }

    fn set_selected_text_range(
        &mut self,
        _range_utf16: std::ops::Range<usize>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(
            self.ime_marked_text
                .as_ref()
                .map_or(0, |s| s.encode_utf16().count()),
        )
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<std::ops::Range<usize>> {
        self.ime_marked_text
            .as_ref()
            .filter(|s| !s.is_empty())
            .map(|s| 0..s.encode_utf16().count())
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ime_marked_text = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        _range_utf16: Option<std::ops::Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ime_marked_text = None;
        self.write_ime_text(new_text, cx);
        window.notify_text_input_changed(&self.focus_handle);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _range_utf16: Option<std::ops::Range<usize>>,
        new_text: &str,
        _new_selected_range_utf16: Option<std::ops::Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ime_marked_text = if new_text.is_empty() {
            None
        } else {
            Some(new_text.to_string())
        };
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: std::ops::Range<usize>,
        bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let term_bounds = self.last_bounds.unwrap_or(bounds);
        let (cell_w, line_h) = self.last_cell_size;
        let cursor = self.backend.cursor_grid_point();
        let row = (cursor.line.0.max(0)) as f32;
        let col = cursor.column.0 as f32;
        Some(Bounds::new(
            Point::new(
                term_bounds.left() + cell_w * col,
                term_bounds.top() + line_h * row,
            ),
            gpui::size(cell_w, line_h),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: std::ops::Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        _point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}
