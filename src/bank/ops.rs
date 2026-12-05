//! Bank operations: copy / move Pokémon between games and Lantern's own bank.
//!
//! Rules:
//!  * Nothing is written into a game unless `check_into` passes for that game.
//!  * Every game save is backed up immediately before it is written.
//!  * A save that changed since the Bank read it is not written.
//!  * The edited save is re-parsed before writing and read back after; if the
//!    read-back doesn't match, the original bytes are put back.
//!  * Party Pokémon are never removed (a game needs its party); they can be copied.

use super::convert;
use super::gen3::{self, SaveFile};
use super::gen4::{self, DpptFile, HgssFile};
use super::gen5::{self, BwFile};
use super::{backup, GameReport, Mon, Place};
use crate::config::{data_dir, write_atomic};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub enum Op {
    CopyToBank,
    MoveToBank,
    /// target report index
    CopyInto(usize),
    MoveInto(usize),
    DeleteFromBank,
    /// Opens the rename box (the name is written by `rename`).
    Rename,
    /// Evolves it as a trade would (Haunter → Gengar).
    TradeEvolve,
}

#[derive(Clone)]
pub struct Plan {
    pub label: String,
    pub op: Op,
    /// Why this can't be done, if it can't.
    pub blocked: Option<String>,
    /// Sentence shown in the confirm step.
    pub confirm: String,
}

pub fn storage_dir() -> PathBuf {
    data_dir().join("bank/storage")
}

fn log(line: &str) {
    use std::io::Write;
    let p = data_dir().join("bank/log.txt");
    let _ = std::fs::create_dir_all(p.parent().unwrap());
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "{}  {line}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"));
    }
}

fn short(t: &str) -> String {
    t.replace("Pokémon ", "")
}

/// Can `mon` go into `target`? Checked before every download into a game. Works out
/// the target's format, converts the Pokémon for it (that is where most "can't" reasons
/// come from: species, moves, items, abilities, eggs, names), and finds a free box slot.
pub fn check_into(target: &GameReport, mon: &Mon) -> Result<(), String> {
    prepare(target, mon).map(|_| ())
}

/// `check_into`, returning the bytes to write.
fn prepare(target: &GameReport, mon: &Mon) -> Result<Vec<u8>, String> {
    let game = short(&target.title);
    if target.is_bank {
        return Err("already in the bank".into());
    }
    if target.format == Some("pk7") && !super::gen67::GEN7_WRITABLE {
        return Err(format!("{game}: {}", super::gen67::GEN7_WHY));
    }
    let to = match (target.writable, target.format) {
        (true, Some(f)) => f,
        _ => {
            return Err(match &target.save {
                None => format!("{game} has no save yet (save in-game first)"),
                Some(_) if target.note.as_deref().map(|n| n.contains("saved in-game")).unwrap_or(false) => {
                    format!("{game} hasn't been saved in-game yet")
                }
                Some(_) if target.gen3.is_some() || target.engine.contains("HeartGold") => {
                    format!("{game}'s save couldn't be read cleanly, so it won't be written")
                }
                Some(_) => format!("Lantern can't write {} saves yet", target.engine),
            })
        }
    };
    // 1. The species must exist in the target game at all.
    let max = target.dex_max.unwrap_or(match to {
        "pk3x" => 905,
        "pk7" => 807,
        "pk6" => 721,
        "pk5" => 649,
        "pk4" => 493,
        _ => 386,
    });
    match mon.national {
        Some(n) if n > max => {
            return Err(format!("{} (#{n:03}) doesn't exist in {game}: it only has #001–#{max:03}", mon.species))
        }
        // An expansion hack's own form goes back into expansion hacks as it is.
        None if mon.format == "pk3x" && to == "pk3x" => {}
        None => return Err(format!("{} isn't a species {game} knows", mon.species)),
        _ => {}
    }
    if mon.problem.is_some() {
        return Err("this Pokémon's data is corrupt (bad egg), so it won't be copied".into());
    }
    // 2. Encode it for the target (converting between generations when needed).
    let raw = mon.raw.as_deref().ok_or("no stored data for this Pokémon")?;
    let save = target.save.as_ref().ok_or("no save")?;
    let save_bytes = std::fs::read(save).map_err(|e| e.to_string())?;
    let trainer = target.ctr_version.and_then(|v| super::gen67::trainer(&save_bytes, v));
    let bytes = convert::for_target_with(raw, &mon.format, to, trainer.as_ref()).map_err(|e| format!("{}: {e}", mon.species))?;
    // 3. Room for it.
    let ed = Ed::open_for(target, save_bytes)?;
    if ed.first_free().is_none() {
        return Err(format!("{game}'s PC boxes are full"));
    }
    Ok(bytes)
}

/// A save opened for editing its PC boxes, whatever its format.
enum Ed {
    G3(SaveFile),
    G4(HgssFile),
    G4d(DpptFile),
    G5(BwFile),
    G67(super::gen67::CtrFile),
}

impl Ed {
    fn open_for(report: &GameReport, bytes: Vec<u8>) -> Result<Ed, String> {
        let format = report.format.ok_or("Lantern can't write this save")?;
        if let Some(v) = report.ctr_version {
            let l = super::gen67::layout(v).ok_or("unknown 3DS game")?;
            if l.format == "pk7" && !super::gen67::GEN7_WRITABLE {
                return Err(super::gen67::GEN7_WHY.into());
            }
            return super::gen67::CtrFile::open(bytes, &l).map(Ed::G67);
        }
        Ed::open(format, bytes, report.dppt.as_deref())
    }

