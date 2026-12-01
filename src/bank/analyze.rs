//! Works out a save file on its own, with no idea which game wrote it.
//!
//! Two passes:
//!
//! 1. **Fingerprint.** Every official save family leaves a signature: Gen 3's sector
//!    footer (0x08012025), Gen 4's block footer (0x20060623), Gen 5's checksum table,
//!    the 3DS games' "FEEB" block table, Gen 1/2's checksums. Each family that matches
//!    is read with every layout Lantern knows for it, and the layout that yields the
//!    most intact Pokémon wins. This is how a hack built on an official game (new title,
//!    new header code) is read without being told what it is.
//! 2. **Carve.** If no known layout gives anything, every offset of the save is tried as
//!    a Pokémon in each format (PK3 / PK4 / PK5 / PK6 / PK7). A candidate counts only if
//!    it decrypts with a matching checksum and its contents are sane (species, moves,
//!    experience, language). Party Pokémon are told apart by their stats block, whose
//!    level must agree with their experience. That finds Pokémon in saves whose layout
//!    has moved, as long as the Pokémon themselves are stored the official way.
//!
//! Everything found this way is read-only: it can be copied into Lantern's bank (and
//! from there into any writable game), but the save itself is never written.

use super::dex::dex;
use super::{gen3, gen4, gen5, gen67, Mon, Place};
use std::panic::{catch_unwind, AssertUnwindSafe};

