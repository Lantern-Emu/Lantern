//! Save profiles: several independent saves per emulated game.
//!
//! "Main" is the original save (saves/<rom>.srm, states/<rom>.state[2-5]), so existing saves
//! keep working. Other profiles are separate files (saves/<rom>@<name>.srm and
//! states/<rom>@<name>.state); they never share a file, so they can't overwrite each other.

use crate::config::{data_dir, expand, write_atomic, Game};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub const MAIN: &str = "Main";

#[derive(Serialize, Deserialize, Default)]
struct Store {
    #[serde(default)]
    games: BTreeMap<String, Entry>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
struct Entry {
    #[serde(default)]
    favorite: Option<String>,
    /// The save picked to play (LB / RB, the game menu, or the last one launched).
    #[serde(default)]
    current: Option<String>,
    /// Profiles created empty (no save file yet).
    #[serde(default)]
    extra: Vec<String>,
    /// Display names the player gave saves (profile → nickname). Files keep their names.
    #[serde(default)]
    nicknames: BTreeMap<String, String>,
    /// The save another emulator keeps for this game (RetroArch's, say), which the Main
    /// save is kept the same as (`sync_shared`).
    #[serde(default)]
    shared: Option<String>,
}

fn store_path() -> PathBuf {
    data_dir().join("profiles.toml")
}

fn load() -> Store {
    std::fs::read_to_string(store_path()).ok().and_then(|t| toml::from_str(&t).ok()).unwrap_or_default()
}

fn save(s: &Store) -> Result<(), String> {
    let t = toml::to_string(s).map_err(|e| e.to_string())?;
    write_atomic(&store_path(), t.as_bytes()).map_err(|e| e.to_string())
}

/// Games whose saves Lantern manages itself (battery saves of emulated games).
pub fn supported(g: &Game) -> bool {
    matches!(g.system.as_str(), "gba" | "gb" | "gbc" | "nds")
}

fn stem(g: &Game) -> String {
    expand(&g.path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The names other emulators save this game under: the ROM's, and the archive's for a
/// game that came in a zip / 7z (RetroArch names saves after the archive).
fn stems(g: &Game) -> Vec<String> {
    let mut v = vec![stem(g)];
    if let Some(a) = g.archive.as_deref().map(expand).and_then(|a| a.file_stem().map(|s| s.to_string_lossy().into_owned())) {
        if !v.contains(&a) {
            v.insert(0, a);
        }
    }
    v
}

pub fn sram_path(g: &Game, profile: &str) -> PathBuf {
    let s = stem(g);
    let name = if profile == MAIN { format!("{s}.srm") } else { format!("{s}@{profile}.srm") };
    data_dir().join("saves").join(name)
}

/// Save folders other emulators use: RetroArch (Flatpak, native, Steam, Windows, macOS;
/// its own `saves` and whatever `savefile_directory` retroarch.cfg names), EmuDeck,
/// DeSmuME, and the ROM's own folder (mGBA and most standalone emulators).
fn external_dirs(g: &Game) -> Vec<PathBuf> {
    let h = crate::config::home();
    let mut v: Vec<PathBuf> = Vec::new();
    let rom = g.archive.as_deref().map(expand).unwrap_or_else(|| expand(&g.path));
    if let Some(d) = rom.parent() {
        v.push(d.to_path_buf());
    }
    // EmuDeck / RetroDECK next to the ROM (an SD card has its own): their save folders.
    for a in rom.ancestors() {
        match a.file_name().map(|n| n.to_string_lossy()) {
            Some(n) if n == "Emulation" => {
                v.push(a.join("saves/retroarch/saves"));
                v.push(a.join("saves/melonds/saves"));
            }
            Some(n) if n == "retrodeck" => {
                if let Some(console) = rom.parent().and_then(|p| p.file_name()) {
                    v.push(a.join("saves").join(console));
                }
                v.push(a.join("saves"));
            }
            _ => {}
        }
    }
    let mut ra = vec![
        h.join(".var/app/org.libretro.RetroArch/config/retroarch"),
        h.join(".config/retroarch"),
        h.join(".local/share/Steam/steamapps/common/RetroArch"),
        h.join("Library/Application Support/RetroArch"),
    ];
    if let Some(c) = dirs::config_dir() {
        ra.push(c.join("RetroArch"));
    }
    for root in ra {
        v.push(root.join("saves"));
        let cfg = std::fs::read_to_string(root.join("retroarch.cfg")).unwrap_or_default();
        for line in cfg.lines() {
            if let Some(val) = line.strip_prefix("savefile_directory") {
                let val = val.trim_start().trim_start_matches('=').trim().trim_matches('"');
                if !val.is_empty() && val != "default" && !val.starts_with(':') {
                    v.push(expand(val));
                }
            }
        }
    }
    v.push(h.join("Emulation/saves/retroarch/saves"));
    v.push(h.join(".var/app/org.desmume.DeSmuME/config/desmume"));
    v
}

/// The newest save another emulator left for this game, if Lantern has none of its
/// own: same file name as the ROM, ending .srm, .sav or .dsv, in `external_dirs` or
/// one folder below them (RetroArch can sort saves by core).
pub fn external_save(g: &Game) -> Option<PathBuf> {
    find_external(g, &["srm", "sav", "dsv"])
}

fn find_external(g: &Game, exts: &[&str]) -> Option<PathBuf> {
    let mine = data_dir().join("saves");
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for d in external_dirs(g) {
        let mut look = vec![d.clone()];
        if let Ok(rd) = std::fs::read_dir(&d) {
            look.extend(rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()));
        }
        for dir in look {
            for s in stems(g) {
                for ext in exts {
                    let p = dir.join(format!("{s}.{ext}"));
                    if p.starts_with(&mine) || found.iter().any(|(_, q)| q == &p) {
                        continue;
                    }
                    if let Ok(m) = std::fs::metadata(&p) {
                        if m.is_file() && m.len() > 0 {
                            found.push((m.modified().unwrap_or(std::time::UNIX_EPOCH), p));
                        }
                    }
                }
            }
        }
    }
    found.into_iter().max_by_key(|(t, _)| *t).map(|(_, p)| p)
}

/// The save another emulator keeps for this game, which its Main save is kept the same
/// as (Settings → Share saves with other emulators). Picked once and remembered: the
/// newest .srm / .sav another emulator left for it, else (a Game Boy game in EmuDeck's
/// or RetroDECK's folders) where RetroArch will look for one. DeSmuME's .dsv files
/// hold more than the save, so they're only ever read (`external_save`).
pub fn shared_save(g: &Game) -> Option<PathBuf> {
    if !supported(g) || !crate::settings::get().share_saves {
        return None;
    }
    if let Some(s) = load().games.get(&g.title).and_then(|e| e.shared.clone()) {
        // On a card that's out: nothing to share with until it's back.
        let p = expand(&s);
        return p.parent().is_some_and(|d| d.is_dir()).then_some(p);
    }
    // Games with nothing to share with are looked at again only once a minute (the
    // Bank checks saves every few seconds).
    static NONE: std::sync::Mutex<BTreeMap<String, std::time::Instant>> = std::sync::Mutex::new(BTreeMap::new());
    if NONE.lock().ok().and_then(|m| m.get(&g.title).copied()).is_some_and(|t| t.elapsed().as_secs() < 60) {
        return None;
    }
    let Some(p) = find_external(g, &["srm", "sav"]).or_else(|| retroarch_save_for(g)) else {
        if let Ok(mut m) = NONE.lock() {
            m.insert(g.title.clone(), std::time::Instant::now());
        }
        return None;
    };
    let mut st = load();
    st.games.entry(g.title.clone()).or_default().shared = Some(crate::addgame::tilde(&p));
    let _ = save(&st);
    Some(p)
}

/// Where RetroArch will keep the save of a Game Boy game in EmuDeck's or RetroDECK's
/// folders, when it has none yet.
fn retroarch_save_for(g: &Game) -> Option<PathBuf> {
    if !matches!(g.system.as_str(), "gba" | "gb" | "gbc") {
        return None;
    }
    let rom = g.archive.as_deref().map(expand).unwrap_or_else(|| expand(&g.path));
    let name = format!("{}.srm", stems(g).first()?);
    let anc: Vec<&std::path::Path> = rom.ancestors().collect();
    // <root>/Emulation/roms/<console>/… → <root>/Emulation/saves/retroarch/saves
    if let Some(i) = anc.iter().position(|a| a.file_name().is_some_and(|n| n == "roms") && a.parent().and_then(|p| p.file_name()).is_some_and(|n| n == "Emulation")) {
        let d = anc[i].parent()?.join("saves/retroarch/saves");
        if d.is_dir() {
            return Some(d.join(name));
        }
    }
    // <root>/retrodeck/roms/<console>/… → <root>/retrodeck/saves/<console>
    if let Some(i) = anc.iter().position(|a| a.file_name().is_some_and(|n| n == "roms") && a.parent().and_then(|p| p.file_name()).is_some_and(|n| n == "retrodeck")) {
        let console = anc.get(i.checked_sub(1)?)?.file_name()?;
        let d = anc[i].parent()?.join("saves").join(console);
        if d.parent().is_some_and(|p| p.is_dir()) {
            return Some(d.join(name));
        }
    }
    None
}

/// What happened when a shared save was brought in step.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Synced {
    /// The other emulator's save was newer: Lantern's Main save is now a copy of it.
    Pulled,
    /// Lantern's was newer: the other emulator's save is now a copy of it.
    Pushed,
}

/// Brings this game's Main save and the one another emulator keeps for it in step:
/// the newer one wins, and the one it replaces is backed up first (the Bank's backups).
pub fn sync_shared(g: &Game) -> Option<Synced> {
    let theirs = shared_save(g)?;
    sync_pair(&g.title, &sram_path(g, MAIN), &theirs)
}

/// `sync_shared` for every game.
pub fn sync_all(lib: &crate::config::Library) -> usize {
    lib.games.iter().filter(|g| supported(g)).filter(|g| sync_shared(g).is_some()).count()
}

fn modified_at(p: &std::path::Path) -> Option<std::time::SystemTime> {
    let m = std::fs::metadata(p).ok()?;
    (m.is_file() && m.len() > 0).then(|| m.modified().ok()).flatten()
}

fn set_modified(p: &std::path::Path, t: std::time::SystemTime) {
    if let Ok(f) = std::fs::File::options().write(true).open(p) {
        let _ = f.set_modified(t);
    }
}

/// Makes `ours` and `theirs` the same file, newest wins. After a copy both have the
/// same modified time, so an unchanged pair is skipped without reading either.
pub fn sync_pair(title: &str, ours: &std::path::Path, theirs: &std::path::Path) -> Option<Synced> {
    sync_files(ours, theirs, |p| crate::bank::backup(title, p).map(|_| ()))
}

fn sync_files(ours: &std::path::Path, theirs: &std::path::Path, backup: impl Fn(&std::path::Path) -> Result<(), String>) -> Option<Synced> {
    // A save that's a link (EmuDeck links folders) is written where it really is.
    let theirs = theirs.canonicalize().unwrap_or_else(|_| theirs.to_path_buf());
    let (mo, mt) = (modified_at(ours), modified_at(&theirs));
    let pull = match (mo, mt) {
        (None, None) => return None,
        (Some(a), Some(b)) if a == b => return None,
        (None, Some(_)) => true,
        (Some(_), None) => false,
        (Some(a), Some(b)) => b > a,
    };
    if mo.is_some() && mt.is_some() && std::fs::read(ours).ok() == std::fs::read(&theirs).ok() {
        set_modified(ours, mt?);
        set_modified(&theirs, mt?);
        return None;
    }
    let (from, to, when) = if pull { (theirs.as_path(), ours, mt?) } else { (ours, theirs.as_path(), mo?) };
    let bytes = std::fs::read(from).ok()?;
    // An empty file isn't a save: nothing to keep.
    if modified_at(to).is_some() {
        if let Err(e) = backup(to) {
            eprintln!("lantern: not replacing {} (no backup: {e})", to.display());
            return None;
        }
    }
    if let Err(e) = write_atomic(to, &bytes) {
        eprintln!("lantern: couldn't copy {} to {}: {e}", from.display(), to.display());
        return None;
    }
    set_modified(to, when);
    eprintln!("lantern: save {} → {}", from.display(), to.display());
    Some(if pull { Synced::Pulled } else { Synced::Pushed })
}

/// "RetroArch", "DeSmuME"… for a save `external_save` found.
pub fn external_source(p: &std::path::Path) -> &'static str {
    let s = p.to_string_lossy().to_lowercase();
    if s.contains("retroarch") {
        "RetroArch"
    } else if s.contains("desmume") || s.ends_with(".dsv") {
        "DeSmuME"
    } else {
        "the ROM's folder"
    }
}

