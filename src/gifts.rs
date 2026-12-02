//! Event gifts (Mystery Gift / Wonder Cards) for the DS games: the official cards from
//! PKHeX's event database (data/gifts, GPL-3.0) plus any card files in ~/Games/Lantern/Gifts,
//! sent into a save so the game's deliveryman hands them over, exactly as the real
//! distributions did. Every write is backed up and checked.

use crate::bank::dex::dex;
use crate::config::{expand, write_atomic, Game};
use std::path::{Path, PathBuf};

static WC4: &[u8] = include_bytes!("../data/gifts/wc4.bin");
static PGF: &[u8] = include_bytes!("../data/gifts/pgf.bin");
static WC6: &[u8] = include_bytes!("../data/gifts/wc6.bin");
static WC6FULL: &[u8] = include_bytes!("../data/gifts/wc6full.bin");
static WC7: &[u8] = include_bytes!("../data/gifts/wc7.bin");
static WC7FULL: &[u8] = include_bytes!("../data/gifts/wc7full.bin");

#[derive(Clone)]
pub struct Gift {
    pub title: String,
    /// "Pokémon · Darkrai", "Item · Liberty Pass", "Key event · Secret Key"
    pub what: String,
    pub gen: u8,
    pub bytes: Vec<u8>,
    pub card_id: u16,
    pub english: bool,
    /// "Event database" or the file's name
    pub source: String,
    /// Unlocks a special event (shown first)
    pub special: bool,
    /// What the card's Pokémon is like, for Pokémon and egg gifts.
    pub mon: Option<GiftMon>,
}

/// Whether a gift Pokémon will be shiny, as its card sets it.
#[derive(Clone, Copy, PartialEq)]
pub enum GiftShiny {
    Always,
    Never,
    /// The usual odds, rolled when it's received.
    Random,
    /// Gen 4 cards don't say: the game decides when it's received.
    Unknown,
}

/// The Pokémon a Wonder Card gives, read from the card.
#[derive(Clone)]
pub struct GiftMon {
    pub national: Option<u16>,
    pub species: String,
    pub level: Option<u8>,
    pub shiny: GiftShiny,
    pub egg: bool,
    /// Original trainer and ID; None when the card gives it the receiving player's.
    pub ot: Option<(String, u16)>,
    pub item: Option<String>,
    /// None when it's rolled when received.
    pub nature: Option<String>,
    pub ball: Option<&'static str>,
    pub moves: Vec<String>,
}

const NATURES: [&str; 25] = [
    "Hardy", "Lonely", "Brave", "Adamant", "Naughty", "Bold", "Docile", "Relaxed", "Impish", "Lax", "Timid", "Hasty", "Serious", "Jolly", "Naive",
    "Modest", "Mild", "Quiet", "Bashful", "Rash", "Calm", "Gentle", "Sassy", "Careful", "Quirky",
];

fn ball_name(b: u8) -> Option<&'static str> {
    Some(match b {
        1 => "Master Ball",
        2 => "Ultra Ball",
        3 => "Great Ball",
        4 => "Poké Ball",
        5 => "Safari Ball",
        6 => "Net Ball",
        7 => "Dive Ball",
        8 => "Nest Ball",
        9 => "Repeat Ball",
        10 => "Timer Ball",
        11 => "Luxury Ball",
        12 => "Premier Ball",
        13 => "Dusk Ball",
        14 => "Heal Ball",
        15 => "Quick Ball",
        16 => "Cherish Ball",
        _ => return None,
    })
}

fn u16at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}

fn item_name(id: u16) -> Option<String> {
    (id != 0).then(|| dex().item4(id).unwrap_or_else(|| format!("Item #{id}")))
}

fn move_names(b: &[u8], at: usize) -> Vec<String> {
    (0..4).map(|k| u16at(b, at + 2 * k)).filter(|&m| m != 0).map(|m| dex().move_name(m)).collect()
}

fn species_mon(national: u16) -> (Option<u16>, String) {
    let d = dex();
    (d.species.contains_key(&national).then_some(national), d.name(national))
}

/// Gen 5 (PGF): shiny setting 0 never, 1 usual odds, 2 always.
fn pgf_mon(c: &[u8]) -> GiftMon {
    let (national, species) = species_mon(u16at(c, 0x1A));
    let ot = utf16(&c[0x4A..0x5A]);
    GiftMon {
        national,
        species,
        level: Some(c[0x5B]).filter(|l| *l > 0),
        shiny: match c[0x37] {
            2 => GiftShiny::Always,
            1 => GiftShiny::Random,
            _ => GiftShiny::Never,
        },
        egg: c[0x5C] != 0,
        ot: (!ot.is_empty()).then(|| (ot, u16at(c, 0x00))),
        item: item_name(u16at(c, 0x10)),
        nature: NATURES.get(c[0x34] as usize).map(|n| n.to_string()),
        ball: ball_name(c[0x0E]),
        moves: move_names(c, 0x12),
    }
}

