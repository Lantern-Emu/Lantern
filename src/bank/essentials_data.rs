//! An Essentials game's own data, read from its compiled `Data` folder (what the game
//! itself loads) or, failing that, its PBS text files. Shared by the Bank (numbers in
//! older saves), the Dex and the route guide, so every Essentials version is handled in
//! one place:
//!
//! - names: Data/messages.dat, with Data/english.dat (the English translation some games
//!   ship) taking precedence list by list;
//! - map names: the same files' map-name list, else Data/MapInfos.rxdata (RPG Maker's map
//!   tree);
//! - wild Pokémon: Data/encounters.dat (map → [step chances, slot lists] up to v18;
//!   GameData::Encounter objects from v19), else PBS/encounters.txt (both layouts);
//! - species: Data/mons.dat (Reborn / Rejuvenation), Data/species.dat (v19+) or
//!   Data/dexdata.dat (up to v18: a 76-byte record per species).

use super::marshal::{load_all, Value};
use std::collections::HashMap;
use std::path::Path;

/// Lists in messages.dat (Essentials' MessageTypes).
pub const SPECIES: usize = 1;
pub const ENTRIES: usize = 3;
pub const MOVES: usize = 5;
pub const ITEMS: usize = 7;
pub const ABILITIES: usize = 10;
pub const MAP_NAMES: usize = 21;

/// Encounter types up to v18, in the order encounters.dat lists them, with the chance of
/// each slot (EncounterTypes::EnctypeChances).
const ENC_TYPES: [(&str, &[u32]); 13] = [
    ("Land", &[20, 20, 10, 10, 10, 10, 5, 5, 4, 4, 1, 1]),
    ("Cave", &[20, 20, 10, 10, 10, 10, 5, 5, 4, 4, 1, 1]),
    ("Water", &[60, 30, 5, 4, 1]),
    ("RockSmash", &[60, 30, 5, 4, 1]),
    ("OldRod", &[70, 30]),
    ("GoodRod", &[60, 20, 20]),
    ("SuperRod", &[40, 40, 15, 4, 1]),
    ("HeadbuttLow", &[30, 25, 20, 10, 5, 5, 4, 1]),
    ("HeadbuttHigh", &[30, 25, 20, 10, 5, 5, 4, 1]),
    ("LandMorning", &[20, 20, 10, 10, 10, 10, 5, 5, 4, 4, 1, 1]),
    ("LandDay", &[20, 20, 10, 10, 10, 10, 5, 5, 4, 4, 1, 1]),
    ("LandNight", &[20, 20, 10, 10, 10, 10, 5, 5, 4, 4, 1, 1]),
    ("BugContest", &[20, 20, 10, 10, 10, 10, 5, 5, 4, 4, 1, 1]),
];

/// Essentials' type numbers up to v18 (PBS/types.txt's usual order; 9 is "???").
const TYPE_ORDER: [&str; 19] = [
    "NORMAL", "FIGHTING", "FLYING", "POISON", "GROUND", "ROCK", "BUG", "GHOST", "STEEL", "QMARKS", "FIRE", "WATER", "GRASS", "ELECTRIC",
    "PSYCHIC", "ICE", "DRAGON", "DARK", "FAIRY",
];

fn data(game_dir: &Path, name: &str) -> Option<Vec<Value>> {
    load_all(&std::fs::read(game_dir.join("Data").join(name)).ok()?).ok()
}

