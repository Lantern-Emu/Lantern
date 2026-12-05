//! Trade evolutions without a second console: the Bank turns a Pokémon that evolves by
//! trading (Haunter, Kadabra, Onix holding a Metal Coat…) into what a trade would have
//! made of it, in its own save. It keeps its trainer, so the game doesn't treat it as
//! traded (no extra EXP, it still obeys), just as a trade between your own games.

use super::convert::{self, pk4_encode, pk4_plain};
use super::dex::{dex, ident};
use super::Mon;

/// A held item a trade evolution needs (it's matched by name, so its ids per
/// generation, kept for reference, aren't read).
#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub name: &'static str,
}

const fn item(name: &'static str, _gen3: Option<u16>, _id: u16) -> Item {
    Item { name }
}

const KINGS_ROCK: Item = item("King’s Rock", Some(187), 221);
const METAL_COAT: Item = item("Metal Coat", Some(199), 233);
const DRAGON_SCALE: Item = item("Dragon Scale", Some(201), 235);
const UP_GRADE: Item = item("Up-Grade", Some(218), 252);
const DEEP_SEA_TOOTH: Item = item("Deep Sea Tooth", Some(192), 226);
const DEEP_SEA_SCALE: Item = item("Deep Sea Scale", Some(193), 227);
const PROTECTOR: Item = item("Protector", None, 321);
const ELECTIRIZER: Item = item("Electirizer", None, 322);
const MAGMARIZER: Item = item("Magmarizer", None, 323);
const DUBIOUS_DISC: Item = item("Dubious Disc", None, 324);
const REAPER_CLOTH: Item = item("Reaper Cloth", None, 325);
const PRISM_SCALE: Item = item("Prism Scale", None, 537);
const WHIPPED_DREAM: Item = item("Whipped Dream", None, 646);
const SACHET: Item = item("Sachet", None, 647);
const EVERSTONE: Item = item("Everstone", Some(195), 229);

/// (from, into, held item needed, first generation it works in), National Dex numbers.
/// Karrablast and Shelmet evolve when traded for each other; a trade with yourself
/// still needs the other one, so that's left to the player.
const TRADES: &[(u16, u16, Option<Item>, u8)] = &[
    (64, 65, None, 3),
    (67, 68, None, 3),
    (75, 76, None, 3),
    (93, 94, None, 3),
    (61, 186, Some(KINGS_ROCK), 3),
    (79, 199, Some(KINGS_ROCK), 3),
    (95, 208, Some(METAL_COAT), 3),
    (123, 212, Some(METAL_COAT), 3),
    (117, 230, Some(DRAGON_SCALE), 3),
    (137, 233, Some(UP_GRADE), 3),
    (366, 367, Some(DEEP_SEA_TOOTH), 3),
    (366, 368, Some(DEEP_SEA_SCALE), 3),
    (112, 464, Some(PROTECTOR), 4),
    (125, 466, Some(ELECTIRIZER), 4),
    (126, 467, Some(MAGMARIZER), 4),
    (233, 474, Some(DUBIOUS_DISC), 4),
    (356, 477, Some(REAPER_CLOTH), 4),
    (349, 350, Some(PRISM_SCALE), 5),
    (525, 526, None, 5),
    (533, 534, None, 5),
    (588, 589, None, 5),
    (616, 617, None, 5),
    (682, 683, Some(SACHET), 6),
    (684, 685, Some(WHIPPED_DREAM), 6),
    (708, 709, None, 6),
    (710, 711, None, 6),
];

fn format_gen(format: &str) -> Option<u8> {
    Some(match format {
        "pk3" => 3,
        "pk4" => 4,
        "pk5" => 5,
        "pk6" => 6,
        "pk7" => 7,
        _ => return None,
    })
}

fn held(mon: &Mon, it: &Item) -> bool {
    mon.item.as_deref().map(ident) == Some(ident(it.name))
}

/// Does this species evolve by trading at all? (Decides whether the Bank offers it.)
pub fn evolves_by_trade(national: Option<u16>) -> bool {
    national.is_some_and(|n| TRADES.iter().any(|t| t.0 == n))
}

