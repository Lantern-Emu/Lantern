//! Add Game screen: a file explorer (places, path bar, columns, filter and sort) →
//! detect → confirm → artwork, plus "Add a patch": patch file → an existing title or a game
//! file → a new title or an override. Controller, keyboard and mouse all work.
//! Slow work runs on a background thread.

use crate::addgame::{self, ArtCand, Detected, What};
use crate::config::{expand, home, system_label, Game, Library};
use crate::gfx::{Align, Gfx, Hit};
use crate::settings::with_alpha;
use crate::ui::{self, Popup};
use sdl2::event::Event;
use sdl2::keyboard::Keycode;
use sdl2::pixels::Color;
use std::path::{Path, PathBuf};
use crate::unpack::{self, Progress};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Instant, SystemTime};

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color::RGBA(r, g, b, a)
}
const WHITE: Color = Color::RGBA(255, 255, 255, 255);
const INK: Color = Color::RGBA(12, 14, 20, 255);
const ROLES: [&str; 3] = ["cover", "hero", "logo"];
const ROLE_NAMES: [&str; 3] = ["Cover", "Background", "Logo"];

/// Hit-list ids used by the explorer (besides 3 = rows, 6 = art roles, 7 = tick boxes).
pub const SIDEBAR: u8 = 10;
pub const CRUMBS: u8 = 11;
pub const TOOLS: u8 = 12;
/// Popup owners for the explorer's toolbar dropdowns.
const OWN_SHOW: usize = 10_000;
const OWN_SORT: usize = 10_001;

/// Shortens text from the left ("…/Downloads/game.zip") until it fits `max_w`.
fn fit_left(gfx: &mut Gfx, s: &str, px: f32, max_w: f32) -> String {
    if gfx.measure(s, px, false).0 <= max_w {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let mut lo = 0;
    while lo < chars.len() {
        let t: String = std::iter::once('…').chain(chars[lo..].iter().copied()).collect();
        if gfx.measure(&t, px, false).0 <= max_w {
            return t;
        }
        lo += (chars.len() - lo).max(8) / 8;
    }
    "…".into()
}

/// Shortens text from the right ("Pokemon - Black Versi…").
fn fit_right(gfx: &mut Gfx, s: &str, px: f32, bold: bool, max_w: f32) -> String {
    if gfx.measure(s, px, bold).0 <= max_w {
        return s.to_string();
    }
    let mut chars: Vec<char> = s.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let t: String = chars.iter().copied().chain(std::iter::once('…')).collect();
        if gfx.measure(&t, px, bold).0 <= max_w {
            return t;
        }
    }
    "…".into()
}

