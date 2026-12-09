//! Dex facts for the Bank's Dex screen.
//!
//! - Each game's own Dex is read from the game itself, never bundled: species names,
//!   base stats, types, level-up moves, move data (type, category, power, accuracy, PP),
//!   Dex entries and where each species is found. GBA (Ruby / Sapphire / Emerald /
//!   FireRed / LeafGreen and hacks such as Unbound, monomyth (its own species order)
//!   and pokeemerald-expansion hacks such as Lazarus: the tables are found by their
//!   shapes), Gen 4 and Gen 5 DS games and hacks (their archives), 3DS games and hacks
//!   (their RomFS archives), and Pokémon Essentials fan games (PBS/pokemon*.txt,
//!   moves*.txt, encounters.txt). A hack Lantern can't read gets its base game's species. Each game is read once in
//!   the background and cached in ~/.local/share/lantern/dex/ (re-read when it changes),
//!   so a newly added game fills in by itself.
//! - Where each species is found in the official games comes from the built-in
//!   encounter table (data/encounters.tsv), base stats from the built-in species table
//!   (#1–#807), and type matchups from the type chart (Gen 6 onward).

use crate::bank::dex::ident;
use crate::config::{data_dir, expand, Game, Library};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

// ---- what's read from each game ----------------------------------------------------

/// Key of a species in a game's dex: its National Dex number when it's an official
/// Pokémon, else FAKEMON + its index in the game (fan games' and hacks' own species).
pub const FAKEMON: u32 = 10_000;

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Species {
    pub name: String,
    #[serde(default)]
    pub entry: Option<String>,
    /// HP, Attack, Defense, Sp. Atk, Sp. Def, Speed.
    #[serde(default)]
    pub stats: Option<[u8; 6]>,
    /// As Lantern numbers types (0 Normal … 17 Fairy).
    #[serde(default)]
    pub types: Option<(u8, u8)>,
    /// Level-up moves: (level, move name).
    #[serde(default)]
    pub learnset: Vec<(u8, String)>,
    /// Places it's found in this game.
    #[serde(default)]
    pub places: Vec<String>,
    /// Alternate forms the game has (megas, regional forms…), read from its own data.
    #[serde(default)]
    pub forms: Vec<Form>,
}

/// One of a species' alternate forms in a game.
#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Form {
    /// The game's form number (its sprites are numbered by it).
    pub index: u16,
    /// As the game names it ("Alolan", "Mega Charizard X", "Aevian Form").
    pub name: String,
    #[serde(default)]
    pub entry: Option<String>,
    #[serde(default)]
    pub stats: Option<[u8; 6]>,
    #[serde(default)]
    pub types: Option<(u8, u8)>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Move {
    #[serde(default)]
    pub ty: Option<u8>,
    #[serde(default)]
    pub power: u8,
    #[serde(default)]
    pub acc: u8,
    #[serde(default)]
    pub pp: u8,
    /// 0 physical, 1 special, 2 status.
    #[serde(default)]
    pub cat: Option<u8>,
}

/// Everything Lantern could read from one game.
#[derive(Serialize, Deserialize, Default, Clone)]
pub struct GameDex {
    pub title: String,
    /// The library shelf: "official", "hack" or "fan".
    pub kind: String,
    pub species: BTreeMap<u32, Species>,
    /// Move data by move name.
    pub moves: HashMap<String, Move>,
    /// Where this game disagrees with the official facts (see `disagreement`); such a
    /// game has only its own Dex and is never counted in the main one.
    #[serde(skip)]
    pub differs: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Cached {
    stamp: String,
    dex: GameDex,
}

fn store() -> &'static Mutex<Vec<Arc<GameDex>>> {
    static S: OnceLock<Mutex<Vec<Arc<GameDex>>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(Vec::new()))
}

static RUNNING: AtomicBool = AtomicBool::new(false);
static DONE: AtomicBool = AtomicBool::new(false);

/// Every game read so far, in library order.
pub fn games() -> Vec<Arc<GameDex>> {
    store().lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// May the main Dex draw on this game (its saves, data or sprites)? Official games
/// yes; hacks and fan games only once read and found to agree with the official facts.
pub fn agrees(lib: &Library, title: &str) -> bool {
    match lib.games.iter().find(|g| g.title == title) {
        Some(g) if crate::game_kind(g) == "official" => true,
        Some(_) => games().iter().any(|d| d.title == title && d.differs.is_none()),
        None => false,
    }
}

/// Still reading games?
pub fn reading() -> bool {
    !DONE.load(Ordering::SeqCst)
}

fn cache_path(title: &str) -> PathBuf {
    data_dir().join("dex").join(format!("{}.json", ident(title)))
}

/// The files a game's Dex comes from: the ROM, or an Essentials game's PBS files.
fn source_files(g: &Game) -> Vec<PathBuf> {
    let p = expand(&g.path);
    match g.system.as_str() {
        "gba" | "nds" | "3ds" => vec![p],
        "wine" | "native" => {
            let Some(dir) = p.parent() else { return Vec::new() };
            let mut v: Vec<PathBuf> = std::fs::read_dir(dir.join("PBS")).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| {
                let n = f.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
                n.ends_with(".txt") && (n.starts_with("pokemon") || n.starts_with("moves") || n == "encounters.txt" || n == "map_metadata.txt")
            }).collect();
            v.sort();
            let species_pbs = v.iter().any(|f| f.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with("pokemon")));
            // The compiled data, for games without PBS files (and their places and names).
            const DATA: [&str; 7] = ["messages.dat", "english.dat", "dexdata.dat", "species.dat", "mons.dat", "MapInfos.rxdata", "encounters.dat"];
            v.extend(DATA.iter().map(|f| dir.join("Data").join(f)).filter(|f| f.exists()));
            let species_data = ["dexdata.dat", "species.dat", "mons.dat"].iter().any(|f| dir.join("Data").join(f).exists());
            if species_pbs || species_data { v } else { Vec::new() }
        }
        _ => Vec::new(),
    }
}

fn stamp(files: &[PathBuf]) -> String {
    // The version bumps when the reading changes, so old caches are read again.
    let mut s = String::from("v8");
    for p in files {
        let m = std::fs::metadata(p).ok();
        let size = m.as_ref().map(|m| m.len()).unwrap_or(0);
        let t = m.and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
        s += &format!(" {size}:{t}");
    }
    s
}

/// Title -> source stamp of every game already looked at, so only new or changed games
/// are read again.
fn seen() -> &'static Mutex<HashMap<String, String>> {
    static S: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Reads (or loads from the cache) every game's Dex, in the background. Called
/// again, it reads only games added or changed since, and drops removed ones.
pub fn warm(lib: &Library) {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let games = lib.games.clone();
    std::thread::spawn(move || {
        // Games no longer in the library go.
        {
            let titles: Vec<&str> = games.iter().map(|g| g.title.as_str()).collect();
            store().lock().unwrap_or_else(|e| e.into_inner()).retain(|d| titles.contains(&d.title.as_str()));
            seen().lock().unwrap_or_else(|e| e.into_inner()).retain(|t, _| titles.contains(&t.as_str()));
        }
        for g in &games {
            let files = source_files(g);
            if files.is_empty() {
                continue;
            }
            let st = stamp(&files);
            if seen().lock().unwrap_or_else(|e| e.into_inner()).get(&g.title) == Some(&st) {
                continue;
            }
            DONE.store(false, Ordering::SeqCst);
            let cached = std::fs::read(cache_path(&g.title)).ok().and_then(|b| serde_json::from_slice::<Cached>(&b).ok()).filter(|c| c.stamp == st);
            let mut dex = match cached {
                Some(c) => c.dex,
                None => {
                    // A ROM hack the readers trip over mustn't stop the rest (or leave
                    // the Dex "reading" for good): it reads as empty.
                    let d = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| read_game(g, &files))).ok().flatten().unwrap_or_default();
                    if let Ok(b) = serde_json::to_vec(&Cached { stamp: st.clone(), dex: d.clone() }) {
                        let p = cache_path(&g.title);
                        let _ = std::fs::create_dir_all(p.parent().unwrap());
                        let _ = crate::config::write_atomic(&p, &b);
                    }
                    d
                }
            };
            dex.title = g.title.clone();
            dex.kind = crate::game_kind(g).to_string();
            // A hack or fan game always gets a Dex of its own: one Lantern can't read
            // (compressed, or a layout it doesn't know) takes its base game's.
            if dex.species.is_empty() && dex.kind != "official" {
                dex.species = official_dex(g).map(|d| d.species).unwrap_or_default();
            }
            // Placeholders in species tables (Egg, Black 2's Pokéstar props) aren't
            // species; official games have none of their own, so anything else unmatched
            // in theirs isn't one either.
            dex.species.retain(|&k, s| !(dex.kind == "official" && k >= FAKEMON) && !crate::official::NOT_SPECIES.iter().any(|n| ident(n) == ident(&s.name)));
            dex.differs = if dex.kind == "official" { None } else { disagreement(&dex) };
            {
                let mut store = store().lock().unwrap_or_else(|e| e.into_inner());
                store.retain(|d| d.title != g.title);
                if !dex.species.is_empty() {
                    store.push(Arc::new(dex));
                }
                // Library order.
                store.sort_by_key(|d| games.iter().position(|x| x.title == d.title).unwrap_or(usize::MAX));
            }
            seen().lock().unwrap_or_else(|e| e.into_inner()).insert(g.title.clone(), st);
        }
        DONE.store(true, Ordering::SeqCst);
        RUNNING.store(false, Ordering::SeqCst);
    });
}

