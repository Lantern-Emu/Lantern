//! Converting Pokémon between game formats, and encoding them for a target save.
//!
//! Formats: "pk3" (Gen 3: FireRed / LeafGreen / Ruby / Sapphire / Emerald, 80 bytes in a box)
//! and "pk4" (Gen 4: HeartGold / SoulSilver, 136 bytes in a box).
//!
//! Gen 3 -> Gen 4 follows Pal Park: same PID, IVs, EVs, moves, experience, OT and
//! nickname; met at Pal Park at the current level on today's date; friendship 70;
//! Hoenn ribbons carried over. Abilities come from the Gen 3 game's own species table
//! (read from a Gen 3 ROM in the library), so the converted Pokémon has the ability it
//! really had.
//!
//! Gen 4 -> Gen 3 has no official route. Lantern does it only when everything fits Gen 3
//! (species #1–386, Gen 3 moves, an item and ability Gen 3 has); Sinnoh-only data (Sinnoh
//! ribbons, met data) can't be kept, and the confirm step says so.

use super::dex::dex;
use std::collections::HashMap;
use std::sync::OnceLock;

fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn put16(b: &mut [u8], o: usize, v: u16) {
    b[o..o + 2].copy_from_slice(&v.to_le_bytes());
}
fn put32(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}

// ---- Gen 3 -----------------------------------------------------------------------

const ORDERS3: [&str; 24] = [
    "GAEM", "GAME", "GEAM", "GEMA", "GMAE", "GMEA", "AGEM", "AGME", "AEGM", "AEMG", "AMGE", "AMEG",
    "EGAM", "EGMA", "EAGM", "EAMG", "EMGA", "EMAG", "MGAE", "MGEA", "MAGE", "MAEG", "MEGA", "MEAG",
];

/// A Gen 3 Pokémon opened up: the 32-byte header and the four 12-byte parts.
pub struct Pk3 {
    pub head: [u8; 32],
    pub g: [u8; 12],
    pub a: [u8; 12],
    pub e: [u8; 12],
    pub m: [u8; 12],
}

impl Pk3 {
    pub fn decode(raw: &[u8]) -> Option<Pk3> {
        if raw.len() < 80 {
            return None;
        }
        let (pid, otid) = (u32le(raw, 0), u32le(raw, 4));
        let key = pid ^ otid;
        let mut data = [0u8; 48];
        for i in 0..12 {
            put32(&mut data, i * 4, u32le(raw, 0x20 + i * 4) ^ key);
        }
        let sum = (0..24).fold(0u16, |a, i| a.wrapping_add(u16le(&data, i * 2)));
        if sum != u16le(raw, 0x1C) {
            return None;
        }
        let order = ORDERS3[(pid % 24) as usize].as_bytes();
        let part = |c: u8| {
            let i = order.iter().position(|&x| x == c).unwrap_or(0);
            let mut p = [0u8; 12];
            p.copy_from_slice(&data[i * 12..i * 12 + 12]);
            p
        };
        let mut head = [0u8; 32];
        head.copy_from_slice(&raw[..32]);
        Some(Pk3 { head, g: part(b'G'), a: part(b'A'), e: part(b'E'), m: part(b'M') })
    }

    /// Back to the game's 80 bytes: checksum, shuffle, encrypt.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = self.head.to_vec();
        out.resize(80, 0);
        let (pid, otid) = (u32le(&out, 0), u32le(&out, 4));
        let order = ORDERS3[(pid % 24) as usize].as_bytes();
        let mut data = [0u8; 48];
        for (i, c) in order.iter().enumerate() {
            let p = match c {
                b'G' => &self.g,
                b'A' => &self.a,
                b'E' => &self.e,
                _ => &self.m,
            };
            data[i * 12..i * 12 + 12].copy_from_slice(p);
        }
        let sum = (0..24).fold(0u16, |a, i| a.wrapping_add(u16le(&data, i * 2)));
        put16(&mut out, 0x1C, sum);
        let key = pid ^ otid;
        for i in 0..12 {
            put32(&mut out, 0x20 + i * 4, u32le(&data, i * 4) ^ key);
        }
        out
    }
}

/// Gen 3 text: one byte per character.
fn g3_code(c: char) -> Option<u8> {
    Some(match c {
        ' ' => 0x00,
        'é' => 0x1B,
        '0'..='9' => 0xA1 + (c as u8 - b'0'),
        '!' => 0xAB,
        '?' => 0xAC,
        '.' => 0xAD,
        '-' => 0xAE,
        '…' => 0xB0,
        '“' => 0xB1,
        '”' => 0xB2,
        '‘' => 0xB3,
        '\'' | '’' => 0xB4,
        '♂' => 0xB5,
        '♀' => 0xB6,
        ',' => 0xB8,
        '/' => 0xBA,
        'A'..='Z' => 0xBB + (c as u8 - b'A'),
        'a'..='z' => 0xD5 + (c as u8 - b'a'),
        _ => return None,
    })
}

fn g3_encode(s: &str, len: usize) -> Result<Vec<u8>, char> {
    let mut v = Vec::with_capacity(len);
    for c in s.chars().take(len) {
        v.push(g3_code(c).ok_or(c)?);
    }
    v.resize(len, 0xFF);
    Ok(v)
}

/// A Gen 3 game's species table (from its ROM): abilities and gender ratio by internal id.
pub struct Personal3 {
    entries: HashMap<u16, ([u8; 2], u8)>,
}

impl Personal3 {
    /// Finds gBaseStats in a Gen 3 ROM by Bulbasaur's stats (45/49/49/45/65/65, Grass/Poison).
    pub fn from_rom(rom: &[u8]) -> Option<Personal3> {
        let pat = [45u8, 49, 49, 45, 65, 65, 12, 3];
        let i = rom.windows(pat.len()).position(|w| w == pat)?;
        let t = i.checked_sub(28)?;
        let mut entries = HashMap::new();
        for sp in 1..=411u16 {
            let o = t + 28 * sp as usize;
            if o + 28 > rom.len() {
                break;
            }
            entries.insert(sp, ([rom[o + 22], rom[o + 23]], rom[o + 16]));
        }
        Some(Personal3 { entries })
    }

    /// The ability a species (by the game's internal id) has in a Gen 3 game for its
    /// ability bit: the second one if it has two and the bit is set, else the first.
    pub fn ability(&self, internal: u16, second: bool) -> Option<u16> {
        let (a, _) = self.entries.get(&internal)?;
        let id = if second && a[1] != 0 { a[1] } else { a[0] };
        (id != 0).then_some(id as u16)
    }
}

/// The species table of the first vanilla Gen 3 ROM in the library (cached).
pub fn personal3() -> Result<&'static Personal3, String> {
    static P: OnceLock<Option<Personal3>> = OnceLock::new();
    P.get_or_init(|| {
        let lib = crate::config::Library::load().ok()?;
        lib.games.iter().filter(|g| g.system == "gba" && g.kind.as_deref() != Some("hack") && g.patch.is_none()).find_map(|g| {
            let rom = std::fs::read(crate::config::expand(&g.path)).ok()?;
            if rom.len() > 16 << 20 || super::gen3::rom_game(&rom).is_none() {
                return None;
            }
            Personal3::from_rom(&rom)
        })
    })
    .as_ref()
    .ok_or_else(|| "converting between Gen 3 and Gen 4 needs a Gen 3 game (FireRed, Emerald…) in the library, to look up abilities".into())
}

