//! The Poké Bank's Pokédex: every real species in a grid, greyed out until one is in a
//! save right now (eggs don't count). A bar of filters (search, type, gender, shiny,
//! generation, game, caught) narrows the grid; the details panel beside it is compact
//! and opens out (X, or a click) into the full page: dex entries read from the player's
//! games, where it's found in the official games, base stats and type matchups.

use crate::bank::GameReport;
use crate::bank_ui::{scroll_bar, trim, type_badge, DEX_MAX, TYPES, TYPE_COLORS};
use crate::config::Library;
use crate::dexdata;
use crate::gfx::{Align, Gfx, Hit};
use crate::settings::{theme, with_alpha};
use crate::ui::Popup;
use sdl2::event::Event;
use sdl2::keyboard::Keycode;
use sdl2::pixels::Color;
use std::collections::HashMap;
use std::path::PathBuf;

/// Hit-list ids: grid cells, filter chips, the details panel.
pub const GRID: u8 = 15;
pub const BAR: u8 = 16;
pub const PANEL: u8 = 17;

const WHITE: Color = Color::RGBA(255, 255, 255, 255);
const INK: Color = Color::RGBA(12, 14, 20, 255);

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color::RGBA(r, g, b, a)
}

const GROWTH: [&str; 7] = ["", "Slow", "Medium Fast", "Fast", "Medium Slow", "Erratic", "Fluctuating"];
const STAT_NAMES: [&str; 6] = ["HP", "Atk", "Def", "Sp. Atk", "Sp. Def", "Speed"];

fn generation(n: u16) -> u8 {
    [151, 251, 386, 493, 649, 721, 809, 905, 1025].iter().position(|&last| n <= last).map(|g| g as u8 + 1).unwrap_or(9)
}

/// The filter chips, in order. Search and Clear aren't dropdowns.
const CHIPS: [&str; 8] = ["Search", "Type", "Gender", "Shiny", "Generation", "Game", "Caught", "Clear"];
const GENDERS: [&str; 5] = ["Any", "Male and female", "Male only", "Female only", "Genderless"];

/// What the Bank should do after an input.
pub enum Act {
    None,
    Close,
    /// Back to the Bank, searching for this species.
    Show(String),
}

/// Inputs the Pokédex understands (from the controller, keyboard or mouse).
#[derive(Clone, Copy, PartialEq)]
pub enum In {
    Up,
    Down,
    Left,
    Right,
    Accept,
    Back,
    /// Y: the shiny sprite on / off.
    Shiny,
    /// X: the details panel opened out / back.
    Expand,
    /// LB / F: search.
    Search,
}

#[derive(Clone, Copy, PartialEq)]
enum Focus {
    Grid,
    Bar(usize),
}

pub struct DexView {
    lib: Library,
    /// Save titles (Lantern Bank for the Bank's own storage), by report.
    saves: Vec<String>,
    /// For each species: (save, how many, how many shiny); eggs not counted.
    owned: Vec<Vec<(usize, usize, usize)>>,
    /// Species shown (National Dex numbers) after search and filters.
    shown: Vec<u16>,
    /// Index into `shown`.
    sel: usize,
    scroll: f32,
    cols: usize,
    focus: Focus,
    query: String,
    pub typing: bool,
    /// Chosen option of each dropdown chip (0 = Any), by chip index.
    pick: [usize; 8],
    popup: Option<Popup>,
    shiny: bool,
    expanded: bool,
    panel_scroll: f32,
    /// Height the details took last frame (to stop scrolling past the end).
    panel_h: f32,
    tex: HashMap<(PathBuf, bool, u32), Option<sdl2::render::Texture>>,
    pub toast: Option<String>,
}

