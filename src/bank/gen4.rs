//! HeartGold / SoulSilver saves (512 KB: two copies of a general block and a storage
//! block, each with a footer holding a save counter, size, magic and CRC-16).
//! Read only.

use super::dex::{dex, NATURES};
use super::{Mon, Place};

fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

const MAGIC: u32 = 0x2006_0623;
const HALF: usize = 0x40000;

/// (start, size) of the general block and of the storage (PC) block, read from their
/// footers: retail HGSS is (0, 0xF628) and (0xF700, 0x12310); hacks grow them
/// (Heartfelt Gold: (0, 0xFFA0) and (0x10000, 0x1E4FC), with 30 boxes).
fn layout(save: &[u8]) -> Option<[(usize, usize); 2]> {
    let mut found = Vec::new();
    for half in [0, HALF] {
        let mut f = half;
        while f + 0x10 <= (half + HALF).min(save.len()) {
            if u32le(save, f + 8) == MAGIC {
                let size = u32le(save, f + 4) as usize;
                if let Some(start) = (f + 0x10).checked_sub(size) {
                    if start >= half && !found.contains(&(start - half, size)) {
                        found.push((start - half, size));
                    }
                }
            }
            f += 4;
        }
        if found.len() >= 2 {
            break;
        }
    }
    found.sort();
    (found.len() >= 2).then(|| [found[0], found[1]])
}

fn crc16(d: &[u8]) -> u16 {
    let mut c: u16 = 0xFFFF;
    for &x in d {
        c ^= (x as u16) << 8;
        for _ in 0..8 {
            c = if c & 0x8000 != 0 { (c << 1) ^ 0x1021 } else { c << 1 };
        }
    }
    c
}

/// The newest copy of a block whose footer and checksum are good.
fn newest(save: &[u8], (start, size): (usize, usize)) -> Option<usize> {
    [0, HALF]
        .into_iter()
        .filter_map(|half| {
            let s = half + start;
            let f = s + size - 0x10;
            if f + 0x10 > save.len() || u32le(save, f + 8) != MAGIC || u32le(save, f + 4) as usize != size {
                return None;
            }
            (crc16(&save[s..f]) == u16le(save, f + 14)).then(|| (u32le(save, f), s))
        })
        .max_by_key(|x| x.0)
        .map(|x| x.1)
}

/// Is this a HeartGold / SoulSilver save at all?
pub fn looks_like_hgss(save: &[u8]) -> bool {
    save.len() >= 2 * HALF && layout(save).map(|l| newest(save, l[0]).is_some()).unwrap_or(false)
}

const BLOCKS: [&str; 24] = [
    "ABCD", "ABDC", "ACBD", "ACDB", "ADBC", "ADCB", "BACD", "BADC", "BCAD", "BCDA", "BDAC", "BDCA",
    "CABD", "CADB", "CBAD", "CBDA", "CDAB", "CDBA", "DABC", "DACB", "DBAC", "DBCA", "DCAB", "DCBA",
];

fn crypt(data: &mut [u8], seed: u32) {
    let mut s = seed;
    for w in data.chunks_exact_mut(2) {
        s = s.wrapping_mul(0x41C6_4E6D).wrapping_add(0x6073);
        let v = u16le(w, 0) ^ (s >> 16) as u16;
        w.copy_from_slice(&v.to_le_bytes());
    }
}

fn text(b: &[u8], o: usize, n: usize) -> String {
    let mut s = String::new();
    for k in 0..n {
        let c = u16le(b, o + 2 * k);
        if c == 0xFFFF {
            break;
        }
        s.push_str(crate::romguide::gen4_char(c).unwrap_or("?"));
    }
    s.trim().to_string()
}