pub(crate) fn national_to_internal(n: u16) -> Option<u16> {
    static R: OnceLock<HashMap<u16, u16>> = OnceLock::new();
    let r = R.get_or_init(|| (1..=411u16).filter_map(|i| dex().gen3_national(i).map(|n| (n, i))).collect());
    r.get(&n).copied()
}

// ---- Gen 4 -----------------------------------------------------------------------

const ORDERS4: [&str; 24] = [
    "ABCD", "ABDC", "ACBD", "ACDB", "ADBC", "ADCB", "BACD", "BADC", "BCAD", "BCDA", "BDAC", "BDCA",
    "CABD", "CADB", "CBAD", "CBDA", "CDAB", "CDBA", "DABC", "DACB", "DBAC", "DBCA", "DCAB", "DCBA",
];

fn crypt4(data: &mut [u8], seed: u32) {
    let mut s = seed;
    for w in data.chunks_exact_mut(2) {
        s = s.wrapping_mul(0x41C6_4E6D).wrapping_add(0x6073);
        let v = u16le(w, 0) ^ (s >> 16) as u16;
        w.copy_from_slice(&v.to_le_bytes());
    }
}

/// A Gen 4 box Pokémon decrypted and unshuffled: 136 bytes at the documented offsets
/// (0x08 species … 0x68 OT name). None if its checksum is wrong.
pub fn pk4_plain(raw: &[u8]) -> Option<Vec<u8>> {
    if raw.len() < 136 {
        return None;
    }
    let pid = u32le(raw, 0);
    let checksum = u16le(raw, 6);
    let mut data = raw[8..0x88].to_vec();
    crypt4(&mut data, checksum as u32);
    let sum = data.chunks_exact(2).fold(0u16, |a, w| a.wrapping_add(u16le(w, 0)));
    if sum != checksum {
        return None;
    }
    let order = ORDERS4[(((pid >> 13) & 31) % 24) as usize].as_bytes();
    let mut u = raw[..136].to_vec();
    for (c, dst) in [(b'A', 0x08), (b'B', 0x28), (b'C', 0x48), (b'D', 0x68)] {
        let i = order.iter().position(|&x| x == c).unwrap_or(0);
        u[dst..dst + 32].copy_from_slice(&data[i * 32..i * 32 + 32]);
    }
    Some(u)
}

/// Back to the game's 136 box bytes: checksum, shuffle, encrypt.
pub fn pk4_encode(plain: &[u8]) -> Vec<u8> {
    let mut out = plain[..136].to_vec();
    let pid = u32le(&out, 0);
    let sum = plain[8..0x88].chunks_exact(2).fold(0u16, |a, w| a.wrapping_add(u16le(w, 0)));
    put16(&mut out, 6, sum);
    let order = ORDERS4[(((pid >> 13) & 31) % 24) as usize].as_bytes();
    let mut data = vec![0u8; 128];
    for (i, c) in order.iter().enumerate() {
        let src = 0x08 + (c - b'A') as usize * 32;
        data[i * 32..i * 32 + 32].copy_from_slice(&plain[src..src + 32]);
    }
    crypt4(&mut data, sum as u32);
    out[8..0x88].copy_from_slice(&data);
    out
}

/// An empty Gen 4 box slot as the game writes it.
pub fn pk4_empty() -> Vec<u8> {
    pk4_encode(&[0u8; 136])
}

fn g4_code(c: char) -> Option<u16> {
    static R: OnceLock<HashMap<String, u16>> = OnceLock::new();
    let r = R.get_or_init(|| {
        let mut m = HashMap::new();
        for code in 0x100u16..0x200 {
            if let Some(s) = crate::romguide::gen4_char(code) {
                m.entry(s.to_string()).or_insert(code);
            }
        }
        m
    });
    let alt = match c {
        '\'' => '’',
        '’' => '\'',
        c => c,
    };
    r.get(&c.to_string()).or_else(|| r.get(&alt.to_string())).copied()
}

fn g4_encode(s: &str, slots: usize) -> Result<Vec<u8>, char> {
    let mut v = Vec::with_capacity(slots * 2);
    let chars: Vec<char> = s.chars().take(slots - 1).collect();
    for c in &chars {
        v.extend_from_slice(&g4_code(*c).ok_or(*c)?.to_le_bytes());
    }
    v.extend_from_slice(&0xFFFFu16.to_le_bytes());
    v.resize(slots * 2, 0);
    Ok(v)
}

/// Gen 4 text back to a string (the Latin block).
fn g4_decode(b: &[u8]) -> String {
    let mut s = String::new();
    for w in b.chunks_exact(2) {
        let c = u16le(w, 0);
        if c == 0xFFFF {
            break;
        }
        s.push_str(crate::romguide::gen4_char(c).unwrap_or("?"));
    }
    s
}

fn item_by_name(name: &str, gen: u8) -> Option<u16> {
    static R: OnceLock<[HashMap<String, u16>; 2]> = OnceLock::new();
    let r = R.get_or_init(|| {
        let load = |text: &str| -> HashMap<String, u16> {
            text.lines()
                .filter_map(|l| {
                    let f: Vec<&str> = l.split('\t').collect();
                    Some((super::dex::ident(f.get(1)?), f.first()?.parse().ok()?))
                })
                .collect()
        };
        [load(include_str!("../../data/items_gen3.tsv")), load(include_str!("../../data/items_gen4.tsv"))]
    });
    r[(gen - 3) as usize].get(&super::dex::ident(name)).copied()
}

/// Gen 3 contest-ribbon counts + other ribbons -> Gen 4's Hoenn ribbon bits, and back.
fn ribbons_3_to_4(r3: u32) -> u32 {
    let mut out = 0u32;
    for k in 0..5 {
        let n = (r3 >> (k * 3)) & 7;
        for j in 0..n.min(4) {
            out |= 1 << (k * 4 + j);
        }
    }
    out | (((r3 >> 15) & 0xFFF) << 20)
}

fn ribbons_4_to_3(r4: u32) -> u32 {
    let mut out = 0u32;
    for k in 0..5 {
        let n = (0..4).filter(|j| r4 & (1 << (k * 4 + j)) != 0).count() as u32;
        out |= n << (k * 3);
    }
    out | (((r4 >> 20) & 0xFFF) << 15)
}

/// Is a Pokémon whose save keeps no gender (Gen 3, Essentials) female? From its
/// personality value and its species' gender ratio, as the games work it out.
pub fn female_from_pid(national: Option<u16>, pid: u32) -> bool {
    let Some(rate) = national.and_then(|n| super::dex::dex().species.get(&n).map(|s| s.gender_rate)) else { return false };
    let ratio = match rate {
        r if r < 0 => 255,
        0 => 0,
        8 => 254,
        r => (r as u16 * 32 - 1) as u8, // 1/8 -> 31, 1/4 -> 63, 1/2 -> 127, 3/4 -> 191
    };
    gender_flags(pid, ratio) == 2
}

