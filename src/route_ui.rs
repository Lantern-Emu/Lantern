//! Route guide from the library: every place with wild Pokémon for one game, browsed
//! without starting it. Places on the left, what can appear there on the right.

use crate::config::Game;
use crate::gfx::{Align, Gfx, Hit};
use crate::routes::{self, Location};
use crate::settings::{self, with_alpha};
use sdl2::keyboard::Keycode;
use sdl2::pixels::Color;
use std::sync::mpsc::{channel, Receiver};

const WHITE: Color = Color::RGBA(255, 255, 255, 255);
const INK: Color = Color::RGBA(12, 14, 20, 255);
/// Hit-list id for the places list.
pub const LIST: u8 = 13;

pub enum Act {
    None,
    Close,
}

pub struct RouteView {
    title: String,
    rx: Option<Receiver<Result<&'static [Location], String>>>,
    locs: &'static [Location],
    err: Option<String>,
    sel: usize,
    scroll: f32,
    /// First encounter line shown on the right.
    skip: usize,
    /// The encounter list has the focus (▲▼ scroll it).
    right: bool,
    /// Test hook: places to move down once the list has loaded.
    pending_down: usize,
    /// Shiny icons (Y).
    shiny: bool,
}


impl RouteView {
    pub fn new(game: &Game) -> Self {
        let _s = crate::diag::step("opening the route guide");
        let (tx, rx) = channel();
        let g = game.clone();
        std::thread::spawn(move || {
            let _ = tx.send(routes::offline(&g));
        });
        RouteView { title: game.title.clone(), rx: Some(rx), locs: &[], err: None, sel: 0, scroll: 0.0, skip: 0, right: false, pending_down: 0, shiny: settings::get().route_shiny }
    }

    fn poll(&mut self) {
        let Some(rx) = &self.rx else { return };
        if let Ok(r) = rx.try_recv() {
            self.rx = None;
            match r {
                Ok(l) if l.is_empty() => self.err = Some("No wild Pokémon listed for this game.".into()),
                Ok(l) => self.locs = l,
                Err(e) => self.err = Some(e),
            }
        }
    }

    pub fn hover(&mut self, i: usize) {
        if i < self.locs.len() && i != self.sel {
            self.sel = i;
            self.skip = 0;
            self.right = false;
        }
    }

    /// Y: shiny icons on / off.
    pub fn toggle_shiny(&mut self) {
        self.shiny = toggle_shiny();
    }

    pub fn nav(&mut self, up: bool, down: bool, left: bool, right: bool, back: bool) -> Act {
        if back {
            if self.right {
                self.right = false;
                return Act::None;
            }
            return Act::Close;
        }
        if left {
            self.right = false;
        }
        if right && !self.locs.is_empty() {
            self.right = true;
        }
        if self.right {
            if up {
                self.skip = self.skip.saturating_sub(1);
            }
            if down {
                self.skip += 1;
            }
        } else {
            let old = self.sel;
            if up && self.sel > 0 {
                self.sel -= 1;
            }
            if down && self.sel + 1 < self.locs.len() {
                self.sel += 1;
            }
            if old != self.sel {
                self.skip = 0;
            }
        }
        Act::None
    }

    /// Test hook: moves the selection n places down.
    pub fn test_down(&mut self, n: usize) {
        self.pending_down = n;
    }

