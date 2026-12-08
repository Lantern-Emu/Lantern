//! Library file (~/.config/lantern/library.toml) and play stats.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

pub fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| "/".into())
}

/// Steam's install folders on this machine (native, the ~/.steam link, Flatpak).
pub fn steam_roots() -> Vec<PathBuf> {
    let h = home();
    vec![h.join(".steam/steam"), h.join(".local/share/Steam"), h.join(".var/app/com.valvesoftware.Steam/.local/share/Steam")]
}

pub fn expand(p: &str) -> PathBuf {
    if let Some(rest) = p.strip_prefix("~/").or_else(|| p.strip_prefix("~\\")) {
        home().join(rest)
    } else {
        PathBuf::from(p)
    }
}

/// Settings and the library: ~/.config/lantern on Linux (or $XDG_CONFIG_HOME),
/// %APPDATA%\lantern on Windows, ~/Library/Application Support/lantern on macOS.
pub fn config_dir() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| home().join(".config")).join("lantern")
}

/// Saves, the bank and caches: ~/.local/share/lantern on Linux (or $XDG_DATA_HOME),
/// %LOCALAPPDATA%\lantern on Windows, ~/Library/Application Support/lantern on macOS.
pub fn data_dir() -> PathBuf {
    dirs::data_local_dir().unwrap_or_else(|| home().join(".local/share")).join("lantern")
}

#[derive(Deserialize, Serialize, Clone, Default)]
pub struct Library {
    /// "xbox": the bottom face button is the game's A (labels match).
    /// "nintendo": positions match a Nintendo pad (bottom button is B).
    #[serde(default = "default_layout")]
    pub button_layout: String,
    /// libretro core per system (gba, gbc, nds, 3ds).
    #[serde(default)]
    pub cores: HashMap<String, String>,
    /// Folders scanned for ROMs not listed below.
    #[serde(default)]
    pub rom_dirs: Vec<String>,
    /// Core option overrides, e.g. [core_options] "melonds_screen_layout" = "Left/Right"
    #[serde(default)]
    pub core_options: HashMap<String, String>,
    /// Wine prefix for "wine" games. Set explicitly so a stale WINEPREFIX in the
    /// environment can't break launches. A game can override it with `prefix`.
    #[serde(default = "default_prefix")]
    pub wine_prefix: String,
    /// DS screens: "side_by_side" (Lantern splits them across a wide screen) or "stacked".
    #[serde(default = "default_ds_screens")]
    pub ds_screens: String,
    /// Where `lantern --fetch-art` saves artwork.
    #[serde(default = "default_art_dir")]
    pub art_dir: String,
    #[serde(default, rename = "game")]
    pub games: Vec<Game>,
}

fn default_art_dir() -> String {
    crate::addgame::tilde(&games_dir().join("Game Art"))
}

fn default_ds_screens() -> String {
    "side_by_side".into()
}

fn default_prefix() -> String {
    "~/.wine".into()
}

fn default_layout() -> String {
    "xbox".into()
}

#[derive(Deserialize, Serialize, Clone, Default)]
pub struct Game {
    pub title: String,
    /// gba | gbc | gb | nds | 3ds | wine | native
    pub system: String,
    pub path: String,
    #[serde(default)]
    pub cover: Option<String>,
    #[serde(default)]
    pub hero: Option<String>,
    #[serde(default)]
    pub logo: Option<String>,
    #[serde(default)]
    pub subtitle: Option<String>,
    /// Wine prefix for this game only.
    #[serde(default)]
    pub prefix: Option<String>,
    /// "official", "hack" or "fan". Guessed from the system and ROM when left out.
    #[serde(default)]
    pub kind: Option<String>,
    /// ROM hack built by Lantern: clean ROM + patch -> `path`.
    #[serde(default)]
    pub base: Option<String>,
    #[serde(default)]
    pub patch: Option<String>,
    /// Set false to apply an xdelta patch to a ROM dump other than the exact one it was
    /// made from (its checksum won't match). Only for patches known to work that way.
    #[serde(default)]
    pub patch_checksum: Option<bool>,
    /// The zip / 7z a game found in a game folder came in (`path` is its unpacked copy).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive: Option<String>,
}