/// Gen 3 Unown's letter (its form: 0 = A … 25 = Z, 26 = !, 27 = ?), from its personality value.
pub fn unown3(pid: u32) -> u8 {
    let l = ((pid >> 24) & 3) << 6 | ((pid >> 16) & 3) << 4 | ((pid >> 8) & 3) << 2 | (pid & 3);
    (l % 28) as u8
}

fn gender_flags(pid: u32, ratio: u8) -> u8 {
    match ratio {
        255 => 4,                                  // genderless
        254 => 2,                                  // always female
        0 => 0,                                    // always male
        r if ((pid & 0xFF) as u8) < r => 2,        // female
        _ => 0,
    }
}

fn unown_form(pid: u32) -> u8 {
    let v = ((pid >> 24) & 3) << 6 | ((pid >> 16) & 3) << 4 | ((pid >> 8) & 3) << 2 | (pid & 3);
    (v % 28) as u8
}

/// Gen 3 -> Gen 4 (Pal Park), as a 136-byte encrypted box Pokémon.
pub fn pk3_to_pk4(raw: &[u8]) -> Result<Vec<u8>, String> {
    let p = Pk3::decode(raw).ok_or("this Pokémon's data is corrupt (checksum), so it can't be converted")?;
    let d = dex();
    let internal = u16le(&p.g, 0);
    let national = d.gen3_national(internal).ok_or("unknown Gen 3 species")?;
    let name = d.name(national);
    let ivw = u32le(&p.m, 4);
    if (ivw >> 30) & 1 == 1 || p.head[0x13] & 1 != 0 {
        return Err("eggs can't be transferred (hatch it first)".into());
    }
    let personal = personal3()?;
    let (abilities, ratio) = personal.entries.get(&internal).copied().ok_or("no species data for it")?;
    let ability = if ivw >> 31 == 1 && abilities[1] != 0 { abilities[1] } else { abilities[0] };
    let item3 = u16le(&p.g, 2);
    let item4 = if item3 == 0 {
        0
    } else {
        let n = d.item3(item3).ok_or("it holds an item Lantern doesn't know")?;
        item_by_name(&n, 4).ok_or(format!("it holds {n}, which doesn't exist in Gen 4"))?
    };
    let pid = u32le(&p.head, 0);
    let mut u = vec![0u8; 136];
    put32(&mut u, 0, pid);
    // Block A
    put16(&mut u, 0x08, national);
    put16(&mut u, 0x0A, item4);
    u[0x0C..0x10].copy_from_slice(&p.head[4..8]); // TID, SID
    put32(&mut u, 0x10, u32le(&p.g, 4)); // experience
    u[0x14] = 70; // Pal Park sets friendship to 70
    u[0x15] = ability;
    u[0x16] = p.head[0x1B] & 0x0F; // markings
    u[0x17] = p.head[0x12]; // language
    u[0x18..0x1E].copy_from_slice(&p.e[0..6]); // EVs: HP Atk Def Spe SpA SpD
    u[0x1E..0x24].copy_from_slice(&p.e[6..12]); // contest stats + sheen
    // Block B
    for k in 0..4 {
        put16(&mut u, 0x28 + 2 * k, u16le(&p.a, 2 * k));
        u[0x30 + k] = p.a[8 + k];
        u[0x34 + k] = (p.g[8] >> (2 * k)) & 3;
    }
    let raw_nick: Vec<u8> = p.head[8..18].to_vec();
    let nick = super::gen3::text(&raw_nick);
    let nicknamed = !nick.is_empty() && super::dex::ident(&nick) != super::dex::ident(&name);
    put32(&mut u, 0x38, (ivw & 0x3FFF_FFFF) | if nicknamed { 1 << 31 } else { 0 });
    let r3 = u32le(&p.m, 8);
    put32(&mut u, 0x3C, ribbons_3_to_4(r3));
    let form = if national == 201 { unown_form(pid) } else { 0 };
    u[0x40] = (r3 >> 31) as u8 | gender_flags(pid, ratio) | (form << 3);
    put16(&mut u, 0x46, 0x37); // met at Pal Park (Platinum / HGSS field)
    // Block C
    let shown = if nicknamed { nick.clone() } else { name.to_uppercase() };
    let enc = g4_encode(&shown, 11).map_err(|c| format!("its name has a character ({c}) Gen 4 can't show"))?;
    u[0x48..0x5E].copy_from_slice(&enc);
    let origins = u16le(&p.m, 2);
    u[0x5F] = ((origins >> 7) & 0xF) as u8; // origin game
    // Block D
    let ot = super::gen3::text(&p.head[0x14..0x1B]);
    let enc = g4_encode(&ot, 8).map_err(|c| format!("its trainer name has a character ({c}) Gen 4 can't show"))?;
    u[0x68..0x78].copy_from_slice(&enc);
    let today = chrono::Local::now();
    use chrono::Datelike;
    u[0x7B] = (today.year() - 2000).clamp(0, 99) as u8;
    u[0x7C] = today.month() as u8;
    u[0x7D] = today.day() as u8;
    put16(&mut u, 0x80, 0x37); // met at Pal Park (Diamond / Pearl field)
    u[0x82] = p.m[0]; // Pokérus
    let ball = ((origins >> 11) & 0xF) as u8;
    let ball = if (1..=12).contains(&ball) { ball } else { 4 };
    u[0x83] = ball;
    let level = d.level(national, u32le(&p.g, 4));
    u[0x84] = (level & 0x7F) | if origins >> 15 == 1 { 0x80 } else { 0 };
    u[0x86] = ball;
    Ok(pk4_encode(&u))
}