    pub fn draw(&mut self, gfx: &mut Gfx, dt: f32, xbox: bool) {
        self.poll();
        if self.pending_down > 0 && !self.locs.is_empty() {
            self.sel = self.pending_down.min(self.locs.len() - 1);
            self.pending_down = 0;
        }
        let th = settings::theme();
        let lw = gfx.lw();
        gfx.canvas.set_draw_color(th.bg);
        gfx.canvas.clear();
        let (_, sy, _, _) = gfx.screen();
        gfx.grad_v(0.0, sy, lw, 420.0 - sy, with_alpha(th.accent, 255), 70, 0);
        crate::deco::ambient(gfx);
        let m = 100.0;

        // Header: the game, how many places, and the ◀ ▶ focus hint.
        gfx.text("ROUTE GUIDE", 20.0, true, m, 46.0, with_alpha(th.accent, 255), Align::Left);
        let title = crate::fit_text(gfx, &self.title, 44.0, true, lw - 2.0 * m);
        let tw = gfx.text(&title, 44.0, true, m, 76.0, WHITE, Align::Left);
        crate::deco::underline(gfx, m, 136.0, tw);
        let top = 210.0;
        if self.locs.is_empty() {
            let msg = match (&self.err, self.rx.is_some()) {
                (_, true) => "Reading this game's wild Pokémon…".to_string(),
                (Some(e), _) => e.clone(),
                _ => String::new(),
            };
            for (k, l) in crate::wrap(gfx, &msg, 22.0, lw - 2.0 * m).iter().enumerate() {
                gfx.text(l, 22.0, false, m, top + k as f32 * 32.0, with_alpha(WHITE, 190), Align::Left);
            }
            crate::hints(gfx, &[("B", "Back")], xbox);
            return;
        }
        let species: usize = self.locs.iter().flat_map(|l| l.areas.iter().flat_map(|a| a.encs.iter().map(|e| e.species))).collect::<std::collections::HashSet<_>>().len();
        let sub = format!("{} places · {} Pokémon", self.locs.len(), species);
        let sw = gfx.text(&sub, 20.0, false, m, 152.0, with_alpha(WHITE, 170), Align::Left);
        let (b, l, k) = if self.right { ("◀", "Places", Keycode::Left) } else { ("▶", "Pokémon here", Keycode::Right) };
        crate::button_chip(gfx, b, l, m + sw + 24.0, 149.0, 18.0, xbox, Some(Hit::Key(k)));

        // Places, in a panel on the left.
        let bottom = 940.0;
        let list_w = (lw * 0.26).clamp(340.0, 480.0);
        let row = 46.0;
        let (px, py, ph) = (m - 24.0, top - 16.0, bottom - top + 16.0);
        crate::rounded_rect(gfx, px, py, list_w + 48.0, ph, 18.0, th.panel);
        let visible = ((ph - 24.0) / row).floor().max(1.0) as usize;
        let target = (self.sel as f32 - (visible / 2) as f32 + 1.0).clamp(0.0, self.locs.len().saturating_sub(visible) as f32);
        self.scroll += (target - self.scroll) * (1.0 - (-dt * 14.0).exp());
        if (target - self.scroll).abs() < 0.01 {
            self.scroll = target;
        }
        let list_top = top - 4.0;
        gfx.canvas.set_clip_rect(Some(gfx.r(px, list_top - 6.0, list_w + 48.0, visible as f32 * row + 8.0)));
        let mut sel_box = None;
        for (i, loc) in self.locs.iter().enumerate() {
            let y = list_top + (i as f32 - self.scroll) * row;
            if y < list_top - row || y > list_top + visible as f32 * row {
                continue;
            }
            let on = i == self.sel;
            let (rx, rw) = (m - 12.0, list_w + 24.0);
            if y >= list_top - 1.0 && y + row <= list_top + visible as f32 * row + 1.0 {
                gfx.hit(rx, y, rw, row - 4.0, Hit::Item(LIST, i));
            }
            if on {
                let c = if self.right { Color::RGBA(52, 55, 64, 255) } else { WHITE };
                gfx.pill(rx, y, rw, row - 4.0, c);
                sel_box = Some((rx, y, rw, row - 4.0));
            }
            let c = if on && !self.right { INK } else { WHITE };
            let n: usize = loc.areas.iter().map(|a| a.encs.len()).sum();
            let count = n.to_string();
            let cw = gfx.measure(&count, 17.0, false).0;
            gfx.text(&count, 17.0, false, rx + rw - 16.0, y + 11.0, with_alpha(c, 150), Align::Right);
            let name = crate::fit_text(gfx, loc.name, 21.0, on, rw - cw - 48.0);
            gfx.text(&name, 21.0, on, rx + 16.0, y + 8.0, c, Align::Left);
        }
        gfx.canvas.set_clip_rect(None);
        if let (Some((x, y, w, h)), false) = (sel_box, self.right) {
            crate::deco::selection(gfx, x, y, w, h, h / 2.0);
        }
        // Scroll position, as a thin bar inside the panel's right edge.
        if self.locs.len() > visible {
            let track = ph - 40.0;
            let bh = (track * visible as f32 / self.locs.len() as f32).max(30.0);
            let by = py + 20.0 + (track - bh) * (self.scroll / (self.locs.len() - visible) as f32).clamp(0.0, 1.0);
            gfx.pill(px + list_w + 38.0, by, 4.0, bh, with_alpha(WHITE, 70));
        }

        // The highlighted place: a panel with its encounters, in columns when there's room.
        let dx = px + list_w + 48.0 + 36.0;
        let dw = lw - dx - (m - 24.0);
        crate::rounded_rect(gfx, dx, py, dw, ph, 18.0, th.panel);
        let (x0, iw) = (dx + 32.0, dw - 64.0);
        let loc = &self.locs[self.sel];
        let mut y = top + 8.0;
        let name = crate::fit_text(gfx, loc.name, 32.0, true, iw);
        gfx.text(&name, 32.0, true, x0, y, WHITE, Align::Left);
        y += 52.0;
        gfx.fill(x0, y, iw, 1.0, with_alpha(WHITE, 40));
        y += 14.0;

        let lines = lines(loc);
        self.skip = self.skip.min(lines.len().saturating_sub(1));
        let hidden = draw_encounters(gfx, &lines, self.skip, x0, y, iw, bottom - 34.0, false, self.shiny);
        more(gfx, self.skip, hidden, x0, bottom - 26.0);
        crate::hints(gfx, &[("Y", if self.shiny { "Usual colours" } else { "Shiny" }), ("B", "Back")], xbox);
    }
}

