//! Automatic setup for new game files: everything Lantern can do on its own once a
//! game is added (through Add Game or by dropping files into the game folders).
//!
//! - 3DS .cia packages: decrypted with the user's keys; games are added to the library,
//!   updates and DLC installed into the 3DS core.
//! - Raw DS dumps: secure area unscrambled with the user's bios7.bin.
//! - Then a summary of what's ready for that game: route data, live tracking, Poké Bank.
//!
//! Files waiting for decryption are also picked up in the background at startup.

use crate::config::{data_dir, expand, Game, Library};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};

fn done_list() -> PathBuf {
    data_dir().join("auto-done.txt")
}

/// "name\tsize" for each package already handled (decrypted or installed).
fn is_done(p: &Path) -> bool {
    let key = stamp(p);
    std::fs::read_to_string(done_list()).map(|t| t.lines().any(|l| l == key)).unwrap_or(false)
}

fn mark_done(p: &Path) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(done_list()) {
        let _ = writeln!(f, "{}", stamp(p));
    }
}

fn stamp(p: &Path) -> String {
    let size = std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    format!("{}\t{size}", p.file_name().unwrap_or_default().to_string_lossy())
}

pub fn keys_present() -> bool {
    crate::ctr3ds::Keys::load().is_ok()
}

/// Decrypts one .cia. Ok(message, title of a game added to the library).
pub fn decrypt_cia(p: &Path) -> Result<(String, Option<String>), String> {
    let keys = crate::ctr3ds::Keys::load()?;
    let out_dir = crate::config::games_dir().join("ROMs/3DS");
    let (msg, game) = crate::ctr3ds::process(p, &out_dir, &keys)?;
    mark_done(p);
    let Some(cxi) = game else {
        return Ok((msg, None));
    };
    let stem = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let title = crate::title_from_cia_name(&stem);
    if title.contains("Bank") {
        return Ok(("Pokémon Bank only works online with Nintendo's servers, so it isn't added to the library".into(), None));
    }
    crate::add_to_library(&title, "3ds", &cxi)?;
    Ok((msg, Some(title)))
}

/// Everything waiting for automatic setup: .cia files Lantern hasn't handled (in the
/// "needs decrypting" folder and the ROM folders), and DS dumps still scrambled.
pub fn pending(lib: &Library) -> Vec<PathBuf> {
    let mut v = Vec::new();
    if keys_present() {
        let mut dirs = vec![crate::encrypted_dir()];
        dirs.extend(lib.rom_dirs.iter().map(|d| expand(d)));
        dirs.push(crate::config::games_dir().join("ROMs/3DS"));
        for d in dirs {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.extension().map(|x| x.eq_ignore_ascii_case("cia")).unwrap_or(false) && !is_done(&p) && !v.contains(&p) {
                    v.push(p);
                }
            }
        }
        // Games before their updates, so updates land after the base title exists.
        v.sort_by_key(|p| crate::ctr3ds::Cia::open(p).map(|c| c.kind() != "game").unwrap_or(true));
    }
    if crate::ndscrypt::bios_candidates().iter().any(|b| b.exists()) {
        for g in &lib.games {
            let p = expand(&g.path);
            if g.system == "nds" && crate::ndscrypt::needs_decrypt(&p) {
                v.push(p);
            }
        }
    }
    v
}

pub enum Msg {
    Progress(String),
    Done { changed: bool, summary: Vec<String> },
}

/// Runs the pending setup on a background thread.
pub fn start(jobs: Vec<PathBuf>) -> Receiver<Msg> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut summary = Vec::new();
        let mut changed = false;
        for p in jobs {
            let name = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let is_cia = p.extension().map(|x| x.eq_ignore_ascii_case("cia")).unwrap_or(false);
            let short = if is_cia { crate::title_from_cia_name(&name) } else { name.clone() };
            let _ = tx.send(Msg::Progress(format!("Setting up {short}…")));
            let r = if is_cia {
                decrypt_cia(&p).map(|(m, t)| match t {
                    Some(t) => format!("Added {t} (decrypted)"),
                    None if m.starts_with("installed") => format!("{short}: update / DLC installed into the 3DS emulator"),
                    None => format!("{short}: {m}"),
                })
            } else {
                crate::ndscrypt::fix_rom(&p).map(|_| format!("{short}: copy protection unscrambled"))
            };
            match r {
                Ok(m) => {
                    changed = true;
                    summary.push(m);
                }
                Err(e) => {
                    if is_cia {
                        mark_done(&p); // don't retry the same failure every start; Add Game can retry
                    }
                    summary.push(format!("{short}: {e}"));
                }
            }
        }
        let _ = tx.send(Msg::Done { changed, summary });
    });
    rx
}