impl DexView {
    pub fn new(reports: &[GameReport], lib: &Library, start: Option<u16>) -> Self {
        let mut owned = vec![Vec::new(); DEX_MAX as usize];
        for (ri, r) in reports.iter().enumerate() {
            for m in r.mons.iter().filter(|m| !m.egg) {
                let Some(n) = m.national.filter(|n| (1..=DEX_MAX).contains(n)) else { continue };
                let list: &mut Vec<(usize, usize, usize)> = &mut owned[n as usize - 1];
                match list.iter_mut().find(|e| e.0 == ri) {
                    Some(e) => {
                        e.1 += 1;
                        e.2 += m.shiny as usize;
                    }
                    None => list.push((ri, 1, m.shiny as usize)),
                }
            }
        }
        let saves = reports.iter().map(|r| if r.is_bank { "Lantern Bank".to_string() } else { r.title.clone() }).collect();
        crate::sprites::warm_dex(lib);
        dexdata::warm(lib);
        let mut v = DexView {
            lib: lib.clone(),
            saves,
            owned,
            shown: Vec::new(),
            sel: 0,
            scroll: -1.0,
            cols: 8,
            focus: Focus::Grid,
            query: String::new(),
            typing: false,
            pick: [0; 8],
            popup: None,
            shiny: false,
            expanded: false,
            panel_scroll: 0.0,
            panel_h: 0.0,
            tex: HashMap::new(),
            toast: None,
        };
        v.refilter();
        let first_caught = v.owned.iter().position(|o| !o.is_empty()).map(|i| i as u16 + 1);
        if let Some(n) = start.or(first_caught) {
            v.sel = v.shown.iter().position(|&x| x == n).unwrap_or(0);
        }
        v
    }

    fn cur(&self) -> Option<u16> {
        self.shown.get(self.sel).copied()
    }

    /// Saves that hold any Pokémon, for the Game filter: (report index, title).
    fn game_options(&self) -> Vec<(usize, String)> {
        let mut v: Vec<(usize, String)> = (0..self.saves.len()).filter(|&ri| self.owned.iter().any(|o| o.iter().any(|e| e.0 == ri))).map(|ri| (ri, self.saves[ri].clone())).collect();
        v.sort_by(|a, b| a.1.cmp(&b.1));
        v
    }

    fn options(&self, chip: usize) -> Vec<String> {
        match chip {
            1 => std::iter::once("Any".to_string()).chain(TYPES.iter().map(|t| t.to_string())).collect(),
            2 => GENDERS.iter().map(|s| s.to_string()).collect(),
            3 => vec!["Any".into(), "A shiny is in a save".into()],
            4 => std::iter::once("Any".to_string()).chain((1..=9).map(|g| format!("Generation {g}"))).collect(),
            5 => std::iter::once("Any".to_string()).chain(self.game_options().into_iter().map(|(_, t)| t.replace("Pokémon ", ""))).collect(),
            6 => vec!["Any".into(), "Caught".into(), "Not caught".into()],
            _ => Vec::new(),
        }
    }

    fn filtering(&self) -> bool {
        !self.query.is_empty() || self.pick.iter().any(|&p| p != 0)
    }

    /// Re-works out the species shown, keeping the selected one when it's still there.
    fn refilter(&mut self) {
        let keep = self.cur();
        let dex = crate::bank::dex::dex();
        let q = crate::bank::dex::ident(&self.query);
        let games = self.game_options();
        let game = self.pick[5].checked_sub(1).and_then(|i| games.get(i)).map(|g| g.0);
        self.shown = (1..=DEX_MAX)
            .filter(|&n| {
                let own = &self.owned[n as usize - 1];
                if !q.is_empty() {
                    let name = crate::bank::dex::ident(&dex.name(n));
                    if !name.contains(&q) && n.to_string() != q {
                        return false;
                    }
                }
                if self.pick[1] > 0 {
                    let t = (self.pick[1] - 1) as u8;
                    if !crate::bank::convert::types(n).is_some_and(|(a, b)| a == t || b == t) {
                        return false;
                    }
                }
                if self.pick[2] > 0 {
                    let r = dex.species.get(&n).map(|s| s.gender_rate).unwrap_or(-1);
                    let ok = match self.pick[2] {
                        1 => (1..=7).contains(&r),
                        2 => r == 0,
                        3 => r == 8,
                        _ => r < 0,
                    };
                    if !ok {
                        return false;
                    }
                }
                if self.pick[3] == 1 && !own.iter().any(|e| e.2 > 0) {
                    return false;
                }
                if self.pick[4] > 0 && generation(n) as usize != self.pick[4] {
                    return false;
                }
                if let Some(ri) = game {
                    if !own.iter().any(|e| e.0 == ri) {
                        return false;
                    }
                }
                match self.pick[6] {
                    1 if own.is_empty() => false,
                    2 if !own.is_empty() => false,
                    _ => true,
                }
            })
            .collect();
        self.sel = keep.and_then(|n| self.shown.iter().position(|&x| x == n)).unwrap_or(0);
        self.panel_scroll = 0.0;
    }

    // ---- input ------------------------------------------------------------------