enum Job {
    Detected(Result<Detected, String>),
    Unpacked(Result<PathBuf, String>),
    /// (title, what Lantern set up for it)
    Installed(Result<(String, String), String>, #[allow(dead_code)] Detected),
    Online(bool, String),
    Cands(Vec<ArtCand>, String),
    Saved(Result<(), String>, String),
    /// Several files added at once: (summary, last title added)
    Batch((String, Option<String>)),
    /// A PC game folder looked over before it's moved: a warning if it holds more than one game.
    FolderCheck(Detected, bool, Option<String>),
    /// Ticked files sized up before adding: the files, their folder, a warning if slow.
    BatchCheck(Vec<PathBuf>, PathBuf, Option<String>),
    /// Library games a patch could go onto.
    PatchGames(PathBuf, Vec<(String, PathBuf, Option<bool>)>),
    /// A game file picked for a patch, and whether the patch was made for it.
    PatchFits(PathBuf, PathBuf, Option<bool>),
    /// Patches found inside a zip / 7z / rar.
    PatchArchive(Result<Vec<PathBuf>, String>),
    /// Patch applied: (title, message, ask for artwork)
    Patched(Result<(String, String, bool), String>),
    /// Console files imported: the report.
    Imported(Result<String, String>),
}

/// Adds several files one after another with the automatic setup, and sums it up.
/// A cancel stops before the next file (the one being unpacked is cleaned up).
fn add_many(files: Vec<PathBuf>, lib: &Library, p: &Progress) -> (String, Option<String>) {
    let mut lines = Vec::new();
    let mut last = None;
    let mut lib = lib.clone();
    let n = files.len();
    for (i, f) in files.into_iter().enumerate() {
        let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if p.cancelled() {
            lines.push(format!("Stopped: {} not added.", if n - i == 1 { "1 file".to_string() } else { format!("{} files", n - i) }));
            break;
        }
        p.set_note(format!("{} of {n}: {name}", i + 1));
        let mut det = addgame::detect(&f, &lib);
        if let Ok(d) = &det {
            if d.what == What::Archive {
                det = addgame::unpack(d, p).and_then(|p| addgame::detect(&p, &lib));
            }
        }
        let r = det.and_then(|d| {
            if let Some(dup) = &d.duplicate_of {
                return Err(format!("already in your library as {dup}"));
            }
            let copy = !d.src.starts_with(home().join("Downloads")) && d.src != d.dest;
            if addgame::folder_warning(&d, copy).is_some() {
                return Err("its folder looks like more than one game; add it on its own".into());
            }
            addgame::install(&d, copy, &lib)
        });
        match r {
            Ok(t) => {
                let setup = crate::auto::after_add(&t);
                lines.push(format!("✓ {}", setup.lines().next().unwrap_or(&t)));
                lines.extend(setup.lines().skip(1).map(|l| format!("      {l}")));
                last = Some(t);
                if let Ok(l) = Library::load() {
                    lib = l;
                }
            }
            Err(e) if e == unpack::CANCELLED => {}
            Err(e) => lines.push(format!("✗ {name}: {e}")),
        }
    }
    (lines.join("\n"), last)
}

/// What the explorer is choosing.
#[derive(Clone, Copy, PartialEq)]
enum Want {
    Games,
    Images,
    Patch,
    /// The game file a patch goes onto.
    PatchBase,
    /// Console files (keys, BIOS) to import, opened from Settings.
    SystemFiles,
    /// A folder of games for Settings → Game folders.
    GameFolder,
}

#[derive(Clone)]
struct Entry {
    path: PathBuf,
    dir: bool,
    kind: String,
    size: u64,
    modified: Option<SystemTime>,
}

fn ext_of(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

fn kind_of(p: &Path) -> String {
    let e = ext_of(p);
    match e.as_str() {
        "gba" => "GBA game".into(),
        "gb" | "gbc" => "Game Boy game".into(),
        "nds" | "srl" => "DS game".into(),
        "3ds" | "cci" | "cxi" | "zcci" => "3DS game".into(),
        "cia" => "3DS package".into(),
        "ips" | "bps" | "xdelta" | "vcdiff" | "ups" | "ebp" => format!("Patch ({})", e.to_uppercase()),
        "zip" | "7z" | "rar" => "Archive".into(),
        "png" | "jpg" | "jpeg" | "apng" | "webp" => "Image".into(),
        "exe" => "Windows program".into(),
        "appimage" => "Linux program".into(),
        "sav" | "srm" | "dsv" => "Save file".into(),
        "" => "File".into(),
        e => format!("{} file", e.to_uppercase()),
    }
}

fn size_label(n: u64) -> String {
    match n {
        n if n >= 1 << 30 => format!("{:.1} GB", n as f64 / (1u64 << 30) as f64),
        n if n >= 1 << 20 => format!("{:.1} MB", n as f64 / (1u64 << 20) as f64),
        n if n >= 1 << 10 => format!("{} KB", n >> 10),
        n => format!("{n} B"),
    }
}

fn date_label(t: Option<SystemTime>) -> String {
    t.map(|t| chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%d %H:%M").to_string()).unwrap_or_default()
}

/// Places in the sidebar: (name, folder).
fn places() -> Vec<(String, PathBuf)> {
    let h = home();
    let mut v: Vec<(String, PathBuf)> = vec![
        ("Home".into(), h.clone()),
        ("Downloads".into(), h.join("Downloads")),
        ("Desktop".into(), h.join("Desktop")),
        ("Documents".into(), h.join("Documents")),
        ("Games".into(), h.join("Games")),
        ("Lantern".into(), crate::config::games_dir()),
        ("ROMs".into(), crate::config::games_dir().join("ROMs")),
        ("Fan Games".into(), crate::config::games_dir().join("Fan Games")),
        ("Patches".into(), crate::config::games_dir().join("Patches")),
        ("Pictures".into(), h.join("Pictures")),
    ];
    v.retain(|(_, p)| p.is_dir());
    // Removable drives and other disks.
    let user = h.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    for root in [PathBuf::from("/run/media").join(&user), PathBuf::from("/media").join(&user), PathBuf::from("/mnt")] {
        for e in std::fs::read_dir(&root).into_iter().flatten().flatten() {
            if e.path().is_dir() {
                v.push((format!("⏏ {}", e.file_name().to_string_lossy()), e.path()));
            }
        }
    }
    v.push(("Computer".into(), PathBuf::from("/")));
    v
}

enum Page {
    Home,
    /// use_here: this folder is itself a PC game
    Browse { dir: PathBuf, entries: Vec<Entry>, use_here: bool },
    /// `progress`: work that can be cancelled and watched (unpacking).
    Working { label: String, rx: Receiver<Job>, since: Instant, progress: Option<Arc<Progress>> },
    /// Ticked files that take a while to add: go ahead? (`dir`: the folder to go back to)
    BatchAsk { files: Vec<PathBuf>, dir: PathBuf, text: String },
    Confirm { det: Detected, copy: bool },
    /// The game folder looks like more than one game: add it anyway?
    FolderAsk { det: Detected, copy: bool, text: String },
    /// Several patches came in one archive: which one?
    PatchPick { patches: Vec<PathBuf> },
    /// Patch chosen: where does it go?
    PatchTarget { patch: PathBuf },
    PatchGames { patch: PathBuf, games: Vec<(String, PathBuf, Option<bool>)> },
    /// Base chosen: new game or replace? `game` is the library game, None for a file.
    PatchHow { patch: PathBuf, base: PathBuf, game: Option<String>, fits: Option<bool>, title: String },
    /// Renaming a library game: its current title and the new one being typed.
    Rename { old: String, title: String },
    ArtAsk { title: String },
    OnlineAsk { title: String },
    /// candidates, and the roles each one fills (bit r = ROLES[r])
    ArtPick { title: String, cands: Vec<ArtCand>, roles: Vec<u8> },
    Msg { text: String, then_art: Option<String> },
}

pub enum Act {
    None,
    Close,
}

pub struct AddView {
    lib: Library,
    current: Option<Game>,
    page: Page,
    sel: usize,
    scroll: f32,
    thumbs: Vec<Option<crate::gfx::Tex>>,
    /// Artwork being chosen, kept while browsing for an image file.
    art_ctx: Option<(String, Vec<ArtCand>, Vec<u8>)>,
    /// Art picker: which of Cover / Background / Logo is highlighted on the current image.
    role_sel: usize,
    /// Game files ticked in the browser, to add together.
    marked: Vec<PathBuf>,
    want: Want,
    /// Explorer: show every file, not only the ones that fit.
    show_all: bool,
    /// Explorer sort: 0 name, 1 newest first, 2 largest first.
    sort: u8,
    /// Explorer: Some(i) while the places sidebar has the focus.
    side: Option<usize>,
    /// The patch whose game file is being chosen.
    patch_ctx: Option<PathBuf>,
    popup: Option<Popup>,
    /// Live previews: library card, background, logo; rebuilt when the choice changes.
    previews: Vec<Option<crate::gfx::Tex>>,
    preview_key: (usize, Vec<u8>),
    /// Rename screen: the game's fogged backdrop and its cover, made on first draw.
    glass: Option<(Option<crate::gfx::Tex>, Option<crate::gfx::Tex>)>,
    pub typing: bool,
    pub toast: Option<String>,
    /// Set when the library file changed: the app reloads and selects this title.
    pub reload: Option<String>,
    /// Opened from Settings to import console files: closing goes back there.
    pub from_settings: bool,
    /// Opened from Settings → Game folders: closing goes back to that page.
    pub to_folders: bool,
    /// The explorer was left while importing: the app closes this screen.
    pub close_now: bool,
    /// Opened on one task from the library's game menu: back at Home means done.
    pub direct: bool,
    /// Unpack progress as last measured: (folder, when it was first seen, bytes, when measured).
    meter: Option<(PathBuf, Instant, u64, Instant)>,
}

impl AddView {
    pub fn new(lib: Library, current: Option<Game>) -> Self {
        AddView {
            lib,
            current,
            page: Page::Home,
            sel: 0,
            scroll: 0.0,
            thumbs: Vec::new(),
            art_ctx: None,
            role_sel: 0,
            marked: Vec::new(),
            want: Want::Games,
            show_all: false,
            sort: 0,
            side: None,
            patch_ctx: None,
            popup: None,
            previews: Vec::new(),
            preview_key: (usize::MAX, Vec::new()),
            meter: None,
            glass: None,
            typing: false,
            toast: None,
            reload: None,
            from_settings: false,
            to_folders: false,
            close_now: false,
            direct: false,
        }
    }

    /// The library's Manage → Find artwork: straight to the artwork question.
    pub fn art_for(lib: Library, game: Game) -> Self {
        let mut v = AddView::new(lib, Some(game.clone()));
        v.go(Page::ArtAsk { title: game.title });
        v.direct = true;
        v
    }

    /// The library's Manage → Rename: straight to the name, ready to type.
    pub fn rename(lib: Library, game: Game) -> Self {
        let mut v = AddView::new(lib, Some(game.clone()));
        v.go(Page::Rename { old: game.title.clone(), title: game.title });
        v.direct = true;
        v.typing = true;
        v
    }

    /// Files dropped on the window: one gets the usual check and confirm, several are
    /// added together, as if ticked in the explorer.
    pub fn dropped(lib: Library, mut files: Vec<PathBuf>) -> Self {
        let mut v = AddView::new(lib, None);
        v.direct = true;
        if files.len() == 1 {
            v.detect(files.remove(0));
        } else {
            let dir = files[0].parent().map(Path::to_path_buf).unwrap_or_else(home);
            v.add_ticked(files, dir, false);
        }
        v
    }

    pub fn at_home(&self) -> bool {
        matches!(self.page, Page::Home)
    }

    /// Settings → Game folders → Add a folder: the explorer, to pick a folder of games.
    pub fn pick_game_folder(lib: Library) -> Self {
        let mut v = AddView::new(lib, None);
        v.from_settings = true;
        v.to_folders = true;
        let start = crate::gamedirs::detect().first().and_then(|(d, _)| d.parent().map(Path::to_path_buf)).unwrap_or_else(home);
        v.start_browse(Want::GameFolder, start);
        v
    }

    /// Settings → Import console files: the explorer, for zips / folders / single files.
    pub fn import_system_files(lib: Library) -> Self {
        let mut v = AddView::new(lib, None);
        v.from_settings = true;
        v.start_browse(Want::SystemFiles, home().join("Downloads"));
        v
    }

    pub fn set_library(&mut self, lib: Library) {
        self.lib = lib;
    }

    fn go(&mut self, p: Page) {
        for t in self.thumbs.drain(..).flatten() {
            drop(t);
        }
        self.page = p;
        self.sel = 0;
        self.scroll = 0.0;
        self.side = None;
        self.popup = None;
    }

    fn work(&mut self, label: &str, f: impl FnOnce() -> Job + Send + 'static) {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(f());
        });
        self.go(Page::Working { label: label.into(), rx, since: Instant::now(), progress: None });
    }

    /// Like `work`, for work that can be cancelled and shows its progress.
    fn work_stoppable(&mut self, label: &str, f: impl FnOnce(&Progress) -> Job + Send + 'static) {
        let (tx, rx) = channel();
        let progress = Arc::new(Progress::default());
        let p = progress.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f(&p));
        });
        self.go(Page::Working { label: label.into(), rx, since: Instant::now(), progress: Some(progress) });
    }

    /// Cancels the work on screen; it says when it has stopped.
    fn cancel_work(&mut self) {
        if let Page::Working { progress: Some(p), .. } = &self.page {
            p.cancel();
        }
    }

    /// Adds the ticked files, warning first when that takes a while.
    fn add_ticked(&mut self, files: Vec<PathBuf>, dir: PathBuf, checked: bool) {
        let lib = self.lib.clone();
        if !checked {
            self.work("Checking the files…", move || {
                let (mut bytes, mut secs) = (0, 0.0);
                for f in &files {
                    let copy = !f.starts_with(home().join("Downloads"));
                    let (b, t) = unpack::estimate(f, copy);
                    bytes += b;
                    secs += t;
                }
                let w = unpack::warning(bytes, secs).map(|w| format!("⚠ {} files · {w}. Games already added stay if you cancel.", files.len()));
                Job::BatchCheck(files, dir, w)
            });
            return;
        }
        self.work_stoppable("Adding your games…", move |p| Job::Batch(add_many(files, &lib, p)));
    }

    /// Adds the game, then says what's ready (route data, Bank).
    fn install(&mut self, det: Detected, copy: bool) {
        let lib = self.lib.clone();
        self.work("Adding…", move || {
            let r = addgame::install(&det, copy, &lib).map(|t| {
                let s = crate::auto::after_add(&t);
                (t, s)
            });
            Job::Installed(r, det)
        });
    }

    fn start_browse(&mut self, want: Want, dir: PathBuf) {
        self.want = want;
        self.marked.clear();
        let dir = if dir.is_dir() { dir } else { home() };
        self.browse(dir);
    }

    fn wanted(&self, p: &Path) -> bool {
        let e = ext_of(p);
        match self.want {
            Want::Images => ["png", "apng", "jpg", "jpeg"].contains(&e.as_str()),
            Want::Games => addgame::interesting(p),
            Want::Patch => addgame::PATCH_EXTS.contains(&e.as_str()) || addgame::ARCHIVE_EXTS.contains(&e.as_str()),
            Want::PatchBase if self.patch_ctx.as_deref().map(addgame::is_patch_set).unwrap_or(false) => ["3ds", "cci", "cxi"].contains(&e.as_str()),
            Want::PatchBase => ["gba", "gb", "gbc", "nds"].contains(&e.as_str()),
            Want::SystemFiles => crate::sysfiles::pickable(p),
            Want::GameFolder => addgame::ROM_EXTS.contains(&e.as_str()) || ["zip", "7z"].contains(&e.as_str()),
        }
    }

    fn browse(&mut self, dir: PathBuf) {
        let mut entries: Vec<Entry> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| !p.file_name().map(|n| n.to_string_lossy().starts_with('.')).unwrap_or(true))
            .filter(|p| p.is_dir() || self.show_all || self.wanted(p))
            .map(|p| {
                let md = std::fs::metadata(&p).ok();
                let dir = p.is_dir();
                Entry {
                    kind: if dir && addgame::is_patch_set(&p) { "3DS patch set".into() } else if dir { "Folder".into() } else { kind_of(&p) },
                    size: if dir { 0 } else { md.as_ref().map(|m| m.len()).unwrap_or(0) },
                    modified: md.and_then(|m| m.modified().ok()),
                    dir,
                    path: p,
                }
            })
            .collect();
        let name = |e: &Entry| e.path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        match self.sort {
            1 => entries.sort_by(|a, b| (!a.dir, std::cmp::Reverse(a.modified)).cmp(&(!b.dir, std::cmp::Reverse(b.modified)))),
            2 => entries.sort_by(|a, b| (!a.dir, std::cmp::Reverse(a.size), name(a)).cmp(&(!b.dir, std::cmp::Reverse(b.size), name(b)))),
            _ => entries.sort_by_key(|e| (!e.dir, name(e))),
        }
        let use_here = (self.want == Want::Games && addgame::folder_is_pc_game(&dir))
            || (self.want == Want::Patch && addgame::is_patch_set(&dir))
            || (self.want == Want::SystemFiles && crate::sysfiles::folder_has_some(&dir))
            || self.want == Want::GameFolder;
        self.go(Page::Browse { dir, entries, use_here });
    }

    /// Re-reads the folder (after a filter / sort change), keeping the highlight.
    fn refresh(&mut self) {
        if let Page::Browse { dir, .. } = &self.page {
            let (d, sel) = (dir.clone(), self.sel);
            self.browse(d);
            self.sel = sel.min(self.items().len().saturating_sub(1));
        }
    }

    /// Leaves the explorer for the page that opened it.
    fn leave_browse(&mut self) {
        match self.want {
            Want::Images => {
                self.want = Want::Games;
                if let Some((title, cands, roles)) = self.art_ctx.take() {
                    self.go(Page::ArtPick { title, cands, roles });
                } else {
                    self.go(Page::Home);
                }
            }
            Want::PatchBase => {
                self.want = Want::Games;
                match self.patch_ctx.take() {
                    Some(patch) => self.go(Page::PatchTarget { patch }),
                    None => self.go(Page::Home),
                }
            }
            Want::SystemFiles | Want::GameFolder => self.close_now = true,
            _ => {
                self.want = Want::Games;
                self.go(Page::Home);
            }
        }
    }

    fn game_by_title(&self, t: &str) -> Option<Game> {
        self.lib.games.iter().find(|g| g.title == t).cloned()
    }

    /// Rows for the current page: (label, detail, enabled). A label with a tab in it is a
    /// dropdown row: "Label\tValue".
    fn items(&self) -> Vec<(String, String, bool)> {
        match &self.page {
            Page::Home => {
                let mut v = vec![
                    ("Add games…".to_string(), "ROMs, 3DS images and packages, PC games, archives · tick several to add them together".to_string(), true),
                    ("Add a patch…".to_string(), "IPS / BPS / xdelta file or zip: add it to a game you already have, as a new title or over the old one".to_string(), true),
                ];
                if let Some(g) = &self.current {
                    v.push((format!("Find artwork for {}", g.title), "Scan the game offline, or search online".into(), true));
                }
                v.push(("Close".into(), String::new(), true));
                v
            }
            Page::Browse { dir, entries, use_here } => {
                let mut v = Vec::new();
                if !self.marked.is_empty() && self.want == Want::Games {
                    v.push((format!("Add the {} ticked file{}", self.marked.len(), if self.marked.len() == 1 { "" } else { "s" }), "Each one is recognised and set up automatically".into(), true));
                }
                if *use_here {
                    let what = match self.want {
                        Want::Patch => "Use this patch set",
                        Want::SystemFiles => "Import everything in this folder",
                        Want::GameFolder => "Use this folder for games",
                        _ => "Use this folder (PC game)",
                    };
                    v.push((what.into(), dir.display().to_string(), true));
                }
                v.push(("..".to_string(), "Up one folder".into(), dir.parent().is_some()));
                for e in entries {
                    let name = e.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                    let ok = e.dir || !self.show_all || self.wanted(&e.path);
                    v.push((name, e.kind.clone(), ok));
                }
                v
            }
            Page::Working { .. } => vec![],
            Page::BatchAsk { .. } => vec![("Add them".into(), String::new(), true), ("Cancel".into(), String::new(), true)],
            Page::FolderAsk { .. } => vec![("Go back".into(), String::new(), true), ("Add the whole folder".into(), String::new(), true)],
            Page::Confirm { det, copy } => {
                let mut v = vec![(
                    match det.what {
                        What::Patch => "Build and add this ROM hack".to_string(),
                        What::Archive => "Unpack and look inside".to_string(),
                        _ => "Add to Lantern".to_string(),
                    },
                    String::new(),
                    (det.what != What::Patch || det.base.is_some()) && det.duplicate_of.is_none(),
                )];
                if det.what != What::Archive {
                    v.push((format!("Title: {}", det.title), "Rename with the keyboard".into(), true));
                    v.push((format!("Shelf\t{}", shelf_name(&det.kind)), "Which shelf it goes on".into(), true));
                }
                if det.what != What::Archive && det.src != det.dest {
                    v.push((format!("The original file\t{}", if *copy { "Copy it" } else { "Move it" }), String::new(), true));
                }
                v.push(("Cancel".into(), String::new(), true));
                v
            }
            Page::PatchPick { patches } => {
                let mut v: Vec<(String, String, bool)> = patches
                    .iter()
                    .map(|p| {
                        let folder = p.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        (p.file_name().unwrap_or_default().to_string_lossy().into_owned(), format!("{} · in “{folder}”", kind_of(p)), true)
                    })
                    .collect();
                v.push(("Cancel".into(), String::new(), true));
                v
            }
            Page::PatchTarget { .. } => vec![
                ("Add to an existing title…".into(), "Pick a game in your library: Lantern checks which one the patch was made for".into(), true),
                ("A game file on this computer…".into(), "Pick the clean ROM yourself".into(), true),
                ("Cancel".into(), String::new(), true),
            ],
            Page::PatchGames { patch, games } => {
                let set = addgame::is_patch_set(patch);
                let mut v: Vec<(String, String, bool)> = games
                    .iter()
                    .map(|(t, _, fits)| {
                        let d = match fits {
                            Some(true) => "✓ made for this game",
                            Some(false) if set => "not the game this patch set is for",
                            Some(false) => "not the exact dump the patch names (often still works)",
                            None => "can't be checked (IPS patches carry no checksum)",
                        };
                        (t.clone(), d.to_string(), true)
                    })
                    .collect();
                v.push(("Cancel".into(), String::new(), true));
                v
            }
            Page::PatchHow { patch, base, game, title, .. } => {
                let what = game.clone().unwrap_or_else(|| base.file_name().unwrap_or_default().to_string_lossy().into_owned());
                vec![
                    ("Create a new title".into(), format!("A separate copy with its own saves; {what} stays as it is"), true),
                    (format!("Title: {title}"), "Rename with the keyboard".into(), true),
                    match game {
                        _ if addgame::is_patch_set(patch) => ("Override".into(), "Not for 3DS patch sets: the patched game always gets its own title and save".into(), false),
                        Some(g) => (format!("Override {g}"), "Same title, saves and place in the library; the clean ROM is kept".into(), true),
                        None => ("Patch this file in place".into(), "The original is kept beside it as “….unpatched”".into(), true),
                    },
                    ("Cancel".into(), String::new(), true),
                ]
            }
            Page::Rename { title, .. } => vec![
                (format!("Title: {title}"), "Type the new name (Backspace deletes, Enter finishes)".into(), true),
                ("Save".into(), String::new(), !title.trim().is_empty()),
                ("Cancel".into(), String::new(), true),
            ],
            Page::ArtAsk { .. } => vec![
                ("Scan the game and local files".into(), "Offline: icons inside the game, its own title art, images next to it".into(), true),
                ("Search the internet".into(), "Checks for a connection first, then asks before downloading".into(), true),
                ("Skip".into(), String::new(), true),
            ],
            Page::OnlineAsk { .. } => vec![
                ("Yes, download images".into(), "Only PNG, APNG and JPEG files are accepted".into(), true),
                ("No".into(), String::new(), true),
            ],
            Page::ArtPick { cands, roles, .. } => {
                let mut v: Vec<(String, String, bool)> = cands
                    .iter()
                    .zip(roles)
                    .map(|(c, r)| {
                        let used: Vec<&str> = ROLE_NAMES.iter().enumerate().filter(|(k, _)| r & (1 << k) != 0).map(|(_, n)| *n).collect();
                        let role = if used.is_empty() { "not used".to_string() } else { format!("used as {}", used.join(" + ")) };
                        (c.label.clone(), format!("{}×{} {} · {role}", c.w, c.h, c.ext.to_uppercase()), true)
                    })
                    .collect();
                v.push(("Choose an image file…".into(), "PNG, APNG or JPEG from this computer".into(), true));
                v.push(("Save artwork".into(), String::new(), roles.iter().any(|r| *r != 0)));
                v.push(("Cancel".into(), String::new(), true));
                v
            }
            Page::Msg { .. } => vec![("OK".into(), String::new(), true)],
        }
    }

    /// Keyboard text entry while renaming. Returns true when the event was used.
    pub fn text_event(&mut self, ev: &Event) -> bool {
        let title = match &mut self.page {
            Page::Confirm { det, .. } => &mut det.title,
            Page::PatchHow { title, .. } | Page::Rename { title, .. } => title,
            _ => {
                self.typing = false;
                return false;
            }
        };
        match ev {
            Event::TextInput { text, .. } => title.push_str(text),
            Event::KeyDown { keycode: Some(Keycode::Backspace), .. } => {
                title.pop();
            }
            Event::KeyDown { keycode: Some(Keycode::Return | Keycode::KpEnter | Keycode::Escape), .. } => {
                if title.trim().is_empty() {
                    *title = "Untitled".into();
                }
                self.typing = false;
            }
            _ => return false,
        }
        true
    }

    /// A Cover / Background / Logo button was clicked on image i.
    pub fn click_role(&mut self, i: usize, r: usize) {
        self.sel = i;
        self.role_sel = r;
        self.accept();
    }

    /// Ticks or unticks the highlighted file in the explorer (Space / X / its box).
    pub fn toggle_mark(&mut self) {
        let Page::Browse { entries, .. } = &self.page else { return };
        if self.want != Want::Games || self.side.is_some() {
            return;
        }
        let base = self.browse_base();
        if let Some(e) = self.sel.checked_sub(base).and_then(|i| entries.get(i)) {
            if e.dir || !addgame::interesting(&e.path) {
                return;
            }
            let p = e.path.clone();
            let was_empty = self.marked.is_empty();
            match self.marked.iter().position(|x| *x == p) {
                Some(k) => {
                    self.marked.remove(k);
                }
                None => self.marked.push(p),
            }
            // The "Add N ticked" line comes and goes at the top: keep the highlight on
            // the same file.
            match (was_empty, self.marked.is_empty()) {
                (true, false) => self.sel += 1,
                (false, true) => self.sel = self.sel.saturating_sub(1),
                _ => {}
            }
        }
    }

    /// Ticks every game file in this folder (Y / P), or unticks them all if they all are.
    pub fn toggle_all(&mut self) {
        let Page::Browse { entries, .. } = &self.page else { return };
        if self.want != Want::Games || self.side.is_some() || self.popup.is_some() {
            return;
        }
        let files: Vec<PathBuf> = entries.iter().filter(|e| !e.dir && addgame::interesting(&e.path)).map(|e| e.path.clone()).collect();
        if files.is_empty() {
            return;
        }
        let was_empty = self.marked.is_empty();
        if files.iter().all(|f| self.marked.contains(f)) {
            self.marked.retain(|m| !files.contains(m));
        } else {
            for f in files {
                if !self.marked.contains(&f) {
                    self.marked.push(f);
                }
            }
        }
        // Keep the highlight on the same row as the "Add N ticked" line comes and goes.
        match (was_empty, self.marked.is_empty()) {
            (true, false) => self.sel += 1,
            (false, true) => self.sel = self.sel.saturating_sub(1),
            _ => {}
        }
    }

    pub fn click_mark(&mut self, i: usize) {
        self.side = None;
        self.sel = i;
        self.toggle_mark();
    }

    /// Index of the first file / folder entry in the explorer list.
    fn browse_base(&self) -> usize {
        let Page::Browse { use_here, .. } = &self.page else { return 0 };
        1 + *use_here as usize + (!self.marked.is_empty() && self.want == Want::Games) as usize
    }

    pub fn click(&mut self, i: usize) -> bool {
        if self.popup.is_some() {
            self.popup = None;
            return false;
        }
        let again = self.sel == i && self.side.is_none();
        self.sel = i;
        self.side = None;
        again || !matches!(self.page, Page::Browse { .. } | Page::Confirm { .. } | Page::PatchHow { .. } | Page::Rename { .. })
    }

    pub fn click_side(&mut self, i: usize) {
        self.popup = None;
        if let Some((_, p)) = places().get(i) {
            self.browse(p.clone());
            self.side = Some(i);
        }
    }

    pub fn click_crumb(&mut self, k: usize) {
        if let Page::Browse { dir, .. } = &self.page {
            if let Some((_, p)) = crumbs(dir).get(k) {
                let p = p.clone();
                self.browse(p);
            }
        }
    }

    /// Show / Sort dropdowns in the explorer toolbar.
    pub fn open_tool(&mut self, k: usize) {
        self.popup = Some(match k {
            0 => Popup::new(OWN_SHOW, vec![self.fitting_label().to_string(), "All files".into()], self.show_all as usize),
            _ => Popup::new(OWN_SORT, vec!["Name".into(), "Date modified (newest first)".into(), "Size (largest first)".into()], self.sort as usize),
        });
    }

    fn fitting_label(&self) -> &'static str {
        match self.want {
            Want::Games => "Games and patches",
            Want::Images => "Images",
            Want::Patch => "Patches",
            Want::PatchBase if self.patch_ctx.as_deref().map(addgame::is_patch_set).unwrap_or(false) => "3DS games",
            Want::PatchBase => "GBA / DS games",
            Want::SystemFiles => "Console files",
            Want::GameFolder => "Games",
        }
    }

    pub fn popup_hover(&mut self, i: usize) {
        if let Some(p) = &mut self.popup {
            p.sel = i.min(p.options.len().saturating_sub(1));
        }
    }

    pub fn popup_click(&mut self, i: usize) {
        self.popup_hover(i);
        self.accept();
    }

    fn choose(&mut self, owner: usize, k: usize) {
        match owner {
            OWN_SHOW => {
                self.show_all = k == 1;
                self.refresh();
            }
            OWN_SORT => {
                self.sort = k.min(2) as u8;
                self.refresh();
            }
            row => {
                let label = self.items_cache_label(row);
                if let Page::Confirm { det, copy } = &mut self.page {
                    if label.starts_with("Shelf") {
                        det.kind = ["official", "hack", "fan"][k.min(2)].into();
                    } else if label.starts_with("The original") {
                        *copy = k == 0;
                    }
                }
                self.sel = row;
            }
        }
    }

    fn items_cache_label(&self, row: usize) -> String {
        self.items().get(row).map(|i| i.0.clone()).unwrap_or_default()
    }

    /// Esc / the menu button: leave the explorer (or this page).
    pub fn escape(&mut self) -> Act {
        if self.popup.take().is_some() {
            return Act::None;
        }
        match self.page {
            Page::Home => Act::Close,
            Page::Browse { .. } => {
                self.leave_browse();
                Act::None
            }
            _ => self.nav(false, false, false, false, true),
        }
    }

    pub fn nav(&mut self, up: bool, down: bool, left: bool, right: bool, back: bool) -> Act {
        if matches!(self.page, Page::Working { .. }) {
            if back {
                self.cancel_work();
            }
            return Act::None;
        }
        if let Some(p) = &mut self.popup {
            if back {
                self.popup = None;
            } else {
                p.nav(up, down);
                if left || right {
                    p.side(right);
                }
            }
            return Act::None;
        }
        if let Page::ArtPick { cands, .. } = &self.page {
            if self.sel < cands.len() && (left || right) {
                self.role_sel = if left { self.role_sel.saturating_sub(1) } else { (self.role_sel + 1).min(2) };
                return Act::None;
            }
        }
        // Explorer: ◀ moves to the places list, ▶ back to the files.
        if let Page::Browse { dir, .. } = &self.page {
            let pl = places();
            if let Some(s) = self.side {
                if up {
                    self.side = Some(s.saturating_sub(1));
                }
                if down {
                    self.side = Some((s + 1).min(pl.len().saturating_sub(1)));
                }
                if right {
                    self.side = None;
                }
                if !back {
                    return Act::None;
                }
            } else if left {
                let here = pl.iter().enumerate().filter(|(_, (_, p))| dir.starts_with(p)).max_by_key(|(_, (_, p))| p.components().count()).map(|(i, _)| i);
                self.side = Some(here.unwrap_or(0));
                return Act::None;
            }
            if back {
                match dir.parent() {
                    Some(p) => {
                        let (from, to) = (dir.clone(), p.to_path_buf());
                        self.browse(to);
                        // Highlight the folder we came out of.
                        if let Page::Browse { entries, .. } = &self.page {
                            if let Some(i) = entries.iter().position(|e| e.path == from) {
                                self.sel = self.browse_base() + i;
                            }
                        }
                    }
                    None => self.leave_browse(),
                }
                return Act::None;
            }
        }
        let n = self.items().len();
        if up && self.sel > 0 {
            self.sel -= 1;
        }
        if down && self.sel + 1 < n {
            self.sel += 1;
        }
        if back {
            if self.from_settings && matches!(self.page, Page::Msg { .. }) {
                return Act::Close;
            }
            match &self.page {
                Page::Home => return Act::Close,
                Page::Confirm { .. } | Page::PatchTarget { .. } => self.go(Page::Home),
                Page::PatchGames { patch, .. } => {
                    let patch = patch.clone();
                    self.go(Page::PatchTarget { patch });
                }
                Page::PatchHow { patch, .. } => {
                    let patch = patch.clone();
                    self.go(Page::PatchTarget { patch });
                }
                Page::ArtPick { title, .. } | Page::OnlineAsk { title } => {
                    let t = title.clone();
                    self.go(Page::ArtAsk { title: t });
                }
                _ => self.go(Page::Home),
            }
        }
        Act::None
    }

    pub fn accept(&mut self) -> Act {
        if let Some(p) = self.popup.take() {
            self.choose(p.owner, p.sel);
            return Act::None;
        }
        if let (Page::Browse { .. }, Some(i)) = (&self.page, self.side) {
            self.click_side(i);
            return Act::None;
        }
        let items = self.items();
        let Some((label, _, enabled)) = items.get(self.sel).cloned() else { return Act::None };
        if !enabled {
            self.toast = Some(match &self.page {
                Page::Confirm { det, .. } if det.duplicate_of.is_some() => {
                    format!("Already in your library as {}", det.duplicate_of.clone().unwrap_or_default())
                }
                Page::Confirm { .. } => "No clean ROM found for this patch: use Add a patch… and pick the game".into(),
                Page::Browse { .. } => format!("Lantern can't use this kind of file here (showing all files: change Show to “{}”)", self.fitting_label()),
                _ => "Not available".into(),
            });
            return Act::None;
        }
        // Dropdown rows open their list.
        if let (Page::Confirm { det, copy }, Some((name, _))) = (&self.page, label.split_once('\t')) {
            let (opts, cur) = if name == "Shelf" {
                (vec!["Official Games".to_string(), "ROM Hacks".into(), "Fan Games".into()], ["official", "hack", "fan"].iter().position(|k| *k == det.kind).unwrap_or(2))
            } else {
                (vec!["Copy it (the original stays where it is)".to_string(), format!("Move it into {}", crate::config::games_dir_label())], (!copy) as usize)
            };
            self.popup = Some(Popup::new(self.sel, opts, cur));
            return Act::None;
        }
        let sel = self.sel;
        match std::mem::replace(&mut self.page, Page::Home) {
            Page::Home => {
                let close = sel == items.len() - 1;
                if close {
                    return Act::Close;
                }
                let dl = home().join("Downloads");
                match sel {
                    0 => self.start_browse(Want::Games, dl),
                    1 => {
                        let p = addgame::games_dir().join("Patches");
                        self.start_browse(Want::Patch, if dl.is_dir() { dl } else { p });
                    }
                    _ => {
                        if let Some(g) = self.current.clone() {
                            self.go(Page::ArtAsk { title: g.title });
                        }
                    }
                }
            }
            Page::Browse { dir, entries, use_here } => {
                let batch = (!self.marked.is_empty() && self.want == Want::Games) as usize;
                if batch == 1 && sel == 0 {
                    let files = std::mem::take(&mut self.marked);
                    self.add_ticked(files, dir, false);
                    return Act::None;
                }
                let base = self.browse_base_for(use_here);
                if use_here && sel == batch {
                    if self.want == Want::GameFolder {
                        crate::gamedirs::add(&dir);
                        let n = crate::gamedirs::count(&dir);
                        self.toast = Some(format!("Added {}: {n} game{}", addgame::tilde(&dir), if n == 1 { "" } else { "s" }));
                        self.reload = Some(String::new());
                        self.close_now = true;
                    } else if self.want == Want::SystemFiles {
                        self.work("Importing your console files…", move || Job::Imported(crate::sysfiles::import(&dir)));
                    } else if self.want == Want::Patch {
                        self.want = Want::Games;
                        self.go(Page::PatchTarget { patch: dir });
                    } else {
                        self.detect(dir);
                    }
                    return Act::None;
                }
                if sel == base - 1 {
                    let p = dir.parent().map(|p| p.to_path_buf()).unwrap_or(dir.clone());
                    self.browse(p);
                    return Act::None;
                }
                let Some(e) = sel.checked_sub(base).and_then(|i| entries.get(i)).cloned() else {
                    self.page = Page::Browse { dir, entries, use_here };
                    return Act::None;
                };
                if e.dir && self.want == Want::Patch && addgame::is_patch_set(&e.path) {
                    self.want = Want::Games;
                    self.go(Page::PatchTarget { patch: e.path });
                    return Act::None;
                }
                if e.dir {
                    self.browse(e.path);
                    return Act::None;
                }
                let p = e.path;
                match self.want {
                    Want::Images => {
                        let picked = std::fs::read(&p).ok().and_then(|b| addgame::art_candidate(p.file_name().unwrap_or_default().to_string_lossy().into_owned(), b));
                        match (picked, self.art_ctx.take()) {
                            (Some(c), Some((title, mut cands, mut roles))) => {
                                // Use it for its natural role if that role is free.
                                let free = ROLES.iter().position(|x| *x == c.role).filter(|r| !roles.iter().any(|m| m & (1 << r) != 0));
                                cands.push(c);
                                roles.push(free.map(|r| 1u8 << r).unwrap_or(0));
                                self.want = Want::Games;
                                self.go(Page::ArtPick { title, cands, roles });
                                self.sel = self.items().len().saturating_sub(4);
                            }
                            (None, ctx) => {
                                self.art_ctx = ctx;
                                self.toast = Some("Only PNG, APNG and JPEG images can be used (checked by the file's contents)".into());
                                self.page = Page::Browse { dir, entries, use_here };
                                self.sel = sel;
                            }
                            (Some(_), None) => self.go(Page::Home),
                        }
                    }
                    // With files ticked, A on any game file adds them all, this one too.
                    Want::Games if batch == 1 && addgame::interesting(&p) => {
                        let mut files = std::mem::take(&mut self.marked);
                        if !files.contains(&p) {
                            files.push(p);
                        }
                        self.add_ticked(files, dir, false);
                    }
                    Want::Games => self.detect(p),
                    Want::Patch if addgame::ARCHIVE_EXTS.contains(&ext_of(&p).as_str()) => {
                        self.want = Want::Games;
                        self.work_stoppable("Unpacking the patch download…", move |pr| Job::PatchArchive(addgame::unpack_patches(&p, pr)));
                    }
                    Want::Patch => {
                        self.want = Want::Games;
                        self.go(Page::PatchTarget { patch: p });
                    }
                    Want::SystemFiles => self.work("Importing your console files…", move || Job::Imported(crate::sysfiles::import(&p))),
                    // Picking a folder: a file is only shown for context.
                    Want::GameFolder => {}
                    Want::PatchBase => {
                        let patch = self.patch_ctx.take().unwrap_or_default();
                        self.want = Want::Games;
                        self.work("Checking the patch against this game…", move || {
                            let fits = addgame::patch_fits(&patch, &p);
                            Job::PatchFits(patch, p, fits)
                        });
                    }
                }
            }
            Page::Confirm { mut det, copy } => {
                if sel == 0 {
                    if det.what == What::Archive {
                        self.work_stoppable("Unpacking…", move |p| Job::Unpacked(addgame::unpack(&det, p)));
                    } else if det.what == What::PcGame {
                        self.work("Looking over the folder…", move || {
                            let w = addgame::folder_warning(&det, copy);
                            Job::FolderCheck(det, copy, w)
                        });
                    } else {
                        self.install(det, copy);
                    }
                    return Act::None;
                } else if label.starts_with("Title:") {
                    self.typing = true;
                    det.title.clear();
                } else {
                    self.go(Page::Home);
                    return Act::None;
                }
                self.page = Page::Confirm { det, copy };
                self.sel = sel;
            }
            Page::PatchPick { patches } => match patches.get(sel).cloned() {
                Some(patch) => self.go(Page::PatchTarget { patch }),
                None => self.go(Page::Home),
            },
            Page::PatchTarget { patch } => match sel {
                0 => {
                    let lib = self.lib.clone();
                    self.work("Checking which of your games this patch was made for…", move || {
                        let g = addgame::patch_candidates(&patch, &lib);
                        Job::PatchGames(patch, g)
                    });
                }
                1 => {
                    let set = addgame::is_patch_set(&patch);
                    self.patch_ctx = Some(patch);
                    let roms = addgame::games_dir().join(if set { "ROMs/3DS" } else { "ROMs" });
                    self.start_browse(Want::PatchBase, if roms.is_dir() { roms } else { home().join("Downloads") });
                }
                _ => self.go(Page::Home),
            },
            Page::PatchGames { patch, games } => match games.get(sel).cloned() {
                Some((title, base, fits)) => {
                    let t = new_title(&patch, Some(&title));
                    self.go(Page::PatchHow { patch, base, game: Some(title), fits, title: t });
                }
                None => self.go(Page::PatchTarget { patch }),
            },
            Page::PatchHow { patch, base, game, fits, mut title } => match sel {
                0 => {
                    let lib = self.lib.clone();
                    let label = if addgame::is_patch_set(&patch) { "Checking every file of the game, patching and building it (about a minute)…" } else { "Building the patched game…" };
                    self.work(label, move || {
                        Job::Patched(addgame::patch_as_new(&patch, &base, &title, &lib).map(|t| {
                            let s = crate::auto::after_add(&t);
                            (t, s, true)
                        }))
                    });
                }
                1 => {
                    self.typing = true;
                    title.clear();
                    self.page = Page::PatchHow { patch, base, game, fits, title };
                    self.sel = sel;
                }
                2 => {
                    let lib = self.lib.clone();
                    self.work("Patching…", move || {
                        Job::Patched(match game {
                            Some(g) => addgame::patch_replace_game(&patch, &g, &lib).map(|m| (g, m, false)),
                            None => addgame::patch_replace_file(&patch, &base, &title, &lib).map(|t| {
                                let s = crate::auto::after_add(&t);
                                (t, s, true)
                            }),
                        })
                    });
                }
                _ => self.go(Page::Home),
            },
            Page::Rename { old, mut title } => match sel {
                0 => {
                    self.typing = true;
                    self.page = Page::Rename { old, title };
                    self.sel = sel;
                }
                1 => match crate::config::rename_game(&old, &title, &self.lib) {
                    Ok(()) => {
                        title = title.trim().to_string();
                        self.toast = Some(format!("Renamed {old} to {title}"));
                        self.reload = Some(title);
                        self.go(Page::Home);
                    }
                    Err(e) => {
                        self.toast = Some(format!("Not renamed: {e}"));
                        self.page = Page::Rename { old, title };
                        self.sel = sel;
                    }
                },
                _ => self.go(Page::Home),
            },
            Page::ArtAsk { title } => match sel {
                0 => {
                    let Some(g) = self.game_by_title(&title) else { return Act::None };
                    let t = title.clone();
                    self.work("Looking for artwork in the game and nearby files…", move || Job::Cands(addgame::scan_local_art(&expand(&g.path), &g.title, &g.system), t));
                }
                1 => {
                    let t = title.clone();
                    self.work("Checking for an internet connection…", move || Job::Online(addgame::online(), t));
                }
                _ => return Act::Close,
            },
            Page::OnlineAsk { title } => {
                if sel == 0 {
                    let Some(g) = self.game_by_title(&title) else { return Act::None };
                    let t = title.clone();
                    self.work("Downloading artwork…", move || Job::Cands(crate::art::online_candidates(&g), t));
                } else {
                    self.go(Page::ArtAsk { title });
                }
            }
            Page::ArtPick { title, cands, mut roles } => {
                let n = cands.len();
                if sel < n {
                    // Toggle the highlighted role (Cover / Background / Logo) on this image.
                    // Each role uses one image, so taking it moves it from any other.
                    let b = 1u8 << self.role_sel.min(2);
                    if roles[sel] & b != 0 {
                        roles[sel] &= !b;
                    } else {
                        for x in roles.iter_mut() {
                            *x &= !b;
                        }
                        roles[sel] |= b;
                    }
                    let thumbs = std::mem::take(&mut self.thumbs);
                    self.page = Page::ArtPick { title, cands, roles };
                    self.thumbs = thumbs;
                    self.sel = sel;
                } else if sel == n {
                    self.art_ctx = Some((title, cands, roles));
                    let pics = home().join("Pictures");
                    self.start_browse(Want::Images, if pics.exists() { pics } else { home().join("Downloads") });
                } else if sel == n + 1 {
                    let t = title.clone();
                    self.work("Saving artwork…", move || {
                        let picks: Vec<(&str, &ArtCand)> = (0..3).filter_map(|r| roles.iter().position(|m| m & (1 << r) != 0).map(|i| (ROLES[r], &cands[i]))).collect();
                        Job::Saved(addgame::apply_art(&t, &picks), t.clone())
                    });
                } else {
                    return Act::Close;
                }
            }
            Page::Msg { .. } if self.from_settings => return Act::Close,
            Page::Msg { then_art, .. } => match then_art {
                Some(t) => self.go(Page::ArtAsk { title: t }),
                None => self.go(Page::Home),
            },
            p @ Page::Working { .. } => self.page = p,
            Page::FolderAsk { det, copy, .. } => {
                if sel == 1 {
                    self.install(det, copy);
                } else {
                    self.go(Page::Confirm { det, copy });
                }
            }
            Page::BatchAsk { files, dir, .. } => {
                if sel == 0 {
                    self.add_ticked(files, dir, true);
                } else {
                    self.start_browse(Want::Games, dir);
                    self.marked = files;
                    self.sel = 1;
                }
            }
        }
        Act::None
    }

    /// Rename screen backdrop: the game's art, heavily blurred under a frosted tint (fogged
    /// glass), with its cover card on the right.
    fn draw_glass(&mut self, gfx: &mut Gfx) {
        let Some(g) = &self.current else { return };
        if self.glass.is_none() {
            let open = |p: &Option<String>| p.as_ref().and_then(|p| crate::gfx::open_image(&expand(p)));
            let (cover, hero) = (open(&g.cover), open(&g.hero));
            let bg = hero.as_ref().or(cover.as_ref()).map(|i| {
                let small = crate::gfx::crop_to(i, 320, 180);
                image::imageops::blur(&small, 9.0)
            });
            let card = cover.map(|c| {
                let mut c = crate::gfx::crop_to(&c, 480, 720);
                crate::gfx::round_corners(&mut c, 26.0);
                c
            });
            self.glass = Some((bg.and_then(|i| crate::gfx::texture_from_rgba(&gfx.tc, &i)), card.and_then(|i| crate::gfx::texture_from_rgba(&gfx.tc, &i))));
        }
        let lw = gfx.lw();
        let th = crate::settings::theme();
        let Some((bg, card)) = &mut self.glass else { return };
        if let Some(t) = bg {
            { let (sx, sy, sw, sh) = gfx.screen(); gfx.image_cover(t, sx, sy, sw, sh, 255); }
            // Fog: a milky tint, then the theme's shade so text stays readable.
            gfx.fill_screen(rgba(255, 255, 255, 34));
            gfx.fill_screen(with_alpha(th.shade, 150));
        }
        if let Some(t) = card {
            let (w, h) = (300.0, 450.0);
            let x = lw - 100.0 - w;
            crate::rounded_rect(gfx, x + 8.0, 150.0 + 10.0, w, h, 18.0, rgba(0, 0, 0, 140));
            gfx.image_cover(t, x, 150.0, w, h, 255);
        }
    }

    fn browse_base_for(&self, use_here: bool) -> usize {
        1 + use_here as usize + (!self.marked.is_empty() && self.want == Want::Games) as usize
    }

    pub fn test_detect(&mut self, p: PathBuf) {
        self.detect(p);
    }

    /// Test hook: open the explorer in a folder.
    pub fn test_browse(&mut self, p: PathBuf, patch: bool) {
        self.start_browse(if patch { Want::Patch } else { Want::Games }, p);
    }

    fn detect(&mut self, p: PathBuf) {
        let lib = self.lib.clone();
        self.work("Working out what this is…", move || Job::Detected(addgame::detect(&p, &lib)));
    }

    /// Picks up finished background work.
    pub fn poll(&mut self) {
        let Page::Working { rx, .. } = &self.page else { return };
        let job = match rx.try_recv() {
            Ok(j) => j,
            Err(e) => {
                if std::env::var_os("LANTERN_DEBUG").is_some() && e == std::sync::mpsc::TryRecvError::Disconnected {
                    eprintln!("lantern: add-game job ended without a result");
                }
                return;
            }
        };
        match job {
            Job::Detected(Ok(det)) => {
                if det.what == What::Patch {
                    // A patch picked through Add games: same choice as Add a patch (an
                    // existing title → new title or override).
                    if det.base.is_none() {
                        self.toast = Some("Pick the game this patch is for".into());
                    }
                    self.go(Page::PatchTarget { patch: det.src });
                    return;
                }
                let copy = !det.src.starts_with(home().join("Downloads")) && det.src != det.dest;
                self.go(Page::Confirm { det, copy });
            }
            Job::Detected(Err(e)) => self.go(Page::Msg { text: e, then_art: None }),
            Job::Unpacked(Ok(p)) => self.detect(p),
            Job::Unpacked(Err(e)) | Job::PatchArchive(Err(e)) if e == unpack::CANCELLED => {
                self.go(Page::Msg { text: "Cancelled: nothing was added, and the unpacked files were removed.".into(), then_art: None })
            }
            Job::Unpacked(Err(e)) => self.go(Page::Msg { text: e, then_art: None }),
            Job::Installed(Ok((title, setup)), _) => {
                self.reload = Some(title.clone());
                self.toast = Some(format!("Added {title}"));
                if setup.is_empty() {
                    self.go(Page::ArtAsk { title });
                } else {
                    self.go(Page::Msg { text: setup, then_art: Some(title) });
                }
            }
            Job::Installed(Err(e), _) => self.go(Page::Msg { text: e, then_art: None }),
            Job::PatchArchive(Ok(mut patches)) => {
                if patches.len() == 1 {
                    let patch = patches.remove(0);
                    self.go(Page::PatchTarget { patch });
                } else {
                    self.go(Page::PatchPick { patches });
                }
            }
            Job::PatchArchive(Err(e)) => self.go(Page::Msg { text: e, then_art: None }),
            Job::PatchGames(patch, games) if games.is_empty() => {
                self.toast = Some("No GBA / DS games in your library yet: pick the game file instead".into());
                self.go(Page::PatchTarget { patch });
                self.sel = 1;
            }
            Job::PatchGames(patch, games) => self.go(Page::PatchGames { patch, games }),
            Job::PatchFits(patch, base, fits) => {
                let t = new_title(&patch, None);
                self.go(Page::PatchHow { patch, base, game: None, fits, title: t });
            }
            Job::Patched(Ok((title, msg, ask_art))) => {
                self.reload = Some(title.clone());
                self.toast = Some(format!("Patched {title}"));
                self.go(Page::Msg { text: msg, then_art: ask_art.then_some(title) });
            }
            Job::Imported(r) => self.go(Page::Msg { text: r.unwrap_or_else(|e| format!("✗ {e}")), then_art: None }),
            Job::Patched(Err(e)) => self.go(Page::Msg { text: format!("The patch couldn't be applied: {e}"), then_art: None }),
            Job::Online(true, title) => self.go(Page::OnlineAsk { title }),
            Job::Online(false, title) => self.go(Page::Msg {
                text: "No internet connection. Lantern works fully offline: scan the game for artwork instead, or use “Set as artwork” from the pause menu while playing.".into(),
                then_art: Some(title),
            }),
            Job::Cands(c, title) if c.is_empty() => self.go(Page::Msg {
                text: "No usable PNG, APNG or JPEG artwork found. While playing, the pause menu's “Set as artwork” saves the current screen.".into(),
                then_art: Some(title),
            }),
            Job::Cands(cands, title) => {
                // Suggest one image per role.
                let mut roles = vec![0u8; cands.len()];
                for (ri, role) in ROLES.iter().enumerate() {
                    if let Some(i) = cands.iter().enumerate().position(|(i, c)| c.role == *role && roles[i] == 0) {
                        roles[i] |= 1 << ri;
                    }
                }
                if roles.iter().all(|r| *r == 0) {
                    roles[0] = 1;
                }
                self.role_sel = 0;
                self.go(Page::ArtPick { title, cands, roles });
            }
            Job::Saved(Ok(()), title) => {
                self.reload = Some(title.clone());
                self.toast = Some(format!("Artwork saved for {title}"));
                self.go(Page::Home);
            }
            Job::Saved(Err(e), _) => self.go(Page::Msg { text: e, then_art: None }),
            Job::BatchCheck(files, dir, Some(text)) => self.go(Page::BatchAsk { files, dir, text }),
            Job::BatchCheck(files, dir, None) => self.add_ticked(files, dir, true),
            Job::FolderCheck(det, copy, Some(text)) => self.go(Page::FolderAsk { det, copy, text }),
            Job::FolderCheck(det, copy, None) => self.install(det, copy),
            Job::Batch((text, last)) => {
                if let Some(t) = &last {
                    self.reload = Some(t.clone());
                }
                self.go(Page::Msg { text, then_art: None });
            }
        }
    }

    // ---- drawing -----------------------------------------------------------------

    pub fn draw(&mut self, gfx: &mut Gfx, dt: f32, xbox: bool) {
        self.poll();
        let lw = gfx.lw();
        let th = crate::settings::theme();
        gfx.canvas.set_draw_color(th.bg);
        gfx.canvas.clear();
        if matches!(self.page, Page::Rename { .. }) {
            self.draw_glass(gfx);
        }
        gfx.grad_v(0.0, 0.0, lw, 420.0, th.accent, 70, 0);
        crate::deco::ambient(gfx);
        if matches!(self.page, Page::Browse { .. }) {
            self.draw_explorer(gfx, dt, xbox);
            return;
        }
        let m = 100.0;
        gfx.text(if self.from_settings { "SETTINGS" } else if matches!(self.page, Page::Rename { .. }) { "LIBRARY" } else { "ADD GAME" }, 20.0, true, m, 50.0, rgba(255, 255, 255, 170), Align::Left);
        let (heading, desc): (String, String) = match &self.page {
            Page::Home => ("What Would You Like to Do?".into(), "Everything here works offline.".into()),
            Page::Browse { .. } => (String::new(), String::new()),
            Page::Working { progress: Some(p), .. } if p.cancelled() => ("Stopping…".into(), String::new()),
            Page::Working { label, .. } => (label.clone(), String::new()),
            Page::BatchAsk { text, .. } => ("This Will Take a While".into(), text.clone()),
            Page::FolderAsk { text, .. } => ("Add This Whole Folder?".into(), text.clone()),
            Page::Confirm { det, .. } => (det.title.clone(), det.summary.clone()),
            Page::PatchPick { patches } => (
                "Which Patch?".into(),
                format!("The download has {} patches (kept in {}/Patches). Pick the one to use; hacks often come as a full and a clean version, or one per game.", patches.len(), crate::config::games_dir_label()),
            ),
            Page::PatchTarget { patch } => (
                "Where Should This Patch Go?".into(),
                format!("Patch: {}", patch.file_name().unwrap_or_default().to_string_lossy()),
            ),
            Page::PatchGames { patch, .. } => (
                "Which Game Is It For?".into(),
                format!("Games checked against {} — the ones it was made for are listed first.", patch.file_name().unwrap_or_default().to_string_lossy()),
            ),
            Page::PatchHow { patch, base, fits, .. } => (
                "New Title or Override?".into(),
                format!(
                    "{} onto {}.{}",
                    patch.file_name().unwrap_or_default().to_string_lossy(),
                    base.file_name().unwrap_or_default().to_string_lossy(),
                    match fits {
                        Some(true) => " ✓ The patch was made for exactly this file.",
                        Some(false) => " This isn't the exact dump the patch names. That often still works (e.g. NDSi-enhanced DS dumps); if the build fails, use the other version of the game.",
                        None => " The patch format can't confirm it's the right game (IPS has no checksum).",
                    }
                ),
            ),
            Page::Rename { old, .. } => (format!("Rename {old}"), "Saves, save profiles, play time, controls and artwork stay with it.".into()),
            Page::ArtAsk { title } => (format!("Artwork for {title}"), "Where should Lantern look for pictures?".into()),
            Page::OnlineAsk { title } => (
                "Download Artwork?".into(),
                format!("Lantern will download images for {title} from libretro-thumbnails (box art), and from SteamGridDB and TheGamesDB if you added their keys in Settings."),
            ),
            Page::ArtPick { title, .. } => (format!("Artwork for {title}"), "Pick where each image goes with its Cover / Background / Logo buttons (click them, or ◀ ▶ and A). The previews update as you choose.".into()),
            Page::Msg { text, then_art } => (
                if then_art.is_some() && text.contains(" is ready.") {
                    "All Set".into()
                } else if text.starts_with('✓') || text.starts_with('✗') {
                    "Results".into()
                } else {
                    "Heads Up".into()
                },
                text.clone(),
            ),
        };
        gfx.text(&heading, 40.0, true, m, 84.0, WHITE, Align::Left);
        let mut dy = 140.0;
        for para in desc.split('\n') {
            for l in crate::wrap(gfx, para, 20.0, lw - 2.0 * m) {
                gfx.text(&l, 20.0, false, m, dy, rgba(255, 255, 255, 160), Align::Left);
                dy += 28.0;
            }
        }
        if let Page::Confirm { det, copy } = &self.page {
            let line = if det.src == det.dest { format!("Stays where it is: {}", det.dest.display()) } else { format!("{} to: {}", if *copy { "Copies" } else { "Moves" }, det.dest.display()) };
            let line = fit_left(gfx, &line, 19.0, lw - 2.0 * m);
            gfx.text(&line, 19.0, false, m, dy + 4.0, rgba(140, 200, 255, 230), Align::Left);
            if let Some(t) = &det.duplicate_of {
                gfx.text(&format!("Already in your library as “{t}”"), 19.0, true, m + 520.0, dy + 34.0, rgba(255, 170, 120, 255), Align::Left);
            }
            gfx.text(&format!("{} · {}", system_label(&det.system), shelf_name(&det.kind)), 17.0, true, m, dy + 34.0, rgba(255, 255, 255, 120), Align::Left);
            dy += 70.0;
        }
        if self.typing {
            let tw = gfx.text("Type a new title", 17.0, true, m, dy + 4.0, rgba(255, 210, 120, 255), Align::Left);
            crate::button_chip(gfx, "Start", "Done", m + tw + 16.0, dy, 16.0, xbox, Some(Hit::Key(Keycode::Return)));
            dy += 30.0;
        }
        if let Page::Working { since, progress, .. } = &self.page {
            let dots = ".".repeat(1 + (since.elapsed().as_millis() / 400 % 3) as usize);
            gfx.text(&format!("Please wait{dots}"), 26.0, false, m, 240.0, rgba(255, 255, 255, 180), Align::Left);
            if let Some(p) = progress.clone() {
                self.draw_progress(gfx, &p, m, 300.0, xbox);
            }
            return;
        }

        // List.
        let items = self.items();
        let thumbs = matches!(self.page, Page::ArtPick { .. });
        let row_h = if thumbs { 110.0 } else { 58.0 };
        let mut top = dy + 40.0;
        if let Page::ArtPick { cands, roles, .. } = &self.page {
            // Rebuild the three previews when the choice changes.
            let key = (cands.len(), roles.clone());
            if key != self.preview_key {
                for t in self.previews.drain(..).flatten() {
                    drop(t);
                }
                let pick = |r: usize| roles.iter().position(|x| x & (1 << r) != 0).and_then(|i| image::load_from_memory(&cands[i].bytes).ok());
                let cover = pick(0).map(|i| {
                    let mut c = crate::gfx::crop_to(&i.to_rgba8(), 240, 360);
                    crate::gfx::round_corners(&mut c, 14.0);
                    c
                });
                let hero = pick(1).map(|i| crate::gfx::crop_to(&i.to_rgba8(), 640, 360));
                let logo = pick(2).map(|i| i.thumbnail(480, 240).to_rgba8());
                self.previews = [cover, hero, logo].into_iter().map(|o| o.and_then(|i| crate::gfx::texture_from_rgba(&gfx.tc, &i))).collect();
                self.preview_key = key;
            }
            let ph = 220.0;
            let labels = ["Library card", "Background (with logo)", "Logo"];
            let widths = [ph * 2.0 / 3.0, ph * 16.0 / 9.0, ph * 1.6];
            let mut x = m;
            for k in 0..3 {
                let w = widths[k];
                gfx.text(labels[k], 16.0, true, x, top - 6.0, with_alpha(WHITE, 150), Align::Left);
                let y = top + 18.0;
                crate::rounded_rect(gfx, x, y, w, ph, 12.0, crate::settings::theme().panel);
                match self.previews.get_mut(k).and_then(|t| t.as_mut()) {
                    Some(t) => {
                        if k == 1 {
                            gfx.image_cover(t, x, y, w, ph, 255);
                        } else {
                            let q = t.query();
                            let sc = (w / q.width as f32).min(ph / q.height as f32);
                            let (dw, dh) = (q.width as f32 * sc, q.height as f32 * sc);
                            t.set_alpha_mod(255);
                            let _ = gfx.canvas.copy(t, None, gfx.r(x + (w - dw) / 2.0, y + (ph - dh) / 2.0, dw, dh));
                        }
                    }
                    None => {
                        gfx.text("not set", 17.0, false, x + w / 2.0, y + ph / 2.0 - 12.0, with_alpha(WHITE, 110), Align::Center);
                    }
                }
                // The logo sits on the background the way the library shows it.
                if k == 1 {
                    gfx.grad_h(x, y, w * 0.7, ph, crate::settings::theme().shade, 200, 0);
                    if let Some(Some(l)) = self.previews.get_mut(2) {
                        gfx.image_fit(l, x + 14.0, y + 14.0, w * 0.45, ph * 0.45, 255);
                    }
                }
                x += w + 28.0;
            }
            top += ph + 70.0;
        }
        let visible = ((1080.0 - top - 110.0) / row_h).floor().max(1.0) as usize;
        let target = (self.sel as f32 - visible as f32 / 2.0 + 1.0).clamp(0.0, items.len().saturating_sub(visible) as f32);
        self.scroll += (target - self.scroll) * (1.0 - (-dt * 14.0).exp());
        if let Page::ArtPick { cands, .. } = &self.page {
            if self.thumbs.len() != cands.len() {
                self.thumbs = cands
                    .iter()
                    .map(|c| {
                        image::load_from_memory(&c.bytes).ok().and_then(|i| {
                            let t = i.thumbnail(220, 200).to_rgba8();
                            crate::gfx::texture_from_rgba(&gfx.tc, &t)
                        })
                    })
                    .collect();
            }
        }
        let w = (lw - 2.0 * m).min(1300.0);
        let mut popup_at = None;
        gfx.canvas.set_clip_rect(Some(gfx.r(m - 30.0, top - 10.0, w + 60.0, visible as f32 * row_h + 10.0)));
        for (i, (label, detail, enabled)) in items.iter().enumerate() {
            let y = top + (i as f32 - self.scroll) * row_h;
            if y < top - row_h || y > top + visible as f32 * row_h {
                continue;
            }
            let on = match &self.popup {
                Some(p) => p.owner == i,
                None => i == self.sel,
            };
            gfx.hit(m - 18.0, y - 6.0, w, row_h - 8.0, Hit::Item(3, i));
            if self.typing && label.starts_with("Title: ") {
                gfx.field = Some((m - 18.0, y - 6.0, w, row_h - 8.0));
            }
            if on {
                crate::rounded_rect(gfx, m - 18.0, y - 6.0, w, row_h - 8.0, 16.0, if *enabled { WHITE } else { rgba(70, 72, 82, 255) });
            }
            if let Some((name, value)) = label.split_once('\t') {
                let bx = ui::dropdown_row(gfx, name, value, m, y + 2.0, w, on, *enabled);
                if self.popup.as_ref().map(|p| p.owner == i).unwrap_or(false) {
                    popup_at = Some((bx, y + 44.0));
                }
                continue;
            }
            let c = match (on, *enabled) {
                (true, true) => INK,
                (_, false) => rgba(255, 255, 255, 95),
                _ => WHITE,
            };
            let mut x = m;
            if thumbs {
                if let Some(Some(t)) = self.thumbs.get_mut(i) {
                    let (tw, _) = gfx.image_fit(t, x, y, 140.0, row_h - 20.0, 255);
                    x += tw.max(140.0) + 24.0;
                } else if i < self.thumbs.len() {
                    x += 164.0;
                }
            }
            // Art picker: Cover / Background / Logo buttons on each image.
            let n_cands = if let Page::ArtPick { cands, .. } = &self.page { cands.len() } else { 0 };
            if thumbs && i < n_cands {
                let mask = if let Page::ArtPick { roles, .. } = &self.page { roles[i] } else { 0 };
                let mut bx = m + w - 40.0;
                for r in (0..3).rev() {
                    let name = ROLE_NAMES[r];
                    let bw = gfx.measure(name, 18.0, true).0 + 34.0;
                    bx -= bw + 10.0;
                    let by = y + (row_h - 8.0) / 2.0 - 22.0;
                    let set = mask & (1 << r) != 0;
                    let focus = on && self.role_sel == r;
                    let (fill, text_c) = match (set, on) {
                        (true, true) => (rgba(30, 120, 70, 255), WHITE),
                        (true, false) => (rgba(60, 170, 100, 255), WHITE),
                        (false, true) => (rgba(225, 228, 235, 255), rgba(12, 14, 20, 220)),
                        (false, false) => (rgba(58, 62, 74, 255), rgba(255, 255, 255, 210)),
                    };
                    if focus {
                        crate::rounded_rect(gfx, bx - 4.0, by - 4.0, bw + 8.0, 52.0, 26.0, rgba(250, 190, 40, 255));
                    }
                    crate::rounded_rect(gfx, bx, by, bw, 44.0, 22.0, fill);
                    gfx.text(&format!("{}{name}", if set { "✓ " } else { "" }), 18.0, true, bx + bw / 2.0, by + 10.0, text_c, Align::Center);
                    gfx.hit(bx, by, bw, 44.0, Hit::Item(6, i * 3 + r));
                }
            }
            let ty = if thumbs { y + 18.0 } else { y };
            // Leave room for the role buttons on art-picker rows.
            let buttons = if thumbs && i < n_cands { 480.0 } else { 0.0 };
            let label = &if buttons > 0.0 { fit_left(gfx, label, 22.0, w - (x - m) - 40.0 - buttons) } else { label.clone() };
            let label_w = gfx.measure(label, 22.0, on).0;
            gfx.text(label, 22.0, on, x, ty, c, Align::Left);
            if !detail.is_empty() {
                let room = if thumbs { w - (x - m) - 40.0 - buttons } else { (w - 40.0) - (x - m) - label_w - 40.0 };
                let detail = &fit_left(gfx, detail, if thumbs { 18.0 } else { 17.0 }, room.max(80.0));
                let dc = if on { rgba(12, 14, 20, 160) } else { rgba(255, 255, 255, 120) };
                if thumbs {
                    gfx.text(detail, 18.0, false, x, ty + 34.0, dc, Align::Left);
                } else {
                    gfx.text(detail, 17.0, false, m + w - 40.0, y + 5.0, dc, Align::Right);
                }
            }
        }
        gfx.canvas.set_clip_rect(None);
        if let (Some(p), Some((x, y))) = (&mut self.popup, popup_at) {
            p.x = x;
            p.y = y;
            p.w = 420.0;
        }
        if let Some(p) = &self.popup {
            p.draw(gfx);
        }
        let back = if matches!(self.page, Page::Home) { "Close" } else { "Back" };
        match &self.page {
            _ if self.typing => crate::hints(gfx, &[("A", "Type"), ("B", "Delete")], xbox),
            _ if self.popup.is_some() => crate::hints(gfx, &[("A", "Choose"), ("B", "Close")], xbox),
            Page::ArtPick { cands, .. } if self.sel < cands.len() => crate::hints(gfx, &[("A", "Use here"), ("B", back)], xbox),
            _ => crate::hints(gfx, &[("A", "Choose"), ("B", back)], xbox),
        }
    }

    /// The file explorer: places on the left, the path and Show / Sort on top, then the
    /// folder's contents in columns.
    fn draw_explorer(&mut self, gfx: &mut Gfx, dt: f32, xbox: bool) {
        let Page::Browse { dir, entries, .. } = &self.page else { return };
        let (dir, entries) = (dir.clone(), entries.clone());
        let th = crate::settings::theme();
        let lw = gfx.lw();
        let heading = match self.want {
            Want::Games => "Choose games to add",
            Want::Images => "Choose an image",
            Want::Patch => "Choose the patch file",
            Want::PatchBase => "Choose the game to patch",
            Want::SystemFiles => "Import console files",
            Want::GameFolder => "Add a game folder",
        };
        let sub = match self.want {
            Want::Games => "Open a file to add it, or tick several (Space / X / the box, Y for the whole folder) and add them together.",
            Want::Images => "PNG, APNG or JPEG.",
            Want::Patch => "IPS, BPS or xdelta, a 3DS patch-set folder, or the whole zip / 7z / rar download. Next you pick the game it goes onto.",
            Want::PatchBase if self.patch_ctx.as_deref().map(addgame::is_patch_set).unwrap_or(false) => "An unencrypted .3ds / .cci / .cxi of the game. Every file is checked against the patch set.",
            Want::PatchBase => "The clean, unpatched ROM the patch was made for.",
            Want::SystemFiles => "A zip / 7z / rar, a folder or one file: boot9 / boot11 (3DS), bios7, bios9, firmware (DS), gba_bios. Each is checked before it's copied.",
            Want::GameFolder => "Open the folder your games are in, then “Use this folder for games”. They stay where they are.",
        };
        gfx.text(if self.from_settings { "SETTINGS" } else { "ADD GAME" }, 20.0, true, 60.0, 40.0, rgba(255, 255, 255, 170), Align::Left);
        gfx.text(heading, 36.0, true, 60.0, 70.0, WHITE, Align::Left);
        gfx.text(sub, 19.0, false, 60.0, 122.0, rgba(255, 255, 255, 160), Align::Left);
        crate::button_row_right(gfx, &[("Esc", "Leave", None)], lw - 60.0, 40.0, 20.0, xbox);

        // Sidebar.
        let (sx, sw, top) = (40.0, 280.0, 180.0);
        crate::rounded_rect(gfx, sx, top - 10.0, sw, 1080.0 - top - 130.0, 18.0, th.panel);
        gfx.text("PLACES", 15.0, true, sx + 22.0, top + 6.0, with_alpha(th.accent, 255), Align::Left);
        if self.popup.is_none() {
            // Hop between the places and the files.
            let (b, l, k) = if self.side.is_some() { ("▶", "Files", Keycode::Right) } else { ("◀", "Places", Keycode::Left) };
            let bw = crate::button_chip_width(gfx, b, l, 14.0, xbox);
            crate::button_chip(gfx, b, l, sx + sw - 18.0 - bw, top + 2.0, 14.0, xbox, Some(Hit::Key(k)));
        }
        let pl = places();
        let here = pl.iter().enumerate().filter(|(_, (_, p))| dir.starts_with(p)).max_by_key(|(_, (_, p))| p.components().count()).map(|(i, _)| i);
        for (i, (name, _)) in pl.iter().enumerate() {
            let y = top + 40.0 + i as f32 * 46.0;
            if y > 1080.0 - 170.0 {
                break;
            }
            let focus = self.side == Some(i);
            let cur = here == Some(i);
            gfx.hit(sx + 8.0, y - 6.0, sw - 16.0, 42.0, Hit::Item(SIDEBAR, i));
            if focus {
                crate::rounded_rect(gfx, sx + 8.0, y - 6.0, sw - 16.0, 42.0, 12.0, WHITE);
            } else if cur {
                crate::rounded_rect(gfx, sx + 8.0, y - 6.0, sw - 16.0, 42.0, 12.0, mix(th.panel, th.accent, 0.45));
            }
            let name = fit_right(gfx, name, 20.0, cur || focus, sw - 50.0);
            gfx.text(&name, 20.0, cur || focus, sx + 24.0, y + 1.0, if focus { INK } else { WHITE }, Align::Left);
        }

        // Path bar (each part clickable) and Show / Sort.
        let x0 = sx + sw + 30.0;
        let w = lw - x0 - 50.0;
        let ty = top - 6.0;
        let tool_w = 300.0;
        let tools = [
            ("Show", if self.show_all { "All files" } else { self.fitting_label() }),
            ("Sort", ["Name", "Newest first", "Largest first"][self.sort as usize % 3]),
        ];
        let mut tx = x0 + w;
        let mut popup_at = None;
        for (k, (lab, val)) in tools.iter().enumerate().rev() {
            let t = fit_right(gfx, &format!("{lab}: {val}"), 18.0, true, tool_w - 56.0);
            let bw = gfx.measure(&t, 18.0, true).0 + 56.0;
            tx -= bw;
            let open = self.popup.as_ref().map(|p| p.owner == OWN_SHOW + k).unwrap_or(false);
            crate::rounded_rect(gfx, tx, ty, bw, 40.0, 12.0, if open { WHITE } else { with_alpha(th.panel, 255) });
            gfx.text(&t, 18.0, true, tx + 16.0, ty + 9.0, if open { INK } else { WHITE }, Align::Left);
            gfx.text("▾", 18.0, true, tx + bw - 14.0, ty + 9.0, if open { INK } else { with_alpha(WHITE, 180) }, Align::Right);
            gfx.hit(tx, ty, bw, 40.0, Hit::Item(TOOLS, k));
            if open {
                popup_at = Some((tx, ty + 48.0));
            }
            tx -= 12.0;
        }
        let cr = crumbs(&dir);
        let room = tx - x0 - 20.0;
        // Drop leading parts until the path fits.
        let widths: Vec<f32> = cr.iter().map(|(n, _)| gfx.measure(n, 20.0, true).0 + 34.0).collect();
        let mut first = 0;
        while first + 1 < cr.len() && widths[first..].iter().sum::<f32>() + 40.0 > room {
            first += 1;
        }
        let mut cx = x0;
        if first > 0 {
            gfx.text("…  ›", 20.0, true, cx, ty + 8.0, with_alpha(WHITE, 140), Align::Left);
            cx += 50.0;
        }
        for (k, (name, _)) in cr.iter().enumerate().skip(first) {
            let last = k + 1 == cr.len();
            let nw = gfx.measure(name, 20.0, true).0;
            gfx.hit(cx - 6.0, ty, nw + 12.0, 40.0, Hit::Item(CRUMBS, k));
            gfx.text(name, 20.0, true, cx, ty + 8.0, if last { WHITE } else { with_alpha(WHITE, 170) }, Align::Left);
            cx += nw;
            if !last {
                gfx.text("›", 20.0, true, cx + 10.0, ty + 8.0, with_alpha(WHITE, 120), Align::Left);
                cx += 34.0;
            }
        }

        // Column headings.
        let hy = top + 52.0;
        let (kind_x, size_x, date_x) = (x0 + w - 640.0, x0 + w - 300.0, x0 + w - 16.0);
        let hc = with_alpha(WHITE, 130);
        gfx.text("Name", 16.0, true, x0 + 56.0, hy, hc, Align::Left);
        if self.want == Want::Games && self.side.is_none() && self.popup.is_none() {
            // X ticks the row, above the tick boxes.
            crate::button_chip(gfx, "X", "", x0 + 12.0, hy - 3.0, 14.0, xbox, None);
        }
        gfx.text("Kind", 16.0, true, kind_x, hy, hc, Align::Left);
        gfx.text("Size", 16.0, true, size_x, hy, hc, Align::Right);
        gfx.text("Modified", 16.0, true, date_x, hy, hc, Align::Right);
        gfx.fill(x0, hy + 28.0, w, 1.0, with_alpha(WHITE, 40));

        // Rows.
        let items = self.items();
        let base = self.browse_base();
        let row_h = 46.0;
        let ltop = hy + 40.0;
        let visible = ((1080.0 - ltop - 130.0) / row_h).floor().max(1.0) as usize;
        let target = (self.sel as f32 - visible as f32 / 2.0 + 1.0).clamp(0.0, items.len().saturating_sub(visible) as f32);
        self.scroll += (target - self.scroll) * (1.0 - (-dt * 14.0).exp());
        gfx.canvas.set_clip_rect(Some(gfx.r(x0 - 10.0, ltop - 6.0, w + 20.0, visible as f32 * row_h + 6.0)));
        for (i, (label, detail, enabled)) in items.iter().enumerate() {
            let y = ltop + (i as f32 - self.scroll) * row_h;
            if y < ltop - row_h || y > ltop + visible as f32 * row_h {
                continue;
            }
            let on = i == self.sel && self.side.is_none() && self.popup.is_none();
            gfx.hit(x0, y - 4.0, w, row_h - 4.0, Hit::Item(3, i));
            let entry = i.checked_sub(base).and_then(|k| entries.get(k));
            if on {
                crate::rounded_rect(gfx, x0, y - 4.0, w, row_h - 4.0, 12.0, if *enabled { WHITE } else { rgba(70, 72, 82, 255) });
            } else if entry.is_none() && i < base - 1 {
                // "Add the N ticked files" / "Use this folder": action rows.
                crate::rounded_rect(gfx, x0, y - 4.0, w, row_h - 4.0, 12.0, mix(th.bg, th.accent, 0.35));
            }
            let c = match (on, *enabled) {
                (true, true) => INK,
                (_, false) => rgba(255, 255, 255, 95),
                _ => WHITE,
            };
            let sub_c = if on { with_alpha(INK, 170) } else { with_alpha(WHITE, 140) };
            match entry {
                Some(e) => {
                    // Tick box (games), or a folder / file mark.
                    let can_tick = self.want == Want::Games && !e.dir && addgame::interesting(&e.path);
                    if can_tick {
                        let ticked = self.marked.contains(&e.path);
                        gfx.text(if ticked { "☑" } else { "☐" }, 24.0, false, x0 + 16.0, y + 2.0, c, Align::Left);
                        gfx.hit(x0, y - 4.0, 50.0, row_h - 4.0, Hit::Item(7, i));
                    } else {
                        gfx.text(if e.dir { "▸" } else { "·" }, 22.0, true, x0 + 22.0, y + 2.0, sub_c, Align::Left);
                    }
                    let name = fit_right(gfx, label, 20.0, on || e.dir, kind_x - x0 - 80.0);
                    gfx.text(&name, 20.0, on || e.dir, x0 + 56.0, y + 3.0, c, Align::Left);
                    gfx.text(&e.kind, 17.0, false, kind_x, y + 6.0, sub_c, Align::Left);
                    if !e.dir {
                        gfx.text(&size_label(e.size), 17.0, false, size_x, y + 6.0, sub_c, Align::Right);
                    }
                    gfx.text(&date_label(e.modified), 17.0, false, date_x, y + 6.0, sub_c, Align::Right);
                }
                None => {
                    gfx.text(label, 20.0, true, x0 + 56.0, y + 3.0, c, Align::Left);
                    let d = fit_left(gfx, detail, 17.0, w / 2.0);
                    gfx.text(&d, 17.0, false, date_x, y + 6.0, sub_c, Align::Right);
                }
            }
        }
        gfx.canvas.set_clip_rect(None);
        if entries.is_empty() {
            gfx.text(
                if self.show_all { "This folder is empty" } else { "Nothing here Lantern can use · Show: All files lists everything" },
                19.0,
                false,
                x0 + 56.0,
                ltop + (base as f32 + 0.3) * row_h,
                with_alpha(WHITE, 130),
                Align::Left,
            );
        }
        if let (Some(p), Some((x, y))) = (&mut self.popup, popup_at) {
            p.x = x;
            p.y = y;
            p.w = 340.0;
        }
        if let Some(p) = &self.popup {
            p.draw(gfx);
        }
        if self.popup.is_some() {
            crate::hints(gfx, &[("A", "Choose"), ("B", "Close")], xbox);
        } else if self.want == Want::Games {
            crate::hints(gfx, &[("A", "Open"), ("X", "Tick"), ("Y", "Tick all"), ("B", "Up a folder")], xbox);
        } else {
            crate::hints(gfx, &[("A", "Open"), ("B", "Up a folder")], xbox);
        }
    }
}