/// What Lantern set up for a game, as short lines for the user.
pub fn describe(g: &Game) -> Vec<String> {
    let mut v = Vec::new();
    let p = expand(&g.path);
    if g.system == "nds" {
        if crate::ndscrypt::needs_decrypt(&p) {
            v.push("✗ Raw cartridge dump: add bios7.bin from your own DS / DSi / 3DS to ~/.config/lantern/ds/ and Lantern unscrambles it".into());
        } else if PathBuf::from(format!("{}.secure-area.bak", p.display())).exists() {
            v.push("✓ Copy protection unscrambled with your DS BIOS (original bytes kept beside the ROM)".into());
        }
    }
    // Route guide.
    let tracker = crate::routes::Tracker::new(g);
    match (tracker.version, crate::routes::is_hack(g), matches!(g.system.as_str(), "wine" | "native")) {
        (Some(v_), _, _) => v.push(format!(
            "✓ Route guide: built-in wild Pokémon data for {}{}",
            pretty(v_),
            if tracker.live { ", following you as you play" } else { " (pick places in the pause menu)" }
        )),
        (None, true, _) if tracker.has_panel() => v.push("✓ Route guide: read from this hack's own game files".into()),
        (None, _, true) if crate::pchook::supported(g) => v.push("✓ Route guide, pause and speed-up: Lantern's hook loads with the game".into()),
        (None, _, true) => v.push("– Route guide: this PC game's engine can't be hooked (Lantern's menu can still close it)".into()),
        _ => v.push("– Route guide: no wild Pokémon data for this game".into()),
    }
    // Poké Bank.
    let bank = match g.system.as_str() {
        "gba" => {
            let big = std::fs::metadata(&p).map(|m| m.len() > 16 << 20).unwrap_or(false);
            if big { "reads the party (CFRU hack)" } else { "reads and writes its saves (Gen 3)" }
        }
        "nds" => match head_code(&p).as_deref() {
            Some(b"IPK") | Some(b"IPG") | Some(b"CPU") | Some(b"ADA") | Some(b"APA") => "reads and writes its saves (Gen 4)",
            Some(b"IRB") | Some(b"IRA") | Some(b"IRE") | Some(b"IRD") => "reads and writes its saves (Gen 5)",
            _ => "can't read this game's saves yet",
        },
        "3ds" => match crate::routes::version_for(g) {
            Some("x" | "y" | "omega-ruby" | "alpha-sapphire") => "reads and writes its saves (Gen 6), event gifts too",
            _ => "reads and writes its saves (Gen 7, re-signed like the game does)",
        },
        "wine" | "native" => "reads Essentials saves",
        _ => "can't read this game's saves",
    };
    v.push(format!("{} Poké Bank: {bank}", if bank.starts_with("can't") { "–" } else { "✓" }));
    v
}

fn head_code(p: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut h = [0u8; 16];
    std::fs::File::open(p).ok()?.read_exact(&mut h).ok()?;
    Some(h[12..15].to_vec())
}

fn pretty(version: &str) -> String {
    match version {
        "firered" => "FireRed".into(),
        "leafgreen" => "LeafGreen".into(),
        "heartgold" => "HeartGold".into(),
        "soulsilver" => "SoulSilver".into(),
        "omega-ruby" => "Omega Ruby".into(),
        "alpha-sapphire" => "Alpha Sapphire".into(),
        "ultra-sun" => "Ultra Sun".into(),
        "ultra-moon" => "Ultra Moon".into(),
        "black-2" => "Black 2".into(),
        "white-2" => "White 2".into(),
        v => {
            let mut c = v.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }
    }
}

/// Runs the per-game setup after Add Game (fixes DS dumps) and describes the result.
pub fn after_add(title: &str) -> String {
    let Ok(lib) = Library::load() else { return String::new() };
    let Some(g) = lib.games.iter().find(|g| g.title == title) else { return String::new() };
    if g.system == "nds" {
        let _ = crate::ndscrypt::fix_rom(&expand(&g.path));
    }
    format!("{title} is ready.\n{}", describe(g).join("\n"))
}
