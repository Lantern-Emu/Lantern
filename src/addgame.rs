//! Add Game: works out what a file is, where it belongs, and finds artwork for it.
//! Everything here works offline; the only network use is `online_art`, which the UI
//! runs only after checking for a connection and asking the user.

use crate::config::{expand, home, toml_str, write_atomic, Game, Library};
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Rom,
    Patch,
    PcGame,
    EncryptedCia,
    Archive,
}

#[derive(Clone, Debug)]
pub struct Detected {
    pub src: PathBuf,
    pub what: What,
    pub title: String,
    /// gba gb gbc nds 3ds wine native
    pub system: String,
    /// official hack fan
    pub kind: String,
    /// One line explaining how it was recognised.
    pub summary: String,
    /// Where the file (or game folder) goes. Same as `src` when it's already in ~/Games/Lantern.
    pub dest: PathBuf,
    /// For PC games: the executable inside `dest`.
    pub exe_in_dest: Option<PathBuf>,
    /// For patches: the clean ROM it applies to and whether that was verified.
    pub base: Option<PathBuf>,
    pub base_verified: bool,
    /// Title of a library game that is the very same file (size + contents of the start).
    pub duplicate_of: Option<String>,
}

pub use crate::config::games_dir;

/// Where PC fan games (each its own folder) are kept.
pub fn fan_games_dir() -> PathBuf {
    games_dir().join("Fan Games")
}

fn read_head(p: &Path, n: usize) -> Vec<u8> {
    let mut v = vec![0u8; n];
    let got = std::fs::File::open(p).and_then(|mut f| f.read(&mut v)).unwrap_or(0);
    v.truncate(got);
    v
}

fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

/// "Pokemon - Black Version (USA, Europe) (NDSi Enhanced)" -> "Pokémon Black"
/// Title and kind from a ROM's header (official games get their real names).
pub fn header_info(p: &Path) -> Option<(String, &'static str)> {
    let name = p.file_stem()?.to_string_lossy().into_owned();
    let hack = looks_like_hack(&name);
    let size = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    let official = match ext(p).as_str() {
        "gba" => {
            let h = read_head(p, 0xC0);
            gba_title(h.get(0xAC..0xB0).unwrap_or(&[])).filter(|_| size <= 16 << 20)
        }
        "nds" | "srl" => nds_title(read_head(p, 0x20).get(0x0C..0x10).unwrap_or(&[])),
        "gb" | "gbc" => {
            let h = read_head(p, 0x150);
            gb_title(String::from_utf8_lossy(h.get(0x134..0x143).unwrap_or(&[])).trim_end_matches('\0').trim())
        }
        _ => None,
    };
    match official {
        Some(t) if !hack => Some((t.to_string(), "official")),
        _ => Some((clean_title(&name), if hack || size > 16 << 20 && ext(p) == "gba" { "hack" } else { "official" })),
    }
}

pub fn clean_title(stem: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in stem.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    // Split joined-up words ("GammaEmerald" -> "Gamma Emerald") when there are no spaces.
    let out = if !out.trim().contains([' ', '_', '-']) {
        let mut v = String::new();
        let cs: Vec<char> = out.chars().collect();
        for (i, c) in cs.iter().enumerate() {
            if i > 0 && c.is_uppercase() && cs[i - 1].is_lowercase() {
                v.push(' ');
            }
            v.push(*c);
        }
        v
    } else {
        out
    };
    // Drop trailing version numbers ("Rejuvenation 14.0", "Axon v3.07").
    let mut words: Vec<&str> = out.split_whitespace().collect();
    while let Some(w) = words.last() {
        // Versions have a dot or a leading v ("14.0", "v3"); a lone "2" is a sequel number.
        let vprefix = w.len() > 1 && w.starts_with(['v', 'V']) && w[1..].starts_with(|c: char| c.is_ascii_digit());
        let w = if vprefix { &w[1..] } else { w };
        let versionish = !w.is_empty() && w.chars().all(|c| c.is_ascii_digit() || c == '.') && (vprefix || w.contains('.'));
        if versionish && words.len() > 1 {
            words.pop();
        } else {
            break;
        }
    }
    let out = words.join(" ").trim_end_matches(['-', ' ']).to_string();
    let mut t = out.replace(['_', '.'], " ");
    // leading release numbers like "5585 - "
    if let Some((num, rest)) = t.split_once(" - ") {
        if num.trim().chars().all(|c| c.is_ascii_digit()) {
            t = rest.to_string();
        }
    }
    let t = t.replace(" - ", " ").replace(" Version", "");
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let t = if t.to_lowercase().starts_with("pokemon ") { format!("Pokémon {}", &t[8..]) } else { t };
    t.trim().to_string()
}

fn looks_like_hack(name: &str) -> bool {
    let n = name.to_lowercase();
    ["hack", "patched", "randomizer", "randomized", "redux", "clean", "full", "expansion", "remix"]
        .iter()
        .any(|w| n.contains(w))
}

fn gba_title(code: &[u8]) -> Option<&'static str> {
    Some(match code.get(..3)? {
        b"AXV" => "Pokémon Ruby",
        b"AXP" => "Pokémon Sapphire",
        b"BPE" => "Pokémon Emerald",
        b"BPR" => "Pokémon FireRed",
        b"BPG" => "Pokémon LeafGreen",
        _ => return None,
    })
}

fn nds_title(code: &[u8]) -> Option<&'static str> {
    Some(match code.get(..3)? {
        b"ADA" => "Pokémon Diamond",
        b"APA" => "Pokémon Pearl",
        b"CPU" => "Pokémon Platinum",
        b"IPK" => "Pokémon HeartGold",
        b"IPG" => "Pokémon SoulSilver",
        b"IRB" => "Pokémon Black",
        b"IRA" => "Pokémon White",
        b"IRE" => "Pokémon Black 2",
        b"IRD" => "Pokémon White 2",
        _ => return None,
    })
}

