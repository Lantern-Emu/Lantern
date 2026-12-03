//! 3DS saves (X / Y, Omega Ruby / Alpha Sapphire, Sun / Moon, Ultra Sun / Ultra Moon),
//! read from the decrypted "main" file Azahar keeps on its virtual SD card. Read only.
//! Pokémon are PK6 / PK7: 232 bytes in a box (260 in the party), encrypted with the
//! encryption constant, four 56-byte blocks shuffled like Gen 4.

use super::dex::{dex, NATURES};
use super::{Mon, Place};
use std::path::PathBuf;

fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

pub struct Layout {
    pub format: &'static str,
    title_low: &'static str,
    party: usize,
    boxes: usize,
    box_count: usize,
    max_species: u16,
}

/// The save layout for a 3DS Pokémon game, by the version Lantern detected.
pub fn layout(version: &str) -> Option<Layout> {
    let (format, title_low, party, boxes, box_count, max_species) = match version {
        "x" => ("pk6", "00055d00", 0x14200, 0x22600, 31, 721),
        "y" => ("pk6", "00055e00", 0x14200, 0x22600, 31, 721),
        "omega-ruby" => ("pk6", "0011c400", 0x14200, 0x33000, 31, 721),
        "alpha-sapphire" => ("pk6", "0011c500", 0x14200, 0x33000, 31, 721),
        "sun" => ("pk7", "00164800", 0x1400, 0x4E00, 32, 802),
        "moon" => ("pk7", "00175e00", 0x1400, 0x4E00, 32, 802),
        "ultra-sun" => ("pk7", "001b5000", 0x1600, 0x5200, 32, 807),
        "ultra-moon" => ("pk7", "001b5100", 0x1600, 0x5200, 32, 807),
        _ => return None,
    };
    Some(Layout { format, title_low, party, boxes, box_count, max_species })
}

/// Where Azahar keeps this game's save.
pub fn save_path(l: &Layout) -> PathBuf {
    let zeros = "0".repeat(32);
    crate::config::data_dir()
        .join("saves/Azahar/sdmc/Nintendo 3DS")
        .join(&zeros)
        .join(&zeros)
        .join("title/00040000")
        .join(l.title_low)
        .join("data/00000001/main")
}

const ORDERS: [&str; 24] = [
    "ABCD", "ABDC", "ACBD", "ACDB", "ADBC", "ADCB", "BACD", "BADC", "BCAD", "BCDA", "BDAC", "BDCA",
    "CABD", "CADB", "CBAD", "CBDA", "CDAB", "CDBA", "DABC", "DACB", "DBAC", "DBCA", "DCAB", "DCBA",
];

/// Decrypts and unshuffles a PK6 / PK7 (box or party). None if empty or corrupt.
pub(crate) fn plain(raw: &[u8]) -> Option<Vec<u8>> {
    let ec = u32le(raw, 0);
    let checksum = u16le(raw, 6);
    if ec == 0 && checksum == 0 {
        return None;
    }
    let mut d = raw[8..raw.len().min(0x104)].to_vec();
    // The data (to 0xE8) and the party stats after it are each encrypted from the start
    // of the same sequence.
    for part in [0..224usize.min(d.len()), 224.min(d.len())..d.len()] {
        let mut s = ec;
        for w in d[part].chunks_exact_mut(2) {
            s = s.wrapping_mul(0x41C6_4E6D).wrapping_add(0x6073);
            let v = u16le(w, 0) ^ (s >> 16) as u16;
            w.copy_from_slice(&v.to_le_bytes());
        }
    }
    let sum = d[..224].chunks_exact(2).fold(0u16, |a, w| a.wrapping_add(u16le(w, 0)));
    if sum != checksum {
        return None;
    }
    let order = ORDERS[(((ec >> 13) & 31) % 24) as usize].as_bytes();
    let mut u = vec![0u8; 8 + d.len()];
    u[..8].copy_from_slice(&raw[..8]);
    for (i, c) in order.iter().enumerate() {
        let dst = 8 + (c - b'A') as usize * 56;
        u[dst..dst + 56].copy_from_slice(&d[i * 56..i * 56 + 56]);
    }
    u[8 + 224..].copy_from_slice(&d[224..]); // party stats (level at 0xEC)
    Some(u)
}