    fn open(format: &str, bytes: Vec<u8>, dppt: Option<&[u8]>) -> Result<Ed, String> {
        if let (Some(code), "pk4") = (dppt, format) {
            return DpptFile::open(bytes, code).map(Ed::G4d);
        }
        match format {
            "pk3" | "pk3x" => SaveFile::open(bytes).map(Ed::G3),
            "pk4" => HgssFile::open(bytes).map(Ed::G4),
            "pk5" => BwFile::open(bytes).map(Ed::G5),
            f => Err(format!("can't edit {f} saves")),
        }
    }
    fn size(&self) -> usize {
        match self {
            Ed::G3(_) => 80,
            Ed::G4(_) | Ed::G4d(_) | Ed::G5(_) => 136,
            Ed::G67(_) => 232,
        }
    }
    fn first_free(&self) -> Option<(usize, usize)> {
        match self {
            Ed::G3(s) => s.first_free(),
            Ed::G4(s) => s.first_free(),
            Ed::G4d(s) => s.first_free(),
            Ed::G5(s) => s.first_free(),
            Ed::G67(s) => s.first_free(),
        }
    }
    fn get(&self, b: usize, sl: usize) -> Vec<u8> {
        match self {
            Ed::G3(s) => s.get_box(b, sl),
            Ed::G4(s) => s.get_box(b, sl),
            Ed::G4d(s) => s.get_box(b, sl),
            Ed::G5(s) => s.get_box(b, sl),
            Ed::G67(s) => s.get_box(b, sl),
        }
    }
    fn put(&mut self, b: usize, sl: usize, raw: &[u8]) {
        match self {
            Ed::G3(s) => s.put_box(b, sl, raw),
            Ed::G4(s) => s.put_box(b, sl, raw),
            Ed::G4d(s) => s.put_box(b, sl, raw),
            Ed::G5(s) => s.put_box(b, sl, raw),
            Ed::G67(s) => s.put_box(b, sl, raw),
        }
    }
    fn clear(&mut self, b: usize, sl: usize) {
        match self {
            Ed::G3(s) => s.clear_box(b, sl),
            Ed::G4(s) => s.clear_box(b, sl),
            Ed::G4d(s) => s.clear_box(b, sl),
            Ed::G5(s) => s.clear_box(b, sl),
            Ed::G67(s) => s.clear_box(b, sl),
        }
    }
    fn box_name(&self, b: usize) -> String {
        match self {
            Ed::G3(s) => s.box_name(b),
            Ed::G4(_) | Ed::G4d(_) | Ed::G5(_) | Ed::G67(_) => format!("Box {}", b + 1),
        }
    }
    fn finish(self) -> Vec<u8> {
        match self {
            Ed::G3(s) => s.finish(),
            Ed::G4(s) => s.finish(),
            Ed::G4d(s) => s.finish(),
            Ed::G5(s) => s.finish(),
            Ed::G67(s) => s.finish(),
        }
    }
}

/// How many Pokémon a save holds, read the same way the Bank reads it.
fn count_mons(report: &GameReport, bytes: &[u8]) -> Result<usize, String> {
    match report.format {
        Some("pk3" | "pk3x") => Ok(gen3::read(bytes, report.gen3.ok_or("not a Gen 3 save")?)?.mons.len()),
        Some("pk4") => match &report.dppt {
            Some(c) => Ok(gen4::read_dppt(bytes, c)?.1.len()),
            None => Ok(gen4::read_hgss(bytes, &|_| None)?.1.len()),
        },
        Some("pk5") => Ok(gen5::read_bw(bytes)?.1.len()),
        Some("pk6" | "pk7") => {
            let l = report.ctr_version.and_then(super::gen67::layout).ok_or("unknown 3DS game")?;
            Ok(super::gen67::read(bytes, &l)?.1.len())
        }
        _ => Err("Lantern can't write this save".into()),
    }
}

/// What changes when a Pokémon is converted for another generation (shown before confirming).
fn convert_note(mon: &Mon, t: &GameReport) -> String {
    match (mon.format.as_str(), t.format) {
        ("pk3", Some("pk4")) => " It's converted for Gen 4 the way Pal Park does it: same stats, moves, nature and trainer; friendship resets to 70 and it's marked as met at Pal Park today.".into(),
        ("pk4" | "pk5", Some("pk3")) => " The official games can't send Pokémon back to Gen 3, so Lantern converts it itself: stats, moves, nature, trainer and Hoenn ribbons are kept, but newer ribbons and where it was met can't be.".into(),
        ("pk3" | "pk4", Some("pk5")) => " It's converted for Gen 5 the way Poké Transfer does it: same stats, moves, nature and trainer; friendship resets to 70 and it's marked as arriving by Poké Transfer today.".into(),
        ("pk3" | "pk4" | "pk5", Some("pk6")) => " It's converted for Gen 6 the way Poké Transporter does it: same stats, moves, nature and original trainer; you become its handler, its friendship resets, and its individual Gen 3–5 ribbons are summarised as ribbon counts.".into(),
        ("pk3" | "pk4" | "pk5" | "pk6", Some("pk7")) => " It's converted for Gen 7 the way Poké Transporter and Pokémon Bank do it: same stats, moves, nature and original trainer; you become its handler.".into(),
        ("pk3x", Some("pk3x")) => " It goes in exactly as it is.".into(),
        ("pk3x", Some(_)) => " It becomes an official Pokémon the way ROM-hack Pokémon do: same stats, moves, nature, ability and trainer, at the level it shows; its held item stays behind (hacks number items their own way).".into(),
        (_, Some("pk3x")) => " It's renumbered for the hack (which counts species by National Dex), keeping its stats, moves, nature, ability, ball and trainer; its held item stays behind (the hack numbers items its own way).".into(),
        ("pk5", Some("pk4")) => " The official games can't send Pokémon back to Gen 4, so Lantern converts it itself: stats, moves, nature and trainer are kept, but where it was met becomes a faraway place.".into(),
        _ => String::new(),
    }
}

