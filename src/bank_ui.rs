//! Bank screen: games on the left, their Pokémon in the middle, details on the right.

use crate::bank::ops::{self, Op, Plan};
use crate::bank::{GameReport, Kind, Mon};
use crate::config::Library;
use crate::gfx::{Align, Gfx, Hit};
use sdl2::pixels::Color;

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color::RGBA(r, g, b, a)
}
const WHITE: Color = Color::RGBA(255, 255, 255, 255);
const ROW_H: f32 = 54.0;
/// A tile in the tiles view (square, gap included).
const TILE: f32 = 100.0;

pub enum Action {
    None,
    Close,
}

/// One line of an action menu. `sub` = choosing it opens a list of games.
#[derive(Clone)]
struct Entry {
    plan: Plan,
    sub: Option<Vec<Entry>>,
    /// Small grey text on the right (where a game comes from).
    tag: String,
}

struct Menu {
    items: Vec<Entry>,
    sel: usize,
    /// The list this one was opened from (choosing a game), and its selection.
    parent: Option<(Vec<Entry>, usize)>,
    /// "Copy to which game?" while choosing a game.
    heading: Option<String>,
}

/// A line of the game list: All Pokémon, a section heading, or a game (report index).
#[derive(Clone, Copy, PartialEq)]
enum Slot {
    All,
    Head(usize),
    Game(usize),
}

pub(crate) use crate::official::{TYPES, TYPE_COLORS};

/// A Pokémon sprite ready to draw in a `size` box: (texture, drawn width, height).
/// PokéSprite's gen 8 icons share one 68×56 canvas, so the whole canvas is drawn at the
/// same scale for every species: a Charmander stays smaller than a Charizard. Other
/// pictures (a fan game's own Pokémon) are brought to the same canvas height. Enlarged
/// without smoothing first, so the pixels stay crisp; `grey` dims it to a silhouette.
pub(crate) fn sprite_texture(gfx: &Gfx, path: &std::path::Path, size: f32, grey: bool) -> Option<(crate::gfx::Tex, f32, f32)> {
    let _s = crate::diag::step("decoding a sprite");
    let started = std::time::Instant::now();
    let out = (|| {
        // Sprites cached before strips were cut to their first frame are cut here.
        let mut img = crate::sprites::first_frame(image::open(path).ok()?.to_rgba8());
        let (w, h) = img.dimensions();
        // Greyed before it's enlarged: a fraction of the pixels to go through.
        if grey {
            for p in img.pixels_mut() {
                let l = (p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114) / 1000;
                let v = (60 + l * 70 / 255) as u8;
                *p = image::Rgba([v, v, v, (p[3] as u32 * 150 / 255) as u8]);
            }
        }
        // The canvas is drawn wider than the box: icons have wide margins all round.
        let f = size * 1.6 / 68.0 * 56.0 / h.max(1) as f32;
        let k = f.ceil().max(1.0) as u32;
        let big = image::imageops::resize(&img, w * k, h * k, image::imageops::FilterType::Nearest);
        let t = crate::gfx::texture_from_rgba(&gfx.tc, &big)?;
        Some((t, w as f32 * f, h as f32 * f))
    })();
    DECODE.with(|d| {
        let (at, spent) = d.get();
        d.set((at, spent + started.elapsed()));
    });
    out
}

thread_local! {
    /// When the current decoding window began, and how long sprites took in it.
    static DECODE: std::cell::Cell<(std::time::Instant, std::time::Duration)> = std::cell::Cell::new((std::time::Instant::now(), std::time::Duration::ZERO));
}

/// May another sprite be decoded this frame? Each ~16 ms window gets 6 ms of decoding;
/// the rest wait for the next frames (a screen full of new sprites fills in over a few
/// frames rather than freezing for one). Callers draw a placeholder meanwhile.
pub(crate) fn decode_allowed() -> bool {
    DECODE.with(|d| {
        let (at, spent) = d.get();
        if at.elapsed() > std::time::Duration::from_millis(16) {
            d.set((std::time::Instant::now(), std::time::Duration::ZERO));
            return true;
        }
        spent < std::time::Duration::from_millis(6)
    })
}

/// Draws a sprite from `sprite_texture` standing on the bottom of the `size` box at
/// (x, y), centred across it: every Pokémon on the same ground line.
/// Two lines under a detail panel: what the sprite shown is, and its file.
pub(crate) fn draw_sprite_source(gfx: &mut Gfx, lib: &Library, title: &str, path: &std::path::Path, x: f32, y: f32, max_w: f32) {
    let label = crate::fit_text(gfx, &format!("Sprite: {}", crate::sprites::source_label(lib, title, path)), 14.0, false, max_w);
    gfx.text(&label, 14.0, false, x, y, rgba(255, 255, 255, 130), Align::Left);
    let file = crate::fit_text_end(gfx, &crate::addgame::tilde(path), 13.0, false, max_w);
    gfx.text(&file, 13.0, false, x, y + 19.0, rgba(255, 255, 255, 90), Align::Left);
}

pub(crate) fn draw_sprite_at(gfx: &mut Gfx, t: &mut crate::gfx::Tex, w: f32, h: f32, x: f32, y: f32, size: f32, alpha: u8) {
    t.set_alpha_mod(alpha);
    let _ = gfx.canvas.copy(t, None, gfx.r(x + (size - w) / 2.0, y + size - h, w, h));
}

/// An item icon (PokéSprite's 32×32 pictures) at a whole-number scale, crisp.
pub(crate) fn item_texture(gfx: &Gfx, path: &std::path::Path, size: f32) -> Option<crate::gfx::Tex> {
    let img = image::open(path).ok()?.to_rgba8();
    let k = ((size / img.height().max(1) as f32).round() as u32).max(1);
    let big = image::imageops::resize(&img, img.width() * k, img.height() * k, image::imageops::FilterType::Nearest);
    crate::gfx::texture_from_rgba(&gfx.tc, &big)
}

/// Draws the icon of item `name` (when PokéSprite has one) in a `size` square at (x, y).
/// Returns whether it drew.
pub(crate) fn draw_item(gfx: &mut Gfx, cache: &mut std::collections::HashMap<(std::path::PathBuf, u32), Option<crate::gfx::Tex>>, name: &str, x: f32, y: f32, size: f32) -> bool {
    let Some(path) = crate::sprites::item_icon(name) else { return false };
    let t = cache.entry((path.clone(), size as u32)).or_insert_with(|| item_texture(gfx, &path, size));
    match t {
        Some(t) => {
            t.set_alpha_mod(255);
            let _ = gfx.canvas.copy(t, None, gfx.r(x, y, size, size));
            true
        }
        None => false,
    }
}

/// A type badge: a rounded chip in the type's colour with its name, dark text on the
/// light colours. Returns its width.
pub(crate) fn type_badge(gfx: &mut Gfx, t: usize, x: f32, y: f32) -> f32 {
    let (w, h) = (132.0, 32.0);
    let (r, g, b) = TYPE_COLORS[t % 18];
    gfx.pill(x, y, w, h, rgba(r, g, b, 255));
    let light = (r as u32 * 299 + g as u32 * 587 + b as u32 * 114) / 1000 > 165;
    let tc = if light { rgba(20, 22, 28, 255) } else { WHITE };
    gfx.text(&TYPES[t % 18].to_uppercase(), 16.0, true, x + w / 2.0, y + 7.0, tc, Align::Center);
    w
}


/// One dropdown of the filter panel: its name and its (label, settings word) ticks.
/// Ticks in one dropdown widen the match (Fire or Water); dropdowns narrow it.
struct Group {
    name: &'static str,
    items: Vec<(String, String)>,
}

fn groups() -> Vec<Group> {
    let g = |name, items: Vec<(&str, &str)>| Group { name, items: items.into_iter().map(|(a, b)| (a.to_string(), b.to_string())).collect() };
    vec![
        g("Game type", vec![("Official games", "official"), ("ROM hacks", "hack"), ("Fan & custom games", "fan"), ("Lantern Bank", "bank")]),
        Group { name: "Pokémon type", items: TYPES.iter().map(|t| (t.to_string(), format!("type:{}", t.to_lowercase()))).collect() },
        g(
            "IVs",
            vec![
                ("6 perfect (all 31)", "iv:6"),
                ("5 perfect", "iv:5"),
                ("4 perfect", "iv:4"),
                ("3 perfect", "iv:3"),
                ("2 perfect", "iv:2"),
                ("1 perfect", "iv:1"),
                ("No perfect IVs", "iv:0"),
            ],
        ),
        g("EVs", vec![("None (untrained)", "ev:none"), ("Some", "ev:some"), ("Fully trained (510)", "ev:max")]),
        g("Level", vec![("1–25", "lv:1"), ("26–50", "lv:26"), ("51–75", "lv:51"), ("76–100", "lv:76")]),
        Group { name: "Nature", items: { let mut n = crate::official::NATURES; n.sort(); n }.iter().map(|n| (n.to_string(), format!("nature:{}", n.to_lowercase()))).collect() },
        g("Other", vec![("Shiny only", "shiny"), ("Hide eggs", "no-eggs")]),
        // Not a filter: how the Pokémon are laid out.
        g("View", vec![("Tiles, like the Dex", "tiles")]),
    ]
}

/// A line of the filter panel.
#[derive(Clone, Copy, PartialEq)]
enum FLine {
    Head(usize),
    Tick(usize, usize),
    Clear,
}

/// Sections of the game list, in order.
const ORIGINS: [&str; 5] = ["Lantern Bank", "Official games", "ROM hacks", "Fan & custom games", "Nothing to read yet"];

