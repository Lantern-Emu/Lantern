//! Poké Bank screen: games on the left, their Pokémon in the middle, details on the right.

use crate::bank::ops::{self, Plan};
use crate::bank::{GameReport, Kind, Mon};
use crate::config::Library;
use crate::gfx::{Align, Gfx, Hit};
use sdl2::pixels::Color;

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color::RGBA(r, g, b, a)
}
const WHITE: Color = Color::RGBA(255, 255, 255, 255);
const ROW_H: f32 = 54.0;

pub enum Action {
    None,
    Close,
}

pub struct BankView {
    lib: Library,
    /// Action menu for the selected Pokémon, and the highlighted entry.
    menu: Option<(Vec<Plan>, usize)>,
    /// Waiting for A to confirm this menu entry.
    confirm: Option<usize>,
    /// Message for the app to show.
    pub toast: Option<String>,
    reports: Vec<GameReport>,
    /// 0 = All Pokémon, then one entry per game.
    game: usize,
    right: bool,
    row: usize,
    scroll: f32,
    /// Scroll of the game list (left) and of the actions menu, in rows.
    game_scroll: f32,
    menu_scroll: f32,
    /// Where the lists are on screen (for the mouse wheel): x where the Pokémon list starts.
    list_x: f32,
}

impl BankView {
    pub fn new(reports: Vec<GameReport>, lib: Library) -> Self {
        BankView { lib, menu: None, confirm: None, toast: None, reports, game: 0, right: false, row: 0, scroll: 0.0, game_scroll: 0.0, menu_scroll: 0.0, list_x: 500.0 }
    }

    /// Re-reads the saves that changed since the last scan (every save with `force`),
    /// backing each one up first. Returns what was re-read.
    pub fn rescan(&mut self, force: bool) -> crate::bank::ScanInfo {
        self.menu = None;
        self.confirm = None;
        let (reports, info) = crate::bank::scan_with(&self.lib, force);
        self.reports = reports;
        let n = self.rows().len();
        if self.row >= n {
            self.row = n.saturating_sub(1);
        }
        info
    }

    /// Mouse wheel at logical x: scrolls the menu, the game list or the Pokémon list,
    /// whichever is under the pointer.
    pub fn wheel(&mut self, x: f32, down: bool) {
        if self.confirm.is_some() {
            return;
        }
        if self.menu.is_none() {
            if x < self.list_x - 20.0 {
                self.right = false;
            } else if !self.rows().is_empty() {
                self.right = true;
            }
        }
        self.nav(!down, down, false, false, false);
    }

    /// The pointer is over game i: show it (unless a menu is open).
    pub fn hover_game(&mut self, i: usize) {
        if self.menu.is_none() && self.confirm.is_none() && i != self.game {
            self.click_game(i);
        }
    }

    /// The pointer is over menu entry i.
    pub fn hover_menu(&mut self, i: usize) {
        if self.confirm.is_none() {
            if let Some((plans, sel)) = &mut self.menu {
                if i < plans.len() {
                    *sel = i;
                }
            }
        }
    }

    pub fn click_game(&mut self, i: usize) {
        if self.menu.is_some() || self.confirm.is_some() {
            return;
        }
        if i != self.game {
            self.game = i;
            self.row = 0;
            self.scroll = 0.0;
        }
        self.right = false;
    }

    /// Selects a Pokémon row; true when it was already selected (so the click acts as A).
    pub fn click_row(&mut self, i: usize) -> bool {
        if self.menu.is_some() || self.confirm.is_some() {
            return false;
        }
        let again = self.right && self.row == i;
        self.right = true;
        self.row = i;
        again
    }

    /// Highlights a menu entry; true means "act on it now".
    pub fn click_menu(&mut self, i: usize) -> bool {
        if self.confirm.is_some() {
            return true; // click anywhere in the menu confirms
        }
        if let Some((_, sel)) = &mut self.menu {
            *sel = i;
            return true;
        }
        false
    }