/// Where a game's Dex contradicts the official facts, in a few words; None when it
/// agrees. Official means the species list (data/species.tsv) and each species' types
/// and base stats as some official game had them (Gens 3–5, 6 or 7, since Gen 6 retyped
/// some and raised some stats; #808 on are checked by name only). Species of its own,
/// a National Dex number under another name, or changed types or stats all count.
/// Learnsets, entries and places are each game's own and don't.
pub fn disagreement(d: &GameDex) -> Option<String> {
    let dex = crate::bank::dex::dex();
    let own = d.species.keys().filter(|&&k| k >= FAKEMON).count();
    let mut changed: Vec<String> = Vec::new();
    for (&k, s) in d.species.range(..FAKEMON) {
        let official = dex.name(k as u16);
        let renamed = !s.name.trim().is_empty() && dex.official(&s.name) != Some(k as u16);
        let versions = crate::bank::convert::official_versions(k as u16);
        let same_types = |x: (u8, u8), y: (u8, u8)| (x.0 == y.0 && x.1 == y.1) || (x.0 == y.1 && x.1 == y.0);
        let retyped = s.types.is_some_and(|t| !versions.is_empty() && !versions.iter().any(|(v, _)| same_types(*v, t)));
        // Ours are HP Atk Def SpA SpD Spe; the tables' HP Atk Def Spe SpA SpD.
        let later = crate::official::LATER_STATS.iter().filter(|(n, _)| *n as u32 == k).map(|(_, v)| *v);
        let restatted = s.stats.is_some_and(|x| {
            !versions.is_empty() && !versions.iter().any(|(_, v)| *v == [x[0], x[1], x[2], x[5], x[3], x[4]]) && !later.clone().any(|v| v == x)
        });
        if renamed {
            changed.push(format!("#{k} is {}", s.name));
        } else if retyped && restatted {
            changed.push(format!("{official}'s types and stats"));
        } else if retyped {
            changed.push(format!("{official}'s types"));
        } else if restatted {
            changed.push(format!("{official}'s stats"));
        }
    }
    let mut parts = Vec::new();
    if own > 0 {
        parts.push(format!("{own} species of its own"));
    }
    if !changed.is_empty() {
        let more = if changed.len() > 2 { format!(" and {} more", changed.len() - 2) } else { String::new() };
        parts.push(format!("changes {}{more}", changed[..changed.len().min(2)].join(", ")));
    }
    (!parts.is_empty()).then(|| parts.join("; "))
}

fn read_game(g: &Game, files: &[PathBuf]) -> Option<GameDex> {
    let mut d = match g.system.as_str() {
        "gba" => gba_dex(&std::fs::read(&files[0]).ok()?),
        "nds" => nds_dex(&files[0]),
        "3ds" => ctr_dex(&files[0], g.title.to_lowercase().contains("moon")),
        _ => essentials_dex(files).or_else(|| compiled_dex(&expand(&g.path).parent()?.to_path_buf())),
    }?;
    // Where each species is found, from the wild-encounter reader (GBA and Black /
    // White games and hacks, Essentials games).
    if matches!(g.system.as_str(), "gba" | "nds" | "wine" | "native") {
        if let Ok(locs) = crate::routes::offline(g) {
            let by_name = name_index(&d);
            for l in locs {
                for a in &l.areas {
                    let place = if a.name.is_empty() { l.name.to_string() } else { format!("{} {}", l.name, a.name) };
                    for e in &a.encs {
                        let Some(k) = by_name.get(&ident(&e.display_name())).copied() else { continue };
                        if let Some(sp) = d.species.get_mut(&k) {
                            if !sp.places.contains(&place) {
                                sp.places.push(place.clone());
                            }
                        }
                    }
                }
            }
        }
    }
    Some(d)
}

/// Species keys by their name (as `ident` spells it), for matching names to species.
fn name_index(d: &GameDex) -> HashMap<String, u32> {
    let mut m = HashMap::new();
    for (&k, s) in &d.species {
        m.entry(ident(&s.name)).or_insert(k);
    }
    m
}

/// Gives each of a game's species (by its index there) a key: its National Dex number
/// when the name is an official Pokémon's (first one wins), else a fakemon key.
fn keys_for(names: &[String]) -> Vec<Option<u32>> {
    let dex = crate::bank::dex::dex();
    let mut used = std::collections::HashSet::new();
    names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            if !n.chars().any(|c| c.is_alphabetic()) {
                return None;
            }
            // A form of an official one ("Unown B", "Rotom-Wash") isn't a species.
            let first = n.split([' ', '-']).next().unwrap_or(n);
            if first.len() < n.len() && dex.official(n).is_none() && dex.official(first).is_some() {
                return None;
            }
            let k = match dex.official(n) {
                Some(n) if (n as u32) <= crate::bank_ui::DEX_MAX as u32 => n as u32,
                _ => FAKEMON + i as u32,
            };
            used.insert(k).then_some(k)
        })
        .collect()
}

/// Types as the games number them -> Lantern's numbering. Gen 3 / 4 have "???" at 9 and
/// Fire at 10; hacks put Fairy at 9, 18 or 23.
fn type_g34(t: u8) -> Option<u8> {
    match t {
        0..=8 => Some(t),
        9 | 18 | 23 => Some(17),
        10..=17 => Some(t - 1),
        _ => None,
    }
}

fn type_g5(t: u8) -> Option<u8> {
    (t <= 17).then_some(t)
}

fn pair(a: Option<u8>, b: Option<u8>) -> Option<(u8, u8)> {
    let a = a?;
    Some((a, b.unwrap_or(a)))
}

/// One line of text: single spaces, and the older games' shouted names ("BULBASAUR",
/// "POKéMON") in the usual case.
fn tidy(s: &str) -> String {
    s.split_whitespace()
        .map(|w| {
            // The name part only: "CHARIZARD’s" shouts too.
            let core = w.split(['\'', '’']).next().unwrap_or(w);
            let letters: Vec<char> = core.chars().filter(|c| c.is_alphabetic()).collect();
            let shout = letters.len() >= 3 && letters.iter().all(|c| c.is_uppercase() || *c == 'é');
            if !shout {
                return w.to_string();
            }
            let mut first = true;
            w.chars()
                .map(|c| {
                    let out = if first { c.to_string() } else { c.to_lowercase().to_string() };
                    if c.is_alphabetic() {
                        first = false;
                    }
                    out
                })
                .collect()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn u16le(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes([*b.get(o)?, *b.get(o + 1)?]))
}
fn u32le(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes([*b.get(o)?, *b.get(o + 1)?, *b.get(o + 2)?, *b.get(o + 3)?]))
}

// GBA: the dex entry table, found by its shape: Bulbasaur, Ivysaur and Venusaur are all
// "Seed" Pokémon, so their category names sit at an even stride (0x24 in Ruby /
// Sapphire / FireRed / LeafGreen and CFRU hacks, 0x20 in Emerald, larger in
// pokeemerald-expansion's species table), and the description pointer sits at the same
// place in each record. Ruby / Sapphire have a second page after the first.

fn g3_ptr(rom: &[u8], o: usize) -> Option<usize> {
    let v = u32le(rom, o)? as usize;
    (0x0800_0000..0x0800_0000 + rom.len()).contains(&v).then(|| v - 0x0800_0000)
}

/// Gen 3 text with line breaks as spaces; None if it isn't text.
fn g3_text(rom: &[u8], o: usize) -> Option<String> {
    let mut s = String::new();
    for k in 0..600 {
        match *rom.get(o + k)? {
            0xFF => return (s.len() > 3).then(|| tidy(&s)),
            0xFA | 0xFB | 0xFE => s.push(' '),
            c => s.push(g3_char(c)?),
        }
    }
    None
}

/// A printable character of the Gen 3 (English) character set, accents included (hacks'
/// entries use them); None for control codes and anything that isn't text.
fn g3_char(c: u8) -> Option<char> {
    const ACCENTED: &str = "ÀÁÂÇÈÉÊËÌ ÎÏÒÓÔŒÙÚÛÑßàá çèéêëì îïòóôœùúûñºª";
    Some(match c {
        0x00 => ' ',
        0x01..=0x2B if ![0x0A, 0x18, 0x1F].contains(&c) => ACCENTED.chars().nth(c as usize - 1)?,
        0x2D => '&',
        0x2E => '+',
        0x35 => '=',
        0x36 => ';',
        0x51 => '¿',
        0x52 => '¡',
        0x5A => 'Í',
        0x5B => '%',
        0x5C => '(',
        0x5D => ')',
        0x68 => 'â',
        0x6F => 'í',
        0xA1..=0xAA => (b'0' + (c - 0xA1)) as char,
        0xAB => '!',
        0xAC => '?',
        0xAD => '.',
        0xAE => '-',
        0xAF => '·',
        0xB0 => '…',
        0xB1 => '“',
        0xB2 => '”',
        0xB3 => '‘',
        0xB4 => '’',
        0xB5 => '♂',
        0xB6 => '♀',
        0xB7 => '$',
        0xB8 => ',',
        0xB9 => '×',
        0xBA => '/',
        0xBB..=0xD4 => (b'A' + (c - 0xBB)) as char,
        0xD5..=0xEE => (b'a' + (c - 0xD5)) as char,
        0xF0 => ':',
        0xF1 => 'Ä',
        0xF2 => 'Ö',
        0xF3 => 'Ü',
        0xF4 => 'ä',
        0xF5 => 'ö',
        0xF6 => 'ü',
        _ => return None,
    })
}

fn gba_entries(rom: &[u8]) -> Option<HashMap<u16, String>> {
    let ruby_sapphire = matches!(rom.get(0xAC..0xAF), Some(b"AXV" | b"AXP"));
    // "SEED" or "Seed", then the end mark.
    let seed = |o: usize| -> bool {
        matches!(rom.get(o..o + 5), Some([0xCD, b, c, d, 0xFF]) if [0xBF, 0xD9].contains(b) && [0xBF, 0xD9].contains(c) && [0xBE, 0xD8].contains(d))
    };
    let hits: Vec<usize> = rom.windows(5).enumerate().filter(|(_, w)| w[0] == 0xCD && w[4] == 0xFF).map(|(i, _)| i).filter(|&i| seed(i)).collect();
    let text = |o: usize| g3_ptr(rom, o).and_then(|p| g3_text(rom, p));
    for (k, &o) in hits.iter().enumerate() {
        for &o2 in hits[k + 1..].iter().take_while(|&&x| x - o <= 0x400) {
            let stride = o2 - o;
            if stride < 0x20 || !seed(o + 2 * stride) {
                continue;
            }
            // Where the description pointer is, relative to the category name.
            let s = stride as isize;
            let found = (-s..s).filter(|q| (o as isize + q) % 4 == 0).find(|&q| {
                let at = |n: usize| (o as isize + q + (n as isize) * s) as usize;
                let t: Vec<Option<String>> = (0..3).map(|n| text(at(n))).collect();
                t.iter().all(|x| x.as_ref().is_some_and(|x| x.len() > 30)) && t[0].as_ref().is_some_and(|x| x.to_lowercase().contains("seed")) && t[0] != t[1]
            });
            let Some(q) = found else { continue };
            let mut out = HashMap::new();
            for n in 1..=crate::bank_ui::DEX_MAX as usize {
                let e = (o as isize + q + (n as isize - 1) * s) as usize;
                let Some(t) = text(e) else { break };
                let t = match (ruby_sapphire && stride == 0x24, text(e + 4)) {
                    (true, Some(more)) => format!("{t} {more}"),
                    _ => t,
                };
                out.insert(n as u16, t);
            }
            if out.len() > 100 {
                return Some(out);
            }
        }
    }
    None
}

fn gen4_strings(d: &[u8]) -> Option<Vec<String>> {
    let (n, seed) = (u16le(d, 0)? as usize, u16le(d, 2)? as u32);
    let key = (seed * 0x2FD) & 0xFFFF;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let k2 = (key * (i as u32 + 1)) & 0xFFFF;
        let rk = k2 | (k2 << 16);
        let off = (u32le(d, 4 + 8 * i)? ^ rk) as usize;
        let len = (u32le(d, 8 + 8 * i)? ^ rk) as usize;
        let mut k = (0x91BD3u32.wrapping_mul(i as u32 + 1)) & 0xFFFF;
        let mut cs = Vec::with_capacity(len.min(1024));
        for j in 0..len.min(1024) {
            cs.push(u16le(d, off + 2 * j)? ^ k as u16);
            k = (k + 0x493D) & 0xFFFF;
        }
        let mut s = String::new();
        let mut j = 0;
        while j < cs.len() {
            match cs[j] {
                0xFFFF => break,
                0xE000 | 0x25BC | 0x25BD => s.push(' '),
                // A variable: kind, argument count, arguments.
                0xFFFE => j += 2 + cs.get(j + 2).copied().unwrap_or(0) as usize,
                c => s.push_str(crate::romguide::gen4_char(c).unwrap_or("")),
            }
            j += 1;
        }
        out.push(tidy(&s));
    }
    Some(out)
}

