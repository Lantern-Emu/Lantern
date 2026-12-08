//! Controls: which keys and controller buttons press each game button, and Lantern's
//! own hotkeys (menu, fast-forward, soft reset, states…).
//!
//! The emulator cores' own shortcuts are never reached: Lantern only passes a core the
//! buttons the real console has (no L2/R2/L3/R3 on GBA and DS; no L3/R3 on 3DS), so the
//! cores' screen-swap / touch-mode buttons can't fire by accident. Everything else is a
//! Lantern hotkey, listed and rebindable in Settings → Controls.
//!
//! Bindings are layered: built-in defaults (for the system and the controller you have)
//! ← "All games" changes ← changes for one game. Only changes are stored, in
//! ~/.config/lantern/controls.toml.

use crate::config::{config_dir, write_atomic};
use sdl2::controller::{Axis, Button, GameController};
use sdl2::keyboard::{KeyboardState, Scancode};
use sdl2::pixels::Color;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

// ---- inputs ------------------------------------------------------------------

/// A controller button by position (SDL is told to report positions, not labels, so a
/// Switch pad's bottom button is South like an Xbox pad's).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub enum PadB {
    South,
    East,
    West,
    North,
    LB,
    RB,
    LT,
    RT,
    L3,
    R3,
    Back,
    Start,
    Guide,
    Up,
    Down,
    Left,
    Right,
}

pub const PAD_ALL: [PadB; 17] = [
    PadB::South,
    PadB::East,
    PadB::West,
    PadB::North,
    PadB::LB,
    PadB::RB,
    PadB::LT,
    PadB::RT,
    PadB::L3,
    PadB::R3,
    PadB::Back,
    PadB::Start,
    PadB::Guide,
    PadB::Up,
    PadB::Down,
    PadB::Left,
    PadB::Right,
];

