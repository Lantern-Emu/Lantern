//! Wild Pokémon read straight from a game's own files, for ROM hacks (which change
//! them, so the built-in tables for the official games would be wrong). Offline.
//!
//! - GBA (FireRed-based hacks like Unbound): the wild header table, Pokémon names and
//!   place names are found in the ROM by their shape; which map is which place comes
//!   from the running game (its current map header in RAM, matched back to the ROM).
//! - HeartGold / SoulSilver-based: a/0/3/7 (one file per area) + the map header table
//!   in the game's RAM (found by its shape: a byte per map naming its file).
//! - Black / White (2)-based: a/1/2/6 (one file per area, four seasons) + the zone
//!   headers in a/0/1/2 (encounter file at +0x14).
//!
//! Slot percentages were checked against the official games' data.

use crate::routes::{Area, Enc, Location};
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

const GRASS: [u32; 12] = [20, 20, 10, 10, 10, 10, 5, 5, 4, 4, 1, 1];
const FIVE: [u32; 5] = [60, 30, 5, 4, 1];
const HG_FISH: [u32; 5] = [40, 30, 15, 10, 5];
const BW_FISH: [u32; 5] = [40, 40, 15, 4, 1];

/// One slot as read: (method, species, min, max, rate, condition).
type Slot = (&'static str, u16, u8, u8, u32, &'static str);

/// Folds slots into guide rows: species summed per method; a species that only shows
/// up under some conditions (time of day, season) gets them as its note.
fn rows(slots: &[Slot], names: &dyn Fn(u16) -> String) -> Vec<Enc> {
    // method -> condition set
    let mut conds: HashMap<&str, Vec<&str>> = HashMap::new();
    for s in slots {
        let v = conds.entry(s.0).or_default();
        if !v.contains(&s.5) {
            v.push(s.5);
        }
    }
    // (method, species) -> condition -> (rate, min, max)
    let mut per: BTreeMap<(usize, &str, u16), BTreeMap<&str, (u32, u8, u8)>> = BTreeMap::new();
    let mut order: HashMap<&str, usize> = HashMap::new();
    for s in slots {
        if s.1 == 0 {
            continue;
        }
        let n = order.len();
        let mi = *order.entry(s.0).or_insert(n);
        let e = per.entry((mi, s.0, s.1)).or_default().entry(s.5).or_insert((0, u8::MAX, 0));
        e.0 += s.4;
        e.1 = e.1.min(s.2);
        e.2 = e.2.max(s.3);
    }
    let mut out: Vec<(usize, u32, Enc)> = Vec::new();
    for ((mi, method, sp), by) in per {
        let all = &conds[method];
        // "" is the always-there table; specials (radio, swarm) are conditions of their own.
        let normal: Vec<&str> = all.iter().copied().filter(|c| !c.starts_with('!')).collect();
        let mine: Vec<&str> = by.keys().copied().collect();
        let rates: Vec<u32> = by.values().map(|v| v.0).collect();
        let (lo, hi) = (by.values().map(|v| v.1).min().unwrap_or(0), by.values().map(|v| v.2).max().unwrap_or(0));
        let (rmin, rmax) = (*rates.iter().min().unwrap_or(&0), *rates.iter().max().unwrap_or(&0));
        let note = if mine.iter().all(|c| c.starts_with('!')) {
            mine.iter().map(|c| c.trim_start_matches('!')).collect::<Vec<_>>().join(" / ")
        } else if normal.iter().all(|c| mine.contains(c)) || normal.len() <= 1 {
            String::new()
        } else {
            mine.iter().filter(|c| !c.starts_with('!') && !c.is_empty()).copied().collect::<Vec<_>>().join(" / ")
        };
        let rate = if rmax == 0 { String::new() } else if rmin == rmax { rmin.to_string() } else { format!("{rmin}-{rmax}") };
        out.push((
            mi,
            rmax,
            Enc {
                method,
                species: sp,
                min: lo,
                max: hi,
                rate: leak(rate),
                note: leak(note),
                name: leak(names(sp)),
            },
        ));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
    out.into_iter().map(|x| x.2).collect()
}

fn leak(s: String) -> &'static str {
    if s.is_empty() {
        ""
    } else {
        Box::leak(s.into_boxed_str())
    }
}

