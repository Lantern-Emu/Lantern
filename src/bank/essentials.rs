//! Pokémon Essentials (RPG Maker XP) saves, read-only.
//!
//! Older Essentials store species / moves / items as numbers from the game's own PBS
//! files; newer versions store symbols like :PIKACHU. Numbers are mapped through the
//! game's PBS/*.txt when present.

use super::dex::{dex, humanize, NATURES};
use super::marshal::{load_all, Value};
use super::{Mon, Place};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Where an Essentials game keeps its save, from Game.ini's Title.
pub fn save_candidates(game_dir: &Path, wine_prefix: Option<&Path>) -> Vec<PathBuf> {
    let title = std::fs::read_to_string(game_dir.join("Game.ini"))
        .ok()
        .and_then(|t| {
            t.lines()
                .find_map(|l| l.strip_prefix("Title=").map(|s| s.trim().to_string()))
        });
    let mut v = Vec::new();
    let home = crate::config::home();
    if let Some(title) = &title {
        v.push(home.join(".local/share").join(title).join("Game.rxdata"));
        if let Some(pfx) = wine_prefix {
            let user = std::env::var("USER").unwrap_or_default();
            let u = pfx.join("drive_c/users").join(user);
            v.push(u.join("AppData/Roaming").join(title).join("Game.rxdata"));
            v.push(u.join("Saved Games").join(title).join("Game.rxdata"));
        }
    }
    v.push(game_dir.join("Game.rxdata"));
    v.push(game_dir.join("Save").join("Game.rxdata"));
    v
}

pub fn is_essentials(game_dir: &Path) -> bool {
    game_dir.join("Game.ini").exists()
        && (game_dir.join("Data").exists() || game_dir.join("Game.rgssad").exists())
}

/// One section of a PBS text file: its header (up to any comma: "25", "PIKACHU" from
/// "[PIKACHU,1]") and its Key = Value lines, in order.
pub struct PbsSection {
    pub head: String,
    pub fields: Vec<(String, String)>,
}

/// The sections of a PBS text file (comments and blank lines skipped, a byte-order mark
/// allowed). Every reader of PBS files goes through here.
pub fn pbs_sections(text: &str) -> Vec<PbsSection> {
    let mut out: Vec<PbsSection> = Vec::new();
    for l in text.lines() {
        let l = l.trim().trim_start_matches('\u{feff}');
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        if let Some(h) = l.strip_prefix('[').and_then(|x| x.strip_suffix(']')) {
            out.push(PbsSection { head: h.split(',').next().unwrap_or(h).trim().to_string(), fields: Vec::new() });
        } else if let (Some(sec), Some((k, v))) = (out.last_mut(), l.split_once('=')) {
            sec.fields.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    out
}

impl PbsSection {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.fields.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
}

/// Is this PBS file (lower-case name) one of species? pokemon.txt and add-ons like
/// pokemon_base_Gen_9_Pack.txt; forms and metrics (sprite positions) files aren't.
pub fn is_species_file(name: &str) -> bool {
    name.starts_with("pokemon") && name.ends_with(".txt") && !name.contains("form") && !name.contains("metrics")
}

/// A game's species files (see `is_species_file`), in name order.
pub fn pbs_species_files(pbs: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(pbs)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|f| {
            let n = f.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            is_species_file(&n)
        })
        .collect();
    v.sort();
    v
}

/// Number -> internal name maps from the game's PBS text files, if it ships them.
struct Pbs {
    species: HashMap<i64, String>,
    moves: HashMap<i64, String>,
    items: HashMap<i64, String>,
}

/// The game's own species numbers -> internal names (old-style numbered sections).
fn pbs_species(game_dir: &Path) -> HashMap<i64, String> {
    let mut species = HashMap::new();
    for f in pbs_species_files(&game_dir.join("PBS")) {
        let Ok(b) = std::fs::read(&f) else { continue };
        for sec in pbs_sections(&String::from_utf8_lossy(&b)) {
            if let (Ok(n), Some(name)) = (sec.head.parse(), sec.get("InternalName")) {
                species.insert(n, name.to_string());
            }
        }
    }
    species
}

fn load_pbs(game_dir: &Path) -> Pbs {
    let csv_map = |f: &str| {
        let mut m = HashMap::new();
        if let Ok(t) = std::fs::read_to_string(game_dir.join("PBS").join(f)) {
            for l in t.lines() {
                let mut it = l.split(',');
                if let (Some(n), Some(name)) = (it.next(), it.next()) {
                    if let Ok(n) = n.trim().trim_start_matches('\u{feff}').parse() {
                        m.insert(n, name.trim().to_string());
                    }
                }
            }
        }
        m
    };
    Pbs { species: pbs_species(game_dir), moves: csv_map("moves.txt"), items: csv_map("items.txt") }
}

/// The game's own species numbers by internal name (ident form), from PBS/pokemon.txt;
/// None when it ships no numbered PBS. Older games name battlers by these numbers,
/// which leave the National Dex's after their own additions (Pokémon Z puts Missingno
/// at 908).
pub fn species_numbers(game_dir: &Path) -> Option<HashMap<String, u16>> {
    let species = pbs_species(game_dir);
    (!species.is_empty()).then(|| species.into_iter().filter_map(|(n, s)| Some((super::dex::ident(&s), u16::try_from(n).ok()?))).collect())
}

/// Finds the first value (breadth-first, a few levels down) matching `pred`.
fn find<'a>(roots: &'a [Value], pred: &dyn Fn(&Value) -> bool) -> Option<&'a Value> {
    let mut level: Vec<&Value> = roots.iter().collect();
    for _ in 0..4 {
        let mut next = Vec::new();
        for v in level {
            if pred(v) {
                return Some(v);
            }
            match v {
                Value::Hash(h) => next.extend(h.iter().map(|(_, x)| x)),
                Value::Array(a) => next.extend(a.iter()),
                Value::Object(_, iv) => next.extend(iv.values()),
                _ => {}
            }
        }
        level = next;
    }
    None
}