    /// Handles A. Returns true when it was used.
    pub fn accept(&mut self) -> bool {
        if let Some(i) = self.confirm.take() {
            let rows = self.rows();
            if let (Some(&(ri, mi)), Some((plans, _))) = (rows.get(self.row), &self.menu) {
                let op = plans[i].op.clone();
                let msg = match ops::run(&self.reports, ri, mi, &op) {
                    Ok(m) => m,
                    Err(e) => format!("Not done: {e}"),
                };
                self.toast = Some(msg);
                self.menu = None;
                self.reports = crate::bank::scan_with(&self.lib, true).0;
                let n = self.rows().len();
                if self.row >= n {
                    self.row = n.saturating_sub(1);
                }
                if n == 0 {
                    self.right = false;
                }
            }
            return true;
        }
        if let Some((plans, sel)) = &self.menu {
            match &plans[*sel].blocked {
                Some(why) => self.toast = Some(format!("Can't: {why}")),
                None => self.confirm = Some(*sel),
            }
            return true;
        }
        if self.right {
            let rows = self.rows();
            if let Some(&(ri, mi)) = rows.get(self.row) {
                self.menu = Some((ops::plans(&self.reports, ri, mi), 0));
                return true;
            }
        }
        false
    }

    pub fn backups_made(&self) -> usize {
        self.reports.iter().filter(|r| r.backup.is_some()).count()
    }

    /// (report index, mon index) for the current list.
    fn rows(&self) -> Vec<(usize, usize)> {
        if self.game == 0 {
            let mut v: Vec<(usize, usize)> = self
                .reports
                .iter()
                .enumerate()
                .flat_map(|(r, rep)| (0..rep.mons.len()).map(move |m| (r, m)))
                .collect();
            v.sort_by_key(|&(r, m)| {
                let mon = &self.reports[r].mons[m];
                (mon.national.unwrap_or(u16::MAX), std::cmp::Reverse(mon.level))
            });
            v
        } else {
            (0..self.reports[self.game - 1].mons.len()).map(|m| (self.game - 1, m)).collect()
        }
    }

    pub fn nav(&mut self, up: bool, down: bool, left: bool, right: bool, back: bool) -> Action {
        if self.confirm.is_some() {
            if back {
                self.confirm = None;
            }
            return Action::None;
        }
        if let Some((plans, sel)) = &mut self.menu {
            if back || left {
                self.menu = None;
            } else if up && *sel > 0 {
                *sel -= 1;
            } else if down && *sel + 1 < plans.len() {
                *sel += 1;
            }
            return Action::None;
        }
        if back {
            if self.right {
                self.right = false;
                return Action::None;
            }
            return Action::Close;
        }
        let n_rows = self.rows().len();
        if left {
            self.right = false;
        }
        if right && n_rows > 0 {
            self.right = true;
        }
        if self.right {
            if up && self.row > 0 {
                self.row -= 1;
            }
            if down && self.row + 1 < n_rows {
                self.row += 1;
            }
        } else {
            let n = self.reports.len() + 1;
            let old = self.game;
            if up && self.game > 0 {
                self.game -= 1;
            }
            if down && self.game + 1 < n {
                self.game += 1;
            }
            if old != self.game {
                self.row = 0;
                self.scroll = 0.0;
            }
        }
        Action::None
    }

