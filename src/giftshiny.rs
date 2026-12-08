//! Shiny starters and gifts: a shiny Pokémon the game has just made for the player is
//! found as soon as it exists. GBA and DS games are searched through all of memory, so
//! HeartGold / SoulSilver, which make all three starters when the choice opens, show a
//! shiny one while you can still pick it; the other games make a starter once it's picked.
//! 3DS games are watched through the party.

use crate::retro::Core;
use crate::routes::{decode_pk45, PartyMon, BLOCKS};
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// Generous: Gen 4 saves are ~0x21000 bytes, Gen 5 ~0x26000.
const SAVE_LEN: u32 = 0x2_8000;

/// The memory a system's games keep Pokémon in, and their stored format.
#[derive(Clone, Copy)]
pub enum Format {
    /// Gen 3: EWRAM and IWRAM, 80-byte Pokémon.
    Gba,
    /// Gen 4 / 5: main RAM, 136-byte Pokémon.
    Nds,
}

impl Format {
    fn regions(self) -> &'static [(u32, usize)] {
        match self {
            Format::Gba => &[(0x0200_0000, 0x4_0000), (0x0300_0000, 0x8000)],
            Format::Nds => &[(0x0200_0000, 0x40_0000)],
        }
    }
}

/// How a game is watched.
#[derive(Clone, Copy)]
pub enum Watch {
    Memory(Format),
    Party,
}

#[derive(Default)]
pub struct GiftWatch {
    /// Personality values already known this session (in the save, or alerted).
    seen: HashSet<u32>,
    /// The first look takes in what's already there without alerting.
    primed: bool,
    last: Option<Instant>,
    ram: Vec<u8>,
}

impl GiftWatch {
    /// New shiny Pokémon of the player's (by Trainer ID and Secret ID), looked for about
    /// once a second. Eggs are left out: their shininess changes when they hatch.
    pub fn poll(&mut self, core: &mut Core, format: Format, player: Option<u32>, save_at: Option<u32>, max_species: u16) -> Vec<PartyMon> {
        let Some(player) = player.filter(|p| *p != 0) else { return Vec::new() };
        if self.last.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
            return Vec::new();
        }
        self.last = Some(Instant::now());
        let mut found = Vec::new();
        for &(base, len) in format.regions() {
            self.ram.resize(len, 0);
            if !core.read_mem(base, &mut self.ram) {
                return Vec::new();
            }
            let at = found.len();
            match format {
                Format::Gba => scan_gba(&self.ram, player, &mut found),
                Format::Nds => scan_nds(&self.ram, player, max_species, &mut found),
            }
            found[at..].iter_mut().for_each(|(a, _)| *a += base);
        }
        if !self.primed {
            self.primed = true;
            // The party and boxes (and their copies elsewhere) aren't news. In the DS games
            // anything outside the save is (a state loaded at the starter choice).
            let in_save = |at: u32| save_at.is_none_or(|s| (s..s + SAVE_LEN).contains(&at));
            self.seen.extend(found.iter().filter(|(at, _)| in_save(*at)).map(|(_, m)| m.pid));
        }
        found.into_iter().filter(|(_, m)| self.seen.insert(m.pid) && m.shiny).map(|(_, m)| m).collect()
    }

    /// 3DS games: a shiny Pokémon new to the party and met today (a starter or gift just
    /// received, an egg just hatched), not one taken out of the PC.
    pub fn party(&mut self, party: &[PartyMon]) -> Vec<PartyMon> {
        if party.is_empty() {
            return Vec::new();
        }
        let primed = std::mem::replace(&mut self.primed, true);
        let today = met_days();
        party
            .iter()
            .filter(|m| self.seen.insert(m.pid) && primed && m.shiny && !m.egg && today.contains(&m.met))
            .cloned()
            .collect()
    }

    /// Takes note of a shiny found another way (a wild battle); false if already alerted.
    pub fn claim(&mut self, pid: u32) -> bool {
        self.seen.insert(pid)
    }
}

/// Today and yesterday as the 3DS games store a met date (the console clock may lag a
/// time zone behind).
fn met_days() -> [[u8; 3]; 2] {
    use chrono::Datelike;
    let day = |d: chrono::NaiveDate| [(d.year() - 2000).clamp(0, 255) as u8, d.month() as u8, d.day() as u8];
    let now = chrono::Local::now().date_naive();
    [day(now), day(now.pred_opt().unwrap_or(now))]
}

