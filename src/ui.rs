//! Small shared pieces of Lantern's menus: dropdown rows and their pop-up lists.

use crate::gfx::{Align, Gfx, Hit};
use crate::settings::{theme, with_alpha};
use sdl2::pixels::Color;

const WHITE: Color = Color::RGBA(255, 255, 255, 255);
const INK: Color = Color::RGBA(12, 14, 20, 255);

/// Hit-list id for the options of an open dropdown (shared by every screen).
pub const POPUP_LIST: u8 = 8;

/// An open dropdown: its options and which one is highlighted.
pub struct Popup {
    /// The row (or control) that opened it.
    pub owner: usize,
    pub options: Vec<String>,
    pub sel: usize,
    /// Where it was opened (logical pixels): the list drops down from here.
    pub x: f32,
    pub y: f32,
    pub w: f32,
    /// Optional line above the options ("Are you sure?").
    pub title: Option<String>,
    /// Optional text colour per option (the selected one is filled with it instead).
    pub colors: Vec<Option<Color>>,
    /// Rows per column as last drawn: lists of 6 or more options spread across
    /// columns (filled top to bottom, then left to right) so they stay on screen.
    rows: std::cell::Cell<usize>,
}

/// Lists this long or longer spread across columns.
const WIDE_FROM: usize = 6;
/// Rows a column aims for before another column is added.
const ROWS_AIM: usize = 5;

impl Popup {
    pub fn new(owner: usize, options: Vec<String>, current: usize) -> Popup {
        Popup { owner, sel: current.min(options.len().saturating_sub(1)), options, x: 0.0, y: 0.0, w: 0.0, title: None, colors: Vec::new(), rows: std::cell::Cell::new(usize::MAX) }
    }

    pub fn nav(&mut self, up: bool, down: bool) {
        if up && self.sel > 0 {
            self.sel -= 1;
        }
        if down && self.sel + 1 < self.options.len() {
            self.sel += 1;
        }
    }

    /// Left / Right: the same row in the next column over (in a wide list). True if
    /// the selection moved.
    pub fn side(&mut self, right: bool) -> bool {
        let before = self.sel;
        let rows = self.rows.get().max(1);
        if rows >= self.options.len() {
            return false;
        }
        if right {
            if self.sel + rows < self.options.len() {
                self.sel += rows;
            } else if self.sel / rows + 1 < self.options.len().div_ceil(rows) {
                // The last column is short: its bottom entry.
                self.sel = self.options.len() - 1;
            }
        } else if self.sel >= rows {
            self.sel -= rows;
        }
        self.sel != before
    }

