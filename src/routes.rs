//! The route guide: every wild Pokémon in every area of the official games, built in
//! (data/encounters.tsv, from PokeAPI), plus a live read of where the player is and
//! what's in their party, straight from the running game's memory.
//!
//! Memory locations are the ones PokeDaisy's companion uses (GPL-3.0, keewhi/pokedaisy-brick;
//! the DS map-number -> place-name tables in data/places_*.tsv come from it too).

use crate::bank::dex::dex;
use crate::config::{expand, Game};
use crate::retro::Core;
use std::collections::HashMap;
use std::io::Read;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

static ENCOUNTERS: &str = include_str!("../data/encounters.tsv");
static GEN3_MAPSEC: &str = include_str!("../data/gen3_mapsec.tsv");
static PLACES_PT: &str = include_str!("../data/places_platinum.tsv");
static PLACES_HG: &str = include_str!("../data/places_heartgold.tsv");
pub static PLACES_BW: &str = include_str!("../data/places_black.tsv");
pub static PLACES_B2: &str = include_str!("../data/places_black2.tsv");
static PLACES_SM: &str = include_str!("../data/places_sm.tsv");

pub struct Enc {
    pub method: &'static str,
    pub species: u16,
    pub min: u8,
    pub max: u8,
    pub rate: &'static str,
    pub note: &'static str,
    /// The game's own name for the Pokémon (ROM hacks); "" = the built-in name.
    pub name: &'static str,
}

impl Enc {
    pub fn display_name(&self) -> String {
        if self.name.is_empty() { species_name(self.species) } else { self.name.to_string() }
    }
}

pub struct Area {
    /// "" for a location with one area, else e.g. "B1F".
    pub name: &'static str,
    pub encs: Vec<Enc>,
}

pub struct Location {
    pub name: &'static str,
    pub areas: Vec<Area>,
}

/// "Route 10" after "Route 9": compares runs of digits as numbers.
fn natural_key(s: &str) -> Vec<(String, u32)> {
    let mut out = Vec::new();
    let mut text = String::new();
    let mut num = String::new();
    for c in s.chars() {
        if c.is_ascii_digit() {
            num.push(c);
        } else {
            if !num.is_empty() {
                out.push((std::mem::take(&mut text), num.parse().unwrap_or(0)));
                num.clear();
            }
            text.push(c.to_ascii_lowercase());
        }
    }
    out.push((text, num.parse().unwrap_or(0)));
    out
}

/// All locations with wild Pokémon in one game version (PokeAPI's version identifier).
pub fn locations(version: &str) -> &'static [Location] {
    static CACHE: OnceLock<Mutex<HashMap<String, &'static [Location]>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(v) = c.get(version) {
        return v;
    }
    let mut locs: Vec<Location> = Vec::new();
    let mut index: HashMap<&'static str, usize> = HashMap::new();
    for line in ENCOUNTERS.lines() {
        if line.starts_with('#') {
            continue;
        }
        let f: Vec<&'static str> = line.split('\t').collect();
        // "?" rows have no place (event gifts like the Pokémon Ranger egg): left out.
        if f.len() < 9 || f[0] != version || f[1] == "?" || f[1].is_empty() {
            continue;
        }
        let li = *index.entry(f[1]).or_insert_with(|| {
            locs.push(Location { name: f[1], areas: Vec::new() });
            locs.len() - 1
        });
        let loc = &mut locs[li];
        let ai = match loc.areas.iter().position(|a| a.name == f[2]) {
            Some(i) => i,
            None => {
                loc.areas.push(Area { name: f[2], encs: Vec::new() });
                loc.areas.len() - 1
            }
        };
        loc.areas[ai].encs.push(Enc {
            method: f[3],
            species: f[4].parse().unwrap_or(0),
            min: f[5].parse().unwrap_or(0),
            max: f[6].parse().unwrap_or(0),
            rate: f[7],
            note: f[8],
            name: "",
        });
    }
    sort_locations(&mut locs);
    let leaked: &'static [Location] = Box::leak(locs.into_boxed_slice());
    c.insert(version.to_string(), leaked);
    leaked
}