/// Every intact, non-egg Gen 3 Pokémon in `ram` with the player as its trainer.
fn scan_gba(ram: &[u8], player: u32, out: &mut Vec<(u32, PartyMon)>) {
    let mut at = 0;
    while at + 80 <= ram.len() {
        let b = &ram[at..at + 80];
        // The trainer ID is stored in the clear: a cheap first check.
        if b[4..8] == player.to_le_bytes() && b[0..4] != [0; 4] {
            let m = crate::bank::gen3::read_mon(b, false, String::new(), crate::bank::Place::Party(0));
            if let Some(m) = m.filter(|m| m.problem.is_none() && !m.egg) {
                let pid = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                let species = m.national.unwrap_or(0);
                out.push((at as u32, PartyMon { species, level: m.level, hp: 0, max_hp: 0, shiny: m.shiny, egg: false, pid, moves: [0; 4], ot: player, met: [0; 3] }));
            }
        }
        at += 4;
    }
}

/// Every intact, non-egg Gen 4 / 5 Pokémon in `ram` with the player as its trainer.
fn scan_nds(ram: &[u8], player: u32, max_species: u16, out: &mut Vec<(u32, PartyMon)>) {
    const LEN: usize = 0x88;
    let mut at = 0;
    while at + LEN <= ram.len() {
        let b = &ram[at..at + LEN];
        // Cheap checks first: a PID, clear flags (set only while the game decrypts it) and
        // a plausible species, before the full checksum.
        let pid = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        if pid != 0 && b[4] == 0 && b[5] == 0 && b[6..8] != [0, 0] && plausible_species(b, pid, max_species) {
            if let Some(m) = decode_pk45(b, max_species).filter(|m| m.ot == player && !m.egg) {
                out.push((at as u32, m));
            }
        }
        at += 4;
    }
}

/// Decrypts only block A's species word.
fn plausible_species(b: &[u8], pid: u32, max: u16) -> bool {
    let i = BLOCKS[(((pid >> 13) & 31) % 24) as usize].bytes().position(|c| c == b'A').unwrap_or(0);
    let mut s = u16::from_le_bytes([b[6], b[7]]) as u32;
    for _ in 0..=i * 16 {
        s = s.wrapping_mul(0x41C6_4E6D).wrapping_add(0x6073);
    }
    let o = 8 + i * 32;
    let species = u16::from_le_bytes([b[o], b[o + 1]]) ^ (s >> 16) as u16;
    (1..=max).contains(&species)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Gen 4 stored Pokémon, encrypted the way the game keeps it.
    fn pk4(pid: u32, species: u16, ot: u32) -> Vec<u8> {
        let mut data = vec![0u8; 128];
        let order = BLOCKS[(((pid >> 13) & 31) % 24) as usize].as_bytes();
        let a = order.iter().position(|&c| c == b'A').unwrap() * 32;
        data[a..a + 2].copy_from_slice(&species.to_le_bytes());
        data[a + 4..a + 8].copy_from_slice(&ot.to_le_bytes());
        let sum = data.chunks_exact(2).fold(0u16, |s, w| s.wrapping_add(u16::from_le_bytes([w[0], w[1]])));
        crate::routes::crypt(&mut data, sum as u32);
        let mut b = pid.to_le_bytes().to_vec();
        b.extend([0, 0]);
        b.extend(sum.to_le_bytes());
        b.extend(data);
        b
    }

    #[test]
    fn finds_the_players_shiny_among_three() {
        let player = 0x1234_5678;
        // PID whose halves XOR with the IDs to under 8: shiny.
        let shiny_pid = (0x1234u32 ^ 0x5678 ^ 0x0003) << 16 | 0x0003;
        let mut ram = vec![0u8; 0x1000];
        for (k, (pid, sp, ot)) in [(0xDEAD_BEEF, 152, player), (shiny_pid, 155, player), (shiny_pid ^ 0x100, 158, 0x1111_2222)].into_iter().enumerate() {
            let at = 0x100 + k * 0x200;
            ram[at..at + 0x88].copy_from_slice(&pk4(pid, sp, ot));
        }
        let mut found = Vec::new();
        scan_nds(&ram, player, 493, &mut found);
        assert_eq!(found.iter().map(|(_, m)| m.species).collect::<Vec<_>>(), [152, 155]);
        let shiny: Vec<u16> = found.iter().filter(|(_, m)| m.shiny).map(|(_, m)| m.species).collect();
        assert_eq!(shiny, [155]);
    }

    #[test]
    fn party_alerts_only_new_shinies_met_today() {
        let mon = |pid, shiny, met| PartyMon { species: 1, level: 5, hp: 1, max_hp: 1, shiny, egg: false, pid, moves: [0; 4], ot: 0, met };
        let today = met_days()[0];
        let mut w = GiftWatch::default();
        assert!(w.party(&[mon(1, true, today)]).is_empty(), "already in the party when the game started");
        assert!(w.party(&[mon(1, true, today), mon(2, true, [10, 1, 1])]).is_empty(), "out of the PC");
        assert_eq!(w.party(&[mon(1, true, today), mon(3, true, today)]).len(), 1);
        assert!(w.party(&[mon(1, true, today), mon(3, true, today)]).is_empty(), "only once");
    }
}