/// What `mon` becomes when traded in a game whose dex goes up to `dex_max`: the new
/// species and the item it uses up. Err says why it can't.
pub fn target(mon: &Mon, dex_max: Option<u16>) -> Result<(u16, Option<Item>), String> {
    let n = mon.national.ok_or("unknown species")?;
    let gen = format_gen(&mon.format).ok_or("Lantern can't edit this game's Pokémon")?;
    if mon.egg {
        return Err("eggs can't evolve".into());
    }
    if mon.problem.is_some() || mon.raw.is_none() {
        return Err("this Pokémon's data is corrupt".into());
    }
    if held(mon, &EVERSTONE) {
        return Err("it's holding an Everstone".into());
    }
    let d = dex();
    let all: Vec<_> = TRADES.iter().filter(|t| t.0 == n).collect();
    let here: Vec<_> = all.iter().filter(|t| t.3 <= gen && dex_max.is_none_or(|m| t.1 <= m)).collect();
    if here.is_empty() {
        let into = all.first().map(|t| d.name(t.1)).unwrap_or_default();
        return Err(format!("{into} isn't in this game"));
    }
    if let Some(t) = here.iter().find(|t| t.2.is_none_or(|it| held(mon, &it))) {
        return Ok((t.1, t.2));
    }
    let need: Vec<String> = here.iter().filter_map(|t| t.2.map(|it| format!("a {} ({})", it.name, d.name(t.1)))).collect();
    Err(format!("it must hold {}", need.join(" or ")))
}

/// `mon`'s box bytes after evolving into `into` (using up `used`): new species, the
/// ability in the same slot, and the species' name if it wasn't nicknamed.
pub fn evolved(mon: &Mon, into: u16, used: Option<Item>) -> Result<Vec<u8>, String> {
    let raw = mon.raw.as_deref().ok_or("no data")?;
    let from = mon.national.ok_or("unknown species")?;
    let bad = || "this Pokémon's data is corrupt (checksum)".to_string();
    let out = match mon.format.as_str() {
        "pk3" => {
            let mut p = convert::Pk3::decode(raw).ok_or_else(bad)?;
            let sp = convert::national_to_internal(into).ok_or("no Gen 3 number for it")?;
            p.g[0..2].copy_from_slice(&sp.to_le_bytes());
            if used.is_some() {
                p.g[2..4].fill(0);
            }
            // The ability is a bit (first / second) the game looks up by species.
            p.encode()
        }
        "pk4" | "pk5" => {
            let mut u = pk4_plain(raw).ok_or_else(bad)?;
            u[0x08..0x0A].copy_from_slice(&into.to_le_bytes());
            if used.is_some() {
                u[0x0A..0x0C].fill(0);
            }
            let form = u[0x40] >> 3;
            let pid = u32::from_le_bytes(u[0..4].try_into().unwrap());
            let hidden = mon.format == "pk5" && u[0x42] & 1 != 0;
            let old = convert::ability_ids(5, from, form).ok_or("unknown species")?;
            let slot = if hidden {
                2
            } else {
                old[..2].iter().position(|&a| a == u[0x15]).unwrap_or(if mon.format == "pk4" { pid & 1 } else { (pid >> 16) & 1 } as usize)
            };
            u[0x15] = pick(convert::ability_ids(5, into, form).ok_or("unknown species")?, slot);
            pk4_encode(&u)
        }
        "pk6" | "pk7" => {
            let mut u = super::gen67::decode(raw).ok_or_else(bad)?;
            u[0x08..0x0A].copy_from_slice(&into.to_le_bytes());
            if used.is_some() {
                u[0x0A..0x0C].fill(0);
            }
            let form = u[0x1D] >> 3;
            let gen = if mon.format == "pk6" { 6 } else { 7 };
            let slot = match u[0x15] {
                4 => 2,
                2 => 1,
                _ => 0,
            };
            u[0x14] = pick(convert::ability_ids(gen, into, form).ok_or("unknown species")?, slot);
            super::gen67::encode(&u)
        }
        f => return Err(format!("Lantern can't evolve {f} Pokémon")),
    };
    let d = dex();
    let nicknamed = mon.nickname.as_deref().is_some_and(|n| ident(n) != ident(&d.name(from)));
    if nicknamed {
        Ok(out)
    } else {
        convert::renamed(&out, &mon.format, "", &d.name(into))
    }
}