/// Gen 6 / 7 (WC6 / WC7): shiny setting 0 fixed (by the card's own PID and IDs),
/// 1 usual odds, 2 always, 3 never.
fn wc_mon(c: &[u8]) -> GiftMon {
    let (national, species) = species_mon(u16at(c, 0x82));
    let ot = utf16(&c[0xB6..0xD0]);
    let (tid, sid) = (u16at(c, 0x68), u16at(c, 0x6A));
    let pid = u32::from_le_bytes([c[0xD4], c[0xD5], c[0xD6], c[0xD7]]);
    let fixed_shiny = (tid ^ sid ^ (pid >> 16) as u16 ^ pid as u16) < 16;
    GiftMon {
        national,
        species,
        level: Some(c[0xD0]).filter(|l| *l > 0),
        shiny: match c[0xA3] {
            0 if fixed_shiny => GiftShiny::Always,
            0 | 3 => GiftShiny::Never,
            2 => GiftShiny::Always,
            _ => GiftShiny::Random,
        },
        egg: c[0xD1] != 0,
        ot: (!ot.is_empty()).then(|| (ot, tid)),
        item: item_name(u16at(c, 0x78)),
        nature: NATURES.get(c[0xA0] as usize).map(|n| n.to_string()),
        ball: ball_name(c[0x76]),
        moves: move_names(c, 0x7A),
    }
}

/// Gen 4 (PCD): the card holds a whole Pokémon; its identity (and so shininess) is
/// rolled again when it's received, so that part isn't claimed.
fn pcd_mon(c: &[u8]) -> Option<GiftMon> {
    let gift = &c[8..8 + 236];
    let p = if u32::from_le_bytes([gift[0x64], gift[0x65], gift[0x66], gift[0x67]]) != 0 {
        crate::bank::convert::pk4_plain(gift)?
    } else {
        gift.to_vec()
    };
    let n = u16at(&p, 0x08);
    if n == 0 {
        return None;
    }
    let (national, species) = species_mon(n);
    let ot = g4_text(&p[0x68..0x78]);
    let exp = u32::from_le_bytes([p[0x10], p[0x11], p[0x12], p[0x13]]);
    let ivs = u32::from_le_bytes([p[0x38], p[0x39], p[0x3A], p[0x3B]]);
    Some(GiftMon {
        national,
        species,
        level: national.map(|n| dex().level(n, exp)),
        shiny: GiftShiny::Unknown,
        egg: ivs & (1 << 30) != 0,
        ot: (!ot.is_empty()).then(|| (ot, u16at(&p, 0x0C))),
        item: item_name(u16at(&p, 0x0A)),
        nature: None,
        ball: ball_name(p[0x83]),
        moves: move_names(&p, 0x28),
    })
}

/// Which gifts a game takes: (generation, the game's bit in the cards' compatibility).
pub fn target(g: &Game) -> Option<(u8, u16)> {
    if g.system == "3ds" {
        let t = match crate::routes::version_for(g)? {
            "x" => (6, 1),
            "y" => (6, 2),
            "alpha-sapphire" => (6, 4),
            "omega-ruby" => (6, 8),
            "sun" => (7, 1),
            "moon" => (7, 2),
            "ultra-sun" => (7, 4),
            "ultra-moon" => (7, 8),
            _ => return None,
        };
        // Gen 7 saves are re-signed when written; see gen67::GEN7_WRITABLE.
        return (t.0 == 6 || crate::bank::gen67::GEN7_WRITABLE).then_some(t);
    }
    if g.system != "nds" {
        return None;
    }
    let code = head(&expand(&g.path))?;
    Some(match &code[..] {
        b"ADA" => (4, 1 << 10),
        b"APA" => (4, 1 << 11),
        b"CPU" => (4, 1 << 12),
        b"IPK" => (4, 1 << 7),
        b"IPG" => (4, 1 << 8),
        b"IRA" => (5, 1),
        b"IRB" => (5, 2),
        b"IRD" => (5, 4),
        b"IRE" => (5, 8),
        _ => return None,
    })
}

fn head(p: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut h = [0u8; 16];
    std::fs::File::open(p).ok()?.read_exact(&mut h).ok()?;
    Some(h[12..15].to_vec())
}

