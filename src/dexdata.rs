//! Pokédex facts for the Bank's Pokédex screen.
//!
//! - Dex entries are read from the player's own games, never bundled: GBA (Ruby /
//!   Sapphire / Emerald / FireRed / LeafGreen and hacks: the entry table, found by its
//!   shape), Gen 4 and Gen 5 DS games (their message archives), and Pokémon Essentials
//!   fan games that ship PBS/pokemon.txt. Each game is read once in the background and
//!   cached in ~/.local/share/lantern/dex/ (re-read when its file changes).
//! - Where each species is found in the official games comes from the built-in
//!   encounter table (data/encounters.tsv), base stats from the built-in species table
//!   (#1–#807), and type matchups from the type chart (Gen 6 onward).

use crate::bank::dex::ident;
use crate::config::{data_dir, expand, Game, Library};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

// ---- dex entries from the player's games ----------------------------------------

/// (game title, entries by National Dex number), for every game read so far.
fn store() -> &'static Mutex<Vec<(String, HashMap<u16, String>)>> {
    static S: OnceLock<Mutex<Vec<(String, HashMap<u16, String>)>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(Vec::new()))
}

static RUNNING: AtomicBool = AtomicBool::new(false);
static DONE: AtomicBool = AtomicBool::new(false);

/// Every game's entry for species `n`: (game title, text), in library order.
pub fn entries(n: u16) -> Vec<(String, String)> {
    let s = store().lock().unwrap();
    s.iter().filter_map(|(t, m)| m.get(&n).map(|e| (t.clone(), e.clone()))).collect()
}

/// Still reading games?
pub fn reading() -> bool {
    !DONE.load(Ordering::SeqCst)
}

fn cache_path(title: &str) -> PathBuf {
    data_dir().join("dex").join(format!("{}.tsv", ident(title)))
}

/// The file a game's entries come from, and its stamp (size, modified) for the cache.
fn source_file(g: &Game) -> Option<PathBuf> {
    let p = expand(&g.path);
    match g.system.as_str() {
        "gba" | "nds" => Some(p),
        "wine" | "native" => {
            let f = p.parent()?.join("PBS/pokemon.txt");
            f.exists().then_some(f)
        }
        _ => None,
    }
}

fn stamp(p: &Path) -> String {
    let m = std::fs::metadata(p).ok();
    let size = m.as_ref().map(|m| m.len()).unwrap_or(0);
    let t = m.and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0);
    // The version bumps when the reading changes, so old caches are read again.
    format!("v2\t{size}\t{t}")
}

fn load_cache(title: &str, st: &str) -> Option<HashMap<u16, String>> {
    let t = std::fs::read_to_string(cache_path(title)).ok()?;
    let mut lines = t.lines();
    if lines.next()? != st {
        return None;
    }
    Some(lines.filter_map(|l| l.split_once('\t')).filter_map(|(n, e)| Some((n.parse().ok()?, e.to_string()))).collect())
}

fn save_cache(title: &str, st: &str, m: &HashMap<u16, String>) {
    let mut v: Vec<_> = m.iter().collect();
    v.sort();
    let mut out = format!("{st}\n");
    for (n, e) in v {
        out.push_str(&format!("{n}\t{}\n", e.replace(['\t', '\n'], " ")));
    }
    let p = cache_path(title);
    let _ = std::fs::create_dir_all(p.parent().unwrap());
    let _ = crate::config::write_atomic(&p, out.as_bytes());
}

/// Reads (or loads from the cache) every game's dex entries, in the background. Once.
pub fn warm(lib: &Library) {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let games = lib.games.clone();
    std::thread::spawn(move || {
        for g in &games {
            let Some(src) = source_file(g) else { continue };
            let st = stamp(&src);
            let m = match load_cache(&g.title, &st) {
                Some(m) => m,
                None => {
                    let m = read_game(g, &src).unwrap_or_default();
                    save_cache(&g.title, &st, &m);
                    m
                }
            };
            if !m.is_empty() {
                store().lock().unwrap().push((g.title.clone(), m));
            }
        }
        DONE.store(true, Ordering::SeqCst);
    });
}

fn read_game(g: &Game, src: &Path) -> Option<HashMap<u16, String>> {
    match g.system.as_str() {
        "gba" => gba_entries(&std::fs::read(src).ok()?),
        "nds" => nds_entries(src),
        _ => pbs_entries(&std::fs::read_to_string(src).ok()?),
    }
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
        let c = *rom.get(o + k)?;
        let ch = match c {
            0xFF => return (s.len() > 3).then(|| tidy(&s)),
            0x00 | 0xFA | 0xFB | 0xFE => ' ',
            0x1B => 'é',
            0x2D => '&',
            0x5C => '(',
            0x5D => ')',
            0xA1..=0xAA => (b'0' + c - 0xA1) as char,
            0xAB => '!',
            0xAC => '?',
            0xAD => '.',
            0xAE => '-',
            0xB0 => '…',
            0xB1 => '“',
            0xB2 => '”',
            0xB3 => '‘',
            0xB4 => '’',
            0xB5 => '♂',
            0xB6 => '♀',
            0xB8 => ',',
            0xBA => '/',
            0xBB..=0xD4 => (b'A' + c - 0xBB) as char,
            0xD5..=0xEE => (b'a' + c - 0xD5) as char,
            0xF0 => ':',
            _ => return None,
        };
        s.push(ch);
    }
    None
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

