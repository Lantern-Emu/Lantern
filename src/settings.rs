//! Lantern's own settings (~/.config/lantern/settings.toml) and colour themes.

use crate::config::{config_dir, write_atomic};
use sdl2::pixels::Color;
use serde::{Deserialize, Serialize};
use std::sync::RwLock;

#[derive(Serialize, Deserialize, Clone)]
pub struct Settings {
    #[serde(default = "d_theme")]
    pub theme: String,
    /// Fast-forward speed while holding the fast-forward key: 2, 3, 4, 8, or 0 = as fast as possible.
    #[serde(default = "d_ff")]
    pub ff_speed: u32,
    /// Most frames a second Lantern draws (0 = as many as the display shows).
    #[serde(default = "d_fps")]
    pub fps_cap: u32,
    /// The route guide panel beside the game (H / right-stick click toggles it).
    #[serde(default = "d_true")]
    pub route_hud: bool,
    /// Bank game-list sections the player has closed ("Official games", …).
    #[serde(default)]
    pub bank_closed: Vec<String>,
    /// Bank filter: "official", "hack", "fan", "bank" (sources; none = all), "shiny", "no-eggs".
    #[serde(default)]
    pub bank_filter: Vec<String>,
    /// Which dropdowns of the Bank filter panel are open.
    #[serde(default)]
    pub bank_filter_open: Vec<String>,
    /// The Bank has asked once whether to download Pokémon icons.
    #[serde(default)]
    pub icons_asked: bool,
    /// The icon list (spritefetch's fingerprint) the Bank last offered to fetch missing
    /// icons for, so it asks again only when the list changes.
    #[serde(default)]
    pub icons_rest_asked: String,
    /// ROM hacks and fan games whose Dex data (entries, saves, places) the main
    /// Dex includes, by title. Each one also has its own Dex.
    #[serde(default)]
    pub dex_include: Vec<String>,
    /// Official games left out of the main Dex, by title (official games count
    /// unless listed here, so newly added ones count by themselves).
    #[serde(default)]
    pub dex_exclude: Vec<String>,
    /// Save backups kept as plain files per game; older ones go into older-backups.zip.
    #[serde(default = "d_backups")]
    pub backups_kept: u32,
    /// How button-hint chips look: "color", "mono", "dark" or "black".
    #[serde(default = "d_chips")]
    pub chip_style: String,
    /// The theme drawn over the palette (deco.rs): "classic", "grass", "fire"…
    #[serde(default = "d_style")]
    pub style: String,
    /// The Bank and Dex buttons as pictures (a box, a Dex) drawn for the
    /// theme and palette, instead of words.
    #[serde(default = "d_true")]
    pub menu_pictures: bool,
    /// A custom theme's parts (deco.rs), used when `style` is "custom": what grows
    /// round the selection, under the title, the chip shape, the background, how much
    /// of it, and how fast it moves.
    #[serde(default)]
    pub fx_select: String,
    #[serde(default)]
    pub fx_title: String,
    #[serde(default)]
    pub fx_chip: String,
    #[serde(default)]
    pub fx_back: String,
    #[serde(default)]
    pub fx_amount: String,
    #[serde(default)]
    pub fx_motion: String,
    /// Discord status while playing (discord.rs): "off", "game", "place" or "full".
    #[serde(default = "d_off")]
    pub discord_presence: String,
    /// Interface style (skin.rs): "lantern", "pixel", "chroma", "hud", "cyber",
    /// "organic" or "glass". Shapes, borders and text effects over the palette.
    #[serde(default = "d_ui_style")]
    pub ui_style: String,
    /// Game folders added in Settings → Game folders (gamedirs.rs).
    #[serde(default)]
    pub game_dirs_added: Vec<String>,
    /// Game folders whose games are left out of the library.
    #[serde(default)]
    pub game_dirs_hidden: Vec<String>,
    /// Keep a game's Main save the same as the one RetroArch (or another emulator)
    /// uses for it, both ways (profiles.rs).
    #[serde(default = "d_true")]
    pub share_saves: bool,
    /// Route guide and the panel beside the game: shiny icons (Y in the library guide toggles it).
    #[serde(default)]
    pub route_shiny: bool,
    /// Dex: species not in any save drawn in grey (its Grey chip toggles it).
    #[serde(default = "d_true")]
    pub dex_grey: bool,
    /// Dex details: the forms and evolution sections open (their headers fold them).
    #[serde(default = "d_true")]
    pub dex_forms_open: bool,
    #[serde(default = "d_true")]
    pub dex_evos_open: bool,
}

