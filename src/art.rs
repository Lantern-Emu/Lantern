//! `lantern --fetch-art`: fills in missing cover / hero / logo art.
//!
//! Sources, in order:
//!  1. SteamGridDB (needs a free API key in STEAMGRIDDB_API_KEY or
//!     ~/.config/lantern/steamgriddb-key.txt) — covers, heroes and logos, including fan games.
//!  2. TheGamesDB (needs a free API key in THEGAMESDB_API_KEY or
//!     ~/.config/lantern/thegamesdb-key.txt) — box art, fan art and clear logos for
//!     console games (not fan games), searched by title on the game's console.
//!  3. libretro-thumbnails on GitHub (no key) — box art for official ROMs, matched by
//!     the ROM's No-Intro file name.
//!
//! Add Game's "Search the internet" also looks in the Bulbagarden Archives (no key):
//! box art of the official Pokémon games, every region.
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

fn key_from(env: &str, file: &str) -> Option<String> {
    std::env::var(env)
        .ok()
        .or_else(|| std::fs::read_to_string(config_dir().join(file)).ok())
        .map(|s| s.trim().to_string())
        .filter(|k| !k.is_empty())
}

/// TheGamesDB's platform id for a Lantern system (None: not a console it lists).
fn tgdb_platform(system: &str) -> Option<u32> {
    Some(match system {
        "gb" => 4,
        "gbc" => 41,
        "gba" => 5,
        "nds" => 8,
        "3ds" => 4912,
        _ => return None,
    })
}

/// A library title as TheGamesDB would list it: without the release tag fan games and
/// hacks carry in their file names ("monomyth v1 2" → "monomyth", "Pokémon Blaze Black
/// (Full v3.1)" → "Pokémon Blaze Black", "Axon Beta 3.07" → "Axon"). A plain number
/// that's part of the name stays ("Pokémon Black 2").
fn tgdb_name(title: &str) -> String {
    let words: Vec<&str> = title.split_whitespace().collect();
    let is_tag = |w: &str| {
        let l = w.to_lowercase();
        let l = l.trim_start_matches(['(', '[']);
        l.starts_with('v') && l[1..].chars().next().is_some_and(|c| c.is_ascii_digit())
            || ["beta", "alpha", "demo", "full", "eng", "english", "patched"].contains(&l.trim_end_matches([')', ']']))
            || w.starts_with('(')
            || w.starts_with('[')
            || l.contains('.') && l.chars().any(|c| c.is_ascii_digit())
    };
    let cut = words.iter().position(|w| is_tag(w)).unwrap_or(words.len()).max(1);
    words[..cut].join(" ")
}

/// The games in a TheGamesDB search result whose title is this one, ignoring accents,
/// punctuation and the word "Version" ("Pokémon FireRed" is "Pokémon FireRed Version").
/// Nothing looser: searches return many ROM hacks with similar names ("Pokemon Platinum
/// Fusion"), and a wrong cover is worse than none. A game can be listed more than once
/// (separate releases); all of them are returned, in the order TheGamesDB gives.
fn tgdb_pick(v: &serde_json::Value, title: &str) -> Vec<(u64, String)> {
    let core = |s: &str| {
        let n = norm(s).replace("version", "");
        n.strip_prefix("pokemon").map(String::from).unwrap_or(n)
    };
    let want = core(&tgdb_name(title));
    v["data"]["games"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|g| Some((g["id"].as_u64()?, g["game_title"].as_str()?.to_string())))
                .filter(|(_, n)| core(n) == want)
                .collect()
        })
        .unwrap_or_default()
}

/// (front box art, fan art, clear logo) URLs from TheGamesDB's image list for a game.
fn tgdb_images(v: &serde_json::Value, id: u64) -> (Option<String>, Option<String>, Option<String>) {
    let base = v["data"]["base_url"]["original"].as_str().unwrap_or("https://cdn.thegamesdb.net/images/original/");
    let list = v["data"]["images"][id.to_string()].as_array().cloned().unwrap_or_default();
    let find = |kind: &str, side: Option<&str>| {
        list.iter()
            .find(|i| i["type"].as_str() == Some(kind) && side.is_none_or(|s| i["side"].as_str() == Some(s)))
            .and_then(|i| i["filename"].as_str())
            .map(|f| format!("{base}{f}"))
    };
    (find("boxart", Some("front")), find("fanart", None), find("clearlogo", None))
}