/// Save-state slots per save profile.
pub const STATE_SLOTS: usize = 5;

/// Save-state slot `slot` (1 to STATE_SLOTS) of a profile. Slot 1 keeps the file name
/// states had before there were slots.
pub fn state_path(g: &Game, profile: &str, slot: usize) -> PathBuf {
    let s = stem(g);
    let base = if profile == MAIN { format!("{s}.state") } else { format!("{s}@{profile}.state") };
    let name = if slot <= 1 { base } else { format!("{base}{slot}") };
    data_dir().join("states").join(name)
}

/// All profiles for a game: Main first, then the rest alphabetically.
pub fn list(g: &Game) -> Vec<String> {
    let mut v: Vec<String> = load().games.get(&g.title).map(|e| e.extra.clone()).unwrap_or_default();
    let prefix = format!("{}@", stem(g));
    for e in std::fs::read_dir(data_dir().join("saves")).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if let Some(p) = n.strip_prefix(&prefix).and_then(|r| r.strip_suffix(".srm")) {
            if !v.iter().any(|x| x == p) {
                v.push(p.to_string());
            }
        }
    }
    v.sort();
    v.retain(|p| p != MAIN);
    v.insert(0, MAIN.into());
    v
}

pub fn favorite(g: &Game) -> String {
    let fav = load().games.get(&g.title).and_then(|e| e.favorite.clone());
    match fav {
        Some(f) if list(g).contains(&f) => f,
        _ => MAIN.into(),
    }
}

