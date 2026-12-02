//! The Cute Charm shiny glitch (Diamond, Pearl, Platinum, HeartGold, SoulSilver).
//!
//! In Generation IV only, when a Cute Charm Pokémon leads the party (even fainted) the
//! game forces a wild Pokémon's gender 2 times in 3 by giving it one of 25 tiny personality
//! values (PIDs below 256), one per nature: buffer + nature, where the buffer depends on
//! the lead's gender and, for a female lead, on the wild species' gender ratio. A PID that
//! small has no high half, so it's shiny when (TID ^ SID ^ PID) < 8, which means
//! (TID ^ SID) >> 3 == PID >> 3. Pick the save's Secret ID to match a group of those PIDs
//! and up to 8 of the 25 natures come out shiny (about 21% of encounters).
//!
//! Sources: Smogon's DPP / HGSS RNG guide part 5 (the PID tables, "TSV = (TID ^ SID) >> 3"),
//! Project Pokémon's "Cute Charm Abuse" tutorial (change TID/SID in the save), and
//! Bulbapedia's Cute Charm page (66.7% chance, lead may be fainted, not single-gender or
//! genderless species). Fixed in Generation V.

use crate::bank::dex::NATURES;
use crate::config::{data_dir, expand, write_atomic, Game};
use std::path::PathBuf;

/// One set of 25 Cute Charm PIDs: who must lead and which wild Pokémon it works on.
pub struct Table {
    pub female_lead: bool,
    /// Who it works on, e.g. "Females of any species that can be either gender".
    pub target: &'static str,
    pub buffer: u16,
}

pub const TABLES: [Table; 5] = [
    Table { female_lead: false, target: "female Pokémon of any species that can be either gender", buffer: 0x00 },
    Table { female_lead: true, target: "male Pokémon of 87.5%-male species (starters, Eevee, fossils…)", buffer: 0x32 },
    Table { female_lead: true, target: "male Pokémon of 75%-male species (Machop, Abra, Growlithe…)", buffer: 0x4B },
    Table { female_lead: true, target: "male Pokémon of 50/50 species (most Pokémon)", buffer: 0x96 },
    Table { female_lead: true, target: "male Pokémon of 25%-male species (Clefairy, Vulpix, Snubbull…)", buffer: 0xC8 },
];

/// A shiny group: the Secret ID choice that makes these natures shiny with this table.
#[derive(Clone)]
pub struct Group {
    pub table: usize,
    /// The shiny value the trainer's IDs must have: (TID ^ SID) >> 3.
    pub psv: u16,
    pub natures: Vec<&'static str>,
}

/// Every shiny group, male lead first (the guide's recommendation: 8 natures each).
pub fn groups() -> Vec<Group> {
    let mut v: Vec<Group> = Vec::new();
    for (ti, t) in TABLES.iter().enumerate() {
        for n in 0..25u16 {
            let psv = (t.buffer + n) >> 3;
            match v.last_mut() {
                Some(g) if g.table == ti && g.psv == psv => g.natures.push(NATURES[n as usize]),
                _ => v.push(Group { table: ti, psv, natures: vec![NATURES[n as usize]] }),
            }
        }
    }
    v
}

impl Group {
    pub fn lead(&self) -> &'static str {
        if TABLES[self.table].female_lead {
            "Female lead"
        } else {
            "Male lead"
        }
    }
    /// Share of encounters (of the species it works on) that come out shiny: Cute Charm
    /// works 2 times in 3, then 1 of 25 natures.
    pub fn percent(&self) -> f32 {
        self.natures.len() as f32 * 200.0 / 75.0
    }
    pub fn natures_text(&self) -> String {
        match self.natures.len() {
            1 => self.natures[0].to_string(),
            n => format!("{} … {} ({n} natures)", self.natures[0], self.natures[n - 1]),
        }
    }
}