fn text(b: &[u8], o: usize, n: usize) -> String {
    let mut s = String::new();
    for k in 0..n {
        let c = u16le(b, o + 2 * k);
        if c == 0 {
            break;
        }
        s.push(char::from_u32(c as u32).unwrap_or('?'));
    }
    s.trim().to_string()
}

pub fn read_mon(raw: &[u8], party: bool, format: &str, max: u16, location: String, place: Place) -> Option<Mon> {
    let u = plain(raw)?;
    let species = u16le(&u, 0x08);
    if species == 0 || species > max {
        return None;
    }
    let d = dex();
    let pid = u32le(&u, 0x18);
    let (tid, sid) = (u16le(&u, 0x0C) as u32, u16le(&u, 0x0E) as u32);
    let ivw = u32le(&u, 0x74);
    let level = if party && u.len() > 0xEC { u[0xEC] } else { d.level(species, u32le(&u, 0x10)) };
    let nick = text(&u, 0x40, 12);
    Some(Mon {
        national: Some(species),
        species: d.name(species),
        nickname: (!nick.is_empty()).then_some(nick),
        level,
        shiny: (tid ^ sid ^ (pid & 0xFFFF) ^ (pid >> 16)) < 16,
        egg: (ivw >> 30) & 1 == 1,
        nature: NATURES.get(u[0x1C] as usize).map(|s| s.to_string()),
        ability: super::dex::ability_name(u[0x14] as u16),
        // The ability number: 1, 2, or 4 for the hidden one.
        hidden_ability: Some(u[0x15] == 4 || super::convert::is_hidden_ability(species, 0, super::dex::ability_name(u[0x14] as u16).as_deref())),
        item: match u16le(&u, 0x0A) {
            0 => None,
            i => Some(d.item4(i).unwrap_or_else(|| format!("Item #{i}"))),
        },
        moves: (0..4).map(|k| u16le(&u, 0x5A + 2 * k)).filter(|&m| m != 0).map(|m| d.move_name(m)).collect(),
        ivs: Some([0, 5, 10, 20, 25, 15].map(|s| ((ivw >> s) & 31) as u8)),
        evs: Some([u[0x1E], u[0x1F], u[0x20], u[0x22], u[0x23], u[0x21]]),
        ot: Some(text(&u, 0xB0, 12)),
        ot_id: Some(tid),
        location,
        place,
        problem: None,
        format: format.into(),
        raw: Some(raw[..232].to_vec()),
        form: u[0x1D] >> 3,
        female: u[0x1D] & 2 != 0,
    })
}

/// Trainer (from the first Pokémon they caught themselves) and every Pokémon.
pub fn read(save: &[u8], l: &Layout) -> Result<(Option<String>, Vec<Mon>), String> {
    if save.len() < l.boxes + l.box_count * 30 * 232 {
        return Err("the save file is shorter than this game's saves".into());
    }
    let mut mons = Vec::new();
    for i in 0..6 {
        let o = l.party + i * 260;
        if let Some(m) = read_mon(&save[o..o + 260], true, l.format, l.max_species, format!("Party {}", i + 1), Place::Party(i)) {
            mons.push(m);
        }
    }
    for bx in 0..l.box_count {
        for sl in 0..30 {
            let o = l.boxes + (bx * 30 + sl) * 232;
            if let Some(m) = read_mon(&save[o..o + 232], false, l.format, l.max_species, format!("Box {} · {}", bx + 1, sl + 1), Place::Box(bx, sl)) {
                mons.push(m);
            }
        }
    }
    let trainer = mons.first().and_then(|m| m.ot.clone().map(|o| format!("{o} ({:05})", m.ot_id.unwrap_or(0))));
    Ok((trainer, mons))
}