/// Groups (place name, area label, encounters) into the guide's locations, natural order.
fn assemble(mut areas: Vec<(String, String, Vec<Enc>)>) -> &'static [Location] {
    areas.retain(|a| !a.2.is_empty());
    let mut locs: Vec<Location> = Vec::new();
    for (place, label, encs) in areas {
        let name = leak(place);
        let i = match locs.iter().position(|l| l.name == name) {
            Some(i) => i,
            None => {
                locs.push(Location { name, areas: Vec::new() });
                locs.len() - 1
            }
        };
        locs[i].areas.push(Area { name: leak(label), encs });
    }
    // Several maps of one place with the same Pokémon (e.g. floors) show once.
    for l in &mut locs {
        let mut seen: Vec<String> = Vec::new();
        l.areas.retain(|a| {
            let key: String = a.encs.iter().map(|e| format!("{}{}{}{}{};", e.method, e.species, e.min, e.max, e.rate)).collect();
            if seen.contains(&key) {
                false
            } else {
                seen.push(key);
                true
            }
        });
        if l.areas.len() == 1 {
            l.areas[0].name = "";
        } else {
            // The game files don't name a place's parts (floors, inner areas), so number them.
            for (i, a) in l.areas.iter_mut().enumerate() {
                if a.name.is_empty() {
                    a.name = leak(format!("Area {}", i + 1));
                }
            }
        }
    }
    crate::routes::sort_locations(&mut locs);
    Box::leak(locs.into_boxed_slice())
}

// ---- Pokémon Essentials (PC fan games) -------------------------------------------

/// An Essentials encounter type as the guide's (method, condition): "LandNight" is
/// walking at night, "BugContest" a special of walking's own.
fn essentials_method(t: &str) -> (&'static str, &'static str) {
    const TIMES: [&str; 5] = ["Morning", "Afternoon", "Evening", "Day", "Night"];
    let (base, time) = TIMES.iter().find_map(|tm| t.strip_suffix(tm).filter(|b| !b.is_empty()).map(|b| (b, *tm))).unwrap_or((t, ""));
    let method = match base {
        "Land" | "Cave" | "Grass" => "walk",
        "Water" | "Surf" => "surf",
        "RockSmash" => "rock-smash",
        "OldRod" => "old-rod",
        "GoodRod" => "good-rod",
        "SuperRod" => "super-rod",
        "HeadbuttLow" | "HeadbuttHigh" | "Headbutt" => "headbutt",
        "BugContest" => return ("walk", "!Bug Contest"),
        "PokeRadar" => return ("walk", "!Poké Radar"),
        other => leak(crate::pchook::method_words(other)),
    };
    (method, time)
}

/// The guide for an Essentials game: every map with wild Pokémon, by the name the game
/// gives it. None when the game has no encounter data Lantern can read.
pub fn essentials_guide(game_dir: &Path) -> Option<&'static [Location]> {
    use crate::bank::essentials_data::{encounters, map_names, Messages, SpeciesNames};
    let maps = encounters(game_dir);
    if maps.is_empty() {
        return None;
    }
    let msgs = Messages::load(game_dir);
    let names = SpeciesNames::load(game_dir, &msgs);
    let place_of = map_names(game_dir, &msgs);
    let dex = crate::bank::dex::dex();
    // The guide's species numbers: the National Dex number for official species (their
    // icons), else one past the Dex for each of the game's own (named, no icon).
    let mut local: Vec<String> = Vec::new();
    fn id_of(local: &mut Vec<String>, name: String) -> u16 {
        match local.iter().position(|n| *n == name) {
            Some(i) => i as u16 + 1,
            None => {
                local.push(name);
                local.len() as u16
            }
        }
    }
    let mut areas = Vec::new();
    for (map, slots) in maps {
        // Percentages per encounter type (v19+ weights needn't add up to 100).
        let mut total: HashMap<&str, u32> = HashMap::new();
        for s in &slots {
            *total.entry(s.method.as_str()).or_default() += s.weight;
        }
        let rows_in: Vec<Slot> = slots
            .iter()
            .map(|s| {
                let (method, cond) = essentials_method(&s.method);
                let t = total[s.method.as_str()].max(1);
                (method, id_of(&mut local, names.name(&s.species)), s.min, s.max, (s.weight * 100 + t / 2) / t, cond)
            })
            .collect();
        let mut encs = rows(&rows_in, &|n| local[n as usize - 1].clone());
        for e in &mut encs {
            match dex.official(e.name) {
                Some(n) => {
                    e.species = n;
                    e.name = "";
                }
                None => e.species = 2000 + e.species,
            }
        }
        let place = place_of.get(&map).cloned().unwrap_or_else(|| format!("Map {map}"));
        areas.push((place, String::new(), encs));
    }
    Some(assemble(areas))
}