fn str_of(v: &Value) -> Option<String> {
    v.str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// The game's text lists (messages.dat), English first where the game ships english.dat.
#[derive(Default)]
pub struct Messages {
    lists: Vec<Vec<Option<String>>>,
}

impl Messages {
    pub fn load(game_dir: &Path) -> Messages {
        let lists = |name: &str| -> Vec<Option<Vec<Option<String>>>> {
            let Some(v) = data(game_dir, name) else { return Vec::new() };
            let Some(top) = v.first().and_then(Value::array) else { return Vec::new() };
            top.iter().map(|l| l.array().map(|a| a.iter().map(str_of).collect())).collect()
        };
        let (base, english) = (lists("messages.dat"), lists("english.dat"));
        let n = base.len().max(english.len());
        let pick = |i: usize| -> Vec<Option<String>> {
            let e = english.get(i).cloned().flatten().unwrap_or_default();
            let b = base.get(i).cloned().flatten().unwrap_or_default();
            (0..e.len().max(b.len())).map(|j| e.get(j).cloned().flatten().or_else(|| b.get(j).cloned().flatten())).collect()
        };
        Messages { lists: (0..n).map(pick).collect() }
    }

    pub fn get(&self, list: usize, n: i64) -> Option<&str> {
        self.lists.get(list)?.get(usize::try_from(n).ok()?)?.as_deref()
    }

    pub fn list(&self, list: usize) -> &[Option<String>] {
        self.lists.get(list).map(Vec::as_slice).unwrap_or(&[])
    }
}

/// Map number → the name the game shows. Later sources win: the comments by each map
/// in PBS/encounters.txt, RPG Maker's map tree, PBS/map_metadata.txt (v19+), then the
/// game's (translated) map-name list. `\PN` (the player's name) reads "Player".
pub fn map_names(game_dir: &Path, msgs: &Messages) -> HashMap<i64, String> {
    let mut m: HashMap<i64, String> = HashMap::new();
    let pbs = |f: &str| std::fs::read(game_dir.join("PBS").join(f)).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    for l in pbs("encounters.txt").lines() {
        let l = l.trim().trim_start_matches('\u{feff}');
        let Some((head, name)) = l.split_once('#') else { continue };
        let head = head.trim().trim_start_matches('[').trim_end_matches(']');
        if let (Ok(id), false) = (head.split(',').next().unwrap_or("").trim().parse::<i64>(), name.trim().is_empty()) {
            m.insert(id, name.trim().to_string());
        }
    }
    if let Some(Value::Hash(h)) = data(game_dir, "MapInfos.rxdata").as_ref().and_then(|v| v.first()) {
        for (k, info) in h.iter() {
            if let (Some(id), Some(name)) = (k.int(), info.ivar("@name").and_then(str_of)) {
                m.insert(id, name);
            }
        }
    }
    for sec in super::essentials::pbs_sections(&pbs("map_metadata.txt")) {
        if let (Ok(id), Some(name)) = (sec.head.parse::<i64>(), sec.get("Name")) {
            m.insert(id, name.to_string());
        }
    }
    for (i, n) in msgs.list(MAP_NAMES).iter().enumerate() {
        if let Some(n) = n {
            m.insert(i as i64, n.clone());
        }
    }
    for n in m.values_mut() {
        if n.contains("\\PN") {
            *n = n.replace("\\PN", "Player");
        }
    }
    m
}

/// A species as an encounter or save names it: the game's own number, or its internal
/// name (:PIDGEY).
#[derive(Clone, Debug, PartialEq)]
pub enum Sp {
    Num(i64),
    Name(String),
}

/// One encounter slot: (method as Essentials names it, species, min level, max level,
/// weight). Weights are percentages up to v18, relative weights from v19.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub method: String,
    pub species: Sp,
    pub min: u8,
    pub max: u8,
    pub weight: u32,
}

fn sp_of(v: &Value) -> Option<Sp> {
    match v {
        Value::Int(n) if *n > 0 => Some(Sp::Num(*n)),
        Value::Sym(s) => Some(Sp::Name(s.to_string())),
        Value::Str(_) => v.str().map(Sp::Name),
        _ => None,
    }
}

fn lvl(v: Option<&Value>) -> Option<u8> {
    v.and_then(Value::int).map(|n| n.clamp(1, 255) as u8)
}

/// Every map's wild Pokémon, map number first.
pub fn encounters(game_dir: &Path) -> Vec<(i64, Vec<Slot>)> {
    let mut out = data(game_dir, "encounters.dat").and_then(|v| v.into_iter().next()).map(|v| compiled_encounters(&v)).unwrap_or_default();
    if out.is_empty() {
        if let Ok(b) = std::fs::read(game_dir.join("PBS/encounters.txt")) {
            out = text_encounters(&String::from_utf8_lossy(&b));
        }
    }
    out.retain(|(_, s)| !s.is_empty());
    out.sort_by_key(|(m, _)| *m);
    out
}