fn gb_title(t: &str) -> Option<&'static str> {
    Some(match t {
        "POKEMON RED" => "Pokémon Red",
        "POKEMON BLUE" => "Pokémon Blue",
        "POKEMON YELLOW" => "Pokémon Yellow",
        "POKEMON_GLD" => "Pokémon Gold",
        "POKEMON_SLV" => "Pokémon Silver",
        "PM_CRYSTAL" => "Pokémon Crystal",
        _ => return None,
    })
}

fn rom_dir(system: &str) -> PathBuf {
    games_dir().join("ROMs").join(match system {
        "gba" => "GBA",
        "gb" => "GB",
        "gbc" => "GBC",
        "nds" => "NDS",
        _ => "3DS",
    })
}

fn place(src: &Path, dir: PathBuf) -> PathBuf {
    if src.starts_with(games_dir()) && !src.starts_with(games_dir().join("Incoming")) {
        src.to_path_buf()
    } else {
        dir.join(src.file_name().unwrap_or_default())
    }
}

pub const ROM_EXTS: [&str; 10] = ["gba", "gb", "gbc", "nds", "3ds", "cci", "cxi", "zcci", "cia", "srl"];
pub const PATCH_EXTS: [&str; 4] = ["xdelta", "vcdiff", "ips", "bps"];
pub const ARCHIVE_EXTS: [&str; 3] = ["zip", "7z", "rar"];

/// Anything Add Game can do something with (used to filter the file browser).
pub fn interesting(p: &Path) -> bool {
    let e = ext(p);
    ROM_EXTS.contains(&e.as_str())
        || PATCH_EXTS.contains(&e.as_str())
        || ARCHIVE_EXTS.contains(&e.as_str())
        || e == "exe"
        || e == "appimage"
}

/// Works out what `p` is. Heavy work (patch base search) included, so run it off the UI thread.
pub fn detect(p: &Path, lib: &Library) -> Result<Detected, String> {
    if p.is_dir() {
        return detect_pc(p, None);
    }
    let name = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let e = ext(p);
    let mut d = Detected {
        src: p.to_path_buf(),
        what: What::Rom,
        title: clean_title(&name),
        system: String::new(),
        kind: if looks_like_hack(&name) { "hack".into() } else { "official".into() },
        summary: String::new(),
        dest: PathBuf::new(),
        exe_in_dest: None,
        base: None,
        base_verified: false,
        duplicate_of: None,
    };
    match e.as_str() {
        "gba" => {
            let h = read_head(p, 0xC0);
            let code = h.get(0xAC..0xB0).unwrap_or(&[]).to_vec();
            let size = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
            if let (Some(t), false) = (gba_title(&code), size > 16 << 20) {
                if d.kind == "official" {
                    d.title = t.to_string();
                }
            }
            if size > 16 << 20 {
                d.kind = "hack".into();
            }
            d.system = "gba".into();
            d.summary = format!(
                "Game Boy Advance ROM · header {} · {} MB{}",
                String::from_utf8_lossy(&code),
                size >> 20,
                if size > 16 << 20 { " (bigger than any official cart → ROM hack)" } else { "" }
            );
        }
        "gb" | "gbc" => {
            let h = read_head(p, 0x150);
            let t = String::from_utf8_lossy(h.get(0x134..0x143).unwrap_or(&[])).trim_end_matches('\0').trim().to_string();
            let color = h.get(0x143).map(|b| b & 0x80 != 0).unwrap_or(false);
            if let (Some(n), "official") = (gb_title(&t), d.kind.as_str()) {
                d.title = n.to_string();
            }
            d.system = if color { "gbc".into() } else { "gb".into() };
            d.summary = format!("Game Boy{} ROM · header “{t}”", if color { " Color" } else { "" });
        }
        "nds" | "srl" => {
            let h = read_head(p, 0x20);
            let code = h.get(0x0C..0x10).unwrap_or(&[]).to_vec();
            if let (Some(t), "official") = (nds_title(&code), d.kind.as_str()) {
                d.title = t.to_string();
            }
            d.system = "nds".into();
            d.summary = format!(
                "Nintendo DS ROM · “{}” ({})",
                String::from_utf8_lossy(&h[..12.min(h.len())]).trim_end_matches('\0'),
                String::from_utf8_lossy(&code)
            );
        }
        "3ds" | "cci" | "cxi" | "zcci" => {
            let h = read_head(p, 0x200);
            let kind = if h.starts_with(b"Z3DS") {
                "compressed 3DS image (Azahar .zcci)"
            } else if h.get(0x100..0x104) == Some(b"NCSD") {
                "3DS cartridge image (NCSD)"
            } else if h.get(0x100..0x104) == Some(b"NCCH") {
                "3DS executable image (NCCH)"
            } else {
                return Err("this .3ds file isn't a 3DS image Lantern recognises".into());
            };
            d.system = "3ds".into();
            d.summary = format!("Nintendo 3DS · {kind}");
        }
        "cia" => {
            let c = crate::ctr3ds::Cia::open(p)?;
            d.what = What::EncryptedCia;
            d.title = crate::title_from_cia_name(&name);
            d.system = "3ds".into();
            d.summary = format!("3DS installable package · {}", crate::ctr3ds::describe(&c));
            d.dest = place(p, crate::encrypted_dir());
            return Ok(d);
        }
        x if PATCH_EXTS.contains(&x) => {
            d.what = What::Patch;
            d.kind = "hack".into();
            let (base, verified) = find_base(p, lib);
            if let Some(b) = &base {
                d.system = crate::config::system_for_ext(&ext(b)).unwrap_or("nds").to_string();
            }
            d.summary = format!(
                "{} patch · {}",
                x.to_uppercase(),
                match (&base, verified) {
                    (Some(b), true) => format!("verified against {}", b.file_name().unwrap_or_default().to_string_lossy()),
                    (Some(b), false) if x == "ips" => format!("probably for {} (IPS patches carry no checksum)", b.file_name().unwrap_or_default().to_string_lossy()),
                    (Some(b), false) => format!("made for {} by name, but your copy isn't the exact dump it expects, so it's built without the checksum check", b.file_name().unwrap_or_default().to_string_lossy()),
                    (None, _) => "no matching clean ROM found in your library".into(),
                }
            );
            d.base = base;
            d.base_verified = verified;
            d.dest = place(p, games_dir().join("Patches"));
            return Ok(d);
        }
        x if ARCHIVE_EXTS.contains(&x) => {
            d.what = What::Archive;
            d.summary = "Archive · Lantern will unpack it and look inside".into();
            d.dest = games_dir().join("Incoming").join(&name);
            return Ok(d);
        }
        "exe" | "appimage" => return detect_pc(p.parent().unwrap_or(p), Some(p)),
        _ => return Err("Lantern doesn't know what to do with this kind of file".into()),
    }
    d.dest = place(p, rom_dir(&d.system));
    d.duplicate_of = duplicate_in(p, lib);
    Ok(d)
}

