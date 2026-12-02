//! Settings screen. Every row has a plain description shown at the bottom.

use crate::config::{config_dir, write_atomic, Library};
use crate::gfx::{Align, Gfx, Hit};
use crate::settings::{self, ff_label, with_alpha, CHIP_STYLES, FF_SPEEDS, THEMES};
use crate::ui::{self, Popup};
use crate::update::{self, State as Upd};
use sdl2::event::Event;
use sdl2::keyboard::Keycode;
use sdl2::pixels::Color;

const WHITE: Color = Color::RGBA(255, 255, 255, 255);

pub enum Act {
    None,
    Close,
    /// Open Settings → Controls.
    Controls,
    /// Open the explorer to import console files.
    Import,
    /// An update was installed: start the new Lantern and quit this one.
    Restart,
}

pub struct SettingsView {
    sel: usize,
    pub typing: bool,
    typed: String,
    /// The app should read the clipboard and call `paste`.
    pub want_paste: bool,
    /// Which service the key being pasted or typed is for.
    key_for: Svc,
    pub toast: Option<String>,
    /// library.toml changed (button layout / DS screens): the app reloads it.
    pub reload: bool,
    popup: Option<Popup>,
    /// The guide page is open, scrolled this many lines.
    guide: Option<usize>,
}

/// Row index of the updates button.
const UPDATES: usize = 9;

/// Choices for "Save backups kept".
const BACKUPS: [u32; 5] = [3, 5, 10, 20, 50];

/// Artwork services whose API key Settings stores.
#[derive(Clone, Copy, PartialEq)]
enum Svc {
    SteamGridDb,
    TheGamesDb,
}

impl Svc {
    fn name(self) -> &'static str {
        match self {
            Svc::SteamGridDb => "SteamGridDB",
            Svc::TheGamesDb => "TheGamesDB",
        }
    }
}

fn key_path(svc: Svc) -> std::path::PathBuf {
    config_dir().join(match svc {
        Svc::SteamGridDb => "steamgriddb-key.txt",
        Svc::TheGamesDb => "thegamesdb-key.txt",
    })
}

fn has_key(svc: Svc) -> bool {
    std::fs::read_to_string(key_path(svc)).map(|k| k.trim().len() >= 16).unwrap_or(false)
}

/// Replaces `key = ...` in library.toml (adds it at the top if missing).
pub fn set_library_value(key: &str, value: &str) -> Result<(), String> {
    let p = Library::path();
    let text = std::fs::read_to_string(&p).map_err(|e| e.to_string())?;
    let line = format!("{key} = {value:?}");
    let mut found = false;
    let mut out: Vec<String> = text
        .lines()
        .map(|l| {
            if !found && l.trim_start().starts_with(&format!("{key} =")) {
                found = true;
                line.clone()
            } else {
                l.to_string()
            }
        })
        .collect();
    if !found {
        out.insert(0, line);
    }
    write_atomic(&p, (out.join("\n") + "\n").as_bytes()).map_err(|e| e.to_string())
}

/// One settings row: label, current value (dropdown rows), description.
struct Item {
    label: &'static str,
    value: Option<String>,
    desc: &'static str,
}

impl SettingsView {
    pub fn new() -> Self {
        SettingsView { sel: 0, typing: false, typed: String::new(), want_paste: false, key_for: Svc::SteamGridDb, toast: None, reload: false, popup: None, guide: None }
    }