/// Every image TheGamesDB lists for a game, as (what it is, URL): box art front and
/// back, fan art, clear logos, banners, title screens and screenshots.
fn tgdb_all(v: &serde_json::Value, id: u64) -> Vec<(String, String)> {
    let base = v["data"]["base_url"]["original"].as_str().unwrap_or("https://cdn.thegamesdb.net/images/original/");
    v["data"]["images"][id.to_string()]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|i| {
                    let f = i["filename"].as_str()?;
                    let what = match (i["type"].as_str()?, i["side"].as_str()) {
                        ("boxart", Some("back")) => "box art (back)",
                        ("boxart", _) => "box art",
                        ("fanart", _) => "fan art",
                        ("clearlogo", _) => "logo",
                        ("banner", _) => "banner",
                        ("titlescreen", _) => "title screen",
                        ("screenshot", _) => "screenshot",
                        _ => return None,
                    };
                    Some((what.to_string(), format!("{base}{f}")))
                })
                .collect()
        })
        .unwrap_or_default()
}

struct Tgdb {
    key: String,
}

impl Tgdb {
    fn get() -> Option<Tgdb> {
        key_from("THEGAMESDB_API_KEY", "thegamesdb-key.txt").map(|key| Tgdb { key })
    }

    fn json(&self, url: &str) -> Result<serde_json::Value, String> {
        let b = get_bytes(url, None)?;
        serde_json::from_slice(&b).map_err(|e| e.to_string())
    }

    /// The game on TheGamesDB for this title and Lantern system, with its (cover, hero,
    /// logo) URLs: the first exact match that has front box art, else the first one.
    fn find(&self, title: &str, system: &str) -> Result<Option<(u64, String, (Option<String>, Option<String>, Option<String>))>, String> {
        let Some(platform) = tgdb_platform(system) else { return Ok(None) };
        // TheGamesDB's search is literal: "Pokémon Black 2" only finds "Pokémon Black
        // Version 2" when asked that way, so a title ending in a number gets a second try.
        let name = tgdb_name(title);
        let mut asks = vec![name.clone()];
        if let Some((head, last)) = name.rsplit_once(' ') {
            if last.chars().all(|c| c.is_ascii_digit()) && !head.to_lowercase().ends_with("version") {
                asks.push(format!("{head} Version {last}"));
            }
        }
        let mut hits = Vec::new();
        for ask in asks {
            let v = self.json(&format!(
                "https://api.thegamesdb.net/v1/Games/ByGameName?apikey={}&name={}&filter%5Bplatform%5D={platform}",
                pct(&self.key),
                pct(&ask)
            ))?;
            if let Some(e) = v["status"].as_str().filter(|_| v["code"].as_u64() != Some(200)) {
                return Err(e.to_string());
            }
            hits = tgdb_pick(&v, title);
            if !hits.is_empty() {
                break;
            }
        }
        let mut first = None;
        for (id, name) in hits.into_iter().take(3) {
            let imgs = self.images(id);
            if imgs.0.is_some() {
                return Ok(Some((id, name, imgs)));
            }
            first.get_or_insert((id, name, imgs));
        }
        Ok(first)
    }

    /// Every image of every kind for a game (for the online search's picker).
    fn all_images(&self, id: u64) -> Vec<(String, String)> {
        self.json(&format!(
            "https://api.thegamesdb.net/v1/Games/Images?apikey={}&games_id={id}&filter%5Btype%5D=boxart%2Cfanart%2Cclearlogo%2Cbanner%2Ctitlescreen%2Cscreenshot",
            pct(&self.key)
        ))
        .map(|v| tgdb_all(&v, id))
        .unwrap_or_default()
    }

    fn images(&self, id: u64) -> (Option<String>, Option<String>, Option<String>) {
        self.json(&format!(
            "https://api.thegamesdb.net/v1/Games/Images?apikey={}&games_id={id}&filter%5Btype%5D=boxart%2Cfanart%2Cclearlogo",
            pct(&self.key)
        ))
        .map(|v| tgdb_images(&v, id))
        .unwrap_or_default()
    }
}

/// Sent to the Bulbagarden Archives, which ask API clients to say what they are.
const USER_AGENT: &str = "Lantern-game-launcher/0.1 (open-source emulator front end)";