/// Is this exact file already in the library? Compares size and the first 1 MB.
fn duplicate_in(p: &Path, lib: &Library) -> Option<String> {
    let size = std::fs::metadata(p).ok()?.len();
    let head = read_head(p, 1 << 20);
    lib.games.iter().find_map(|g| {
        let gp = expand(&g.path);
        (gp != p && std::fs::metadata(&gp).map(|m| m.len() == size).unwrap_or(false) && read_head(&gp, 1 << 20) == head)
            .then(|| g.title.clone())
    })
}

/// A PC game folder: Essentials (Game.exe + Game.ini), other Windows .exe, or Linux AppImage.
fn detect_pc(dir: &Path, exe: Option<&Path>) -> Result<Detected, String> {
    let exe = match exe {
        Some(e) => e.to_path_buf(),
        None => find_exe(dir, 3).ok_or("no game executable (.exe or .AppImage) found in this folder")?,
    };
    let game_dir = exe.parent().unwrap_or(dir).to_path_buf();
    // Unwrap folders that only contain the next folder ("Axon/Axon/Axon/Game.exe").
    let mut top = game_dir.clone();
    while let Some(parent) = top.parent() {
        let only_child = std::fs::read_dir(parent).map(|r| r.flatten().count() == 1).unwrap_or(false);
        if !only_child || parent == home() || parent == home().join("Downloads") || parent == games_dir() || parent == fan_games_dir() {
            break;
        }
        top = parent.to_path_buf();
    }
    let essentials = crate::bank::essentials::is_essentials(&game_dir);
    let ini_title = std::fs::read_to_string(game_dir.join("Game.ini"))
        .ok()
        .and_then(|t| t.lines().find_map(|l| l.strip_prefix("Title=").map(|s| s.trim().to_string())));
    let native = ext(&exe) == "appimage" || read_head(&exe, 4) == b"\x7fELF";
    let title = ini_title.unwrap_or_else(|| clean_title(&top.file_name().unwrap_or_default().to_string_lossy()));
    let dest = if top.starts_with(games_dir()) { top.clone() } else { fan_games_dir().join(top.file_name().unwrap_or_default()) };
    let rel = exe.strip_prefix(&top).map(Path::to_path_buf).unwrap_or_else(|_| exe.file_name().unwrap_or_default().into());
    Ok(Detected {
        src: top.clone(),
        what: What::PcGame,
        title: clean_title(&title),
        system: if native { "native".into() } else { "wine".into() },
        kind: "fan".into(),
        summary: format!(
            "PC game · {} · {}",
            if essentials { "RPG Maker / Pokémon Essentials" } else if native { "Linux" } else { "Windows (runs with Wine)" },
            exe.file_name().unwrap_or_default().to_string_lossy()
        ),
        exe_in_dest: Some(dest.join(rel)),
        dest,
        base: None,
        base_verified: false,
        duplicate_of: None,
    })
}

/// Is this folder (or one just inside it) a PC game? Cheap enough for the browser.
pub fn folder_is_pc_game(dir: &Path) -> bool {
    dir != home() && dir != home().join("Downloads") && dir != home().join("Games") && dir != games_dir() && dir != fan_games_dir() && find_exe(dir, 1).is_some()
}

fn find_exe(dir: &Path, depth: u32) -> Option<PathBuf> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).collect();
    entries.sort();
    let pick = |p: &PathBuf| {
        let n = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
        n == "game.exe" || n.ends_with(".appimage")
    };
    if let Some(p) = entries.iter().find(|p| p.is_file() && pick(p)) {
        return Some(p.clone());
    }
    if let Some(p) = entries.iter().find(|p| p.is_file() && ext(p) == "exe" && !p.to_string_lossy().to_lowercase().contains("unins")) {
        return Some(p.clone());
    }
    if depth > 0 {
        for p in entries.iter().filter(|p| p.is_dir()) {
            if let Some(e) = find_exe(p, depth - 1) {
                return Some(e);
            }
        }
    }
    None
}