fn g4_text(b: &[u8]) -> String {
    let mut s = String::new();
    for w in b.chunks_exact(2) {
        let c = u16::from_le_bytes([w[0], w[1]]);
        if c == 0xFFFF || c == 0 {
            break;
        }
        s.push_str(crate::romguide::gen4_char(c).unwrap_or("?"));
    }
    s
}

fn utf16(b: &[u8]) -> String {
    let v: Vec<u16> = b.chunks_exact(2).map(|w| u16::from_le_bytes([w[0], w[1]])).take_while(|&c| c != 0 && c != 0xFFFF).collect();
    String::from_utf16_lossy(&v)
}

fn english_like(s: &str) -> bool {
    !s.is_empty() && !s.contains('?') && s.chars().all(|c| c.is_ascii() || "’é…“”".contains(c)) && !s.contains("La ") && !s.contains("Der ") && !s.contains("Ecco") && !s.contains('¡')
}

fn describe_pcd(c: &[u8], source: String) -> Gift {
    let d = dex();
    let title = g4_text(&c[0x104..0x104 + 0x48]);
    let kind = c[0];
    let species = || {
        let gift = &c[8..8 + 236];
        let plain = if u32::from_le_bytes([gift[0x64], gift[0x65], gift[0x66], gift[0x67]]) != 0 {
            crate::bank::convert::pk4_plain(gift)
        } else {
            Some(gift.to_vec())
        };
        plain.map(|p| u16::from_le_bytes([p[8], p[9]])).filter(|s| *s > 0).map(|s| d.name(s)).unwrap_or_else(|| "?".into())
    };
    let item = u32::from_le_bytes([c[4], c[5], c[6], c[7]]) as u16;
    let (what, special) = match kind {
        1 => (format!("Pokémon · {}", species()), false),
        2 => (format!("Egg · {}", species()), false),
        7 => ("Egg · Manaphy".into(), false),
        3 => (format!("Item · {}", d.item4(item).unwrap_or_else(|| format!("#{item}"))), false),
        8 => ("Key event · Member Card (Darkrai on Newmoon Island)".into(), true),
        9 => ("Key event · Oak's Letter (Shaymin at Flower Paradise)".into(), true),
        10 => ("Key event · Azure Flute (Arceus)".into(), true),
        12 => ("Key event · Secret Key (Rotom's room)".into(), true),
        11 => ("Pokétch app".into(), false),
        14 => ("Pokéwalker course".into(), false),
        5 => ("Accessory / seal / backdrop".into(), false),
        _ => ("Gift".into(), false),
    };
    let mon = if matches!(kind, 1 | 2 | 7) { pcd_mon(c) } else { None };
    Gift { english: english_like(&title), title, what, gen: 4, bytes: c.to_vec(), card_id: u16::from_le_bytes([c[0x150], c[0x151]]), source, special, mon }
}

fn describe_pgf(c: &[u8], source: String) -> Gift {
    let d = dex();
    let title = utf16(&c[0x60..0x60 + 74]);
    let item = u16::from_le_bytes([c[0], c[1]]);
    let species = u16::from_le_bytes([c[0x1A], c[0x1B]]);
    let (what, special) = match c[0xB3] {
        1 => (format!("Pokémon · {} Lv {}", d.name(species), c[0x5B]), false),
        2 if item == 574 => ("Key event · Liberty Pass (Victini on Liberty Garden)".into(), true),
        2 => (format!("Item · {}", d.item4(item).unwrap_or_else(|| format!("#{item}"))), false),
        3 => ("Entralink Pass Power".into(), false),
        _ => ("Gift".into(), false),
    };
    let mon = (c[0xB3] == 1).then(|| pgf_mon(c));
    Gift { english: english_like(&title), title, what, gen: 5, bytes: c.to_vec(), card_id: u16::from_le_bytes([c[0xB0], c[0xB1]]), source, special, mon }
}

/// A 3DS Wonder Card (WC6 / WC7, 264 bytes).
fn describe_wc(c: &[u8], gen: u8, source: String) -> Gift {
    let d = dex();
    let title = utf16(&c[0x02..0x02 + 0x4A]);
    let item = u16::from_le_bytes([c[0x68], c[0x69]]);
    let (what, special) = match c[0x51] {
        0 => (format!("Pokémon · {} Lv {}", d.name(u16::from_le_bytes([c[0x82], c[0x83]])), c[0xD0]), false),
        1 if item == 703 => ("Key event · Eon Ticket (Latios / Latias on the Southern Island)".into(), true),
        1 => (format!("Item · {}", d.item4(item).filter(|_| item <= 536).unwrap_or_else(|| format!("#{item}"))), false),
        2 => ("Battle Points".into(), false),
        _ => ("Gift".into(), false),
    };
    let mon = (c[0x51] == 0).then(|| wc_mon(c));
    Gift { english: english_like(&title), title, what, gen, bytes: c[..0x108].to_vec(), card_id: u16::from_le_bytes([c[0], c[1]]), source, special, mon }
}