    pub fn input(&mut self, i: In) -> Act {
        if let Some(p) = &mut self.popup {
            match i {
                In::Up => p.nav(true, false),
                In::Down => p.nav(false, true),
                In::Accept => {
                    let (chip, k) = (p.owner, p.sel);
                    self.popup = None;
                    self.pick[chip] = k;
                    self.refilter();
                }
                In::Back => self.popup = None,
                _ => {}
            }
            return Act::None;
        }
        match i {
            In::Shiny => {
                self.shiny = !self.shiny;
                return Act::None;
            }
            In::Search => {
                self.focus = Focus::Bar(0);
                self.typing = true;
                return Act::None;
            }
            In::Expand => {
                self.expanded = !self.expanded;
                self.panel_scroll = 0.0;
                return Act::None;
            }
            _ => {}
        }
        if self.expanded {
            match i {
                In::Up => self.panel_scroll = (self.panel_scroll - 80.0).max(0.0),
                In::Down => self.panel_scroll += 80.0,
                In::Left | In::Right => {
                    let n = self.shown.len().max(1);
                    self.sel = if i == In::Left { (self.sel + n - 1) % n } else { (self.sel + 1) % n };
                    self.panel_scroll = 0.0;
                }
                In::Back => {
                    self.expanded = false;
                    self.panel_scroll = 0.0;
                }
                In::Accept => return self.show_in_bank(),
                _ => {}
            }
            return Act::None;
        }
        match self.focus {
            Focus::Bar(c) => match i {
                In::Left => self.focus = Focus::Bar(c.saturating_sub(1)),
                In::Right => self.focus = Focus::Bar((c + 1).min(CHIPS.len() - 1)),
                In::Down | In::Back => self.focus = Focus::Grid,
                In::Accept => self.press_chip(c),
                _ => {}
            },
            Focus::Grid => {
                let n = self.shown.len();
                let cols = self.cols.max(1);
                match i {
                    In::Left => self.sel = self.sel.saturating_sub(1),
                    In::Right => self.sel = (self.sel + 1).min(n.saturating_sub(1)),
                    In::Up if self.sel < cols => self.focus = Focus::Bar(1),
                    In::Up => self.sel -= cols,
                    In::Down => self.sel = (self.sel + cols).min(n.saturating_sub(1)),
                    In::Accept => return self.show_in_bank(),
                    In::Back => return Act::Close,
                    _ => {}
                }
                self.panel_scroll = 0.0;
            }
        }
        Act::None
    }

    fn press_chip(&mut self, c: usize) {
        self.focus = Focus::Bar(c);
        match c {
            0 => self.typing = true,
            7 => {
                self.query.clear();
                self.pick = [0; 8];
                self.refilter();
            }
            _ => {
                let mut p = Popup::new(c, self.options(c), self.pick[c]);
                p.w = 300.0;
                self.popup = Some(p);
            }
        }
    }

    fn show_in_bank(&mut self) -> Act {
        let Some(n) = self.cur() else { return Act::None };
        if self.owned[n as usize - 1].is_empty() {
            self.toast = Some("None in your saves right now".into());
            return Act::None;
        }
        Act::Show(crate::bank::dex::dex().name(n))
    }

    /// Typing in the search chip. Returns true when the event was used.
    pub fn text_event(&mut self, ev: &Event) -> bool {
        match ev {
            Event::TextInput { text, .. } => self.query.push_str(text),
            Event::KeyDown { keycode: Some(Keycode::Backspace), .. } => {
                self.query.pop();
            }
            Event::KeyDown { keycode: Some(Keycode::Return | Keycode::KpEnter), .. } => {
                self.typing = false;
                self.focus = Focus::Grid;
            }
            Event::KeyDown { keycode: Some(Keycode::Escape), .. } => {
                self.typing = false;
                self.query.clear();
            }
            Event::KeyDown { .. } => return true,
            _ => return false,
        }
        self.refilter();
        true
    }

    /// A click: on a cell (true when it was already selected), a chip, or the panel.
    pub fn click(&mut self, list: u8, i: usize) -> bool {
        match list {
            GRID => {
                self.focus = Focus::Grid;
                let again = self.sel == i;
                self.sel = i.min(self.shown.len().saturating_sub(1));
                self.panel_scroll = 0.0;
                again
            }
            BAR => {
                self.popup = None;
                self.press_chip(i);
                false
            }
            PANEL => {
                self.expanded = !self.expanded;
                self.panel_scroll = 0.0;
                false
            }
            _ => false,
        }
    }