impl AddView {
    /// A batch's file, the unpack's progress bar (in the interface style) with size and
    /// time left, and the Cancel button.
    fn draw_progress(&mut self, gfx: &mut Gfx, p: &Progress, x: f32, mut y: f32, xbox: bool) {
        let w = (gfx.lw() - 2.0 * x).min(1100.0);
        let note = p.note.lock().unwrap().clone();
        if !note.is_empty() {
            let t = fit_right(gfx, &note, 22.0, false, w);
            gfx.text(&t, 22.0, false, x, y, rgba(255, 255, 255, 200), Align::Left);
            y += 44.0;
        }
        let dest = p.dest.lock().unwrap().clone();
        let total = p.total.load(std::sync::atomic::Ordering::Relaxed);
        match dest {
            Some(d) => {
                // Measure the unpacked folder a couple of times a second.
                let now = Instant::now();
                match &mut self.meter {
                    Some((md, _, bytes, at)) if *md == d => {
                        if at.elapsed().as_millis() >= 500 {
                            *bytes = unpack::dir_size(&d);
                            *at = now;
                        }
                    }
                    _ => self.meter = Some((d.clone(), now, 0, now)),
                }
            }
            None => self.meter = None,
        }
        if let Some((_, start, done, _)) = &self.meter {
            let th = crate::settings::theme();
            let h = 26.0;
            gfx.rounded(x, y, w, h, h / 2.0, with_alpha(WHITE, 40));
            let line = if total > 0 {
                let f = (*done as f32 / total as f32).clamp(0.0, 1.0);
                if f > 0.0 {
                    gfx.rounded(x, y, (w * f).max(h), h, h / 2.0, with_alpha(th.accent, 255));
                }
                let secs = start.elapsed().as_secs_f64();
                let left = if *done > 0 && secs > 3.0 { Some((total.saturating_sub(*done)) as f64 * secs / *done as f64) } else { None };
                let mut t = format!("{} of {} · {:.0}%", unpack::size_label(*done), unpack::size_label(total), f * 100.0);
                if let Some(l) = left {
                    t += &format!(" · {} left", unpack::time_label(l));
                }
                t
            } else {
                // Size unknown: a block sweeping across.
                let k = (start.elapsed().as_secs_f32() * 0.5).fract();
                let bw = w * 0.2;
                gfx.rounded(x + (w - bw) * k, y, bw, h, h / 2.0, with_alpha(th.accent, 255));
                format!("{} unpacked", unpack::size_label(*done))
            };
            let tool = *p.tool.lock().unwrap();
            let line = if tool.is_empty() { line } else { format!("{line} · unpacking with {tool}") };
            gfx.text(&line, 20.0, false, x, y + h + 14.0, rgba(255, 255, 255, 170), Align::Left);
            y += h + 70.0;
        }
        if !p.cancelled() {
            crate::button_chip(gfx, "B", "Cancel", x, y, 26.0, xbox, Some(Hit::Key(Keycode::Backspace)));
        }
    }
}