/// Natural order for places; within each area, grass before water before one-offs.
/// Every source of places (the built-in tables, a ROM hack's own) passes through here,
/// so this is also where their names get tidied with `place_name`.
pub fn sort_locations(locs: &mut [Location]) {
    fn tidy(s: &'static str) -> &'static str {
        let t = place_name(s);
        if t == s { s } else { Box::leak(t.into_boxed_str()) }
    }
    for l in locs.iter_mut() {
        l.name = tidy(l.name);
        for a in &mut l.areas {
            a.name = tidy(a.name);
        }
    }
    locs.sort_by_key(|l| natural_key(l.name));
    for l in locs.iter_mut() {
        for a in &mut l.areas {
            a.encs.sort_by_key(|e| method_rank(e.method)); // stable: keeps rate order within a method
        }
    }
}

/// A place or area name in Title Case, however its source wrote it: PokeAPI's
/// slug-made names ("North Of Route 124", "Bills House", "1fsmall Room", "Game Freak Hq"),
/// a ROM's shouting ("ROUTE 101") or plain lower case ("Soaring in the sky").
pub fn place_name(s: &str) -> String {
    const SMALL: [&str; 9] = ["of", "and", "the", "in", "to", "at", "on", "for", "or"];
    const OWNED: [&str; 3] = ["House", "Den", "Chamber"];
    // Shouting ROM text first, then split words PokeAPI glued together ("1fsmall").
    let s = if s.chars().any(|c| c.is_lowercase()) { s.to_string() } else { title_words(&s.to_lowercase()) };
    let mut words: Vec<String> = Vec::new();
    for w in s.split_whitespace() {
        match w.to_lowercase().strip_suffix("small") {
            Some(head) if !head.is_empty() => {
                words.push(head.to_string());
                words.push("Small".into());
            }
            _ => words.push(w.to_string()),
        }
    }
    let n = words.len();
    let mut out: Vec<String> = Vec::with_capacity(n);
    for i in 0..n {
        let w = &words[i];
        let low = w.to_lowercase();
        let next = words.get(i + 1).map(String::as_str).unwrap_or("");
        let is_floor = {
            let d = low.strip_prefix('b').unwrap_or(&low);
            d.len() > 1 && d.ends_with('f') && d[..d.len() - 1].chars().all(|c| c.is_ascii_digit())
        };
        let t = if is_floor {
            w.to_uppercase()
        } else if i > 0 && i + 1 < n && SMALL.contains(&low.as_str()) {
            low
        } else if low == "plus" && out.last().is_some_and(|p| p.chars().all(|c| c.is_ascii_digit())) {
            // "26 Plus Different Unown Caught" → "26+ …"
            if let Some(p) = out.last_mut() {
                p.push('+');
            }
            continue;
        } else if i == 1 && n > 2 && w.chars().all(|c| c.is_ascii_digit()) && out[0].chars().all(|c| c.is_ascii_digit()) {
            // "0 9 Different Unown Caught" → "0–9 …"
            out[0] = format!("{}–{w}", out[0]);
            continue;
        } else {
            match low.as_str() {
                "ss" if next.eq_ignore_ascii_case("anne") => "S.S.".into(),
                "hq" | "pwt" | "se" | "sw" | "ne" | "nw" | "oras" => w.to_uppercase(),
                "mt" => "Mt.".into(),
                "co" if i > 0 => "Co.".into(),
                "pokemon" => "Pokémon".into(),
                "poke" => "Poké".into(),
                "groundon" => "Groudon".into(),
                "trainers" if next.eq_ignore_ascii_case("school") => "Trainers’".into(),
                _ if OWNED.contains(&next) && w.len() > 3 && w.ends_with('s') && !w.ends_with("ss") && w != "Viapos" && w.chars().all(char::is_alphabetic) => {
                    format!("{}’s", &w[..w.len() - 1])
                }
                _ => w.clone(),
            }
        };
        out.push(t);
    }
    title_words(&out.join(" "))
}

/// Capitalises each all-lower-case word ("sky" → "Sky"), leaving the small words
/// `place_name` lowered (not first) and every word that has a capital already.
fn title_words(s: &str) -> String {
    const SMALL: [&str; 9] = ["of", "and", "the", "in", "to", "at", "on", "for", "or"];
    s.split(' ')
        .enumerate()
        .map(|(i, w)| {
            let mut c = w.chars();
            match c.next() {
                Some(f) if f.is_lowercase() && (i == 0 || !SMALL.contains(&w)) => f.to_uppercase().chain(c).collect(),
                _ => w.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The order methods are listed in: what you meet walking first, gifts and one-offs last.
fn method_rank(m: &str) -> usize {
    const ORDER: [&str; 20] = [
        "walk", "dark-grass", "grass-spots", "cave-spots", "bridge-spots", "yellow-flowers", "purple-flowers", "red-flowers",
        "rough-terrain", "horde", "sos", "surf", "surf-spots", "old-rod", "good-rod", "super-rod", "super-rod-spots",
        "rock-smash", "headbutt", "honey-tree",
    ];
    ORDER.iter().position(|x| *x == m).unwrap_or(match m {
        "gift" | "gift-egg" | "static" | "npc-trade" => 40,
        _ => 30,
    })
}

/// How each encounter method reads in the guide.
pub fn method_label(m: &str) -> &str {
    match m {
        "walk" => "Grass & Caves",
        "dark-grass" => "Dark Grass",
        "grass-spots" => "Shaking Grass",
        "cave-spots" => "Dust Clouds",
        "bridge-spots" => "Bridge Shadows",
        "surf" => "Surfing",
        "surf-spots" => "Rippling Water (Surfing)",
        "old-rod" => "Old Rod",
        "good-rod" => "Good Rod",
        "super-rod" => "Super Rod",
        "super-rod-spots" => "Rippling Water (Super Rod)",
        "rock-smash" => "Rock Smash",
        "headbutt" | "headbutt-low" | "headbutt-normal" | "headbutt-high" => "Headbutt Trees",
        "gift" => "Gifts",
        "gift-egg" => "Gift Eggs",
        "static" | "overworld-special" => "One-Time Encounters",
        "roaming-grass" | "roaming-water" | "wanderer" | "wanderer-water" => "Roaming",
        "honey-tree" => "Honey Trees",
        "sos" | "sos-from-bubbling-spot" => "SOS Calls",
        "island-scan" => "Island Scan",
        "bubbling-spots" => "Bubbling Spots (Fishing)",
        "berry-trees" => "Berry Trees",
        "npc-trade" => "In-Game Trades",
        "horde" => "Horde Encounters",
        "yellow-flowers" => "Yellow Flowers",
        "purple-flowers" => "Purple Flowers",
        "red-flowers" => "Red Flowers",
        "rough-terrain" => "Rough Terrain",
        "seaweed" => "Seaweed (Diving)",
        "devon-scope" => "Devon Scope",
        "feebas-tile-fishing" => "Feebas Tiles (Fishing)",
        "squirt-bottle" => "Squirt Bottle",
        "wailmer-pail" => "Wailmer Pail",
        "pokeflute" => "Poké Flute",
        "hidden-grotto" => "Hidden Grottos",
        _ => m,
    }
}

fn norm(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'é' | 'É' => 'e',
            c => c.to_ascii_lowercase(),
        })
        .filter(|c| c.is_ascii_alphanumeric())
        .collect()
}

/// The location in `version` whose name matches a place name the game showed.
#[cfg(test)]
pub fn find_location(version: &str, place: &str) -> Option<usize> {
    find_in(locations(version), place)
}

fn find_in(locs: &[Location], place: &str) -> Option<usize> {
    let n = norm(place);
    if n.is_empty() {
        return None;
    }
    locs.iter()
        .position(|l| norm(l.name) == n)
        .or_else(|| locs.iter().position(|l| norm(l.name).trim_start_matches("mount") == n.trim_start_matches("mt")))
}

#[cfg(test)]
pub fn place_table(text: &'static str) -> HashMap<u32, &'static str> {
    table(text)
}

fn table(text: &'static str) -> HashMap<u32, &'static str> {
    text.lines()
        .filter_map(|l| l.split_once('\t'))
        .filter_map(|(a, b)| Some((a.parse().ok()?, b)))
        .collect()
}

// ---- which game is this ------------------------------------------------------

fn rom_head(path: &std::path::Path) -> Vec<u8> {
    let mut b = vec![0u8; 0x200];
    let n = std::fs::File::open(path).and_then(|mut f| f.read(&mut b)).unwrap_or(0);
    b.truncate(n);
    b
}

/// A 3DS image's product code ("CTR-P-EK2A"), from its NCCH header (.3ds / .cci / .cxi).
fn ctr_product(path: &std::path::Path) -> Option<Vec<u8>> {
    use std::io::{Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let mut h = [0u8; 0x200];
    f.read_exact(&mut h).ok()?;
    if &h[0x100..0x104] == b"NCSD" {
        let base = u32::from_le_bytes(h[0x120..0x124].try_into().ok()?) as u64 * 0x200;
        f.seek(SeekFrom::Start(base)).ok()?;
        f.read_exact(&mut h).ok()?;
    }
    (&h[0x100..0x104] == b"NCCH").then(|| h[0x150..0x160].to_vec())
}

/// The PokeAPI version identifier for an official game, from its ROM header (GBA/DS)
/// or its title (3DS). None for ROM hacks: they change their wild Pokémon.
pub fn version_for(game: &Game) -> Option<&'static str> {
    if is_hack(game) {
        return None;
    }
    base_version(game)
}

/// The official game a ROM is (or, for a hack, is built on).
pub(crate) fn base_version(game: &Game) -> Option<&'static str> {
    match game.system.as_str() {
        "gba" => {
            let h = rom_head(&expand(&game.path));
            crate::official::game_by_code("gba", h.get(0xAC..0xAF)?).map(|g| g.id)
        }
        "nds" => {
            let h = rom_head(&expand(&game.path));
            crate::official::game_by_code("nds", h.get(0x0C..0x0F)?).map(|g| g.id)
        }
        "3ds" => {
            let t = game.title.to_lowercase();
            let has = |w: &str| t.split(|c: char| !c.is_alphanumeric()).any(|x| x == w);
            Some(if t.contains("alpha sapphire") {
                "alpha-sapphire"
            } else if t.contains("omega ruby") {
                "omega-ruby"
            } else if t.contains("ultra sun") {
                "ultra-sun"
            } else if t.contains("ultra moon") {
                "ultra-moon"
            } else if has("sun") {
                "sun"
            } else if has("moon") {
                "moon"
            } else if has("x") {
                "x"
            } else if has("y") {
                "y"
            } else {
                // A hack named its own way: the product code it kept ("CTR-P-EK2A").
                return crate::official::game_by_code("3ds", ctr_product(&expand(&game.path))?.get(6..9)?).map(|g| g.id);
            })
        }
        _ => None,
    }
}

// ---- live reads ---------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct PartyMon {
    pub species: u16,
    pub level: u8,
    pub hp: u16,
    pub max_hp: u16,
    pub shiny: bool,
    pub egg: bool,
    /// Personality value: tells one Pokémon from another of its species.
    pub pid: u32,
    /// Move ids (0 = empty slot).
    pub moves: [u16; 4],
    /// Trainer ID and secret ID (SID in the high half). A wild Pokémon in battle has
    /// the player's, a trainer's Pokémon its trainer's.
    pub ot: u32,
    /// 3DS games: the day it was met (year - 2000, month, day); zeros elsewhere.
    pub met: [u8; 3],
}

#[derive(Clone, Copy)]
enum Reader {
    /// gMapHeader (region map section at +0x14), gPlayerParty, gPlayerPartyCount, and
    /// SaveBlock2 (trainer ID at +0xA): a pointer to it, or (Ruby / Sapphire) itself.
    Gen3 { map_header: u32, party: u32, count: u32, sb2: u32, sb2_ptr: bool },
    /// sSaveDataPtr, the save body's offset, the Location, Party and trainer ID inside it.
    Gen4 { save_ptr: u32, body: u32, location: u32, party: u32, tid: u32 },
    /// The GameSystem pointer (live zone) and SaveControl pointer (party).
    Gen5 { game_system: u32, save_control: u32 },
    /// A GBA hack: SaveBlock1 pointer (map group / number at +4 / +5) and gMapHeader.
    Gen3Hack { sb1_ptr: u32, map_header: u32 },
    /// 3DS (Gen 6 / 7): the first party Pokémon (see `read_ctr_party`) and the place.
    Ctr { party: u32, max: u16, place: CtrPlace },
    None,
}

/// Where a 3DS game keeps the player's place.
#[derive(Clone, Copy)]
enum CtrPlace {
    /// X / Y, Omega Ruby / Alpha Sapphire: the place name the game last showed (UTF-16,
    /// in the game's language), after a u16 that is 1 once it's been set.
    Shown(u32),
    /// Sun / Moon, Ultra Sun / Ultra Moon: the list of 35 people on the map (each with its
    /// zone at +0x4C) and the zone table (0x54 bytes a zone, place-name id at +0x1C).
    Zone { people: u32, zones: u32 },
}

/// A hack's wild Pokémon, read from its ROM on a background thread.
enum RomData {
    Gen3(crate::romguide::Gen3Rom),
    Hgss(crate::romguide::HgssData),
    Bw(crate::romguide::BwData),
}

pub struct Tracker {
    pub version: Option<&'static str>,
    reader: Reader,
    places: HashMap<u32, &'static str>,
    /// The place name the game is showing right now.
    pub place: Option<String>,
    /// Index into `locations(version)` for `place`.
    pub location: Option<usize>,
    pub party: Vec<PartyMon>,
    /// GBA and DS games: the player's Trainer ID and Secret ID (SID in the high half), and
    /// (DS) where the save sits in memory (giftshiny.rs).
    pub player: Option<u32>,
    pub save_at: Option<u32>,
    /// Whether Lantern can follow the player in this game at all.
    pub live: bool,
    last: Instant,
    /// ROM hacks: the guide read from the game's own files.
    rom_locs: Option<&'static [Location]>,
    rom_data: Option<RomData>,
    rom_rx: Option<std::sync::mpsc::Receiver<Option<RomData>>>,
    last_try_groups: Instant,
    /// Still reading the ROM (or waiting for the game to load, for the parts that need RAM).
    pub rom_pending: bool,
}

const MAIN_RAM: std::ops::Range<u32> = 0x0200_0000..0x0240_0000;

impl Tracker {
    pub fn new(game: &Game) -> Tracker {
        let version = version_for(game);
        // DS hacks keep their base game's maps and memory layout, so Lantern can still
        // follow where you are and your party (GBA hacks like Unbound redo both).
        let base_any = base_version(game);
        let hack = version.is_none() && base_any.is_some();
        let base = base_any.filter(|_| version.is_some() || matches!(game.system.as_str(), "nds" | "3ds"));
        let (mut reader, places) = match base {
            Some("firered" | "leafgreen") => (Reader::Gen3 { map_header: 0x02036DFC, party: 0x02024284, count: 0x02024029, sb2: 0x0300500C, sb2_ptr: true }, table(GEN3_MAPSEC)),
            Some("emerald") => (Reader::Gen3 { map_header: 0x02037318, party: 0x020244EC, count: 0x020244E9, sb2: 0x03005D90, sb2_ptr: true }, table(GEN3_MAPSEC)),
            Some("ruby" | "sapphire") => (Reader::Gen3 { map_header: 0x0202E828, party: 0x03004360, count: 0x03004350, sb2: 0x02024EA4, sb2_ptr: false }, table(GEN3_MAPSEC)),
            Some("platinum") => (Reader::Gen4 { save_ptr: 0x021C0794, body: 0x14, location: 0x1280, party: 0x98, tid: 0x78 }, table(PLACES_PT)),
            // Heartfelt Gold grew the bag, moving the Location 0x1F0 further in (PokeDaisy's notes).
            Some("heartgold" | "soulsilver") if game.title.to_lowercase().contains("heartfelt") => {
                (Reader::Gen4 { save_ptr: 0x021D2228, body: 0x10, location: 0x1424, party: 0x90, tid: 0x74 }, table(PLACES_HG))
            }
            Some("heartgold" | "soulsilver") => (Reader::Gen4 { save_ptr: 0x021D2228, body: 0x10, location: 0x1234, party: 0x90, tid: 0x74 }, table(PLACES_HG)),
            Some("black") => (Reader::Gen5 { game_system: 0x02146248, save_control: 0x020A7298 }, table(PLACES_BW)),
            Some("white") => (Reader::Gen5 { game_system: 0x02146268, save_control: 0x020A72B8 }, table(PLACES_BW)),
            Some("black-2") => (Reader::Gen5 { game_system: 0x021410F4, save_control: 0x0209A338 }, table(PLACES_B2)),
            Some("white-2") => (Reader::Gen5 { game_system: 0x02141134, save_control: 0x0209A378 }, table(PLACES_B2)),
            Some("x" | "y") => (Reader::Ctr { party: 0x08CE_1CF8, max: 721, place: CtrPlace::Shown(0x08CF_A47E) }, HashMap::new()),
            Some("omega-ruby" | "alpha-sapphire") => {
                (Reader::Ctr { party: 0x08CF_727C, max: 721, place: CtrPlace::Shown(0x08D1_0392) }, HashMap::new())
            }
            Some("sun" | "moon") => {
                (Reader::Ctr { party: 0x3419_5E10, max: 807, place: CtrPlace::Zone { people: 0x3419_77C4, zones: 0x341B_B2C4 } }, table(PLACES_SM))
            }
            Some("ultra-sun" | "ultra-moon") => {
                (Reader::Ctr { party: 0x33F7_FA44, max: 807, place: CtrPlace::Zone { people: 0x33F8_1438, zones: 0x33FA_609C } }, table(PLACES_SM))
            }
            _ => (Reader::None, HashMap::new()),
        };
        // Hacks: read their wild Pokémon from the ROM, off the main thread.
        let mut rom_rx = None;
        if hack || (version.is_none() && game.system == "gba" && is_hack(game)) {
            let path = expand(&game.path);
            let kind = base_any.unwrap_or("");
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let d = match kind {
                    "heartgold" | "soulsilver" => crate::romguide::hgss_files(&path).map(RomData::Hgss),
                    "black" | "white" | "black-2" | "white-2" => crate::romguide::bw_data(&path).map(RomData::Bw),
                    "firered" | "leafgreen" | "emerald" | "ruby" | "sapphire" | "" => crate::romguide::Gen3Rom::read(&path).map(RomData::Gen3),
                    _ => None,
                };
                let _ = tx.send(d);
            });
            rom_rx = Some(rx);
            if game.system == "gba" {
                reader = match base_any {
                    Some("emerald") => Reader::Gen3Hack { sb1_ptr: 0x03005D8C, map_header: 0x02037318 },
                    Some("firered" | "leafgreen") => Reader::Gen3Hack { sb1_ptr: 0x03005008, map_header: 0x02036DFC },
                    _ => Reader::None,
                };
            }
        }
        Tracker {
            rom_pending: rom_rx.is_some(),
            rom_rx,
            rom_locs: None,
            rom_data: None,
            version,
            live: !matches!(reader, Reader::None),
            reader,
            places,
            place: None,
            location: None,
            party: Vec::new(),
            player: None,
            save_at: None,
            last: Instant::now() - Duration::from_secs(5),
            last_try_groups: Instant::now(),
        }
    }

    /// Whether Lantern reads the party in this game (for the Nuzlocke run).
    pub fn reads_party(&self) -> bool {
        !matches!(self.reader, Reader::None | Reader::Gen3Hack { .. })
    }

    /// How shiny starters and gifts are looked for in this game (giftshiny.rs).
    pub fn gift_watch(&self) -> Option<crate::giftshiny::Watch> {
        use crate::giftshiny::{Format, Watch};
        match self.reader {
            Reader::Gen3 { .. } => Some(Watch::Memory(Format::Gba)),
            Reader::Gen4 { .. } | Reader::Gen5 { .. } => Some(Watch::Memory(Format::Nds)),
            Reader::Ctr { .. } => Some(Watch::Party),
            Reader::Gen3Hack { .. } | Reader::None => None,
        }
    }

    /// Whether there's anything to show beside the game.
    pub fn has_panel(&self) -> bool {
        self.version.is_some() || self.live || self.rom_pending || self.rom_locs.is_some()
    }

    /// Hacks add species past the official ones.
    fn max_species(&self, official: u16) -> u16 {
        if self.version.is_some() { official } else { 2047 }
    }

    /// A Pokémon's name as this game spells it.
    pub fn species_label(&self, n: u16) -> String {
        match &self.rom_data {
            Some(RomData::Hgss(d)) => d.species(n),
            Some(RomData::Gen3(g)) => g.species(n),
            _ => species_name(n),
        }
    }

    /// Every place with wild Pokémon: the built-in tables, or the hack's own.
    pub fn locs(&self) -> &'static [Location] {
        match (self.version, self.rom_locs) {
            (Some(v), _) => locations(v),
            (None, Some(l)) => l,
            _ => &[],
        }
    }

    /// Builds a hack's guide once its ROM is read (and, where needed, the game is running).
    fn build_rom_guide(&mut self, core: &mut Core) {
        if let Some(rx) = &self.rom_rx {
            match rx.try_recv() {
                Ok(d) => {
                    self.rom_data = d;
                    self.rom_rx = None;
                    if self.rom_data.is_none() {
                        self.rom_pending = false;
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(_) => {
                    self.rom_rx = None;
                    self.rom_pending = false;
                }
            }
        }
        if self.rom_locs.is_some() || !self.rom_pending {
            return;
        }
        let Some(data) = &self.rom_data else { return };
        let locs = match data {
            RomData::Bw(d) => Some(crate::romguide::bw_guide(d, &self.places)),
            RomData::Hgss(files) => {
                // The map header table lives in the running game's RAM.
                let mut ram = vec![0u8; 0x30_0000];
                if !core.read_mem(0x0200_0000, &mut ram) {
                    return;
                }
                let n_headers = self.places.keys().max().map(|m| *m as usize + 1).unwrap_or(0);
                let Some(t) = crate::romguide::hgss_header_table(&ram, n_headers, files.len()) else {
                    self.rom_pending = false;
                    return;
                };
                let lookup = |h: usize| Some(ram[t + 24 * h] as usize).filter(|v| *v != 0xFF);
                Some(crate::romguide::hgss_guide(files, &lookup, &self.places))
            }
            RomData::Gen3(g) => {
                // Place names need the map table, found from the map the player is on.
                let Reader::Gen3Hack { sb1_ptr, map_header } = self.reader else {
                    self.rom_locs = Some(g.guide(None));
                    self.rom_pending = false;
                    return;
                };
                let Some(sb1) = core.read_u32(sb1_ptr).filter(|p| (0x0200_0000..0x0204_0000).contains(p)) else { return };
                let mut loc = [0u8; 2];
                let mut hdr = [0u8; 0x1C];
                if !core.read_mem(sb1 + 4, &mut loc) || !core.read_mem(map_header, &mut hdr) || hdr[..4] == [0; 4] {
                    return;
                }
                let groups = g.find_map_groups(loc[0], loc[1], &hdr);
                if groups.is_none() && self.last_try_groups.elapsed() < Duration::from_secs(20) {
                    return; // maybe mid-warp; try again for a while before settling for numbered areas
                }
                Some(g.guide(groups))
            }
        };
        self.rom_locs = locs;
        self.rom_pending = false;
        if let Some(p) = self.place.clone() {
            self.location = self.rom_locs.and_then(|l| find_in(l, &p));
        }
    }

    /// Re-reads the game's memory (at most a few times a second).
    pub fn poll(&mut self, core: &mut Core) {
        if !(self.live || self.rom_pending || self.reads_party()) || self.last.elapsed() < Duration::from_millis(400) {
            return;
        }
        self.last = Instant::now();
        self.build_rom_guide(core);
        let (place, party): (Option<String>, Vec<PartyMon>) = match self.reader {
            Reader::Gen3 { map_header, party, count, sb2, sb2_ptr } => {
                let sb2 = if sb2_ptr { core.read_u32(sb2).filter(|p| (0x0200_0000..0x0204_0000).contains(p)) } else { Some(sb2) };
                self.player = sb2.and_then(|a| core.read_u32(a + 0xA));
                let mut sec = [0u8; 1];
                let place = core
                    .read_mem(map_header + 0x14, &mut sec)
                    .then(|| self.places.get(&(sec[0] as u32)).map(|s| s.to_string()))
                    .flatten();
                (place, read_gen3_party(core, party, count))
            }
            Reader::Gen3Hack { map_header, .. } => {
                let mut sec = [0u8; 1];
                let place = match &self.rom_data {
                    Some(RomData::Gen3(g)) if core.read_mem(map_header + 0x14, &mut sec) => g.mapsec_name(sec[0]),
                    _ => None,
                };
                (place, Vec::new())
            }
            Reader::Gen4 { save_ptr, body, location, party, tid } => match core.read_u32(save_ptr).filter(|p| MAIN_RAM.contains(p)) {
                Some(p) => {
                    self.save_at = Some(p + body);
                    self.player = core.read_u32(p + body + tid);
                    let header = core.read_u32(p + body + location).unwrap_or(u32::MAX);
                    (self.places.get(&header).map(|s| s.to_string()), read_nds_party(core, p + body + party, 236, self.max_species(493)))
                }
                None => (None, Vec::new()),
            },
            Reader::Gen5 { game_system, save_control } => {
                let ptr = |core: &mut Core, a: u32| core.read_u32(a).filter(|p| MAIN_RAM.contains(p));
                let zone = ptr(core, game_system)
                    .and_then(|gs| ptr(core, gs + 0x1C))
                    .and_then(|gd| core.read_u16(gd + 0x114));
                let img = ptr(core, save_control).and_then(|sc| ptr(core, sc + 0x10)).and_then(|bs| ptr(core, bs + 0x34));
                let max = self.max_species(649);
                self.save_at = img;
                self.player = img.and_then(|img| core.read_u32(img + 0x19414));
                let party = img.map(|img| read_nds_party(core, img + 0x18E00, 220, max)).unwrap_or_default();
                (zone.and_then(|z| self.places.get(&(z as u32)).map(|s| s.to_string())), party)
            }
            Reader::Ctr { party, max, place } => {
                let place = match place {
                    CtrPlace::Shown(at) => read_shown_place(core, at),
                    CtrPlace::Zone { people, zones } => read_ctr_zone(core, people, zones).and_then(|p| self.places.get(&p).map(|s| s.to_string())),
                };
                (place, read_ctr_party(core, party, self.max_species(max)))
            }
            Reader::None => (None, Vec::new()),
        };
        // Keep the last good party while the game is mid-update (it decrypts in place).
        if !party.is_empty() || self.party.is_empty() {
            self.party = party;
        }
        // Map 0 and other unnamed maps read "Mystery Zone" (also what a not-yet-loaded save says).
        let place = place.filter(|p| !p.is_empty() && p != "Mystery Zone");
        if let Some(p) = place {
            if self.place.as_deref() != Some(p.as_str()) {
                self.location = find_in(self.locs(), &p);
                self.place = Some(p);
            }
        }
    }
}

/// 3DS party: six Pokémon objects 0x1E4 bytes apart, each its stored data (232 bytes,
/// encrypted) with its level and HP 0x158 bytes in (encrypted the same way). The same
/// in X / Y, Omega Ruby / Alpha Sapphire, Sun / Moon and Ultra Sun / Ultra Moon.
fn read_ctr_party(core: &mut Core, first: u32, max: u16) -> Vec<PartyMon> {
    let mut out = Vec::new();
    for k in 0..6 {
        let at = first + k * 0x1E4;
        let mut b = [0u8; 0x104];
        if !core.read_mem(at, &mut b[..0xE8]) || !core.read_mem(at + 0x158, &mut b[0xE8..]) {
            break;
        }
        match decode_pk67(&b, max).filter(|m| (1..=100).contains(&m.level) && m.hp <= m.max_hp) {
            Some(m) => out.push(m),
            None => break,
        }
    }
    out
}

/// The place name X / Y and Omega Ruby / Alpha Sapphire last showed. Empty until the game
/// shows one (a save state taken before that reads nothing until the next place or battle).
fn read_shown_place(core: &mut Core, at: u32) -> Option<String> {
    let mut b = [0u8; 2 + 64];
    if !core.read_mem(at - 2, &mut b) || b[..2] != [1, 0] {
        return None;
    }
    let units: Vec<u16> = b[2..].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
    String::from_utf16(&units).ok().filter(|s| !s.is_empty() && !s.chars().any(char::is_control))
}

/// Sun / Moon's place-name id for where the player is: the zone most people on the map
/// belong to (the player and the following Pokémon have none), looked up in the zone table.
/// People keep their zone through a battle.
fn read_ctr_zone(core: &mut Core, people: u32, zones: u32) -> Option<u32> {
    // The zone table is a heap block: "DU", then its size.
    let mut head = [0u8; 8];
    if !core.read_mem(zones - 0x30, &mut head) || head[..2] != *b"DU" {
        return None;
    }
    let count = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) / 0x54;
    let mut list = [0u8; 35 * 4];
    if !core.read_mem(people, &mut list) {
        return None;
    }
    let mut seen: HashMap<u32, u32> = HashMap::new();
    for p in list.chunks(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).filter(|&p| p != 0) {
        if let Some(z) = core.read_u32(p + 0x4C).filter(|&z| z < count) {
            *seen.entry(z).or_default() += 1;
        }
    }
    let zone = seen.into_iter().max_by_key(|&(z, n)| (n, std::cmp::Reverse(z)))?.0;
    core.read_u32(zones + zone * 0x54 + 0x1C)
}

/// One Pokémon in the 3DS games' format (PK6 / PK7): a party one (260 bytes) with its
/// stats, or a stored one (232 bytes), whose level comes from its experience and whose HP
/// isn't known (`hp` 1, `max_hp` 0).
pub(crate) fn decode_pk67(b: &[u8], max_species: u16) -> Option<PartyMon> {
    if b.len() < 0xE8 {
        return None;
    }
    let u = crate::bank::gen67::plain(b)?;
    let w16 = |o: usize| u16::from_le_bytes([u[o], u[o + 1]]);
    let w32 = |o: usize| u32::from_le_bytes([u[o], u[o + 1], u[o + 2], u[o + 3]]);
    let species = w16(0x08);
    if species == 0 || species > max_species {
        return None;
    }
    let (pid, ot) = (w32(0x18), w32(0x0C));
    let (level, hp, max_hp) = if u.len() >= 0x104 { (u[0xEC], w16(0xF0), w16(0xF2)) } else { (dex().level(species, w32(0x10)), 1, 0) };
    Some(PartyMon {
        species,
        level,
        hp,
        max_hp,
        shiny: ((ot & 0xFFFF) ^ (ot >> 16) ^ (pid & 0xFFFF) ^ (pid >> 16)) < 16,
        egg: (w32(0x74) >> 30) & 1 == 1,
        pid,
        moves: [0x5A, 0x5C, 0x5E, 0x60].map(w16),
        ot,
        met: [u[0xD4], u[0xD5], u[0xD6]],
    })
}

pub(crate) fn read_gen3_party(core: &mut Core, party: u32, count: u32) -> Vec<PartyMon> {
    let mut n = [0u8; 1];
    if !core.read_mem(count, &mut n) || n[0] == 0 || n[0] > 6 {
        return Vec::new();
    }
    read_gen3_party_n(core, party, n[0])
}

/// The first `n` Pokémon of a Gen 3 party array (empty slots skipped).
pub(crate) fn read_gen3_party_n(core: &mut Core, party: u32, n: u8) -> Vec<PartyMon> {
    let mut raw = vec![0u8; 600];
    if !core.read_mem(party, &mut raw) {
        return Vec::new();
    }
    (0..n.min(6) as usize)
        .filter_map(|i| {
            let b = &raw[i * 100..i * 100 + 100];
            let m = crate::bank::gen3::read_mon(b, true, String::new(), crate::bank::Place::Party(0))?;
            if m.problem.is_some() {
                return None;
            }
            Some(PartyMon {
                species: m.national.unwrap_or(0),
                level: m.level,
                hp: u16::from_le_bytes([b[0x56], b[0x57]]),
                max_hp: u16::from_le_bytes([b[0x58], b[0x59]]),
                shiny: m.shiny,
                egg: m.egg,
                pid: u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                moves: gen3_moves(b),
                ot: u32::from_le_bytes([b[4], b[5], b[6], b[7]]),
                met: [0; 3],
            })
        })
        .collect()
}

/// Gen 4 / Gen 5 Party { capacity, count, Pokémon[6] } (236 / 220 bytes each, encrypted).
pub(crate) fn read_nds_party(core: &mut Core, addr: u32, size: usize, max_species: u16) -> Vec<PartyMon> {
    let n = core.read_u32(addr + 4).unwrap_or(0);
    if n == 0 || n > 6 {
        return Vec::new();
    }
    let mut raw = vec![0u8; size * n as usize];
    if !core.read_mem(addr + 8, &mut raw) {
        return Vec::new();
    }
    raw.chunks(size).filter_map(|b| decode_pk45(b, max_species)).collect()
}

pub(crate) const BLOCKS: [&str; 24] = [
    "ABCD", "ABDC", "ACBD", "ACDB", "ADBC", "ADCB", "BACD", "BADC", "BCAD", "BCDA", "BDAC", "BDCA",
    "CABD", "CADB", "CBAD", "CBDA", "CDAB", "CDBA", "DABC", "DACB", "DBAC", "DBCA", "DCAB", "DCBA",
];

pub(crate) fn crypt(data: &mut [u8], seed: u32) {
    let mut s = seed;
    for w in data.chunks_exact_mut(2) {
        s = s.wrapping_mul(0x41C6_4E6D).wrapping_add(0x6073);
        let v = u16::from_le_bytes([w[0], w[1]]) ^ (s >> 16) as u16;
        w.copy_from_slice(&v.to_le_bytes());
    }
}

/// One party Pokémon in the DS games' format (PK4 / PK5).
pub(crate) fn decode_pk45(b: &[u8], max_species: u16) -> Option<PartyMon> {
    if b.len() < 0x88 {
        return None;
    }
    let pid = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let checksum = u16::from_le_bytes([b[6], b[7]]);
    let mut data = b[8..0x88].to_vec();
    crypt(&mut data, checksum as u32);
    let sum = data.chunks_exact(2).fold(0u16, |a, w| a.wrapping_add(u16::from_le_bytes([w[0], w[1]])));
    if sum != checksum {
        return None;
    }
    let order = BLOCKS[(((pid >> 13) & 31) % 24) as usize].as_bytes();
    let block = |c: u8| {
        let i = order.iter().position(|&x| x == c).unwrap_or(0);
        &data[i * 32..i * 32 + 32]
    };
    let a = block(b'A');
    let species = u16::from_le_bytes([a[0], a[1]]);
    if species == 0 || species > max_species {
        return None;
    }
    let otid = u32::from_le_bytes([a[4], a[5], a[6], a[7]]);
    let bb = block(b'B');
    let ivw = u32::from_le_bytes([bb[0x10], bb[0x11], bb[0x12], bb[0x13]]);
    let moves = [0, 2, 4, 6].map(|o| u16::from_le_bytes([bb[o], bb[o + 1]]));
    // Box-format Pokémon (no battle stats) read as level 0, 0 HP.
    let mut stats = vec![0u8; 10];
    if b.len() >= 0x94 {
        stats = b[0x88..b.len().min(0xEC)].to_vec();
        crypt(&mut stats, pid);
    }
    let shiny = ((otid & 0xFFFF) ^ (otid >> 16) ^ (pid & 0xFFFF) ^ (pid >> 16)) < 8;
    Some(PartyMon {
        species,
        level: stats[4],
        hp: u16::from_le_bytes([stats[6], stats[7]]),
        max_hp: u16::from_le_bytes([stats[8], stats[9]]),
        shiny,
        egg: (ivw >> 30) & 1 == 1,
        pid,
        moves,
        ot: otid,
        met: [0; 3],
    })
}

/// A Gen 3 Pokémon's moves (the Attacks substructure, decrypted).
fn gen3_moves(b: &[u8]) -> [u16; 4] {
    let w = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let key = w(0) ^ w(4);
    let i = crate::bank::gen3::ORDERS[(w(0) % 24) as usize].bytes().position(|c| c == b'A').unwrap_or(0);
    let a0 = w(0x20 + i * 12) ^ key;
    let a1 = w(0x20 + i * 12 + 4) ^ key;
    [a0 as u16, (a0 >> 16) as u16, a1 as u16, (a1 >> 16) as u16]
}

pub fn species_name(n: u16) -> String {
    dex().name(n)
}

pub fn is_hack(game: &Game) -> bool {
    // Test hook: LANTERN_TEST_AS_HACK reads any game the way a hack is read.
    game.kind.as_deref() == Some("hack") || game.patch.is_some() || std::env::var_os("LANTERN_TEST_AS_HACK").is_some()
}

/// The explanation shown in the guide for a game without data (by its era note).
pub const NO_DATA: &str = "Lantern couldn't find this game's wild Pokémon in its files. It reads them from FireRed-based GBA hacks (like Unbound) and HeartGold- or Black-based DS hacks; other hacks aren't supported yet.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_loads() {
        let fr = locations("firered");
        assert!(fr.iter().any(|l| l.name == "Route 1"));
        assert!(find_location("platinum", "Mt. Coronet").is_some());
        assert!(find_location("heartgold", "Route 29").is_some());
        assert!(find_location("black", "Route 1").is_some());
    }

    #[test]
    fn pk4_roundtrip() {
        // Build a fake party Pokémon, encrypt it the game's way, and read it back.
        let pid: u32 = 0x1234_5678;
        let mut plain = vec![0u8; 0x80];
        let order = BLOCKS[(((pid >> 13) & 31) % 24) as usize].as_bytes();
        let ai = order.iter().position(|&x| x == b'A').unwrap();
        plain[ai * 32..ai * 32 + 2].copy_from_slice(&25u16.to_le_bytes());
        let sum = plain.chunks_exact(2).fold(0u16, |a, w| a.wrapping_add(u16::from_le_bytes([w[0], w[1]])));
        let mut mon = vec![0u8; 236];
        mon[0..4].copy_from_slice(&pid.to_le_bytes());
        mon[6..8].copy_from_slice(&sum.to_le_bytes());
        let mut enc = plain.clone();
        crypt(&mut enc, sum as u32);
        mon[8..0x88].copy_from_slice(&enc);
        let mut st = vec![0u8; 236 - 0x88];
        st[4] = 17;
        st[6..8].copy_from_slice(&40u16.to_le_bytes());
        st[8..10].copy_from_slice(&52u16.to_le_bytes());
        crypt(&mut st, pid);
        mon[0x88..].copy_from_slice(&st);
        let m = decode_pk45(&mon, 493).unwrap();
        assert_eq!((m.species, m.level, m.hp, m.max_hp), (25, 17, 40, 52));
    }
}

