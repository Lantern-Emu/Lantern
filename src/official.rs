//! Official game facts that never change, in one place: the games (with their ROM
//! codes, generation and sister game), generations, natures, types and stat names.
//! Plain `const` tables, so nothing is read or parsed at start-up. The larger tables
//! (species, moves, items, abilities, encounters) live in `data/*.tsv`.

// ---- games ----------------------------------------------------------------------

/// One official main-series game.
pub struct Game {
    /// PokeAPI's version identifier ("firered", "black-2"), as encounters.tsv uses.
    pub id: &'static str,
    /// The name the games print ("FireRed", "Black 2").
    pub name: &'static str,
    pub gen: u8,
    /// Lantern's system name: "gb", "gbc", "gba", "nds", "3ds" or "switch".
    pub system: &'static str,
    /// The 3-letter game code in the ROM header (GBA 0xAC, DS 0x0C, 3DS product code
    /// "CTR-P-EKJA"; region letter left off). Empty for games Lantern doesn't identify by header.
    pub code: &'static [u8],
    /// The id of the game it was released alongside ("" for third versions).
    pub sister: &'static str,
    /// This game's bit in Wonder Card compatibility (Gen 4–7), else 0.
    pub gift_bit: u16,
    /// Its colour on tabs and badges.
    pub color: (u8, u8, u8),
}

const fn g(
    id: &'static str,
    name: &'static str,
    gen: u8,
    system: &'static str,
    code: &'static [u8],
    sister: &'static str,
    gift_bit: u16,
    color: (u8, u8, u8),
) -> Game {
    Game { id, name, gen, system, code, sister, gift_bit, color }
}

/// Every main-series game, in release order.
pub const GAMES: &[Game] = &[
    g("red", "Red", 1, "gb", b"", "blue", 0, (220, 60, 50)),
    g("green", "Green", 1, "gb", b"", "", 0, (80, 180, 90)),
    g("blue", "Blue", 1, "gb", b"", "red", 0, (70, 120, 230)),
    g("yellow", "Yellow", 1, "gb", b"", "", 0, (240, 210, 60)),
    g("gold", "Gold", 2, "gbc", b"", "silver", 0, (215, 175, 60)),
    g("silver", "Silver", 2, "gbc", b"", "gold", 0, (180, 185, 200)),
    g("crystal", "Crystal", 2, "gbc", b"", "", 0, (90, 200, 220)),
    g("ruby", "Ruby", 3, "gba", b"AXV", "sapphire", 0, (200, 40, 70)),
    g("sapphire", "Sapphire", 3, "gba", b"AXP", "ruby", 0, (50, 90, 200)),
    g("firered", "FireRed", 3, "gba", b"BPR", "leafgreen", 0, (230, 80, 50)),
    g("leafgreen", "LeafGreen", 3, "gba", b"BPG", "firered", 0, (90, 190, 80)),
    g("emerald", "Emerald", 3, "gba", b"BPE", "", 0, (40, 170, 110)),
    g("diamond", "Diamond", 4, "nds", b"ADA", "pearl", 1 << 10, (120, 170, 240)),
    g("pearl", "Pearl", 4, "nds", b"APA", "diamond", 1 << 11, (230, 150, 190)),
    g("platinum", "Platinum", 4, "nds", b"CPU", "", 1 << 12, (150, 150, 165)),
    g("heartgold", "HeartGold", 4, "nds", b"IPK", "soulsilver", 1 << 7, (215, 175, 60)),
    g("soulsilver", "SoulSilver", 4, "nds", b"IPG", "heartgold", 1 << 8, (180, 185, 200)),
    g("black", "Black", 5, "nds", b"IRB", "white", 2, (90, 92, 105)),
    g("white", "White", 5, "nds", b"IRA", "black", 1, (220, 220, 225)),
    g("black-2", "Black 2", 5, "nds", b"IRE", "white-2", 8, (90, 92, 105)),
    g("white-2", "White 2", 5, "nds", b"IRD", "black-2", 4, (220, 220, 225)),
    g("x", "X", 6, "3ds", b"EKJ", "y", 1, (40, 110, 200)),
    g("y", "Y", 6, "3ds", b"EK2", "x", 2, (210, 50, 70)),
    g("omega-ruby", "Omega Ruby", 6, "3ds", b"ECR", "alpha-sapphire", 8, (200, 40, 70)),
    g("alpha-sapphire", "Alpha Sapphire", 6, "3ds", b"ECL", "omega-ruby", 4, (50, 90, 200)),
    g("sun", "Sun", 7, "3ds", b"BND", "moon", 1, (245, 150, 50)),
    g("moon", "Moon", 7, "3ds", b"BNE", "sun", 2, (120, 90, 200)),
    g("ultra-sun", "Ultra Sun", 7, "3ds", b"A2A", "ultra-moon", 4, (245, 150, 50)),
    g("ultra-moon", "Ultra Moon", 7, "3ds", b"A2B", "ultra-sun", 8, (120, 90, 200)),
    g("lets-go-pikachu", "Let's Go, Pikachu!", 7, "switch", b"", "lets-go-eevee", 0, (240, 210, 60)),
    g("lets-go-eevee", "Let's Go, Eevee!", 7, "switch", b"", "lets-go-pikachu", 0, (190, 140, 90)),
    g("sword", "Sword", 8, "switch", b"", "shield", 0, (60, 160, 230)),
    g("shield", "Shield", 8, "switch", b"", "sword", 0, (210, 50, 110)),
    g("brilliant-diamond", "Brilliant Diamond", 8, "switch", b"", "shining-pearl", 0, (120, 170, 240)),
    g("shining-pearl", "Shining Pearl", 8, "switch", b"", "brilliant-diamond", 0, (230, 150, 190)),
    g("legends-arceus", "Legends: Arceus", 8, "switch", b"", "", 0, (200, 180, 120)),
    g("scarlet", "Scarlet", 9, "switch", b"", "violet", 0, (230, 70, 50)),
    g("violet", "Violet", 9, "switch", b"", "scarlet", 0, (140, 70, 200)),
    g("legends-za", "Legends: Z-A", 9, "switch", b"", "", 0, (90, 200, 120)),
];

