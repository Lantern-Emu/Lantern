//! Game folders: where Lantern finds games without moving them.
//!
//! The library lists every game in these folders as it is: Lantern's own ROMs folders
//! (library.toml `rom_dirs`), EmuDeck's and RetroDECK's per-console folders (found again
//! on every launch, on the internal drive or an SD card), and folders added in
//! Settings → Game folders. A folder can be hidden there; nothing in it is touched.
//!
//! Other programs' folders are searched a few levels down, and a zip or 7z holding one
//! game is unpacked once into Lantern's cache (the archive stays as it is). Games on an
//! SD card or other removable drive are remembered, so they stay in the library, marked
//! as not inserted, while the card is out.

use crate::config::{data_dir, expand, home, system_for_ext, write_atomic, Library};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Console folder names EmuDeck, RetroDECK and ES-DE use.
const SYSTEM_DIRS: [&str; 6] = ["gba", "gb", "gbc", "nds", "n3ds", "3ds"];

/// Folders other programs keep next to games (pictures, videos, manuals): never games.
const SKIP_DIRS: [&str; 8] = ["media", "downloaded_media", "images", "videos", "manuals", "screenshots", "covers", "marquees"];

/// How deep other programs' folders are searched (a folder per game, or per letter).
const DEPTH: usize = 3;

/// Archives bigger than this aren't unpacked (a whole set, not one game).
const MAX_ARCHIVE: u64 = 1 << 30;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    /// library.toml's rom_dirs (Lantern's own ROMs folders, or ones written there by hand).
    Library,
    /// Found on this computer: "EmuDeck" or "RetroDECK".
    Found(&'static str),
    /// Added in Settings → Game folders.
    Added,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Library => "Lantern",
            Source::Found(who) => who,
            Source::Added => "Added by you",
        }
    }
}

#[derive(Clone)]
pub struct Folder {
    pub path: PathBuf,
    pub source: Source,
    pub hidden: bool,
}

/// Mount points of SD cards and other drives: /run/media/<user>/<card> (also
/// /run/media/<card>), /media/<user>/<drive>, /mnt/<drive>.
fn mounts() -> Vec<PathBuf> {
    let mut v = Vec::new();
    for root in ["/run/media", "/media"] {
        for a in std::fs::read_dir(root).into_iter().flatten().flatten() {
            v.push(a.path());
            v.extend(std::fs::read_dir(a.path()).into_iter().flatten().flatten().map(|b| b.path()));
        }
    }
    v.extend(std::fs::read_dir("/mnt").into_iter().flatten().flatten().map(|e| e.path()));
    v.retain(|p| p.is_dir());
    v
}