fn u16le(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

/// Highest experience any Pokémon can have (Fluctuating / Slow at level 100).
const MAX_EXP: u32 = 1_640_000;
/// Hacks add species and moves, so these are generous on purpose.
const MAX_SPECIES: u16 = 1500;
const MAX_MOVE: u16 = 1000;

/// What the analyzer made of a save.
#[derive(Clone)]
pub struct Analysis {
    /// e.g. "Gen 4 · HeartGold/SoulSilver layout" or "Gen 5 Pokémon (found by scanning)"
    pub engine: String,
    /// True when a known save layout read it; false when the Pokémon were carved out.
    pub exact: bool,
    pub trainer: Option<String>,
    pub mons: Vec<Mon>,
    pub dex_max: Option<u16>,
    /// The Pokémon format found ("pk3" … "pk7").
    pub format: Option<&'static str>,
    /// What gave the save away, one line each (for `lantern --analyze-save`).
    pub evidence: Vec<String>,
}

/// Works out `save`. Err says what the file is when no Pokémon could be found in it.
pub fn analyze(save: &[u8]) -> Result<Analysis, String> {
    analyze_with(save, None)
}

/// [`analyze`], with the game's ROM when Lantern has it: hacks that renumber species and
/// moves (CFRU) are matched to the official numbers from it, so their Pokémon can be
/// stored in the bank.
pub fn analyze_with(save: &[u8], rom: Option<&[u8]>) -> Result<Analysis, String> {
    if save.iter().all(|&x| x == 0 || x == 0xFF) {
        return Err("the save is empty (the game hasn't been saved in-game yet)".into());
    }
    let mut evidence = vec![format!("{} bytes ({} KB)", save.len(), save.len() / 1024)];

    // ---- 1. fingerprint + every known layout of that family ----------------------
    let (sig, sectors) = gen3_sectors(save);
    if sectors > 0 {
        let who = match sig {
            0x0801_2025 => "official Gen 3",
            0x0112_1999 => "Complete Fire Red Upgrade (CFRU)",
            _ => "unrecognised Gen 3-based engine",
        };
        evidence.push(format!("Gen 3-style sectors signed 0x{sig:08X} ({who}) in {sectors} sectors"));
    }
    let g4 = has_gen4_footer(save);
    if g4 {
        evidence.push("Gen 4 block footer 0x20060623".into());
    }
    let g5 = gen5::looks_like_bw(save);
    if g5 {
        evidence.push("Gen 5 checksum table checks out".into());
    }
    let ctr = gen67::ctr_gen(save);
    if let Some(g) = ctr {
        evidence.push(format!("3DS save block table (FEEB), Gen {g} checksums"));
    }
    if let Some(what) = game_boy(save) {
        evidence.push(format!("{what} checksum checks out"));
    }

    let mut tries: Vec<Analysis> = Vec::new();
    let mut attempt = |engine: &str, dex_max: u16, format: &'static str, f: &dyn Fn() -> Result<(Option<String>, Vec<Mon>), String>| {
        if let Ok(Ok((trainer, mons))) = catch_unwind(AssertUnwindSafe(f)) {
            tries.push(Analysis { engine: engine.into(), exact: true, trainer, mons, dex_max: Some(dex_max), format: Some(format), evidence: Vec::new() });
        }
    };
    if sectors >= 14 && sig == 0x0801_2025 {
        let g3 = |game| move || gen3::read(save, game).map(|s| (Some(format!("{} ({:05})", s.trainer, s.trainer_id)), s.mons));
        attempt("Gen 3 · FireRed/LeafGreen layout", 386, "pk3", &g3(gen3::Game::FireRedLeafGreen));
        attempt("Gen 3 · Ruby/Sapphire/Emerald layout", 386, "pk3", &g3(gen3::Game::Emerald));
    }
    if g4 {
        if gen4::looks_like_hgss(save) {
            attempt("Gen 4 · HeartGold/SoulSilver layout", 493, "pk4", &|| gen4::read_hgss(save, &|_| None).map(|(t, m)| (Some(t), m)));
        }
        for (code, name) in [(b"CPU", "Platinum"), (b"ADA", "Diamond/Pearl")] {
            if gen4::looks_like_dppt(save, code) {
                attempt(&format!("Gen 4 · {name} layout"), 493, "pk4", &|| gen4::read_dppt(save, code).map(|(t, m)| (Some(t), m)));
            }
        }
    }
    if g5 {
        attempt("Gen 5 · Black/White layout", 649, "pk5", &|| gen5::read_bw(save).map(|(t, m)| (Some(t), m)));
    }
    if let Some(gen) = ctr {
        // Only the layouts of the generation the checksums say; the one whose retail save
        // size matches goes last, so it wins a tie (an empty save reads as 0 everywhere).
        let mut layouts: Vec<(&str, &str, u16, usize)> = if gen == 6 {
            vec![("x", "X/Y", 721, 0x65600), ("omega-ruby", "Omega Ruby/Alpha Sapphire", 721, 0x76000)]
        } else {
            vec![("sun", "Sun/Moon", 802, 0x6BE00), ("ultra-sun", "Ultra Sun/Ultra Moon", 807, 0x6CC00)]
        };
        layouts.sort_by_key(|l| l.3 == save.len());
        for (v, name, max, _) in layouts {
            let Some(l) = gen67::layout(v) else { continue };
            let format = l.format;
            attempt(&format!("Gen {} · {name} layout", if format == "pk6" { 6 } else { 7 }), max, format, &|| gen67::read(save, &l));
        }
    }
    // max_by_key keeps the last of equals, so later (more specific) layouts win ties.
    let best_any = tries.into_iter().max_by_key(|t| score(&t.mons));
    let best = best_any.clone().filter(|b| score(&b.mons) > 0);

    // ---- 2. carve -----------------------------------------------------------------
    // Only needed when no layout fits cleanly (a hack that moved things around reads
    // as a mix of real Pokémon and garbage with a known layout).
    let clean = |m: &[Mon]| m.iter().filter(|m| m.problem.is_none()).count();
    let fits = best.as_ref().map(|b| clean(&b.mons) == b.mons.len()).unwrap_or(false);
    let mut carve_note = None;
    let hits = if fits {
        Vec::new()
    } else {
        // Gen 3 saves scatter their PC across rotating sectors: put the newest copy back
        // in order first, so boxes that straddle sectors come out whole.
        let linear = (sectors > 0).then(|| gen3_linear(save, sig)).flatten();
        if linear.is_some() {
            carve_note = Some("put the Gen 3 sectors back in order before scanning".to_string());
        }
        let buf = linear.as_deref().unwrap_or(save);
        {
            let tables = (sig == 0x0112_1999 || sig != 0x0801_2025 && sectors > 0).then_some(rom).flatten().map(gen3::CfruTables::from_rom);
            catch_unwind(AssertUnwindSafe(|| carve(buf, save, ctr, tables.as_ref()))).unwrap_or_default()
        }
    };
    if let Some(mut b) = best {
        if hits.len() <= clean(&b.mons) {
            // pokeemerald-expansion hacks keep Emerald's layout but number species by
            // National Dex.
            if b.engine.contains("Ruby/Sapphire/Emerald") && gen3::uses_national_numbers(&b.mons) {
                b.mons = gen3::renumber_national(b.mons);
                b.engine = "Gen 3 · pokeemerald-expansion layout (National Dex numbers)".into();
                b.dex_max = Some(1025);
                evidence.push("species are numbered by National Dex (pokeemerald-expansion)".into());
            }
            evidence.push(format!("read with the {}", b.engine.split(" · ").last().unwrap_or(&b.engine)));
            b.evidence = evidence;
            return Ok(b);
        }
        evidence.push(format!("the {} only partly fits, so scanning instead", b.engine.split(" · ").last().unwrap_or(&b.engine)));
    }
    evidence.extend(carve_note);
    if hits.is_empty() {
        // A known layout that read cleanly but holds nobody yet.
        if let Some(mut b) = best_any.filter(|b| b.mons.is_empty()) {
            evidence.push(format!("read with the {}; no Pokémon in it yet", b.engine.split(" · ").last().unwrap_or(&b.engine)));
            b.evidence = evidence;
            return Ok(b);
        }
        let what = if evidence.len() > 1 { evidence[1..].join("; ") } else { "no known save signature".into() };
        let hint = match game_boy(save) {
            Some(g) => format!(" It looks like a {g} save; Lantern can't read Gen 1/2 Pokémon yet."),
            None if entropy(save) > 7.5 => " The file looks encrypted or compressed, so its contents can't be read.".into(),
            None => String::new(),
        };
        return Err(format!("Lantern couldn't find any Pokémon in this save ({what}).{hint}"));
    }
    let format = hits[0].format;
    let party = hits.iter().filter(|h| h.party).count();
    let kind = if format == "cfru" { "CFRU-style Gen 3".to_string() } else { format.to_uppercase() };
    evidence.push(format!("found {} {kind} Pokémon by scanning ({party} in the party)", hits.len()));
    let mut mons = Vec::new();
    let (mut pi, mut bi) = (0, 0);
    for h in hits {
        let mut m = h.mon;
        if h.party && pi < 6 {
            m.location = format!("Party {}", pi + 1);
            m.place = Place::Party(pi);
            pi += 1;
        } else {
            m.location = format!("Found · {}", bi + 1);
            m.place = Place::Box(bi / 30, bi % 30);
            bi += 1;
        }
        mons.push(m);
    }
    let gen = match format {
        "pk3" | "cfru" => 3,
        "pk4" => 4,
        "pk5" => 5,
        "pk6" => 6,
        _ => 7,
    };
    Ok(Analysis {
        engine: format!("Gen {gen} Pokémon (found by scanning the save)"),
        exact: false,
        trainer: likely_trainer(&mons),
        mons,
        dex_max: None,
        format: Some(format),
        evidence,
    })
}

