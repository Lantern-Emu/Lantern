//! `lantern --fetch-art`: fills in missing cover / hero / logo art.
//!
//! Sources, in order:
//!  1. SteamGridDB (needs a free API key in STEAMGRIDDB_API_KEY or
//!     ~/.config/lantern/steamgriddb-key.txt) — covers, heroes and logos, including fan games.
//!  2. libretro-thumbnails on GitHub (no key) — box art for official ROMs, matched by
//!     the ROM's No-Intro file name.
//!
//! Downloads go to <art_dir>/<game folder>/ and the chosen paths to
//! ~/.config/lantern/art.toml. Art already set in library.toml is never replaced.

use crate::config::{config_dir, expand, write_atomic, Game, Library};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Deserialize, Serialize, Default, Clone)]
pub struct ArtEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hero: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logo: Option<String>,
}

pub fn art_file() -> PathBuf {
    config_dir().join("art.toml")
}

pub fn load_art_file() -> BTreeMap<String, ArtEntry> {
    std::fs::read_to_string(art_file())
        .ok()
        .and_then(|t| toml::from_str(&t).ok())
        .unwrap_or_default()
}

/// Lowercase ASCII letters and digits only, accents folded ("Pokémon" -> "pokemon").
pub fn norm(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'é' | 'è' | 'ê' | 'É' => 'e',
            'á' | 'à' | 'â' => 'a',
            'ó' | 'ö' | 'ô' => 'o',
            'í' => 'i',
            'ú' | 'ü' => 'u',
            c => c,
        })
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn pct(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn get_bytes(url: &str, key: Option<&str>) -> Result<Vec<u8>, String> {
    let mut req = ureq::get(url).timeout(std::time::Duration::from_secs(30));
    if let Some(k) = key {
        req = req.set("Authorization", &format!("Bearer {k}"));
    }
    let resp = req.call().map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    resp.into_reader()
        .take(40 * 1024 * 1024)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    Ok(buf)
}

fn get_json(url: &str, key: &str) -> Result<serde_json::Value, String> {
    let b = get_bytes(url, Some(key))?;
    serde_json::from_slice(&b).map_err(|e| e.to_string())
}

/// Downloads an image and keeps it only if it is a real PNG, APNG or JPEG (checked by
/// content) that decodes. The original bytes are saved, so APNGs stay animated.
fn save_image(url: &str, dir: &Path, stem: &str) -> Result<PathBuf, String> {
    let bytes = get_bytes(url, None)?;
    let kind = crate::addgame::image_kind(&bytes).ok_or("not a PNG, APNG or JPEG file; refused")?;
    image::load_from_memory(&bytes).map_err(|e| format!("not a valid image ({e})"))?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{stem}.{}", if kind == "jpg" { "jpg" } else { "png" }));
    write_atomic(&path, &bytes).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Online artwork for one game as candidates the user chooses from (nothing is saved here).
/// Only PNG/APNG/JPEG files are returned. Call only after the user agreed to go online.
pub fn online_candidates(g: &Game) -> Vec<crate::addgame::ArtCand> {
    let mut urls: Vec<(String, String)> = Vec::new();
    let is_hack = g.kind.as_deref() == Some("hack") || g.patch.is_some();
    if let (Some(repo), false) = (libretro_repo(&g.system), is_hack) {
        if let Some(name) = match_boxart(&g.title, &libretro_index(repo)) {
            urls.push((
                format!("Box art: {name}"),
                format!("https://raw.githubusercontent.com/libretro-thumbnails/{repo}/master/Named_Boxarts/{}.png", pct(&name)),
            ));
        }
    }
    let key = std::env::var("STEAMGRIDDB_API_KEY")
        .ok()
        .or_else(|| std::fs::read_to_string(config_dir().join("steamgriddb-key.txt")).ok().map(|s| s.trim().to_string()))
        .filter(|k| !k.is_empty());
    if let Some(key) = key {
        let s = Sgdb { key };
        if let Ok(Some((id, name))) = s.find(&g.title) {
            for (kind, q, label) in [
                ("grids", "dimensions=600x900&types=static", "cover"),
                ("heroes", "types=static", "background"),
                ("logos", "types=static", "logo"),
            ] {
                if let Some(u) = s.first(kind, id, q) {
                    urls.push((format!("SteamGridDB {label}: {name}"), u));
                }
            }
        }
    }
    urls.into_iter()
        .filter_map(|(label, url)| {
            let b = get_bytes(&url, None).ok()?;
            crate::addgame::image_kind(&b)?;
            crate::addgame::art_candidate(label, b)
        })
        .collect()
}

/// The game's folder in the art directory: an existing folder whose name matches the
/// title (ignoring accents and punctuation), otherwise a new one named after the title.
fn game_dir(art_dir: &Path, title: &str) -> PathBuf {
    if let Ok(rd) = std::fs::read_dir(art_dir) {
        for e in rd.flatten() {
            if e.path().is_dir() && norm(&e.file_name().to_string_lossy()) == norm(title) {
                return e.path();
            }
        }
    }
    let safe: String = title.chars().map(|c| if "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    art_dir.join(safe)
}

fn libretro_repo(system: &str) -> Option<&'static str> {
    Some(match system {
        "nds" => "Nintendo_-_Nintendo_DS",
        "gba" => "Nintendo_-_Game_Boy_Advance",
        "gbc" => "Nintendo_-_Game_Boy_Color",
        "gb" => "Nintendo_-_Game_Boy",
        "3ds" => "Nintendo_-_Nintendo_3DS",
        _ => return None,
    })
}

/// Box art file names in a libretro-thumbnails repo (cached for a week).
fn libretro_index(repo: &str) -> Vec<String> {
    let cache = crate::config::home().join(".cache/lantern").join(format!("{repo}.txt"));
    let fresh = std::fs::metadata(&cache)
        .and_then(|m| m.modified())
        .map(|t| t.elapsed().map(|e| e.as_secs() < 7 * 86400).unwrap_or(false))
        .unwrap_or(false);
    if !fresh {
        let url = format!("https://api.github.com/repos/libretro-thumbnails/{repo}/git/trees/master?recursive=1");
        if let Ok(v) = get_bytes(&url, None).and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).map_err(|e| e.to_string())) {
            let names: Vec<String> = v["tree"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|e| e["path"].as_str())
                        .filter_map(|p| p.strip_prefix("Named_Boxarts/").and_then(|n| n.strip_suffix(".png")))
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default();
            if !names.is_empty() {
                let _ = std::fs::create_dir_all(cache.parent().unwrap());
                let _ = std::fs::write(&cache, names.join("\n"));
            }
        }
    }
    std::fs::read_to_string(&cache).map(|t| t.lines().map(String::from).collect()).unwrap_or_default()
}

