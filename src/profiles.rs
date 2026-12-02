//! Save profiles: several independent saves per emulated game.
//!
//! "Main" is the original save (saves/<rom>.srm, states/<rom>.state), so existing saves
//! keep working. Other profiles are separate files (saves/<rom>@<name>.srm and
//! states/<rom>@<name>.state); they never share a file, so they can't overwrite each other.

use crate::config::{data_dir, expand, write_atomic, Game};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub const MAIN: &str = "Main";

#[derive(Serialize, Deserialize, Default)]
struct Store {
    #[serde(default)]
    games: BTreeMap<String, Entry>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
struct Entry {
    #[serde(default)]
    favorite: Option<String>,
    /// The save picked to play (LB / RB, the game menu, or the last one launched).
    #[serde(default)]
    current: Option<String>,
    /// Profiles created empty (no save file yet).
    #[serde(default)]
    extra: Vec<String>,
    /// Display names the player gave saves (profile → nickname). Files keep their names.
    #[serde(default)]
    nicknames: BTreeMap<String, String>,
}

fn store_path() -> PathBuf {
    data_dir().join("profiles.toml")
}

fn load() -> Store {
    std::fs::read_to_string(store_path()).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default()
}

fn save(s: &Store) -> Result<(), String> {
    let t = toml::to_string(s).map_err(|e| e.to_string())?;
    write_atomic(&store_path(), t.as_bytes()).map_err(|e| e.to_string())
}

/// Games whose saves Lantern manages itself (battery saves of emulated games).
pub fn supported(g: &Game) -> bool {
    matches!(g.system.as_str(), "gba" | "gb" | "gbc" | "nds")
}

fn stem(g: &Game) -> String {
    expand(&g.path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

pub fn sram_path(g: &Game, profile: &str) -> PathBuf {
    let s = stem(g);
    let name = if profile == MAIN { format!("{s}.srm") } else { format!("{s}@{profile}.srm") };
    data_dir().join("saves").join(name)
}

/// Save folders other emulators use: RetroArch (Flatpak, native, Steam, Windows, macOS;
/// its own `saves` and whatever `savefile_directory` retroarch.cfg names), EmuDeck,
/// DeSmuME, and the ROM's own folder (mGBA and most standalone emulators).
fn external_dirs(g: &Game) -> Vec<PathBuf> {
    let h = crate::config::home();
    let mut v: Vec<PathBuf> = Vec::new();
    if let Some(d) = expand(&g.path).parent() {
        v.push(d.to_path_buf());
    }
    let mut ra = vec![
        h.join(".var/app/org.libretro.RetroArch/config/retroarch"),
        h.join(".config/retroarch"),
        h.join(".local/share/Steam/steamapps/common/RetroArch"),
        h.join("Library/Application Support/RetroArch"),
    ];
    if let Some(c) = dirs::config_dir() {
        ra.push(c.join("RetroArch"));
    }
    for root in ra {
        v.push(root.join("saves"));
        let cfg = std::fs::read_to_string(root.join("retroarch.cfg")).unwrap_or_default();
        for line in cfg.lines() {
            if let Some(val) = line.strip_prefix("savefile_directory") {
                let val = val.trim_start().trim_start_matches('=').trim().trim_matches('"');
                if !val.is_empty() && val != "default" && !val.starts_with(':') {
                    v.push(expand(val));
                }
            }
        }
    }
    v.push(h.join("Emulation/saves/retroarch/saves"));
    v.push(h.join(".var/app/org.desmume.DeSmuME/config/desmume"));
    v
}

/// The newest save another emulator left for this game, if Lantern has none of its
/// own: same file name as the ROM, ending .srm, .sav or .dsv, in `external_dirs` or
/// one folder below them (RetroArch can sort saves by core).
pub fn external_save(g: &Game) -> Option<PathBuf> {
    let s = stem(g);
    let mine = data_dir().join("saves");
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for d in external_dirs(g) {
        let mut look = vec![d.clone()];
        if let Ok(rd) = std::fs::read_dir(&d) {
            look.extend(rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()));
        }
        for dir in look {
            for ext in ["srm", "sav", "dsv"] {
                let p = dir.join(format!("{s}.{ext}"));
                if p.starts_with(&mine) || found.iter().any(|(_, q)| q == &p) {
                    continue;
                }
                if let Ok(m) = std::fs::metadata(&p) {
                    if m.is_file() && m.len() > 0 {
                        found.push((m.modified().unwrap_or(std::time::UNIX_EPOCH), p));
                    }
                }
            }
        }
    }
    found.into_iter().max_by_key(|(t, _)| *t).map(|(_, p)| p)
}

/// "RetroArch", "DeSmuME"… for a save `external_save` found.
pub fn external_source(p: &std::path::Path) -> &'static str {
    let s = p.to_string_lossy().to_lowercase();
    if s.contains("retroarch") {
        "RetroArch"
    } else if s.contains("desmume") || s.ends_with(".dsv") {
        "DeSmuME"
    } else {
        "the ROM's folder"
    }
}

pub fn state_path(g: &Game, profile: &str) -> PathBuf {
    let s = stem(g);
    let name = if profile == MAIN { format!("{s}.state") } else { format!("{s}@{profile}.state") };
    data_dir().join("states").join(name)
}

/// All profiles for a game: Main first, then the rest alphabetically.
pub fn list(g: &Game) -> Vec<String> {
    let mut v: Vec<String> = load().games.get(&g.title).map(|e| e.extra.clone()).unwrap_or_default();
    let prefix = format!("{}@", stem(g));
    for e in std::fs::read_dir(data_dir().join("saves")).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if let Some(p) = n.strip_prefix(&prefix).and_then(|r| r.strip_suffix(".srm")) {
            if !v.iter().any(|x| x == p) {
                v.push(p.to_string());
            }
        }
    }
    v.sort();
    v.retain(|p| p != MAIN);
    v.insert(0, MAIN.into());
    v
}

