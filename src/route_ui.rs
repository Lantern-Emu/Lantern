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
}

impl RouteView {
    pub fn new(game: &Game) -> Self {
        let _s = crate::diag::step("opening the route guide");
        let (tx, rx) = channel();
        let g = game.clone();
        std::thread::spawn(move || {
            let _ = tx.send(routes::offline(&g));
        });
        RouteView { title: game.title.clone(), rx: Some(rx), locs: &[], err: None, sel: 0, scroll: 0.0, skip: 0, right: false }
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

    pub fn draw(&mut self, gfx: &mut Gfx, dt: f32, xbox: bool) {
        self.poll();
        let th = settings::theme();
        let lw = gfx.lw();
        gfx.canvas.set_draw_color(th.bg);
        gfx.canvas.clear();
        gfx.grad_v(0.0, 0.0, lw, 420.0, with_alpha(th.accent, 255), 70, 0);
        crate::deco::ambient(gfx);
        let m = 100.0;
        gfx.text("ROUTE GUIDE", 20.0, true, m, 50.0, with_alpha(WHITE, 170), Align::Left);
        gfx.text(&self.title, 40.0, true, m, 84.0, WHITE, Align::Left);
        let sub = if self.locs.is_empty() { String::new() } else { format!("{} places with wild Pokémon", self.locs.len()) };
        let sw = gfx.text(&sub, 20.0, false, m, 140.0, with_alpha(WHITE, 160), Align::Left);
        if !self.locs.is_empty() {
            // ◀ / ▶ moves between the places and their list.
            let (b, l, k) = if self.right { ("◀", "Places", Keycode::Left) } else { ("▶", "Scroll the list", Keycode::Right) };
            crate::button_chip(gfx, b, l, m + sw + 24.0, 137.0, 18.0, xbox, Some(Hit::Key(k)));
        }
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

        // Places.
        let lw_list = (lw * 0.28).clamp(340.0, 520.0);
        let row = 48.0;
        let visible = ((1080.0 - top - 120.0) / row).floor() as usize;
        let target = (self.sel as f32 - visible as f32 / 2.0 + 1.0).clamp(0.0, self.locs.len().saturating_sub(visible) as f32);
        self.scroll += (target - self.scroll) * (1.0 - (-dt * 14.0).exp());
        gfx.canvas.set_clip_rect(Some(gfx.r(m - 30.0, top - 10.0, lw_list + 40.0, visible as f32 * row + 4.0)));
        for (i, loc) in self.locs.iter().enumerate() {
            let y = top + (i as f32 - self.scroll) * row;
            if y < top - row || y > top + visible as f32 * row {
                continue;
            }
            let on = i == self.sel;
            if y >= top - 1.0 && y + row <= top + visible as f32 * row + 1.0 {
                gfx.hit(m - 18.0, y - 6.0, lw_list, row - 4.0, Hit::Item(LIST, i));
            }
            if on {
                let c = if self.right { Color::RGBA(52, 55, 64, 255) } else { WHITE };
                gfx.pill(m - 18.0, y - 6.0, lw_list, row - 4.0, c);
            }
            let c = if on && !self.right { INK } else { WHITE };
            let name = crate::fit_text(gfx, loc.name, 22.0, on, lw_list - 30.0);
            gfx.text(&name, 22.0, on, m, y, c, Align::Left);
        }
        gfx.canvas.set_clip_rect(None);

        // Encounters of the highlighted place.
        let x0 = m + lw_list + 50.0;
        let iw = (lw - x0 - m).min(900.0);
        crate::rounded_rect(gfx, x0 - 30.0, top - 20.0, iw + 60.0, 1080.0 - top - 100.0, 18.0, th.panel);
        enum L {
            Sub(String),
            Head(String),
            Row(String, String, String, &'static str),
        }
        let loc = &self.locs[self.sel];
        let mut lines = Vec::new();
        for a in &loc.areas {
            if loc.areas.len() > 1 && !a.name.is_empty() {
                lines.push(L::Sub(a.name.to_string()));
            }
            let mut last = "";
            for e in &a.encs {
                let mth = routes::method_label(e.method);
                if mth != last {
                    lines.push(L::Head(mth.to_string()));
                    last = mth;
                }
                let lv = if e.min == e.max { format!("Lv {}", e.min) } else { format!("Lv {}–{}", e.min, e.max) };
                let rate = if e.rate == "100" && matches!(e.method, "gift" | "gift-egg" | "static" | "npc-trade") { String::new() } else { format!("{}%", e.rate.replace('-', "–")) };
                lines.push(L::Row(e.display_name(), lv, rate, e.note));
            }
        }
        self.skip = self.skip.min(lines.len().saturating_sub(1));
        let bottom = 1080.0 - 140.0;
        let mut y = top;
        let dim = with_alpha(WHITE, 150);
        let mut hidden = 0;
        for (k, line) in lines.iter().enumerate().skip(self.skip) {
            let h = match line {
                L::Sub(_) => 48.0,
                L::Head(_) => 42.0,
                L::Row(_, _, _, n) => 34.0 + if n.is_empty() { 0.0 } else { 22.0 },
            };
            if y + h > bottom {
                hidden = lines.len() - k;
                break;
            }
            match line {
                L::Sub(t) => {
                    gfx.text(t, 24.0, true, x0, y + 8.0, WHITE, Align::Left);
                }
                L::Head(t) => {
                    gfx.text(&t.to_uppercase(), 17.0, true, x0, y + 12.0, with_alpha(th.accent, 240), Align::Left);
                }
                L::Row(name, lv, rate, note) => {
                    gfx.text(name, 22.0, true, x0, y, WHITE, Align::Left);
                    gfx.text(lv, 20.0, false, x0 + iw - 140.0, y + 1.0, dim, Align::Right);
                    gfx.text(rate, 22.0, true, x0 + iw, y, WHITE, Align::Right);
                    if !note.is_empty() {
                        let n = crate::fit_text(gfx, note, 17.0, false, iw);
                        gfx.text(&n, 17.0, false, x0 + 12.0, y + 28.0, Color::RGBA(255, 210, 120, 220), Align::Left);
                    }
                }
            }
            y += h;
        }
        if hidden > 0 {
            gfx.text(&format!("{hidden} more ▼"), 17.0, false, x0, bottom + 4.0, dim, Align::Left);
        }
        crate::hints(gfx, &[("B", "Back")], xbox);
    }
}
