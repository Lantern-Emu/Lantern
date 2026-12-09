//! Settings screen. Every row has a plain description shown at the bottom.

use crate::config::{config_dir, write_atomic, Library};
use crate::gfx::{Align, Gfx, Hit};
use crate::settings::{self, ff_label, fps_label, with_alpha, CHIP_STYLES, FF_SPEEDS, FPS_CAPS, PALETTES};
use crate::ui::{self, Popup};
use crate::update::{self, State as Upd};
use sdl2::event::Event;
use sdl2::keyboard::Keycode;
use sdl2::pixels::Color;
use std::borrow::Cow;
use std::path::PathBuf;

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
    /// Ask about moving an older install's files into ~/Games/Lantern.
    MoveFolder,
    /// Open the explorer to pick a folder of games.
    AddFolder,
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
    /// Google Drive: Some(true) links if needed and syncs every game, Some(false) unlinks.
    pub drive: Option<bool>,
    /// With `drive`: only link the account, sync nothing yet.
    pub drive_link_only: bool,
    popup: Option<Popup>,
    /// The guide page is open, scrolled this many lines.
    guide: Option<usize>,
    /// Which page's rows are shown.
    page: Page,
    /// The selection on each page under the open one, to return to.
    back_sel: Vec<usize>,
    /// The list's scroll, in rows.
    scroll: f32,
    /// The Game folders page's folders and how many games each has, read when it opens.
    folders: Vec<(crate::gamedirs::Folder, usize)>,
}


/// The pages of Settings.
#[derive(Clone, Copy, PartialEq)]
enum Page {
    Main,
    Theme,
    /// Emulator cores: one row per core.
    Cores,
    /// One core's options (the index into `core_list`).
    Core(usize),
    /// Game folders: where the library's games come from (gamedirs.rs).
    Folders,
}

/// The cores in library.toml: (systems' names, core file), one row per core file.
fn core_list(lib: &Library) -> Vec<(String, PathBuf)> {
    const ORDER: [(&str, &str); 5] = [("gba", "Game Boy Advance"), ("gb", "Game Boy"), ("gbc", "Game Boy Color"), ("nds", "DS"), ("3ds", "3DS")];
    let mut sys: Vec<(&String, &String)> = lib.cores.iter().collect();
    sys.sort_by_key(|(k, _)| (ORDER.iter().position(|o| o.0 == k.as_str()).unwrap_or(99), k.to_string()));
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    for (k, v) in sys {
        let name = ORDER.iter().find(|o| o.0 == k.as_str()).map(|o| o.1.to_string()).unwrap_or_else(|| k.to_uppercase());
        let path = crate::config::expand(v);
        match out.iter_mut().find(|o| o.1 == path) {
            Some(o) => o.0 = format!("{} · {name}", o.0),
            None => out.push((name, path)),
        }
    }
    out
}

/// A core's short name: its file without `_libretro` and the extension.
fn core_name(p: &std::path::Path) -> String {
    let s = p.file_stem().unwrap_or_default().to_string_lossy();
    s.trim_end_matches("_libretro").to_string()
}

/// An option's current value: library.toml's if the core offers it, else the default.
fn core_value<'a>(o: &'a crate::retro::CoreOpt, lib: &'a Library) -> Option<&'a String> {
    lib.core_options.get(&o.key).filter(|v| o.choices.contains(v)).or(o.choices.first())
}

/// Choices for "Save backups kept".
const BACKUPS: [u32; 5] = [3, 5, 10, 20, 50];

/// Artwork services whose API key Settings stores.
#[derive(Clone, Copy, PartialEq)]
enum Svc {
    SteamGridDb,
    TheGamesDb,
    /// Not a key: the Discord application id for the Discord status (discord.rs).
    Discord,
}

impl Svc {
    fn name(self) -> &'static str {
        match self {
            Svc::SteamGridDb => "SteamGridDB",
            Svc::TheGamesDb => "TheGamesDB",
            Svc::Discord => "Discord application",
        }
    }
}

fn key_path(svc: Svc) -> std::path::PathBuf {
    config_dir().join(match svc {
        Svc::SteamGridDb => "steamgriddb-key.txt",
        Svc::TheGamesDb => "thegamesdb-key.txt",
        Svc::Discord => return crate::discord::app_id_path(),
    })
}

fn has_key(svc: Svc) -> bool {
    if svc == Svc::Discord {
        return crate::discord::app_id().is_some();
    }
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
    label: Cow<'static, str>,
    value: Option<String>,
    desc: Cow<'static, str>,
}

impl SettingsView {
    pub fn new() -> Self {
        SettingsView { sel: 0, typing: false, typed: String::new(), want_paste: false, key_for: Svc::SteamGridDb, toast: None, reload: false, drive: None, drive_link_only: false, popup: None, guide: None, page: Page::Main, back_sel: Vec::new(), scroll: 0.0, folders: Vec::new() }
    }

    /// Settings opened on the Game folders page (back from adding one).
    pub fn folders(lib: &Library) -> Self {
        let mut v = SettingsView::new();
        v.select_label("Game folders…", lib);
        v.open_page(Page::Folders);
        v.read_folders(lib);
        v
    }

    fn read_folders(&mut self, lib: &Library) {
        let memory = crate::gamedirs::Memory::load();
        self.folders = crate::gamedirs::all(lib)
            .into_iter()
            .map(|f| {
                let n = if f.path.is_dir() { crate::gamedirs::count(&f.path) } else { memory.get(&f.path).len() };
                (f, n)
            })
            .collect();
    }

    fn items(&self, lib: &Library) -> Vec<Item> {
        match self.page {
            Page::Main => self.main_items(lib),
            Page::Theme => self.theme_items(),
            Page::Cores => cores_items(lib),
            Page::Core(i) => core_items(i, lib),
            Page::Folders => folder_items(&self.folders),
        }
    }