/// Every place with wild Pokémon for a game, without running it (the library's Route
/// guide). ROM hacks are read from their own files; HeartGold-based hacks need the
/// running game for their map table, so they're only in the in-game guide.
pub fn offline(game: &Game) -> Result<&'static [Location], String> {
    if let Some(v) = version_for(game) {
        return Ok(locations(v));
    }
    if matches!(game.system.as_str(), "wine" | "native") {
        // Read once per game folder: the guide and the Dex both ask.
        static CACHE: OnceLock<Mutex<HashMap<std::path::PathBuf, Option<&'static [Location]>>>> = OnceLock::new();
        let dir = expand(&game.path).parent().map(std::path::Path::to_path_buf).unwrap_or_default();
        let found = if crate::bank::essentials::is_essentials(&dir) {
            let mut c = CACHE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
            *c.entry(dir.clone()).or_insert_with(|| crate::romguide::essentials_guide(&dir))
        } else {
            None
        };
        return found.ok_or_else(|| "This game's wild Pokémon aren't in files Lantern can read. Start the game and open Lantern's menu (Guide, Back + Start, or click both sticks): it shows where you are and, for Essentials games, what can appear there.".into());
    }
    let path = expand(&game.path);
    match base_version(game) {
        Some(b @ ("black" | "white" | "black-2" | "white-2")) => {
            let d = crate::romguide::bw_data(&path).ok_or("couldn't read this game's wild Pokémon")?;
            let places = table(if b.ends_with("-2") { PLACES_B2 } else { PLACES_BW });
            Ok(crate::romguide::bw_guide(&d, &places))
        }
        Some("heartgold" | "soulsilver") => Err("This hack's places are read while it runs: start the game and open Pause → Route guide.".into()),
        Some("firered" | "leafgreen" | "emerald" | "ruby" | "sapphire") | None if game.system == "gba" => {
            let g = crate::romguide::Gen3Rom::read(&path).ok_or("couldn't read this game's wild Pokémon")?;
            Ok(g.guide(None))
        }
        _ => Err(NO_DATA.into()),
    }
}