pub fn set_favorite(g: &Game, p: &str) -> Result<(), String> {
    let mut s = load();
    let e = s.games.entry(g.title.clone()).or_default();
    e.favorite = Some(p.to_string());
    e.current = Some(p.to_string());
    save(&s)
}

/// The save this game plays and the Bank shows: the one last picked, else the favorite.
pub fn current(g: &Game) -> String {
    let cur = load().games.get(&g.title).and_then(|e| e.current.clone());
    match cur {
        Some(c) if list(g).contains(&c) => c,
        _ => favorite(g),
    }
}

pub fn set_current(g: &Game, p: &str) -> Result<(), String> {
    let mut s = load();
    s.games.entry(g.title.clone()).or_default().current = Some(p.to_string());
    save(&s)
}

/// The nickname the player gave this save, if any.
pub fn nickname(g: &Game, p: &str) -> Option<String> {
    load().games.get(&g.title).and_then(|e| e.nicknames.get(p).cloned())
}

/// What to call a save on screen: its nickname, else its profile name.
pub fn label(g: &Game, p: &str) -> String {
    nickname(g, p).unwrap_or_else(|| p.to_string())
}

/// Names a save; an empty nickname clears it.
pub fn set_nickname(g: &Game, p: &str, nick: &str) -> Result<(), String> {
    let mut s = load();
    let e = s.games.entry(g.title.clone()).or_default();
    let nick = nick.trim();
    if nick.is_empty() || nick == p {
        e.nicknames.remove(p);
    } else {
        e.nicknames.insert(p.to_string(), nick.to_string());
    }
    save(&s)
}