/// The DS game code (3 letters) of a game, if it's one this works on: Diamond, Pearl,
/// Platinum, HeartGold, SoulSilver (any language), and hacks that keep those codes.
pub fn code(g: &Game) -> Option<Vec<u8>> {
    if g.system != "nds" {
        return None;
    }
    use std::io::Read;
    let mut h = [0u8; 16];
    std::fs::File::open(expand(&g.path)).ok()?.read_exact(&mut h).ok()?;
    let c = h[12..15].to_vec();
    matches!(&c[..], b"ADA" | b"APA" | b"CPU" | b"IPK" | b"IPG").then_some(c)
}

pub fn supported(g: &Game) -> bool {
    code(g).is_some()
}

/// None for HeartGold / SoulSilver, the code for Diamond / Pearl / Platinum (the save
/// readers take it that way).
fn dppt(code: &[u8]) -> Option<&[u8]> {
    matches!(code, b"ADA" | b"APA" | b"CPU").then_some(code)
}

fn save_path(g: &Game) -> PathBuf {
    crate::profiles::sram_path(g, &crate::profiles::current(g))
}

/// What the save looks like now.
pub struct State {
    pub trainer: String,
    pub tid: u16,
    pub sid: u16,
    pub lead: Option<crate::bank::gen4::Lead>,
    /// The Secret ID the save had before Lantern first changed it, if it did.
    pub original: Option<u16>,
    pub profile: String,
}

impl State {
    pub fn tsv(&self) -> u16 {
        (self.tid ^ self.sid) >> 3
    }
    /// The groups that are shiny with the current IDs.
    pub fn active(&self) -> Vec<Group> {
        groups().into_iter().filter(|g| g.psv == self.tsv()).collect()
    }
}

pub fn read(g: &Game) -> Result<State, String> {
    let _s = crate::diag::step("reading the save for Cute Charm");
    let code = code(g).ok_or("Cute Charm's shiny glitch only exists in Diamond, Pearl, Platinum, HeartGold and SoulSilver")?;
    let bytes = std::fs::read(save_path(g)).map_err(|_| "this game has no save yet (save in-game first)".to_string())?;
    let (trainer, tid, sid) = crate::bank::gen4::trainer_ids(&bytes, dppt(&code))?;
    let profile = crate::profiles::current(g);
    let original = load_original(g, &profile).filter(|&o| o != sid);
    Ok(State { trainer, tid, sid, lead: crate::bank::gen4::party_lead(&bytes, dppt(&code)), original, profile })
}

/// The Secret ID that makes this group shiny with the save's Trainer ID, keeping the
/// current ID's low 3 bits so as little as possible changes.
pub fn sid_for(tid: u16, old_sid: u16, psv: u16) -> u16 {
    tid ^ (psv << 3) ^ ((tid ^ old_sid) & 7)
}

/// Where Lantern remembers the Secret ID a save had before it was first changed.
fn memo(g: &Game, profile: &str) -> PathBuf {
    let safe: String = format!("{}--{profile}", g.title).chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).collect();
    data_dir().join("cutecharm").join(format!("{safe}.txt"))
}

fn load_original(g: &Game, profile: &str) -> Option<u16> {
    std::fs::read_to_string(memo(g, profile)).ok()?.trim().parse().ok()
}