#[cfg(test)]
mod place_name_tests {
    use super::place_name;

    #[test]
    fn tidies_place_names() {
        for (a, b) in [
            ("North Of Route 124", "North of Route 124"),
            ("Between Pillars 1 And 2", "Between Pillars 1 and 2"),
            ("Bills House", "Bill’s House"),
            ("Zygardes Chamber", "Zygarde’s Chamber"),
            ("1fsmall Room", "1F Small Room"),
            ("Backsmall Room", "Back Small Room"),
            ("Game Freak Hq 1F", "Game Freak HQ 1F"),
            ("Silph Co 7F", "Silph Co. 7F"),
            ("Ss Anne Dock", "S.S. Anne Dock"),
            ("Mt Moon Square", "Mt. Moon Square"),
            ("Poke Mart", "Poké Mart"),
            ("Pokemon Center", "Pokémon Center"),
            ("Trainers School", "Trainers’ School"),
            ("0 9 Different Unown Caught", "0–9 Different Unown Caught"),
            ("26 Plus Different Unown Caught", "26+ Different Unown Caught"),
            ("Soaring in the sky", "Soaring in the Sky"),
            ("ROUTE 101", "Route 101"),
            ("MT. PYRE", "Mt. Pyre"),
            ("Pewter Museum Of Science", "Pewter Museum of Science"),
            ("Mt. Coronet", "Mt. Coronet"),
            ("Kala’e Bay", "Kala’e Bay"),
            ("B1F", "B1F"),
            ("Se", "SE"),
            ("Glass House", "Glass House"),
        ] {
            assert_eq!(place_name(a), b, "{a}");
        }
    }
}

#[cfg(test)]
#[test]
#[ignore]
fn print_place_name_changes() {
    let mut seen = std::collections::BTreeSet::new();
    for line in ENCOUNTERS.lines().skip(1) {
        let f: Vec<&str> = line.split('\t').collect();
        for n in [f[1], f[2]] {
            let t = place_name(n);
            if t != n && seen.insert(n.to_string()) {
                println!("{n}  =>  {t}");
            }
        }
    }
}