/// Finds the clean ROM a patch applies to: BPS and xdelta carry checksums, so a match is
/// verified; IPS doesn't, so the best guess by file name is returned unverified.
fn find_base(patch: &Path, lib: &Library) -> (Option<PathBuf>, bool) {
    let mut cands: Vec<PathBuf> = lib.games.iter().filter(|g| g.patch.is_none()).map(|g| expand(&g.path)).collect();
    let mut stack = vec![games_dir().join("ROMs")];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() && !p.ends_with("Hacks") {
                stack.push(p);
            } else if ["gba", "gb", "gbc", "nds"].contains(&ext(&p).as_str()) && !cands.contains(&p) {
                cands.push(p);
            }
        }
    }
    cands.retain(|c| c.exists());
    let Ok(pbytes) = std::fs::read(patch) else { return (None, false) };
    for c in &cands {
        if pbytes.starts_with(b"BPS1") {
            if crate::patch::bps_source_matches(&pbytes, c) {
                return (Some(c.clone()), true);
            }
        } else if pbytes.starts_with(&[0xD6, 0xC3, 0xC4]) {
            if let Ok(src) = std::fs::read(c) {
                if crate::vcdiff::decode(&pbytes, &src, true).is_ok() {
                    return (Some(c.clone()), true);
                }
            }
        }
    }
    // Unverifiable (IPS) or no checksum match: guess by name. xdelta patches usually
    // record the source file's name in their header ("…//C:\\Games\\PokemonBlack.nds/").
    let mut pn = clean_title(&patch.file_stem().unwrap_or_default().to_string_lossy()).to_lowercase();
    if let Some(src) = vcdiff_source_name(&pbytes) {
        pn = clean_title(&src).to_lowercase();
    }
    let best = cands
        .iter()
        .map(|c| {
            let cn = clean_title(&c.file_stem().unwrap_or_default().to_string_lossy()).to_lowercase();
            let words: Vec<&str> = cn.split_whitespace().filter(|w| *w != "pokémon").collect();
            let hit = words.iter().filter(|w| pn.contains(**w)).count() as i32;
            // Extra words in the ROM name ("Black 2" vs "Black") count against it.
            (hit * 10 - (words.len() as i32 - hit), hit, c)
        })
        .filter(|(_, hit, _)| *hit > 0)
        .max_by_key(|(score, _, _)| *score)
        .map(|(_, _, c)| c)
        .cloned();
    (best, false)
}

/// Source file name recorded in an xdelta header ("target//source/"), if any.
fn vcdiff_source_name(p: &[u8]) -> Option<String> {
    if !p.starts_with(&[0xD6, 0xC3, 0xC4]) || p.get(4)? & 0x04 == 0 {
        return None;
    }
    let (mut i, mut n) = (5usize, 0usize);
    loop {
        let c = *p.get(i)?;
        i += 1;
        n = (n << 7) | (c & 0x7f) as usize;
        if c & 0x80 == 0 {
            break;
        }
    }
    let hdr = String::from_utf8_lossy(p.get(i..i + n)?).into_owned();
    let src = hdr.split("//").nth(1)?.trim_end_matches('/');
    let name = src.rsplit(['/', '\\']).next()?;
    Some(name.rsplit_once('.').map(|x| x.0).unwrap_or(name).to_string())
}

// ---- carrying it out ------------------------------------------------------------

fn move_or_copy(src: &Path, dest: &Path, copy: bool) -> Result<(), String> {
    if src == dest {
        return Ok(());
    }
    if dest.exists() {
        return Err(format!("{} already exists", dest.display()));
    }
    std::fs::create_dir_all(dest.parent().unwrap_or(Path::new("/"))).map_err(|e| e.to_string())?;
    if !copy && std::fs::rename(src, dest).is_ok() {
        return Ok(());
    }
    // Different drive, or copying: copy (recursively for folders), then remove if moving.
    fn cp(a: &Path, b: &Path) -> std::io::Result<()> {
        if a.is_dir() {
            std::fs::create_dir_all(b)?;
            for e in std::fs::read_dir(a)? {
                let e = e?;
                cp(&e.path(), &b.join(e.file_name()))?;
            }
            Ok(())
        } else {
            std::fs::copy(a, b).map(|_| ())
        }
    }
    cp(src, dest).map_err(|e| e.to_string())?;
    if !copy {
        if src.is_dir() {
            let _ = std::fs::remove_dir_all(src);
        } else {
            let _ = std::fs::remove_file(src);
        }
    }
    Ok(())
}

pub fn tilde(p: &Path) -> String {
    p.to_string_lossy().replacen(&home().to_string_lossy().into_owned(), "~", 1)
}

fn unique_title(title: &str, lib: &Library) -> String {
    let mut t = title.to_string();
    let mut n = 2;
    while lib.games.iter().any(|g| g.title == t) {
        t = format!("{title} ({n})");
        n += 1;
    }
    t
}

/// Unpacks a .zip, .7z or .rar into `d.dest`, inside Lantern (no helper programs, offline).
pub fn unpack(d: &Detected) -> Result<PathBuf, String> {
    extract(&d.src, &d.dest)?;
    // The first thing inside that Lantern can add.
    let mut stack = vec![d.dest.clone()];
    while let Some(dir) = stack.pop() {
        let mut v: Vec<PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
        v.sort();
        if let Some(p) = v.iter().find(|p| p.is_file() && interesting(p) && !ARCHIVE_EXTS.contains(&ext(p).as_str())) {
            return Ok(p.clone());
        }
        stack.extend(v.into_iter().filter(|p| p.is_dir()));
    }
    Err("nothing Lantern can add was inside the archive".into())
}

/// Unpacks a patch download (zip / 7z / rar) into ~/Games/Lantern/Patches/<its name>/, where it stays
/// (ROM hacks are rebuilt from their patch), and lists every patch file inside.
pub fn unpack_patches(archive: &Path) -> Result<Vec<PathBuf>, String> {
    let name = archive.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let dest = games_dir().join("Patches").join(&name);
    extract(archive, &dest)?;
    // A 3DS patch set (manifest + per-file patches) is used as a whole.
    if let Some(set) = crate::patchset::find(&dest) {
        return Ok(vec![set]);
    }
    let mut found = Vec::new();
    let mut stack = vec![dest];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if PATCH_EXTS.contains(&ext(&p).as_str()) {
                found.push(p);
            }
        }
    }
    found.sort();
    if found.is_empty() {
        return Err(format!("no IPS, BPS or xdelta patch inside {}", archive.file_name().unwrap_or_default().to_string_lossy()));
    }
    Ok(found)
}