    fn items(&self, lib: &Library) -> Vec<Item> {
        let s = settings::get();
        let fam = crate::controls::pad_family();
        vec![
            Item { label: "Theme", value: Some(s.theme.clone()), desc: "Colour palette for Lantern's menus and backgrounds. Retro is the green of an old handheld's screen." },
            Item {
                label: "Button chips",
                value: Some(CHIP_STYLES.iter().find(|c| c.0 == s.chip_style).map(|c| c.1).unwrap_or(CHIP_STYLES[0].1).to_string()),
                desc: "How button hints look. Controller colours: each face button in your pad's own colours. Monochrome: white chips. Dark: dark chips, white letters. Black: black chips with only the letter coloured.",
            },
            Item {
                label: "Fast-forward speed",
                value: Some(ff_label(s.ff_speed)),
                desc: "How fast games run with fast-forward (hold Tab, or the hotkey you set in Controls). Max runs as fast as your computer can; sound is muted meanwhile.",
            },
            Item {
                label: "Face buttons",
                value: Some(match lib.button_layout.as_str() {
                    "xbox" => "By letter".into(),
                    "nintendo" => "By position".into(),
                    _ => format!("Auto ({})", if crate::controls::by_letter("auto", fam) { "by letter" } else { "by position" }),
                }),
                desc: "By letter: the button marked A is A (Xbox-style pads). By position: the right-hand face button is A, as on the DS, 3DS and GBA. Auto picks for the controller you plug in.",
            },
            Item {
                label: "DS screens",
                value: Some(if lib.ds_screens == "stacked" { "Stacked".into() } else { "Side by side".into() }),
                desc: "Side by side makes both screens as big as possible on a wide monitor; Stacked keeps them one above the other like the real console.",
            },
            Item {
                label: "Route guide panel",
                value: Some(if s.route_hud { "Shown".into() } else { "Hidden".into() }),
                desc: "The panel beside the game: where you are, your party, and every wild Pokémon that can appear there. Its hotkey (H / right-stick click) shows / hides it while playing.",
            },
            Item {
                label: "Poké Bank pictures",
                value: Some(if crate::sprites::pokesprite_first() { "PokéSprite gen 8".into() } else { "From your games".into() }),
                desc: "With your PokéSprite zip imported (Import console files…), the Poké Bank and Pokédex show its gen 8 icons for every Pokémon and form, all at one scale. Without it, sprites are read from your games. A fan game's own Pokémon always use the game's sprite.",
            },
            Item {
                label: "Save backups kept",
                value: Some(s.backups_kept.to_string()),
                desc: "How many save backups per game stay as plain files. Older ones are compressed into older-backups.zip in the same folder (~/.local/share/lantern/bank/backups), never deleted.",
            },
            Item {
                label: "SteamGridDB key",
                value: Some(if has_key(Svc::SteamGridDb) { "Added ✓".into() } else { "Not added".into() }),
                desc: "Optional. With a free key from steamgriddb.com (Preferences → API), Add Game's online search also finds covers, backgrounds and logos for fan games and ROM hacks. Stored only on this computer.",
            },
            Item {
                label: "TheGamesDB key",
                value: Some(if has_key(Svc::TheGamesDb) { "Added ✓".into() } else { "Not added".into() }),
                desc: "Optional. With a free API key from TheGamesDB (request one at thegamesdb.net), Add Game's online search and Fetch Art also find box art, backgrounds and logos for console games. Stored only on this computer.",
            },
            Item {
                label: update_label(),
                value: None,
                desc: "Lantern never updates on its own. Press A to check GitHub for a new version, then again to update now; it's installed only if it's signed with Lantern's release key. Your library, saves and settings are kept.",
            },
            Item { label: "Controls…", value: None, desc: "Keyboard and controller buttons for games, Lantern's hotkeys (fast-forward, soft reset, save states…), and controls for single games." },
            Item {
                label: "Import console files…",
                value: None,
                desc: "Your own 3DS keys (aes_keys.txt), seeddb.bin, boot9 / boot11, DS bios7 / bios9 / firmware and GBA BIOS: pick a zip, 7z, folder or single file. Each file is checked, then copied into Lantern and ~/Games/System Files; anything it replaces is kept as .old.",
            },
            Item { label: "Guide…", value: None, desc: "How to use Lantern, and where it keeps your games, saves, backups and settings." },
            Item { label: "Back", value: None, desc: "Return to the library. Settings are saved as you change them." },
        ]
    }

    /// Options for a dropdown row, and which one is current.
    fn options(&self, i: usize, lib: &Library) -> Option<(Vec<String>, usize)> {
        let s = settings::get();
        Some(match i {
            0 => (THEMES.iter().map(|t| t.name.to_string()).collect(), THEMES.iter().position(|t| t.name == s.theme).unwrap_or(0)),
            1 => (CHIP_STYLES.iter().map(|c| c.1.to_string()).collect(), CHIP_STYLES.iter().position(|c| c.0 == s.chip_style).unwrap_or(0)),
            2 => (FF_SPEEDS.iter().map(|v| ff_label(*v)).collect(), FF_SPEEDS.iter().position(|v| *v == s.ff_speed).unwrap_or(0)),
            3 => (
                vec!["Auto (match my controller)".into(), "By letter".into(), "By position".into()],
                match lib.button_layout.as_str() {
                    "xbox" => 1,
                    "nintendo" => 2,
                    _ => 0,
                },
            ),
            4 => (vec!["Side by side".into(), "Stacked".into()], (lib.ds_screens == "stacked") as usize),
            5 => (vec!["Shown".into(), "Hidden".into()], (!s.route_hud) as usize),
            7 => (BACKUPS.iter().map(|n| n.to_string()).collect(), BACKUPS.iter().position(|n| *n == s.backups_kept).unwrap_or(1)),
            8 | 9 => (vec!["Paste key from clipboard".into(), "Type the key".into(), "Remove key".into()], 0),
            _ => return None,
        })
    }