/// Changes the save's Secret ID (after a backup), and checks the result reads back.
fn write_sid(g: &Game, sid: u16) -> Result<crate::bank::gen4::Reowned, String> {
    let code = code(g).ok_or("not a Diamond, Pearl, Platinum, HeartGold or SoulSilver game")?;
    let path = save_path(g);
    let original = std::fs::read(&path).map_err(|_| "this game has no save yet (save in-game first)".to_string())?;
    let count = |b: &[u8]| -> Result<usize, String> {
        Ok(match dppt(&code) {
            Some(c) => crate::bank::gen4::read_dppt(b, c)?.1.len(),
            None => crate::bank::gen4::read_hgss(b, &|_| None)?.1.len(),
        })
    };
    let before = count(&original).map_err(|e| format!("couldn't read the save: {e}"))?;
    let (_, tid, old_sid) = crate::bank::gen4::trainer_ids(&original, dppt(&code))?;
    let profile = crate::profiles::current(g);
    let m = memo(g, &profile);
    if !m.exists() {
        write_atomic(&m, old_sid.to_string().as_bytes()).map_err(|e| format!("couldn't note the original Secret ID, nothing written: {e}"))?;
    }
    crate::bank::backup(&g.title, &path).map_err(|e| format!("backup failed, nothing written: {e}"))?;
    let mut new = original.clone();
    let r = crate::bank::gen4::set_secret_id(&mut new, dppt(&code), sid)?;
    let ok = count(&new).map_err(|e| format!("the edited save didn't read back, nothing written: {e}"))? == before
        && crate::bank::gen4::trainer_ids(&new, dppt(&code)).map(|x| (x.1, x.2)) == Ok((tid, sid));
    if !ok {
        return Err("the edited save didn't read back the same, so nothing was written".into());
    }
    write_atomic(&path, &new).map_err(|e| e.to_string())?;
    if std::fs::read(&path).ok().as_deref() != Some(&new[..]) {
        let _ = write_atomic(&path, &original);
        return Err("the save didn't read back correctly, so the original was restored".into());
    }
    Ok(r)
}

fn reowned_text(r: &crate::bank::gen4::Reowned) -> String {
    let mut s = format!("{} of your Pokémon moved to the new ID, so they still obey you.", r.moved);
    if r.kept > 0 {
        s.push_str(&format!(
            " {} kept the old ID because the new one would have changed whether they're shiny; the game now treats them as traded (more EXP, but they may disobey above your badge level).",
            r.kept
        ));
    }
    s
}

/// Sets the save up for one shiny group.
pub fn apply(g: &Game, group: &Group) -> Result<String, String> {
    let st = read(g)?;
    let sid = sid_for(st.tid, st.sid, group.psv);
    let r = write_sid(g, sid)?;
    let t = &TABLES[group.table];
    Ok(format!(
        "Done: Secret ID {:05} → {sid:05} (your Trainer ID {:05} is unchanged). {} Now lead with a {} Cute Charm Pokémon (Clefairy, Jigglypuff, Skitty, Lopunny…, fainted is fine) and about {:.0}% of the {} you meet will be shiny: {}.",
        st.sid,
        st.tid,
        reowned_text(&r),
        if t.female_lead { "female" } else { "male" },
        group.percent(),
        t.target,
        group.natures.join(", ")
    ))
}

/// Puts back the Secret ID the save had before Lantern first changed it.
pub fn restore(g: &Game) -> Result<String, String> {
    let st = read(g)?;
    let orig = st.original.ok_or("this save still has its original Secret ID")?;
    let r = write_sid(g, orig)?;
    let _ = std::fs::remove_file(memo(g, &st.profile));
    Ok(format!("Your original Secret ID {orig:05} is back. {}", reowned_text(&r)))
}