    pub fn popup_click(&mut self, i: usize) {
        if let Some(p) = &mut self.popup {
            p.sel = i.min(p.options.len().saturating_sub(1));
            self.input(In::Accept);
        }
    }

    // ---- drawing ------------------------------------------------------------------

    /// One sprite (colour or greyed out, shiny or not) fitted in a `size` square.
    fn sprite(&mut self, gfx: &mut Gfx, n: u16, shiny: bool, grey: bool, x: f32, y: f32, size: f32) -> bool {
        // A caught one's own game's sprite first; any of the player's games otherwise.
        let title = self.owned[n as usize - 1].first().map(|e| self.saves[e.0].clone()).unwrap_or_default();
        let want = crate::sprites::Want { national: Some(n), species: String::new(), shiny, form: 0 };
        let Some(path) = crate::sprites::find(&self.lib, &title, &want) else { return false };
        let tex = self.tex.entry((path.clone(), grey, size as u32)).or_insert_with(|| {
            let img = trim(&image::open(&path).ok()?.to_rgba8());
            let k = (size as u32 / img.width().max(img.height()).max(1)).max(1);
            let mut big = image::imageops::resize(&img, img.width() * k, img.height() * k, image::imageops::FilterType::Nearest);
            if grey {
                for p in big.pixels_mut() {
                    let l = (p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114) / 1000;
                    let v = (60 + l * 70 / 255) as u8;
                    *p = image::Rgba([v, v, v, (p[3] as u32 * 150 / 255) as u8]);
                }
            }
            crate::gfx::texture_from_rgba(&gfx.tc, &big)
        });
        let Some(t) = tex else { return false };
        let q = t.query();
        let sc = (size / q.width as f32).min(size / q.height as f32).min(1.0);
        let (w, h) = (q.width as f32 * sc, q.height as f32 * sc);
        t.set_alpha_mod(255);
        let _ = gfx.canvas.copy(t, None, gfx.r(x + (size - w) / 2.0, y + (size - h) / 2.0, w, h));
        true
    }