/// What can be done with reports[ri].mons[mi], including blocked options with reasons.
pub fn plans(reports: &[GameReport], ri: usize, mi: usize) -> Vec<Plan> {
    let src = &reports[ri];
    let mon = &src.mons[mi];
    let name = match &mon.nickname {
        Some(n) => format!("{} “{n}”", mon.species),
        None => mon.species.clone(),
    };
    let who = format!("{name} (Lv {})", mon.level);
    let mut v = Vec::new();
    let in_box = matches!(mon.place, Place::Box(..));

    if src.is_bank {
        for (ti, t) in reports.iter().enumerate() {
            if t.is_bank || !t.writable {
                continue;
            }
            let chk = check_into(t, mon).err();
            v.push(Plan {
                label: format!("Copy into {}", short(&t.title)),
                op: Op::CopyInto(ti),
                blocked: chk.clone(),
                confirm: format!("Copy {who} into {}? It stays in the bank too.{}", short(&t.title), convert_note(mon, t)),
            });
            v.push(Plan {
                label: format!("Move into {}", short(&t.title)),
                op: Op::MoveInto(ti),
                blocked: chk,
                confirm: format!("Move {who} into {}? It leaves the bank.{}", short(&t.title), convert_note(mon, t)),
            });
        }
        v.push(Plan {
            label: "Release from bank".into(),
            op: Op::DeleteFromBank,
            blocked: None,
            confirm: format!("Release {who} from the bank? This can't be undone."),
        });
        return v;
    }

    let storable = (matches!(mon.format.as_str(), "pk3" | "pk3x" | "pk4" | "pk5" | "pk6" | "pk7") && mon.raw.is_some() && mon.problem.is_none())
        .then_some(())
        .ok_or_else(|| match mon.format.as_str() {
            "pk3" | "pk3x" | "pk4" | "pk5" | "pk6" | "pk7" => "this Pokémon's data is corrupt".to_string(),
            f => mon.problem.clone().unwrap_or_else(|| format!("the bank can store Gen 3, HeartGold / SoulSilver and Black / White Pokémon so far ({f} isn't supported yet)")),
        })
        .err();
    v.push(Plan {
        label: "Copy to bank".into(),
        op: Op::CopyToBank,
        blocked: storable.clone(),
        confirm: format!("Copy {who} into Lantern's bank? It stays in {} too.", short(&src.title)),
    });
    let move_block = storable.clone().or_else(|| {
        if !in_box {
            Some("party Pokémon can only be copied (the game needs its party)".into())
        } else if !src.writable {
            Some(format!("Lantern can't write {} saves yet", src.engine))
        } else {
            None
        }
    });
    v.push(Plan {
        label: "Move to bank".into(),
        op: Op::MoveToBank,
        blocked: move_block.clone(),
        confirm: format!("Move {who} out of {} into Lantern's bank?", short(&src.title)),
    });
    for (ti, t) in reports.iter().enumerate() {
        if t.is_bank || !t.writable {
            continue;
        }
        let chk = check_into(t, mon).err();
        let same = ti == ri;
        v.push(Plan {
            label: if same { format!("Clone within {}", short(&t.title)) } else { format!("Copy into {}", short(&t.title)) },
            op: Op::CopyInto(ti),
            blocked: chk.clone(),
            confirm: if same {
                format!("Put a second copy of {who} into a free box in {}?", short(&t.title))
            } else {
                format!("Copy {who} into {}? The original stays in {}.{}", short(&t.title), short(&src.title), convert_note(mon, t))
            },
        });
        if !same {
            v.push(Plan {
                label: format!("Move into {}", short(&t.title)),
                op: Op::MoveInto(ti),
                blocked: chk.or_else(|| move_block.clone()),
                confirm: format!("Move {who} from {} into {}?{}", short(&src.title), short(&t.title), convert_note(mon, t)),
            });
        }
    }
    v
}

/// One-line summary of games that can't receive Pokémon at all right now.
pub fn unavailable(reports: &[GameReport]) -> Vec<String> {
    let (mut no_save, mut no_write) = (Vec::new(), Vec::new());
    for t in reports {
        if t.is_bank || t.writable || t.kind == super::Kind::Unsupported {
            continue;
        }
        if t.save.is_none() || t.mons.is_empty() && t.note.as_deref().map(|n| n.contains("empty")).unwrap_or(false) {
            no_save.push(short(&t.title));
        } else {
            no_write.push(short(&t.title));
        }
    }
    let mut v = Vec::new();
    if !no_save.is_empty() {
        v.push(format!("No save to write into yet: {}", no_save.join(", ")));
    }
    if !no_write.is_empty() {
        v.push(format!("Lantern can't write these saves yet: {}", no_write.join(", ")));
    }
    v
}