pub struct BankView {
    lib: Library,
    /// Action menu for the selected Pokémon.
    menu: Option<Menu>,
    /// The game list in display order (sections by origin).
    order: Vec<Slot>,
    /// Waiting for A to confirm this menu entry.
    confirm: Option<usize>,
    /// Message for the app to show.
    pub toast: Option<String>,
    /// Asking (once) whether to download PokéSprite's and PKHeX's icons.
    ask_icons: bool,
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
    /// Closed sections of the game list (indexes into ORIGINS), remembered in settings.
    closed: Vec<usize>,
    /// The cursor is on this section's heading (the Pokémon shown stay the last game's).
    head: Option<usize>,
    /// Active filter words (see `groups`), remembered in settings.
    filter: Vec<String>,
    /// The filter panel is open, with this line selected.
    filter_sel: Option<usize>,
    /// Open dropdowns of the filter panel (group names), remembered in settings.
    filter_open: Vec<String>,
    filter_scroll: f32,
    /// Columns the filter panel's ticks are laid out in (set when it's drawn).
    filter_cols: usize,
    /// Search text (species or nickname); typing = the search box has the keyboard.
    query: String,
    /// Renaming this Pokémon (report, mon): the typing box holds its new name.
    renaming: Option<(usize, usize, String)>,
    pub typing: bool,
    /// Sprites loaded for the detail panel (None = the file couldn't be read).
    sprite_tex: std::collections::HashMap<(std::path::PathBuf, u32), Option<(crate::gfx::Tex, f32, f32)>>,
    /// Item icons, by (file, size).
    item_tex: std::collections::HashMap<(std::path::PathBuf, u32), Option<crate::gfx::Tex>>,
    /// The Dex screen, while it's open.
    pub dex: Option<Box<crate::dex_ui::DexView>>,
    /// Saves being read again in the background while the Dex is open, and when
    /// that last finished.
    dex_scan: Option<std::sync::mpsc::Receiver<Vec<GameReport>>>,
    dex_scan_at: std::time::Instant,
    /// The Pokémon list's scroll bar (x, y, w, h, lines, lines visible) as last drawn,
    /// and whether the mouse is dragging it.
    list_bar: Option<(f32, f32, f32, f32, usize, usize)>,
    pub dragging: bool,
    /// Tiles per row in the tiles view (set when drawn).
    tile_cols: usize,
    /// The cursor is on the selected Pokémon's moves (Right from the list), on this one.
    move_sel: Option<usize>,
    /// The move info card is open for this move of the selected Pokémon.
    card: Option<usize>,
}

/// Hit-list id for a move in the detail panel (opens its info card).
pub const MOVE: u8 = 23;

/// Highest National Dex number (real Pokémon only).
pub use crate::official::DEX_MAX;

impl BankView {
    pub fn new(reports: Vec<GameReport>, lib: Library) -> Self {
        let _s = crate::diag::step("opening the Bank");
        let mut v = BankView { lib, menu: None, order: Vec::new(), confirm: None, toast: None, ask_icons: false, reports, game: 0, right: false, row: 0, scroll: 0.0, game_scroll: 0.0, menu_scroll: 0.0, list_x: 500.0, closed: Vec::new(), head: None, filter: crate::settings::get().bank_filter, filter_sel: None, filter_open: crate::settings::get().bank_filter_open, filter_scroll: 0.0, filter_cols: 4, query: String::new(), renaming: None, typing: false, sprite_tex: Default::default(), item_tex: Default::default(), dex: None, dex_scan: None, dex_scan_at: std::time::Instant::now(), list_bar: None, dragging: false, tile_cols: 1, move_sel: None, card: None };
        crate::sprites::warm(&v.lib, &v.reports);
        let s = crate::settings::get();
        // Asked once with none here; with some (a PokéSprite zip, an older list) but not
        // all, asked once per icon list to fetch the rest.
        v.ask_icons = crate::spritefetch::progress().is_none()
            && !crate::spritefetch::installed()
            && if crate::spritefetch::some_installed() { s.icons_rest_asked != crate::spritefetch::manifest_id() } else { !s.icons_asked };
        let saved = s.bank_closed;
        v.closed = (0..ORIGINS.len()).filter(|&o| saved.iter().any(|s| s == ORIGINS[o])).collect();
        v.sort_games();
        v
    }

    /// Does this Pokémon pass the filter? Within a dropdown any tick matches; every
    /// dropdown with ticks has to match.
    fn passes(&self, ri: usize, mi: usize) -> bool {
        let mon = &self.reports[ri].mons[mi];
        if !self.query.is_empty() {
            let q = crate::bank::dex::ident(&self.query);
            let hit = |s: &str| crate::bank::dex::ident(s).contains(&q);
            if !q.is_empty() && !hit(&mon.species) && !mon.nickname.as_deref().is_some_and(hit) {
                return false;
            }
        }
        let has = |w: &str| self.filter.iter().any(|x| x == w);
        if has("shiny") && !mon.shiny || has("no-eggs") && mon.egg {
            return false;
        }
        // Words of one dropdown (by prefix) that are ticked; empty = that dropdown is off.
        let ticked = |pre: &str| -> Vec<&str> { self.filter.iter().filter_map(|w| w.strip_prefix(pre)).collect() };
        let sources = ["bank", "official", "hack", "fan"];
        if sources.iter().any(|s| has(s)) {
            match self.origin(ri) {
                o @ 0..=3 if has(sources[o]) => {}
                _ => return false,
            }
        }
        let types = ticked("type:");
        if !types.is_empty() {
            let Some((a, b)) = mon.national.and_then(|n| crate::bank::convert::types_form(n, mon.form)) else { return false };
            let named = |t: u8| TYPES.get(t as usize).map(|n| n.to_lowercase());
            if !types.iter().any(|t| named(a).as_deref() == Some(*t) || named(b).as_deref() == Some(*t)) {
                return false;
            }
        }
        let ivs = ticked("iv:");
        if !ivs.is_empty() {
            let Some(iv) = mon.ivs else { return false };
            let perfect = iv.iter().filter(|&&v| v == 31).count().to_string();
            if !ivs.contains(&perfect.as_str()) {
                return false;
            }
        }
        let evs = ticked("ev:");
        if !evs.is_empty() {
            let Some(ev) = mon.evs else { return false };
            let total: u32 = ev.iter().map(|&v| v as u32).sum();
            let kind = match total {
                0 => "none",
                t if t >= 510 => "max",
                _ => "some",
            };
            if !evs.contains(&kind) {
                return false;
            }
        }
        let lv = ticked("lv:");
        if !lv.is_empty() {
            let band = match mon.level {
                0..=25 => "1",
                26..=50 => "26",
                51..=75 => "51",
                _ => "76",
            };
            if !lv.contains(&band) {
                return false;
            }
        }
        let natures = ticked("nature:");
        if !natures.is_empty() && !mon.nature.as_deref().is_some_and(|n| natures.contains(&n.to_lowercase().as_str())) {
            return false;
        }
        true
    }

    fn filtering(&self) -> bool {
        self.filters_on() > 0 || !self.query.is_empty()
    }

    /// Filter words ticked (the View choice isn't one).
    fn filters_on(&self) -> usize {
        self.filter.iter().filter(|w| *w != "tiles").count()
    }

    /// The Pokémon shown as tiles instead of a list.
    fn tiles(&self) -> bool {
        self.filter.iter().any(|w| w == "tiles")
    }

    /// Opens the search box (F or /, LB on a controller, or a click on the search line).
    pub fn start_search(&mut self) {
        if self.menu.is_none() && self.confirm.is_none() && self.filter_sel.is_none() {
            self.typing = true;
        }
    }

    /// Typing in the search box: letters add, Backspace removes, Enter keeps the search,
    /// Escape clears it. Returns true when the event was used.
    pub fn text_event(&mut self, ev: &sdl2::event::Event) -> bool {
        use sdl2::event::Event;
        use sdl2::keyboard::Keycode;
        if let Some((ri, mi, name)) = &mut self.renaming {
            match ev {
                Event::TextInput { text, .. } => name.push_str(text),
                Event::KeyDown { keycode: Some(Keycode::Backspace), .. } => {
                    name.pop();
                }
                Event::KeyDown { keycode: Some(Keycode::Return | Keycode::KpEnter), .. } => {
                    let (ri, mi, name) = (*ri, *mi, name.clone());
                    self.renaming = None;
                    self.typing = false;
                    self.toast = Some(match ops::rename(&self.reports, ri, mi, &name) {
                        Ok(m) => m,
                        Err(e) => format!("Not renamed: {e}"),
                    });
                    let touched = vec![self.reports[ri].title.clone()];
                    self.reports = crate::bank::rescan_games(&self.lib, &touched);
                    self.sort_games();
                }
                Event::KeyDown { keycode: Some(Keycode::Escape), .. } => {
                    self.renaming = None;
                    self.typing = false;
                }
                Event::KeyDown { .. } => {}
                _ => return false,
            }
            return true;
        }
        match ev {
            Event::TextInput { text, .. } => self.query.push_str(text),
            Event::KeyDown { keycode: Some(Keycode::Backspace), .. } => {
                self.query.pop();
            }
            Event::KeyDown { keycode: Some(Keycode::Return | Keycode::KpEnter), .. } => self.typing = false,
            Event::KeyDown { keycode: Some(Keycode::Escape), .. } => {
                self.typing = false;
                self.query.clear();
            }
            Event::KeyDown { .. } => {}
            _ => return false,
        }
        self.row = 0;
        self.scroll = 0.0;
        if self.rows().is_empty() {
            self.right = false;
        }
        true
    }

    /// How many of a game's Pokémon pass the filter.
    fn count(&self, ri: usize) -> usize {
        (0..self.reports[ri].mons.len()).filter(|&m| self.passes(ri, m)).count()
    }

    /// Ticked labels of one dropdown: "Fire, Water".
    fn ticked_labels(&self, g: &Group) -> Vec<String> {
        g.items.iter().filter(|(_, w)| self.filter.contains(w)).map(|(l, _)| l.clone()).collect()
    }

    /// "Pokémon type: Fire, Water · Shiny only"
    fn filter_text(&self) -> String {
        groups()
            .iter()
            .filter_map(|g| {
                let t = self.ticked_labels(g);
                match (t.is_empty(), g.name) {
                    (true, _) | (_, "View") => None,
                    (false, "Other" | "Game type") => Some(t.join(", ")),
                    (false, n) => Some(format!("{n}: {}", t.join(", "))),
                }
            })
            .collect::<Vec<_>>()
            .join(" · ")
    }

    /// The panel's lines: each dropdown's heading, its ticks while open, then Clear.
    fn filter_lines(&self) -> Vec<FLine> {
        let mut v = Vec::new();
        for (gi, g) in groups().iter().enumerate() {
            v.push(FLine::Head(gi));
            if self.filter_open.iter().any(|n| n == g.name) {
                v.extend((0..g.items.len()).map(|i| FLine::Tick(gi, i)));
            }
        }
        v.push(FLine::Clear);
        v
    }

    /// Where each panel line sits: (row, column). Headings and Clear take a row of
    /// their own; a dropdown's ticks fill `filter_cols` columns.
    fn filter_layout(&self, lines: &[FLine]) -> Vec<(usize, usize)> {
        let cols = self.filter_cols.max(1);
        let mut row = 0;
        let mut out = Vec::with_capacity(lines.len());
        for (i, l) in lines.iter().enumerate() {
            match *l {
                FLine::Tick(_, ti) => {
                    out.push((row + ti / cols, ti % cols));
                    // After a group's last tick, the next line starts a new row.
                    if !matches!(lines.get(i + 1), Some(FLine::Tick(..))) {
                        row += ti / cols + 1;
                    }
                }
                _ => {
                    out.push((row, 0));
                    row += 1;
                }
            }
        }
        out
    }

