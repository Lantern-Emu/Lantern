//! Gen 3 saves (FireRed / LeafGreen / Ruby / Sapphire / Emerald), read-only.

use super::dex::{dex, NATURES};
use super::{Mon, Place};

pub(crate) const ORDERS: [&str; 24] = [
    "GAEM", "GAME", "GEAM", "GEMA", "GMAE", "GMEA", "AGEM", "AGME", "AEGM", "AEMG", "AMGE", "AMEG",
    "EGAM", "EGMA", "EAGM", "EAMG", "EMGA", "EMAG", "MGAE", "MGEA", "MAGE", "MAEG", "MEGA", "MEAG",
];

#[derive(Clone, Copy, PartialEq)]
pub enum Game {
    FireRedLeafGreen,
    RubySapphire,
    Emerald,
}

/// Which Gen 3 game a ROM is, from its header code. None for anything else.
pub fn rom_game(rom: &[u8]) -> Option<(Game, &'static str)> {
    let code = rom.get(0xAC..0xB0)?;
    Some(match code {
        b"BPRE" => (Game::FireRedLeafGreen, "FireRed"),
        b"BPGE" => (Game::FireRedLeafGreen, "LeafGreen"),
        b"BPEE" => (Game::Emerald, "Emerald"),
        b"AXVE" => (Game::RubySapphire, "Ruby"),
        b"AXPE" => (Game::RubySapphire, "Sapphire"),
        _ => return None,
    })
}

fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// Gen 3 English text.
pub fn text(b: &[u8]) -> String {
    let mut s = String::new();
    for &c in b {
        let ch = match c {
            0xFF => break,
            0x00 => ' ',
            0x1B => 'é',
            0xA1..=0xAA => (b'0' + (c - 0xA1)) as char,
            0xAB => '!',
            0xAC => '?',
            0xAD => '.',
            0xAE => '-',
            0xB0 => '…',
            0xB1 => '“',
            0xB2 => '”',
            0xB3 => '‘',
            0xB4 => '\'',
            0xB5 => '♂',
            0xB6 => '♀',
            0xB8 => ',',
            0xBA => '/',
            0xBB..=0xD4 => (b'A' + (c - 0xBB)) as char,
            0xD5..=0xEE => (b'a' + (c - 0xD5)) as char,
            _ => '?',
        };
        s.push(ch);
    }
    s.trim_end().to_string()
}

