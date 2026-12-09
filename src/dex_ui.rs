//! The Bank's Dex.
//!
//! Two kinds: the main Dex (every real species, with the official facts: names,
//! types, stats; data and saves from the games ticked in its Games list, the official
//! ones unless changed), and one per ROM hack / fan game with that game's own species,
//! entries, stats, moves and places. A hack or fan game that contradicts the official
//! facts (species of its own, changed types or stats; see dexdata::disagreement) has
//! only its own Dex and can't be ticked into the main one. Everything shown comes
//! from the games themselves (see dexdata.rs); new games and changed saves are picked up
//! while it's open.
//!
//! Species are greyed out until one is in a save right now (eggs don't count; the Grey
//! chip turns that off). The chips
//! above the grid filter it (View / V jumps to them). The grid shows a page at a time;
//! the triggers (PageUp / PageDown) turn it. The details beside the grid open out with X:
//! the usual and shiny sprite (Y turns them), one coloured tab per game for its Dex
//! entry and moves (LB / RB), and a collapsible move list. Megas and regional forms have
//! entries of their own after their species, lettered (#0026a), in the Dexes of games
//! that have them (see forms_of).
//! Opened out it's a page of its own: clicks on it don't close it (only the Less button,
//! X or B), the wheel and the D-pad scroll it, and A or a click on a move opens its info
//! card (move_card.rs).

use crate::bank::GameReport;
use crate::bank_ui::{draw_sprite_at, scroll_bar, sprite_texture, type_badge, DEX_MAX, TYPES, TYPE_COLORS};
use crate::config::Library;
use crate::dexdata::{self, GameDex, Species, FAKEMON};
use crate::gfx::{Align, Gfx, Hit};
use crate::settings::{theme, with_alpha};
use crate::ui::Popup;
use sdl2::event::Event;
use sdl2::keyboard::Keycode;
use sdl2::pixels::Color;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

/// Hit-list ids: grid cells, filter chips, the details panel, entry tabs, the moves header.
pub const GRID: u8 = 15;
pub const BAR: u8 = 16;
pub const PANEL: u8 = 17;
pub const TABS: u8 = 18;
pub const MOVES: u8 = 19;
/// Found In's game tabs.
pub const FOUND: u8 = 20;
/// A move in the level-up list (opens its info card).
pub const MOVE_ROW: u8 = 22;
/// The evolution header (it folds its section).
pub const EVOS: u8 = 26;
/// A stage of the evolution line (goes to its entry).
pub const EVO_STAGE: u8 = 27;

const WHITE: Color = Color::RGBA(255, 255, 255, 255);
const INK: Color = Color::RGBA(12, 14, 20, 255);

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color::RGBA(r, g, b, a)
}

use crate::official::{GROWTH, STAT_SHORT as STAT_NAMES};
const GENDERS: [&str; 5] = ["Any", "Male and female", "Male only", "Female only", "Genderless"];

fn generation(k: u32) -> Option<u8> {
    crate::official::generation_of(u16::try_from(species_of(k)).ok()?)
}

/// A Dex entry's key: the species' key (dexdata's), with a form's number above it for a
/// form's own entry.
fn species_of(k: u32) -> u32 {
    k & 0xFFFF
}

fn form_of(k: u32) -> u16 {
    (k >> 16) as u16
}

fn with_form(species: u32, form: u16) -> u32 {
    species | (form as u32) << 16
}

/// A game's colour for its tab: the colour its name stands for, else one picked from
/// the name so it stays the same.
pub fn game_color(title: &str) -> Color {
    let t = title.to_lowercase().replace("pokémon ", "").replace("pokemon ", "");
    let words: Vec<&str> = t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let has = |w: &str| words.contains(&w);
    // Single-word names only: "Omega Ruby" takes Ruby's colour through the word "ruby".
    let named = crate::official::GAMES.iter().filter(|g| !g.name.contains(' ')).map(|g| (g.name.to_lowercase(), g.color));
    for (w, (r, g, b)) in named {
        if has(&w) {
            return rgba(r, g, b, 255);
        }
    }
    // Any other: a hue from the name.
    let h = t.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32)) % 360;
    let (r, g, b) = hsv(h as f32, 0.55, 0.85);
    rgba(r, g, b, 255)
}

fn hsv(h: f32, s: f32, v: f32) -> (u8, u8, u8) {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    (((r + m) * 255.0) as u8, ((g + m) * 255.0) as u8, ((b + m) * 255.0) as u8)
}

/// What the Bank should do after an input.
pub enum Act {
    None,
    Close,
    /// Back to the Bank, searching for this species.
    Show(String),
}

