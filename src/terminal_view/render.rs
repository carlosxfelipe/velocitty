use std::time::Duration;

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::point_to_viewport;
use alacritty_terminal::vte::ansi::{
    Color as AnsiColor, CursorShape as AnsiCursorShape, NamedColor,
};
use gpui::{
    Bounds, Context, Font, FontStyle, FontWeight, Hsla, Point, SharedString, StrikethroughStyle,
    TextAlign, TextRun, UnderlineStyle, Window, fill, outline, px,
};

use crate::app_state::ui_scale;
use crate::config::{CursorShape, ScrollbarVisibility};
use crate::palette::{PaletteScheme, RgbColor};

use super::{SETTLE_MS, TermTab};

#[derive(Clone)]
struct CellSpan {
    col_start: usize,
    col_end: usize,
    text: String,
    fg: Hsla,
    bold: bool,
    italic: bool,
    underline: bool,
    strikeout: bool,
}

#[derive(Clone)]
struct BgQuad {
    col_start: usize,
    col_end: usize,
    color: Hsla,
}

#[derive(Clone)]
struct RowRenderData {
    row_idx: usize,
    bg_quads: Vec<BgQuad>,
    spans: Vec<CellSpan>,
}

pub(super) struct RenderFrame {
    rows: usize,
    cell_width: gpui::Pixels,
    line_height: gpui::Pixels,
    font_size: gpui::Pixels,
    font_family: SharedString,
    disable_ligatures: bool,
    window_blur: bool,
    bg_color: Hsla,
    fg_color: Hsla,
    rows_data: Vec<RowRenderData>,
    cursor: Option<(usize, usize, CursorShape, bool)>,
    display_offset: usize,
    history_size: usize,
    scrollbars: ScrollbarVisibility,
    ime_marked_text: Option<String>,
}

