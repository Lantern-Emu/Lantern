//! Lantern's own folder, ~/Games/Lantern, for installs from before it existed (when
//! Lantern kept its files loose in ~/Games beside other games). Lantern asks first: at
//! startup, and any time later from Settings → Lantern folder. Nothing moves unless the
//! player says yes; saying no keeps the old layout working exactly as before (new games,
//! patches and art keep going into ~/Games).
//!
//! What moves: the folders Lantern made (ROMs, Patches, Gifts, System Files, Imports,
//! Incoming), the Game Art folders the library uses, and fan-game folders the library
//! points at (into Fan Games/). Everything is renamed, never copied and deleted: a file
//! whose new place is already taken stays where it is, and the library keeps pointing at
//! it. library.toml and art.toml are backed up first (`*.before-lantern-folder`), then
//! only the paths that moved are rewritten; a log is kept in the data folder
//! (lantern-folder.log). Steam shortcuts to moved fan games are pointed at the new place
//! too (their app ids, and so their Proton saves, stay the same); while Steam is open
//! that waits for a launch of Lantern with Steam closed.

use crate::config::{data_dir, home, write_atomic, Library};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};

/// The folders Lantern made directly in ~/Games, moved whole.
const OWN: [&str; 6] = ["ROMs", "Patches", "Gifts", "System Files", "Imports", "Incoming"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    /// Files live in ~/Games/Lantern (new installs, and after the move).
    Lantern = 1,
    /// An older install with files in the old places, not asked yet.
    Ask = 2,
    /// The player chose to keep the old layout.
    Kept = 3,
}

static STATE: AtomicU8 = AtomicU8::new(0);

fn done_marker() -> PathBuf {
    data_dir().join("lantern-folder.done")
}
fn kept_marker() -> PathBuf {
    data_dir().join("lantern-folder.kept")
}
fn steam_pending() -> PathBuf {
    data_dir().join("lantern-folder.steam")
}

/// ~/Games/Lantern.
pub fn new_dir() -> PathBuf {
    home().join("Games").join("Lantern")
}
/// ~/Games: where older versions kept everything.
pub fn old_dir() -> PathBuf {
    home().join("Games")
}

pub fn state() -> State {
    match STATE.load(Ordering::Relaxed) {
        1 => State::Lantern,
        2 => State::Ask,
        3 => State::Kept,
        _ => {
            let s = decide();
            STATE.store(s as u8, Ordering::Relaxed);
            s
        }
    }
}

fn decide() -> State {
    if done_marker().exists() {
        return State::Lantern;
    }
    if kept_marker().exists() {
        return State::Kept;
    }
    let lib = Library::path();
    // A new install, or an older one with nothing in the old places: use the new folder.
    if !lib.exists() || plan(&old_dir(), &new_dir(), &used(&lib, &crate::art::art_file())).is_empty() {
        let _ = write_atomic(&done_marker(), b"");
        return State::Lantern;
    }
    State::Ask
}

/// Whether Lantern's files go in ~/Games/Lantern (otherwise the old ~/Games layout).
pub fn uses_lantern_dir() -> bool {
    state() == State::Lantern
}

/// Ask at startup: an older install that hasn't answered yet.
pub fn should_ask() -> bool {
    state() == State::Ask
}

/// Settings can still offer the move.
pub fn can_move() -> bool {
    matches!(state(), State::Ask | State::Kept)
}

/// The player said no: keep the old layout and don't ask at startup again.
pub fn keep() {
    let _ = write_atomic(&kept_marker(), b"");
    STATE.store(State::Kept as u8, Ordering::Relaxed);
}

/// Call at every launch, before the library is loaded: works out the layout and finishes
/// Steam shortcut updates that had to wait for Steam to close.
pub fn startup() {
    let _ = state();
    if steam_pending().exists() {
        if let Some(l) = fix_steam() {
            eprintln!("lantern: {l}");
        }
    }
}

