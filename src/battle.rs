//! Battle reading: whether the game is in a battle, the other side's Pokémon, and
//! the two Pokémon facing each other; and the type matchups the battle panel shows.
//!
//! Gen 3 (FireRed / LeafGreen, Emerald): gMain.inBattle, gEnemyParty, gBattleTypeFlags
//! and gBattleMons sit at fixed addresses (checked on FireRed).
//!
//! Gen 4 (Platinum, HeartGold / SoulSilver and DS hacks built on them): the battle
//! code is an overlay the game loads only for battles (16 in Platinum, 12 in HGSS),
//! so the table of loaded overlays says whether a battle is on. The table is found
//! once by its shape: pairs of (overlay id, 1) after two empty words. The battle's
//! parties and battlers live on the heap, so they are found by their contents: a
//! party (capacity 6, count, Pokémon with a good checksum) that holds none of the
//! player's Pokémon, and battlers (0xC0 bytes each: species, moves at +0xC, stat
//! stages at +0x18, types at +0x24, level at +0x34, HP / max HP at +0x4C / +0x50)
//! that match a party Pokémon's species, moves and level.
//!
//! Gen 5 isn't read: its overlay table has another shape and hasn't been mapped yet.

use crate::config::Game;
use crate::retro::Core;
use crate::routes::PartyMon;
use std::collections::HashSet;

/// Types in Lantern's order (the same as bank_ui::TYPES).
pub const NORMAL: u8 = 0;
pub const FAIRY: u8 = 17;
const GHOST: usize = 7;
const STEEL: usize = 8;
const DARK: usize = 16;

/// One Pokémon out on the field.
#[derive(Clone, Debug)]
pub struct Fighter {
    pub species: u16,
    pub level: u8,
    pub hp: u16,
    pub max_hp: u16,
    /// Lantern's type order; the second equals the first for single-typed Pokémon.
    pub types: (u8, u8),
    pub moves: [u16; 4],
}

#[derive(Clone, Debug)]
pub struct Battle {
    pub wild: bool,
    /// The other side's party.
    pub foes: Vec<PartyMon>,
    /// Your Pokémon out front, when the game says which.
    pub mine: Option<Fighter>,
    /// Theirs.
    pub foe: Option<Fighter>,
}

impl Battle {
    /// The wild Pokémon you met (the first of the other side), when it's a wild battle.
    pub fn wild_mon(&self) -> Option<&PartyMon> {
        self.foes.first().filter(|_| self.wild)
    }
}

#[derive(Clone, Copy)]
enum Kind {
    /// gMain (inBattle is bit 1 of +0x439), gEnemyParty, gBattleTypeFlags, gBattleMons.
    Gen3 { main: u32, enemy: u32, flags: u32, mons: u32 },
    /// The battle overlay's number (none known for Diamond / Pearl: the battle's party
    /// list alone says a battle is on).
    Gen4 { battle_overlay: Option<u32> },
    /// Black / White and Black 2 / White 2: the battle's party list, only there in battle.
    Gen5,
    /// 3DS: the wild or trainer Pokémon facing you, stored data only (no HP). Its heap
    /// block (0x30 bytes before) is marked in use ("DU") during the battle and free ("FR")
    /// after, while the data itself can stay.
    Ctr { foe: u32 },
    None,
}

#[derive(Clone)]
pub struct Reader {
    kind: Kind,
    pub gen: u8,
    overlays: Option<u32>,
    last_search: Option<std::time::Instant>,
    /// Gen 4: where the battlers were last found (re-checked every read).
    battlers: Option<u32>,
}

const HEAP: std::ops::Range<u32> = 0x0220_0000..0x0240_0000;

