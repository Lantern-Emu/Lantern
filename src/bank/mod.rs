//! Bank: reads the Pokémon in every game's save and moves them between games.
//!
//! Every scan first copies each save it is about to read into
//! ~/.local/share/lantern/bank/backups/<game>/ (only when it changed since the last
//! copy), so there is always a restore point before anything touches a save.

pub mod analyze;
pub mod dex;
pub mod essentials;
pub mod evolve;
pub mod gen3;
pub mod convert;
pub mod gen4;
pub mod gen5;
pub mod gen67;
pub mod marshal;
pub mod memecrypto;
pub mod ops;

use crate::config::{data_dir, expand, Game, Library};
use std::path::{Path, PathBuf};

/// Where a Pokémon sits.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    Party(usize),
    /// box index, slot index (0-based)
    Box(usize, usize),
    /// A file in Lantern's own bank.
    Bank(PathBuf),
}

/// One Pokémon from any game, in a common shape.
#[derive(Clone, Debug)]
pub struct Mon {
    pub national: Option<u16>,
    pub species: String,
    pub nickname: Option<String>,
    pub level: u8,
    pub shiny: bool,
    pub egg: bool,
    pub nature: Option<String>,
    /// Its ability, and whether that's its species' hidden ability (None where the
    /// save doesn't say: Gen 3 and 4 had no hidden abilities, so false there).
    pub ability: Option<String>,
    pub hidden_ability: Option<bool>,
    pub item: Option<String>,
    pub moves: Vec<String>,
    /// HP Atk Def SpA SpD Spe
    pub ivs: Option<[u8; 6]>,
    pub evs: Option<[u8; 6]>,
    pub ot: Option<String>,
    pub ot_id: Option<u32>,
    /// "Party 2", "Box 3 · 14"
    pub location: String,
    pub place: Place,
    pub problem: Option<String>,
    /// "pk3", "essentials", ...
    pub format: String,
    /// The game's own bytes for this Pokémon, where the format has them.
    pub raw: Option<Vec<u8>>,
    /// Alternate form (0 = the usual one): Alolan forms, Rotom's appliances, Unown letters…
    pub form: u8,
    /// Female: picks PokéSprite's female icon for species that look different.
    pub female: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// Official game whose save format is fully known (read and, later, write).
    Vanilla,
    /// Fan game on a known engine: readable, writing needs care.
    FanGame,
    Unsupported,
}

#[derive(Clone)]
pub struct GameReport {
    pub title: String,
    pub kind: Kind,
    /// e.g. "FireRed", "Essentials", "Gen 4 (hack)"
    pub engine: String,
    pub save: Option<PathBuf>,
    pub trainer: Option<String>,
    pub mons: Vec<Mon>,
    /// Why there is nothing to show, when there isn't.
    pub note: Option<String>,
    /// Highest National Dex number the game can hold (None = unknown).
    pub dex_max: Option<u16>,
    pub backup: Option<PathBuf>,
    /// Lantern can safely write this save (vanilla Gen 3 that read cleanly).
    pub writable: bool,
    pub is_bank: bool,
    pub gen3: Option<gen3::Game>,
    /// The Pokémon format this save holds ("pk3", "pk4") when Lantern can write it.
    pub format: Option<&'static str>,
    /// Diamond / Pearl / Platinum game code (their saves differ from HeartGold's).
    pub dppt: Option<Vec<u8>>,
    /// 3DS games: which one (for its save layout and trainer card).
    pub ctr_version: Option<&'static str>,
}

impl GameReport {
    fn new(g: &Game, kind: Kind, engine: &str) -> Self {
        GameReport {
            title: g.title.clone(),
            kind,
            engine: engine.into(),
            save: None,
            trainer: None,
            mons: Vec::new(),
            note: None,
            dex_max: None,
            backup: None,
            writable: false,
            is_bank: false,
            gen3: None,
            format: None,
            dppt: None,
            ctr_version: None,
        }
    }

    /// Can this game hold `m`? Some(true) yes, Some(false) no, None unknown.
    pub fn accepts(&self, m: &Mon) -> Option<bool> {
        match (m.national, self.dex_max) {
            (Some(n), Some(max)) => Some(n <= max),
            _ => None,
        }
    }
}

fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf29ce484222325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x100000001b3))
}