/// Best No-Intro box art name for a title: every title word present, USA preferred,
/// no demos/kiosk/beta, then the shortest name.
fn match_boxart(title: &str, names: &[String]) -> Option<String> {
    let words: Vec<String> = title
        .split(|c: char| !c.is_alphanumeric())
        .map(norm)
        .filter(|w| !w.is_empty() && w != "pokemon")
        .collect();
    let mut best: Option<(i32, usize, &String)> = None;
    for n in names {
        let base = n.split(" (").next().unwrap_or(n);
        let nb = norm(base);
        if !nb.starts_with("pokemon") || !words.iter().all(|w| nb.contains(w.as_str())) {
            continue;
        }
        // Extra words in the base name (e.g. "Black Version 2" vs "Black Version") lose.
        let extra = nb.len() as i32 - words.iter().map(|w| w.len() as i32).sum::<i32>() - "pokemonversion".len() as i32;
        let low = n.to_lowercase();
        if ["demo", "kiosk", "beta", "proto", "sample"].iter().any(|b| low.contains(b)) {
            continue;
        }
        let score = extra.abs() * 10 + if low.contains("(usa") { 0 } else { 5 };
        if best.map(|b| (score, n.len()) < (b.0, b.1)).unwrap_or(true) {
            best = Some((score, n.len(), n));
        }
    }
    best.map(|b| b.2.clone())
}

struct Sgdb {
    key: String,
}

impl Sgdb {
    /// SteamGridDB game id whose name matches the title.
    fn find(&self, title: &str) -> Result<Option<(u64, String)>, String> {
        let v = get_json(
            &format!("https://www.steamgriddb.com/api/v2/search/autocomplete/{}", pct(title)),
            &self.key,
        )?;
        let want = norm(title);
        let hits: Vec<(u64, String)> = v["data"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|g| Some((g["id"].as_u64()?, g["name"].as_str()?.to_string())))
                    .collect()
            })
            .unwrap_or_default();
        Ok(hits.into_iter().find(|(_, n)| norm(n) == want))
    }

    fn first(&self, kind: &str, id: u64, query: &str) -> Option<String> {
        let v = get_json(
            &format!("https://www.steamgriddb.com/api/v2/{kind}/game/{id}?{query}"),
            &self.key,
        )
        .ok()?;
        v["data"].as_array()?.iter().find_map(|x| x["url"].as_str().map(String::from))
    }
}