impl PadB {
    fn id(self) -> &'static str {
        match self {
            PadB::South => "South",
            PadB::East => "East",
            PadB::West => "West",
            PadB::North => "North",
            PadB::LB => "LB",
            PadB::RB => "RB",
            PadB::LT => "LT",
            PadB::RT => "RT",
            PadB::L3 => "L3",
            PadB::R3 => "R3",
            PadB::Back => "Back",
            PadB::Start => "Start",
            PadB::Guide => "Guide",
            PadB::Up => "Up",
            PadB::Down => "Down",
            PadB::Left => "Left",
            PadB::Right => "Right",
        }
    }

    fn from_id(s: &str) -> Option<PadB> {
        PAD_ALL.iter().copied().find(|b| b.id() == s)
    }

    pub fn from_button(b: Button) -> Option<PadB> {
        Some(match b {
            Button::A => PadB::South,
            Button::B => PadB::East,
            Button::X => PadB::West,
            Button::Y => PadB::North,
            Button::LeftShoulder => PadB::LB,
            Button::RightShoulder => PadB::RB,
            Button::LeftStick => PadB::L3,
            Button::RightStick => PadB::R3,
            Button::Back => PadB::Back,
            Button::Start => PadB::Start,
            Button::Guide => PadB::Guide,
            Button::DPadUp => PadB::Up,
            Button::DPadDown => PadB::Down,
            Button::DPadLeft => PadB::Left,
            Button::DPadRight => PadB::Right,
            _ => return None,
        })
    }

    fn held(self, p: &GameController) -> bool {
        match self {
            PadB::LT => p.axis(Axis::TriggerLeft) > 16000,
            PadB::RT => p.axis(Axis::TriggerRight) > 16000,
            b => {
                let sb = match b {
                    PadB::South => Button::A,
                    PadB::East => Button::B,
                    PadB::West => Button::X,
                    PadB::North => Button::Y,
                    PadB::LB => Button::LeftShoulder,
                    PadB::RB => Button::RightShoulder,
                    PadB::L3 => Button::LeftStick,
                    PadB::R3 => Button::RightStick,
                    PadB::Back => Button::Back,
                    PadB::Start => Button::Start,
                    PadB::Guide => Button::Guide,
                    PadB::Up => Button::DPadUp,
                    PadB::Down => Button::DPadDown,
                    PadB::Left => Button::DPadLeft,
                    _ => Button::DPadRight,
                };
                p.button(sb)
            }
        }
    }

    /// The colours a face button is printed in on this family's pads: (fill, letter).
    /// None for buttons that aren't face buttons.
    pub fn colors(self, fam: Family) -> Option<(Color, Color)> {
        use Family::*;
        let rgb = |r, g, b| Color::RGBA(r, g, b, 255);
        let (white, ink) = (rgb(255, 255, 255), rgb(12, 14, 20));
        let ps_chip = rgb(62, 66, 78);
        Some(match (self, fam) {
            // Xbox: green A, red B, blue X, yellow Y.
            (PadB::South, Xbox) => (rgb(84, 178, 52), white),
            (PadB::East, Xbox) => (rgb(226, 52, 52), white),
            (PadB::West, Xbox) => (rgb(32, 120, 222), white),
            (PadB::North, Xbox) => (rgb(255, 190, 20), ink),
            // PlayStation: dark buttons with coloured symbols.
            (PadB::South, PlayStation) => (ps_chip, rgb(124, 178, 232)),
            (PadB::East, PlayStation) => (ps_chip, rgb(255, 102, 102)),
            (PadB::West, PlayStation) => (ps_chip, rgb(226, 156, 214)),
            (PadB::North, PlayStation) => (ps_chip, rgb(64, 214, 176)),
            // Nintendo's colours: red A, yellow B, blue X, green Y.
            (PadB::East, Nintendo) => (rgb(222, 58, 46), white),
            (PadB::South, Nintendo) => (rgb(246, 196, 40), ink),
            (PadB::North, Nintendo) => (rgb(40, 104, 214), white),
            (PadB::West, Nintendo) => (rgb(46, 160, 84), white),
            // Steam Deck: plain dark buttons, white letters.
            (PadB::South | PadB::East | PadB::West | PadB::North, SteamDeck) => (rgb(84, 88, 100), white),
            _ => return None,
        })
    }

    /// The name printed on this button for a controller family.
    pub fn label(self, fam: Family) -> &'static str {
        use Family::*;
        match (self, fam) {
            (PadB::South, Nintendo) => "B",
            (PadB::East, Nintendo) => "A",
            (PadB::West, Nintendo) => "Y",
            (PadB::North, Nintendo) => "X",
            (PadB::South, PlayStation) => "Cross",
            (PadB::East, PlayStation) => "Circle",
            (PadB::West, PlayStation) => "Square",
            (PadB::North, PlayStation) => "Triangle",
            (PadB::South, _) => "A",
            (PadB::East, _) => "B",
            (PadB::West, _) => "X",
            (PadB::North, _) => "Y",
            (PadB::LB, Nintendo) => "L",
            (PadB::RB, Nintendo) => "R",
            (PadB::LT, Nintendo) => "ZL",
            (PadB::RT, Nintendo) => "ZR",
            (PadB::LB, PlayStation) => "L1",
            (PadB::RB, PlayStation) => "R1",
            (PadB::LT, PlayStation) => "L2",
            (PadB::RT, PlayStation) => "R2",
            (PadB::LB, SteamDeck) => "L1",
            (PadB::RB, SteamDeck) => "R1",
            (PadB::LT, SteamDeck) => "L2",
            (PadB::RT, SteamDeck) => "R2",
            (PadB::LB, _) => "LB",
            (PadB::RB, _) => "RB",
            (PadB::LT, _) => "LT",
            (PadB::RT, _) => "RT",
            (PadB::L3, _) => "Left stick click",
            (PadB::R3, _) => "Right stick click",
            (PadB::Back, Nintendo) => "−",
            (PadB::Start, Nintendo) => "+",
            (PadB::Guide, Nintendo) => "Home",
            (PadB::Back, PlayStation) => "Share",
            (PadB::Start, PlayStation) => "Options",
            (PadB::Guide, PlayStation) => "PS",
            (PadB::Guide, SteamDeck) => "STEAM",
            (PadB::Back, _) => "View",
            (PadB::Start, _) => "Menu",
            (PadB::Guide, _) => "Guide",
            (PadB::Up, _) => "D-pad Up",
            (PadB::Down, _) => "D-pad Down",
            (PadB::Left, _) => "D-pad Left",
            (PadB::Right, _) => "D-pad Right",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub enum Inp {
    Key(i32),
    Pad(PadB),
}

pub type Chord = Vec<Inp>;

fn chord_str(c: &Chord) -> String {
    c.iter()
        .map(|i| match i {
            Inp::Key(k) => Scancode::from_i32(*k).map(|s| s.name().to_string()).unwrap_or_default(),
            Inp::Pad(b) => b.id().to_string(),
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

fn parse_chord(s: &str, dev: Dev) -> Option<Chord> {
    let mut c: Chord = s
        .split(" + ")
        .map(|p| match dev {
            Dev::Keyboard => Scancode::from_name(p.trim()).map(|s| Inp::Key(s as i32)),
            Dev::Pad => PadB::from_id(p.trim()).map(Inp::Pad),
        })
        .collect::<Option<_>>()?;
    c.sort();
    c.dedup();
    (!c.is_empty()).then_some(c)
}

/// A chord as the user sees it ("Left Ctrl + R", "Home + +").
pub fn chord_label(c: &Chord, fam: Family) -> String {
    c.iter()
        .map(|i| match i {
            Inp::Key(k) => Scancode::from_i32(*k).map(|s| key_name(s)).unwrap_or_default(),
            Inp::Pad(b) => b.label(fam).to_string(),
        })
        .collect::<Vec<_>>()
        .join(" + ")
}

fn key_name(s: Scancode) -> String {
    match s {
        Scancode::Return => "Enter".into(),
        Scancode::Grave => "` (backtick)".into(),
        Scancode::Escape => "Esc".into(),
        s => s.name().to_string(),
    }
}

// ---- controllers -----------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Family {
    Xbox,
    PlayStation,
    Nintendo,
    /// Steam Deck: Xbox-style letters, L1 / R1 bumpers, plain grey buttons.
    SteamDeck,
}

impl Family {
    pub fn name(self) -> &'static str {
        match self {
            Family::Xbox => "Xbox-style",
            Family::PlayStation => "PlayStation",
            Family::Nintendo => "Nintendo",
            Family::SteamDeck => "Steam Deck",
        }
    }
}

/// What kind of controller this is, from SDL's controller type (and its name).
pub fn family(p: &GameController) -> Family {
    let t = unsafe {
        let raw = sdl2::sys::SDL_GameControllerFromInstanceID(p.instance_id() as i32);
        if raw.is_null() { 0 } else { sdl2::sys::SDL_GameControllerGetType(raw) as i32 }
    };
    // Under Steam the Deck's pad shows up as a virtual Xbox pad; SteamOS sets SteamDeck=1.
    if std::env::var("SteamDeck").map(|v| v == "1").unwrap_or(false) || p.name().to_lowercase().contains("steam deck") {
        return Family::SteamDeck;
    }
    match t {
        3 | 4 | 7 => Family::PlayStation,
        5 | 11 | 12 | 13 => Family::Nintendo,
        _ => {
            let n = p.name().to_lowercase();
            if n.contains("playstation") || n.contains("dualsense") || n.contains("dualshock") || n.contains("ps4") || n.contains("ps5") {
                Family::PlayStation
            } else if n.contains("nintendo") || n.contains("switch") || n.contains("joy-con") || n.contains("8bitdo") && n.contains("pro") {
                Family::Nintendo
            } else {
                Family::Xbox
            }
        }
    }
}

/// Do the face buttons follow the letters printed on them (an Xbox pad's bottom button
/// is A) or their positions on a Nintendo console (bottom is B)? `setting` is the
/// library's `button_layout`: "auto", "xbox" (letters) or "nintendo" (positions).
pub fn by_letter(setting: &str, fam: Family) -> bool {
    match setting {
        "nintendo" => false,
        "xbox" => true,
        // Auto: letters on Xbox-style pads (that's how most people read "press A");
        // Nintendo pads have the console's own layout; PlayStation has no letters.
        _ => matches!(fam, Family::Xbox | Family::SteamDeck),
    }
}

// ---- actions -----------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dev {
    Keyboard,
    Pad,
}

pub struct Action {
    pub id: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    /// libretro joypad id for game buttons; None for Lantern hotkeys.
    pub retro: Option<u16>,
}

pub const GAME: [Action; 14] = [
    Action { id: "up", name: "Up", desc: "", retro: Some(4) },
    Action { id: "down", name: "Down", desc: "", retro: Some(5) },
    Action { id: "left", name: "Left", desc: "", retro: Some(6) },
    Action { id: "right", name: "Right", desc: "", retro: Some(7) },
    Action { id: "a", name: "A", desc: "", retro: Some(8) },
    Action { id: "b", name: "B", desc: "", retro: Some(0) },
    Action { id: "x", name: "X", desc: "", retro: Some(9) },
    Action { id: "y", name: "Y", desc: "", retro: Some(1) },
    Action { id: "l", name: "L", desc: "", retro: Some(10) },
    Action { id: "r", name: "R", desc: "", retro: Some(11) },
    Action { id: "zl", name: "ZL", desc: "", retro: Some(12) },
    Action { id: "zr", name: "ZR", desc: "", retro: Some(13) },
    Action { id: "start", name: "Start", desc: "", retro: Some(3) },
    Action { id: "select", name: "Select", desc: "", retro: Some(2) },
];

pub const HOTKEYS: [Action; 10] = [
    Action { id: "menu", name: "Pause menu", desc: "Opens Lantern's menu over the game (save states, speed, route guide, quit).", retro: None },
    Action { id: "ff_hold", name: "Fast-forward (hold)", desc: "Runs the game faster while held, at the speed set in Settings.", retro: None },
    Action { id: "ff_toggle", name: "Fast-forward on / off", desc: "Switches fast-forward on and leaves it on until pressed again.", retro: None },
    Action { id: "reset", name: "Soft reset", desc: "Restarts the game, like turning the console off and on. Unsaved progress is lost.", retro: None },
    Action { id: "save_state", name: "Save state", desc: "Opens the pause menu on Save state to pick a slot.", retro: None },
    Action { id: "load_state", name: "Load state", desc: "Goes back to the newest save state.", retro: None },
    Action { id: "route_panel", name: "Route guide panel", desc: "Shows the panel with where you are, your party and the wild Pokémon here; again for shiny icons, a third time hides it.", retro: None },
    Action { id: "hunt_count", name: "Hunt counter +1", desc: "Adds one to the shiny hunt counter (Pause → Hunt counter).", retro: None },
    Action { id: "swap_screens", name: "Swap DS screens", desc: "DS games shown side by side: swaps which screen is on the left.", retro: None },
    Action { id: "fullscreen", name: "Full screen", desc: "Switches between a window and full screen.", retro: None },
];

/// Game buttons the console has, in display order.
pub fn game_buttons(system: &str) -> Vec<&'static Action> {
    let ids: &[&str] = match system {
        "3ds" => &["up", "down", "left", "right", "a", "b", "x", "y", "l", "r", "zl", "zr", "start", "select"],
        "nds" => &["up", "down", "left", "right", "a", "b", "x", "y", "l", "r", "start", "select"],
        "gb" | "gbc" => &["up", "down", "left", "right", "a", "b", "start", "select"],
        _ => &["up", "down", "left", "right", "a", "b", "l", "r", "start", "select"],
    };
    ids.iter().filter_map(|i| GAME.iter().find(|a| a.id == *i)).collect()
}