/// EmuDeck's and RetroDECK's console folders on this computer, with whose they are.
pub fn detect() -> Vec<(PathBuf, &'static str)> {
    let h = home();
    let mut roots: Vec<(PathBuf, &'static str)> = vec![(h.join("Emulation/roms"), "EmuDeck"), (h.join("retrodeck/roms"), "RetroDECK")];
    for m in mounts() {
        roots.push((m.join("Emulation/roms"), "EmuDeck"));
        roots.push((m.join("retrodeck/roms"), "RetroDECK"));
    }
    let mut out: Vec<(PathBuf, &'static str)> = Vec::new();
    for (r, who) in roots {
        for sys in SYSTEM_DIRS {
            let d = r.join(sys);
            if d.is_dir() && !out.iter().any(|(x, _)| same(x, &d)) {
                out.push((d, who));
            }
        }
    }
    out
}

fn same(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

fn key(p: &Path) -> String {
    crate::addgame::tilde(p)
}

/// Every game folder, hidden ones included, in the order Settings lists them.
pub fn all(lib: &Library) -> Vec<Folder> {
    let s = crate::settings::get();
    let hidden = |p: &Path| s.game_dirs_hidden.iter().any(|h| expand(h) == p);
    let mut v: Vec<Folder> = Vec::new();
    let push = |path: PathBuf, source: Source, v: &mut Vec<Folder>| {
        if !v.iter().any(|f| f.path == path || (path.exists() && same(&f.path, &path))) {
            v.push(Folder { hidden: hidden(&path), path, source });
        }
    };
    for d in &lib.rom_dirs {
        // Older installs wrote EmuDeck's folders into library.toml: still EmuDeck's.
        let source = match d {
            d if d.contains("Emulation/roms") => Source::Found("EmuDeck"),
            d if d.contains("retrodeck/roms") => Source::Found("RetroDECK"),
            _ => Source::Library,
        };
        push(expand(d), source, &mut v);
    }
    for (d, who) in detect() {
        push(d, Source::Found(who), &mut v);
    }
    for d in &s.game_dirs_added {
        push(expand(d), Source::Added, &mut v);
    }
    // Folders on a card that's out: still listed (their games are remembered).
    for d in Memory::load().folders.keys() {
        let p = expand(d);
        if !p.exists() {
            let source = if s.game_dirs_added.iter().any(|a| expand(a) == p) { Source::Added } else { Source::Found(if d.contains("retrodeck") { "RetroDECK" } else { "EmuDeck" }) };
            push(p, source, &mut v);
        }
    }
    v
}

/// The folders the library is made from (hidden ones left out).
pub fn scanned(lib: &Library) -> Vec<PathBuf> {
    all(lib).into_iter().filter(|f| !f.hidden).map(|f| f.path).collect()
}

/// Adds a folder in Settings → Game folders (showing it again if it was hidden).
pub fn add(p: &Path) {
    let mut s = crate::settings::get();
    s.game_dirs_hidden.retain(|h| expand(h) != p);
    if !s.game_dirs_added.iter().any(|a| expand(a) == p) {
        s.game_dirs_added.push(key(p));
    }
    crate::settings::save(&s);
}

/// Hides a folder's games, or shows them again. A folder you added is removed instead.
pub fn toggle(f: &Folder) {
    let mut s = crate::settings::get();
    if f.source == Source::Added {
        s.game_dirs_added.retain(|a| expand(a) != f.path);
        s.game_dirs_hidden.retain(|h| expand(h) != f.path);
    } else if f.hidden {
        s.game_dirs_hidden.retain(|h| expand(h) != f.path);
    } else {
        s.game_dirs_hidden.push(key(&f.path));
    }
    crate::settings::save(&s);
}

/// On an SD card or another drive that can be taken out.
pub fn removable(p: &Path) -> bool {
    p.starts_with("/run/media") || p.starts_with("/media") || p.starts_with("/mnt")
}

/// The game's file is on an SD card or drive that isn't connected right now.
pub fn offline(p: &Path) -> bool {
    removable(p) && !p.exists()
}

/// A game found in a folder.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Found {
    pub title: String,
    pub kind: String,
    pub system: String,
    /// The game file (inside Lantern's cache for one that came in an archive).
    pub path: String,
    /// The zip / 7z it came in.
    #[serde(default)]
    pub archive: Option<String>,
}

/// The games in a folder: `dir` itself only for Lantern's own folders, a few levels
/// down for everyone else's.
pub fn games_in(dir: &Path) -> Vec<Found> {
    let deep = !dir.starts_with(crate::config::games_dir());
    let mut files = Vec::new();
    walk(dir, if deep { DEPTH } else { 0 }, &mut files);
    files.sort();
    files.into_iter().filter_map(|p| found(&p)).collect()
}

/// Roughly how many games a folder has (game files and archives), without opening any.
pub fn count(dir: &Path) -> usize {
    let deep = !dir.starts_with(crate::config::games_dir());
    let mut files = Vec::new();
    walk(dir, if deep { DEPTH } else { 0 }, &mut files);
    files.iter().filter(|p| matches!(ext(p).as_str(), "zip" | "7z") || (system_for_ext(&ext(p)).is_some() && ext(p) != "cia")).count()
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_lowercase();
        if name.starts_with('.') {
            continue;
        }
        if p.is_dir() {
            if depth > 0 && !SKIP_DIRS.contains(&name.as_str()) {
                walk(&p, depth - 1, out);
            }
        } else {
            out.push(p);
        }
    }
}

fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn found(p: &Path) -> Option<Found> {
    let e = ext(p);
    // .cia packages aren't playable (Lantern only runs decrypted dumps).
    if e == "cia" {
        return None;
    }
    let (rom, archive) = if e == "zip" || e == "7z" { (unpacked(p)?, Some(p)) } else { (p.to_path_buf(), None) };
    let system = system_for_ext(&ext(&rom))?;
    let stem = archive.unwrap_or(&rom).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let (title, kind) = crate::addgame::header_info(&rom).unwrap_or_else(|| (crate::addgame::clean_title(&stem), "official"));
    Some(Found { title, kind: kind.into(), system: system.into(), path: rom.to_string_lossy().into_owned(), archive: archive.map(|a| a.to_string_lossy().into_owned()) })
}

/// The one game inside a zip / 7z, unpacked into Lantern's cache the first time (an
/// archive with no game, or several, is left alone). The cache follows the archive: a
/// changed archive is unpacked again.
pub fn unpacked(archive: &Path) -> Option<PathBuf> {
    // The library loads on more than one thread: one unpack at a time.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let md = std::fs::metadata(archive).ok()?;
    if md.len() > MAX_ARCHIVE {
        return None;
    }
    let mtime = md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
    let id = {
        use sha1::Digest;
        let h = sha1::Sha1::digest(format!("{}\n{}\n{mtime}", archive.display(), md.len()).as_bytes());
        h.iter().take(6).map(|b| format!("{b:02x}")).collect::<String>()
    };
    let stem = archive.file_stem()?.to_string_lossy().into_owned();
    let root = data_dir().join("unpacked");
    let dir = root.join(format!("{stem} {id}"));
    let none = dir.join(".no-game");
    if none.exists() {
        return None;
    }
    if let Some(p) = rom_in(&dir) {
        return Some(p);
    }
    // Older unpacks of the same archive (it changed since) make way.
    let prefix = format!("{stem} ");
    for e in std::fs::read_dir(&root).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if n.starts_with(&prefix) && n.len() == prefix.len() + 12 && e.path() != dir {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
    let tmp = root.join(format!(".{stem} {id}.part"));
    let _ = std::fs::remove_dir_all(&tmp);
    eprintln!("lantern: unpacking {}", archive.display());
    let ok = crate::unpack::extract(archive, &tmp, &Default::default()).is_ok();
    let mut roms = Vec::new();
    if ok {
        walk(&tmp, 4, &mut roms);
        roms.retain(|p| system_for_ext(&ext(p)).is_some() && ext(p) != "cia");
    }
    let _ = std::fs::create_dir_all(&dir);
    if roms.len() != 1 {
        let _ = std::fs::remove_dir_all(&tmp);
        let _ = std::fs::write(&none, b"");
        return None;
    }
    let dest = dir.join(roms[0].file_name()?);
    let moved = std::fs::rename(&roms[0], &dest).is_ok();
    let _ = std::fs::remove_dir_all(&tmp);
    moved.then_some(dest)
}

fn rom_in(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| p.is_file() && system_for_ext(&ext(p)).is_some())
}

/// The games last seen in folders on removable drives, so they stay listed while the
/// card is out (data folder, found-games.toml).
#[derive(Serialize, Deserialize, Default)]
pub struct Memory {
    #[serde(default)]
    pub folders: BTreeMap<String, Vec<Found>>,
}

impl Memory {
    fn path() -> PathBuf {
        data_dir().join("found-games.toml")
    }

    pub fn load() -> Memory {
        std::fs::read_to_string(Self::path()).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        if let Ok(t) = toml::to_string(self) {
            let _ = write_atomic(&Self::path(), t.as_bytes());
        }
    }

    /// Records a folder's games; true if that changed anything.
    pub fn set(&mut self, dir: &Path, games: &[Found]) -> bool {
        let k = key(dir);
        if self.folders.get(&k).map(|v| v.as_slice()) == Some(games) {
            return false;
        }
        self.folders.insert(k, games.to_vec());
        true
    }

    pub fn get(&self, dir: &Path) -> &[Found] {
        self.folders.get(&key(dir)).map(|v| v.as_slice()).unwrap_or(&[])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lantern-gamedirs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn finds_games_in_subfolders_but_not_media() {
        let d = tmp("walk");
        std::fs::create_dir_all(d.join("Pokemon/Hacks")).unwrap();
        std::fs::create_dir_all(d.join("media/covers")).unwrap();
        std::fs::write(d.join("Pokemon/Hacks/Unbound.gba"), vec![0u8; 512]).unwrap();
        std::fs::write(d.join("top.gba"), vec![0u8; 512]).unwrap();
        std::fs::write(d.join("media/covers/not-a-game.gba"), vec![0u8; 512]).unwrap();
        std::fs::write(d.join("readme.txt"), b"hi").unwrap();
        let found = games_in(&d);
        let names: Vec<String> = found.iter().map(|f| Path::new(&f.path).file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["Unbound.gba", "top.gba"], "{found:?}");
        assert!(found.iter().all(|f| f.system == "gba"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn removable_paths() {
        assert!(removable(Path::new("/run/media/deck/SN400/Emulation/roms/gba")));
        assert!(!removable(Path::new("/home/deck/Emulation/roms/gba")));
        assert!(offline(Path::new("/run/media/nobody-here/card/x.gba")));
    }

    #[test]
    fn memory_round_trip() {
        let mut m = Memory::default();
        let g = Found { title: "Pokémon Emerald".into(), kind: "official".into(), system: "gba".into(), path: "/run/media/deck/SN400/Emulation/roms/gba/Emerald.gba".into(), archive: None };
        let dir = Path::new("/run/media/deck/SN400/Emulation/roms/gba");
        assert!(m.set(dir, &[g.clone()]));
        assert!(!m.set(dir, &[g.clone()]));
        let back: Memory = toml::from_str(&toml::to_string(&m).unwrap()).unwrap();
        assert_eq!(back.get(dir), &[g]);
    }
}