fn safe(s: &str) -> String {
    s.chars().map(|c| if "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect()
}

pub fn backup_root() -> PathBuf {
    data_dir().join("bank/backups")
}

/// Where a game's older backups are compressed into.
const ARCHIVE: &str = "older-backups.zip";

/// Copies `save` into the game's backup folder unless an identical copy is already there.
/// The newest few (Settings → Save backups kept) stay as plain files; older ones are
/// moved into older-backups.zip in the same folder.
pub fn backup(title: &str, save: &Path) -> Result<Option<PathBuf>, String> {
    let bytes = std::fs::read(save).map_err(|e| format!("backup read {}: {e}", save.display()))?;
    let dir = backup_root().join(safe(title));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let tag = format!("{:016x}", fnv(&bytes));
    let existing: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n != ARCHIVE)).collect())
        .unwrap_or_default();
    if existing.iter().any(|p| p.file_name().map(|n| n.to_string_lossy().contains(&tag)).unwrap_or(false)) {
        return Ok(None);
    }
    let name = format!(
        "{}-{}-{}",
        chrono::Local::now().format("%Y-%m-%d_%H%M%S"),
        tag,
        save.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "save".into())
    );
    let path = dir.join(name);
    crate::config::write_atomic(&path, &bytes).map_err(|e| e.to_string())?;
    archive_old(&dir);
    Ok(Some(path))
}

/// Moves all but the newest kept backups in `dir` into its older-backups.zip (each one
/// is only deleted after it reads back from the zip).
fn archive_old(dir: &Path) {
    let keep = crate::settings::get().backups_kept.max(1) as usize;
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_file() && p.file_name().is_some_and(|n| n != ARCHIVE)).collect())
        .unwrap_or_default();
    files.sort(); // names start with the date, so oldest first
    if files.len() <= keep {
        return;
    }
    let zip_path = dir.join(ARCHIVE);
    let old: Vec<PathBuf> = files[..files.len() - keep].to_vec();
    let added = (|| -> Result<Vec<PathBuf>, String> {
        let file = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&zip_path).map_err(|e| e.to_string())?;
        let mut z = if file.metadata().map(|m| m.len()).unwrap_or(0) > 0 {
            zip::ZipWriter::new_append(file).map_err(|e| e.to_string())?
        } else {
            zip::ZipWriter::new(file)
        };
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let mut done = Vec::new();
        for p in &old {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let bytes = std::fs::read(p).map_err(|e| e.to_string())?;
            z.start_file(name, opts).map_err(|e| e.to_string())?;
            std::io::Write::write_all(&mut z, &bytes).map_err(|e| e.to_string())?;
            done.push(p.clone());
        }
        z.finish().map_err(|e| e.to_string())?;
        Ok(done)
    })();
    let Ok(added) = added else { return };
    // Delete a plain copy only once the zip gives back the same bytes.
    let Ok(f) = std::fs::File::open(&zip_path) else { return };
    let Ok(mut z) = zip::ZipArchive::new(f) else { return };
    for p in added {
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let same = z.by_name(&name).ok().and_then(|mut e| {
            let mut b = Vec::new();
            std::io::Read::read_to_end(&mut e, &mut b).ok()?;
            Some(b)
        }) == std::fs::read(&p).ok();
        if same {
            let _ = std::fs::remove_file(&p);
        }
    }
}

/// Applies the backup setting to every game's backups (at startup and after it changes).
pub fn tidy_backups() {
    for e in std::fs::read_dir(backup_root()).into_iter().flatten().flatten() {
        if e.path().is_dir() {
            archive_old(&e.path());
        }
    }
}

fn is_blank(b: &[u8]) -> bool {
    b.iter().all(|&x| x == 0xFF || x == 0x00)
}

/// The save the Bank reads for an emulated game: the profile it plays (see `profiles::current`).
pub(crate) fn emu_save(g: &Game) -> PathBuf {
    crate::profiles::sram_path(g, &crate::profiles::current(g))
}

/// The save file a game's report comes from, if it has one Lantern can find.
fn save_file(lib: &Library, g: &Game) -> Option<PathBuf> {
    match g.system.as_str() {
        "gba" | "gb" | "gbc" | "nds" => Some(emu_save(g)),
        "3ds" => ctr_save(g),
        "wine" | "native" => {
            let exe = expand(&g.path);
            let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
            let prefix = (g.system == "wine").then(|| expand(g.prefix.as_deref().unwrap_or(&lib.wine_prefix)));
            essentials::save_candidates(&dir, prefix.as_deref())
                .into_iter()
                .find(|p| p.exists())
                .or_else(|| pc_save_candidates(lib, g).into_iter().next())
        }
        _ => None,
    }
}