    pub fn filter_open(&self) -> bool {
        self.filter_sel.is_some()
    }

    /// Switches between the list and tiles (View on a controller, V on a keyboard).
    pub fn toggle_tiles(&mut self) {
        if self.menu.is_some() || self.confirm.is_some() || self.filter_sel.is_some() {
            return;
        }
        let tiles = self.tiles();
        self.filter.retain(|w| w != "tiles");
        if !tiles {
            self.filter.push("tiles".into());
        }
        self.scroll = 0.0;
        self.save_filter();
    }

    /// Opens or closes the filter panel (Menu / Start on a controller, S or F1 on a keyboard).
    pub fn toggle_filter(&mut self) {
        if self.menu.is_some() || self.confirm.is_some() {
            return;
        }
        self.filter_sel = if self.filter_sel.is_some() { None } else { Some(0) };
    }

    /// Screenshot test hook: search for this text.
    pub fn test_search(&mut self, q: &str) {
        self.query = q.to_string();
    }

    /// Screenshot test hook: set the filter and open dropdowns without saving them.
    pub fn test_filter(&mut self, words: &str, open: Option<&str>) {
        self.filter = words.split(',').filter(|w| !w.is_empty()).map(String::from).collect();
        if let Some(o) = open {
            self.filter_open = o.split(',').filter(|w| !w.is_empty()).map(String::from).collect();
            self.filter_sel = Some(0);
        }
    }

    fn save_filter(&self) {
        let mut s = crate::settings::get();
        s.bank_filter = self.filter.clone();
        s.bank_filter_open = self.filter_open.clone();
        crate::settings::save(&s);
    }

    /// Opens or closes a dropdown; closing it moves the cursor to its heading.
    fn flip_group(&mut self, gi: usize, open: bool) {
        let name = groups()[gi].name.to_string();
        let is_open = self.filter_open.contains(&name);
        if open == is_open {
            return;
        }
        if open {
            self.filter_open.push(name);
        } else {
            self.filter_open.retain(|n| *n != name);
            self.filter_sel = self.filter_lines().iter().position(|l| *l == FLine::Head(gi));
        }
        self.save_filter();
    }

    /// A on a panel line: open/close a dropdown, tick/untick, or clear.
    fn flip_filter(&mut self, i: usize) {
        let Some(&line) = self.filter_lines().get(i) else { return };
        match line {
            FLine::Head(gi) => {
                let open = self.filter_open.iter().any(|n| n == groups()[gi].name);
                self.flip_group(gi, !open);
                return;
            }
            FLine::Clear => self.filter.clear(),
            FLine::Tick(gi, ti) => {
                let w = groups()[gi].items[ti].1.clone();
                if let Some(k) = self.filter.iter().position(|x| *x == w) {
                    self.filter.remove(k);
                } else {
                    self.filter.push(w);
                }
            }
        }
        self.row = 0;
        self.scroll = 0.0;
        if self.rows().is_empty() {
            self.right = false;
        }
        self.save_filter();
    }

    /// A click on a line of the filter panel.
    pub fn click_filter(&mut self, i: usize) {
        if self.filter_sel.is_some() && i < self.filter_lines().len() {
            self.filter_sel = Some(i);
            self.flip_filter(i);
        }
    }

    /// Opens on one game's Pokémon (from the library's game menu).
    pub fn show_game(&mut self, title: &str) {
        if let Some(i) = self.reports.iter().position(|r| r.title == title) {
            self.game = i + 1;
            self.head = None;
            // Its section opens so the game can be seen.
            let o = self.origin(i);
            if self.closed.contains(&o) {
                self.toggle(o);
            }
        }
    }

    /// The game list as shown: games in closed sections left out.
    fn shown(&self) -> Vec<Slot> {
        self.order
            .iter()
            .copied()
            .filter(|s| match s {
                Slot::Game(ri) => !self.closed.contains(&self.origin(*ri)),
                _ => true,
            })
            .collect()
    }

    /// Where the cursor is in the game list.
    fn cursor(&self) -> Slot {
        match self.head {
            Some(o) => Slot::Head(o),
            None => Self::slot_of(self.game),
        }
    }

    /// Opens or closes a section and remembers it. Closing the section the selected
    /// game is in puts the cursor on its heading.
    fn toggle(&mut self, o: usize) {
        if let Some(i) = self.closed.iter().position(|&c| c == o) {
            self.closed.remove(i);
        } else {
            self.closed.push(o);
            if self.head.is_none() && self.game > 0 && self.origin(self.game - 1) == o {
                self.head = Some(o);
                self.right = false;
            }
        }
        let mut s = crate::settings::get();
        s.bank_closed = self.closed.iter().map(|&o| ORIGINS[o].to_string()).collect();
        crate::settings::save(&s);
    }

    /// Screenshot test hook: close these sections without saving the choice.
    pub fn test_close(&mut self, list: &str) {
        self.closed = list.split(',').filter_map(|v| v.parse().ok()).collect();
    }

    /// A click on a section heading: select it and open or close it.
    pub fn click_head(&mut self, o: usize) {
        if self.menu.is_some() || self.confirm.is_some() || self.filter_sel.is_some() {
            return;
        }
        self.head = Some(o);
        self.right = false;
        self.toggle(o);
    }

    /// Where a game comes from: index into ORIGINS.
    fn origin(&self, ri: usize) -> usize {
        let r = &self.reports[ri];
        if r.is_bank {
            return 0;
        }
        if r.kind == Kind::Unsupported || (r.mons.is_empty() && !r.writable) {
            return 4;
        }
        // The library's shelf decides (Heartfelt Gold is a ROM hack even though the Bank
        // reads it like a fan game); games not in the library fall back to the reader.
        match self.lib.games.iter().find(|g| g.title == r.title).map(crate::game_kind) {
            Some("hack") => 2,
            Some("fan") => 3,
            Some(_) => 1,
            None if r.kind == Kind::FanGame => 3,
            None => 1,
        }
    }

    /// Rough generation, for ordering inside a section.
    fn gen(&self, ri: usize) -> u8 {
        let r = &self.reports[ri];
        if let Some(f) = r.format {
            if let Some(n) = f.strip_prefix("pk").and_then(|n| n.parse().ok()) {
                return n;
            }
        }
        if r.gen3.is_some() {
            return 3;
        }
        match r.dex_max {
            Some(n) if n <= 386 => 3,
            Some(n) if n <= 493 => 4,
            Some(n) if n <= 649 => 5,
            Some(n) if n <= 721 => 6,
            Some(_) => 7,
            None => 99,
        }
    }

    fn sort_key(&self, ri: usize) -> (usize, u8, String) {
        (self.origin(ri), self.gen(ri), self.reports[ri].title.trim_start_matches("Pokémon ").to_lowercase())
    }

    /// "Official · Gen 4"
    fn tag(&self, ri: usize) -> String {
        let o = match self.origin(ri) {
            1 => "Official",
            2 => "ROM hack",
            3 => "Fan game",
            _ => "",
        };
        match self.gen(ri) {
            99 => o.to_string(),
            g => format!("{o} · Gen {g}"),
        }
    }

    /// Builds the sectioned game list: by origin, then generation, then title.
    fn sort_games(&mut self) {
        let mut idx: Vec<usize> = (0..self.reports.len()).collect();
        idx.sort_by_key(|&ri| self.sort_key(ri));
        let mut order = vec![Slot::All];
        let mut last = usize::MAX;
        for ri in idx {
            let o = self.origin(ri);
            if o != last {
                order.push(Slot::Head(o));
                last = o;
            }
            order.push(Slot::Game(ri));
        }
        self.order = order;
    }

    /// The game list slot of a `game` value (0 = All, else report + 1).
    fn slot_of(game: usize) -> Slot {
        if game == 0 { Slot::All } else { Slot::Game(game - 1) }
    }

    fn game_of(s: Slot) -> Option<usize> {
        match s {
            Slot::All => Some(0),
            Slot::Game(ri) => Some(ri + 1),
            Slot::Head(_) => None,
        }
    }

    /// Splits the plans into a short menu: the "into a game" ones become one entry each
    /// for copy and move, which then list the games.
    fn build_menu(&self, ri: usize, mi: usize) -> Menu {
        let plans = ops::plans(&self.reports, ri, mi);
        let mon = &self.reports[ri].mons[mi];
        let name = mon.nickname.clone().unwrap_or_else(|| mon.species.clone());
        let mut top = Vec::new();
        let (mut copies, mut moves): (Vec<(usize, Entry)>, Vec<(usize, Entry)>) = (Vec::new(), Vec::new());
        for p in plans {
            match p.op {
                Op::CopyInto(ti) | Op::MoveInto(ti) if ti != ri => {
                    let is_copy = matches!(p.op, Op::CopyInto(_));
                    let mut p = p;
                    p.label = self.reports[ti].title.replace("Pokémon ", "");
                    let e = Entry { plan: p, sub: None, tag: self.tag(ti) };
                    if is_copy { copies.push((ti, e)) } else { moves.push((ti, e)) }
                }
                _ => top.push(Entry { plan: p, sub: None, tag: String::new() }),
            }
        }
        let group = |label: String, mut list: Vec<(usize, Entry)>, what: &str| -> Option<Entry> {
            if list.is_empty() {
                return None;
            }
            list.sort_by_key(|(ti, e)| (e.plan.blocked.is_some(), self.sort_key(*ti)));
            let open = list.iter().filter(|(_, e)| e.plan.blocked.is_none()).count();
            let entries: Vec<Entry> = list.into_iter().map(|(_, e)| e).collect();
            Some(Entry {
                plan: Plan {
                    label,
                    op: Op::CopyToBank,
                    blocked: (open == 0).then(|| format!("no game can take {name} right now (each game shows why when you open the list)")),
                    confirm: String::new(),
                },
                tag: format!("{open} game{} ▸", if open == 1 { "" } else { "s" }),
                sub: Some(entries),
            })
            .map(|mut e| {
                // Blocked groups still open, so the reasons can be read.
                if e.plan.blocked.is_some() {
                    e.tag = format!("{what} ▸");
                }
                e
            })
        };
        // Bank actions first, then into-a-game, then the rest (clone, release).
        let (bank, rest): (Vec<Entry>, Vec<Entry>) = top.into_iter().partition(|e| matches!(e.plan.op, Op::CopyToBank | Op::MoveToBank));
        let mut items = bank;
        items.extend(group("Copy to a game…".into(), copies, "none fit"));
        items.extend(group("Move to a game…".into(), moves, "none fit"));
        items.extend(rest);
        items.push(Entry {
            plan: Plan { label: "Rename…".into(), op: Op::Rename, blocked: ops::rename_blocked(&self.reports, ri, mi), confirm: String::new() },
            sub: None,
            tag: String::new(),
        });
        if crate::bank::evolve::evolves_by_trade(mon.national) {
            let target = ops::evolve_target(&self.reports, ri, mi);
            let d = crate::bank::dex::dex();
            let (label, confirm) = match &target {
                Ok((into, used)) => (
                    format!("Evolve by trade → {}", d.name(*into)),
                    format!(
                        "Evolve {name} into {}, as a trade would?{}",
                        d.name(*into),
                        used.map(|it| format!(" Its {} is used up.", it.name)).unwrap_or_default()
                    ),
                ),
                Err(_) => ("Evolve by trade".into(), String::new()),
            };
            items.push(Entry { plan: Plan { label, op: Op::TradeEvolve, blocked: target.err(), confirm }, sub: None, tag: String::new() });
        }
        let sel = items.iter().position(|e| e.plan.blocked.is_none()).unwrap_or(0);
        Menu { items, sel, parent: None, heading: None }
    }