// ---- Nintendo DS file system ---------------------------------------------------

pub(crate) struct Nds {
    f: File,
    fat: u32,
    files: HashMap<String, u16>,
}

impl Nds {
    pub(crate) fn open(path: &Path) -> Option<Nds> {
        let mut f = File::open(path).ok()?;
        let mut h = [0u8; 0x50];
        f.read_exact(&mut h).ok()?;
        let (fnt_off, fnt_len, fat) = (u32le(&h, 0x40), u32le(&h, 0x44), u32le(&h, 0x48));
        let mut fnt = vec![0u8; fnt_len.min(4 << 20) as usize];
        f.seek(SeekFrom::Start(fnt_off as u64)).ok()?;
        f.read_exact(&mut fnt).ok()?;
        let mut files = HashMap::new();
        fn walk(fnt: &[u8], did: u16, prefix: &str, out: &mut HashMap<String, u16>, depth: u32) -> Option<()> {
            if depth > 16 {
                return None;
            }
            let base = (did as usize & 0xFFF) * 8;
            let mut p = u32le(fnt, base) as usize;
            let mut fid = u16le(fnt, base + 4);
            loop {
                let l = *fnt.get(p)?;
                p += 1;
                if l == 0 {
                    return Some(());
                }
                let n = (l & 0x7F) as usize;
                let name = String::from_utf8_lossy(fnt.get(p..p + n)?).into_owned();
                p += n;
                if l & 0x80 != 0 {
                    let sub = u16le(fnt, p);
                    p += 2;
                    walk(fnt, sub, &format!("{prefix}{name}/"), out, depth + 1)?;
                } else {
                    out.insert(format!("{prefix}{name}"), fid);
                    fid += 1;
                }
            }
        }
        walk(&fnt, 0xF000, "", &mut files, 0)?;
        Some(Nds { f, fat, files })
    }

    /// Every file's path.
    pub(crate) fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.files.keys().cloned().collect();
        v.sort();
        v
    }

    pub(crate) fn file(&mut self, name: &str) -> Option<Vec<u8>> {
        let id = *self.files.get(name)? as u64;
        let mut e = [0u8; 8];
        self.f.seek(SeekFrom::Start(self.fat as u64 + id * 8)).ok()?;
        self.f.read_exact(&mut e).ok()?;
        let (a, b) = (u32le(&e, 0), u32le(&e, 4));
        if b < a || b - a > 64 << 20 {
            return None;
        }
        let mut buf = vec![0u8; (b - a) as usize];
        self.f.seek(SeekFrom::Start(a as u64)).ok()?;
        self.f.read_exact(&mut buf).ok()?;
        Some(buf)
    }
}

/// The members of a NARC archive.
pub(crate) fn narc(d: &[u8]) -> Option<Vec<Vec<u8>>> {
    let o = 0x10;
    if d.get(o..o + 4)? != b"BTAF" {
        return None;
    }
    let n = u16le(d, o + 8) as usize;
    let fat = o + 12;
    let mut p = o + u32le(d, o + 4) as usize;
    p += u32le(d, p + 4) as usize; // BTNF
    if d.get(p..p + 4)? != b"GMIF" {
        return None;
    }
    let img = p + 8;
    (0..n)
        .map(|i| {
            let (a, b) = (u32le(d, fat + i * 8) as usize, u32le(d, fat + i * 8 + 4) as usize);
            d.get(img + a..img + b).map(|x| x.to_vec())
        })
        .collect()
}

// ---- HeartGold / SoulSilver ------------------------------------------------------

static GEN4_CHARMAP: &str = include_str!("../data/gen4_charmap.tsv");

/// One Gen 4 text character (the Latin block), e.g. 0x12B -> "A".
pub fn gen4_char(c: u16) -> Option<&'static str> {
    gen4_map().get(&c).copied()
}

fn gen4_map() -> &'static HashMap<u16, &'static str> {
    static MAP: std::sync::OnceLock<HashMap<u16, &'static str>> = std::sync::OnceLock::new();
    MAP.get_or_init(|| {
        GEN4_CHARMAP
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| l.split_once('\t'))
            .filter_map(|(k, v)| Some((u16::from_str_radix(k, 16).ok()?, v)))
            .collect()
    })
}