fn compiled_encounters(v: &Value) -> Vec<(i64, Vec<Slot>)> {
    let Value::Hash(h) = v else { return Vec::new() };
    let mut out = Vec::new();
    for (key, e) in h.iter() {
        // v19+: GameData::Encounter (@map, @version, @types {type => [[weight, species, min, max]]}).
        if let Some(map) = e.ivar("@map").and_then(Value::int) {
            if e.ivar("@version").and_then(Value::int).unwrap_or(0) != 0 {
                continue;
            }
            let mut slots = Vec::new();
            if let Some(Value::Hash(types)) = e.ivar("@types") {
                for (t, list) in types.iter() {
                    let method = match t {
                        Value::Sym(s) => s.to_string(),
                        other => other.str().unwrap_or_default(),
                    };
                    for s in list.array().unwrap_or(&[]) {
                        let f = s.array().unwrap_or(&[]);
                        let (Some(sp), Some(min)) = (f.get(1).and_then(sp_of), lvl(f.get(2))) else { continue };
                        let max = lvl(f.get(3)).unwrap_or(min);
                        slots.push(Slot { method: method.clone(), species: sp, min, max, weight: f.first().and_then(Value::int).unwrap_or(0).max(0) as u32 });
                    }
                }
            }
            out.push((map, slots));
            continue;
        }
        // Up to v18: map => [step chances, [slot list per type (nil if none)]], each slot
        // [species, min, max].
        let (Some(map), Some(f)) = (key.int(), e.array()) else { continue };
        let Some(lists) = f.get(1).and_then(Value::array) else { continue };
        let mut slots = Vec::new();
        for (ti, list) in lists.iter().enumerate() {
            let Some(list) = list.array() else { continue };
            let (name, chances) = ENC_TYPES.get(ti).map(|(n, c)| (n.to_string(), *c)).unwrap_or_else(|| (format!("Type{ti}"), &[]));
            for (si, s) in list.iter().enumerate() {
                let f = s.array().unwrap_or(&[]);
                let (Some(sp), Some(min)) = (f.first().and_then(sp_of), lvl(f.get(1))) else { continue };
                let max = lvl(f.get(2)).unwrap_or(min);
                slots.push(Slot { method: name.clone(), species: sp, min, max, weight: chances.get(si).copied().unwrap_or(1) });
            }
        }
        out.push((map, slots));
    }
    out
}

/// PBS/encounters.txt in either layout:
/// up to v18 `003 # Route 1`, an optional `25,10,10` line, then a type line (`Land`)
/// and `PIDGEY,2,3` slots in EnctypeChances order; from v19 `[003] # Route 1` (or
/// `[003,1]` for a later version of the map), `Land,21`, then `20,PIDGEY,2,3`.
pub fn text_encounters(text: &str) -> Vec<(i64, Vec<Slot>)> {
    let mut out: Vec<(i64, Vec<Slot>)> = Vec::new();
    let mut skip = false;
    let mut method = String::new();
    let mut slot = 0usize;
    for l in text.lines() {
        let l = l.trim().trim_start_matches('\u{feff}');
        let body = l.split('#').next().unwrap_or("").trim();
        if body.is_empty() {
            continue;
        }
        let f: Vec<&str> = body.split(',').map(str::trim).collect();
        let num = |s: &str| s.parse::<i64>().ok();
        // A map: "[003]" / "[003,1]" or a bare "003".
        if let Some(inner) = body.strip_prefix('[').and_then(|b| b.strip_suffix(']')) {
            let mut it = inner.split(',').map(str::trim);
            let (map, ver) = (it.next().and_then(num), it.next().and_then(num).unwrap_or(0));
            skip = ver != 0 || map.is_none();
            if let (Some(m), false) = (map, skip) {
                out.push((m, Vec::new()));
            }
            method.clear();
            continue;
        }
        if f.len() == 1 && num(f[0]).is_some() {
            skip = false;
            out.push((num(f[0]).unwrap_or(0), Vec::new()));
            method.clear();
            continue;
        }
        if skip || out.is_empty() {
            continue;
        }
        let word = |s: &str| !s.is_empty() && s.chars().next().is_some_and(|c| c.is_ascii_alphabetic());
        // Step chances ("25,10,10").
        if f.iter().all(|x| num(x).is_some()) {
            continue;
        }
        // A type: "Land" or "Land,21". Types are CamelCase; species' internal names, which
        // start the older slot lines ("RATTATA,2"), are upper case.
        if word(f[0]) && f[0].chars().any(|c| c.is_ascii_lowercase()) && (f.len() == 1 || (f.len() == 2 && num(f[1]).is_some())) {
            method = f[0].to_string();
            slot = 0;
            continue;
        }
        if method.is_empty() {
            continue;
        }
        let slots = &mut out.last_mut().unwrap().1;
        let lv = |s: Option<&&str>| s.and_then(|x| x.parse::<i64>().ok()).map(|n| n.clamp(1, 255) as u8);
        if num(f[0]).is_some() && f.len() >= 3 && word(f[1]) {
            // v19+: weight, species, min[, max].
            let Some(min) = lv(f.get(2)) else { continue };
            slots.push(Slot { method: method.clone(), species: Sp::Name(f[1].to_string()), min, max: lv(f.get(3)).unwrap_or(min), weight: num(f[0]).unwrap_or(0).max(0) as u32 });
        } else if word(f[0]) && f.len() >= 2 {
            // Up to v18: species, min[, max]; its chance from its position.
            let Some(min) = lv(f.get(1)) else { continue };
            let weight = ENC_TYPES.iter().find(|t| t.0 == method).and_then(|t| t.1.get(slot)).copied().unwrap_or(1);
            slots.push(Slot { method: method.clone(), species: Sp::Name(f[0].to_string()), min, max: lv(f.get(2)).unwrap_or(min), weight });
            slot += 1;
        }
    }
    out
}