/// What the lead needs to be for this group, and whether the current lead is it.
pub fn lead_check(lead: Option<&crate::bank::gen4::Lead>, female_lead: bool) -> (bool, String) {
    let want = if female_lead { "female" } else { "male" };
    let Some(l) = lead else { return (false, format!("Your party is empty. Put a {want} Cute Charm Pokémon first.")) };
    let name = if l.nickname.is_empty() || l.nickname.eq_ignore_ascii_case(&l.species) { l.species.clone() } else { format!("{} ({})", l.nickname, l.species) };
    if l.egg {
        return (false, format!("Your lead is an Egg. Put a {want} Cute Charm Pokémon first."));
    }
    let g = match l.female {
        Some(true) => "female",
        Some(false) => "male",
        None => "genderless",
    };
    match (l.cute_charm, l.female == Some(female_lead)) {
        (true, true) => (true, format!("Your lead {name} is {g} with Cute Charm. Ready.")),
        (true, false) => (false, format!("Your lead {name} has Cute Charm but is {g}; this needs a {want} one.")),
        (false, _) => (false, format!("Your lead {name} doesn't have Cute Charm. Put a {want} Cute Charm Pokémon first.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The groups match Smogon's tables: 4 + 4 + 4 + 4 + 4 groups, the male-lead ones
    /// 8 / 8 / 8 / 1 natures, PSVs as printed in the guide.
    #[test]
    fn groups_match_the_guide() {
        let g = groups();
        let psvs: Vec<(usize, u16, usize)> = g.iter().map(|x| (x.table, x.psv, x.natures.len())).collect();
        assert_eq!(
            psvs,
            vec![
                (0, 0, 8), (0, 1, 8), (0, 2, 8), (0, 3, 1),
                (1, 6, 6), (1, 7, 8), (1, 8, 8), (1, 9, 3),
                (2, 9, 5), (2, 10, 8), (2, 11, 8), (2, 12, 4),
                (3, 18, 2), (3, 19, 8), (3, 20, 8), (3, 21, 7),
                (4, 25, 8), (4, 26, 8), (4, 27, 8), (4, 28, 1),
            ]
        );
        assert_eq!(g[1].natures[2], "Timid"); // 0x0A
        assert_eq!(g[13].natures[0], "Brave"); // 0x98
    }

    /// The chosen SID makes every PID in the group shiny, and keeps the Trainer ID.
    #[test]
    fn sid_makes_the_group_shiny() {
        for (tid, sid) in [(20101u16, 20101u16), (12345, 54321), (0, 65535), (65535, 7)] {
            for g in groups() {
                let new = sid_for(tid, sid, g.psv);
                let t = &TABLES[g.table];
                for (n, nat) in NATURES.iter().enumerate() {
                    let pid = t.buffer + n as u16;
                    assert_eq!((tid ^ new ^ pid) < 8, g.natures.contains(nat));
                }
            }
        }
    }
}

#[cfg(test)]
mod real_saves {
    use super::*;

    /// A real save (a copy): every group's Secret ID writes, reads back with the same
    /// Pokémon, nobody's shininess changes, and the original ID goes back.
    /// CC_SAVE=path CC_CODE=CPU|IPK cargo test real_save -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_save() {
        let (Ok(path), Ok(code)) = (std::env::var("CC_SAVE"), std::env::var("CC_CODE")) else { return };
        let bytes = std::fs::read(path).unwrap();
        let d = dppt(code.as_bytes());
        let read = |b: &[u8]| match d {
            Some(c) => crate::bank::gen4::read_dppt(b, c).unwrap().1,
            None => crate::bank::gen4::read_hgss(b, &|_| None).unwrap().1,
        };
        let before = read(&bytes);
        let (name, tid, sid) = crate::bank::gen4::trainer_ids(&bytes, d).unwrap();
        let lead = crate::bank::gen4::party_lead(&bytes, d);
        println!("{name} {tid:05}/{sid:05}, {} Pokémon, lead {:?}", before.len(), lead.as_ref().map(|l| (&l.species, l.female, l.cute_charm, l.egg)));
        for g in groups() {
            let mut b = bytes.clone();
            let new = sid_for(tid, sid, g.psv);
            let r = crate::bank::gen4::set_secret_id(&mut b, d, new).unwrap();
            let after = read(&b);
            assert_eq!(after.len(), before.len());
            assert!(after.iter().zip(&before).all(|(a, z)| a.shiny == z.shiny && a.species == z.species && a.problem == z.problem));
            assert_eq!(crate::bank::gen4::trainer_ids(&b, d).unwrap(), (name.clone(), tid, new));
            let back = crate::bank::gen4::set_secret_id(&mut b, d, sid).unwrap();
            assert_eq!(back.moved, r.moved);
            assert_eq!(read(&b).len(), before.len());
        }
        println!("ok for all {} groups", groups().len());
    }
}
