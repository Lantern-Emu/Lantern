//! Putting Lantern's menu over a PC game on Hyprland, and handing the game back after.
//!
//! Hyprland keeps a fullscreen game above a newly opened window and may not focus that
//! window, so the menu over a fan game could open behind it. Lantern asks Hyprland
//! directly instead: it lets go of the game's fullscreen, brings its own window to the
//! front, and on resume focuses the game again and puts its fullscreen back. Hyprland
//! 0.5x's Lua dispatchers are tried first, then the older plain ones. Elsewhere this does
//! nothing.

use std::process::Command;

/// The game's window while Lantern's menu is over it.
pub struct GameWindow {
    address: String,
    /// Hyprland's fullscreen mode for it: 0 none, 1 maximized, 2 fullscreen.
    fullscreen: u64,
}

fn running() -> bool {
    std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some()
}

fn hyprctl(args: &[&str]) -> Option<String> {
    let out = Command::new("hyprctl").args(args).output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Runs a dispatcher: the Lua form, or the plain one where that isn't understood.
fn dispatch(lua: &str, plain: &[&str]) {
    if hyprctl(&["dispatch", lua]).as_deref() == Some("ok") {
        return;
    }
    let mut args = vec!["dispatch"];
    args.extend_from_slice(plain);
    hyprctl(&args);
}

/// The window in front (the game's), before Lantern's menu opens. None off Hyprland.
pub fn game_window() -> Option<GameWindow> {
    if !running() {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(&hyprctl(&["activewindow", "-j"])?).ok()?;
    if v["pid"].as_u64() == Some(std::process::id() as u64) {
        return None;
    }
    Some(GameWindow { address: v["address"].as_str()?.to_string(), fullscreen: v["fullscreen"].as_u64().unwrap_or(0) })
}

/// Lets go of the game's fullscreen so Lantern's window can go above it.
pub fn before_menu(g: &GameWindow) {
    if g.fullscreen > 0 {
        let w = &g.address;
        dispatch(&format!("hl.dsp.window.fullscreen({{ action = \"unset\", window = \"address:{w}\" }})"), &["fullscreenstate", "0", "-1"]);
    }
}

/// Focuses Lantern's own window and brings it to the front.
pub fn raise_menu() {
    if !running() {
        return;
    }
    let me = format!("pid:{}", std::process::id());
    dispatch(&format!("hl.dsp.focus({{ window = \"{me}\" }})"), &["focuswindow", &me]);
    dispatch(&format!("hl.dsp.window.alter_zorder({{ mode = \"top\", window = \"{me}\" }})"), &["alterzorder", &format!("top,{me}")]);
}

/// Focuses the game again and puts back its fullscreen.
pub fn back_to_game(g: &GameWindow) {
    let w = format!("address:{}", g.address);
    dispatch(&format!("hl.dsp.focus({{ window = \"{w}\" }})"), &["focuswindow", &w]);
    if g.fullscreen > 0 {
        let (mode, plain) = if g.fullscreen == 1 { ("maximized", "1") } else { ("fullscreen", "0") };
        dispatch(&format!("hl.dsp.window.fullscreen({{ mode = \"{mode}\", action = \"set\", window = \"{w}\" }})"), &["fullscreen", plain, "set"]);
    }
}