/// A species from the game's compiled data.
#[derive(Clone, Debug, Default)]
pub struct Species {
    /// The game's own number (encounters and older saves use it).
    pub number: i64,
    /// Internal name (BULBASAUR), when the data has one.
    pub internal: String,
    pub name: String,
    pub entry: Option<String>,
    /// Type names as the game writes them (GRASS).
    pub types: Vec<String>,
    /// HP, Attack, Defense, Sp. Atk, Sp. Def, Speed.
    pub stats: Option<[u8; 6]>,
    /// (level, move's internal name).
    pub learnset: Vec<(u8, String)>,
    /// Alternate forms (megas, regional forms…), in the game's form order.
    pub forms: Vec<FormData>,
}

/// One of a species' alternate forms, as the game describes it.
#[derive(Clone, Debug, Default)]
pub struct FormData {
    /// The game's form number (1 is the first form after the usual one).
    pub index: u16,
    pub name: String,
    pub entry: Option<String>,
    pub types: Vec<String>,
    pub stats: Option<[u8; 6]>,
}

fn stat(v: Option<&Value>) -> u8 {
    v.and_then(Value::int).unwrap_or(0).clamp(0, 255) as u8
}

fn sym(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::Sym(s) => Some(s.to_string()),
        other => other.str(),
    }
}

fn learnset(v: Option<&Value>) -> Vec<(u8, String)> {
    v.and_then(Value::array)
        .unwrap_or(&[])
        .iter()
        .filter_map(|m| {
            let f = m.array()?;
            Some((f.first()?.int()?.clamp(0, 255) as u8, sym(f.get(1))?))
        })
        .collect()
}

/// Every species in the game's compiled data, in its own order; empty if it has none
/// Lantern can read. A name the game's font cut short ("Nidoran" for both, the sign
/// being a picture) gets the official one its internal name or number points to.
pub fn species(game_dir: &Path, msgs: &Messages) -> Vec<Species> {
    let mut list = read_species(game_dir, msgs);
    let dex = super::dex::dex();
    let ident = super::dex::ident;
    for s in &mut list {
        let official = Some(s.internal.as_str()).filter(|i| !i.is_empty()).and_then(|i| dex.official(i)).or_else(|| u16::try_from(s.number).ok());
        if let Some(n) = official.filter(|&n| dex.species.contains_key(&n)) {
            let full = dex.name(n);
            let (have, want) = (ident(&s.name), ident(&full.replace('♀', "f").replace('♂', "m")));
            if !have.is_empty() && have != want && want.starts_with(&have) && want.len() == have.len() + 1 {
                s.name = full;
            }
        }
    }
    list
}