    pub fn draw(&mut self, gfx: &mut Gfx, dt: f32, xbox: bool) {
        let lw = gfx.lw();
        let th = theme();
        let m = 100.0;
        let caught = self.owned.iter().filter(|o| !o.is_empty()).count();
        gfx.text("POKÉ BANK · POKÉDEX", 20.0, true, m, 50.0, rgba(255, 255, 255, 170), Align::Left);
        let heading = if self.filtering() { format!("{} match · {caught} of {DEX_MAX} in your saves", self.shown.len()) } else { format!("{caught} of {DEX_MAX} in your saves") };
        gfx.text(&heading, 36.0, true, m, 80.0, WHITE, Align::Left);

        // Filter chips.
        let panel_w = if self.expanded { lw - 2.0 * m } else { (lw * 0.3).clamp(420.0, 560.0) };
        let mut cx = m;
        let cy = 140.0;
        let mut popup_at = None;
        for (c, name) in CHIPS.iter().enumerate() {
            let label = match c {
                0 if self.typing => format!("Search: {}▏", self.query),
                0 if !self.query.is_empty() => format!("Search: {}", self.query),
                0 => "Search".to_string(),
                7 => "Clear".to_string(),
                _ if self.pick[c] > 0 => self.options(c).get(self.pick[c]).cloned().unwrap_or_default(),
                _ => format!("{name} ▾"),
            };
            if c == 7 && !self.filtering() {
                continue;
            }
            let w = gfx.measure(&label, 17.0, true).0 + 30.0;
            let on = self.focus == Focus::Bar(c) && !self.expanded;
            let active = (c == 0 && !self.query.is_empty()) || (c > 0 && c < 7 && self.pick[c] > 0);
            let fill = if on { WHITE } else if active { with_alpha(th.accent, 255) } else { lighten(th.panel, 16) };
            let tc = if on { INK } else if active { ink_on(th.accent) } else { WHITE };
            gfx.pill(cx, cy, w, 34.0, fill);
            gfx.text(&label, 17.0, true, cx + 15.0, cy + 7.0, tc, Align::Left);
            gfx.hit(cx, cy, w, 34.0, Hit::Item(BAR, c));
            if c == 0 && self.typing {
                gfx.field = Some((cx, cy, w, 34.0));
            }
            if self.popup.as_ref().is_some_and(|p| p.owner == c) {
                popup_at = Some((cx, cy + 42.0));
            }
            cx += w + 10.0;
        }

        // Grid on the left (hidden while the details are opened out).
        let top: f32 = 200.0;
        let gw = lw - 2.0 * m - panel_w - 40.0;
        let cell: f32 = 100.0;
        let visible = ((1080.0 - top - 110.0) / cell).floor().max(1.0) as usize;
        if !self.expanded {
            let cols = ((gw / cell).floor() as usize).max(1);
            self.cols = cols;
            let rows = self.shown.len().div_ceil(cols);
            let target = ((self.sel / cols) as f32 - visible as f32 / 2.0 + 1.0).clamp(0.0, rows.saturating_sub(visible) as f32);
            self.scroll = if self.scroll < 0.0 { target } else { self.scroll + (target - self.scroll) * (1.0 - (-dt * 14.0).exp()) };
            let first = (self.scroll.floor().max(0.0) as usize) * cols;
            let last = ((self.scroll.ceil() as usize + visible + 1) * cols).min(self.shown.len());
            gfx.canvas.set_clip_rect(Some(gfx.r(m - 10.0, top - 6.0, gw + 20.0, visible as f32 * cell + 8.0)));
            for i in first..last {
                let n = self.shown[i];
                let (c, r) = (i % cols, i / cols);
                let x = m + c as f32 * cell;
                let y = top + (r as f32 - self.scroll) * cell;
                let have = !self.owned[n as usize - 1].is_empty();
                let sel = i == self.sel && self.focus == Focus::Grid;
                if sel {
                    crate::rounded_rect(gfx, x, y, cell - 8.0, cell - 8.0, 14.0, WHITE);
                } else if i == self.sel {
                    crate::rounded_rect(gfx, x, y, cell - 8.0, cell - 8.0, 14.0, lighten(th.panel, 40));
                } else if have {
                    crate::rounded_rect(gfx, x, y, cell - 8.0, cell - 8.0, 14.0, th.panel);
                }
                if y >= top - 1.0 && y + cell <= top + visible as f32 * cell + 1.0 {
                    gfx.hit(x, y, cell - 8.0, cell - 8.0, Hit::Item(GRID, i));
                }
                let shiny = self.shiny && i == self.sel;
                if !self.sprite(gfx, n, shiny, !have, x + 10.0, y + 4.0, 72.0) {
                    gfx.text("?", 28.0, true, x + (cell - 8.0) / 2.0, y + 22.0, rgba(255, 255, 255, if sel { 0 } else { 60 }), Align::Center);
                }
                let nc = if sel { rgba(12, 14, 20, 200) } else { rgba(255, 255, 255, if have { 170 } else { 70 }) };
                gfx.text(&format!("{n:04}"), 13.0, true, x + (cell - 8.0) / 2.0, y + cell - 26.0, nc, Align::Center);
            }
            gfx.canvas.set_clip_rect(None);
            if rows > visible {
                scroll_bar(gfx, m + gw + 4.0, top, visible as f32 * cell, self.scroll, rows, visible);
            }
            if self.shown.is_empty() {
                gfx.text("Nothing matches. Change the filters, or Clear them.", 22.0, false, m, top + 20.0, rgba(255, 255, 255, 150), Align::Left);
            }
        }

        // Details.
        let px = lw - m - panel_w;
        let ph = 1080.0 - top - 100.0;
        crate::rounded_rect(gfx, px, top - 8.0, panel_w, ph, 18.0, th.panel);
        gfx.hit(px, top - 8.0, panel_w, ph, Hit::Item(PANEL, 0));
        if let Some(n) = self.cur() {
            gfx.canvas.set_clip_rect(Some(gfx.r(px, top - 8.0, panel_w, ph)));
            let max = (self.panel_h - ph + 40.0).max(0.0);
            self.panel_scroll = self.panel_scroll.min(max);
            let y0 = top + 12.0 - self.panel_scroll;
            let used = self.details(gfx, n, px + 24.0, y0, panel_w - 48.0);
            self.panel_h = used - y0;
            gfx.canvas.set_clip_rect(None);
            if self.expanded && self.panel_h > ph {
                let total = (self.panel_h / 40.0) as usize;
                let vis = (ph / 40.0) as usize;
                scroll_bar(gfx, px + panel_w - 10.0, top, ph - 20.0, self.panel_scroll / 40.0, total, vis);
            }
        }

        if let (Some(p), Some((x, y))) = (&mut self.popup, popup_at) {
            p.x = x;
            p.y = y;
        }
        if let Some(p) = &self.popup {
            p.draw(gfx);
        }
        let shiny = if self.shiny { "Normal colours" } else { "Shiny" };
        let caught = self.cur().is_some_and(|n| !self.owned[n as usize - 1].is_empty());
        let mut h: Vec<(&str, &str)> = Vec::new();
        if self.popup.is_some() {
            h.extend([("A", "Choose"), ("B", "Close")]);
        } else if self.expanded {
            h.extend([("◀▶", "Previous / next"), ("X", "Less"), ("Y", shiny)]);
            if caught {
                h.push(("A", "Show in Bank"));
            }
            h.push(("B", "Back"));
        } else if let Focus::Bar(_) = self.focus {
            h.extend([("A", "Open"), ("▼", "Pokémon"), ("B", "Back")]);
        } else {
            h.extend([("X", "More"), ("Y", shiny), ("LB", "Search"), ("▲", "Filters")]);
            if caught {
                h.push(("A", "Show in Bank"));
            }
            h.push(("B", "Close"));
        }
        crate::hints(gfx, &h, xbox);
    }