/// Every gift this game can receive, special events first, English cards first.
pub fn list(g: &Game) -> Vec<Gift> {
    let Some((gen, bit)) = target(g) else { return Vec::new() };
    let mut v = Vec::new();
    // The user's own card files.
    let dir = crate::config::games_dir().join("Gifts");
    for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let p = e.path();
        let Ok(b) = std::fs::read(&p) else { continue };
        let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        match (gen, b.len()) {
            (4, 856) if u16::from_le_bytes([b[0x14C], b[0x14D]]) & bit != 0 => v.push(describe_pcd(&b, name)),
            (5, 204) => v.push(describe_pgf(&b, name)),
            (6 | 7, 0x108) => v.push(describe_wc(&b, gen, name)),
            (6 | 7, 0x310) if b[0] == 0 || b[0] as u16 & bit != 0 => v.push(describe_wc(&b[0x208..], gen, name)),
            _ => {}
        }
    }
    if gen >= 6 {
        let (full, plain) = if gen == 6 { (WC6FULL, WC6) } else { (WC7FULL, WC7) };
        for c in full.chunks_exact(0x310) {
            let card = &c[0x208..];
            // Card 2046 in Gen 7 is Sun / Moon only.
            let ok = (c[0] == 0 || c[0] as u16 & bit != 0) && !(gen == 7 && u16::from_le_bytes([card[0], card[1]]) == 2046 && bit > 2);
            if ok {
                v.push(describe_wc(card, gen, "Event database".into()));
            }
        }
        for c in plain.chunks_exact(0x108) {
            v.push(describe_wc(c, gen, "Event database".into()));
        }
    } else if gen == 4 {
        for c in WC4.chunks_exact(856) {
            if u16::from_le_bytes([c[0x14C], c[0x14D]]) & bit != 0 {
                v.push(describe_pcd(c, "Event database".into()));
            }
        }
    } else {
        let n = PGF.len() / 205;
        let tail = &PGF[n * 204..];
        for i in 0..n {
            if (tail[i] & 0x0F) as u16 & bit != 0 {
                v.push(describe_pgf(&PGF[i * 204..i * 204 + 204], "Event database".into()));
            }
        }
    }
    // One entry per card (the database repeats some), user files first.
    let mut seen: Vec<(u16, String)> = Vec::new();
    v.retain(|g| {
        let k = (g.card_id, g.title.clone());
        if seen.contains(&k) {
            false
        } else {
            seen.push(k);
            true
        }
    });
    v.sort_by_key(|g| (g.source == "Event database", !g.special, !g.english));
    v
}

/// The save file for this game (the profile it plays; Azahar's save for 3DS games).
fn save_path(g: &Game) -> PathBuf {
    if let Some(l) = crate::routes::version_for(g).and_then(crate::bank::gen67::layout) {
        return crate::bank::gen67::save_path(&l);
    }
    crate::profiles::sram_path(g, &crate::profiles::current(g))
}