fn read_species(game_dir: &Path, msgs: &Messages) -> Vec<Species> {
    // Reborn / Rejuvenation: {:BULBASAUR => MonWrapper(@pokemonData {form name => MonData})}.
    if let Some(Value::Hash(h)) = data(game_dir, "mons.dat").as_ref().and_then(|v| v.first()) {
        let out: Vec<Species> = h
            .iter()
            .filter_map(|(k, w)| {
                let Some(Value::Hash(forms)) = w.ivar("@pokemonData") else { return None };
                let md = &forms.first()?.1;
                let s = md.ivar("@BaseStats").and_then(Value::array).unwrap_or(&[]);
                let six = |s: &[Value]| (s.len() == 6).then(|| [stat(s.first()), stat(s.get(1)), stat(s.get(2)), stat(s.get(3)), stat(s.get(4)), stat(s.get(5))]);
                // Each form is whole: name ("Alolan Form"), types, stats, entry.
                let alt = forms
                    .iter()
                    .enumerate()
                    .skip(1)
                    .map(|(i, (name, f))| FormData {
                        index: i as u16,
                        name: sym(Some(name)).or_else(|| f.ivar("@form").and_then(str_of)).unwrap_or_else(|| format!("Form {i}")),
                        entry: f.ivar("@dexentry").and_then(str_of),
                        types: [sym(f.ivar("@Type1")), sym(f.ivar("@Type2"))].into_iter().flatten().collect(),
                        stats: six(f.ivar("@BaseStats").and_then(Value::array).unwrap_or(&[])),
                    })
                    .collect();
                Some(Species {
                    number: md.ivar("@dexnum").and_then(Value::int).unwrap_or(0),
                    internal: sym(Some(k)).unwrap_or_default(),
                    name: md.ivar("@name").and_then(str_of).unwrap_or_default(),
                    entry: md.ivar("@dexentry").and_then(str_of),
                    types: [sym(md.ivar("@Type1")), sym(md.ivar("@Type2"))].into_iter().flatten().collect(),
                    stats: six(s),
                    learnset: learnset(md.ivar("@Moveset")),
                    forms: alt,
                })
            })
            .collect();
        if !out.is_empty() {
            return out;
        }
    }
    // v19+: {:BULBASAUR => GameData::Species}; forms have keys of their own (:VULPIX_1,
    // and each again by number) and go to their species.
    if let Some(Value::Hash(h)) = data(game_dir, "species.dat").as_ref().and_then(|v| v.first()) {
        let types_of = |s: &Value| -> Vec<String> {
            match s.ivar("@types").and_then(Value::array) {
                Some(t) => t.iter().filter_map(|x| sym(Some(x))).collect(),
                None => [sym(s.ivar("@type1")), sym(s.ivar("@type2"))].into_iter().flatten().collect(),
            }
        };
        let stats_of = |s: &Value| match s.ivar("@base_stats") {
            Some(Value::Hash(b)) => {
                let g = |k: &str| stat(b.iter().find(|(x, _)| sym(Some(x)).as_deref() == Some(k)).map(|(_, v)| v));
                Some([g("HP"), g("ATTACK"), g("DEFENSE"), g("SPECIAL_ATTACK"), g("SPECIAL_DEFENSE"), g("SPEED")])
            }
            _ => None,
        };
        let mut forms: HashMap<String, Vec<FormData>> = HashMap::new();
        let mut seen = std::collections::HashSet::new();
        for (_, s) in h.iter() {
            let n = s.ivar("@form").and_then(Value::int).unwrap_or(0);
            let (Some(id), Some(base)) = (sym(s.ivar("@id")), sym(s.ivar("@species"))) else { continue };
            if n <= 0 || !seen.insert(id) {
                continue;
            }
            forms.entry(base).or_default().push(FormData {
                index: n.clamp(1, u16::MAX as i64) as u16,
                name: s.ivar("@real_form_name").and_then(str_of).unwrap_or_else(|| format!("Form {n}")),
                entry: s.ivar("@real_pokedex_entry").and_then(str_of),
                types: types_of(s),
                stats: stats_of(s),
            });
        }
        for f in forms.values_mut() {
            f.sort_by_key(|f| f.index);
        }
        let out: Vec<Species> = h
            .iter()
            .filter(|(_, s)| s.ivar("@form").and_then(Value::int).unwrap_or(0) == 0)
            .filter_map(|(_, s)| {
                let (types, stats) = (types_of(s), stats_of(s));
                let internal = sym(s.ivar("@id"))?;
                Some(Species {
                    number: s.ivar("@id_number").and_then(Value::int).unwrap_or(0),
                    forms: forms.get(&internal).cloned().unwrap_or_default(),
                    internal,
                    name: s.ivar("@real_name").and_then(str_of).unwrap_or_default(),
                    entry: s.ivar("@real_pokedex_entry").and_then(str_of),
                    types,
                    stats,
                    learnset: learnset(s.ivar("@moves")),
                })
            })
            .collect();
        if !out.is_empty() {
            return out;
        }
    }
    // Up to v18: dexdata.dat, 76 bytes per species from #1: types at 8 and 9, base stats
    // (HP, Atk, Def, Speed, Sp. Atk, Sp. Def) at 10. Names and entries are messages.
    let names = msgs.list(SPECIES);
    let Ok(b) = std::fs::read(game_dir.join("Data/dexdata.dat")) else { return Vec::new() };
    if names.len() < 2 || b.len() < 76 * (names.len() - 1) {
        return Vec::new();
    }
    (1..names.len())
        .filter_map(|n| {
            let name = names[n].clone()?;
            let r = &b[76 * (n - 1)..76 * n];
            let ty = |i: usize| TYPE_ORDER.get(r[i] as usize).map(|t| t.to_string());
            Some(Species {
                number: n as i64,
                internal: String::new(),
                name,
                entry: msgs.get(ENTRIES, n as i64).map(str::to_string),
                types: [ty(8), ty(9)].into_iter().flatten().collect(),
                stats: Some([r[10], r[11], r[12], r[14], r[15], r[13]]),
                learnset: Vec::new(),
                forms: Vec::new(),
            })
        })
        .collect()
}