/// Gen 4 -> Gen 3, only when everything about it exists in Gen 3. 80 bytes.
pub fn pk4_to_pk3(raw: &[u8]) -> Result<Vec<u8>, String> {
    let u = pk4_plain(raw).ok_or("this Pokémon's data is corrupt (checksum), so it can't be converted")?;
    let d = dex();
    let national = u16le(&u, 0x08);
    let name = d.name(national);
    if national > 386 {
        return Err(format!("{name} (#{national:03}) doesn't exist in Gen 3 games: they only have #001–#386"));
    }
    let internal = national_to_internal(national).ok_or("unknown species")?;
    let ivw = u32le(&u, 0x38);
    if (ivw >> 30) & 1 == 1 {
        return Err("eggs can't be transferred (hatch it first)".into());
    }
    for k in 0..4 {
        let m = u16le(&u, 0x28 + 2 * k);
        if m > super::gen3::MAX_MOVE {
            return Err(format!("it knows {}, which doesn't exist in Gen 3 (teach it a different move first)", d.move_name(m)));
        }
    }
    let form = u[0x40] >> 3;
    if form != 0 && national != 201 {
        return Err(format!("{name} is in a form Gen 3 doesn't have"));
    }
    let personal = personal3()?;
    let (abilities, _) = personal.entries.get(&internal).copied().ok_or("no species data for it")?;
    let ab = u[0x15];
    let bit = if ab == abilities[0] {
        0
    } else if ab == abilities[1] && ab != 0 {
        1
    } else {
        return Err(format!("its ability doesn't exist for {name} in Gen 3"));
    };
    let item4 = u16le(&u, 0x0A);
    let item3 = if item4 == 0 {
        0
    } else {
        let n = d.item4(item4).ok_or("it holds an item Lantern doesn't know")?;
        item_by_name(&n, 3).ok_or(format!("it holds {n}, which doesn't exist in Gen 3 (take it first)"))?
    };
    let pid = u32le(&u, 0);
    let nick = g4_decode(&u[0x48..0x5E]);
    let nicknamed = ivw >> 31 == 1;
    let shown = if nicknamed { nick } else { name.to_uppercase() };
    let mut head = [0u8; 32];
    put32(&mut head, 0, pid);
    head[4..8].copy_from_slice(&u[0x0C..0x10]);
    head[8..18].copy_from_slice(&g3_encode(&shown, 10).map_err(|c| format!("its name has a character ({c}) Gen 3 can't show"))?);
    head[0x12] = u[0x17];
    head[0x13] = 0x02; // has species
    let ot = g4_decode(&u[0x68..0x78]);
    head[0x14..0x1B].copy_from_slice(&g3_encode(&ot, 7).map_err(|c| format!("its trainer name has a character ({c}) Gen 3 can't show"))?);
    head[0x1B] = u[0x16] & 0x0F;
    let mut g = [0u8; 12];
    put16(&mut g, 0, internal);
    put16(&mut g, 2, item3);
    put32(&mut g, 4, u32le(&u, 0x10));
    g[8] = (0..4).fold(0u8, |a, k| a | ((u[0x34 + k] & 3) << (2 * k)));
    g[9] = u[0x14];
    let mut a = [0u8; 12];
    for k in 0..4 {
        put16(&mut a, 2 * k, u16le(&u, 0x28 + 2 * k));
        a[8 + k] = u[0x30 + k];
    }
    let mut e = [0u8; 12];
    e[0..6].copy_from_slice(&u[0x18..0x1E]);
    e[6..12].copy_from_slice(&u[0x1E..0x24]);
    let mut m = [0u8; 12];
    m[0] = u[0x82];
    m[1] = 0xFE; // met: in-game trade (Gen 3 has no place for Gen 4 locations)
    let ball = if (1..=12).contains(&u[0x83]) { u[0x83] } else { 4 };
    let origins = (u[0x84] & 0x7F) as u16 | ((u[0x5F] as u16 & 0xF) << 7) | ((ball as u16) << 11) | (((u[0x84] >> 7) as u16) << 15);
    put16(&mut m, 2, origins);
    put32(&mut m, 4, (ivw & 0x3FFF_FFFF) | (bit << 31));
    put32(&mut m, 8, ribbons_4_to_3(u32le(&u, 0x3C)) | ((u[0x40] as u32 & 1) << 31));
    Ok(Pk3 { head, g, a, e, m }.encode())
}

/// Gen 4 -> Gen 5 (Poké Transfer): same Pokémon; the nature is now stored; met by
/// Poké Transfer today at its current level; names become UTF-16.
pub fn pk4_to_pk5(raw: &[u8]) -> Result<Vec<u8>, String> {
    let mut u = pk4_plain(raw).ok_or("this Pokémon's data is corrupt (checksum), so it can't be converted")?;
    let d = dex();
    let national = u16le(&u, 0x08);
    if national == 0 || national > 493 {
        return Err("isn't a species Gen 5 can receive from Gen 4".into());
    }
    if (u32le(&u, 0x38) >> 30) & 1 == 1 {
        return Err("eggs can't be transferred (hatch it first)".into());
    }
    if (137..=148).contains(&u16le(&u, 0x0A)) {
        return Err("it holds Mail, which can't be transferred (take it first)".into());
    }
    let pid = u32le(&u, 0);
    let nicknamed = u32le(&u, 0x38) >> 31 == 1;
    let name = if nicknamed { g4_decode(&u[0x48..0x5E]) } else { d.name(national) };
    let ot = g4_decode(&u[0x68..0x78]);
    let egg_loc = u16le(&u, 0x7E);
    let ball = if u[0x86] != 0 { u[0x86] } else { u[0x83] };
    let level = d.level(national, u32le(&u, 0x10));
    u[0x14] = 70;
    u[0x41] = (pid % 25) as u8;
    u[0x42] = 0;
    u[0x43] = 0;
    put16(&mut u, 0x44, egg_loc);
    put16(&mut u, 0x46, 30001); // Poké Transfer
    u[0x48..0x5E].copy_from_slice(&super::gen5::encode_text(&name, 11));
    u[0x5E] = 0;
    u[0x68..0x78].copy_from_slice(&super::gen5::encode_text(&ot, 8));
    let today = chrono::Local::now();
    use chrono::Datelike;
    u[0x7B] = (today.year() - 2000).clamp(0, 99) as u8;
    u[0x7C] = today.month() as u8;
    u[0x7D] = today.day() as u8;
    u[0x7E..0x82].fill(0);
    u[0x83] = ball;
    u[0x84] = (u[0x84] & 0x80) | (level & 0x7F);
    u[0x85] = 0;
    u[0x86] = 0;
    u[0x87] = 0;
    Ok(pk4_encode(&u))
}

/// Gen 5 -> Gen 4: only when everything about it exists in Gen 4.
pub fn pk5_to_pk4(raw: &[u8]) -> Result<Vec<u8>, String> {
    let mut u = pk4_plain(raw).ok_or("this Pokémon's data is corrupt (checksum), so it can't be converted")?;
    let d = dex();
    let national = u16le(&u, 0x08);
    let name = d.name(national);
    if national > 493 {
        return Err(format!("{name} (#{national:03}) doesn't exist in Gen 4 games: they only have #001–#493"));
    }
    if (u32le(&u, 0x38) >> 30) & 1 == 1 {
        return Err("eggs can't be transferred (hatch it first)".into());
    }
    for k in 0..4 {
        let m = u16le(&u, 0x28 + 2 * k);
        if m > 467 {
            return Err(format!("it knows {}, which doesn't exist in Gen 4 (teach it a different move first)", d.move_name(m)));
        }
    }
    let item = u16le(&u, 0x0A);
    if item > 536 {
        return Err(format!("it holds {}, which doesn't exist in Gen 4 (take it first)", d.item4(item).unwrap_or_else(|| format!("item #{item}"))));
    }
    if u[0x15] > 123 {
        return Err("its ability doesn't exist in Gen 4".into());
    }
    if u[0x42] & 1 != 0 {
        return Err("it has its Hidden Ability, which Gen 4 games don't have".into());
    }
    let pid = u32le(&u, 0);
    if u[0x41] as u32 != pid % 25 {
        return Err("its nature was set separately from its personality value (a Gen 5 feature), which Gen 4 can't store".into());
    }
    let nicknamed = u32le(&u, 0x38) >> 31 == 1;
    let nick = super::gen5::text(&u, 0x48, 11);
    let shown = if nicknamed { nick } else { name.to_uppercase() };
    let n4 = g4_encode(&shown, 11).map_err(|c| format!("its name has a character ({c}) Gen 4 can't show"))?;
    let ot = super::gen5::text(&u, 0x68, 8);
    let o4 = g4_encode(&ot, 8).map_err(|c| format!("its trainer name has a character ({c}) Gen 4 can't show"))?;
    let ball = u[0x83];
    let egg = u16le(&u, 0x44);
    u[0x41] = 0;
    u[0x42] = 0;
    u[0x43] = 0;
    put16(&mut u, 0x44, egg);
    put16(&mut u, 0x46, 3002); // Gen 4's "faraway place": Gen 5 locations have no Gen 4 equivalent
    u[0x48..0x5E].copy_from_slice(&n4);
    u[0x68..0x78].copy_from_slice(&o4);
    put16(&mut u, 0x7E, egg);
    put16(&mut u, 0x80, 3002);
    u[0x83] = if ball <= 16 { ball } else { 4 };
    u[0x86] = if (17..=24).contains(&ball) { ball } else { 0 };
    Ok(pk4_encode(&u))
}