pub struct SaveInfo {
    pub trainer: String,
    pub mons: Vec<Mon>,
}

pub fn read(save: &Path, game_dir: &Path) -> Result<SaveInfo, String> {
    let bytes = std::fs::read(save).map_err(|e| format!("{}: {e}", save.display()))?;
    let roots = load_all(&bytes)?;
    let pbs = load_pbs(game_dir);
    let trainer = find(&roots, &|v| v.ivar("@party").is_some())
        .ok_or("no trainer found in the save")?;
    let tname = trainer.ivar("@name").and_then(|v| v.str()).unwrap_or_default();
    let tid = trainer.ivar("@id").and_then(|v| v.int()).unwrap_or(0);
    let mut mons = Vec::new();
    if let Some(party) = trainer.ivar("@party").and_then(|v| v.array()) {
        for (i, p) in party.iter().enumerate() {
            if let Some(m) = read_mon(p, format!("Party {}", i + 1), Place::Party(i), &pbs, tid) {
                mons.push(m);
            }
        }
    }
    let storage = find(&roots, &|v| v.ivar("@boxes").is_some());
    if let Some(boxes) = storage.and_then(|s| s.ivar("@boxes")).and_then(|v| v.array()) {
        for (bi, bx) in boxes.iter().enumerate() {
            let name = bx.ivar("@name").and_then(|v| v.str()).unwrap_or_else(|| format!("Box {}", bi + 1));
            if let Some(list) = bx.ivar("@pokemon").and_then(|v| v.array()) {
                for (si, p) in list.iter().enumerate() {
                    if let Some(m) = read_mon(p, format!("{name} · {}", si + 1), Place::Box(bi, si), &pbs, tid) {
                        mons.push(m);
                    }
                }
            }
        }
    }
    Ok(SaveInfo { trainer: tname, mons })
}

fn named(v: Option<&Value>, table: &HashMap<i64, String>) -> Option<String> {
    match v? {
        Value::Sym(s) => Some(s.to_string()),
        Value::Str(_) => v?.str(),
        Value::Int(0) => None,
        Value::Int(n) => table.get(n).cloned().or_else(|| Some(format!("#{n}"))),
        Value::Object(..) => v?.ivar("@id").and_then(|x| named(Some(x), table)),
        _ => None,
    }
}