impl Reader {
    pub fn new(game: &Game, version: Option<&'static str>) -> Reader {
        let base = version.or_else(|| crate::routes::base_version(game).filter(|_| matches!(game.system.as_str(), "nds" | "3ds")));
        let kind = match (version, base) {
            (Some("firered" | "leafgreen"), _) => Kind::Gen3 { main: 0x0300_30F0, enemy: 0x0202_402C, flags: 0x0202_2B4C, mons: 0x0202_3BE4 },
            (Some("emerald"), _) => Kind::Gen3 { main: 0x0300_22C0, enemy: 0x0202_4744, flags: 0x0202_2FEC, mons: 0x0202_4084 },
            (_, Some("platinum")) => Kind::Gen4 { battle_overlay: Some(16) },
            (_, Some("heartgold" | "soulsilver")) => Kind::Gen4 { battle_overlay: Some(12) },
            (_, Some("diamond" | "pearl")) => Kind::Gen4 { battle_overlay: None },
            (_, Some("black" | "white" | "black-2" | "white-2")) => Kind::Gen5,
            (_, Some("x" | "y")) => Kind::Ctr { foe: 0x0880_5614 },
            (_, Some("omega-ruby" | "alpha-sapphire")) => Kind::Ctr { foe: 0x0880_5638 },
            (_, Some("sun" | "moon")) => Kind::Ctr { foe: 0x3002_F7B8 },
            (_, Some("ultra-sun" | "ultra-moon")) => Kind::Ctr { foe: 0x3002_F9A0 },
            _ => Kind::None,
        };
        let gen = match base.and_then(crate::official::game) {
            Some(g) => g.gen,
            None if game.system == "gba" => 3,
            None => 6,
        };
        Reader { kind, gen, overlays: None, last_search: None, battlers: None }
    }

    /// Whether Lantern can read battles in this game.
    pub fn supported(&self) -> bool {
        !matches!(self.kind, Kind::None)
    }

    /// The battle going on now, if any. `party` is the player's, as last read.
    pub fn read(&mut self, core: &mut Core, party: &[PartyMon]) -> Option<Battle> {
        match self.kind {
            Kind::Gen3 { main, enemy, flags, mons } => {
                let mut b = [0u8; 1];
                if !core.read_mem(main + 0x439, &mut b) || b[0] & 2 == 0 {
                    return None;
                }
                let f = core.read_u32(flags)?;
                let foes = crate::routes::read_gen3_party_n(core, enemy, 6);
                if foes.is_empty() {
                    return None;
                }
                let mut raw = [0u8; 0x58 * 2];
                let (mut mine, mut foe) = (None, None);
                if core.read_mem(mons, &mut raw) {
                    let f = |b: &[u8]| Fighter {
                        species: crate::bank::dex::dex().gen3_national(u16le(b, 0)).unwrap_or(0),
                        moves: [u16le(b, 0xC), u16le(b, 0xE), u16le(b, 0x10), u16le(b, 0x12)],
                        types: (game_type(b[0x21], 3), game_type(b[0x22], 3)),
                        hp: u16le(b, 0x28),
                        level: b[0x2A],
                        max_hp: u16le(b, 0x2C),
                    };
                    let (m, o) = (f(&raw[..0x58]), f(&raw[0x58..]));
                    // Trust them only when they agree with the parties (and so the addresses are right).
                    if party.iter().any(|p| p.species == m.species && p.level == m.level) {
                        mine = Some(m);
                    }
                    if foes.iter().any(|p| p.species == o.species && p.level == o.level) {
                        foe = Some(o);
                    }
                }
                Some(Battle { wild: f & (1 << 3) == 0, foes, mine, foe })
            }
            Kind::Gen4 { battle_overlay } => {
                if let Some(id) = battle_overlay {
                    let table = self.overlay_table(core)?;
                    let mut t = [0u8; 64];
                    if !core.read_mem(table, &mut t) {
                        return None;
                    }
                    if !t.chunks_exact(8).any(|p| u32le(p, 0) == id && u32le(p, 4) == 1) {
                        self.battlers = None;
                        return None;
                    }
                }
                let heap = read_heap(core)?;
                self.read_gen4(&heap, party, 236)
            }
            Kind::Gen5 => {
                let heap = read_heap(core)?;
                self.read_gen4(&heap, party, 220)
            }
            Kind::Ctr { foe } => {
                let mut b = [0u8; 0x30 + 0xE8];
                if !core.read_mem(foe - 0x30, &mut b) || b[..2] != *b"DU" {
                    return None;
                }
                let m = crate::routes::decode_pk67(&b[0x30..], 1025)?;
                let foes = vec![m];
                Some(Battle { wild: wild_by_ot(&foes, party), foes, mine: None, foe: None })
            }
            Kind::None => None,
        }
    }

