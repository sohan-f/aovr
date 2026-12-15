//! Cell-buffer renderer: views draw into a [`Buffer`]; [`Renderer`]
//! diffs frames and emits only changed ANSI runs.

use alloc::{format, string::String, vec::Vec};

use crate::{error::Result, sys};

use super::theme::{PANEL_BG, Rect, Style};

#[derive(Clone, Debug)]
pub struct Span {
    content: String,
    style: Style,
}

impl Span {
    pub fn raw(content: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            style: Style::default(),
        }
    }

    pub fn styled(content: impl Into<String>, style: Style) -> Self {
        Self {
            content: content.into(),
            style,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Line {
    spans: Vec<Span>,
}

impl Line {
    pub fn width(&self) -> u16 {
        self.spans
            .iter()
            .flat_map(|span| span.content.chars())
            .fold(0u16, |acc, c| acc.saturating_add(char_width(c)))
    }
}

impl From<Vec<Span>> for Line {
    fn from(spans: Vec<Span>) -> Self {
        Self { spans }
    }
}

impl From<&str> for Line {
    fn from(text: &str) -> Self {
        Self {
            spans: vec![Span::raw(text)],
        }
    }
}

#[derive(Clone, PartialEq)]
struct Cell {
    symbol: char,
    style: Style,
}

impl Cell {
    fn blank() -> Self {
        Self {
            symbol: ' ',
            style: Style {
                bg: Some(PANEL_BG),
                ..Style::default()
            },
        }
    }

    // Patch: unset fg/bg fields keep the cell's existing values.
    fn apply(&mut self, style: Style) {
        if style.fg.is_some() {
            self.style.fg = style.fg;
        }
        if style.bg.is_some() {
            self.style.bg = style.bg;
        }
        self.style.bold |= style.bold;
        self.style.dim |= style.dim;
    }
}

pub struct Buffer {
    width: u16,
    height: u16,
    cells: Vec<Cell>,
}

impl Buffer {
    pub fn new(width: u16, height: u16) -> Self {
        Self {
            width,
            height,
            cells: vec![Cell::blank(); width as usize * height as usize],
        }
    }

    fn index(&self, x: u16, y: u16) -> usize {
        y as usize * self.width as usize + x as usize
    }

    pub fn fill(&mut self, area: Rect, style: Style) {
        let y_end = area.y.saturating_add(area.height).min(self.height);
        let x_end = area.x.saturating_add(area.width).min(self.width);
        for y in area.y..y_end {
            for x in area.x..x_end {
                let idx = self.index(x, y);
                self.cells[idx] = Cell::blank();
                self.cells[idx].apply(style);
            }
        }
    }

    /// Draw `line` clipped to `max_width`. Wide chars use a `'\0'`
    /// continuation cell so the diff skips them.
    pub fn set_line(&mut self, x: u16, y: u16, line: &Line, max_width: u16) {
        if x >= self.width || y >= self.height || max_width == 0 {
            return;
        }
        let limit = x.saturating_add(max_width).min(self.width);
        let mut col = x;
        'spans: for span in &line.spans {
            for ch in span.content.chars() {
                let w = char_width(ch);
                if w == 0 {
                    continue;
                }
                if col.saturating_add(w) > limit {
                    break 'spans;
                }
                let idx = self.index(col, y);
                self.cells[idx].symbol = ch;
                self.cells[idx].apply(span.style);
                if w == 2 {
                    let cont = idx + 1;
                    self.cells[cont].symbol = '\0';
                    self.cells[cont].apply(span.style);
                }
                col = col.saturating_add(w);
            }
        }
    }
}

pub struct Renderer {
    prev: Option<Buffer>,
}

impl Renderer {
    pub fn new() -> Result<Self> {
        sys::write_all(1, b"\x1b[?25l")?;
        Ok(Self { prev: None })
    }

    pub fn draw(&mut self, buf: Buffer) -> Result<()> {
        let resized = self
            .prev
            .as_ref()
            .is_some_and(|prev| prev.width != buf.width || prev.height != buf.height);
        let prev_cells = self.prev.as_ref().map(|prev| prev.cells.as_slice());

        let mut out: Vec<u8> = Vec::with_capacity(8192);
        if resized {
            out.extend_from_slice(b"\x1b[2J");
        }

        for y in 0..buf.height {
            let mut x = 0;
            while x < buf.width {
                let idx = buf.index(x, y);
                let cell = &buf.cells[idx];
                if cell.symbol == '\0'
                    || (!resized
                        && prev_cells
                            .and_then(|cells| cells.get(idx))
                            .is_some_and(|prev_cell| prev_cell == cell))
                {
                    x += 1;
                    continue;
                }
                out.extend_from_slice(format!("\x1b[{};{}H", y + 1, x + 1).as_bytes());
                let mut style: Option<Style> = None;
                while x < buf.width {
                    let idx = buf.index(x, y);
                    let cell = &buf.cells[idx];
                    if cell.symbol == '\0'
                        || (!resized
                            && prev_cells
                                .and_then(|cells| cells.get(idx))
                                .is_some_and(|prev_cell| prev_cell == cell))
                    {
                        break;
                    }
                    if style != Some(cell.style) {
                        apply_style(&mut out, cell.style);
                        style = Some(cell.style);
                    }
                    let w = char_width(cell.symbol).max(1);
                    let mut encoded = [0u8; 4];
                    out.extend_from_slice(cell.symbol.encode_utf8(&mut encoded).as_bytes());
                    x = x.saturating_add(w);
                }
            }
        }

        out.extend_from_slice(b"\x1b[0m");
        sys::write_all(1, &out)?;
        self.prev = Some(buf);
        Ok(())
    }
}

fn apply_style(out: &mut Vec<u8>, style: Style) {
    out.extend_from_slice(b"\x1b[0m");
    if let Some(color) = style.fg {
        out.extend_from_slice(format!("\x1b[38;2;{};{};{}m", color.0, color.1, color.2).as_bytes());
    }
    if let Some(color) = style.bg {
        out.extend_from_slice(format!("\x1b[48;2;{};{};{}m", color.0, color.1, color.2).as_bytes());
    }
    if style.bold {
        out.extend_from_slice(b"\x1b[1m");
    }
    if style.dim {
        out.extend_from_slice(b"\x1b[2m");
    }
}

/// 0 for controls, 2 for wide ranges, 1 otherwise (incl. private-use icons).
fn char_width(c: char) -> u16 {
    let cp = c as u32;
    if cp < 0x20 || (0x7f..0xa0).contains(&cp) {
        return 0;
    }
    if matches!(
        cp,
        0x1100..=0x115f
            | 0x2329..=0x232a
            | 0x2e80..=0x303e
            | 0x3040..=0xa4cf
            | 0xac00..=0xd7a3
            | 0xf900..=0xfaff
            | 0xfe10..=0xfe19
            | 0xfe30..=0xfe6f
            | 0xff00..=0xff60
            | 0xffe0..=0xffe6
            | 0x1f300..=0x1f64f
            | 0x1f680..=0x1f6ff
            | 0x1f900..=0x1f9ff
            | 0x1fa70..=0x1faff
            | 0x20000..=0x2fffd
            | 0x30000..=0x3fffd
    ) {
        2
    } else {
        1
    }
}