/// Files that might be a PC game's save, newest first: save-like files in the game's
/// folder, and in folders named after it under the Wine prefix's AppData / Documents /
/// Saved Games.
fn pc_save_candidates(lib: &Library, g: &Game) -> Vec<PathBuf> {
    // The walk below can stat thousands of files (a fan game's Graphics folders), and the
    // Bank rescans every few seconds while the Dex is open: the files found are kept
    // for a while, and only their sizes and times are checked again in between.
    type Found = Vec<((String, String), std::time::Instant, Vec<PathBuf>)>;
    static FOUND: std::sync::Mutex<Found> = std::sync::Mutex::new(Vec::new());
    let key = (g.title.clone(), g.path.clone());
    let kept = FOUND.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|f| f.0 == key && f.1.elapsed().as_secs() < 30).map(|f| f.2.clone());
    if let Some(files) = kept {
        let mut v: Vec<(std::time::SystemTime, PathBuf)> = files
            .into_iter()
            .filter_map(|p| {
                let m = std::fs::metadata(&p).ok()?;
                (m.is_file() && (1024..=32 << 20).contains(&m.len())).then(|| (m.modified().unwrap_or(std::time::UNIX_EPOCH), p))
            })
            .collect();
        v.sort_by(|a, b| b.0.cmp(&a.0));
        return v.into_iter().map(|f| f.1).collect();
    }
    let files = pc_save_candidates_walk(lib, g);
    let mut c = FOUND.lock().unwrap_or_else(|e| e.into_inner());
    c.retain(|f| f.0 != key);
    c.push((key, std::time::Instant::now(), files.clone()));
    files
}