// ---- 3DS (Gen 6 / 7) -------------------------------------------------------------------

static PERSONAL_B2W2: &[u8] = include_bytes!("../../data/personal/b2w2.bin");
static PERSONAL_AO: &[u8] = include_bytes!("../../data/personal/ao.bin");
static PERSONAL_UU: &[u8] = include_bytes!("../../data/personal/uu.bin");

/// The official species table for a generation (5: Black 2 / White 2, 6: Omega Ruby /
/// Alpha Sapphire, else Ultra Sun / Ultra Moon): its bytes, entry size and last species.
fn table(gen: u8) -> (&'static [u8], usize, u16) {
    match gen {
        5 => (PERSONAL_B2W2, 0x4C, 649),
        6 => (PERSONAL_AO, 0x50, 721),
        _ => (PERSONAL_UU, 0x54, 807),
    }
}

/// A species' entry in a generation's table, or its alternate form's (forms have their
/// own entries, found through the species' form index; one the table doesn't have
/// gives the usual entry). None outside the table's species. Every table read goes here.
fn entry(gen: u8, species: u16, form: u8) -> Option<&'static [u8]> {
    let (t, size, last) = table(gen);
    if species == 0 || species > last {
        return None;
    }
    let at = |i: usize| t.get(i * size..(i + 1) * size);
    let e = at(species as usize)?;
    let (index, count) = (u16::from_le_bytes([e[0x1C], e[0x1D]]) as usize, e[0x20]);
    if form == 0 || index == 0 || form >= count {
        return Some(e);
    }
    at(index + form as usize - 1)
}

/// How many forms a species has in a generation's table (1 for none).
fn form_count(gen: u8, species: u16) -> u8 {
    entry(gen, species, 0).map(|e| if u16::from_le_bytes([e[0x1C], e[0x1D]]) == 0 { 1 } else { e[0x20].max(1) }).unwrap_or(0)
}

/// A species' two types (the same twice for one type), as the games number them
/// (0 Normal … 17 Fairy), from the Ultra Sun / Ultra Moon table: #1–#807.
pub fn types(species: u16) -> Option<(u8, u8)> {
    types_form(species, 0)
}

/// Base stats (HP, Attack, Defense, Speed, Sp. Atk, Sp. Def, as the table orders
/// them), from the Ultra Sun / Ultra Moon table: #1–#807.
pub fn base_stats(species: u16) -> Option<[u8; 6]> {
    entry(7, species, 0).map(|e| [e[0], e[1], e[2], e[3], e[4], e[5]])
}

/// A species' (types, base stats in the table's HP Atk Def Spe SpA SpD order), its
/// alternate forms' too, in each official table that has it: Black 2 / White 2 (as
/// Gens 3–5 have them), Omega Ruby / Alpha Sapphire, Ultra Sun / Ultra Moon. Gen 6
/// retyped some (Fairy) and Gens 6–7 raised some stats, so each is official for its time.
pub fn official_versions(species: u16) -> Vec<((u8, u8), [u8; 6])> {
    [5, 6, 7]
        .into_iter()
        .flat_map(|gen| (0..form_count(gen, species)).filter_map(move |f| entry(gen, species, f)))
        .map(|e| ((e[6], e[7]), [e[0], e[1], e[2], e[3], e[4], e[5]]))
        .collect()
}

/// An alternate form's own (types, base stats in the table's order) from the Ultra Sun /
/// Ultra Moon table; None for forms it doesn't have (Galarian and later).
pub fn form_facts(species: u16, form: u8) -> Option<((u8, u8), [u8; 6])> {
    if form == 0 || form >= form_count(7, species) {
        return None;
    }
    entry(7, species, form).map(|e| ((e[6], e[7]), [e[0], e[1], e[2], e[3], e[4], e[5]]))
}

/// Types of one form: alternate forms have their own entries in the species table
/// (Alolan Raichu is Electric / Psychic). Falls back to the species' usual types.
pub fn types_form(species: u16, form: u8) -> Option<(u8, u8)> {
    entry(7, species, form).map(|e| (e[6], e[7]))
}

/// A species' (or form's) abilities from the Gen 7 table: [first, second, hidden], as
/// names (None where it has no such ability).
pub fn species_abilities(species: u16, form: u8) -> Option<[Option<String>; 3]> {
    let e = entry(7, species, form)?;
    Some([e[0x18], e[0x19], e[0x1A]].map(|id| super::dex::ability_name(id as u16)))
}

/// Is `ability` this species' hidden ability? (Some hacks give it without setting the
/// save's hidden-ability flag.)
pub fn is_hidden_ability(species: u16, form: u8, ability: Option<&str>) -> bool {
    match (ability, species_abilities(species, form).and_then(|a| a[2].clone())) {
        (Some(a), Some(h)) => {
            // Not when the species' other abilities share its name (one ability for all).
            let others = species_abilities(species, form).map(|x| x[0].as_deref() == Some(a) || x[1].as_deref() == Some(a)).unwrap_or(false);
            a == h && !others
        }
        _ => false,
    }
}

/// A species' (or form's) ability ids [first, second, hidden] in a generation's table
/// (Gen 5's stands in for Gen 4, whose first two abilities it kept).
pub fn ability_ids(gen: u8, species: u16, form: u8) -> Option<[u8; 3]> {
    entry(gen.max(5), species, form).map(|e| [e[0x18], e[0x19], e[0x1A]])
}

/// (abilities [1, 2, hidden], base friendship) of a species in a generation's table.
fn personal(gen: u8, species: u16) -> Option<([u8; 3], u8)> {
    entry(gen, species, 0).map(|e| ([e[0x18], e[0x19], e[0x1A]], e[0x14]))
}

fn put_utf16(b: &mut [u8], o: usize, s: &str, chars: usize) {
    b[o..o + (chars + 1) * 2].fill(0);
    for (i, c) in s.chars().take(chars).enumerate() {
        // Gen 6 / 7 draw ♂ / ♀ from private-use codes.
        let v: u16 = match c {
            '♂' => 0xE08E,
            '♀' => 0xE08F,
            c if (c as u32) < 0xFFFF => c as u32 as u16,
            _ => b'?' as u16,
        };
        put16(b, o + 2 * i, v);
    }
}