/// The strings in one Gen 4 message file (each string XOR-scrambled with its own key).
fn gen4_strings(d: &[u8]) -> Option<Vec<String>> {
    let map = gen4_map();
    let (n, seed) = (u16le(d.get(0..4)?, 0) as usize, u16le(d, 2) as u32);
    let key = (seed * 0x2FD) & 0xFFFF;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let k2 = (key * (i as u32 + 1)) & 0xFFFF;
        let rk = k2 | (k2 << 16);
        let off = (u32le(d.get(4 + 8 * i..12 + 8 * i)?, 0) ^ rk) as usize;
        let len = (u32le(d, 8 + 8 * i) ^ rk) as usize;
        let mut k = (0x91BD3u32.wrapping_mul(i as u32 + 1)) & 0xFFFF;
        let mut s = String::new();
        for j in 0..len.min(64) {
            let c = u16le(d.get(off + 2 * j..off + 2 * j + 2)?, 0) ^ k as u16;
            k = (k + 0x493D) & 0xFFFF;
            if c == 0xFFFF {
                break;
            }
            s.push_str(map.get(&c).copied().unwrap_or("?"));
        }
        out.push(s);
    }
    Some(out)
}

pub struct HgssData {
    files: Vec<Vec<u8>>,
    /// The game's own Pokémon names (hacks add species past the official 493).
    names: Vec<String>,
}

/// The HGSS encounter files (196 bytes each) and the game's Pokémon names.
pub fn hgss_files(rom: &Path) -> Option<HgssData> {
    let mut n = Nds::open(rom)?;
    let files = narc(&n.file("a/0/3/7")?)?;
    // The species-name file: entry 1 is Bulbasaur; the longest such file wins.
    let mut names: Vec<String> = Vec::new();
    if let Some(msgs) = n.file("a/0/2/7").and_then(|d| narc(&d)) {
        for d in &msgs {
            if let Some(ss) = gen4_strings(d) {
                if ss.get(1).map(|s| s.eq_ignore_ascii_case("bulbasaur")).unwrap_or(false) && ss.len() > names.len() {
                    names = ss;
                }
            }
        }
    }
    Some(HgssData { files, names })
}

impl HgssData {
    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn species(&self, n: u16) -> String {
        match self.names.get(n as usize) {
            Some(s) if !s.is_empty() && !s.contains('?') => title_case(s),
            _ => crate::routes::species_name(n),
        }
    }
}

fn hgss_slots(f: &[u8]) -> Vec<Slot> {
    let mut v: Vec<Slot> = Vec::new();
    if f.len() < 0xC4 {
        return v;
    }
    let (grass, surf, rock, old, good, sup) = (f[0], f[1], f[2], f[3], f[4], f[5]);
    if grass > 0 {
        for (t, off) in [("Morning", 0x14), ("Day", 0x2C), ("Night", 0x44)] {
            for k in 0..12 {
                let lv = f[0x08 + k];
                v.push(("walk", u16le(f, off + 2 * k), lv, lv, GRASS[k], t));
            }
        }
        // Radio (Pokégear's Hoenn / Sinnoh Sound) and swarms swap in their own slots.
        for (t, off) in [("!Hoenn radio", 0x5C), ("!Sinnoh radio", 0x60)] {
            for k in 0..2 {
                let lv = f[0x08 + 2 + k];
                v.push(("walk", u16le(f, off + 2 * k), lv, lv, GRASS[2 + k], t));
            }
        }
        let lv = f[0x08];
        v.push(("walk", u16le(f, 0xBC), lv, f[0x09], GRASS[0] + GRASS[1], "!Swarm"));
    }
    let five = |v: &mut Vec<Slot>, on: u8, method: &'static str, off: usize, rates: &[u32]| {
        if on == 0 {
            return;
        }
        for k in 0..rates.len() {
            let o = off + 4 * k;
            v.push((method, u16le(f, o + 2), f[o], f[o + 1], rates[k], ""));
        }
    };
    five(&mut v, surf, "surf", 0x64, &FIVE);
    five(&mut v, rock, "rock-smash", 0x78, &[90, 10]);
    five(&mut v, old, "old-rod", 0x80, &HG_FISH);
    five(&mut v, good, "good-rod", 0x94, &HG_FISH);
    five(&mut v, sup, "super-rod", 0xA8, &HG_FISH);
    if surf > 0 {
        v.push(("surf", u16le(f, 0xBE), f[0x64], f[0x65], 0, "!Swarm"));
    }
    if good > 0 {
        v.push(("good-rod", u16le(f, 0xC0), f[0x94], f[0x95], 0, "!Swarm"));
    }
    if sup > 0 {
        v.push(("super-rod", u16le(f, 0xC2), f[0xA8], f[0xA9], 0, "!Swarm"));
    }
    v
}