/// A Gen 5 ROM's species names in its own order (the text file whose entry 1 is
/// Bulbasaur), for matching its sprites to species. Empty if none is found.
pub fn gen5_species_names(nds: &mut crate::romguide::Nds) -> Vec<String> {
    let Some(files) = nds.file("a/0/0/2").and_then(|d| crate::romguide::narc(&d)) else { return Vec::new() };
    files
        .iter()
        .filter_map(|f| gen5_strings(f))
        .filter(|s| s.get(1).is_some_and(|x| x.eq_ignore_ascii_case("bulbasaur")) && s.get(2).is_some_and(|x| x.eq_ignore_ascii_case("ivysaur")))
        .max_by_key(|s| s.len())
        .unwrap_or_default()
}

fn gen5_strings(d: &[u8]) -> Option<Vec<String>> {
    let (sections, n) = (u16le(d, 0)?, u16le(d, 2)? as usize);
    if sections == 0 || n == 0 || n > 5000 {
        return None;
    }
    let sec = u32le(d, 0x0C)? as usize;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let off = sec + u32le(d, sec + 4 + i * 8)? as usize;
        let len = u16le(d, sec + 8 + i * 8)? as usize;
        let mut cs: Vec<u16> = (0..len).map(|j| u16le(d, off + 2 * j)).collect::<Option<_>>()?;
        let mut key = cs.last().copied()? ^ 0xFFFF;
        for c in cs.iter_mut().rev() {
            *c ^= key;
            key = key.rotate_right(3);
        }
        let mut s = String::new();
        let mut j = 0;
        while j < cs.len() {
            match cs[j] {
                0xFFFF => break,
                0xFFFE => s.push(' '),
                // A variable: kind, argument count, arguments.
                0xF000 => j += 2 + cs.get(j + 2).copied().unwrap_or(0) as usize,
                0x246D => s.push('♂'),
                0x246E => s.push('♀'),
                c => s.push(char::from_u32(c as u32).unwrap_or(' ')),
            }
            j += 1;
        }
        out.push(tidy(&s));
    }
    Some(out)
}

// ---- GBA: names, stats, learnsets and moves, found by their shapes ----------------

/// A short Gen 3 name (species / move): up to `w` bytes, ending at 0xFF.
fn g3_name(rom: &[u8], o: usize, w: usize) -> Option<String> {
    let mut s = String::new();
    for k in 0..w {
        let c = *rom.get(o + k)?;
        if c == 0xFF {
            break;
        }
        s.push(match c {
            0x00 => ' ',
            0x1B => 'é',
            0x5A => 'Í',
            0xA1..=0xAA => (b'0' + (c - 0xA1)) as char,
            0xAB => '!',
            0xAC => '?',
            0xAD => '.',
            0xAE => '-',
            0xB4 => '’',
            0xB5 => '♂',
            0xB6 => '♀',
            0xB8 => ',',
            0xBA => '/',
            0xBB..=0xD4 => (b'A' + (c - 0xBB)) as char,
            0xD5..=0xEE => (b'a' + (c - 0xD5)) as char,
            0xF0 => ':',
            _ => return None,
        });
    }
    Some(tidy(&s))
}

/// A table of fixed-width names that starts with `first` then `second` (shouted or
/// not): (offset of entry 0, width).
fn g3_name_table(rom: &[u8], first: &str, second: &str) -> Option<(usize, usize)> {
    let enc = |t: &str| -> Vec<u8> {
        t.bytes().map(|c| match c {
            b'A'..=b'Z' => 0xBB + (c - b'A'),
            b'a'..=b'z' => 0xD5 + (c - b'a'),
            _ => 0,
        }).chain([0xFF]).collect()
    };
    for (a, b) in [(first.to_uppercase(), second.to_uppercase()), (first.to_string(), second.to_string())] {
        let (na, nb) = (enc(&a), enc(&b));
        let mut at = 0;
        while let Some(i) = rom.get(at..).and_then(|h| h.windows(na.len()).position(|w| w == &na[..])) {
            let o = at + i;
            at = o + 1;
            for w in [11usize, 12, 13, 17] {
                if rom.get(o + w..o + w + nb.len()) == Some(&nb[..]) && o >= w {
                    return Some((o - w, w));
                }
            }
        }
    }
    None
}

/// Records of `pattern`, then `next` one stride later: (offset of record 1, stride).
fn g3_records(rom: &[u8], pattern: &[u8], next: &[u8], strides: std::ops::RangeInclusive<usize>) -> Option<(usize, usize)> {
    let mut at = 0;
    while let Some(i) = rom.get(at..).and_then(|h| h.windows(pattern.len()).position(|w| w == pattern)) {
        let o = at + i;
        at = o + 1;
        for s in strides.clone() {
            if rom.get(o + s..o + s + next.len()) == Some(next) {
                return Some((o, s));
            }
        }
    }
    None
}

/// Learnset entry layouts: packed u16 (move | level << 9), or move u16 + level in 3 or
/// 4 bytes (CFRU / Dynamic Pokémon Expansion, pokeemerald-expansion).
#[derive(Clone, Copy, PartialEq)]
enum Learn {
    Packed,
    Three,
    Four,
}

/// Reads one level-up learnset at `p`: (level, move id), or None if it doesn't look
/// like one (levels must not go down, except evolution moves at level 0 first).
fn g3_learnset(rom: &[u8], mut p: usize, f: Learn) -> Option<Vec<(u8, u16)>> {
    let mut v = Vec::new();
    for _ in 0..100 {
        let (m, l, step) = match f {
            Learn::Packed => {
                let x = u16le(rom, p)?;
                if x == 0xFFFF {
                    break;
                }
                // Move 0 and level 0 never appear in this layout.
                if x & 0x1FF == 0 || x >> 9 == 0 {
                    return None;
                }
                (x & 0x1FF, (x >> 9) as u8, 2)
            }
            Learn::Three | Learn::Four => {
                let m = u16le(rom, p)?;
                let l = *rom.get(p + 2)?;
                if m == 0xFFFF || m == 0 {
                    break;
                }
                (m, l, if f == Learn::Three { 3 } else { 4 })
            }
        };
        if l > 100 || m > 2000 || v.last().is_some_and(|&(pl, _): &(u8, u16)| l < pl && pl != 0) {
            return None;
        }
        v.push((l, m));
        p += step;
    }
    (!v.is_empty() && v.len() < 100).then_some(v)
}

/// The level-up learnset pointer table: species 1–3 (Bulbasaur's line) all read as
/// learnsets in the same layout, starting with the same level-1 move.
fn g3_learnsets(rom: &[u8]) -> Option<(usize, Learn)> {
    let mut t = 0;
    while t + 16 <= rom.len() {
        if let (Some(_), Some(p1), Some(p2), Some(p3)) = (g3_ptr(rom, t), g3_ptr(rom, t + 4), g3_ptr(rom, t + 8), g3_ptr(rom, t + 12)) {
            if p1 != p2 {
                for f in [Learn::Packed, Learn::Four, Learn::Three] {
                    let (Some(a), Some(b), Some(c)) = (g3_learnset(rom, p1, f), g3_learnset(rom, p2, f), g3_learnset(rom, p3, f)) else { continue };
                    if a.len() >= 4 && b.len() >= 4 && c.len() >= 4 && a[0].0 <= 1 && a[0].1 == b[0].1 && a.iter().any(|x| x.0 > 1) {
                        return Some((t, f));
                    }
                }
            }
        }
        t += 4;
    }
    None
}