pub fn favorite(g: &Game) -> String {
    let fav = load().games.get(&g.title).and_then(|e| e.favorite.clone());
    match fav {
        Some(f) if list(g).contains(&f) => f,
        _ => MAIN.into(),
    }
}

pub fn set_favorite(g: &Game, p: &str) -> Result<(), String> {
    let mut s = load();
    let e = s.games.entry(g.title.clone()).or_default();
    e.favorite = Some(p.to_string());
    e.current = Some(p.to_string());
    save(&s)
}

/// The save this game plays and the Bank shows: the one last picked, else the favorite.
pub fn current(g: &Game) -> String {
    let cur = load().games.get(&g.title).and_then(|e| e.current.clone());
    match cur {
        Some(c) if list(g).contains(&c) => c,
        _ => favorite(g),
    }
}

pub fn set_current(g: &Game, p: &str) -> Result<(), String> {
    let mut s = load();
    s.games.entry(g.title.clone()).or_default().current = Some(p.to_string());
    save(&s)
}

/// The nickname the player gave this save, if any.
pub fn nickname(g: &Game, p: &str) -> Option<String> {
    load().games.get(&g.title).and_then(|e| e.nicknames.get(p).cloned())
}

/// What to call a save on screen: its nickname, else its profile name.
pub fn label(g: &Game, p: &str) -> String {
    nickname(g, p).unwrap_or_else(|| p.to_string())
}

/// Names a save; an empty nickname clears it.
pub fn set_nickname(g: &Game, p: &str, nick: &str) -> Result<(), String> {
    let mut s = load();
    let e = s.games.entry(g.title.clone()).or_default();
    let nick = nick.trim();
    if nick.is_empty() || nick == p {
        e.nicknames.remove(p);
    } else {
        e.nicknames.insert(p.to_string(), nick.to_string());
    }
    save(&s)
}

/// Last time a profile's save changed (None: never saved yet).
pub fn modified(g: &Game, p: &str) -> Option<chrono::DateTime<chrono::Local>> {
    std::fs::metadata(sram_path(g, p)).and_then(|m| m.modified()).ok().map(chrono::DateTime::from)
}

fn clean_name(name: &str) -> String {
    name.chars().map(|c| if "/\\:*?\"<>|@".contains(c) { '-' } else { c }).collect::<String>().trim().to_string()
}

/// A new profile, empty or copied from `from`. Never replaces an existing one.
pub fn create(g: &Game, name: &str, from: Option<&str>) -> Result<String, String> {
    let mut name = clean_name(name);
    if name.is_empty() {
        name = "Save".into();
    }
    let existing = list(g);
    let base = name.clone();
    let mut n = 2;
    while existing.contains(&name) {
        name = format!("{base} {n}");
        n += 1;
    }
    if let Some(f) = from {
        if let Ok(b) = std::fs::read(sram_path(g, f)) {
            write_atomic(&sram_path(g, &name), &b).map_err(|e| e.to_string())?;
        }
    }
    let mut s = load();
    let e = s.games.entry(g.title.clone()).or_default();
    if !e.extra.contains(&name) {
        e.extra.push(name.clone());
    }
    save(&s)?;
    Ok(name)
}

/// Writes save bytes into a brand-new profile (used by Import).
pub fn import(g: &Game, name: &str, bytes: &[u8]) -> Result<String, String> {
    let n = create(g, name, None)?;
    write_atomic(&sram_path(g, &n), bytes).map_err(|e| e.to_string())?;
    Ok(n)
}

/// Removes a profile. Its files are moved into the bank backups folder, not deleted.
pub fn delete(g: &Game, p: &str) -> Result<(), String> {
    if p == MAIN {
        return Err("the Main save can't be deleted here".into());
    }
    let dir = crate::bank::backup_root().join("deleted profiles").join(g.title.replace('/', "-"));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H%M%S");
    for src in [sram_path(g, p), state_path(g, p)] {
        if src.exists() {
            let dest = dir.join(format!("{stamp}-{}", src.file_name().unwrap_or_default().to_string_lossy()));
            std::fs::rename(&src, &dest).or_else(|_| std::fs::copy(&src, &dest).map(|_| ()).and_then(|_| std::fs::remove_file(&src))).map_err(|e| e.to_string())?;
        }
    }
    let mut s = load();
    if let Some(e) = s.games.get_mut(&g.title) {
        e.extra.retain(|x| x != p);
        e.nicknames.remove(p);
        if e.favorite.as_deref() == Some(p) {
            e.favorite = None;
        }
        if e.current.as_deref() == Some(p) {
            e.current = None;
        }
    }
    save(&s)
}