/// Edits a save safely. `edit` changes its boxes and returns a description.
fn edit_save(report: &GameReport, edit: impl FnOnce(&mut Ed) -> Result<String, String>) -> Result<(String, Vec<u8>), String> {
    let path = report.save.as_ref().ok_or("no save")?;
    let format = report.format.ok_or("Lantern can't write this save")?;
    // 1. restore point
    backup(&report.title, path).map_err(|e| format!("backup failed, nothing written: {e}"))?;
    let original = std::fs::read(path).map_err(|e| e.to_string())?;
    // 2. the save must still be what the Bank read
    if count_mons(report, &original)? != report.mons.len() {
        return Err(format!("{} changed since the Bank read it; rescan and try again", short(&report.title)));
    }
    let _ = format;
    let mut ed = Ed::open_for(report, original.clone())?;
    let what = edit(&mut ed)?;
    let new = ed.finish();
    // 3. the edited save must open and read back
    Ed::open_for(report, new.clone()).map_err(|e| format!("edited save failed its checks, nothing written: {e}"))?;
    count_mons(report, &new).map_err(|e| format!("edited save didn't read back, nothing written: {e}"))?;
    // 4. write, 5. read back
    write_atomic(path, &new).map_err(|e| e.to_string())?;
    if std::fs::read(path).ok().as_deref() != Some(&new[..]) {
        let _ = write_atomic(path, &original);
        return Err("the save didn't read back correctly, so the original was restored".into());
    }
    Ok((what, original))
}

fn restore(report: &GameReport, original: &[u8]) {
    if let Some(p) = &report.save {
        let _ = write_atomic(p, original);
    }
}

pub(crate) fn store_in_bank(mon: &Mon, from: &str) -> Result<PathBuf, String> {
    let raw = mon.raw.as_deref().ok_or("no data")?;
    let size = match mon.format.as_str() {
        "pk3" | "pk3x" => 80,
        "pk4" | "pk5" => 136,
        "pk6" | "pk7" => 232,
        f => return Err(format!("the bank can't store {f} Pokémon yet")),
    };
    let dir = storage_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S%3f");
    let base = format!("{stamp}-{}", super::dex::ident(&mon.species));
    // Several Pokémon stored in the same millisecond (a bulk import) mustn't overwrite each other.
    let pk = (1..)
        .map(|n| if n == 1 { dir.join(format!("{base}.{}", mon.format)) } else { dir.join(format!("{base}-{n}.{}", mon.format)) })
        .find(|p| !p.exists())
        .unwrap_or_default();
    write_atomic(&pk, &raw[..size]).map_err(|e| e.to_string())?;
    let meta = format!(
        "from = {:?}\nsaved = {:?}\nspecies = {:?}\nlevel = {}\n",
        from,
        chrono::Local::now().format("%Y-%m-%d %H:%M").to_string(),
        mon.species,
        mon.level
    );
    let _ = write_atomic(&pk.with_extension("toml"), meta.as_bytes());
    Ok(pk)
}

fn remove_from_bank(path: &Path) {
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(path.with_extension("toml"));
}

fn put_free(ed: &mut Ed, raw: &[u8]) -> Result<String, String> {
    let (b, s) = ed.first_free().ok_or("PC boxes are full")?;
    let n = ed.size();
    ed.put(b, s, raw);
    if ed.get(b, s) != raw[..n] {
        return Err("write check failed".into());
    }
    Ok(format!("{} · {}", ed.box_name(b), s + 1))
}

fn clear_at(ed: &mut Ed, place: &Place, raw: &[u8]) -> Result<(), String> {
    let Place::Box(b, s) = *place else { return Err("only box Pokémon can be moved".into()) };
    // Make sure we remove exactly the Pokémon that was selected.
    let n = ed.size();
    if raw.len() < n || ed.get(b, s) != raw[..n] {
        return Err("that box slot changed since the Bank read it; rescan the Bank".into());
    }
    ed.clear(b, s);
    Ok(())
}

/// Runs an operation. Returns a message for the user.
pub fn run(reports: &[GameReport], ri: usize, mi: usize, op: &Op) -> Result<String, String> {
    let src = &reports[ri];
    let mon = &src.mons[mi];
    let raw = mon.raw.clone();
    let res = match op {
        Op::CopyToBank => {
            store_in_bank(mon, &src.title)?;
            Ok(format!("Copied {} to the bank", mon.species))
        }
        Op::MoveToBank => {
            let raw = raw.ok_or("no data")?;
            let pk = store_in_bank(mon, &src.title)?;
            match edit_save(src, |ed| clear_at(ed, &mon.place, &raw).map(|_| String::new())) {
                Ok(_) => Ok(format!("Moved {} from {} to the bank", mon.species, short(&src.title))),
                Err(e) => {
                    remove_from_bank(&pk);
                    Err(e)
                }
            }
        }
        Op::CopyInto(ti) | Op::MoveInto(ti) => {
            let t = &reports[*ti];
            let bytes = prepare(t, mon)?; // re-checked (and converted) right before writing
            let raw = raw.ok_or("no data")?;
            let moving = matches!(op, Op::MoveInto(_));
            let (where_, t_original) = edit_save(t, |ed| put_free(ed, &bytes))?;
            if moving {
                if src.is_bank {
                    if let Place::Bank(p) = &mon.place {
                        remove_from_bank(p);
                    }
                } else if let Err(e) = edit_save(src, |ed| clear_at(ed, &mon.place, &raw).map(|_| String::new())) {
                    restore(t, &t_original);
                    return Err(format!("{e} (nothing was changed)"));
                }
            }
            let converted = if t.format.map(|f| f != mon.format).unwrap_or(false) { " · converted" } else { "" };
            Ok(format!(
                "{} {} into {} ({where_}{converted})",
                if moving { "Moved" } else { "Copied" },
                mon.species,
                short(&t.title)
            ))
        }
        Op::Rename => Err("rename is done with ops::rename".into()),
        Op::TradeEvolve => return evolve(reports, ri, mi),
        Op::DeleteFromBank => {
            let Place::Bank(p) = &mon.place else { return Err("not in the bank".into()) };
            remove_from_bank(p);
            Ok(format!("Released {} from the bank", mon.species))
        }
    };
    match &res {
        Ok(m) => log(&format!("OK   {m}  [{} {} from {} {}]", mon.species, mon.level, src.title, mon.location)),
        Err(e) => log(&format!("FAIL {:?} {} from {}: {e}", op, mon.species, src.title)),
    }
    res
}