pub fn action(id: &str) -> Option<&'static Action> {
    GAME.iter().chain(HOTKEYS.iter()).find(|a| a.id == id)
}

fn k(s: Scancode) -> Inp {
    Inp::Key(s as i32)
}
fn p(b: PadB) -> Inp {
    Inp::Pad(b)
}
fn ch(mut v: Vec<Inp>) -> Chord {
    v.sort();
    v
}

/// Running on a Steam Deck? (Valve hardware per the firmware, or Steam's own flag.)
pub fn steam_deck() -> bool {
    static DECK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *DECK.get_or_init(|| {
        let read = |f: &str| std::fs::read_to_string(format!("/sys/devices/virtual/dmi/id/{f}")).unwrap_or_default();
        std::env::var("SteamDeck").map(|v| v == "1").unwrap_or(false)
            || (read("board_vendor").trim() == "Valve" && matches!(read("product_name").trim(), "Jupiter" | "Galileo"))
    })
}

/// Built-in bindings. Controller hotkeys use only buttons no game sees (Home / Guide,
/// stick clicks, and on GBA / DS the triggers), so they never press anything in-game.
pub fn defaults(id: &str, dev: Dev, letters: bool) -> Vec<Chord> {
    defaults_for(id, dev, letters, steam_deck())
}