/// Gen 5 -> Gen 6 the way Poké Transporter does it (PKHeX's PK5.ConvertToPK6): the old PID
/// becomes the encryption constant; abilities by slot; friendship back to the species'
/// base; the receiving trainer becomes its handler, with a memory of the transfer.
pub fn pk5_to_pk6(raw: &[u8], t: &crate::bank::gen67::Trainer3ds) -> Result<Vec<u8>, String> {
    let u = pk4_plain(raw).ok_or("this Pokémon's data is corrupt (checksum), so it can't be converted")?;
    let d = dex();
    let species = u16le(&u, 0x08);
    if species == 0 || species > 649 {
        return Err("isn't a species Gen 6 can receive from Gen 5".into());
    }
    if (u32le(&u, 0x38) >> 30) & 1 == 1 {
        return Err("eggs can't be transferred (hatch it first)".into());
    }
    let (ab5, _) = personal(5, species).ok_or("no species data")?;
    let (ab6, friendship) = personal(6, species).ok_or("no species data")?;
    let index = if u[0x42] & 1 != 0 {
        2
    } else if u[0x15] == ab5[0] {
        0
    } else {
        1
    };
    let pid5 = u32le(&u, 0);
    let id32 = u32le(&u, 0x0C);
    // Gen 6 doubled the shiny odds: a PID that would turn shiny gets its top bit flipped.
    let x = pid5 ^ id32;
    let pid6 = if ((x ^ (x >> 16)) & 0xFFF8) == 8 { pid5 ^ 0x8000_0000 } else { pid5 };
    let mut p = vec![0u8; 232];
    put32(&mut p, 0x00, pid5); // encryption constant
    put16(&mut p, 0x08, species);
    put16(&mut p, 0x0A, u16le(&u, 0x0A)); // item (same ids)
    p[0x0C..0x10].copy_from_slice(&u[0x0C..0x10]);
    put32(&mut p, 0x10, u32le(&u, 0x10)); // experience
    p[0x14] = ab6[index];
    p[0x15] = 1 << index;
    put32(&mut p, 0x18, pid6);
    p[0x1C] = u[0x41]; // nature
    p[0x1D] = u[0x40]; // fateful, gender, form
    for k in 0..6 {
        p[0x1E + k] = u[0x18 + k].min(252); // EVs
        p[0x24 + k] = u[0x1E + k]; // contest stats
    }
    p[0x2A] = u[0x16] & 0x3F; // markings
    p[0x2B] = u[0x82]; // Pokérus
    // Ribbon counts (the individual Gen 5 ribbons are summarised the way Transporter does).
    let battle = (u[0x24] & 0b0111_1110) as u32 | (((u[0x3E] & 0b0110_0000) as u32) << 2);
    p[0x39] = battle.count_ones() as u8;
    let contest = ((u32le(&u, 0x60) & 0xFFFFF) as u64) << 20 | (u32le(&u, 0x3C) & 0xFFFFF) as u64;
    p[0x38] = contest.count_ones() as u8;
    let nicknamed = u32le(&u, 0x38) >> 31 == 1;
    let name = if nicknamed { super::gen5::text(&u, 0x48, 11) } else { d.name(species) };
    put_utf16(&mut p, 0x40, &name, 12);
    for k in 0..4 {
        put16(&mut p, 0x5A + 2 * k, u16le(&u, 0x28 + 2 * k));
        p[0x62 + k] = u[0x30 + k];
        p[0x66 + k] = u[0x34 + k];
    }
    put32(&mut p, 0x74, u32le(&u, 0x38)); // IVs, egg and nickname flags
    put_utf16(&mut p, 0x78, &t.name, 12); // handler: the receiving trainer
    p[0x92] = t.gender;
    p[0x93] = 1; // with the handler now
    p[0x94] = t.region;
    p[0x95] = t.country;
    p[0xA2] = friendship;
    p[0xA4] = 1; // memory: intensity
    p[0xA5] = 4; // "came to them through a transfer"
    p[0xA6] = (pid5 % 10) as u8;
    put_utf16(&mut p, 0xB0, &super::gen5::text(&u, 0x68, 8), 12);
    p[0xCA] = friendship;
    p[0xD1..0xD4].copy_from_slice(&u[0x78..0x7B]); // egg date
    p[0xD4..0xD7].copy_from_slice(&u[0x7B..0x7E]); // met date
    put16(&mut p, 0xD8, u16le(&u, 0x44)); // egg location
    put16(&mut p, 0xDA, u16le(&u, 0x46)); // met location
    p[0xDC] = u[0x83]; // ball
    p[0xDD] = u[0x84]; // met level + OT gender
    p[0xDE] = u[0x85]; // encounter type
    p[0xDF] = u[0x5F]; // origin game
    p[0xE0] = t.country;
    p[0xE1] = t.region;
    p[0xE2] = t.console_region;
    p[0xE3] = u[0x17].max(1); // language
    Ok(crate::bank::gen67::encode(&p))
}

/// Gen 6 -> Gen 7 the way Pokémon Bank does it (PKHeX's PK6.ConvertToPK7).
pub fn pk6_to_pk7(raw: &[u8]) -> Result<Vec<u8>, String> {
    let mut p = crate::bank::gen67::decode(raw).ok_or("this Pokémon's data is corrupt (checksum), so it can't be converted")?;
    let species = u16le(&p, 0x08);
    if species > 721 {
        return Err("isn't a species Gen 7 can receive from Gen 6".into());
    }
    if (u32le(&p, 0x74) >> 30) & 1 == 1 {
        return Err("eggs can't be transferred (hatch it first)".into());
    }
    let marks = p[0x2A];
    p[0x2A] = 0; // resort event status
    let mut m7: u16 = 0;
    for i in 0..6 {
        if marks & (1 << i) != 0 {
            m7 |= 1 << (2 * i); // blue
        }
    }
    put16(&mut p, 0x16, m7);
    p[0xDE] = 0; // hyper training
    let max = p[0x3C];
    put32(&mut p, 0x3C, (max as u32) << 16); // form argument
    let an = p[0x15];
    if matches!(an, 1 | 2 | 4) {
        let index = (an >> 1) as usize;
        if let (Some((a6, _)), Some((a7, _))) = (personal(6, species), personal(7, species)) {
            if a6[index] == p[0x14] {
                p[0x14] = a7[index];
            }
        }
    }
    p[0x94..0x9E].fill(0); // geolocations
    p[0xAA..0xB0].fill(0);
    p[0xE4..0xE8].fill(0);
    p[0x72] &= 0xFC;
    p[0xA4] = 1;
    p[0xA5] = 4;
    Ok(crate::bank::gen67::encode(&p))
}

fn personal_gender(gen: u8, species: u16) -> Option<u8> {
    entry(gen, species, 0).map(|e| e[0x12])
}