/// One Pokémon (136 bytes in a box, 236 in the party). None for an empty slot.
/// `names` gives a hack's own species names past the official 493.
pub fn read_pk4(raw: &[u8], party: bool, location: String, place: Place, names: &dyn Fn(u16) -> Option<String>) -> Option<Mon> {
    let pid = u32le(raw, 0);
    let checksum = u16le(raw, 6);
    if pid == 0 && checksum == 0 {
        return None;
    }
    let mut data = raw[8..0x88].to_vec();
    crypt(&mut data, checksum as u32);
    let sum = data.chunks_exact(2).fold(0u16, |a, w| a.wrapping_add(u16le(w, 0)));
    let order = BLOCKS[(((pid >> 13) & 31) % 24) as usize].as_bytes();
    // Unshuffled, at the offsets the format is documented with (0x08 = species).
    let mut u = vec![0u8; 0x88];
    for (c, dst) in [(b'A', 0x08), (b'B', 0x28), (b'C', 0x48), (b'D', 0x68)] {
        let i = order.iter().position(|&x| x == c).unwrap_or(0);
        u[dst..dst + 32].copy_from_slice(&data[i * 32..i * 32 + 32]);
    }
    let species = u16le(&u, 0x08);
    if species == 0 {
        return None;
    }
    let d = dex();
    let official = species <= 493;
    let national = official.then_some(species);
    let name = names(species).unwrap_or_else(|| d.name(species));
    let exp = u32le(&u, 0x10);
    let ivw = u32le(&u, 0x38);
    let level = if party && raw.len() >= 0x8D {
        let mut st = raw[0x88..raw.len().min(0xEC)].to_vec();
        crypt(&mut st, pid);
        st[4]
    } else {
        national.map(|n| d.level(n, exp)).unwrap_or(1)
    };
    let (tid, sid) = (u16le(&u, 0x0C) as u32, u16le(&u, 0x0E) as u32);
    let shiny = (tid ^ sid ^ (pid & 0xFFFF) ^ (pid >> 16)) < 8;
    let moves = (0..4).map(|k| u16le(&u, 0x28 + 2 * k)).filter(|&m| m != 0).map(|m| d.move_name(m)).collect();
    let item = match u16le(&u, 0x0A) {
        0 => None,
        i => Some(d.item4(i).unwrap_or_else(|| format!("Item #{i}"))),
    };
    let nick = text(&u, 0x48, 11);
    Some(Mon {
        national,
        species: name,
        nickname: (!nick.is_empty()).then_some(nick),
        level,
        shiny,
        egg: (ivw >> 30) & 1 == 1,
        nature: Some(NATURES[(pid % 25) as usize].to_string()),
        ability: super::dex::ability_name(u[0x15] as u16),
        hidden_ability: Some(false),
        item,
        moves,
        ivs: Some([0, 5, 10, 20, 25, 15].map(|s| ((ivw >> s) & 31) as u8)),
        evs: Some([u[0x18], u[0x19], u[0x1A], u[0x1C], u[0x1D], u[0x1B]]),
        ot: Some(text(&u, 0x68, 8)),
        ot_id: Some(tid),
        location,
        place,
        problem: (sum != checksum).then(|| "checksum mismatch (bad egg?)".to_string()),
        format: "pk4".into(),
        raw: Some(raw.to_vec()),
        form: u[0x40] >> 3,
        female: u[0x40] & 2 != 0,
    })
}

/// Trainer ("Name (12345)") and every Pokémon in the party and the 18 boxes.
pub fn read_hgss(save: &[u8], names: &dyn Fn(u16) -> Option<String>) -> Result<(String, Vec<Mon>), String> {
    let l = layout(save).ok_or("not a HeartGold / SoulSilver save")?;
    let g = newest(save, l[0]).ok_or("no intact copy of the save (checksums don't match)")?;
    let trainer = format!("{} ({:05})", text(save, g + 0x64, 8), u16le(save, g + 0x74));
    let mut mons = Vec::new();
    let count = (u32le(save, g + 0x94) as usize).min(6);
    for i in 0..count {
        let o = g + 0x98 + i * 236;
        if let Some(m) = read_pk4(&save[o..o + 236], true, format!("Party {}", i + 1), Place::Party(i), names) {
            mons.push(m);
        }
    }
    if let Some(s) = newest(save, l[1]) {
        for bx in 0..l[1].1 / 0x1000 {
            for sl in 0..30 {
                let o = s + bx * 0x1000 + sl * 136;
                if let Some(m) = read_pk4(&save[o..o + 136], false, format!("Box {} · {}", bx + 1, sl + 1), Place::Box(bx, sl), names) {
                    mons.push(m);
                }
            }
        }
    }
    Ok((trainer, mons))
}