/// Last time a profile's save changed (None: never saved yet).
pub fn modified(g: &Game, p: &str) -> Option<chrono::DateTime<chrono::Local>> {
    std::fs::metadata(sram_path(g, p)).and_then(|m| m.modified()).ok().map(chrono::DateTime::from)
}

fn clean_name(name: &str) -> String {
    name.chars().map(|c| if "/\\:*?\"<>|@".contains(c) { '-' } else { c }).collect::<String>().trim().to_string()
}

/// A new profile, empty or copied from `from`. Never replaces an existing one.
pub fn create(g: &Game, name: &str, from: Option<&str>) -> Result<String, String> {
    let mut name = clean_name(name);
    if name.is_empty() {
        name = "Save".into();
    }
    let existing = list(g);
    let base = name.clone();
    let mut n = 2;
    while existing.contains(&name) {
        name = format!("{base} {n}");
        n += 1;
    }
    if let Some(f) = from {
        if let Ok(b) = std::fs::read(sram_path(g, f)) {
            write_atomic(&sram_path(g, &name), &b).map_err(|e| e.to_string())?;
        }
    }
    let mut s = load();
    let e = s.games.entry(g.title.clone()).or_default();
    if !e.extra.contains(&name) {
        e.extra.push(name.clone());
    }
    save(&s)?;
    Ok(name)
}