/// Finds the map header table in HGSS RAM: 24-byte records whose first byte names each
/// map's encounter file (0xFF = none), all `n_headers` valid, the most distinct files.
pub fn hgss_header_table(ram: &[u8], n_headers: usize, n_files: usize) -> Option<usize> {
    let span = 24 * n_headers;
    let mut best: Option<(usize, usize)> = None;
    let mut seen = vec![false; 256];
    let mut t = 0;
    while t + span <= ram.len().min(0x30_0000) {
        let ok = (0..n_headers).all(|h| {
            let v = ram[t + 24 * h] as usize;
            v == 0xFF || v < n_files
        });
        if ok {
            seen.iter_mut().for_each(|x| *x = false);
            for h in 0..n_headers {
                seen[ram[t + 24 * h] as usize] = true;
            }
            let d = seen.iter().filter(|x| **x).count();
            if d > n_files / 2 && best.map(|b| d > b.1).unwrap_or(true) {
                best = Some((t, d));
            }
        }
        t += 4;
    }
    best.map(|b| b.0)
}

pub fn hgss_guide(data: &HgssData, header_file: &dyn Fn(usize) -> Option<usize>, places: &HashMap<u32, &'static str>) -> &'static [Location] {
    let files = &data.files;
    let names = |n: u16| data.species(n);
    let mut done: HashMap<(String, usize), ()> = HashMap::new();
    let mut areas = Vec::new();
    let mut ids: Vec<&u32> = places.keys().collect();
    ids.sort();
    for &h in ids {
        let Some(fi) = header_file(h as usize) else { continue };
        let place = places[&h].to_string();
        if done.insert((place.clone(), fi), ()).is_some() {
            continue;
        }
        if let Some(f) = files.get(fi) {
            areas.push((place, String::new(), rows(&hgss_slots(f), &names)));
        }
    }
    assemble(areas)
}

// ---- Black / White (2) -----------------------------------------------------------

pub struct BwData {
    files: Vec<Vec<u8>>,
    zones: Vec<u8>,
}

pub fn bw_data(rom: &Path) -> Option<BwData> {
    let mut n = Nds::open(rom)?;
    let files = narc(&n.file("a/1/2/6")?)?;
    let zones = narc(&n.file("a/0/1/2")?)?.into_iter().next()?;
    Some(BwData { files, zones })
}

impl BwData {
    pub fn zone_file(&self, zone: usize) -> Option<usize> {
        let o = zone * 48 + 0x14;
        let v = u16le(self.zones.get(o..o + 2)?, 0) as usize;
        (v < self.files.len()).then_some(v)
    }
}

fn bw_slots(f: &[u8]) -> Vec<Slot> {
    let mut v: Vec<Slot> = Vec::new();
    let seasons: &[&str] = if f.len() >= 232 * 4 { &["Spring", "Summer", "Autumn", "Winter"] } else { &[""] };
    for (si, season) in seasons.iter().enumerate() {
        let s = &f[si * 232..si * 232 + 232];
        let groups: [(usize, &str, usize, usize, &[u32]); 7] = [
            (0, "walk", 0x08, 12, &GRASS),
            (1, "dark-grass", 0x38, 12, &GRASS),
            (2, "grass-spots", 0x68, 12, &GRASS),
            (3, "surf", 0x98, 5, &FIVE),
            (4, "surf-spots", 0xAC, 5, &FIVE),
            (5, "super-rod", 0xC0, 5, &BW_FISH),
            (6, "super-rod-spots", 0xD4, 5, &BW_FISH),
        ];
        for (ri, method, off, n, rates) in groups {
            if s[ri] == 0 {
                continue;
            }
            for k in 0..n {
                let o = off + 4 * k;
                v.push((method, u16le(s, o) & 0x7FF, s[o + 2], s[o + 3], rates[k], season));
            }
        }
    }
    v
}

pub fn bw_guide(data: &BwData, places: &HashMap<u32, &'static str>) -> &'static [Location] {
    let names = |n: u16| crate::routes::species_name(n);
    let mut done: HashMap<(String, usize), ()> = HashMap::new();
    let mut areas = Vec::new();
    let mut ids: Vec<&u32> = places.keys().collect();
    ids.sort();
    for &z in ids {
        let Some(fi) = data.zone_file(z as usize) else { continue };
        let place = places[&z].to_string();
        if done.insert((place.clone(), fi), ()).is_some() {
            continue;
        }
        areas.push((place, String::new(), rows(&bw_slots(&data.files[fi]), &names)));
    }
    assemble(areas)
}

// ---- GBA (FireRed engine) --------------------------------------------------------

pub struct Gen3Rom {
    pub rom: Vec<u8>,
    /// (group, num, [land, water, rock smash, fishing] info offsets)
    pub wild: Vec<(u8, u8, [Option<usize>; 4])>,
    species_names: Option<(usize, usize)>,
    map_names: Option<(usize, usize)>,
}

fn rp(rom: &[u8], o: usize) -> Option<usize> {
    let v = u32le(rom.get(o..o + 4)?, 0) as usize;
    (0x0800_0000..0x0800_0000 + rom.len()).contains(&v).then(|| v - 0x0800_0000)
}

/// Gen 3 text, title-cased when the ROM shouts ("PIDGEY" -> "Pidgey").
pub fn g3_text(rom: &[u8], o: usize, max: usize) -> Option<String> {
    let mut s = String::new();
    for k in 0..max {
        let c = *rom.get(o + k)?;
        if c == 0xFF {
            return Some(s);
        }
        let ch = match c {
            0x00 => ' ',
            0x1B => 'é',
            0xA1..=0xAA => (b'0' + (c - 0xA1)) as char,
            0xAB => '!',
            0xAC => '?',
            0xAD => '.',
            0xAE => '-',
            0xB4 => '\'',
            0xB5 => '♂',
            0xB6 => '♀',
            0xB8 => ',',
            0xBA => '/',
            0xBB..=0xD4 => (b'A' + (c - 0xBB)) as char,
            0xD5..=0xEE => (b'a' + (c - 0xD5)) as char,
            _ => return None,
        };
        s.push(ch);
    }
    None
}

fn title_case(s: &str) -> String {
    if s.chars().any(|c| c.is_ascii_lowercase()) {
        return s.to_string();
    }
    let mut out = String::new();
    let mut start = true;
    for c in s.chars() {
        out.push(if start { c } else { c.to_ascii_lowercase() });
        start = !c.is_alphanumeric() && c != '\'';
    }
    out
}

fn info_ok(rom: &[u8], p: usize, n: usize) -> bool {
    // Hacks leave some lists switched off (rate 0) or blank (level 0); those still count.
    if rom.get(p + 1..p + 4) != Some(&[0, 0, 0][..]) {
        return false;
    }
    let Some(m) = rp(rom, p + 4) else { return false };
    if m + n * 4 > rom.len() {
        return false;
    }
    (0..n).all(|i| {
        let (lo, hi, sp) = (rom[m + i * 4], rom[m + i * 4 + 1], u16le(rom, m + i * 4 + 2));
        lo <= hi && hi <= 100 && sp < 2000 && (lo == 0 || sp != 0)
    })
}

impl Gen3Rom {
    pub fn read(path: &Path) -> Option<Gen3Rom> {
        let rom = std::fs::read(path).ok()?;
        let wild = find_wild(&rom)?;
        let species_names = find_species_names(&rom);
        let map_names = find_map_names(&rom);
        Some(Gen3Rom { rom, wild, species_names, map_names })
    }

    pub fn species(&self, id: u16) -> String {
        self.species_names
            .and_then(|(o, w)| g3_text(&self.rom, o + id as usize * w, w))
            .filter(|s| !s.trim().is_empty())
            .map(|s| title_case(&s))
            .unwrap_or_else(|| format!("#{id}"))
    }

    /// Name of a region map section (FireRed's names start at section 0x58).
    pub fn mapsec_name(&self, sec: u8) -> Option<String> {
        let (o, n) = self.map_names?;
        let i = (sec as usize).checked_sub(0x58).filter(|i| *i < n)?;
        g3_text(&self.rom, rp(&self.rom, o + 4 * i)?, 32).map(|s| title_case(&s))
    }

    /// gMapGroups, found from the map the player is on: its header (a RAM copy) is
    /// matched in the ROM, then the pointer to it, then the pointer to that group.
    pub fn find_map_groups(&self, group: u8, num: u8, header: &[u8]) -> Option<usize> {
        let rom = &self.rom;
        let mut at = 0;
        while let Some(i) = find(&rom[at..], header) {
            let h = at + i;
            at = h + 1;
            if h % 4 != 0 {
                continue;
            }
            let hp = (h as u32 + 0x0800_0000).to_le_bytes();
            let mut a2 = 0;
            while let Some(j) = find(&rom[a2..], &hp) {
                let loc = a2 + j;
                a2 = loc + 1;
                let Some(arr) = loc.checked_sub(4 * num as usize) else { continue };
                let ap = (arr as u32 + 0x0800_0000).to_le_bytes();
                let mut a3 = 0;
                while let Some(k) = find(&rom[a3..], &ap) {
                    let loc2 = a3 + k;
                    a3 = loc2 + 1;
                    if let Some(t) = loc2.checked_sub(4 * group as usize) {
                        if loc2 % 4 == 0 && self.check_groups(t) {
                            return Some(t);
                        }
                    }
                }
            }
        }
        None
    }

    fn check_groups(&self, t: usize) -> bool {
        let good = self.wild.iter().filter(|w| self.header(t, w.0, w.1).is_some()).count();
        good * 10 >= self.wild.len() * 9
    }

    fn header(&self, groups: usize, g: u8, n: u8) -> Option<usize> {
        let gp = rp(&self.rom, groups + 4 * g as usize)?;
        let h = rp(&self.rom, gp + 4 * n as usize)?;
        (h + 0x1C <= self.rom.len()).then_some(h)
    }

    pub fn mapsec_of(&self, groups: usize, g: u8, n: u8) -> Option<u8> {
        self.header(groups, g, n).map(|h| self.rom[h + 0x14])
    }

    fn slots(&self, infos: &[Option<usize>; 4]) -> Vec<Slot> {
        let rom = &self.rom;
        let mut v: Vec<Slot> = Vec::new();
        let mut take = |info: Option<usize>, n: usize, f: &dyn Fn(usize) -> (&'static str, u32)| {
            let Some(p) = info else { return };
            if rom[p] == 0 {
                return; // switched off
            }
            let Some(m) = rp(rom, p + 4) else { return };
            for k in 0..n {
                let o = m + 4 * k;
                if o + 4 > rom.len() {
                    return;
                }
                let (method, rate) = f(k);
                if rom[o] > 0 {
                    v.push((method, u16le(rom, o + 2), rom[o], rom[o + 1], rate, ""));
                }
            }
        };
        take(infos[0], 12, &|k| ("walk", GRASS[k]));
        take(infos[1], 5, &|k| ("surf", FIVE[k]));
        take(infos[2], 5, &|k| ("rock-smash", FIVE[k]));
        take(infos[3], 10, &|k| match k {
            0 => ("old-rod", 70),
            1 => ("old-rod", 30),
            2 => ("good-rod", 60),
            3 | 4 => ("good-rod", 20),
            _ => ("super-rod", [40, 40, 15, 4, 1][k - 5]),
        });
        v
    }

    /// The guide: every wild area, named by its map section where `groups` is known.
    pub fn guide(&self, groups: Option<usize>) -> &'static [Location] {
        let names = |n: u16| self.species(n);
        let mut areas = Vec::new();
        for (g, n, infos) in &self.wild {
            let place = groups
                .and_then(|t| self.mapsec_of(t, *g, *n))
                .and_then(|s| self.mapsec_name(s))
                .unwrap_or_else(|| format!("Area {g}.{n}"));
            areas.push((place, String::new(), rows(&self.slots(infos), &names)));
        }
        assemble(areas)
    }
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    let first = needle[0];
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        match hay[i..hay.len() - needle.len() + 1].iter().position(|&b| b == first) {
            Some(j) => {
                i += j;
                if &hay[i..i + needle.len()] == needle {
                    return Some(i);
                }
                i += 1;
            }
            None => return None,
        }
    }
    None
}