/// Intact Pokémon count, minus a penalty for corrupt ones (a wrong layout reads garbage).
fn score(mons: &[Mon]) -> i64 {
    mons.iter().map(|m| if m.problem.is_none() { 1 } else { -2 }).sum()
}

/// The OT most of the Pokémon share, as "Name (12345)".
fn likely_trainer(mons: &[Mon]) -> Option<String> {
    let mut counts: Vec<((String, u32), usize)> = Vec::new();
    for m in mons {
        if let (Some(ot), Some(id)) = (&m.ot, m.ot_id) {
            let k = (ot.clone(), id);
            match counts.iter_mut().find(|c| c.0 == k) {
                Some(c) => c.1 += 1,
                None => counts.push((k, 1)),
            }
        }
    }
    counts.into_iter().max_by_key(|c| c.1).map(|((ot, id), _)| format!("{ot} ({id:05})"))
}

// ---- fingerprints ---------------------------------------------------------------

/// Bits of information per byte (8 = indistinguishable from random: encrypted or packed).
fn entropy(b: &[u8]) -> f64 {
    let mut n = [0usize; 256];
    b.iter().for_each(|&x| n[x as usize] += 1);
    let len = b.len().max(1) as f64;
    n.iter().filter(|&&c| c > 0).map(|&c| c as f64 / len).map(|p| -p * p.log2()).sum()
}