    /// Gen 4: finds the loaded-overlay table (once; retried every few seconds until found).
    fn overlay_table(&mut self, core: &mut Core) -> Option<u32> {
        if self.overlays.is_some() {
            return self.overlays;
        }
        if self.last_search.is_some_and(|t| t.elapsed().as_secs() < 3) {
            return None;
        }
        self.last_search = Some(std::time::Instant::now());
        let start = 0x0210_0000u32;
        let mut ram = vec![0u8; 0x10_0000];
        if !core.read_mem(start, &mut ram) {
            return None;
        }
        self.overlays = find_overlay_table(&ram).map(|o| start + o as u32);
        self.overlays
    }

    /// Gen 4 and 5 (`size`: a party Pokémon's bytes, 236 / 220).
    fn read_gen4(&mut self, heap: &[u8], party: &[PartyMon], size: usize) -> Option<Battle> {
        let mine: HashSet<u32> = party.iter().map(|m| m.pid).collect();
        let addr = |o: usize| HEAP.start + o as u32;
        // Parties on the heap, by address.
        let mut parties = std::collections::HashMap::new();
        for o in (0..heap.len().saturating_sub(8 + size)).step_by(4) {
            if u32le(heap, o) != 6 {
                continue;
            }
            let n = u32le(heap, o + 4) as usize;
            if n == 0 || n > 6 || o + 8 + n * size > heap.len() {
                continue;
            }
            let mons: Vec<PartyMon> = (0..n).filter_map(|k| crate::routes::decode_pk45(&heap[o + 8 + k * size..o + 8 + (k + 1) * size], 2047)).collect();
            if mons.len() == n {
                parties.insert(addr(o), mons);
            }
        }
        // The battle's party list: [the player's, the other side's, …]. The battle keeps
        // two (its setup and its own copy); the one with less HP left is the live one.
        let mut best: Option<(Vec<PartyMon>, Option<u32>)> = None;
        for o in (4..heap.len() - 8).step_by(4) {
            let (a, b) = (u32le(heap, o), u32le(heap, o + 4));
            let (Some(pa), Some(pb)) = (parties.get(&a), parties.get(&b)) else { continue };
            if !pa.iter().any(|m| mine.contains(&m.pid)) || pb.iter().any(|m| mine.contains(&m.pid)) {
                continue;
            }
            let kind = Some(u32le(heap, o - 4)).filter(|v| *v <= 0xFFFF);
            let hp = |p: &[PartyMon]| p.iter().map(|m| m.hp as u32).sum::<u32>();
            match &mut best {
                Some((f, k)) => {
                    if hp(pb) < hp(f) {
                        *f = pb.clone();
                    }
                    *k = k.or(kind);
                }
                None => best = Some((pb.clone(), kind)),
            }
        }
        let (foes, kind) = best?;
        let wild = if size == 236 {
            // Battle type: bit 0 is "trainer battle".
            kind.map(|k| k & 1 == 0).unwrap_or(true)
        } else {
            wild_by_ot(&foes, party)
        };
        // Gen 5's battlers aren't laid out like Gen 4's; the parties alone are read.
        let (mine_f, foe_f) = if size == 236 { self.battlers(heap, party, &foes) } else { (None, None) };
        Some(Battle { wild, foes, mine: mine_f, foe: foe_f })
    }