fn d_ui_style() -> String {
    "lantern".into()
}

fn d_off() -> String {
    "off".into()
}

fn d_style() -> String {
    "classic".into()
}

/// Button-chip looks: (setting value, name shown in Settings).
pub const CHIP_STYLES: [(&str, &str); 4] = [("color", "Controller colours"), ("mono", "Monochrome"), ("dark", "Dark"), ("black", "Black, coloured letters")];

fn d_chips() -> String {
    "color".into()
}

fn d_backups() -> u32 {
    5
}

fn d_true() -> bool {
    true
}

fn d_theme() -> String {
    "Midnight".into()
}
fn d_ff() -> u32 {
    3
}
fn d_fps() -> u32 {
    60
}

impl Default for Settings {
    fn default() -> Self {
        Settings { theme: d_theme(), ff_speed: d_ff(), fps_cap: d_fps(), route_hud: true, bank_closed: Vec::new(), bank_filter: Vec::new(), bank_filter_open: Vec::new(), icons_asked: false, icons_rest_asked: String::new(), dex_include: Vec::new(), dex_exclude: Vec::new(), backups_kept: d_backups(), chip_style: d_chips(), style: d_style(), menu_pictures: true, fx_select: String::new(), fx_title: String::new(), fx_chip: String::new(), fx_back: String::new(), fx_amount: String::new(), fx_motion: String::new(), discord_presence: d_off(), ui_style: d_ui_style(), game_dirs_added: Vec::new(), game_dirs_hidden: Vec::new(), share_saves: true, route_shiny: false, dex_grey: true, dex_forms_open: true, dex_evos_open: true }
    }
}

static CURRENT: RwLock<Option<Settings>> = RwLock::new(None);

pub fn get() -> Settings {
    if let Some(s) = CURRENT.read().ok().and_then(|g| g.clone()) {
        return s;
    }
    let s: Settings = std::fs::read_to_string(config_dir().join("settings.toml"))
        .ok()
        .and_then(|t| toml::from_str(&t).ok())
        .unwrap_or_default();
    if let Ok(mut g) = CURRENT.write() {
        *g = Some(s.clone());
    }
    s
}