    fn choose(&mut self, row: usize, k: usize) {
        let mut s = settings::get();
        match row {
            0 => {
                s.theme = THEMES[k.min(THEMES.len() - 1)].name.into();
                settings::save(&s);
            }
            1 => {
                s.chip_style = CHIP_STYLES[k.min(CHIP_STYLES.len() - 1)].0.into();
                settings::save(&s);
            }
            2 => {
                s.ff_speed = FF_SPEEDS[k.min(FF_SPEEDS.len() - 1)];
                settings::save(&s);
            }
            3 => {
                if let Err(e) = set_library_value("button_layout", ["auto", "xbox", "nintendo"][k.min(2)]) {
                    self.toast = Some(e);
                }
                self.reload = true;
            }
            4 => {
                if let Err(e) = set_library_value("ds_screens", if k == 1 { "stacked" } else { "side_by_side" }) {
                    self.toast = Some(e);
                }
                self.reload = true;
            }
            5 => {
                s.route_hud = k == 0;
                settings::save(&s);
            }
            7 => {
                s.backups_kept = BACKUPS[k.min(BACKUPS.len() - 1)];
                settings::save(&s);
                crate::bank::tidy_backups();
            }
            8 | 9 => {
                self.key_for = if row == 8 { Svc::SteamGridDb } else { Svc::TheGamesDb };
                match k {
                    0 => self.want_paste = true,
                    2 => {
                        self.typing = true;
                        self.typed.clear();
                    }
                    _ => {
                        let _ = std::fs::remove_file(key_path(self.key_for));
                        self.toast = Some(format!("{} key removed", self.key_for.name()));
                    }
                }
            }
            _ => {}
        }
    }

    /// Highlights the row with this label (coming back from a sub-screen).
    pub fn select_label(&mut self, label: &str, lib: &Library) {
        if let Some(i) = self.items(lib).iter().position(|it| it.label == label) {
            self.sel = i;
        }
    }

    pub fn popup_hover(&mut self, i: usize) {
        if let Some(p) = &mut self.popup {
            p.sel = i.min(p.options.len().saturating_sub(1));
        }
    }

    pub fn popup_click(&mut self, i: usize, lib: &Library) {
        self.popup_hover(i);
        self.accept(lib);
    }

    fn store_key(&mut self, k: &str) {
        let k = k.trim();
        let name = self.key_for.name();
        if k.len() < 16 || !k.chars().all(|c| c.is_ascii_alphanumeric()) {
            self.toast = Some(format!("That doesn't look like a {name} key (it's a long string of letters and numbers)"));
            return;
        }
        match write_atomic(&key_path(self.key_for), k.as_bytes()) {
            Ok(_) => self.toast = Some(format!("{name} key saved")),
            Err(e) => self.toast = Some(format!("Couldn't save the key: {e}")),
        }
    }

    pub fn paste(&mut self, text: Option<String>) {
        self.want_paste = false;
        match text {
            Some(t) if !t.trim().is_empty() => self.store_key(&t),
            _ => self.toast = Some("The clipboard is empty".into()),
        }
    }

    pub fn text_event(&mut self, ev: &Event) -> bool {
        match ev {
            Event::TextInput { text, .. } => self.typed.push_str(text),
            Event::KeyDown { keycode: Some(Keycode::Backspace), .. } => {
                self.typed.pop();
            }
            Event::KeyDown { keycode: Some(Keycode::Return | Keycode::KpEnter), .. } => {
                self.typing = false;
                let t = std::mem::take(&mut self.typed);
                self.store_key(&t);
            }
            Event::KeyDown { keycode: Some(Keycode::Escape), .. } => {
                self.typing = false;
                self.typed.clear();
            }
            _ => return false,
        }
        true
    }

    pub fn click(&mut self, i: usize) -> bool {
        if self.popup.is_some() {
            return false;
        }
        self.sel = i;
        true
    }