/// A GBA game's Dex: the classic tables (FireRed / Emerald and hacks built on
/// them, in any species order), else pokeemerald-expansion's per-species records.
fn gba_dex(rom: &[u8]) -> Option<GameDex> {
    match gba_classic(rom) {
        Some(d) if d.species.len() > 50 => Some(d),
        other => gba_expansion(rom).or(other),
    }
}

/// The species name table when it doesn't start with Bulbasaur (a hack's own species
/// order): entry 0 is "??????????", then at least 100 names, 11 bytes each.
pub(crate) fn g3_names_by_shape(rom: &[u8]) -> Option<(usize, usize)> {
    let q = [0xACu8; 10];
    let mut at = 0;
    while let Some(i) = rom.get(at..).and_then(|h| h.windows(11).position(|w| w[..10] == q && w[10] == 0xFF)) {
        let o = at + i;
        at = o + 1;
        if (1..=100).all(|k| g3_name(rom, o + k * 11, 11).is_some_and(|n| !n.is_empty())) {
            return Some((o, 11));
        }
    }
    None
}

/// The base stats table by its shape: records of 20–40 bytes (28 in the official games,
/// other sizes in some hacks), record 0 all zeros, then records with six non-zero stats
/// of a believable total and valid types.
fn g3_stats_by_shape(rom: &[u8]) -> Option<(usize, usize)> {
    let ok = |e: &[u8]| {
        let total: u32 = e[..6].iter().map(|&v| v as u32).sum();
        e[..6].iter().all(|&v| v > 0) && (150..=800).contains(&total) && type_g34(e[6]).is_some() && type_g34(e[7]).is_some()
    };
    let mut t = 0;
    while t + 40 * 26 <= rom.len() {
        if rom[t..t + 20].iter().all(|&b| b == 0) {
            for size in [28usize, 24, 32, 36, 20, 40, 26, 30, 34, 38, 22] {
                if rom[t..t + size].iter().all(|&b| b == 0) && (1..=24).all(|i| ok(&rom[t + i * size..t + i * size + 8])) {
                    return Some((t + size, size));
                }
            }
        }
        t += 4;
    }
    None
}

/// The learnset pointer table by its shape: one pointer per species (`count` of them),
/// every one reading as a learnset of the same layout.
fn g3_learnsets_by_shape(rom: &[u8], count: usize) -> Option<(usize, Learn)> {
    let n = count.clamp(13, 400);
    let mut t = 0;
    while t + n * 4 <= rom.len() {
        if g3_ptr(rom, t).is_some() && g3_ptr(rom, t + 4).is_some() {
            for f in [Learn::Packed, Learn::Four, Learn::Three] {
                if (1..n).all(|i| g3_ptr(rom, t + 4 * i).and_then(|p| g3_learnset(rom, p, f)).is_some_and(|l| !l.is_empty())) {
                    return Some((t, f));
                }
            }
        }
        t += 4;
    }
    None
}

/// A dex entry table by its shape, for hacks whose species aren't Bulbasaur first:
/// records of a category name, then the description pointer (+16 in 0x20 / 0x24-byte
/// records, +20 in longer ones such as monomyth's). The table is in the hack's Dex
/// order; whose entry is whose comes from its species-to-Dex-number table (u16 each),
/// found as the one that agrees with the entries that name their species. Without such a
/// table, entries go by position, kept only when enough of them name their species.
fn g3_entries_by_shape(rom: &[u8], names: &[String]) -> Option<HashMap<usize, String>> {
    let text = |o: usize| g3_ptr(rom, o).and_then(|p| g3_text(rom, p)).filter(|t| t.len() > 30);
    let mut t = 0;
    while t + 0x30 * 32 <= rom.len() {
        for (s, q) in [(0x20usize, 16usize), (0x24, 16), (0x28, 20), (0x2C, 20), (0x30, 20)] {
            if !(1..=30).all(|i| text(t + i * s + q).is_some() && g3_name(rom, t + i * s, 12).is_some_and(|c| c.chars().any(|c| c.is_alphabetic()))) {
                continue;
            }
            // Every entry by its Dex number, up to where records stop reading as entries;
            // placeholders ("- SPECIES SCAN FAILED -", every word capitalised) are none.
            let mut by_num: Vec<Option<String>> = Vec::new();
            let mut gap = 0;
            for e in 0..3000 {
                let o = t + e * s;
                if o + s > rom.len() || gap > 16 {
                    break;
                }
                let x = text(o + q).filter(|x| x.split_whitespace().any(|w| w.starts_with(|c: char| c.is_lowercase())));
                gap = if x.is_some() { 0 } else { gap + 1 };
                by_num.push(x);
            }
            by_num.truncate(by_num.len() - gap);
            if let Some(map) = g3_dex_numbers(rom, names, &by_num) {
                return Some(map.into_iter().filter_map(|(i, e)| Some((i, by_num.get(e)?.clone()?))).collect());
            }
            let out: HashMap<usize, String> = (1..names.len()).filter_map(|i| Some((i, by_num.get(i)?.clone()?))).collect();
            let named = out.iter().filter(|(i, e)| names_species(e, names) == Some(**i)).count();
            if named * 6 >= out.len() {
                return Some(out);
            }
        }
        t += 4;
    }
    None
}

/// The one species an entry names (its index in `names`), if it names exactly one.
fn names_species(entry: &str, names: &[String]) -> Option<usize> {
    let words: std::collections::HashSet<String> = entry
        .split(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '’' || c == '-'))
        .map(|w| w.trim_end_matches("'s").trim_end_matches("’s").to_lowercase())
        .collect();
    let mut hits = names.iter().enumerate().filter(|(_, n)| n.len() > 2 && words.contains(&n.to_lowercase())).map(|(i, _)| i);
    let first = hits.next()?;
    hits.all(|i| names[i].eq_ignore_ascii_case(&names[first])).then_some(first)
}

/// A hack's species-to-Dex-number table: species index (from 1) -> Dex number, as the
/// u16 table that agrees with at least four in five of the entries naming their species.
fn g3_dex_numbers(rom: &[u8], names: &[String], by_num: &[Option<String>]) -> Option<HashMap<usize, usize>> {
    let samples: Vec<(usize, usize)> = by_num.iter().enumerate().filter_map(|(e, x)| Some((names_species(x.as_ref()?, names)?, e))).collect();
    if samples.len() < 20 {
        return None;
    }
    // The sample with the largest number turns up least often in the ROM.
    let &(i0, e0) = samples.iter().max_by_key(|s| s.1)?;
    let pat = (e0 as u16).to_le_bytes();
    let agrees = |base: usize| samples.iter().filter(|&&(i, e)| u16le(rom, base + 2 * (i - 1)) == Some(e as u16)).count();
    let base = (0..rom.len().saturating_sub(1))
        .step_by(2)
        .filter(|&j| rom[j..j + 2] == pat && j >= 2 * (i0 - 1))
        .map(|j| j - 2 * (i0 - 1))
        .find(|&b| agrees(b) * 5 >= samples.len() * 4)?;
    Some((1..names.len()).filter_map(|i| Some((i, u16le(rom, base + 2 * (i - 1))? as usize))).collect())
}

fn gba_classic(rom: &[u8]) -> Option<GameDex> {
    let mut d = GameDex::default();
    let bulbasaur_first = g3_name_table(rom, "Bulbasaur", "Ivysaur");
    let (nbase, nw) = bulbasaur_first.or_else(|| g3_names_by_shape(rom))?;
    let mut names = Vec::new();
    for i in 0..3000 {
        match g3_name(rom, nbase + i * nw, nw) {
            Some(n) => names.push(n),
            None => break,
        }
    }
    let keys = keys_for(&names);
    // Base stats: HP Atk Def Spe SpA SpD, then the two types.
    let stats = g3_records(rom, &[45, 49, 49, 45, 65, 65], &[60, 62, 63, 60, 80, 80], 20..=256).or_else(|| g3_stats_by_shape(rom));
    // Bulbasaur's line shows the table in games that start with it; any other order
    // needs every species to read.
    let learn = if bulbasaur_first.is_some() { g3_learnsets(rom) } else { None }.or_else(|| g3_learnsets_by_shape(rom, names.len()));
    // Move names and data (Pound, Karate Chop): power, type, accuracy, PP.
    let mnames = g3_name_table(rom, "Pound", "Karate Chop");
    let mdata = g3_records(rom, &[40, 0, 100, 35], &[50, 1, 100, 25], 8..=64);
    let mut move_names: Vec<String> = Vec::new();
    if let Some((mb, mw)) = mnames {
        for i in 0..2000 {
            match g3_name(rom, mb + i * mw, mw) {
                Some(n) => move_names.push(n),
                None => break,
            }
        }
    }
    let dexm = crate::bank::dex::dex();
    let move_name = |id: u16| move_names.get(id as usize).filter(|s| !s.trim().is_empty()).cloned().unwrap_or_else(|| dexm.move_name(id));
    for (i, k) in keys.iter().enumerate() {
        let Some(k) = *k else { continue };
        let mut sp = Species { name: names[i].clone(), ..Default::default() };
        if let Some((o, s)) = stats {
            if let Some(e) = i.checked_sub(1).map(|j| o + j * s).and_then(|e| rom.get(e..e + 8)) {
                if e[..6].iter().any(|&v| v > 0) {
                    sp.stats = Some([e[0], e[1], e[2], e[4], e[5], e[3]]);
                    sp.types = pair(type_g34(e[6]), type_g34(e[7]));
                }
            }
        }
        if let Some((t, f)) = learn {
            match g3_ptr(rom, t + 4 * i).and_then(|p| g3_learnset(rom, p, f)) {
                Some(l) => sp.learnset = l.into_iter().map(|(lv, m)| (lv, move_name(m))).collect(),
                None => {}
            }
        }
        // Without valid stats, types and (when there's a table) moves this isn't a
        // species: the name table runs on into other data.
        if stats.is_some() && (sp.stats.is_none() || sp.types.is_none()) || learn.is_some() && sp.learnset.is_empty() {
            continue;
        }
        d.species.insert(k, sp);
    }
    if let Some((o, s)) = mdata {
        for (id, name) in move_names.iter().enumerate().skip(1) {
            let Some(e) = rom.get(o + (id - 1) * s..o + (id - 1) * s + 4) else { break };
            d.moves.insert(name.clone(), Move { power: e[0], ty: type_g34(e[1]), acc: e[2], pp: e[3], cat: None });
        }
    }
    // Dex entries are listed by National Dex number; a hack in its own species order
    // lists them by its own numbers.
    if bulbasaur_first.is_some() {
        if let Some(entries) = gba_entries(rom) {
            for (n, e) in entries {
                if let Some(sp) = d.species.get_mut(&(n as u32)) {
                    sp.entry = Some(e);
                }
            }
        }
    } else if let Some(entries) = g3_entries_by_shape(rom, &names) {
        for (i, e) in entries {
            if let Some(sp) = keys.get(i).copied().flatten().and_then(|k| d.species.get_mut(&k)) {
                sp.entry = Some(e);
            }
        }
    }
    Some(d)
}

