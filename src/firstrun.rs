//! First launch: finds installed libretro cores and ROM folders so a new Lantern starts
//! with a working library instead of an error. Also fills in cores an existing library
//! doesn't name (only in memory; library.toml is left alone).

use crate::config::{home, Library};
use std::path::{Path, PathBuf};

/// Cores Lantern can use for each system, best first. Lantern is tested with mGBA,
/// melonDS and Azahar; the others are fallbacks.
const PREFERRED: [(&str, &[&str]); 5] = [
    ("gba", &["mgba", "vbam", "vba_next", "gpsp"]),
    ("gbc", &["gambatte", "sameboy", "mgba", "gearboy"]),
    ("gb", &["gambatte", "sameboy", "mgba", "gearboy"]),
    ("nds", &["melonds", "melondsds", "desmume"]),
    ("3ds", &["azahar", "citra"]),
];

/// Where the cores Lantern ships with are, for each way it's installed: next to the
/// program (Windows, a plain folder), in the .app's Resources (macOS), or under lib/
/// (AppImage and Linux packages). Also a cores/ folder in the source tree when run with
/// `cargo run`.
fn bundled_core_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    let Some(exe_dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) else { return v };
    v.push(exe_dir.join("cores"));
    v.push(exe_dir.join("../Resources/cores"));
    for name in ["lantern", "Lantern"] {
        v.push(exe_dir.join("../lib").join(name).join("cores"));
    }
    if let Some(appdir) = std::env::var_os("APPDIR") {
        let appdir = PathBuf::from(appdir);
        for name in ["lantern", "Lantern"] {
            v.push(appdir.join("usr/lib").join(name).join("cores"));
        }
    }
    v.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("cores"));
    v
}

/// Where cores are looked for, in order: the ones Lantern ships with, then where
/// RetroArch and distro packages keep them on this OS.
fn core_dirs() -> Vec<PathBuf> {
    let h = home();
    let mut v = bundled_core_dirs();
    if cfg!(windows) {
        if let Some(a) = dirs::config_dir() {
            v.push(a.join("RetroArch/cores"));
        }
        v.push(PathBuf::from("C:/RetroArch-Win64/cores"));
        v.push(PathBuf::from("C:/Program Files (x86)/Steam/steamapps/common/RetroArch/cores"));
    } else if cfg!(target_os = "macos") {
        v.push(h.join("Library/Application Support/RetroArch/cores"));
    } else {
        v.push(h.join(".var/app/org.libretro.RetroArch/config/retroarch/cores")); // Flatpak (Steam Deck / EmuDeck)
        v.push(h.join(".config/retroarch/cores"));
        v.push(h.join(".local/share/Steam/steamapps/common/RetroArch/cores"));
        v.push(PathBuf::from("/usr/lib/libretro"));
        v.push(PathBuf::from("/usr/lib/x86_64-linux-gnu/libretro"));
        v.push(PathBuf::from("/usr/local/lib/libretro"));
    }
    v
}

fn core_file(name: &str) -> String {
    let ext = if cfg!(windows) {
        "dll"
    } else if cfg!(target_os = "macos") {
        "dylib"
    } else {
        "so"
    };
    format!("{name}_libretro.{ext}")
}

/// The best installed core for `system`, if any.
pub fn find_core(system: &str) -> Option<PathBuf> {
    let names = PREFERRED.iter().find(|(s, _)| *s == system)?.1;
    let dirs = core_dirs();
    names.iter().find_map(|n| dirs.iter().map(|d| d.join(core_file(n))).find(|p| p.is_file()))
}