    pub fn nav(&mut self, up: bool, down: bool, back: bool, lib: &Library) -> Act {
        if let Some(s) = &mut self.guide {
            if back {
                self.guide = None;
            } else if up {
                *s = s.saturating_sub(1);
            } else if down {
                *s = (*s + 1).min(GUIDE.len().saturating_sub(1));
            }
            return Act::None;
        }
        if let Some(p) = &mut self.popup {
            if back {
                self.popup = None;
            } else {
                p.nav(up, down);
            }
            return Act::None;
        }
        let n = self.items(lib).len();
        if up && self.sel > 0 {
            self.sel -= 1;
        }
        if down && self.sel + 1 < n {
            self.sel += 1;
        }
        if back { Act::Close } else { Act::None }
    }

    pub fn accept(&mut self, lib: &Library) -> Act {
        if self.guide.is_some() {
            self.guide = None;
            return Act::None;
        }
        if self.items(lib).get(self.sel).map(|i| i.label) == Some("Guide…") {
            self.guide = Some(0);
            return Act::None;
        }
        if let Some(p) = self.popup.take() {
            self.choose(p.owner, p.sel);
            return Act::None;
        }
        if let Some((o, cur)) = self.options(self.sel, lib) {
            self.popup = Some(Popup::new(self.sel, o, cur));
            return Act::None;
        }
        if self.sel == UPDATES {
            return self.update_pressed();
        }
        match self.items(lib).get(self.sel).map(|i| i.label) {
            Some("Controls…") => Act::Controls,
            Some("Import console files…") => Act::Import,
            // Information only.
            Some("Poké Bank pictures") => Act::None,
            _ => Act::Close,
        }
    }

    /// The updates button: check, then update, then restart. Nothing happens unless pressed.
    fn update_pressed(&mut self) -> Act {
        if !update::supported() {
            self.toast = Some(update::unsupported_reason().into());
            return Act::None;
        }
        match update::state() {
            Upd::Available(_) => update::install(),
            Upd::Installed(_) => return Act::Restart,
            Upd::Checking | Upd::Installing(_) => {}
            Upd::Idle | Upd::UpToDate | Upd::Failed(_) => update::check(),
        }
        Act::None
    }

    pub fn draw(&mut self, gfx: &mut Gfx, lib: &Library, xbox: bool) {
        let th = settings::theme();
        let lw = gfx.lw();
        gfx.canvas.set_draw_color(th.bg);
        gfx.canvas.clear();
        gfx.grad_v(0.0, 0.0, lw, 420.0, with_alpha(th.accent, 255), 70, 0);
        let m = 100.0;
        gfx.text("SETTINGS", 20.0, true, m, 50.0, with_alpha(WHITE, 170), Align::Left);
        gfx.text(if self.guide.is_some() { "Guide" } else { "Lantern" }, 40.0, true, m, 84.0, WHITE, Align::Left);
        if let Some(scroll) = self.guide {
            self.draw_guide(gfx, m, scroll, lw, xbox);
            crate::hints(gfx, &[("B", "Back")], xbox);
            return;
        }
        gfx.text("Everything here works offline.", 20.0, false, m, 140.0, with_alpha(WHITE, 160), Align::Left);
        let items = self.items(lib);
        let w = (lw - 2.0 * m).min(1100.0);
        let mut popup_at = None;
        for (i, it) in items.iter().enumerate() {
            let y = 210.0 + i as f32 * 62.0;
            let on = match &self.popup {
                Some(p) => p.owner == i,
                None => i == self.sel,
            };
            gfx.hit(m - 18.0, y - 8.0, w, 54.0, Hit::Item(4, i));
            if on {
                crate::rounded_rect(gfx, m - 18.0, y - 8.0, w, 54.0, 16.0, WHITE);
            }
            match &it.value {
                Some(v) => {
                    let bx = ui::dropdown_row(gfx, &crate::title_case(it.label), &crate::title_case(v), m, y + 2.0, w, on, true);
                    if self.popup.as_ref().map(|p| p.owner == i).unwrap_or(false) {
                        popup_at = Some((bx, y + 46.0));
                    }
                }
                None => {
                    let c = if on { Color::RGBA(12, 14, 20, 255) } else { WHITE };
                    gfx.text(&crate::title_case(it.label), 22.0, on, m, y + 2.0, c, Align::Left);
                }
            }
        }
        // Description of the highlighted row.
        let dy = 210.0 + items.len() as f32 * 62.0 + 30.0;
        crate::rounded_rect(gfx, m - 18.0, dy - 14.0, w, 130.0, 16.0, th.panel);
        if self.typing {
            let shown = if self.typed.is_empty() { "…".to_string() } else { "•".repeat(self.typed.len().min(40)) };
            gfx.text("Type the key, Enter to save, Esc to cancel:", 19.0, true, m, dy, Color::RGBA(255, 210, 120, 255), Align::Left);
            gfx.text(&shown, 22.0, false, m, dy + 36.0, WHITE, Align::Left);
            gfx.field = Some((m - 18.0, dy - 14.0, w, 130.0));
        } else if let Some(it) = items.get(self.sel) {
            for (k, l) in crate::wrap(gfx, it.desc, 19.0, w - 40.0).iter().enumerate().take(4) {
                gfx.text(l, 19.0, false, m, dy + k as f32 * 27.0, with_alpha(WHITE, 200), Align::Left);
            }
        }
        // Theme swatches.
        let sx = m + w + 40.0;
        if sx + 200.0 < lw {
            for (i, t) in THEMES.iter().enumerate() {
                let y = 210.0 + i as f32 * 44.0;
                crate::rounded_rect(gfx, sx, y, 36.0, 30.0, 8.0, t.accent);
                let cur = t.name == th.name;
                gfx.text(t.name, 18.0, cur, sx + 50.0, y + 3.0, with_alpha(WHITE, if cur { 255 } else { 140 }), Align::Left);
            }
        }
        if let (Some(p), Some((x, y))) = (&mut self.popup, popup_at) {
            p.x = x;
            p.y = y;
            p.w = 360.0;
        }
        if let Some(p) = &self.popup {
            p.draw(gfx);
        }
        if self.popup.is_some() {
            crate::hints(gfx, &[("A", "Choose"), ("B", "Close")], xbox);
        } else {
            crate::hints(gfx, &[("A", "Open"), ("B", "Back")], xbox);
        }
    }
}

