//! What Lantern set up for a newly added game: route data, live tracking, Bank support.

use crate::config::{expand, Game, Library};
use std::path::Path;

/// What Lantern set up for a game, as short lines for the user.
pub fn describe(g: &Game) -> Vec<String> {
    let mut v = Vec::new();
    let p = expand(&g.path);
    // Route guide.
    let tracker = crate::routes::Tracker::new(g);
    match (tracker.version, crate::routes::is_hack(g), matches!(g.system.as_str(), "wine" | "native")) {
        (Some(v_), _, _) => v.push(format!(
            "✓ Route guide: built-in wild Pokémon data for {}{}",
            pretty(v_),
            if tracker.live { ", following you as you play" } else { " (pick places in the pause menu)" }
        )),
        (None, true, _) if tracker.has_panel() => v.push("✓ Route guide: read from this hack's own game files".into()),
        (None, _, true) => {
            if crate::routes::offline(g).is_ok() {
                v.push("✓ Route guide: read from this game's own files".into());
            }
            v.push(if crate::pchook::supported(g) {
                "✓ Pause, speed-up and live place, party and wild Pokémon: Lantern's hook loads with the game".into()
            } else if crate::pchook::is_rgss_player(&expand(&g.path)) {
                "– Live tracking: this game runs on RPG Maker XP's own player, which can't load Lantern's hook (Lantern's menu can still close it)".into()
            } else {
                "– Live tracking: this PC game's engine can't be hooked (Lantern's menu can still close it)".into()
            });
        }
        _ => v.push("– Route guide: no wild Pokémon data for this game".into()),
    }
    // Bank.
    let bank = match g.system.as_str() {
        "gba" => {
            let big = std::fs::metadata(&p).map(|m| m.len() > 16 << 20).unwrap_or(false);
            if big { "reads the party (CFRU hack)" } else { "reads and writes its saves (Gen 3)" }
        }
        "nds" => match head_code(&p).and_then(|c| crate::official::game_by_code("nds", &c)).map(|g| g.gen) {
            Some(4) => "reads and writes its saves (Gen 4)",
            Some(5) => "reads and writes its saves (Gen 5)",
            _ => "can't read this game's saves yet",
        },
        "3ds" => match crate::routes::version_for(g).and_then(crate::official::game).map(|g| g.gen) {
            Some(6) => "reads and writes its saves (Gen 6), event gifts too",
            _ => "reads and writes its saves (Gen 7, re-signed like the game does)",
        },
        "wine" | "native" => "reads Essentials saves",
        _ => "can't read this game's saves",
    };
    v.push(format!("{} Bank: {bank}", if bank.starts_with("can't") { "–" } else { "✓" }));
    v
}

fn head_code(p: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut h = [0u8; 16];
    std::fs::File::open(p).ok()?.read_exact(&mut h).ok()?;
    Some(h[12..15].to_vec())
}

fn pretty(version: &str) -> String {
    crate::official::game(version).map_or_else(|| version.to_string(), |g| g.name.to_string())
}

/// Describes what's ready for a game just added.
pub fn after_add(title: &str) -> String {
    let Ok(lib) = Library::load() else { return String::new() };
    let Some(g) = lib.games.iter().find(|g| g.title == title) else { return String::new() };
    format!("{title} is ready.\n{}", describe(g).join("\n"))
}