    fn main_items(&self, lib: &Library) -> Vec<Item> {
        let s = settings::get();
        let fam = crate::controls::pad_family();
        vec![
            Item {
                label: "Theme…".into(),
                value: Some(format!("{} · {}", crate::deco::preset_name(&s), s.theme)),
                desc: "Pokémon-type themes, or mix your own: decorations, button hints, palette, background. Live preview.".into(),
            },
            Item {
                label: "Fast-forward speed".into(),
                value: Some(ff_label(s.ff_speed)),
                desc: "Speed while fast-forwarding (hold Tab, or your hotkey). Max is as fast as your computer can; sound is muted.".into(),
            },
            Item {
                label: "Frame rate limit".into(),
                value: Some(fps_label(s.fps_cap)),
                desc: "Most frames a second Lantern draws. 60 suits most screens and saves battery; games run at their own speed either way.".into(),
            },
            Item {
                label: "Face buttons".into(),
                value: Some(match lib.button_layout.as_str() {
                    "xbox" => "By letter".into(),
                    "nintendo" => "By position".into(),
                    _ => format!("Auto ({})", if crate::controls::by_letter("auto", fam) { "by letter" } else { "by position" }),
                }),
                desc: "By letter: the button marked A is A (Xbox). By position: the right-hand button is A, like the DS. Auto picks per controller.".into(),
            },
            Item {
                label: "DS screens".into(),
                value: Some(if lib.ds_screens == "stacked" { "Stacked".into() } else { "Side by side".into() }),
                desc: "Side by side: biggest on a wide screen. Stacked: one above the other, like the console.".into(),
            },
            Item {
                label: "Route guide panel".into(),
                value: Some(if s.route_hud { "Shown".into() } else { "Hidden".into() }),
                desc: "The panel beside the game: your place, party and its wild Pokémon. H or R3 while playing: show, shiny icons, hide.".into(),
            },
            Item {
                label: "Bank pictures".into(),
                value: Some(crate::spritefetch::status_line()),
                desc: "A downloads PokéSprite's and PKHeX's box icons (about 3 MB, every Pokémon to #1025, forms, shiny, female, items), each checked by SHA-256. Without them, sprites come from your games.".into(),
            },
            Item {
                label: "Google Drive saves".into(),
                value: Some(crate::gdrive::linked().map(|e| format!("Linked ✓ {e}")).unwrap_or_else(|| "Not linked".into())),
                desc: "Copies your saves to \"Lantern Saves\" on Google Drive, a folder per game; link the same account on another computer or Steam Deck to get them. Newest save wins; the older one is backed up first. Tip: use a new Google account just for Lantern.".into(),
            },
            Item {
                label: "Save backups kept".into(),
                value: Some(s.backups_kept.to_string()),
                desc: "Backups per game kept as files; older ones go into older-backups.zip, never deleted.".into(),
            },
            Item {
                label: "Discord status".into(),
                value: Some(crate::discord::LEVELS.iter().find(|l| l.0 == s.discord_presence).map(|l| l.1).unwrap_or("Off").to_string()),
                desc: "Shows your game (and optionally place, battles, Nuzlocke and team) on Discord. Local Discord app only; needs the app ID below. From the next game.".into(),
            },
            Item {
                label: "Discord app ID".into(),
                value: Some(if has_key(Svc::Discord) { "Added ✓".into() } else { "Not added".into() }),
                desc: "Make an application named Lantern at discord.com/developers/applications and paste its Application ID. Not a secret; stored locally.".into(),
            },
            Item {
                label: "SteamGridDB key".into(),
                value: Some(if has_key(Svc::SteamGridDb) { "Added ✓".into() } else { "Not added".into() }),
                desc: "Optional free key (steamgriddb.com → Preferences → API): finds art for fan games and ROM hacks. Stored locally.".into(),
            },
            Item {
                label: "TheGamesDB key".into(),
                value: Some(if has_key(Svc::TheGamesDb) { "Added ✓".into() } else { "Not added".into() }),
                desc: "Optional free key (thegamesdb.net): finds box art and logos for console games. Stored locally.".into(),
            },
            Item {
                label: update_label().into(),
                value: None,
                desc: "Never automatic. A checks GitHub, A again updates (signed releases only). Library, saves and settings are kept.".into(),
            },
            Item {
                label: "Emulator cores…".into(),
                value: Some(match core_list(lib).len() {
                    1 => "1 core".into(),
                    n => format!("{n} cores"),
                }),
                desc: "Each core's own options (screen layout, resolution, BIOS…), as the core offers them.".into(),
            },
            Item { label: "Controls…".into(), value: None, desc: "Game buttons and Lantern's hotkeys, for all games or one.".into() },
            Item {
                label: "Import console files…".into(),
                value: None,
                desc: "3DS boot ROMs, DS / GBA BIOS, or a PokéSprite zip (its icons checked by SHA-256): pick a zip, 7z, rar, folder or file. Copied to System Files; replaced files kept as .old.".into(),
            },
            Item {
                label: "Game folders…".into(),
                value: None,
                desc: "Where your games come from: Lantern's folder, EmuDeck's and RetroDECK's (found by themselves, SD card too), and any you add. Games stay where they are.".into(),
            },
            Item {
                label: "Share saves with other emulators".into(),
                value: Some(if s.share_saves { "On".into() } else { "Off".into() }),
                desc: "On: a game's Main save is kept the same as RetroArch's (EmuDeck, RetroDECK, PokeDaisy) both ways; the newer one wins, the other is backed up first. Off: Lantern keeps its own.".into(),
            },
            Item {
                label: "Lantern folder".into(),
                value: Some(if crate::lanternfolder::can_move() { "Old layout (~/Games)".into() } else { "~/Games/Lantern ✓".into() }),
                desc: Cow::Borrowed(if crate::lanternfolder::can_move() {
                    "Your files are loose in ~/Games (old layout). A moves them into ~/Games/Lantern: renamed, never copied or deleted; library and Steam shortcuts follow."
                } else {
                    "Everything Lantern uses is in ~/Games/Lantern."
                }),
            },
            Item { label: "Guide…".into(), value: None, desc: "Controls, and where Lantern keeps everything.".into() },
            Item { label: "Back".into(), value: None, desc: "Back to the library. Changes save as you go.".into() },
        ]
    }