    /// The details of species `n` from (x, y), `w` wide. Returns the y it ended at.
    fn details(&mut self, gfx: &mut Gfx, n: u16, x: f32, y: f32, w: f32) -> f32 {
        let th = theme();
        let accent = with_alpha(th.accent, 255);
        let dim = rgba(255, 255, 255, 120);
        let dex = crate::bank::dex::dex();
        let own = self.owned[n as usize - 1].clone();
        let have = !own.is_empty();
        let full = self.expanded;
        let mut yy = y;

        // Name line.
        gfx.text(&format!("#{n:04}"), 16.0, true, x, yy + 10.0, accent, Align::Left);
        let nw = gfx.text(&dex.name(n), 30.0, true, x + 64.0, yy, WHITE, Align::Left);
        if self.shiny {
            gfx.text("✦ shiny", 16.0, true, x + 64.0 + nw + 12.0, yy + 12.0, rgba(255, 215, 110, 255), Align::Left);
        }
        if !have {
            gfx.text("not in your saves", 15.0, true, x + w, yy + 12.0, dim, Align::Right);
        }
        yy += 48.0;

        // Sprite with the basics beside it.
        let size = if full { 170.0 } else { 120.0 };
        if !self.sprite(gfx, n, self.shiny, !have, x, yy, size) {
            gfx.text("No picture yet", 15.0, false, x + size / 2.0, yy + size / 2.0 - 10.0, dim, Align::Center);
        }
        let bx = x + size + 20.0;
        let mut by = yy;
        if let Some((a, b)) = crate::bank::convert::types(n) {
            let mut tx = bx;
            for t in if a == b { vec![a] } else { vec![a, b] } {
                tx += type_badge(gfx, t as usize, tx, by) + 8.0;
            }
            by += 42.0;
        }
        let facts = |gfx: &mut Gfx, k: &str, v: &str, by: &mut f32| {
            gfx.text(k, 13.0, true, bx, *by + 3.0, dim, Align::Left);
            gfx.text(v, 17.0, false, bx + 86.0, *by, WHITE, Align::Left);
            *by += 24.0;
        };
        facts(gfx, "GEN", &generation(n).to_string(), &mut by);
        if let Some(s) = dex.species.get(&n) {
            let g = match s.gender_rate {
                r if r < 0 => "Genderless".to_string(),
                0 => "Male only".to_string(),
                8 => "Female only".to_string(),
                r => format!("{}% ♂ · {}% ♀", 100.0 - r as f32 * 12.5, r as f32 * 12.5),
            };
            facts(gfx, "GENDER", &g, &mut by);
            facts(gfx, "GROWTH", GROWTH.get(s.growth).copied().unwrap_or("—"), &mut by);
        }
        yy = (yy + size).max(by) + 14.0;

        // Two columns when opened out: stats + matchups | entries + places + saves.
        let (cw, x2, y_right) = if full { ((w - 40.0) / 2.0, x + (w - 40.0) / 2.0 + 40.0, yy) } else { (w, x, 0.0) };

        // Base stats.
        if let Some(st) = dexdata::base_stats(n) {
            section(gfx, "BASE STATS", x, yy);
            yy += 22.0;
            // Compact: two columns of three. Opened out: one column.
            let (per_col, col_w) = if full { (6, cw) } else { (3, (cw - 24.0) / 2.0) };
            let top = yy;
            for (k, v) in st.iter().enumerate() {
                let sx = x + (k / per_col) as f32 * (col_w + 24.0);
                let sy = top + (k % per_col) as f32 * 20.0;
                let bar_x = sx + 64.0;
                let bar_w = col_w - 64.0 - 36.0;
                gfx.text(STAT_NAMES[k], 14.0, true, sx, sy + 1.0, dim, Align::Left);
                gfx.fill(bar_x, sy + 5.0, bar_w, 9.0, rgba(255, 255, 255, 22));
                gfx.fill(bar_x, sy + 5.0, bar_w * (*v as f32 / 200.0).min(1.0), 9.0, stat_color(*v));
                gfx.text(&v.to_string(), 15.0, true, sx + col_w, sy, WHITE, Align::Right);
            }
            yy = top + per_col as f32 * 20.0;
            let total: u32 = st.iter().map(|&v| v as u32).sum();
            gfx.text("Total", 14.0, true, x, yy + 1.0, dim, Align::Left);
            gfx.text(&total.to_string(), 15.0, true, x + cw, yy, accent, Align::Right);
            yy += 30.0;
        }

        // Type matchups: what hits it hard, what it shrugs off.
        if let Some((a, b)) = crate::bank::convert::types(n) {
            let mu = dexdata::matchups(a, b);
            section(gfx, "TAKES FROM", x, yy);
            yy += 24.0;
            let groups: [(&str, Vec<(usize, f32)>); 3] = [
                ("Weak", (0..18).filter(|&t| mu[t] > 1.0).map(|t| (t, mu[t])).collect()),
                ("Resists", (0..18).filter(|&t| mu[t] > 0.0 && mu[t] < 1.0).map(|t| (t, mu[t])).collect()),
                ("Immune", (0..18).filter(|&t| mu[t] == 0.0).map(|t| (t, 0.0)).collect()),
            ];
            for (label, list) in groups.iter() {
                if list.is_empty() {
                    continue;
                }
                gfx.text(label, 14.0, true, x, yy + 3.0, dim, Align::Left);
                let mut tx = x + 74.0;
                for &(t, m) in list {
                    let tag = match m {
                        m if m >= 4.0 => format!("{} ×4", short(t)),
                        m if m > 0.0 && m <= 0.25 => format!("{} ¼", short(t)),
                        _ => short(t).to_string(),
                    };
                    let tw = gfx.measure(&tag, 13.0, true).0 + 14.0;
                    if tx + tw > x + cw {
                        tx = x + 74.0;
                        yy += 26.0;
                    }
                    type_chip(gfx, t, &tag, tx, yy, tw);
                    tx += tw + 5.0;
                }
                yy += 28.0;
            }
            yy += 6.0;
        }

        // Right column when opened out.
        let mut ry = if full { y_right } else { yy };
        let rx = x2;

        // Dex entries from the player's games: one when compact, all (same text grouped)
        // when opened out.
        let entries = dexdata::entries(n);
        section(gfx, "POKÉDEX ENTRY", rx, ry);
        ry += 22.0;
        if entries.is_empty() {
            let t = if dexdata::reading() { "Reading your games…" } else { "None of your games has an entry Lantern can read" };
            gfx.text(t, 16.0, false, rx, ry, dim, Align::Left);
            ry += 26.0;
        } else {
            // Same text in several games: one entry listing them.
            let mut grouped: Vec<(Vec<String>, String)> = Vec::new();
            for (g, e) in entries {
                let g = g.replace("Pokémon ", "");
                match grouped.iter_mut().find(|(_, t)| *t == e) {
                    Some((gs, _)) => gs.push(g),
                    None => grouped.push((vec![g], e)),
                }
            }
            let shown = if full { grouped.len() } else { 1 };
            for (gs, e) in grouped.iter().take(shown) {
                gfx.text(&gs.join(" · "), 13.0, true, rx, ry, accent, Align::Left);
                ry += 20.0;
                let lines = crate::wrap(gfx, e, 16.0, cw);
                let keep = if full { lines.len() } else { 2 };
                for (k, l) in lines.iter().take(keep).enumerate() {
                    let l = if !full && k == keep - 1 && lines.len() > keep { format!("{l}…") } else { l.clone() };
                    gfx.text(&l, 16.0, false, rx, ry, rgba(255, 255, 255, 220), Align::Left);
                    ry += 21.0;
                }
                ry += 8.0;
            }
            if !full && grouped.len() > 1 {
                gfx.text(&format!("+{} more from your other games (X)", grouped.len() - 1), 14.0, true, rx, ry, dim, Align::Left);
                ry += 24.0;
            }
        }
        ry += 6.0;

        // In the player's saves.
        section(gfx, "IN YOUR SAVES", rx, ry);
        ry += 22.0;
        if own.is_empty() {
            gfx.text("None right now", 16.0, false, rx, ry, dim, Align::Left);
            ry += 26.0;
        }
        let keep = if full { own.len() } else { 3 };
        for (ri, count, shiny) in own.iter().take(keep) {
            let right = if *shiny > 0 { format!("{count} ({shiny} shiny)") } else { count.to_string() };
            gfx.text(&self.saves[*ri].replace("Pokémon ", ""), 16.0, false, rx, ry, WHITE, Align::Left);
            gfx.text(&right, 16.0, true, rx + cw, ry, accent, Align::Right);
            ry += 22.0;
        }
        if own.len() > keep {
            gfx.text(&format!("+{} more (X)", own.len() - keep), 14.0, true, rx, ry, dim, Align::Left);
            ry += 22.0;
        }
        ry += 8.0;

        // Where the official games have it.
        let found = dexdata::found_in(n);
        section(gfx, "FOUND IN", rx, ry);
        ry += 22.0;
        if found.is_empty() {
            for l in crate::wrap(gfx, "Not in the wild or as a gift in the official games Lantern knows (Gen 3–7)", 16.0, cw) {
                gfx.text(&l, 16.0, false, rx, ry, dim, Align::Left);
                ry += 21.0;
            }
            ry += 4.0;
        } else if full {
            for (g, places) in found {
                gfx.text(g, 14.0, true, rx, ry + 1.0, accent, Align::Left);
                for l in crate::wrap(gfx, &places.join(", "), 15.0, cw - 118.0) {
                    gfx.text(&l, 15.0, false, rx + 118.0, ry, rgba(255, 255, 255, 210), Align::Left);
                    ry += 20.0;
                }
                ry += 4.0;
            }
        } else {
            // One line: as many game names as fit, then how many more.
            let names: Vec<&str> = found.iter().map(|(g, _)| *g).collect();
            let mut line = String::new();
            let mut k = 0;
            while k < names.len() {
                let next = if line.is_empty() { names[k].to_string() } else { format!("{line}, {}", names[k]) };
                if gfx.measure(&next, 16.0, false).0 > cw - 120.0 {
                    break;
                }
                line = next;
                k += 1;
            }
            if k < names.len() {
                line = format!("{line} +{} more", names.len() - k);
            }
            gfx.text(&line, 16.0, false, rx, ry, rgba(255, 255, 255, 210), Align::Left);
            gfx.text("places: X", 14.0, true, rx + cw, ry + 2.0, dim, Align::Right);
            ry += 22.0;
        }
        yy.max(ry)
    }
}

