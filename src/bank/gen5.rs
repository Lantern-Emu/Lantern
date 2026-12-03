//! Black / White and Black 2 / White 2 saves (512 KB; the save is kept twice, at 0 and
//! 0x24000 / 0x26000). Boxes: 24 x 30 Pokémon, box i at 0x400 + i * 0x1000, each box
//! followed by its CRC-16. Party at 0x18E00. A table of every block's CRC sits near the
//! end of each copy, itself checksummed. Pokémon are PK5: PK4's layout and encryption,
//! with the nature stored, a hidden-ability flag and UTF-16 text.

use super::dex::{dex, NATURES};
use super::{Mon, Place};

fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

pub fn crc16(d: &[u8]) -> u16 {
    let mut c: u16 = 0xFFFF;
    for &x in d {
        c ^= (x as u16) << 8;
        for _ in 0..8 {
            c = if c & 0x8000 != 0 { (c << 1) ^ 0x1021 } else { c << 1 };
        }
    }
    c
}

const BOX0: usize = 0x400;
const BOXES: usize = 24;
const BOX_DATA: usize = 0xFF0;
const PARTY: usize = 0x18E00;
const TRAINER: usize = 0x19400;

/// (copy size, checksum table offset, table length, where the table's own CRC is).
/// Black / White, then Black 2 / White 2.
const LAYOUTS: [(usize, usize, usize, usize); 2] = [(0x24000, 0x23F00, 0x8C, 0x23F9A), (0x26000, 0x25F00, 0x94, 0x25FA2)];

/// Which layout this save uses (the one whose checksum table checks out).
fn layout(save: &[u8]) -> Option<(usize, usize, usize, usize)> {
    LAYOUTS.into_iter().find(|&(size, t, n, c)| save.len() >= 2 * size && crc16(&save[t..t + n]) == u16le(save, c))
}

pub fn looks_like_bw(save: &[u8]) -> bool {
    layout(save).is_some()
}

/// UTF-16 text (Gen 5 swaps ♂ / ♀ for private-use codes).
pub fn text(b: &[u8], o: usize, n: usize) -> String {
    let mut s = String::new();
    for k in 0..n {
        let c = u16le(b, o + 2 * k);
        if c == 0xFFFF || c == 0 {
            break;
        }
        s.push(match c {
            0x246D => '♂',
            0x246E => '♀',
            c => char::from_u32(c as u32).unwrap_or('?'),
        });
    }
    s.trim().to_string()
}

pub fn encode_text(s: &str, slots: usize) -> Vec<u8> {
    let mut v = Vec::with_capacity(slots * 2);
    for c in s.chars().take(slots - 1) {
        let code = match c {
            '♂' => 0x246D,
            '♀' => 0x246E,
            c if (c as u32) < 0xFFFF => c as u32 as u16,
            _ => '?' as u16,
        };
        v.extend_from_slice(&code.to_le_bytes());
    }
    v.extend_from_slice(&0xFFFFu16.to_le_bytes());
    v.resize(slots * 2, 0);
    v
}

/// One PK5 (136-byte box or 220-byte party form). None for an empty slot.
pub fn read_pk5(raw: &[u8], party: bool, location: String, place: Place) -> Option<Mon> {
    let pid = u32le(raw, 0);
    let checksum = u16le(raw, 6);
    if pid == 0 && checksum == 0 {
        return None;
    }
    let plain = super::convert::pk4_plain(raw);
    let problem = plain.is_none().then(|| "checksum mismatch (bad egg?)".to_string());
    let u = plain.unwrap_or_else(|| vec![0u8; 136]);
    let species = u16le(&u, 0x08);
    if species == 0 && problem.is_none() {
        return None;
    }
    let d = dex();
    let national = (species >= 1 && species <= 649).then_some(species);
    let exp = u32le(&u, 0x10);
    let level = if party && raw.len() >= 0x8D {
        let mut st = raw[0x88..raw.len().min(0xDC)].to_vec();
        let mut s = pid;
        for w in st.chunks_exact_mut(2) {
            s = s.wrapping_mul(0x41C6_4E6D).wrapping_add(0x6073);
            let v = u16le(w, 0) ^ (s >> 16) as u16;
            w.copy_from_slice(&v.to_le_bytes());
        }
        st[4]
    } else {
        national.map(|n| d.level(n, exp)).unwrap_or(1)
    };
    let ivw = u32le(&u, 0x38);
    let (tid, sid) = (u16le(&u, 0x0C) as u32, u16le(&u, 0x0E) as u32);
    let nick = text(&u, 0x48, 11);
    let item = match u16le(&u, 0x0A) {
        0 => None,
        i => Some(d.item4(i).unwrap_or_else(|| format!("Item #{i}"))),
    };
    Some(Mon {
        national,
        species: d.name(species),
        nickname: (!nick.is_empty()).then_some(nick),
        level,
        shiny: (tid ^ sid ^ (pid & 0xFFFF) ^ (pid >> 16)) < 8,
        egg: (ivw >> 30) & 1 == 1,
        nature: NATURES.get(u[0x41] as usize).map(|s| s.to_string()),
        ability: super::dex::ability_name(u[0x15] as u16),
        // Gen 5 flags a hidden ability (Dream World / Hidden Grottoes).
        hidden_ability: Some(u[0x42] & 1 == 1 || national.is_some_and(|n| super::convert::is_hidden_ability(n, 0, super::dex::ability_name(u[0x15] as u16).as_deref()))),
        item,
        moves: (0..4).map(|k| u16le(&u, 0x28 + 2 * k)).filter(|&m| m != 0).map(|m| d.move_name(m)).collect(),
        ivs: Some([0, 5, 10, 20, 25, 15].map(|s| ((ivw >> s) & 31) as u8)),
        evs: Some([u[0x18], u[0x19], u[0x1A], u[0x1C], u[0x1D], u[0x1B]]),
        ot: Some(text(&u, 0x68, 8)),
        ot_id: Some(tid),
        location,
        place,
        problem,
        format: "pk5".into(),
        raw: Some(raw.to_vec()),
        form: u[0x40] >> 3,
        female: u[0x40] & 2 != 0,
    })
}