    /// The Theme page's rows.
    fn theme_items(&self) -> Vec<Item> {
        use crate::deco::{AMOUNTS, BACKS, CHIPS, EDGES, MOTIONS};
        let s = settings::get();
        let (sel, title, chip, back) = crate::deco::part_values(&s);
        let name = |list: &[(&str, &str)], v: &str| list.iter().find(|x| x.0 == v).map(|x| x.1).unwrap_or(list[0].1).to_string();
        let e: Vec<(&str, &str)> = EDGES.iter().map(|x| (x.0, x.1)).collect();
        let c: Vec<(&str, &str)> = CHIPS.iter().map(|x| (x.0, x.1)).collect();
        let b: Vec<(&str, &str)> = BACKS.iter().map(|x| (x.0, x.1)).collect();
        vec![
            Item {
                label: "Interface style".into(),
                value: Some(crate::skin::name(&s.ui_style).to_string()),
                desc: "How panels, highlights and headings are drawn: Lantern's rounded look, Pixel art, RGB split, Sci-fi HUD, Cyberpunk, Organic or Glass. Each brings its own palette.".into(),
            },
            Item {
                label: "Preset".into(),
                value: Some(crate::deco::preset_name(&s).to_string()),
                desc: "A whole theme at once (or Classic for none). Change any part below for Custom.".into(),
            },
            Item { label: "Palette".into(), value: Some(s.theme.clone()), desc: "Menu and background colours. Retro, Blossom and Grove are light.".into() },
            Item { label: "Around the selection".into(), value: Some(name(&e, &sel)), desc: "What surrounds the game, Pokémon or row you've picked.".into() },
            Item { label: "Under the title".into(), value: Some(name(&e, &title)), desc: "What runs under the selected game's title.".into() },
            Item { label: "Button hint shape".into(), value: Some(name(&c, &chip)), desc: "The shape around button hints.".into() },
            Item {
                label: "Button hint colours".into(),
                value: Some(CHIP_STYLES.iter().find(|c| c.0 == s.chip_style).map(|c| c.1).unwrap_or(CHIP_STYLES[0].1).to_string()),
                desc: "Controller colours, Monochrome (white), Dark, or Black with a coloured letter.".into(),
            },
            Item {
                label: "Menu buttons".into(),
                value: Some(if s.menu_pictures { "Pictures".into() } else { "Words".into() }),
                desc: "Pictures: a themed box and Dex in place of the words Bank and Dex. Words: the names.".into(),
            },
            Item { label: "Background".into(), value: Some(name(&b, &back)), desc: "What drifts across the background.".into() },
            Item { label: "Amount".into(), value: Some(name(&AMOUNTS, if s.fx_amount.is_empty() { "normal" } else { &s.fx_amount })), desc: "How much decoration there is.".into() },
            Item { label: "Motion".into(), value: Some(name(&MOTIONS, &s.fx_motion)), desc: "How fast it moves. Still keeps it all in place.".into() },
            Item { label: "Back".into(), value: None, desc: "Back to Settings. Changes save as you go.".into() },
        ]
    }

    /// Options for a dropdown row, and which one is current.
    fn options(&self, i: usize, lib: &Library) -> Option<(Vec<String>, usize)> {
        use crate::deco::{AMOUNTS, BACKS, CHIPS, EDGES, MOTIONS, PRESETS};
        let s = settings::get();
        if let Page::Core(c) = self.page {
            let path = core_list(lib).get(c)?.1.clone();
            let ini = daisy_ini(&path);
            if let Some(ini) = &ini {
                if i == 0 {
                    return Some((vec!["Shown".into(), "Hidden".into()], (!daisy_hud(ini)) as usize));
                }
            }
            let opts = crate::retro::core_options(&path);
            let o = opts.get(i - ini.is_some() as usize).filter(|o| !o.choices.is_empty())?;
            let cur = core_value(o, lib).and_then(|v| o.choices.iter().position(|x| x == v)).unwrap_or(0);
            let names = o.choices.iter().enumerate().map(|(k, c)| if k == 0 { format!("{c} (default)") } else { c.clone() }).collect();
            return Some((names, cur));
        }
        let label = self.items(lib).get(i)?.label.clone();
        let pick = |names: Vec<String>, cur: Option<usize>| Some((names, cur.unwrap_or(0)));
        let (sel, title, chip, back) = crate::deco::part_values(&s);
        let edges = || EDGES.iter().map(|e| e.1.to_string()).collect::<Vec<_>>();
        match label.as_ref() {
            "Interface style" => pick(crate::skin::SKINS.iter().map(|k| k.1.to_string()).collect(), crate::skin::SKINS.iter().position(|k| k.0 == s.ui_style)),
            "Preset" => {
                // Custom is listed only while the parts match no preset.
                let custom = s.style == "custom";
                let list: Vec<&crate::deco::Preset> = PRESETS.iter().filter(|p| !p.id.is_empty() && (p.id != "custom" || custom)).collect();
                pick(list.iter().map(|p| p.name.to_string()).collect(), list.iter().position(|p| p.id == s.style))
            }
            "Palette" => pick(PALETTES.iter().map(|t| t.name.to_string()).collect(), PALETTES.iter().position(|t| t.name == s.theme)),
            "Around the selection" => pick(edges(), EDGES.iter().position(|e| e.0 == sel)),
            "Under the title" => pick(edges(), EDGES.iter().position(|e| e.0 == title)),
            "Button hint shape" => pick(CHIPS.iter().map(|c| c.1.to_string()).collect(), CHIPS.iter().position(|c| c.0 == chip)),
            "Button hint colours" => pick(CHIP_STYLES.iter().map(|c| c.1.to_string()).collect(), CHIP_STYLES.iter().position(|c| c.0 == s.chip_style)),
            "Menu buttons" => pick(vec!["Pictures".into(), "Words".into()], Some((!s.menu_pictures) as usize)),
            "Background" => pick(BACKS.iter().map(|b| b.1.to_string()).collect(), BACKS.iter().position(|b| b.0 == back)),
            "Amount" => pick(AMOUNTS.iter().map(|a| a.1.to_string()).collect(), AMOUNTS.iter().position(|a| a.0 == s.fx_amount).or(Some(1))),
            "Motion" => pick(MOTIONS.iter().map(|a| a.1.to_string()).collect(), MOTIONS.iter().position(|a| a.0 == s.fx_motion)),
            "Fast-forward speed" => pick(FF_SPEEDS.iter().map(|v| ff_label(*v)).collect(), FF_SPEEDS.iter().position(|v| *v == s.ff_speed)),
            "Frame rate limit" => pick(FPS_CAPS.iter().map(|v| fps_label(*v)).collect(), FPS_CAPS.iter().position(|v| *v == s.fps_cap)),
            "Face buttons" => pick(
                vec!["Auto (match my controller)".into(), "By letter".into(), "By position".into()],
                Some(match lib.button_layout.as_str() {
                    "xbox" => 1,
                    "nintendo" => 2,
                    _ => 0,
                }),
            ),
            "DS screens" => pick(vec!["Side by side".into(), "Stacked".into()], Some((lib.ds_screens == "stacked") as usize)),
            "Route guide panel" => pick(vec!["Shown".into(), "Hidden".into()], Some((!s.route_hud) as usize)),
            "Share saves with other emulators" => pick(vec!["On".into(), "Off".into()], Some((!s.share_saves) as usize)),
            "Save backups kept" => pick(BACKUPS.iter().map(|n| n.to_string()).collect(), BACKUPS.iter().position(|n| *n == s.backups_kept).or(Some(1))),
            "SteamGridDB key" | "TheGamesDB key" => pick(vec!["Paste key from clipboard".into(), "Type the key".into(), "Remove key".into()], Some(0)),
            "Discord status" => pick(crate::discord::LEVELS.iter().map(|l| l.1.to_string()).collect(), crate::discord::LEVELS.iter().position(|l| l.0 == s.discord_presence).or(Some(0))),
            "Google Drive saves" => pick(
                if crate::gdrive::linked().is_some() {
                    vec!["Sync all games now".into(), "Unlink this device".into()]
                } else {
                    vec!["Link Google Drive".into(), "Link and sync all games".into()]
                },
                Some(0),
            ),
            "Discord app ID" => pick(vec!["Paste ID from clipboard".into(), "Type the ID".into(), "Remove ID".into()], Some(0)),
            _ => None,
        }
    }