fn read_mon(p: &Value, location: String, place: Place, pbs: &Pbs, trainer_id: i64) -> Option<Mon> {
    if p.is_nil() || p.ivar("@species").is_none() {
        return None;
    }
    let d = dex();
    let sp_raw = named(p.ivar("@species"), &pbs.species)?;
    // Plain numbers with no PBS table are assumed to be National Dex numbers.
    // Names are checked against the official list (fakemon get no number); plain
    // numbers with no PBS table are taken as National Dex numbers if they're real ones.
    let national = match sp_raw.strip_prefix('#').and_then(|n| n.parse::<u16>().ok()) {
        Some(n) => d.checked(Some(n), None),
        None => d.checked(None, Some(&sp_raw)),
    };
    let species = match national {
        Some(n) if d.species.contains_key(&n) => d.name(n),
        _ => humanize(&sp_raw),
    };
    let iv = |name: &str| p.ivar(name);
    let exp = iv("@exp").and_then(|v| v.int()).unwrap_or(0).max(0) as u32;
    let level = iv("@level")
        .and_then(|v| v.int())
        .map(|l| l.clamp(1, 255) as u8)
        .or_else(|| national.map(|n| d.level(n, exp)))
        .unwrap_or(1);
    let pid = iv("@personalID").and_then(|v| v.int()).unwrap_or(0) as u32;
    let otid = iv("@trainerID").or(iv("@owner")).and_then(|v| v.int()).unwrap_or(trainer_id) as u32;
    let shiny = match iv("@shinyflag") {
        Some(Value::Bool(b)) => *b,
        _ => {
            let a = pid ^ otid;
            ((a & 0xFFFF) ^ (a >> 16)) < 8
        }
    };
    let nature = match iv("@natureflag").or(iv("@nature")) {
        Some(Value::Int(n)) => NATURES.get(*n as usize).map(|s| s.to_string()),
        Some(Value::Sym(s)) => Some(humanize(s)),
        _ => Some(NATURES[(pid % 25) as usize].to_string()),
    };
    let moves = iv("@moves")
        .and_then(|v| v.array())
        .map(|ms| {
            ms.iter()
                .filter_map(|m| named(m.ivar("@id").or(Some(m)), &pbs.moves))
                .map(|m| d.move_from_ident(&m).unwrap_or_else(|| humanize(&m)))
                .collect()
        })
        .unwrap_or_default();
    let item = named(iv("@item"), &pbs.items).map(|i| d.item_from_ident(&i).unwrap_or_else(|| humanize(&i)));
    let six = |name: &str| -> Option<[u8; 6]> {
        let a = iv(name)?.array()?;
        // Essentials order: HP Atk Def Spe SpA SpD -> HP Atk Def SpA SpD Spe
        let g = |i: usize| a.get(i).and_then(|v| v.int()).unwrap_or(0).clamp(0, 255) as u8;
        Some([g(0), g(1), g(2), g(4), g(5), g(3)])
    };
    let nick = iv("@name").and_then(|v| v.str()).filter(|n| !n.is_empty() && *n != species);
    // Its ability: newer Essentials saves name it (:INTIMIDATE); older ones keep a slot
    // (0, 1, or 2 for the hidden one) into the species' abilities.
    let slots = national.and_then(|n| super::convert::species_abilities(n, 0));
    let flag = iv("@abilityflag").and_then(|v| v.int());
    let ability = match iv("@ability") {
        Some(Value::Sym(s)) => Some(d.ability_named(s)),
        Some(v @ Value::Str(_)) => v.str().map(|s| d.ability_named(&s)),
        _ => flag.and_then(|f| slots.as_ref().and_then(|a| a.get(f.clamp(0, 2) as usize).cloned().flatten())),
    };
    let hidden_ability = match flag {
        Some(2) => Some(true),
        _ => match (&ability, slots.as_ref().and_then(|a| a[2].clone())) {
            (Some(a), Some(h)) => Some(*a == h),
            _ => None,
        },
    };
    Some(Mon {
        national,
        species,
        nickname: nick,
        level,
        shiny,
        egg: iv("@eggsteps").and_then(|v| v.int()).unwrap_or(0) > 0,
        nature,
        ability,
        hidden_ability,
        item,
        moves,
        ivs: six("@iv"),
        evs: six("@ev"),
        ot: iv("@ot").and_then(|v| v.str()),
        ot_id: Some((otid & 0xFFFF) as u32),
        location,
        place,
        problem: None,
        format: "essentials".into(),
        raw: None,
        form: iv("@form").or(iv("@forcedForm")).and_then(|v| v.int()).unwrap_or(0).clamp(0, 255) as u8,
        female: match iv("@gender").or(iv("@genderflag")).and_then(|v| v.int()) {
            Some(g) => g == 1,
            None => super::convert::female_from_pid(national, pid),
        },
    })
}