/// A game by its PokeAPI id ("black-2").
pub fn game(id: &str) -> Option<&'static Game> {
    GAMES.iter().find(|g| g.id == id)
}

/// A game by the name the games print ("Black 2").
pub fn game_named(name: &str) -> Option<&'static Game> {
    GAMES.iter().find(|g| g.name == name)
}

/// The official game with this ROM header code on this system.
pub fn game_by_code(system: &str, code: &[u8]) -> Option<&'static Game> {
    GAMES.iter().find(|g| g.system == system && !g.code.is_empty() && g.code == code)
}

/// Where a game falls in release order (for sorting).
pub fn release_order(id: &str) -> Option<usize> {
    GAMES.iter().position(|g| g.id == id)
}

// ---- generations ----------------------------------------------------------------

/// Each generation's last National Dex number and home region (Gen 1 first).
pub const GENERATIONS: [(u16, &str); 9] = [
    (151, "Kanto"),
    (251, "Johto"),
    (386, "Hoenn"),
    (493, "Sinnoh"),
    (649, "Unova"),
    (721, "Kalos"),
    (809, "Alola"),
    (905, "Galar"),
    (1025, "Paldea"),
];

/// The highest National Dex number.
pub const DEX_MAX: u16 = GENERATIONS[GENERATIONS.len() - 1].0;

/// The generation a species was introduced in (1–9), None outside the National Dex.
pub fn generation_of(national: u16) -> Option<u8> {
    (national >= 1).then(|| GENERATIONS.iter().position(|&(last, _)| national <= last).map(|g| g as u8 + 1)).flatten()
}

// ---- natures --------------------------------------------------------------------

/// Natures in the games' own order (PID % 25, and the nature byte of later saves).
pub const NATURES: [&str; 25] = [
    "Hardy", "Lonely", "Brave", "Adamant", "Naughty", "Bold", "Docile", "Relaxed", "Impish", "Lax",
    "Timid", "Hasty", "Serious", "Jolly", "Naive", "Modest", "Mild", "Quiet", "Bashful", "Rash",
    "Calm", "Gentle", "Sassy", "Careful", "Quirky",
];