/// `defaults`, for a Steam Deck or not. In Steam's Game Mode the Steam button (Guide)
/// never reaches Lantern, so on a Deck the pause menu is both stick clicks together;
/// one stick click alone still works, on release (R3 fast-forward, L3 route guide).
/// Save / load state are in the pause menu.
fn defaults_for(id: &str, dev: Dev, letters: bool, deck: bool) -> Vec<Chord> {
    use PadB::*;
    use Scancode as S;
    let one = |i: Inp| vec![vec![i]];
    match dev {
        Dev::Keyboard => match id {
            "up" => one(k(S::Up)),
            "down" => one(k(S::Down)),
            "left" => one(k(S::Left)),
            "right" => one(k(S::Right)),
            "a" => one(k(S::X)),
            "b" => one(k(S::Z)),
            "x" => one(k(S::S)),
            "y" => one(k(S::A)),
            "l" => one(k(S::Q)),
            "r" => one(k(S::W)),
            "zl" => one(k(S::Num1)),
            "zr" => one(k(S::Num2)),
            "start" => one(k(S::Return)),
            "select" => one(k(S::RShift)),
            "menu" => one(k(S::Escape)),
            "ff_hold" => one(k(S::Tab)),
            "ff_toggle" => one(k(S::Grave)),
            "reset" => vec![ch(vec![k(S::LCtrl), k(S::R)])],
            "save_state" => one(k(S::F2)),
            "load_state" => one(k(S::F4)),
            "route_panel" => one(k(S::H)),
            "hunt_count" => one(k(S::Equals)),
            "swap_screens" => one(k(S::F3)),
            "fullscreen" => one(k(S::F11)),
            _ => vec![],
        },
        Dev::Pad => {
            // Face buttons: by letter (Xbox A = game A) or by position (east = A, like
            // the DS / 3DS / GBA, whose A is the right-hand button).
            let (a, b, x, y) = if letters { (South, East, West, North) } else { (East, South, North, West) };
            match id {
                "up" => one(p(Up)),
                "down" => one(p(Down)),
                "left" => one(p(Left)),
                "right" => one(p(Right)),
                "a" => one(p(a)),
                "b" => one(p(b)),
                "x" => one(p(x)),
                "y" => one(p(y)),
                "l" => one(p(LB)),
                "r" => one(p(RB)),
                "zl" => one(p(LT)),
                "zr" => one(p(RT)),
                "start" => one(p(Start)),
                "select" => one(p(Back)),
                "menu" if deck => vec![vec![p(Guide)], ch(vec![p(L3), p(R3)])],
                "ff_toggle" if deck => one(p(R3)),
                "route_panel" if deck => one(p(L3)),
                "swap_screens" if deck => vec![],
                "menu" => one(p(Guide)),
                "ff_toggle" => vec![ch(vec![p(L3), p(R3)])],
                "reset" => vec![ch(vec![p(Guide), p(Start)])],
                "save_state" => vec![ch(vec![p(Guide), p(RB)])],
                "load_state" => vec![ch(vec![p(Guide), p(LB)])],
                "route_panel" => one(p(R3)),
                "swap_screens" => one(p(L3)),
                _ => vec![],
            }
        }
    }
}