pub fn system_for_ext(ext: &str) -> Option<&'static str> {
    Some(match ext.to_ascii_lowercase().as_str() {
        "gba" => "gba",
        "gbc" => "gbc",
        "gb" => "gb",
        "nds" => "nds",
        "3ds" | "cci" | "cia" | "cxi" | "zcci" | "z3dsx" | "3dsx" => "3ds",
        _ => return None,
    })
}

pub fn system_label(s: &str) -> &'static str {
    match s {
        "gba" => "GAME BOY ADVANCE",
        "gbc" | "gb" => "GAME BOY COLOR",
        "nds" => "NINTENDO DS",
        "3ds" => "NINTENDO 3DS",
        "wine" => "PC · WINDOWS",
        _ => "PC",
    }
}

impl Library {
    pub fn path() -> PathBuf {
        config_dir().join("library.toml")
    }

    pub fn load() -> Result<Library, String> {
        let p = Self::path();
        let text = match std::fs::read_to_string(&p) {
            Ok(t) => t,
            // First launch: start from what's installed instead of failing.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let t = crate::firstrun::library_text();
                write_atomic(&p, t.as_bytes()).map_err(|e| format!("could not create {}: {e}", p.display()))?;
                t
            }
            Err(e) => return Err(format!("could not read {}: {e}", p.display())),
        };
        let mut lib: Library =
            toml::from_str(&text).map_err(|e| format!("{} is not valid: {e}", p.display()))?;
        lib.scan();
        crate::firstrun::fill_missing_cores(&mut lib);
        Ok(lib)
    }

    /// Adds the games in the game folders (gamedirs.rs) that the file doesn't list.
    /// Games on a card that's out are kept from the last time it was in.
    fn scan(&mut self) {
        let mut known: std::collections::HashSet<PathBuf> = self.games.iter().flat_map(|g| std::iter::once(expand(&g.path)).chain(g.archive.as_deref().map(expand))).collect();
        let mut memory = crate::gamedirs::Memory::load();
        let mut remembered = false;
        for dir in crate::gamedirs::scanned(self) {
            let found = if dir.is_dir() {
                let found = crate::gamedirs::games_in(&dir);
                if crate::gamedirs::removable(&dir) {
                    remembered |= memory.set(&dir, &found);
                }
                found
            } else {
                memory.get(&dir).to_vec()
            };
            for f in found {
                let path = PathBuf::from(&f.path);
                let from = f.archive.as_ref().map(PathBuf::from).unwrap_or_else(|| path.clone());
                if known.contains(&path) || known.contains(&from) {
                    continue;
                }
                known.insert(path);
                known.insert(from);
                self.games.push(Game { title: f.title, kind: Some(f.kind), system: f.system, path: f.path, archive: f.archive, ..Default::default() });
            }
        }
        if remembered {
            memory.save();
        }
    }
}

#[derive(Deserialize, Serialize, Default)]
pub struct Stats {
    #[serde(default)]
    pub games: BTreeMap<String, GameStat>,
}

#[derive(Deserialize, Serialize, Default, Clone, Copy)]
pub struct GameStat {
    pub seconds: u64,
    pub last_played: i64,
}

impl Stats {
    fn path() -> PathBuf {
        data_dir().join("stats.toml")
    }
    pub fn load() -> Stats {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|t| toml::from_str(&t).ok())
            .unwrap_or_default()
    }
    pub fn add(&mut self, key: &str, seconds: u64) {
        let e = self.games.entry(key.to_string()).or_default();
        e.seconds += seconds;
        e.last_played = chrono::Local::now().timestamp();
        if let Ok(t) = toml::to_string(self) {
            let _ = write_atomic(&Self::path(), t.as_bytes());
        }
    }
}

pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, data)?;
    std::fs::rename(tmp, path)
}

