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
    /// Profiles created empty (no save file yet).
    #[serde(default)]
    extra: Vec<String>,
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
    s.games.entry(g.title.clone()).or_default().favorite = Some(p.to_string());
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
        if e.favorite.as_deref() == Some(p) {
            e.favorite = None;
        }
    }
    save(&s)
}