// ---- stored changes ----------------------------------------------------------

#[derive(Serialize, Deserialize, Default, Clone, PartialEq)]
pub struct Layer {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub keyboard: BTreeMap<String, Vec<String>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub controller: BTreeMap<String, Vec<String>>,
}

impl Layer {
    fn map(&self, dev: Dev) -> &BTreeMap<String, Vec<String>> {
        match dev {
            Dev::Keyboard => &self.keyboard,
            Dev::Pad => &self.controller,
        }
    }
    fn map_mut(&mut self, dev: Dev) -> &mut BTreeMap<String, Vec<String>> {
        match dev {
            Dev::Keyboard => &mut self.keyboard,
            Dev::Pad => &mut self.controller,
        }
    }
    fn is_empty(&self) -> bool {
        self.keyboard.is_empty() && self.controller.is_empty()
    }
}

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Stored {
    #[serde(default)]
    pub all: Layer,
    /// Changes for single games, by title.
    #[serde(default)]
    pub game: BTreeMap<String, Layer>,
}

fn path() -> std::path::PathBuf {
    config_dir().join("controls.toml")
}

pub fn load() -> Stored {
    std::fs::read_to_string(path()).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default()
}

pub fn save(s: &Stored) -> Result<(), String> {
    let mut s = s.clone();
    s.game.retain(|_, l| !l.is_empty());
    let text = toml::to_string(&s).map_err(|e| e.to_string())?;
    let head = "# Lantern controls: only changes from the built-in layout are stored here.\n# Edit them in Lantern: Settings → Controls.\n\n";
    write_atomic(&path(), (head.to_string() + &text).as_bytes()).map_err(|e| e.to_string())
}