/// A Pokémon from a CFRU hack (Unbound and friends: unencrypted Gen 3 layout, the hack's
/// own species and move numbers) as an official one Lantern's bank can hold, given its
/// National Dex number and official move ids (from the hack's ROM).
///
/// Species up to #649 become Gen 5 (PK5), from where Lantern converts them like any other
/// (back to Gen 4 / 3 when everything fits, on to 3DS games); later species become Gen 6
/// (PK6, up to #721) or Gen 7 (PK7, up to #807). The hack's held items use its own
/// numbering, so items aren't kept. Treated like a Poké Transfer from FireRed: met
/// today at the transfer location, at its current level.
pub fn cfru_to_bank(b: &[u8], national: u16, moves: [u16; 4]) -> Result<(Vec<u8>, &'static str), String> {
    if b.len() < 0x50 {
        return Err("no data".into());
    }
    let d = dex();
    let (g, a, e, m) = (&b[0x20..0x2C], &b[0x2C..0x38], &b[0x38..0x44], &b[0x44..0x50]);
    let ivw = u32le(m, 4);
    if (ivw >> 30) & 1 == 1 || b[0x13] & 1 != 0 {
        return Err("eggs can't be stored (hatch it first)".into());
    }
    if national == 0 {
        return Err("Lantern couldn't tell which species this is from the hack's ROM".into());
    }
    if national > 807 {
        return Err(format!("{} (#{national}) is newer than any format Lantern can store (Gen 7 at most)", d.name(national)));
    }
    // The oldest format (Gen 5 onwards) that has both its species and all its moves.
    let species_gen = if national <= 649 { 5 } else if national <= 721 { 6 } else { 7 };
    let move_gen = |mv: u16| if mv <= 559 { 5 } else if mv <= 621 { 6 } else if mv <= 728 { 7 } else { 8 };
    let gen = moves.iter().map(|&mv| move_gen(mv)).fold(species_gen, u8::max);
    if gen > 7 {
        let mv = moves.iter().find(|&&mv| move_gen(mv) > 7).copied().unwrap_or(0);
        return Err(format!("it knows {}, which is newer than any format Lantern can store (Gen 7 at most)", d.move_name(mv)));
    }
    let pid = u32le(b, 0);
    let name = d.name(national);
    let nick = super::gen3::text(&b[0x08..0x12]);
    let nicknamed = !nick.is_empty() && super::dex::ident(&nick) != super::dex::ident(&name);
    let shown = if nicknamed { nick.clone() } else { name.clone() };
    let ot = super::gen3::text(&b[0x14..0x1B]);
    let origins = u16le(m, 2);
    let ball = ((origins >> 11) & 0xF) as u8;
    let ball = if (1..=12).contains(&ball) { ball } else { 4 };
    let ot_gender = if origins >> 15 == 1 { 0x80 } else { 0 };
    // Hacks change growth rates: keep the level the game shows (its party stats), moving
    // the experience into that level's official range when it falls outside it.
    let shown_level = b.get(0x54).copied().filter(|l| (1..=100).contains(l));
    let mut exp = u32le(g, 4);
    if let Some(l) = shown_level {
        if d.level(national, exp) != l {
            exp = d.exp_for(national, l);
        }
    }
    let level = d.level(national, exp);
    let slot = (ivw >> 31) as usize;
    let ivs = (ivw & 0x3FFF_FFFF) | if nicknamed { 1 << 31 } else { 0 };
    use chrono::Datelike;
    let today = chrono::Local::now();
    let date = [(today.year() - 2000).clamp(0, 99) as u8, today.month() as u8, today.day() as u8];

    if gen == 5 {
        let (ab, _) = personal(5, national).ok_or("no species data")?;
        let ratio = personal_gender(5, national).ok_or("no species data")?;
        let mut u = vec![0u8; 136];
        put32(&mut u, 0, pid);
        put16(&mut u, 0x08, national);
        u[0x0C..0x10].copy_from_slice(&b[4..8]); // TID, SID
        put32(&mut u, 0x10, exp);
        u[0x14] = g[9]; // friendship
        u[0x15] = if ab[slot] != 0 { ab[slot] } else { ab[0] };
        u[0x16] = b[0x1B] & 0x0F; // markings
        u[0x17] = b[0x12].max(1); // language
        u[0x18..0x1E].copy_from_slice(&e[0..6]); // EVs: HP Atk Def Spe SpA SpD
        u[0x1E..0x24].copy_from_slice(&e[6..12]); // contest stats + sheen
        for k in 0..4 {
            put16(&mut u, 0x28 + 2 * k, moves[k]);
            u[0x30 + k] = a[8 + k];
            u[0x34 + k] = (g[8] >> (2 * k)) & 3;
        }
        put32(&mut u, 0x38, ivs);
        u[0x40] = gender_flags(pid, ratio);
        u[0x41] = (pid % 25) as u8;
        put16(&mut u, 0x46, 30001); // Poké Transfer
        u[0x48..0x5E].copy_from_slice(&super::gen5::encode_text(&shown, 11));
        u[0x5F] = 4; // FireRed
        u[0x68..0x78].copy_from_slice(&super::gen5::encode_text(&ot, 8));
        u[0x7B..0x7E].copy_from_slice(&date);
        u[0x82] = m[0]; // Pokérus
        u[0x83] = ball;
        u[0x84] = (level & 0x7F) | ot_gender;
        return Ok((pk4_encode(&u), "pk5"));
    }

    let (ab, _) = personal(gen, national).ok_or("no species data")?;
    let ratio = personal_gender(gen, national).ok_or("no species data")?;
    let id32 = u32le(b, 4);
    let x = pid ^ id32;
    let pid6 = if ((x ^ (x >> 16)) & 0xFFF8) == 8 { pid ^ 0x8000_0000 } else { pid };
    let mut p = vec![0u8; 232];
    put32(&mut p, 0x00, pid); // encryption constant
    put16(&mut p, 0x08, national);
    p[0x0C..0x10].copy_from_slice(&b[4..8]);
    put32(&mut p, 0x10, exp);
    p[0x14] = if ab[slot] != 0 { ab[slot] } else { ab[0] };
    p[0x15] = 1 << slot;
    put32(&mut p, 0x18, pid6);
    p[0x1C] = (pid % 25) as u8;
    p[0x1D] = gender_flags(pid, ratio);
    for k in 0..6 {
        p[0x1E + k] = e[k].min(252);
        p[0x24 + k] = e[6 + k];
    }
    if gen == 6 {
        p[0x2A] = b[0x1B] & 0x0F;
    }
    p[0x2B] = m[0];
    put_utf16(&mut p, 0x40, &shown, 12);
    for k in 0..4 {
        put16(&mut p, 0x5A + 2 * k, moves[k]);
        p[0x62 + k] = a[8 + k];
        p[0x66 + k] = (g[8] >> (2 * k)) & 3;
    }
    put32(&mut p, 0x74, ivs);
    put_utf16(&mut p, 0xB0, &ot, 12);
    p[0xCA] = g[9]; // friendship with its original trainer
    p[0xD4..0xD7].copy_from_slice(&date);
    put16(&mut p, 0xDA, 30001); // Poké Transfer
    p[0xDC] = ball;
    p[0xDD] = (level & 0x7F) | ot_gender;
    p[0xDF] = 4; // FireRed
    p[0xE3] = b[0x12].max(1);
    Ok((crate::bank::gen67::encode(&p), if gen == 6 { "pk6" } else { "pk7" }))
}