    /// Gen 4 battlers 0 (yours) and 1 (theirs).
    fn battlers(&mut self, heap: &[u8], party: &[PartyMon], foes: &[PartyMon]) -> (Option<Fighter>, Option<Fighter>) {
        const SIZE: usize = 0xC0;
        let read = |o: usize| -> Option<Fighter> {
            let b = heap.get(o..o + SIZE)?;
            if b[0x18..0x20].iter().any(|s| *s > 12) {
                return None;
            }
            Some(Fighter {
                species: u16le(b, 0),
                moves: [u16le(b, 0xC), u16le(b, 0xE), u16le(b, 0x10), u16le(b, 0x12)],
                types: (game_type(b[0x24], 4), game_type(b[0x25], 4)),
                level: b[0x34],
                hp: u16le(b, 0x4C),
                max_hp: u16le(b, 0x50),
            })
        };
        let matches = |f: &Fighter, ps: &[PartyMon]| ps.iter().any(|p| p.species == f.species && p.moves == f.moves && p.level == f.level);
        let at = |o: usize| (read(o).filter(|f| matches(f, party)), read(o + SIZE).filter(|f| matches(f, foes)));
        if let Some(a) = self.battlers {
            let r = at((a - HEAP.start) as usize);
            if r.0.is_some() && r.1.is_some() {
                return r;
            }
        }
        // Search: a party Pokémon's species followed by its four moves.
        for p in party {
            let mut pat = Vec::with_capacity(16);
            pat.extend(p.species.to_le_bytes());
            for o in (0..heap.len().saturating_sub(2 * SIZE)).step_by(2) {
                if heap[o..o + 2] != pat[..2] || heap[o + 0xC..o + 0x14] != moves_bytes(&p.moves) {
                    continue;
                }
                let r = at(o);
                if r.0.is_some() && r.1.is_some() {
                    self.battlers = Some(HEAP.start + o as u32);
                    return r;
                }
            }
        }
        (None, None)
    }
}

/// The heap where Gen 4 / 5 keep the battle (main RAM's upper half).
fn read_heap(core: &mut Core) -> Option<Vec<u8>> {
    let mut heap = vec![0u8; (HEAP.end - HEAP.start) as usize];
    core.read_mem(HEAP.start, &mut heap).then_some(heap)
}

/// A wild Pokémon carries the player's trainer IDs; a trainer's carry the trainer's.
fn wild_by_ot(foes: &[PartyMon], party: &[PartyMon]) -> bool {
    foes.first().is_some_and(|f| party.iter().any(|m| m.ot == f.ot))
}

fn moves_bytes(m: &[u16; 4]) -> [u8; 8] {
    let mut b = [0u8; 8];
    for (i, v) in m.iter().enumerate() {
        b[i * 2..i * 2 + 2].copy_from_slice(&v.to_le_bytes());
    }
    b
}

/// Gen 4's loaded-overlay table: two empty words, then (id, 1) pairs.
fn find_overlay_table(ram: &[u8]) -> Option<usize> {
    (8..ram.len().saturating_sub(32)).step_by(4).find(|&o| {
        u32le(ram, o - 8) == 0
            && u32le(ram, o - 4) == 0
            && (0..3).all(|k| (1..400).contains(&u32le(ram, o + k * 8)) && u32le(ram, o + k * 8 + 4) == 1)
    })
}

fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// A type byte from Gen 3 / 4 memory (which has "???" at 9) in Lantern's order.
fn game_type(t: u8, gen: u8) -> u8 {
    match t {
        _ if gen >= 5 => t.min(FAIRY),
        0..=8 => t,
        9 => NORMAL,
        _ => (t - 1).min(FAIRY),
    }
}

// ---- type matchups -------------------------------------------------------------