/// Unpacks a zip, 7z or rar archive into `dest`.
fn extract(src: &Path, dest: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    match ext(src).as_str() {
        "zip" => {
            let f = std::fs::File::open(src).map_err(|e| e.to_string())?;
            let mut z = zip::ZipArchive::new(f).map_err(|e| format!("not a readable zip: {e}"))?;
            for i in 0..z.len() {
                let mut e = z.by_index(i).map_err(|e| e.to_string())?;
                // enclosed_name() refuses paths that would escape the destination.
                let Some(rel) = e.enclosed_name() else { continue };
                let out = dest.join(rel);
                if e.is_dir() {
                    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
                } else {
                    std::fs::create_dir_all(out.parent().unwrap_or(dest)).map_err(|e| e.to_string())?;
                    let mut w = std::fs::File::create(&out).map_err(|e| e.to_string())?;
                    std::io::copy(&mut e, &mut w).map_err(|e| format!("unpacking failed: {e}"))?;
                }
            }
        }
        "7z" => {
            sevenz_rust::decompress_file(src, dest).map_err(|e| format!("unpacking failed: {e}"))?;
        }
        "rar" => extract_rar(src, dest)?,
        e => return Err(format!(".{e} archives aren't supported (use .zip, .7z or .rar)")),
    }
    Ok(())
}

/// Unpacks a .rar (RAR 2.9 to 5, solid or not; a multi-part set from any of its parts)
/// into `dest`. Entries whose path would leave `dest` are skipped.
pub fn extract_rar(src: &Path, dest: &Path) -> Result<(), String> {
    use std::path::Component;
    let bad = |e: unrar::error::UnrarError| match e.code {
        unrar::error::Code::MissingPassword | unrar::error::Code::BadPassword => "this RAR is password-protected; unpack it yourself first".to_string(),
        unrar::error::Code::EOpen => "a part of this multi-part RAR is missing (keep every .partN.rar together)".to_string(),
        _ => format!("unpacking the RAR failed: {e}"),
    };
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    let mut ar = unrar::Archive::new(src).as_first_part().open_for_processing().map_err(|e| match e.code {
        unrar::error::Code::BadArchive | unrar::error::Code::UnknownFormat => "not a readable RAR archive".to_string(),
        _ => bad(e),
    })?;
    while let Some(at) = ar.read_header().map_err(bad)? {
        let rel = at.entry().filename.clone();
        let safe = !rel.as_os_str().is_empty() && rel.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
        ar = if at.entry().is_file() && safe {
            let out = dest.join(&rel);
            std::fs::create_dir_all(out.parent().unwrap_or(dest)).map_err(|e| e.to_string())?;
            at.extract_to(&out).map_err(bad)?
        } else {
            at.skip().map_err(bad)?
        };
    }
    Ok(())
}

/// Moves/copies the game into place and adds it to library.toml. Returns its title.
pub fn install(d: &Detected, copy: bool, lib: &Library) -> Result<String, String> {
    let title = unique_title(&d.title, lib);
    let mut entry = format!("\n[[game]]\ntitle = {title:?}\nkind = {:?}\nsystem = {:?}\n", d.kind, d.system);
    match d.what {
        What::Rom => {
            move_or_copy(&d.src, &d.dest, copy)?;
            entry += &format!("path = {:?}\n", tilde(&d.dest));
        }
        What::PcGame => {
            move_or_copy(&d.src, &d.dest, copy)?;
            let exe = d.exe_in_dest.as_ref().ok_or("no executable")?;
            entry += &format!("path = {:?}\n", tilde(exe));
        }
        What::Patch => {
            let base = d.base.as_ref().ok_or("pick the clean ROM this patch is for first")?;
            move_or_copy(&d.src, &d.dest, copy)?;
            let out = games_dir()
                .join("ROMs/Hacks")
                .join(format!("{}.{}", title.replace('/', "-"), ext(base)));
            crate::patch::build(base, &d.dest, &out, d.base_verified)?;
            entry += &format!(
                "base = {:?}\npatch = {:?}\npath = {:?}\n{}",
                tilde(base),
                tilde(&d.dest),
                tilde(&out),
                if d.base_verified { "" } else { "patch_checksum = false\n" }
            );
        }
        What::EncryptedCia => {
            move_or_copy(&d.src, &d.dest, copy)?;
            if !crate::auto::keys_present() {
                return Err("Moved to the 3DS “needs decrypting” folder. Put aes_keys.txt from your own 3DS in ~/.config/lantern/3ds/ and Lantern decrypts and adds it by itself (see `lantern --decrypt-help`).".into());
            }
            // Decrypt now: a game joins the library, an update / DLC is installed.
            return match crate::auto::decrypt_cia(&d.dest)? {
                (_, Some(title)) => Ok(title),
                (msg, None) => Err(format!("Done: {msg}")),
            };
        }
        What::Archive => return Err("unpack first".into()),
    }
    let p = Library::path();
    let text = std::fs::read_to_string(&p).map_err(|e| e.to_string())?;
    write_atomic(&p, (text + &entry).as_bytes()).map_err(|e| e.to_string())?;
    // Unpacked from an archive: remove what's left of the unpacked folder.
    let incoming = games_dir().join("Incoming");
    if let Ok(rel) = d.src.strip_prefix(&incoming) {
        if let Some(first) = rel.components().next() {
            let _ = std::fs::remove_dir_all(incoming.join(first));
        }
    }
    Ok(title)
}

// ---- artwork --------------------------------------------------------------------

/// Only these image files are accepted, checked by content, not name.
pub fn image_kind(b: &[u8]) -> Option<&'static str> {
    if b.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        // APNG is a PNG with an acTL chunk before the first IDAT.
        let idat = b.windows(4).position(|w| w == b"IDAT").unwrap_or(b.len());
        Some(if b[..idat].windows(4).any(|w| w == b"acTL") { "apng" } else { "png" })
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else {
        None
    }
}

#[derive(Clone)]
pub struct ArtCand {
    pub label: String,
    /// png/apng/jpg bytes
    pub bytes: Vec<u8>,
    pub ext: &'static str,
    pub w: u32,
    pub h: u32,
    /// "cover", "hero" or "logo" suggestion
    pub role: &'static str,
}

pub fn art_candidate(label: String, bytes: Vec<u8>) -> Option<ArtCand> {
    cand(label, bytes)
}