/// The player said yes: moves everything into ~/Games/Lantern and points the library (and
/// Steam's shortcuts) at it. Returns what happened, one line each.
pub fn move_now() -> Vec<String> {
    let lib = Library::path();
    let (mut lines, moved) = migrate(&old_dir(), &new_dir(), &lib, &crate::art::art_file());
    let _ = std::fs::remove_file(kept_marker());
    let _ = write_atomic(&done_marker(), b"");
    STATE.store(State::Lantern as u8, Ordering::Relaxed);
    if cfg!(target_os = "linux") && !moved.is_empty() {
        let mut map = std::fs::read_to_string(steam_pending()).unwrap_or_default();
        for (f, t) in &moved {
            map.push_str(&format!("{}\t{}\n", f.display(), t.display()));
        }
        let _ = write_atomic(&steam_pending(), map.as_bytes());
        lines.extend(fix_steam());
    }
    let mut log = std::fs::read_to_string(data_dir().join("lantern-folder.log")).unwrap_or_default();
    log.push_str(&format!("Moved into {} on {}\n", new_dir().display(), chrono::Local::now().format("%Y-%m-%d %H:%M")));
    for l in &lines {
        log.push_str(l);
        log.push('\n');
    }
    let _ = write_atomic(&data_dir().join("lantern-folder.log"), log.as_bytes());
    lines
}

/// Is Steam running? (Its shortcuts file is rewritten by Steam when it closes.)
fn steam_running() -> bool {
    std::fs::read_dir("/proc").into_iter().flatten().flatten().any(|e| {
        std::fs::read_to_string(e.path().join("comm")).map(|c| c.trim() == "steam").unwrap_or(false)
    })
}

/// Every Steam shortcuts.vdf on this machine.
fn shortcut_files() -> Vec<PathBuf> {
    let h = home();
    let mut out: Vec<PathBuf> = Vec::new();
    for root in [h.join(".steam/steam"), h.join(".local/share/Steam"), h.join(".var/app/com.valvesoftware.Steam/.local/share/Steam")] {
        for u in std::fs::read_dir(root.join("userdata")).into_iter().flatten().flatten() {
            let f = u.path().join("config/shortcuts.vdf");
            if let Ok(c) = f.canonicalize() {
                if !out.contains(&c) {
                    out.push(c);
                }
            }
        }
    }
    out
}

/// Points paths in a binary shortcuts.vdf from each old folder to its new one. Values are
/// NUL-terminated strings (an Exe is quoted), so only whole values starting with a moved
/// folder change.
pub fn patch_vdf(data: &[u8], moves: &[(String, String)]) -> Vec<u8> {
    let mut moves: Vec<&(String, String)> = moves.iter().collect();
    moves.sort_by_key(|(f, _)| std::cmp::Reverse(f.len()));
    let mut out = Vec::with_capacity(data.len());
    let mut i = 0;
    while i < data.len() {
        if i > 0 && data[i - 1] == 0 {
            let q = (data[i] == b'"') as usize;
            let rest = &data[i + q..];
            if let Some((f, t)) = moves.iter().find(|(f, _)| {
                rest.starts_with(f.as_bytes()) && matches!(rest.get(f.len()), Some(b'/' | b'"' | 0))
            }) {
                out.extend_from_slice(&data[i..i + q]);
                out.extend_from_slice(t.as_bytes());
                i += q + f.len();
                continue;
            }
        }
        out.push(data[i]);
        i += 1;
    }
    out
}

/// Updates Steam's shortcuts from the waiting list of moves (when Steam is closed).
fn fix_steam() -> Option<String> {
    let text = std::fs::read_to_string(steam_pending()).ok()?;
    let moves: Vec<(String, String)> =
        text.lines().filter_map(|l| l.split_once('\t')).map(|(a, b)| (a.to_string(), b.to_string())).collect();
    if steam_running() {
        return Some("Steam is open: its shortcuts are updated the next time Lantern starts while Steam is closed".into());
    }
    let mut changed = 0;
    for f in shortcut_files() {
        let Ok(data) = std::fs::read(&f) else { continue };
        let out = patch_vdf(&data, &moves);
        if out == data {
            continue;
        }
        let mut bak = f.as_os_str().to_owned();
        bak.push(".before-lantern-folder");
        let bak = PathBuf::from(bak);
        if !bak.exists() && std::fs::copy(&f, &bak).is_err() {
            continue;
        }
        if write_atomic(&f, &out).is_ok() {
            changed += 1;
        }
    }
    let _ = std::fs::remove_file(steam_pending());
    (changed > 0).then(|| format!("Updated Steam's shortcuts to the moved games ({changed} file{})", if changed == 1 { "" } else { "s" }))
}

/// Every string in a TOML document (any depth).
fn strings(v: &toml::Value, out: &mut Vec<String>) {
    match v {
        toml::Value::String(s) => out.push(s.clone()),
        toml::Value::Array(a) => a.iter().for_each(|x| strings(x, out)),
        toml::Value::Table(t) => t.values().for_each(|x| strings(x, out)),
        _ => {}
    }
}