    /// Draws the list under (or, near the bottom of the screen, above) its row. Six or
    /// more options spread across columns, as many as fit on screen.
    pub fn draw(&self, gfx: &mut Gfx) {
        crate::deco::flush_edges(gfx);
        let row = 46.0;
        let th = if self.title.is_some() { 44.0 } else { 0.0 };
        let n = self.options.len();
        let tw = self.title.as_ref().map(|t| gfx.measure(t, 18.0, true).0 + 48.0).unwrap_or(0.0);
        let col_w = self.options.iter().map(|o| gfx.measure(&crate::title_case(o), 20.0, true).0 + 56.0).fold(0.0, f32::max);
        let lw = gfx.lw();
        let mut cols = if n >= WIDE_FROM { n.div_ceil(ROWS_AIM).max(2) } else { 1 };
        // No wider than the screen; then no taller than the screen.
        let fit = (((lw - 48.0) / col_w.max(1.0)).floor() as usize).max(1);
        cols = cols.min(fit);
        while cols < fit && (n.div_ceil(cols) as f32 * row + 16.0 + th) > 1000.0 {
            cols += 1;
        }
        let rows = n.div_ceil(cols).max(1);
        self.rows.set(rows);
        let h = rows as f32 * row + 16.0 + th;
        let col_w = if cols == 1 { col_w.max(self.w.max(320.0).max(tw)) } else { col_w.max((self.w.max(320.0).max(tw) - 16.0) / cols as f32) };
        let w = col_w * cols as f32 + if cols > 1 { 16.0 } else { 0.0 };
        // Keep it on screen.
        let x = self.x.min(gfx.lw() - w - 24.0).max(24.0);
        let y = if self.y + h > 1040.0 { (self.y - h - 52.0).max(20.0) } else { self.y };
        // Shadow, then the panel.
        if crate::skin::current() != crate::skin::Skin::Glass {
            crate::rounded_rect(gfx, x + 6.0, y + 8.0, w, h, 16.0, Color::RGBA(0, 0, 0, 255));
        }
        crate::rounded_rect(gfx, x, y, w, h, 16.0, lighten(theme().panel, 14));
        if let Some(t) = &self.title {
            gfx.text(t, 18.0, true, x + 24.0, y + 16.0, with_alpha(theme().accent, 255), Align::Left);
        }
        // One column: the full width. Several: each its own width, side by side.
        let (cw, pad) = if cols == 1 { (w - 16.0, 8.0) } else { (col_w, 16.0) };
        for (i, o) in self.options.iter().enumerate() {
            let (c, r) = (i / rows, i % rows);
            let cx = x + pad + c as f32 * col_w - if cols == 1 { 0.0 } else { 8.0 };
            let ry = y + 8.0 + th + r as f32 * row;
            let on = i == self.sel;
            gfx.hit(cx, ry, cw, row - 4.0, Hit::Item(POPUP_LIST, i));
            let col = self.colors.get(i).copied().flatten();
            if on {
                crate::rounded_rect(gfx, cx, ry, cw - if cols == 1 { 0.0 } else { 8.0 }, row - 4.0, 12.0, col.unwrap_or(WHITE));
            }
            let tc = match (on, col) {
                (true, Some(c)) if (c.r as u32 * 299 + c.g as u32 * 587 + c.b as u32 * 114) / 1000 <= 160 => WHITE,
                (true, _) => INK,
                (false, Some(c)) => c,
                (false, None) => WHITE,
            };
            gfx.text(&crate::title_case(o), 20.0, on, cx + 16.0, ry + 8.0, tc, Align::Left);
        }
    }
}

fn lighten(c: Color, by: u8) -> Color {
    Color::RGBA(c.r.saturating_add(by), c.g.saturating_add(by), c.b.saturating_add(by), 255)
}

/// A row with a label on the left and a value box with ▾ on the right. Returns the x of
/// the value box, where its pop-up should open.
#[allow(clippy::too_many_arguments)]
pub fn dropdown_row(gfx: &mut Gfx, label: &str, value: &str, x: f32, y: f32, w: f32, on: bool, enabled: bool) -> f32 {
    let c = match (on, enabled) {
        (true, _) => INK,
        (false, true) => WHITE,
        (false, false) => with_alpha(WHITE, 110),
    };
    gfx.text(label, 22.0, on, x, y, c, Align::Left);
    let vw = (gfx.measure(value, 20.0, true).0 + 70.0).max(260.0);
    let bx = x + w - vw - 40.0;
    let fill = if on { Color::RGBA(225, 228, 236, 255) } else { lighten(theme().panel, 10) };
    crate::rounded_rect(gfx, bx, y - 4.0, vw, 38.0, 12.0, fill);
    gfx.text(value, 20.0, true, bx + 16.0, y + 1.0, if on { INK } else { WHITE }, Align::Left);
    gfx.text("▾", 20.0, true, bx + vw - 16.0, y + 1.0, if on { INK } else { with_alpha(WHITE, 180) }, Align::Right);
    bx
}

/// A small section heading inside a list.
pub fn heading(gfx: &mut Gfx, text: &str, x: f32, y: f32) {
    gfx.text(text, 16.0, true, x, y + 14.0, with_alpha(theme().accent, 255), Align::Left);
}