fn cand(label: String, bytes: Vec<u8>) -> Option<ArtCand> {
    let ext = image_kind(&bytes)?;
    let img = image::load_from_memory(&bytes).ok()?;
    let (w, h) = (img.width(), img.height());
    if w < 24 || h < 24 {
        return None;
    }
    let alpha = img.color().has_alpha() && img.to_rgba8().pixels().any(|p| p.0[3] < 200);
    let aspect = w as f32 / h as f32;
    let role = if aspect > 1.6 && alpha {
        "logo"
    } else if aspect > 1.4 {
        "hero"
    } else {
        "cover"
    };
    Some(ArtCand { label, bytes, ext, w, h, role })
}

fn png_bytes(img: &image::RgbaImage) -> Vec<u8> {
    let mut v = Vec::new();
    let _ = image::DynamicImage::ImageRgba8(img.clone()).write_to(&mut std::io::Cursor::new(&mut v), image::ImageFormat::Png);
    v
}

/// NDS banner icon: 32x32, 4bpp, 8x8 tiles, 16-colour BGR555 palette.
fn nds_icon(rom: &Path) -> Option<image::RgbaImage> {
    let mut f = std::fs::File::open(rom).ok()?;
    let mut h = [0u8; 0x70];
    f.read_exact(&mut h).ok()?;
    let off = u32::from_le_bytes(h[0x68..0x6C].try_into().ok()?) as u64;
    if off == 0 {
        return None;
    }
    use std::io::Seek;
    f.seek(std::io::SeekFrom::Start(off)).ok()?;
    let mut b = vec![0u8; 0x240];
    f.read_exact(&mut b).ok()?;
    let pal: Vec<[u8; 4]> = (0..16)
        .map(|i| {
            let v = u16::from_le_bytes([b[0x220 + i * 2], b[0x221 + i * 2]]);
            let c = |s: u16| (((v >> s) & 31) << 3) as u8;
            [c(0), c(5), c(10), if i == 0 { 0 } else { 255 }]
        })
        .collect();
    let mut img = image::RgbaImage::new(32, 32);
    for t in 0..16 {
        for y in 0..8 {
            for x in 0..8 {
                let byte = b[0x20 + t * 32 + y * 4 + x / 2];
                let idx = if x % 2 == 0 { byte & 15 } else { byte >> 4 } as usize;
                img.put_pixel(((t % 4) * 8 + x) as u32, ((t / 4) * 8 + y) as u32, image::Rgba(pal[idx]));
            }
        }
    }
    Some(img)
}

/// 3DS SMDH large icon (48x48 RGB565, Morton-tiled) from a decrypted .cci/.cxi.
fn ctr_icon(rom: &Path) -> Option<image::RgbaImage> {
    use std::io::Seek;
    let mut f = std::fs::File::open(rom).ok()?;
    let mut h = [0u8; 0x200];
    f.read_exact(&mut h).ok()?;
    let ncch = if &h[0x100..0x104] == b"NCSD" {
        u32::from_le_bytes(h[0x120..0x124].try_into().ok()?) as u64 * 0x200
    } else {
        0
    };
    f.seek(std::io::SeekFrom::Start(ncch)).ok()?;
    f.read_exact(&mut h).ok()?;
    if &h[0x100..0x104] != b"NCCH" || h[0x18F] & 0x04 == 0 {
        return None; // encrypted: no icon without keys
    }
    let exefs = ncch + u32::from_le_bytes(h[0x1A0..0x1A4].try_into().ok()?) as u64 * 0x200;
    let mut eh = [0u8; 0x200];
    f.seek(std::io::SeekFrom::Start(exefs)).ok()?;
    f.read_exact(&mut eh).ok()?;
    let (off, size) = (0..10).find_map(|i| {
        let e = &eh[i * 16..i * 16 + 16];
        (&e[..4] == b"icon").then(|| {
            (u32::from_le_bytes(e[8..12].try_into().unwrap()) as u64, u32::from_le_bytes(e[12..16].try_into().unwrap()) as usize)
        })
    })?;
    if size < 0x36C0 {
        return None;
    }
    let mut smdh = vec![0u8; 0x36C0];
    f.seek(std::io::SeekFrom::Start(exefs + 0x200 + off)).ok()?;
    f.read_exact(&mut smdh).ok()?;
    let px = &smdh[0x24C0..0x24C0 + 48 * 48 * 2];
    let mut img = image::RgbaImage::new(48, 48);
    let morton = |x: u32, y: u32| {
        let mut m = 0;
        for i in 0..3 {
            m |= ((x >> i) & 1) << (2 * i) | ((y >> i) & 1) << (2 * i + 1);
        }
        m
    };
    for ty in 0..6 {
        for tx in 0..6 {
            for y in 0..8 {
                for x in 0..8 {
                    let i = ((ty * 6 + tx) * 64 + morton(x, y)) as usize * 2;
                    let v = u16::from_le_bytes([px[i], px[i + 1]]);
                    let r = ((v >> 11) & 31) << 3;
                    let g = ((v >> 5) & 63) << 2;
                    let b = (v & 31) << 3;
                    img.put_pixel(tx * 8 + x, ty * 8 + y, image::Rgba([r as u8, g as u8, b as u8, 255]));
                }
            }
        }
    }
    Some(img)
}

