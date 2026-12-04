//! Saves screen: save profiles per game, export everything to a zip, import saves
//! (from a zip / 7z / rar, a folder, single files or Google Drive) sorted newest first, as new profiles.

use crate::config::{data_dir, expand, home, Game, Library};
use crate::gfx::{Align, Gfx, Hit};
use crate::profiles;
use crate::settings::{self, with_alpha};
use sdl2::pixels::Color;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};

const WHITE: Color = Color::RGBA(255, 255, 255, 255);
const SAVE_EXTS: [&str; 8] = ["srm", "sav", "dsv", "dsz", "sa1", "sav1", "rxdata", "gz"];
/// Archives the import reads saves out of.
const ARCHIVES: [&str; 3] = ["zip", "7z", "rar"];

pub enum Act {
    None,
    Close,
}

#[derive(Clone)]
pub struct Found {
    pub name: String,
    pub bytes: Vec<u8>,
    pub when: Option<chrono::NaiveDateTime>,
    pub guess: Option<String>,
}

enum Page {
    Home,
    Profiles,
    ProfileActions(String),
    /// Typing a nickname for a save. `close`: leave the screen when done (opened from
    /// the game menu's "Start a new save").
    Nickname { profile: String, text: String, close: bool },
    Browse { dir: PathBuf, entries: Vec<(PathBuf, bool)> },
    Working(String, Receiver<Result<Vec<Found>, String>>),
    Exporting(Receiver<Result<PathBuf, String>>),
    Pick(Vec<Found>),
    Target(Found),
    Msg(String),
    /// Typing or pasting a Google Drive link to a save.
    DriveLink(String),
    /// Event gifts this game can receive, and the card ids already waiting in its save.
    Gifts(Vec<crate::gifts::Gift>, Vec<u16>),
    GiftConfirm(crate::gifts::Gift),
    /// The Cute Charm shiny glitch: the save as it is now (or why it can't be read) and
    /// every shiny group to pick from.
    CuteCharm(Result<crate::cutecharm::State, String>, Vec<crate::cutecharm::Group>),
    CuteCharmConfirm(crate::cutecharm::Group),
}

pub struct SavesView {
    lib: Library,
    game: Option<Game>,
    page: Page,
    sel: usize,
    scroll: f32,
    pub toast: Option<String>,
    /// The app should refresh the library's profile labels.
    pub changed: bool,
    /// Opened on one page from the library's game menu: leaving it closes the screen.
    direct: bool,
    /// The nickname (or Drive link) box has the keyboard.
    pub typing: bool,
    /// The app should read the clipboard and call `paste`.
    pub want_paste: bool,
    /// A finished nickname asks the app to go back to the library.
    pub close_now: bool,
    /// Gift sprites loaded for the details panel (None = the file couldn't be read).
    sprite_tex: std::collections::HashMap<(PathBuf, u32), Option<(crate::gfx::Tex, f32, f32)>>,
    item_tex: std::collections::HashMap<(PathBuf, u32), Option<crate::gfx::Tex>>,
}

fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

/// Unwraps a save: gzip (.dsz, .gz) is unpacked, and a DeSmuME footer (ending in
/// "|-DESMUME SAVE-|", whatever the file is called) is cut off.
fn raw_save(b: Vec<u8>) -> Vec<u8> {
    let mut b = b;
    if b.starts_with(&[0x1f, 0x8b]) {
        let mut v = Vec::new();
        let gz = flate2::read::MultiGzDecoder::new(&b[..]).take((8 << 20) + 1).read_to_end(&mut v);
        if gz.is_ok() {
            b = v;
        }
    }
    if b.ends_with(b"|-DESMUME SAVE-|") {
        let cut = b.windows(8).rposition(|w| w == b"|<--Snip").unwrap_or(b.len().saturating_sub(122));
        b.truncate(cut);
    }
    b
}

/// The official game whose ROM code is a word of the save's name ("SS IPGE" → IPG).
fn code_in_name(name: &str) -> Option<&'static crate::official::Game> {
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| w.len() == 3 || w.len() == 4)
        .find_map(|w| {
            let c = w.to_ascii_uppercase();
            crate::official::GAMES.iter().find(|g| !g.code.is_empty() && g.code == &c.as_bytes()[..3])
        })
}