/// Encodes `raw` (in format `from`) as a box Pokémon for a `to` save, with the receiving trainer (needed for 3DS games).
pub fn for_target_with(raw: &[u8], from: &str, to: &str, t: Option<&crate::bank::gen67::Trainer3ds>) -> Result<Vec<u8>, String> {
    use crate::bank::gen3::{pk3_to_pk3x, pk3x_ok, pk3x_to_official, PK3X};
    // pokeemerald-expansion hacks: kept as they are between hacks; into official games
    // the way CFRU Pokémon go (as an official Gen 5+ Pokémon, then on from there).
    if from == PK3X && to == PK3X {
        return if pk3x_ok(raw) { Ok(raw[..80].to_vec()) } else { Err("this Pokémon's data is corrupt (checksum)".into()) };
    }
    if from == PK3X {
        let (bytes, f) = pk3x_to_official(raw)?;
        return if f == to { Ok(bytes) } else { for_target_with(&bytes, f, to, t) };
    }
    if to == PK3X {
        let pk3 = if from == "pk3" { raw[..80].to_vec() } else { for_target_with(raw, from, "pk3", t)? };
        return pk3_to_pk3x(&pk3);
    }
    if matches!(to, "pk6" | "pk7") {
        let t = t.ok_or("couldn't read the 3DS save's trainer")?;
        let pk6 = match from {
            "pk6" => {
                crate::bank::gen67::decode(raw).ok_or("this Pokémon's data is corrupt (checksum)")?;
                raw[..232].to_vec()
            }
            "pk7" if to == "pk7" => {
                crate::bank::gen67::decode(raw).ok_or("this Pokémon's data is corrupt (checksum)")?;
                return Ok(raw[..232].to_vec());
            }
            "pk7" => return Err("the official games can't send Pokémon back from Gen 7 to Gen 6".into()),
            "pk5" => pk5_to_pk6(raw, t)?,
            "pk4" => pk5_to_pk6(&pk4_to_pk5(raw)?, t)?,
            "pk3" => pk5_to_pk6(&pk4_to_pk5(&pk3_to_pk4(raw)?)?, t)?,
            f => return Err(format!("Lantern can't convert {f} Pokémon for 3DS games")),
        };
        return if to == "pk6" { Ok(pk6) } else { pk6_to_pk7(&pk6) };
    }
    if matches!(from, "pk6" | "pk7") {
        return Err("the official games can't send Pokémon from 3DS games back to older games".into());
    }
    match (from, to) {
        ("pk3", "pk3") => Ok(raw[..80].to_vec()),
        ("pk4", "pk4") => {
            pk4_plain(raw).ok_or("this Pokémon's data is corrupt (checksum)")?;
            Ok(raw[..136].to_vec())
        }
        ("pk3", "pk4") => pk3_to_pk4(raw),
        ("pk4", "pk3") => pk4_to_pk3(raw),
        ("pk5", "pk5") => {
            pk4_plain(raw).ok_or("this Pokémon's data is corrupt (checksum)")?;
            Ok(raw[..136].to_vec())
        }
        ("pk4", "pk5") => pk4_to_pk5(raw),
        ("pk3", "pk5") => pk4_to_pk5(&pk3_to_pk4(raw)?),
        ("pk5", "pk4") => pk5_to_pk4(raw),
        ("pk5", "pk3") => pk4_to_pk3(&pk5_to_pk4(raw)?),
        (f, t) => Err(format!("Lantern can't convert {f} Pokémon into {t} yet")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pk4_roundtrip_and_empty() {
        let mut u = vec![0u8; 136];
        put32(&mut u, 0, 0xDEAD_BEEF);
        put16(&mut u, 0x08, 155);
        put32(&mut u, 0x10, 323);
        let enc = pk4_encode(&u);
        assert_eq!(&pk4_plain(&enc).unwrap()[8..0x88], &u[8..0x88]);
        let e = pk4_empty();
        assert_eq!(u32le(&e, 0), 0);
        assert_eq!(u16le(&e, 6), 0);
    }

    #[test]
    fn ribbons_roundtrip() {
        let r3 = 3 | (4 << 3) | (1 << 12) | (1 << 15) | (1 << 26);
        assert_eq!(ribbons_4_to_3(ribbons_3_to_4(r3)), r3);
    }

    #[test]
    fn text_codes() {
        assert_eq!(g3_encode("Ab", 4).unwrap(), vec![0xBB, 0xD6, 0xFF, 0xFF]);
        let g4 = g4_encode("A", 3).unwrap();
        assert_eq!(u16le(&g4, 0), 0x12B);
    }
}

/// The Pokémon in `raw` (a box slot as the game stores it) with a new nickname. An empty
/// name, or the species' own name, clears the nickname. Errors name a character the
/// game can't show, or a name that's too long.
pub fn renamed(raw: &[u8], format: &str, nick: &str, species: &str) -> Result<Vec<u8>, String> {
    let nick = nick.trim();
    let nicknamed = !nick.is_empty() && super::dex::ident(nick) != super::dex::ident(species);
    let max = if matches!(format, "pk6" | "pk7") { 12 } else { 10 };
    if nick.chars().count() > max {
        return Err(format!("names can be at most {max} letters in this game"));
    }
    let shown = if nicknamed { nick.to_string() } else { species.to_string() };
    let bad = |c: char| format!("this game can't show “{c}” in a name");
    match format {
        "pk3" => {
            // Gen 3 keeps the name unencrypted in the slot's header, in capitals when
            // it's the species name.
            let text = if nicknamed { shown } else { shown.to_uppercase() };
            let mut out = raw[..80].to_vec();
            out[0x08..0x12].copy_from_slice(&g3_encode(&text, 10).map_err(bad)?);
            Ok(out)
        }
        "pk4" | "pk5" => {
            let mut u = pk4_plain(raw).ok_or("this Pokémon's data is corrupt (checksum)")?;
            let text = if format == "pk4" && !nicknamed { shown.to_uppercase() } else { shown };
            let enc = if format == "pk4" { g4_encode(&text, 11).map_err(bad)? } else { super::gen5::encode_text(&text, 11) };
            u[0x48..0x48 + 22].copy_from_slice(&enc[..22]);
            let flags = u32le(&u, 0x38);
            put32(&mut u, 0x38, (flags & 0x7FFF_FFFF) | if nicknamed { 1 << 31 } else { 0 });
            Ok(pk4_encode(&u))
        }
        "pk6" | "pk7" => {
            let mut u = super::gen67::decode(raw).ok_or("this Pokémon's data is corrupt (checksum)")?;
            put_utf16(&mut u, 0x40, &shown, 12);
            let flags = u32le(&u, 0x74);
            put32(&mut u, 0x74, (flags & 0x7FFF_FFFF) | if nicknamed { 1 << 31 } else { 0 });
            Ok(super::gen67::encode(&u))
        }
        f => Err(format!("Lantern can't rename {f} Pokémon")),
    }
}