/// Box art of a Pokémon game from the Bulbagarden Archives (no key): files named
/// "<game> <region> boxart" ("File:Black 2 EN boxart.png"), English first. Only that
/// exact name counts, so a search for FireRed never returns LeafGreen's box or other
/// files that merely mention box art. Returns (label, image URL).
fn bulbagarden(title: &str) -> Vec<(String, String)> {
    let name = tgdb_name(title);
    let name = name.trim_start_matches("Pokémon ").trim_start_matches("Pokemon ").replace(" Version", "");
    if name.is_empty() {
        return Vec::new();
    }
    let url = format!(
        "https://archives.bulbagarden.net/w/api.php?action=query&format=json&formatversion=2&generator=search&gsrnamespace=6&gsrlimit=20&prop=imageinfo&iiprop=url&gsrsearch={}",
        pct(&format!("{name} boxart"))
    );
    let Ok(resp) = ureq::get(&url).set("User-Agent", USER_AGENT).timeout(std::time::Duration::from_secs(20)).call() else { return Vec::new() };
    let Ok(v) = resp.into_json::<serde_json::Value>() else { return Vec::new() };
    let prefix = format!("file:{} ", name.to_lowercase());
    let mut found: Vec<(u8, String, String)> = v["query"]["pages"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|p| {
                    let t = p["title"].as_str()?;
                    let low = t.to_lowercase();
                    let region = low.strip_prefix(&prefix)?.strip_suffix(" boxart.png").or_else(|| low.strip_prefix(&prefix)?.strip_suffix(" boxart.jpg"))?;
                    // A region code, nothing else ("EN", "JP", "EU"…), so other editions
                    // and similarly named games are left out.
                    if region.len() > 3 || !region.chars().all(|c| c.is_ascii_alphabetic()) {
                        return None;
                    }
                    let rank = match region {
                        "en" => 0,
                        "us" | "uk" | "eu" => 1,
                        _ => 2,
                    };
                    Some((rank, region.to_uppercase(), p["imageinfo"][0]["url"].as_str()?.to_string()))
                })
                .collect()
        })
        .unwrap_or_default();
    found.sort();
    found.into_iter().take(PER_KIND).map(|(_, r, u)| (format!("Bulbagarden box art ({r}): {name}"), u)).collect()
}

/// How many of each kind of image the online search takes from one source, and in all.
const PER_KIND: usize = 8;
const MOST: usize = 64;

