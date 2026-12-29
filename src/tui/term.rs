//! Agent screen on the client side.

use super::select::Row;
use crate::proto::{FRAME_DATA, FRAME_SIZE, FRAME_SNAPSHOT};
use crate::session::nz;
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Modifier, Style};

const SCROLLBACK: usize = 3000;

pub struct Term {
    parser: vt100::Parser,
    pub cols: u16,
    pub rows: u16,
}

impl Term {
    pub fn new() -> Self {
        Self {
            parser: vt100::Parser::new(nz(24), nz(80), SCROLLBACK),
            cols: 80,
            rows: 24,
        }
    }

    pub fn feed(&mut self, kind: u8, data: &[u8]) {
        match (kind, data) {
            (FRAME_SIZE, [c0, c1, r0, r1]) => {
                self.cols = u16::from_le_bytes([*c0, *c1]).max(1);
                self.rows = u16::from_le_bytes([*r0, *r1]).max(1);
                self.parser.set_size(nz(self.rows), nz(self.cols));
            }
            (FRAME_SNAPSHOT, _) => {
                self.parser = vt100::Parser::new(nz(self.rows), nz(self.cols), SCROLLBACK);
                self.parser.process(data);
            }
            (FRAME_DATA, _) => self.parser.process(data),
            _ => {}
        }
    }

    pub fn screen(&self) -> &vt100::Screen {
        self.parser.screen()
    }

    pub fn scroll(&mut self, by: i32) {
        let s = self.parser.screen_mut();
        let to = (s.scrollback() as i64 + by as i64).max(0) as usize;
        s.set_scrollback(to);
    }

    pub fn scrolled(&self) -> usize {
        self.screen().scrollback()
    }

    pub fn scroll_to_bottom(&mut self) {
        self.parser.screen_mut().set_scrollback(0);
    }

    /// How many rows are hidden above if there is less room than rows. The cursor stays visible.
    fn skip(&self, height: u16) -> u16 {
        let (cur, _) = self.screen().cursor_position();
        self.rows
            .saturating_sub(height)
            .min(cur.saturating_sub(height / 2))
    }

    /// Number of the first visible line, counted from the beginning of the history.
    pub fn top(&self, height: u16) -> usize {
        let s = self.screen();
        s.scrollback_len() - s.scrollback() + self.skip(height) as usize
    }

    /// Lines from the history and the screen.
    pub fn lines(&mut self, from: usize, to: usize) -> Vec<Row> {
        let (cols, rows) = (self.cols, self.rows as usize);
        let s = self.parser.screen_mut();
        let (was, len) = (s.scrollback(), s.scrollback_len());
        let mut out = vec![];
        for n in from..to.min(len + rows) {
            s.set_scrollback(len.saturating_sub(n));
            let y = n.saturating_sub(len) as u16;
            let cells = (0..cols).filter_map(|x| {
                let c = s.cell(y, x).filter(|c| !c.is_wide_continuation())?;
                let t = if c.has_contents() { c.contents() } else { " " };
                Some((x, t.to_string()))
            });
            out.push(Row {
                cells: cells.collect(),
                wrapped: s.row_wrapped(y),
                from: 0,
                edge: Some(cols),
            });
        }
        s.set_scrollback(was);
        out
    }

    /// Draws the screen and returns the cursor position. If there is less room than rows, the bottom is visible.
    pub fn draw(&self, area: Rect, buf: &mut Buffer) -> Option<Position> {
        let s = self.screen();
        let skip = self.skip(area.height);
        for y in 0..area.height.min(self.rows) {
            for x in 0..area.width.min(self.cols) {
                let Some(cell) = s.cell(y + skip, x) else {
                    continue;
                };
                let Some(out) = buf.cell_mut((area.x + x, area.y + y)) else {
                    continue;
                };
                if cell.is_wide_continuation() {
                    continue;
                }
                let text = if cell.has_contents() {
                    cell.contents()
                } else {
                    " "
                };
                // A wide character in the last column would stick out over the border.
                let cut = cell.is_wide() && x + 1 >= area.width;
                out.set_symbol(if cut { " " } else { text });
                out.set_style(style(cell));
            }
        }
        let (r, c) = s.cursor_position();
        let y = r.checked_sub(skip)?;
        (!s.hide_cursor() && self.scrolled() == 0 && y < area.height && c < area.width)
            .then(|| Position::new(area.x + c, area.y + y))
    }
}

fn color(c: vt100::Color) -> Color {
    match c {
        vt100::Color::Default => Color::Reset,
        vt100::Color::Idx(i) => Color::Indexed(i),
        vt100::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}

fn style(c: &vt100::Cell) -> Style {
    let mut m = Modifier::empty();
    for (on, f) in [
        (c.bold(), Modifier::BOLD),
        (c.dim(), Modifier::DIM),
        (c.italic(), Modifier::ITALIC),
        (c.underline(), Modifier::UNDERLINED),
        (c.inverse(), Modifier::REVERSED),
    ] {
        if on {
            m |= f;
        }
    }
    Style::new()
        .fg(color(c.fgcolor()))
        .bg(color(c.bgcolor()))
        .add_modifier(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scroll_shows_history() {
        let mut t = Term::new();
        let text: String = (0..100).map(|i| format!("line {i}\r\n")).collect();
        t.feed(FRAME_DATA, text.as_bytes());
        let top = |t: &Term| t.screen().contents_between(0, 0, 0, 6);
        let before = top(&t);
        t.scroll(10);
        assert_eq!(t.scrolled(), 10);
        assert_ne!(top(&t), before, "scrolling did not change the visible rows");
        // A size frame with the same size comes often; it must not drop the position.
        t.feed(FRAME_SIZE, &[80, 0, 24, 0]);
        assert_eq!(
            t.scrolled(),
            10,
            "same-size frame reset the scroll position"
        );
    }
}