/// Offline artwork: icons embedded in the game, the game's own title graphics, and any
/// PNG/JPG kept next to it or in its Game Art folder.
pub fn scan_local_art(game_path: &Path, title: &str, system: &str) -> Vec<ArtCand> {
    let mut out = Vec::new();
    let up = |img: image::RgbaImage| image::imageops::resize(&img, img.width() * 8, img.height() * 8, image::imageops::FilterType::Nearest);
    match system {
        "nds" => {
            if let Some(i) = nds_icon(game_path) {
                out.extend(cand("Icon from the DS cartridge banner".into(), png_bytes(&up(i))));
            }
        }
        "3ds" => {
            if let Some(i) = ctr_icon(game_path) {
                out.extend(cand("Icon from the 3DS game data".into(), png_bytes(&up(i))));
            }
        }
        _ => {}
    }
    let mut files: Vec<PathBuf> = Vec::new();
    let dir = game_path.parent().unwrap_or(game_path);
    let add_dir = |d: &Path, files: &mut Vec<PathBuf>| {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_file() && ["png", "jpg", "jpeg"].contains(&ext(&p).as_str()) {
                files.push(p);
            }
        }
    };
    if ["wine", "native"].contains(&system) {
        add_dir(dir, &mut files);
        add_dir(&dir.join("Graphics/Titles"), &mut files);
    } else if !dir.ends_with("ROMs") && !dir.parent().map(|p| p.ends_with("ROMs")).unwrap_or(false) {
        add_dir(dir, &mut files); // a ROM in its own folder: images next to it
    }
    let art_root = games_dir().join("Game Art");
    for e in std::fs::read_dir(&art_root).into_iter().flatten().flatten() {
        if crate::art::norm(&e.file_name().to_string_lossy()) == crate::art::norm(title) {
            add_dir(&e.path(), &mut files);
        }
    }
    files.sort();
    files.dedup();
    // Biggest images first: title screens and key art, not tiny UI bits.
    files.sort_by_key(|p| std::cmp::Reverse(std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)));
    for p in files.into_iter().take(24) {
        if let Ok(b) = std::fs::read(&p) {
            if let Some(c) = cand(p.file_name().unwrap_or_default().to_string_lossy().into_owned(), b) {
                out.push(c);
            }
        }
        if out.len() >= 12 {
            break;
        }
    }
    out
}

/// Saves chosen artwork (original bytes, so APNG stays animated) and records it in art.toml.
pub fn apply_art(title: &str, picks: &[(&str, &ArtCand)]) -> Result<(), String> {
    let dir = games_dir().join("Game Art").join(title.replace('/', "-"));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut store = crate::art::load_art_file();
    let entry = store.entry(title.to_string()).or_default();
    for (role, c) in picks {
        let p = dir.join(format!("lantern-{role}.{}", if c.ext == "apng" { "png" } else { c.ext }));
        write_atomic(&p, &c.bytes).map_err(|e| e.to_string())?;
        let v = Some(p.to_string_lossy().into_owned());
        match *role {
            "cover" => entry.cover = v,
            "hero" => entry.hero = v,
            _ => entry.logo = v,
        }
    }
    let text = toml::to_string(&store).map_err(|e| e.to_string())?;
    write_atomic(&crate::art::art_file(), text.as_bytes()).map_err(|e| e.to_string())
}

/// Is there an internet connection? Opens (and closes) one TCP connection, sends nothing.
pub fn online() -> bool {
    use std::net::{SocketAddr, TcpStream};
    ["1.1.1.1:443", "8.8.8.8:443"].iter().any(|a| {
        a.parse::<SocketAddr>()
            .map(|addr| TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(1500)).is_ok())
            .unwrap_or(false)
    })
}

// ---- patching a chosen game ---------------------------------------------------

/// Is `rom` the exact clean ROM `patch` was made for? Some(true) checked and matching,
/// Some(false) checked and different, None when the patch format can't tell (IPS).
pub fn patch_fits(patch: &Path, rom: &Path) -> Option<bool> {
    if is_patch_set(patch) {
        let set = crate::patchset::PatchSet::open(patch).ok()?;
        return crate::patchset::quick_match(&set, rom).ok();
    }
    let p = std::fs::read(patch).ok()?;
    if p.starts_with(b"BPS1") {
        Some(crate::patch::bps_source_matches(&p, rom))
    } else if p.starts_with(&[0xD6, 0xC3, 0xC4]) {
        let src = std::fs::read(rom).ok()?;
        Some(crate::vcdiff::decode(&p, &src, true).is_ok())
    } else {
        None
    }
}

/// The clean ROM for a library game: a ROM hack's own base, else the game file itself.
pub fn clean_rom_of(g: &Game) -> PathBuf {
    g.base.as_deref().map(expand).unwrap_or_else(|| expand(&g.path))
}

/// Library games a patch could apply to (ROM systems), best matches first:
/// (title, clean ROM, fits).
pub fn patch_candidates(patch: &Path, lib: &Library) -> Vec<(String, PathBuf, Option<bool>)> {
    if is_patch_set(patch) {
        // 3DS: library games plus 3DS dumps in the ROM folder that aren't in it.
        let mut v: Vec<(String, PathBuf, Option<bool>)> = lib.games.iter().filter(|g| g.system == "3ds").map(|g| (g.title.clone(), expand(&g.path))).filter(|(_, p)| p.exists()).map(|(t, p)| { let f = patch_fits(patch, &p); (t, p, f) }).collect();
        for e in std::fs::read_dir(games_dir().join("ROMs/3DS")).into_iter().flatten().flatten() {
            let p = e.path();
            if ["3ds", "cci", "cxi"].contains(&ext(&p).as_str()) && !v.iter().any(|(_, b, _)| *b == p) {
                let f = patch_fits(patch, &p);
                v.push((format!("File: {}", p.file_name().unwrap_or_default().to_string_lossy()), p, f));
            }
        }
        v.sort_by_key(|(t, _, f)| (match f { Some(true) => 0, None => 1, Some(false) => 2 }, t.to_lowercase()));
        return v;
    }
    let mut v: Vec<(String, PathBuf, Option<bool>)> = lib
        .games
        .iter()
        .filter(|g| matches!(g.system.as_str(), "gba" | "gb" | "gbc" | "nds"))
        .map(|g| {
            let base = clean_rom_of(g);
            let fits = patch_fits(patch, &base);
            (g.title.clone(), base, fits)
        })
        .filter(|(_, b, _)| b.exists())
        .collect();
    v.sort_by_key(|(t, _, f)| (match f { Some(true) => 0, None => 1, Some(false) => 2 }, t.to_lowercase()));
    v
}