/// A HeartGold / SoulSilver save opened for editing its PC boxes (the newest copy of the
/// storage block; its checksum is fixed on `finish`).
pub struct HgssFile {
    pub bytes: Vec<u8>,
    storage: usize,
    size: usize,
}

impl HgssFile {
    pub fn open(bytes: Vec<u8>) -> Result<HgssFile, String> {
        let l = layout(&bytes).ok_or("not a HeartGold / SoulSilver save")?;
        newest(&bytes, l[0]).ok_or("no intact copy of the save (checksums don't match)")?;
        let storage = newest(&bytes, l[1]).ok_or("the PC box data has no intact copy")?;
        Ok(HgssFile { bytes, storage, size: l[1].1 })
    }

    fn off(&self, bx: usize, slot: usize) -> usize {
        self.storage + bx * 0x1000 + slot * 136
    }

    pub fn slot_empty(&self, bx: usize, slot: usize) -> bool {
        let o = self.off(bx, slot);
        u32le(&self.bytes, o) == 0 && u16le(&self.bytes, o + 6) == 0
    }

    pub fn first_free(&self) -> Option<(usize, usize)> {
        (0..self.size / 0x1000).flat_map(|b| (0..30).map(move |s| (b, s))).find(|&(b, s)| self.slot_empty(b, s))
    }

    pub fn get_box(&self, bx: usize, slot: usize) -> Vec<u8> {
        let o = self.off(bx, slot);
        self.bytes[o..o + 136].to_vec()
    }

    pub fn put_box(&mut self, bx: usize, slot: usize, mon: &[u8]) {
        let o = self.off(bx, slot);
        self.bytes[o..o + 136].copy_from_slice(&mon[..136]);
    }

    pub fn clear_box(&mut self, bx: usize, slot: usize) {
        let o = self.off(bx, slot);
        self.bytes[o..o + 136].copy_from_slice(&super::convert::pk4_empty());
    }

    /// Fixes the storage block's CRC and returns the save.
    pub fn finish(mut self) -> Vec<u8> {
        let (s, size) = (self.storage, self.size);
        let f = s + size - 0x10;
        let c = crc16(&self.bytes[s..f]);
        self.bytes[f + 14..f + 16].copy_from_slice(&c.to_le_bytes());
        self.bytes
    }
}

// ---- Diamond / Pearl / Platinum ------------------------------------------------------
//
// Fixed layout: a general block and a storage block, each kept twice (at 0 and 0x40000),
// each ending in a 0x14-byte footer whose last two bytes are the CRC-16 of the block.
// The storage block starts with the current box (u32), then 18 boxes of 30 Pokémon back
// to back. Which footer bytes the CRC covers is checked both ways and remembered.

#[derive(Clone, Copy)]
struct Dppt {
    general: (usize, usize),
    storage: (usize, usize),
    trainer: usize,
    party: usize,
}

const PLATINUM: Dppt = Dppt { general: (0, 0xCF2C), storage: (0xCF2C, 0x121E4), trainer: 0x68, party: 0x9C };
const DIAMOND_PEARL: Dppt = Dppt { general: (0, 0xC100), storage: (0xC100, 0x121E0), trainer: 0x64, party: 0x94 };

/// The newest intact copy of a block: (offset, bytes the CRC covers).
fn dppt_newest(save: &[u8], (start, size): (usize, usize)) -> Option<(usize, usize)> {
    [0, HALF]
        .into_iter()
        .filter_map(|half| {
            let s = half + start;
            let end = s + size;
            if end > save.len() {
                return None;
            }
            let stored = u16le(save, end - 2);
            let covered = [size - 0x14, size - 0x10].into_iter().find(|&n| crc16(&save[s..s + n]) == stored)?;
            Some((u32le(save, end - 0x10), s, covered))
        })
        .max_by_key(|x| x.0)
        .map(|x| (x.1, x.2))
}

fn dppt_layout(save: &[u8], code: &[u8]) -> Option<Dppt> {
    let l = match code {
        b"CPU" => PLATINUM,
        b"ADA" | b"APA" => DIAMOND_PEARL,
        _ => return None,
    };
    (save.len() >= 2 * HALF && dppt_newest(save, l.general).is_some()).then_some(l)
}