fn read_strings(p: &Path) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(t) = std::fs::read_to_string(p).ok().and_then(|t| t.parse::<toml::Table>().ok()) {
        strings(&toml::Value::Table(t), &mut out);
    }
    out
}

/// `~/x` -> home/x, against the given home (the folder that holds `old`).
fn expand_in(s: &str, home: &Path) -> PathBuf {
    match s.strip_prefix("~/").or_else(|| s.strip_prefix("~\\")) {
        Some(rest) => home.join(rest),
        None => PathBuf::from(s),
    }
}

/// Renames `from` to `to`. When `to` is already a folder, merges into it one entry at a
/// time; anything whose name is taken stays where it is. Nothing is ever deleted except
/// a folder left empty by the merge. Returns one line per thing left behind.
fn move_merge(from: &Path, to: &Path, left: &mut Vec<String>) {
    if !to.exists() && to.symlink_metadata().is_err() {
        if let Some(p) = to.parent() {
            if let Err(e) = std::fs::create_dir_all(p) {
                left.push(format!("Left {} where it is: {e}", from.display()));
                return;
            }
        }
        if let Err(e) = std::fs::rename(from, to) {
            left.push(format!("Left {} where it is: {e}", from.display()));
        }
        return;
    }
    let both_dirs = from.is_dir() && to.is_dir() && !from.is_symlink();
    if !both_dirs {
        left.push(format!("Left {} where it is: {} already exists", from.display(), to.display()));
        return;
    }
    if let Ok(rd) = std::fs::read_dir(from) {
        for e in rd.flatten() {
            move_merge(&e.path(), &to.join(e.file_name()), left);
        }
    }
    let _ = std::fs::remove_dir(from); // only succeeds when empty
}

/// Every string in library.toml and art.toml.
fn used(library: &Path, art: &Path) -> Vec<String> {
    let mut used: Vec<String> = read_strings(library);
    used.extend(read_strings(art));
    used.sort();
    used.dedup();
    used
}

/// (from, to) for every folder that would move. `old` is ~/Games, `new` ~/Games/Lantern.
fn plan(old: &Path, new: &Path, used: &[String]) -> Vec<(PathBuf, PathBuf)> {
    let home = old.parent().unwrap_or(old).to_path_buf();
    let mut moves: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut add = |from: PathBuf, to: PathBuf| {
        if from.exists() && !moves.iter().any(|(f, _)| from.starts_with(f)) {
            moves.retain(|(f, _)| !f.starts_with(&from));
            moves.push((from, to));
        }
    };
    for name in OWN {
        add(old.join(name), new.join(name));
    }
    let new_name = new.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    for s in used {
        let p = expand_in(s, &home);
        let Ok(rel) = p.strip_prefix(old) else { continue };
        let mut parts = rel.components();
        let Some(top) = parts.next().map(|c| c.as_os_str().to_os_string()) else { continue };
        if top == new_name || OWN.iter().any(|o| top == *o) {
            continue;
        }
        if top == "Game Art" {
            // Only the art Lantern uses; other programs' art stays in ~/Games/Game Art.
            if let Some(game) = parts.next() {
                add(old.join("Game Art").join(game), new.join("Game Art").join(game));
            }
        } else if parts.next().is_some() {
            // A fan game's own folder (its files are inside it).
            add(old.join(&top), new.join("Fan Games").join(&top));
        }
    }
    moves
}