fn guess_game(name: &str, len: usize, lib: &Library) -> Option<String> {
    let stem = Path::new(name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let n = crate::art::norm(stem.split('@').next().unwrap_or(""));
    let emu: Vec<&Game> = lib.games.iter().filter(|g| profiles::supported(g)).collect();
    // 1. The save's name contains the game's title ("…Fire Red Version…" → FireRed) or ROM name.
    let short = |g: &Game| crate::art::norm(g.title.trim_start_matches("Pokémon ").trim_start_matches("Pokemon "));
    let by_name = emu
        .iter()
        .filter(|g| {
            let rom = crate::art::norm(&expand(&g.path).file_stem().unwrap_or_default().to_string_lossy());
            let t = short(g);
            !n.is_empty() && (rom == n || (t.len() >= 3 && n.contains(&t)))
        })
        .max_by_key(|g| short(g).len()); // "Black 2" beats "Black"
    if let Some(g) = by_name {
        return Some(g.title.clone());
    }
    // 2. A ROM code in the name ("POKEMON SS IPGE") picks that game, official before hacks.
    if let Some(v) = code_in_name(name) {
        let on = emu.iter().filter(|g| crate::routes::base_version(g) == Some(v.id));
        if let Some(g) = on.min_by_key(|g| g.kind.as_deref() == Some("hack")) {
            return Some(g.title.clone());
        }
    }
    // 3. Save size tells the system; prefer official games over hacks.
    let sys = match len {
        0x8000 | 0x10000 | 0x20000 => "gba",
        0x2000 | 0x40000 | 0x80000 | 0x100000 => "nds",
        _ => return None,
    };
    emu.iter()
        .filter(|g| g.system == sys)
        .min_by_key(|g| g.kind.as_deref() == Some("hack"))
        .map(|g| g.title.clone())
}

fn collect(path: &Path, lib: &Library) -> Result<Vec<Found>, String> {
    let mut out = Vec::new();
    let mut push = |name: String, bytes: Vec<u8>, when: Option<chrono::NaiveDateTime>| {
        let bytes = raw_save(bytes);
        if bytes.is_empty() || bytes.len() > 4 << 20 {
            return;
        }
        let guess = guess_game(&name, bytes.len(), lib);
        out.push(Found { name, bytes, when, guess });
    };
    let file_time = |p: &Path| {
        std::fs::metadata(p).and_then(|m| m.modified()).ok().map(|t| chrono::DateTime::<chrono::Local>::from(t).naive_local())
    };
    if path.is_dir() {
        let mut stack = vec![path.to_path_buf()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if SAVE_EXTS.contains(&ext(&p).as_str()) {
                    if let Ok(b) = std::fs::read(&p) {
                        let rel = p.strip_prefix(path).unwrap_or(&p).to_string_lossy().into_owned();
                        push(rel, b, file_time(&p));
                    }
                }
            }
        }
    } else if ext(path) == "7z" || ext(path) == "rar" {
        // Unpacked to a scratch folder, read like a folder (names relative to it), removed.
        let tmp = data_dir().join(format!("save-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let r = if ext(path) == "rar" { crate::addgame::extract_rar(path, &tmp) } else { sevenz_rust::decompress_file(path, &tmp).map_err(|e| format!("unpacking failed: {e}")) };
        let found = r.and_then(|_| collect(&tmp, lib));
        let _ = std::fs::remove_dir_all(&tmp);
        return found;
    } else if ext(path) == "zip" {
        let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
        let mut z = zip::ZipArchive::new(f).map_err(|e| format!("not a readable zip: {e}"))?;
        for i in 0..z.len() {
            let mut e = z.by_index(i).map_err(|e| e.to_string())?;
            let name = e.name().to_string();
            if e.is_dir() || !SAVE_EXTS.contains(&ext(Path::new(&name)).as_str()) {
                continue;
            }
            let when = e.last_modified().and_then(|d| {
                chrono::NaiveDate::from_ymd_opt(d.year() as i32, d.month() as u32, d.day() as u32)
                    .and_then(|day| day.and_hms_opt(d.hour() as u32, d.minute() as u32, d.second() as u32))
            });
            let mut b = Vec::new();
            e.read_to_end(&mut b).map_err(|e| e.to_string())?;
            push(name, b, when);
        }
    } else {
        let b = std::fs::read(path).map_err(|e| e.to_string())?;
        push(path.file_name().unwrap_or_default().to_string_lossy().into_owned(), b, file_time(path));
    }
    // Newest first.
    out.sort_by(|a, b| b.when.cmp(&a.when));
    if out.is_empty() {
        return Err("no save files found there (.srm, .sav, .dsv, .dsz, .sa1, .rxdata)".into());
    }
    Ok(out)
}

/// Saves in a downloaded file (a save, or an archive of them) called `name`.
fn collect_bytes(name: &str, bytes: &[u8], lib: &Library) -> Result<Vec<Found>, String> {
    let safe: String = name.chars().map(|c| if c == '/' || c == '\\' || c == ':' { '-' } else { c }).collect();
    let dir = data_dir().join(format!("drive-import-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let p = dir.join(if safe.trim().is_empty() { "Drive save.sav".into() } else { safe });
    let r = std::fs::write(&p, bytes).map_err(|e| e.to_string()).and_then(|_| collect(&p, lib));
    let _ = std::fs::remove_dir_all(&dir);
    r
}

/// Every save Lantern synced to Google Drive, as import candidates (newest first).
fn from_drive(lib: &Library) -> Result<Vec<Found>, String> {
    let mut out = Vec::new();
    for d in crate::gdrive::all_saves()? {
        let bytes = raw_save(d.bytes);
        if bytes.is_empty() || bytes.len() > 4 << 20 {
            continue;
        }
        let when = chrono::DateTime::from_timestamp(d.time, 0).map(|t| t.with_timezone(&chrono::Local).naive_local());
        // The game it was synced from, if it's in this library; else guessed like a file.
        let guess = d
            .title
            .as_ref()
            .filter(|t| lib.games.iter().any(|g| &g.title == *t && profiles::supported(g)))
            .cloned()
            .or_else(|| guess_game(&d.name, bytes.len(), lib));
        out.push(Found { name: d.name, bytes, when, guess });
    }
    Ok(out)
}

/// Zips every Lantern save, state and profile, plus PC fan-game saves, into Downloads.
fn export(lib: &Library) -> Result<PathBuf, String> {
    let name = format!("Lantern saves {}.zip", chrono::Local::now().format("%Y-%m-%d %H%M"));
    let dest = home().join("Downloads").join(name);
    std::fs::create_dir_all(dest.parent().unwrap()).map_err(|e| e.to_string())?;
    let f = std::fs::File::create(&dest).map_err(|e| e.to_string())?;
    let mut z = zip::ZipWriter::new(f);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let add = |z: &mut zip::ZipWriter<std::fs::File>, src: &Path, as_name: &str| -> Result<(), String> {
        let b = std::fs::read(src).map_err(|e| e.to_string())?;
        let mut o = opts;
        if let Ok(t) = std::fs::metadata(src).and_then(|m| m.modified()) {
            let t = chrono::DateTime::<chrono::Local>::from(t).naive_local();
            use chrono::{Datelike, Timelike};
            if let Ok(d) = zip::DateTime::from_date_and_time(t.year() as u16, t.month() as u8, t.day() as u8, t.hour() as u8, t.minute() as u8, t.second() as u8) {
                o = o.last_modified_time(d);
            }
        }
        z.start_file(as_name, o).map_err(|e| e.to_string())?;
        z.write_all(&b).map_err(|e| e.to_string())
    };
    for sub in ["saves", "states"] {
        for e in std::fs::read_dir(data_dir().join(sub)).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_file() && !p.to_string_lossy().ends_with(".tmp") {
                add(&mut z, &p, &format!("{sub}/{}", e.file_name().to_string_lossy()))?;
            }
        }
    }
    if data_dir().join("profiles.toml").exists() {
        add(&mut z, &data_dir().join("profiles.toml"), "profiles.toml")?;
    }
    for r in crate::bank::scan(lib) {
        if let (Some(s), false) = (&r.save, r.gen3.is_some() || r.engine.starts_with("Gen")) {
            if s.extension().map(|e| e == "rxdata").unwrap_or(false) {
                add(&mut z, s, &format!("pc/{}/{}", r.title.replace('/', "-"), s.file_name().unwrap_or_default().to_string_lossy()))?;
            }
        }
    }
    z.finish().map_err(|e| e.to_string())?;
    Ok(dest)
}

impl SavesView {
    pub fn new(lib: Library, game: Option<Game>) -> Self {
        let _s = crate::diag::step("opening Saves");
        SavesView { lib, game, page: Page::Home, sel: 0, scroll: 0.0, toast: None, changed: false, direct: false, typing: false, want_paste: false, close_now: false, sprite_tex: Default::default(), item_tex: Default::default() }
    }

    /// Opens straight on this game's save profiles.
    pub fn profiles_for(lib: Library, game: Game) -> Self {
        let mut v = SavesView::new(lib, Some(game));
        v.go(Page::Profiles);
        v.direct = true;
        v
    }

    /// Opens on naming a save just made from the game menu.
    pub fn nickname_for(lib: Library, game: Game, profile: String) -> Self {
        let mut v = SavesView::new(lib, Some(game));
        v.nickname_page(profile, true);
        v.direct = true;
        v
    }

    fn nickname_page(&mut self, profile: String, close: bool) {
        let text = self.game.as_ref().and_then(|g| profiles::nickname(g, &profile)).unwrap_or_default();
        self.go(Page::Nickname { profile, text, close });
        self.typing = true;
    }

    /// Ends nickname typing: saves it (or not) and leaves the page.
    fn finish_nickname(&mut self, keep: bool) {
        self.typing = false;
        let Page::Nickname { profile, text, close } = std::mem::replace(&mut self.page, Page::Home) else { return };
        let g = self.game.clone().unwrap();
        if keep {
            match profiles::set_nickname(&g, &profile, &text) {
                Ok(()) => {
                    self.toast = Some(if text.trim().is_empty() { format!("“{profile}” has no nickname") } else { format!("Named the save “{}”", text.trim()) });
                    self.changed = true;
                }
                Err(e) => self.toast = Some(e),
            }
        }
        if close {
            self.close_now = true;
            self.page = Page::Nickname { profile, text, close };
            return;
        }
        let at = profiles::list(&g).iter().position(|p| *p == profile).unwrap_or(0);
        self.go(Page::Profiles);
        self.sel = at;
    }

    /// Keyboard text entry for the nickname box. Returns true when the event was used.
    pub fn text_event(&mut self, ev: &sdl2::event::Event) -> bool {
        use sdl2::event::Event;
        use sdl2::keyboard::Keycode;
        if let Page::DriveLink(text) = &mut self.page {
            match ev {
                Event::TextInput { text: t, .. } => {
                    if text.len() < 400 {
                        text.push_str(t);
                    }
                }
                Event::KeyDown { keycode: Some(Keycode::Backspace), .. } => {
                    text.pop();
                }
                Event::KeyDown { keycode: Some(Keycode::V), keymod, .. } if keymod.intersects(sdl2::keyboard::Mod::LCTRLMOD | sdl2::keyboard::Mod::RCTRLMOD | sdl2::keyboard::Mod::LGUIMOD | sdl2::keyboard::Mod::RGUIMOD) => {
                    self.want_paste = true;
                }
                Event::KeyDown { keycode: Some(Keycode::Return | Keycode::KpEnter), .. } => {
                    self.typing = false;
                    self.download_link();
                }
                Event::KeyDown { keycode: Some(Keycode::Escape), .. } => self.typing = false,
                _ => return false,
            }
            return true;
        }
        let Page::Nickname { text, .. } = &mut self.page else {
            self.typing = false;
            return false;
        };
        match ev {
            Event::TextInput { text: t, .. } => {
                if text.chars().count() < 40 {
                    text.push_str(t);
                }
            }
            Event::KeyDown { keycode: Some(Keycode::Backspace), .. } => {
                text.pop();
            }
            Event::KeyDown { keycode: Some(Keycode::Return | Keycode::KpEnter), .. } => self.finish_nickname(true),
            Event::KeyDown { keycode: Some(Keycode::Escape), .. } => self.typing = false,
            _ => return false,
        }
        true
    }

    /// The clipboard's text, asked for with `want_paste`: becomes the Drive link.
    pub fn paste(&mut self, clip: Option<String>) {
        self.want_paste = false;
        let Page::DriveLink(text) = &mut self.page else { return };
        match clip.map(|c| c.trim().to_string()).filter(|c| !c.is_empty()) {
            Some(c) => {
                *text = c;
                self.typing = false;
                self.sel = 2;
            }
            None => self.toast = Some("The clipboard is empty".into()),
        }
    }

    /// Downloads the save the Drive link points to, then lists what's in it.
    fn download_link(&mut self) {
        let Page::DriveLink(text) = &self.page else { return };
        let link = text.trim().to_string();
        if crate::gdrive::file_id(&link).is_none() {
            self.toast = Some("That isn't a Google Drive file link (drive.google.com/file/d/…)".into());
            return;
        }
        self.typing = false;
        let lib = self.lib.clone();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(crate::gdrive::fetch_link(&link).and_then(|(name, bytes)| collect_bytes(&name, &bytes, &lib)));
        });
        self.go(Page::Working("Downloading from Google Drive…".into(), rx));
    }

    /// Opens straight on this game's event gifts.
    pub fn gifts_for(lib: Library, game: Game) -> Self {
        let list = crate::gifts::list(&game);
        let waiting = crate::gifts::waiting(&game);
        let mut v = SavesView::new(lib, Some(game));
        v.go(Page::Gifts(list, waiting));
        v.direct = true;
        v
    }

    /// Opens straight on this game's Cute Charm screen.
    pub fn cutecharm_for(lib: Library, game: Game) -> Self {
        let mut v = SavesView::new(lib, Some(game));
        v.cute_charm_page();
        v.direct = true;
        v
    }

    fn cute_charm_page(&mut self) {
        let Some(g) = self.game.clone() else { return };
        let st = crate::cutecharm::read(&g);
        // Open on the group that's set now, if any.
        let groups = crate::cutecharm::groups();
        let offset = st.as_ref().map(|s| s.original.is_some() as usize).unwrap_or(0);
        let at = st.as_ref().ok().and_then(|s| groups.iter().position(|x| x.psv == s.tsv())).map(|i| i + offset).unwrap_or(0);
        let sprite = st.as_ref().ok().and_then(|s| s.lead.as_ref()).map(|l| (g.title.clone(), crate::sprites::Want { national: Some(l.national), species: l.species.clone(), shiny: false, form: 0, female: false, gen: 0 }));
        if let Some(w) = sprite {
            crate::sprites::warm_wants(&self.lib, vec![w]);
        }
        self.go(Page::CuteCharm(st, groups));
        self.sel = at;
    }

    fn go(&mut self, p: Page) {
        // A game's gift list: get its gift Pokémon's sprites ready in the background
        // (from that game, or borrowed), whatever game it is.
        if let (Page::Gifts(list, _), Some(g)) = (&p, &self.game) {
            let wants = list
                .iter()
                .filter_map(|gift| gift.mon.as_ref())
                .map(|m| (g.title.clone(), crate::sprites::Want { national: m.national, species: m.species.clone(), shiny: m.shiny == crate::gifts::GiftShiny::Always, form: 0, female: false, gen: 0 }))
                .collect();
            crate::sprites::warm_wants(&self.lib, wants);
        }
        self.page = p;
        self.sel = 0;
        self.scroll = 0.0;
    }

    fn browse(&mut self, dir: PathBuf) {
        let mut entries: Vec<(PathBuf, bool)> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| !p.file_name().map(|n| n.to_string_lossy().starts_with('.')).unwrap_or(true))
            .filter(|p| p.is_dir() || ARCHIVES.contains(&ext(p).as_str()) || SAVE_EXTS.contains(&ext(p).as_str()))
            .map(|p| {
                let d = p.is_dir();
                (p, d)
            })
            .collect();
        entries.sort_by_key(|(p, d)| (!d, p.file_name().unwrap_or_default().to_string_lossy().to_lowercase()));
        self.go(Page::Browse { dir, entries });
    }

    fn items(&self) -> Vec<(String, String, bool)> {
        let fmt = |d: Option<chrono::NaiveDateTime>| d.map(|d| d.format("%Y-%m-%d %H:%M").to_string()).unwrap_or_else(|| "date unknown".into());
        match &self.page {
            Page::Home => {
                let mut v = Vec::new();
                if let Some(g) = &self.game {
                    let ok = profiles::supported(g);
                    v.push((
                        format!("Save profiles for {}", g.title),
                        if ok { "Several separate saves for one game; pick which one to play".into() } else { "Only for emulated games (GB, GBA, DS) so far".to_string() },
                        ok,
                    ));
                }
                if let Some(g) = &self.game {
                    if crate::gifts::target(g).is_some() {
                        v.push((
                            format!("Event gifts for {}", g.title),
                            "Official Wonder Cards: event Pokémon, items, and keys to special events".into(),
                            true,
                        ));
                    }
                }
                v.push(("Export all saves to a zip".into(), "Saves, save states, profiles and PC fan-game saves → Downloads".into(), true));
                v.push(("Import saves…".into(), "From a zip / 7z / rar, a folder or save files; newest first; added as new profiles".into(), true));
                let linked = crate::gdrive::linked().is_some();
                v.push((
                    "Import a save from Google Drive…".into(),
                    if linked { "Pick any save Lantern synced, from any game or device, and choose the game it goes to".into() } else { "Link Google Drive first: Settings → Google Drive saves".into() },
                    linked,
                ));
                v.push(("Import a save from a Google Drive link…".into(), "For a save you uploaded on drive.google.com: paste its share link".into(), true));
                v.push(("Close".into(), String::new(), true));
                v
            }
            Page::Profiles => {
                let g = self.game.as_ref().unwrap();
                let fav = profiles::favorite(g);
                let mut v: Vec<(String, String, bool)> = profiles::list(g)
                    .into_iter()
                    .map(|p| {
                        let mut when = profiles::modified(g, &p).map(|d| format!("saved {}", d.format("%Y-%m-%d %H:%M"))).unwrap_or_else(|| "not saved yet".into());
                        let name = profiles::label(g, &p);
                        if name != p {
                            when = format!("{p} · {when}");
                        }
                        (format!("{}{name}", if p == fav { "★ " } else { "" }), when, true)
                    })
                    .collect();
                v.push(("Start a new save…".into(), "Starts the game fresh in its own save; you name it".into(), true));
                v.push(("Back".into(), String::new(), true));
                v
            }
            Page::ProfileActions(p) => vec![
                ("Make this the favorite".into(), "The library launches the favorite unless you pick another with LB / RB".into(), true),
                ("Nickname…".into(), "Give this save a name of your own".into(), true),
                ("Duplicate".into(), "Copies this save into a new profile".into(), true),
                ("Delete".into(), "Moves it to the backups folder (Main can't be deleted)".into(), p != profiles::MAIN),
                ("Back".into(), String::new(), true),
            ],
            Page::Browse { dir, entries } => {
                let mut v = vec![
                    ("..  Up one folder".to_string(), String::new(), dir.parent().is_some()),
                    ("Use this whole folder".to_string(), "Every save file inside it".into(), true),
                ];
                for (p, d) in entries {
                    let n = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    v.push((if *d { format!("{n}/") } else { n }, if *d { "folder".into() } else { String::new() }, true));
                }
                v
            }
            Page::Pick(found) => {
                let mut v: Vec<(String, String, bool)> = found
                    .iter()
                    .map(|f| (f.name.clone(), format!("{} · {} KB · {}", fmt(f.when), f.bytes.len() / 1024, f.guess.clone().unwrap_or_else(|| "game unknown".into())), true))
                    .collect();
                v.push(("Back".into(), String::new(), true));
                v
            }
            Page::Target(f) => {
                let mut games: Vec<&Game> = self.lib.games.iter().filter(|g| profiles::supported(g)).collect();
                games.sort_by_key(|g| Some(&g.title) != f.guess.as_ref());
                let mut v: Vec<(String, String, bool)> = games
                    .iter()
                    .map(|g| (g.title.clone(), if Some(&g.title) == f.guess.as_ref() { "best match".into() } else { String::new() }, true))
                    .collect();
                v.push(("Back".into(), String::new(), true));
                v
            }
            Page::Nickname { text, .. } => vec![
                (
                    format!("{}{}", if text.is_empty() && !self.typing { "(no nickname)" } else { text }, if self.typing { "▏" } else { "" }),
                    if self.typing { "Enter saves · Esc stops typing".into() } else { "Choose to type".into() },
                    true,
                ),
                ("Save nickname".into(), String::new(), true),
                ("Cancel".into(), String::new(), true),
            ],
            Page::Msg(_) => vec![("OK".into(), String::new(), true)],
            Page::DriveLink(text) => vec![
                (
                    format!("{}{}", if text.is_empty() && !self.typing { "(no link yet)" } else { text }, if self.typing { "▏" } else { "" }),
                    if self.typing { "Enter downloads · Ctrl+V pastes · Esc stops typing".into() } else { "Choose to type the link".into() },
                    true,
                ),
                ("Paste link from clipboard".into(), String::new(), true),
                ("Download the save".into(), "Share it on drive.google.com as “Anyone with the link” if Lantern didn't make it".into(), !text.trim().is_empty()),
                ("Back".into(), String::new(), true),
            ],
            Page::Gifts(list, waiting) => {
                let mut v: Vec<(String, String, bool)> = list
                    .iter()
                    .map(|g| {
                        let wait = if waiting.contains(&g.card_id) { " · waiting in your save" } else { "" };
                        let src = if g.source == "Event database" { String::new() } else { format!(" · {}", g.source) };
                        (format!("{}{}", if g.special { "★ " } else { "" }, g.title), format!("{}{src}{wait}", g.what), true)
                    })
                    .collect();
                v.push(("Back".into(), String::new(), true));
                v
            }
            Page::CuteCharm(st, groups) => {
                let mut v = Vec::new();
                let Ok(st) = st else { return vec![("Back".into(), String::new(), true)] };
                if let Some(o) = st.original {
                    v.push((format!("Put back my original Secret ID ({o:05})"), "Undo: the save goes back to how it was".into(), true));
                }
                for g in groups {
                    let now = if g.psv == st.tsv() { "● set now · " } else { "" };
                    v.push((format!("{} · {}", g.lead(), g.natures_text()), format!("{now}≈{:.0}% shiny", g.percent()), true));
                }
                v.push(("Back".into(), String::new(), true));
                v
            }
            Page::CuteCharmConfirm(_) => vec![
                (format!("Set up {}", self.game.as_ref().map(|x| x.title.as_str()).unwrap_or("the game")), "A backup of the save is made first".into(), true),
                ("Cancel".into(), String::new(), true),
            ],
            Page::GiftConfirm(_g) => vec![
                (format!("Send to {}", self.game.as_ref().map(|x| x.title.as_str()).unwrap_or("the game")), "A backup of the save is made first".into(), true),
                ("Cancel".into(), String::new(), true),
            ],
            Page::Working(..) | Page::Exporting(_) => vec![],
        }
    }

    pub fn click(&mut self, i: usize) -> bool {
        let again = self.sel == i;
        self.sel = i;
        again || !matches!(self.page, Page::Browse { .. })
    }

    pub fn nav(&mut self, up: bool, down: bool, back: bool) -> Act {
        let a = self.nav_inner(up, down, back);
        self.leave_direct(a)
    }

    pub fn accept(&mut self) -> Act {
        let a = self.accept_inner();
        self.leave_direct(a)
    }

    /// Opened from the game menu: coming back to the Saves home page closes instead.
    fn leave_direct(&mut self, a: Act) -> Act {
        if self.direct && matches!(self.page, Page::Home) {
            return Act::Close;
        }
        a
    }

    fn nav_inner(&mut self, up: bool, down: bool, back: bool) -> Act {
        let n = self.items().len();
        if up && self.sel > 0 {
            self.sel -= 1;
        }
        if down && self.sel + 1 < n {
            self.sel += 1;
        }
        if back {
            match self.page {
                Page::Home => return Act::Close,
                Page::ProfileActions(_) => self.go(Page::Profiles),
                Page::Nickname { close: true, .. } => return Act::Close,
                Page::Nickname { .. } => self.finish_nickname(false),
                Page::DriveLink(_) => {
                    self.typing = false;
                    self.go(Page::Home);
                }
                Page::CuteCharmConfirm(_) => self.cute_charm_page(),
                Page::Working(..) | Page::Exporting(_) => {}
                _ => self.go(Page::Home),
            }
        }
        Act::None
    }

    fn accept_inner(&mut self) -> Act {
        let items = self.items();
        let Some((label, _, enabled)) = items.get(self.sel).cloned() else { return Act::None };
        if !enabled {
            return Act::None;
        }
        let sel = self.sel;
        match std::mem::replace(&mut self.page, Page::Home) {
            Page::Home => {
                if label.starts_with("Save profiles") {
                    self.go(Page::Profiles);
                } else if label.starts_with("Event gifts") {
                    let g = self.game.clone().unwrap();
                    let list = crate::gifts::list(&g);
                    let waiting = crate::gifts::waiting(&g);
                    self.go(Page::Gifts(list, waiting));
                } else if label.starts_with("Export") {
                    let lib = self.lib.clone();
                    let (tx, rx) = channel();
                    std::thread::spawn(move || {
                        let _ = tx.send(export(&lib));
                    });
                    self.go(Page::Exporting(rx));
                } else if label.starts_with("Import a save from Google Drive…") {
                    let lib = self.lib.clone();
                    let (tx, rx) = channel();
                    std::thread::spawn(move || {
                        let _ = tx.send(from_drive(&lib));
                    });
                    self.go(Page::Working("Looking for saves on Google Drive…".into(), rx));
                } else if label.starts_with("Import a save from a Google Drive link") {
                    // Pasting is the usual way in; choosing the box types instead.
                    self.go(Page::DriveLink(String::new()));
                    self.sel = 1;
                } else if label.starts_with("Import") {
                    let d = home().join("Downloads");
                    self.browse(if d.exists() { d } else { home() });
                } else {
                    return Act::Close;
                }
            }
            Page::Profiles => {
                let g = self.game.clone().unwrap();
                let list = profiles::list(&g);
                if sel < list.len() {
                    self.go(Page::ProfileActions(list[sel].clone()));
                } else if sel == list.len() {
                    match profiles::create(&g, "Save", None) {
                        Ok(n) => {
                            self.changed = true;
                            self.nickname_page(n, false);
                        }
                        Err(e) => {
                            self.toast = Some(e);
                            self.page = Page::Profiles;
                            self.sel = sel;
                        }
                    }
                } else {
                    self.go(Page::Home);
                }
            }
            Page::ProfileActions(p) => {
                let g = self.game.clone().unwrap();
                let r = match sel {
                    0 => profiles::set_favorite(&g, &p).map(|_| format!("“{}” is now the favorite", profiles::label(&g, &p))),
                    1 => {
                        self.nickname_page(p, false);
                        return Act::None;
                    }
                    2 => profiles::create(&g, &format!("{p} copy"), Some(&p)).map(|n| format!("Duplicated into “{n}”")),
                    3 => profiles::delete(&g, &p).map(|_| format!("Deleted “{p}” (kept in the backups folder)")),
                    _ => {
                        self.go(Page::Profiles);
                        return Act::None;
                    }
                };
                self.toast = Some(r.unwrap_or_else(|e| e));
                self.changed = true;
                self.go(Page::Profiles);
            }
            Page::Browse { dir, entries } => {
                let target = match sel {
                    0 => {
                        let p = dir.parent().map(Path::to_path_buf).unwrap_or(dir.clone());
                        self.browse(p);
                        return Act::None;
                    }
                    1 => dir.clone(),
                    i => match entries.get(i - 2) {
                        Some((p, true)) => {
                            let p = p.clone();
                            self.browse(p);
                            return Act::None;
                        }
                        Some((p, false)) => p.clone(),
                        None => return Act::None,
                    },
                };
                let lib = self.lib.clone();
                let (tx, rx) = channel();
                std::thread::spawn(move || {
                    let _ = tx.send(collect(&target, &lib));
                });
                self.go(Page::Working("Looking for saves…".into(), rx));
            }
            Page::Pick(found) => match found.get(sel).cloned() {
                Some(f) if f.name.to_lowercase().ends_with(".rxdata") => {
                    self.go(Page::Msg("That's a PC fan-game save. Lantern exports those, but importing them into PC games isn't supported yet.".into()));
                }
                Some(f) => self.go(Page::Target(f)),
                None => self.go(Page::Home),
            },
            Page::Target(f) => {
                let mut games: Vec<Game> = self.lib.games.iter().filter(|g| profiles::supported(g)).cloned().collect();
                games.sort_by_key(|g| Some(&g.title) != f.guess.as_ref());
                if let Some(g) = games.get(sel) {
                    let name = format!("Imported {}", f.when.map(|d| d.format("%Y-%m-%d %H%M").to_string()).unwrap_or_else(|| "save".into()));
                    match profiles::import(g, &name, &f.bytes) {
                        Ok(n) => {
                            self.changed = true;
                            self.go(Page::Msg(format!(
                                "Imported into {} as the profile “{n}”. Nothing was overwritten. Pick it on the library with LB / RB (or [ and ]) before pressing Play, or make it the favorite in Save profiles.",
                                g.title
                            )));
                        }
                        Err(e) => self.go(Page::Msg(e)),
                    }
                } else {
                    self.go(Page::Home);
                }
            }
            Page::Gifts(list, _waiting) => match list.get(sel).cloned() {
                Some(g) => self.go(Page::GiftConfirm(g)),
                None => self.go(Page::Home),
            },
            Page::GiftConfirm(gift) => {
                let g = self.game.clone().unwrap();
                if sel == 0 {
                    let msg = match crate::gifts::send(&g, &gift) {
                        Ok(m) => m,
                        Err(e) => format!("Not sent: {e}"),
                    };
                    self.changed = true;
                    self.go(Page::Msg(msg));
                } else {
                    let list = crate::gifts::list(&g);
                    let waiting = crate::gifts::waiting(&g);
                    self.go(Page::Gifts(list, waiting));
                }
            }
            Page::CuteCharm(st, groups) => {
                let restore = st.as_ref().map(|s| s.original.is_some()).unwrap_or(false);
                let g = self.game.clone().unwrap();
                if restore && sel == 0 {
                    let msg = crate::cutecharm::restore(&g).unwrap_or_else(|e| format!("Nothing changed: {e}"));
                    self.changed = true;
                    self.go(Page::Msg(msg));
                } else if let (Ok(_), Some(gr)) = (&st, groups.get(sel - restore as usize)) {
                    self.go(Page::CuteCharmConfirm(gr.clone()));
                } else {
                    self.go(Page::Home);
                }
            }
            Page::CuteCharmConfirm(gr) => {
                if sel == 0 {
                    let g = self.game.clone().unwrap();
                    let msg = crate::cutecharm::apply(&g, &gr).unwrap_or_else(|e| format!("Nothing changed: {e}"));
                    self.changed = true;
                    self.go(Page::Msg(msg));
                } else {
                    self.cute_charm_page();
                }
            }
            Page::Nickname { profile, text, close } => {
                self.page = Page::Nickname { profile, text, close };
                self.sel = sel;
                match sel {
                    0 => self.typing = true,
                    1 => self.finish_nickname(true),
                    _ => {
                        if close {
                            return Act::Close;
                        }
                        self.finish_nickname(false);
                    }
                }
            }
            Page::Msg(_) => self.go(Page::Home),
            Page::DriveLink(text) => {
                self.page = Page::DriveLink(text);
                self.sel = sel;
                match sel {
                    0 => self.typing = true,
                    1 => self.want_paste = true,
                    2 => self.download_link(),
                    _ => {
                        self.typing = false;
                        self.go(Page::Home);
                    }
                }
            }
            p => self.page = p,
        }
        Act::None
    }

    fn poll(&mut self) {
        match &self.page {
            Page::Working(_, rx) => match rx.try_recv() {
                Ok(Ok(found)) => self.go(Page::Pick(found)),
                Ok(Err(e)) => self.go(Page::Msg(e)),
                Err(_) => {}
            },
            Page::Exporting(rx) => match rx.try_recv() {
                Ok(Ok(p)) => self.go(Page::Msg(format!("Exported to {}", p.display()))),
                Ok(Err(e)) => self.go(Page::Msg(format!("Export failed: {e}"))),
                Err(_) => {}
            },
            _ => {}
        }
    }

    pub fn draw(&mut self, gfx: &mut Gfx, dt: f32, xbox: bool) {
        self.poll();
        let th = settings::theme();
        let lw = gfx.lw();
        gfx.canvas.set_draw_color(th.bg);
        gfx.canvas.clear();
        gfx.grad_v(0.0, 0.0, lw, 420.0, th.accent, 70, 0);
        crate::deco::ambient(gfx);
        let m = 100.0;
        gfx.text("SAVES", 20.0, true, m, 50.0, with_alpha(WHITE, 170), Align::Left);
        let (h, d) = match &self.page {
            Page::Home => ("Saves".to_string(), "Profiles, export and import. Lantern never overwrites a save when importing.".to_string()),
            Page::Profiles => (format!("Save Profiles · {}", self.game.as_ref().map(|g| g.title.as_str()).unwrap_or("")), "★ marks the favorite, which the library launches by default.".into()),
            Page::ProfileActions(p) => {
                let g = self.game.as_ref().unwrap();
                let name = profiles::label(g, p);
                (format!("Save “{name}”"), if name != *p { format!("Profile file: {p}") } else { String::new() })
            }
            Page::Nickname { profile, .. } => (
                "Name This Save".into(),
                format!("A nickname for “{profile}” of {}: shown in the library, the game menu and here. Leave it empty to use “{profile}”.", self.game.as_ref().map(|g| g.title.as_str()).unwrap_or("")),
            ),
            Page::Browse { dir, .. } => ("Import Saves From…".into(), dir.display().to_string()),
            Page::Working(l, _) => (l.clone(), String::new()),
            Page::Exporting(_) => ("Exporting…".into(), String::new()),
            Page::Pick(_) => ("Saves Found".into(), "Newest first. Choose one to import as a new profile.".into()),
            Page::Target(f) => (format!("Import “{}” Into…", f.name), "It becomes a new profile; the game's other saves are untouched.".into()),
            Page::Msg(t) => ("Saves".into(), t.clone()),
            Page::DriveLink(_) => (
                "Import From a Google Drive Link".into(),
                "Lantern only sees saves it put on Drive itself. For one you uploaded on drive.google.com: Share → General access → “Anyone with the link”, copy the link and paste it here. It's then imported as a new profile of the game you pick.".into(),
            ),
            Page::Gifts(list, _) => (
                format!("Event Gifts · {}", self.game.as_ref().map(|g| g.title.as_str()).unwrap_or("")),
                format!("{} Wonder Cards this game can receive (★ unlocks a special event). From PKHeX's event database and your {}/Gifts folder.", list.len(), crate::config::games_dir_label()),
            ),
            Page::CuteCharm(st, _) => (
                format!("Cute Charm Shinies · {}", self.game.as_ref().map(|g| g.title.as_str()).unwrap_or("")),
                match st {
                    Ok(_) => "Generation IV's Cute Charm glitch: with a Cute Charm Pokémon first in your party, wild Pokémon get one of 25 fixed personality values. Lantern sets your save's hidden Secret ID so a group of those comes out shiny. Pick the natures you want; your Trainer ID stays the same.".into(),
                    Err(e) => format!("Can't set this up: {e}."),
                },
            ),
            Page::CuteCharmConfirm(gr) => (
                format!("{} · {}", gr.lead(), gr.natures_text()),
                format!(
                    "Lantern changes your save's Secret ID so {} from a {} Cute Charm lead are shiny when they have these natures: {}. Your own Pokémon move to the new ID so they keep obeying (any whose shininess would change stay as they are). Close the game first if it's running.",
                    crate::cutecharm::TABLES[gr.table].target,
                    if crate::cutecharm::TABLES[gr.table].female_lead { "female" } else { "male" },
                    gr.natures.join(", ")
                ),
            ),
            Page::GiftConfirm(g) => (
                g.title.clone(),
                format!("{}. Lantern puts this Wonder Card into your save the way the official distribution did; the deliveryman then hands it over in the game. Close the game first if it's running.", g.what),
            ),
        };
        gfx.text(&h, 40.0, true, m, 84.0, WHITE, Align::Left);
        let mut dy = 140.0;
        for l in crate::wrap(gfx, &d, 20.0, lw - 2.0 * m) {
            gfx.text(&l, 20.0, false, m, dy, with_alpha(WHITE, 160), Align::Left);
            dy += 28.0;
        }
        if matches!(self.page, Page::Working(..) | Page::Exporting(_)) {
            gfx.text("Please wait…", 26.0, false, m, 240.0, with_alpha(WHITE, 180), Align::Left);
            return;
        }
        let items = self.items();
        let top = dy + 40.0;
        let row_h = 58.0;
        let visible = ((1080.0 - top - 110.0) / row_h).floor().max(1.0) as usize;
        let target = (self.sel as f32 - visible as f32 / 2.0 + 1.0).clamp(0.0, items.len().saturating_sub(visible) as f32);
        self.scroll += (target - self.scroll) * (1.0 - (-dt * 14.0).exp());
        // The gift list leaves room on the right for the highlighted gift's details.
        let panel_w = if matches!(self.page, Page::Gifts(..) | Page::CuteCharm(Ok(_), _)) { 520.0f32.min(lw * 0.36) } else { 0.0 };
        let w = (lw - 2.0 * m - if panel_w > 0.0 { panel_w + 40.0 } else { 0.0 }).min(1300.0);
        gfx.canvas.set_clip_rect(Some(gfx.r(m - 30.0, top - 10.0, w + 60.0, visible as f32 * row_h + 10.0)));
        for (i, (label, detail, enabled)) in items.iter().enumerate() {
            let y = top + (i as f32 - self.scroll) * row_h;
            if y < top - row_h || y > top + visible as f32 * row_h {
                continue;
            }
            let on = i == self.sel;
            gfx.hit(m - 18.0, y - 6.0, w, 50.0, Hit::Item(5, i));
            if on {
                crate::rounded_rect(gfx, m - 18.0, y - 6.0, w, 50.0, 16.0, if *enabled { WHITE } else { Color::RGBA(70, 72, 82, 255) });
            }
            let c = match (on, *enabled) {
                (true, true) => Color::RGBA(12, 14, 20, 255),
                (_, false) => with_alpha(WHITE, 95),
                _ => WHITE,
            };
            let shown = if matches!(self.page, Page::Profiles | Page::Nickname { .. }) { label.clone() } else { crate::title_case(label) };
            let lwid = gfx.text(&shown, 22.0, on, m, y, c, Align::Left);
            if !detail.is_empty() && lwid < w - 300.0 {
                gfx.text(detail, 17.0, false, m + w - 40.0, y + 5.0, if on { Color::RGBA(12, 14, 20, 160) } else { with_alpha(WHITE, 120) }, Align::Right);
            }
        }
        gfx.canvas.set_clip_rect(None);
        if panel_w > 0.0 {
            let gift = if let Page::Gifts(list, _) = &self.page { list.get(self.sel).cloned() } else { None };
            if let Some(gift) = gift {
                self.gift_panel(gfx, &gift, m + w + 40.0, top - 6.0, panel_w);
            }
            self.cute_charm_panel(gfx, m + w + 40.0, top - 6.0, panel_w);
        }
        crate::hints(gfx, &[("A", "Choose"), ("B", "Back")], xbox);
    }

    /// Beside the Cute Charm groups: the save's IDs and what's shiny now, then the
    /// highlighted group's natures, who it works on, and whether the lead is right.
    fn cute_charm_panel(&mut self, gfx: &mut Gfx, x: f32, y: f32, w: f32) {
        let Page::CuteCharm(Ok(st), groups) = &self.page else { return };
        let restore = st.original.is_some() as usize;
        let group = self.sel.checked_sub(restore).and_then(|i| groups.get(i)).cloned();
        let h = 1080.0 - y - 130.0;
        crate::rounded_rect(gfx, x, y, w, h, 18.0, settings::theme().panel);
        let (px, mut yy) = (x + 28.0, y + 24.0);
        let tw = w - 56.0;
        let gold = Color::RGBA(250, 190, 40, 255);
        let label = |gfx: &mut Gfx, t: &str, yy: &mut f32| {
            gfx.text(t, 14.0, true, px, *yy, with_alpha(WHITE, 110), Align::Left);
            *yy += 24.0;
        };
        let para = |gfx: &mut Gfx, t: &str, c: Color, yy: &mut f32| {
            for l in crate::wrap(gfx, t, 18.0, tw) {
                gfx.text(&l, 18.0, false, px, *yy, c, Align::Left);
                *yy += 25.0;
            }
        };
        label(gfx, "YOUR SAVE", &mut yy);
        para(gfx, &format!("{}  ·  ID {:05}  ·  Secret ID {:05}", st.trainer, st.tid, st.sid), WHITE, &mut yy);
        let active = st.active();
        if active.is_empty() {
            para(gfx, "Not set up: Cute Charm gives no shinies with these IDs.", with_alpha(WHITE, 150), &mut yy);
        } else {
            for a in &active {
                para(gfx, &format!("Set now: {} · {}", a.lead(), a.natures_text()), gold, &mut yy);
            }
        }
        yy += 14.0;
        let Some(gr) = group else {
            if restore == 1 && self.sel == 0 {
                label(gfx, "UNDO", &mut yy);
                para(gfx, "Puts back the Secret ID this save had before Lantern changed it, and moves your Pokémon back with it. A backup is made first.", WHITE, &mut yy);
            }
            return;
        };
        let t = &crate::cutecharm::TABLES[gr.table];
        // The lead: sprite on the right, the check beside it.
        let size = 96.0f32;
        if let Some(l) = &st.lead {
            let want = crate::sprites::Want { national: Some(l.national), species: l.species.clone(), shiny: false, form: 0, female: false, gen: 0 };
            let title = self.game.as_ref().map(|g| g.title.clone()).unwrap_or_default();
            if let Some(path) = crate::sprites::find(&self.lib, &title, &want) {
                let tex = self.sprite_tex.entry((path.clone(), size as u32)).or_insert_with(|| crate::bank_ui::sprite_texture(gfx, &path, size, false));
                if let Some((tx, w2, h2)) = tex {
                    crate::bank_ui::draw_sprite_at(gfx, tx, *w2, *h2, x + w - 28.0 - size, yy - 6.0, size, 255);
                }
            }
        }
        label(gfx, "LEAD", &mut yy);
        let (ok, msg) = crate::cutecharm::lead_check(st.lead.as_ref(), t.female_lead);
        let lead_top = yy;
        for l in crate::wrap(gfx, &msg, 18.0, tw - size - 12.0) {
            gfx.text(&l, 18.0, false, px, yy, if ok { Color::RGBA(120, 220, 140, 255) } else { WHITE }, Align::Left);
            yy += 25.0;
        }
        yy = yy.max(lead_top + size - 10.0) + 12.0;
        label(gfx, "WORKS ON", &mut yy);
        para(gfx, &format!("Wild {} ({:.0}% of them shiny).", t.target, gr.percent()), WHITE, &mut yy);
        yy += 12.0;
        label(gfx, "SHINY NATURES", &mut yy);
        para(gfx, &gr.natures.join(", "), gold, &mut yy);
        let also: Vec<String> = groups.iter().filter(|o| o.psv == gr.psv && o.table != gr.table).map(|o| format!("{} · {}", o.lead(), crate::cutecharm::TABLES[o.table].target)).collect();
        if !also.is_empty() {
            yy += 8.0;
            para(gfx, &format!("Also shiny with this ID: {}", also.join("; ")), with_alpha(WHITE, 150), &mut yy);
        }
        yy += 12.0;
        if yy < y + h - 150.0 {
            label(gfx, "GOOD TO KNOW", &mut yy);
            para(
                gfx,
                "Cute Charm: Clefairy, Clefable, Cleffa, Jigglypuff, Wigglytuff, Igglybuff, Skitty, Delcatty, Lopunny. It can be fainted. It works 2 times in 3, never on single-gender or genderless Pokémon (so not legendaries but Heatran).",
                with_alpha(WHITE, 150),
                &mut yy,
            );
        }
    }

    /// The highlighted gift: what it is, and for a Pokémon its sprite (from this game,
    /// another of the player's games, or their PokéSprite icons), shininess, level,
    /// trainer, held item, nature, ball and moves.
    fn gift_panel(&mut self, gfx: &mut Gfx, gift: &crate::gifts::Gift, x: f32, y: f32, w: f32) {
        use crate::gifts::GiftShiny;
        let h = 1080.0 - y - 130.0;
        crate::rounded_rect(gfx, x, y, w, h, 18.0, settings::theme().panel);
        let (px, mut yy) = (x + 28.0, y + 24.0);
        let dim = with_alpha(WHITE, 140);
        for (k, l) in crate::wrap(gfx, &gift.title, 24.0, w - 56.0).iter().enumerate().take(2) {
            gfx.text(l, 24.0, true, px, yy + k as f32 * 30.0, WHITE, Align::Left);
        }
        yy += if gfx.measure(&gift.title, 24.0, true).0 > w - 56.0 { 64.0 } else { 36.0 };
        gfx.text(&gift.what, 18.0, false, px, yy, dim, Align::Left);
        yy += 36.0;
        let Some(mon) = &gift.mon else {
            // An item gift: its icon (PokéSprite) beside the card's details.
            let item = gift.what.split_once(" · ").map(|(_, n)| n.to_string()).unwrap_or_default();
            if crate::bank_ui::draw_item(gfx, &mut self.item_tex, &item, x + w - 28.0 - 96.0, yy - 40.0, 96.0) {
                yy += 10.0;
            }
            gfx.text(&format!("Gen {} Wonder Card · {}", gift.gen, gift.source), 17.0, false, px, yy, with_alpha(WHITE, 110), Align::Left);
            return;
        };
        // Sprite on the right of the facts block, sized to the space that's left.
        let size = 140.0f32.min(w * 0.32);
        let (sx, sy) = (x + w - 28.0 - size, yy);
        let want = crate::sprites::Want { national: mon.national, species: mon.species.clone(), shiny: mon.shiny == GiftShiny::Always, form: 0, female: false, gen: 0 };
        let title = self.game.as_ref().map(|g| g.title.clone()).unwrap_or_default();
        if let Some(path) = crate::sprites::find(&self.lib, &title, &want) {
            // The same scale as everywhere else in Lantern.
            let tex = self.sprite_tex.entry((path.clone(), size as u32)).or_insert_with(|| crate::bank_ui::sprite_texture(gfx, &path, size, false));
            if let Some((t, tw, th)) = tex {
                crate::bank_ui::draw_sprite_at(gfx, t, *tw, *th, sx, sy, size, 255);
            }
        }
        let text_w = sx - px - 16.0;
        let line = |gfx: &mut Gfx, label: &str, value: &str, color: Color, yy: &mut f32| {
            gfx.text(label, 14.0, true, px, *yy + 4.0, with_alpha(WHITE, 110), Align::Left);
            let v: String = if gfx.measure(value, 19.0, false).0 > text_w - 90.0 {
                let mut s = value.to_string();
                while !s.is_empty() && gfx.measure(&format!("{s}…"), 19.0, false).0 > text_w - 90.0 {
                    s.pop();
                }
                format!("{s}…")
            } else {
                value.to_string()
            };
            gfx.text(&v, 19.0, false, px + 90.0, *yy, color, Align::Left);
            *yy += 30.0;
        };
        let name = if mon.egg { format!("Egg ({})", mon.species) } else { mon.species.clone() };
        let lv = mon.level.map(|l| format!("  ·  Lv {l}")).unwrap_or_default();
        line(gfx, "POKÉMON", &format!("{name}{lv}"), WHITE, &mut yy);
        let (shiny, color) = match mon.shiny {
            GiftShiny::Always => ("Always shiny", Color::RGBA(250, 190, 40, 255)),
            GiftShiny::Never => ("Never shiny", WHITE),
            GiftShiny::Random => ("Usual odds", WHITE),
            GiftShiny::Unknown => ("Decided when received", dim),
        };
        line(gfx, "SHINY", shiny, color, &mut yy);
        let ot = match &mon.ot {
            Some((n, id)) => format!("{n} ({id:05})"),
            None => "Your trainer".into(),
        };
        line(gfx, "TRAINER", &ot, WHITE, &mut yy);
        if let Some(item) = &mon.item {
            crate::bank_ui::draw_item(gfx, &mut self.item_tex, item, px + 58.0, yy - 4.0, 28.0);
        }
        line(gfx, "ITEM", mon.item.as_deref().unwrap_or("None"), WHITE, &mut yy);
        line(gfx, "NATURE", mon.nature.as_deref().unwrap_or("Random"), WHITE, &mut yy);
        if let Some(b) = mon.ball {
            line(gfx, "BALL", b, WHITE, &mut yy);
        }
        yy = yy.max(sy + size + 10.0) + 10.0;
        gfx.text("MOVES", 14.0, true, px, yy, with_alpha(WHITE, 110), Align::Left);
        yy += 24.0;
        for mv in &mon.moves {
            if yy > y + h - 60.0 {
                break;
            }
            gfx.text(mv, 19.0, false, px, yy, WHITE, Align::Left);
            yy += 28.0;
        }
        gfx.text(&format!("Gen {} Wonder Card · {}", gift.gen, gift.source), 15.0, false, px, y + h - 34.0, with_alpha(WHITE, 100), Align::Left);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unwraps_gzip_and_desmume_footer() {
        let mut dsv = vec![0xAAu8; 0x2000];
        dsv.extend_from_slice(b"|<--Snip above here to create a raw sav by excluding this DeSmuME savedata footer:");
        dsv.extend_from_slice(&[1, 0, 4, 0, 0, 0, 8, 0]);
        dsv.extend_from_slice(b"|-DESMUME SAVE-|");
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        gz.write_all(&dsv).unwrap();
        let dsz = gz.finish().unwrap();
        assert_eq!(raw_save(dsz), vec![0xAA; 0x2000]);
        assert_eq!(raw_save(dsv), vec![0xAA; 0x2000]);
        assert_eq!(raw_save(vec![1, 2, 3]), vec![1, 2, 3]);
    }

    #[test]
    fn rom_code_in_name() {
        assert_eq!(code_in_name("sav-POKEMON SS IPGE 4.dsz").map(|g| g.id), Some("soulsilver"));
        assert_eq!(code_in_name("Emerald (BPEE).sav").map(|g| g.id), Some("emerald"));
        assert!(code_in_name("my save.sav").is_none());
    }

}