pub fn looks_like_dppt(save: &[u8], code: &[u8]) -> bool {
    dppt_layout(save, code).is_some()
}

/// Trainer and every Pokémon in a Diamond / Pearl / Platinum save.
pub fn read_dppt(save: &[u8], code: &[u8]) -> Result<(String, Vec<Mon>), String> {
    let l = dppt_layout(save, code).ok_or("no intact copy of the save (checksums don't match)")?;
    let (g, _) = dppt_newest(save, l.general).ok_or("no intact copy of the save")?;
    let trainer = format!("{} ({:05})", text(save, g + l.trainer, 8), u16le(save, g + l.trainer + 0x10));
    let names = |_: u16| None;
    let mut mons = Vec::new();
    let count = (u32le(save, g + l.party) as usize).min(6);
    for i in 0..count {
        let o = g + l.party + 4 + i * 236;
        if let Some(m) = read_pk4(&save[o..o + 236], true, format!("Party {}", i + 1), Place::Party(i), &names) {
            mons.push(m);
        }
    }
    if let Some((s, _)) = dppt_newest(save, l.storage) {
        for bx in 0..18 {
            for sl in 0..30 {
                let o = s + 4 + (bx * 30 + sl) * 136;
                if let Some(m) = read_pk4(&save[o..o + 136], false, format!("Box {} · {}", bx + 1, sl + 1), Place::Box(bx, sl), &names) {
                    mons.push(m);
                }
            }
        }
    }
    Ok((trainer, mons))
}

/// A Diamond / Pearl / Platinum save opened for editing its boxes.
pub struct DpptFile {
    pub bytes: Vec<u8>,
    storage: usize,
    size: usize,
    covered: usize,
}

impl DpptFile {
    pub fn open(bytes: Vec<u8>, code: &[u8]) -> Result<DpptFile, String> {
        let l = dppt_layout(&bytes, code).ok_or("no intact copy of the save (checksums don't match)")?;
        let (storage, covered) = dppt_newest(&bytes, l.storage).ok_or("the PC box data has no intact copy")?;
        Ok(DpptFile { bytes, storage, size: l.storage.1, covered })
    }
    fn off(&self, bx: usize, slot: usize) -> usize {
        self.storage + 4 + (bx * 30 + slot) * 136
    }
    pub fn first_free(&self) -> Option<(usize, usize)> {
        (0..18).flat_map(|b| (0..30).map(move |s| (b, s))).find(|&(b, s)| {
            let o = self.off(b, s);
            u32le(&self.bytes, o) == 0 && u16le(&self.bytes, o + 6) == 0
        })
    }
    pub fn get_box(&self, bx: usize, slot: usize) -> Vec<u8> {
        let o = self.off(bx, slot);
        self.bytes[o..o + 136].to_vec()
    }
    pub fn put_box(&mut self, bx: usize, slot: usize, mon: &[u8]) {
        let o = self.off(bx, slot);
        self.bytes[o..o + 136].copy_from_slice(&mon[..136]);
    }
    pub fn clear_box(&mut self, bx: usize, slot: usize) {
        let o = self.off(bx, slot);
        self.bytes[o..o + 136].copy_from_slice(&super::convert::pk4_empty());
    }
    pub fn finish(mut self) -> Vec<u8> {
        let s = self.storage;
        let c = crc16(&self.bytes[s..s + self.covered]);
        let end = s + self.size;
        self.bytes[end - 2..end].copy_from_slice(&c.to_le_bytes());
        self.bytes
    }
}

#[cfg(test)]
mod dppt_tests {
    use super::*;