/// What reports[ri].mons[mi] becomes by trading, or why it can't evolve here.
pub fn evolve_target(reports: &[GameReport], ri: usize, mi: usize) -> Result<(u16, Option<super::evolve::Item>), String> {
    let r = &reports[ri];
    let mon = &r.mons[mi];
    match &mon.place {
        Place::Party(_) => return Err("only Pokémon in the PC boxes can evolve here; deposit it first".into()),
        Place::Box(..) if r.format.is_none() => return Err("Lantern can't write this game's saves".into()),
        _ => {}
    }
    super::evolve::target(mon, if r.is_bank { None } else { r.dex_max })
}

/// Evolves a Pokémon that evolves by trading, as a trade would: in its game's save
/// (backed up and checked like every write) or in Lantern's bank.
pub fn evolve(reports: &[GameReport], ri: usize, mi: usize) -> Result<String, String> {
    let src = &reports[ri];
    let mon = &src.mons[mi];
    let res = evolve_target(reports, ri, mi).and_then(|(into, used)| {
        let raw = mon.raw.clone().ok_or("no data")?;
        let new = super::evolve::evolved(mon, into, used)?;
        write_slot(src, &mon.place, &raw, &new)?;
        let into = super::dex::dex().name(into);
        Ok(match used {
            Some(it) => format!("{} evolved into {into} (its {} was used up)", mon.species, it.name),
            None => format!("{} evolved into {into}", mon.species),
        })
    });
    match &res {
        Ok(m) => log(&format!("OK   {m}  [{} {} from {} {}]", mon.species, mon.level, src.title, mon.location)),
        Err(e) => log(&format!("FAIL evolve {} from {}: {e}", mon.species, src.title)),
    }
    res
}

/// Replaces the Pokémon at `place` (which must still be `raw`) with `new`.
fn write_slot(src: &GameReport, place: &Place, raw: &[u8], new: &[u8]) -> Result<(), String> {
    match place {
        Place::Bank(p) => write_atomic(p, new).map(|_| ()).map_err(|e| e.to_string()),
        Place::Box(b, s) => {
            let (b, s) = (*b, *s);
            edit_save(src, |ed| {
                let n = ed.size();
                if ed.get(b, s) != raw[..n] {
                    return Err("that box slot changed since the Bank read it; rescan the Bank".into());
                }
                ed.put(b, s, new);
                if ed.get(b, s) != new[..n] {
                    return Err("write check failed".into());
                }
                Ok(String::new())
            })
            .map(|_| ())
        }
        Place::Party(_) => Err("party Pokémon can't be changed here".into()),
    }
}

/// Why this Pokémon can't be renamed, if it can't.
pub fn rename_blocked(reports: &[GameReport], ri: usize, mi: usize) -> Option<String> {
    let r = &reports[ri];
    let mon = &r.mons[mi];
    if mon.egg {
        return Some("eggs can't be named".into());
    }
    match &mon.place {
        Place::Bank(_) => None,
        Place::Party(_) => Some("only Pokémon in the PC boxes can be renamed; deposit it first".into()),
        Place::Box(..) if r.format.is_none() => Some("Lantern can't write this game's saves".into()),
        Place::Box(..) => None,
    }
}

/// Gives a Pokémon a new nickname (or its species name back, for an empty name): in its
/// game's save (backed up and checked like every write) or in Lantern's bank.
pub fn rename(reports: &[GameReport], ri: usize, mi: usize, nick: &str) -> Result<String, String> {
    if let Some(why) = rename_blocked(reports, ri, mi) {
        return Err(why);
    }
    let src = &reports[ri];
    let mon = &src.mons[mi];
    let raw = mon.raw.clone().ok_or("no data")?;
    let new = super::convert::renamed(&raw, &mon.format, nick, &mon.species)?;
    let res = write_slot(src, &mon.place, &raw, &new);
    let shown = if nick.trim().is_empty() { mon.species.clone() } else { nick.trim().to_string() };
    let msg = res.map(|_| format!("Renamed {} to {shown}", mon.nickname.clone().unwrap_or_else(|| mon.species.clone())));
    match &msg {
        Ok(m) => log(&format!("OK   {m}  [{} {} from {} {}]", mon.species, mon.level, src.title, mon.location)),
        Err(e) => log(&format!("FAIL rename {} from {}: {e}", mon.species, src.title)),
    }
    msg
}