    /// Re-reads the saves that changed since the last scan (every save with `force`),
    /// backing each one up first. Returns what was re-read.
    pub fn rescan(&mut self, force: bool) -> crate::bank::ScanInfo {
        self.menu = None;
        self.confirm = None;
        let (reports, info) = crate::bank::scan_with(&self.lib, force);
        self.reports = reports;
        self.sort_games();
        crate::sprites::warm(&self.lib, &self.reports);
        let n = self.rows().len();
        if self.row >= n {
            self.row = n.saturating_sub(1);
        }
        info
    }

    /// Mouse wheel at logical x: scrolls the menu, the game list or the Pokémon list,
    /// whichever is under the pointer.
    pub fn wheel(&mut self, x: f32, down: bool) {
        if self.card.is_some() {
            return;
        }
        if self.filter_sel.is_some() {
            self.nav(!down, down, false, false, false);
            return;
        }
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

    pub fn click_game(&mut self, i: usize) {
        if self.menu.is_some() || self.confirm.is_some() || self.filter_sel.is_some() {
            return;
        }
        self.move_sel = None;
        self.card = None;
        if i != self.game {
            self.game = i;
            self.row = 0;
            self.scroll = 0.0;
        }
        self.head = None;
        self.right = false;
    }

    /// Selects a Pokémon row; true when it was already selected (so the click acts as A).
    pub fn click_row(&mut self, i: usize) -> bool {
        if self.menu.is_some() || self.confirm.is_some() || self.filter_sel.is_some() {
            return false;
        }
        let again = self.right && self.row == i && self.move_sel.is_none();
        self.right = true;
        self.row = i;
        self.move_sel = None;
        self.card = None;
        again
    }

    /// A click on one of the selected Pokémon's moves: its info card.
    pub fn click_move(&mut self, i: usize) {
        if self.menu.is_some() || self.confirm.is_some() || self.filter_sel.is_some() {
            return;
        }
        self.move_sel = Some(i);
        self.card = Some(i);
    }

    /// The selected Pokémon's moves (none when the cursor isn't on the Pokémon list).
    fn sel_moves(&self) -> usize {
        let rows = self.rows();
        rows.get(self.row).filter(|_| self.right).map(|&(ri, mi)| self.reports[ri].mons[mi].moves.len()).unwrap_or(0)
    }

    /// Highlights a menu entry; true means "act on it now".
    pub fn click_menu(&mut self, i: usize) -> bool {
        if self.confirm.is_some() {
            return true; // click anywhere in the menu confirms
        }
        if let Some(m) = &mut self.menu {
            m.sel = i;
            return true;
        }
        false
    }

    /// Handles A. Returns true when it was used.
    /// Answers the icon question: download now (A) or not (B). Asked once either way;
    /// Settings → Bank pictures downloads them later.
    fn answer_icons(&mut self, yes: bool) {
        self.ask_icons = false;
        let mut s = crate::settings::get();
        s.icons_asked = true;
        s.icons_rest_asked = crate::spritefetch::manifest_id();
        crate::settings::save(&s);
        self.toast = Some(if yes {
            crate::spritefetch::start();
            "Downloading Pokémon icons… they appear as they arrive".into()
        } else {
            "Settings → Bank pictures downloads them any time".into()
        });
    }

    pub fn accept(&mut self) -> bool {
        // The move info card: A closes it; on a move, A opens it.
        if self.card.is_some() {
            self.card = None;
            return true;
        }
        if let Some(i) = self.move_sel {
            self.card = Some(i);
            return true;
        }
        if self.ask_icons {
            self.answer_icons(true);
            return true;
        }
        if let Some(i) = self.filter_sel {
            self.flip_filter(i);
            return true;
        }
        if let Some(i) = self.confirm.take() {
            let rows = self.rows();
            if let (Some(&(ri, mi)), Some(m)) = (rows.get(self.row), &self.menu) {
                let op = m.items[i].plan.op.clone();
                let msg = match ops::run(&self.reports, ri, mi, &op) {
                    Ok(m) => m,
                    Err(e) => format!("Not done: {e}"),
                };
                self.toast = Some(msg);
                self.menu = None;
                // The games written to: the one it came from, and the one it went into.
                let mut touched = vec![self.reports[ri].title.clone()];
                if let Op::CopyInto(t) | Op::MoveInto(t) = op {
                    touched.extend(self.reports.get(t).map(|r| r.title.clone()));
                }
                self.reports = crate::bank::rescan_games(&self.lib, &touched);
                self.sort_games();
                crate::sprites::warm(&self.lib, &self.reports);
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
        if let Some(m) = &mut self.menu {
            let Some(e) = m.items.get(m.sel).cloned() else { return true };
            if let Some(sub) = e.sub {
                // Action chosen: now which game.
                let parent = std::mem::replace(&mut m.items, sub);
                m.parent = Some((parent, m.sel));
                m.heading = Some(format!("{} — Pick a Game", e.plan.label.trim_end_matches('…')));
                m.sel = m.items.iter().position(|x| x.plan.blocked.is_none()).unwrap_or(0);
                self.menu_scroll = 0.0;
                return true;
            }
            match (&e.plan.blocked, &e.plan.op) {
                (Some(why), _) => self.toast = Some(format!("Can't: {why}")),
                // Rename: close the menu and type the new name.
                (None, Op::Rename) => {
                    let rows = self.rows();
                    if let Some(&(ri, mi)) = rows.get(self.row) {
                        let m = &self.reports[ri].mons[mi];
                        self.renaming = Some((ri, mi, m.nickname.clone().unwrap_or_default()));
                        self.menu = None;
                        self.typing = true;
                    }
                }
                (None, _) => self.confirm = Some(m.sel),
            }
            return true;
        }
        if let (false, Some(o)) = (self.right, self.head) {
            self.toggle(o);
            return true;
        }
        if self.right {
            let rows = self.rows();
            if let Some(&(ri, mi)) = rows.get(self.row) {
                self.menu = Some(self.build_menu(ri, mi));
                self.menu_scroll = 0.0;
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
            v.retain(|&(r, m)| self.passes(r, m));
            v
        } else {
            (0..self.reports[self.game - 1].mons.len()).filter(|&m| self.passes(self.game - 1, m)).map(|m| (self.game - 1, m)).collect()
        }
    }

    pub fn nav(&mut self, up: bool, down: bool, left: bool, right: bool, back: bool) -> Action {
        if self.ask_icons {
            if back {
                self.answer_icons(false);
            }
            return Action::None;
        }
        if let Some(i) = self.filter_sel {
            let lines = self.filter_lines();
            match lines.get(i).copied() {
                _ if back => self.filter_sel = None,
                // Left closes the dropdown the cursor is in, Right opens one.
                // In a dropdown's grid: Left / Right move along the row (Left from the
                // first column closes the dropdown); Up / Down move a whole row.
                Some(FLine::Tick(g, ti)) if left || right || up || down => {
                    let cols = self.filter_cols.max(1);
                    let n = groups()[g].items.len();
                    let head = i - ti;
                    if left {
                        if ti % cols == 0 {
                            self.flip_group(g, false);
                        } else {
                            self.filter_sel = Some(i - 1);
                        }
                    } else if right {
                        if ti % cols + 1 < cols && ti + 1 < n {
                            self.filter_sel = Some(i + 1);
                        }
                    } else if up {
                        self.filter_sel = Some(if ti >= cols { i - cols } else { head });
                    } else if ti + cols < n {
                        self.filter_sel = Some(i + cols);
                    } else if ti / cols < (n - 1) / cols {
                        self.filter_sel = Some(head + n); // last, shorter row
                    } else {
                        self.filter_sel = Some((head + n + 1).min(lines.len() - 1));
                    }
                }
                Some(FLine::Head(g)) if left => self.flip_group(g, false),
                Some(FLine::Head(g)) if right => self.flip_group(g, true),
                _ if up && i > 0 => {
                    // Onto the first column of the row above.
                    let lay = self.filter_layout(&lines);
                    let r = lay[i].0 - 1;
                    self.filter_sel = lay.iter().position(|&(rr, _)| rr == r);
                }
                _ if down && i + 1 < lines.len() => self.filter_sel = Some(i + 1),
                _ => {}
            }
            return Action::None;
        }
        if self.confirm.is_some() {
            if back {
                self.confirm = None;
            }
            return Action::None;
        }
        // The move info card: Up / Down show the other moves, B closes it. On the moves:
        // Up / Down pick one, Left or B go back to the list.
        let n_moves = self.sel_moves();
        if let Some(c) = self.card {
            if back {
                self.card = None;
            } else if up || down {
                let c = if up { c.saturating_sub(1) } else { (c + 1).min(n_moves.saturating_sub(1)) };
                self.card = Some(c);
                self.move_sel = Some(c);
            }
            return Action::None;
        }
        if let Some(m) = self.move_sel {
            if back || left {
                self.move_sel = None;
            } else if up && m > 0 {
                self.move_sel = Some(m - 1);
            } else if down && m + 1 < n_moves {
                self.move_sel = Some(m + 1);
            }
            return Action::None;
        }
        if let Some(m) = &mut self.menu {
            if back || left {
                match m.parent.take() {
                    Some((items, sel)) => {
                        m.items = items;
                        m.sel = sel;
                        m.heading = None;
                        self.menu_scroll = 0.0;
                    }
                    None => self.menu = None,
                }
            } else if up && m.sel > 0 {
                m.sel -= 1;
            } else if down && m.sel + 1 < m.items.len() {
                m.sel += 1;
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
        if let (false, Some(o)) = (self.right, self.head) {
            // On a heading: Left closes the section, Right opens it.
            if left && !self.closed.contains(&o) || right && self.closed.contains(&o) {
                self.toggle(o);
                return Action::None;
            }
            if right {
                return Action::None;
            }
        }
        if self.tiles() && self.right {
            // Tiles: left / right along a row (left off its start goes back to the games),
            // up / down a row at a time.
            let cols = self.tile_cols.max(1);
            // Right off the end of a row: onto the Pokémon's moves.
            if right && (self.row % cols + 1 == cols || self.row + 1 >= n_rows) && n_moves > 0 {
                self.move_sel = Some(0);
                return Action::None;
            }
            if left && self.row % cols == 0 {
                self.right = false;
            } else if left {
                self.row -= 1;
            } else if right && self.row + 1 < n_rows {
                self.row += 1;
            } else if up && self.row >= cols {
                self.row -= cols;
            } else if down && self.row + cols < n_rows {
                self.row += cols;
            } else if down && self.row / cols + 1 < n_rows.div_ceil(cols) {
                self.row = n_rows - 1;
            }
            return Action::None;
        }
        if left {
            self.right = false;
        }
        // Right on the Pokémon list: onto its moves.
        if right && self.right && n_moves > 0 {
            self.move_sel = Some(0);
            return Action::None;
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
            let old = self.game;
            let shown = self.shown();
            let pos = shown.iter().position(|s| *s == self.cursor()).unwrap_or(0);
            let to = if up && pos > 0 {
                Some(pos - 1)
            } else if down && pos + 1 < shown.len() {
                Some(pos + 1)
            } else {
                None
            };
            if let Some(t) = to {
                match shown[t] {
                    Slot::Head(o) => self.head = Some(o),
                    s => {
                        self.head = None;
                        self.game = Self::game_of(s).unwrap_or(0);
                    }
                }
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
        crate::deco::ambient(gfx);
        if self.dex.is_some() {
            self.dex_refresh();
        }
        if let Some(d) = &mut self.dex {
            d.draw(gfx, dt, xbox);
            return;
        }
        let m = 100.0;
        gfx.text("BANK", 20.0, true, m, 50.0, rgba(255, 255, 255, 170), Align::Left);
        let all: usize = self.reports.iter().map(|r| r.mons.len()).sum();
        let total: usize = (0..self.reports.len()).map(|ri| self.count(ri)).sum();
        let readable = self.reports.iter().filter(|r| !r.mons.is_empty()).count();
        let heading = if self.filtering() {
            format!("{total} of {all} Pokémon match")
        } else {
            format!("{total} Pokémon across {readable} game{}", if readable == 1 { "" } else { "s" })
        };
        gfx.text(
            &heading,
            40.0,
            true,
            m,
            84.0,
            WHITE,
            Align::Left,
        );
        // Top right: rescans and the Dex.
        use sdl2::keyboard::Keycode;
        crate::button_row_right(
            gfx,
            &[("X", "Rescan", None), ("Y", "Force rescan", None), ("RB", "Dex", Some(Hit::Key(Keycode::D)))],
            lw - m,
            58.0,
            20.0,
            xbox,
        );
        if let Some((ri, mi, name)) = &self.renaming {
            let m = &self.reports[*ri].mons[*mi];
            let t = format!("New name for {}: {name}▏", m.nickname.clone().unwrap_or_else(|| m.species.clone()));
            let tw = gfx.text(&t, 20.0, true, 100.0, 140.0, WHITE, Align::Left);
            gfx.field = Some((90.0, 134.0, tw + 20.0, 34.0));
        } else {
            // The search bar (LB / F types in it, a click too).
            let (sx, sy, sw, sh) = (m - 14.0, 140.0, 420.0, 40.0);
            crate::rounded_rect(gfx, sx, sy, sw, sh, 20.0, if self.typing { lighten(th.panel, 30) } else { th.panel });
            let (t, c) = if self.typing || !self.query.is_empty() {
                (format!("{}{}", self.query, if self.typing { "▏" } else { "" }), WHITE)
            } else {
                ("Search Pokémon or nicknames".to_string(), rgba(255, 255, 255, 120))
            };
            gfx.canvas.set_clip_rect(Some(gfx.r(sx + 14.0, sy, sw - 80.0, sh)));
            gfx.text(&t, 19.0, false, sx + 18.0, sy + 9.0, c, Align::Left);
            gfx.canvas.set_clip_rect(None);
            let (lbl, w) = if self.typing { ("Enter", crate::button_chip_width(gfx, "Enter", "", 15.0, xbox)) } else { ("LB", crate::button_chip_width(gfx, "LB", "", 15.0, xbox)) };
            crate::button_chip(gfx, lbl, "", sx + sw - w - 10.0, sy + 8.0, 15.0, xbox, Some(Hit::Key(Keycode::F)));
            gfx.hit(sx, sy, sw, sh, Hit::Key(Keycode::F));
            if self.typing {
                gfx.field = Some((sx, sy, sw, sh));
            }
            // Filter, with what's ticked, then list / tiles.
            let mut x = sx + sw + 24.0;
            x += crate::button_chip(gfx, "Start", "Filter", x, sy + 6.0, 19.0, xbox, None) + 12.0;
            if self.filters_on() > 0 {
                let mut f = self.filter_text();
                if f.chars().count() > 48 {
                    f = format!("{} filters on", self.filters_on());
                }
                x += gfx.text(&f, 19.0, true, x, sy + 8.0, crate::settings::with_alpha(th.accent, 255), Align::Left) + 12.0;
            }
            x += 20.0;
            crate::button_chip(gfx, "View", if self.tiles() { "List" } else { "Tiles" }, x, sy + 6.0, 19.0, xbox, None);
        }

        // Game list (clear of the search row, room for a style's selection frame).
        let top = 212.0;
        // Column widths follow the window: games | Pokémon | details.
        let col_w = (lw * 0.21).clamp(300.0, 400.0);
        let detail_w = (lw * 0.27).clamp(360.0, 480.0);
        // (slot, name, count, has Pokémon)
        // A game whose section got closed some other way (a rescan): cursor to the heading.
        if self.head.is_none() && self.game > 0 && self.game <= self.reports.len() {
            let o = self.origin(self.game - 1);
            if self.closed.contains(&o) {
                self.head = Some(o);
            }
        }
        if self.head.is_some_and(|o| !self.order.contains(&Slot::Head(o))) {
            self.head = None;
        }
        let entries: Vec<(Slot, String, String, bool)> = self
            .shown()
            .into_iter()
            .map(|s| match s {
                Slot::All => (s, "All Pokémon".to_string(), format!("{total}"), total > 0),
                Slot::Head(o) => {
                    let open = !self.closed.contains(&o);
                    // How many Pokémon the section's saves hold (with the filter applied).
                    let n: usize = self.order.iter().filter_map(|g| match g {
                        Slot::Game(ri) if self.origin(*ri) == o => Some(self.count(*ri)),
                        _ => None,
                    }).sum();
                    (s, format!("{} {}", if open { "▾" } else { "▸" }, ORIGINS[o].to_uppercase()), if open { String::new() } else { n.to_string() }, false)
                }
                Slot::Game(ri) => {
                    let r = &self.reports[ri];
                    let n = self.count(ri);
                    let right = if !r.mons.is_empty() {
                        n.to_string()
                    } else {
                        match r.kind {
                            Kind::Unsupported => "—".into(),
                            _ => "0".into(),
                        }
                    };
                    (s, r.title.replace("Pokémon ", ""), right, n > 0)
                }
            })
            .collect();
        let cursor = self.cursor();
        let cur_pos = entries.iter().position(|e| e.0 == cursor).unwrap_or(0);
        // The game list scrolls to keep the selected game on screen.
        let g_visible = ((1080.0f32 - top - 110.0) / 50.0).floor().max(1.0) as usize;
        let g_target = (cur_pos as f32 - g_visible as f32 / 2.0 + 1.0).clamp(0.0, entries.len().saturating_sub(g_visible) as f32);
        self.game_scroll += (g_target - self.game_scroll) * (1.0 - (-dt * 14.0).exp());
        gfx.canvas.set_clip_rect(Some(gfx.r(m - 30.0, top - 10.0, col_w + 40.0, g_visible as f32 * 50.0 + 4.0)));
        for (i, (slot, name, count, has)) in entries.iter().enumerate() {
            let y = top + (i as f32 - self.game_scroll) * 50.0;
            if y < top - 50.0 || y > top + g_visible as f32 * 50.0 {
                continue;
            }
            if let Slot::Head(o) = *slot {
                let sel = self.head == Some(o);
                if sel {
                    let c = if self.right { rgba(52, 55, 64, 255) } else { rgba(255, 255, 255, 255) };
                    gfx.pill(m - 18.0, y + 4.0, col_w, 34.0, c);
                }
                let c = if sel && !self.right { rgba(12, 14, 20, 255) } else { crate::settings::with_alpha(th.accent, 255) };
                if y >= top - 1.0 && y + 44.0 <= top + g_visible as f32 * 50.0 {
                    gfx.hit(m - 18.0, y + 4.0, col_w, 34.0, Hit::Item(4, o));
                }
                gfx.text(name, 15.0, true, m, y + 12.0, c, Align::Left);
                gfx.text(count, 15.0, true, m + col_w - 44.0, y + 12.0, c, Align::Right);
                continue;
            }
            let gv = Self::game_of(*slot).unwrap_or(0);
            let sel = gv == self.game && self.head.is_none();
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
                gfx.hit(m - 18.0, y - 6.0, col_w, 44.0, Hit::Item(0, gv));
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
        let tiles = self.tiles();
        // Lines: list rows, or rows of tiles.
        let (line_h, cols) = if tiles { (TILE, ((list_w + 18.0) / TILE).floor().max(1.0) as usize) } else { (ROW_H, 1) };
        self.tile_cols = cols;
        let visible = ((1080.0 - top - 110.0) / line_h).floor() as usize;
        if self.row >= rows.len() {
            self.row = rows.len().saturating_sub(1);
        }
        let lines = rows.len().div_ceil(cols);
        let target = ((self.row / cols) as f32 - visible as f32 / 2.0 + 1.0).clamp(0.0, (lines.saturating_sub(visible)) as f32);
        self.scroll = if self.dragging { target } else { self.scroll + (target - self.scroll) * (1.0 - (-dt * 14.0).exp()) };
        self.list_bar = None;

        if rows.is_empty() {
            let any = if self.game == 0 { all > 0 } else { !self.reports[self.game - 1].mons.is_empty() };
            let msg = if self.filtering() && any {
                "No Pokémon here match the search or filter.".to_string()
            } else if self.game == 0 {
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
        } else if tiles {
            let cw = (list_w + 18.0) / cols as f32;
            gfx.canvas.set_clip_rect(Some(gfx.r(lx - 30.0, top - 10.0, list_w + 60.0, visible as f32 * TILE - 6.0)));
            for (i, &(ri, mi)) in rows.iter().enumerate() {
                let x = lx - 18.0 + (i % cols) as f32 * cw;
                let y = top - 8.0 + ((i / cols) as f32 - self.scroll) * TILE;
                if y < top - TILE - 8.0 || y > top + visible as f32 * TILE {
                    continue;
                }
                let mon = self.reports[ri].mons[mi].clone();
                let sel = self.right && i == self.row;
                let (w, h) = (cw - 8.0, TILE - 8.0);
                if y >= top - 9.0 && y + h <= top + visible as f32 * TILE {
                    gfx.hit(x, y, w, h, Hit::Item(1, i));
                }
                crate::rounded_rect(gfx, x, y, w, h, 14.0, if sel { WHITE } else if i == self.row { lighten(th.panel, 40) } else { th.panel });
                let dim = if sel { rgba(12, 14, 20, 170) } else { rgba(255, 255, 255, 150) };
                gfx.text(&format!("Lv {}", mon.level), 12.0, true, x + 7.0, y + 4.0, dim, Align::Left);
                if mon.shiny {
                    gfx.text("✦", 14.0, true, x + w - 7.0, y + 3.0, if sel { rgba(170, 110, 0, 255) } else { rgba(250, 190, 40, 255) }, Align::Right);
                }
                let s = (w.min(h) - 22.0).max(32.0);
                self.row_sprite(gfx, x + (w - s) / 2.0, y + 12.0, s, ri, mi);
                if let Some(item) = &mon.item {
                    draw_item(gfx, &mut self.item_tex, item, x + w - 26.0, y + h - 26.0, 22.0);
                }
                if sel {
                    crate::deco::selection(gfx, x, y, w, h, 14.0);
                }
            }
            gfx.canvas.set_clip_rect(None);
            if lines > visible {
                scroll_bar(gfx, lx + list_w + 4.0, top, visible as f32 * TILE, self.scroll, lines, visible);
                self.list_bar = Some((lx + list_w + 4.0, top, 4.0, visible as f32 * TILE, lines, visible));
            }
        } else {
            gfx.canvas.set_clip_rect(Some(gfx.r(lx - 30.0, top - 10.0, list_w + 60.0, visible as f32 * ROW_H + 10.0)));
            for (i, &(ri, mi)) in rows.iter().enumerate() {
                let y = top + (i as f32 - self.scroll) * ROW_H;
                if y < top - ROW_H || y > top + visible as f32 * ROW_H {
                    continue;
                }
                let mon = &self.reports[ri].mons[mi].clone();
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
                // Its icon, at the same scale as everywhere else.
                self.row_sprite(gfx, lx + 60.0, y - 6.0, 40.0, ri, mi);
                let mut name = mon.species.clone();
                if mon.egg {
                    name = format!("Egg ({name})");
                }
                let w = gfx.text(&name, 24.0, true, lx + 110.0, y, c, Align::Left);
                let mut x = lx + 110.0 + w + 10.0;
                if mon.shiny {
                    x += gfx.text("SHINY", 15.0, true, x, y + 6.0, if sel { rgba(170, 110, 0, 255) } else { rgba(250, 190, 40, 255) }, Align::Left) + 10.0;
                }
                if let Some(n) = &mon.nickname {
                    x += gfx.text(&format!("“{n}”"), 20.0, false, x, y + 3.0, dim, Align::Left) + 12.0;
                }
                if let Some(n) = &mon.nature {
                    gfx.text(n, 18.0, false, x, y + 5.0, dim, Align::Left);
                }
                let where_ = if self.game == 0 {
                    self.reports[ri].title.replace("Pokémon ", "")
                } else {
                    mon.location.clone()
                };
                let ww = gfx.text(&where_, 20.0, false, lx + list_w - 150.0, y + 3.0, dim, Align::Right);
                // The held item's icon, just before where it is.
                if let Some(item) = &mon.item {
                    draw_item(gfx, &mut self.item_tex, item, lx + list_w - 150.0 - ww - 40.0, y - 2.0, 32.0);
                }
                gfx.text(&format!("Lv {}", mon.level), 21.0, true, lx + list_w - 40.0, y + 2.0, c, Align::Right);
                if sel {
                    crate::deco::selection(gfx, lx - 18.0, y - 7.0, list_w, 46.0, 23.0);
                }
            }
            gfx.canvas.set_clip_rect(None);
            if rows.len() > visible {
                scroll_bar(gfx, lx + list_w + 4.0, top, visible as f32 * ROW_H, self.scroll, rows.len(), visible);
                self.list_bar = Some((lx + list_w + 4.0, top, 4.0, visible as f32 * ROW_H, rows.len(), visible));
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
        if let (Some(c), Some(&(ri, mi))) = (self.card, rows.get(self.row)) {
            let r = &self.reports[ri];
            let info = r.mons[mi].moves.get(c).and_then(|mv| crate::move_card::for_game(mv, &r.title, self.gen(ri)));
            match info {
                Some(info) => {
                    crate::move_card::draw(gfx, &info, Some(&r.title.replace("Pokémon ", "")), xbox);
                    crate::hints(gfx, &[("↕", "Other moves"), ("B", "Close")], xbox);
                    return;
                }
                None => {
                    self.toast = Some("Lantern has no data for this move".into());
                    self.card = None;
                }
            }
        }
        if self.ask_icons {
            self.draw_ask_icons(gfx, lw);
            crate::hints(gfx, &[("A", "Download"), ("B", "Not now")], xbox);
            return;
        }
        if self.renaming.is_some() {
            crate::hints(gfx, &[("Enter", "Save name"), ("Esc", "Cancel")], xbox);
        } else if self.typing {
            crate::hints(gfx, &[("Enter", "Done"), ("Esc", "Clear")], xbox);
        } else if let Some(sel) = self.filter_sel {
            self.draw_filter(gfx, lw, sel, dt);
            let a = match self.filter_lines().get(sel) {
                Some(FLine::Head(g)) if self.filter_open.iter().any(|n| n == groups()[*g].name) => "Close",
                Some(FLine::Head(_)) => "Open",
                Some(FLine::Clear) => "Clear",
                _ => "Tick / untick",
            };
            crate::hints(gfx, &[("A", a), ("B", "Done")], xbox);
        } else if self.confirm.is_some() {
            crate::hints(gfx, &[("A", "Confirm"), ("B", "Cancel")], xbox);
        } else if self.menu.is_some() {
            crate::hints(gfx, &[("A", "Choose"), ("B", "Close")], xbox);
        } else if self.move_sel.is_some() {
            crate::hints(gfx, &[("A", "Move info"), ("B", "Back")], xbox);
        } else if self.right {
            crate::hints(gfx, &[("→", "Moves"), ("A", "Actions"), ("B", "Back")], xbox);
        } else if let Some(o) = self.head {
            let what = if self.closed.contains(&o) { "Open" } else { "Close" };
            crate::hints(gfx, &[("A", what), ("B", "Back")], xbox);
        } else {
            crate::hints(gfx, &[("B", "Back")], xbox);
        }
    }

    /// The filter panel: one dropdown per kind of filter, ticks in columns, then Clear.
    /// Scrolls when long.
    fn draw_filter(&mut self, gfx: &mut Gfx, lw: f32, sel: usize, dt: f32) {
        let gs = groups();
        gfx.fill_screen(rgba(5, 6, 10, 170));
        let (w, row_h, col_w) = ((lw - 200.0).clamp(560.0, 1500.0), 46.0f32, 250.0f32);
        self.filter_cols = (((w - 110.0) / col_w).floor() as usize).max(1);
        let lines = self.filter_lines();
        let lay = self.filter_layout(&lines);
        let n_rows = lay.last().map(|l| l.0 + 1).unwrap_or(1);
        let fit = ((1080.0 - 160.0 - 150.0) / row_h).floor() as usize;
        let shown = n_rows.min(fit);
        let h = 120.0 + shown as f32 * row_h + 30.0;
        let (x, y) = ((lw - w) / 2.0, (1080.0 - h) / 2.0);
        let sel_row = lay.get(sel).map(|l| l.0).unwrap_or(0);
        let target = (sel_row as f32 - shown as f32 / 2.0 + 1.0).clamp(0.0, n_rows.saturating_sub(shown) as f32);
        self.filter_scroll += (target - self.filter_scroll) * (1.0 - (-dt * 14.0).exp());
        crate::rounded_rect(gfx, x, y, w, h, 22.0, crate::settings::theme().panel);
        gfx.text("Filter Pokémon", 30.0, true, x + 36.0, y + 28.0, WHITE, Align::Left);
        gfx.text("Ticks in one list widen the match; each list with ticks narrows it.", 17.0, false, x + 36.0, y + 72.0, rgba(255, 255, 255, 140), Align::Left);
        let accent = crate::settings::with_alpha(crate::settings::theme().accent, 255);
        let dark = rgba(12, 14, 20, 255);
        let top = y + 116.0;
        gfx.canvas.set_clip_rect(Some(gfx.r(x, top - 8.0, w, shown as f32 * row_h + 4.0)));
        for (i, line) in lines.iter().enumerate() {
            let (row, col) = lay[i];
            let yy = top + (row as f32 - self.filter_scroll) * row_h;
            if yy < top - row_h || yy > top + shown as f32 * row_h {
                continue;
            }
            let on = i == sel;
            let visible = yy >= top - 1.0 && yy + 40.0 <= top + shown as f32 * row_h;
            match *line {
                FLine::Head(gi) => {
                    let (bx, bw) = (x + 20.0, w - 40.0);
                    if visible {
                        gfx.hit(bx, yy - 6.0, bw, 40.0, Hit::Item(5, i));
                    }
                    if on {
                        gfx.pill(bx, yy - 6.0, bw, 40.0, WHITE);
                    }
                    let g = &gs[gi];
                    let open = self.filter_open.iter().any(|n| n == g.name);
                    gfx.text(&format!("{}  {}", if open { "▾" } else { "▸" }, g.name), 22.0, true, x + 40.0, yy, if on { dark } else { WHITE }, Align::Left);
                    // What's ticked inside, so a closed dropdown still shows it.
                    let t = self.ticked_labels(g);
                    if !t.is_empty() {
                        let mut s = t.join(", ");
                        if s.chars().count() > 60 {
                            s = format!("{} ticked", t.len());
                        }
                        gfx.text(&s, 17.0, true, x + w - 44.0, yy + 4.0, if on { dark } else { accent }, Align::Right);
                    }
                }
                FLine::Tick(gi, ti) => {
                    let bx = x + 60.0 + col as f32 * col_w;
                    if visible {
                        gfx.hit(bx, yy - 6.0, col_w - 12.0, 40.0, Hit::Item(5, i));
                    }
                    if on {
                        gfx.pill(bx, yy - 6.0, col_w - 12.0, 40.0, WHITE);
                    }
                    let (label, word) = &gs[gi].items[ti];
                    let ticked = self.filter.contains(word);
                    let bc = if on { dark } else if ticked { accent } else { rgba(255, 255, 255, 120) };
                    gfx.text(if ticked { "☑" } else { "☐" }, 22.0, false, bx + 14.0, yy - 1.0, bc, Align::Left);
                    if gs[gi].name == "Pokémon type" {
                        type_badge(gfx, ti, bx + 50.0, yy - 2.0);
                    } else {
                        gfx.text(label, 20.0, on || ticked, bx + 50.0, yy + 1.0, if on { dark } else { WHITE }, Align::Left);
                    }
                }
                FLine::Clear => {
                    if visible {
                        gfx.hit(x + 20.0, yy - 6.0, w - 40.0, 40.0, Hit::Item(5, i));
                    }
                    if on {
                        gfx.pill(x + 20.0, yy - 6.0, w - 40.0, 40.0, WHITE);
                    }
                    let c = if on { dark } else if self.filtering() { WHITE } else { rgba(255, 255, 255, 95) };
                    gfx.text("Clear filters", 22.0, on, x + 40.0, yy, c, Align::Left);
                }
            }
        }
        gfx.canvas.set_clip_rect(None);
        if n_rows > shown {
            scroll_bar(gfx, x + w - 14.0, top, shown as f32 * row_h, self.filter_scroll, n_rows, shown);
        }
    }

    /// The once-only question: download PokéSprite's and PKHeX's icons?
    fn draw_ask_icons(&self, gfx: &mut Gfx, lw: f32) {
        gfx.fill_screen(rgba(5, 6, 10, 170));
        let w = 860.0f32.min(lw - 120.0);
        let x = (lw - w) / 2.0;
        let rest = crate::spritefetch::some_installed();
        let first = if rest {
            "Some Pokémon icons are missing: a PokéSprite zip has none of PKHeX's (#906–1025), and a newer Lantern may list more. Only the missing ones are fetched."
        } else {
            "Lantern can download box icons for every Pokémon: PokéSprite's for #1–905 with their forms, shiny and female looks, and held items, and PKHeX's for #906–1025."
        };
        let lines: Vec<String> = [
            first,
            "From GitHub, once. Every file is checked against Lantern's SHA-256 list before it's used. Lantern doesn't include these pictures; without them, sprites come from your games.",
        ]
        .iter()
        .flat_map(|p| {
            let mut v = crate::wrap(gfx, p, 20.0, w - 80.0);
            v.push(String::new());
            v
        })
        .collect();
        let h = 130.0 + lines.len() as f32 * 30.0;
        let y = (1080.0 - h) / 2.0;
        crate::rounded_rect(gfx, x, y, w, h, 22.0, crate::settings::theme().panel);
        gfx.text(if rest { "Download the missing icons?" } else { "Download Pokémon icons?" }, 30.0, true, x + 40.0, y + 34.0, WHITE, Align::Left);
        for (i, l) in lines.iter().enumerate() {
            gfx.text(l, 20.0, false, x + 40.0, y + 96.0 + i as f32 * 30.0, crate::settings::with_alpha(WHITE, 210), Align::Left);
        }
    }

    fn draw_menu(&mut self, gfx: &mut Gfx, lw: f32, dt: f32) {
        let Some(menu) = &self.menu else { return };
        let (items, sel, heading) = (menu.items.clone(), menu.sel, menu.heading.clone());
        let sel = &sel;
        let plans: Vec<Plan> = items.iter().map(|e| e.plan.clone()).collect();
        gfx.fill_screen(rgba(5, 6, 10, 170));
        let w = 760.0f32.min(lw - 200.0);
        let x = (lw - w) / 2.0;
        let row_h = 46.0;
        // Which games can't take Pokémon, and why: only while picking a game.
        let notes: Vec<String> = if heading.is_some() { ops::unavailable(&self.reports) } else { Vec::new() }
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
                &heading.clone().unwrap_or_else(|| format!("{} · {}", self.reports[ri].title.replace("Pokémon ", ""), m.location)),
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
            gfx.text(&crate::title_case(&p.label), 22.0, on, x + 40.0, yy, c, Align::Left);
            let tag = &items[i].tag;
            if p.blocked.is_some() && items[i].sub.is_none() {
                gfx.text("not possible", 16.0, false, x + w - 44.0, yy + 4.0, rgba(255, 255, 255, 90), Align::Right);
            } else if !tag.is_empty() {
                let tc = if on && p.blocked.is_none() { rgba(12, 14, 20, 150) } else { rgba(255, 255, 255, 110) };
                gfx.text(tag, 16.0, false, x + w - 44.0, yy + 4.0, tc, Align::Right);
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

    /// The Pokémon's sprite in the detail panel, once the scan has
    /// decoded it from its game (or borrowed its species' sprite from another game).
    fn draw_sprite(&mut self, gfx: &mut Gfx, x: f32, y: f32, size: f32, ri: usize, mi: usize) {
        let Some(path) = self.sprite_path(ri, mi) else { return };
        let key = (path.clone(), size as u32);
        if !self.sprite_tex.contains_key(&key) && !decode_allowed() {
            return; // decoded over the next frames
        }
        let tex = self.sprite_tex.entry(key).or_insert_with(|| sprite_texture(gfx, &path, size, false));
        if let Some((t, w, h)) = tex {
            draw_sprite_at(gfx, t, *w, *h, x, y, size, 255);
        }
    }

    fn sprite_path(&self, ri: usize, mi: usize) -> Option<std::path::PathBuf> {
        let (title, mon) = (&self.reports[ri].title, &self.reports[ri].mons[mi]);
        let want = crate::sprites::Want { national: mon.national, species: mon.species.clone(), shiny: mon.shiny, form: mon.form, female: mon.female, gen: crate::sprites::gen_of(&mon.format) };
        crate::sprites::find(&self.lib, title, &want)
    }

    /// A Pokémon's icon in a list row.
    fn row_sprite(&mut self, gfx: &mut Gfx, x: f32, y: f32, size: f32, ri: usize, mi: usize) {
        self.draw_sprite(gfx, x, y, size, ri, mi);
    }

    fn detail(&mut self, gfx: &mut Gfx, x: f32, y: f32, ri: usize, mi: usize, w: f32) {
        crate::rounded_rect(gfx, x - 24.0, y - 18.0, w, 760.0, 18.0, crate::settings::theme().panel);
        let r = &self.reports[ri];
        let mon: &Mon = &r.mons[mi];
        let vx = x + (w * 0.3).min(150.0);
        let mut yy = y;
        // A long name ("Zorua (regional form)") is drawn smaller, so the sprite beside it
        // still fits.
        let room = w - 44.0 - 146.0; // the sprite's full 130 and its gap

        let full = gfx.measure(&mon.species, 34.0, true).0;
        let name_size = if full > room { (34.0 * room / full).max(20.0) } else { 34.0 };
        let mut tw = gfx.text(&mon.species, name_size, true, x, yy + (34.0 - name_size) * 0.6, WHITE, Align::Left);
        if let Some((form, _)) = mon.national.and_then(|n| crate::bank::dex::form_name(n, mon.form)) {
            tw += gfx.text(form, 20.0, true, x + tw + 12.0, yy + 10.0, rgba(255, 255, 255, 170), Align::Left) + 12.0;
        }
        if mon.shiny {
            tw += gfx.text("SHINY", 17.0, true, x + tw + 14.0, yy + 12.0, rgba(250, 190, 40, 255), Align::Left) + 14.0;
        }
        let mut head_w = tw;
        yy += 48.0;
        let sub = format!("Lv {}  ·  {}", mon.level, r.title.replace("Pokémon ", ""));
        head_w = head_w.max(gfx.text(&sub, 20.0, false, x, yy, rgba(255, 255, 255, 180), Align::Left));
        yy += 30.0;
        // Its types, each in the type's colour (lightened to read on the dark panel).
        if let Some((a, b)) = mon.national.and_then(|n| crate::bank::convert::types_form(n, mon.form)) {
            let mut tx = x;
            for t in if a == b { vec![a] } else { vec![a, b] } {
                let (r, g, bl) = TYPE_COLORS[t as usize % 18];
                let lift = |c: u8| c + ((255 - c) as f32 * 0.3) as u8;
                tx += gfx.text(TYPES[t as usize % 18], 20.0, true, tx, yy, rgba(lift(r), lift(g), lift(bl), 255), Align::Left) + 18.0;
            }
            yy += 30.0;
        }
        head_w = head_w.max(gfx.text(&mon.location, 20.0, false, x, yy, rgba(255, 255, 255, 140), Align::Left));
        // The sprite at the top right, beside the name lines and clear of them.
        let right = x - 24.0 + w - 20.0;
        let size = (right - (x + head_w + 16.0)).min(130.0);
        let sprite_at = (size >= 60.0).then(|| (right - size, y - 4.0, size));
        yy += 44.0;
        let label = |gfx: &mut Gfx, t: &str, y: f32| {
            gfx.text(t, 15.0, true, x, y, rgba(255, 255, 255, 120), Align::Left);
        };
        label(gfx, "MOVES", yy);
        yy += 26.0;
        // Each opens its info card (A on it, or a click).
        let th = crate::settings::theme();
        for (i, mv) in mon.moves.iter().enumerate() {
            if self.move_sel == Some(i) {
                gfx.pill(x - 10.0, yy - 3.0, w - 40.0, 30.0, lighten(th.panel, 30));
            }
            gfx.hit(x - 10.0, yy - 3.0, w - 40.0, 30.0, Hit::Item(MOVE, i));
            let tx = x + gfx.text(mv, 21.0, false, x, yy, WHITE, Align::Left);
            if let Some(info) = crate::move_card::find(mv, self.gen(ri)) {
                if (info.ty as usize) < TYPES.len() {
                    let (r, g, b) = TYPE_COLORS[info.ty as usize];
                    gfx.pill(tx + 12.0, yy + 9.0, 10.0, 10.0, rgba(r, g, b, 255));
                }
            }
            yy += 30.0;
        }
        yy += 14.0;
        if let Some(item) = &mon.item {
            label(gfx, "HELD ITEM", yy);
            let ix = if draw_item(gfx, &mut self.item_tex, item, vx, yy - 10.0, 32.0) { vx + 40.0 } else { vx };
            gfx.text(item, 21.0, false, ix, yy - 3.0, WHITE, Align::Left);
            yy += 36.0;
        }
        // Its nature and what it does: the stat it raises in green, lowers in red.
        let effect = mon.nature.as_deref().and_then(crate::bank::dex::nature_effect);
        let (up_c, down_c) = (rgba(120, 220, 140, 255), rgba(255, 130, 120, 255));
        if let Some(n) = &mon.nature {
            label(gfx, "NATURE", yy);
            let mut nx = vx + gfx.text(n, 21.0, true, vx, yy - 3.0, WHITE, Align::Left) + 16.0;
            match effect {
                Some((up, down)) => {
                    use crate::bank::dex::STAT_NAMES;
                    nx += gfx.text(&format!("+{}", STAT_NAMES[up]), 19.0, true, nx, yy - 1.0, up_c, Align::Left) + 12.0;
                    gfx.text(&format!("−{}", STAT_NAMES[down]), 19.0, true, nx, yy - 1.0, down_c, Align::Left);
                }
                None => {
                    gfx.text("No effect", 19.0, false, nx, yy - 1.0, rgba(255, 255, 255, 130), Align::Left);
                }
            }
            yy += 36.0;
        }
        // Its ability, tagged if it's the hidden one; then what its species' hidden
        // ability is (Gen 3 and 4 games had none).
        let species_ha = mon.national.and_then(|n| crate::bank::convert::species_abilities(n, mon.form)).and_then(|a| a[2].clone());
        if let Some(a) = &mon.ability {
            label(gfx, "ABILITY", yy);
            let ax = vx + gfx.text(a, 21.0, true, vx, yy - 3.0, WHITE, Align::Left) + 14.0;
            if mon.hidden_ability == Some(true) {
                let th = crate::settings::theme();
                let tag = "Hidden ability";
                let tw = gfx.measure(tag, 15.0, true).0 + 20.0;
                gfx.pill(ax, yy - 2.0, tw, 26.0, crate::settings::with_alpha(th.accent, 255));
                gfx.text(tag, 15.0, true, ax + 10.0, yy + 1.0, rgba(255, 255, 255, 255), Align::Left);
            }
            yy += 36.0;
        }
        let old_gen = mon.format.starts_with("pk3") || mon.format.starts_with("pk4");
        if mon.ability.is_some() || species_ha.is_some() {
            label(gfx, "HIDDEN ABILITY", yy);
            let dim = rgba(255, 255, 255, 140);
            match &species_ha {
                Some(h) => {
                    let has = mon.hidden_ability == Some(true);
                    let hx = vx + gfx.text(h, 21.0, has, vx, yy - 3.0, if has { WHITE } else { rgba(255, 255, 255, 200) }, Align::Left) + 12.0;
                    // (Gen 3 and 4 games had none: hidden abilities came in Gen 5.)
                    let note = if has {
                        "it has this one"
                    } else if old_gen {
                        "(Gen 5+)"
                    } else {
                        ""
                    };
                    let room = x - 24.0 + w - 20.0 - hx;
                    if !note.is_empty() && gfx.measure(note, 17.0, false).0 <= room {
                        gfx.text(note, 17.0, false, hx, yy, dim, Align::Left);
                    }
                }
                None => {
                    gfx.text("None for this Pokémon", 19.0, false, vx, yy - 1.0, dim, Align::Left);
                }
            }
            yy += 36.0;
        }
        if let Some(iv) = mon.ivs {
            // Each IV in turn, the ones its nature raises or lowers in those colours.
            label(gfx, "IVs", yy);
            let mut ix = vx;
            for (k, v) in iv.iter().enumerate() {
                let c = match effect {
                    Some((up, _)) if up == k => up_c,
                    Some((_, down)) if down == k => down_c,
                    _ => WHITE,
                };
                ix += gfx.text(&v.to_string(), 21.0, effect.is_some_and(|(u, d)| u == k || d == k), ix, yy - 3.0, c, Align::Left);
                if k < 5 {
                    ix += gfx.text("/", 21.0, false, ix, yy - 3.0, rgba(255, 255, 255, 110), Align::Left);
                }
            }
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
        // Games it fits, in the same order as the game list; games Lantern can't judge
        // (fan games) are summed up in one line instead of listed.
        let mut fits: Vec<usize> = (0..self.reports.len())
            .filter(|&i| {
                let o = &self.reports[i];
                o.title != r.title && !o.is_bank && o.kind != Kind::Unsupported && o.accepts(mon) == Some(true)
            })
            .collect();
        fits.sort_by_key(|&i| self.sort_key(i));
        let unknown = self.reports.iter().filter(|o| o.title != r.title && !o.is_bank && o.kind != Kind::Unsupported && o.accepts(mon).is_none()).count();
        for &i in &fits {
            if yy > y + 630.0 {
                break;
            }
            gfx.text("•", 20.0, true, x, yy, rgba(120, 220, 140, 255), Align::Left);
            gfx.text(&self.reports[i].title.replace("Pokémon ", ""), 20.0, false, x + 28.0, yy, rgba(120, 220, 140, 255), Align::Left);
            yy += 28.0;
        }
        if fits.is_empty() {
            gfx.text("No other game can hold it", 20.0, false, x, yy, rgba(255, 255, 255, 120), Align::Left);
            yy += 28.0;
        }
        if unknown > 0 {
            gfx.text(&format!("+ {unknown} fan game{} Lantern can't check", if unknown == 1 { "" } else { "s" }), 17.0, false, x, yy + 4.0, rgba(255, 255, 255, 100), Align::Left);
        }
        if let Some(p) = &mon.problem {
            gfx.text(&format!("! {p}"), 18.0, false, x, y + 678.0, rgba(255, 140, 120, 255), Align::Left);
        }
        if let Some(path) = self.sprite_path(ri, mi) {
            draw_sprite_source(gfx, &self.lib, &self.reports[ri].title, &path, x, y + 706.0, w - 48.0);
        }
        if let Some((sx, sy, size)) = sprite_at {
            self.draw_sprite(gfx, sx, sy, size, ri, mi);
        }
    }
}

// ---- Dex (src/dex_ui.rs) ------------------------------------------------------

impl BankView {
    /// Opens the Dex (RB / D), on the species the Bank has selected.
    pub fn open_dex(&mut self) {
        self.open_dex_at(None);
    }

    /// Opens the Dex at species `at`, or at the selected Pokémon.
    pub fn open_dex_at(&mut self, at: Option<u16>) {
        let _s = crate::diag::step("opening the Dex");
        if self.menu.is_some() || self.confirm.is_some() || self.filter_sel.is_some() || self.typing {
            return;
        }
        let cur = at.or_else(|| self.rows().get(self.row).and_then(|&(ri, mi)| self.reports[ri].mons[mi].national)).filter(|n| (1..=DEX_MAX).contains(n));
        self.dex = Some(Box::new(crate::dex_ui::DexView::new(&self.reports, &self.lib, cur)));
    }

    /// While the Dex is open: reads changed saves again every few seconds in the
    /// background, and hands anything new to the Bank and the Dex.
    fn dex_refresh(&mut self) {
        if let Some(rx) = &self.dex_scan {
            match rx.try_recv() {
                Ok(reports) => {
                    let _s = crate::diag::step("taking in re-read saves");
                    self.dex_scan = None;
                    self.dex_scan_at = std::time::Instant::now();
                    self.reports = reports;
                    self.sort_games();
                    crate::sprites::warm(&self.lib, &self.reports);
                    self.row = self.row.min(self.rows().len().saturating_sub(1));
                    if let Some(d) = &mut self.dex {
                        d.set_saves(&self.reports);
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.dex_scan = None;
                    self.dex_scan_at = std::time::Instant::now();
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        } else if self.dex_scan_at.elapsed().as_secs() >= 3 {
            let lib = self.lib.clone();
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(crate::bank::scan_with(&lib, false).0);
            });
            self.dex_scan = Some(rx);
        }
    }

    /// A mouse press at logical (x, y): starts dragging the list's scroll bar when it's
    /// on it (or just beside it). True when it was.
    pub fn bar_press(&mut self, x: f32, y: f32) -> bool {
        if self.dex.is_some() || self.menu.is_some() || self.confirm.is_some() || self.filter_sel.is_some() {
            return false;
        }
        let Some((bx, by, bw, bh, ..)) = self.list_bar else { return false };
        if x < bx - 12.0 || x > bx + bw + 14.0 || y < by - 6.0 || y > by + bh + 6.0 {
            return false;
        }
        self.dragging = true;
        self.bar_drag(y);
        true
    }

    /// The mouse dragging the scroll bar is at logical y: the list follows it.
    pub fn bar_drag(&mut self, y: f32) {
        let Some((_, by, _, bh, lines, visible)) = self.list_bar else { return };
        let n = self.rows().len();
        if n == 0 {
            return;
        }
        let cols = if self.tiles() { self.tile_cols.max(1) } else { 1 };
        // The thumb's middle follows the pointer.
        let thumb = (bh * visible as f32 / lines.max(1) as f32).max(30.0);
        let frac = ((y - by - thumb / 2.0) / (bh - thumb).max(1.0)).clamp(0.0, 1.0);
        let first = (frac * lines.saturating_sub(visible) as f32).round() as usize;
        // The selection sits mid-screen (or at an end), so the view lands where dragged.
        let line = if first == 0 { 0 } else if first + visible >= lines { lines - 1 } else { (first + visible / 2).saturating_sub(1) };
        self.row = (line * cols + self.row % cols).min(n - 1);
        self.right = true;
        self.head = None;
    }

    /// Leaves the Dex for the Bank, searching for this species.
    pub fn show_species(&mut self, name: String) {
        self.dex = None;
        self.query = name;
        self.game = 0;
        self.head = None;
        self.right = false;
        self.row = 0;
        self.scroll = 0.0;
    }
}

fn lighten(c: Color, by: u8) -> Color {
    Color::RGBA(c.r.saturating_add(by), c.g.saturating_add(by), c.b.saturating_add(by), 255)
}

/// A thin scroll indicator: where the visible part sits in the whole list.
pub(crate) fn scroll_bar(gfx: &mut Gfx, x: f32, y: f32, h: f32, scroll: f32, total: usize, visible: usize) {
    gfx.fill(x, y, 4.0, h, rgba(255, 255, 255, 30));
    let frac = visible as f32 / total.max(1) as f32;
    let bh = (h * frac).max(30.0);
    let by = y + (h - bh) * (scroll / (total - visible).max(1) as f32).clamp(0.0, 1.0);
    gfx.fill(x, by, 4.0, bh, rgba(255, 255, 255, 150));
}