fn section(gfx: &mut Gfx, t: &str, x: f32, y: f32) {
    gfx.text(t, 13.0, true, x, y, rgba(255, 255, 255, 120), Align::Left);
}

/// Short type names for the matchup chips.
fn short(t: usize) -> &'static str {
    ["NOR", "FIG", "FLY", "POI", "GRO", "ROC", "BUG", "GHO", "STE", "FIR", "WAT", "GRA", "ELE", "PSY", "ICE", "DRA", "DAR", "FAI"][t % 18]
}

fn type_chip(gfx: &mut Gfx, t: usize, label: &str, x: f32, y: f32, w: f32) {
    let (r, g, b) = TYPE_COLORS[t % 18];
    gfx.pill(x, y, w, 22.0, rgba(r, g, b, 255));
    gfx.text(label, 13.0, true, x + w / 2.0, y + 3.0, ink_on(rgba(r, g, b, 255)), Align::Center);
}

fn stat_color(v: u8) -> Color {
    match v {
        0..=49 => rgba(240, 110, 90, 255),
        50..=79 => rgba(245, 180, 70, 255),
        80..=99 => rgba(230, 220, 80, 255),
        100..=119 => rgba(130, 210, 100, 255),
        _ => rgba(80, 200, 200, 255),
    }
}

fn lighten(c: Color, by: u8) -> Color {
    Color::RGBA(c.r.saturating_add(by), c.g.saturating_add(by), c.b.saturating_add(by), 255)
}

/// Dark text on light colours, white on dark ones.
fn ink_on(c: Color) -> Color {
    if (c.r as u32 * 299 + c.g as u32 * 587 + c.b as u32 * 114) / 1000 > 160 {
        INK
    } else {
        WHITE
    }
}