/// Where a binding comes from.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Source {
    Default,
    AllGames,
    ThisGame,
}

/// The bindings in effect for one action: game changes, else All-games changes, else
/// the built-in default.
pub fn effective(st: &Stored, game: Option<&str>, id: &str, dev: Dev, letters: bool) -> (Vec<Chord>, Source) {
    let parse = |v: &Vec<String>| v.iter().filter_map(|s| parse_chord(s, dev)).collect::<Vec<_>>();
    if let Some(v) = game.and_then(|g| st.game.get(g)).and_then(|l| l.map(dev).get(id)) {
        return (parse(v), Source::ThisGame);
    }
    if let Some(v) = st.all.map(dev).get(id) {
        return (parse(v), Source::AllGames);
    }
    (defaults(id, dev, letters), Source::Default)
}

/// Sets (or with None, removes the change for) one action at one level.
pub fn set(st: &mut Stored, game: Option<&str>, id: &str, dev: Dev, chords: Option<Vec<Chord>>) {
    let layer = match game {
        Some(g) => st.game.entry(g.to_string()).or_default(),
        None => &mut st.all,
    };
    match chords {
        Some(c) => {
            layer.map_mut(dev).insert(id.to_string(), c.iter().map(chord_str).collect());
        }
        None => {
            layer.map_mut(dev).remove(id);
        }
    }
}

pub fn clear_level(st: &mut Stored, game: Option<&str>, dev: Dev) {
    match game {
        Some(g) => {
            if let Some(l) = st.game.get_mut(g) {
                l.map_mut(dev).clear();
            }
        }
        None => st.all.map_mut(dev).clear(),
    }
}

/// Clashes for one system: an input used by two game buttons, a hotkey that is exactly
/// another binding, or a hotkey made only of buttons the game also sees (it would press
/// them in-game too). Returns (action id, explanation) for each problem.
pub fn conflicts(st: &Stored, game: Option<&str>, system: &str, dev: Dev, letters: bool, fam: Family) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    let buttons = game_buttons(system);
    let mut game_inputs: BTreeMap<Inp, &'static str> = BTreeMap::new();
    for a in &buttons {
        for c in effective(st, game, a.id, dev, letters).0 {
            for i in c {
                if let Some(other) = game_inputs.insert(i, a.name) {
                    if other != a.name {
                        out.push((a.id, format!("{} also presses {other}", chord_label(&vec![i], fam))));
                    }
                }
            }
        }
    }
    let mut seen: Vec<(Chord, &'static str)> = Vec::new();
    for h in HOTKEYS.iter() {
        if h.id == "swap_screens" && system != "nds" {
            continue;
        }
        for c in effective(st, game, h.id, dev, letters).0 {
            if let Some((_, other)) = seen.iter().find(|(s, _)| *s == c) {
                out.push((h.id, format!("same as {other}")));
            }
            if c.iter().all(|i| game_inputs.contains_key(i)) {
                let names: Vec<&str> = c.iter().filter_map(|i| game_inputs.get(i).copied()).collect();
                out.push((h.id, format!("also presses {} in the game", names.join(" + "))));
            }
            seen.push((c, h.name));
        }
    }
    out
}

// ---- reading input while playing ---------------------------------------------