/// An opaque blend of two colours (overlapping translucent shapes would show seams).
fn mix(a: Color, b: Color, t: f32) -> Color {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color::RGBA(l(a.r, b.r), l(a.g, b.g), l(a.b, b.b), 255)
}

/// Can this game's file go to the Trash on its own? (Single ROM / 3DS files, not PC
/// games, whose path is an .exe inside a folder.)
pub(crate) fn can_trash(g: &Game) -> bool {
    matches!(g.system.as_str(), "gba" | "gb" | "gbc" | "nds" | "3ds") && expand(&g.path).is_file()
}

/// Removes a game from the library and, if asked, moves its file to the Trash.
pub(crate) fn remove(g: &Game, trash: bool) -> Result<String, String> {
    crate::config::remove_game(&g.title)?;
    if !trash {
        return Ok(format!("Removed {} from your library. Its file and saves are still on this computer.", g.title));
    }
    let p = expand(&g.path);
    let ok = trash::delete(&p).is_ok();
    Ok(if ok {
        format!("Removed {} from your library and moved {} to the Trash. Saves are kept.", g.title, p.file_name().unwrap_or_default().to_string_lossy())
    } else {
        format!("Removed {} from your library, but its file couldn't be moved to the Trash, so it's still at {}.", g.title, p.display())
    })
}