/// pokeemerald-expansion: one record per species (stats, types, name, pointers to its
/// entry and level-up moves), in National Dex order. The record size and where each
/// field sits are worked out from well-known species: their names repeat at the record
/// size, and their stats (from the built-in table) mark where a record starts.
fn gba_expansion(rom: &[u8]) -> Option<GameDex> {
    let enc = |t: &str| -> Vec<u8> { t.bytes().map(|c| if c.is_ascii_uppercase() { 0xBB + (c - b'A') } else { 0xD5 + (c - b'a') }).chain([0xFF]).collect() };
    let named = |o: usize| g3_name(rom, o, 13).is_some_and(|n| n.len() >= 3 && n.chars().next().is_some_and(|c| c.is_uppercase()));
    let anchors: [(u16, &str); 10] = [(133, "Eevee"), (25, "Pikachu"), (129, "Magikarp"), (130, "Gyarados"), (152, "Chikorita"), (700, "Sylveon"), (6, "Charizard"), (448, "Lucario"), (1, "Bulbasaur"), (94, "Gengar")];
    let mut layout = None;
    'find: for (n, nm) in anchors {
        let Some(stats) = crate::bank::convert::base_stats(n) else { continue };
        let pat = enc(nm);
        let mut at = 0;
        while let Some(i) = rom.get(at..).and_then(|h| h.windows(pat.len()).position(|w| w == &pat[..])) {
            let pos = at + i;
            at = pos + 1;
            for s in 0x80..=0x300usize {
                let near = [1isize, 2, 3, -1, -2, -3].iter().filter(|&&k| {
                    let o = pos as isize + k * s as isize;
                    o >= 0 && named(o as usize)
                }).count();
                if near < 4 {
                    continue;
                }
                // The record starts where this species' stats are.
                if let Some(d) = (0..s.min(pos)).find(|&d| rom.get(pos - d..pos - d + 6) == Some(&stats[..])) {
                    let start = pos - d;
                    if let Some(base) = start.checked_sub(n as usize * s) {
                        layout = Some((base, s, d, n));
                        break 'find;
                    }
                }
            }
        }
    }
    let (base, s, name_off, anchor) = layout?;
    let rec = |i: usize| base + i * s;
    // Types: which numbering matches the anchor's real types.
    let maps: [fn(u8) -> Option<u8>; 3] = [
        // TYPE_NONE first: Normal 1 … Steel 9, Mystery 10, Fire 11 … Fairy 19.
        |t| match t {
            1..=9 => Some(t - 1),
            11..=19 => Some(t - 2),
            _ => None,
        },
        type_g5,
        type_g34,
    ];
    let real = crate::bank::convert::types(anchor);
    let tmap = maps.iter().copied().find(|m| {
        let e = &rom[rec(anchor as usize)..];
        pair(m(e[6]), m(e[7])) == real
    })?;
    // Pointer fields: the description (long text) and the level-up moves.
    let samples: Vec<usize> = (anchor as usize..anchor as usize + 40).filter(|&i| named(rec(i) + name_off)).take(8).collect();
    let field = |test: &dyn Fn(usize) -> bool| (0..s).step_by(1).filter(|q| (rec(0) + q) % 4 == 0).max_by_key(|&q| samples.iter().filter(|&&i| test(rec(i) + q)).count()).filter(|&q| samples.iter().filter(|&&i| test(rec(i) + q)).count() * 2 > samples.len());
    let desc = field(&|o| g3_ptr(rom, o).and_then(|p| g3_text(rom, p)).is_some_and(|t| t.len() > 30));
    let learn_fmt = [Learn::Four, Learn::Packed, Learn::Three]
        .into_iter()
        .filter_map(|f| field(&|o| g3_ptr(rom, o).and_then(|p| g3_learnset(rom, p, f)).is_some_and(|l| l.len() >= 3)).map(|q| (q, f)))
        .next();
    let mnames = g3_name_table(rom, "Pound", "Karate Chop");
    let mut move_names: Vec<String> = Vec::new();
    if let Some((mb, mw)) = mnames {
        for i in 0..3000 {
            match g3_name(rom, mb + i * mw, mw) {
                Some(n) => move_names.push(n),
                None => break,
            }
        }
    }
    let dexm = crate::bank::dex::dex();
    let move_name = |id: u16| move_names.get(id as usize).filter(|s| !s.trim().is_empty()).cloned().unwrap_or_else(|| dexm.move_name(id));
    // Every record: its name (blank for species the hack left out).
    let mut names = Vec::new();
    let mut empty = 0;
    for i in 0.. {
        if rec(i) + s > rom.len() || empty > 200 {
            break;
        }
        let n = g3_name(rom, rec(i) + name_off, 13).unwrap_or_default();
        empty = if n.trim().is_empty() { empty + 1 } else { 0 };
        names.push(n);
    }
    let keys = keys_for(&names);
    let mut d = GameDex::default();
    for (i, k) in keys.iter().enumerate() {
        let Some(k) = *k else { continue };
        let e = &rom[rec(i)..rec(i) + s];
        if e[..6].iter().any(|&v| v == 0) {
            continue;
        }
        let mut sp = Species { name: names[i].clone(), stats: Some([e[0], e[1], e[2], e[4], e[5], e[3]]), types: pair(tmap(e[6]), tmap(e[7])), ..Default::default() };
        if let Some(q) = desc {
            sp.entry = g3_ptr(rom, rec(i) + q).and_then(|p| g3_text(rom, p));
        }
        if let Some((q, f)) = learn_fmt {
            if let Some(l) = g3_ptr(rom, rec(i) + q).and_then(|p| g3_learnset(rom, p, f)) {
                sp.learnset = l.into_iter().map(|(lv, m)| (lv, move_name(m))).collect();
            }
        }
        d.species.insert(k, sp);
    }
    (!d.species.is_empty()).then_some(d)
}

// ---- Gen 4 / Gen 5 DS ------------------------------------------------------------------