/// The ability in `slot`, or the first one when the species has none there.
fn pick(ids: [u8; 3], slot: usize) -> u8 {
    match ids[slot.min(2)] {
        0 => ids[0],
        a => a,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bank::{gen3, gen4, gen67, Place};

    fn box_place() -> Place {
        Place::Box(0, 0)
    }

    /// A Gen 4 box Pokémon of `species` holding `item`, with `ability` and its species name.
    fn pk4(species: u16, item: u16, ability: u8) -> Mon {
        let mut u = vec![0u8; 136];
        u[0..4].copy_from_slice(&0x1234_5678u32.to_le_bytes());
        u[0x08..0x0A].copy_from_slice(&species.to_le_bytes());
        u[0x0A..0x0C].copy_from_slice(&item.to_le_bytes());
        u[0x15] = ability;
        let raw = convert::renamed(&pk4_encode(&u), "pk4", "", &dex().name(species)).unwrap();
        gen4::read_pk4(&raw, false, String::new(), box_place(), &|_| None).unwrap()
    }

    #[test]
    fn gen4_haunter_and_onix() {
        let m = pk4(93, 0, 26);
        let (into, used) = target(&m, Some(493)).unwrap();
        assert_eq!((into, used.is_none()), (94, true));
        let out = gen4::read_pk4(&evolved(&m, into, used).unwrap(), false, String::new(), box_place(), &|_| None).unwrap();
        assert_eq!(out.species, "Gengar");
        assert_eq!(out.nickname.as_deref().map(str::to_uppercase).as_deref(), Some("GENGAR"));
        assert_eq!(out.ability.as_deref(), Some("Levitate"), "Gengar had Levitate until Gen 7");

        let onix = pk4(95, 233, 5); // Sturdy, its second ability
        let (into, used) = target(&onix, Some(493)).unwrap();
        let out = gen4::read_pk4(&evolved(&onix, into, used).unwrap(), false, String::new(), box_place(), &|_| None).unwrap();
        assert_eq!((out.species.as_str(), out.item.as_deref(), out.ability.as_deref()), ("Steelix", None, Some("Sturdy")));

        assert!(target(&pk4(95, 0, 5), Some(493)).unwrap_err().contains("Metal Coat"));
        assert!(target(&pk4(93, 229, 26), Some(493)).unwrap_err().contains("Everstone"));
        assert!(target(&pk4(95, 233, 5), Some(151)).unwrap_err().contains("isn't in this game"));
        assert!(target(&pk4(112, 321, 31), Some(493)).is_ok());
    }

    #[test]
    fn nickname_is_kept() {
        let m = pk4(64, 0, 28);
        let raw = convert::renamed(m.raw.as_deref().unwrap(), "pk4", "Spoony", "Kadabra").unwrap();
        let m = gen4::read_pk4(&raw, false, String::new(), box_place(), &|_| None).unwrap();
        let out = gen4::read_pk4(&evolved(&m, 65, None).unwrap(), false, String::new(), box_place(), &|_| None).unwrap();
        assert_eq!((out.species.as_str(), out.nickname.as_deref()), ("Alakazam", Some("Spoony")));
    }

    /// A Gen 3 header with a PID (an all-zero one reads as an empty slot).
    const HEAD3: [u8; 32] = {
        let mut h = [0u8; 32];
        h[0] = 0x2A;
        h
    };

    #[test]
    fn gen3_clamperl_by_item() {
        let internal = convert::national_to_internal(366).unwrap();
        let mut g = [0u8; 12];
        g[0..2].copy_from_slice(&internal.to_le_bytes());
        g[2..4].copy_from_slice(&193u16.to_le_bytes()); // Deep Sea Scale
        let p = convert::Pk3 { head: HEAD3, g, a: [0; 12], e: [0; 12], m: [0; 12] };
        let raw = convert::renamed(&p.encode(), "pk3", "", "Clamperl").unwrap();
        let m = gen3::read_mon(&raw, false, String::new(), box_place()).unwrap();
        assert_eq!(m.species, "Clamperl");
        let (into, used) = target(&m, Some(386)).unwrap();
        assert_eq!(into, 368);
        let out = gen3::read_mon(&evolved(&m, into, used).unwrap(), false, String::new(), box_place()).unwrap();
        assert_eq!((out.species.as_str(), out.item.as_deref(), out.nickname.as_deref()), ("Gorebyss", None, Some("GOREBYSS")));
        // Gen 4's evolutions aren't offered in a Gen 3 game.
        let mut g = [0u8; 12];
        g[0..2].copy_from_slice(&112u16.to_le_bytes());
        let rhydon = gen3::read_mon(&convert::Pk3 { head: HEAD3, g, a: [0; 12], e: [0; 12], m: [0; 12] }.encode(), false, String::new(), box_place()).unwrap();
        assert!(target(&rhydon, Some(386)).is_err());
    }

    #[test]
    fn gen7_uses_its_own_abilities() {
        let mut u = vec![0u8; 232];
        u[0..4].copy_from_slice(&0x0BAD_F00Du32.to_le_bytes());
        u[0x08..0x0A].copy_from_slice(&93u16.to_le_bytes());
        u[0x14] = 26;
        u[0x15] = 1;
        let raw = convert::renamed(&gen67::encode(&u), "pk7", "", "Haunter").unwrap();
        let m = gen67::read_mon(&raw, false, "pk7", 807, String::new(), box_place()).unwrap();
        let (into, used) = target(&m, Some(807)).unwrap();
        let out = gen67::read_mon(&evolved(&m, into, used).unwrap(), false, "pk7", 807, String::new(), box_place()).unwrap();
        assert_eq!((out.species.as_str(), out.ability.as_deref(), out.nickname.as_deref()), ("Gengar", Some("Cursed Body"), Some("Gengar")));
    }
}