/// ROM folders worth scanning: Lantern's own, plus EmuDeck's (home or SD card).
fn rom_dirs() -> Vec<PathBuf> {
    let h = home();
    let mut roots = vec![h.join("Emulation/roms")];
    if let Ok(media) = std::fs::read_dir("/run/media") {
        for user in media.flatten() {
            // /run/media/<user>/<card>/Emulation/roms, or /run/media/<card>/Emulation/roms
            roots.push(user.path().join("Emulation/roms"));
            if let Ok(cards) = std::fs::read_dir(user.path()) {
                roots.extend(cards.flatten().map(|c| c.path().join("Emulation/roms")));
            }
        }
    }
    let g = crate::config::games_dir();
    let mut v = vec![g.join("ROMs"), g.join("ROMs/GBA"), g.join("ROMs/NDS"), g.join("ROMs/3DS")];
    for r in roots {
        for sys in ["gba", "gb", "gbc", "nds", "n3ds", "3ds"] {
            let d = r.join(sys);
            if d.is_dir() && !v.iter().any(|x| same(x, &d)) {
                v.push(d);
            }
        }
    }
    v.retain(|d| d.is_dir());
    v
}

fn same(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// Shortens a path under the home folder to ~/… (library.toml stays portable).
fn tilde(p: &Path) -> String {
    match p.strip_prefix(home()) {
        Ok(r) => format!("~/{}", r.to_string_lossy().replace('\\', "/")),
        Err(_) => p.to_string_lossy().into_owned(),
    }
}

/// The text of a new library.toml: every core and ROM folder found on this machine.
/// Only those two settings are written; everything else keeps its default.
pub fn library_text() -> String {
    let mut cores = toml::Table::new();
    for (sys, _) in PREFERRED {
        if let Some(c) = find_core(sys) {
            cores.insert(sys.to_string(), toml::Value::String(tilde(&c)));
        }
    }
    let mut t = toml::Table::new();
    t.insert("rom_dirs".into(), toml::Value::Array(rom_dirs().iter().map(|d| toml::Value::String(tilde(d))).collect()));
    t.insert("cores".into(), toml::Value::Table(cores));
    format!(
        "# Lantern's library. Made on first launch from the cores and ROM folders found on\n\
         # this computer; games in rom_dirs show up on their own, and Add Game adds more.\n\n{}",
        toml::to_string(&t).unwrap_or_default()
    )
}

/// Cores the library doesn't name (or names but that are gone) are filled in from
/// what's installed, so games still start after a library moves to another machine.
pub fn fill_missing_cores(lib: &mut Library) {
    for (sys, _) in PREFERRED {
        let ok = lib.cores.get(sys).map(|c| crate::config::expand(c).is_file()).unwrap_or(false);
        if !ok {
            if let Some(c) = find_core(sys) {
                lib.cores.insert(sys.to_string(), tilde(&c));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    /// With cores fetched into cores/ (tools/fetch_cores.py), Lantern uses those first.
    /// Skipped unless run with --ignored, since it needs the download.
    #[test]
    #[ignore]
    fn bundled_cores_come_first() {
        for sys in ["gba", "gb", "gbc", "nds", "3ds"] {
            let p = super::find_core(sys).expect("no core");
            println!("{sys}: {}", p.display());
            assert!(p.starts_with(concat!(env!("CARGO_MANIFEST_DIR"), "/cores")), "{sys} used {}", p.display());
        }
    }
}

/// What stops library games from starting on this computer: a console with no core, or
/// Windows fan games with no Wine. Empty when everything can start.
pub fn problems(lib: &Library) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for g in &lib.games {
        if !seen.insert(g.system.clone()) {
            continue;
        }
        let n = lib.games.iter().filter(|x| x.system == g.system).count();
        let games = if n == 1 { "1 game".to_string() } else { format!("{n} games") };
        match g.system.as_str() {
            "wine" => {
                let has_wine = std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join("wine").is_file()));
                if !cfg!(windows) && !has_wine {
                    out.push(format!("Wine isn't installed, so {games} (Windows fan games) can't start"));
                }
            }
            "native" => {}
            sys => {
                let set = lib.cores.get(sys).or_else(|| if sys == "gb" { lib.cores.get("gbc") } else { None }).map(|p| crate::config::expand(p));
                if !set.is_some_and(|p| p.exists()) && find_core(sys).is_none() {
                    out.push(format!("No {} emulator core, so {games} can't start (install it in RetroArch)", crate::config::system_label(sys)));
                }
            }
        }
    }
    out
}

/// Keeps every file the library uses inside ~/Games/Lantern, so clearing Downloads (or removing
/// another program) can't lose a game: library files in ~/Downloads are moved there,
/// files elsewhere are copied (another program may still use them). EmuDeck and SD
/// card folders stay where they are. File names don't change, so saves and states keep
/// matching. Returns one line per file handled.
pub fn adopt(lib: &Library) -> Vec<String> {
    let h = home();
    let games = crate::addgame::games_dir();
    let downloads = h.join("Downloads");
    let mut out = Vec::new();
    for g in &lib.games {
        for key in ["path", "base", "patch"] {
            let val = match key {
                "path" => Some(g.path.clone()),
                "base" => g.base.clone(),
                _ => g.patch.clone(),
            };
            let Some(val) = val else { continue };
            let src = crate::config::expand(&val);
            if src.starts_with(&games) || src.starts_with(h.join("Emulation")) || src.starts_with("/run/media") || !src.exists() {
                continue;
            }
            let moving = src.starts_with(&downloads);
            // A fan game is its whole folder; a ROM or patch is one file.
            let (from, rest, dest_dir) = if key == "path" && matches!(g.system.as_str(), "wine" | "native") {
                let base = if moving { downloads.clone() } else { src.parent().and_then(Path::parent).map(Path::to_path_buf).unwrap_or_default() };
                let Ok(rel) = src.strip_prefix(&base) else { continue };
                let top = rel.components().next().map(|c| base.join(c)).unwrap_or_default();
                let rest = src.strip_prefix(&top).map(Path::to_path_buf).unwrap_or_default();
                (top, rest, games.join("Fan Games"))
            } else {
                let sub = match (key, g.system.as_str()) {
                    ("patch", _) => "Patches".to_string(),
                    (_, _) if key == "path" && crate::game_kind(g) == "hack" => "ROMs/Hacks".into(),
                    (_, "gba") => "ROMs/GBA".into(),
                    (_, "nds") => "ROMs/NDS".into(),
                    (_, "3ds") => "ROMs/3DS".into(),
                    (_, s) => format!("ROMs/{}", s.to_uppercase()),
                };
                (src.clone(), PathBuf::new(), games.join(sub))
            };
            let Some(name) = from.file_name() else { continue };
            let dest = dest_dir.join(name);
            let new_path = if rest.as_os_str().is_empty() { dest.clone() } else { dest.join(&rest) };
            let done = if dest.exists() {
                Ok(()) // already there (same name): just point the library at it
            } else {
                let _ = std::fs::create_dir_all(&dest_dir);
                if moving && std::fs::rename(&from, &dest).is_ok() {
                    Ok(())
                } else {
                    copy_all(&from, &dest).and_then(|_| if moving { remove_all(&from) } else { Ok(()) })
                }
            };
            match done.and_then(|_| crate::config::edit_game(&g.title, &[(key, Some(crate::config::toml_str(&crate::addgame::tilde(&new_path))))])) {
                Ok(()) => out.push(format!("{} {}: {} → {}", if moving { "Moved" } else { "Copied" }, g.title, from.display(), dest.display())),
                Err(e) => out.push(format!("Couldn't keep {} in {}: {e}", g.title, crate::config::games_dir_label())),
            }
        }
    }
    out
}

fn copy_all(from: &Path, to: &Path) -> Result<(), String> {
    if from.is_dir() {
        std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
        for e in std::fs::read_dir(from).map_err(|e| e.to_string())?.flatten() {
            copy_all(&e.path(), &to.join(e.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(from, to).map(|_| ()).map_err(|e| e.to_string())
    }
}

fn remove_all(p: &Path) -> Result<(), String> {
    if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) }.map_err(|e| e.to_string())
}