/// Attacking type × defending type, ×2 (0 immune, 1 = ½, 2 = 1, 4 = 2), Gen 6+.
const CHART: [[u8; 18]; 18] = {
    let mut c = [[2u8; 18]; 18];
    // (attacker, [(defender, value)])
    const S: u8 = 4; // super effective
    const R: u8 = 1; // resisted
    const I: u8 = 0; // no effect
    let rows: [(usize, &[(usize, u8)]); 18] = [
        (0, &[(5, R), (7, I), (8, R)]),
        (1, &[(0, S), (2, R), (3, R), (5, S), (6, R), (7, I), (8, S), (13, R), (14, S), (16, S), (17, R)]),
        (2, &[(1, S), (5, R), (6, S), (8, R), (11, S), (12, R)]),
        (3, &[(3, R), (4, R), (5, R), (7, R), (8, I), (11, S), (17, S)]),
        (4, &[(2, I), (3, S), (5, S), (6, R), (8, S), (9, S), (11, R), (12, S)]),
        (5, &[(1, R), (2, S), (4, R), (6, S), (8, R), (9, S), (14, S)]),
        (6, &[(1, R), (2, R), (3, R), (7, R), (8, R), (9, R), (11, S), (13, S), (16, S), (17, R)]),
        (7, &[(0, I), (7, S), (13, S), (16, R)]),
        (8, &[(5, S), (8, R), (9, R), (10, R), (12, R), (14, S), (17, S)]),
        (9, &[(5, R), (6, S), (8, S), (9, R), (10, R), (11, S), (14, S), (15, R)]),
        (10, &[(4, S), (5, S), (9, S), (10, R), (11, R), (15, R)]),
        (11, &[(2, R), (3, R), (4, S), (5, S), (6, R), (8, R), (9, R), (10, S), (11, R), (15, R)]),
        (12, &[(2, S), (4, I), (10, S), (11, R), (12, R), (15, R)]),
        (13, &[(1, S), (3, S), (8, R), (13, R), (16, I)]),
        (14, &[(2, S), (4, S), (8, R), (9, R), (10, R), (11, S), (14, R), (15, S)]),
        (15, &[(8, R), (15, S), (17, I)]),
        (16, &[(1, R), (7, S), (13, S), (16, R), (17, R)]),
        (17, &[(1, S), (3, R), (8, R), (9, R), (15, S), (16, S)]),
    ];
    let mut i = 0;
    while i < 18 {
        let (a, list) = rows[i];
        let mut j = 0;
        while j < list.len() {
            c[a][list[j].0] = list[j].1;
            j += 1;
        }
        i += 1;
    }
    c
};

/// How hard a move of type `atk` hits a Pokémon of `def` types, in quarters
/// (0 immune, 1 = ¼, 2 = ½, 4 = ×1, 8 = ×2, 16 = ×4).
pub fn effect(atk: u8, def: (u8, u8), gen: u8) -> u32 {
    let one = |d: u8| -> u32 {
        let (a, d) = (atk as usize % 18, d as usize % 18);
        // Before Gen 6 Steel also resisted Ghost and Dark.
        if gen < 6 && d == STEEL && (a == GHOST || a == DARK) {
            return 1;
        }
        CHART[a][d] as u32
    };
    let a = one(def.0);
    if def.1 == def.0 {
        a * 2
    } else {
        a * one(def.1)
    }
}

/// "×2", "×½", "no effect"…
pub fn effect_label(q: u32) -> &'static str {
    match q {
        0 => "no effect",
        1 => "×¼",
        2 => "×½",
        4 => "×1",
        8 => "×2",
        _ => "×4",
    }
}

/// A species' types for this generation: Fairy didn't exist before Gen 6 (those
/// Pokémon were Normal, or just their other type).
pub fn species_types(species: u16, gen: u8) -> Option<(u8, u8)> {
    let (a, b) = crate::bank::convert::types(species)?;
    Some(fix_fairy((a, b), gen))
}