    pub fn draw(&mut self, gfx: &mut Gfx, dt: f32, xbox: bool) {
        let lw = gfx.lw();
        let th = crate::settings::theme();
        gfx.canvas.set_draw_color(th.bg);
        gfx.canvas.clear();
        gfx.grad_v(0.0, 0.0, lw, 420.0, th.accent, 70, 0);
        let m = 100.0;
        gfx.text("POKÉ BANK", 20.0, true, m, 50.0, rgba(255, 255, 255, 170), Align::Left);
        let total: usize = self.reports.iter().map(|r| r.mons.len()).sum();
        let readable = self.reports.iter().filter(|r| !r.mons.is_empty()).count();
        gfx.text(
            &format!("{total} Pokémon across {readable} game{}", if readable == 1 { "" } else { "s" }),
            40.0,
            true,
            m,
            84.0,
            WHITE,
            Align::Left,
        );
        gfx.text(
            "Pick a Pokémon and press A to copy or move it. Every save is backed up before it's read or written.",
            20.0,
            false,
            m,
            140.0,
            rgba(255, 255, 255, 150),
            Align::Left,
        );

        // Game list.
        let top = 200.0;
        // Column widths follow the window: games | Pokémon | details.
        let col_w = (lw * 0.21).clamp(300.0, 400.0);
        let detail_w = (lw * 0.27).clamp(360.0, 480.0);
        let entries: Vec<(String, String, bool)> = std::iter::once((
            "All Pokémon".to_string(),
            format!("{total}"),
            total > 0,
        ))
        .chain(self.reports.iter().map(|r| {
            let right = if !r.mons.is_empty() {
                r.mons.len().to_string()
            } else {
                match r.kind {
                    Kind::Unsupported => "—".into(),
                    _ => "0".into(),
                }
            };
            (r.title.replace("Pokémon ", ""), right, !r.mons.is_empty())
        }))
        .collect();
        // The game list scrolls to keep the selected game on screen.
        let g_visible = ((1080.0f32 - top - 110.0) / 50.0).floor().max(1.0) as usize;
        let g_target = (self.game as f32 - g_visible as f32 / 2.0 + 1.0).clamp(0.0, entries.len().saturating_sub(g_visible) as f32);
        self.game_scroll += (g_target - self.game_scroll) * (1.0 - (-dt * 14.0).exp());
        gfx.canvas.set_clip_rect(Some(gfx.r(m - 30.0, top - 10.0, col_w + 40.0, g_visible as f32 * 50.0 + 4.0)));
        for (i, (name, count, has)) in entries.iter().enumerate() {
            let y = top + (i as f32 - self.game_scroll) * 50.0;
            if y < top - 50.0 || y > top + g_visible as f32 * 50.0 {
                continue;
            }
            let sel = i == self.game;
            if sel {
                let c = if self.right { rgba(52, 55, 64, 255) } else { rgba(255, 255, 255, 255) };
                gfx.pill(m - 18.0, y - 6.0, col_w, 44.0, c);
            }
            let c = if sel && !self.right {
                rgba(12, 14, 20, 255)
            } else if *has {
                WHITE
            } else {
                rgba(255, 255, 255, 110)
            };
            // Only rows fully on screen can be clicked.
            if y >= top - 1.0 && y + 44.0 <= top + g_visible as f32 * 50.0 {
                gfx.hit(m - 18.0, y - 6.0, col_w, 44.0, Hit::Item(0, i));
            }
            gfx.text(name, 23.0, sel || *has, m, y, c, Align::Left);
            gfx.text(count, 21.0, false, m + col_w - 44.0, y + 2.0, c, Align::Right);
        }
        gfx.canvas.set_clip_rect(None);
        if entries.len() > g_visible {
            scroll_bar(gfx, m + col_w - 8.0, top, g_visible as f32 * 50.0, self.game_scroll, entries.len(), g_visible);
        }

        // Pokémon list.
        let lx = m + col_w + 50.0;
        self.list_x = lx;
        let list_w = (lw - lx - detail_w - 40.0 - m).max(420.0);
        let rows = self.rows();
        let visible = ((1080.0 - top - 110.0) / ROW_H).floor() as usize;
        if self.row >= rows.len() {
            self.row = rows.len().saturating_sub(1);
        }
        let target = (self.row as f32 - visible as f32 / 2.0 + 1.0).clamp(0.0, (rows.len().saturating_sub(visible)) as f32);
        self.scroll += (target - self.scroll) * (1.0 - (-dt * 14.0).exp());

        if rows.is_empty() {
            let msg = if self.game == 0 {
                "No Pokémon found in any save yet.".to_string()
            } else {
                let r = &self.reports[self.game - 1];
                r.note.clone().unwrap_or_else(|| "No Pokémon in this save yet.".into())
            };
            gfx.text(&msg, 26.0, false, lx, top, rgba(255, 255, 255, 170), Align::Left);
            if self.game > 0 {
                let r = &self.reports[self.game - 1];
                let kind = match r.kind {
                    Kind::Vanilla => "Official game",
                    Kind::FanGame => "Fan game",
                    Kind::Unsupported => "Not supported",
                };
                gfx.text(&format!("{kind} · {}", r.engine), 20.0, false, lx, top + 44.0, rgba(255, 255, 255, 110), Align::Left);
            }
        } else {
            gfx.canvas.set_clip_rect(Some(gfx.r(lx - 30.0, top - 10.0, list_w + 60.0, visible as f32 * ROW_H + 10.0)));
            for (i, &(ri, mi)) in rows.iter().enumerate() {
                let y = top + (i as f32 - self.scroll) * ROW_H;
                if y < top - ROW_H || y > top + visible as f32 * ROW_H {
                    continue;
                }
                let mon = &self.reports[ri].mons[mi];
                let sel = self.right && i == self.row;
                if y >= top - 1.0 && y + 46.0 <= top + visible as f32 * ROW_H {
                    gfx.hit(lx - 18.0, y - 7.0, list_w, 46.0, Hit::Item(1, i));
                }
                if sel {
                    gfx.pill(lx - 18.0, y - 7.0, list_w, 46.0, WHITE);
                }
                let c = if sel { rgba(12, 14, 20, 255) } else { WHITE };
                let dim = if sel { rgba(12, 14, 20, 170) } else { rgba(255, 255, 255, 140) };
                let num = mon.national.map(|n| format!("#{n:03}")).unwrap_or_else(|| "#???".into());
                gfx.text(&num, 18.0, false, lx, y + 4.0, dim, Align::Left);
                let mut name = mon.species.clone();
                if mon.egg {
                    name = format!("Egg ({name})");
                }
                let w = gfx.text(&name, 24.0, true, lx + 70.0, y, c, Align::Left);
                let mut x = lx + 70.0 + w + 10.0;
                if mon.shiny {
                    x += gfx.text("SHINY", 15.0, true, x, y + 6.0, if sel { rgba(170, 110, 0, 255) } else { rgba(250, 190, 40, 255) }, Align::Left) + 10.0;
                }
                if let Some(n) = &mon.nickname {
                    gfx.text(&format!("“{n}”"), 20.0, false, x, y + 3.0, dim, Align::Left);
                }
                let where_ = if self.game == 0 {
                    self.reports[ri].title.replace("Pokémon ", "")
                } else {
                    mon.location.clone()
                };
                gfx.text(&where_, 20.0, false, lx + list_w - 150.0, y + 3.0, dim, Align::Right);
                gfx.text(&format!("Lv {}", mon.level), 21.0, true, lx + list_w - 40.0, y + 2.0, c, Align::Right);
            }
            gfx.canvas.set_clip_rect(None);
            if rows.len() > visible {
                scroll_bar(gfx, lx + list_w + 4.0, top, visible as f32 * ROW_H, self.scroll, rows.len(), visible);
            }
        }

        // Detail panel.
        let dx = lx + list_w + 40.0;
        if let Some(&(ri, mi)) = rows.get(self.row) {
            if self.right {
                self.detail(gfx, dx, top, ri, mi, detail_w);
            }
        }

        if self.menu.is_some() {
            self.draw_menu(gfx, lw, dt);
        }
        if self.confirm.is_some() {
            crate::hints(gfx, &[("A", "Confirm"), ("B", "Cancel")], xbox);
        } else if self.menu.is_some() {
            crate::hints(gfx, &[("A", "Choose"), ("B", "Close")], xbox);
        } else if self.right {
            crate::hints(gfx, &[("A", "Actions"), ("X", "Rescan"), ("Y", "Force rescan"), ("B", "Back")], xbox);
        } else {
            crate::hints(gfx, &[("X", "Rescan"), ("Y", "Force rescan"), ("B", "Back")], xbox);
        }
    }