/// Gen 3-style 4 KB sectors: (footer signature, how many sectors carry it). Official
/// games sign with 0x08012025; engines built on them (CFRU: 0x01121999) pick their own,
/// so the signature is learnt from the file: the footer value most sectors share, on
/// sectors whose id is a plausible section number.
fn gen3_sectors(save: &[u8]) -> (u32, usize) {
    let mut votes: Vec<(u32, usize)> = Vec::new();
    for i in 0..save.len() / 0x1000 {
        let o = i * 0x1000;
        let sig = u32le(save, o + 0xFF8);
        if u16le(save, o + 0xFF4) >= 14 || sig == 0 || sig == u32::MAX {
            continue;
        }
        match votes.iter_mut().find(|v| v.0 == sig) {
            Some(v) => v.1 += 1,
            None => votes.push((sig, 1)),
        }
    }
    votes.into_iter().max_by_key(|v| v.1).filter(|v| v.1 >= 8).unwrap_or((0, 0))
}

fn has_gen4_footer(save: &[u8]) -> bool {
    (0..save.len().saturating_sub(16)).step_by(4).any(|f| u32le(save, f + 8) == 0x2006_0623 && (u32le(save, f + 4) as usize) <= f + 16 && u32le(save, f + 4) > 0x100)
}

/// "Gen 1 (Red/Blue/Yellow)" or "Gen 2 (Gold/Silver)" / "(Crystal)" when the checksum fits.
fn game_boy(save: &[u8]) -> Option<&'static str> {
    if !(0x8000..=0x8030).contains(&save.len()) {
        return None;
    }
    let sum = |a: usize, b: usize| save[a..b].iter().fold(0u16, |s, &x| s.wrapping_add(x as u16));
    if !(sum(0x2598, 0x3523) as u8) == save[0x3523] {
        return Some("Gen 1 (Red/Blue/Yellow)");
    }
    if sum(0x2009, 0x2D69) == u16le(save, 0x2D69) {
        return Some("Gen 2 (Gold/Silver)");
    }
    if sum(0x2009, 0x2B83) == u16le(save, 0x2D0D) {
        return Some("Gen 2 (Crystal)");
    }
    None
}

/// The newest Gen 3 save slot with its 14 sections in id order (data only, no footers).
fn gen3_linear(save: &[u8], sig: u32) -> Option<Vec<u8>> {
    let mut best: Option<(u32, Vec<usize>)> = None;
    for slot in 0..2 {
        let mut map = vec![usize::MAX; 14];
        let mut counter = 0;
        for i in 0..14 {
            let o = (slot * 14 + i) * 0x1000;
            if o + 0x1000 > save.len() || u32le(save, o + 0xFF8) != sig {
                continue;
            }
            let id = u16le(save, o + 0xFF4) as usize;
            if id < 14 {
                map[id] = o;
                counter = u32le(save, o + 0xFFC);
            }
        }
        if map.iter().filter(|&&o| o != usize::MAX).count() >= 2 && best.as_ref().map(|b| counter >= b.0).unwrap_or(true) {
            best = Some((counter, map));
        }
    }
    let (_, map) = best?;
    let mut v = Vec::with_capacity(14 * 0xF80);
    for o in map {
        // A missing section keeps its place as blank bytes, so offsets stay put.
        if o == usize::MAX {
            v.extend(std::iter::repeat(0).take(0xF80));
        } else {
            v.extend_from_slice(&save[o..o + 0xF80]);
        }
    }
    Some(v)
}