fn nds_dex(path: &Path) -> Option<GameDex> {
    use crate::romguide::narc;
    let mut nds = crate::romguide::Nds::open(path)?;
    let bulba = |f: &Vec<Vec<u8>>| f.get(1).is_some_and(|e| e.get(..6) == Some(&[45, 49, 49, 45, 65, 65][..]));
    // Personal data (stats, types): Gen 5 a/0/1/6; Gen 4 personal.narc or a/0/0/2.
    let mut personal = None;
    for (p, g5) in [("a/0/1/6", true), ("poketool/personal/pl_personal.narc", false), ("poketool/personal/personal.narc", false), ("a/0/0/2", false)] {
        if let Some(f) = nds.file(p).and_then(|b| narc(&b)).filter(bulba) {
            personal = Some((f, g5));
            break;
        }
    }
    let (personal, gen5) = personal?;
    let learn_paths: &[&str] = if gen5 { &["a/0/1/8"] } else { &["poketool/personal/wotbl.narc", "poketool/personal/pl_wotbl.narc", "a/0/3/3"] };
    let looks_learn = |f: &Vec<Vec<u8>>| f.len() > 400 && [Learn::Packed, Learn::Four].iter().any(|&fm| (1..4).all(|i| f.get(i).and_then(|x| g3_learnset(x, 0, fm)).is_some_and(|v| v.len() >= 4)));
    let mut learn = learn_paths.iter().find_map(|p| nds.file(p).and_then(|b| narc(&b)).filter(looks_learn));
    // Hacks move it: any archive whose members read as learnsets.
    if learn.is_none() {
        for p in nds.names() {
            if let Some(f) = nds.file(&p).and_then(|b| narc(&b)).filter(looks_learn) {
                learn = Some(f);
                break;
            }
        }
    }
    // Gen 4 packs a move in two bytes; Gen 5 (and Gen 4 hacks with more moves) use four.
    let learn_fmt = learn.as_ref().and_then(|l| {
        let order = if gen5 { [Learn::Four, Learn::Packed] } else { [Learn::Packed, Learn::Four] };
        order.into_iter().find(|&f| (1..4).all(|i| l.get(i).and_then(|x| g3_learnset(x, 0, f)).is_some_and(|v| v.len() >= 4)))
    });
    let move_paths: &[&str] = if gen5 { &["a/0/2/1"] } else { &["poketool/waza/pl_waza_tbl.narc", "poketool/waza/waza_tbl.narc", "a/0/1/1"] };
    // Pound: power 40, Normal, 100% accuracy, 35 PP.
    let mdata = move_paths.iter().find_map(|p| {
        nds.file(p).and_then(|b| narc(&b)).filter(|f| {
            f.get(1).is_some_and(|e| if gen5 { e.get(..6).is_some_and(|e| e[0] == 0 && e[3] == 40 && e[4] == 100 && e[5] == 35) } else { e.get(..7).is_some_and(|e| e[3] == 40 && e[4] == 0 && e[5] == 100 && e[6] == 35) })
        })
    });
    // Names, from the text archive: the file whose entry 1 is Bulbasaur (species) / Pound (moves).
    let (mut names, mut move_names, mut entries): (Vec<String>, Vec<String>, Vec<String>) = (Vec::new(), Vec::new(), Vec::new());
    for (archive, g5) in [("a/0/0/2", true), ("msgdata/pl_msg.narc", false), ("msgdata/msg.narc", false), ("a/0/2/7", false)] {
        if g5 != gen5 {
            continue;
        }
        let Some(files) = nds.file(archive).and_then(|d| narc(&d)) else { continue };
        for f in &files {
            let Some(ss) = (if g5 { gen5_strings(f) } else { gen4_strings(f) }) else { continue };
            let first = ss.get(1).map(|s| s.to_lowercase()).unwrap_or_default();
            if first == "bulbasaur" && ss.get(2).is_some_and(|s| s.eq_ignore_ascii_case("ivysaur")) && ss.len() > names.len() {
                names = ss;
            } else if first == "pound" && ss.get(2).is_some_and(|s| s.eq_ignore_ascii_case("karate chop")) && ss.len() > move_names.len() {
                move_names = ss;
            } else if ss.len() > 386 && first.len() > 40 && first.contains("seed") && ss.len() > entries.len() {
                entries = ss;
            }
        }
        if !names.is_empty() {
            break;
        }
    }
    if names.is_empty() {
        return None;
    }
    let dexm = crate::bank::dex::dex();
    let move_name = |id: u16| move_names.get(id as usize).filter(|s| !s.trim().is_empty()).cloned().unwrap_or_else(|| dexm.move_name(id));
    let keys = keys_for(&names);
    let mut d = GameDex::default();
    for (i, k) in keys.iter().enumerate() {
        let Some(k) = *k else { continue };
        let mut sp = Species { name: names[i].clone(), ..Default::default() };
        if let Some(e) = personal.get(i).and_then(|e| e.get(..8)) {
            sp.stats = Some([e[0], e[1], e[2], e[4], e[5], e[3]]);
            sp.types = if gen5 { pair(type_g5(e[6]), type_g5(e[7])) } else { pair(type_g34(e[6]), type_g34(e[7])) };
        }
        if let (Some(f), Some(fmt)) = (learn.as_ref().and_then(|l| l.get(i)), learn_fmt) {
            if let Some(l) = g3_learnset(f, 0, fmt) {
                sp.learnset = l.into_iter().map(|(lv, m)| (lv, move_name(m))).collect();
            }
        }
        // Entries follow the National Dex; Black 2 adds form entries after a blank one.
        if (k as usize) < entries.len() && k < FAKEMON {
            let e = &entries[k as usize];
            if e.len() > 3 && !entries[1..k as usize].iter().any(|x| x.len() <= 3) {
                sp.entry = Some(e.clone());
            }
        }
        d.species.insert(k, sp);
    }
    if let Some(f) = mdata {
        for (id, name) in move_names.iter().enumerate().skip(1) {
            let Some(e) = f.get(id) else { break };
            let mv = if gen5 {
                e.get(..6).map(|e| Move { ty: type_g5(e[0]), cat: Some(e[2]), power: e[3], acc: e[4], pp: e[5] })
            } else {
                e.get(..7).map(|e| Move { cat: Some(e[2]), power: e[3], ty: type_g34(e[4]), acc: e[5], pp: e[6] })
            };
            if let Some(mv) = mv {
                d.moves.insert(name.clone(), mv);
            }
        }
    }
    Some(d)
}

// ---- 3DS: the RomFS archives of X / Y, ORAS, Sun / Moon, USUM and their hacks -------

/// Reads a Gen 6 / 7 game (unencrypted .3ds / .cci / .cxi) from its archives: personal
/// data, level-up moves, move data and the English text.
/// `moon`: the game is Moon or Ultra Moon, whose entries are the second of each pair.
fn ctr_dex(path: &Path, moon: bool) -> Option<GameDex> {
    use crate::patchset::{ctr_text, garc_files, mini_files};
    let mut img = crate::patchset::Image::open(path).ok()?;
    // (personal, level-up moves, move data, English text archives)
    const LAYOUTS: [(&str, &str, &str, &[&str]); 3] = [
        ("a/2/1/8", "a/2/1/4", "a/2/1/2", &["a/0/7/4", "a/0/7/3", "a/0/7/2"]),
        ("a/1/9/5", "a/1/9/1", "a/1/8/9", &["a/0/7/3", "a/0/7/2", "a/0/7/4"]),
        ("a/0/1/7", "a/0/1/3", "a/0/1/1", &["a/0/3/2", "a/0/3/1", "a/0/3/3"]),
    ];
    let mut read = |p: &str| img.read(&format!("romfs/{p}"), None).ok();
    let (personal, learn, moves, texts) = LAYOUTS.iter().find_map(|&(p, l, m, t)| {
        let personal = read(p)?;
        let n = garc_files(&personal)?.len();
        (n > 700).then(|| (personal, read(l), read(m), t))
    })?;
    let personal = garc_files(&personal)?;
    let learn = learn.as_deref().and_then(garc_files);
    let moves_garc = moves.as_deref().and_then(garc_files);
    // X / Y keep a move per member; ORAS on pack them all in one.
    let moves: Option<Vec<&[u8]>> = moves_garc.and_then(|m| if m.len() == 1 { mini_files(m[0]) } else { Some(m) });

    let (mut names, mut move_names): (Vec<String>, Vec<String>) = (Vec::new(), Vec::new());
    // Entries by National Dex number: X / Y have Bulbasaur's ("seed"); Sun / Moon only
    // their regional Dex's, Pikachu among them. Each pair of versions shares the files.
    let mut entries: Vec<Vec<String>> = Vec::new();
    for t in texts {
        let Some(raw) = read(t) else { continue };
        let Some(files) = garc_files(&raw) else { continue };
        for f in files {
            let Some(ss) = ctr_text(f) else { continue };
            let line = |i: usize| ss.get(i).map(|s| s.to_lowercase()).unwrap_or_default();
            if line(1) == "bulbasaur" && line(2) == "ivysaur" && ss.len() > names.len() {
                names = ss;
            } else if line(1) == "pound" && line(2) == "karate chop" && ss.len() > move_names.len() {
                move_names = ss;
            } else if ss.len() > 700 && (line(1).len() > 40 && line(1).contains("seed") || line(25).len() > 40 && line(25).contains("pikachu")) {
                entries.push(ss);
            }
        }
        if !names.is_empty() {
            break;
        }
    }
    if names.is_empty() {
        return None;
    }
    let dexm = crate::bank::dex::dex();
    let move_name = |id: u16| move_names.get(id as usize).filter(|s| !s.trim().is_empty()).cloned().unwrap_or_else(|| dexm.move_name(id));
    let entries = entries.get(moon as usize).or(entries.first()).cloned().unwrap_or_default();
    let keys = keys_for(&names);
    let mut d = GameDex::default();
    for (i, k) in keys.iter().enumerate() {
        let Some(k) = *k else { continue };
        let mut sp = Species { name: names[i].clone(), ..Default::default() };
        if let Some(e) = personal.get(i).and_then(|e| e.get(..8)) {
            sp.stats = Some([e[0], e[1], e[2], e[4], e[5], e[3]]);
            sp.types = pair(type_g5(e[6]), type_g5(e[7]));
        }
        // (move, level) pairs, ended by 0xFFFF.
        if let Some(f) = learn.as_ref().and_then(|l| l.get(i)) {
            sp.learnset = f
                .chunks_exact(4)
                .map(|c| (u16::from_le_bytes([c[0], c[1]]), u16::from_le_bytes([c[2], c[3]])))
                .take_while(|&(m, _)| m != 0xFFFF)
                .map(|(m, lv)| (lv.min(255) as u8, move_name(m)))
                .collect();
        }
        if let Some(e) = entries.get(k as usize).filter(|e| k < FAKEMON && e.len() > 3) {
            sp.entry = Some(tidy(e));
        }
        d.species.insert(k, sp);
    }
    if let Some(m) = moves {
        for (id, name) in move_names.iter().enumerate().skip(1) {
            let Some(e) = m.get(id).and_then(|e| e.get(..6)) else { break };
            d.moves.insert(name.clone(), Move { ty: type_g5(e[0]), cat: Some(e[2]), power: e[3], acc: e[4], pp: e[5] });
        }
    }
    Some(d)
}

/// A game Lantern can't read gets the Dex of the official game it is (or is built on):
/// its species with their official types and stats.
fn official_dex(g: &Game) -> Option<GameDex> {
    let gen = crate::official::game(crate::routes::base_version(g)?)?.gen;
    let last = crate::official::GENERATIONS.get(gen.checked_sub(1)? as usize)?.0;
    let dex = crate::bank::dex::dex();
    let mut d = GameDex::default();
    for n in 1..=last {
        let Some(s) = dex.species.get(&n) else { continue };
        d.species.insert(n as u32, Species { name: s.name.clone(), types: crate::bank::convert::types_form(n, 0), stats: base_stats(n), ..Default::default() });
    }
    Some(d)
}

// ---- Essentials: PBS/pokemon*.txt and moves*.txt, else the compiled data -------------------

fn type_named(s: &str) -> Option<u8> {
    let s = s.trim().to_uppercase();
    crate::bank_ui::TYPES.iter().position(|t| t.to_uppercase() == s).map(|i| i as u8)
}