/// What a nature does: (the stat it raises, the stat it lowers), as indexes into the
/// usual HP Atk Def SpA SpD Spe order. None for the five neutral natures (Hardy,
/// Docile, Serious, Bashful, Quirky) and for names it doesn't know.
pub fn nature_effect(nature: &str) -> Option<(usize, usize)> {
    let n = NATURES.iter().position(|x| x.eq_ignore_ascii_case(nature.trim()))?;
    // Natures run up-stat by down-stat over Atk, Def, Spe, SpA, SpD.
    const STAT: [usize; 5] = [1, 2, 5, 3, 4];
    let (up, down) = (n / 5, n % 5);
    (up != down).then(|| (STAT[up], STAT[down]))
}

// ---- types and stats ------------------------------------------------------------

/// Pokémon types in the games' own order (the type bytes of the species tables).
pub const TYPES: [&str; 18] = [
    "Normal", "Fighting", "Flying", "Poison", "Ground", "Rock", "Bug", "Ghost", "Steel", "Fire", "Water", "Grass", "Electric", "Psychic", "Ice",
    "Dragon", "Dark", "Fairy",
];

/// Badge colours for the types (same order as TYPES): Lantern's own badges.
pub const TYPE_COLORS: [(u8, u8, u8); 18] = [
    (168, 167, 122), (194, 46, 40), (169, 143, 243), (163, 62, 161), (226, 191, 101), (182, 161, 54),
    (166, 185, 26), (115, 87, 151), (183, 183, 206), (238, 129, 48), (99, 144, 240), (122, 199, 76),
    (247, 208, 44), (249, 85, 135), (150, 217, 214), (111, 53, 252), (112, 87, 70), (214, 133, 173),
];

/// Stat names in the usual order, as the games print them.
pub const STAT_NAMES: [&str; 6] = ["HP", "Attack", "Defense", "Sp. Atk", "Sp. Def", "Speed"];

/// The same, short enough for a stat bar.
pub const STAT_SHORT: [&str; 6] = ["HP", "Atk", "Def", "Sp. Atk", "Sp. Def", "Speed"];

/// Base stats changed after Gen 7 (HP Atk Def Sp. Atk Sp. Def Speed), for checking
/// games against: Aegislash's Shield Forme in Gen 8, Cresselia in Gen 9.
pub const LATER_STATS: &[(u16, [u8; 6])] = &[(681, [60, 50, 140, 50, 140, 60]), (488, [120, 70, 110, 75, 120, 85])];

/// Names in official games' species tables that aren't species: eggs, placeholders
/// and Black 2 / White 2's Pokéstar Studios props (which their hacks keep).
pub const NOT_SPECIES: &[&str] = &[
    "Egg", "Bad Egg", "Missingno", "Ufo", "Ufo 2", "Brycen-Man", "MT", "MT2", "Transport", "Giant ♀", "Giant ♀ 2", "Humanoid", "Monster",
    "F-00", "F-002", "Spirit", "White Door", "Black Door", "Black Belt", "Prop U1", "Prop U2", "Prop H1", "Prop M1", "Prop M2", "Prop T1",
    "Prop O1", "Prop O2", "Prop C1", "Prop C2", "Prop G1", "Prop W1", "Prop W2", "Prop R1", "Prop R2", "Prop K1",
];

/// Growth rates by PokeAPI id (species.tsv column 3); 0 is unused.
pub const GROWTH: [&str; 7] = ["", "Slow", "Medium Fast", "Fast", "Medium Slow", "Erratic", "Fluctuating"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sisters_point_both_ways() {
        for g in GAMES {
            if !g.sister.is_empty() {
                assert_eq!(game(g.sister).map(|s| s.sister), Some(g.id), "{} ↔ {}", g.id, g.sister);
            }
        }
    }

    #[test]
    fn codes_are_unique() {
        for (i, a) in GAMES.iter().enumerate() {
            assert!(GAMES[i + 1..].iter().all(|b| a.code.is_empty() || a.code != b.code), "{}", a.id);
        }
    }

    #[test]
    fn lookups() {
        assert_eq!(game_by_code("gba", b"BPR").map(|g| g.id), Some("firered"));
        assert_eq!(game_named("Black 2").map(|g| g.gen), Some(5));
        assert_eq!(generation_of(151), Some(1));
        assert_eq!(generation_of(152), Some(2));
        assert_eq!(generation_of(1025), Some(9));
        assert_eq!(generation_of(0), None);
        assert_eq!(generation_of(1026), None);
        assert_eq!(nature_effect("Adamant"), Some((1, 3)));
    }
}