/// Changes keys of one game's `[[game]]` entry in library.toml, keeping the rest of the
/// file (comments, order) as it is. Values are TOML literals (quote strings with
/// `toml_str`); `None` removes a key.
pub fn edit_game(title: &str, set: &[(&str, Option<String>)]) -> Result<(), String> {
    let p = Library::path();
    let text = std::fs::read_to_string(&p).map_err(|e| e.to_string())?;
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let key_of = |l: &str| l.split_once('=').map(|(k, _)| k.trim().to_string());
    let title_of = |l: &str| -> Option<String> {
        let (k, v) = l.split_once('=')?;
        if k.trim() != "title" {
            return None;
        }
        #[derive(Deserialize)]
        struct T {
            t: String,
        }
        toml::from_str::<T>(&format!("t = {}", v.trim())).ok().map(|x| x.t)
    };
    // Find the entry: from its [[game]] line to the next table header.
    let mut start = None;
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim() == "[[game]]" {
            let mut j = i + 1;
            while j < lines.len() && !lines[j].trim_start().starts_with('[') {
                if title_of(&lines[j]).as_deref() == Some(title) {
                    start = Some((i, j));
                }
                j += 1;
            }
            if start.is_some() {
                let (s, title_line) = start.unwrap();
                let end = j;
                let mut block: Vec<String> = lines[s + 1..end].to_vec();
                for (key, val) in set {
                    let pos = block.iter().position(|l| key_of(l).as_deref() == Some(*key));
                    match (pos, val) {
                        (Some(k), Some(v)) => block[k] = format!("{key} = {v}"),
                        (Some(k), None) => {
                            block.remove(k);
                        }
                        (None, Some(v)) => {
                            let after = block.iter().position(|l| title_of(l).is_some()).map(|x| x + 1).unwrap_or(0);
                            block.insert(after, format!("{key} = {v}"));
                        }
                        (None, None) => {}
                    }
                }
                let _ = title_line;
                lines.splice(s + 1..end, block);
                return write_atomic(&p, (lines.join("\n") + "\n").as_bytes()).map_err(|e| e.to_string());
            }
            i = j;
        } else {
            i += 1;
        }
    }
    Err(format!("{title} isn't in library.toml"))
}

/// Sets (or with `None` removes) one `[core_options]` entry in library.toml, keeping the
/// rest of the file as it is. The table is added at the end if there's none.
pub fn set_core_option(key: &str, value: Option<&str>) -> Result<(), String> {
    let p = Library::path();
    let text = std::fs::read_to_string(&p).map_err(|e| e.to_string())?;
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let bare = !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    let entry = value.map(|v| format!("{} = {}", if bare { key.to_string() } else { toml_str(key) }, toml_str(v)));
    let key_of = |l: &str| -> Option<String> {
        let k = l.split_once('=')?.0.trim();
        Some(toml::from_str::<toml::Table>(&format!("{k} = 0")).ok()?.keys().next()?.clone())
    };
    match lines.iter().position(|l| l.trim() == "[core_options]") {
        Some(h) => {
            let end = lines[h + 1..].iter().position(|l| l.trim_start().starts_with('[')).map(|e| h + 1 + e).unwrap_or(lines.len());
            match (lines[h + 1..end].iter().position(|l| key_of(l).as_deref() == Some(key)).map(|i| h + 1 + i), entry) {
                (Some(i), Some(e)) => lines[i] = e,
                (Some(i), None) => {
                    lines.remove(i);
                }
                (None, Some(e)) => lines.insert(h + 1, e),
                (None, None) => return Ok(()),
            }
        }
        None => match entry {
            Some(e) => {
                lines.push(String::new());
                lines.push("[core_options]".into());
                lines.push(e);
            }
            None => return Ok(()),
        },
    }
    write_atomic(&p, (lines.join("\n") + "\n").as_bytes()).map_err(|e| e.to_string())
}