// ---- carving --------------------------------------------------------------------

struct Hit {
    off: usize,
    party: bool,
    format: &'static str,
    /// Same Pokémon in two save copies: (PID / encryption constant, trainer id).
    key: (u32, u32),
    exp: u32,
    mon: Mon,
}

/// Every Pokémon stored anywhere in `buf`, of the one format that has the most of them.
/// `whole` is the original file (for format hints); `ctr` the 3DS generation if known.
fn carve(buf: &[u8], whole: &[u8], ctr: Option<u8>, cfru: Option<&gen3::CfruTables>) -> Vec<Hit> {
    let mut by_format: Vec<Vec<Hit>> = vec![carve3(buf, cfru), carve45(buf, whole), carve67(buf, ctr)];
    by_format.sort_by_key(|v| std::cmp::Reverse(v.len()));
    let mut hits = by_format.swap_remove(0);
    // Two save copies hold the same Pokémon twice; keep the copy that has grown most,
    // and a party copy over a box copy.
    hits.sort_by_key(|h| (h.key, std::cmp::Reverse(h.exp), !h.party));
    hits.dedup_by_key(|h| h.key);
    hits.sort_by_key(|h| (!h.party, h.off));
    hits
}

/// Gen 3 is the only format without a pk-number bump between box and party: 80 / 100.
fn carve3(buf: &[u8], cfru: Option<&gen3::CfruTables>) -> Vec<Hit> {
    let d = dex();
    let mut v = Vec::new();
    let mut o = 0;
    while o + 80 <= buf.len() {
        let s = &buf[o..o + 80];
        let (pid, otid) = (u32le(s, 0), u32le(s, 4));
        let ok = !(pid == 0 && otid == 0) && (1..=7).contains(&s[0x12]) && s[0x13] & 0x02 != 0 && s[0x13] & 0x01 == 0;
        let plain = ok.then(|| pk3_plain(s)).flatten();
        let Some(p) = plain else {
            // Engines built on FireRed (CFRU: Unbound, Radical Red, …) keep the party
            // unencrypted and unshuffled.
            if let Some(h) = ok.then(|| cfru_at(buf, o, cfru)).flatten() {
                v.push(h);
                o += 100;
            } else {
                o += 4;
            }
            continue;
        };
        let (species, exp) = (u16le(&p, 0), u32le(&p, 4));
        let moves = [u16le(&p, 12), u16le(&p, 14), u16le(&p, 16), u16le(&p, 18)];
        if species == 0 || species > MAX_SPECIES || exp > MAX_EXP || moves[0] == 0 || moves.iter().any(|&m| m > MAX_MOVE) {
            o += 4;
            continue;
        }
        let national = d.gen3_national(species);
        let party = o + 100 <= buf.len() && {
            let b = &buf[o..o + 100];
            let (lvl, cur, max) = (b[0x54], u16le(b, 0x56), u16le(b, 0x58));
            (1..=100).contains(&lvl)
                && max > 0
                && cur <= max
                && (0..5).all(|k| (1..=999).contains(&u16le(b, 0x5A + 2 * k)))
                && national.map(|n| d.level(n, exp) == lvl).unwrap_or(true)
        };
        let len = if party { 100 } else { 80 };
        if let Some(m) = gen3::read_mon(&buf[o..o + len], party, String::new(), Place::Party(0)).filter(|m| m.problem.is_none()) {
            v.push(Hit { off: o, party, format: "pk3", key: (pid, otid), exp, mon: m });
            o += len;
        } else {
            o += 4;
        }
    }
    v
}