/// Builds `patch` onto `base` as a new game in the library (the base is left alone).
pub fn patch_as_new(patch: &Path, base: &Path, title: &str, lib: &Library) -> Result<String, String> {
    if is_patch_set(patch) {
        return patch_set_as_new(patch, base, title, lib, &|m| eprintln!("lantern: {m}"));
    }
    let mut d = detect(patch, lib)?;
    if d.what != What::Patch {
        return Err("that isn't a patch file".into());
    }
    d.base = Some(base.to_path_buf());
    d.base_verified = patch_fits(patch, base) == Some(true);
    d.system = crate::config::system_for_ext(&ext(base)).unwrap_or("nds").to_string();
    d.title = title.to_string();
    install(&d, true, lib)
}

/// Rebuilds a library game with `patch` applied to its clean ROM and points the game at
/// the result. The patched file keeps the game's file name, so its saves, save profiles
/// and states carry over. The clean ROM is kept (it's the hack's base from now on).
pub fn patch_replace_game(patch: &Path, title: &str, lib: &Library) -> Result<String, String> {
    if is_patch_set(patch) {
        return Err("3DS patch sets build a new game with its own title and save; use “Create a new title”".into());
    }
    let g = lib.games.iter().find(|g| g.title == title).ok_or("that game isn't in the library any more")?;
    let base = clean_rom_of(g);
    let verified = patch_fits(patch, &base) == Some(true);
    let kept_patch = place(patch, games_dir().join("Patches"));
    if !kept_patch.exists() {
        move_or_copy(patch, &kept_patch, true)?;
    }
    let cur = expand(&g.path);
    let out = games_dir().join("ROMs/Hacks").join(cur.file_name().unwrap_or_default());
    if out == base {
        return Err("the clean ROM is already in the Hacks folder under the same name; move it out first".into());
    }
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    // Keep the current file until the new one is built.
    if out.exists() {
        let _ = std::fs::copy(&out, out.with_extension(format!("{}.before-patch", ext(&out))));
    }
    crate::patch::build(&base, &kept_patch, &out, verified)?;
    crate::config::edit_game(
        title,
        &[
            ("path", Some(toml_str(&tilde(&out)))),
            ("base", Some(toml_str(&tilde(&base)))),
            ("patch", Some(toml_str(&tilde(&kept_patch)))),
            ("kind", Some(toml_str("hack"))),
            // Rebuilds must not insist on a checksum the patch didn't match.
            ("patch_checksum", if verified { None } else { Some("false".into()) }),
        ],
    )?;
    Ok(format!("{title} now runs the patched version ({}). Saves and states carry over; the clean ROM stays at {}.", kept_patch.file_name().unwrap_or_default().to_string_lossy(), tilde(&base)))
}

/// Patches a game file that isn't in the library, in place: the original is kept next to
/// it as "<name>.unpatched.<ext>", and the patched game is added to the library.
pub fn patch_replace_file(patch: &Path, rom: &Path, title: &str, lib: &Library) -> Result<String, String> {
    if is_patch_set(patch) {
        return Err("3DS patch sets build a new game with its own title and save; use “Create a new title”".into());
    }
    let e = ext(rom);
    let backup = rom.with_extension(format!("unpatched.{e}"));
    if backup.exists() {
        return Err(format!("{} already exists: this file looks patched already", backup.display()));
    }
    std::fs::copy(rom, &backup).map_err(|er| format!("couldn't keep the original: {er}"))?;
    let verified = patch_fits(patch, &backup) == Some(true);
    let kept_patch = place(patch, games_dir().join("Patches"));
    if !kept_patch.exists() {
        move_or_copy(patch, &kept_patch, true)?;
    }
    if let Err(er) = crate::patch::build(&backup, &kept_patch, rom, verified) {
        let _ = std::fs::rename(&backup, rom);
        return Err(er);
    }
    let system = crate::config::system_for_ext(&e).unwrap_or("nds");
    let title = unique_title(title, lib);
    let entry = format!(
        "\n[[game]]\ntitle = {title:?}\nkind = \"hack\"\nsystem = {system:?}\nbase = {:?}\npatch = {:?}\npath = {:?}\n{}",
        tilde(&backup),
        tilde(&kept_patch),
        tilde(rom),
        if verified { "" } else { "patch_checksum = false\n" }
    );
    let p = Library::path();
    let text = std::fs::read_to_string(&p).map_err(|er| er.to_string())?;
    write_atomic(&p, (text + &entry).as_bytes()).map_err(|er| er.to_string())?;
    Ok(title)
}

/// A folder holding a 3DS patch set (`_base_manifest.json` + per-file patches).
pub fn is_patch_set(p: &Path) -> bool {
    p.is_dir() && p.join("_base_manifest.json").is_file()
}

/// Builds a 3DS patch set onto a clean game as a new .cxi in ~/Games/Lantern/ROMs/3DS and adds
/// it to the library. The original game is left alone.
pub fn patch_set_as_new(set_dir: &Path, base: &Path, title: &str, lib: &Library, progress: &dyn Fn(String)) -> Result<String, String> {
    let set = crate::patchset::PatchSet::open(set_dir)?;
    let title = unique_title(title, lib);
    let out = games_dir().join("ROMs/3DS").join(format!("{}.cxi", title.replace('/', "-")));
    if out.exists() {
        return Err(format!("{} already exists", out.display()));
    }
    if let Some(d) = out.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    if let Err(e) = crate::patchset::build(&set, base, &out, progress) {
        let _ = std::fs::remove_file(&out);
        return Err(e);
    }
    let entry = format!("\n[[game]]\ntitle = {title:?}\nkind = \"hack\"\nsystem = \"3ds\"\npath = {:?}\n", tilde(&out));
    let p = Library::path();
    let text = std::fs::read_to_string(&p).map_err(|e| e.to_string())?;
    write_atomic(&p, (text + &entry).as_bytes()).map_err(|e| e.to_string())?;
    Ok(title)
}