/// The updates button's text: what pressing it does next.
fn update_label() -> &'static str {
    if !update::supported() {
        return "Updates";
    }
    match update::state() {
        Upd::Idle => "Check for updates",
        Upd::Checking => "Checking for updates…",
        Upd::UpToDate => "Lantern is up to date",
        Upd::Available(_) => "Update now",
        Upd::Installing(_) => "Updating…",
        Upd::Installed(_) => "Restart to finish updating",
        Upd::Failed(_) => "Update check failed, try again",
    }
}

/// The guide: (heading, text) lines; a heading has empty text. In text, {A} is a
/// controller button (drawn as a badge in the pad's own labels) and [Esc] a keyboard key
/// (drawn as a key cap), so neither reads as an ordinary letter.
const GUIDE: &[(&str, &str)] = &[
    ("Getting started", ""),
    ("", "{X} or [N] opens Add Game: pick a ROM, a fan game's folder or a zip. Lantern recognises the game, sets it up and moves it out of Downloads into ~/Games."),
    ("", "3DS games need your console's keys and raw DS dumps need bios7.bin: Settings → Import console files…"),
    ("", "Release builds include their emulator cores. If a game can't start, Lantern says why when it opens."),
    ("Library", ""),
    ("", "{A} or [Enter] opens a game's menu: Play, which save to use, the route guide, gifts and artwork."),
    ("", "{Y} or [P] Poké Bank · {View} or [V] Saves · {Start} or [S] Settings · {LB} {RB} or [[] []] switch save profile."),
    ("Playing", ""),
    ("", "{Guide} or [Esc] opens the pause menu (on a Steam Deck: click both sticks)."),
    ("", "[F2] save state · [F4] load state · hold [Tab] to fast-forward · [H] route guide panel. On a controller: {Guide}+{RB} save state, {Guide}+{LB} load state, {R3} route guide panel. Change any of them in Settings → Controls…"),
    ("Poké Bank", ""),
    ("", "{A} on a Pokémon: copy or move it between games or into Lantern's own bank, or rename it. {View} or [V] filters, {LB} or [F] searches, {X} or [N] rescans, {B} goes back."),
    ("", "Every save is backed up before it's read or written."),
    ("Where things live", ""),
    ("", "~/Games — your games (ROMs, fan games), patches, gift cards, Game Art, System Files and Imports (e.g. your PokéSprite zip)."),
    ("", "~/.config/lantern — library.toml, settings, controls, art choices and your console keys."),
    ("", "~/.local/share/lantern — saves, save states, play time, Lantern's Pokémon bank, sprites and save backups (bank/backups: the newest 5 per game plus older-backups.zip)."),
    ("", "On Windows these are %APPDATA% and %LOCALAPPDATA%\\lantern; on macOS ~/Library/Application Support/lantern."),
    ("Updates and help", ""),
    ("", "Settings → Check for updates (never automatic). In a terminal: lantern --help, lantern --setup (what each game needs), lantern --tidy (keeps every file in ~/Games)."),
];