/// An unencrypted Gen 3 party Pokémon (substructures in fixed G A E M order), as CFRU
/// games keep them. Their checksum is often left at 0, so the party stats and the
/// nickname must look right too. The species and moves use the engine's own numbering:
/// with its ROM they are converted to official ones (storable), without it only shown.
fn cfru_at(buf: &[u8], o: usize, tables: Option<&gen3::CfruTables>) -> Option<Hit> {
    let b = buf.get(o..o + 100)?;
    let (g, a, _e, _m) = (&b[0x20..0x2C], &b[0x2C..0x38], &b[0x38..0x44], &b[0x44..0x50]);
    let sum = (0..24).fold(0u16, |acc, i| acc.wrapping_add(u16le(&b[0x20..0x50], i * 2)));
    let chk = u16le(b, 0x1C);
    let (sp, exp) = (u16le(g, 0), u32le(g, 4));
    let moves = [0, 1, 2, 3].map(|k| u16le(a, 2 * k));
    let (lvl, cur, max) = (b[0x54], u16le(b, 0x56), u16le(b, 0x58));
    let text_ok = |t: &[u8]| {
        let end = t.iter().position(|&c| c == 0xFF).unwrap_or(t.len());
        end > 0 && t[..end].iter().all(|&c| c == 0 || (0xA1..=0xEE).contains(&c))
    };
    let sane = (chk == 0 || chk == sum)
        && sp != 0
        && sp <= MAX_SPECIES
        && exp <= MAX_EXP
        && moves[0] != 0
        && moves.iter().all(|&mv| mv <= MAX_MOVE)
        && (1..=100).contains(&lvl)
        && max > 0
        && cur <= max
        && (0..5).all(|k| (1..=999).contains(&u16le(b, 0x5A + 2 * k)))
        && text_ok(&b[0x08..0x12])
        && text_ok(&b[0x14..0x1B]);
    if !sane {
        return None;
    }
    let (pid, otid) = (u32le(b, 0), u32le(b, 4));
    let mon = gen3::cfru_mon(b, tables, String::new(), Place::Party(0));
    Some(Hit { off: o, party: true, format: "cfru", key: (pid, otid), exp, mon })
}

/// Decrypted, unshuffled Gen 3 substructures in G A E M order (48 bytes), if the
/// checksum matches.
fn pk3_plain(s: &[u8]) -> Option<[u8; 48]> {
    let key = u32le(s, 0) ^ u32le(s, 4);
    let mut data = [0u8; 48];
    for i in 0..12 {
        data[i * 4..i * 4 + 4].copy_from_slice(&(u32le(s, 0x20 + i * 4) ^ key).to_le_bytes());
    }
    let sum = (0..24).fold(0u16, |a, i| a.wrapping_add(u16le(&data, i * 2)));
    if sum != u16le(s, 0x1C) {
        return None;
    }
    let order = gen3::ORDERS[(u32le(s, 0) % 24) as usize].as_bytes();
    let mut out = [0u8; 48];
    for (dst, c) in b"GAEM".iter().enumerate() {
        let i = order.iter().position(|x| x == c)?;
        out[dst * 12..dst * 12 + 12].copy_from_slice(&data[i * 12..i * 12 + 12]);
    }
    Some(out)
}

fn lcrng_decrypt(d: &mut [u8], seed: u32) {
    let mut s = seed;
    for w in d.chunks_exact_mut(2) {
        s = s.wrapping_mul(0x41C6_4E6D).wrapping_add(0x6073);
        let x = u16le(w, 0) ^ (s >> 16) as u16;
        w.copy_from_slice(&x.to_le_bytes());
    }
}