/// Turns the keyboard and controllers into game buttons and hotkey presses.
pub struct Mapper {
    game: Vec<(u16, Chord)>,
    hot: Vec<(&'static str, Chord)>,
    prev: BTreeSet<Inp>,
    /// Inputs that completed a hotkey: kept away from the game until released.
    consumed: BTreeSet<Inp>,
    /// Hotkeys that are part of a bigger chord fire on release; these are waiting.
    armed: BTreeSet<usize>,
    resync: bool,
    /// The left stick also works as the D-pad (GBA / DS, which have no stick).
    pub stick_dpad: bool,
}

pub struct Frame {
    pub buttons: u16,
    pub analog: [[i16; 2]; 2],
    /// Hotkeys pressed this frame.
    pub fired: Vec<&'static str>,
    /// Fast-forward is being held.
    pub ff_hold: bool,
}

impl Mapper {
    /// `triggers_to_game`: a PokeDaisy core, whose quick menu, companion and HUD cursor
    /// sit on X, Y, L2 and R2, so those reach the game even on GBA / DS, whose own games
    /// have no such buttons.
    pub fn new(game: Option<&str>, system: &str, letters: bool, triggers_to_game: bool) -> Mapper {
        let st = load();
        let mut g = Vec::new();
        let mut hot = Vec::new();
        for dev in [Dev::Keyboard, Dev::Pad] {
            let mut buttons = game_buttons(system);
            if triggers_to_game {
                for id in ["x", "y"] {
                    if !buttons.iter().any(|a| a.id == id) {
                        buttons.extend(GAME.iter().find(|a| a.id == id));
                    }
                }
            }
            for a in buttons {
                for c in effective(&st, game, a.id, dev, letters).0 {
                    g.push((a.retro.unwrap_or(0), c));
                }
            }
            for h in HOTKEYS.iter() {
                if h.id == "swap_screens" && system != "nds" {
                    continue;
                }
                for c in effective(&st, game, h.id, dev, letters).0 {
                    hot.push((h.id, c));
                }
            }
        }
        if triggers_to_game && !g.iter().any(|(id, _)| *id == 12 || *id == 13) {
            g.push((12, vec![p(PadB::LT)]));
            g.push((13, vec![p(PadB::RT)]));
        }
        Mapper { game: g, hot, prev: BTreeSet::new(), consumed: BTreeSet::new(), armed: BTreeSet::new(), resync: true, stick_dpad: matches!(system, "gba" | "gb" | "gbc" | "nds") }
    }

    /// Call when Lantern's menu closes: buttons still held don't count as new presses.
    pub fn resync(&mut self) {
        self.resync = true;
    }