fn pc_save_candidates_walk(lib: &Library, g: &Game) -> Vec<PathBuf> {
    let exe = expand(&g.path);
    let Some(dir) = exe.parent() else { return Vec::new() };
    let mut keys: Vec<String> = [exe.file_stem(), dir.file_name()]
        .into_iter()
        .flatten()
        .map(|n| dex::ident(&n.to_string_lossy()))
        .filter(|k| k.len() >= 4)
        .collect();
    let t = dex::ident(&g.title.replace("Pokémon", "").replace("Pokemon", ""));
    if t.len() >= 4 {
        keys.push(t);
    }
    let mut roots = vec![(dir.to_path_buf(), 3usize)];
    if g.system == "wine" {
        let prefix = expand(g.prefix.as_deref().unwrap_or(&lib.wine_prefix));
        let users = std::fs::read_dir(prefix.join("drive_c/users")).map(|rd| rd.flatten().map(|e| e.path()).collect()).unwrap_or_else(|_| Vec::new());
        for u in users {
            for sub in ["AppData/Local", "AppData/Roaming", "AppData/LocalLow", "Documents", "Documents/My Games", "Saved Games"] {
                let Ok(rd) = std::fs::read_dir(u.join(sub)) else { continue };
                for e in rd.flatten() {
                    let n = dex::ident(&e.file_name().to_string_lossy());
                    if n.len() >= 4 && keys.iter().any(|k| n.contains(k.as_str()) || k.contains(n.as_str())) {
                        roots.push((e.path(), 5));
                    }
                }
            }
        }
    }
    const EXT: [&str; 12] = ["sav", "srm", "dat", "bin", "save", "sv", "rxdata", "rvdata", "rvdata2", "json", "dsv", "main"];
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    let mut seen = 0usize;
    let mut stack = roots;
    while let Some((d, depth)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            seen += 1;
            if seen > 20_000 {
                break;
            }
            let p = e.path();
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() {
                if depth > 0 {
                    stack.push((p, depth - 1));
                }
                continue;
            }
            let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
            let likely = EXT.contains(&ext.as_str()) || name.contains("save");
            if likely && !name.ends_with(".tmp") && (1024..=32 << 20).contains(&m.len()) {
                found.push((m.modified().unwrap_or(std::time::UNIX_EPOCH), p));
            }
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found.into_iter().take(40).map(|f| f.1).collect()
}

/// What identifies a save's contents without reading it: path, size, modified time.
type Stamp = (Option<PathBuf>, u64, Option<std::time::SystemTime>);

fn stamp(lib: &Library, g: &Game) -> Stamp {
    let p = save_file(lib, g);
    let m = p.as_ref().and_then(|p| std::fs::metadata(p).ok());
    (p, m.as_ref().map(|m| m.len()).unwrap_or(0), m.and_then(|m| m.modified().ok()))
}

static CACHE: std::sync::Mutex<Vec<(String, Stamp, GameReport)>> = std::sync::Mutex::new(Vec::new());

/// What the last scan did: which games were read again, and how many were unchanged.
#[derive(Default, Clone)]
pub struct ScanInfo {
    pub reread: Vec<String>,
    pub unchanged: usize,
}

/// Reads every game in the library, reusing the last result for any save that hasn't
/// changed since (same file, size and time). Backs up each save it reads.
pub fn scan(lib: &Library) -> Vec<GameReport> {
    scan_with(lib, false).0
}

/// `force`: read every save again even if it looks unchanged.
pub fn scan_with(lib: &Library, force: bool) -> (Vec<GameReport>, ScanInfo) {
    let _s = crate::diag::step("scanning saves");
    // Saves shared with another emulator: read (and write) the newer one.
    crate::profiles::sync_all(lib);
    let mut info = ScanInfo::default();
    // Held for the whole scan, so two scans never back up the same game at once.
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    // Finding saves (a PC game's folders) and reading them is done for every game at
    // once: one by one it held up the screen for a quarter of a second.
    let stamps = par_map(&lib.games, |g| stamp(lib, g));
    let hits: Vec<Option<GameReport>> = lib
        .games
        .iter()
        .zip(&stamps)
        .map(|(g, st)| {
            (!force && st.0.is_some()).then(|| cache.iter().find(|c| c.0 == g.title && c.1 == *st).map(|c| c.2.clone())).flatten()
        })
        .collect();
    let misses: Vec<&Game> = lib.games.iter().zip(&hits).filter(|(_, h)| h.is_none()).map(|(g, _)| g).collect();
    let mut fresh = par_map(&misses, |g| scan_game(lib, g)).into_iter();
    let mut games = Vec::new();
    for ((g, st), hit) in lib.games.iter().zip(stamps).zip(hits) {
        match hit {
            Some(mut r) => {
                info.unchanged += 1;
                r.backup = None; // nothing new was backed up this time
                games.push(r);
            }
            None => {
                let r = fresh.next().expect("one report per game read");
                if st.0.is_some() {
                    info.reread.push(g.title.clone());
                }
                cache.retain(|c| c.0 != g.title);
                cache.push((g.title.clone(), st, r.clone()));
                games.push(r);
            }
        }
    }
    let mut reports: Vec<GameReport> = std::iter::once(ops::bank_report()).chain(games).collect();
    // A "nickname" that is just the species name (any case) isn't a nickname.
    for r in &mut reports {
        for m in &mut r.mons {
            if m.nickname.as_deref().map(|n| dex::ident(n) == dex::ident(&m.species)).unwrap_or(false) {
                m.nickname = None;
            }
        }
    }
    (reports, info)
}

/// `f` over every item on a few threads, results in the items' order.
fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(items.len());
    if threads <= 1 {
        return items.iter().map(&f).collect();
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let mut out: Vec<(usize, R)> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(item) = items.get(i) else { break done };
                        done.push((i, f(item)));
                    }
                })
            })
            .collect();
        workers.into_iter().flat_map(|w| w.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    });
    out.sort_by_key(|(i, _)| *i);
    out.into_iter().map(|(_, r)| r).collect()
}

/// Re-reads just these games' saves (after Lantern wrote to them) and reuses the rest,
/// rather than reading every save again. Rename, move and copy only touch one or two.
pub fn rescan_games(lib: &Library, titles: &[String]) -> Vec<GameReport> {
    CACHE.lock().unwrap_or_else(|e| e.into_inner()).retain(|c| !titles.contains(&c.0));
    scan_with(lib, false).0
}