// ---- Writing ---------------------------------------------------------------------------
//
// The save ends with a block table (0x200 from the end: two timestamps, "BEEF", then a
// {u32 length, u16 id, u16 checksum} per block; blocks sit back to back, each rounded up to
// 0x200; the magic is the u32 0x42454546, "FEEB" on disk). Gen 6 checksums are CRC-16-CCITT, Gen 7 CRC-16 (reflected) inverted. Lantern only
// recomputes the blocks it changed. (Layouts and checksums from PKHeX.)

fn crc_ccitt(d: &[u8]) -> u16 {
    let mut c: u16 = 0xFFFF;
    for &x in d {
        c ^= (x as u16) << 8;
        for _ in 0..8 {
            c = if c & 0x8000 != 0 { (c << 1) ^ 0x1021 } else { c << 1 };
        }
    }
    c
}

fn crc16_inverted(d: &[u8]) -> u16 {
    let mut c: u16 = 0xFFFF;
    for &x in d {
        c ^= x as u16;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xA001 } else { c >> 1 };
        }
    }
    !c
}

/// (offset, length, where its checksum is stored) for every block.
fn blocks(save: &[u8]) -> Option<Vec<(usize, usize, usize)>> {
    let bo = save.len().checked_sub(0x200)?;
    if save.get(bo + 0x10..bo + 0x14)? != b"FEEB" {
        return None;
    }
    let mut v = Vec::new();
    let mut off = 0usize;
    for i in 0.. {
        let e = bo + 0x14 + i * 8;
        if e + 8 > save.len() {
            break;
        }
        let len = u32le(save, e) as usize;
        if len == 0 || u16le(save, e + 4) as usize != i || off + len > bo {
            break;
        }
        v.push((off, len, e + 6));
        off += len.div_ceil(0x200) * 0x200;
    }
    (!v.is_empty()).then_some(v)
}

fn block_crc(gen: u8, d: &[u8]) -> u16 {
    if gen == 6 { crc_ccitt(d) } else { crc16_inverted(d) }
}

/// The trainer of a 3DS save (from its trainer card block), for transferred Pokémon.
#[derive(Clone, Debug)]
#[allow(dead_code)] // tid, sid, language, gen: read for the record, not used yet
pub struct Trainer3ds {
    pub name: String,
    pub gender: u8,
    pub tid: u16,
    pub sid: u16,
    pub country: u8,
    pub region: u8,
    pub console_region: u8,
    pub language: u8,
    pub gen: u8,
}

pub fn trainer(save: &[u8], version: &str) -> Option<Trainer3ds> {
    let (o, gen, name_at, reg) = match version {
        "x" | "y" | "omega-ruby" | "alpha-sapphire" => (0x14000, 6, 0x48, (0x26, 0x27, 0x2C, 0x2D)),
        "sun" | "moon" => (0x1200, 7, 0x38, (0x2E, 0x2F, 0x34, 0x35)),
        "ultra-sun" | "ultra-moon" => (0x1400, 7, 0x38, (0x2E, 0x2F, 0x34, 0x35)),
        _ => return None,
    };
    let s = save.get(o..o + 0x100)?;
    Some(Trainer3ds {
        name: text(s, name_at, 12),
        gender: s[5],
        tid: u16le(s, 0),
        sid: u16le(s, 2),
        region: s[reg.0],
        country: s[reg.1],
        console_region: s[reg.2],
        language: s[reg.3],
        gen,
    })
}