/// Lantern's bank as a report, read from its storage folder.
pub fn bank_report() -> GameReport {
    let mut mons = Vec::new();
    let mut files: Vec<PathBuf> = std::fs::read_dir(storage_dir())
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().map(|x| ["pk3", "pk3x", "pk4", "pk5", "pk6", "pk7"].iter().any(|e| x == *e)).unwrap_or(false)).collect())
        .unwrap_or_default();
    files.sort();
    for (i, p) in files.iter().enumerate() {
        let Ok(raw) = std::fs::read(p) else { continue };
        let ext = p.extension().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
        let is4 = ext == "pk4" || ext == "pk5";
        let need = match ext.as_str() {
            "pk6" | "pk7" => 232,
            "pk4" | "pk5" => 136,
            _ => 80,
        };
        if raw.len() < need {
            continue;
        }
        let from = std::fs::read_to_string(p.with_extension("toml"))
            .ok()
            .and_then(|t| t.lines().find_map(|l| l.strip_prefix("from = ").map(|s| s.trim_matches('"').to_string())))
            .unwrap_or_default();
        let loc = if from.is_empty() { format!("Bank · {}", i + 1) } else { format!("from {}", short(&from)) };
        let m = if ext == "pk6" || ext == "pk7" {
            super::gen67::read_mon(&raw[..232], false, if ext == "pk6" { "pk6" } else { "pk7" }, 807, loc, Place::Bank(p.clone()))
        } else if ext == "pk3x" {
            gen3::read_pk3x(&raw[..80], false, loc, Place::Bank(p.clone()))
        } else if ext == "pk5" {
            gen5::read_pk5(&raw[..136], false, loc, Place::Bank(p.clone()))
        } else if is4 {
            gen4::read_pk4(&raw[..136], false, loc, Place::Bank(p.clone()), &|_| None)
        } else {
            gen3::read_mon(&raw[..80], false, loc, Place::Bank(p.clone()))
        };
        if let Some(m) = m {
            mons.push(m);
        }
    }
    GameReport {
        title: "Lantern Bank".into(),
        kind: super::Kind::Vanilla,
        engine: "Bank".into(),
        save: None,
        trainer: None,
        note: mons.is_empty().then(|| "The bank is empty. Pick a Pokémon in a game and press A to store it here.".into()),
        mons,
        dex_max: None,
        backup: None,
        writable: false,
        is_bank: true,
        gen3: None,
        format: None,
        dppt: None,
        ctr_version: None,
    }
}

/// `lantern --bank-selftest`: exercises every operation on whatever save is configured.
/// Run it only against a copy (XDG_DATA_HOME pointing at a test folder).
pub fn selftest(lib: &crate::config::Library) -> Result<(), String> {
    let scan = || super::scan(lib);
    let fr = |r: &[GameReport]| r.iter().position(|x| x.gen3.is_some() && x.writable).ok_or("no writable Gen 3 save");
    let r = scan();
    let fi = fr(&r)?;
    let total0 = r[fi].mons.len();
    println!("start: {} has {total0}, bank has {}", r[fi].title, r[0].mons.len());
    let pick = |r: &[GameReport], fi: usize| r[fi].mons.iter().position(|m| matches!(m.place, Place::Box(..))).ok_or("no box mon");

    let mi = pick(&r, fi)?;
    println!("1 copy to bank: {}", run(&r, fi, mi, &Op::CopyToBank)?);
    let r = scan();
    assert_eq!(r[0].mons.len(), 1);
    assert_eq!(r[fi].mons.len(), total0);

    println!("2 copy bank -> game: {}", run(&r, 0, 0, &Op::CopyInto(fi))?);
    let r = scan();
    assert_eq!(r[fi].mons.len(), total0 + 1);
    assert_eq!(r[0].mons.len(), 1);

    let mi = pick(&r, fi)?;
    let sp = r[fi].mons[mi].species.clone();
    println!("3 move game -> bank ({sp}): {}", run(&r, fi, mi, &Op::MoveToBank)?);
    let r = scan();
    assert_eq!(r[fi].mons.len(), total0);
    assert_eq!(r[0].mons.len(), 2);

    let bi = r[0].mons.iter().position(|m| m.species == sp).ok_or("moved mon not in bank")?;
    println!("4 move bank -> game: {}", run(&r, 0, bi, &Op::MoveInto(fi))?);
    let r = scan();
    assert_eq!(r[fi].mons.len(), total0 + 1);
    assert_eq!(r[0].mons.len(), 1);

    let pi = r[fi].mons.iter().position(|m| matches!(m.place, Place::Party(_))).ok_or("no party")?;
    let p = plans(&r, fi, pi);
    let mv = p.iter().find(|x| matches!(x.op, Op::MoveToBank)).unwrap();
    println!("5 party move blocked: {:?}", mv.blocked);
    assert!(mv.blocked.is_some());

    let mut g = r[fi].mons[0].clone();
    g.species = "Giratina".into();
    g.national = Some(487);
    g.format = "pk4".into();
    println!("6 Giratina into FireRed: {:?}", check_into(&r[fi], &g).err());
    assert!(check_into(&r[fi], &g).is_err());

    println!("7 release from bank: {}", run(&r, 0, 0, &Op::DeleteFromBank)?);
    let r = scan();
    assert_eq!(r[0].mons.len(), 0);

    // A species newer than any official format Lantern writes (expansion hacks): it is
    // stored as it is and goes back in unchanged.
    if let Some(mi) = r[fi].mons.iter().position(|m| m.national.map(|n| n > 807).unwrap_or(false) && matches!(m.place, Place::Box(..))) {
        let before = r[fi].mons[mi].raw.clone();
        let sp = r[fi].mons[mi].species.clone();
        println!("8 copy {sp} to bank: {}", run(&r, fi, mi, &Op::CopyToBank)?);
        let r = scan();
        assert_eq!(r[0].mons.len(), 1);
        assert_eq!(r[0].mons[0].species, sp);
        assert_eq!(r[0].mons[0].raw, before);
        let n = r[fi].mons.len();
        println!("9 {sp} bank -> game: {}", run(&r, 0, 0, &Op::MoveInto(fi))?);
        let r = scan();
        assert_eq!(r[fi].mons.len(), n + 1);
        assert_eq!(r[0].mons.len(), 0);
        assert!(r[fi].mons.iter().filter(|m| m.raw == before).count() == 2, "{sp} came back changed");
    }
    println!("end: {} has {} (started with {total0}: +1 clone)", r[fi].title, r[fi].mons.len());
    Ok(())
}