fn shelf_name(kind: &str) -> &'static str {
    match kind {
        "official" => "Official Games",
        "hack" => "ROM Hacks",
        _ => "Fan Games",
    }
}

/// Default title for a patched game: from the patch's name, told apart from the game.
fn new_title(patch: &Path, game: Option<&str>) -> String {
    if addgame::is_patch_set(patch) {
        if let Some(n) = crate::patchset::display_name(patch) {
            return n;
        }
    }
    let t = addgame::clean_title(&patch.file_stem().unwrap_or_default().to_string_lossy());
    match game {
        Some(g) if t.eq_ignore_ascii_case(g) => format!("{g} (patched)"),
        _ => t,
    }
}

/// The parts of a folder's path, each with the folder it opens: "Home › Games › ROMs".
fn crumbs(dir: &Path) -> Vec<(String, PathBuf)> {
    let h = home();
    let (mut v, rest) = match dir.strip_prefix(&h) {
        Ok(r) => (vec![("Home".to_string(), h.clone())], r.to_path_buf()),
        Err(_) => (vec![("Computer".to_string(), PathBuf::from("/"))], dir.strip_prefix("/").map(|r| r.to_path_buf()).unwrap_or_default()),
    };
    let mut cur = v[0].1.clone();
    for c in rest.components() {
        cur.push(c);
        v.push((c.as_os_str().to_string_lossy().into_owned(), cur.clone()));
    }
    v
}