    /// A made-up Platinum save with one Pokémon in box 1 reads back, and an edit keeps
    /// the checksum valid.
    #[test]
    fn platinum_roundtrip() {
        let mut save = vec![0u8; 0x80000];
        let l = PLATINUM;
        let mut u = vec![0u8; 136];
        u[0..4].copy_from_slice(&0x1234_5678u32.to_le_bytes());
        u[8..10].copy_from_slice(&393u16.to_le_bytes()); // Piplup
        u[0x10..0x14].copy_from_slice(&135u32.to_le_bytes());
        let mon = super::super::convert::pk4_encode(&u);
        let o = l.storage.0 + 4;
        save[o..o + 136].copy_from_slice(&mon);
        for (s, n) in [l.general, l.storage] {
            let c = crc16(&save[s..s + n - 0x14]);
            save[s + n - 0x10..s + n - 0x0C].copy_from_slice(&1u32.to_le_bytes());
            save[s + n - 2..s + n].copy_from_slice(&c.to_le_bytes());
        }
        let (_, mons) = read_dppt(&save, b"CPU").unwrap();
        assert_eq!(mons.len(), 1);
        assert_eq!(mons[0].national, Some(393));
        let mut f = DpptFile::open(save, b"CPU").unwrap();
        assert_eq!(f.first_free(), Some((0, 1)));
        f.put_box(0, 1, &mon);
        let out = f.finish();
        assert_eq!(read_dppt(&out, b"CPU").unwrap().1.len(), 2);
    }
}

// ---- Mystery Gift (Wonder Cards) ------------------------------------------------------
//
// The general block holds 0x100 bytes of "received" flags (one per card id, flag 2047 =
// the Poké Mart deliveryman has something), [Diamond / Pearl: 11 u32 slot sentinels],
// 8 PGT gift slots (0x104 each) and 3 PCD Wonder Card slots (856 each). A gift waits as a
// PCD plus its PGT, the PGT pointing at the PCD's slot. (Layout from PKHeX's MysteryBlock4.)

const PGT_SIZE: usize = 0x104;
const PCD_SIZE: usize = 0x358;

/// The game's Gen 4 Pokémon in a gift is encrypted (PKHeX: unused ribbon bits at 0x64 are
/// zero only when it's plain).
fn encrypt_gift_pk4(gift: &mut [u8]) {
    if u32le(gift, 0x64) != 0 {
        return; // already encrypted
    }
    let enc = super::convert::pk4_encode(&gift[..136]);
    let pid = u32le(gift, 0);
    gift[..136].copy_from_slice(&enc);
    crypt(&mut gift[0x88..0xEC], pid);
}

/// Puts a Wonder Card (PCD) into a Gen 4 save, ready to collect from the deliveryman.
/// `dppt`: the Diamond / Pearl / Platinum game code, or None for HeartGold / SoulSilver.
pub fn inject_pcd(save: &mut [u8], dppt: Option<&[u8]>, pcd: &[u8]) -> Result<String, String> {
    if pcd.len() != PCD_SIZE {
        return Err("not a Gen 4 Wonder Card (PCD files are 856 bytes)".into());
    }
    // The newest general block, and how its checksum is computed.
    let (g, size, covered) = match dppt {
        Some(code) => {
            let l = dppt_layout(save, code).ok_or("the save's checksums don't match")?;
            let (g, covered) = dppt_newest(save, l.general).ok_or("no intact copy of the save")?;
            (g, l.general.1, covered)
        }
        None => {
            let l = layout(save).ok_or("not a HeartGold / SoulSilver save")?;
            let g = newest(save, l[0]).ok_or("no intact copy of the save")?;
            (g, l[0].1, l[0].1 - 0x10)
        }
    };
    let (mystery, sentinels, hgss) = match dppt {
        Some(b"CPU") => (0xB4C0, false, false),
        Some(_) => (0xA6D0, true, false),
        None => (0x9D3C, false, true),
    };
    let m = g + mystery;
    let cards = m + 0x100 + if sentinels { 11 * 4 } else { 0 };
    let pcd_at = |j: usize| cards + 8 * PGT_SIZE + j * PCD_SIZE;
    let card_id = u16le(pcd, 0x150);
    for j in 0..3 {
        let o = pcd_at(j);
        if save[o] != 0 && u16le(save, o + 0x150) == card_id {
            return Err("this Wonder Card is already in the save, waiting to be collected".into());
        }
    }
    let j = (0..3).find(|&j| save[pcd_at(j)] == 0).ok_or("all 3 Wonder Card slots are full (collect or delete one in the game first)")?;
    let k = (0..8).find(|&k| save[cards + k * PGT_SIZE] == 0).ok_or("all 8 gift slots are full (collect a gift from the deliveryman first)")?;
    let mut card = pcd.to_vec();
    if matches!(card[0], 1 | 2) {
        encrypt_gift_pk4(&mut card[8..8 + 236]);
    }
    let mut pgt = card[..PGT_SIZE].to_vec();
    pgt[2] = if hgss { j as u8 } else { j as u8 + 1 };
    save[pcd_at(j)..pcd_at(j) + PCD_SIZE].copy_from_slice(&card);
    save[cards + k * PGT_SIZE..cards + (k + 1) * PGT_SIZE].copy_from_slice(&pgt);
    if sentinels {
        for idx in [k, 8 + j] {
            let o = m + 0x100 + idx * 4;
            save[o..o + 4].copy_from_slice(&0xEDB8_8320u32.to_le_bytes());
        }
    }
    // Not yet received; the deliveryman has something; the Mystery Gift menu is on.
    let flag = card_id as usize;
    if flag < 2048 {
        save[m + flag / 8] &= !(1 << (flag % 8));
    }
    save[m + 2047 / 8] |= 1 << (2047 % 8);
    save[g + 72] |= 1;
    let c = crc16(&save[g..g + covered]);
    save[g + size - 2..g + size].copy_from_slice(&c.to_le_bytes());
    Ok(format!("Wonder Card slot {} · gift slot {}", j + 1, k + 1))
}