/// Sends a gift into the game's save. Backs the save up first; checks the edited save
/// still reads with the same Pokémon before writing it.
pub fn send(g: &Game, gift: &Gift) -> Result<String, String> {
    let path = save_path(g);
    let original = std::fs::read(&path).map_err(|_| "this game has no save yet (save in-game first)".to_string())?;
    if gift.gen >= 6 {
        let l = crate::routes::version_for(g).and_then(crate::bank::gen67::layout).ok_or("unknown 3DS game")?;
        if l.format == "pk7" && !crate::bank::gen67::GEN7_WRITABLE {
            return Err(crate::bank::gen67::GEN7_WHY.into());
        }
        let before = crate::bank::gen67::read(&original, &l)?.1.len();
        crate::bank::backup(&g.title, &path).map_err(|e| format!("backup failed, nothing written: {e}"))?;
        let mut f = crate::bank::gen67::CtrFile::open(original.clone(), &l)?;
        let slot = f.add_card(&gift.bytes)?;
        let new = f.finish();
        if crate::bank::gen67::read(&new, &l)?.1.len() != before {
            return Err("the edited save didn't read back the same, so nothing was written".into());
        }
        write_atomic(&path, &new).map_err(|e| e.to_string())?;
        if std::fs::read(&path).ok().as_deref() != Some(&new[..]) {
            let _ = write_atomic(&path, &original);
            return Err("the save didn't read back correctly, so the original was restored".into());
        }
        return Ok(format!(
            "Sent “{}” to {} (Wonder Card album slot {}). Start the game and pick the gift up from the delivery person in any Pokémon Center.",
            gift.title, g.title, slot + 1
        ));
    }
    let code = head(&expand(&g.path)).unwrap_or_default();
    let dppt = matches!(&code[..], b"ADA" | b"APA" | b"CPU").then(|| code.clone());
    let count = |b: &[u8]| -> Result<usize, String> {
        Ok(match (gift.gen, &dppt) {
            (4, Some(c)) => crate::bank::gen4::read_dppt(b, c)?.1.len(),
            (4, None) => crate::bank::gen4::read_hgss(b, &|_| None)?.1.len(),
            _ => crate::bank::gen5::read_bw(b)?.1.len(),
        })
    };
    let before = count(&original).map_err(|e| format!("couldn't read the save: {e}"))?;
    crate::bank::backup(&g.title, &path).map_err(|e| format!("backup failed, nothing written: {e}"))?;
    let mut new = original.clone();
    let where_ = if gift.gen == 4 {
        crate::bank::gen4::inject_pcd(&mut new, dppt.as_deref(), &gift.bytes)?
    } else {
        crate::bank::gen5::inject_pgf(&mut new, &gift.bytes)?
    };
    if count(&new).map_err(|e| format!("the edited save didn't read back, nothing written: {e}"))? != before {
        return Err("the edited save didn't read back the same, so nothing was written".into());
    }
    write_atomic(&path, &new).map_err(|e| e.to_string())?;
    if std::fs::read(&path).ok().as_deref() != Some(&new[..]) {
        let _ = write_atomic(&path, &original);
        return Err("the save didn't read back correctly, so the original was restored".into());
    }
    let how = if gift.gen == 4 {
        "Start the game and talk to the deliveryman (green cap) in any Poké Mart to collect it."
    } else {
        "Start the game and talk to the deliveryman in any Pokémon Center to collect it."
    };
    Ok(format!("Sent “{}” to {} ({where_}). {how}", gift.title, g.title))
}

/// Card ids already waiting in the save (to mark them in the list).
pub fn waiting(g: &Game) -> Vec<u16> {
    let Ok(b) = std::fs::read(save_path(g)) else { return Vec::new() };
    if let Some(l) = crate::routes::version_for(g).and_then(crate::bank::gen67::layout) {
        return crate::bank::gen67::CtrFile::open(b, &l).map(|f| f.waiting_cards()).unwrap_or_default();
    }
    let code = head(&expand(&g.path)).unwrap_or_default();
    match &code[..] {
        b"ADA" | b"APA" | b"CPU" => crate::bank::gen4::waiting_cards(&b, Some(&code)),
        b"IPK" | b"IPG" => crate::bank::gen4::waiting_cards(&b, None),
        _ => crate::bank::gen5::waiting_cards(&b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every card titled "Shiny…" in the bundled Gen 5 / 6 databases reads as always
    /// shiny, and the sample fields decode to real moves and names.
    #[test]
    fn gift_details_decode() {
        let pgf: Vec<&[u8]> = PGF.chunks_exact(204).take(PGF.len() / 205).collect();
        let wc6: Vec<&[u8]> = WC6.chunks_exact(264).collect();
        let mut shiny_titles = 0;
        for c in &pgf {
            let g = describe_pgf(c, String::new());
            if g.title.to_lowercase().contains("shiny") && g.mon.is_some() {
                shiny_titles += 1;
                assert!(g.mon.as_ref().unwrap().shiny == GiftShiny::Always, "{}", g.title);
            }
        }
        for c in &wc6 {
            let g = describe_wc(c, 6, String::new());
            if g.title.to_lowercase().contains("shiny") && g.mon.is_some() {
                shiny_titles += 1;
                assert!(g.mon.as_ref().unwrap().shiny == GiftShiny::Always, "{}", g.title);
            }
        }
        assert!(shiny_titles >= 10);
        let any = wc6.iter().map(|c| describe_wc(c, 6, String::new())).find_map(|g| g.mon).unwrap();
        assert!(any.moves.iter().all(|m| !m.starts_with("Move #")));
    }
}