/// Does the move with explicit folders (so it can be tested away from the real home).
/// `old` is ~/Games, `new` is ~/Games/Lantern. Returns what happened and the folders
/// that moved (from, to).
pub fn migrate(old: &Path, new: &Path, library: &Path, art: &Path) -> (Vec<String>, Vec<(PathBuf, PathBuf)>) {
    let home = old.parent().unwrap_or(old).to_path_buf();
    let used = used(library, art);
    let moves = plan(old, new, &used);
    if moves.is_empty() {
        return (Vec::new(), Vec::new());
    }

    let mut lines = Vec::new();
    let mut left = Vec::new();
    for (from, to) in &moves {
        let before = left.len();
        move_merge(from, to, &mut left);
        if left.len() == before {
            lines.push(format!("Moved {} → {}", from.display(), to.display()));
        }
    }

    // New value for each library string that pointed at something that moved: only when
    // the old path is gone and the new one is there (so a file left behind keeps its path).
    let mut changes: Vec<(String, String)> = Vec::new();
    for s in &used {
        let p = expand_in(s, &home);
        // art_dir set to the old Game Art folder: new art goes in the new one.
        if p == old.join("Game Art") && std::fs::create_dir_all(new.join("Game Art")).is_ok() {
            let np = new.join("Game Art");
            changes.push((s.clone(), if s.starts_with('~') { format!("~/{}", np.strip_prefix(&home).unwrap_or(&np).to_string_lossy().replace('\\', "/")) } else { np.to_string_lossy().into_owned() }));
            continue;
        }
        let Some((from, to)) = moves.iter().find(|(f, _)| p.starts_with(f)) else { continue };
        let np = to.join(p.strip_prefix(from).unwrap_or(Path::new("")));
        // A folder that was merged counts as moved even if something was left in it.
        let moved = if p.is_dir() { np.is_dir() } else { !p.exists() && np.exists() };
        if !moved {
            continue;
        }
        let ns = if s.starts_with('~') {
            match np.strip_prefix(&home) {
                Ok(r) => format!("~/{}", r.to_string_lossy().replace('\\', "/")),
                Err(_) => np.to_string_lossy().into_owned(),
            }
        } else {
            np.to_string_lossy().into_owned()
        };
        changes.push((s.clone(), ns));
    }
    for file in [library, art] {
        if let Err(e) = rewrite(file, &changes) {
            lines.push(format!("Couldn't update {}: {e}", file.display()));
        }
    }
    lines.extend(left);
    let moved = moves.into_iter().filter(|(f, t)| !f.exists() && t.exists()).collect();
    (lines, moved)
}