// ---- the encounter list, shared with the panel beside the game ---------------------

/// Shiny icons on / off in every route guide, kept for next time. Returns the new value.
pub fn toggle_shiny() -> bool {
    let mut s = settings::get();
    s.route_shiny = !s.route_shiny;
    settings::save(&s);
    s.route_shiny
}

/// One line of a place's encounter list.
pub enum Line {
    /// An area of the place ("B1F").
    Sub(String),
    /// A method ("Surfing") and how many Pokémon it has.
    Head(String, usize),
    /// (species for the icon, 0 for none; name; level; rate; rate as 0..1; note).
    Row(u16, String, String, String, f32, &'static str),
}

/// A place's encounters as lines: areas, methods, then each Pokémon.
pub fn lines(loc: &Location) -> Vec<Line> {
    let mut out = Vec::new();
    for a in &loc.areas {
        if loc.areas.len() > 1 && !a.name.is_empty() {
            out.push(Line::Sub(a.name.to_string()));
        }
        let mut k = 0;
        while k < a.encs.len() {
            let mth = routes::method_label(a.encs[k].method);
            let n = a.encs[k..].iter().take_while(|e| routes::method_label(e.method) == mth).count();
            out.push(Line::Head(mth.to_string(), n));
            for e in &a.encs[k..k + n] {
                let lv = if e.min == e.max { format!("Lv {}", e.min) } else { format!("Lv {}–{}", e.min, e.max) };
                let fixed = e.rate == "100" && matches!(e.method, "gift" | "gift-egg" | "static" | "npc-trade");
                let rate = if fixed { String::new() } else { format!("{}%", e.rate.replace('-', "–")) };
                let frac = if fixed { 0.0 } else { e.rate.split('-').next_back().and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(0.0) / 100.0 };
                // Hacks' own species (their own names) may not be the national one: no icon.
                let icon = if e.name.is_empty() { e.species } else { 0 };
                out.push(Line::Row(icon, e.display_name(), lv, rate, frac.clamp(0.0, 1.0), e.note));
            }
            k += n;
        }
    }
    out
}

thread_local! {
    /// Pokémon icons by species and size (None: there's no icon).
    static ICONS: std::cell::RefCell<std::collections::HashMap<(u16, u32, bool), Option<(crate::gfx::Tex, f32, f32)>>> = Default::default();
}

/// Draws a Pokémon's icon (PokéSprite or PKHeX) in a size × size box. False if there's none.
fn icon(gfx: &mut Gfx, species: u16, shiny: bool, x: f32, y: f32, size: f32) -> bool {
    if species == 0 {
        return false;
    }
    ICONS.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 300 || matches!(m.get(&(species, size as u32, shiny)), Some(Some((t, _, _))) if !t.live()) {
            m.clear();
        }
        if !m.contains_key(&(species, size as u32, shiny)) && !crate::bank_ui::decode_allowed() {
            return false; // decoded over the next frames
        }
        let t = m.entry((species, size as u32, shiny)).or_insert_with(|| {
            let want = crate::sprites::Want { national: Some(species), species: routes::species_name(species), shiny, form: 0, female: false, gen: 0 };
            crate::sprites::icon(&want).and_then(|p| crate::bank_ui::sprite_texture(gfx, &p, size, false))
        });
        match t {
            Some((t, w, h)) => {
                let (w, h) = (*w, *h);
                crate::bank_ui::draw_sprite_at(gfx, t, w, h, x, y, size, 255);
                true
            }
            None => false,
        }
    })
}

/// "▲ 3 above · 12 more ▼" under a list that doesn't fit.
pub fn more(gfx: &mut Gfx, above: usize, below: usize, x: f32, y: f32) {
    let t = match (above, below) {
        (0, 0) => return,
        (0, b) => format!("{b} more ▼"),
        (a, 0) => format!("▲ {a} above"),
        (a, b) => format!("▲ {a} above · {b} more ▼"),
    };
    gfx.text(&t, 16.0, false, x, y, with_alpha(WHITE, 150), Align::Left);
}