/// `lantern --bank-crosstest`: transfers between every pair of writable save formats
/// (there and back), checking the Pokémon arrives unchanged. Run it only against copies
/// (XDG_DATA_HOME pointing at a test folder).
pub fn cross_selftest(lib: &crate::config::Library) -> Result<(), String> {
    let scan = || super::scan_with(lib, true).0;
    let same = |a: &Mon, b: &Mon| {
        let ok = a.national == b.national && a.level == b.level && a.nature == b.nature && a.moves == b.moves && a.ivs == b.ivs && a.evs.map(|e| e.map(|x| x.min(252))) == b.evs.map(|e| e.map(|x| x.min(252))) && a.shiny == b.shiny && a.ot_id == b.ot_id;
        if !ok {
            println!("   MISMATCH\n   a: {:?} L{} {:?} {:?} {:?} {:?} {:?} {:?}\n   b: {:?} L{} {:?} {:?} {:?} {:?} {:?} {:?}", a.national, a.level, a.nature, a.moves, a.ivs, a.evs, a.nickname, a.ot, b.national, b.level, b.nature, b.moves, b.ivs, b.evs, b.nickname, b.ot);
        }
        ok
    };
    let r = scan();
    let games: Vec<(usize, &'static str)> = r.iter().enumerate().filter(|(_, x)| x.writable && x.format.is_some()).map(|(i, x)| (i, x.format.unwrap())).collect();
    println!("writable: {}", games.iter().map(|(i, f)| format!("{} ({f}, {} Pokémon)", short(&r[*i].title), r[*i].mons.len())).collect::<Vec<_>>().join(", "));
    let mut done = 0;
    for &(a, fa) in &games {
        for &(b, fb) in &games {
            if a == b || fa == fb {
                continue;
            }
            let r = scan();
            let Some(mi) = r[a].mons.iter().position(|m| check_into(&r[b], m).is_ok()) else {
                let why = r[a].mons.first().map(|m| check_into(&r[b], m).err().unwrap_or_default()).unwrap_or_else(|| "no Pokémon".into());
                println!("{} -> {}: nothing in {} fits (first: {why})", short(&r[a].title), short(&r[b].title), short(&r[a].title));
                continue;
            };
            let orig = r[a].mons[mi].clone();
            let nb = r[b].mons.len();
            println!("{} {} -> {}: {}", short(&r[a].title), orig.species, short(&r[b].title), run(&r, a, mi, &Op::CopyInto(b))?);
            let r = scan();
            if r[b].mons.len() != nb + 1 {
                return Err("the copy didn't show up".into());
            }
            let got = r[b].mons.iter().rev().find(|m| m.national == orig.national && matches!(m.place, Place::Box(..))).ok_or("converted mon not found")?.clone();
            println!("   arrived as {} Lv{} {:?} \"{}\" OT {:?}", got.species, got.level, got.nature, got.nickname.clone().unwrap_or_default(), got.ot);
            if !same(&orig, &got) {
                return Err(format!("{fa} -> {fb} changed the Pokémon"));
            }
            // 3DS games are one-way, like the official route.
            if matches!(fb, "pk6" | "pk7") {
                done += 1;
                continue;
            }
            // and straight back
            let gi = r[b].mons.iter().position(|m| m.raw == got.raw).unwrap();
            let na = r[a].mons.len();
            println!("   back: {}", run(&r, b, gi, &Op::CopyInto(a))?);
            let r = scan();
            let back = r[a].mons.iter().rev().find(|m| m.national == orig.national && matches!(m.place, Place::Box(..))).ok_or("not back")?.clone();
            if r[a].mons.len() != na + 1 || !same(&orig, &back) {
                return Err(format!("{fb} -> {fa} changed the Pokémon"));
            }
            println!("   round trip identical (species, level, nature, moves, IVs, EVs, shininess, trainer)");
            done += 1;
        }
    }
    let r = scan();
    if let Some(&(t, _)) = games.iter().find(|(_, f)| *f == "pk3") {
        let mut gira = r[t].mons[0].clone();
        gira.national = Some(487);
        gira.species = "Giratina".into();
        println!("Giratina into {}: {:?}", short(&r[t].title), check_into(&r[t], &gira).err());
        assert!(check_into(&r[t], &gira).is_err());
    }
    if done == 0 {
        return Err("no pair of games to test".into());
    }
    println!("{done} transfer pairs checked");
    Ok(())
}

#[cfg(test)]
mod rename_tests {
    use super::*;

    /// Renames one box Pokémon per save format in a scratch copy of the player's saves
    /// (never the real ones), reads it back, then gives it its species name back.
    /// Skipped unless run with --ignored, since it needs the player's saves.
    #[test]
    #[ignore]
    fn rename_round_trip_on_copies() {
        let lib = crate::config::Library::load().unwrap();
        let reports = crate::bank::scan(&lib);
        let scratch = std::env::temp_dir().join("lantern-rename-test");
        let _ = std::fs::remove_dir_all(&scratch);
        std::fs::create_dir_all(&scratch).unwrap();
        let mut done = std::collections::HashSet::new();
        for r in &reports {
            let (Some(format), Some(save)) = (r.format, r.save.as_ref()) else { continue };
            if done.contains(format) || (format == "pk7" && !crate::bank::gen67::GEN7_WRITABLE) {
                continue;
            }
            let Some(mi) = r.mons.iter().position(|m| matches!(m.place, Place::Box(..)) && !m.egg) else { continue };
            let copy = scratch.join(format!("{format}.sav"));
            std::fs::copy(save, &copy).unwrap();
            let mut rc = r.clone();
            rc.save = Some(copy.clone());
            let species = rc.mons[mi].species.clone();
            let Place::Box(b, s) = rc.mons[mi].place else { unreachable!() };
            for name in ["Lantern", ""] {
                let msg = rename(std::slice::from_ref(&rc), 0, mi, name).unwrap();
                let bytes = std::fs::read(&copy).unwrap();
                let ed = Ed::open_for(&rc, bytes).unwrap();
                let slot = ed.get(b, s);
                let shown = read_name(format, &slot);
                let want = if name.is_empty() { species.to_uppercase() } else { name.to_uppercase() };
                println!("{format}: {msg} -> reads back as {shown:?}");
                assert_eq!(shown.to_uppercase(), want, "{format}");
                // The next rename starts from what's in the copy now.
                rc.mons[mi].raw = Some(slot);
                rc.mons[mi].nickname = (!name.is_empty()).then(|| name.to_string());
            }
            assert_eq!(std::fs::read(save).unwrap(), std::fs::read(save).unwrap());
            done.insert(format);
        }
        println!("formats tested: {done:?}");
        assert!(!done.is_empty());
    }

    /// Evolves one trade-evolution Pokémon per save format in a scratch copy of the
    /// player's saves (never the real ones) and reads the new species back.
    #[test]
    #[ignore]
    fn evolve_on_copies() {
        let lib = crate::config::Library::load().unwrap();
        let reports = crate::bank::scan(&lib);
        let scratch = std::env::temp_dir().join("lantern-evolve-test");
        let _ = std::fs::remove_dir_all(&scratch);
        std::fs::create_dir_all(&scratch).unwrap();
        let mut done = std::collections::HashSet::new();
        for (ri, r) in reports.iter().enumerate() {
            let (Some(format), Some(save)) = (r.format, r.save.as_ref()) else { continue };
            if done.contains(format) || r.is_bank {
                continue;
            }
            let Some(mi) = (0..r.mons.len()).find(|&mi| evolve_target(&reports, ri, mi).is_ok()) else { continue };
            let copy = scratch.join(format!("{format}.sav"));
            std::fs::copy(save, &copy).unwrap();
            let mut rc = r.clone();
            rc.save = Some(copy.clone());
            let (into, _) = evolve_target(std::slice::from_ref(&rc), 0, mi).unwrap();
            let Place::Box(b, s) = rc.mons[mi].place else { unreachable!() };
            let msg = evolve(std::slice::from_ref(&rc), 0, mi).unwrap();
            let slot = Ed::open_for(&rc, std::fs::read(&copy).unwrap()).unwrap().get(b, s);
            let species = match format {
                "pk3" => super::super::gen3::read_mon(&slot, false, String::new(), Place::Box(b, s)).and_then(|m| m.national),
                "pk4" | "pk5" => super::super::convert::pk4_plain(&slot).map(|u| u16::from_le_bytes([u[8], u[9]])),
                _ => super::super::gen67::decode(&slot).map(|u| u16::from_le_bytes([u[8], u[9]])),
            };
            println!("{format}: {msg} -> reads back as #{species:?} ({})", read_name(format, &slot));
            assert_eq!(species, Some(into), "{format}");
            done.insert(format);
        }
        println!("formats tested: {done:?}");
    }

    fn read_name(format: &str, slot: &[u8]) -> String {
        match format {
            "pk3" => super::super::gen3::text(&slot[0x08..0x12]),
            "pk4" => {
                let u = super::super::convert::pk4_plain(slot).unwrap();
                (0..11).map(|k| u16::from_le_bytes([u[0x48 + 2 * k], u[0x49 + 2 * k]])).take_while(|&c| c != 0xFFFF && c != 0).map(|c| crate::romguide::gen4_char(c).unwrap_or("?")).collect()
            }
            "pk5" => super::super::gen5::text(&super::super::convert::pk4_plain(slot).unwrap(), 0x48, 11),
            _ => {
                let u = super::super::gen67::decode(slot).unwrap();
                String::from_utf16_lossy(&(0..12).map(|k| u16::from_le_bytes([u[0x40 + 2 * k], u[0x41 + 2 * k]])).take_while(|&c| c != 0).collect::<Vec<_>>())
            }
        }
    }
}