/// gWildMonHeaders: 20-byte {group, num, pad, 4 info pointers} records ending in group
/// 0xFF; every info's Pokémon list must look right. The longest such table wins.
fn find_wild(rom: &[u8]) -> Option<Vec<(u8, u8, [Option<usize>; 4])>> {
    let mut best: Option<Vec<(u8, u8, [Option<usize>; 4])>> = None;
    let mut o = 0;
    while o + 20 * 8 < rom.len() {
        let mut v = Vec::new();
        let mut p = o;
        let mut ended = false;
        while p + 20 <= rom.len() {
            if rom[p] == 0xFF {
                ended = true;
                break;
            }
            let mut infos = [None; 4];
            let mut bad = false;
            for (k, n) in [12, 5, 5, 10].into_iter().enumerate() {
                let raw = u32le(rom, p + 4 + 4 * k);
                if raw == 0 {
                    continue;
                }
                match rp(rom, p + 4 + 4 * k) {
                    Some(q) if info_ok(rom, q, n) => infos[k] = Some(q),
                    _ => bad = true,
                }
            }
            if bad || rom[p + 2] != 0 || rom[p + 3] != 0 {
                break;
            }
            v.push((rom[p], rom[p + 1], infos));
            p += 20;
        }
        let full = v.iter().filter(|w| w.2.iter().any(|x| x.is_some())).count();
        if ended && v.len() >= 20 && full * 10 >= v.len() * 8 {
            if best.as_ref().map(|b| v.len() > b.len()).unwrap_or(true) {
                best = Some(v);
            }
            o = p + 20;
        } else {
            o += 4;
        }
    }
    best
}