    fn draw_menu(&mut self, gfx: &mut Gfx, lw: f32, dt: f32) {
        let Some((plans, sel)) = &self.menu else { return };
        let (plans, sel) = (plans.clone(), *sel);
        let sel = &sel;
        gfx.fill(0.0, 0.0, lw, 1080.0, rgba(5, 6, 10, 170));
        let w = 760.0f32.min(lw - 200.0);
        let x = (lw - w) / 2.0;
        let row_h = 46.0;
        let notes: Vec<String> = ops::unavailable(&self.reports)
            .iter()
            .flat_map(|n| crate::wrap(gfx, n, 16.0, w - 72.0))
            .collect();
        // As many entries as fit on screen; the rest scroll.
        let fit = (((1080.0 - 120.0 - 270.0 - notes.len() as f32 * 24.0) / row_h).floor() as usize).clamp(3, plans.len().max(3));
        let shown = plans.len().min(fit);
        let target = (*sel as f32 - shown as f32 / 2.0 + 1.0).clamp(0.0, plans.len().saturating_sub(shown) as f32);
        self.menu_scroll += (target - self.menu_scroll) * (1.0 - (-dt * 14.0).exp());
        let h = 170.0 + shown as f32 * row_h + 100.0 + notes.len() as f32 * 24.0;
        let y = ((1080.0 - h) / 2.0).max(60.0);
        crate::rounded_rect(gfx, x, y, w, h, 22.0, crate::settings::theme().panel);
        let rows = self.rows();
        if let Some(&(ri, mi)) = rows.get(self.row) {
            let m = &self.reports[ri].mons[mi];
            gfx.text(&format!("{}  ·  Lv {}", m.species, m.level), 30.0, true, x + 36.0, y + 28.0, WHITE, Align::Left);
            gfx.text(
                &format!("{} · {}", self.reports[ri].title.replace("Pokémon ", ""), m.location),
                19.0,
                false,
                x + 36.0,
                y + 72.0,
                rgba(255, 255, 255, 150),
                Align::Left,
            );
        }
        let top = y + 120.0;
        gfx.canvas.set_clip_rect(Some(gfx.r(x, top - 8.0, w, shown as f32 * row_h + 4.0)));
        for (i, p) in plans.iter().enumerate() {
            let yy = top + (i as f32 - self.menu_scroll) * row_h;
            if yy < top - row_h || yy > top + shown as f32 * row_h {
                continue;
            }
            let on = i == *sel;
            if yy >= top - 1.0 && yy + 40.0 <= top + shown as f32 * row_h {
                gfx.hit(x + 20.0, yy - 6.0, w - 40.0, 40.0, Hit::Item(2, i));
            }
            if on {
                gfx.pill(x + 20.0, yy - 6.0, w - 40.0, 40.0, if p.blocked.is_some() { rgba(70, 72, 82, 255) } else { WHITE });
            }
            let c = match (on, p.blocked.is_some()) {
                (true, false) => rgba(12, 14, 20, 255),
                (_, true) => rgba(255, 255, 255, 95),
                (false, false) => WHITE,
            };
            gfx.text(&p.label, 22.0, on, x + 40.0, yy, c, Align::Left);
            if p.blocked.is_some() {
                gfx.text("not possible", 16.0, false, x + w - 44.0, yy + 4.0, rgba(255, 255, 255, 90), Align::Right);
            }
        }
        gfx.canvas.set_clip_rect(None);
        if plans.len() > shown {
            scroll_bar(gfx, x + w - 14.0, top, shown as f32 * row_h, self.menu_scroll, plans.len(), shown);
        }
        // Reason or confirmation line under the list.
        let by = top + shown as f32 * row_h + 16.0;
        let p = &plans[*sel];
        if let Some(i) = self.confirm {
            let line = &plans[i].confirm;
            for (k, l) in crate::wrap(gfx, line, 21.0, w - 72.0).iter().enumerate() {
                gfx.text(l, 21.0, true, x + 36.0, by + k as f32 * 28.0, rgba(255, 210, 120, 255), Align::Left);
            }
            gfx.text("A backup of the save is made first.", 17.0, false, x + 36.0, by + 60.0, rgba(255, 255, 255, 140), Align::Left);
        } else if let Some(why) = &p.blocked {
            for (k, l) in crate::wrap(gfx, why, 19.0, w - 72.0).iter().enumerate() {
                gfx.text(l, 19.0, false, x + 36.0, by + k as f32 * 26.0, rgba(255, 150, 130, 255), Align::Left);
            }
        }
        let ny = y + h - 30.0 - notes.len() as f32 * 24.0;
        for (k, n) in notes.iter().enumerate() {
            gfx.text(n, 16.0, false, x + 36.0, ny + k as f32 * 24.0, rgba(255, 255, 255, 110), Align::Left);
        }
    }

