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
    /// The route guide panel beside the game (H / right-stick click toggles it).
    #[serde(default = "d_true")]
    pub route_hud: bool,
    /// Poké Bank game-list sections the player has closed ("Official games", …).
    #[serde(default)]
    pub bank_closed: Vec<String>,
    /// Poké Bank filter: "official", "hack", "fan", "bank" (sources; none = all), "shiny", "no-eggs".
    #[serde(default)]
    pub bank_filter: Vec<String>,
    /// Which dropdowns of the Poké Bank filter panel are open.
    #[serde(default)]
    pub bank_filter_open: Vec<String>,
    /// ROM hacks and fan games whose Pokédex data (entries, saves, places) the main
    /// Pokédex includes, by title. Each one also has its own Pokédex.
    #[serde(default)]
    pub dex_include: Vec<String>,
    /// Official games left out of the main Pokédex, by title (official games count
    /// unless listed here, so newly added ones count by themselves).
    #[serde(default)]
    pub dex_exclude: Vec<String>,
    /// Save backups kept as plain files per game; older ones go into older-backups.zip.
    #[serde(default = "d_backups")]
    pub backups_kept: u32,
    /// How button-hint chips look: "color", "mono", "dark" or "black".
    #[serde(default = "d_chips")]
    pub chip_style: String,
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

impl Default for Settings {
    fn default() -> Self {
        Settings { theme: d_theme(), ff_speed: d_ff(), route_hud: true, bank_closed: Vec::new(), bank_filter: Vec::new(), bank_filter_open: Vec::new(), dex_include: Vec::new(), dex_exclude: Vec::new(), backups_kept: d_backups(), chip_style: d_chips() }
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
}

pub const FF_SPEEDS: [u32; 5] = [2, 3, 4, 8, 0];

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
}

pub const THEMES: [Theme; 7] = [
    Theme { name: "Midnight", bg: Color::RGB(9, 11, 16), shade: Color::RGB(6, 8, 12), accent: Color::RGB(70, 120, 255), panel: Color::RGB(28, 31, 41) },
    Theme { name: "Ember", bg: Color::RGB(16, 9, 9), shade: Color::RGB(12, 6, 6), accent: Color::RGB(235, 90, 60), panel: Color::RGB(40, 26, 26) },
    Theme { name: "Ocean", bg: Color::RGB(6, 13, 18), shade: Color::RGB(4, 9, 13), accent: Color::RGB(40, 180, 210), panel: Color::RGB(20, 34, 42) },
    Theme { name: "Forest", bg: Color::RGB(8, 14, 10), shade: Color::RGB(5, 10, 7), accent: Color::RGB(80, 200, 120), panel: Color::RGB(22, 36, 27) },
    Theme { name: "Grape", bg: Color::RGB(13, 9, 20), shade: Color::RGB(9, 6, 15), accent: Color::RGB(165, 105, 245), panel: Color::RGB(32, 25, 46) },
    // An old handheld's green screen.
    Theme { name: "Retro", bg: Color::RGB(15, 30, 15), shade: Color::RGB(9, 20, 9), accent: Color::RGB(155, 188, 15), panel: Color::RGB(38, 62, 30) },
    Theme { name: "Graphite", bg: Color::RGB(14, 14, 15), shade: Color::RGB(9, 9, 10), accent: Color::RGB(200, 200, 205), panel: Color::RGB(34, 34, 37) },
];

pub fn theme() -> Theme {
    let name = get().theme;
    THEMES.iter().copied().find(|t| t.name == name).unwrap_or(THEMES[0])
}

pub fn with_alpha(c: Color, a: u8) -> Color {
    Color::RGBA(c.r, c.g, c.b, a)
}