/// Gen 4 and Gen 5 share one 136-byte format; the text encoding tells them apart.
fn carve45(buf: &[u8], whole: &[u8]) -> Vec<Hit> {
    let d = dex();
    let hint5 = gen5::looks_like_bw(whole);
    let hint4 = has_gen4_footer(whole);
    let mut v = Vec::new();
    let mut o = 0;
    while o + 136 <= buf.len() {
        let s = &buf[o..o + 136];
        let (pid, chk) = (u32le(s, 0), u16le(s, 6));
        let plain = (u16le(s, 4) == 0 && !(pid == 0 && chk == 0)).then(|| super::convert::pk4_plain(s)).flatten();
        let Some(u) = plain else {
            o += 4;
            continue;
        };
        let (species, exp) = (u16le(&u, 0x08), u32le(&u, 0x10));
        let moves = [0, 1, 2, 3].map(|k| u16le(&u, 0x28 + 2 * k));
        if species == 0 || species > MAX_SPECIES || exp > MAX_EXP || moves[0] == 0 || moves.iter().any(|&m| m > MAX_MOVE) {
            o += 4;
            continue;
        }
        // Gen 4's own charset puts Western letters at 0x0100–0x01FF; Gen 5 is UTF-16.
        let (mut v4, mut v5) = (0, 0);
        for k in 0..19 {
            let off = if k < 11 { 0x48 + 2 * k } else { 0x68 + 2 * (k - 11) };
            match u16le(&u, off) {
                0xFFFF | 0 => {}
                0x0100..=0x01FF => v4 += 1,
                0x20..=0x7E | 0x3000..=0x30FF | 0xE000..=0xE0FF => v5 += 1,
                _ => {}
            }
        }
        let is5 = if v4 != v5 { v5 > v4 } else { species > 493 || (hint5 && !hint4) };
        let (fmt, plen) = if is5 { ("pk5", 220) } else { ("pk4", 236) };
        let party = o + plen <= buf.len() && {
            let mut st = buf[o + 0x88..o + plen].to_vec();
            lcrng_decrypt(&mut st, pid);
            let (lvl, cur, max) = (st[4], u16le(&st, 6), u16le(&st, 8));
            (1..=100).contains(&lvl) && max > 0 && cur <= max && (species > 649 || d.level(species, exp) == lvl)
        };
        let len = if party { plen } else { 136 };
        let raw = &buf[o..o + len];
        let m = if is5 { gen5::read_pk5(raw, party, String::new(), Place::Party(0)) } else { gen4::read_pk4(raw, party, String::new(), Place::Party(0), &|_| None) };
        if let Some(m) = m.filter(|m| m.problem.is_none()) {
            v.push(Hit { off: o, party, format: fmt, key: (pid, u32le(&u, 0x0C)), exp, mon: m });
            o += len;
        } else {
            o += 4;
        }
    }
    v
}

fn carve67(buf: &[u8], ctr: Option<u8>) -> Vec<Hit> {
    let d = dex();
    let mut v = Vec::new();
    let mut o = 0;
    while o + 232 <= buf.len() {
        let s = &buf[o..o + 232];
        if u16le(s, 4) != 0 || u32le(s, 0) == 0 {
            o += 4;
            continue;
        }
        let party_len = if o + 260 <= buf.len() { 260 } else { 232 };
        let Some(u) = gen67::plain(&buf[o..o + party_len]) else {
            o += 4;
            continue;
        };
        let (species, exp) = (u16le(&u, 0x08), u32le(&u, 0x10));
        let moves = [0, 1, 2, 3].map(|k| u16le(&u, 0x5A + 2 * k));
        if species == 0 || species > 807 || exp > MAX_EXP || moves[0] == 0 || moves.iter().any(|&m| m > MAX_MOVE) {
            o += 4;
            continue;
        }
        let party = party_len == 260 && {
            let (lvl, cur, max) = (u[0xEC], u16le(&u, 0xF0), u16le(&u, 0xF2));
            (1..=100).contains(&lvl) && max > 0 && cur <= max && d.level(species, exp) == lvl
        };
        let fmt = match ctr {
            Some(7) => "pk7",
            Some(_) => "pk6",
            None if species > 721 => "pk7",
            None => "pk6",
        };
        let len = if party { 260 } else { 232 };
        if let Some(m) = gen67::read_mon(&buf[o..o + len], party, fmt, 807, String::new(), Place::Party(0)) {
            v.push(Hit { off: o, party, format: fmt, key: (u32le(&u, 0), u32le(&u, 0x0C)), exp, mon: m });
            o += len;
        } else {
            o += 4;
        }
    }
    v
}