    fn detail(&self, gfx: &mut Gfx, x: f32, y: f32, ri: usize, mi: usize, w: f32) {
        let r = &self.reports[ri];
        let mon: &Mon = &r.mons[mi];
        crate::rounded_rect(gfx, x - 24.0, y - 18.0, w, 760.0, 18.0, crate::settings::theme().panel);
        let vx = x + (w * 0.3).min(150.0);
        let mut yy = y;
        let tw = gfx.text(&mon.species, 34.0, true, x, yy, WHITE, Align::Left);
        if mon.shiny {
            gfx.text("SHINY", 17.0, true, x + tw + 14.0, yy + 12.0, rgba(250, 190, 40, 255), Align::Left);
        }
        yy += 48.0;
        let sub = format!(
            "Lv {}{}  ·  {}",
            mon.level,
            mon.nature.as_deref().map(|n| format!("  ·  {n}")).unwrap_or_default(),
            r.title.replace("Pokémon ", "")
        );
        gfx.text(&sub, 20.0, false, x, yy, rgba(255, 255, 255, 180), Align::Left);
        yy += 30.0;
        gfx.text(&mon.location, 20.0, false, x, yy, rgba(255, 255, 255, 140), Align::Left);
        yy += 44.0;
        let label = |gfx: &mut Gfx, t: &str, y: f32| {
            gfx.text(t, 15.0, true, x, y, rgba(255, 255, 255, 120), Align::Left);
        };
        label(gfx, "MOVES", yy);
        yy += 26.0;
        for mv in &mon.moves {
            gfx.text(mv, 21.0, false, x, yy, WHITE, Align::Left);
            yy += 30.0;
        }
        yy += 14.0;
        if let Some(item) = &mon.item {
            label(gfx, "HELD ITEM", yy);
            gfx.text(item, 21.0, false, vx, yy - 3.0, WHITE, Align::Left);
            yy += 36.0;
        }
        if let Some(iv) = mon.ivs {
            label(gfx, "IVs", yy);
            let s = format!("{}/{}/{}/{}/{}/{}", iv[0], iv[1], iv[2], iv[3], iv[4], iv[5]);
            gfx.text(&s, 21.0, false, vx, yy - 3.0, WHITE, Align::Left);
            yy += 36.0;
        }
        if let Some(ot) = &mon.ot {
            label(gfx, "TRAINER", yy);
            let s = match mon.ot_id {
                Some(id) => format!("{ot} ({id:05})"),
                None => ot.clone(),
            };
            gfx.text(&s, 21.0, false, vx, yy - 3.0, WHITE, Align::Left);
            yy += 36.0;
        }
        yy += 14.0;
        label(gfx, "COULD GO TO", yy);
        yy += 28.0;
        let mut any = false;
        for o in &self.reports {
            if o.title == r.title || o.is_bank || o.kind == Kind::Unsupported {
                continue;
            }
            let (mark, c) = match o.accepts(mon) {
                Some(true) => ("•", rgba(120, 220, 140, 255)),
                Some(false) => continue,
                None => ("?", rgba(255, 255, 255, 120)),
            };
            any = true;
            gfx.text(mark, 20.0, true, x, yy, c, Align::Left);
            gfx.text(&o.title.replace("Pokémon ", ""), 20.0, false, x + 28.0, yy, c, Align::Left);
            yy += 28.0;
            if yy > y + 700.0 {
                break;
            }
        }
        if !any {
            gfx.text("No other game can hold it", 20.0, false, x, yy, rgba(255, 255, 255, 120), Align::Left);
        }
        if let Some(p) = &mon.problem {
            gfx.text(&format!("! {p}"), 18.0, false, x, y + 700.0, rgba(255, 140, 120, 255), Align::Left);
        }
    }
}

/// A thin scroll indicator: where the visible part sits in the whole list.
fn scroll_bar(gfx: &mut Gfx, x: f32, y: f32, h: f32, scroll: f32, total: usize, visible: usize) {
    gfx.fill(x, y, 4.0, h, rgba(255, 255, 255, 30));
    let frac = visible as f32 / total.max(1) as f32;
    let bh = (h * frac).max(30.0);
    let by = y + (h - bh) * (scroll / (total - visible).max(1) as f32).clamp(0.0, 1.0);
    gfx.fill(x, by, 4.0, bh, rgba(255, 255, 255, 150));
}