/// The Wonder Cards waiting in a Gen 4 save (card ids), for checks.
pub fn waiting_cards(save: &[u8], dppt: Option<&[u8]>) -> Vec<u16> {
    let g = match dppt {
        Some(code) => dppt_layout(save, code).and_then(|l| dppt_newest(save, l.general)).map(|x| x.0),
        None => layout(save).and_then(|l| newest(save, l[0])),
    };
    let Some(g) = g else { return Vec::new() };
    let (mystery, sentinels) = match dppt {
        Some(b"CPU") => (0xB4C0, false),
        Some(_) => (0xA6D0, true),
        None => (0x9D3C, false),
    };
    let cards = g + mystery + 0x100 + if sentinels { 44 } else { 0 };
    (0..3).map(|j| cards + 8 * PGT_SIZE + j * PCD_SIZE).filter(|&o| save[o] != 0).map(|o| u16le(save, o + 0x150)).collect()
}

// ---- Trainer IDs (for the Cute Charm screen) -----------------------------------------
//
// The trainer block sits in the general block: name (8 chars), then TID and SID (u16
// each) at +0x10 / +0x12. Platinum 0x68, Diamond / Pearl and HGSS 0x64 (PKHeX).

/// Where a Gen 4 save keeps its trainer, party and boxes (the newest intact copies).
struct Places {
    general: usize,
    general_size: usize,
    general_covered: usize,
    trainer: usize,
    /// Offset of the party count; the Pokémon follow at +4.
    party: usize,
    /// (storage offset, size, bytes the CRC covers)
    storage: Option<(usize, usize, usize)>,
    hgss: bool,
}

fn places(save: &[u8], dppt: Option<&[u8]>) -> Result<Places, String> {
    match dppt {
        Some(code) => {
            let l = dppt_layout(save, code).ok_or("no intact copy of the save (checksums don't match)")?;
            let (g, covered) = dppt_newest(save, l.general).ok_or("no intact copy of the save")?;
            let storage = dppt_newest(save, l.storage).map(|(s, c)| (s, l.storage.1, c));
            Ok(Places { general: g, general_size: l.general.1, general_covered: covered, trainer: l.trainer, party: l.party, storage, hgss: false })
        }
        None => {
            let l = layout(save).ok_or("not a HeartGold / SoulSilver save")?;
            let g = newest(save, l[0]).ok_or("no intact copy of the save (checksums don't match)")?;
            let storage = newest(save, l[1]).map(|s| (s, l[1].1, l[1].1 - 0x10));
            Ok(Places { general: g, general_size: l[0].1, general_covered: l[0].1 - 0x10, trainer: 0x64, party: 0x94, storage, hgss: true })
        }
    }
}