pub fn fetch(lib: &Library) -> Result<(), String> {
    let art_dir = expand(&lib.art_dir);
    std::fs::create_dir_all(&art_dir).map_err(|e| e.to_string())?;
    let key = std::env::var("STEAMGRIDDB_API_KEY").ok().or_else(|| {
        std::fs::read_to_string(config_dir().join("steamgriddb-key.txt"))
            .ok()
            .map(|s| s.trim().to_string())
    });
    let sgdb = key.filter(|k| !k.is_empty()).map(|key| Sgdb { key });
    if sgdb.is_none() {
        println!(
            "No SteamGridDB key found, so only box art for official ROMs can be fetched.\n\
             Get a free key at https://www.steamgriddb.com/profile/preferences/api and save it in\n  {}\n",
            config_dir().join("steamgriddb-key.txt").display()
        );
    }
    let mut store = load_art_file();
    for g in &lib.games {
        fetch_game(g, &art_dir, sgdb.as_ref(), &mut store);
    }
    let text = toml::to_string(&store).map_err(|e| e.to_string())?;
    write_atomic(&art_file(), text.as_bytes()).map_err(|e| e.to_string())?;
    println!("\nSaved to {}", art_file().display());
    Ok(())
}

fn fetch_game(g: &Game, art_dir: &Path, sgdb: Option<&Sgdb>, store: &mut BTreeMap<String, ArtEntry>) {
    let have = store.get(&g.title).cloned().unwrap_or_default();
    let need_cover = g.cover.is_none() && have.cover.is_none();
    let need_hero = g.hero.is_none() && have.hero.is_none();
    let need_logo = g.logo.is_none() && have.logo.is_none();
    if !(need_cover || need_hero || need_logo) {
        println!("{}: all art set", g.title);
        return;
    }
    let dir = game_dir(art_dir, &g.title);
    let mut got = have.clone();
    let mut notes = Vec::new();
    let keep = |r: Result<PathBuf, String>, slot: &mut Option<String>, what: &str, notes: &mut Vec<String>| match r {
        Ok(p) => {
            *slot = Some(p.to_string_lossy().into_owned());
            notes.push(format!("{what} ✓"));
        }
        Err(e) => notes.push(format!("{what} failed: {e}")),
    };

    if let Some(s) = sgdb {
        match s.find(&g.title) {
            Ok(Some((id, name))) => {
                notes.push(format!("SteamGridDB: {name}"));
                if need_cover {
                    match s.first("grids", id, "dimensions=600x900&types=static") {
                        Some(u) => keep(save_image(&u, &dir, "steamgriddb-cover"), &mut got.cover, "cover", &mut notes),
                        None => notes.push("no cover".into()),
                    }
                }
                if need_hero {
                    match s.first("heroes", id, "types=static") {
                        Some(u) => keep(save_image(&u, &dir, "steamgriddb-hero"), &mut got.hero, "hero", &mut notes),
                        None => notes.push("no hero".into()),
                    }
                }
                if need_logo {
                    match s.first("logos", id, "types=static") {
                        Some(u) => keep(save_image(&u, &dir, "steamgriddb-logo"), &mut got.logo, "logo", &mut notes),
                        None => notes.push("no logo".into()),
                    }
                }
            }
            Ok(None) => notes.push("not on SteamGridDB under this exact title".into()),
            Err(e) => notes.push(format!("SteamGridDB error: {e}")),
        }
    }

    // Official ROMs: No-Intro box art from libretro-thumbnails. Never for hacks.
    let is_hack = g.kind.as_deref() == Some("hack") || g.patch.is_some() || g.path.contains("patched");
    if got.cover.is_none() && g.cover.is_none() && !is_hack {
        if let Some(repo) = libretro_repo(&g.system) {
            let stem = Path::new(&g.path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let file: String = stem.chars().map(|c| if "&*/:`<>?\\|\"".contains(c) { '_' } else { c }).collect();
            let url = format!(
                "https://raw.githubusercontent.com/libretro-thumbnails/{repo}/master/Named_Boxarts/{}.png",
                pct(&file)
            );
            let first = save_image(&url, &dir, "boxart");
            let result = first.or_else(|_| {
                let name = match_boxart(&g.title, &libretro_index(repo)).ok_or("no match")?;
                let url = format!(
                    "https://raw.githubusercontent.com/libretro-thumbnails/{repo}/master/Named_Boxarts/{}.png",
                    pct(&name)
                );
                notes.push(format!("matched “{name}”"));
                save_image(&url, &dir, "boxart")
            });
            match result {
                Ok(p) => {
                    got.cover = Some(p.to_string_lossy().into_owned());
                    notes.push("box art (libretro-thumbnails) ✓".into());
                }
                Err(_) => notes.push("no matching box art found".into()),
            }
        }
    }

    if notes.is_empty() {
        notes.push("needs a SteamGridDB key".into());
    }
    println!("{}: {}", g.title, notes.join(", "));
    if got.cover.is_some() || got.hero.is_some() || got.logo.is_some() {
        store.insert(g.title.clone(), got);
    }
}
