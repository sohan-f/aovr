#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color(pub u8, pub u8, pub u8);

pub const ACCENT: Color = Color(157, 122, 240);
pub const ACCENT_DIM: Color = Color(120, 95, 180);
pub const ACCENT_HI: Color = Color(200, 175, 255);
pub const FG: Color = Color(235, 230, 250);
pub const FG_MID: Color = Color(165, 155, 190);
pub const FG_DIM: Color = Color(95, 88, 120);
pub const PANEL_BG: Color = Color(22, 18, 35);
pub const C_OK: Color = Color(80, 220, 150);
pub const C_WARN: Color = Color(240, 180, 60);
pub const C_ERR: Color = Color(240, 90, 90);
pub const SEL_BG: Color = Color(48, 32, 95);
pub const SEL_FG: Color = Color(225, 210, 255);
pub const RULE_FG: Color = Color(55, 45, 75);

pub const NARROW: u16 = 56;

/// Style patched onto a cell; `None` keeps the cell's existing fg/bg.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub fg: Option<Color>,
    pub bg: Option<Color>,
    pub bold: bool,
    pub dim: bool,
}

impl Style {
    pub const fn fg(mut self, color: Color) -> Self {
        self.fg = Some(color);
        self
    }

    pub const fn bg(mut self, color: Color) -> Self {
        self.bg = Some(color);
        self
    }

    pub const fn bold(mut self) -> Self {
        self.bold = true;
        self
    }

    pub const fn dim(mut self) -> Self {
        self.dim = true;
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

impl Rect {
    pub const fn new(x: u16, y: u16, width: u16, height: u16) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn contains(&self, x: u16, y: u16) -> bool {
        (x as u32) >= self.x as u32
            && (x as u32) < self.x as u32 + self.width as u32
            && (y as u32) >= self.y as u32
            && (y as u32) < self.y as u32 + self.height as u32
    }
}