/// Reads one game: with its own reader when Lantern has one, and otherwise (or when that
/// reader can't make sense of the save) by working the save out from its contents.
fn scan_game(lib: &Library, g: &Game) -> GameReport {
    let _s = crate::diag::step("reading a save");
    let mut r = scan_known(lib, g);
    if !r.mons.is_empty() || r.writable {
        return r;
    }
    // Nothing to work out: no save yet, a blank one, or one that read cleanly and is empty.
    let settled = ["no save yet", "save is empty", "no Pokémon in this save yet"];
    if r.note.as_deref().map(|n| settled.iter().any(|s| n.starts_with(s))).unwrap_or(false) {
        return r;
    }
    if matches!(g.system.as_str(), "wine" | "native") && r.kind == Kind::Unsupported {
        let files = pc_save_candidates(lib, g);
        if files.is_empty() {
            return r;
        }
        let mut why = Vec::new();
        for f in &files {
            match auto_fallback(&mut r, g, f) {
                Ok(()) => return r,
                Err(e) => why.push(e),
            }
        }
        let enc = why.iter().filter(|w| w.contains("encrypted")).count();
        r.note = Some(format!(
            "Lantern looked through {} possible save file{} for this game and found no Pokémon{}",
            files.len(),
            if files.len() == 1 { "" } else { "s" },
            if enc > 0 { format!(" ({enc} look encrypted, so their contents can't be read)") } else { String::new() }
        ));
        return r;
    }
    if let Some(p) = r.save.clone().or_else(|| save_file(lib, g)) {
        if let Err(e) = auto_fallback(&mut r, g, &p) {
            // Keep the reader's own message unless the analyzer knows more.
            if e.contains("looks like") || e.contains("encrypted") || r.kind == Kind::Unsupported {
                r.note = Some(e);
            }
        }
    }
    r
}