pub fn read_bw(save: &[u8]) -> Result<(String, Vec<Mon>), String> {
    layout(save).ok_or("not a Black / White (2) save, or its checksums don't match")?;
    let trainer = format!("{} ({:05})", text(save, TRAINER + 4, 8), u16le(save, TRAINER + 0x14));
    let mut mons = Vec::new();
    let count = (u32le(save, PARTY + 4) as usize).min(6);
    for i in 0..count {
        let o = PARTY + 8 + i * 220;
        if let Some(m) = read_pk5(&save[o..o + 220], true, format!("Party {}", i + 1), Place::Party(i)) {
            mons.push(m);
        }
    }
    for bx in 0..BOXES {
        for sl in 0..30 {
            let o = BOX0 + bx * 0x1000 + sl * 136;
            if let Some(m) = read_pk5(&save[o..o + 136], false, format!("Box {} · {}", bx + 1, sl + 1), Place::Box(bx, sl)) {
                mons.push(m);
            }
        }
    }
    Ok((trainer, mons))
}

/// A Black / White (2) save opened for editing its boxes. Edits go into both copies.
pub struct BwFile {
    pub bytes: Vec<u8>,
    copy: usize,
    table: usize,
    table_len: usize,
    table_crc: usize,
}

impl BwFile {
    pub fn open(bytes: Vec<u8>) -> Result<BwFile, String> {
        let (copy, table, table_len, table_crc) = layout(&bytes).ok_or("the save's checksums don't match, so it won't be written")?;
        // Lantern writes the first copy and mirrors it, so the two must agree to begin with.
        if bytes[..copy] != bytes[copy..2 * copy] {
            return Err("the save's two copies differ (save in-game once more, then try again)".into());
        }
        // Every box must check out before Lantern touches it.
        for bx in 0..BOXES {
            let o = BOX0 + bx * 0x1000;
            if crc16(&bytes[o..o + BOX_DATA]) != u16le(&bytes, o + BOX_DATA + 2) {
                return Err(format!("box {} failed its checksum, so the save won't be written", bx + 1));
            }
        }
        Ok(BwFile { bytes, copy, table, table_len, table_crc })
    }

    fn off(bx: usize, slot: usize) -> usize {
        BOX0 + bx * 0x1000 + slot * 136
    }

    pub fn slot_empty(&self, bx: usize, slot: usize) -> bool {
        let o = Self::off(bx, slot);
        u32le(&self.bytes, o) == 0 && u16le(&self.bytes, o + 6) == 0
    }

    pub fn first_free(&self) -> Option<(usize, usize)> {
        (0..BOXES).flat_map(|b| (0..30).map(move |s| (b, s))).find(|&(b, s)| self.slot_empty(b, s))
    }

    pub fn get_box(&self, bx: usize, slot: usize) -> Vec<u8> {
        let o = Self::off(bx, slot);
        self.bytes[o..o + 136].to_vec()
    }

    pub fn put_box(&mut self, bx: usize, slot: usize, mon: &[u8]) {
        let o = Self::off(bx, slot);
        self.bytes[o..o + 136].copy_from_slice(&mon[..136]);
    }

    pub fn clear_box(&mut self, bx: usize, slot: usize) {
        let o = Self::off(bx, slot);
        self.bytes[o..o + 136].copy_from_slice(&super::convert::pk4_empty());
    }