fn essentials_dex(files: &[PathBuf]) -> Option<GameDex> {
    let read = |pred: &dyn Fn(&str) -> bool| -> Vec<String> {
        files
            .iter()
            .filter(|f| pred(&f.file_name().unwrap_or_default().to_string_lossy().to_lowercase()))
            .filter_map(|f| std::fs::read(f).ok().map(|b| String::from_utf8_lossy(&b).into_owned()))
            .collect()
    };
    // Moves: old style CSV (id,INTERNAL,Name,function,power,TYPE,Category,accuracy,pp,…)
    // or new style sections ([INTERNAL] Name = …).
    let mut move_names: HashMap<String, String> = HashMap::new();
    let mut moves: HashMap<String, Move> = HashMap::new();
    let category = |v: &str| ["physical", "special", "status"].iter().position(|c| v.trim().eq_ignore_ascii_case(c)).map(|c| c as u8);
    for text in read(&|n: &str| n.starts_with("moves")) {
        for sec in crate::bank::essentials::pbs_sections(&text) {
            let name = sec.get("Name").map(str::to_string).unwrap_or_else(|| crate::bank::dex::humanize(&sec.head));
            let num = |k: &str| sec.get(k).and_then(|v| v.parse().ok()).unwrap_or(0);
            let m = Move { ty: sec.get("Type").and_then(type_named), power: num("Power"), acc: num("Accuracy"), pp: num("TotalPP"), cat: sec.get("Category").and_then(category) };
            move_names.insert(sec.head.clone(), name.clone());
            moves.insert(name, m);
        }
        for l in text.lines() {
            let f: Vec<&str> = l.trim().trim_start_matches('\u{feff}').split(',').collect();
            if f.len() >= 9 && f[0].trim().parse::<u32>().is_ok() {
                let m = Move {
                    power: f[4].trim().parse().unwrap_or(0),
                    ty: type_named(f[5]),
                    cat: category(f[6]),
                    acc: f[7].trim().parse().unwrap_or(0),
                    pp: f[8].trim().parse().unwrap_or(0),
                };
                move_names.insert(f[1].trim().to_string(), f[2].trim().to_string());
                moves.insert(f[2].trim().to_string(), m);
            }
        }
    }
    let dexm = crate::bank::dex::dex();
    let move_name = |i: &str| move_names.get(i.trim()).cloned().or_else(|| dexm.move_from_ident(i)).unwrap_or_else(|| crate::bank::dex::humanize(i.trim()));

    // Species, in file order. Old style sections are numbers with an InternalName line;
    // new style sections are the internal name.
    let types_of = |sec: &crate::bank::essentials::PbsSection| match sec.get("Types") {
        Some(v) => {
            let mut it = v.split(',').filter_map(type_named);
            it.next().map(|a| (a, it.next().unwrap_or(a)))
        }
        None => sec.get("Type1").and_then(type_named).map(|a| (a, sec.get("Type2").and_then(type_named).unwrap_or(a))),
    };
    let stats_of = |sec: &crate::bank::essentials::PbsSection| {
        let b: Vec<u8> = sec.get("BaseStats")?.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        // HP, Atk, Def, Speed, Sp. Atk, Sp. Def.
        (b.len() == 6).then(|| [b[0], b[1], b[2], b[4], b[5], b[3]])
    };
    let mut list: Vec<Species> = Vec::new();
    // Each species' internal name (upper case), for its forms.
    let mut internals: HashMap<String, usize> = HashMap::new();
    for text in read(&crate::bank::essentials::is_species_file) {
        for sec in crate::bank::essentials::pbs_sections(&text) {
            let internal = sec.get("InternalName").map(str::to_string).unwrap_or_else(|| if sec.head.parse::<u32>().is_ok() { String::new() } else { sec.head.clone() });
            let mut s = Species { name: sec.get("Name").map(str::to_string).unwrap_or_default(), ..Default::default() };
            if s.name.is_empty() {
                s.name = crate::bank::dex::humanize(&internal);
            }
            s.types = types_of(&sec);
            s.stats = stats_of(&sec);
            if let Some(v) = sec.get("Moves") {
                let f: Vec<&str> = v.split(',').collect();
                s.learnset = f.chunks_exact(2).filter_map(|c| Some((c[0].trim().parse().ok()?, move_name(c[1])))).collect();
            }
            s.entry = sec.get("Pokedex").map(tidy);
            if !internal.is_empty() {
                internals.entry(internal.to_uppercase()).or_insert(list.len());
            }
            list.push(s);
        }
    }
    if list.is_empty() {
        return None;
    }
    // Forms say only what differs from the species (types, stats, entry).
    for text in read(&crate::bank::essentials::is_forms_file) {
        for sec in crate::bank::essentials::pbs_sections(&text) {
            let Some((base, n)) = sec.form_of() else { continue };
            let Some(&i) = internals.get(&base.trim().to_uppercase()) else { continue };
            let s = &mut list[i];
            if n == 0 || s.forms.iter().any(|f| f.index == n) {
                continue;
            }
            let name = sec.get("FormName").or_else(|| sec.get("Name")).map(str::to_string).unwrap_or_else(|| format!("Form {n}"));
            s.forms.push(Form { index: n, name, entry: sec.get("Pokedex").map(tidy), stats: stats_of(&sec).or(s.stats), types: types_of(&sec).or(s.types) });
        }
    }
    for s in &mut list {
        s.forms.sort_by_key(|f| f.index);
    }
    let names: Vec<String> = list.iter().map(|s| s.name.clone()).collect();
    let keys = keys_for(&names);
    let mut d = GameDex { moves, ..Default::default() };
    for (s, k) in list.into_iter().zip(keys) {
        let Some(k) = k else { continue };
        d.species.insert(k, s);
    }
    Some(d)
}

/// An Essentials game's Dex from its compiled data (no PBS files: GS Vitro, Reborn,
/// Rejuvenation); see `bank::essentials_data::species`.
fn compiled_dex(dir: &Path) -> Option<GameDex> {
    use crate::bank::essentials_data::{species, Messages};
    let list = species(dir, &Messages::load(dir));
    if list.is_empty() {
        return None;
    }
    let dexm = crate::bank::dex::dex();
    let move_name = |i: &str| dexm.move_from_ident(i).unwrap_or_else(|| crate::bank::dex::humanize(i));
    let names: Vec<String> = list.iter().map(|s| s.name.clone()).collect();
    let mut d = GameDex::default();
    for (s, k) in list.into_iter().zip(keys_for(&names)) {
        let Some(k) = k else { continue };
        let mut it = s.types.iter().filter_map(|t| type_named(t));
        let types = it.next().map(|a| (a, it.next().unwrap_or(a)));
        let pair_of = |t: &[String]| {
            let mut it = t.iter().filter_map(|t| type_named(t));
            it.next().map(|a| (a, it.next().unwrap_or(a)))
        };
        let forms = s.forms.iter().map(|f| Form { index: f.index, name: f.name.clone(), entry: f.entry.as_deref().map(tidy), stats: f.stats, types: pair_of(&f.types) }).collect();
        d.species.insert(k, Species {
            name: s.name,
            entry: s.entry.as_deref().map(tidy),
            stats: s.stats,
            types,
            learnset: s.learnset.iter().map(|(l, m)| (*l, move_name(m))).collect(),
            places: Vec::new(),
            forms,
        });
    }
    Some(d)
}

// ---- where each species is found (official games) --------------------------------