/// Encrypts a plain (unshuffled) 232-byte PK6 / PK7 for a box: checksum, shuffle, crypt.
pub fn encode(plain: &[u8]) -> Vec<u8> {
    let mut out = plain[..232].to_vec();
    let sum = out[8..232].chunks_exact(2).fold(0u16, |a, w| a.wrapping_add(u16le(w, 0)));
    out[6..8].copy_from_slice(&sum.to_le_bytes());
    let ec = u32le(&out, 0);
    let order = ORDERS[(((ec >> 13) & 31) % 24) as usize].as_bytes();
    let mut d = vec![0u8; 224];
    for (i, c) in order.iter().enumerate() {
        let src = 8 + (c - b'A') as usize * 56;
        d[i * 56..i * 56 + 56].copy_from_slice(&out[src..src + 56]);
    }
    let mut s = ec;
    for w in d.chunks_exact_mut(2) {
        s = s.wrapping_mul(0x41C6_4E6D).wrapping_add(0x6073);
        let v = u16le(w, 0) ^ (s >> 16) as u16;
        w.copy_from_slice(&v.to_le_bytes());
    }
    out[8..232].copy_from_slice(&d);
    out
}

/// A box Pokémon decrypted and unshuffled (232 bytes). None if empty or corrupt.
pub fn decode(raw: &[u8]) -> Option<Vec<u8>> {
    plain(&raw[..232]).map(|u| u[..232].to_vec())
}

pub fn empty_slot() -> Vec<u8> {
    encode(&[0u8; 232])
}

/// Sun/Moon and Ultra Sun/Ultra Moon sign a hash of the block checksum table
/// (MemeCrypto, block 36) and report "The saved game data is corrupted" when it doesn't
/// match. `CtrFile::finish` re-signs Gen 7 saves with PKHeX's save key (see
/// `memecrypto`); re-signing an untouched Ultra Sun save reproduces the game's own bytes.
pub const GEN7_WRITABLE: bool = true;
pub const GEN7_WHY: &str = "Sun/Moon and Ultra Sun/Ultra Moon saves couldn't be signed";

/// A 3DS save opened for editing its boxes and its Mystery Gift cards.
pub struct CtrFile {
    pub bytes: Vec<u8>,
    original: Vec<u8>,
    gen: u8,
    boxes: usize,
    box_count: usize,
    gifts: usize,
    gift_slots: usize,
}

impl CtrFile {
    pub fn open(bytes: Vec<u8>, l: &Layout) -> Result<CtrFile, String> {
        let gen = if l.format == "pk6" { 6 } else { 7 };
        let list = blocks(&bytes).ok_or("the save's block table is missing (not a decrypted 3DS save)")?;
        // Every block Lantern may touch must check out first.
        let box_end = l.boxes + l.box_count * 30 * 232;
        let gifts = match l.title_low {
            "00055d00" | "00055e00" => 0x1BC00,
            "0011c400" | "0011c500" => 0x1CC00,
            "00164800" | "00175e00" => 0x65C00,
            _ => 0x66200,
        };
        for &(o, n, c) in &list {
            let touches = o < box_end && l.boxes < o + n || (o..o + n).contains(&gifts);
            if touches && block_crc(gen, &bytes[o..o + n]) != u16le(&bytes, c) {
                return Err("a part of the save failed its checksum, so it won't be written".into());
            }
        }
        Ok(CtrFile { original: bytes.clone(), bytes, gen, boxes: l.boxes, box_count: l.box_count, gifts, gift_slots: if gen == 6 { 24 } else { 48 } })
    }

    fn off(&self, bx: usize, slot: usize) -> usize {
        self.boxes + (bx * 30 + slot) * 232
    }

    pub fn first_free(&self) -> Option<(usize, usize)> {
        (0..self.box_count).flat_map(|b| (0..30).map(move |s| (b, s))).find(|&(b, s)| {
            let o = self.off(b, s);
            // Empty slots have encryption constant 0 (so no shuffling, and the first
            // keystream word is 0): species, the first data word, reads as stored. The
            // games leave a non-zero checksum in them, so that isn't checked.
            u32le(&self.bytes, o) == 0 && u16le(&self.bytes, o + 8) == 0
        })
    }
    pub fn get_box(&self, bx: usize, slot: usize) -> Vec<u8> {
        let o = self.off(bx, slot);
        self.bytes[o..o + 232].to_vec()
    }
    pub fn put_box(&mut self, bx: usize, slot: usize, mon: &[u8]) {
        let o = self.off(bx, slot);
        self.bytes[o..o + 232].copy_from_slice(&mon[..232]);
    }
    pub fn clear_box(&mut self, bx: usize, slot: usize) {
        let o = self.off(bx, slot);
        self.bytes[o..o + 232].copy_from_slice(&empty_slot());
    }