impl Places {
    /// Offsets of every party and box Pokémon slot (first 136 bytes are the box format).
    fn slots(&self, save: &[u8]) -> Vec<usize> {
        let g = self.general;
        let count = (u32le(save, g + self.party) as usize).min(6);
        let mut v: Vec<usize> = (0..count).map(|i| g + self.party + 4 + i * 236).collect();
        if let Some((s, size, _)) = self.storage {
            if self.hgss {
                for bx in 0..size / 0x1000 {
                    v.extend((0..30).map(|sl| s + bx * 0x1000 + sl * 136));
                }
            } else {
                v.extend((0..18 * 30).map(|i| s + 4 + i * 136));
            }
        }
        v
    }
}

/// The player's name, Trainer ID and Secret ID.
pub fn trainer_ids(save: &[u8], dppt: Option<&[u8]>) -> Result<(String, u16, u16), String> {
    let p = places(save, dppt)?;
    let t = p.general + p.trainer;
    Ok((text(save, t, 8), u16le(save, t + 0x10), u16le(save, t + 0x12)))
}

/// The first Pokémon in the party, as far as Cute Charm cares.
pub struct Lead {
    pub national: u16,
    pub species: String,
    pub nickname: String,
    /// None = genderless
    pub female: Option<bool>,
    pub cute_charm: bool,
    pub egg: bool,
}

pub const CUTE_CHARM: u8 = 56;

pub fn party_lead(save: &[u8], dppt: Option<&[u8]>) -> Option<Lead> {
    let p = places(save, dppt).ok()?;
    if u32le(save, p.general + p.party) == 0 {
        return None;
    }
    let o = p.general + p.party + 4;
    let u = super::convert::pk4_plain(&save[o..o + 136])?;
    let national = u16le(&u, 0x08);
    if national == 0 {
        return None;
    }
    let flags = u[0x40];
    Some(Lead {
        national,
        species: dex().name(national),
        nickname: text(&u, 0x48, 11),
        female: if flags & 4 != 0 { None } else { Some(flags & 2 != 0) },
        cute_charm: u[0x15] == CUTE_CHARM,
        egg: u32le(&u, 0x38) & (1 << 30) != 0,
    })
}

/// What changing the Secret ID did to the player's own Pokémon.
#[derive(Debug, Default, PartialEq)]
pub struct Reowned {
    /// Pokémon with the player as their trainer, moved to the new ID (they still obey).
    pub moved: usize,
    /// The player's Pokémon left on the old ID because the new one would change whether
    /// they're shiny; the game now treats these as traded.
    pub kept: usize,
}

/// Sets the save's Secret ID. The player's own Pokémon (same trainer name, Trainer ID and
/// old Secret ID) are moved to the new ID so they keep obeying, except any whose
/// shininess would change. Fixes the checksums of the blocks it touched.
pub fn set_secret_id(save: &mut [u8], dppt: Option<&[u8]>, sid: u16) -> Result<Reowned, String> {
    let p = places(save, dppt)?;
    let t = p.general + p.trainer;
    let tid = u16le(save, t + 0x10);
    let old = u16le(save, t + 0x12);
    let name = save[t..t + 16].to_vec();
    let same_name = |ot: &[u8]| {
        for k in 0..8 {
            let (a, b) = (u16le(&name, 2 * k), u16le(ot, 2 * k));
            if a != b {
                return false;
            }
            if a == 0xFFFF {
                break;
            }
        }
        true
    };
    let mut r = Reowned::default();
    let mut storage_touched = false;
    if old != sid {
        for o in p.slots(save) {
            let Some(mut u) = super::convert::pk4_plain(&save[o..o + 136]) else { continue };
            if u16le(&u, 0x08) == 0 || u16le(&u, 0x0C) != tid || u16le(&u, 0x0E) != old || !same_name(&u[0x68..0x78]) {
                continue;
            }
            let pid = u32le(&u, 0);
            let psv = ((pid >> 16) ^ (pid & 0xFFFF)) as u16;
            if ((tid ^ old ^ psv) < 8) != ((tid ^ sid ^ psv) < 8) {
                r.kept += 1;
                continue;
            }
            u[0x0E..0x10].copy_from_slice(&sid.to_le_bytes());
            save[o..o + 136].copy_from_slice(&super::convert::pk4_encode(&u));
            r.moved += 1;
            storage_touched |= o < p.general || o >= p.general + p.general_size;
        }
    }
    save[t + 0x12..t + 0x14].copy_from_slice(&sid.to_le_bytes());
    let g = p.general;
    let c = crc16(&save[g..g + p.general_covered]);
    save[g + p.general_size - 2..g + p.general_size].copy_from_slice(&c.to_le_bytes());
    if let (true, Some((s, size, covered))) = (storage_touched, p.storage) {
        let c = crc16(&save[s..s + covered]);
        save[s + size - 2..s + size].copy_from_slice(&c.to_le_bytes());
    }
    Ok(r)
}