// ---- `lantern --analyze-save FILE [--import]` -----------------------------------

/// Prints what the analyzer makes of `path`; with `import`, copies every intact Pokémon
/// into Lantern's bank (skipping any already there).
/// `rom`: the game's ROM, for hacks that renumber species and moves; when not given,
/// the library game whose save this is supplies it.
pub fn run_cli(path: &str, rom: Option<&str>, import: bool) -> Result<(), String> {
    let p = crate::config::expand(path);
    let bytes = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    let rom_path = rom.map(crate::config::expand).or_else(|| {
        let lib = crate::config::Library::load().ok()?;
        let me = std::fs::canonicalize(&p).ok();
        lib.games
            .iter()
            .find(|g| matches!(g.system.as_str(), "gba" | "nds") && std::fs::canonicalize(super::emu_save(g)).ok() == me)
            .map(|g| crate::config::expand(&g.path))
    });
    let rom_bytes = rom_path.as_ref().and_then(|r| std::fs::read(r).ok());
    let a = analyze_with(&bytes, rom_bytes.as_deref())?;
    println!("{}", p.display());
    if let Some(r) = rom_path.as_ref().filter(|_| rom_bytes.is_some()) {
        println!("  ROM: {}", r.display());
    }
    println!("  {} ({})", a.engine, if a.exact { "known layout" } else { "layout worked out by scanning" });
    for e in &a.evidence {
        println!("  · {e}");
    }
    if let Some(t) = &a.trainer {
        println!("  trainer: {t}{}", if a.exact { "" } else { " (most common original trainer)" });
    }
    for m in &a.mons {
        println!(
            "  {:<12} {:<12} Lv{:<3} {}{}{}  moves: {}{}",
            m.location,
            m.species,
            m.level,
            m.nickname.as_deref().map(|n| format!("\"{n}\" ")).unwrap_or_default(),
            if m.shiny { "★ " } else { "" },
            m.nature.as_deref().unwrap_or(""),
            m.moves.join(", "),
            m.problem.as_deref().map(|p| format!("  ! {p}")).unwrap_or_default(),
        );
    }
    if !import {
        println!("\n  {} Pokémon. Add --import to copy them into Lantern's bank.", a.mons.len());
        return Ok(());
    }
    crate::bank::backup(&format!("analyzed {}", p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()), &p)?;
    let in_bank = bank_contents();
    let from = format!("{} (auto-detected)", p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    let (mut added, mut skipped) = (0, 0);
    for m in &a.mons {
        let Some(raw) = m.raw.as_deref() else { continue };
        let size = if m.format == "pk3" { 80 } else if m.format == "pk4" || m.format == "pk5" { 136 } else { 232 };
        if m.problem.is_some() || raw.len() < size {
            skipped += 1;
            continue;
        }
        if in_bank.iter().any(|b| b.as_slice() == &raw[..size]) {
            skipped += 1;
            continue;
        }
        match super::ops::store_in_bank(m, &from) {
            Ok(_) => added += 1,
            Err(e) => {
                eprintln!("  {}: {e}", m.species);
                skipped += 1;
            }
        }
    }
    println!("\n  Copied {added} Pokémon into the bank ({skipped} skipped: already in the bank, corrupt, or a kind the bank can't hold yet). The save was not changed.");
    Ok(())
}

/// The raw bytes of every Pokémon already in the bank.
fn bank_contents() -> Vec<Vec<u8>> {
    std::fs::read_dir(super::ops::storage_dir())
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().map(|x| x.to_string_lossy().starts_with("pk")).unwrap_or(false))
                .filter_map(|p| std::fs::read(p).ok())
                .collect()
        })
        .unwrap_or_default()
}