    /// Fixes each box's CRC, its entry in the table and the table's own CRC, then
    /// mirrors the first copy into the second.
    pub fn finish(mut self) -> Vec<u8> {
        for bx in 0..BOXES {
            let o = BOX0 + bx * 0x1000;
            let c = crc16(&self.bytes[o..o + BOX_DATA]);
            self.bytes[o + BOX_DATA + 2..o + BOX_DATA + 4].copy_from_slice(&c.to_le_bytes());
            let t = self.table + 2 * (bx + 1);
            self.bytes[t..t + 2].copy_from_slice(&c.to_le_bytes());
        }
        let c = crc16(&self.bytes[self.table..self.table + self.table_len]);
        self.bytes[self.table_crc..self.table_crc + 2].copy_from_slice(&c.to_le_bytes());
        let first = self.bytes[..self.copy].to_vec();
        self.bytes[self.copy..2 * self.copy].copy_from_slice(&first);
        self.bytes
    }
}

// ---- Mystery Gift (Wonder Cards) ------------------------------------------------------
//
// Block 34 of the save (0x1C800, 0xA94 bytes): 0x100 bytes of "received" flags and 12
// PGF Wonder Cards (204 bytes each), all encrypted with a seed stored at +0xA90; the
// block's CRC sits right after it and in the checksum table. (Layout from PKHeX.)

const MG: usize = 0x1C800;
const MG_SIZE: usize = 0xA94;
const PGF_SIZE: usize = 0xCC;

fn crypt_lcg(data: &mut [u8], seed: u32) {
    let mut s = seed;
    for w in data.chunks_exact_mut(2) {
        s = s.wrapping_mul(0x41C6_4E6D).wrapping_add(0x6073);
        let v = u16le(w, 0) ^ (s >> 16) as u16;
        w.copy_from_slice(&v.to_le_bytes());
    }
}

/// Puts a Wonder Card (PGF) into a Black / White (2) save, ready to collect from the
/// deliveryman in any Pokémon Center.
pub fn inject_pgf(save: &mut [u8], pgf: &[u8]) -> Result<String, String> {
    if pgf.len() != PGF_SIZE {
        return Err("not a Gen 5 Wonder Card (PGF files are 204 bytes)".into());
    }
    let (copy, table, table_len, table_crc) = layout(save).ok_or("the save's checksums don't match")?;
    if save[..copy] != save[copy..2 * copy] {
        return Err("the save's two copies differ (save in-game once more, then try again)".into());
    }
    if crc16(&save[MG..MG + MG_SIZE]) != u16le(save, MG + MG_SIZE + 2) {
        return Err("the Mystery Gift data failed its checksum, so it won't be written".into());
    }
    let seed = u32le(save, MG + 0xA90);
    let mut data = save[MG..MG + 0xA90].to_vec();
    crypt_lcg(&mut data, seed);
    let card_id = u16le(pgf, 0xB0);
    let slot = |i: usize| 0x100 + i * PGF_SIZE;
    for i in 0..12 {
        let o = slot(i);
        if data[o..o + PGF_SIZE].iter().any(|&b| b != 0) && u16le(&data, o + 0xB0) == card_id {
            return Err("this Wonder Card is already in the save, waiting to be collected".into());
        }
    }
    let i = (0..12).find(|&i| data[slot(i)..slot(i) + PGF_SIZE].iter().all(|&b| b == 0)).ok_or("all 12 Wonder Card slots are full (delete one in the game's Mystery Gift album first)")?;
    let mut card = pgf.to_vec();
    card[0xB4] &= !2; // not used yet
    data[slot(i)..slot(i) + PGF_SIZE].copy_from_slice(&card);
    let flag = card_id as usize;
    if flag < 2048 {
        data[flag / 8] &= !(1 << (flag % 8));
    }
    crypt_lcg(&mut data, seed);
    save[MG..MG + 0xA90].copy_from_slice(&data);
    let c = crc16(&save[MG..MG + MG_SIZE]);
    save[MG + MG_SIZE + 2..MG + MG_SIZE + 4].copy_from_slice(&c.to_le_bytes());
    save[table + 2 * 34..table + 2 * 34 + 2].copy_from_slice(&c.to_le_bytes());
    let t = crc16(&save[table..table + table_len]);
    save[table_crc..table_crc + 2].copy_from_slice(&t.to_le_bytes());
    let first = save[..copy].to_vec();
    save[copy..2 * copy].copy_from_slice(&first);
    Ok(format!("Wonder Card slot {}", i + 1))
}

/// Card ids of the Wonder Cards in a Black / White (2) save.
pub fn waiting_cards(save: &[u8]) -> Vec<u16> {
    if layout(save).is_none() {
        return Vec::new();
    }
    let seed = u32le(save, MG + 0xA90);
    let mut data = save[MG..MG + 0xA90].to_vec();
    crypt_lcg(&mut data, seed);
    (0..12).map(|i| 0x100 + i * PGF_SIZE).filter(|&o| data[o..o + PGF_SIZE].iter().any(|&b| b != 0)).map(|o| u16le(&data, o + 0xB0)).collect()
}