/// Species names by the game's number and by internal name (as `dex::ident` spells it),
/// from PBS/pokemon.txt, else the compiled data, else messages.dat.
pub struct SpeciesNames {
    pub by_number: HashMap<i64, String>,
    pub by_internal: HashMap<String, String>,
}

impl SpeciesNames {
    pub fn load(game_dir: &Path, msgs: &Messages) -> SpeciesNames {
        let mut by_number = HashMap::new();
        let mut by_internal = HashMap::new();
        for f in super::essentials::pbs_species_files(&game_dir.join("PBS")) {
            let Ok(b) = std::fs::read(&f) else { continue };
            for sec in super::essentials::pbs_sections(&String::from_utf8_lossy(&b)) {
                let internal = sec.get("InternalName").map(str::to_string).unwrap_or_else(|| sec.head.clone());
                let name = sec.get("Name").map(str::to_string).unwrap_or_else(|| super::dex::humanize(&internal));
                if let Ok(n) = sec.head.parse::<i64>() {
                    by_number.insert(n, name.clone());
                }
                by_internal.insert(super::dex::ident(&internal), name);
            }
        }
        for s in species(game_dir, msgs) {
            if s.number > 0 {
                by_number.entry(s.number).or_insert_with(|| s.name.clone());
            }
            if !s.internal.is_empty() {
                by_internal.entry(super::dex::ident(&s.internal)).or_insert(s.name);
            }
        }
        for (n, name) in msgs.list(SPECIES).iter().enumerate() {
            if let Some(name) = name {
                by_number.entry(n as i64).or_insert_with(|| name.clone());
            }
        }
        SpeciesNames { by_number, by_internal }
    }

    pub fn name(&self, sp: &Sp) -> String {
        match sp {
            Sp::Num(n) => self.by_number.get(n).cloned().unwrap_or_else(|| format!("#{n}")),
            // A form (ZIGZAGOON_1, v19+) reads as its species.
            Sp::Name(s) => {
                let base = s.rsplit_once('_').filter(|(_, f)| !f.is_empty() && f.chars().all(|c| c.is_ascii_digit())).map(|(b, _)| b).unwrap_or(s);
                self.by_internal.get(&super::dex::ident(base)).cloned().unwrap_or_else(|| super::dex::humanize(base))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_old_pbs_encounters() {
        let t = "# comment\n003 # Route 1\n25,10,10\nLand\nPIDGEY,2,3\nRATTATA,2\nWater\nMAGIKARP,5,10\n\n004 # Cave\nCave\nZUBAT,7,9\n";
        let e = text_encounters(t);
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].0, 3);
        assert_eq!(e[0].1[0], Slot { method: "Land".into(), species: Sp::Name("PIDGEY".into()), min: 2, max: 3, weight: 20 });
        assert_eq!((e[0].1[1].min, e[0].1[1].max, e[0].1[1].weight), (2, 2, 20));
        assert_eq!((e[0].1[2].method.as_str(), e[0].1[2].weight), ("Water", 60));
        assert_eq!(e[1].1[0].species, Sp::Name("ZUBAT".into()));
    }

    #[test]
    fn reads_new_pbs_encounters() {
        let t = "#-----\n[003] # Route 1\nLand,21\n    40,PIDGEY,2,3\n    60,RATTATA,2\n[003,1]\nLand,21\n    100,MEW,50\n[005]\nOldRod\n    100,MAGIKARP,5\n";
        let e = text_encounters(t);
        assert_eq!(e.iter().map(|x| x.0).collect::<Vec<_>>(), vec![3, 5]);
        assert_eq!(e[0].1.len(), 2);
        assert_eq!(e[0].1[0], Slot { method: "Land".into(), species: Sp::Name("PIDGEY".into()), min: 2, max: 3, weight: 40 });
        assert_eq!((e[0].1[1].max, e[0].1[1].weight), (2, 60));
        assert_eq!(e[1].1[0].method, "OldRod");
    }
}