/// Inputs the Dex understands (from the controller, keyboard or mouse).
#[derive(Clone, Copy, PartialEq)]
pub enum In {
    Up,
    Down,
    Left,
    Right,
    Accept,
    Back,
    /// Y: the shiny sprite to the front / back.
    Shiny,
    /// X: the details opened out / back.
    Expand,
    /// F: search.
    Search,
    /// View / V: the filter chips.
    Filters,
    /// LB / RB: the previous / next game tab.
    TabPrev,
    TabNext,
    /// Triggers / PageUp, PageDown: a screenful of rows.
    PageUp,
    PageDown,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Chip {
    Search,
    /// Main Dex or a ROM hack's / fan game's own.
    Dex,
    /// The main Dex's games (ticks).
    Games,
    Type,
    Gen,
    Gender,
    Caught,
    /// A toggle: only species with a shiny in a save.
    Shiny,
    /// A toggle: species not in a save drawn in grey.
    Grey,
    Clear,
}

impl Chip {
    fn label(self) -> &'static str {
        match self {
            Chip::Search => "Search",
            Chip::Dex => "Dex",
            Chip::Games => "Games",
            Chip::Type => "Type",
            Chip::Gen => "Generation",
            Chip::Gender => "Gender",
            Chip::Caught => "Caught",
            Chip::Shiny => "✦ Shiny",
            Chip::Grey => "Grey uncaught",
            Chip::Clear => "Clear",
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Focus {
    Grid,
    Bar(usize),
    /// Opened-out details: 0 the game tabs, 1 the moves header, 2 the move list,
    /// 3 Found In, 4 the forms header, 5 the evolution header, 6 a stage of the
    /// evolution line (`stage`).
    Detail(u8),
}

/// A form with an entry of its own: its number, label and, read from the game, its facts.
#[derive(Clone)]
struct FormCard {
    index: u16,
    label: String,
    facts: Option<dexdata::Form>,
}

/// A game's name for a form, made short like PokéSprite's labels: "Alolan Form" →
/// "Alolan", "Mega Charizard X" → "Mega X"; unnamed ones "Form n".
fn form_label(name: &str, species: &str, index: u16) -> String {
    let sp = crate::bank::dex::ident(species);
    let words: Vec<&str> = name.split_whitespace().filter(|w| crate::bank::dex::ident(w) != sp).collect();
    let mut words = words.as_slice();
    if words.last().is_some_and(|w| w.eq_ignore_ascii_case("form")) {
        words = &words[..words.len() - 1];
    }
    if words.is_empty() { format!("Form {index}") } else { words.join(" ") }
}

/// The generation a mega or regional form came with (Megas Gen 6, Alolan 7, Galarian and
/// Hisuian 8, Paldean 9); None for other forms.
fn form_gen(label: &str) -> Option<usize> {
    match label.split_whitespace().next().unwrap_or("") {
        "Mega" => Some(6),
        "Alolan" => Some(7),
        "Galarian" | "Hisuian" => Some(8),
        "Paldean" => Some(9),
        _ => None,
    }
}

/// Can a game whose highest species is `top` have this form?
fn form_fits(label: &str, top: u16) -> bool {
    let Some(gen) = form_gen(label) else { return true };
    let reached = crate::official::GENERATIONS.iter().position(|g| top <= g.0).map(|i| i + 1).unwrap_or(crate::official::GENERATIONS.len());
    reached >= gen
}

/// One save's Pokémon, as the Dex needs them.
#[derive(PartialEq)]
struct Save {
    title: String,
    is_bank: bool,
    /// (National Dex number, species name, form, shiny), eggs left out.
    mons: Vec<(Option<u16>, String, u16, bool)>,
}

pub struct DexView {
    lib: Library,
    saves: Vec<Save>,
    games: Vec<Arc<GameDex>>,
    games_checked: Instant,
    /// None: the main Dex; Some(title): that game's own.
    which: Option<String>,
    /// The main Dex's games: hacks, fan games (and "Lantern Bank") ticked in, and
    /// official games ticked out.
    include: Vec<String>,
    exclude: Vec<String>,
    /// Only species with a shiny in a save.
    shiny_only: bool,
    /// Species not in a save drawn in grey (kept in settings).
    grey: bool,
    /// When saves and games were last looked at again.
    refreshed: Instant,
    /// For each species key: (save, how many, how many shiny).
    owned: HashMap<u32, Vec<(usize, usize, usize)>>,
    /// Entry keys shown (after search and filters), in dex order, and how many the Dex has.
    shown: Vec<u32>,
    total: usize,
    /// What the main Dex's counted games can have: per game, the highest species and,
    /// for a hack or fan game, its species. None: anything (Lantern Bank is counted).
    reach: Option<Vec<(u16, Option<std::collections::HashSet<u32>>)>>,
    sel: usize,
    cols: usize,
    rows_visible: usize,
    focus: Focus,
    query: String,
    pub typing: bool,
    pick: HashMap<Chip, usize>,
    popup: Option<Popup>,
    /// Shiny sprite in front; the carousel's turn (0 usual in front … 1 shiny in front).
    shiny: bool,
    turn: f32,
    expanded: bool,
    tab: usize,
    moves_open: bool,
    evos_open: bool,
    /// The evolution line's stage picked (in line order, branches included).
    stage: usize,
    moves_scroll: usize,
    panel_scroll: f32,
    /// Found In (opened out): the game tab picked, when it was picked (its box grows
    /// from the tab), and how far its places are scrolled, of how many lines.
    found_tab: usize,
    found_since: Instant,
    found_scroll: usize,
    found_lines: (usize, usize),
    /// The first Found In tab in view (the row slides to keep the picked one shown).
    found_first: usize,
    panel_h: f32,
    /// The move info card is open, for the move list's selected move.
    card: bool,
    /// Keep what has the focus in view (after a key or button; the wheel turns it off).
    follow: bool,
    /// Where what has the focus was drawn (top, bottom), and the panel's left edge.
    focus_span: Option<(f32, f32)>,
    panel_x: f32,
    tex: HashMap<(PathBuf, bool, u32), Option<(crate::gfx::Tex, f32, f32)>>,
    /// Forms of a species in a Dex, by (Dex, species key): asked for every entry.
    form_cache: std::cell::RefCell<HashMap<(Option<String>, u32), Vec<FormCard>>>,
    /// Triggers held (left, right), to turn one page per pull.
    trig: [bool; 2],
    pub toast: Option<String>,
    /// Face buttons by letter (Xbox) or by position, for the button hints.
    xbox: bool,
}

impl DexView {
    pub fn new(reports: &[GameReport], lib: &Library, start: Option<u16>) -> Self {
        let _s = crate::diag::step("building the Dex");
        let saves = saves_of(reports);
        crate::sprites::warm_dex(lib);
        dexdata::warm(lib);
        let mut v = DexView {
            lib: lib.clone(),
            saves,
            games: dexdata::games(),
            games_checked: Instant::now(),
            which: None,
            include: crate::settings::get().dex_include,
            exclude: crate::settings::get().dex_exclude,
            shiny_only: false,
            grey: crate::settings::get().dex_grey,
            refreshed: Instant::now(),
            owned: HashMap::new(),
            shown: Vec::new(),
            total: 0,
            reach: None,
            sel: 0,
            cols: 8,
            rows_visible: 7,
            focus: Focus::Grid,
            query: String::new(),
            typing: false,
            pick: HashMap::new(),
            popup: None,
            shiny: false,
            turn: 0.0,
            expanded: false,
            tab: 0,
            moves_open: false,
            evos_open: crate::settings::get().dex_evos_open,
            stage: 0,
            moves_scroll: 0,
            panel_scroll: 0.0,
            found_tab: 0,
            found_since: Instant::now(),
            found_scroll: 0,
            found_lines: (0, 0),
            found_first: 0,
            panel_h: 0.0,
            card: false,
            follow: false,
            focus_span: None,
            panel_x: 0.0,
            tex: HashMap::new(),
            form_cache: Default::default(),
            trig: [false; 2],
            toast: None,
            xbox: true,
        };
        v.rebuild();
        let first = v.shown.iter().position(|k| v.owned.contains_key(k));
        v.sel = start.and_then(|n| v.shown.iter().position(|&k| k == n as u32)).or(first).unwrap_or(0);
        v
    }

    /// The Bank read the saves again: anything changed shows straight away.
    pub fn set_saves(&mut self, reports: &[GameReport]) {
        let saves = saves_of(reports);
        if saves != self.saves {
            self.saves = saves;
            self.rebuild();
        }
    }

    // ---- data ---------------------------------------------------------------------

    fn game(&self, title: &str) -> Option<&Arc<GameDex>> {
        self.games.iter().find(|g| g.title == title)
    }

    /// ROM hacks and fan games that have a Dex of their own.
    fn hack_games(&self) -> Vec<&Arc<GameDex>> {
        self.games.iter().filter(|g| g.kind != "official").collect()
    }

    /// The Games list: official games, Lantern Bank's storage, the hacks and fan games
    /// that agree with the official facts, then those that don't (own Dex only).
    fn game_choices(&self) -> Vec<String> {
        let titles = || self.lib.games.iter().map(|g| g.title.clone());
        let mut v: Vec<String> = titles().filter(|t| self.is_official(t)).collect();
        if self.saves.iter().any(|s| s.is_bank) {
            v.push("Lantern Bank".into());
        }
        v.extend(titles().filter(|t| !self.is_official(t) && self.conflict(t).is_none()));
        v.extend(titles().filter(|t| !self.is_official(t) && self.conflict(t).is_some()));
        v
    }

    /// Why this game can't count in the main Dex: where it contradicts the official
    /// facts, or that its data can't be checked. None for official games and the Bank.
    fn conflict(&self, title: &str) -> Option<String> {
        if title == "Lantern Bank" || self.is_official(title) {
            return None;
        }
        match self.game(title) {
            Some(g) => g.differs.clone(),
            None if dexdata::reading() => Some("still being read".into()),
            None => Some("Lantern can't read its Dex to check it".into()),
        }
    }

    /// The library's shelf decides (each game's Dex data copies it).
    fn is_official(&self, title: &str) -> bool {
        self.lib.games.iter().find(|g| g.title == title).is_some_and(|g| crate::game_kind(g) == "official")
    }

    /// Does the main Dex count this game? Official games unless ticked out; Lantern
    /// Bank and hacks or fan games that agree with the official facts only when ticked
    /// in; ones that contradict them never.
    fn counted(&self, title: &str) -> bool {
        if title != "Lantern Bank" && self.is_official(title) {
            !self.exclude.iter().any(|t| t == title)
        } else {
            self.include.iter().any(|t| t == title) && self.conflict(title).is_none()
        }
    }

    /// The games this Dex draws on: the ticked ones, or the one.
    fn sources(&self) -> Vec<&Arc<GameDex>> {
        match &self.which {
            Some(t) => self.game(t).into_iter().collect(),
            None => self.games.iter().filter(|g| self.counted(&g.title)).collect(),
        }
    }

    /// Does this save count for this Dex?
    fn save_counts(&self, s: &Save) -> bool {
        match &self.which {
            Some(t) => &s.title == t,
            None => self.counted(&s.title),
        }
    }

    /// The entry a save's Pokémon counts as in this Dex: its form's, when that has one.
    fn key_of(&self, national: Option<u16>, name: &str, form: u16) -> Option<u32> {
        let k = match &self.which {
            None => national.filter(|n| (1..=DEX_MAX).contains(n)).map(|n| n as u32)?,
            Some(t) => {
                let g = self.game(t)?;
                match national.filter(|n| g.species.contains_key(&(*n as u32))) {
                    Some(n) => n as u32,
                    None => {
                        let id = crate::bank::dex::ident(name);
                        g.species.iter().find(|(_, s)| crate::bank::dex::ident(&s.name) == id).map(|(&k, _)| k)?
                    }
                }
            }
        };
        let own = form != 0 && self.forms_of(k).iter().any(|f| f.index == form);
        Some(if own { with_form(k, form) } else { k })
    }

    /// Works out what's caught and the species list again (another dex, new data).
    fn rebuild(&mut self) {
        let _s = crate::diag::step("rebuilding the Dex list");
        let mut owned: HashMap<u32, Vec<(usize, usize, usize)>> = HashMap::new();
        for (si, s) in self.saves.iter().enumerate() {
            if !self.save_counts(s) {
                continue;
            }
            for (n, name, form, shiny) in &s.mons {
                let Some(k) = self.key_of(*n, name, *form) else { continue };
                let list = owned.entry(k).or_default();
                match list.iter_mut().find(|e| e.0 == si) {
                    Some(e) => {
                        e.1 += 1;
                        e.2 += *shiny as usize;
                    }
                    None => list.push((si, 1, *shiny as usize)),
                }
            }
        }
        self.owned = owned;
        self.reach = self.reach_now();
        if let Some(t) = &self.which {
            let wants: Vec<(String, crate::sprites::Want)> = self
                .game(t)
                .map(|g| {
                    g.species
                        .iter()
                        .flat_map(|(&k, s)| [false, true].map(|shiny| (t.clone(), crate::sprites::Want { national: (k < FAKEMON).then_some(k as u16), species: s.name.clone(), shiny, form: 0, female: false, gen: 0 })))
                        .collect()
                })
                .unwrap_or_default();
            crate::sprites::warm_queue(&self.lib, wants);
        }
        self.refilter();
    }

    /// What the counted games can have (see `reach`). An official game: every species to
    /// the end of its generation; a hack or fan game: the species its data lists.
    fn reach_now(&self) -> Option<Vec<(u16, Option<std::collections::HashSet<u32>>)>> {
        if self.which.is_some() || self.counted("Lantern Bank") {
            return None;
        }
        let mut v = Vec::new();
        for g in self.lib.games.iter().filter(|g| self.counted(&g.title)) {
            if self.is_official(&g.title) {
                let gen = crate::routes::base_version(g).and_then(crate::official::game).map(|o| o.gen).unwrap_or_else(|| self.game_gen(&g.title));
                let top = crate::official::GENERATIONS.get((gen as usize).wrapping_sub(1)).map_or(DEX_MAX, |t| t.0);
                v.push((top, None));
            } else if let Some(d) = self.game(&g.title) {
                let own: std::collections::HashSet<u32> = d.species.keys().copied().filter(|&k| k < FAKEMON).collect();
                v.push((own.iter().max().copied().unwrap_or(0) as u16, Some(own)));
            }
        }
        Some(v)
    }

    /// Can a counted game have this species, or this form of it?
    fn reachable(&self, k: u32, form: Option<&str>) -> bool {
        let Some(reach) = &self.reach else { return true };
        reach.iter().any(|(top, own)| {
            let has = match own {
                Some(set) => set.contains(&k),
                None => k <= *top as u32,
            };
            has && form.is_none_or(|l| form_fits(l, *top))
        })
    }

    /// Every entry of this Dex, in order: each species, then its forms. The main Dex
    /// leaves out what none of its counted games can have.
    fn all_keys(&self) -> Vec<u32> {
        let species: Vec<u32> = match &self.which {
            None => (1..=DEX_MAX as u32).filter(|&k| self.reachable(k, None)).collect(),
            Some(t) => self.game(t).map(|g| g.species.keys().copied().collect()).unwrap_or_default(),
        };
        species
            .into_iter()
            .flat_map(|k| {
                let forms = self.forms_of(k).into_iter().filter(|f| self.which.is_some() || self.reachable(k, Some(&f.label)));
                std::iter::once(k).chain(forms.map(|f| with_form(k, f.index)).collect::<Vec<_>>())
            })
            .collect()
    }

    /// The form of entry `k`, None for a species' own.
    fn form_card(&self, k: u32) -> Option<FormCard> {
        let f = form_of(k);
        (f != 0).then(|| self.forms_of(species_of(k)).into_iter().find(|c| c.index == f)).flatten()
    }

    /// "#0026", a form's lettered after its species' ("#0026a"); None for a game's own species.
    fn number(&self, k: u32) -> Option<String> {
        let sp = species_of(k);
        if sp >= FAKEMON {
            return None;
        }
        let f = form_of(k);
        let at = self.forms_of(sp).iter().position(|c| c.index == f);
        Some(match at.filter(|_| f != 0) {
            Some(i) => format!("{sp:04}{}", (b'a' + (i as u8).min(25)) as char),
            None => format!("{sp:04}"),
        })
    }

    /// The species' name; a form's with its label ("Alolan Raichu", "Mega Charizard X").
    fn name(&self, k: u32) -> String {
        let sp = species_of(k);
        let base = self
            .which
            .as_ref()
            .and_then(|t| self.game(t)?.species.get(&sp).map(|s| s.name.clone()))
            .unwrap_or_else(|| if sp < FAKEMON { crate::bank::dex::dex().name(sp as u16) } else { "?".into() });
        match self.form_card(k) {
            None => base,
            Some(c) if c.label.starts_with("Form ") => format!("{base} {}", c.label),
            Some(c) => {
                let (first, rest) = c.label.split_once(' ').unwrap_or((&c.label, ""));
                format!("{first} {base} {rest}").trim_end().to_string()
            }
        }
    }

    /// This species' data in each source game that has it.
    fn in_games(&self, k: u32) -> Vec<(&Arc<GameDex>, &Species)> {
        let sp = species_of(k);
        self.sources().into_iter().filter_map(|g| g.species.get(&sp).map(|s| (g, s))).collect()
    }

    /// A form's types and stats: read from the game, else the official ones.
    fn form_facts(&self, k: u32) -> Option<((u8, u8), [u8; 6])> {
        let c = self.form_card(k)?;
        let game = c.facts.and_then(|f| Some((f.types?, f.stats?)));
        let sp = species_of(k);
        game.or_else(|| {
            let (t, s) = crate::bank::convert::form_facts(u16::try_from(sp).ok().filter(|_| sp < FAKEMON)?, c.index.try_into().ok()?)?;
            Some((t, [s[0], s[1], s[2], s[4], s[5], s[3]]))
        })
    }

    fn types(&self, k: u32) -> Option<(u8, u8)> {
        if form_of(k) != 0 {
            return self.form_facts(k).map(|f| f.0);
        }
        let own = self.in_games(k).into_iter().find_map(|(_, s)| s.types);
        let builtin = (k < FAKEMON).then(|| crate::bank::convert::types(k as u16)).flatten();
        if self.which.is_some() { own.or(builtin) } else { builtin.or(own) }
    }

    fn stats(&self, k: u32) -> Option<[u8; 6]> {
        if form_of(k) != 0 {
            return self.form_facts(k).map(|f| f.1);
        }
        let own = self.in_games(k).into_iter().find_map(|(_, s)| s.stats);
        let builtin = (k < FAKEMON).then(|| dexdata::base_stats(k as u16)).flatten();
        if self.which.is_some() { own.or(builtin) } else { builtin.or(own) }
    }

    /// The game tabs for an entry: (game, entry, learnset), games with either. A form's
    /// have only its own entry, where the game has one (its moves aren't known).
    fn tabs(&self, k: u32) -> Vec<(&str, Option<&str>, &[(u8, String)])> {
        let f = form_of(k);
        self.in_games(k)
            .into_iter()
            .map(|(g, s)| match f {
                0 => (g.title.as_str(), s.entry.as_deref(), s.learnset.as_slice()),
                f => (g.title.as_str(), s.forms.iter().find(|x| x.index == f).and_then(|x| x.entry.as_deref()), &[][..]),
            })
            .filter(|t| t.1.is_some() || !t.2.is_empty())
            .collect()
    }

    fn cur(&self) -> Option<u32> {
        self.shown.get(self.sel).copied()
    }

    fn chips(&self) -> Vec<Chip> {
        let mut v = vec![Chip::Search];
        if !self.hack_games().is_empty() {
            v.push(Chip::Dex);
        }
        if self.which.is_none() {
            v.extend([Chip::Games, Chip::Type, Chip::Gen, Chip::Gender]);
        } else {
            v.push(Chip::Type);
        }
        v.extend([Chip::Caught, Chip::Shiny, Chip::Grey]);
        if self.filtering() {
            v.push(Chip::Clear);
        }
        v
    }

    fn options(&self, c: Chip) -> Vec<String> {
        match c {
            Chip::Type => std::iter::once("Any".to_string()).chain(TYPES.iter().map(|t| t.to_string())).collect(),
            Chip::Gender => GENDERS.iter().map(|s| s.to_string()).collect(),
            Chip::Gen => std::iter::once("Any".to_string()).chain((1..=9).map(|g| format!("Generation {g}"))).collect(),
            Chip::Caught => vec!["Any".into(), "Caught".into(), "Not caught".into()],
            Chip::Dex => std::iter::once("Main Dex (official)".to_string())
                .chain(self.hack_games().iter().map(|g| format!("{} Dex{}", g.title, if g.differs.is_some() { "  (own facts)" } else { "" })))
                .collect(),
            Chip::Games => self
                .game_choices()
                .iter()
                .map(|t| match self.conflict(t) {
                    Some(_) => format!("✕  {t} (own Dex only)"),
                    None => format!("{}  {}", if self.counted(t) { "✓" } else { "  " }, t),
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    fn picked(&self, c: Chip) -> usize {
        self.pick.get(&c).copied().unwrap_or(0)
    }

    fn filtering(&self) -> bool {
        !self.query.is_empty() || self.shiny_only || [Chip::Type, Chip::Gender, Chip::Gen, Chip::Caught].iter().any(|&c| self.picked(c) != 0)
    }

    fn refilter(&mut self) {
        let keep = self.cur();
        let dex = crate::bank::dex::dex();
        let q = crate::bank::dex::ident(&self.query);
        let keys = self.all_keys();
        self.total = keys.len();
        self.shown = keys
            .into_iter()
            .filter(|&k| {
                let own = self.owned.get(&k).map(|v| v.as_slice()).unwrap_or(&[]);
                if !q.is_empty() && !crate::bank::dex::ident(&self.name(k)).contains(&q) && species_of(k).to_string() != q && self.number(k).is_none_or(|n| n.trim_start_matches('0') != q) {
                    return false;
                }
                if let Some(t) = self.picked(Chip::Type).checked_sub(1) {
                    if !self.types(k).is_some_and(|(a, b)| a as usize == t || b as usize == t) {
                        return false;
                    }
                }
                if self.picked(Chip::Gender) > 0 {
                    let sp = species_of(k);
                    let Some(r) = (sp < FAKEMON).then(|| dex.species.get(&(sp as u16)).map(|s| s.gender_rate)).flatten() else { return false };
                    let ok = match self.picked(Chip::Gender) {
                        1 => (1..=7).contains(&r),
                        2 => r == 0,
                        3 => r == 8,
                        _ => r < 0,
                    };
                    if !ok {
                        return false;
                    }
                }
                if self.shiny_only && !own.iter().any(|e| e.2 > 0) {
                    return false;
                }
                if self.picked(Chip::Gen) > 0 && generation(k).map(|g| g as usize) != Some(self.picked(Chip::Gen)) {
                    return false;
                }
                match self.picked(Chip::Caught) {
                    1 => !own.is_empty(),
                    2 => own.is_empty(),
                    _ => true,
                }
            })
            .collect();
        self.sel = keep.and_then(|n| self.shown.iter().position(|&x| x == n)).unwrap_or(0).min(self.shown.len().saturating_sub(1));
        self.reset_details();
    }

    fn reset_details(&mut self) {
        self.panel_scroll = 0.0;
        self.card = false;
        self.moves_scroll = 0;
        self.found_tab = 0;
        self.found_scroll = 0;
        self.found_first = 0;
        self.found_since = Instant::now();
        let n = self.cur().map(|k| self.tabs(k).len()).unwrap_or(0);
        self.tab = self.tab.min(n.saturating_sub(1));
    }

    // ---- input ------------------------------------------------------------------

    /// Triggers turn a page, once per pull.
    pub fn trigger(&mut self, ev: &Event) -> Option<In> {
        if let Event::ControllerAxisMotion { axis, value, .. } = ev {
            let side = match axis {
                sdl2::controller::Axis::TriggerLeft => 0,
                sdl2::controller::Axis::TriggerRight => 1,
                _ => return None,
            };
            let down = *value > 16000;
            let was = self.trig[side];
            self.trig[side] = if down { true } else if *value < 8000 { false } else { was };
            if down && !was {
                return Some(if side == 0 { In::PageUp } else { In::PageDown });
            }
        }
        None
    }

    pub fn input(&mut self, i: In) -> Act {
        if let Some(p) = &mut self.popup {
            match i {
                In::Up => p.nav(true, false),
                In::Down => p.nav(false, true),
                In::Left => { p.side(false); }
                In::Right => { p.side(true); }
                In::Accept => {
                    let (ci, k) = (p.owner, p.sel);
                    self.choose(ci, k);
                }
                In::Back | In::Filters => self.popup = None,
                _ => {}
            }
            return Act::None;
        }
        // The move info card: Up / Down show the previous / next move; A, B or X close it.
        if self.card {
            let n = self.cur().map(|k| self.moves_for(k).1.len()).unwrap_or(0);
            match i {
                In::Up => self.moves_scroll = self.moves_scroll.saturating_sub(1),
                In::Down => self.moves_scroll = (self.moves_scroll + 1).min(n.saturating_sub(1)),
                In::Accept | In::Back | In::Expand => self.card = false,
                _ => {}
            }
            self.follow = true;
            return Act::None;
        }
        self.follow = true;
        let n = self.shown.len();
        match i {
            In::Shiny => {
                self.shiny = !self.shiny;
                return Act::None;
            }
            In::Search => {
                if let Some(ci) = self.chips().iter().position(|&c| c == Chip::Search) {
                    self.focus = Focus::Bar(ci);
                }
                self.typing = true;
                return Act::None;
            }
            In::Filters => {
                self.focus = if matches!(self.focus, Focus::Bar(_)) { Focus::Grid } else { Focus::Bar(0) };
                self.expanded = false;
                return Act::None;
            }
            In::Expand => {
                self.expanded = !self.expanded;
                self.focus = if self.expanded { Focus::Detail(0) } else { Focus::Grid };
                self.panel_scroll = 0.0;
                return Act::None;
            }
            In::TabPrev | In::TabNext => {
                let t = self.cur().map(|k| self.tabs(k).len()).unwrap_or(0);
                if t > 0 {
                    self.tab = if i == In::TabPrev { (self.tab + t - 1) % t } else { (self.tab + 1) % t };
                    self.moves_scroll = 0;
                }
                return Act::None;
            }
            In::PageUp | In::PageDown => {
                // The same spot on the previous / next page (the last one may be short).
                let page = self.page_size();
                let pages = n.div_ceil(page).max(1);
                let (p, at) = (self.sel / page, self.sel % page);
                let to = if i == In::PageUp { p.saturating_sub(1) } else { (p + 1).min(pages - 1) };
                self.sel = (to * page + at).min(n.saturating_sub(1));
                if !self.expanded {
                    self.focus = Focus::Grid;
                }
                self.reset_details();
                return Act::None;
            }
            _ => {}
        }
        match self.focus {
            Focus::Bar(c) => {
                let chips = self.chips();
                match i {
                    In::Left => self.focus = Focus::Bar(c.saturating_sub(1)),
                    In::Right => self.focus = Focus::Bar((c + 1).min(chips.len() - 1)),
                    In::Down | In::Back => self.focus = Focus::Grid,
                    In::Accept => self.press_chip(c),
                    _ => {}
                }
            }
            Focus::Detail(row) => {
                let moves = self.cur().map(|k| self.moves_for(k).1.len()).unwrap_or(0);
                match (i, row) {
                    (In::Back, _) => {
                        self.expanded = false;
                        self.focus = Focus::Grid;
                    }
                    (In::Left | In::Right, 6) => {
                        let n = self.cur().map(|k| self.line_of(k).iter().map(|s| s.len()).sum::<usize>()).unwrap_or(0).max(1);
                        self.stage = if i == In::Left { (self.stage + n - 1) % n } else { (self.stage + 1) % n };
                    }
                    (In::Up, 6) => self.focus = Focus::Detail(5),
                    (In::Down, 6) => self.focus = Focus::Detail(0),
                    (In::Accept, 6) => self.go_to_stage(self.stage),
                    (In::Left | In::Right, 0) => return self.input(if i == In::Left { In::TabPrev } else { In::TabNext }),
                    // Found In's tabs: Left / Right pick a game, Up / Down scroll its places.
                    (In::Left | In::Right, 3) => {
                        let (n, _) = self.found_lines;
                        if n > 0 {
                            self.found_tab = if i == In::Left { (self.found_tab + n - 1) % n } else { (self.found_tab + 1) % n };
                            self.found_since = Instant::now();
                            self.found_scroll = 0;
                        }
                    }
                    (In::Left | In::Right, _) => {
                        let n = n.max(1);
                        self.sel = if i == In::Left { (self.sel + n - 1) % n } else { (self.sel + 1) % n };
                        self.reset_details();
                    }
                    // Past the last row: scroll the page on.
                    (In::Down, 3) => {
                        self.panel_scroll += 80.0;
                        self.follow = false;
                    }
                    (In::Up, 3) if self.found_scroll > 0 => self.found_scroll -= 1,
                    (In::Up, 3) => self.focus = Focus::Detail(if self.moves_open && moves > 0 { 2 } else { 1 }),
                    (In::Down, 0) => self.focus = Focus::Detail(1),
                    (In::Down, 1) if self.moves_open && moves > 0 => self.focus = Focus::Detail(2),
                    (In::Down, 1) => self.focus = Focus::Detail(3),
                    (In::Down, 2) if self.moves_scroll + 1 >= moves => self.focus = Focus::Detail(3),
                    (In::Down, 2) => self.moves_scroll = (self.moves_scroll + 1).min(moves.saturating_sub(1)),
                    (In::Up, 2) if self.moves_scroll == 0 => self.focus = Focus::Detail(1),
                    (In::Up, 2) => self.moves_scroll -= 1,
                    (In::Up, 1) => self.focus = Focus::Detail(0),
                    // The evolution header sits above the tabs.
                    (In::Up, 0) => {
                        if self.cur().is_some_and(|k| !self.line_of(k).is_empty()) {
                            self.stage = self.my_stage();
                            self.focus = Focus::Detail(if self.evos_open { 6 } else { 5 });
                        }
                    }
                    (In::Down, 5) if self.evos_open => {
                        self.stage = self.my_stage();
                        self.focus = Focus::Detail(6);
                    }
                    (In::Down, 5) => self.focus = Focus::Detail(0),
                    (In::Accept, 1) => self.moves_open = !self.moves_open,
                    (In::Accept, 5) => self.fold_evos(),
                    (In::Accept, 2) if moves > 0 => self.card = true,
                    (In::Accept, _) => return self.show_in_bank(),
                    _ => {}
                }
            }
            Focus::Grid => {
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
                self.reset_details();
            }
        }
        Act::None
    }

    /// Opens or folds the evolution section, kept in settings.
    fn fold_evos(&mut self) {
        let mut st = crate::settings::get();
        self.evos_open = !self.evos_open;
        st.dex_evos_open = self.evos_open;
        crate::settings::save(&st);
    }

    /// Species `k`'s megas and regional forms in the Dex shown, each with an entry. The
    /// main Dex: every one. A game's own Dex: the game's forms (by its data) that are
    /// megas or regional or have their own types or stats, else the official ones its
    /// generation can have, so a Gen 3 hack has none.
    fn forms_of(&self, k: u32) -> Vec<FormCard> {
        let key = (self.which.clone(), k);
        if let Some(v) = self.form_cache.borrow().get(&key) {
            return v.clone();
        }
        let v = self.forms_now(k);
        self.form_cache.borrow_mut().insert(key, v.clone());
        v
    }

    fn forms_now(&self, k: u32) -> Vec<FormCard> {
        let official = || -> Vec<FormCard> {
            if k >= FAKEMON || form_of(k) != 0 {
                return Vec::new();
            }
            crate::sprites::official_forms(k as u16).into_iter().map(|(index, label)| FormCard { index: index as u16, label, facts: None }).collect()
        };
        let Some(t) = &self.which else { return official() };
        let Some(g) = self.game(t) else { return Vec::new() };
        let Some(s) = g.species.get(&k) else { return Vec::new() };
        if !g.species.values().any(|s| !s.forms.is_empty()) {
            let top = g.species.keys().copied().filter(|&n| n < FAKEMON).max().unwrap_or(0) as u16;
            return official().into_iter().filter(|c| form_fits(&c.label, top)).collect();
        }
        s.forms
            .iter()
            .map(|f| FormCard { index: f.index, label: form_label(&f.name, &s.name, f.index), facts: Some(f.clone()) })
            .filter(|c| c.index != 0 && (form_gen(&c.label).is_some() || c.facts.as_ref().is_some_and(|f| f.types != s.types || f.stats != s.stats)))
            .collect()
    }

    /// Entry `k`'s evolution line as entries (a regional form's runs through its
    /// region's forms), each with how it evolves. Official facts, so not for a hack's or
    /// fan game's own Dex; forms this Dex doesn't have are left out.
    fn line_of(&self, k: u32) -> Vec<Vec<(u32, Option<&'static str>)>> {
        let sp = species_of(k);
        if sp >= FAKEMON || !self.which.as_deref().is_none_or(|t| self.is_official(t)) {
            return Vec::new();
        }
        let region = self.form_card(k).and_then(|c| c.label.split_whitespace().next().filter(|w| matches!(*w, "Alolan" | "Galarian" | "Hisuian" | "Paldean")).map(str::to_string));
        let mut line = Vec::new();
        for stage in dexdata::evolution_line(sp as u16, region.as_deref()) {
            let keys: Vec<(u32, Option<&'static str>)> = stage
                .into_iter()
                .filter_map(|e| {
                    let Some(r) = e.region else { return Some((e.species as u32, e.how)) };
                    let c = self.forms_of(e.species as u32).into_iter().find(|c| c.label.split_whitespace().next() == Some(r))?;
                    Some((with_form(e.species as u32, c.index), e.how))
                })
                .collect();
            if keys.is_empty() {
                break;
            }
            line.push(keys);
        }
        if line.len() < 2 {
            line.clear();
        }
        line
    }

    /// Where the entry shown sits in its evolution line.
    fn my_stage(&self) -> usize {
        let Some(k) = self.cur() else { return 0 };
        self.line_of(k).iter().flatten().position(|s| s.0 == k).unwrap_or(0)
    }

    /// Shows the entry of the evolution line's stage `i` (clearing the search and filters
    /// when they hide it).
    fn go_to_stage(&mut self, i: usize) {
        let Some(k) = self.cur() else { return };
        let Some(sp) = self.line_of(k).iter().flatten().nth(i).map(|s| s.0) else { return };
        if sp == k {
            return;
        }
        if !self.shown.contains(&sp) {
            self.query.clear();
            self.pick.clear();
            self.shiny_only = false;
            self.refilter();
            self.toast = Some("Search and filters cleared to show it".into());
        }
        if let Some(p) = self.shown.iter().position(|&x| x == sp) {
            self.sel = p;
            self.reset_details();
            self.stage = i;
        }
    }

    /// Pokémon per grid page.
    fn page_size(&self) -> usize {
        (self.rows_visible * self.cols).max(1)
    }

    fn choose(&mut self, ci: usize, k: usize) {
        let Some(&c) = self.chips().get(ci) else { return };
        match c {
            Chip::Dex => {
                self.popup = None;
                let hacks: Vec<String> = self.hack_games().iter().map(|g| g.title.clone()).collect();
                self.which = k.checked_sub(1).and_then(|i| hacks.get(i).cloned());
                self.pick.clear();
                self.shiny_only = false;
                self.query.clear();
                self.sel = 0;
                self.tab = 0;
                self.focus = Focus::Bar(self.chips().iter().position(|&c| c == Chip::Dex).unwrap_or(0));
                self.rebuild();
            }
            Chip::Games => {
                // Ticks stay open so several can be changed.
                let opts = self.game_choices();
                if let Some(why) = opts.get(k).and_then(|t| self.conflict(t).map(|w| (t, w))).map(|(t, w)| format!("{t}: {w}, so it has only its own Dex")) {
                    self.toast = Some(why);
                } else if let Some(t) = opts.get(k) {
                    let on = self.counted(t);
                    let official = t != "Lantern Bank" && self.is_official(t);
                    let list = if official { &mut self.exclude } else { &mut self.include };
                    // Official: ticked = not in `exclude`; others: ticked = in `include`.
                    if on == official {
                        list.push(t.clone());
                    } else {
                        list.retain(|x| x != t);
                    }
                    let mut s = crate::settings::get();
                    s.dex_include = self.include.clone();
                    s.dex_exclude = self.exclude.clone();
                    crate::settings::save(&s);
                    self.rebuild();
                    let opts = self.options(Chip::Games);
                    if let Some(p) = &mut self.popup {
                        p.options = opts;
                        p.sel = k;
                    }
                }
            }
            _ => {
                self.popup = None;
                self.pick.insert(c, k);
                self.refilter();
            }
        }
    }

    fn press_chip(&mut self, ci: usize) {
        self.focus = Focus::Bar(ci);
        let Some(&c) = self.chips().get(ci) else { return };
        match c {
            Chip::Search => self.typing = true,
            Chip::Shiny => {
                self.shiny_only = !self.shiny_only;
                self.refilter();
            }
            Chip::Grey => {
                self.grey = !self.grey;
                let mut s = crate::settings::get();
                s.dex_grey = self.grey;
                crate::settings::save(&s);
            }
            Chip::Clear => {
                self.query.clear();
                self.pick.clear();
                self.shiny_only = false;
                self.focus = Focus::Bar(0);
                self.refilter();
            }
            _ => {
                let cur = match c {
                    Chip::Dex => self.which.as_ref().and_then(|t| self.hack_games().iter().position(|g| &g.title == t)).map(|i| i + 1).unwrap_or(0),
                    Chip::Games => 0,
                    _ => self.picked(c),
                };
                let mut p = Popup::new(ci, self.options(c), cur);
                p.w = 300.0;
                match c {
                    Chip::Games => p.title = Some("Counted in the Main Dex (A to Tick or Untick)".into()),
                    Chip::Type => p.colors = std::iter::once(None).chain(TYPE_COLORS.iter().map(|&(r, g, b)| Some(lift(rgba(r, g, b, 255))))).collect(),
                    _ => {}
                }
                self.popup = Some(p);
            }
        }
    }

    fn show_in_bank(&mut self) -> Act {
        let Some(k) = self.cur() else { return Act::None };
        if self.owned.get(&k).is_none_or(|o| o.is_empty()) {
            self.toast = Some("None in your saves right now".into());
            return Act::None;
        }
        Act::Show(self.name(k))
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

    /// A click on a cell (true when it was already selected), chip, tab or the panel.
    pub fn click(&mut self, list: u8, i: usize) -> bool {
        match list {
            GRID => {
                self.focus = Focus::Grid;
                let again = self.sel == i;
                self.sel = i.min(self.shown.len().saturating_sub(1));
                self.reset_details();
                again
            }
            BAR => {
                self.popup = None;
                self.press_chip(i);
                false
            }
            TABS => {
                self.tab = i;
                self.moves_scroll = 0;
                false
            }
            FOUND => {
                if self.found_tab != i {
                    self.found_tab = i;
                    self.found_since = Instant::now();
                    self.found_scroll = 0;
                }
                if self.expanded {
                    self.focus = Focus::Detail(3);
                }
                false
            }
            MOVE_ROW => {
                self.moves_scroll = i;
                self.focus = Focus::Detail(2);
                self.card = true;
                false
            }
            EVO_STAGE => {
                self.go_to_stage(i);
                if self.expanded {
                    self.focus = Focus::Detail(6);
                }
                false
            }
            EVOS => {
                self.fold_evos();
                if self.expanded {
                    self.focus = Focus::Detail(5);
                }
                false
            }
            MOVES => {
                self.moves_open = !self.moves_open;
                if !self.expanded && self.moves_open {
                    self.expanded = true;
                }
                self.focus = Focus::Detail(if self.moves_open { 2 } else { 1 });
                false
            }
            // The panel opens out when clicked; opened out, only its Less button (1)
            // closes it.
            PANEL if i == 1 || !self.expanded => {
                self.expanded = !self.expanded;
                self.focus = if self.expanded { Focus::Detail(0) } else { Focus::Grid };
                self.panel_scroll = 0.0;
                false
            }
            _ => false,
        }
    }

    /// The mouse wheel at logical x: scrolls the details under the pointer (or opened
    /// out), else the grid a row at a time.
    pub fn wheel(&mut self, x: f32, down: bool) {
        if self.card || self.popup.is_some() {
            return;
        }
        if self.expanded || x >= self.panel_x {
            self.panel_scroll = (self.panel_scroll + if down { 70.0 } else { -70.0 }).max(0.0);
            self.follow = false;
        } else {
            self.input(if down { In::Down } else { In::Up });
        }
    }

    /// The generation of a game (for its moves' numbers and text); 0 when unknown.
    fn game_gen(&self, title: &str) -> u8 {
        match self.lib.games.iter().find(|g| g.title == title).map(|g| g.system.as_str()) {
            Some("gba") => 3,
            Some("nds") if self.game(title).is_some_and(|g| g.species.keys().any(|&k| (494..=649).contains(&k))) => 5,
            Some("nds") => 4,
            Some("3ds") => self.lib.games.iter().find(|g| g.title == title).and_then(crate::routes::base_version).and_then(crate::official::game).map_or(6, |g| g.gen),
            _ => 0,
        }
    }

    pub fn popup_click(&mut self, i: usize) {
        if let Some(p) = &mut self.popup {
            p.sel = i.min(p.options.len().saturating_sub(1));
            self.input(In::Accept);
        }
    }

    // ---- drawing ------------------------------------------------------------------

    /// The game a species' sprite is looked up for: the Dex's game, else the first save
    /// holding one.
    fn sprite_title(&self, k: u32) -> String {
        match &self.which {
            Some(t) => t.clone(),
            None => self.owned.get(&k).and_then(|o| o.first()).map(|e| self.saves[e.0].title.clone()).unwrap_or_default(),
        }
    }

    fn sprite_path(&self, k: u32, shiny: bool) -> Option<std::path::PathBuf> {
        let title = self.sprite_title(k);
        let sp = species_of(k);
        let form = form_of(k).min(255) as u8;
        let want = crate::sprites::Want { national: (sp < FAKEMON).then_some(sp as u16), species: self.name(sp), shiny, form, female: false, gen: 0 };
        // A form's picture: the game's own first (Essentials games), else PokéSprite's.
        let own_form = (form != 0).then(|| self.which.as_ref().and_then(|t| crate::sprites::game_form_picture(&self.lib, t, &want))).flatten();
        match &self.which {
            _ if own_form.is_some() => own_form,
            Some(_) => crate::sprites::find(&self.lib, &title, &want),
            None => crate::sprites::find_official(&self.lib, &title, &want),
        }
    }

    /// One sprite (colour or greyed out, shiny or not) fitted in a `size` square.
    #[allow(clippy::too_many_arguments)]
    fn sprite(&mut self, gfx: &mut Gfx, k: u32, shiny: bool, grey: bool, x: f32, y: f32, size: f32, alpha: u8) -> bool {
        let Some(path) = self.sprite_path(k, shiny) else { return false };
        let key = (path.clone(), grey, size as u32);
        if !self.tex.contains_key(&key) && !crate::bank_ui::decode_allowed() {
            return false; // decoded over the next frames
        }
        let tex = self.tex.entry(key).or_insert_with(|| sprite_texture(gfx, &path, size, grey));
        let Some((t, w, h)) = tex else { return false };
        draw_sprite_at(gfx, t, *w, *h, x, y, size, alpha);
        true
    }

    pub fn draw(&mut self, gfx: &mut Gfx, dt: f32, xbox: bool) {
        self.xbox = xbox;
        // New or changed games read in the background: pick them up (the Bank hands
        // over re-read saves through set_saves).
        if self.games_checked.elapsed().as_millis() > 800 {
            self.games_checked = Instant::now();
            let g = dexdata::games();
            if g.len() != self.games.len() || g.iter().zip(&self.games).any(|(a, b)| !Arc::ptr_eq(a, b)) {
                self.games = g;
                self.form_cache.borrow_mut().clear();
                self.rebuild();
            }
        }
        if self.refreshed.elapsed().as_secs() >= 4 {
            self.refreshed = Instant::now();
            dexdata::warm(&self.lib);
        }
        self.turn += ((self.shiny as u8 as f32) - self.turn) * (1.0 - (-dt * 9.0).exp());
        let lw = gfx.lw();
        let th = theme();
        let m = 100.0;
        let caught = self.owned.len();
        let total = self.total;
        let title = match &self.which {
            Some(t) => format!("BANK · {} DEX", t.to_uppercase()),
            None => {
                let n = self.game_choices().iter().filter(|t| self.counted(t)).count();
                format!("BANK · DEX · {n} GAME{} COUNTED", if n == 1 { "" } else { "S" })
            }
        };
        gfx.text(&title, 20.0, true, m, 50.0, rgba(255, 255, 255, 170), Align::Left);
        let heading = if self.filtering() { format!("{} match · {caught} of {total} caught", self.shown.len()) } else { format!("{caught} of {total} caught") };
        gfx.text(&heading, 36.0, true, m, 80.0, WHITE, Align::Left);

        // Filter chips: plain; filled when set, white when focused.
        let panel_w = if self.expanded { lw - 2.0 * m } else { (lw * 0.3).clamp(440.0, 580.0) };
        // View jumps to the chips.
        let mut cx = m + crate::button_chip(gfx, "View", "", m, 142.0, 18.0, xbox, None) + 14.0;
        let cy = 140.0;
        let mut popup_at = None;
        for (ci, c) in self.chips().into_iter().enumerate() {
            let value = match c {
                Chip::Search if self.typing => format!("Search: {}▏", self.query),
                Chip::Search if !self.query.is_empty() => format!("Search: {}", self.query),
                Chip::Search | Chip::Clear | Chip::Shiny | Chip::Grey => c.label().to_string(),
                Chip::Dex => match &self.which {
                    Some(t) => format!("{t} ▾"),
                    None => "Main Dex ▾".into(),
                },
                Chip::Games => {
                    let all = self.game_choices();
                    let on = all.iter().filter(|t| self.counted(t)).count();
                    let default = self.include.iter().all(|t| !all.contains(t)) && self.exclude.iter().all(|t| !all.contains(t));
                    if default { "Games: official ▾".into() } else { format!("Games: {on} of {} ▾", all.len()) }
                }
                _ if self.picked(c) > 0 => format!("{} ▾", self.options(c).get(self.picked(c)).cloned().unwrap_or_default()),
                _ => format!("{} ▾", c.label()),
            };
            let w = gfx.measure(&value, 17.0, true).0 + 30.0;
            let on = self.focus == Focus::Bar(ci);
            let active = match c {
                Chip::Search => !self.query.is_empty(),
                Chip::Dex => self.which.is_some(),
                Chip::Shiny => self.shiny_only,
                Chip::Grey => self.grey,
                Chip::Games | Chip::Clear => false,
                _ => self.picked(c) > 0,
            };
            let (fill, tc) = if on {
                (WHITE, INK)
            } else if active {
                (lighten(th.panel, 55), WHITE)
            } else {
                (th.panel, rgba(255, 255, 255, 200))
            };
            gfx.pill(cx, cy, w, 34.0, fill);
            gfx.text(&value, 17.0, true, cx + 15.0, cy + 7.0, tc, Align::Left);
            gfx.hit(cx, cy, w, 34.0, Hit::Item(BAR, ci));
            if c == Chip::Search && self.typing {
                gfx.field = Some((cx, cy, w, 34.0));
            }
            if self.popup.as_ref().is_some_and(|p| p.owner == ci) {
                popup_at = Some((cx, cy + 42.0));
            }
            cx += w + 10.0;
        }

        // The grid, a page at a time (hidden while the details are opened out).
        let top: f32 = 200.0;
        let gw = lw - 2.0 * m - panel_w - 32.0;
        let gh = 1080.0 - top - 130.0;
        let cols = ((gw / 100.0).floor() as usize).max(1);
        let rows = ((gh / 100.0).floor() as usize).max(1);
        let (cw, ch) = (gw / cols as f32, gh / rows as f32);
        self.cols = cols;
        self.rows_visible = rows;
        if !self.expanded {
            let page = self.page_size();
            let pages = self.shown.len().div_ceil(page).max(1);
            let p = self.sel / page;
            let first = p * page;
            let last = (first + page).min(self.shown.len());
            let tile = (cw.min(ch) - 8.0).max(40.0);
            for i in first..last {
                let k = self.shown[i];
                let at = i - first;
                let x = m + (at % cols) as f32 * cw;
                let y = top + (at / cols) as f32 * ch;
                let have = self.owned.contains_key(&k);
                let sel = i == self.sel && self.focus == Focus::Grid;
                if sel {
                    crate::rounded_rect(gfx, x, y, cw - 8.0, ch - 8.0, 14.0, WHITE);
                } else if i == self.sel {
                    crate::rounded_rect(gfx, x, y, cw - 8.0, ch - 8.0, 14.0, lighten(th.panel, 40));
                } else if have {
                    crate::rounded_rect(gfx, x, y, cw - 8.0, ch - 8.0, 14.0, th.panel);
                }
                gfx.hit(x, y, cw - 8.0, ch - 8.0, Hit::Item(GRID, i));
                // With the shiny filter on, shinies everywhere; else the selected one turns.
                let shiny = self.shiny_only || (self.shiny && i == self.sel);
                let nc = if sel { rgba(12, 14, 20, 200) } else { rgba(255, 255, 255, if have { 170 } else { 70 }) };
                let label = self.number(k).unwrap_or_else(|| self.name(k).chars().take(10).collect());
                gfx.text(&label, 12.0, true, x + 7.0, y + 4.0, nc, Align::Left);
                let s = (tile - 20.0).max(32.0);
                if !self.sprite(gfx, k, shiny, self.grey && !have, x + (cw - 8.0 - s) / 2.0, y + (ch - 8.0 - s) / 2.0 + 4.0, s, 255) {
                    gfx.text("?", 28.0, true, x + (cw - 8.0) / 2.0, y + (ch - 8.0) / 2.0 - 16.0, rgba(255, 255, 255, if sel { 0 } else { 60 }), Align::Center);
                }
                if sel {
                    crate::deco::selection(gfx, x, y, cw - 8.0, ch - 8.0, 14.0);
                }
            }
            // Page n of N, with a dot per page (a few around this one when there are many).
            if pages > 1 {
                let py = top + rows as f32 * ch + 8.0;
                let t = format!("Page {} of {pages}", p + 1);
                gfx.text(&t, 16.0, true, m, py, rgba(255, 255, 255, 170), Align::Left);
                let dots = pages.min(25);
                let start = p.saturating_sub(dots / 2).min(pages - dots);
                let mut dx = m + gfx.measure(&t, 16.0, true).0 + 20.0;
                for d in start..start + dots {
                    let on = d == p;
                    let r = if on { 22.0 } else { 8.0 };
                    gfx.pill(dx, py + 6.0, r, 8.0, rgba(255, 255, 255, if on { 230 } else { 60 }));
                    dx += r + 6.0;
                }
                dx += 14.0;
                dx += crate::button_chip(gfx, "LT", "", dx, py - 4.0, 15.0, xbox, None) + 8.0;
                crate::button_chip(gfx, "RT", "", dx, py - 4.0, 15.0, xbox, None);
            }
            if self.shown.is_empty() {
                let t = if dexdata::reading() && self.which.is_some() { "Reading this game…" } else { "Nothing matches. Change the filters, or Clear them." };
                gfx.text(t, 22.0, false, m, top + 20.0, rgba(255, 255, 255, 150), Align::Left);
            }
        }

        // Details.
        let px = lw - m - panel_w;
        let ph = 1080.0 - top - 96.0;
        self.panel_x = px;
        crate::rounded_rect(gfx, px, top - 8.0, panel_w, ph, 18.0, th.panel);
        gfx.hit(px, top - 8.0, panel_w, ph, Hit::Item(PANEL, 0));
        if let Some(k) = self.cur() {
            let clip = gfx.r(px, top - 8.0, panel_w, ph);
            gfx.canvas.set_clip_rect(Some(clip));
            let max = (self.panel_h - ph + 40.0).max(0.0);
            self.panel_scroll = self.panel_scroll.clamp(0.0, max);
            let y0 = top + 12.0 - self.panel_scroll;
            let hits = gfx.hits.len();
            self.focus_span = None;
            let used = self.details(gfx, k, px + 24.0, y0, panel_w - 48.0);
            self.panel_h = used - y0;
            gfx.canvas.set_clip_rect(None);
            // Only what's in view can be clicked.
            let mut kept: Vec<_> = gfx.hits.drain(hits..).filter_map(|(r, h)| r.intersection(clip).map(|r| (r, h))).collect();
            gfx.hits.append(&mut kept);
            // Keep what has the focus in view.
            let (vt, vb) = (top + 4.0, top - 8.0 + ph - 16.0);
            if let (true, Some((a, b))) = (self.follow, self.focus_span) {
                if a < vt {
                    self.panel_scroll = (self.panel_scroll - (vt - a)).max(0.0);
                } else if b > vb {
                    self.panel_scroll += (b - vb).min(a - vt);
                }
            }
            if self.panel_h > ph - 40.0 {
                let total = (self.panel_h + 40.0) as usize;
                scroll_bar(gfx, px + panel_w - 10.0, top + 4.0, ph - 24.0, self.panel_scroll, total, ph as usize);
            }
        }

        if let (Some(p), Some((x, y))) = (&mut self.popup, popup_at) {
            p.x = x;
            p.y = y;
        }
        if let Some(p) = &self.popup {
            p.draw(gfx);
        }
        // The move info card, over everything.
        let card = if self.card {
            self.cur().and_then(|k| {
                let (g, moves) = self.moves_for(k);
                let (g, name) = (g.to_string(), moves.get(self.moves_scroll)?.1.clone());
                let info = crate::move_card::for_game(&name, &g, self.game_gen(&g));
                if info.is_none() {
                    self.toast = Some(format!("Lantern has no data for {name}"));
                }
                info.map(|i| (i, g.replace("Pokémon ", "")))
            })
        } else {
            None
        };
        self.card = card.is_some();
        if let Some((info, g)) = &card {
            crate::move_card::draw(gfx, info, Some(g), xbox);
            crate::hints(gfx, &[("↕", "Other moves"), ("B", "Close")], xbox);
            return;
        }
        let caught = self.cur().is_some_and(|k| self.owned.contains_key(&k));
        let mut h: Vec<(&str, &str)> = Vec::new();
        if self.popup.is_some() {
            h.extend([("A", "Choose"), ("B", "Close")]);
        } else if let Focus::Bar(_) = self.focus {
            h.extend([("A", "Open"), ("B", "Back")]);
        } else {
            let a = match self.focus {
                Focus::Detail(1) => Some(if self.moves_open { "Hide moves" } else { "Show moves" }),
                Focus::Detail(2) => Some("Move info"),
                Focus::Detail(5) => Some(if self.evos_open { "Hide evolution" } else { "Show evolution" }),
                Focus::Detail(6) if self.stage != self.my_stage() => Some("Go to it"),
                _ if caught => Some("Show in Bank"),
                _ => None,
            };
            if let Some(a) = a {
                h.push(("A", a));
            }
            h.push(("B", if self.expanded { "Back" } else { "Close" }));
        }
        crate::hints(gfx, &h, xbox);
    }

    /// The level-up moves to show for a species: (game, moves), from the selected tab's
    /// game, else the first with a list.
    fn moves_for(&self, k: u32) -> (&str, &[(u8, String)]) {
        let tabs = self.tabs(k);
        let pick = tabs.get(self.tab).filter(|t| !t.2.is_empty()).or_else(|| tabs.iter().find(|t| !t.2.is_empty()));
        pick.map(|t| (t.0, t.2)).unwrap_or_default()
    }

    fn move_data(&self, game: &str, name: &str) -> Option<dexdata::Move> {
        self.game(game).and_then(|g| g.moves.get(name).cloned())
    }

    /// The details of species `k` from (x, y), `w` wide. Returns the y it ended at.
    fn details(&mut self, gfx: &mut Gfx, k: u32, x: f32, y: f32, w: f32) -> f32 {
        let th = theme();
        let accent = with_alpha(th.accent, 255);
        let dim = rgba(255, 255, 255, 120);
        let dex = crate::bank::dex::dex();
        let own = self.owned.get(&k).cloned().unwrap_or_default();
        let have = !own.is_empty();
        let have_shiny = own.iter().any(|e| e.2 > 0);
        let full = self.expanded;
        let mut yy = y;
        // Where what has the focus is drawn.
        let mut span = None;

        // Name line.
        let num = self.number(k).map(|n| format!("#{n}")).unwrap_or_else(|| "new".into());
        gfx.text(&num, 16.0, true, x, yy + 10.0, accent, Align::Left);
        let nw = gfx.text(&self.name(k), 30.0, true, x + 64.0, yy, WHITE, Align::Left);
        let mut name_end = x + 64.0 + nw;
        if self.shiny {
            name_end += 12.0 + gfx.text("✦ shiny", 16.0, true, name_end + 12.0, yy + 12.0, rgba(255, 215, 110, 255), Align::Left);
        }
        let more = if full { "Less" } else { "More" };
        let xw = crate::button_chip_width(gfx, "X", more, 16.0, self.xbox);
        crate::button_chip(gfx, "X", more, x + w - xw, yy + 8.0, 16.0, self.xbox, Some(Hit::Item(PANEL, 1)));
        // Left out when a long name reaches it ("In your saves" below says the same).
        let label_w = gfx.measure("not in your saves", 15.0, true).0;
        if !have && name_end + 16.0 <= x + w - xw - 18.0 - label_w {
            gfx.text("not in your saves", 15.0, true, x + w - xw - 18.0, yy + 12.0, dim, Align::Right);
        }
        yy += 48.0;

        // Sprite carousel: the usual and the shiny sprite on a turning ring; the one at
        // the back is smaller and higher. Each is in colour when one like it is in a save
        // (any for the usual one, a shiny for the shiny one). Y turns the ring.
        let size = if full { 170.0 } else { 120.0 };
        let ring = size + 70.0;
        let mut order = [(false, self.turn.abs()), (true, (self.turn - 1.0).abs())];
        // Back one first, then the front one over it.
        order.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (shiny, d) in order {
            let a = d * std::f32::consts::PI;
            let front = (a.cos() + 1.0) / 2.0;
            let s = size * (0.6 + 0.4 * front);
            // Round the ring: the back one sits up and to the right, peeking out.
            let side = if shiny { -1.0 } else { 1.0 };
            let sx = x + (ring - s) / 2.0 - 20.0 + a.sin() * side * 40.0 + 62.0 * (1.0 - front);
            let sy = yy + (size - s) / 2.0 + 6.0 - 30.0 * (1.0 - front);
            let grey = self.grey && if shiny { !have_shiny } else { !have };
            let alpha = (170.0 + 85.0 * front) as u8;
            if !self.sprite(gfx, k, shiny, grey, sx, sy, s, alpha) && front > 0.5 {
                gfx.text("No picture yet", 15.0, false, x + ring / 2.0, yy + size / 2.0 - 10.0, dim, Align::Center);
            }
        }
        let bx = x + ring + 16.0;
        let mut by = yy;
        if let Some((a, b)) = self.types(k) {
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
        if let Some(g) = generation(k) {
            facts(gfx, "GEN", &g.to_string(), &mut by);
        }
        if let Some(s) = (species_of(k) < FAKEMON).then(|| dex.species.get(&(species_of(k) as u16))).flatten() {
            let g = match s.gender_rate {
                r if r < 0 => "Genderless".to_string(),
                0 => "Male only".to_string(),
                8 => "Female only".to_string(),
                r => format!("{}% ♂ · {}% ♀", 100.0 - r as f32 * 12.5, r as f32 * 12.5),
            };
            facts(gfx, "GENDER", &g, &mut by);
            facts(gfx, "GROWTH", GROWTH.get(s.growth).copied().unwrap_or("—"), &mut by);
        }
        // Y turns the sprites.
        crate::button_chip(gfx, "Y", if self.shiny { "Usual colours" } else { "Shiny" }, bx, by + 8.0, 15.0, self.xbox, None);
        by += 38.0;
        yy = (yy + size).max(by) + 14.0;

        let col_w = if full { (w - 40.0) / 2.0 } else { w };
        // The evolution line, a stage at a time, each with how it evolves.
        let line = self.line_of(k);
        if !line.is_empty() {
            let open = self.evos_open;
            let stages = line.iter().map(|s| s.len()).sum::<usize>();
            if let Some(s) = fold_head(gfx, &format!("EVOLUTION ({stages})"), open, self.focus == Focus::Detail(5), Hit::Item(EVOS, 0), x, yy, col_w) {
                span = Some(s);
            }
            yy += 26.0;
        }
        if !line.is_empty() && self.evos_open {
            let (fs, tw, gap) = (56.0, 116.0, 26.0);
            // Opened out, it keeps to the left column.
            let right = x + col_w;
            let lines_max = if full { 6 } else { 3 };
            let mut tx = x;
            let mut row_h: f32 = 0.0;
            let mut flat = 0;
            for (si, stage) in line.iter().enumerate() {
                for (i, &(sp, how)) in stage.iter().enumerate() {
                    let lead = if i == 0 && si > 0 { gap } else { 0.0 };
                    if tx + lead + tw > right && tx > x {
                        tx = x;
                        yy += row_h + 10.0;
                        row_h = 0.0;
                    }
                    if i == 0 && si > 0 {
                        gfx.text("›", 26.0, true, tx + gap / 2.0 - 4.0, yy + fs / 2.0 - 16.0, dim, Align::Center);
                        tx += gap;
                    }
                    let owned = self.owned.contains_key(&sp);
                    self.sprite(gfx, sp, self.shiny, self.grey && !owned, tx + (tw - 8.0 - fs) / 2.0, yy, fs, 255);
                    let me = sp == k;
                    let mut ty = yy + fs + 4.0;
                    let label = self.name(sp);
                    // Long form names ("Galarian Mr. Mime") shrink to their cell.
                    let px = (14.0 * (tw - 10.0) / gfx.measure(&label, 14.0, true).0.max(1.0)).clamp(10.0, 14.0);
                    gfx.text(&label, px, true, tx + (tw - 8.0) / 2.0, ty, if me { accent } else { WHITE }, Align::Center);
                    ty += 18.0;
                    if let Some(how) = how {
                        let mut l = crate::wrap(gfx, how, 12.0, tw - 8.0);
                        if l.len() > lines_max {
                            l.truncate(lines_max);
                            if let Some(last) = l.last_mut() {
                                last.push('…');
                            }
                        }
                        for s in &l {
                            gfx.text(s, 12.0, false, tx + (tw - 8.0) / 2.0, ty, dim, Align::Center);
                            ty += 15.0;
                        }
                    }
                    row_h = row_h.max(ty - yy);
                    let (cx, cw) = (tx - 2.0, tw - 4.0);
                    if self.focus == Focus::Detail(6) && self.stage == flat {
                        gfx.rounded_outline(cx, yy - 4.0, cw, ty - yy + 8.0, 8.0, 2.0, accent);
                        span = Some((yy - 4.0, ty + 4.0));
                    }
                    gfx.hit(cx, yy - 4.0, cw, ty - yy + 8.0, Hit::Item(EVO_STAGE, flat));
                    flat += 1;
                    tx += tw;
                }
            }
            yy += row_h + 12.0;
        }

        // Opened out: two columns (facts | entries and moves).
        let (cw, x2, y_right) = if full { ((w - 40.0) / 2.0, x + (w - 40.0) / 2.0 + 40.0, y + 48.0) } else { (w, x, 0.0) };

        // Base stats.
        if let Some(st) = self.stats(k) {
            section(gfx, "BASE STATS", x, yy);
            yy += 22.0;
            let (per_col, col_w) = if full { (6, cw) } else { (3, (cw - 24.0) / 2.0) };
            let top = yy;
            for (i, v) in st.iter().enumerate() {
                let sx = x + (i / per_col) as f32 * (col_w + 24.0);
                let sy = top + (i % per_col) as f32 * 20.0;
                let bar_x = sx + 64.0;
                let bar_w = col_w - 64.0 - 36.0;
                gfx.text(STAT_NAMES[i], 14.0, true, sx, sy + 1.0, dim, Align::Left);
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

        // Type matchups.
        if let Some((a, b)) = self.types(k) {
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
                        m if m >= 4.0 => format!("{} ×4", TYPES[t]),
                        m if m > 0.0 && m <= 0.25 => format!("{} ×¼", TYPES[t]),
                        _ => TYPES[t].to_string(),
                    };
                    let tw = gfx.measure(&tag, 13.0, true).0 + 16.0;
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

        // One coloured tab per game: its Dex entry (and its moves below).
        let tabs = self.tabs(k);
        section(gfx, "DEX ENTRY", rx, ry);
        if tabs.len() > 1 {
            let t = self.tab.min(tabs.len() - 1);
            let (prev, next) = ((t + tabs.len() - 1) % tabs.len(), (t + 1) % tabs.len());
            let rw = crate::button_chip_width(gfx, "RB", "", 13.0, self.xbox);
            crate::button_chip(gfx, "RB", "", rx + cw - rw, ry - 4.0, 13.0, self.xbox, Some(Hit::Item(TABS, next)));
            let lw = crate::button_chip_width(gfx, "LB", "", 13.0, self.xbox);
            crate::button_chip(gfx, "LB", "", rx + cw - rw - 8.0 - lw, ry - 4.0, 13.0, self.xbox, Some(Hit::Item(TABS, prev)));
        }
        ry += 22.0;
        if tabs.is_empty() {
            let t = if dexdata::reading() { "Reading your games…" } else { "None of these games has an entry Lantern can read" };
            gfx.text(t, 16.0, false, rx, ry, dim, Align::Left);
            ry += 26.0;
        } else {
            let tab = self.tab.min(tabs.len() - 1);
            let mut tx = rx;
            let tab_focus = self.focus == Focus::Detail(0);
            let max_lines = if full { 4 } else { 1 };
            let mut line = 0;
            for (i, (g, ..)) in tabs.iter().enumerate() {
                let label = g.replace("Pokémon ", "");
                let tw = gfx.measure(&label, 13.0, true).0 + 18.0;
                if tx + tw > rx + cw && tx > rx {
                    line += 1;
                    if line >= max_lines {
                        gfx.text(&format!("+{}", tabs.len() - i), 13.0, true, tx, ry + 4.0, dim, Align::Left);
                        break;
                    }
                    tx = rx;
                    ry += 28.0;
                }
                let col = game_color(g);
                let on = i == tab;
                let fill = if on { col } else { mix(th.panel, col, 0.3) };
                gfx.pill(tx, ry, tw, 24.0, fill);
                if on && tab_focus {
                    gfx.pill(tx - 2.0, ry + 25.0, tw + 4.0, 3.0, WHITE);
                }
                gfx.text(&label, 13.0, true, tx + tw / 2.0, ry + 4.0, if on { ink_on(col) } else { lift(col) }, Align::Center);
                gfx.hit(tx, ry, tw, 24.0, Hit::Item(TABS, i));
                tx += tw + 6.0;
            }
            if tab_focus {
                span = Some((ry - 40.0, ry + 30.0));
            }
            ry += 34.0;
            let (g, entry, _) = &tabs[tab];
            match entry {
                Some(e) => {
                    let lines = crate::wrap(gfx, e, 16.0, cw);
                    let keep = if full { lines.len() } else { 2 };
                    for (i, l) in lines.iter().take(keep).enumerate() {
                        let l = if !full && i == keep - 1 && lines.len() > keep { format!("{l}…") } else { l.clone() };
                        gfx.text(&l, 16.0, false, rx, ry, rgba(255, 255, 255, 220), Align::Left);
                        ry += 21.0;
                    }
                }
                None => {
                    gfx.text(&format!("{} has no entry for it", g.replace("Pokémon ", "")), 16.0, false, rx, ry, dim, Align::Left);
                    ry += 21.0;
                }
            }
            ry += 10.0;
        }

        // Level-up moves: collapsible; opened out, a scrolling list.
        let (mgame, moves) = self.moves_for(k);
        if !moves.is_empty() {
            let hf = self.focus == Focus::Detail(1);
            let head = format!("LEVEL-UP MOVES · {} ({})", mgame.replace("Pokémon ", ""), moves.len());
            if let Some(s) = fold_head(gfx, &head, self.moves_open && full, hf, Hit::Item(MOVES, 0), rx, ry, cw) {
                span = Some(s);
            }
            ry += 26.0;
            if self.moves_open && full {
                // Every move (the page scrolls); A or a click opens one's info card.
                let row = 26.0;
                let list_focus = self.focus == Focus::Detail(2);
                for (i, (lv, name)) in moves.iter().enumerate() {
                    let on = list_focus && i == self.moves_scroll;
                    if on {
                        gfx.pill(rx - 8.0, ry - 3.0, cw + 16.0, row - 2.0, lighten(th.panel, 30));
                        span = Some((ry - 3.0, ry + row));
                    }
                    gfx.hit(rx - 8.0, ry - 3.0, cw + 16.0, row - 2.0, Hit::Item(MOVE_ROW, i));
                    let lvl = if *lv == 0 { "Evo".to_string() } else { format!("Lv {lv}") };
                    gfx.text(&lvl, 14.0, true, rx, ry + 1.0, dim, Align::Left);
                    gfx.text(name, 16.0, false, rx + 60.0, ry, WHITE, Align::Left);
                    if let Some(md) = self.move_data(&mgame, name) {
                        if let Some(t) = md.ty {
                            type_chip(gfx, t as usize, TYPES[t as usize % 18], rx + cw - 236.0, ry, 78.0);
                        }
                        let cat = match md.cat {
                            Some(0) => "Phys",
                            Some(1) => "Spec",
                            Some(2) => "Status",
                            _ => "",
                        };
                        gfx.text(cat, 13.0, true, rx + cw - 148.0, ry + 2.0, dim, Align::Left);
                        let pw = if md.power > 1 { md.power.to_string() } else { "—".into() };
                        gfx.text(&pw, 15.0, true, rx + cw - 60.0, ry, WHITE, Align::Right);
                        let acc = if md.acc > 0 && md.acc <= 100 { format!("{}%", md.acc) } else { "—".into() };
                        gfx.text(&acc, 15.0, false, rx + cw, ry, rgba(255, 255, 255, 180), Align::Right);
                    }
                    ry += row;
                }
            }
            ry += 8.0;
        }

        // In the player's saves (left column when opened out).
        let (mut ly, lx) = if full { (yy, x) } else { (ry, rx) };
        section(gfx, "IN YOUR SAVES", lx, ly);
        ly += 22.0;
        if own.is_empty() {
            gfx.text("None right now", 16.0, false, lx, ly, dim, Align::Left);
            ly += 26.0;
        }
        let keep = if full { own.len() } else { 1 };
        for (si, count, shiny) in own.iter().take(keep) {
            let right = if *shiny > 0 { format!("{count} ({shiny} shiny)") } else { count.to_string() };
            gfx.text(&self.saves[*si].title.replace("Pokémon ", ""), 16.0, false, lx, ly, WHITE, Align::Left);
            gfx.text(&right, 16.0, true, lx + cw, ly, accent, Align::Right);
            ly += 22.0;
        }
        if own.len() > keep {
            gfx.text(&format!("+{} more (X)", own.len() - keep), 14.0, true, lx, ly, dim, Align::Left);
            ly += 22.0;
        }
        ly += 8.0;

        // Where it's found: the official games (main Dex) and each source game's own
        // places (hacks, fan games).
        let mut found: Vec<(String, Vec<String>)> = Vec::new();
        // A form's places aren't known apart from its species'.
        if self.which.is_none() && k < FAKEMON {
            found.extend(dexdata::found_in(k as u16).iter().map(|(g, p)| (g.to_string(), p.clone())));
        }
        for (g, s) in self.in_games(k) {
            if form_of(k) == 0 && !s.places.is_empty() && (g.kind != "official" || self.which.is_some()) {
                found.push((g.title.replace("Pokémon ", ""), s.places.clone()));
            }
        }
        section(gfx, "FOUND IN", lx, ly);
        ly += 22.0;
        if found.is_empty() {
            for l in crate::wrap(gfx, "Not in the wild or as a gift in the games Lantern can read", 16.0, cw) {
                gfx.text(&l, 16.0, false, lx, ly, dim, Align::Left);
                ly += 21.0;
            }
        } else if full {
            // One row of tabs, a game (or a pair of sister games) each; the picked one
            // joins the box below it, which lists that game's places in two columns.
            let groups = group_found(&found);
            let n = groups.len();
            if self.found_tab >= n {
                self.found_tab = 0;
            }
            let sel = self.found_tab;
            let focus = self.focus == Focus::Detail(3);
            let label = |grp: &[(String, Vec<String>)]| grp.iter().map(|(g, _)| g.as_str()).collect::<Vec<_>>().join(" / ");
            let box_fill = lighten(th.panel, 12);
            let (tab_h, pad) = (30.0, 14.0);
            let widths: Vec<f32> = groups.iter().map(|g| gfx.measure(&label(g), 13.0, true).0 + 2.0 * pad).collect();
            // Slide the row so the picked tab is in view; ‹ › show there are more.
            let room = cw - 40.0;
            if sel < self.found_first {
                self.found_first = sel;
            }
            while self.found_first < sel && widths[self.found_first..=sel].iter().sum::<f32>() > room {
                self.found_first += 1;
            }
            let first = self.found_first.min(n.saturating_sub(1));
            let mut tx = lx + 16.0;
            let mut last = first;
            let mut sel_x = None;
            for i in first..n {
                let tw = widths[i];
                if tx + tw > lx + 16.0 + room && i > first {
                    break;
                }
                let lab = label(&groups[i]);
                let col = lift(game_color(&groups[i][0].0));
                if i == sel {
                    sel_x = Some((tx, tw));
                } else {
                    gfx.text(&lab, 13.0, true, tx + tw / 2.0, ly + 7.0, with_alpha(col, 150), Align::Center);
                }
                gfx.hit(tx, ly, tw, tab_h, Hit::Item(FOUND, i));
                tx += tw;
                last = i;
            }
            let dimc = rgba(255, 255, 255, 110);
            if first > 0 {
                gfx.text("‹", 18.0, true, lx + 2.0, ly + 3.0, dimc, Align::Left);
            }
            if last + 1 < n {
                gfx.text("›", 18.0, true, lx + cw, ly + 3.0, dimc, Align::Right);
            }
            // Its places: two columns; a small heading per game only when sister games
            // differ.
            let grp = &groups[sel];
            let same = grp.windows(2).all(|w| w[0].1 == w[1].1);
            let col_w = (cw - 32.0) / 2.0;
            let mut rows: Vec<(Option<(String, Color)>, Vec<String>)> = Vec::new();
            for (j, (g, places)) in grp.iter().enumerate() {
                if same && j > 0 {
                    break;
                }
                let head = (!same).then(|| (g.clone(), lift(game_color(g))));
                let cells: Vec<String> = places.iter().map(|p| crate::fit_text(gfx, p, 15.0, false, col_w - 20.0)).collect();
                rows.push((head, cells));
            }
            // Laid out as lines: a heading, then rows of two places.
            let mut lines: Vec<Vec<String>> = Vec::new();
            let mut heads: Vec<Option<(String, Color)>> = Vec::new();
            for (head, cells) in &rows {
                if let Some(h) = head {
                    heads.push(Some(h.clone()));
                    lines.push(Vec::new());
                }
                // Down the left column, then the right.
                let half = cells.len().div_ceil(2);
                for r in 0..half {
                    heads.push(None);
                    lines.push(cells.iter().skip(r).step_by(half.max(1)).take(2).cloned().collect());
                }
            }
            let row_h = 23.0;
            let by = ly + tab_h;
            let shown = lines.len();
            self.found_lines = (n, lines.len().saturating_sub(shown));
            self.found_scroll = self.found_scroll.min(self.found_lines.1);
            let bh = shown as f32 * row_h + 20.0;
            // The box, and the picked tab sitting on it in the same colour (drawn into
            // the box's top edge so they read as one shape), a thin line of the game's
            // colour along the tab's top.
            gfx.rounded(lx, by, cw, bh, 12.0, box_fill);
            if let Some((sx, sw)) = sel_x {
                let gc = lift(game_color(&grp[0].0));
                gfx.rounded(sx, ly, sw, tab_h + 12.0, 10.0, box_fill);
                gfx.rounded(sx + 6.0, ly, sw - 12.0, 3.0, 1.5, gc);
                gfx.text(&label(grp), 13.0, true, sx + sw / 2.0, ly + 7.0, WHITE, Align::Center);
                if focus {
                    gfx.rounded(sx + pad, ly + tab_h - 5.0, sw - 2.0 * pad, 2.0, 1.0, with_alpha(WHITE, 200));
                }
            }
            // Its places fade in when a tab is picked.
            let a = ((self.found_since.elapsed().as_secs_f32() / 0.15).min(1.0) * 255.0) as u8;
            let mut y2 = by + 10.0;
            for (line, head) in lines.iter().zip(&heads).skip(self.found_scroll).take(shown) {
                match head {
                    Some((g, c)) => {
                        gfx.text(g, 13.0, true, lx + 16.0, y2 + 4.0, Color::RGBA(c.r, c.g, c.b, a), Align::Left);
                    }
                    None => {
                        for (k, place) in line.iter().enumerate() {
                            let cx = lx + 16.0 + k as f32 * col_w;
                            gfx.text("•", 15.0, true, cx, y2, rgba(255, 255, 255, (a as f32 * 0.35) as u8), Align::Left);
                            gfx.text(place, 15.0, false, cx + 14.0, y2, rgba(255, 255, 255, (a as f32 * 0.88) as u8), Align::Left);
                        }
                    }
                }
                y2 += row_h;
            }
            if self.found_scroll > 0 {
                gfx.text("▲", 11.0, true, lx + cw - 12.0, by + 6.0, dimc, Align::Right);
            }
            if self.found_scroll < self.found_lines.1 {
                gfx.text("▼", 11.0, true, lx + cw - 12.0, by + bh - 18.0, dimc, Align::Right);
            }
            if focus {
                span = Some((ly, by + bh.min(160.0)));
            }
            ly = by + bh + 8.0;
        } else {
            let names: Vec<&str> = found.iter().map(|(g, _)| g.as_str()).collect();
            let mut line = String::new();
            let mut i = 0;
            while i < names.len() {
                let next = if line.is_empty() { names[i].to_string() } else { format!("{line}, {}", names[i]) };
                if gfx.measure(&next, 16.0, false).0 > cw - 210.0 {
                    break;
                }
                line = next;
                i += 1;
            }
            if i < names.len() {
                line = format!("{line} +{} more", names.len() - i);
            }
            gfx.text(&line, 16.0, false, lx, ly, rgba(255, 255, 255, 210), Align::Left);
            gfx.text("places: X", 14.0, true, lx + cw, ly + 2.0, dim, Align::Right);
            ly += 22.0;
        }
        self.focus_span = span;
        // Where the sprite in front of the ring comes from.
        let mut end = yy.max(ry).max(ly);
        if let Some(path) = self.sprite_path(k, self.turn > 0.5) {
            end += 14.0;
            crate::bank_ui::draw_sprite_source(gfx, &self.lib, &self.sprite_title(k), &path, x, end, w);
            end += 40.0;
        }
        end
    }
}

fn section(gfx: &mut Gfx, t: &str, x: f32, y: f32) {
    gfx.text(t, 13.0, true, x, y, rgba(255, 255, 255, 120), Align::Left);
}

/// A header bar that folds its section: ▸ / ▾, lit when it has the focus, clickable.
/// Returns the span to keep in view when focused.
#[allow(clippy::too_many_arguments)]
fn fold_head(gfx: &mut Gfx, t: &str, open: bool, focused: bool, hit: Hit, x: f32, y: f32, w: f32) -> Option<(f32, f32)> {
    let arrow = if open { "▾" } else { "▸" };
    let t = format!("{arrow} {t}");
    // The bar fits its words (never past the column).
    let bw = (gfx.measure(&t, 13.0, true).0 + 24.0).min(w + 16.0);
    crate::skin::header_bar(gfx, x - 8.0, y - 4.0, bw, 26.0, focused);
    gfx.text(&t, 13.0, true, x + 4.0, y, if focused { WHITE } else { rgba(255, 255, 255, 200) }, Align::Left);
    gfx.hit(x - 8.0, y - 4.0, bw, 26.0, hit);
    focused.then_some((y - 4.0, y + 22.0))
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

/// `a` with `t` of `b` mixed in.
fn mix(a: Color, b: Color, t: f32) -> Color {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color::RGBA(f(a.r, b.r), f(a.g, b.g), f(a.b, b.b), 255)
}

/// A colour lifted toward white, to read on the dark panel.
fn lift(c: Color) -> Color {
    mix(c, WHITE, 0.45)
}

/// Dark text on light colours, white on dark ones.
fn ink_on(c: Color) -> Color {
    if (c.r as u32 * 299 + c.g as u32 * 587 + c.b as u32 * 114) / 1000 > 160 {
        INK
    } else {
        WHITE
    }
}

/// The saves' Pokémon as the Dex counts them (eggs left out).
fn saves_of(reports: &[GameReport]) -> Vec<Save> {
    reports
        .iter()
        .map(|r| Save {
            title: if r.is_bank { "Lantern Bank".into() } else { r.title.clone() },
            is_bank: r.is_bank,
            mons: r.mons.iter().filter(|m| !m.egg).map(|m| (m.national, m.species.clone(), m.form as u16, m.shiny)).collect(),
        })
        .collect()
}

/// Found In's (game, places) gathered into tabs: sister games together, in the order
/// they come. Third versions (Emerald, Platinum) and hacks or fan games get a tab each.
fn group_found(found: &[(String, Vec<String>)]) -> Vec<Vec<(String, Vec<String>)>> {
    // A pair is known by the id that sorts first, so both games give the same key.
    let pair = |g: &str| crate::official::game_named(g).filter(|g| !g.sister.is_empty()).map(|g| g.id.min(g.sister));
    let mut out: Vec<Vec<(String, Vec<String>)>> = Vec::new();
    for (g, places) in found {
        if let Some(k) = pair(g) {
            if let Some(grp) = out.iter_mut().find(|grp| pair(&grp[0].0) == Some(k)) {
                grp.push((g.clone(), places.clone()));
                continue;
            }
        }
        out.push(vec![(g.clone(), places.clone())]);
    }
    out
}

#[cfg(test)]
mod found_tests {
    use super::group_found;

    #[test]
    fn sisters_share_a_tab() {
        let f = |g: &str| (g.to_string(), vec!["Route 1".to_string()]);
        let groups = group_found(&[f("FireRed"), f("LeafGreen"), f("Emerald"), f("HeartGold"), f("SoulSilver"), f("Unbound")]);
        let names: Vec<Vec<&str>> = groups.iter().map(|g| g.iter().map(|(n, _)| n.as_str()).collect()).collect();
        assert_eq!(names, vec![vec!["FireRed", "LeafGreen"], vec!["Emerald"], vec!["HeartGold", "SoulSilver"], vec!["Unbound"]]);
    }
}

#[cfg(test)]
mod form_tests {
    use super::{form_fits, form_label};

    #[test]
    fn labels_and_generations() {
        assert_eq!(form_label("Alolan Form", "Vulpix", 1), "Alolan");
        assert_eq!(form_label("Mega Charizard X", "Charizard", 1), "Mega X");
        assert_eq!(form_label("Mega Venusaur", "Venusaur", 1), "Mega");
        assert_eq!(form_label("Aevian Form", "Shroomish", 2), "Aevian");
        assert_eq!(form_label("Form", "Unown", 3), "Form 3");
        assert_eq!(form_label("", "Unown", 4), "Form 4");
        assert!(!form_fits("Alolan", 386));
        assert!(form_fits("Mega X", 721));
        assert!(!form_fits("Galarian", 807));
        assert!(form_fits("Galarian Zen", 898));
        assert!(form_fits("Hisuian", 905));
        assert!(!form_fits("Paldean", 905));
    }
}