/// Renames a library game. Everything Lantern keeps by title (play time, save profiles,
/// per-game controls, fetched-art record) moves with it; saves and states follow the
/// game's file, so they're untouched.
pub fn rename_game(old: &str, new: &str, lib: &Library) -> Result<(), String> {
    let new = new.trim();
    if new.is_empty() {
        return Err("the name can't be empty".into());
    }
    if new == old {
        return Ok(());
    }
    if lib.games.iter().any(|g| g.title == new) {
        return Err(format!("there's already a game called {new}"));
    }
    edit_game(old, &[("title", Some(toml_str(new)))])?;
    rekey(&data_dir().join("stats.toml"), Some("games"), old, new);
    rekey(&data_dir().join("profiles.toml"), Some("games"), old, new);
    rekey(&crate::art::art_file(), None, old, new);
    let mut c = crate::controls::load();
    if let Some(l) = c.game.remove(old) {
        c.game.insert(new.to_string(), l);
        let _ = crate::controls::save(&c);
    }
    Ok(())
}

/// Moves `old` to `new` in a TOML file's table (the top level when `table` is None).
fn rekey(path: &Path, table: Option<&str>, old: &str, new: &str) {
    let Some(mut doc) = std::fs::read_to_string(path).ok().and_then(|t| t.parse::<toml::Table>().ok()) else { return };
    let map = match table {
        Some(k) => match doc.get_mut(k).and_then(|v| v.as_table_mut()) {
            Some(m) => m,
            None => return,
        },
        None => &mut doc,
    };
    if map.contains_key(new) {
        return;
    }
    if let Some(v) = map.remove(old) {
        map.insert(new.to_string(), v);
        if let Ok(t) = toml::to_string(&doc) {
            let _ = write_atomic(path, t.as_bytes());
        }
    }
}

/// A string as a TOML literal.
pub fn toml_str(s: &str) -> String {
    toml::Value::String(s.to_string()).to_string()
}

/// Removes one game's `[[game]]` entry from library.toml (the rest of the file stays as
/// it is). A copy of the file from before is kept as library.toml.bak.
pub fn remove_game(title: &str) -> Result<(), String> {
    let p = Library::path();
    let text = std::fs::read_to_string(&p).map_err(|e| e.to_string())?;
    let lines: Vec<&str> = text.lines().collect();
    #[derive(Deserialize)]
    struct T {
        t: String,
    }
    let title_of = |l: &str| -> Option<String> {
        let (k, v) = l.split_once('=')?;
        (k.trim() == "title").then(|| toml::from_str::<T>(&format!("t = {}", v.trim())).ok().map(|x| x.t)).flatten()
    };
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim() == "[[game]]" {
            let mut j = i + 1;
            while j < lines.len() && !lines[j].trim_start().starts_with('[') {
                j += 1;
            }
            if lines[i + 1..j].iter().any(|l| title_of(l).as_deref() == Some(title)) {
                // Take the blank line before the entry with it.
                let start = if i > 0 && lines[i - 1].trim().is_empty() { i - 1 } else { i };
                let mut out: Vec<&str> = lines[..start].to_vec();
                out.extend_from_slice(&lines[j..]);
                let _ = std::fs::copy(&p, p.with_extension("toml.bak"));
                return write_atomic(&p, (out.join("\n") + "\n").as_bytes()).map_err(|e| e.to_string());
            }
            i = j;
        } else {
            i += 1;
        }
    }
    Err(format!("{title} isn't in library.toml"))
}

/// Lantern's own folder for your games and everything that goes with them:
/// ~/Games/Lantern, holding ROMs, Fan Games, Patches, Gifts, Game Art, System Files,
/// Imports and Incoming. Nothing of Lantern's is kept loose in ~/Games.
/// Installs from before it existed keep the old ~/Games layout until the player agrees
/// to the move (lanternfolder.rs).
pub fn games_dir() -> PathBuf {
    if crate::lanternfolder::uses_lantern_dir() {
        crate::lanternfolder::new_dir()
    } else {
        crate::lanternfolder::old_dir()
    }
}

/// games_dir() as shown to the player: "~/Games/Lantern" (or "~/Games" on the old layout).
pub fn games_dir_label() -> String {
    crate::addgame::tilde(&games_dir())
}

/// The user's own console files, kept together for any emulator: ~/Games/Lantern/System Files
/// (3DS/boot9.bin, DS/bios7.bin, DS/bios9.bin, GBA/gba_bios.bin). Lantern looks here
/// after its own config folder.
pub fn system_files_dir() -> PathBuf {
    games_dir().join("System Files")
}