fn scan_known(lib: &Library, g: &Game) -> GameReport {
    match g.system.as_str() {
        "gba" => {
            let rom = std::fs::File::open(expand(&g.path)).ok().and_then(|mut f| {
                use std::io::Read;
                let mut h = vec![0u8; 0xC0];
                f.read_exact(&mut h).ok()?;
                let size = f.metadata().ok()?.len();
                Some((h, size))
            });
            let Some((header, size)) = rom else {
                let mut r = GameReport::new(g, Kind::Unsupported, "GBA");
                r.note = Some("ROM not found".into());
                return r;
            };
            match gen3::rom_game(&header) {
                // Vanilla carts are at most 16 MB; hacks built on FireRed (Unbound) are larger
                // and use an expanded save layout.
                Some((game, name)) if size <= 16 * 1024 * 1024 => {
                    let mut r = GameReport::new(g, Kind::Vanilla, name);
                    r.dex_max = Some(386);
                    r.gen3 = Some(game);
                    let ok = read_emu(&mut r, g, |b| {
                        gen3::SaveFile::open(b.to_vec())?; // checksums must be good to write later
                        let s = gen3::read(b, game)?;
                        Ok((Some(format!("{} ({:05})", s.trainer, s.trainer_id)), s.mons))
                    });
                    r.writable = ok;
                    r.format = ok.then_some("pk3");
                    r
                }
                Some((_, name)) => {
                    // Large FireRed hacks: Complete Fire Red Upgrade (Unbound and friends).
                    let mut r = GameReport::new(g, Kind::FanGame, &format!("{name} ROM hack (CFRU)"));
                    let rom = std::fs::read(expand(&g.path)).unwrap_or_default();
                    read_emu(&mut r, g, |b| {
                        let (t, mons) = gen3::read_cfru(b, &rom)?;
                        Ok((Some(t), mons))
                    });
                    if r.note.is_none() && !r.mons.is_empty() {
                        r.note = Some("Lantern reads this hack's party and turns it into official Pokémon (Gen 5 or later, matched by name from the ROM; held items aren't kept), so it can be copied into the bank. Its PC boxes use a compressed layout Lantern can't read yet, and the save can't be written to yet.".into());
                    }
                    r
                }
                None => {
                    // A hack with its own header code: work the save out from its contents.
                    let mut r = GameReport::new(g, Kind::Unsupported, "GBA");
                    r.note = Some("not a Gen 3 Pokémon game".into());
                    r
                }
            }
        }
        "nds" => {
            let hack = g.kind.as_deref() == Some("hack") || g.patch.is_some() || g.path.contains("patched");
            let code = std::fs::File::open(expand(&g.path)).ok().and_then(|mut f| {
                use std::io::Read;
                let mut h = [0u8; 16];
                f.read_exact(&mut h).ok()?;
                Some(h[12..15].to_vec())
            });
            let (engine, dex) = match code.as_deref() {
                Some(b"ADA") | Some(b"APA") => ("Gen 4 · Diamond/Pearl", 493),
                Some(b"CPU") => ("Gen 4 · Platinum", 493),
                Some(b"IPK") | Some(b"IPG") => ("Gen 4 · HeartGold/SoulSilver", 493),
                Some(b"IRB") | Some(b"IRA") => ("Gen 5 · Black/White", 649),
                Some(b"IRE") | Some(b"IRD") => ("Gen 5 · Black 2/White 2", 649),
                _ => ("DS", 0),
            };
            let engine = if hack { format!("{engine} hack") } else { engine.to_string() };
            let mut r = GameReport::new(g, if hack { Kind::FanGame } else { Kind::Vanilla }, &engine);
            r.dex_max = (!hack && dex > 0).then_some(dex);
            let hgss = matches!(code.as_deref(), Some(b"IPK") | Some(b"IPG"));
            if hgss {
                // A hack's species past the official 493 are named from its own files.
                let rom_names = std::cell::OnceCell::new();
                let rom = expand(&g.path);
                let names = |n: u16| -> Option<String> {
                    (n > 493).then(|| rom_names.get_or_init(|| crate::romguide::hgss_files(&rom)).as_ref().map(|d| d.species(n))).flatten()
                };
                let ok = read_emu(&mut r, g, |b| {
                    if !gen4::looks_like_hgss(b) {
                        return Err("the game hasn't been saved in-game yet".into());
                    }
                    gen4::HgssFile::open(b.to_vec())?; // must open cleanly to be written later
                    let (t, mons) = gen4::read_hgss(b, &names)?;
                    Ok((Some(t), mons))
                });
                r.writable = ok;
                r.format = ok.then_some("pk4");
            } else if matches!(code.as_deref(), Some(b"CPU") | Some(b"ADA") | Some(b"APA")) {
                let c = code.clone().unwrap_or_default();
                let ok = read_emu(&mut r, g, |b| {
                    if !gen4::looks_like_dppt(b, &c) {
                        return Err("the game hasn't been saved in-game yet".into());
                    }
                    gen4::DpptFile::open(b.to_vec(), &c)?; // must open cleanly to be written later
                    let (t, mons) = gen4::read_dppt(b, &c)?;
                    Ok((Some(t), mons))
                });
                r.writable = ok;
                r.format = ok.then_some("pk4");
                r.dppt = Some(c);
            } else if matches!(code.as_deref(), Some(b"IRB") | Some(b"IRA") | Some(b"IRE") | Some(b"IRD")) {
                let ok = read_emu(&mut r, g, |b| {
                    if !gen5::looks_like_bw(b) {
                        return Err("the game hasn't been saved in-game yet".into());
                    }
                    gen5::BwFile::open(b.to_vec())?; // must open cleanly to be written later
                    let (t, mons) = gen5::read_bw(b)?;
                    Ok((Some(t), mons))
                });
                r.writable = ok;
                r.format = ok.then_some("pk5");
            } else {
                let _ = read_emu(&mut r, g, |_| Err("this save has data, but Lantern doesn't recognise the game".into()));
            }
            r
        }
        "3ds" => {
            // A hack keeps its base game's save layout, under its own title ID.
            let hack = crate::routes::is_hack(g);
            let version = crate::routes::base_version(g);
            let (engine, dex) = match version {
                Some("ultra-sun" | "ultra-moon") => ("Gen 7 · Ultra Sun/Ultra Moon", 807),
                Some("sun" | "moon") => ("Gen 7 · Sun/Moon", 802),
                _ => ("Gen 6 · X/Y/ORAS", 721),
            };
            let engine = if hack { format!("{engine} hack") } else { engine.to_string() };
            let mut r = GameReport::new(g, if hack { Kind::FanGame } else { Kind::Vanilla }, &engine);
            r.dex_max = (!hack).then_some(dex);
            let Some(l) = version.and_then(gen67::layout) else {
                r.note = Some("Lantern can't tell which 3DS Pokémon game this is built on, so it can't read its save".into());
                return r;
            };
            let Some(path) = ctr_save(g) else {
                r.note = Some("Lantern couldn't find this 3DS game's title ID, so it can't find its save".into());
                return r;
            };
            let ok = read_file(&mut r, g, &path, |b| {
                gen67::CtrFile::open(b.to_vec(), &l)?; // must check out to be written later
                gen67::read(b, &l)
            });
            r.writable = ok;
            r.format = ok.then_some(l.format);
            r.ctr_version = version;
            r
        }
        "gb" | "gbc" => {
            let mut r = GameReport::new(g, Kind::Unsupported, "Game Boy");
            r.note = Some("Gen 1/2 saves aren't supported yet".into());
            r
        }
        _ => {
            let exe = expand(&g.path);
            let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
            if !essentials::is_essentials(&dir) {
                let mut r = GameReport::new(g, Kind::Unsupported, "PC");
                r.note = Some("not an RPG Maker / Essentials game, so its save can't be read".into());
                return r;
            }
            let mut r = GameReport::new(g, Kind::FanGame, "Essentials");
            let prefix = (g.system == "wine")
                .then(|| expand(g.prefix.as_deref().unwrap_or(&lib.wine_prefix)));
            let found = essentials::save_candidates(&dir, prefix.as_deref()).into_iter().find(|p| p.exists());
            let Some(save) = found else {
                r.note = Some("no save yet".into());
                return r;
            };
            r.save = Some(save.clone());
            match backup(&g.title, &save) {
                Ok(b) => r.backup = b,
                Err(e) => {
                    r.note = Some(format!("not read: backup failed ({e})"));
                    return r;
                }
            }
            match essentials::read(&save, &dir) {
                Ok(s) => {
                    r.trainer = Some(s.trainer);
                    r.mons = s.mons;
                    if r.mons.is_empty() {
                        r.note = Some("no Pokémon in this save yet".into());
                    }
                }
                Err(e) => r.note = Some(format!("couldn't read save: {e}")),
            }
            r
        }
    }
}