/// gSpeciesNames: "BULBASAUR" (or "Bulbasaur") with "IVYSAUR" one entry later; in a
/// hack with its own species order, the table that starts "??????????".
pub fn find_species_names(rom: &[u8]) -> Option<(usize, usize)> {
    bulbasaur_names(rom).or_else(|| crate::dexdata::g3_names_by_shape(rom))
}

fn bulbasaur_names(rom: &[u8]) -> Option<(usize, usize)> {
    let enc = |t: &str| -> Vec<u8> {
        t.bytes().map(|c| if c.is_ascii_uppercase() { 0xBB + (c - b'A') } else { 0xD5 + (c - b'a') }).chain([0xFF]).collect()
    };
    for (a, b) in [("BULBASAUR", "IVYSAUR"), ("Bulbasaur", "Ivysaur")] {
        let (na, nb) = (enc(a), enc(b));
        let mut at = 0;
        while let Some(i) = find(&rom[at..], &na) {
            let o = at + i;
            at = o + 1;
            for w in [11usize, 12, 13] {
                if rom.get(o + w..o + w + nb.len()) == Some(&nb[..]) && o >= w {
                    return Some((o - w, w));
                }
            }
        }
    }
    None
}

/// The map-section name table: the longest run of pointers to short names, most of
/// them towns, cities and routes.
fn find_map_names(rom: &[u8]) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize, usize)> = None;
    let mut o = 0;
    while o + 4 <= rom.len() {
        let mut k = 0;
        let mut placey = 0;
        loop {
            let Some(p) = rp(rom, o + 4 * k) else { break };
            match g3_text(rom, p, 32) {
                Some(s) if s.len() >= 3 => {
                    let l = s.to_lowercase();
                    if l.contains("town") || l.contains("city") || l.contains("route") || l.contains("island") {
                        placey += 1;
                    }
                    k += 1;
                }
                _ => break,
            }
        }
        if k >= 60 {
            if placey * 4 >= k && best.map(|b| placey > b.2).unwrap_or(true) {
                best = Some((o, k, placey));
            }
            o += 4 * k;
        } else {
            o += 4;
        }
    }
    best.map(|b| (b.0, b.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(locs: &[Location], want: &[&str]) {
        println!("{} places", locs.len());
        for l in locs.iter().filter(|l| want.iter().any(|w| l.name == *w)).chain(locs.iter().take(2)) {
            println!("== {}", l.name);
            for a in &l.areas {
                for e in &a.encs {
                    println!("  [{}] {:<20} {:>3}-{:<3} {:>6}%  {}", e.method, e.display_name(), e.min, e.max, e.rate, e.note);
                }
            }
        }
    }

    /// cargo test --release real_roms -- --ignored --nocapture (paths in LG_* env vars)
    #[test]
    #[ignore]
    fn real_roms() {
        if let Ok(p) = std::env::var("LG_GEN3") {
            let t = std::time::Instant::now();
            let g = Gen3Rom::read(Path::new(&p)).expect("gen3 read");
            println!("gen3: {} wild maps in {:?}; species 1 = {}, map 0x58 = {:?}", g.wild.len(), t.elapsed(), g.species(1), g.mapsec_name(0x58));
            show(g.guide(None), &[]);
        }
        for (var, places) in [("LG_BW", crate::routes::PLACES_BW), ("LG_B2", crate::routes::PLACES_B2)] {
            if let Ok(p) = std::env::var(var) {
                let d = bw_data(Path::new(&p)).expect("bw read");
                let pl = crate::routes::place_table(places);
                show(bw_guide(&d, &pl), &["Route 1", "Route 4"]);
            }
        }
    }

    #[test]
    fn rows_fold() {
        let slots: Vec<Slot> = vec![("walk", 16, 2, 2, 20, "Morning"), ("walk", 16, 3, 3, 20, "Day"), ("walk", 163, 2, 2, 40, "Night")];
        let r = rows(&slots, &|n| n.to_string());
        assert_eq!(r[1].species, 16);
        assert_eq!(r[1].note, "Day / Morning");
        assert_eq!(r[0].note, "Night");
    }
}