impl TermTab {
    pub(super) fn snapshot_frame(
        &mut self,
        bounds: Bounds<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> RenderFrame {
        let scale = ui_scale(window);
        let font_family: SharedString = self.settings.effective_font_family().to_string().into();
        let mut font_size = px(self.settings.effective_font_size() * scale);
        let regular_font =
            crate::fonts::terminal_font(font_family.as_ref(), self.settings.disable_ligatures);
        let text_system = window.text_system().clone();
        let font_id = text_system.resolve_font(&regular_font);

        let raw_width = text_system
            .advance(font_id, font_size, 'M')
            .map(|s| s.width)
            .unwrap_or_else(|_| font_size * 0.6);
        let mut cell_width = raw_width * self.settings.column_spacing;
        if cfg!(target_os = "linux") {
            let (cell, size) = crate::fonts::snap_cell(
                f32::from(raw_width),
                f32::from(font_size),
                self.settings.column_spacing,
                window.scale_factor(),
            );
            cell_width = px(cell);
            font_size = px(size);
        }
        let cell_width = cell_width.max(px(4.0 * scale));
        let line_height = (font_size * 1.35 * self.settings.line_spacing)
            .ceil()
            .max(px(10.0 * scale));

        let cols = ((bounds.size.width / cell_width).floor() as i32).clamp(2, 400) as u16;
        let rows = ((bounds.size.height / line_height).floor() as i32).clamp(1, 200) as u16;

        self.last_bounds = Some(bounds);
        self.last_cell_size = (cell_width, line_height);

        if (cols, rows) != self.last_size {
            self.last_size = (cols, rows);
            self.backend.resize(
                cols,
                rows,
                f32::from(cell_width).round() as u16,
                f32::from(line_height).round() as u16,
            );
            if self.created_at.elapsed() >= Duration::from_millis(SETTLE_MS) {
                self.show_hud(format!("{cols} × {rows}"), cx);
            }
        }

        let term = self.backend.term.lock();
        let content = term.renderable_content();
        let display_offset = content.display_offset;
        let history_size = term.history_size();
        let screen_lines = term.screen_lines();
        let num_cols = term.columns();

        let mut rows_cells: Vec<Vec<(AnsiColor, AnsiColor, Flags, char, bool)>> =
            vec![Vec::with_capacity(num_cols); screen_lines];

        for indexed in content.display_iter {
            let Some(vp) = point_to_viewport(display_offset, indexed.point) else {
                continue;
            };
            if vp.line >= screen_lines || vp.column.0 >= num_cols {
                continue;
            }
            let selected = content.selection.is_some_and(|sel| {
                sel.contains_cell(&indexed, content.cursor.point, content.cursor.shape)
            });
            let cell = indexed.cell;
            if rows_cells[vp.line].len() <= vp.column.0 {
                rows_cells[vp.line].resize(
                    vp.column.0 + 1,
                    (
                        AnsiColor::Named(NamedColor::Foreground),
                        AnsiColor::Named(NamedColor::Background),
                        Flags::empty(),
                        ' ',
                        false,
                    ),
                );
            }
            rows_cells[vp.line][vp.column.0] = (cell.fg, cell.bg, cell.flags, cell.c, selected);
        }

        let cursor_vp = if content.cursor.shape != AnsiCursorShape::Hidden {
            point_to_viewport(display_offset, content.cursor.point).and_then(|vp| {
                if vp.line < screen_lines && vp.column.0 < num_cols {
                    Some((
                        vp.column.0,
                        vp.line,
                        self.settings.cursor_shape,
                        self.cursor_blink_on || !window.is_window_active(),
                    ))
                } else {
                    None
                }
            })
        } else {
            None
        };
        drop(term);

        let default_bg = self.scheme.background.to_hsla();
        let default_fg = self.scheme.foreground.to_hsla();
        let sel_bg = self.scheme.remote.to_rgba(0.35);
        let bold_is_bright = self.settings.bold_is_bright;

        let mut rows_data = Vec::with_capacity(screen_lines);
        for (row_idx, row_cells) in rows_cells.into_iter().enumerate() {
            let mut bg_quads: Vec<BgQuad> = Vec::new();
            let mut spans: Vec<CellSpan> = Vec::new();

            for (col_idx, (raw_fg, raw_bg, flags, ch, selected)) in
                row_cells.into_iter().enumerate()
            {
                if flags.contains(Flags::WIDE_CHAR_SPACER)
                    || flags.contains(Flags::LEADING_WIDE_CHAR_SPACER)
                {
                    continue;
                }
                let bold = flags.contains(Flags::BOLD);
                let italic = flags.contains(Flags::ITALIC);
                let underline = flags.intersects(Flags::UNDERLINE | Flags::DOUBLE_UNDERLINE);
                let strikeout = flags.contains(Flags::STRIKEOUT);

                let mut fg = resolve_ansi_color(raw_fg, &self.scheme, bold && bold_is_bright);
                let mut bg = resolve_ansi_color(raw_bg, &self.scheme, false);

                if flags.contains(Flags::INVERSE) {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if flags.contains(Flags::DIM) {
                    fg = fg.opacity(0.66);
                }
                if flags.contains(Flags::HIDDEN) {
                    fg = bg;
                }
                if selected {
                    bg = sel_bg;
                }

                if bg != default_bg {
                    if let Some(last) = bg_quads.last_mut()
                        && last.color == bg
                        && last.col_end == col_idx
                    {
                        last.col_end = col_idx + 1;
                    } else {
                        bg_quads.push(BgQuad {
                            col_start: col_idx,
                            col_end: col_idx + 1,
                            color: bg,
                        });
                    }
                }

                let display_ch = if ch == '\0' { ' ' } else { ch };
                let is_space = display_ch == ' ' && !underline && !strikeout;
                if is_space {
                    continue;
                }

                if let Some(last) = spans.last_mut()
                    && last.col_end == col_idx
                    && last.fg == fg
                    && last.bold == bold
                    && last.italic == italic
                    && last.underline == underline
                    && last.strikeout == strikeout
                {
                    last.text.push(display_ch);
                    last.col_end = col_idx + 1;
                } else {
                    let mut text = String::with_capacity(8);
                    text.push(display_ch);
                    spans.push(CellSpan {
                        col_start: col_idx,
                        col_end: col_idx + 1,
                        text,
                        fg,
                        bold,
                        italic,
                        underline,
                        strikeout,
                    });
                }
            }

            rows_data.push(RowRenderData {
                row_idx,
                bg_quads,
                spans,
            });
        }

        RenderFrame {
            rows: screen_lines,
            cell_width,
            line_height,
            font_size,
            font_family,
            disable_ligatures: self.settings.disable_ligatures,
            window_blur: self.settings.window_blur,
            bg_color: self
                .scheme
                .background
                .to_rgba(self.settings.effective_window_opacity()),
            fg_color: default_fg,
            rows_data,
            cursor: cursor_vp,
            display_offset,
            history_size,
            scrollbars: self.settings.scrollbars,
            ime_marked_text: self.ime_marked_text.clone(),
        }
    }
}

pub(super) fn paint_terminal_frame(
    bounds: Bounds<gpui::Pixels>,
    frame: &RenderFrame,
    focused: bool,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    if !frame.window_blur {
        window.paint_quad(fill(bounds, frame.bg_color));
    }

    for row in &frame.rows_data {
        let y = bounds.top() + frame.line_height * row.row_idx as f32;
        for quad in &row.bg_quads {
            let x = bounds.left() + frame.cell_width * quad.col_start as f32;
            let w = frame.cell_width * (quad.col_end - quad.col_start) as f32;
            window.paint_quad(fill(
                Bounds::new(Point::new(x, y), gpui::size(w, frame.line_height)),
                quad.color,
            ));
        }

        for span in &row.spans {
            let base_font =
                crate::fonts::terminal_font(frame.font_family.as_ref(), frame.disable_ligatures);
            let mut f = Font {
                weight: if span.bold {
                    FontWeight::BOLD
                } else {
                    FontWeight::NORMAL
                },
                style: if span.italic {
                    FontStyle::Italic
                } else {
                    FontStyle::Normal
                },
                ..base_font
            };
            if span.bold {
                f = f.bold();
            }
            if span.italic {
                f = f.italic();
            }
            let run = TextRun {
                len: span.text.len(),
                font: f,
                color: span.fg,
                background_color: None,
                underline: span.underline.then_some(UnderlineStyle {
                    thickness: px(1.0),
                    color: Some(span.fg),
                    wavy: false,
                }),
                strikethrough: span.strikeout.then_some(StrikethroughStyle {
                    thickness: px(1.0),
                    color: Some(span.fg),
                }),
            };
            let origin = Point::new(bounds.left() + frame.cell_width * span.col_start as f32, y);
            let shaped = window.text_system().shape_line(
                SharedString::from(span.text.clone()),
                frame.font_size,
                &[run],
                Some(frame.cell_width),
            );
            let _ = shaped.paint(origin, frame.line_height, TextAlign::Left, None, window, cx);
        }
    }

    if let Some((col, row, shape, visible)) = frame.cursor
        && visible
    {
        let cx_pos = bounds.left() + frame.cell_width * col as f32;
        let cy_pos = bounds.top() + frame.line_height * row as f32;
        let cursor_rect = Bounds::new(
            Point::new(cx_pos, cy_pos),
            gpui::size(frame.cell_width, frame.line_height),
        );
        match shape {
            CursorShape::Block => {
                if focused {
                    window.paint_quad(fill(cursor_rect, frame.fg_color.opacity(0.65)));
                } else {
                    window.paint_quad(outline(
                        cursor_rect,
                        frame.fg_color.opacity(0.65),
                        Default::default(),
                    ));
                }
            }
            CursorShape::IBeam => {
                let beam = Bounds::new(
                    Point::new(cx_pos, cy_pos),
                    gpui::size(px(2.0), frame.line_height),
                );
                window.paint_quad(fill(beam, frame.fg_color));
            }
            CursorShape::Underline => {
                let bar = Bounds::new(
                    Point::new(cx_pos, cy_pos + frame.line_height - px(2.0)),
                    gpui::size(frame.cell_width, px(2.0)),
                );
                window.paint_quad(fill(bar, frame.fg_color));
            }
        }
    }

    if let Some(marked) = frame.ime_marked_text.as_deref()
        && !marked.is_empty()
        && let Some((col, row, _, _)) = frame.cursor
    {
        let mx = bounds.left() + frame.cell_width * col as f32;
        let my = bounds.top() + frame.line_height * row as f32;
        let run = TextRun {
            len: marked.len(),
            font: crate::fonts::terminal_font(frame.font_family.as_ref(), frame.disable_ligatures),
            color: frame.fg_color,
            background_color: (!frame.window_blur).then_some(frame.bg_color),
            underline: Some(UnderlineStyle {
                thickness: px(1.0),
                color: Some(frame.fg_color),
                wavy: false,
            }),
            strikethrough: None,
        };
        let shaped = window.text_system().shape_line(
            SharedString::from(marked.to_string()),
            frame.font_size,
            &[run],
            Some(frame.cell_width),
        );
        let _ = shaped.paint(
            Point::new(mx, my),
            frame.line_height,
            TextAlign::Left,
            None,
            window,
            cx,
        );
    }

    let show_sb = match frame.scrollbars {
        ScrollbarVisibility::Never => false,
        ScrollbarVisibility::Always => frame.history_size > 0,
        ScrollbarVisibility::System => frame.display_offset > 0,
    };
    if show_sb && frame.history_size > 0 {
        let scale = ui_scale(window);
        let total = (frame.history_size + frame.rows) as f32;
        let view_frac = (frame.rows as f32 / total).clamp(0.05, 1.0);
        let top_frac = ((frame.history_size - frame.display_offset) as f32 / total).clamp(0.0, 1.0);
        let track_h = bounds.size.height;
        let thumb_h = (track_h * view_frac).max(px(20.0 * scale));
        let thumb_y = bounds.top() + (track_h - thumb_h) * (top_frac / (1.0 - view_frac).max(0.01));
        let sb_rect = Bounds::new(
            Point::new(bounds.right() - px(6.0 * scale), thumb_y),
            gpui::size(px(4.0 * scale), thumb_h),
        );
        window.paint_quad(fill(sb_rect, frame.fg_color.opacity(0.32)));
    }
}

fn resolve_ansi_color(color: AnsiColor, scheme: &PaletteScheme, bold_bright: bool) -> Hsla {
    match color {
        AnsiColor::Named(named) => {
            let idx = match named {
                NamedColor::Foreground | NamedColor::BrightForeground => {
                    return scheme.foreground.to_hsla();
                }
                NamedColor::DimForeground => return scheme.foreground.to_rgba(0.66),
                NamedColor::Background => return scheme.background.to_hsla(),
                NamedColor::Cursor => return scheme.foreground.to_hsla(),
                NamedColor::Black => 0,
                NamedColor::Red => 1,
                NamedColor::Green => 2,
                NamedColor::Yellow => 3,
                NamedColor::Blue => 4,
                NamedColor::Magenta => 5,
                NamedColor::Cyan => 6,
                NamedColor::White => 7,
                NamedColor::BrightBlack => 8,
                NamedColor::BrightRed => 9,
                NamedColor::BrightGreen => 10,
                NamedColor::BrightYellow => 11,
                NamedColor::BrightBlue => 12,
                NamedColor::BrightMagenta => 13,
                NamedColor::BrightCyan => 14,
                NamedColor::BrightWhite => 15,
                NamedColor::DimBlack => return scheme.ansi[0].to_rgba(0.66),
                NamedColor::DimRed => return scheme.ansi[1].to_rgba(0.66),
                NamedColor::DimGreen => return scheme.ansi[2].to_rgba(0.66),
                NamedColor::DimYellow => return scheme.ansi[3].to_rgba(0.66),
                NamedColor::DimBlue => return scheme.ansi[4].to_rgba(0.66),
                NamedColor::DimMagenta => return scheme.ansi[5].to_rgba(0.66),
                NamedColor::DimCyan => return scheme.ansi[6].to_rgba(0.66),
                NamedColor::DimWhite => return scheme.ansi[7].to_rgba(0.66),
            };
            let adjusted = if bold_bright && idx < 8 { idx + 8 } else { idx };
            scheme.ansi[adjusted].to_hsla()
        }
        AnsiColor::Indexed(idx) => indexed_color(idx, scheme, bold_bright),
        AnsiColor::Spec(rgb) => RgbColor::new(rgb.r, rgb.g, rgb.b).to_hsla(),
    }
}

fn indexed_color(idx: u8, scheme: &PaletteScheme, bold_bright: bool) -> Hsla {
    let adjusted = if bold_bright && idx < 8 { idx + 8 } else { idx };
    scheme.indexed_rgb(adjusted).to_hsla()
}