fn fix_fairy((a, b): (u8, u8), gen: u8) -> (u8, u8) {
    if gen >= 6 {
        return (a, b);
    }
    match (a == FAIRY, b == FAIRY) {
        (true, true) => (NORMAL, NORMAL),
        (true, false) => (if b == 2 { NORMAL } else { b }, b), // Togekiss: Normal / Flying
        (false, true) => (a, a),
        _ => (a, b),
    }
}

/// Move data: (type, power, class) where class is b'p', b's' or b'-' (status).
pub fn move_info(id: u16, gen: u8) -> Option<(u8, u16, u8)> {
    use std::sync::OnceLock;
    static T: OnceLock<std::collections::HashMap<u16, (u8, u16, u8)>> = OnceLock::new();
    let t = T.get_or_init(|| {
        include_str!("../data/move_info.tsv")
            .lines()
            .filter_map(|l| {
                let mut c = l.split('\t');
                let id = c.next()?.parse().ok()?;
                let ty = c.next()?.parse().ok()?;
                let pow = c.next()?.parse().ok()?;
                let class = *c.next()?.as_bytes().first()?;
                Some((id, (ty, pow, class)))
            })
            .collect()
    });
    let (ty, pow, class) = *t.get(&id)?;
    // Charm, Sweet Kiss and Moonlight were Normal before Gen 6.
    let ty = if gen < 6 && ty == FAIRY { NORMAL } else { ty };
    Some((ty, pow, class))
}

/// The first species of a Pokémon's evolution line, and whether it's legendary or mythical.
pub fn family(species: u16) -> (u16, bool) {
    use std::sync::OnceLock;
    static T: OnceLock<std::collections::HashMap<u16, (u16, bool)>> = OnceLock::new();
    let t = T.get_or_init(|| {
        include_str!("../data/families.tsv")
            .lines()
            .filter_map(|l| {
                let mut c = l.split('\t');
                Some((c.next()?.parse().ok()?, (c.next()?.parse().ok()?, c.next()? == "1")))
            })
            .collect()
    });
    t.get(&species).copied().unwrap_or((species, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matchups() {
        // Electric on Water / Flying (Gyarados): ×4.
        assert_eq!(effect(12, (10, 2), 4), 16);
        // Ground on Flying: immune.
        assert_eq!(effect(4, (2, 2), 4), 0);
        // Ghost on Steel: ½ before Gen 6, ×1 after.
        assert_eq!(effect(7, (8, 8), 4), 2);
        assert_eq!(effect(7, (8, 8), 6), 4);
        // Grass on Fire / Flying (Charizard): ¼.
        assert_eq!(effect(11, (9, 2), 3), 1);
        // Fighting on Fairy, Dragon on Fairy.
        assert_eq!(effect(1, (17, 17), 6), 2);
        assert_eq!(effect(15, (17, 17), 6), 0);
    }

    #[test]
    fn fairy_before_gen6() {
        assert_eq!(species_types(35, 4), Some((NORMAL, NORMAL))); // Clefairy
        assert_eq!(species_types(183, 4), Some((10, 10))); // Marill: Water
        assert_eq!(species_types(468, 4), Some((NORMAL, 2))); // Togekiss: Normal / Flying
        assert_eq!(move_info(204, 4).map(|m| m.0), Some(NORMAL)); // Charm
    }

    #[test]
    fn families() {
        assert_eq!(family(26), (172, false)); // Raichu → Pichu
        assert_eq!(family(150), (150, true));
    }

    #[test]
    fn overlay_table_shape() {
        let mut ram = vec![0u8; 256];
        for (k, id) in [5u32, 6, 7, 24].iter().enumerate() {
            ram[64 + k * 8..68 + k * 8].copy_from_slice(&id.to_le_bytes());
            ram[68 + k * 8..72 + k * 8].copy_from_slice(&1u32.to_le_bytes());
        }
        assert_eq!(find_overlay_table(&ram), Some(64));
    }
}