#[cfg(test)]
mod sid_tests {
    use super::*;

    fn mon(pid: u32, tid: u16, sid: u16, name: &[u8]) -> Vec<u8> {
        let mut u = vec![0u8; 136];
        u[0..4].copy_from_slice(&pid.to_le_bytes());
        u[8..10].copy_from_slice(&35u16.to_le_bytes()); // Clefairy
        u[0x0C..0x0E].copy_from_slice(&tid.to_le_bytes());
        u[0x0E..0x10].copy_from_slice(&sid.to_le_bytes());
        u[0x15] = CUTE_CHARM;
        u[0x40] = 2; // female
        u[0x68..0x68 + name.len()].copy_from_slice(name);
        super::super::convert::pk4_encode(&u)
    }

    /// A Platinum save: the SID changes, the player's Pokémon follow it unless their
    /// shininess would flip, and both checksums stay valid.
    #[test]
    fn platinum_secret_id() {
        let mut save = vec![0u8; 0x80000];
        let l = PLATINUM;
        let name = [0x2Bu8, 0x01, 0xFF, 0xFF]; // one character, then the terminator
        let t = l.general.0 + l.trainer;
        save[t..t + 4].copy_from_slice(&name);
        save[t + 0x10..t + 0x12].copy_from_slice(&12345u16.to_le_bytes());
        save[t + 0x12..t + 0x14].copy_from_slice(&54321u16.to_le_bytes());
        // Party: one female Cute Charm Clefairy.
        save[l.party..l.party + 4].copy_from_slice(&1u32.to_le_bytes());
        let lead = mon(0x1234_5678, 12345, 54321, &name);
        save[l.party + 4..l.party + 4 + 136].copy_from_slice(&lead);
        // Box 1: an ordinary one of ours, a shiny one of ours (PID chosen to be shiny with
        // the old ID), and someone else's.
        let s = l.storage.0 + 4;
        let shiny_pid = ((12345u32 ^ 54321) << 16) | 0;
        for (i, m) in [mon(0x0BAD_F00D, 12345, 54321, &name), mon(shiny_pid, 12345, 54321, &name), mon(0x0BAD_F00D, 1, 2, &name)].iter().enumerate() {
            save[s + i * 136..s + (i + 1) * 136].copy_from_slice(m);
        }
        for (st, n) in [l.general, l.storage] {
            let c = crc16(&save[st..st + n - 0x14]);
            save[st + n - 0x10..st + n - 0x0C].copy_from_slice(&1u32.to_le_bytes());
            save[st + n - 2..st + n].copy_from_slice(&c.to_le_bytes());
        }
        let lead = party_lead(&save, Some(b"CPU")).unwrap();
        assert!(lead.cute_charm && lead.female == Some(true) && lead.national == 35);
        let r = set_secret_id(&mut save, Some(b"CPU"), 12345 ^ 0x0008).unwrap();
        assert_eq!(r, Reowned { moved: 2, kept: 1 });
        let (_, tid, sid) = trainer_ids(&save, Some(b"CPU")).unwrap();
        assert_eq!((tid, sid), (12345, 12345 ^ 8));
        let (_, mons) = read_dppt(&save, b"CPU").unwrap();
        assert_eq!(mons.len(), 4);
        assert!(mons.iter().all(|m| m.problem.is_none()));
        assert!(mons.iter().any(|m| m.shiny), "the shiny one stays shiny");
    }
}