pub fn save(s: &Settings) {
    if let Ok(t) = toml::to_string(s) {
        let _ = write_atomic(&config_dir().join("settings.toml"), t.as_bytes());
    }
    if let Ok(mut g) = CURRENT.write() {
        *g = Some(s.clone());
    }
    LIGHT_DIRTY.store(true, std::sync::atomic::Ordering::Relaxed);
    GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// Bumped on every save: caches of settings-derived values compare against it.
static GEN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

pub fn generation() -> u32 {
    GEN.load(std::sync::atomic::Ordering::Relaxed)
}

pub const FF_SPEEDS: [u32; 5] = [2, 3, 4, 8, 0];

pub const FPS_CAPS: [u32; 6] = [30, 60, 90, 120, 144, 0];

pub fn fps_label(v: u32) -> String {
    if v == 0 { "Display's rate".into() } else { format!("{v} fps") }
}

pub fn ff_label(v: u32) -> String {
    if v == 0 { "Max".into() } else { format!("{v}×") }
}

#[derive(Clone, Copy)]
pub struct Theme {
    pub name: &'static str,
    /// Window background.
    pub bg: Color,
    /// Shading behind text and shelves.
    pub shade: Color,
    /// Header glow on the Bank / Add Game / Settings screens.
    pub accent: Color,
    /// Panels (menus, detail cards).
    pub panel: Color,
    /// A light palette: Lantern's white text and greys are drawn inverted, in `ink`.
    pub light: bool,
    /// Text colour on a light palette.
    pub ink: Color,
}

const NO_INK: Color = Color::RGB(255, 255, 255);

pub const PALETTES: [Theme; 18] = [
    Theme { name: "Midnight", bg: Color::RGB(9, 11, 16), shade: Color::RGB(6, 8, 12), accent: Color::RGB(70, 120, 255), panel: Color::RGB(28, 31, 41), light: false, ink: NO_INK },
    Theme { name: "Ember", bg: Color::RGB(16, 9, 9), shade: Color::RGB(12, 6, 6), accent: Color::RGB(235, 90, 60), panel: Color::RGB(40, 26, 26), light: false, ink: NO_INK },
    Theme { name: "Ocean", bg: Color::RGB(6, 13, 18), shade: Color::RGB(4, 9, 13), accent: Color::RGB(40, 180, 210), panel: Color::RGB(20, 34, 42), light: false, ink: NO_INK },
    Theme { name: "Forest", bg: Color::RGB(8, 14, 10), shade: Color::RGB(5, 10, 7), accent: Color::RGB(80, 200, 120), panel: Color::RGB(22, 36, 27), light: false, ink: NO_INK },
    Theme { name: "Grape", bg: Color::RGB(13, 9, 20), shade: Color::RGB(9, 6, 15), accent: Color::RGB(165, 105, 245), panel: Color::RGB(32, 25, 46), light: false, ink: NO_INK },
    // A white console with classic red, yellow, green and blue buttons.
    Theme { name: "Retro", bg: Color::RGB(244, 243, 239), shade: Color::RGB(232, 231, 226), accent: Color::RGB(226, 52, 48), panel: Color::RGB(226, 225, 219), light: true, ink: Color::RGB(34, 36, 44) },
    Theme { name: "Volt", bg: Color::RGB(16, 15, 8), shade: Color::RGB(11, 10, 5), accent: Color::RGB(250, 210, 40), panel: Color::RGB(40, 38, 22), light: false, ink: NO_INK },
    Theme { name: "Glacier", bg: Color::RGB(10, 16, 24), shade: Color::RGB(6, 11, 17), accent: Color::RGB(150, 215, 245), panel: Color::RGB(28, 40, 54), light: false, ink: NO_INK },
    // Pale pink and candy colours (the Fairy theme's).
    Theme { name: "Blossom", bg: Color::RGB(255, 240, 245), shade: Color::RGB(252, 228, 238), accent: Color::RGB(244, 114, 168), panel: Color::RGB(250, 218, 232), light: true, ink: Color::RGB(104, 46, 82) },
    // Brushed steel: cool blue-greys (the Steel theme's).
    Theme { name: "Steel", bg: Color::RGB(15, 17, 21), shade: Color::RGB(10, 11, 14), accent: Color::RGB(150, 172, 196), panel: Color::RGB(38, 42, 50), light: false, ink: NO_INK },
    // Deep indigo and violet (the Dragon theme's).
    Theme { name: "Dragon", bg: Color::RGB(11, 10, 26), shade: Color::RGB(7, 7, 18), accent: Color::RGB(118, 96, 240), panel: Color::RGB(32, 28, 62), light: false, ink: NO_INK },
    Theme { name: "Graphite", bg: Color::RGB(14, 14, 15), shade: Color::RGB(9, 9, 10), accent: Color::RGB(200, 200, 205), panel: Color::RGB(34, 34, 37), light: false, ink: NO_INK },
    // The interface styles' own palettes (skin.rs).
    // Pixel art: deep night blue, royal-blue windows, red and yellow.
    Theme { name: "Arcade", bg: Color::RGB(15, 15, 35), shade: Color::RGB(9, 9, 24), accent: Color::RGB(255, 64, 64), panel: Color::RGB(24, 32, 168), light: false, ink: NO_INK },
    // RGB split: near-black and plain white, red and cyan fringes.
    Theme { name: "Chroma", bg: Color::RGB(10, 10, 10), shade: Color::RGB(4, 4, 4), accent: Color::RGB(0, 255, 255), panel: Color::RGB(22, 22, 24), light: false, ink: NO_INK },
    // Sci-fi HUD: navy and cyan.
    Theme { name: "HUD", bg: Color::RGB(10, 15, 28), shade: Color::RGB(6, 10, 20), accent: Color::RGB(0, 255, 255), panel: Color::RGB(12, 30, 42), light: false, ink: NO_INK },
    // Cyberpunk: black, acid green, magenta.
    Theme { name: "Neon", bg: Color::RGB(13, 13, 13), shade: Color::RGB(6, 6, 6), accent: Color::RGB(255, 0, 255), panel: Color::RGB(18, 30, 18), light: false, ink: NO_INK },
    // Organic: beige paper, forest-green ink, olive and bark.
    Theme { name: "Grove", bg: Color::RGB(245, 245, 220), shade: Color::RGB(236, 234, 205), accent: Color::RGB(34, 139, 34), panel: Color::RGB(226, 232, 196), light: true, ink: Color::RGB(20, 83, 45) },
    // Glass: dusk slate behind fogged glass, a soft periwinkle accent.
    Theme { name: "Glass", bg: Color::RGB(20, 22, 32), shade: Color::RGB(13, 14, 22), accent: Color::RGB(150, 185, 255), panel: Color::RGB(52, 56, 72), light: false, ink: NO_INK },
];

pub fn theme() -> Theme {
    use std::cell::Cell;
    // Cached: every panel and line of text asks.
    thread_local!(static CACHE: Cell<(u32, Option<Theme>)> = const { Cell::new((0, None)) });
    let g = generation();
    if let (cg, Some(t)) = CACHE.with(|c| c.get()) {
        if cg == g {
            return t;
        }
    }
    // Test hook: LANTERN_STYLE=pixel also brings that style's palette.
    let name = std::env::var("LANTERN_STYLE").ok().and_then(|v| crate::skin::SKINS.iter().find(|k| k.0 == v && !k.3.is_empty()).map(|k| k.3.to_string())).unwrap_or_else(|| get().theme);
    let t = PALETTES.iter().copied().find(|t| t.name == name).unwrap_or(PALETTES[0]);
    CACHE.with(|c| c.set((g, Some(t))));
    t
}

/// The palette when it's a light one (None on a dark one). Cached, since every bit
/// of text and every fill asks.
pub fn light() -> Option<Theme> {
    use std::cell::Cell;
    thread_local!(static CACHE: Cell<Option<Option<Theme>>> = const { Cell::new(None) });
    let dirty = LIGHT_DIRTY.swap(false, std::sync::atomic::Ordering::Relaxed);
    CACHE.with(|c| {
        if dirty || c.get().is_none() {
            let t = theme();
            c.set(Some(t.light.then_some(t)));
        }
        c.get().flatten()
    })
}

static LIGHT_DIRTY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// On a light palette, Lantern's greys (white text, black shades) turn around: white
/// becomes the palette's ink, black becomes white. Coloured things stay as they are.
pub fn adapt(c: Color) -> Color {
    let Some(t) = light() else { return c };
    let (hi, lo) = (c.r.max(c.g).max(c.b), c.r.min(c.g).min(c.b));
    let own = [t.bg, t.shade, t.panel, t.accent].iter().any(|p| (p.r, p.g, p.b) == (c.r, c.g, c.b));
    if hi - lo > 14 || own {
        return c;
    }
    let ink = t.ink;
    let v = hi as f32 / 255.0;
    let mix = |i: u8| (255.0 + (i as f32 - 255.0) * v).round() as u8;
    Color::RGBA(mix(ink.r), mix(ink.g), mix(ink.b), c.a)
}

pub fn with_alpha(c: Color, a: u8) -> Color {
    Color::RGBA(c.r, c.g, c.b, a)
}