/// Replaces whole string values in a TOML file, keeping everything else (comments, order)
/// as it is. A copy from before is kept as `<name>.before-lantern-folder`.
fn rewrite(file: &Path, changes: &[(String, String)]) -> Result<(), String> {
    let Ok(text) = std::fs::read_to_string(file) else { return Ok(()) };
    let mut out = text.clone();
    for (old, new) in changes {
        let (q_old, q_new) = (crate::config::toml_str(old), crate::config::toml_str(new));
        if out.contains(&q_old) {
            out = out.replace(&q_old, &q_new);
        } else if !old.contains('\'') && out.contains(&format!("'{old}'")) {
            out = out.replace(&format!("'{old}'"), &crate::config::toml_str(new));
        }
    }
    if out == text {
        return Ok(());
    }
    // The result must still be valid TOML with the same shape.
    out.parse::<toml::Table>().map_err(|e| format!("rewritten file isn't valid: {e}"))?;
    let mut bak = file.as_os_str().to_owned();
    bak.push(".before-lantern-folder");
    std::fs::copy(file, PathBuf::from(bak)).map_err(|e| format!("couldn't back it up: {e}"))?;
    write_atomic(file, out.as_bytes()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(p: &Path, s: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, s).unwrap();
    }

    #[test]
    fn moves_everything_lantern_uses_and_nothing_else() {
        let h = std::env::temp_dir().join(format!("lantern-folder-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&h);
        let g = h.join("Games");
        let new = g.join("Lantern");
        put(&g.join("ROMs/NDS/Pokémon Black.nds"), "black");
        put(&g.join("ROMs/GBA/FireRed.gba"), "fr");
        put(&g.join("Patches/bb.xdelta"), "patch");
        put(&g.join("System Files/DS/bios7.bin"), "bios");
        put(&g.join("Gifts/card.pgf"), "gift");
        put(&g.join("Game Art/Pokémon Black/cover.png"), "art");
        put(&g.join("Game Art/Bloodborne/x.png"), "other");
        put(&g.join("Axon/Axon Beta/Game.exe"), "exe");
        put(&g.join("Axon/Axon Beta/Save1.rxdata"), "save");
        put(&g.join("Borderlands 4/b.exe"), "not lantern");
        // A ROM whose new place is taken: it must stay put and keep its path.
        put(&g.join("ROMs/GBA/Clash.gba"), "old");
        put(&new.join("ROMs/GBA/Clash.gba"), "new");
        let lib = h.join("cfg/library.toml");
        put(
            &lib,
            "# keep me\nrom_dirs = [\"~/Games/ROMs\"]\n\n[[game]]\ntitle = \"Pokémon Black\"\nsystem = \"nds\"\npath = \"~/Games/ROMs/NDS/Pokémon Black.nds\"\ncover = \"~/Games/Game Art/Pokémon Black/cover.png\"\n\n[[game]]\ntitle = \"Axon\"\nsystem = \"wine\"\npath = \"~/Games/Axon/Axon Beta/Game.exe\"\n\n[[game]]\ntitle = \"Clash\"\nsystem = \"gba\"\npath = \"~/Games/ROMs/GBA/Clash.gba\"\n",
        );
        let art = h.join("cfg/art.toml");
        put(&art, &format!("[\"Pokémon Black\"]\ncover = \"{}\"\n", g.join("Game Art/Pokémon Black/cover.png").display()));

        let (lines, moved) = migrate(&g, &new, &lib, &art);
        assert!(moved.iter().any(|(f, _)| f.ends_with("Axon")), "{moved:?}");
        assert!(lines.iter().any(|l| l.contains("Clash.gba where it is")), "{lines:?}");

        let t = std::fs::read_to_string(&lib).unwrap();
        assert!(t.starts_with("# keep me\n"));
        assert!(t.contains("rom_dirs = [\"~/Games/Lantern/ROMs\"]"), "{t}");
        assert!(t.contains("path = \"~/Games/Lantern/ROMs/NDS/Pokémon Black.nds\""), "{t}");
        assert!(t.contains("cover = \"~/Games/Lantern/Game Art/Pokémon Black/cover.png\""), "{t}");
        assert!(t.contains("path = \"~/Games/Lantern/Fan Games/Axon/Axon Beta/Game.exe\""), "{t}");
        assert!(t.contains("path = \"~/Games/ROMs/GBA/Clash.gba\""), "{t}");
        assert!(std::fs::read_to_string(&art).unwrap().contains(&new.join("Game Art/Pokémon Black/cover.png").display().to_string()));
        assert!(h.join("cfg/library.toml.before-lantern-folder").exists());

        for (p, s) in [
            ("ROMs/NDS/Pokémon Black.nds", "black"),
            ("ROMs/GBA/FireRed.gba", "fr"),
            ("ROMs/GBA/Clash.gba", "new"),
            ("Patches/bb.xdelta", "patch"),
            ("System Files/DS/bios7.bin", "bios"),
            ("Gifts/card.pgf", "gift"),
            ("Game Art/Pokémon Black/cover.png", "art"),
            ("Fan Games/Axon/Axon Beta/Save1.rxdata", "save"),
        ] {
            assert_eq!(std::fs::read_to_string(new.join(p)).unwrap(), s, "{p}");
        }
        assert_eq!(std::fs::read_to_string(g.join("ROMs/GBA/Clash.gba")).unwrap(), "old");
        assert!(g.join("Game Art/Bloodborne/x.png").exists());
        assert!(g.join("Borderlands 4/b.exe").exists());
        assert!(!g.join("Patches").exists() && !g.join("Axon").exists());

        // Running again changes nothing.
        let (again, _) = migrate(&g, &new, &lib, &art);
        assert!(again.iter().all(|l| l.contains("where it is")), "{again:?}");
        assert_eq!(std::fs::read_to_string(&lib).unwrap(), t);
        let _ = std::fs::remove_dir_all(&h);
    }

    #[test]
    fn steam_shortcuts_follow_moved_folders() {
        let moves = vec![
            ("/h/Games/Axon".to_string(), "/h/Games/Lantern/Fan Games/Axon".to_string()),
            ("/h/Games/Game Art/Pokémon Axon".to_string(), "/h/Games/Lantern/Game Art/Pokémon Axon".to_string()),
        ];
        let vdf = b"\x01Exe\x00\"/h/Games/Axon/Game.exe\"\x00\x01StartDir\x00/h/Games/Axon/\x00\x01icon\x00/h/Games/Game Art/Pok\xc3\xa9mon Axon/i.png\x00\x01Exe\x00\"/h/Games/Axon 2/Game.exe\"\x00\x02appid\x00\x01\x02\x03\x04\x08\x08";
        let out = patch_vdf(vdf, &moves);
        let want = b"\x01Exe\x00\"/h/Games/Lantern/Fan Games/Axon/Game.exe\"\x00\x01StartDir\x00/h/Games/Lantern/Fan Games/Axon/\x00\x01icon\x00/h/Games/Lantern/Game Art/Pok\xc3\xa9mon Axon/i.png\x00\x01Exe\x00\"/h/Games/Axon 2/Game.exe\"\x00\x02appid\x00\x01\x02\x03\x04\x08\x08";
        assert_eq!(String::from_utf8_lossy(&out), String::from_utf8_lossy(want));
        assert_eq!(patch_vdf(&out, &moves), out);
    }
}