    fn choose(&mut self, row: usize, k: usize, lib: &Library) {
        use crate::deco::{AMOUNTS, BACKS, CHIPS, EDGES, MOTIONS, PRESETS};
        if let Page::Core(c) = self.page {
            let Some((_, path)) = core_list(lib).get(c).cloned() else { return };
            let ini = daisy_ini(&path);
            if let Some(ini) = &ini {
                if row == 0 {
                    self.toast = Some(match set_daisy_hud(ini, k == 0) {
                        Ok(()) => "Takes effect from the next game you start".into(),
                        Err(e) => e,
                    });
                    return;
                }
            }
            let opts = crate::retro::core_options(&path);
            let Some(o) = opts.get(row - ini.is_some() as usize) else { return };
            let value = (k > 0).then(|| o.choices.get(k)).flatten();
            match crate::config::set_core_option(&o.key, value.map(|v| v.as_str())) {
                Ok(()) => self.toast = Some("Takes effect from the next game you start".into()),
                Err(e) => self.toast = Some(e),
            }
            self.reload = true;
            return;
        }
        let Some(label) = self.items(lib).get(row).map(|i| i.label.clone()) else { return };
        let mut s = settings::get();
        let at = |n: usize| k.min(n.saturating_sub(1));
        match label.as_ref() {
            "Interface style" => crate::skin::apply(&mut s, crate::skin::SKINS[at(crate::skin::SKINS.len())].0),
            "Preset" => {
                let custom = s.style == "custom";
                let list: Vec<&crate::deco::Preset> = PRESETS.iter().filter(|p| !p.id.is_empty() && (p.id != "custom" || custom)).collect();
                if let Some(p) = list.get(k) {
                    crate::deco::apply_preset(&mut s, p.id);
                }
            }
            "Palette" => s.theme = PALETTES[at(PALETTES.len())].name.into(),
            "Around the selection" => crate::deco::set_part(&mut s, 0, EDGES[at(EDGES.len())].0),
            "Under the title" => crate::deco::set_part(&mut s, 1, EDGES[at(EDGES.len())].0),
            "Button hint shape" => crate::deco::set_part(&mut s, 2, CHIPS[at(CHIPS.len())].0),
            "Background" => crate::deco::set_part(&mut s, 3, BACKS[at(BACKS.len())].0),
            "Button hint colours" => s.chip_style = CHIP_STYLES[at(CHIP_STYLES.len())].0.into(),
            "Menu buttons" => s.menu_pictures = k == 0,
            "Amount" => s.fx_amount = AMOUNTS[at(3)].0.into(),
            "Motion" => s.fx_motion = MOTIONS[at(3)].0.into(),
            "Fast-forward speed" => s.ff_speed = FF_SPEEDS[at(FF_SPEEDS.len())],
            "Frame rate limit" => s.fps_cap = FPS_CAPS[at(FPS_CAPS.len())],
            "Route guide panel" => s.route_hud = k == 0,
            "Share saves with other emulators" => {
                s.share_saves = k == 0;
                settings::save(&s);
                if s.share_saves {
                    let n = crate::profiles::sync_all(lib);
                    self.toast = Some(if n == 0 { "Saves are shared from now on".into() } else { format!("Saves shared; {n} brought up to date (older ones backed up)") });
                }
                return;
            }
            "Discord status" => s.discord_presence = crate::discord::LEVELS[at(crate::discord::LEVELS.len())].0.into(),
            "Google Drive saves" => {
                let linked = crate::gdrive::linked().is_some();
                self.drive = Some(match (linked, k) {
                    (true, 0) => true,
                    (true, _) => false,
                    (false, 0) => {
                        self.drive_link_only = true;
                        true
                    }
                    (false, _) => true,
                });
                return;
            }
            "Save backups kept" => {
                s.backups_kept = BACKUPS[at(BACKUPS.len())];
                settings::save(&s);
                crate::bank::tidy_backups();
                return;
            }
            "Face buttons" => {
                if let Err(e) = set_library_value("button_layout", ["auto", "xbox", "nintendo"][at(3)]) {
                    self.toast = Some(e);
                }
                self.reload = true;
                return;
            }
            "DS screens" => {
                if let Err(e) = set_library_value("ds_screens", if k == 1 { "stacked" } else { "side_by_side" }) {
                    self.toast = Some(e);
                }
                self.reload = true;
                return;
            }
            "SteamGridDB key" | "TheGamesDB key" | "Discord app ID" => {
                self.key_for = match label.as_ref() {
                    "SteamGridDB key" => Svc::SteamGridDb,
                    "TheGamesDB key" => Svc::TheGamesDb,
                    _ => Svc::Discord,
                };
                match k {
                    0 => self.want_paste = true,
                    1 => {
                        self.typing = true;
                        self.typed.clear();
                    }
                    _ => {
                        let _ = std::fs::remove_file(key_path(self.key_for));
                        self.toast = Some(if self.key_for == Svc::Discord { "Discord application ID removed".into() } else { format!("{} key removed", self.key_for.name()) });
                    }
                }
                return;
            }
            _ => return,
        }
        settings::save(&s);
    }