/// Online artwork for one game as candidates the user chooses from (nothing is saved here):
/// several of every kind each source has. Only PNG/APNG/JPEG files are returned. Call
/// only after the user agreed to go online. Downloads run 8 at a time.
pub fn online_candidates(g: &Game) -> Vec<crate::addgame::ArtCand> {
    let mut urls: Vec<(String, String)> = Vec::new();
    let is_hack = g.kind.as_deref() == Some("hack") || g.patch.is_some();
    if let (Some(repo), false) = (libretro_repo(&g.system), is_hack) {
        if let Some(name) = match_boxart(&g.title, &libretro_index(repo)) {
            for (dir, what) in [("Named_Boxarts", "box art"), ("Named_Titles", "title screen"), ("Named_Snaps", "screenshot")] {
                urls.push((
                    format!("libretro {what}: {name}"),
                    format!("https://raw.githubusercontent.com/libretro-thumbnails/{repo}/master/{dir}/{}.png", pct(&name)),
                ));
            }
        }
    }
    if crate::game_kind(g) == "official" {
        urls.extend(bulbagarden(&g.title));
    }
    if let Some(key) = key_from("STEAMGRIDDB_API_KEY", "steamgriddb-key.txt") {
        let s = Sgdb { key };
        if let Ok(Some((id, name))) = s.find(&g.title) {
            for (kind, q, label) in [
                ("grids", "dimensions=600x900&types=static", "cover"),
                ("heroes", "types=static", "background"),
                ("logos", "types=static", "logo"),
                ("grids", "dimensions=920x430,460x215&types=static", "banner"),
            ] {
                for (k, u) in s.some(kind, id, q, PER_KIND).into_iter().enumerate() {
                    urls.push((format!("SteamGridDB {label} {}: {name}", k + 1), u));
                }
            }
        }
    }
    if let Some(t) = Tgdb::get() {
        if let Ok(Some((id, name, _))) = t.find(&g.title, &g.system) {
            let mut count: std::collections::HashMap<String, usize> = Default::default();
            for (what, u) in t.all_images(id) {
                let n = count.entry(what.clone()).or_default();
                *n += 1;
                if *n <= PER_KIND {
                    urls.push((format!("TheGamesDB {what} {n}: {name}"), u));
                }
            }
        }
    }
    urls.truncate(MOST);
    // Download 8 at a time, keeping the order above.
    let mut out: Vec<Option<crate::addgame::ArtCand>> = Vec::new();
    for chunk in urls.chunks(8) {
        let got: Vec<Option<crate::addgame::ArtCand>> = std::thread::scope(|sc| {
            let hs: Vec<_> = chunk
                .iter()
                .map(|(label, url)| {
                    sc.spawn(move || {
                        let b = get_bytes(url, None).ok()?;
                        crate::addgame::image_kind(&b)?;
                        crate::addgame::art_candidate(label.clone(), b)
                    })
                })
                .collect();
            hs.into_iter().map(|h| h.join().ok().flatten()).collect()
        });
        out.extend(got);
    }
    out.into_iter().flatten().collect()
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

    /// Up to `n` image URLs of one kind for a game.
    fn some(&self, kind: &str, id: u64, query: &str, n: usize) -> Vec<String> {
        get_json(&format!("https://www.steamgriddb.com/api/v2/{kind}/game/{id}?{query}"), &self.key)
            .ok()
            .and_then(|v| v["data"].as_array().map(|a| a.iter().filter_map(|x| x["url"].as_str().map(String::from)).take(n).collect()))
            .unwrap_or_default()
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
    let tgdb = Tgdb::get();
    if tgdb.is_none() {
        println!(
            "No TheGamesDB key found (optional). Request a free API key from TheGamesDB (https://thegamesdb.net)\n\
             and save it in\n  {}\n",
            config_dir().join("thegamesdb-key.txt").display()
        );
    }
    let mut store = load_art_file();
    for g in &lib.games {
        fetch_game(g, &art_dir, sgdb.as_ref(), tgdb.as_ref(), &mut store);
    }
    let text = toml::to_string(&store).map_err(|e| e.to_string())?;
    write_atomic(&art_file(), text.as_bytes()).map_err(|e| e.to_string())?;
    println!("\nSaved to {}", art_file().display());
    Ok(())
}

fn fetch_game(g: &Game, art_dir: &Path, sgdb: Option<&Sgdb>, tgdb: Option<&Tgdb>, store: &mut BTreeMap<String, ArtEntry>) {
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

    // TheGamesDB: whatever is still missing, for console games.
    if let Some(t) = tgdb.filter(|_| got.cover.is_none() && need_cover || got.hero.is_none() && need_hero || got.logo.is_none() && need_logo) {
        match t.find(&g.title, &g.system) {
            Ok(Some((_, name, (cover, hero, logo)))) => {
                notes.push(format!("TheGamesDB: {name}"));
                for (url, slot, stem, what, need) in [
                    (cover, &mut got.cover, "thegamesdb-cover", "cover", need_cover),
                    (hero, &mut got.hero, "thegamesdb-hero", "hero", need_hero),
                    (logo, &mut got.logo, "thegamesdb-logo", "logo", need_logo),
                ] {
                    if need && slot.is_none() {
                        match url {
                            Some(u) => keep(save_image(&u, &dir, stem), slot, what, &mut notes),
                            None => notes.push(format!("no {what} on TheGamesDB")),
                        }
                    }
                }
            }
            Ok(None) => {
                if tgdb_platform(&g.system).is_some() {
                    notes.push("not found on TheGamesDB".into())
                }
            }
            Err(e) => notes.push(format!("TheGamesDB error: {e}")),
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
        notes.push("needs a SteamGridDB or TheGamesDB key".into());
    }
    println!("{}: {}", g.title, notes.join(", "));
    if got.cover.is_some() || got.hero.is_some() || got.logo.is_some() {
        store.insert(g.title.clone(), got);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tgdb_picks_the_plain_title_and_its_images() {
        let search = serde_json::json!({"code": 200, "data": {"count": 5, "games": [
            {"id": 10, "game_title": "Pokemon Platinum Fusion", "platform": 8},
            {"id": 11, "game_title": "Pokémon FireRed Version (Demo)", "platform": 5},
            {"id": 12, "game_title": "Pokémon FireRed Version", "platform": 5},
            {"id": 13, "game_title": "Pokemon - FireRed Extended", "platform": 5},
            {"id": 14, "game_title": "Pokémon Platinum Version", "platform": 8},
            {"id": 15, "game_title": "Pokémon Platinum Version", "platform": 8}
        ]}});
        assert_eq!(tgdb_pick(&search, "Pokémon FireRed"), vec![(12, "Pokémon FireRed Version".to_string())]);
        // A similar hack name never wins; both listings of the real game come back.
        assert_eq!(tgdb_pick(&search, "Pokémon Platinum").iter().map(|g| g.0).collect::<Vec<_>>(), vec![14, 15]);
        assert!(tgdb_pick(&search, "Pokémon Emerald").is_empty());

        // Release tags come off; a leading "Pokémon" is optional on either side.
        assert_eq!(tgdb_name("monomyth v1 2"), "monomyth");
        assert_eq!(tgdb_name("Pokémon Blaze Black (Full v3.1)"), "Pokémon Blaze Black");
        assert_eq!(tgdb_name("Axon Beta 3.07"), "Axon");
        assert_eq!(tgdb_name("Pokémon Black 2"), "Pokémon Black 2");
        assert_eq!(tgdb_name("Pokémon Unbound"), "Pokémon Unbound");
        let mono = serde_json::json!({"data": {"games": [{"id": 144407, "game_title": "Pokémon Monomyth"}]}});
        assert_eq!(tgdb_pick(&mono, "monomyth v1 2").len(), 1);

        let images = serde_json::json!({"code": 200, "data": {
            "base_url": {"original": "https://cdn.example/original/"},
            "images": {"12": [
                {"type": "boxart", "side": "back", "filename": "boxart/back/12-1.jpg"},
                {"type": "boxart", "side": "front", "filename": "boxart/front/12-1.jpg"},
                {"type": "clearlogo", "filename": "clearlogo/12.png"}
            ]}
        }});
        let (cover, hero, logo) = tgdb_images(&images, 12);
        assert_eq!(cover.as_deref(), Some("https://cdn.example/original/boxart/front/12-1.jpg"));
        assert_eq!(hero, None);
        assert_eq!(logo.as_deref(), Some("https://cdn.example/original/clearlogo/12.png"));
    }

    /// Live check against TheGamesDB with the key in ~/.config/lantern (skipped unless
    /// run with --ignored): which entry each title picks, and which images it has.
    #[test]
    #[ignore]
    fn tgdb_live() {
        let t = Tgdb::get().expect("no TheGamesDB key saved");
        for (title, system) in [
            ("Pokémon FireRed", "gba"),
            ("Pokémon Platinum", "nds"),
            ("Pokémon HeartGold", "nds"),
            ("Pokémon Black", "nds"),
            ("Pokémon Black 2", "nds"),
            ("Pokémon X", "3ds"),
            ("Pokémon Ultra Sun", "3ds"),
            ("Pokémon Unbound", "gba"),
            ("monomyth v1 2", "gba"),
            ("Pokémon Blaze Black", "nds"),
        ] {
            match t.find(title, system) {
                Ok(Some((id, name, (c, h, l)))) => println!("{title}: #{id} {name} cover={} hero={} logo={}", c.is_some(), h.is_some(), l.is_some()),
                Ok(None) => println!("{title}: no exact match"),
                Err(e) => println!("{title}: error {e}"),
            }
        }
    }

    /// Live check of Add Game's "Search the internet" (skipped unless run with
    /// --ignored): the candidates it offers for one game, by source.
    #[test]
    #[ignore]
    fn bulbagarden_live() {
        for t in ["Pokémon FireRed", "Pokémon Platinum", "Pokémon Black 2", "Pokémon Ultra Sun", "Pokémon Unbound"] {
            let found = bulbagarden(t);
            println!("{t}: {:?}", found.iter().map(|f| f.0.clone()).collect::<Vec<_>>());
        }
    }

    #[test]
    #[ignore]
    fn online_search_live() {
        let g = Game {
            title: "Pokémon Black 2".into(),
            system: "nds".into(),
            path: "/nonexistent/black2.nds".into(),
            kind: Some("official".into()),
            ..Default::default()
        };
        let t0 = std::time::Instant::now();
        let cands = online_candidates(&g);
        for c in &cands {
            println!("candidate: {} ({}x{}, {})", c.label, c.w, c.h, c.role);
        }
        println!("{} candidates in {:.1}s", cands.len(), t0.elapsed().as_secs_f32());
    }
}