/// One 80- or 100-byte Pokémon. Returns None for an empty slot.
pub fn read_mon(b: &[u8], party: bool, location: String, place: Place) -> Option<Mon> {
    let pid = u32le(b, 0);
    let otid = u32le(b, 4);
    if pid == 0 && otid == 0 {
        return None;
    }
    let key = pid ^ otid;
    let mut data = [0u8; 48];
    for i in 0..12 {
        let w = u32le(b, 0x20 + i * 4) ^ key;
        data[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    let sum = (0..24).fold(0u16, |a, i| a.wrapping_add(u16le(&data, i * 2)));
    let checksum_ok = sum == u16le(b, 0x1C);
    let order = ORDERS[(pid % 24) as usize].as_bytes();
    let sub = |c: u8| {
        let i = order.iter().position(|&x| x == c).unwrap_or(0);
        &data[i * 12..i * 12 + 12]
    };
    let (g, a, e, m) = (sub(b'G'), sub(b'A'), sub(b'E'), sub(b'M'));
    let internal = u16le(g, 0);
    if internal == 0 {
        return None;
    }
    let d = dex();
    let national = d.gen3_national(internal);
    let exp = u32le(g, 4);
    let ivw = u32le(m, 4);
    let is_egg = (ivw >> 30) & 1 == 1;
    let level = if party {
        b[0x54]
    } else {
        national.map(|n| d.level(n, exp)).unwrap_or(1)
    };
    let tid = otid & 0xFFFF;
    let sid = otid >> 16;
    let shiny = (tid ^ sid ^ (pid & 0xFFFF) ^ (pid >> 16)) < 8;
    let species = national.map(|n| d.name(n)).unwrap_or_else(|| format!("Unknown #{internal}"));
    let nick = text(&b[0x08..0x12]);
    let moves = (0..4)
        .map(|i| u16le(a, i * 2))
        .filter(|&m| m != 0)
        .map(|m| d.move_name(m))
        .collect();
    let item = match u16le(g, 2) {
        0 => None,
        i => Some(d.item3(i).unwrap_or_else(|| format!("Item #{i}"))),
    };
    let ivs = [0, 5, 10, 20, 25, 15].map(|s| ((ivw >> s) & 31) as u8); // HP Atk Def SpA SpD Spe
    let evs = [e[0], e[1], e[2], e[4], e[5], e[3]];
    Some(Mon {
        national,
        species,
        nickname: if nick.is_empty() { None } else { Some(nick) },
        level,
        shiny,
        egg: is_egg,
        nature: Some(NATURES[(pid % 25) as usize].to_string()),
        item,
        moves,
        ivs: Some(ivs),
        evs: Some(evs),
        ot: Some(text(&b[0x14..0x1B])),
        ot_id: Some(tid),
        location,
        place,
        problem: (!checksum_ok).then(|| "checksum mismatch (bad egg?)".to_string()),
        format: "pk3".into(),
        raw: Some(b.to_vec()),
        form: 0,
    })
}

pub struct SaveInfo {
    pub trainer: String,
    pub trainer_id: u16,
    pub mons: Vec<Mon>,
}

pub fn read(save: &[u8], game: Game) -> Result<SaveInfo, String> {
    if save.len() < 0x1C000 {
        return Err(format!("save is {} bytes, too small for a Gen 3 save", save.len()));
    }
    // Two 14-sector slots; use the valid one with the higher save counter.
    let slot_ok = |slot: usize| -> Option<(u32, [usize; 14])> {
        let mut map = [usize::MAX; 14];
        let mut idx = 0;
        for i in 0..14 {
            let o = (slot * 14 + i) * 0x1000;
            if u32le(save, o + 0xFF8) != 0x0801_2025 {
                return None;
            }
            let id = u16le(save, o + 0xFF4) as usize;
            if id >= 14 {
                return None;
            }
            map[id] = o;
            idx = u32le(save, o + 0xFFC);
        }
        map.iter().all(|&o| o != usize::MAX).then_some((idx, map))
    };
    let (_, map) = match (slot_ok(0), slot_ok(1)) {
        (Some(a), Some(b)) => {
            if a.0 >= b.0 {
                a
            } else {
                b
            }
        }
        (Some(a), None) | (None, Some(a)) => a,
        (None, None) => return Err("no valid save slot (the game may never have been saved)".into()),
    };
    let s0 = &save[map[0]..map[0] + 0x1000];
    let s1 = &save[map[1]..map[1] + 0x1000];
    let trainer = text(&s0[0..7]);
    let trainer_id = u16le(s0, 0x0A);

    let mut mons = Vec::new();
    let (count_off, party_off) = match game {
        Game::FireRedLeafGreen => (0x34, 0x38),
        _ => (0x234, 0x238),
    };
    let count = (u32le(s1, count_off) as usize).min(6);
    for i in 0..count {
        let o = party_off + i * 100;
        if let Some(m) = read_mon(&s1[o..o + 100], true, format!("Party {}", i + 1), Place::Party(i)) {
            mons.push(m);
        }
    }

    // PC: sections 5..=13 concatenated (3968 bytes each, 2000 for the last).
    let mut pc = Vec::with_capacity(33744);
    for id in 5..=13 {
        let len = if id == 13 { 2000 } else { 3968 };
        pc.extend_from_slice(&save[map[id]..map[id] + len]);
    }
    let names_off = 4 + 420 * 80;
    for bx in 0..14 {
        let name = text(&pc[names_off + bx * 9..names_off + bx * 9 + 9]);
        let name = if name.is_empty() { format!("Box {}", bx + 1) } else { name };
        for slot in 0..30 {
            let o = 4 + (bx * 30 + slot) * 80;
            if let Some(m) = read_mon(&pc[o..o + 80], false, format!("{name} · {}", slot + 1), Place::Box(bx, slot)) {
                mons.push(m);
            }
        }
    }
    Ok(SaveInfo { trainer, trainer_id, mons })
}

// ---- writing -------------------------------------------------------------

/// Bytes of real data in each section; the checksum covers exactly these.
fn section_size(id: usize) -> usize {
    match id {
        0 => 3884,
        4 => 3848,
        13 => 2000,
        _ => 3968,
    }
}

/// Does a sector's stored checksum hold? The PC sectors (5-13, the only ones Lantern
/// rewrites) must match Emerald's sizes exactly. The trainer and world sectors (0-4) may
/// hold more: pokeemerald-expansion hacks grow them (Lazarus: sector 0), and their
/// checksums cover the bigger size. Lantern never rewrites those, so their own checksums
/// stay as they are.
fn section_ok(sec: &[u8], id: usize) -> bool {
    let stored = u16le(sec, 0xFF6);
    if section_checksum(sec, id) == stored {
        return true;
    }
    id <= 4 && (section_size(id) + 4..=3968).step_by(4).any(|n| checksum_over(sec, n) == stored)
}

fn checksum_over(sec: &[u8], n: usize) -> u16 {
    let sum = (0..n / 4).fold(0u32, |a, i| a.wrapping_add(u32le(sec, i * 4)));
    ((sum >> 16) as u16).wrapping_add(sum as u16)
}

fn section_checksum(sec: &[u8], id: usize) -> u16 {
    let n = section_size(id);
    let sum = (0..n / 4).fold(0u32, |a, i| a.wrapping_add(u32le(sec, i * 4)));
    ((sum >> 16) as u16).wrapping_add(sum as u16)
}

/// A Gen 3 save opened for editing: the newest slot's PC boxes.
pub struct SaveFile {
    pub bytes: Vec<u8>,
    map: [usize; 14],
    pc: Vec<u8>,
}

impl SaveFile {
    pub fn open(bytes: Vec<u8>) -> Result<SaveFile, String> {
        if bytes.len() < 0x1C000 {
            return Err("not a Gen 3 save".into());
        }
        let slot = |slot: usize| -> Option<(u32, [usize; 14])> {
            let mut map = [usize::MAX; 14];
            let mut idx = 0;
            for i in 0..14 {
                let o = (slot * 14 + i) * 0x1000;
                if u32le(&bytes, o + 0xFF8) != 0x0801_2025 {
                    return None;
                }
                let id = u16le(&bytes, o + 0xFF4) as usize;
                if id >= 14 || !section_ok(&bytes[o..o + 0x1000], id) {
                    return None;
                }
                map[id] = o;
                idx = u32le(&bytes, o + 0xFFC);
            }
            map.iter().all(|&o| o != usize::MAX).then_some((idx, map))
        };
        let map = match (slot(0), slot(1)) {
            (Some(a), Some(b)) => if a.0 >= b.0 { a.1 } else { b.1 },
            (Some(a), None) | (None, Some(a)) => a.1,
            (None, None) => return Err("no valid save slot with good checksums".into()),
        };
        let mut pc = Vec::with_capacity(33744);
        for id in 5..=13 {
            pc.extend_from_slice(&bytes[map[id]..map[id] + section_size(id)]);
        }
        Ok(SaveFile { bytes, map, pc })
    }

    fn box_off(bx: usize, slot: usize) -> usize {
        4 + (bx * 30 + slot) * 80
    }

    pub fn slot_empty(&self, bx: usize, slot: usize) -> bool {
        let o = Self::box_off(bx, slot);
        u32le(&self.pc, o) == 0 && u32le(&self.pc, o + 4) == 0
    }

    pub fn first_free(&self) -> Option<(usize, usize)> {
        (0..14).flat_map(|b| (0..30).map(move |s| (b, s))).find(|&(b, s)| self.slot_empty(b, s))
    }

    pub fn box_name(&self, bx: usize) -> String {
        let o = 4 + 420 * 80 + bx * 9;
        let n = text(&self.pc[o..o + 9]);
        if n.is_empty() { format!("Box {}", bx + 1) } else { n }
    }

    pub fn get_box(&self, bx: usize, slot: usize) -> Vec<u8> {
        let o = Self::box_off(bx, slot);
        self.pc[o..o + 80].to_vec()
    }

    pub fn put_box(&mut self, bx: usize, slot: usize, mon: &[u8]) {
        let o = Self::box_off(bx, slot);
        self.pc[o..o + 80].copy_from_slice(&mon[..80]);
    }

    pub fn clear_box(&mut self, bx: usize, slot: usize) {
        let o = Self::box_off(bx, slot);
        self.pc[o..o + 80].fill(0);
    }

    /// Writes the PC back into its sections and fixes their checksums.
    pub fn finish(mut self) -> Vec<u8> {
        let mut at = 0;
        for id in 5..=13 {
            let n = section_size(id);
            let o = self.map[id];
            self.bytes[o..o + n].copy_from_slice(&self.pc[at..at + n]);
            at += n;
            let c = section_checksum(&self.bytes[o..o + 0x1000], id);
            self.bytes[o + 0xFF6..o + 0xFF8].copy_from_slice(&c.to_le_bytes());
        }
        self.bytes
    }
}

/// Facts about a stored Pokémon needed for compatibility checks.
pub struct Pk3Facts {
    pub internal_species: u16,
    pub national: Option<u16>,
    pub moves: [u16; 4],
    pub item: u16,
    pub checksum_ok: bool,
}

pub fn facts(b: &[u8]) -> Option<Pk3Facts> {
    let pid = u32le(b, 0);
    let otid = u32le(b, 4);
    let key = pid ^ otid;
    let mut data = [0u8; 48];
    for i in 0..12 {
        let w = u32le(b, 0x20 + i * 4) ^ key;
        data[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    let sum = (0..24).fold(0u16, |a, i| a.wrapping_add(u16le(&data, i * 2)));
    let order = ORDERS[(pid % 24) as usize].as_bytes();
    let sub = |c: u8| {
        let i = order.iter().position(|&x| x == c).unwrap_or(0);
        data[i * 12..i * 12 + 12].to_vec()
    };
    let (g, a) = (sub(b'G'), sub(b'A'));
    let internal = u16le(&g, 0);
    Some(Pk3Facts {
        internal_species: internal,
        national: dex().gen3_national(internal),
        moves: [u16le(&a, 0), u16le(&a, 2), u16le(&a, 4), u16le(&a, 6)],
        item: u16le(&g, 2),
        checksum_ok: sum == u16le(b, 0x1C),
    })
}

/// Highest move id that exists in Gen 3 (Psycho Boost).
pub const MAX_MOVE: u16 = 354;


/// What a CFRU hack's own numbers mean, read from its ROM: species names and National
/// Dex numbers, and official ids for its moves (past #354 its move list is its own).
pub struct CfruTables {
    names: Vec<Option<String>>,
    national: Vec<Option<u16>>,
    moves: Vec<Option<(String, Option<u16>)>>,
}

impl CfruTables {
    pub fn from_rom(rom: &[u8]) -> CfruTables {
        let d = dex();
        let names_at = crate::romguide::find_species_names(rom);
        let name_of = |sp: usize| -> Option<String> {
            let (o, w) = names_at?;
            crate::romguide::g3_text(rom, o + sp * w, w).map(|s| title(s.trim())).filter(|s| !s.is_empty())
        };
        // Unbound's species -> National Dex table (located by PokeDaisy); checked before use.
        let table = |sp: u16| -> Option<u16> {
            let t = 0x01A4_1FEC;
            let at = |s: u16| rom.get(t + 2 * (s as usize - 1)..t + 2 * s as usize).map(|b| u16le(b, 0));
            if at(1) != Some(1) || at(277) != Some(252) || sp == 0 {
                return None;
            }
            at(sp).filter(|n| *n > 0)
        };
        let names: Vec<Option<String>> = (0..1500).map(name_of).collect();
        let national = (0..1500u16)
            .map(|sp| {
                if sp == 0 {
                    return None;
                }
                // The hack's own name for the species decides, when it has one: an
                // official name gets its number, a fakemon's gets none (hacks reuse slots).
                if let Some(name) = names[sp as usize].as_deref().filter(|n| !n.trim().is_empty()) {
                    return d.official(name);
                }
                // No name: everything up to Deoxys keeps the official internal numbers.
                if sp <= 411 {
                    if let Some(n) = d.gen3_national(sp) {
                        return Some(n);
                    }
                }
                table(sp).or_else(|| names[sp as usize].as_deref().and_then(|n| d.national_from_ident(n)))
            })
            .collect();
        CfruTables { names, national, moves: move_table(rom) }
    }

    pub fn national(&self, sp: u16) -> Option<u16> {
        self.national.get(sp as usize).copied().flatten()
    }

    pub fn species_name(&self, sp: u16) -> String {
        let d = dex();
        self.national(sp)
            .map(|n| d.name(n))
            .or_else(|| self.names.get(sp as usize).cloned().flatten())
            .unwrap_or_else(|| format!("Species #{sp} (this game's numbering)"))
    }

    /// (name as the game shows it, official move id if there is one).
    pub fn move_info(&self, mv: u16) -> (String, Option<u16>) {
        match self.moves.get(mv as usize).cloned().flatten() {
            Some(x) => x,
            // No table found: the first 354 are the official ones.
            None if mv <= MAX_MOVE => (dex().move_name(mv), Some(mv)),
            None => (format!("Move #{mv}"), None),
        }
    }
}

/// The ROM's move-name table, each name matched to an official move id. Names are cut to
/// the table's width, so a unique official name starting with a cut name also counts.
fn move_table(rom: &[u8]) -> Vec<Option<(String, Option<u16>)>> {
    let d = dex();
    let enc = |t: &str| -> Vec<u8> {
        t.bytes()
            .map(|c| match c {
                b'A'..=b'Z' => 0xBB + (c - b'A'),
                b'a'..=b'z' => 0xD5 + (c - b'a'),
                _ => 0,
            })
            .chain([0xFF])
            .collect()
    };
    let mut start = None;
    'find: for (a, b) in [("Pound", "Karate Chop"), ("POUND", "KARATE CHOP")] {
        let (na, nb) = (enc(a), enc(b));
        let mut at = 0;
        while let Some(i) = rom.get(at..).and_then(|r| r.windows(na.len()).position(|w| w == na)) {
            let o = at + i;
            at = o + 1;
            for w in 13usize..=20 {
                if rom.get(o + w..o + w + nb.len()) == Some(&nb[..]) && o >= w {
                    start = Some((o - w, w));
                    break 'find;
                }
            }
        }
    }
    let Some((start, w)) = start else { return Vec::new() };
    let official: Vec<(String, u16)> = (1..=1000u16).map(|id| (d.move_name(id), id)).filter(|(n, _)| !n.starts_with("Move #")).collect();
    let mut v = vec![None];
    for id in 1..1500usize {
        let Some(name) = crate::romguide::g3_text(rom, start + id * w, w).map(|s| s.trim().to_string()) else { break };
        if name.is_empty() || name.contains('?') && name.len() < 2 {
            v.push(None);
            continue;
        }
        // CFRU keeps the official order up to Psycho Boost.
        if id <= MAX_MOVE as usize {
            v.push(Some((d.move_name(id as u16), Some(id as u16))));
            continue;
        }
        v.push(Some((title(&name), official_move(&name, &official))));
    }
    v
}

/// Lower-case words of a move name; squashed names are split where case changes
/// ("PsyshieldRam" → psyshield ram), "1000" reads as "thousand".
fn words(name: &str) -> Vec<String> {
    let mut spaced = String::new();
    let mut prev_lower = false;
    for c in name.chars() {
        if c.is_ascii_uppercase() && prev_lower {
            spaced.push(' ');
        }
        prev_lower = c.is_ascii_lowercase();
        spaced.push(if c.is_ascii_alphanumeric() { c } else { ' ' });
    }
    spaced.split_whitespace().map(|w| if w == "1000" { "thousand".to_string() } else { w.to_lowercase() }).collect()
}

/// The official move a ROM's (often abbreviated) move name stands for: an exact match,
/// else the one official name it cuts short, else the one it abbreviates word by word
/// ("Dazzle Gleam" → Dazzling Gleam, "Elec Terrain" → Electric Terrain, "Teary Look" →
/// Tearful Look): same number of words, each no longer than the official word and sharing its
/// first four letters with it (or being all of its start). None when nothing, or more than one, fits.
fn official_move(name: &str, official: &[(String, u16)]) -> Option<u16> {
    // CFRU's 12-letter names for Gen 6 / 7 moves that no rule could guess.
    const ALIASES: [(&str, &str); 19] = [
        ("Doll Eyes", "Baby-Doll Eyes"),
        ("Disarm Cry", "Disarming Voice"),
        ("Flower Guard", "Flower Shield"),
        ("Petal Storm", "Petal Blizzard"),
        ("Space Hole", "Hyperspace Hole"),
        ("Space Fury", "Hyperspace Fury"),
        ("Cliff Blades", "Precipice Blades"),
        ("Steam Pump", "Steam Eruption"),
        ("Water Star", "Water Shuriken"),
        ("Power-Up Hit", "Power-Up Punch"),
        ("Draco Hammer", "Dragon Hammer"),
        ("First Press", "First Impression"),
        ("Geist Beam", "Moongeist Beam"),
        ("Spirit Lock", "Spirit Shackle"),
        ("Bad Tantrum", "Stomping Tantrum"),
        ("Sunsteel Ram", "Sunsteel Strike"),
        ("Crafty Guard", "Crafty Shield"),
        ("TrickoTreat", "Trick-or-Treat"),
        ("Woods Curse", "Forest's Curse"),
    ];
    let name = ALIASES.iter().find(|a| super::dex::ident(a.0) == super::dex::ident(name)).map(|a| a.1).unwrap_or(name);
    let key = super::dex::ident(name);
    if key.is_empty() {
        return None;
    }
    if let Some(x) = official.iter().find(|(n, _)| super::dex::ident(n) == key) {
        return Some(x.1);
    }
    let unique = |v: Vec<u16>| -> Option<u16> { (v.len() == 1).then(|| v[0]) };
    if key.len() >= 8 {
        if let Some(id) = unique(official.iter().filter(|(n, _)| super::dex::ident(n).starts_with(&key)).map(|x| x.1).collect()) {
            return Some(id);
        }
    }
    let mine = words(name);
    let fits = |a: &str, b: &str| {
        let common = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
        // An abbreviation only ever shortens a word.
        a == b || a.len() < b.len() && (common >= 4 || common == a.len())
    };
    unique(
        official
            .iter()
            .filter(|(n, _)| {
                let theirs = words(n);
                theirs.len() == mine.len() && mine.iter().zip(&theirs).all(|(a, b)| fits(a, b))
            })
            .map(|x| x.1)
            .collect(),
    )
}

/// One CFRU party Pokémon (100 bytes, unencrypted, parts in G A E M order). With the
/// hack's ROM tables it becomes an official PK5 / PK6 / PK7 the bank can hold; without
/// them (or if it can't be converted) it stays "cfru" and says why.
pub fn cfru_mon(b: &[u8], t: Option<&CfruTables>, location: String, place: Place) -> Mon {
    let d = dex();
    let (g, a, e, m) = (&b[0x20..0x2C], &b[0x2C..0x38], &b[0x38..0x44], &b[0x44..0x50]);
    let sp = u16le(g, 0);
    let pid = u32le(b, 0);
    let otid = u32le(b, 4);
    let ivw = u32le(m, 4);
    let (tid, sid) = (otid & 0xFFFF, otid >> 16);
    let nick = text(&b[0x08..0x12]);
    let raw_moves: Vec<u16> = (0..4).map(|k| u16le(a, 2 * k)).collect();
    let (species, national, moves, converted) = match t {
        Some(t) => {
            let info: Vec<(String, Option<u16>)> = raw_moves.iter().map(|&mv| if mv == 0 { (String::new(), Some(0)) } else { t.move_info(mv) }).collect();
            let national = t.national(sp);
            let official: Result<[u16; 4], String> = info
                .iter()
                .map(|(n, id)| id.ok_or_else(|| format!("its move {n} doesn't exist in the official games")))
                .collect::<Result<Vec<u16>, String>>()
                .map(|v| [v[0], v[1], v[2], v[3]]);
            let converted = official.and_then(|mv| super::convert::cfru_to_bank(b, national.unwrap_or(0), mv));
            let names = info.into_iter().filter(|(n, _)| !n.is_empty()).map(|(n, id)| id.filter(|&i| i > 0).map(|i| d.move_name(i)).unwrap_or(n)).collect();
            (t.species_name(sp), national, names, Some(converted))
        }
        None => {
            let national = (sp <= 411).then(|| d.gen3_national(sp)).flatten();
            let name = national.map(|n| d.name(n)).unwrap_or_else(|| format!("Species #{sp} (this game's numbering)"));
            (name, national, raw_moves.iter().filter(|&&mv| mv != 0).map(|&mv| if mv <= MAX_MOVE { d.move_name(mv) } else { format!("Move #{mv}") }).collect(), None)
        }
    };
    let (format, raw, problem) = match converted {
        Some(Ok((bytes, f))) => (f.to_string(), bytes, None),
        Some(Err(why)) => ("cfru".to_string(), b.to_vec(), Some(why)),
        None => ("cfru".to_string(), b.to_vec(), Some("Lantern needs this hack's ROM to tell which species and moves these are".to_string())),
    };
    Mon {
        national,
        nickname: (!nick.is_empty() && super::dex::ident(&nick) != super::dex::ident(&species)).then_some(nick),
        species,
        level: b[0x54],
        shiny: (tid ^ sid ^ (pid & 0xFFFF) ^ (pid >> 16)) < 8,
        egg: (ivw >> 30) & 1 == 1,
        nature: Some(NATURES[(pid % 25) as usize].to_string()),
        item: None,
        moves,
        ivs: Some([0, 5, 10, 20, 25, 15].map(|s| ((ivw >> s) & 31) as u8)),
        evs: Some([e[0], e[1], e[2], e[4], e[5], e[3]]),
        ot: Some(text(&b[0x14..0x1B])),
        ot_id: Some(tid),
        location,
        place,
        problem,
        format,
        raw: Some(raw),
        form: 0,
    }
}

/// Complete Fire Red Upgrade (CFRU) hacks such as Unbound: the same sections as FireRed
/// under their own signature, and Pokémon stored unencrypted with their four parts in a
/// fixed order. Species and move numbers are the hack's own: they are matched to the
/// official ones from its ROM, so the party can be stored in the bank. Reads the trainer
/// and party.
pub fn read_cfru(save: &[u8], rom: &[u8]) -> Result<(String, Vec<Mon>), String> {
    const SIG: u32 = 0x0112_1999;
    let mut best: Option<(u32, [usize; 14])> = None;
    for slot in 0..2 {
        let mut map = [usize::MAX; 14];
        let mut idx = 0;
        for i in 0..14 {
            let o = (slot * 14 + i) * 0x1000;
            if o + 0x1000 > save.len() || u32le(save, o + 0xFF8) != SIG {
                break;
            }
            let id = u16le(save, o + 0xFF4) as usize;
            if id < 14 {
                map[id] = o;
            }
            idx = u32le(save, o + 0xFFC);
        }
        if map.iter().all(|&o| o != usize::MAX) && best.map(|b| idx > b.0).unwrap_or(true) {
            best = Some((idx, map));
        }
    }
    let (_, map) = best.ok_or("not a CFRU save (or it hasn't been saved in-game yet)")?;
    let tables = CfruTables::from_rom(rom);
    let sb2 = map[0];
    let trainer = format!("{} ({:05})", text(&save[sb2..sb2 + 8]), u16le(save, sb2 + 0x0A));
    let sb1 = map[1];
    let count = (u32le(save, sb1 + 0x34) as usize).min(6);
    let mut mons = Vec::new();
    for i in 0..count {
        let b = &save[sb1 + 0x38 + i * 100..sb1 + 0x38 + i * 100 + 100];
        if u16le(b, 0x20) == 0 {
            continue;
        }
        mons.push(cfru_mon(b, Some(&tables), format!("Party {}", i + 1), Place::Party(i)));
    }
    Ok((trainer, mons))
}

fn title(s: &str) -> String {
    if s.chars().any(|c| c.is_ascii_lowercase()) {
        return s.to_string();
    }
    let mut out = String::new();
    let mut start = true;
    for c in s.chars() {
        out.push(if start { c } else { c.to_ascii_lowercase() });
        start = !c.is_alphanumeric();
    }
    out
}

#[cfg(test)]
mod cfru_probe {
    /// `UNBOUND_ROM=path cargo test cfru_probe -- --nocapture`: how Unbound's moves map.
    #[test]
    fn cfru_probe() {
        let Ok(p) = std::env::var("UNBOUND_ROM") else { return };
        let rom = std::fs::read(p).unwrap();
        let t = super::CfruTables::from_rom(&rom);
        let (mut ok, mut miss) = (0, Vec::new());
        for id in 1..t.moves.len() as u16 {
            match t.move_info(id) {
                (_, Some(_)) => ok += 1,
                (n, None) => miss.push(format!("{id}:{n}")),
            }
        }
        println!("moves mapped {ok}, unmapped {}: {:?}", miss.len(), &miss[..miss.len().min(60)]);
        let d = crate::bank::dex::dex();
        for (id, m) in t.moves.iter().enumerate() {
            if let Some((n, Some(o))) = m {
                if crate::bank::dex::ident(n) != crate::bank::dex::ident(&d.move_name(*o)) {
                    println!("fuzzy {id}: {n} -> {}", d.move_name(*o));
                }
            }
        }
        for id in [355u16, 356, 400, 450, 520, 600] {
            println!("move {id} -> {:?}", t.move_info(id));
        }
        // Unbound's real party Pokémon, converted, then on to every other format.
        if let Ok(save) = std::env::var("UNBOUND_SAVE").map(|p| std::fs::read(p).unwrap()) {
            let (_, mons) = super::read_cfru(&save, &rom).unwrap();
            for m in &mons {
                println!("party: {} Lv{} {:?} fmt={} problem={:?}", m.species, m.level, m.moves, m.format, m.problem);
                let raw = m.raw.clone().unwrap();
                let tr = crate::bank::gen67::Trainer3ds { name: "Test".into(), gender: 0, tid: 1, sid: 2, country: 0, region: 0, console_region: 0, language: 2, gen: 6 };
                for to in ["pk3", "pk4", "pk5", "pk6", "pk7"] {
                    let r = crate::bank::convert::for_target_with(&raw, &m.format, to, Some(&tr));
                    let back = r.as_ref().ok().and_then(|b| match to {
                        "pk3" => crate::bank::gen3::read_mon(b, false, String::new(), crate::bank::Place::Party(0)),
                        "pk4" => crate::bank::gen4::read_pk4(b, false, String::new(), crate::bank::Place::Party(0), &|_| None),
                        "pk5" => crate::bank::gen5::read_pk5(b, false, String::new(), crate::bank::Place::Party(0)),
                        f => crate::bank::gen67::read_mon(b, false, f, 807, String::new(), crate::bank::Place::Party(0)),
                    });
                    match (r, back) {
                        (Ok(_), Some(b)) => println!("  -> {to}: {} Lv{} {:?} {:?} ot={:?} problem={:?}", b.species, b.level, b.moves, b.nature, b.ot, b.problem),
                        (Ok(_), None) => println!("  -> {to}: converted but doesn't read back!"),
                        (Err(e), _) => println!("  -> {to}: {e}"),
                    }
                }
            }
        }
        let nat = (1..1500u16).filter(|&s| t.national(s).is_some()).count();
        println!("species with national: {nat}; 496 -> {:?} {}", t.national(496), t.species_name(496));
    }
}

// ---- pokeemerald-expansion hacks (Lazarus…) ----------------------------------------
//
// Expansion keeps Emerald's save layout and 80-byte box Pokémon, but numbers species by
// National Dex and packs more into the same bytes (checked against a Lazarus save):
//   G: species 11 bits (+ tera type), held item 10 bits (its own item list), experience
//      21 bits (+ 11th nickname character), Poké Ball in bytes 10-11 (6 bits, its own
//      ball list, + 12th nickname character)
//   A: moves 11 bits each (official move ids; + evolution trackers / hyper training)
//   M: origins bits 11-14 are the Dynamax level (not the ball); IV word bit 31 is
//      Gigantamax (not the ability); the ability is a 2-bit number in bits 29-30 of the
//      ribbon word (2 = hidden).
// Lantern keeps these Pokémon in that native form ("pk3x"): nothing is lost storing them
// or moving them between expansion hacks, and they convert to official games on the way.

/// Lantern's name for a pokeemerald-expansion box Pokémon.
pub const PK3X: &str = "pk3x";
/// Gen 3's last species number (Chimecho); vanilla saves never go past it.
const GEN3_LAST: u16 = 411;
/// Expansion numbers species by National Dex up to here (Gen 8); older versions of it put
/// regional forms right after, so higher numbers are trusted only when the nickname agrees.
const EXPANSION_LAST_NATIONAL: u16 = 905;

/// Expansion's ball numbers → Gen 3 / 4's (Master 1, Ultra 2, Great 3, Poké 4, Safari 5,
/// Net 6, Dive 7, Nest 8, Repeat 9, Timer 10, Luxury 11, Premier 12). Others → Poké Ball.
fn ball_to_gen3(b: u16) -> u16 {
    match b {
        1 => 4,
        2 => 3,
        3 => 2,
        4 => 1,
        5 => 12,
        7 => 6,
        8 => 8,
        9 => 7,
        11 => 10,
        13 => 9,
        14 => 11,
        23 => 5,
        _ => 4,
    }
}
fn ball_from_gen3(b: u16) -> u16 {
    (1..=27).find(|&x| ball_to_gen3(x) == b && x != 0).filter(|_| (1..=12).contains(&b)).unwrap_or(1)
}

fn put16(b: &mut [u8], o: usize, v: u16) {
    b[o..o + 2].copy_from_slice(&v.to_le_bytes());
}
fn put32(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}

/// A pk3's bytes decrypted, with the four parts put back in G A E M order (the layout
/// CFRU uses), padded to the 100-byte party size. None if its checksum is wrong.
fn plain(raw: &[u8]) -> Option<Vec<u8>> {
    if raw.len() < 80 {
        return None;
    }
    let pid = u32le(raw, 0);
    let key = pid ^ u32le(raw, 4);
    let mut data = [0u8; 48];
    for i in 0..12 {
        let w = u32le(raw, 0x20 + i * 4) ^ key;
        data[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    let sum = (0..24).fold(0u16, |a, i| a.wrapping_add(u16le(&data, i * 2)));
    if sum != u16le(raw, 0x1C) {
        return None;
    }
    let order = ORDERS[(pid % 24) as usize].as_bytes();
    let mut out = vec![0u8; 100];
    out[..raw.len().min(100)].copy_from_slice(&raw[..raw.len().min(100)]);
    for (k, part) in [b'G', b'A', b'E', b'M'].iter().enumerate() {
        let i = order.iter().position(|x| x == part)?;
        out[0x20 + k * 12..0x20 + k * 12 + 12].copy_from_slice(&data[i * 12..i * 12 + 12]);
    }
    Some(out)
}

/// Is this a whole expansion (or Gen 3) Pokémon, its checksum intact?
pub fn pk3x_ok(raw: &[u8]) -> bool {
    plain(raw).is_some()
}

/// The reverse of `plain`: a G A E M ordered box Pokémon (first 80 bytes) shuffled for
/// its PID, checksummed and encrypted.
fn seal(p: &[u8]) -> Vec<u8> {
    let pid = u32le(p, 0);
    let key = pid ^ u32le(p, 4);
    let order = ORDERS[(pid % 24) as usize].as_bytes();
    let mut data = [0u8; 48];
    for (i, part) in order.iter().enumerate() {
        let k = [b'G', b'A', b'E', b'M'].iter().position(|x| x == part).unwrap_or(0);
        data[i * 12..i * 12 + 12].copy_from_slice(&p[0x20 + k * 12..0x20 + k * 12 + 12]);
    }
    let sum = (0..24).fold(0u16, |a, i| a.wrapping_add(u16le(&data, i * 2)));
    let mut out = p[..80].to_vec();
    put16(&mut out, 0x1C, sum);
    for i in 0..12 {
        let w = u32le(&data, i * 4) ^ key;
        out[0x20 + i * 4..0x24 + i * 4].copy_from_slice(&w.to_le_bytes());
    }
    out
}

/// A `plain` expansion Pokémon rewritten with Gen 3's meanings, for reading it and for
/// the CFRU → official conversion: extras masked off species, item, experience and
/// moves; the ball back in the origins bits; the ability in IV bit 31 (a hidden ability
/// becomes the first, as official games before Gen 5 have none).
fn expansion_fields(p: &mut [u8]) {
    put16(p, 0x20, u16le(p, 0x20) & 0x7FF); // species
    put16(p, 0x22, u16le(p, 0x22) & 0x3FF); // held item
    put32(p, 0x24, u32le(p, 0x24) & 0x1F_FFFF); // experience
    for k in 0..4 {
        put16(p, 0x2C + 2 * k, u16le(p, 0x2C + 2 * k) & 0x7FF); // moves
    }
    let ball = ball_to_gen3(u16le(p, 0x2A) & 0x3F);
    let origins = (u16le(p, 0x46) & !(0xF << 11)) | (ball << 11);
    put16(p, 0x46, origins);
    let ability = (u32le(p, 0x4C) >> 29) & 3;
    let ivw = (u32le(p, 0x48) & 0x7FFF_FFFF) | if ability == 1 { 1 << 31 } else { 0 };
    put32(p, 0x48, ivw);
}

/// National Dex number of an expansion species: trusted up to Gen 8; past that only when
/// the default nickname agrees (higher numbers are regional forms in older versions).
fn expansion_national(sp: u16, nick: &str) -> Option<u16> {
    let d = dex();
    if sp == 0 {
        None
    } else if sp <= EXPANSION_LAST_NATIONAL {
        Some(sp)
    } else {
        (super::dex::ident(&d.name(sp)) == super::dex::ident(nick)).then_some(sp)
    }
}

/// Does this Emerald-layout save number its species by National Dex
/// (pokeemerald-expansion) instead of Gen 3's own numbering? Yes when a species is past
/// Gen 3's last, or when default nicknames match the National names better.
pub fn uses_national_numbers(mons: &[Mon]) -> bool {
    let d = dex();
    let (mut national, mut gen3) = (0, 0);
    for m in mons.iter().filter(|m| m.format == "pk3") {
        let Some(p) = m.raw.as_deref().and_then(plain) else { continue };
        let sp = u16le(&p, 0x20) & 0x7FF;
        if sp > GEN3_LAST {
            return true;
        }
        let nick = super::dex::ident(&text(&p[0x08..0x12]));
        if nick.is_empty() {
            continue;
        }
        if super::dex::ident(&d.name(sp)) == nick {
            national += 1;
        }
        if d.gen3_national(sp).map(|n| super::dex::ident(&d.name(n)) == nick).unwrap_or(false) {
            gen3 += 1;
        }
    }
    national > gen3
}

/// One expansion Pokémon (80-byte box or 100-byte party form) as Lantern shows it. Kept
/// in its native form (format "pk3x", the 80 box bytes), so it can be stored and moved
/// between expansion hacks without losing anything.
pub fn read_pk3x(raw: &[u8], party: bool, location: String, place: Place) -> Option<Mon> {
    let d = dex();
    if u32le(raw, 0) == 0 && u32le(raw, 4) == 0 {
        return None;
    }
    let (mut p, problem) = match plain(raw) {
        Some(p) => (p, None),
        None => {
            // Bad checksum: show it as Gen 3 would, flagged.
            let mut m = read_mon(raw, party, location, place)?;
            m.format = PK3X.into();
            m.raw = Some(raw[..80].to_vec());
            return Some(m);
        }
    };
    expansion_fields(&mut p);
    let sp = u16le(&p, 0x20);
    if sp == 0 {
        return None;
    }
    let pid = u32le(&p, 0);
    let otid = u32le(&p, 4);
    let (tid, sid) = (otid & 0xFFFF, otid >> 16);
    let nick = text(&p[0x08..0x12]);
    let national = expansion_national(sp, &nick);
    let base = national.or_else(|| d.national_from_ident(&nick));
    let species = match (national, base) {
        (Some(n), _) => d.name(n),
        (None, Some(n)) => format!("{} (regional form)", d.name(n)),
        (None, None) => format!("Species #{sp} (this game's numbering)"),
    };
    let exp = u32le(&p, 0x24);
    let level = if party && raw.len() >= 100 && raw[0x54] > 0 { raw[0x54] } else { base.map(|n| d.level(n, exp)).unwrap_or(1) };
    let ivw = u32le(&p, 0x48);
    let e = &p[0x38..0x44];
    let item = u16le(&p, 0x22);
    Some(Mon {
        national,
        nickname: (!nick.is_empty() && super::dex::ident(&nick) != super::dex::ident(&species) && national.is_some()).then_some(nick),
        species,
        level,
        shiny: (tid ^ sid ^ (pid & 0xFFFF) ^ (pid >> 16)) < 8,
        egg: (ivw >> 30) & 1 == 1 || p[0x13] & 4 != 0,
        nature: Some(NATURES[(pid % 25) as usize].to_string()),
        item: (item != 0).then(|| format!("Item #{item} (this hack's numbering)")),
        moves: (0..4).map(|k| u16le(&p, 0x2C + 2 * k)).filter(|&mv| mv != 0).map(|mv| d.move_name(mv)).collect(),
        ivs: Some([0, 5, 10, 20, 25, 15].map(|s| ((ivw >> s) & 31) as u8)),
        evs: Some([e[0], e[1], e[2], e[4], e[5], e[3]]),
        ot: Some(text(&p[0x14..0x1B])),
        ot_id: Some(tid),
        location,
        place,
        problem,
        format: PK3X.into(),
        raw: Some(raw[..80].to_vec()),
        form: 0,
    })
}

/// Re-reads Emerald-layout Pokémon whose save numbers species by National Dex.
pub fn renumber_national(mons: Vec<Mon>) -> Vec<Mon> {
    mons.into_iter()
        .map(|m| {
            let party = matches!(m.place, Place::Party(_));
            match m.raw.as_deref().filter(|_| m.format == "pk3") {
                Some(raw) => read_pk3x(raw, party, m.location.clone(), m.place.clone()).unwrap_or(m),
                None => m,
            }
        })
        .collect()
}

/// An expansion Pokémon as an official one (PK5 / PK6 / PK7, like a CFRU hack's): its
/// species and moves are already official numbers.
pub fn pk3x_to_official(raw: &[u8]) -> Result<(Vec<u8>, &'static str), String> {
    let mut p = plain(raw).ok_or("this Pokémon's data is corrupt (checksum)")?;
    expansion_fields(&mut p);
    let sp = u16le(&p, 0x20);
    let nick = text(&p[0x08..0x12]);
    let national = expansion_national(sp, &nick).ok_or_else(|| {
        match dex().national_from_ident(&nick) {
            Some(n) => format!("it's a regional form of {} (this hack's species #{sp}), which Lantern can't convert yet", dex().name(n)),
            None => format!("Lantern can't tell which species #{sp} is"),
        }
    })?;
    if p[0x54] == 0 {
        p[0x54] = dex().level(national, u32le(&p, 0x24));
    }
    let moves = [0, 1, 2, 3].map(|k| u16le(&p, 0x2C + 2 * k));
    super::convert::cfru_to_bank(&p, national, moves)
}

/// An official Gen 3 Pokémon (pk3) for an expansion hack: species renumbered by National
/// Dex, the ball and ability moved where expansion keeps them. Its held item is dropped
/// (expansion has its own item list).
pub fn pk3_to_pk3x(raw: &[u8]) -> Result<Vec<u8>, String> {
    let mut p = plain(raw).ok_or("this Pokémon's data is corrupt (checksum)")?;
    let internal = u16le(&p, 0x20);
    let national = dex().gen3_national(internal).ok_or_else(|| format!("unknown Gen 3 species #{internal}"))?;
    put16(&mut p, 0x20, national); // tera type 0
    put16(&mut p, 0x22, 0); // held item
    // Experience fits 21 bits (Gen 3's maximum is 1,640,000); no 11th nickname character.
    let exp = u32le(&p, 0x24) & 0x1F_FFFF;
    put32(&mut p, 0x24, exp);
    let origins = u16le(&p, 0x46);
    let ball = ball_from_gen3((origins >> 11) & 0xF);
    put16(&mut p, 0x2A, ball); // ball, no 12th nickname character
    put16(&mut p, 0x46, origins & !(0xF << 11)); // Dynamax level 0
    let ivw = u32le(&p, 0x48);
    let ability = ivw >> 31;
    put32(&mut p, 0x48, ivw & 0x7FFF_FFFF); // Gigantamax off
    let ribbons = (u32le(&p, 0x4C) & !(0xF << 27)) | (ability << 29); // shadow / unused off
    put32(&mut p, 0x4C, ribbons);
    put16(&mut p, 0x1E, 0); // HP lost / shiny modifier
    p[0x12] &= 7; // language only (no nature mint)
    Ok(seal(&p))
}

#[cfg(test)]
mod expansion_tests {
    use super::*;

    /// An official Gen 3 Wingull (ability 2, Great Ball) renumbered for an expansion hack
    /// reads back as the same Pokémon.
    #[test]
    fn pk3_to_pk3x_keeps_the_pokemon() {
        let d = dex();
        let internal = (1..=411u16).find(|&i| d.gen3_national(i) == Some(278)).unwrap();
        let mut p = vec![0u8; 100];
        put32(&mut p, 0, 0x1234_5679); // PID
        put32(&mut p, 4, 0x0000_2611); // OT id
        p[0x08..0x12].copy_from_slice(&[0xFF; 10]); // no nickname
        p[0x12] = 2; // English
        put16(&mut p, 0x20, internal);
        put16(&mut p, 0x22, 13); // a held item (dropped)
        put32(&mut p, 0x24, 1000); // experience
        put16(&mut p, 0x2C, 17); // Wing Attack
        put16(&mut p, 0x2E, 45); // Growl
        put16(&mut p, 0x46, 15 | (3 << 11)); // met Lv 15, Great Ball
        put32(&mut p, 0x48, 31 | (1 << 31)); // HP IV 31, second ability
        let raw = seal(&p);
        assert!(pk3x_ok(&raw));
        let x = pk3_to_pk3x(&raw).unwrap();
        let m = read_pk3x(&x, false, String::new(), Place::Box(0, 0)).unwrap();
        assert_eq!(m.national, Some(278));
        assert_eq!(m.species, "Wingull");
        assert_eq!(m.moves, vec!["Wing Attack".to_string(), "Growl".to_string()]);
        assert_eq!(m.level, d.level(278, 1000));
        assert_eq!(m.item, None);
        assert_eq!(m.ivs.unwrap()[0], 31);
        let q = plain(&x).unwrap();
        assert_eq!(u16le(&q, 0x2A) & 0x3F, 2, "Great Ball in expansion's numbering");
        assert_eq!((u32le(&q, 0x4C) >> 29) & 3, 1, "second ability");
        assert_eq!(u32le(&q, 0x48) >> 31, 0, "no Gigantamax");
        assert_eq!((u16le(&q, 0x46) >> 11) & 0xF, 0, "no Dynamax level");
        // And on to an official game again: Wingull at the same level.
        let (bytes, f) = pk3x_to_official(&x).unwrap();
        assert_eq!(f, "pk5");
        assert_eq!(u16le(&crate::bank::convert::pk4_plain(&bytes).unwrap(), 0x08), 278);
    }
}