/// Writes save bytes into a brand-new profile (used by Import).
pub fn import(g: &Game, name: &str, bytes: &[u8]) -> Result<String, String> {
    let n = create(g, name, None)?;
    write_atomic(&sram_path(g, &n), bytes).map_err(|e| e.to_string())?;
    Ok(n)
}

/// Removes a profile. Its files are moved into the bank backups folder, not deleted.
pub fn delete(g: &Game, p: &str) -> Result<(), String> {
    if p == MAIN {
        return Err("the Main save can't be deleted here".into());
    }
    let dir = crate::bank::backup_root().join("deleted profiles").join(g.title.replace('/', "-"));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H%M%S");
    let states = (1..=STATE_SLOTS).map(|n| state_path(g, p, n));
    for src in std::iter::once(sram_path(g, p)).chain(states) {
        if src.exists() {
            let dest = dir.join(format!("{stamp}-{}", src.file_name().unwrap_or_default().to_string_lossy()));
            std::fs::rename(&src, &dest).or_else(|_| std::fs::copy(&src, &dest).map(|_| ()).and_then(|_| std::fs::remove_file(&src))).map_err(|e| e.to_string())?;
        }
    }
    let mut s = load();
    if let Some(e) = s.games.get_mut(&g.title) {
        e.extra.retain(|x| x != p);
        e.nicknames.remove(p);
        if e.favorite.as_deref() == Some(p) {
            e.favorite = None;
        }
        if e.current.as_deref() == Some(p) {
            e.current = None;
        }
    }
    save(&s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, SystemTime};

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lantern-share-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn write_at(p: &std::path::Path, b: &[u8], t: SystemTime) {
        std::fs::write(p, b).unwrap();
        set_modified(p, t);
    }

    #[test]
    fn newer_save_wins_and_the_other_is_backed_up() {
        let d = dir("newer");
        let (ours, theirs) = (d.join("ours.srm"), d.join("theirs.srm"));
        let t0 = SystemTime::now() - Duration::from_secs(3600);
        write_at(&ours, b"lantern", t0);
        write_at(&theirs, b"retroarch", t0 + Duration::from_secs(60));
        let backed = std::cell::RefCell::new(Vec::new());
        let r = sync_files(&ours, &theirs, |p| {
            backed.borrow_mut().push(std::fs::read(p).unwrap());
            Ok(())
        });
        assert_eq!(r, Some(Synced::Pulled));
        assert_eq!(std::fs::read(&ours).unwrap(), b"retroarch");
        assert_eq!(backed.borrow().as_slice(), [b"lantern".to_vec()]);
        // In step now: nothing more to do, and nothing read.
        assert_eq!(sync_files(&ours, &theirs, |_| panic!("no backup expected")), None);
        // Lantern saves again: it goes the other way.
        write_at(&ours, b"lantern 2", t0 + Duration::from_secs(120));
        assert_eq!(sync_files(&ours, &theirs, |_| Ok(())), Some(Synced::Pushed));
        assert_eq!(std::fs::read(&theirs).unwrap(), b"lantern 2");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_missing_or_empty_side_is_filled_without_backup() {
        let d = dir("missing");
        let (ours, theirs) = (d.join("ours.srm"), d.join("sub/theirs.srm"));
        std::fs::create_dir_all(d.join("sub")).unwrap();
        write_at(&ours, b"save", SystemTime::now());
        assert_eq!(sync_files(&ours, &theirs, |_| panic!("nothing to back up")), Some(Synced::Pushed));
        assert_eq!(std::fs::read(&theirs).unwrap(), b"save");
        std::fs::write(&ours, b"").unwrap();
        // An empty file isn't a save: the other one is copied over it.
        assert_eq!(sync_files(&ours, &theirs, |_| panic!("nothing to back up")), Some(Synced::Pulled));
        assert_eq!(std::fs::read(&ours).unwrap(), b"save");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn same_bytes_only_line_up_the_times() {
        let d = dir("same");
        let (ours, theirs) = (d.join("a.srm"), d.join("b.srm"));
        let t0 = SystemTime::now() - Duration::from_secs(600);
        write_at(&ours, b"x", t0);
        write_at(&theirs, b"x", t0 + Duration::from_secs(5));
        assert_eq!(sync_files(&ours, &theirs, |_| panic!("no copy")), None);
        assert_eq!(modified_at(&ours), modified_at(&theirs));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn retroarch_save_for_emudeck_and_retrodeck() {
        let d = dir("ra");
        std::fs::create_dir_all(d.join("Emulation/roms/gba")).unwrap();
        std::fs::create_dir_all(d.join("Emulation/saves/retroarch/saves")).unwrap();
        std::fs::create_dir_all(d.join("retrodeck/roms/gbc")).unwrap();
        std::fs::create_dir_all(d.join("retrodeck/saves")).unwrap();
        let g = |p: PathBuf, sys: &str, archive: Option<PathBuf>| Game { title: "T".into(), system: sys.into(), path: p.to_string_lossy().into_owned(), archive: archive.map(|a| a.to_string_lossy().into_owned()), ..Default::default() };
        let emu = g(d.join("Emulation/roms/gba/Pokemon - Unbound.gba"), "gba", None);
        assert_eq!(retroarch_save_for(&emu), Some(d.join("Emulation/saves/retroarch/saves/Pokemon - Unbound.srm")));
        // A zipped game: RetroArch names the save after the zip.
        let zipped = g(d.join("cache/Inner Name.gba"), "gba", Some(d.join("Emulation/roms/gba/Crystal Dust.zip")));
        assert_eq!(retroarch_save_for(&zipped), Some(d.join("Emulation/saves/retroarch/saves/Crystal Dust.srm")));
        let rd = g(d.join("retrodeck/roms/gbc/Crystal.gbc"), "gbc", None);
        assert_eq!(retroarch_save_for(&rd), Some(d.join("retrodeck/saves/gbc/Crystal.srm")));
        // DS games aren't given a new RetroArch save (EmuDeck plays them in melonDS).
        let ds = g(d.join("Emulation/roms/nds/Platinum.nds"), "nds", None);
        assert_eq!(retroarch_save_for(&ds), None);
        let _ = std::fs::remove_dir_all(&d);
    }
}