    /// Puts a Wonder Card (WC6 / WC7, 264 bytes) into the save's Mystery Gift album.
    pub fn add_card(&mut self, card: &[u8]) -> Result<usize, String> {
        if card.len() != 0x108 {
            return Err("not a 3DS Wonder Card (264 bytes)".into());
        }
        let id = u16le(card, 0);
        let slot = |i: usize| self.gifts + 0x100 + i * 0x108;
        for i in 0..self.gift_slots {
            let o = slot(i);
            if self.bytes[o..o + 0x108].iter().any(|&b| b != 0) && u16le(&self.bytes, o) == id {
                return Err("this Wonder Card is already in the save".into());
            }
        }
        let i = (0..self.gift_slots).find(|&i| self.bytes[slot(i)..slot(i) + 0x108].iter().all(|&b| b == 0)).ok_or("the Mystery Gift album is full (delete a card in the game first)")?;
        let mut c = card.to_vec();
        c[0x52] &= !2; // not used yet
        let o = slot(i);
        self.bytes[o..o + 0x108].copy_from_slice(&c);
        if (id as usize) < 2048 {
            self.bytes[self.gifts + id as usize / 8] &= !(1 << (id % 8));
        }
        Ok(i)
    }

    pub fn waiting_cards(&self) -> Vec<u16> {
        (0..self.gift_slots)
            .map(|i| self.gifts + 0x100 + i * 0x108)
            .filter(|&o| self.bytes[o..o + 0x108].iter().any(|&b| b != 0))
            .map(|o| u16le(&self.bytes, o))
            .collect()
    }

    /// Recomputes the checksum of every block that changed.
    pub fn finish(mut self) -> Vec<u8> {
        if let Some(list) = blocks(&self.bytes) {
            for (o, n, c) in list {
                if self.bytes[o..o + n] != self.original[o..o + n] {
                    let v = block_crc(self.gen, &self.bytes[o..o + n]);
                    self.bytes[c..c + 2].copy_from_slice(&v.to_le_bytes());
                }
            }
        }
        // Gen 7: sign the final checksum table, or the game calls the save corrupted.
        if self.gen == 7 && self.bytes != self.original {
            if let Err(e) = super::memecrypto::sign_save(&mut self.bytes) {
                eprintln!("lantern: couldn't sign the Gen 7 save: {e}");
            }
        }
        self.bytes
    }
}

/// Which 3DS generation a save is (6 or 7), from how its first block is checksummed.
pub fn ctr_gen(save: &[u8]) -> Option<u8> {
    let b = blocks(save)?;
    let (o, l, c) = *b.first()?;
    let d = save.get(o..o + l)?;
    let stored = u16le(save, c);
    if crc_ccitt(d) == stored {
        Some(6)
    } else if crc16_inverted(d) == stored {
        Some(7)
    } else {
        None
    }
}

/// Where Azahar keeps the save of the 3DS title `title_id` (for games Lantern has no layout for).
pub fn save_path_for_title(title_id: u64) -> PathBuf {
    let zeros = "0".repeat(32);
    crate::config::data_dir()
        .join("saves/Azahar/sdmc/Nintendo 3DS")
        .join(&zeros)
        .join(&zeros)
        .join("title")
        .join(format!("{:08x}", title_id >> 32))
        .join(format!("{:08x}", title_id & 0xFFFF_FFFF))
        .join("data/00000001/main")
}