/// The save of a 3DS game: from the title ID in its header (a hack has its own), else
/// (a compressed official game) from its known layout.
fn ctr_save(g: &Game) -> Option<PathBuf> {
    use std::io::Read;
    let mut h = [0u8; 0x200];
    let header = std::fs::File::open(expand(&g.path)).ok().and_then(|mut f| f.read_exact(&mut h).ok());
    let id = header.and_then(|_| match &h[0x100..0x104] {
        b"NCSD" => h[0x108..0x110].try_into().ok().map(u64::from_le_bytes),
        b"NCCH" => h[0x118..0x120].try_into().ok().map(u64::from_le_bytes),
        _ => None,
    });
    match id {
        Some(id) => Some(gen67::save_path_for_title(id)),
        None => crate::routes::version_for(g).and_then(gen67::layout).map(|l| gen67::save_path(&l)),
    }
}

/// Reads a save Lantern has no reader for by working it out from its contents
/// ([`analyze`]). Replaces `r` only when that finds Pokémon (Err: what the analyzer made
/// of it otherwise). The result is read-only: its Pokémon can be copied into the bank,
/// the save is never written.
fn auto_fallback(r: &mut GameReport, g: &Game, path: &Path) -> Result<(), String> {
    let mut t = r.clone();
    let mut found = None;
    // A GBA hack's ROM tells what its own species and move numbers mean.
    let rom = (g.system == "gba").then(|| std::fs::read(expand(&g.path)).ok()).flatten();
    let ok = read_file(&mut t, g, path, |b| {
        let a = analyze::analyze_with(b, rom.as_deref())?;
        let out = (a.trainer.clone(), a.mons.clone());
        found = Some(a);
        Ok(out)
    });
    let Some(a) = found.filter(|a| ok && !a.mons.is_empty()) else {
        return Err(t.note.unwrap_or_else(|| "no Pokémon found".into()));
    };
    t.kind = Kind::FanGame;
    t.engine = format!("{} · auto-detected", a.engine);
    t.dex_max = a.dex_max;
    t.writable = false;
    t.format = None;
    t.gen3 = None;
    // pokeemerald-expansion hacks keep Emerald's sectors and box layout, so their PC
    // boxes can be written like Emerald's (only when every sector checks out).
    let expansion = a.engine.contains("pokeemerald-expansion");
    if expansion {
        let ok = std::fs::read(path).ok().map(|b| gen3::SaveFile::open(b).is_ok()).unwrap_or(false);
        if ok {
            t.writable = true;
            t.format = Some(gen3::PK3X);
            t.gen3 = Some(gen3::Game::Emerald);
            t.dex_max = Some(905);
        }
    }
    t.dppt = None;
    t.ctr_version = None;
    t.note = Some(if t.writable {
        "Lantern worked this save out on its own: a pokeemerald-expansion hack (Emerald's layout, species by National Dex). Its Pokémon can be stored in the bank as they are, and Pokémon can be put into its PC boxes; the save is backed up first and checked after every write.".to_string()
    } else { format!(
        "Lantern worked this save out on its own ({}{}). Its Pokémon can be copied into the bank; Lantern won't write into this save.",
        if a.exact { "it matches a known layout" } else { "it found the Pokémon by scanning the file" },
        if path != emu_save(g).as_path() && !matches!(g.system.as_str(), "gba" | "gb" | "gbc" | "nds" | "3ds") {
            format!(", from {}", path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
        } else {
            String::new()
        }
    ) });
    if !a.exact {
        if let Some(tr) = &t.trainer {
            t.trainer = Some(format!("{tr}?"));
        }
    }
    *r = t;
    Ok(())
}

/// Shared path for emulated games: find the battery save, back it up, then parse it.
fn read_emu(
    r: &mut GameReport,
    g: &Game,
    parse: impl FnOnce(&[u8]) -> Result<(Option<String>, Vec<Mon>), String>,
) -> bool {
    read_file(r, g, &emu_save(g), parse)
}

/// Finds a save at `path`, backs it up, then parses it.
fn read_file(
    r: &mut GameReport,
    g: &Game,
    path: &Path,
    parse: impl FnOnce(&[u8]) -> Result<(Option<String>, Vec<Mon>), String>,
) -> bool {
    let path = path.to_path_buf();
    let Ok(bytes) = std::fs::read(&path) else {
        r.note = Some("no save yet".into());
        return false;
    };
    r.save = Some(path.clone());
    if is_blank(&bytes) {
        r.note = Some("save is empty (the game hasn't been saved in-game yet)".into());
        return false;
    }
    match backup(&g.title, &path) {
        Ok(b) => r.backup = b,
        Err(e) => {
            r.note = Some(format!("not read: backup failed ({e})"));
            return false;
        }
    }
    let fav = crate::profiles::current(g);
    match parse(&bytes) {
        Ok((trainer, mons)) => {
            // Say which save profile this is when it isn't the main one.
            r.trainer = match (trainer, fav != crate::profiles::MAIN) {
                (Some(t), true) => Some(format!("{t} · save “{fav}”")),
                (t, _) => t,
            };
            r.mons = mons;
            if r.mons.is_empty() {
                r.note = Some("no Pokémon in this save yet".into());
            }
            true
        }
        Err(e) => {
            r.note = Some(e);
            false
        }
    }
}

/// `lantern --bank`: print what every game holds.
pub fn print(lib: &Library) {
    let reports = scan(lib);
    for r in &reports {
        let kind = match r.kind {
            Kind::Vanilla => "official",
            Kind::FanGame => "fan game",
            Kind::Unsupported => "unsupported",
        };
        println!("\n== {}  [{}, {}]", r.title, r.engine, kind);
        if let Some(t) = &r.trainer {
            println!("   trainer: {t}");
        }
        if let Some(b) = &r.backup {
            println!("   backed up to {}", b.display());
        }
        if let Some(n) = &r.note {
            println!("   {n}");
        }
        for m in &r.mons {
            let fits: Vec<&str> = reports
                .iter()
                .filter(|o| o.title != r.title && !o.is_bank && o.kind != Kind::Unsupported && o.accepts(m) == Some(true))
                .map(|o| o.title.as_str())
                .collect();
            println!(
                "   {:<12} {:<12} Lv{:<3} {}{}{}  [{}{}]  moves: {}{}  | fits: {}",
                m.location,
                m.species,
                m.level,
                m.nickname.as_deref().map(|n| format!("\"{n}\" ")).unwrap_or_default(),
                if m.shiny { "★ " } else { "" },
                m.nature.as_deref().unwrap_or(""),
                m.ability.as_deref().unwrap_or("?"),
                if m.hidden_ability == Some(true) { " (hidden)" } else { "" },
                m.moves.join(", "),
                m.item.as_deref().map(|i| format!("  @ {i}")).unwrap_or_default(),
                if fits.is_empty() { "-".into() } else { fits.join(", ") },
            );
            if let Some(p) = &m.problem {
                println!("      ! {p}");
            }
        }
    }
}

/// `lantern --bank-dump FILE [DEPTH]`: print the structure of an Essentials save.
pub fn dump(path: &str, depth: usize) -> Result<(), String> {
    let b = std::fs::read(path).map_err(|e| e.to_string())?;
    for (i, v) in marshal::load_all(&b)?.iter().enumerate() {
        let mut s = String::new();
        marshal::outline(v, depth, 0, &mut s);
        println!("--- value {i}\n{s}");
    }
    Ok(())
}

#[cfg(test)]
mod real_saves {
    /// Reads the player's real saves and prints what each game gave. Run with
    /// --ignored --nocapture (in a sandbox: it backs saves up as the Bank does).
    #[test]
    #[ignore]
    fn every_game() {
        let lib = crate::config::Library::load().unwrap();
        for r in super::scan(&lib) {
            println!("{:28} {:34} {:3} Pokémon writable {} · {}", r.title, r.engine, r.mons.len(), r.writable, r.note.as_deref().unwrap_or(""));
        }
    }
}