    pub fn sample(&mut self, kb: &KeyboardState, pads: &[GameController]) -> Frame {
        let mut now: BTreeSet<Inp> = kb.pressed_scancodes().map(|s| Inp::Key(s as i32)).collect();
        let mut analog = [[0i16; 2]; 2];
        for pd in pads {
            for b in PAD_ALL {
                if b.held(pd) {
                    now.insert(Inp::Pad(b));
                }
            }
            let (lx, ly) = (pd.axis(Axis::LeftX), pd.axis(Axis::LeftY));
            analog[0] = [lx, ly];
            analog[1] = [pd.axis(Axis::RightX), pd.axis(Axis::RightY)];
            if self.stick_dpad {
                for (on, b) in [(lx < -16000, PadB::Left), (lx > 16000, PadB::Right), (ly < -16000, PadB::Up), (ly > 16000, PadB::Down)] {
                    if on {
                        now.insert(Inp::Pad(b));
                    }
                }
            }
        }
        if self.resync {
            self.resync = false;
            self.consumed = now.clone();
            self.prev = now.clone();
            self.armed.clear();
        }
        let sub = |c: &Chord, s: &BTreeSet<Inp>| c.iter().all(|i| s.contains(i));
        let mut fired = Vec::new();
        let mut ff_hold = false;
        let mut blocked: BTreeSet<Inp> = BTreeSet::new();
        for (i, (id, c)) in self.hot.iter().enumerate() {
            let (was, is) = (sub(c, &self.prev), sub(c, &now));
            let used = c.iter().any(|x| self.consumed.contains(x));
            let has_bigger = self.hot.iter().any(|(_, o)| o.len() > c.len() && c.iter().all(|x| o.contains(x)));
            if *id == "ff_hold" {
                if is && !used {
                    ff_hold = true;
                    blocked.extend(c.iter().copied());
                }
                continue;
            }
            if has_bigger {
                // e.g. Home alone vs Home + Start: Home's action waits for release.
                if is && !used {
                    self.armed.insert(i);
                    blocked.extend(c.iter().copied());
                } else if !is && self.armed.remove(&i) && !used {
                    fired.push(*id);
                }
            } else if is && !was && !used {
                fired.push(*id);
                self.consumed.extend(c.iter().copied());
            }
        }
        // A bigger chord that fired cancels the smaller ones waiting inside it.
        let consumed = self.consumed.clone();
        self.armed.retain(|i| !self.hot[*i].1.iter().any(|x| consumed.contains(x)));
        blocked.extend(self.consumed.iter().copied());
        let free: BTreeSet<Inp> = now.difference(&blocked).copied().collect();
        let mut buttons = 0u16;
        for (id, c) in &self.game {
            if sub(c, &free) {
                buttons |= 1 << id;
            }
        }
        self.consumed.retain(|x| now.contains(x));
        self.prev = now;
        Frame { buttons, analog, fired, ff_hold }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_have_no_conflicts() {
        let st = Stored::default();
        for sys in ["gba", "nds", "3ds"] {
            for dev in [Dev::Keyboard, Dev::Pad] {
                for letters in [true, false] {
                    let c = conflicts(&st, None, sys, dev, letters, Family::Xbox);
                    assert!(c.is_empty(), "{sys} {dev:?} {letters}: {c:?}");
                }
            }
        }
    }

    #[test]
    fn steam_deck_defaults() {
        let d = |id| defaults_for(id, Dev::Pad, true, true);
        // The pause menu works without the Steam button, and nothing clashes.
        assert!(d("menu").contains(&ch(vec![p(PadB::L3), p(PadB::R3)])));
        let mut seen: Vec<Chord> = Vec::new();
        for h in HOTKEYS.iter() {
            for c in d(h.id) {
                assert!(!seen.contains(&c), "{} reuses {c:?}", h.id);
                seen.push(c);
            }
        }
    }

    #[test]
    fn chords_round_trip() {
        let c = ch(vec![k(Scancode::LCtrl), k(Scancode::R)]);
        assert_eq!(parse_chord(&chord_str(&c), Dev::Keyboard), Some(c));
        let c = ch(vec![p(PadB::Guide), p(PadB::Start)]);
        assert_eq!(parse_chord(&chord_str(&c), Dev::Pad), Some(c));
    }
}

// ---- the controller in use -----------------------------------------------------

static FAMILY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static PAD_NAME: std::sync::RwLock<String> = std::sync::RwLock::new(String::new());
/// What was used last: 0 nothing yet / a pad just connected, 1 a controller, 2 the keyboard.
static LAST_INPUT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// Draw pad buttons whatever was used last (the Guide page, the on-screen keyboard).
static FORCE_PAD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Notes whether a raw event came from the keyboard or a controller, so the hints can
/// follow it. The mouse never counts (mice drift), and nor does a stick barely moved.
pub fn note_input(ev: &sdl2::event::Event) {
    use sdl2::event::Event;
    let v = match ev {
        Event::KeyDown { .. } => 2,
        Event::ControllerButtonDown { .. } => 1,
        Event::ControllerAxisMotion { value, .. } if value.unsigned_abs() > 16000 => 1,
        _ => return,
    };
    LAST_INPUT.store(v, std::sync::atomic::Ordering::Relaxed);
}

/// Should hints name keyboard keys? Yes when the keyboard was used last or no
/// controller is connected.
pub fn hint_keys() -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    !FORCE_PAD.load(Relaxed) && (pad_name().is_none() || LAST_INPUT.load(Relaxed) == 2)
}

/// Runs `f` with hints drawn as controller buttons.
pub fn with_pad_hints<R>(f: impl FnOnce() -> R) -> R {
    use std::sync::atomic::Ordering::Relaxed;
    let was = FORCE_PAD.swap(true, Relaxed);
    let r = f();
    FORCE_PAD.store(was, Relaxed);
    r
}

/// Remembers the most recently connected controller (labels and defaults follow it).
pub fn note_pad(p: &GameController) {
    let f = family(p);
    FAMILY.store(match f { Family::Xbox => 0, Family::PlayStation => 1, Family::Nintendo => 2, Family::SteamDeck => 3 }, std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut n) = PAD_NAME.write() {
        *n = p.name();
    }
    LAST_INPUT.store(0, std::sync::atomic::Ordering::Relaxed);
}

pub fn pad_family() -> Family {
    // Test hook: LANTERN_TEST_PAD=xbox|ps|nintendo|deck draws hints for that pad.
    if let Ok(t) = std::env::var("LANTERN_TEST_PAD") {
        return match t.as_str() {
            "ps" => Family::PlayStation,
            "nintendo" => Family::Nintendo,
            "deck" => Family::SteamDeck,
            _ => Family::Xbox,
        };
    }
    match FAMILY.load(std::sync::atomic::Ordering::Relaxed) {
        1 => Family::PlayStation,
        2 => Family::Nintendo,
        3 => Family::SteamDeck,
        _ => Family::Xbox,
    }
}

/// Name of the connected controller, if any.
pub fn pad_name() -> Option<String> {
    if let Ok(t) = std::env::var("LANTERN_TEST_PAD") {
        return Some(t);
    }
    PAD_NAME.read().ok().map(|n| n.clone()).filter(|n| !n.is_empty())
}

pub fn forget_pad() {
    if let Ok(mut n) = PAD_NAME.write() {
        n.clear();
    }
}