    /// Highlights the row with this label (coming back from a sub-screen).
    pub fn select_label(&mut self, label: &str, lib: &Library) {
        if let Some(i) = self.items(lib).iter().position(|it| it.label == label) {
            self.sel = i;
        }
    }

    /// Left / Right in an open dropdown: the next column over (a long list).
    pub fn popup_side(&mut self, right: bool) {
        if let Some(p) = &mut self.popup {
            p.side(right);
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
        if self.key_for == Svc::Discord {
            if !crate::discord::valid_app_id(k) {
                self.toast = Some("That doesn't look like a Discord Application ID (17 to 20 digits)".into());
                return;
            }
            self.toast = Some(match write_atomic(&key_path(Svc::Discord), k.as_bytes()) {
                Ok(_) => "Discord application ID saved".into(),
                Err(e) => format!("Couldn't save the ID: {e}"),
            });
            return;
        }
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
        if back && self.page != Page::Main {
            self.leave_page();
            return Act::None;
        }
        if back { Act::Close } else { Act::None }
    }

    /// Back to the page under this one (Core → Cores → Main, Theme → Main).
    fn leave_page(&mut self) {
        self.page = match self.page {
            Page::Core(_) => Page::Cores,
            _ => Page::Main,
        };
        self.sel = self.back_sel.pop().unwrap_or(0);
        self.scroll = 0.0;
    }

    fn open_page(&mut self, page: Page) {
        self.back_sel.push(self.sel);
        self.page = page;
        self.sel = 0;
        self.scroll = 0.0;
    }

    pub fn accept(&mut self, lib: &Library) -> Act {
        if self.guide.is_some() {
            self.guide = None;
            return Act::None;
        }
        if self.items(lib).get(self.sel).map(|i| i.label.clone()).as_deref() == Some("Guide…") {
            self.guide = Some(0);
            return Act::None;
        }
        if let Some(p) = self.popup.take() {
            self.choose(p.owner, p.sel, lib);
            return Act::None;
        }
        if let Some((o, cur)) = self.options(self.sel, lib) {
            self.popup = Some(Popup::new(self.sel, o, cur));
            return Act::None;
        }
        let label = self.items(lib).get(self.sel).map(|i| i.label.clone());
        if label.as_deref() == Some(update_label()) && self.page == Page::Main {
            return self.update_pressed();
        }
        match self.page {
            Page::Cores if label.as_deref() != Some("Back") => {
                if self.sel < core_list(lib).len() {
                    self.open_page(Page::Core(self.sel));
                }
                return Act::None;
            }
            Page::Core(c) if label.as_deref() == Some("Reset to defaults") => {
                let opts = core_list(lib).get(c).map(|x| crate::retro::core_options(&x.1)).unwrap_or_default();
                let mut n = 0;
                for o in opts.iter().filter(|o| lib.core_options.contains_key(&o.key)) {
                    match crate::config::set_core_option(&o.key, None) {
                        Ok(()) => n += 1,
                        Err(e) => self.toast = Some(e),
                    }
                }
                if n > 0 {
                    self.reload = true;
                    self.toast = Some(format!("{n} option{} back to default", if n == 1 { "" } else { "s" }));
                }
                return Act::None;
            }
            Page::Core(_) if label.as_deref() != Some("Back") => return Act::None,
            Page::Folders if label.as_deref() == Some("Add a folder…") => return Act::AddFolder,
            Page::Folders if label.as_deref() != Some("Back") => {
                if let Some((f, _)) = self.folders.get(self.sel) {
                    crate::gamedirs::toggle(f);
                    self.reload = true;
                    self.toast = Some(match (f.source, f.hidden) {
                        (crate::gamedirs::Source::Added, _) => "Folder removed (its files are untouched)".into(),
                        (_, true) => "Its games are back in the library".into(),
                        (_, false) => "Its games are hidden (nothing deleted)".into(),
                    });
                    self.read_folders(lib);
                    self.sel = self.sel.min(self.folders.len());
                }
                return Act::None;
            }
            _ => {}
        }
        match label.as_deref() {
            Some("Theme…") => {
                self.open_page(Page::Theme);
                Act::None
            }
            Some("Emulator cores…") => {
                self.open_page(Page::Cores);
                Act::None
            }
            Some("Game folders…") => {
                self.open_page(Page::Folders);
                self.read_folders(lib);
                Act::None
            }
            Some("Back") if self.page != Page::Main => {
                self.leave_page();
                Act::None
            }
            Some("Controls…") => Act::Controls,
            Some("Import console files…") => Act::Import,
            Some("Lantern folder") if crate::lanternfolder::can_move() => Act::MoveFolder,
            Some("Lantern folder") => Act::None,
            Some("Bank pictures") => {
                if crate::spritefetch::progress().is_none() {
                    crate::spritefetch::start();
                    self.toast = Some("Downloading Pokémon icons…".into());
                }
                Act::None
            }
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
        crate::deco::ambient(gfx);
        let m = 100.0;
        gfx.text("SETTINGS", 20.0, true, m, 50.0, with_alpha(WHITE, 170), Align::Left);
        let core = match self.page {
            Page::Core(c) => core_list(lib).get(c).cloned(),
            _ => None,
        };
        let title = match (&self.guide, self.page, &core) {
            (Some(_), ..) => "Guide".to_string(),
            (_, Page::Theme, _) => "Theme".into(),
            (_, Page::Cores, _) => "Emulator cores".into(),
            (_, Page::Folders, _) => "Game folders".into(),
            (_, Page::Core(_), Some((sys, p))) => format!("{} · {sys}", core_name(p)),
            _ => "Lantern".into(),
        };
        gfx.text(&title, 40.0, true, m, 84.0, WHITE, Align::Left);
        if let Some(scroll) = self.guide {
            self.draw_guide(gfx, m, scroll, lw, xbox);
            crate::hints(gfx, &[("B", "Back")], xbox);
            return;
        }
        let sub = match self.page {
            Page::Theme => "Pick a preset, or mix your own: every part changes on its own. The preview shows it as you go.",
            Page::Cores => "The core each system runs on, set in library.toml. Pick one for its options.",
            Page::Core(_) => "Saved to library.toml [core_options]; each takes effect from the next game you start.",
            Page::Folders => "Where the library's games come from. Games stay where they are; nothing here deletes a file.",
            Page::Main => "Everything here works offline.",
        };
        gfx.text(sub, 20.0, false, m, 140.0, with_alpha(WHITE, 160), Align::Left);
        let items = self.items(lib);
        let w = if self.page == Page::Theme { (lw * 0.5).min(900.0) } else { (lw - 2.0 * m).min(1100.0) };
        let mut popup_at = None;
        // Rows scroll to keep the highlighted one in view, above the description.
        let (top, row_h) = (210.0, 62.0);
        let visible = 10usize;
        let target = (self.sel as f32 - visible as f32 / 2.0 + 1.0).clamp(0.0, items.len().saturating_sub(visible) as f32);
        self.scroll += (target - self.scroll) * 0.35;
        if (self.scroll - target).abs() < 0.01 {
            self.scroll = target;
        }
        gfx.canvas.set_clip_rect(Some(gfx.r(0.0, top - 12.0, lw, visible as f32 * row_h + 4.0)));
        for (i, it) in items.iter().enumerate() {
            let y = top + (i as f32 - self.scroll) * row_h;
            if y < top - row_h || y > top + visible as f32 * row_h {
                continue;
            }
            let on = match &self.popup {
                Some(p) => p.owner == i,
                None => i == self.sel,
            };
            gfx.hit(m - 18.0, y - 8.0, w, 54.0, Hit::Item(4, i));
            if on {
                crate::rounded_rect(gfx, m - 18.0, y - 8.0, w, 54.0, 16.0, WHITE);
            }
            match &it.value {
                // A row that opens a page: its value on the right, then ›.
                Some(v) if it.label.ends_with('…') => {
                    let c = if on { Color::RGBA(12, 14, 20, 255) } else { WHITE };
                    gfx.text(&crate::title_case(&it.label), 22.0, on, m, y + 2.0, c, Align::Left);
                    let dim = if on { Color::RGBA(12, 14, 20, 170) } else { with_alpha(WHITE, 150) };
                    gfx.text(&format!("{}   ›", crate::title_case(v)), 20.0, true, m + w - 50.0, y + 4.0, dim, Align::Right);
                }
                Some(v) => {
                    let bx = ui::dropdown_row(gfx, &crate::title_case(&it.label), &crate::title_case(v), m, y + 2.0, w, on, true);
                    if self.popup.as_ref().map(|p| p.owner == i).unwrap_or(false) {
                        popup_at = Some((bx, y + 46.0));
                    }
                }
                None => {
                    let c = if on { Color::RGBA(12, 14, 20, 255) } else { WHITE };
                    gfx.text(&crate::title_case(&it.label), 22.0, on, m, y + 2.0, c, Align::Left);
                }
            }
        }
        gfx.canvas.set_clip_rect(None);
        if items.len() > visible {
            crate::bank_ui::scroll_bar(gfx, m - 34.0, top - 8.0, visible as f32 * row_h - 8.0, self.scroll, items.len(), visible);
        }
        // Description of the highlighted row.
        let dy = top + items.len().min(visible) as f32 * row_h + 30.0;
        crate::rounded_rect(gfx, m - 18.0, dy - 14.0, w, 130.0, 16.0, th.panel);
        if self.typing {
            let id = self.key_for == Svc::Discord;
            // An application ID isn't a secret: show it as typed.
            let shown = if self.typed.is_empty() { "…".to_string() } else if id { self.typed.clone() } else { "•".repeat(self.typed.len().min(40)) };
            gfx.text(if id { "Type the ID, Enter to save, Esc to cancel:" } else { "Type the key, Enter to save, Esc to cancel:" }, 19.0, true, m, dy, Color::RGBA(255, 210, 120, 255), Align::Left);
            gfx.text(&shown, 22.0, false, m, dy + 36.0, WHITE, Align::Left);
            gfx.field = Some((m - 18.0, dy - 14.0, w, 130.0));
        } else if let Some(it) = items.get(self.sel) {
            for (k, l) in crate::wrap(gfx, &it.desc, 19.0, w - 40.0).iter().enumerate().take(4) {
                gfx.text(l, 19.0, false, m, dy + k as f32 * 27.0, with_alpha(WHITE, 200), Align::Left);
            }
        }
        // The Theme page's live preview; the main page's palette swatches.
        if self.page == Page::Theme {
            let px = m + w + 90.0;
            crate::deco::preview(gfx, px, 230.0, (lw - px - m).max(300.0), xbox);
        }
        let sx = m + w + 40.0;
        if self.page == Page::Main && sx + 200.0 < lw {
            // Spaced to end above the button hints however many palettes there are.
            let pitch = ((940.0 - 210.0) / PALETTES.len() as f32).min(44.0);
            let sw = (pitch - 10.0).clamp(18.0, 30.0);
            for (i, t) in PALETTES.iter().enumerate() {
                let y = 210.0 + i as f32 * pitch;
                crate::rounded_rect(gfx, sx, y, sw * 1.2, sw, 8.0, t.accent);
                let cur = t.name == th.name;
                gfx.text(t.name, 18.0, cur, sx + sw * 1.2 + 14.0, y + (sw - 24.0) / 2.0, with_alpha(WHITE, if cur { 255 } else { 140 }), Align::Left);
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

/// The Emulator cores page's rows.
fn cores_items(lib: &Library) -> Vec<Item> {
    let mut v: Vec<Item> = core_list(lib)
        .into_iter()
        .map(|(sys, p)| {
            let opts = crate::retro::core_options(&p);
            let changed = opts.iter().filter(|o| lib.core_options.contains_key(&o.key)).count();
            let desc = if !p.is_file() {
                format!("{} isn't there: library.toml [cores] names a file that's missing.", p.display())
            } else if opts.is_empty() {
                format!("{}. Offers no options (or declares them only while a game runs: start one, then look again).", p.display())
            } else {
                format!("{}. {} options, {changed} changed from the default.", p.display(), opts.len())
            };
            Item { label: format!("{sys}…").into(), value: Some(core_name(&p)), desc: desc.into() }
        })
        .collect();
    v.push(Item { label: "Back".into(), value: None, desc: "Back to Settings.".into() });
    v
}

/// The Game folders page: a row per folder, then Add.
fn folder_items(folders: &[(crate::gamedirs::Folder, usize)]) -> Vec<Item> {
    let mut v: Vec<Item> = folders
        .iter()
        .map(|(f, n)| {
            let (there, n) = (f.path.is_dir(), *n);
            let games = if n == 1 { "1 game".to_string() } else { format!("{n} games") };
            let what = if f.hidden {
                "Hidden: its games aren't in the library. A shows them again.".to_string()
            } else if f.source == crate::gamedirs::Source::Added {
                "A removes it from Lantern (the folder and its files stay).".to_string()
            } else {
                "A hides its games (nothing is deleted).".to_string()
            };
            let state = if !there { " SD card or drive not in; its games stay listed." } else { "" };
            Item {
                label: format!("{}   ·   {}{}", crate::addgame::tilde(&f.path), f.source.label(), if f.hidden { " · hidden" } else { "" }).into(),
                value: None,
                desc: format!("{games}.{state} {what}").into(),
            }
        })
        .collect();
    v.push(Item { label: "Add a folder…".into(), value: None, desc: "Pick a folder of games anywhere (another drive, a ROM collection). Lantern looks a few folders down and unpacks zipped games into its cache.".into() });
    v.push(Item { label: "Back".into(), value: None, desc: "Back to Settings.".into() });
    v
}

/// One core's page: a dropdown per option it offers.
fn core_items(c: usize, lib: &Library) -> Vec<Item> {
    let Some((_, path)) = core_list(lib).get(c).cloned() else { return vec![Item { label: "Back".into(), value: None, desc: "".into() }] };
    let mut v: Vec<Item> = crate::retro::core_options(&path)
        .iter()
        .map(|o| {
            let default = o.choices.first().map(String::as_str).unwrap_or("");
            let set = lib.core_options.get(&o.key);
            let note = match set {
                Some(s) if !o.choices.contains(s) => format!(" library.toml has {s:?}, which this core doesn't offer: the default is used."),
                Some(_) => " Changed.".into(),
                None => String::new(),
            };
            Item {
                label: o.desc.clone().into(),
                value: Some(core_value(o, lib).cloned().unwrap_or_default()),
                desc: format!("{} · default {default}.{note}", o.key).into(),
            }
        })
        .collect();
    let any = !v.is_empty();
    if let Some(ini) = daisy_ini(&path) {
        v.insert(
            0,
            Item {
                label: "PokéDaisy HUD".into(),
                value: Some(if daisy_hud(&ini) { "Shown" } else { "Hidden" }.into()),
                desc: "The party HUD PokéDaisy draws over the game, for every game on this core and its shiny-hunt copies. Kept in PokéDaisy's settings.ini, like its own HUD switch.".into(),
            },
        );
    }
    if !any {
        v.push(Item {
            label: "No options".into(),
            value: None,
            desc: "This core offers no options, or declares them only while a game runs: start a game on it, then look again.".into(),
        });
    } else {
        v.push(Item { label: "Reset to defaults".into(), value: None, desc: "Removes this core's entries from library.toml [core_options].".into() });
    }
    v.push(Item { label: "Back".into(), value: None, desc: "Back to Emulator cores. Changes save as you go.".into() });
    v
}

/// PokéDaisy's own settings file for this core (its HUD switch lives there), if it's
/// a PokéDaisy core: saves/pokedaisy for Game Boy and GBA, saves/pokedaisy-ds for DS.
fn daisy_ini(core: &std::path::Path) -> Option<PathBuf> {
    let name = core_name(core);
    let dir = match name.strip_prefix("pokedaisy")? {
        s if s.contains("ds") => "pokedaisy-ds",
        _ => "pokedaisy",
    };
    Some(crate::config::data_dir().join("saves").join(dir).join("settings.ini"))
}

/// Whether PokéDaisy's HUD is on (`hud=1`; on until set otherwise).
fn daisy_hud(ini: &std::path::Path) -> bool {
    std::fs::read_to_string(ini).ok().and_then(|t| t.lines().find_map(|l| l.strip_prefix("hud=").map(|v| v.trim() != "0"))).unwrap_or(true)
}

/// Sets `hud=` in PokéDaisy's settings.ini, keeping its other lines.
fn set_daisy_hud(ini: &std::path::Path, on: bool) -> Result<(), String> {
    let text = std::fs::read_to_string(ini).unwrap_or_default();
    let line = format!("hud={}", on as u8);
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    match lines.iter_mut().find(|l| l.starts_with("hud=")) {
        Some(l) => *l = line,
        None => lines.push(line),
    }
    if let Some(d) = ini.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    write_atomic(ini, (lines.join("\n") + "\n").as_bytes()).map_err(|e| e.to_string())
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
    ("", "{X} or [N] Add Game: a ROM, fan game folder or zip. Lantern sets it up and keeps it in ~/Games/Lantern."),
    ("", "Or drag game files or folders onto the window: one is checked first, several are added together."),
    ("", "Adding several: in the file list {X} or [Space] ticks a file, {Y} or [P] the whole folder; then Add the ticked files, or {A} on any game file."),
    ("", "Unpacking shows a progress bar; {B} or [Backspace] cancels. Installing 7-Zip makes big .7z downloads much faster."),
    ("", "Settings → Frame rate limit caps how often Lantern draws (60 by default)."),
    ("", "Settings → Game folders…: EmuDeck's and RetroDECK's ROM folders (SD card too) are found by themselves; add any other folder there. Games stay where they are."),
    ("", "Saves are shared with RetroArch both ways (Settings → Share saves with other emulators): newest wins, the other is backed up."),
    ("", "BIOS / firmware from your own consoles: Settings → Import console files…. 3DS games must be decrypted dumps (.3ds / .cci / .cxi)."),
    ("Library", ""),
    ("", "{A} or [Enter] game menu: Play, saves, route guide, gifts, artwork."),
    ("", "Route guide: {Y} or [P] shiny icons on / off; in Pause → Route guide it's {X} or [N] (the panel beside the game follows it)."),
    ("", "{Y} or [P] Bank · {View} or [V] Saves · {Start} or [S] Settings · {LB} {RB} or [[] []] switch save."),
    ("", "Game menu → Save → Start a new save… · Saves → Nickname… names a save."),
    ("", "Game menu → Misc. → Sync saves (Google Drive), or Settings → Google Drive saves: link a Drive account (a new one just for Lantern is best) with a code, then sync saves between devices."),
    ("", "Saves → Import saves…: zip / 7z / rar, folder or .sav .srm .dsv .dsz .sa1 .rxdata file."),
    ("", "Saves → Import a save from Google Drive… (any synced save) or … from a Google Drive link… (one you uploaded: share it as Anyone with the link)."),
    ("", "Hints show keys or pad buttons, whichever you used last (the mouse doesn't switch them)."),
    ("", "Settings → Theme… for type themes (Grass, Fire, Dragon…) or your own mix."),
    ("", "Settings → Theme… → Interface style: Lantern, Pixel art, RGB split, Sci-fi HUD, Cyberpunk, Organic or Glass (works with any type theme)."),
    ("", "Small or narrow windows scale the whole screen down rather than crowding it."),
    ("Playing", ""),
    ("", "{Guide} or [Esc] pause menu (Steam Deck: both sticks)."),
    ("", "[F11] (Mac: [Ctrl] [Cmd] [F]) full screen · {Guide} + {RB} or [F2] save state (pick a slot) · {Guide} + {LB} or [F4] load the newest state · hold [Tab] fast-forward · {R3} or [H] route panel (again: shiny icons, again: hide)."),
    ("", "Pause → Shiny hunt: 2–9 copies side by side (3DS: 2 or 4); keep the one that hits."),
    ("", "Pause → Hunt counter counts a hunt's soft resets or wild encounters, several hunts per save; [=] adds one."),
    ("", "A shiny wild Pokémon in any game (shiny-hunt copies too) pauses the game and turns fast-forward off (FireRed, LeafGreen, Emerald and every official DS and 3DS game)."),
    ("", "So does a shiny starter or gift, as soon as the game makes it (every official game). In HeartGold / SoulSilver that's when the starter choice opens, so you can still pick it."),
    ("", "PC fan games: {Guide} or [F10] opens Lantern's menu over the game, paused: speed-up and Soft reset (Essentials games on mkxp-z; their own reset key is off while Lantern runs them)."),
    ("", "Rebind anything in Settings → Controls…"),
    ("", "Settings → Emulator cores… changes a core's own options (layout, resolution, BIOS, PokéDaisy HUD…) from the next game."),
    ("Nuzlocke, battles and Discord", ""),
    ("", "Pause → Nuzlocke: tracks first encounters, catches, deaths and wipes in the side panel. Show the run lists team, graveyard and places."),
    ("", "In battle the panel shows the foe's types, weaknesses and how moves land both ways (FireRed, LeafGreen, Emerald and every official DS and 3DS game)."),
    ("", "Settings → Discord status puts your game on your profile (needs an app ID: docs/DISCORD.md)."),
    ("Bank", ""),
    ("", "{A} a Pokémon: copy, move, rename or evolve by trade. {Start} or [S] filter · {View} or [V] list / tiles · {LB} or [F] search · {X} or [N] rescan · {Y} or [P] full rescan."),
    ("", "→ on a Pokémon: its moves; {A} or a click shows a move's info (▲ ▼ other moves, {B} closes)."),
    ("", "Saves are backed up before every read and write."),
    ("Dex", ""),
    ("", "{RB} or [D] in the Bank. {View} or [V] filters · {LT} {RT} or [PageUp] [PageDown] pages · {X} details · {Y} shiny · {LB} {RB} game tabs."),
    ("", "Opened-out details stay open until {X} (Less) or {B}; the wheel or ▲ ▼ scrolls the page."),
    ("", "In details, Down to Found In: ◀ ▶ picks a game (sister games share a tab)."),
    ("", "Evolution and Level-up moves fold: {A} on the header or a click; Up from the tabs reaches Evolution."),
    ("", "Megas and regional forms have their own entries after their species (#0026a Alolan Raichu), only in Dexes whose games have them."),
    ("", "Evolution line: ◀ ▶ picks a stage, {A} or a click goes to its entry."),
    ("", "Move list: {A} or a click shows a move's info: type, power, accuracy, PP, effect, the game's text."),
    ("", "Grey uncaught chip: species not in a save drawn in grey, or in colour."),
    ("", "Main Dex: official facts; Games ticks what counts, and it lists only what those games can have. A hack that changes species, types or stats (✕) has only its own Dex."),
    ("Where things live", ""),
    ("", "~/Games/Lantern: games, patches, gifts, art, console files, imports."),
    ("", "~/.config/lantern: library, settings, controls, keys."),
    ("", "~/.local/share/lantern: saves, states, Nuzlocke runs, hunt counters, bank, sprites, backups (bank/backups), log."),
    ("", "Windows: %APPDATA% and %LOCALAPPDATA%\\lantern. macOS: ~/Library/Application Support/lantern."),
    ("", "Google Drive: Lantern Saves on the linked account, a folder per game; the sign-in is in gdrive.toml next to the library."),
    ("Help", ""),
    ("", "Settings → Check for updates (never automatic). Terminal: lantern --help, --setup, --tidy, --log (for bug reports)."),
    ("", "Full guides and the step-by-step setup guide (Linux, Steam Deck, macOS, Drive sync): github.com/Lantern-Emu/Lantern"),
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
                // Buttons and keys are drawn as the hints draw them: shaped like the
                // control, keys as keycaps.
                const PH: f32 = 26.0;
                let (label, tw) = match &p {
                    Piece::Word(s) => {
                        let lead = s.len() - s.trim_start().len();
                        let trail = s.len() - s.trim_end().len();
                        let w = if s.trim().is_empty() { space * s.len() as f32 } else { gfx.measure(s.trim(), size, false).0 + space * (lead + trail) as f32 };
                        (Some((s.trim().to_string(), lead)), w)
                    }
                    Piece::Pad(b) => (None, crate::controls::with_pad_hints(|| crate::button_w(gfx, b, PH, xbox)) + 4.0),
                    Piece::Key(k) => (None, crate::keycap_w(gfx, k, PH) + 4.0),
                };
                if x + tw > m + w && x > m {
                    x = m;
                    y += lh;
                }
                match (&p, label) {
                    (_, Some((t, lead))) => {
                        if !t.is_empty() {
                            gfx.text(&t, size, false, x + space * lead as f32, y, WHITE, Align::Left);
                        }
                    }
                    (Piece::Pad(b), None) => {
                        crate::controls::with_pad_hints(|| crate::draw_button(gfx, b, x, y + 1.0, PH, xbox));
                    }
                    (Piece::Key(k), None) => {
                        crate::draw_keycap(gfx, k, x, y + 1.0, PH);
                    }
                    _ => {}
                }
                x += tw;
            }
            y += lh + 6.0;
        }
    }
}