// Gen 4 / Gen 5 DS: the message file whose entry 1 (Bulbasaur) is a long text
// mentioning its seed.

fn nds_entries(path: &Path) -> Option<HashMap<u16, String>> {
    let mut nds = crate::romguide::Nds::open(path)?;
    for (archive, gen5) in [("a/0/0/2", true), ("msgdata/pl_msg.narc", false), ("msgdata/msg.narc", false), ("a/0/2/7", false)] {
        let Some(files) = nds.file(archive).and_then(|d| crate::romguide::narc(&d)) else { continue };
        let mut best: Option<Vec<String>> = None;
        for d in &files {
            let Some(ss) = (if gen5 { gen5_strings(d) } else { gen4_strings(d) }) else { continue };
            let ok = ss.len() > 386 && ss.get(1).is_some_and(|s| s.len() > 40 && s.to_lowercase().contains("seed"));
            if ok && best.as_ref().is_none_or(|b| ss.len() > b.len()) {
                best = Some(ss);
            }
        }
        if let Some(ss) = best {
            return Some(
                ss.into_iter()
                    .enumerate()
                    .skip(1)
                    .take(crate::bank_ui::DEX_MAX as usize)
                    // Black 2 lists form entries after a blank one.
                    .take_while(|(_, s)| s.len() > 3)
                    .map(|(i, s)| (i as u16, s))
                    .collect(),
            );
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

// Essentials: PBS/pokemon.txt, old ([1] / Name=) and new ([BULBASAUR] / Name = ) style.
fn pbs_entries(text: &str) -> Option<HashMap<u16, String>> {
    let dex = crate::bank::dex::dex();
    let mut out = HashMap::new();
    let (mut name, mut internal, mut entry): (Option<String>, Option<String>, Option<String>) = (None, None, None);
    let mut flush = |name: &mut Option<String>, internal: &mut Option<String>, entry: &mut Option<String>| {
        if let Some(e) = entry.take() {
            let n = name.as_deref().and_then(|s| dex.official(s)).or_else(|| internal.as_deref().and_then(|s| dex.official(s)));
            if let Some(n) = n {
                out.entry(n).or_insert(e);
            }
        }
        *name = None;
        *internal = None;
    };
    for l in text.lines() {
        let l = l.trim().trim_start_matches('\u{feff}');
        if let Some(sec) = l.strip_prefix('[').and_then(|x| x.strip_suffix(']')) {
            flush(&mut name, &mut internal, &mut entry);
            // New style: the section is the internal name.
            if sec.parse::<u32>().is_err() {
                internal = Some(sec.split(',').next().unwrap_or(sec).trim().to_string());
            }
            continue;
        }
        let Some((k, v)) = l.split_once('=') else { continue };
        match k.trim() {
            "Name" => name = Some(v.trim().to_string()),
            "InternalName" => internal = Some(v.trim().to_string()),
            "Pokedex" => entry = Some(tidy(v)),
            _ => {}
        }
    }
    flush(&mut name, &mut internal, &mut entry);
    (!out.is_empty()).then_some(out)
}

// ---- where each species is found (official games) --------------------------------

/// The official game names encounter versions stand for, in release order.
const VERSIONS: [(&str, &str); 22] = [
    ("ruby", "Ruby"), ("sapphire", "Sapphire"), ("firered", "FireRed"), ("leafgreen", "LeafGreen"), ("emerald", "Emerald"),
    ("diamond", "Diamond"), ("pearl", "Pearl"), ("platinum", "Platinum"), ("heartgold", "HeartGold"), ("soulsilver", "SoulSilver"),
    ("black", "Black"), ("white", "White"), ("black-2", "Black 2"), ("white-2", "White 2"), ("x", "X"), ("y", "Y"),
    ("omega-ruby", "Omega Ruby"), ("alpha-sapphire", "Alpha Sapphire"), ("sun", "Sun"), ("moon", "Moon"),
    ("ultra-sun", "Ultra Sun"), ("ultra-moon", "Ultra Moon"),
];

/// (game, places) where species `n` can be found, in release order.
pub fn found_in(n: u16) -> &'static [(&'static str, Vec<String>)] {
    static M: OnceLock<HashMap<u16, Vec<(&'static str, Vec<String>)>>> = OnceLock::new();
    let m = M.get_or_init(|| {
        let mut m: HashMap<u16, Vec<(&'static str, Vec<String>)>> = HashMap::new();
        for l in include_str!("../data/encounters.tsv").lines().filter(|l| !l.starts_with('#')) {
            let f: Vec<&str> = l.split('\t').collect();
            let (Some(v), Some(loc), Some(sp)) = (f.first(), f.get(1), f.get(4).and_then(|s| s.parse::<u16>().ok())) else { continue };
            let Some(&(_, game)) = VERSIONS.iter().find(|(k, _)| k == v) else { continue };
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
            list.sort_by_key(|(g, _)| VERSIONS.iter().position(|(_, n)| n == g));
        }
        m
    });
    m.get(&n).map(|v| v.as_slice()).unwrap_or(&[])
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
            let Some(src) = super::source_file(g) else { continue };
            let t = std::time::Instant::now();
            let m = super::read_game(g, &src).unwrap_or_default();
            println!("{:30} {:4} entries in {:.1}s · #1: {}", g.title, m.len(), t.elapsed().as_secs_f32(), m.get(&1).map(|s| s.chars().take(70).collect::<String>()).unwrap_or_default());
        }
    }
}