/// A piece of a guide line: words, a controller button or a keyboard key.
enum Piece {
    Word(String),
    Pad(String),
    Key(String),
}

fn pieces(text: &str) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let next = rest.find(['{', '[']).unwrap_or(rest.len());
        for w in rest[..next].split_inclusive(' ') {
            if !w.is_empty() {
                out.push(Piece::Word(w.to_string()));
            }
        }
        rest = &rest[next..];
        if rest.is_empty() {
            break;
        }
        let (open, close, pad) = if rest.starts_with('{') { ('{', '}', true) } else { ('[', ']', false) };
        // "[[]" and "[]]" are the bracket keys themselves.
        let end = rest[1..].find(close).map(|e| e + 1).unwrap_or(rest.len() - 1);
        let _ = open;
        // "[]]": the key named "]" (its name is empty up to the first ']').
        let (name, skip) = if rest[1..end].is_empty() && !pad { (close.to_string(), end + 2) } else { (rest[1..end].to_string(), end + 1) };
        out.push(if pad { Piece::Pad(name) } else { Piece::Key(name) });
        rest = &rest[skip.min(rest.len())..];
    }
    out
}

impl SettingsView {
    fn draw_guide(&mut self, gfx: &mut Gfx, m: f32, scroll: usize, lw: f32, xbox: bool) {
        let w = (lw - 2.0 * m).min(1200.0);
        let (size, lh) = (21.0, 34.0);
        // Measuring drops trailing spaces, so a space's width is measured on its own.
        let space = gfx.measure("a a", size, false).0 - gfx.measure("aa", size, false).0;
        let mut y = 160.0;
        for (head, text) in GUIDE.iter().skip(scroll) {
            if y > 950.0 {
                break;
            }
            if !head.is_empty() {
                y += 10.0;
                gfx.text(&head.to_uppercase(), 16.0, true, m, y, with_alpha(WHITE, 150), Align::Left);
                y += 30.0;
                continue;
            }
            let mut x = m;
            for p in pieces(text) {
                let (label, pad) = match &p {
                    Piece::Word(s) => (s.clone(), None),
                    Piece::Pad(b) => (crate::chip_face(b, xbox).0, Some(true)),
                    Piece::Key(k) => (k.clone(), Some(false)),
                };
                let lead = label.len() - label.trim_start().len();
                let trail = label.len() - label.trim_end().len();
                let tw = match pad {
                    None if label.trim().is_empty() => space * label.len() as f32,
                    None => gfx.measure(label.trim(), size, false).0 + space * (lead + trail) as f32,
                    Some(_) => (gfx.measure(&label, 13.0, true).0 + 12.0).max(22.0) + 3.0,
                };
                if x + tw > m + w && x > m {
                    x = m;
                    y += lh;
                }
                match pad {
                    None => {
                        if !label.trim().is_empty() {
                            gfx.text(label.trim(), size, false, x + space * lead as f32, y, WHITE, Align::Left);
                        }
                    }
                    Some(is_pad) => {
                        let bw = tw - 3.0;
                        let (fill, ink) = if is_pad {
                            let Piece::Pad(b) = &p else { unreachable!() };
                            let (_, f, i) = crate::chip_face(b, xbox);
                            (f, i)
                        } else {
                            (Color::RGBA(70, 74, 86, 255), WHITE)
                        };
                        // Small enough to sit in the line like a word.
                        if is_pad {
                            gfx.pill(x, y + 3.0, bw, 22.0, fill);
                        } else {
                            gfx.rounded(x, y + 3.0, bw, 22.0, 5.0, fill);
                        }
                        gfx.text_centered(&label, 13.0 * crate::glyph_scale(&label), true, x + bw / 2.0, y + 14.0, ink);
                    }
                }
                x += tw;
            }
            y += lh + 6.0;
        }
    }
}