/// Draws encounter lines from `skip` in the box from (x0, y) to x0 + iw and `bottom`:
/// icons, names, levels and rate bars, in two columns when there's room. `compact` is
/// the narrow panel beside the game; `shiny` draws shiny icons. Returns how many lines didn't fit.
pub fn draw_encounters(gfx: &mut Gfx, lines: &[Line], skip: usize, x0: f32, y: f32, iw: f32, bottom: f32, compact: bool, shiny: bool) -> usize {
    let th = settings::theme();
    let (fs, isz) = if compact { (18.0, 34.0) } else { (21.0, 44.0) };
    let height = |l: &Line| match l {
        Line::Sub(_) => if compact { 40.0 } else { 50.0 },
        Line::Head(..) => if compact { 32.0 } else { 40.0 },
        Line::Row(.., n) => (if compact { 42.0 } else { 52.0 }) + if n.is_empty() { 0.0 } else if compact { 18.0 } else { 22.0 },
    };
    // Two columns when each would still be 440 wide and one isn't enough; a short
    // list stays in one column of a readable width.
    let fits = y + lines.iter().skip(skip).map(height).sum::<f32>() <= bottom;
    let cols = if !compact && !fits && iw >= 2.0 * 440.0 + 40.0 { 2 } else { 1 };
    let colw = if cols == 1 && !compact { iw.min(720.0) } else { (iw - 40.0 * (cols - 1) as f32) / cols as f32 };
    let dim = with_alpha(WHITE, 150);
    // Notes in amber; a darker one on light palettes.
    let note_c = if th.light { Color::RGBA(150, 92, 0, 255) } else { Color::RGBA(255, 210, 120, 220) };
    let (mut col, mut cy) = (0usize, y);
    let mut k = skip;
    while k < lines.len() {
        let h = height(&lines[k]);
        // A heading never ends a column on its own.
        let keep = if matches!(lines[k], Line::Head(..) | Line::Sub(_)) { lines.get(k + 1).map(height).unwrap_or(0.0) } else { 0.0 };
        if cy + h + keep > bottom {
            col += 1;
            cy = y;
            if col >= cols {
                return lines.len() - k;
            }
        }
        let cx = x0 + col as f32 * (colw + 40.0);
        match &lines[k] {
            Line::Sub(t) => {
                let t = crate::fit_text(gfx, t, fs + 3.0, true, colw);
                gfx.text(&t, fs + 3.0, true, cx, cy + 12.0, WHITE, Align::Left);
            }
            Line::Head(t, n) => {
                let hs = if compact { 14.0 } else { 16.0 };
                let w = gfx.text(&t.to_uppercase(), hs, true, cx, cy + 12.0, with_alpha(th.accent, 255), Align::Left);
                let nw = gfx.text(&n.to_string(), hs, false, cx + w + 10.0, cy + 12.0, dim, Align::Left);
                let lx = cx + w + nw + 22.0;
                gfx.fill(lx, cy + 12.0 + hs * 0.6, (cx + colw - lx).max(0.0), 1.0, with_alpha(WHITE, 30));
            }
            Line::Row(sp, name, lv, rate, frac, note) => {
                let has = icon(gfx, *sp, shiny, cx - 4.0, cy - 2.0, isz);
                let nx = cx + if has { isz + 8.0 } else { 0.0 };
                let rw = if compact { 64.0 } else { 120.0f32.min(colw * 0.28) };
                let lvx = cx + colw - rw - if compact { 14.0 } else { 20.0 };
                let ls = fs - 2.0;
                let lvw = gfx.measure(lv, ls, false).0;
                let nm = crate::fit_text(gfx, name, fs, true, (lvx - lvw - 12.0 - nx).max(40.0));
                gfx.text(&nm, fs, true, nx, cy + 4.0, WHITE, Align::Left);
                gfx.text(lv, ls, false, lvx, cy + 6.0, dim, Align::Right);
                // How often: a bar and the percentage.
                let bx = cx + colw - rw;
                let by = cy + fs + 10.0;
                if !rate.is_empty() {
                    gfx.text(rate, ls, true, cx + colw, cy + 4.0, WHITE, Align::Right);
                    gfx.pill(bx, by, rw, 5.0, with_alpha(WHITE, 36));
                    gfx.pill(bx, by, (rw * frac).max(5.0), 5.0, with_alpha(th.accent, 230));
                } else {
                    gfx.text("once", ls - 1.0, false, cx + colw, cy + 6.0, dim, Align::Right);
                }
                if !note.is_empty() {
                    let ns = if compact { 14.0 } else { 16.0 };
                    let n = crate::fit_text(gfx, note, ns, false, colw - (nx - cx));
                    gfx.text(&n, ns, false, nx, by + if rate.is_empty() { 0.0 } else { 10.0 }, note_c, Align::Left);
                }
            }
        }
        cy += h;
        k += 1;
    }
    0
}