/// (game, places) where species `n` can be found, in release order.
pub fn found_in(n: u16) -> &'static [(&'static str, Vec<String>)] {
    static M: OnceLock<HashMap<u16, Vec<(&'static str, Vec<String>)>>> = OnceLock::new();
    let m = M.get_or_init(|| {
        let mut m: HashMap<u16, Vec<(&'static str, Vec<String>)>> = HashMap::new();
        for l in include_str!("../data/encounters.tsv").lines().filter(|l| !l.starts_with('#')) {
            let f: Vec<&str> = l.split('\t').collect();
            let (Some(v), Some(loc), Some(sp)) = (f.first(), f.get(1), f.get(4).and_then(|s| s.parse::<u16>().ok())) else { continue };
            let Some(game) = crate::official::game(v).map(|g| g.name) else { continue };
            let list = m.entry(sp).or_default();
            let i = match list.iter().position(|(g, _)| *g == game) {
                Some(i) => i,
                None => {
                    list.push((game, Vec::new()));
                    list.len() - 1
                }
            };
            let place = match f.get(3).copied() {
                Some("gift") => format!("{loc} (gift)"),
                Some("static") => format!("{loc} (one only)"),
                _ => loc.to_string(),
            };
            if !list[i].1.contains(&place) {
                list[i].1.push(place);
            }
        }
        for list in m.values_mut() {
            list.sort_by_key(|(g, _)| crate::official::game_named(g).and_then(|g| crate::official::release_order(g.id)));
        }
        m
    });
    m.get(&n).map(|v| v.as_slice()).unwrap_or(&[])
}

// ---- evolution lines (official games) ---------------------------------------------

/// One member of an evolution line: the species, its regional form ("Alolan"…) when
/// it's that, and how it evolves from the stage before (None for the first).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Evo {
    pub species: u16,
    pub region: Option<&'static str>,
    pub how: Option<&'static str>,
}

/// (evolves, from, how) with each side's region; `only`: the usual forms don't.
struct Link {
    to: (u16, Option<&'static str>),
    from: (u16, Option<&'static str>),
    how: &'static str,
    only: bool,
}

/// Every evolution: data/evolutions.tsv (usual forms) and data/regional_evolutions.tsv.
fn links() -> &'static [Link] {
    static L: OnceLock<Vec<Link>> = OnceLock::new();
    L.get_or_init(|| {
        let rows = |t: &'static str| t.lines().filter(|l| !l.starts_with('#')).map(|l| l.split('\t').collect::<Vec<&'static str>>());
        let mut v: Vec<Link> = rows(include_str!("../data/evolutions.tsv"))
            .filter_map(|f| Some(Link { to: (f.first()?.parse().ok()?, None), from: (f.get(1)?.parse().ok()?, None), how: f.get(2)?, only: false }))
            .collect();
        for f in rows(include_str!("../data/regional_evolutions.tsv")) {
            let (Some(&region), Some(to), Some(from), Some(&how)) = (f.first(), f.get(1), f.get(2), f.get(3)) else { continue };
            let side = |x: &str| -> Option<(u16, Option<&'static str>)> {
                Some(match x.strip_suffix('*') {
                    Some(n) => (n.parse().ok()?, Some(region)),
                    None => (x.parse().ok()?, None),
                })
            };
            let (Some(to), Some(from)) = (side(to), side(from)) else { continue };
            let only = f.get(4).is_some_and(|x| x.trim() == "only");
            if only {
                v.retain(|l| !(l.to.0 == to.0 && l.from.0 == from.0 && l.to.1.is_none() && l.from.1.is_none()));
            }
            v.push(Link { to, from, how, only });
        }
        v
    })
}

/// Species `n`'s whole evolution line (as its regional form `region`, or the usual one)
/// from its first stage, a stage at a time. The usual line takes in regional forms that
/// usual ones evolve into (Pikachu → Raichu or Alolan Raichu); a regional form's line
/// runs through its region's forms (Alolan Vulpix → Alolan Ninetales, Galarian Meowth →
/// Perrserker). Empty when it doesn't evolve and nothing evolves into it.
pub fn evolution_line(n: u16, region: Option<&str>) -> Vec<Vec<Evo>> {
    let usual = |s: (u16, Option<&str>)| s.1.is_none();
    // A species only a regional form evolves into (Obstagoon) is in that region's line.
    let region = region.or_else(|| links().iter().find(|l| l.to == (n, None) && l.only).and_then(|l| l.from.1));
    let links: Vec<&Link> = links()
        .iter()
        .filter(|l| match region {
            None => usual(l.from),
            Some(r) => usual(l.from) && usual(l.to) || l.from.1 == Some(r) || l.to.1 == Some(r),
        })
        .collect();
    let at = |form: Option<&str>| links.iter().find_map(|l| [l.to, l.from].into_iter().find(|&s| s.0 == n && s.1 == form));
    let Some(mut first) = at(region).or_else(|| at(None)) else { return Vec::new() };
    while let Some(l) = links.iter().find(|l| l.to == first) {
        first = l.from;
    }
    let mut stages = vec![vec![Evo { species: first.0, region: first.1, how: None }]];
    loop {
        let last: Vec<(u16, Option<&str>)> = stages.last().unwrap().iter().map(|e| (e.species, e.region)).collect();
        let mut next: Vec<Evo> = links.iter().filter(|l| last.contains(&l.from)).map(|l| Evo { species: l.to.0, region: l.to.1, how: Some(l.how) }).collect();
        if next.is_empty() {
            break;
        }
        next.sort_by_key(|e| (e.species, e.region.is_some()));
        next.dedup_by_key(|e| (e.species, e.region));
        stages.push(next);
    }
    stages
}

// ---- stats and type matchups -------------------------------------------------------

/// Base stats in the usual order: HP, Attack, Defense, Sp. Atk, Sp. Def, Speed.
pub fn base_stats(n: u16) -> Option<[u8; 6]> {
    let s = crate::bank::convert::base_stats(n)?;
    Some([s[0], s[1], s[2], s[4], s[5], s[3]])
}

/// How well attacking type `a` hits defending type `d` (types as the games number them).
fn hit(a: usize, d: usize) -> f32 {
    // (attacker, [(defender, multiplier)]) for every pairing that isn't ×1.
    const N: f32 = 0.5;
    const CHART: [&[(usize, f32)]; 18] = [
        &[(5, N), (7, 0.0), (8, N)],
        &[(0, 2.0), (2, N), (3, N), (5, 2.0), (6, N), (7, 0.0), (8, 2.0), (13, N), (14, 2.0), (16, 2.0), (17, N)],
        &[(1, 2.0), (5, N), (6, 2.0), (8, N), (11, 2.0), (12, N)],
        &[(3, N), (4, N), (5, N), (7, N), (8, 0.0), (11, 2.0), (17, 2.0)],
        &[(2, 0.0), (3, 2.0), (5, 2.0), (6, N), (8, 2.0), (9, 2.0), (11, N), (12, 2.0)],
        &[(1, N), (2, 2.0), (4, N), (6, 2.0), (8, N), (9, 2.0), (14, 2.0)],
        &[(1, N), (2, N), (3, N), (7, N), (8, N), (9, N), (11, 2.0), (13, 2.0), (16, 2.0), (17, N)],
        &[(0, 0.0), (7, 2.0), (13, 2.0), (16, N)],
        &[(5, 2.0), (8, N), (9, N), (10, N), (12, N), (14, 2.0), (17, 2.0)],
        &[(5, N), (6, 2.0), (8, 2.0), (9, N), (10, N), (11, 2.0), (14, 2.0), (15, N)],
        &[(4, 2.0), (5, 2.0), (9, 2.0), (10, N), (11, N), (15, N)],
        &[(2, N), (3, N), (4, 2.0), (5, 2.0), (6, N), (8, N), (9, N), (10, 2.0), (11, N), (15, N)],
        &[(2, 2.0), (4, 0.0), (10, 2.0), (11, N), (12, N), (15, N)],
        &[(1, 2.0), (3, 2.0), (8, N), (13, N), (16, 0.0)],
        &[(2, 2.0), (4, 2.0), (8, N), (9, N), (10, N), (11, 2.0), (14, N), (15, 2.0)],
        &[(8, N), (15, 2.0), (17, 0.0)],
        &[(1, N), (7, 2.0), (13, 2.0), (16, N), (17, N)],
        &[(1, 2.0), (3, N), (8, N), (9, N), (15, 2.0), (16, 2.0)],
    ];
    CHART[a % 18].iter().find(|(t, _)| *t == d).map(|(_, m)| *m).unwrap_or(1.0)
}

/// Every attacking type's multiplier against a species with types (a, b).
pub fn matchups(a: u8, b: u8) -> [f32; 18] {
    let mut out = [1.0; 18];
    for (t, m) in out.iter_mut().enumerate() {
        *m = hit(t, a as usize) * if a == b { 1.0 } else { hit(t, b as usize) };
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn matchups_known() {
        // Charizard (Fire / Flying): Rock ×4, Ground immune, Grass ×¼.
        let m = super::matchups(9, 2);
        assert_eq!(m[5], 4.0);
        assert_eq!(m[4], 0.0);
        assert_eq!(m[11], 0.25);
        // Gengar (Ghost / Poison): Normal and Fighting immune, Psychic ×2.
        let m = super::matchups(7, 3);
        assert_eq!((m[0], m[1], m[13]), (0.0, 0.0, 2.0));
    }

    #[test]
    fn evolution_lines_with_forms() {
        use super::evolution_line;
        let names = |l: Vec<Vec<super::Evo>>| -> Vec<Vec<String>> {
            l.into_iter().map(|s| s.into_iter().map(|e| format!("{}{}", e.region.map(|r| format!("{r} ")).unwrap_or_default(), e.species)).collect()).collect()
        };
        assert_eq!(names(evolution_line(38, Some("Alolan"))), [vec!["Alolan 37"], vec!["Alolan 38"]]);
        assert_eq!(names(evolution_line(38, None)), [vec!["37"], vec!["38"]]);
        assert_eq!(names(evolution_line(26, Some("Alolan"))), [vec!["172"], vec!["25"], vec!["26", "Alolan 26"]]);
        assert_eq!(names(evolution_line(52, None)), [vec!["52"], vec!["53"]]);
        assert_eq!(names(evolution_line(52, Some("Galarian"))), [vec!["Galarian 52"], vec!["863"]]);
        assert_eq!(names(evolution_line(862, None)), [vec!["Galarian 263"], vec!["Galarian 264"], vec!["862"]]);
        assert_eq!(names(evolution_line(122, Some("Galarian"))), [vec!["439"], vec!["122", "Galarian 122"], vec!["866"]]);
        assert_eq!(names(evolution_line(215, Some("Hisuian"))), [vec!["Hisuian 215"], vec!["903"]]);
        assert_eq!(names(evolution_line(215, None)), [vec!["215"], vec!["461"]]);
        assert!(evolution_line(618, Some("Galarian")).is_empty());
        assert!(evolution_line(128, None).is_empty());
    }

    #[test]
    fn found_in_known() {
        let f = super::found_in(25);
        assert!(f.iter().any(|(g, _)| *g == "FireRed"), "Pikachu in FireRed");
    }

    /// Reads dex entries from the player's real games. Run with --ignored --nocapture.
    #[test]
    #[ignore]
    fn real_games() {
        let lib = crate::config::Library::load().unwrap();
        for g in &lib.games {
            let files = super::source_files(g);
            if files.is_empty() {
                continue;
            }
            let t = std::time::Instant::now();
            let d = super::read_game(g, &files).unwrap_or_default();
            let sp = d.species.values();
            let (mut e, mut st, mut ty, mut ls, mut pl) = (0, 0, 0, 0, 0);
            for s in sp {
                e += s.entry.is_some() as usize;
                st += s.stats.is_some() as usize;
                ty += s.types.is_some() as usize;
                ls += !s.learnset.is_empty() as usize;
                pl += !s.places.is_empty() as usize;
            }
            let fake = d.species.keys().filter(|&&k| k >= super::FAKEMON).count();
            println!("{:28} {:4} species ({fake} own) · entries {e} stats {st} types {ty} moves {ls} places {pl} · {} move data · {:.1}s", g.title, d.species.len(), d.moves.len(), t.elapsed().as_secs_f32());
            if let Some(b) = d.species.get(&6) {
                println!("    #6 {} {:?} {:?} learn {:?}", b.name, b.stats, b.types, b.learnset.iter().take(4).collect::<Vec<_>>());
            }
        }
    }
}
