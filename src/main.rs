mod add_ui;
mod addgame;
mod art;
mod balls;
mod battle;
mod deco;
mod diag;
mod discord;
mod icons;
mod sprites;
mod spritefetch;
mod auto;
mod bank;
mod bank_ui;
mod config;
mod controls;
mod controls_ui;
mod game_menu;
mod route_ui;
mod ui;
mod osk;
mod dexdata;
mod dex_ui;
mod move_card;
mod gfx;
mod glctx;
mod cutecharm;
mod gifts;
mod giftshiny;
mod hunt;
mod hypr;
mod huntcount;
mod nuzlocke;
mod official;
mod patch;
mod patchset;
mod pchook;
mod vcdiff;
mod probe;
mod profiles;
mod retro;
mod romguide;
mod routes;
mod saves_ui;
mod settings;
mod settings_ui;
mod skin;
mod firstrun;
mod gamedirs;
mod gdrive;
mod lanternfolder;
mod sysfiles;
mod unpack;
mod update;

use config::{expand, system_label, Game, Library, Stats};
use gfx::{Align, Gfx, Hit};
use glctx::GlState;
use sdl2::audio::{AudioQueue, AudioSpecDesired};
use sdl2::controller::{Axis, Button, GameController};
use sdl2::event::Event;
use sdl2::keyboard::Keycode;
use sdl2::mouse::MouseButton;
use sdl2::pixels::{Color, PixelFormatEnum};
use sdl2::video::FullscreenType;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

const WHITE: Color = Color::RGBA(255, 255, 255, 255);
const CARD_W: f32 = 196.0;
const CARD_H: f32 = 294.0;
const CARD_GAP: f32 = 28.0;
/// Vertical distance between console shelves.
const ROW_PITCH: f32 = 400.0;
/// Where the focused shelf's heading sits.
const ROW_TOP: f32 = 420.0;

/// "official", "hack" or "fan": from the library entry, else guessed.
fn game_kind(g: &Game) -> &str {
    if let Some(k) = g.kind.as_deref() {
        return k;
    }
    match g.system.as_str() {
        "wine" | "native" => "fan",
        _ if g.patch.is_some() || g.path.contains("patched") => "hack",
        "gba" => {
            // Official GBA carts are at most 16 MB; bigger files are hacks.
            let big = std::fs::metadata(expand(&g.path)).map(|m| m.len() > 16 << 20).unwrap_or(false);
            if big { "hack" } else { "official" }
        }
        _ => "official",
    }
}

/// Console a system belongs to: (sort order, name).
fn shelf(system: &str) -> (u8, &'static str) {
    match system {
        "3ds" => (0, "Nintendo 3DS"),
        "nds" => (1, "Nintendo DS"),
        "gba" => (2, "Game Boy Advance"),
        "gbc" | "gb" => (3, "Game Boy Color"),
        _ => (4, "PC"),
    }
}
const MARGIN: f32 = 120.0;
/// Width of the route guide panel beside the game (logical px).
const HUD_W: f32 = 440.0;

/// `s` cut with an ellipsis to fit `max_w`.
fn fit_text(gfx: &mut Gfx, s: &str, px: f32, bold: bool, max_w: f32) -> String {
    if gfx.measure(s, px, bold).0 <= max_w {
        return s.to_string();
    }
    let mut t: String = s.to_string();
    while !t.is_empty() && gfx.measure(&format!("{t}…"), px, bold).0 > max_w {
        t.pop();
    }
    format!("{}…", t.trim_end())
}

/// `s` cut from the front with an ellipsis to fit `max_w` (a path: its end matters most).
fn fit_text_end(gfx: &mut Gfx, s: &str, px: f32, bold: bool, max_w: f32) -> String {
    if gfx.measure(s, px, bold).0 <= max_w {
        return s.to_string();
    }
    let mut t: String = s.to_string();
    while !t.is_empty() && gfx.measure(&format!("…{t}"), px, bold).0 > max_w {
        t.remove(0);
    }
    format!("…{t}")
}

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color::RGBA(r, g, b, a)
}

fn accent(system: &str) -> Color {
    match system {
        "gba" => rgba(124, 92, 255, 255),
        "gbc" | "gb" => rgba(64, 196, 140, 255),
        "nds" => rgba(80, 150, 255, 255),
        "3ds" => rgba(240, 70, 80, 255),
        _ => rgba(255, 170, 60, 255),
    }
}

// ---- navigation ------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Nav {
    Up,
    Down,
    Left,
    Right,
    Accept,
    Back,
    Menu,
    /// North face button (Y on Xbox pads) / P: opens the Bank.
    Alt,
    /// West face button (X on Xbox pads) / N: Add Game.
    Add,
    /// Start (alone) / S / F1: Settings.
    Settings,
    /// Back/View / V: Saves.
    Saves,
    /// LB / RB, [ / ]: previous / next save profile.
    PrevSave,
    NextSave,
}

struct Pads {
    list: Vec<GameController>,
    stick_x: i8,
    stick_y: i8,
}

fn nav_from_event(ev: &Event, pads: &mut Pads, xbox: bool) -> Option<Nav> {
    match ev {
        Event::KeyDown { keycode: Some(k), repeat, .. } => match *k {
            Keycode::Left => Some(Nav::Left),
            Keycode::Right => Some(Nav::Right),
            Keycode::Up => Some(Nav::Up),
            Keycode::Down => Some(Nav::Down),
            Keycode::Return | Keycode::KpEnter | Keycode::X if !repeat => Some(Nav::Accept),
            Keycode::Backspace | Keycode::Z if !repeat => Some(Nav::Back),
            Keycode::Escape if !repeat => Some(Nav::Menu),
            Keycode::P if !repeat => Some(Nav::Alt),
            Keycode::N if !repeat => Some(Nav::Add),
            Keycode::S | Keycode::F1 if !repeat => Some(Nav::Settings),
            Keycode::V if !repeat => Some(Nav::Saves),
            Keycode::LeftBracket if !repeat => Some(Nav::PrevSave),
            Keycode::RightBracket if !repeat => Some(Nav::NextSave),
            _ => None,
        },
        Event::ControllerButtonDown { button, which, .. } => {
            let (accept, back) = if xbox { (Button::A, Button::B) } else { (Button::B, Button::A) };
            match button {
                Button::DPadLeft => Some(Nav::Left),
                Button::DPadRight => Some(Nav::Right),
                Button::DPadUp => Some(Nav::Up),
                Button::DPadDown => Some(Nav::Down),
                Button::Guide => Some(Nav::Menu),
                Button::Y => Some(Nav::Alt),
                Button::X => Some(Nav::Add),
                Button::Back => Some(Nav::Saves),
                Button::LeftShoulder => Some(Nav::PrevSave),
                Button::RightShoulder => Some(Nav::NextSave),
                Button::Start => {
                    let back_held = pads
                        .list
                        .iter()
                        .any(|p| p.instance_id() == *which && p.button(Button::Back));
                    Some(if back_held { Nav::Menu } else { Nav::Settings })
                }
                // Both stick clicks: the menu button on a Steam Deck, whose Steam button
                // Steam keeps for itself.
                Button::LeftStick | Button::RightStick => {
                    let other = if *button == Button::LeftStick { Button::RightStick } else { Button::LeftStick };
                    let held = pads.list.iter().any(|p| p.instance_id() == *which && p.button(other));
                    held.then_some(Nav::Menu)
                }
                b if *b == accept => Some(Nav::Accept),
                b if *b == back => Some(Nav::Back),
                _ => None,
            }
        }
        Event::ControllerAxisMotion { axis, value, .. } => {
            let dir = if *value > 20000 { 1 } else if *value < -20000 { -1 } else if value.abs() < 8000 { 0 } else { return None };
            match axis {
                Axis::LeftX => {
                    let prev = pads.stick_x;
                    pads.stick_x = dir;
                    (prev != dir && dir != 0).then(|| if dir > 0 { Nav::Right } else { Nav::Left })
                }
                Axis::LeftY => {
                    let prev = pads.stick_y;
                    pads.stick_y = dir;
                    (prev != dir && dir != 0).then(|| if dir > 0 { Nav::Down } else { Nav::Up })
                }
                _ => None,
            }
        }
        _ => None,
    }
}

// ---- artwork ---------------------------------------------------------------

struct Art {
    card: Option<gfx::Tex>,
    /// The card is a default Poké Ball cover; the title goes on it in this colour.
    ball_ink: Option<Color>,
    backdrop: Option<gfx::Tex>,
    hero: Option<gfx::Tex>,
    logo: Option<gfx::Tex>,
}

/// A game's artwork worked out on the CPU (decoded, cropped, blurred), before upload.
/// Kept between windows, so rebuilding the window after a game only uploads it again.
struct ArtImages {
    card: Option<image::RgbaImage>,
    ball_ink: Option<Color>,
    backdrop: Option<image::RgbaImage>,
    hero: Option<image::RgbaImage>,
    logo: Option<image::RgbaImage>,
}

/// What a game's artwork depends on: its title (the Poké Ball cover) and each picture's
/// path, size and time, so a picture replaced in place is worked out again.
type ArtKey = (String, Vec<(String, u64, Option<std::time::SystemTime>)>);

fn art_key(g: &Game) -> ArtKey {
    let files = [&g.cover, &g.hero, &g.logo]
        .iter()
        .map(|p| {
            let p: String = (*p).clone().unwrap_or_default();
            let m = (!p.is_empty()).then(|| std::fs::metadata(expand(&p)).ok()).flatten();
            let (len, time) = m.map(|m| (m.len(), m.modified().ok())).unwrap_or((0, None));
            (p, len, time)
        })
        .collect();
    (g.title.clone(), files)
}

/// Every game's artwork as textures for this window. Pictures not worked out before are
/// done in parallel (decoding and blurring are the slow part); the rest come from memory.
fn load_arts(gfx: &Gfx, games: &[Game]) -> Vec<Art> {
    let _s = diag::step("loading game art");
    let tex = |i: &Option<image::RgbaImage>| i.as_ref().and_then(|i| gfx::texture_from_rgba(&gfx.tc, i));
    art_set(games)
        .iter()
        .map(|a| Art { card: tex(&a.card), ball_ink: a.ball_ink, backdrop: tex(&a.backdrop), hero: tex(&a.hero), logo: tex(&a.logo) })
        .collect()
}

/// Each game's [`ArtImages`], from memory or worked out now (in parallel).
fn art_set(games: &[Game]) -> Vec<std::sync::Arc<ArtImages>> {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    static CACHE: Mutex<Vec<(ArtKey, Arc<ArtImages>)>> = Mutex::new(Vec::new());
    let keys: Vec<ArtKey> = games.iter().map(art_key).collect();
    let mut have: HashMap<usize, Arc<ArtImages>> = {
        let c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        keys.iter().enumerate().filter_map(|(i, k)| c.iter().find(|(ck, _)| ck == k).map(|(_, a)| (i, a.clone()))).collect()
    };
    let todo: Vec<usize> = (0..games.len()).filter(|i| !have.contains_key(i)).collect();
    if !todo.is_empty() {
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(todo.len());
        let next = std::sync::atomic::AtomicUsize::new(0);
        let done = Mutex::new(Vec::new());
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| loop {
                    let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(&i) = todo.get(n) else { break };
                    let a = Arc::new(art_images(&games[i]));
                    done.lock().unwrap_or_else(|e| e.into_inner()).push((i, a));
                });
            }
        });
        have.extend(done.into_inner().unwrap_or_else(|e| e.into_inner()));
    }
    // Keep only what this library uses.
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = keys.iter().cloned().enumerate().filter_map(|(i, k)| Some((k, have.get(&i)?.clone()))).collect();
    (0..games.len()).map(|i| have[&i].clone()).collect()
}

fn art_images(g: &Game) -> ArtImages {
    let _s = diag::step("working out game art");
    let open = |p: &Option<String>| p.as_ref().and_then(|p| gfx::open_image(&expand(p)));
    let cover = open(&g.cover);
    let hero = open(&g.hero);
    let logo = open(&g.logo);
    let card = cover.as_ref().map(|c| {
        let aspect = c.width() as f32 / c.height() as f32;
        let mut img = if (aspect / (2.0 / 3.0) - 1.0).abs() < 0.15 {
            gfx::crop_to(c, 480, 720)
        } else {
            // Square icons, DS boxes, wide banners: show the whole image over a
            // blurred, darkened fill of itself instead of cropping it.
            let mut bg = image::imageops::blur(&gfx::crop_to(c, 160, 240), 6.0);
            for p in bg.pixels_mut() {
                for ch in 0..3 {
                    p.0[ch] = (p.0[ch] as f32 * 0.5) as u8;
                }
                p.0[3] = 255;
            }
            let mut bg = image::imageops::resize(&bg, 480, 720, image::imageops::FilterType::Triangle);
            let scale = (480.0 / c.width() as f32).min(720.0 / c.height() as f32);
            let (w, h) = ((c.width() as f32 * scale) as u32, (c.height() as f32 * scale) as u32);
            let fg = image::imageops::resize(c, w, h, image::imageops::FilterType::Lanczos3);
            image::imageops::overlay(&mut bg, &fg, ((480 - w) / 2) as i64, ((720 - h) / 2) as i64);
            bg
        };
        gfx::round_corners(&mut img, 26.0);
        img
    });
    // No cover: a Poké Ball styled after the title's colour.
    let ball = cover.is_none().then(|| balls::pick(&g.title));
    let card = card.or_else(|| {
        ball.map(|b| {
            let mut img = balls::cover(b, 480, 720);
            gfx::round_corners(&mut img, 26.0);
            img
        })
    });
    let ball_ink = ball.map(|b| {
        let c = balls::title_ink(b);
        rgba(c[0], c[1], c[2], 255)
    });
    let ball_img = (hero.is_none() && cover.is_none()).then(|| ball.map(|b| balls::cover(b, 480, 720))).flatten();
    let back_src = hero.as_ref().or(cover.as_ref()).or(ball_img.as_ref());
    let backdrop = back_src.map(gfx::backdrop);
    let hero = hero.map(|h| {
        // Wide art across the top, fading out toward its bottom edge.
        let w = 1920u32;
        let hgt = ((h.height() as f32 * w as f32 / h.width() as f32) as u32).clamp(300, 1080);
        let mut img = gfx::crop_to(&h, w, hgt);
        let fade_start = hgt as f32 * 0.35;
        for (_, y, p) in img.enumerate_pixels_mut() {
            let t = ((y as f32 - fade_start) / (hgt as f32 - fade_start)).clamp(0.0, 1.0);
            let a = 1.0 - t * t * (3.0 - 2.0 * t);
            p.0[3] = (p.0[3] as f32 * a) as u8;
        }
        img
    });
    ArtImages { card, ball_ink, backdrop, hero, logo }
}

// ---- playing a libretro game ----------------------------------------------

struct Session {
    core: retro::Core,
    gl: Option<GlState>,
    idx: usize,
    audio: AudioQueue<i16>,
    tex: Option<gfx::Tex>,
    tex_size: (u32, u32, bool),
    /// (part of the frame, where it is drawn) — one entry, or two for split DS screens.
    views: Vec<(sdl2::rect::Rect, sdl2::rect::Rect)>,
    /// DS only: show the two screens side by side instead of stacked.
    ds_side_by_side: Option<bool>,
    /// Whether the core's current frame really is its stacked layout (not the
    /// Companion or another full-frame view), with a little hysteresis.
    ds_stacked_now: bool,
    ds_votes: u32,
    /// The "Swap DS screens" hotkey: which DS screen is on the left.
    ds_swap: bool,
    menu: Option<usize>,
    /// A pause-menu row's dropdown (Speed, Route guide, Screens).
    menu_popup: Option<ui::Popup>,
    /// Fast-forward switched on from the pause menu: Some(speed), 0 = as fast as possible.
    ff: Option<u32>,
    ff_acc: f64,
    last_step: Instant,
    /// Generation / engine notes for the pause-menu descriptions.
    era: &'static str,
    /// Save profile in use.
    profile: String,
    /// Its nickname, else its name (the pause menu shows it).
    profile_label: String,
    sram_path: PathBuf,
    sram_last: Vec<u8>,
    /// Where the save came from, when it was brought over from another emulator.
    pub imported_from: Option<&'static str>,
    /// The save another emulator keeps for this game (title, file), kept the same as
    /// the Main save while playing it (profiles::sync_pair).
    shared: Option<(String, PathBuf)>,
    sram_check: Instant,
    /// Save-state slots 1 to profiles::STATE_SLOTS.
    state_paths: Vec<PathBuf>,
    started: Instant,
    xbox: bool,
    /// Keyboard / controller → game buttons and Lantern hotkeys.
    mapper: controls::Mapper,
    /// Fast-forward hotkey held this frame.
    ff_hold: bool,
    /// Route guide: live location + party, and the built-in encounter tables.
    guide: routes::Tracker,
    /// The guide panel beside the game.
    hud: bool,
    /// Pause → Route guide is open: (location shown, scroll).
    browse: Option<(usize, usize)>,
    /// The location picked in the guide, for games Lantern can't follow live.
    pinned: Option<usize>,
    /// Battle reading (battle.rs) and the battle going on, if any.
    battle_reader: battle::Reader,
    battle: Option<battle::Battle>,
    battle_check: Instant,
    /// The wild Pokémon last checked for shininess (its personality value).
    wild_seen: Option<u32>,
    /// Shiny starters and gifts (giftshiny.rs).
    gift_watch: giftshiny::GiftWatch,
    /// Why the pause menu opened by itself: a shiny appeared.
    shiny_alert: Option<String>,
    /// The Nuzlocke run for this game and save profile (nuzlocke.rs).
    nuz: Option<nuzlocke::Tracker>,
    /// Its key: the save file's name.
    nuz_key: String,
    /// Shiny hunt counters for this game and save profile (huntcount.rs).
    counter: huntcount::Hunts,
    /// The game's system, for its soft-reset buttons.
    system: String,
    /// Those buttons were all held last frame.
    reset_held: bool,
    /// Pause → Nuzlocke → Show the run is open: its scroll.
    nuz_view: Option<usize>,
    /// The Discord status (discord.rs), when switched on in Settings.
    presence: Option<discord::Presence>,
    presence_check: Instant,
    /// The game's name and when it started, for the Discord status.
    presence_game: String,
    presence_started: u64,
    /// Shiny-hunt grid: copies of this game running beside it (see hunt.rs).
    hunt: Option<hunt::Hunt>,
    /// How to start those copies.
    hunt_src: Option<hunt::Source>,
    /// The copies' textures and their sizes.
    hunt_tex: Vec<(Option<gfx::Tex>, (u32, u32, bool))>,
    /// DS: show only the top screen of each game in the grid.
    hunt_top_only: bool,
    /// A message for the caller to show (from pause-menu choices).
    note: Option<String>,
}


impl Session {
    fn start(
        game: &Game,
        idx: usize,
        lib: &Library,
        audio_sys: &sdl2::AudioSubsystem,
        window: &sdl2::video::Window,
        profile: &str,
    ) -> Result<Session, String> {
        let core_path = lib
            .cores
            .get(&game.system)
            .or_else(|| if game.system == "gb" { lib.cores.get("gbc") } else { None })
            .map(|p| expand(p))
            .ok_or_else(|| format!("No core set for {} in library.toml", system_label(&game.system)))?;
        if !core_path.exists() {
            return Err(format!("{} core not installed yet", system_label(&game.system)));
        }
        let rom = expand(&game.path);
        if gamedirs::offline(&rom) {
            return Err(format!("{} is on an SD card or drive that isn't in: put it in and try again", game.title));
        }
        if !rom.exists() {
            return Err(format!("Game file missing: {}", rom.display()));
        }
        let data = config::data_dir();
        let (sys_dir, save_dir, state_dir) = (data.join("system"), data.join("saves"), data.join("states"));
        for d in [&sys_dir, &save_dir, &state_dir] {
            let _ = std::fs::create_dir_all(d);
        }
        let mut core = retro::Core::load(&core_path, &rom, &sys_dir, &save_dir, lib.core_options.clone())?;
        let gl = match core.hw {
            Some(hw) => {
                let g = core.av.geometry;
                let st = GlState::create(window, hw, g.max_width, g.max_height)?;
                core.context_ready(st.fbo.id);
                Some(st)
            }
            None => None,
        };
        let stem = rom.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let sram_path = profiles::sram_path(game, profile);
        let nuz_key = sram_path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut sram_last = Vec::new();
        let mut imported_from = None;
        // The Main save is shared with another emulator: start from whichever is newer.
        let shared = (profile == profiles::MAIN).then(|| profiles::shared_save(game)).flatten();
        if let Some(theirs) = &shared {
            let had = sram_path.exists();
            if profiles::sync_pair(&game.title, &sram_path, theirs) == Some(profiles::Synced::Pulled) && !had {
                imported_from = Some(profiles::external_source(theirs));
            }
        }
        if let Some(sram) = core.sram() {
            // No Lantern save yet: bring over the newest save another emulator left for
            // the same ROM (RetroArch, DeSmuME, mGBA…). It's only read; Lantern keeps
            // its own copy from now on.
            let ext = (!sram_path.exists() && profile == profiles::MAIN).then(|| profiles::external_save(game)).flatten();
            let imported = ext.as_ref().and_then(|p| std::fs::read(p).ok());
            if let (Some(bytes), Some(p)) = (&imported, &ext) {
                eprintln!("lantern: imported save {}", p.display());
                imported_from = Some(profiles::external_source(p));
                let n = bytes.len().min(sram.len());
                sram[..n].copy_from_slice(&bytes[..n]);
            } else if let Ok(bytes) = std::fs::read(&sram_path) {
                let _ = std::fs::copy(&sram_path, save_dir.join(format!("{stem}.srm.bak")));
                let n = bytes.len().min(sram.len());
                sram[..n].copy_from_slice(&bytes[..n]);
            }
            sram_last = if imported.is_some() { Vec::new() } else { sram.to_vec() };
        }
        let rate = core.av.timing.sample_rate.round().max(8000.0) as i32;
        let audio = audio_sys.open_queue::<i16, _>(
            None,
            &AudioSpecDesired { freq: Some(rate), channels: Some(2), samples: Some(1024) },
        )?;
        audio.resume();
        eprintln!("lantern: {} running {} at {:.2} fps, {} Hz", core.name, game.title, core.av.timing.fps, rate);
        let mut hunt_overrides = lib.core_options.clone();
        if core.hw.is_some() {
            // 3DS copies render at the console's own size: several at 3× would swamp the GPU.
            hunt_overrides.insert("citra_resolution_factor".into(), "1".into());
        }
        let hunt_src = Some(hunt::Source {
            core_path: core_path.clone(),
            rom: rom.clone(),
            sys_dir: sys_dir.clone(),
            overrides: hunt_overrides,
            battles: battle::Reader::new(game, routes::version_for(game)),
            hw: core.hw,
        });
        Ok(Session {
            hunt: None,
            hunt_src,
            hunt_tex: Vec::new(),
            hunt_top_only: false,
            note: None,
            imported_from,
            core,
            gl,
            idx,
            audio,
            tex: None,
            tex_size: (0, 0, false),
            views: Vec::new(),
            ds_side_by_side: (game.system == "nds").then(|| lib.ds_screens != "stacked"),
            ds_stacked_now: true,
            ds_votes: 0,
            ds_swap: false,
            menu_popup: None,
            menu: None,
            ff: None,
            ff_acc: 0.0,
            last_step: Instant::now(),
            era: game_era(game),
            sram_path,
            sram_last,
            sram_check: Instant::now(),
            state_paths: (1..=profiles::STATE_SLOTS).map(|n| profiles::state_path(game, profile, n)).collect(),
            profile: profile.to_string(),
            profile_label: profiles::label(game, profile),
            started: Instant::now(),
            guide: routes::Tracker::new(game),
            battle_reader: battle::Reader::new(game, routes::version_for(game)),
            battle: None,
            battle_check: Instant::now(),
            wild_seen: None,
            gift_watch: giftshiny::GiftWatch::default(),
            shiny_alert: None,
            nuz: nuzlocke::Tracker::load(&nuz_key),
            counter: huntcount::Hunts::load(&nuz_key),
            system: game.system.clone(),
            reset_held: false,
            presence: {
                let level = settings::get().discord_presence;
                match (level.as_str(), discord::app_id()) {
                    ("off", _) => None,
                    (_, Some(id)) => Some(discord::Presence::start(id)),
                    (_, None) => {
                        eprintln!("lantern: Discord status is on but no Discord app ID is set (Settings → Discord app ID)");
                        None
                    }
                }
            },
            presence_check: Instant::now() - Duration::from_secs(10),
            presence_game: game.title.clone(),
            presence_started: discord::now_unix(),
            nuz_key,
            shared: shared.map(|p| (game.title.clone(), p)),
            nuz_view: None,
            hud: settings::get().route_hud,
            browse: None,
            pinned: None,
            xbox: controls::by_letter(&lib.button_layout, controls::pad_family()),
            mapper: controls::Mapper::new(
                Some(&game.title),
                &game.system,
                controls::by_letter(&lib.button_layout, controls::pad_family()),
                // PokeDaisy's cores use the triggers (L2 / R2) for their HUD.
                core_path.to_string_lossy().to_lowercase().contains("pokedaisy"),
            ),
            ff_hold: false,
        })
    }

    fn flush_sram(&mut self, force: bool) {
        if !force && self.sram_check.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.sram_check = Instant::now();
        let path = self.sram_path.clone();
        if let Some(sram) = self.core.sram() {
            if sram != self.sram_last.as_slice() {
                let data = sram.to_vec();
                if config::write_atomic(&path, &data).is_ok() {
                    self.sram_last = data;
                    if let Some((title, theirs)) = &self.shared {
                        profiles::sync_pair(title, &path, theirs);
                    }
                }
            }
        }
    }

    /// GPU cores (Azahar) touch their GL objects while saving and loading states, so
    /// their context has to be the current one, as when they run.
    fn core_gl(&self) {
        if let Some(g) = &self.gl {
            g.make_current();
        }
    }

    /// When save-state slot `slot` (1-based) was saved, if it holds one.
    fn state_time(&self, slot: usize) -> Option<chrono::DateTime<chrono::Local>> {
        let t = std::fs::metadata(self.state_paths.get(slot.checked_sub(1)?)?).ok()?.modified().ok()?;
        Some(t.into())
    }

    /// "Slot 2 · 4 Dec 13:20", or "Slot 2 · empty".
    fn slot_label(&self, slot: usize) -> String {
        match self.state_time(slot) {
            Some(t) => format!("Slot {slot} · {}", t.format("%-d %b %H:%M")),
            None => format!("Slot {slot} · empty"),
        }
    }

    /// The slot saved most recently.
    fn newest_slot(&self) -> Option<usize> {
        (1..=self.state_paths.len()).filter_map(|n| Some((self.state_time(n)?, n))).max().map(|(_, n)| n)
    }

    fn save_state(&mut self, slot: usize) -> String {
        self.core_gl();
        match self.core.save_state() {
            Some(d) => match config::write_atomic(&self.state_paths[slot - 1], &d) {
                Ok(_) => format!("State saved to slot {slot}"),
                Err(e) => format!("Could not save state: {e}"),
            },
            None => "This core cannot save states".into(),
        }
    }

    /// Loads slot `slot`, or the newest one when None.
    fn load_state(&mut self, slot: Option<usize>) -> String {
        let Some(slot) = slot.or_else(|| self.newest_slot()) else { return "No saved state yet".into() };
        self.core_gl();
        match std::fs::read(&self.state_paths[slot - 1]) {
            Ok(d) if self.core.load_state(&d) => {
                if let Some(h) = &mut self.hunt {
                    h.load_state(&d);
                }
                format!("Loaded slot {slot}")
            }
            Ok(_) => "State could not be loaded".into(),
            Err(_) => format!("Slot {slot} is empty"),
        }
    }

    /// Opens the pause menu on Save state with its slots showing.
    fn open_save_slots(&mut self) {
        let Some(i) = self.menu_items().iter().position(|m| *m == "Save state") else { return };
        let (opts, cur) = self.menu_options("Save state").unwrap_or_default();
        self.menu = Some(i);
        self.audio.pause();
        self.menu_popup = Some(ui::Popup::new(i, opts, cur));
    }

    /// Soft reset: the game and every shiny-hunt copy.
    fn reset(&mut self) {
        self.core.reset();
        if let Some(h) = &mut self.hunt {
            h.reset();
        }
        self.count_reset();
    }

    /// A soft reset checks one Pokémon per game on screen.
    fn count_reset(&mut self) {
        let games = self.hunt.as_ref().map_or(1, |h| h.size());
        self.counter.bump(huntcount::Method::Resets, games as u32);
    }

    /// Starts the shiny-hunt grid with `total` games on screen (this one included).
    fn start_hunt(&mut self, total: usize) -> Result<(), String> {
        let src = self.hunt_src.clone().ok_or("Shiny hunt copies aren't available for this system")?;
        self.hunt = None;
        self.core_gl();
        let state = self.core.save_state().ok_or("This core cannot save states, which copies need")?;
        let sram = self.core.sram().map(|s| s.to_vec());
        let video = self.gl.as_ref().map(|g| g.video());
        let h = hunt::Hunt::start(&src, total.saturating_sub(1), state, sram, video.as_ref())?;
        self.hunt_tex = (1..h.size()).map(|_| (None, (0, 0, false))).collect();
        self.hunt = Some(h);
        Ok(())
    }

    /// Ends the hunt, carrying copy `keep` (1 = this game, 2.. = the copies) over.
    fn stop_hunt(&mut self, keep: usize) -> String {
        let Some(mut h) = self.hunt.take() else { return String::new() };
        let msg = if keep >= 2 {
            match h.snapshot(keep - 2) {
                Some((state, sram)) => {
                    if let (Some(dst), Some(src)) = (self.core.sram(), sram) {
                        let n = src.len().min(dst.len());
                        dst[..n].copy_from_slice(&src[..n]);
                    }
                    self.core_gl();
                    if self.core.load_state(&state) {
                        format!("Kept game {keep}")
                    } else {
                        format!("Game {keep} could not be carried over")
                    }
                }
                None => format!("Game {keep} could not be carried over"),
            }
        } else {
            "Shiny hunt stopped".into()
        };
        drop(h);
        for (t, _) in self.hunt_tex.drain(..) {
            if let Some(t) = t {
                drop(t);
            }
        }
        self.mapper.resync();
        msg
    }

    /// Reads the keyboard and controllers for the game. Returns the Lantern hotkeys
    /// pressed this frame (the caller acts on them).
    fn sample_input(&mut self, kb: &sdl2::keyboard::KeyboardState, pads: &Pads, mouse: (i32, i32, bool)) -> Vec<&'static str> {
        let f = self.mapper.sample(kb, &pads.list);
        let mut b = f.buttons;
        let analog = f.analog;
        self.ff_hold = f.ff_hold;
        // Map the mouse to frame coordinates through whichever view it is over.
        let (mx, my, down) = mouse;
        let (fw, fh, _) = self.tex_size;
        let mut pointer = (-32768i16, -32768i16, false);
        for (src, dst) in &self.views {
            if fw > 0 && dst.contains_point((mx, my)) {
                let fx = src.x() as f32 + (mx - dst.x()) as f32 / dst.width() as f32 * src.width() as f32;
                let fy = src.y() as f32 + (my - dst.y()) as f32 / dst.height() as f32 * src.height() as f32;
                pointer = (
                    ((fx / fw as f32 * 2.0 - 1.0) * 32767.0) as i16,
                    ((fy / fh as f32 * 2.0 - 1.0) * 32767.0) as i16,
                    down,
                );
            }
        }
        // Test hook: LANTERN_TEST_PRESSES="8@3.0,7@3.4,8@3.8": retro button id @ seconds, each
        // held for 0.15 s.
        if let Ok(list) = std::env::var("LANTERN_TEST_PRESSES") {
            let t = self.started.elapsed().as_secs_f32();
            for (id, at) in list.split(',').filter_map(|p| p.split_once('@')) {
                if let (Ok(id), Ok(at)) = (id.parse::<u16>(), at.parse::<f32>()) {
                    if t >= at && t < at + 0.15 {
                        b |= 1 << id;
                    }
                }
            }
        }
        // Test hook: LANTERN_TEST_BTN=<retro id> pressed at LANTERN_TEST_AT seconds for 0.2 s.
        if let (Ok(id), Ok(at)) = (std::env::var("LANTERN_TEST_BTN"), std::env::var("LANTERN_TEST_AT")) {
            if let Ok(id) = id.parse::<u16>() {
                let t = self.started.elapsed().as_secs_f32();
                for at in at.split(',').filter_map(|v| v.parse::<f32>().ok()) {
                    if t >= at && t < at + 0.2 {
                        b |= 1 << id;
                    }
                }
            }
        }
        retro::with_host(|h| {
            h.buttons = b;
            h.analog = analog;
            h.pointer = pointer;
        });
        let held = huntcount::reset_combo(&self.system, b);
        if held && !self.reset_held {
            self.count_reset();
        }
        self.reset_held = held;
        f.fired
    }

    /// Runs as many frames as the audio queue needs. Returns frames run.
    fn step(&mut self, ff_held: bool) -> u32 {
        let speed = self.ff.or(ff_held.then(|| settings::get().ff_speed));
        let rate = self.core.av.timing.sample_rate.max(8000.0);
        let target = (rate * 4.0 * 0.05) as u32; // 50 ms of stereo i16
        let budget = Instant::now();
        let since = self.last_step.elapsed().as_secs_f64().min(0.1);
        self.last_step = Instant::now();
        if let Some(g) = &self.gl {
            g.make_current();
        }
        // How many frames this pass: audio-paced normally; time-paced at a fixed speed;
        // as many as fit in ~12 ms at Max.
        let paced = match speed {
            Some(v) if v > 0 => {
                self.ff_acc += since * self.core.av.timing.fps.max(1.0) * v as f64;
                let n = self.ff_acc.floor().min(24.0);
                self.ff_acc -= n;
                Some(n as u32)
            }
            _ => None,
        };
        let input = retro::with_host(|h| hunt::Input { buttons: h.buttons, analog: h.analog, pointer: h.pointer }).unwrap_or_default();
        let mut n = 0;
        loop {
            match (speed, paced) {
                (Some(_), Some(k)) => {
                    if n >= k {
                        break;
                    }
                }
                (Some(_), None) => {
                    if n >= 12 || budget.elapsed() > Duration::from_millis(12) {
                        break;
                    }
                }
                _ => {
                    if self.audio.size() >= target || n >= 4 {
                        break;
                    }
                }
            }
            self.core.run();
            n += 1;
            if let Some(h) = &mut self.hunt {
                h.push(input);
            }
            let samples = retro::with_host(|h| std::mem::take(&mut h.audio)).unwrap_or_default();
            if speed.is_none() || self.audio.size() < target / 2 {
                if speed.is_none() {
                    let _ = self.audio.queue_audio(&samples);
                }
            }
            retro::with_host(|h| {
                if h.audio.capacity() < samples.capacity() {
                    h.audio = samples;
                    h.audio.clear();
                }
            });
        }
        if speed.is_some() {
            self.audio.clear(); // muted while fast-forwarding
        }
        if let Some(h) = &mut self.hunt {
            h.run(n as usize);
        }
        self.flush_sram(false);
        n
    }

    fn upload(&mut self, gfx: &mut Gfx) {
        if let Some(h) = &mut self.hunt {
            for (i, (tex, tsize)) in self.hunt_tex.iter_mut().enumerate() {
                let (Some(f), true) = h.frame(i) else { continue };
                let size = (f.w, f.h, f.is32);
                if tex.is_none() || *tsize != size {
                    if let Some(t) = tex.take() {
                        drop(t);
                    }
                    sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", "0");
                    let fmt = if f.is32 { PixelFormatEnum::ARGB8888 } else { PixelFormatEnum::RGB565 };
                    *tex = gfx.tc.create_texture_streaming(fmt, f.w, f.h).ok().map(gfx::Tex::new);
                    sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", "1");
                    *tsize = size;
                }
                if let Some(t) = tex {
                    let _ = t.update(None, &f.data, f.w as usize * if f.is32 { 4 } else { 2 });
                }
            }
        }
        retro::with_host(|h| {
            if !h.frame_dirty || h.frame_w == 0 {
                return;
            }
            h.frame_dirty = false;
            let size = (h.frame_w, h.frame_h, h.frame_32bit);
            if self.tex.is_none() || self.tex_size != size {
                if let Some(t) = self.tex.take() {
                    drop(t);
                }
                sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", "0");
                let fmt = if size.2 { PixelFormatEnum::ARGB8888 } else { PixelFormatEnum::RGB565 };
                self.tex = gfx.tc.create_texture_streaming(fmt, size.0, size.1).ok().map(gfx::Tex::new);
                sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", "1");
                self.tex_size = size;
                if std::env::var_os("LANTERN_DEBUG").is_some() {
                    eprintln!("lantern: frame {}x{} geometry {:?}", size.0, size.1, self.core.av.geometry);
                }
            }
            if let Some(t) = &mut self.tex {
                let bpp = if size.2 { 4 } else { 2 };
                let _ = t.update(None, &h.frame, size.0 as usize * bpp);
            }
            if self.ds_side_by_side == Some(true) {
                if let Some(v) = ds_frame_is_stacked(&h.frame, size.0, size.1, size.2) {
                    if v != self.ds_stacked_now {
                        self.ds_votes += 1;
                        if self.ds_votes >= 12 {
                            self.ds_stacked_now = v;
                            self.ds_votes = 0;
                        }
                    } else {
                        self.ds_votes = 0;
                    }
                }
            }
        });
    }

    fn draw(&mut self, gfx: &mut Gfx, title: &str) {
        gfx.canvas.set_draw_color(Color::RGB(0, 0, 0));
        gfx.canvas.clear();
        let (ow, oh) = gfx.canvas.output_size().unwrap_or((1920, 1080));
        let (fw, fh, _) = self.tex_size;
        self.views.clear();
        // The route guide takes a column on the right; the game fits in the rest.
        let hud_on = self.hud && self.menu.is_none() && self.guide.has_panel() && self.hunt.is_none();
        let panel_px = if hud_on { (HUD_W * gfx.s).round() as u32 } else { 0 };
        if self.hunt.is_some() {
            self.draw_hunt(gfx, ow, oh);
        } else if fw > 0 {
            use sdl2::rect::Rect;
            let (owf, ohf) = ((ow - panel_px.min(ow / 2)) as f32, oh as f32);
            // DS with the core's stacked layout: both screens sit in a column in the
            // middle of the frame (256x384 on its own, or centred in a 512x384 canvas).
            // Cut them out and place them side by side, each as large as possible.
            let stacked_w = fh * 2 / 3;
            if self.ds_side_by_side == Some(true) && self.ds_stacked_now && stacked_w <= fw && fh % 2 == 0 {
                let sh = fh / 2;
                let sx = ((fw - stacked_w) / 2) as i32;
                let fw = stacked_w;
                let gap = (owf * 0.012).round();
                let sc = ((owf - gap) / (2.0 * fw as f32)).min(ohf / sh as f32);
                let (dw, dh) = (fw as f32 * sc, sh as f32 * sc);
                let x0 = (owf - (2.0 * dw + gap)) / 2.0;
                let y0 = (ohf - dh) / 2.0;
                self.views.push((Rect::new(sx, 0, fw, sh), Rect::new(x0 as i32, y0 as i32, dw as u32, dh as u32)));
                self.views.push((
                    Rect::new(sx, sh as i32, fw, sh),
                    Rect::new((x0 + dw + gap) as i32, y0 as i32, dw as u32, dh as u32),
                ));
            } else {
                let g = self.core.av.geometry;
                let aspect = if g.aspect_ratio > 0.0 && self.ds_side_by_side.is_none() {
                    g.aspect_ratio
                } else {
                    fw as f32 / fh as f32
                };
                let (mut w, mut h) = (owf, owf / aspect);
                if h > ohf {
                    h = ohf;
                    w = h * aspect;
                }
                self.views.push((
                    Rect::new(0, 0, fw, fh),
                    Rect::new(((owf - w) / 2.0) as i32, ((ohf - h) / 2.0) as i32, w as u32, h as u32),
                ));
            }
            if self.ds_swap && self.views.len() == 2 {
                let (a, b) = (self.views[0].1, self.views[1].1);
                self.views[0].1 = b;
                self.views[1].1 = a;
            }
            if let Some(t) = &self.tex {
                for (src, dst) in &self.views {
                    let _ = gfx.canvas.copy(t, *src, *dst);
                }
            }
        }
        if hud_on {
            let lw = gfx.lw();
            self.draw_guide(gfx, lw - HUD_W, HUD_W, false);
        }
        if let (Some(h), true, None) = (self.counter.active(), self.counter.shown, self.menu) {
            let right = gfx.lw() - if hud_on { HUD_W } else { 0.0 } - 16.0;
            let label = h.method.count_label(h.count);
            let (tw, _) = gfx.measure(&label, 22.0, true);
            gfx.pill(right - tw - 32.0, 16.0, tw + 32.0, 38.0, rgba(0, 0, 0, 170));
            gfx.text(&label, 22.0, true, right - 16.0, 22.0, WHITE, Align::Right);
        }
        if self.nuz_view.is_some() {
            let lw = gfx.lw();
            gfx.fill_screen(rgba(5, 6, 10, 200));
            let w = 1100.0f32.min(lw - 120.0);
            self.draw_nuz_view(gfx, (lw - w) / 2.0, w);
            return;
        }
        if self.browse.is_some() {
            let lw = gfx.lw();
            gfx.fill_screen(rgba(5, 6, 10, 200));
            let w = 1100.0f32.min(lw - 120.0);
            self.draw_guide(gfx, (lw - w) / 2.0, w, true);
            return;
        }
        if let Some(sel) = self.menu {
            let lw = gfx.lw();
            // The palette over the game: its background, a glow of its accent, and the
            // theme's drifting background, title flourish and selection.
            let th = settings::theme();
            gfx.fill_screen(settings::with_alpha(th.bg, 200));
            { let (_, sy, _, sh) = gfx.screen(); gfx.grad_h(0.0, sy, 900.0, sh, settings::with_alpha(th.shade, 255), 240, 0); }
            gfx.grad_v(0.0, 0.0, lw, 420.0, settings::with_alpha(th.accent, 255), 55, 0);
            // Over a game the theme stays in the background: decorations much fainter.
            deco::set_strength(0.35);
            deco::ambient(gfx);
            // One panel down the left: the header, then the menu.
            let n_items = self.menu_items().len();
            let (pw, py) = (640.0f32, 70.0);
            rounded_rect(gfx, MARGIN - 56.0, py, pw, 920.0, 22.0, settings::with_alpha(th.panel, 235));
            gfx.text("PAUSED", 18.0, true, MARGIN, py + 40.0, settings::with_alpha(th.accent, 255), Align::Left);
            let title = fit_text(gfx, title, 44.0, true, pw - 112.0);
            let tw = gfx.text(&title, 44.0, true, MARGIN, py + 66.0, WHITE, Align::Left);
            deco::underline(gfx, MARGIN, py + 126.0, tw);
            if self.profile != profiles::MAIN {
                let save = fit_text(gfx, &format!("Save: {}", self.profile_label), 19.0, true, pw - 112.0);
                gfx.text(&save, 19.0, true, MARGIN, py + 140.0, rgba(255, 255, 255, 170), Align::Left);
            }
            // The list fills the rest of the panel, its rows spaced to fit.
            let top = py + 200.0;
            let step = ((py + 900.0 - top) / n_items.max(1) as f32).clamp(46.0, 60.0);
            let fs = if step < 54.0 { 26.0 } else { 29.0 };
            for (i, item) in self.menu_items().iter().enumerate() {
                let y = top + i as f32 * step;
                gfx.hit(MARGIN - 28.0, y - 8.0, 560.0, step - 4.0, Hit::Item(2, i));
                let label = match *item {
                    "Speed" => format!("{item}: {}", self.ff.map(settings::ff_label).unwrap_or_else(|| "Normal".into())),
                    "Route guide" if self.guide.has_panel() => format!("{item}: panel {}", if self.hud { "shown" } else { "hidden" }),
                    "Nuzlocke" => match &self.nuz {
                        Some(n) if n.run.wiped => format!("{item}: wiped out"),
                        Some(n) if n.run.over => format!("{item}: ended"),
                        Some(n) => format!("{item}: on · {} lost", n.run.deaths()),
                        None => format!("{item}: off"),
                    },
                    "Shiny hunt" => match &self.hunt {
                        Some(h) => format!("{item}: {} games", h.size()),
                        None => format!("{item}: off"),
                    },
                    "Hunt counter" => match self.counter.active() {
                        Some(h) => format!("{item}: {}", h.method.count_label(h.count)),
                        None => format!("{item}: off"),
                    },
                    "Screens" => format!(
                        "{item}: {}",
                        if self.ds_side_by_side == Some(true) { "Side by side" } else { "Stacked" }
                    ),
                    _ => item.to_string(),
                };
                let label = title_case(&label);
                if i == sel {
                    let (tw, _) = gfx.measure(&label, fs, true);
                    if let Some(p) = &mut self.menu_popup {
                        p.x = MARGIN + tw + 48.0;
                        p.y = y - 8.0;
                        p.w = 320.0;
                    }
                    gfx.pill(MARGIN - 28.0, y - 8.0, tw + 56.0, step - 6.0, WHITE);
                    gfx.text(&label, fs, true, MARGIN, y, rgba(12, 14, 20, 255), Align::Left);
                    if self.menu_popup.is_none() {
                        deco::selection(gfx, MARGIN - 28.0, y - 8.0, tw + 56.0, step - 6.0, (step - 6.0) / 2.0);
                    }
                } else {
                    gfx.text(&label, fs, false, MARGIN, y, rgba(255, 255, 255, 200), Align::Left);
                }
            }
            if let Some(item) = self.menu_items().get(sel) {
                let d = describe_option(item, self.era);
                // Beside the list on a wide window, under it otherwise.
                let side = lw >= 1500.0;
                let (bx, y0, w) = if side {
                    let bx = MARGIN - 56.0 + 640.0 + 40.0;
                    (bx, top + 14.0, 720.0f32.min(lw - bx - MARGIN))
                } else {
                    (MARGIN - 28.0, top + n_items as f32 * step + 30.0, 1000.0f32.min(lw - 2.0 * MARGIN))
                };
                let lines = wrap(gfx, &d, 19.0, w - 56.0);
                let bh = if side { lines.len() as f32 * 27.0 + 40.0 } else { 1060.0 - y0 - 60.0 };
                rounded_rect(gfx, bx, y0 - 14.0, w, bh, 16.0, settings::with_alpha(settings::theme().panel, 235));
                for (k, l) in lines.iter().enumerate() {
                    if y0 + k as f32 * 27.0 > 960.0 {
                        break;
                    }
                    gfx.text(l, 19.0, false, bx + 28.0, y0 + 6.0 + k as f32 * 27.0, rgba(255, 255, 255, 210), Align::Left);
                }
            }
            if let Some(msg) = &self.shiny_alert {
                let gold = rgba(250, 190, 40, 255);
                let bx = MARGIN - 56.0 + 640.0 + 40.0;
                let w = 720.0f32.min(lw - bx - MARGIN).max(360.0);
                rounded_rect(gfx, bx - 3.0, py - 3.0, w + 6.0, 126.0, 19.0, gold);
                rounded_rect(gfx, bx, py, w, 120.0, 16.0, settings::with_alpha(th.panel, 250));
                gfx.text("★ SHINY", 18.0, true, bx + 28.0, py + 20.0, gold, Align::Left);
                let msg = fit_text(gfx, msg, 30.0, true, w - 56.0);
                gfx.text(&msg, 30.0, true, bx + 28.0, py + 52.0, WHITE, Align::Left);
            }
            if let Some(p) = &self.menu_popup {
                p.draw(gfx);
                hints(gfx, &[("A", "Choose"), ("B", "Close")], self.xbox);
            } else {
                hints(gfx, &[("A", "Select"), ("B", "Resume")], self.xbox);
            }
        }
    }

    /// The shiny-hunt grid: the game and its copies in tiles, as large as they fit.
    fn draw_hunt(&mut self, gfx: &mut Gfx, ow: u32, oh: u32) {
        use sdl2::rect::Rect;
        let ds = self.ds_side_by_side.is_some();
        let top_only = self.hunt_top_only;
        // The part of a frame shown in a tile.
        let crop = |fw: u32, fh: u32| -> Rect {
            let stacked_w = fh * 2 / 3;
            if ds && stacked_w <= fw && fh % 2 == 0 {
                let sx = ((fw - stacked_w) / 2) as i32;
                Rect::new(sx, 0, stacked_w, if top_only { fh / 2 } else { fh })
            } else {
                Rect::new(0, 0, fw.max(1), fh.max(1))
            }
        };
        let main = self.tex_size;
        let n = self.hunt_tex.len() + 1;
        let shape = crop(main.0.max(1), main.1.max(1));
        let (sw, sh) = if main.0 > 0 { (shape.width() as f32, shape.height() as f32) } else { (256.0, 192.0) };
        // Columns that make the tiles largest.
        let (owf, ohf) = (ow as f32, oh as f32);
        let gap = (ohf * 0.012).round().max(2.0);
        let (mut best, mut cols) = (0.0f32, 1usize);
        for c in 1..=n {
            let r = n.div_ceil(c);
            let sc = ((owf - gap * (c as f32 + 1.0)) / c as f32 / sw).min((ohf - gap * (r as f32 + 1.0)) / r as f32 / sh);
            if sc > best {
                best = sc;
                cols = c;
            }
        }
        let rows = n.div_ceil(cols);
        let (tw, th) = (sw * best, sh * best);
        let x0 = (owf - (cols as f32 * tw + (cols as f32 - 1.0) * gap)) / 2.0;
        let y0 = (ohf - (rows as f32 * th + (rows as f32 - 1.0) * gap)) / 2.0;
        let s = gfx.s;
        for i in 0..n {
            let (c, r) = (i % cols, i / cols);
            let (x, y) = (x0 + c as f32 * (tw + gap), y0 + r as f32 * (th + gap));
            let dst = Rect::new(x as i32, y as i32, tw as u32, th as u32);
            let (tex, size) = if i == 0 { (&self.tex, main) } else { (&self.hunt_tex[i - 1].0, self.hunt_tex[i - 1].1) };
            if let (Some(t), true) = (tex, size.0 > 0) {
                let src = crop(size.0, size.1);
                let _ = gfx.canvas.copy(t, src, dst);
                if i == 0 && !(ds && top_only) {
                    self.views.push((src, dst));
                }
            }
            // Which game this is: 1 is the one you hear and that saves.
            let label = if i == 0 { "1 · main".to_string() } else { (i + 1).to_string() };
            let (lw, _) = gfx.measure(&label, 20.0, true);
            gfx.pill(x / s + 8.0, y / s + 8.0, lw + 24.0, 32.0, rgba(0, 0, 0, 170));
            gfx.text(&label, 20.0, true, x / s + 20.0, y / s + 12.0, WHITE, Align::Left);
        }
    }

    fn menu_items(&self) -> Vec<&'static str> {
        let mut v = vec!["Resume", "Save state", "Load state", "Speed"];
        if self.hunt_src.is_some() {
            v.push("Shiny hunt");
        }
        v.push("Hunt counter");
        if !self.guide.locs().is_empty() || self.guide.has_panel() {
            v.push("Route guide");
        }
        if self.guide.live || self.guide.reads_party() || self.nuz.is_some() {
            v.push("Nuzlocke");
        }
        v.push("Set as artwork");
        if self.ds_side_by_side.is_some() {
            v.push("Screens");
        }
        v.extend(["Reset", "Quit to library"]);
        v
    }

    /// The dropdown for a pause-menu row, and which option is current; None for rows
    /// that act straight away.
    fn menu_options(&self, item: &str) -> Option<(Vec<String>, usize)> {
        match item {
            "Save state" => {
                let o = (1..=self.state_paths.len()).map(|n| self.slot_label(n)).collect();
                // Start on the first empty slot, else the oldest, so nothing is replaced by accident.
                let cur = (1..=self.state_paths.len())
                    .min_by_key(|&n| self.state_time(n))
                    .unwrap_or(1);
                Some((o, cur - 1))
            }
            "Load state" => {
                let o: Vec<String> = (1..=self.state_paths.len()).filter(|&n| self.state_time(n).is_some()).map(|n| self.slot_label(n)).collect();
                let newest = self.newest_slot().map(|n| self.slot_label(n));
                let cur = o.iter().position(|l| Some(l) == newest.as_ref()).unwrap_or(0);
                // With none saved yet, Load state answers straight away.
                (!o.is_empty()).then_some((o, cur))
            }
            "Speed" => {
                let mut o = vec!["Normal".to_string()];
                o.extend(settings::FF_SPEEDS.iter().map(|v| settings::ff_label(*v)));
                let cur = self.ff.and_then(|f| settings::FF_SPEEDS.iter().position(|v| *v == f)).map(|i| i + 1).unwrap_or(0);
                Some((o, cur))
            }
            "Route guide" => {
                let mut o = Vec::new();
                if !self.guide.locs().is_empty() {
                    o.push("Open the full guide".to_string());
                }
                if self.guide.has_panel() {
                    o.push(if self.hud { "Hide the panel".into() } else { "Show the panel beside the game".into() });
                }
                Some((o, 0))
            }
            "Nuzlocke" => Some((
                match &self.nuz {
                    None => vec!["Start a Nuzlocke run".into()],
                    Some(n) => {
                        let mut o = vec!["Show the run".to_string()];
                        if n.run.active() {
                            o.push(format!("Dupes clause: {} (turn {})", on_off(n.run.rules.dupes), on_off(!n.run.rules.dupes)));
                            o.push(format!("Shiny clause: {} (turn {})", on_off(n.run.rules.shiny), on_off(!n.run.rules.shiny)));
                            o.push("End the run".into());
                        }
                        o.push("Start a new run (forgets this one)".into());
                        o
                    }
                },
                0,
            )),
            "Shiny hunt" => Some(match &self.hunt {
                // A 3DS game takes a CPU core and a share of the GPU each: two or four.
                None => (hunt::SIZES.iter().filter(|&&n| self.gl.is_none() || n <= 4).map(|n| format!("Run {n} games at once")).collect(), 0),
                Some(h) => {
                    let mut o: Vec<String> = (2..=h.size()).map(|k| format!("Keep game {k} and stop")).collect();
                    o.push("Stop (keep game 1)".into());
                    if self.ds_side_by_side.is_some() {
                        o.push(if self.hunt_top_only { "Show both screens".into() } else { "Show the top screen only".into() });
                    }
                    (o, 0)
                }
            }),
            "Hunt counter" => {
                let c = &self.counter;
                let mut o = Vec::new();
                if c.active().is_some() {
                    o.extend(["Add one".to_string(), "Take one off".into(), "Found it! (finish this hunt)".into()]);
                    o.push(if c.shown { "Hide the count".into() } else { "Show the count over the game".into() });
                }
                o.extend(c.waiting().map(|(_, h)| format!("Go back to: {} ({})", h.name, h.count)));
                o.extend(["New hunt: count soft resets".to_string(), "New hunt: count encounters".into()]);
                if c.active().is_some() {
                    o.push("Delete this hunt".into());
                }
                Some((o, 0))
            }
            "Screens" => Some((
                vec!["Side by side".into(), "Stacked".into(), "Swap the two screens".into()],
                if self.ds_side_by_side == Some(true) { 0 } else { 1 },
            )),
            _ => None,
        }
    }

    /// Applies a choice from a pause-menu dropdown.
    fn menu_choose(&mut self, item: &str, choice: &str) {
        let slot = choice.strip_prefix("Slot ").or_else(|| choice.strip_prefix("Replace slot ")).and_then(|r| r.split(' ').next()?.parse::<usize>().ok());
        match (item, choice) {
            ("Save state", c) if c.starts_with("Slot ") => {
                let Some(n) = slot else { return };
                if self.state_time(n).is_some() {
                    // Replacing a state can't be undone: ask first.
                    let i = self.menu.unwrap_or(0);
                    let mut p = ui::Popup::new(i, vec![format!("Replace slot {n}"), "Cancel".into()], 1);
                    p.title = Some(format!("Replace {}?", self.slot_label(n)));
                    self.menu_popup = Some(p);
                } else {
                    self.note = Some(self.save_state(n));
                }
            }
            ("Save state", c) if c.starts_with("Replace slot ") => {
                if let Some(n) = slot {
                    self.note = Some(self.save_state(n));
                }
            }
            ("Load state", _) => {
                self.note = Some(self.load_state(slot));
                self.close_menu();
            }
            ("Speed", "Normal") => self.ff = None,
            ("Speed", c) => {
                self.ff = settings::FF_SPEEDS.iter().copied().find(|v| settings::ff_label(*v) == c);
                self.ff_acc = 0.0;
            }
            ("Nuzlocke", c) if c.starts_with("Start a") => {
                if let Some(old) = self.nuz.take() {
                    old.forget();
                }
                let n = nuzlocke::Tracker::start(&self.nuz_key, &self.guide.party);
                self.note = Some(match n.run.mons.len() {
                    0 => "Nuzlocke run started".to_string(),
                    1 => "Nuzlocke run started with your Pokémon".to_string(),
                    k => format!("Nuzlocke run started with your {k} Pokémon"),
                });
                self.nuz = Some(n);
                if !self.hud && self.guide.has_panel() {
                    self.toggle_hud();
                }
            }
            ("Nuzlocke", "Show the run") => self.nuz_view = Some(0),
            ("Nuzlocke", c) if c.starts_with("Dupes clause") || c.starts_with("Shiny clause") => {
                if let Some(n) = &mut self.nuz {
                    let r = &mut n.run.rules;
                    let v = if c.starts_with("Dupes") { &mut r.dupes } else { &mut r.shiny };
                    *v = !*v;
                    n.save();
                }
            }
            ("Nuzlocke", "End the run") => {
                if let Some(n) = &mut self.nuz {
                    n.run.over = true;
                    n.save();
                }
            }
            ("Route guide", "Open the full guide") => self.open_browse(),
            ("Route guide", _) => self.toggle_hud(),
            ("Shiny hunt", c) if c.starts_with("Run ") => {
                let total = c.split(' ').nth(1).and_then(|v| v.parse().ok()).unwrap_or(4);
                self.note = Some(match self.start_hunt(total) {
                    Ok(()) => format!("Shiny hunt: {total} games, each a little behind the one before"),
                    Err(e) => format!("Couldn't start the shiny hunt: {e}"),
                });
            }
            ("Shiny hunt", c) if c.starts_with("Keep game ") => {
                let k = c.split(' ').nth(2).and_then(|v| v.parse().ok()).unwrap_or(1);
                self.note = Some(self.stop_hunt(k));
            }
            ("Shiny hunt", "Stop (keep game 1)") => self.note = Some(self.stop_hunt(1)),
            ("Shiny hunt", _) => self.hunt_top_only = !self.hunt_top_only,
            ("Hunt counter", "Add one") => self.counter.add(1),
            ("Hunt counter", "Take one off") => self.counter.add(-1),
            ("Hunt counter", c) if c.starts_with("Found it") => self.note = self.counter.found(),
            ("Hunt counter", c) if c.ends_with("the count") || c.ends_with("over the game") => self.counter.toggle_shown(),
            ("Hunt counter", c) if c.starts_with("Go back to: ") => {
                let i = self.counter.waiting().find(|(_, h)| c == format!("Go back to: {} ({})", h.name, h.count)).map(|(i, _)| i);
                if let Some(i) = i {
                    self.counter.switch(i);
                }
            }
            ("Hunt counter", c) if c.starts_with("New hunt") => {
                let method = if c.ends_with("encounters") { huntcount::Method::Encounters } else { huntcount::Method::Resets };
                let place = self.run_place();
                self.counter.start(method, place.as_deref());
            }
            ("Hunt counter", "Delete this hunt") => {
                // Losing a count can't be undone: ask first.
                let i = self.menu.unwrap_or(0);
                let mut p = ui::Popup::new(i, vec!["Delete it".into(), "Cancel".into()], 1);
                p.title = self.counter.active().map(|h| format!("Delete {} ({})?", h.name, h.method.count_label(h.count)));
                self.menu_popup = Some(p);
            }
            ("Hunt counter", "Delete it") => {
                self.counter.delete();
                self.note = Some("Hunt deleted".into());
            }
            ("Screens", "Side by side") => self.ds_side_by_side = self.ds_side_by_side.map(|_| true),
            ("Screens", "Stacked") => self.ds_side_by_side = self.ds_side_by_side.map(|_| false),
            ("Screens", _) => self.ds_swap = !self.ds_swap,
            _ => {}
        }
    }

    /// Closes Lantern's pause menu and goes back to the game.
    fn close_menu(&mut self) {
        self.menu_popup = None;
        self.menu = None;
        self.shiny_alert = None;
        self.audio.resume();
        // Buttons still held from the menu aren't new presses in the game.
        self.mapper.resync();
    }

    /// Reads the battle (a few times a second) and feeds the Nuzlocke run. Returns toasts.
    fn poll_battle(&mut self) -> Vec<String> {
        if self.battle_check.elapsed() < Duration::from_millis(400) {
            return Vec::new();
        }
        self.battle_check = Instant::now();
        self.battle = self.battle_reader.read(&mut self.core, &self.guide.party);
        self.check_shiny();
        self.update_presence();
        let place = self.run_place();
        let Some(n) = &mut self.nuz else { return Vec::new() };
        let guide = &self.guide;
        n.update(place.as_deref(), &guide.party, self.battle.as_ref(), self.battle_reader.supported(), &|s| guide.species_label(s))
    }

    /// Where the Nuzlocke run counts you as being: the place read from the game, or (in
    /// games Lantern can't follow, or before the game has shown one) the one picked in
    /// Pause → Route guide.
    fn run_place(&self) -> Option<String> {
        let guide = &self.guide;
        let pinned = || self.pinned.and_then(|i| guide.locs().get(i)).map(|l| l.name.to_string());
        if guide.live {
            return guide.place.clone().or_else(pinned);
        }
        pinned()
    }

    /// A new shiny wild Pokémon, in this game or any shiny-hunt copy, pauses the game so
    /// it isn't missed while fast-forwarding. Fast-forward goes back to normal speed.
    fn check_shiny(&mut self) {
        let mut found = Vec::new();
        if let Some(m) = self.battle.as_ref().and_then(|b| b.wild_mon()) {
            if self.wild_seen != Some(m.pid) {
                self.wild_seen = Some(m.pid);
                self.counter.bump(huntcount::Method::Encounters, 1);
                if m.shiny && self.gift_watch.claim(m.pid) {
                    found.push((1, m.species));
                }
            }
        }
        let gifts = match self.guide.gift_watch() {
            Some(giftshiny::Watch::Memory(f)) => {
                let max = if self.guide.version.is_some() { 649 } else { 2047 };
                self.gift_watch.poll(&mut self.core, f, self.guide.player, self.guide.save_at, max)
            }
            Some(giftshiny::Watch::Party) => self.gift_watch.party(&self.guide.party),
            None => Vec::new(),
        };
        found.extend(gifts.iter().map(|m| (1, m.species)));
        if let Some(h) = &mut self.hunt {
            h.set_party(&self.guide.party);
            found.extend(h.take_shinies().into_iter().map(|(game, m)| (game, m.species)));
        }
        let Some(&(game, species)) = found.first() else { return };
        let name = self.guide.species_label(species);
        let mut alert = match (&self.hunt, found.len()) {
            (None, _) => format!("A shiny {name} appeared!"),
            (Some(_), 1) => format!("A shiny {name} appeared in game {game}!"),
            (Some(_), _) => {
                let games: Vec<String> = found.iter().map(|(g, _)| g.to_string()).collect();
                format!("Shinies appeared in games {}!", games.join(", "))
            }
        };
        if let Some(h) = self.counter.active() {
            alert = format!("{alert} ({})", h.method.count_label(h.count));
            self.counter.last_shiny = Some(species);
        }
        self.shiny_alert = Some(alert);
        self.ff = None;
        self.menu = Some(0);
        self.audio.pause();
    }

    /// Hands the Discord status the latest reading (every couple of seconds; the
    /// Discord thread only sends what changed).
    fn update_presence(&mut self) {
        if self.presence.is_none() || self.presence_check.elapsed() < Duration::from_secs(2) {
            return;
        }
        self.presence_check = Instant::now();
        let level = settings::get().discord_presence;
        if level == "off" {
            self.presence = None; // ends the Discord thread, which clears the status
            return;
        }
        let Some(p) = &self.presence else { return };
        let guide = &self.guide;
        let run = self.nuz.as_ref().map(|n| &n.run);
        // Before the save is loaded (title screen) the place reads as whatever is in memory.
        let loaded = !guide.live || !guide.party.is_empty();
        let place = guide.place.clone().filter(|_| loaded).or_else(|| self.pinned.and_then(|i| guide.locs().get(i)).map(|l| l.name.to_string()));
        let party = guide
            .party
            .iter()
            .filter(|m| !m.egg)
            .map(|m| discord::Member {
                name: guide.species_label(m.species),
                species: m.species,
                level: m.level,
                hp: m.hp,
                max_hp: m.max_hp,
                shiny: m.shiny,
                dead: run.and_then(|r| r.mon(m.pid)).is_some_and(|r| r.dead.is_some()),
            })
            .collect();
        let battle = self.battle.as_ref().and_then(|b| {
            let (species, level) = b.foe.as_ref().map(|f| (f.species, f.level)).or_else(|| b.foes.iter().find(|m| m.hp > 0).map(|m| (m.species, m.level)))?;
            Some(discord::Fight { wild: b.wild, foe: guide.species_label(species), level, left: b.foes.iter().filter(|m| m.hp > 0).count() })
        });
        p.set(&discord::Info {
            game: self.presence_game.clone(),
            place,
            party,
            battle,
            nuzlocke: run.map(|r| (r.deaths(), r.wiped, r.over)),
            started: self.presence_started,
            level,
        });
    }

    /// Pause → Nuzlocke → Show the run controls. Returns false when it closes.
    fn nuz_nav(&mut self, nav: Nav) -> bool {
        let Some(scroll) = self.nuz_view else { return false };
        self.nuz_view = match nav {
            Nav::Up => Some(scroll.saturating_sub(1)),
            Nav::Down => Some(scroll + 1),
            Nav::Back | Nav::Menu | Nav::Accept => None,
            _ => Some(scroll),
        };
        self.nuz_view.is_some()
    }

    fn toggle_hud(&mut self) {
        if !self.guide.has_panel() {
            return;
        }
        self.hud = !self.hud;
        let mut st = settings::get();
        st.route_hud = self.hud;
        settings::save(&st);
    }

    /// The route panel hotkey: shown, then shiny icons, then hidden (usual colours again).
    fn cycle_hud(&mut self) {
        if !self.guide.has_panel() {
            return;
        }
        let shiny = settings::get().route_shiny;
        if self.hud && !shiny {
            route_ui::toggle_shiny();
            return;
        }
        if shiny {
            route_ui::toggle_shiny();
        }
        self.toggle_hud();
    }

    /// The location the guide is about: where the player is, else the one picked.
    fn guide_location(&self) -> Option<usize> {
        self.guide.location.or(self.pinned)
    }

    /// Opens Pause → Route guide on the current location.
    fn open_browse(&mut self) {
        let n = self.guide.locs().len();
        let at = self.guide_location().unwrap_or(0).min(n.saturating_sub(1));
        self.browse = Some((at, 0));
    }

    /// Route guide controls. Returns false when it closes.
    fn browse_nav(&mut self, nav: Nav) -> bool {
        let Some((loc, scroll)) = self.browse else { return false };
        let n = self.guide.locs().len();
        self.browse = Some(match nav {
            Nav::Up => (loc, scroll.saturating_sub(1)),
            Nav::Down => (loc, scroll + 1),
            Nav::Left if n > 0 => ((loc + n - 1) % n, 0),
            Nav::Right if n > 0 => ((loc + 1) % n, 0),
            Nav::Alt => (self.guide_location().unwrap_or(loc), 0),
            Nav::Add => {
                route_ui::toggle_shiny();
                (loc, scroll)
            }
            Nav::Accept => {
                // Pin this location for the panel (games Lantern can't follow live), and show it.
                self.pinned = Some(loc);
                if !self.hud {
                    self.toggle_hud();
                }
                (loc, scroll)
            }
            Nav::Back | Nav::Menu => {
                self.browse = None;
                return false;
            }
            _ => (loc, scroll),
        });
        true
    }

    /// Pause → Nuzlocke → Show the run: team, graveyard and places.
    fn draw_nuz_view(&mut self, gfx: &mut Gfx, x: f32, w: f32) {
        let th = settings::theme();
        { let (_, sy, _, sh) = gfx.screen(); rounded_rect(gfx, x, sy, w + 30.0, sh, 0.0, settings::with_alpha(th.panel, 250)); }
        let (x0, iw) = (x + 44.0, w - 88.0);
        let dim = rgba(255, 255, 255, 150);
        gfx.text("NUZLOCKE", 16.0, true, x0, 60.0, settings::with_alpha(th.accent, 255), Align::Left);
        let Some(n) = &self.nuz else { return };
        let run = &n.run;
        let name = |s: u16| self.guide.species_label(s);
        let state = if run.wiped { "Wiped Out" } else if run.over { "Ended" } else { "In Progress" };
        gfx.text(state, 40.0, true, x0, 86.0, WHITE, Align::Left);
        let caught = run.mons.iter().filter(|m| !m.gift).count();
        let sub = format!(
            "Started {} · {} caught · {} lost · dupes clause {} · shiny clause {}",
            run.started,
            caught,
            run.deaths(),
            on_off(run.rules.dupes),
            on_off(run.rules.shiny)
        );
        let sub = fit_text(gfx, &sub, 18.0, false, iw);
        gfx.text(&sub, 18.0, false, x0, 140.0, dim, Align::Left);
        // (heading?, left, right, colour)
        let mut lines: Vec<(bool, String, String, Color)> = Vec::new();
        let alive: Vec<_> = run.mons.iter().filter(|m| m.dead.is_none()).collect();
        lines.push((true, format!("Team · {}", alive.len()), String::new(), WHITE));
        for m in &alive {
            let how = if m.gift { "joined" } else { "caught" };
            let note = if m.extra { " · not a first encounter" } else { "" };
            let at = if m.place == nuzlocke::STARTING_TEAM { "starting team".to_string() } else { format!("{how} in {}", m.place) };
            lines.push((false, format!("{} (Lv {})", name(m.species), m.level), format!("{at}{note}"), if m.extra { rgba(255, 210, 120, 255) } else { dim }));
        }
        let dead: Vec<_> = run.mons.iter().filter(|m| m.dead.is_some()).collect();
        if !dead.is_empty() {
            lines.push((true, format!("Graveyard · {}", dead.len()), String::new(), WHITE));
            for m in dead {
                let d = m.dead.as_ref().unwrap();
                let by = match d.killer {
                    Some(k) => format!(" to {}{}", name(k), if d.trainer { " (trainer)" } else { "" }),
                    None => String::new(),
                };
                lines.push((false, format!("☠ {} (Lv {})", name(m.species), d.level), format!("{}{by}", d.place), rgba(235, 130, 120, 255)));
            }
        }
        lines.push((true, format!("Places · {}", run.areas.len()), String::new(), WHITE));
        for a in &run.areas {
            let (t, c) = match &a.outcome {
                nuzlocke::Outcome::Caught(pid) => (format!("caught {}", run.mon(*pid).map(|m| name(m.species)).unwrap_or_default()), rgba(120, 220, 140, 255)),
                nuzlocke::Outcome::Missed(s) => (format!("met {}, not caught", name(*s)), dim),
            };
            lines.push((false, a.place.clone(), t, c));
        }
        if run.areas.is_empty() {
            lines.push((false, "No places used yet".into(), String::new(), dim));
        }
        let skip = self.nuz_view.unwrap_or(0).min(lines.len().saturating_sub(1));
        self.nuz_view = Some(skip);
        let (mut y, bottom) = (200.0, 960.0);
        let mut hidden = 0;
        for (k, (head, a, b, c)) in lines.iter().enumerate().skip(skip) {
            let h = if *head { 52.0 } else { 36.0 };
            if y + h > bottom {
                hidden = lines.len() - k;
                break;
            }
            if *head {
                gfx.text(&a.to_uppercase(), 17.0, true, x0, y + 18.0, settings::with_alpha(th.accent, 230), Align::Left);
            } else {
                let bw = gfx.measure(b, 18.0, false).0.min(iw * 0.6);
                let b = fit_text(gfx, b, 18.0, false, iw * 0.6);
                let a = fit_text(gfx, a, 21.0, true, iw - bw - 20.0);
                gfx.text(&a, 21.0, true, x0, y, WHITE, Align::Left);
                gfx.text(&b, 18.0, false, x0 + iw, y + 2.0, *c, Align::Right);
            }
            y += h;
        }
        if hidden > 0 {
            gfx.text(&format!("{hidden} more ▼"), 16.0, false, x0, bottom + 2.0, dim, Align::Left);
        }
        hints(gfx, &[("B", "Back")], self.xbox);
    }

    /// The route guide: the panel beside the game (`full` false) or the Pause → Route guide view.
    fn draw_guide(&mut self, gfx: &mut Gfx, x: f32, w: f32, full: bool) {
        let th = settings::theme();
        { let (_, sy, _, sh) = gfx.screen(); rounded_rect(gfx, x, sy, w + 30.0, sh, if full { 0.0 } else { 18.0 }, settings::with_alpha(th.panel, if full { 250 } else { 238 })); }
        let pad = if full { 44.0 } else { 26.0 };
        let (x0, iw) = (x + pad, w - 2.0 * pad);
        let mut y = if full { 60.0 } else { 30.0 };
        let dim = rgba(255, 255, 255, 150);
        let locs = self.guide.locs();
        let shown = if full { self.browse.map(|b| b.0) } else { self.guide_location() };
        let following = self.guide.location.is_some() && shown == self.guide.location;
        // Header: where you are.
        let tag = if following {
            "YOU ARE HERE"
        } else if full {
            "ROUTE GUIDE"
        } else if self.guide.live {
            "ROUTE GUIDE · FOLLOWING YOU"
        } else {
            "ROUTE GUIDE · PICKED IN PAUSE MENU"
        };
        gfx.text(tag, 16.0, true, x0, y, settings::with_alpha(th.accent, 255), Align::Left);
        y += 26.0;
        let title = match shown {
            Some(i) => locs[i].name.to_string(),
            None => self.guide.place.as_deref().map(routes::place_name).unwrap_or_else(|| if self.guide.live { "Waiting for your save to load…".into() } else { "No route picked".into() }),
        };
        let tsize = if full { 40.0 } else { 30.0 };
        let fit = fit_text(gfx, &title, tsize, true, iw);
        gfx.text(&fit, tsize, true, x0, y, WHITE, Align::Left);
        y += tsize + 14.0;
        // Nuzlocke: what this place means for the run.
        if let (false, Some(n)) = (full, &self.nuz) {
            let (txt, c) = nuz_place_line(&n.run, self.run_place().as_deref(), &|s| self.guide.species_label(s));
            let txt = fit_text(gfx, &txt, 17.0, true, iw);
            gfx.text(&txt, 17.0, true, x0, y - 4.0, c, Align::Left);
            y += 28.0;
        }
        if full {
            if let Some(i) = shown {
                let mut cx = x0 + gfx.text(&format!("{} of {}", i + 1, locs.len()), 18.0, false, x0, y, dim, Align::Left) + 18.0;
                cx += button_chip(gfx, "◀", "", cx, y - 3.0, 16.0, self.xbox, Some(Hit::Key(Keycode::Left))) + 8.0;
                cx += button_chip(gfx, "▶", "Other places", cx, y - 3.0, 16.0, self.xbox, Some(Hit::Key(Keycode::Right))) + 24.0;
                if self.guide.location.is_some() {
                    cx += button_chip(gfx, "Y", "Where I am", cx, y - 3.0, 16.0, self.xbox, None) + 24.0;
                }
                button_chip(gfx, "X", if settings::get().route_shiny { "Usual colours" } else { "Shiny" }, cx, y - 3.0, 16.0, self.xbox, None);
                y += 34.0;
            }
        }
        // Party (live games), as a compact grid.
        if !full && !self.guide.party.is_empty() {
            let cols = 2;
            let cw = iw / cols as f32;
            for (k, m) in self.guide.party.iter().enumerate() {
                let cx = x0 + (k % cols) as f32 * cw;
                let cy = y + (k / cols) as f32 * 50.0;
                let name = if m.egg { "Egg".to_string() } else { self.guide.species_label(m.species) };
                let name = if m.shiny { format!("★ {name}") } else { name };
                let rec = self.nuz.as_ref().and_then(|n| n.run.mon(m.pid));
                let dead = rec.is_some_and(|r| r.dead.is_some());
                let name = if dead { format!("☠ {name}") } else { name };
                let name = fit_text(gfx, &name, 18.0, true, cw - 70.0);
                let nc = if dead { rgba(235, 110, 100, 255) } else if rec.is_some_and(|r| r.extra) { rgba(255, 210, 120, 255) } else { WHITE };
                gfx.text(&name, 18.0, true, cx, cy, nc, Align::Left);
                if !m.egg {
                    gfx.text(&format!("Lv {}", m.level), 16.0, false, cx + cw - 12.0, cy + 2.0, dim, Align::Right);
                    let frac = if m.max_hp > 0 { (m.hp as f32 / m.max_hp as f32).clamp(0.0, 1.0) } else { 0.0 };
                    let bw = cw - 14.0;
                    gfx.fill(cx, cy + 28.0, bw, 6.0, rgba(255, 255, 255, 40));
                    let c = if frac > 0.5 { rgba(90, 210, 120, 255) } else if frac > 0.2 { rgba(240, 200, 70, 255) } else { rgba(235, 80, 70, 255) };
                    gfx.fill(cx, cy + 28.0, bw * frac, 6.0, c);
                }
            }
            y += ((self.guide.party.len() + cols - 1) / cols) as f32 * 50.0 + 10.0;
        }
        gfx.fill(x0, y, iw, 1.0, rgba(255, 255, 255, 40));
        y += 16.0;
        // Encounter list, as lines so it can scroll.
        enum L {
            Head(String),
            Text(String),
            /// Name on the left, a coloured note on the right.
            Pair(String, String, Color),
            /// Type chips.
            Types(Vec<u8>),
            /// HP bar (fraction).
            Bar(f32),
            /// Wrapped, coloured text.
            Note(String, Color),
        }
        let mut lines: Vec<L> = Vec::new();
        let battle = if full { None } else { self.battle.clone() };
        // A place's encounters: the same list as the library's route guide (icons,
        // levels, rate bars; two columns in the full guide when there's room).
        if let (None, Some(i)) = (&battle, shown) {
            let el = route_ui::lines(&locs[i]);
            let skip = if full { self.browse.map(|b| b.1).unwrap_or(0).min(el.len().saturating_sub(1)) } else { 0 };
            if let (true, Some((l, _))) = (full, self.browse) {
                self.browse = Some((l, skip));
            }
            let bottom = if full { 940.0 } else { 1030.0 };
            let hidden = route_ui::draw_encounters(gfx, &el, skip, x0, y, iw, bottom, !full, settings::get().route_shiny);
            if full {
                route_ui::more(gfx, skip, hidden, x0, bottom + 8.0);
                hints(gfx, &[("A", "Show beside game"), ("B", "Back")], self.xbox);
            } else {
                if hidden > 0 {
                    gfx.text(&format!("{hidden} more ▼ (Pause → Route guide)"), 14.0, false, x0, 1052.0, dim, Align::Left);
                }
                gfx.text("H / R3 hides", 14.0, false, x0 + iw, 1052.0, rgba(255, 255, 255, 90), Align::Right);
            }
            return;
        }
        if let Some(b) = &battle {
            let gen = self.battle_reader.gen;
            let label = |s: u16| self.guide.species_label(s);
            let good = rgba(120, 220, 140, 255);
            let bad = rgba(240, 120, 110, 255);
            let meh = rgba(255, 255, 255, 150);
            let eff_color = |q: u32| if q == 0 { meh } else if q > 4 { good } else if q < 4 { bad } else { rgba(255, 255, 255, 220) };
            let alive = b.foes.iter().filter(|m| m.hp > 0).count();
            lines.push(L::Head(if b.wild { "Wild battle".into() } else { format!("Trainer battle · {alive} of {} left", b.foes.len()) }));
            // Theirs, out front.
            let foe_mon = b.foe.as_ref().and_then(|f| b.foes.iter().find(|m| m.species == f.species && m.level == f.level)).or_else(|| b.foes.iter().find(|m| m.hp > 0)).or(b.foes.first());
            let foe_types = b.foe.as_ref().map(|f| f.types).or_else(|| foe_mon.and_then(|m| battle::species_types(m.species, gen)));
            if let Some(m) = foe_mon {
                let (_, legend) = battle::family(m.species);
                let mut name = label(m.species);
                if m.shiny {
                    name = format!("★ {name}");
                }
                lines.push(L::Pair(name, format!("Lv {}{}", m.level, if legend { " · Legendary" } else { "" }), rgba(255, 255, 255, 170)));
                if let Some((a, t2)) = foe_types {
                    lines.push(L::Types(if a == t2 { vec![a] } else { vec![a, t2] }));
                }
                let (hp, max) = b.foe.as_ref().map(|f| (f.hp, f.max_hp)).unwrap_or((m.hp, m.max_hp));
                if max > 0 {
                    lines.push(L::Bar(hp as f32 / max as f32));
                }
                // Nuzlocke: may you catch it?
                if let (true, Some(n)) = (b.wild, &self.nuz) {
                    if n.run.active() {
                        use nuzlocke::CatchRule as C;
                        let (t, c) = match n.run.catch_rule(self.run_place().as_deref(), m) {
                            C::Allowed => ("Nuzlocke: first encounter here, catch it!".to_string(), good),
                            C::Shiny => ("Nuzlocke: shiny! Catch it (shiny clause)".to_string(), rgba(255, 215, 90, 255)),
                            C::Dupe => ("Nuzlocke: you already have its family, so this one doesn't count (dupes clause)".to_string(), meh),
                            C::Used => ("Nuzlocke: this place's encounter is used. Don't catch it".to_string(), bad),
                        };
                        lines.push(L::Note(t, c));
                    }
                }
                // What it's weak to.
                if let Some(ft) = foe_types {
                    let mut weak = Vec::new();
                    let mut resist = Vec::new();
                    let mut immune = Vec::new();
                    for t in 0..18u8 {
                        if gen < 6 && t == battle::FAIRY {
                            continue;
                        }
                        let q = battle::effect(t, ft, gen);
                        let n = bank_ui::TYPES[t as usize];
                        match q {
                            0 => immune.push(n.to_string()),
                            1..=2 => resist.push(n.to_string()),
                            8 => weak.push(n.to_string()),
                            16.. => weak.insert(0, format!("{n} ×4")),
                            _ => {}
                        }
                    }
                    if !weak.is_empty() {
                        lines.push(L::Note(format!("Weak to {}", weak.join(", ")), good));
                    }
                    if !resist.is_empty() {
                        lines.push(L::Note(format!("Resists {}", resist.join(", ")), meh));
                    }
                    if !immune.is_empty() {
                        lines.push(L::Note(format!("Immune to {}", immune.join(", ")), meh));
                    }
                }
                // Yours: how your moves land on it.
                let mine = b.mine.clone().or_else(|| {
                    self.guide.party.iter().find(|p| p.hp > 0 && !p.egg).map(|p| battle::Fighter {
                        species: p.species,
                        level: p.level,
                        hp: p.hp,
                        max_hp: p.max_hp,
                        types: battle::species_types(p.species, gen).unwrap_or((0, 0)),
                        moves: p.moves,
                    })
                });
                if let (Some(me), Some(ft)) = (&mine, foe_types) {
                    lines.push(L::Head(format!("{}'s moves", label(me.species))));
                    for mv in me.moves.iter().filter(|v| **v != 0) {
                        let name = crate::bank::dex::dex().move_name(*mv);
                        let (txt, c) = match battle::move_info(*mv, gen) {
                            Some((_, _, b'-')) => ("status".to_string(), meh),
                            Some((t, _, _)) => {
                                let q = battle::effect(t, ft, gen);
                                let stab = if t == me.types.0 || t == me.types.1 { " · STAB" } else { "" };
                                (format!("{} {}{stab}", bank_ui::TYPES[t as usize], battle::effect_label(q)), eff_color(q))
                            }
                            None => (String::new(), meh),
                        };
                        lines.push(L::Pair(name, txt, c));
                    }
                    // Its moves on you.
                    let theirs: Vec<u16> = m.moves.iter().copied().filter(|v| *v != 0).collect();
                    if !theirs.is_empty() {
                        lines.push(L::Head(format!("Its moves on {}", label(me.species))));
                        for mv in theirs {
                            let name = crate::bank::dex::dex().move_name(mv);
                            let (txt, c) = match battle::move_info(mv, gen) {
                                Some((_, _, b'-')) => ("status".to_string(), meh),
                                Some((t, _, _)) => {
                                    let q = battle::effect(t, me.types, gen);
                                    // Here a strong hit is bad news.
                                    let c = if q == 0 { meh } else if q > 4 { bad } else if q < 4 { good } else { rgba(255, 255, 255, 220) };
                                    (format!("{} {}", bank_ui::TYPES[t as usize], battle::effect_label(q)), c)
                                }
                                None => (String::new(), meh),
                            };
                            lines.push(L::Pair(name, txt, c));
                        }
                    }
                }
            }
            // A trainer's whole team.
            if !b.wild && b.foes.len() > 1 {
                lines.push(L::Head("Their team".into()));
                for m in &b.foes {
                    let st = if m.hp == 0 { "fainted".to_string() } else { format!("Lv {}", m.level) };
                    lines.push(L::Pair(label(m.species), st, if m.hp == 0 { meh } else { rgba(255, 255, 255, 200) }));
                }
            }
        } else {
        match shown {
            Some(_) => {}
            None if self.guide.rom_pending => lines.push(L::Text("Reading this game's wild Pokémon from its own files…".into())),
            None if locs.is_empty() => lines.push(L::Text(routes::NO_DATA.into())),
            None if self.guide.place.is_some() => lines.push(L::Text("No wild Pokémon here.".into())),
            None if self.guide.live => lines.push(L::Text("The guide follows you once you're in the game world.".into())),
            None => lines.push(L::Text(format!("Lantern can't tell where you are in this game, so pick a place in Pause → Route guide and it stays here."))),
        }
        }
        let skip = if full { self.browse.map(|b| b.1).unwrap_or(0).min(lines.len().saturating_sub(1)) } else { 0 };
        if let (true, Some((l, _))) = (full, self.browse) {
            self.browse = Some((l, skip));
        }
        let bottom = if full { 960.0 } else { 1060.0 };
        let rs = if full { 21.0 } else { 18.0 };
        let mut hidden = 0;
        for (k, line) in lines.iter().enumerate().skip(skip) {
            let h = match line {
                L::Head(_) => rs + 22.0,
                L::Text(_) => 30.0,
                L::Pair(..) => rs + 10.0,
                L::Types(_) => 34.0,
                L::Bar(_) => 18.0,
                L::Note(t, _) => wrap(gfx, t, 16.0, iw).len() as f32 * 22.0 + 6.0,
            };
            if y + h > bottom {
                hidden = lines.len() - k;
                break;
            }
            match line {
                L::Head(t) => {
                    gfx.text(&t.to_uppercase(), rs - 4.0, true, x0, y + 8.0, settings::with_alpha(th.accent, 230), Align::Left);
                }
                L::Text(t) => {
                    for (j, l) in wrap(gfx, t, 19.0, iw).iter().enumerate() {
                        gfx.text(l, 19.0, false, x0, y + j as f32 * 27.0, rgba(255, 255, 255, 200), Align::Left);
                    }
                }
                L::Pair(a, b, c) => {
                    let rw = gfx.measure(b, rs - 2.0, true).0;
                    let a = fit_text(gfx, a, rs, true, (iw - rw - 14.0).max(60.0));
                    gfx.text(&a, rs, true, x0, y, WHITE, Align::Left);
                    gfx.text(b, rs - 2.0, true, x0 + iw, y + 1.0, *c, Align::Right);
                }
                L::Types(ts) => {
                    let mut cx = x0;
                    for t in ts {
                        let (r, g, bl) = bank_ui::TYPE_COLORS[*t as usize % 18];
                        let n = bank_ui::TYPES[*t as usize % 18].to_uppercase();
                        let w = gfx.measure(&n, 14.0, true).0 + 22.0;
                        gfx.pill(cx, y, w, 24.0, rgba(r, g, bl, 255));
                        let light = (r as u32 * 299 + g as u32 * 587 + bl as u32 * 114) / 1000 > 165;
                        gfx.text(&n, 14.0, true, cx + w / 2.0, y + 4.0, if light { rgba(20, 22, 28, 255) } else { WHITE }, Align::Center);
                        cx += w + 8.0;
                    }
                }
                L::Bar(f) => {
                    let f = f.clamp(0.0, 1.0);
                    gfx.fill(x0, y + 2.0, iw, 7.0, rgba(255, 255, 255, 40));
                    let c = if f > 0.5 { rgba(90, 210, 120, 255) } else if f > 0.2 { rgba(240, 200, 70, 255) } else { rgba(235, 80, 70, 255) };
                    gfx.fill(x0, y + 2.0, iw * f, 7.0, c);
                }
                L::Note(t, c) => {
                    for (j, l) in wrap(gfx, t, 16.0, iw).iter().enumerate() {
                        gfx.text(l, 16.0, true, x0, y + j as f32 * 22.0, *c, Align::Left);
                    }
                }
            }
            y += h;
        }
        if hidden > 0 {
            gfx.text(&format!("{hidden} more ▼{}", if full { "" } else { "  (Pause → Route guide)" }), 16.0, false, x0, bottom + 2.0, dim, Align::Left);
        }
        if full {
            hints(gfx, &[("A", "Show beside game"), ("B", "Back")], self.xbox);
        } else {
            gfx.text("H / R3 hides", 14.0, false, x0 + iw, 1052.0, rgba(255, 255, 255, 90), Align::Right);
        }
    }

    /// Saves the current game screen as cover + background art (offline artwork).
    fn screen_art(&self, title: &str) -> Result<(), String> {
        let img = retro::with_host(|h| -> Option<image::RgbaImage> {
            if h.frame_w == 0 {
                return None;
            }
            let (w, hh) = (h.frame_w, h.frame_h);
            let px: Vec<u8> = if h.frame_32bit {
                h.frame.chunks(4).flat_map(|p| [p[2], p[1], p[0], 255]).collect()
            } else {
                h.frame
                    .chunks(2)
                    .flat_map(|p| {
                        let v = u16::from_le_bytes([p[0], p[1]]);
                        [((v >> 11) << 3) as u8, (((v >> 5) & 63) << 2) as u8, ((v & 31) << 3) as u8, 255]
                    })
                    .collect()
            };
            image::RgbaImage::from_raw(w, hh, px)
        })
        .flatten()
        .ok_or("no picture yet")?;
        // DS in the core's stacked layout: keep just the two screens (a 2:3 cover).
        let col = img.height() * 2 / 3;
        let img = if self.ds_side_by_side.is_some() && self.ds_stacked_now && col < img.width() {
            image::imageops::crop_imm(&img, (img.width() - col) / 2, 0, col, img.height()).to_image()
        } else {
            img
        };
        let up = image::imageops::resize(&img, img.width() * 3, img.height() * 3, image::imageops::FilterType::Nearest);
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(up)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .map_err(|e| e.to_string())?;
        let c = addgame::art_candidate("screen".into(), png).ok_or("couldn't encode the screen")?;
        addgame::apply_art(title, &[("cover", &c), ("hero", &c)])
    }

    fn played_secs(&self) -> u64 {
        self.started.elapsed().as_secs()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // The core frees its GL objects while unloading, so its context must be current.
        if let Some(g) = &self.gl {
            g.make_current();
        }
        self.flush_sram(true);
        if let Some(t) = self.tex.take() {
            drop(t);
        }
    }
}

/// Is this DS frame the core's stacked layout? In that layout both screens sit in
/// a centred column, so almost every row has a hard edge exactly where the column
/// starts and ends, and the strips beside it are a colourful blur. The Companion
/// and other full-frame views have neither. Rows that are
/// flat there (e.g. a black screen next to black) say nothing; with too few
/// informative rows this returns None and the current choice is kept.
fn ds_frame_is_stacked(frame: &[u8], w: u32, h: u32, is32: bool) -> Option<bool> {
    let col = h * 2 / 3;
    if col + 8 > w {
        return None;
    }
    let (w, h) = (w as usize, h as usize);
    if frame.len() < w * h * if is32 { 4 } else { 2 } {
        return None;
    }
    let px = |x: usize, y: usize| -> [i32; 3] {
        if is32 {
            let o = (y * w + x) * 4;
            [frame[o + 2] as i32, frame[o + 1] as i32, frame[o] as i32]
        } else {
            let o = (y * w + x) * 2;
            let v = u16::from_le_bytes([frame[o], frame[o + 1]]) as i32;
            [(v >> 11) << 3, ((v >> 5) & 63) << 2, (v & 31) << 3]
        }
    };
    let d = |a: [i32; 3], b: [i32; 3]| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs();
    let sx = (w - col as usize) / 2;
    let (mut informative, mut edgy) = (0u32, 0u32);
    for y in (0..h).step_by(2) {
        for x0 in [sx, sx + col as usize] {
            let seam = d(px(x0 - 1, y), px(x0, y));
            let base = (d(px(x0 - 3, y), px(x0 - 2, y)) + d(px(x0 + 1, y), px(x0 + 2, y))) / 2;
            if seam.max(base) > 6 {
                informative += 1;
                if seam > base + 12 {
                    edgy += 1;
                }
            }
        }
    }
    if informative < (h as u32) / 5 {
        return None;
    }
    // The strips beside the column are a blur of the game (hundreds of colours);
    // the Companion's are flat UI (a dozen or so).
    let strip_colours = |x0: usize, x1: usize| {
        let mut set = std::collections::HashSet::new();
        'outer: for y in (0..h).step_by(3) {
            for x in (x0..x1).step_by(2) {
                set.insert(px(x, y));
                if set.len() >= 100 {
                    break 'outer;
                }
            }
        }
        set.len()
    };
    let colourful = strip_colours(4, sx - 4).min(strip_colours(w - sx + 4, w - 4)) >= 100;
    if !colourful {
        // Dark, flat strips (night scenes, fades) could be either layout: keep the current one.
        let (mut sum, mut n) = (0i64, 0i64);
        for y in (0..h).step_by(6) {
            for x in (4..sx - 4).step_by(4) {
                let c = px(x, y);
                sum += (c[0] + c[1] + c[2]) as i64;
                n += 3;
            }
        }
        if sum / n.max(1) < 48 {
            return None;
        }
    }
    Some(colourful && edgy as f32 / informative as f32 >= 0.7)
}

/// The panel's Nuzlocke line for the place you're in.
fn nuz_place_line(run: &nuzlocke::Run, place: Option<&str>, name: &dyn Fn(u16) -> String) -> (String, Color) {
    let lost = run.deaths();
    let tail = if lost > 0 { format!(" · {lost} lost") } else { String::new() };
    if run.wiped {
        return (format!("NUZLOCKE · WIPED OUT{tail}"), rgba(235, 110, 100, 255));
    }
    if run.over {
        return (format!("NUZLOCKE · ENDED{tail}"), rgba(255, 255, 255, 150));
    }
    let Some(p) = place else { return (format!("NUZLOCKE{tail}"), rgba(255, 255, 255, 170)) };
    match run.place_state(p) {
        nuzlocke::PlaceState::Open => (format!("NUZLOCKE · First encounter open{tail}"), rgba(120, 220, 140, 255)),
        nuzlocke::PlaceState::Caught(m) => (format!("NUZLOCKE · Caught here: {}{tail}", name(m.species)), rgba(255, 255, 255, 190)),
        nuzlocke::PlaceState::Missed(s) => (format!("NUZLOCKE · Used: met {}{tail}", name(s)), rgba(255, 255, 255, 150)),
    }
}

fn on_off(b: bool) -> &'static str {
    if b {
        "on"
    } else {
        "off"
    }
}

/// Which generation/engine a game is, for option descriptions.
fn game_era(g: &Game) -> &'static str {
    match g.system.as_str() {
        "gba" => "gen3",
        "gb" | "gbc" => "gen12",
        "nds" => {
            let mut h = [0u8; 16];
            let ok = std::fs::File::open(expand(&g.path)).and_then(|mut f| { use std::io::Read; f.read_exact(&mut h) }).is_ok();
            if ok && matches!(&h[12..13], b"I") { "gen5" } else { "gen4" }
        }
        "3ds" => if g.title.contains("Sun") || g.title.contains("Moon") { "gen7" } else { "gen6" },
        _ => "pc",
    }
}

/// Plain description of a pause-menu option, with shiny-hunting notes for the game's era.
fn describe_option(item: &str, era: &str) -> String {
    let rng_note = match era {
        "gen3" => " Gen 3: whether a Pokémon is shiny is fixed the moment the encounter starts, from a random number that depends on exact timing. FireRed/LeafGreen and Emerald seed it from how long you've been at the title screen, so vary how long you wait before pressing Start after each reset.",
        "gen4" => " Gen 4: a shiny is decided when the encounter is generated; resetting rerolls it. Works for starters, legendaries and gift Pokémon.",
        "gen5" => " Gen 5: resets reroll shininess, but some story legendaries (like Reshiram/Zekrom) are shiny-locked and can never be shiny.",
        "gen6" | "gen7" => " 3DS games: resets reroll shininess for most static encounters, but many story legendaries are shiny-locked. With the Shiny Charm the odds improve.",
        "pc" => " Fan games: in Pokémon Essentials, shininess is rolled when the battle starts, so this works the same way, though each game sets its own odds.",
        _ => "",
    };
    match item {
        "Resume" => "Back to the game.".into(),
        "Save state" => "Takes a snapshot of this exact moment, separate from the game's own save. Pick one of 5 slots per save profile; replacing a full slot asks first. Handy before a tough battle or a shiny attempt.".into(),
        "Load state" => format!("Jumps back to a snapshot you saved with Save state: pick its slot (the newest is chosen first). For shiny hunting: Save state right before talking to the Pokémon, and Load state if it isn't shiny.{}", rng_note),
        "Speed" => "Runs the game faster: 2×, 3×, 4×, 8× or Max (as fast as this computer can), until you set it back to Normal. Sound is muted meanwhile. Holding Tab fast-forwards at the speed set in Settings. A shiny wild Pokémon (in any shiny-hunt game too) pauses the game and sets the speed back to Normal (FireRed, LeafGreen, Emerald and every official DS and 3DS game).".into(),
        "Set as artwork" => "Saves what's on screen right now as this game's cover and background in the library. Works offline; title screens make great covers.".into(),
        "Nuzlocke" => "Tracks a Nuzlocke run as you play: the first Pokémon you meet in each place is the only one you may catch, and a Pokémon that faints is gone for good. Lantern files your catches under their places, marks places whose encounter you've used, records who fainted, where and to what, and ends the run if your whole party faints. Dupes clause: a first encounter with a family you already caught doesn't count. Shiny clause: shinies can always be caught. The panel beside the game shows the run, and in battles (FireRed, LeafGreen, Emerald and every official DS and 3DS game) whether you may catch what's in front of you. On 3DS, Lantern can't tell where you are: pick the place in Pause → Route guide. Kept per save profile.".into(),
        "Route guide" => "Every wild Pokémon in every place in this game: grass, caves, surfing, fishing, gifts and one-time encounters, with levels and how often each appears; it opens on where you are. The panel beside the game shows where you are, your party and what can appear there, and follows you as you walk in most GBA and DS games (and hacks built on them). Panel shortcut: H, or click the right stick (left stick on a Steam Deck). Works offline.".into(),
        "Screens" => "DS only: the two screens side by side (biggest on a wide monitor) or stacked like the console, and which one comes first. Swap shortcut: F3, or click the left stick.".into(),
        "Shiny hunt" => format!("Runs 2, 4, 6 or 9 copies of this game side by side, all following your buttons, so each soft reset checks several Pokémon at once. Each copy gets your input a few frames later than the one before, so it lands on a different random number and a different Pokémon. Best for soft-reset hunts (starters, legendaries, gifts): save in-game in front of the Pokémon, start the hunt, and Reset until one game shows a shiny. Then pick Keep game N here to carry that game into this one; save in-game to keep it. A shiny wild Pokémon in any game pauses the hunt and says which game (FireRed, LeafGreen, Emerald and every official DS and 3DS game). Only game 1 plays sound and writes your save. Copies can drift apart while walking around. Needs a fast computer for many DS games; 3DS hunts run 2 or 4 games, the copies at the console's own resolution.{}", rng_note),
        "Hunt counter" => "Counts a shiny hunt's soft resets or wild encounters. Resets count by themselves (Reset, its hotkey, or the game's own reset buttons; each game in a Shiny hunt grid counts), as do encounters where Lantern reads battles (FireRed, LeafGreen, Emerald and every official DS and 3DS game). Add one by hand here or with = (Settings → Controls sets a button). Keep several hunts per save; Found it! files one away.".into(),
        "Reset" => format!("Restarts the game like turning the console off and on. Anything since your last in-game save is lost; your in-game save is kept. This is the classic soft reset for shiny hunting: save in-game right before the encounter, check it, Reset if it isn't shiny.{}", rng_note),
        "Quit to library" => "Leaves the game. Your in-game save is kept and written to disk; progress since your last in-game save is lost unless you made a Save state.".into(),
        _ => String::new(),
    }
}

/// Button hints in the bottom-right corner.
/// Button labels in Title Case: "Load state" -> "Load State". Short joining words stay
/// lower case after the first word; words that already have capitals, digits or
/// symbols are left alone.
pub fn title_case(s: &str) -> String {
    const SMALL: [&str; 14] = ["a", "an", "the", "and", "or", "but", "nor", "for", "of", "to", "in", "on", "at", "by"];
    let mut out = String::with_capacity(s.len());
    let mut first = true;
    for (i, word) in s.split(' ').enumerate() {
        if i > 0 {
            out.push(' ');
        }
        // The word without leading / trailing punctuation ("files…", "(changed)").
        let start = word.find(|c: char| c.is_alphanumeric()).unwrap_or(word.len());
        let end = word.rfind(|c: char| c.is_alphanumeric()).map(|e| e + word[e..].chars().next().map_or(1, |c| c.len_utf8())).unwrap_or(start);
        let core = &word[start..end.max(start)];
        let plain = !core.is_empty() && core.chars().all(|c| c.is_lowercase() || c == '-' || c == '\'' || c == '’');
        if plain && (first || !SMALL.contains(&core)) {
            out.push_str(&word[..start]);
            let mut up = true;
            for c in core.chars() {
                if up {
                    out.extend(c.to_uppercase());
                } else {
                    out.push(c);
                }
                up = c == '-';
            }
            out.push_str(&word[end.max(start)..]);
        } else if core.contains('-') && core.split('-').all(|p| p.chars().all(char::is_alphabetic)) {
            // "Fast-forward": each lower-case part.
            out.push_str(&word[..start]);
            let parts: Vec<String> = core
                .split('-')
                .map(|p| if !p.is_empty() && p.chars().all(char::is_lowercase) { p[..1].to_uppercase() + &p[1..] } else { p.to_string() })
                .collect();
            out.push_str(&parts.join("-"));
            out.push_str(&word[end.max(start)..]);
        } else {
            out.push_str(word);
        }
        if !word.is_empty() {
            // After a colon or dash, a new phrase starts.
            first = word.ends_with(':') || word == "·" || word == "—";
        }
    }
    out
}

/// The key a button hint stands for, so clicking the hint does what the button does.
fn hint_key(btn: &str) -> Option<Keycode> {
    match btn {
        "A" => Some(Keycode::Return),
        "B" => Some(Keycode::Backspace),
        "Y" => Some(Keycode::P),
        "X" => Some(Keycode::N),
        "Esc" | "Menu" => Some(Keycode::Escape),
        "Start" => Some(Keycode::F1),
        "View" => Some(Keycode::V),
        "LB" => Some(Keycode::F),
        "LT" => Some(Keycode::PageUp),
        "RT" => Some(Keycode::PageDown),
        _ => None,
    }
}

/// One button hint placed on the screen beside what it does: the button's glyph, then
/// its label, from (x, y). Clicking it acts like the button (`hit` overrides what a
/// click does). Returns the width drawn.
#[allow(clippy::too_many_arguments)]
pub fn button_chip(gfx: &mut Gfx, btn: &str, label: &str, x: f32, y: f32, size: f32, xbox: bool, hit: Option<Hit>) -> f32 {
    let label = title_case(label);
    let ph = size * 1.5;
    let pw = draw_button(gfx, btn, x, y, ph, xbox);
    let lw = if let Some(icon) = icons::for_label(&label) {
        // The picture in place of the words (Settings → Menu buttons).
        let isz = size * ICON_SCALE;
        icons::draw(gfx, icon, x + pw + size * 0.3, y + ph / 2.0 - isz / 2.0, isz);
        size * 0.3 + isz
    } else if label.is_empty() {
        0.0
    } else {
        // A soft shadow keeps the label readable over artwork.
        let (lx, ly) = (x + pw + size * 0.5, y + size * 0.12);
        gfx.text(&label, size, false, lx + 2.0, ly + 2.0, rgba(0, 0, 0, 170), Align::Left);
        gfx.text(&label, size, false, lx, ly, rgba(255, 255, 255, 230), Align::Left) + size * 0.5
    };
    let w = pw + lw;
    if let Some(h) = hit.or_else(|| hint_key(btn).map(Hit::Key)) {
        gfx.hit(x - 4.0, y - 4.0, w + 8.0, ph + 8.0, h);
    }
    w
}

/// The width `button_chip` would draw.
pub fn button_chip_width(gfx: &mut Gfx, btn: &str, label: &str, size: f32, xbox: bool) -> f32 {
    let pw = button_w(gfx, btn, size * 1.5, xbox);
    let label = title_case(label);
    pw + if icons::for_label(&label).is_some() {
        size * (0.3 + ICON_SCALE)
    } else if label.is_empty() {
        0.0
    } else {
        gfx.measure(&label, size, false).0 + size * 0.5
    }
}

/// A button picture's size, against the chip's text size.
const ICON_SCALE: f32 = 2.3;

/// Button chips in a row ending at `right` (logical x), right to left. Returns the x the
/// row starts at.
pub fn button_row_right(gfx: &mut Gfx, items: &[(&str, &str, Option<Hit>)], right: f32, y: f32, size: f32, xbox: bool) -> f32 {
    let mut x = right;
    for (btn, label, hit) in items.iter().rev() {
        let w = button_chip_width(gfx, btn, label, size, xbox);
        x -= w;
        button_chip(gfx, btn, label, x, y, size, xbox, hit.clone());
        x -= size * 1.4;
    }
    x + size * 1.4
}

fn hints(gfx: &mut Gfx, items: &[(&str, &str)], xbox: bool) {
    // The theme's foreground (the dragon's flight) goes on top of the screen, under the hints.
    deco::overlay(gfx);
    let mut x = gfx.lw() - MARGIN;
    let y = 1000.0;
    for (btn, label) in items.iter().rev() {
        // With a controller connected, name its own buttons (Circle, +, Home…).
        let orig: &str = btn;
        let label = &title_case(label);
        let w = gfx.text(label, 24.0, false, x, y, rgba(255, 255, 255, 210), Align::Right);
        x -= w + 14.0;
        let pw = button_w(gfx, orig, 36.0, xbox);
        draw_button(gfx, orig, x - pw, y - 1.0, 36.0, xbox);
        if let Some(k) = hint_key(orig) {
            let (lw2, _) = gfx.measure(label, 24.0, false);
            gfx.hit(x - pw - 6.0, y - 8.0, pw + lw2 + 26.0, 50.0, Hit::Key(k));
        }
        x -= pw + 40.0;
    }
}

// ---- app -------------------------------------------------------------------

enum Mode {
    Library,
    Playing(Box<Session>),
    External {
        child: Child,
        idx: usize,
        started: Instant,
        /// Lantern's hook is in the game (mkxp-z): speed, pause and live route info work.
        hooked: bool,
        /// Lantern's menu over the game: Some(selected item).
        overlay: Option<usize>,
        speed: u32,
        /// The game's menu-key counter last seen (F10 in a hooked game opens the menu).
        menu_seen: u32,
        checked: Instant,
        /// The game's window on Hyprland while the menu is over it (hypr.rs).
        wm: Option<hypr::GameWindow>,
        /// Frames until the menu's window is brought to the front (once it's on screen).
        raise_in: u8,
    },
    Bank(Box<bank_ui::BankView>),
    Add(Box<add_ui::AddView>),
    Settings(Box<settings_ui::SettingsView>),
    Controls(Box<controls_ui::ControlsView>),
    Saves(Box<saves_ui::SavesView>),
    Route(Box<route_ui::RouteView>),
}

/// Hit list id for the notice's link button.
const NOTICE_LINK: u8 = 24;

struct App {
    gfx: Gfx,
    lib: Library,
    stats: Stats,
    arts: Vec<Art>,
    sel: usize,
    prev_sel: usize,
    fade: f32,
    zoom: Vec<f32>,
    /// Console shelves: (heading, game indices), in shelf order.
    rows: Vec<(&'static str, Vec<usize>)>,
    row: usize,
    /// Selected column in each shelf (each shelf remembers its own place).
    cols: Vec<usize>,
    row_scroll: f32,
    col_scroll: Vec<f32>,
    toast: Option<(String, Instant)>,
    /// A longer message that stays on screen until dismissed (A / B / Esc).
    notice: Option<String>,
    /// A web page the notice offers as a tappable button (url, text to copy too).
    notice_link: Option<(String, String)>,
    /// Asking an older install whether to move its files into ~/Games/Lantern.
    folder_ask: bool,
    quit_confirm: bool,
    /// Artwork changed while playing; reload when back in the library.
    art_dirty: bool,
    /// Google Drive save sync running in the background.
    drive_rx: Option<std::sync::mpsc::Receiver<gdrive::Msg>>,
    /// The pop-up on the selected game (A / click): Play, Save, Misc, Manage.
    game_menu: Option<game_menu::GameMenu>,
    /// Where the selected card was drawn (x, y, w, h), for placing that pop-up.
    sel_card: (f32, f32, f32, f32),
    /// On-screen keyboard, shown while a Lantern text box is being typed in.
    osk: osk::Osk,
}

impl App {
    fn build_rows(&mut self) {
        // Shelves by kind; inside each, by console (newest first) then title A–Z.
        let mut rows: Vec<(u8, &'static str, Vec<usize>)> = Vec::new();
        for (i, g) in self.lib.games.iter().enumerate() {
            let (order, name) = match game_kind(g) {
                "official" => (0, "Official Games"),
                "hack" => (1, "ROM Hacks"),
                _ => (2, "Fan Games"),
            };
            match rows.iter_mut().find(|r| r.0 == order) {
                Some(r) => r.2.push(i),
                None => rows.push((order, name, vec![i])),
            }
        }
        rows.sort_by_key(|r| r.0);
        let games = &self.lib.games;
        let sort_title = |t: &str| t.trim_start_matches("Pokémon ").trim_start_matches("Pokemon ").to_lowercase();
        for r in &mut rows {
            r.2.sort_by(|&a, &b| {
                shelf(&games[a].system)
                    .0
                    .cmp(&shelf(&games[b].system).0)
                    .then_with(|| sort_title(&games[a].title).cmp(&sort_title(&games[b].title)))
            });
        }
        self.rows = rows.into_iter().map(|r| (r.1, r.2)).collect();
        self.cols = vec![0; self.rows.len()];
        self.col_scroll = vec![0.0; self.rows.len()];
        self.row = 0;
        self.sync_sel();
        self.prev_sel = self.sel;
        self.fade = 1.0;
    }

    /// Point the cursor at game `i` and jump the scroll there.
    fn select_game(&mut self, i: usize) {
        for (r, (_, games)) in self.rows.iter().enumerate() {
            if let Some(c) = games.iter().position(|&g| g == i) {
                self.row = r;
                self.cols[r] = c;
                self.col_scroll[r] = c as f32;
                self.row_scroll = r as f32;
            }
        }
        self.sync_sel();
        self.prev_sel = self.sel;
        self.fade = 1.0;
    }

    fn sync_sel(&mut self) {
        if let Some((_, games)) = self.rows.get(self.row) {
            let new = games[self.cols[self.row].min(games.len() - 1)];
            if new != self.sel {
                self.prev_sel = self.sel;
                self.sel = new;
                self.fade = 0.0;
                self.quit_confirm = false;
            }
        }
    }

    /// Re-reads library.toml and art.toml (after Add Game / artwork changes).
    fn reload(&mut self, select: Option<&str>) {
        let _s = diag::step("reloading the library");
        match Library::load() {
            Ok(mut lib) => {
                let fetched = art::load_art_file();
                for g in &mut lib.games {
                    if let Some(a) = fetched.get(&g.title) {
                        g.cover = g.cover.take().or_else(|| a.cover.clone());
                        g.hero = g.hero.take().or_else(|| a.hero.clone());
                        g.logo = g.logo.take().or_else(|| a.logo.clone());
                    }
                }
                self.lib = lib;
            }
            Err(e) => {
                self.toast(format!("Couldn't reload the library: {e}"));
                return;
            }
        }
        for a in self.arts.drain(..) {
            for t in [a.card, a.backdrop, a.hero, a.logo].into_iter().flatten() {
                drop(t);
            }
        }
        self.arts = load_arts(&self.gfx, &self.lib.games);
        self.zoom.clear();
        self.build_rows();
        let target = select
            .and_then(|t| self.lib.games.iter().position(|g| g.title == t))
            .or_else(|| self.lib.games.iter().position(|g| Some(g.title.as_str()) == select));
        if let Some(i) = target {
            self.select_game(i);
        } else if self.sel >= self.lib.games.len() && !self.lib.games.is_empty() {
            // The selected game was removed.
            self.select_game(self.lib.games.len() - 1);
        }
    }

    fn profile_of(&self, g: &Game) -> String {
        profiles::current(g)
    }

    fn cycle_profile(&mut self, forward: bool) {
        let Some(g) = self.lib.games.get(self.sel).cloned() else { return };
        if !profiles::supported(&g) {
            return;
        }
        let list = profiles::list(&g);
        if list.len() < 2 {
            self.toast("This game has one save. Make more in Saves (View button / V)");
            return;
        }
        let cur = self.profile_of(&g);
        let i = list.iter().position(|p| *p == cur).unwrap_or(0);
        let n = list.len();
        let j = if forward { (i + 1) % n } else { (i + n - 1) % n };
        if let Err(e) = profiles::set_current(&g, &list[j]) {
            self.toast(e);
        }
    }

    /// Mouse click on a card: select it without jumping the scroll.
    fn click_game(&mut self, i: usize) {
        for (r, (_, games)) in self.rows.iter().enumerate() {
            if let Some(c) = games.iter().position(|&g| g == i) {
                self.row = r;
                self.cols[r] = c;
            }
        }
        self.sync_sel();
    }

    fn navigate(&mut self, nav: Nav) {
        if self.rows.is_empty() {
            return;
        }
        let len = self.rows[self.row].1.len();
        match nav {
            Nav::Left if self.cols[self.row] > 0 => self.cols[self.row] -= 1,
            Nav::Right if self.cols[self.row] + 1 < len => self.cols[self.row] += 1,
            Nav::Up if self.row > 0 => self.row -= 1,
            Nav::Down if self.row + 1 < self.rows.len() => self.row += 1,
            _ => return,
        }
        self.sync_sel();
    }

    fn toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    fn draw_notice(&mut self) {
        let Some(msg) = self.notice.clone() else {
            self.notice_link = None;
            return;
        };
        let lw = self.gfx.lw();
        self.gfx.fill_screen(rgba(0, 0, 0, 170));
        let w = 1100.0f32.min(lw - 160.0);
        let lines: Vec<String> = msg.split('\n').flat_map(|p| wrap(&mut self.gfx, p, 22.0, w - 80.0)).collect();
        let h = lines.len() as f32 * 32.0 + 150.0;
        let (x, y) = ((lw - w) / 2.0, (1080.0 - h) / 2.0);
        rounded_rect(&mut self.gfx, x, y, w, h, 22.0, settings::with_alpha(settings::theme().panel, 250));
        for (i, l) in lines.iter().enumerate() {
            self.gfx.text(l, 22.0, false, x + 40.0, y + 40.0 + i as f32 * 32.0, rgba(255, 255, 255, 225), Align::Left);
        }
        if let Some((url, _)) = &self.notice_link {
            // A big button a finger can hit (touch arrives as a click): opens the page.
            let label = format!("Open {}  ↗", url.trim_start_matches("https://").trim_start_matches("www."));
            let bw = self.gfx.measure(&label, 22.0, true).0 + 64.0;
            let (bx, by, bh) = (x + 40.0, y + h - 76.0, 56.0);
            rounded_rect(&mut self.gfx, bx, by, bw, bh, 16.0, settings::with_alpha(settings::theme().accent, 255));
            self.gfx.text(&label, 22.0, true, bx + bw / 2.0, by + 15.0, rgba(255, 255, 255, 255), Align::Center);
            self.gfx.hit(bx, by, bw, bh, Hit::Item(NOTICE_LINK, 0));
        }
        self.gfx.text("Press A to close", 20.0, true, x + w - 40.0, y + h - 56.0, settings::with_alpha(settings::theme().accent, 255), Align::Right);
    }

    /// The one-time question for older installs: move into ~/Games/Lantern or keep as is.
    fn draw_folder_ask(&mut self) {
        if !self.folder_ask {
            return;
        }
        let msg = "Keep Lantern's files in their own folder?\n\n\
            This version keeps everything Lantern uses (ROMs, fan games, patches, gifts, its game art, console files and imports) together in ~/Games/Lantern, apart from your other games. Yours are still loose in ~/Games.\n\n\
            Moving renames the folders (nothing is copied or deleted), updates your library and Steam shortcuts to match, and backs up library.toml first. Saves, play time and settings aren't touched.\n\n\
            Keep them as they are and Lantern carries on exactly as before. You can move them any time from Settings → Lantern folder.";
        let lw = self.gfx.lw();
        self.gfx.fill_screen(rgba(0, 0, 0, 170));
        let w = 1100.0f32.min(lw - 160.0);
        let lines: Vec<String> = msg
            .split('\n')
            .flat_map(|p| if p.is_empty() { vec![String::new()] } else { wrap(&mut self.gfx, p, 22.0, w - 80.0) })
            .collect();
        let h = lines.len() as f32 * 32.0 + 80.0;
        let (x, y) = ((lw - w) / 2.0, (1080.0 - h) / 2.0);
        rounded_rect(&mut self.gfx, x, y, w, h, 22.0, settings::with_alpha(settings::theme().panel, 250));
        for (i, l) in lines.iter().enumerate() {
            self.gfx.text(l, if i == 0 { 26.0 } else { 22.0 }, i == 0, x + 40.0, y + 40.0 + i as f32 * 32.0, rgba(255, 255, 255, 225), Align::Left);
        }
        let xbox = controls::by_letter(&self.lib.button_layout, controls::pad_family());
        self.gfx.fill(0.0, 998.0, lw, 82.0, settings::with_alpha(settings::theme().shade, 245));
        hints(&mut self.gfx, &[("A", "Move them"), ("B", "Keep as they are"), ("Esc", "Ask me later")], xbox);
    }

    fn draw_toast(&mut self) {
        let Some((msg, at)) = &self.toast else { return };
        let age = at.elapsed().as_secs_f32();
        if age > 3.0 {
            self.toast = None;
            return;
        }
        let a = ((3.0 - age) * 4.0).clamp(0.0, 1.0);
        let msg = msg.clone();
        let (tw, _) = self.gfx.measure(&msg, 26.0, true);
        let cx = self.gfx.lw() / 2.0;
        self.gfx.pill(cx - tw / 2.0 - 32.0, 60.0, tw + 64.0, 60.0, rgba(255, 255, 255, (a * 240.0) as u8));
        self.gfx.text(&msg, 26.0, true, cx, 70.0, rgba(12, 14, 20, (a * 255.0) as u8), Align::Center);
    }

    fn draw_library(&mut self, dt: f32) {
        let n = self.lib.games.len();
        let gfx = &mut self.gfx;
        let lw = gfx.lw();
        gfx.canvas.set_draw_color(settings::theme().bg);
        gfx.canvas.clear();

        self.fade = (self.fade + dt * 4.0).min(1.0);
        let ease = |v: &mut f32, target: f32, speed: f32| *v += (target - *v) * (1.0 - (-dt * speed).exp());
        ease(&mut self.row_scroll, self.row as f32, 12.0);
        for (r, c) in self.cols.iter().enumerate() {
            ease(&mut self.col_scroll[r], *c as f32, 14.0);
        }

        // Backdrop, crossfading from the previous selection.
        let layers = [(self.prev_sel, 1.0 - self.fade), (self.sel, self.fade)];
        for (i, a) in layers {
            if a <= 0.01 || i >= n {
                continue;
            }
            let art = &mut self.arts[i];
            let al = (a * 255.0) as u8;
            if let Some(t) = &mut art.backdrop {
                { let (sx, sy, sw, sh) = gfx.screen(); gfx.image_cover(t, sx, sy, sw, sh, al); }
            }
            if let Some(t) = &mut art.hero {
                let q = t.query();
                let h = lw * q.height as f32 / q.width as f32;
                t.set_alpha_mod(al);
                let _ = gfx.canvas.copy(t, None, gfx.r(0.0, 0.0, lw, h));
            }
        }
        { let (_, sy, _, sh) = gfx.screen(); gfx.grad_h(0.0, sy, lw * 0.7, sh, settings::theme().shade, 225, 0); }
        gfx.grad_v(0.0, 300.0, lw, 300.0, settings::theme().shade, 0, 235);
        gfx.fill(0.0, 590.0, lw, 490.0, settings::with_alpha(settings::theme().shade, 235));
        if settings::light().is_some() {
            // Light palettes: wash the top too, so the clock reads over dark artwork.
            gfx.grad_v(0.0, 0.0, lw, 260.0, settings::theme().shade, 215, 0);
        }
        deco::ambient(gfx);

        // Top bar.
        gfx.text("L A N T E R N", 20.0, true, MARGIN, 58.0, rgba(255, 255, 255, 170), Align::Left);
        let clock = chrono::Local::now().format("%-I:%M %p").to_string();
        gfx.text(&clock, 24.0, true, lw - MARGIN, 54.0, WHITE, Align::Right);
        if let Some(badge) = update::badge() {
            let (cw, _) = gfx.measure(&clock, 24.0, true);
            let (bw, _) = gfx.measure(&badge, 17.0, true);
            let x = lw - MARGIN - cw - 28.0 - bw - 36.0;
            gfx.pill(x, 52.0, bw + 36.0, 34.0, settings::with_alpha(settings::theme().accent, 230));
            gfx.text(&badge, 17.0, true, x + 18.0, 57.0, WHITE, Align::Left);
        }
        // Beside the clock: the Bank and Settings.
        {
            let (cw, _) = gfx.measure(&clock, 24.0, true);
            let badge_w = update::badge().map(|b| gfx.measure(&b, 17.0, true).0 + 64.0).unwrap_or(0.0);
            let xb = controls::by_letter(&self.lib.button_layout, controls::pad_family());
            let right = lw - MARGIN - cw - 44.0 - badge_w;
            let items = [("Y", "Bank", None), ("Start", "Settings", None)];
            let w: f32 = items.iter().map(|(b, l, _)| button_chip_width(gfx, b, l, 20.0, xb)).sum::<f32>() + 28.0 * (items.len() - 1) as f32;
            gfx.pill(right - w - 18.0, 42.0, w + 36.0, 46.0, rgba(0, 0, 0, 130));
            button_row_right(gfx, &items, right, 50.0, 20.0, xb);
        }

        if n == 0 {
            // A new library: say how to add a game, and show the buttons that do it.
            let xbox = controls::by_letter(&self.lib.button_layout, controls::pad_family());
            gfx.text("No Games Yet", 60.0, true, MARGIN, 300.0, WHITE, Align::Left);
            let lines = [
                "Add Game picks a ROM, zip / 7z / rar, patch, 3DS package or fan-game folder you own.".to_string(),
                format!("Or put games in {}/ROMs: they show up the next time Lantern starts.", crate::config::games_dir_label()),
            ];
            for (i, l) in lines.iter().enumerate() {
                gfx.text(l, 26.0, false, MARGIN, 390.0 + i as f32 * 40.0, rgba(255, 255, 255, 190), Align::Left);
            }
            let y = 500.0;
            button_chip(gfx, "X", "Add Game", MARGIN, y, 26.0, xbox, Some(Hit::Key(Keycode::N)));
            if self.quit_confirm {
                hints(gfx, &[("A", "Quit Lantern"), ("B", "Stay")], xbox);
            } else {
                hints(gfx, &[("X", "Add game"), ("View", "Saves"), ("Esc", "Quit")], xbox);
            }
            return;
        }

        // Title block for the selected game.
        let g = &self.lib.games[self.sel];
        let slide = (1.0 - self.fade) * 24.0;
        let ta = (self.fade * 255.0) as u8;
        let bottom = 338.0;
        let title_w = if let Some(logo) = &mut self.arts[self.sel].logo {
            gfx.image_fit(logo, MARGIN + slide, 110.0, 560.0, 200.0, ta);
            560.0
        } else {
            let lines = wrap(gfx, &g.title, 64.0, 1000.0);
            let lh = 76.0;
            let top = 316.0 - lines.len() as f32 * lh;
            let mut tw: f32 = 0.0;
            for (i, l) in lines.iter().enumerate() {
                tw = tw.max(gfx.text(l, 64.0, true, MARGIN + slide, top + i as f32 * lh, rgba(255, 255, 255, ta), Align::Left));
            }
            tw
        };
        // The theme's flourish under the title (it regrows when the game changes).
        deco::underline(gfx, MARGIN + slide, 326.0, title_w);
        let label = system_label(&g.system);
        let (bw, _) = gfx.measure(label, 17.0, true);
        let ac = accent(&g.system);
        gfx.pill(MARGIN + slide, bottom, bw + 36.0, 34.0, rgba(ac.r, ac.g, ac.b, ta));
        gfx.text(label, 17.0, true, MARGIN + 18.0 + slide, bottom + 5.0, rgba(255, 255, 255, ta), Align::Left);
        let key = g.title.clone();
        let info = match self.stats.games.get(&key) {
            Some(st) if st.seconds > 0 => {
                format!("{}  ·  Last played {}", fmt_dur(st.seconds), fmt_ago(st.last_played))
            }
            _ => "Not played yet".into(),
        };
        let info = match &g.subtitle {
            Some(s) => format!("{s}  ·  {info}"),
            None => info,
        };
        let info = if gamedirs::offline(&expand(&g.path)) { format!("SD card not inserted  ·  {info}") } else { info };
        gfx.text(&info, 24.0, false, MARGIN + bw + 60.0 + slide, bottom + 2.0, rgba(255, 255, 255, (ta as f32 * 0.8) as u8), Align::Left);
        let g = self.lib.games[self.sel].clone();
        if profiles::supported(&g) {
            let list = profiles::list(&g);
            if list.len() > 1 {
                let cur = profiles::current(&g);
                let fav = profiles::favorite(&g);
                let pos = list.iter().position(|p| *p == cur).unwrap_or(0) + 1;
                let label = format!("Save: {}{}   ·   {} of {}   ·   LB / RB to switch", if cur == fav { "★ " } else { "" }, profiles::label(&g, &cur), pos, list.len());
                let w = gfx.text(&label, 20.0, true, MARGIN + slide, bottom + 44.0, rgba(255, 255, 255, ta), Align::Left);
                gfx.hit(MARGIN + slide - 6.0, bottom + 38.0, w + 12.0, 34.0, Hit::Key(Keycode::RightBracket));
            }
        }

        // Console shelves, stacked; the focused one sits at ROW_TOP.
        self.zoom.resize(n, 1.0);
        for (r, (name, games)) in self.rows.iter().enumerate() {
            let rel = r as f32 - self.row_scroll;
            let y = ROW_TOP + rel * ROW_PITCH;
            if y > 1080.0 || y < ROW_TOP - ROW_PITCH {
                continue;
            }
            // Shelves scrolling up past the top fade out; the focused one is brightest.
            let row_alpha = if rel < 0.0 { (1.0 + rel * 1.6).max(0.0) } else { 1.0 };
            let focus = r == self.row;
            let dim = if focus { 1.0 } else { 0.5 };
            let ha = (row_alpha * if focus { 255.0 } else { 150.0 }) as u8;
            let heading = name.to_uppercase();
            let hw = gfx.text(&heading, 22.0, true, MARGIN, y, rgba(255, 255, 255, ha), Align::Left);
            gfx.text(&games.len().to_string(), 22.0, false, MARGIN + hw + 14.0, y, rgba(255, 255, 255, ha / 2), Align::Left);
            let y0 = y + 48.0;
            for (c, &i) in games.iter().enumerate() {
                let x = MARGIN + (c as f32 - self.col_scroll[r]) * (CARD_W + CARD_GAP);
                if x > lw + 50.0 || x + CARD_W < -400.0 {
                    continue;
                }
                let target = if i == self.sel && focus { 1.1 } else { 1.0 };
                self.zoom[i] += (target - self.zoom[i]) * (1.0 - (-dt * 16.0).exp());
                let z = self.zoom[i];
                let (w, h) = (CARD_W * z, CARD_H * z);
                let (cx, cy) = (x, y0 + (CARD_H - h) / 2.0);
                // Cards scrolled off to the left fade out.
                let left = self.col_scroll[r] - c as f32;
                let fade_left = if left > 0.5 { (1.0 - (left - 0.5)).max(0.0) } else { 1.0 };
                let a = (fade_left * row_alpha * dim * 255.0) as u8;
                if a == 0 {
                    continue;
                }
                gfx.hit(cx, cy, w, h, Hit::Card(i));
                deco::card(i, cx, cy, w, h);
                if i == self.sel && focus {
                    self.sel_card = (cx, cy, w, h);
                    let pad = 5.0;
                    if skin::current() == skin::Skin::Glass {
                        // Glass: a bright rounded rim round the card, nothing behind it.
                        gfx.rounded_outline(cx - pad, cy - pad, w + pad * 2.0, h + pad * 2.0, 17.0, 2.5, rgba(255, 255, 255, (a as f32 * 0.9) as u8));
                    } else {
                        rounded_rect(gfx, cx - pad, cy - pad, w + pad * 2.0, h + pad * 2.0, 17.0, rgba(255, 255, 255, (a as f32 * 0.92) as u8));
                    }
                }
                let game = &self.lib.games[i];
                let ball_ink = self.arts[i].ball_ink;
                match &mut self.arts[i].card {
                    Some(t) => {
                        t.set_alpha_mod(a);
                        let _ = gfx.canvas.copy(t, None, gfx.r(cx, cy, w, h));
                        if i == self.sel && focus {
                            deco::selection(gfx, cx, cy, w, h, 12.0);
                        }
                        if let Some(ink) = ball_ink {
                            // The title on the ball's lower half, under the button.
                            let lines = wrap(gfx, &game.title, 22.0 * z, w - 28.0);
                            let n = lines.len().min(3);
                            let top = cy + h * 0.78 - n as f32 * 14.0 * z;
                            for (li, l) in lines.iter().take(3).enumerate() {
                                gfx.text(l, 22.0 * z, true, cx + w / 2.0, top + li as f32 * 28.0 * z, rgba(ink.r, ink.g, ink.b, a), Align::Center);
                            }
                        }
                    }
                    None => {
                        if i == self.sel && focus {
                            deco::selection(gfx, cx, cy, w, h, 12.0);
                        }
                        let c = accent(&game.system);
                        rounded_rect(gfx, cx, cy, w, h, 12.0, rgba(c.r / 2, c.g / 2, c.b / 2, a));
                        gfx.grad_v(cx, cy, w, h, rgba(c.r, c.g, c.b, a), 255, 40);
                        let lines = wrap(gfx, &game.title, 25.0 * z, w - 32.0);
                        for (li, l) in lines.iter().enumerate() {
                            gfx.text(l, 25.0 * z, true, cx + 16.0, cy + 20.0 + li as f32 * 32.0 * z, rgba(255, 255, 255, a), Align::Left);
                        }
                    }
                }
            }
        }
        // Keep the hint bar readable over shelves underneath.
        gfx.grad_v(0.0, 880.0, lw, 120.0, settings::theme().shade, 0, 245);
        gfx.fill(0.0, 998.0, lw, 82.0, settings::with_alpha(settings::theme().shade, 245));

        let xbox = controls::by_letter(&self.lib.button_layout, controls::pad_family());
        if let Some(m) = &mut self.game_menu {
            gfx.fill_screen(rgba(0, 0, 0, 110));
            let (x, y, w, _) = self.sel_card;
            m.popup.x = x + w + 18.0;
            m.popup.y = y;
            m.popup.draw(gfx);
            hints(gfx, &[("A", "Choose"), ("B", "Back")], xbox);
        } else if self.quit_confirm {
            hints(gfx, &[("A", "Quit Lantern"), ("B", "Stay")], xbox);
        } else {
            hints(gfx, &[("A", "Options"), ("X", "Add game"), ("View", "Saves"), ("Esc", "Quit")], xbox);
        }
    }

    fn launch(&mut self, audio: &sdl2::AudioSubsystem) -> Option<Mode> {
        let idx = self.sel;
        let game = self.lib.games.get(idx)?.clone();
        match game.system.as_str() {
            "wine" | "native" => {
                let path = expand(&game.path);
                if !path.exists() {
                    self.toast(format!("Missing: {}", path.display()));
                    return None;
                }
                let path = pchook::launch_exe(&game);
                let dir = path.parent().map(Path::to_path_buf).unwrap_or_else(|| ".".into());
                // Windows runs .exe games directly; elsewhere they go through Wine.
                let mut cmd = if game.system == "wine" && !cfg!(windows) {
                    let prefix = expand(game.prefix.as_deref().unwrap_or(&self.lib.wine_prefix));
                    if !prefix.join("drive_c").exists() {
                        self.toast(format!("Wine prefix not found: {}", prefix.display()));
                        return None;
                    }
                    // Launchers (Unreal's bootstrap exe, for one) can exit while the real game
                    // keeps running, so wait for every process in the prefix to finish.
                    let mut c = Command::new("sh");
                    c.arg("-c")
                        .arg("wine \"$1\"; wineserver -w")
                        .arg("lantern-wine")
                        .arg(&path)
                        .env("WINEDEBUG", "-all")
                        .env("WINEPREFIX", &prefix);
                    c
                } else {
                    Command::new(&path)
                };
                cmd.current_dir(dir);
                if GLTHREAD_OFF_BY_US.load(std::sync::atomic::Ordering::Relaxed) {
                    cmd.env_remove("mesa_glthread");
                }
                // RPG Maker / Essentials games on mkxp-z get Lantern's hook (speed, pause, routes).
                let mut hooked = false;
                if pchook::supported(&game) {
                    match pchook::install(&game) {
                        Ok(live) => {
                            cmd.env("LANTERN_LIVE", live);
                            hooked = true;
                        }
                        Err(e) => eprintln!("lantern: no hook for {}: {e}", game.title),
                    }
                }
                match cmd.spawn() {
                    Ok(child) => {
                        self.gfx.canvas.window_mut().hide();
                        Some(Mode::External { child, idx, started: Instant::now(), hooked, overlay: None, speed: 1, menu_seen: 0, checked: Instant::now(), wm: None, raise_in: 0 })
                    }
                    Err(e) => {
                        self.toast(format!("Could not start {}: {e}", game.title));
                        None
                    }
                }
            }
            _ => match Session::start(&game, idx, &self.lib, audio, self.gfx.canvas.window(), &self.profile_of(&game)) {
                Ok(s) => {
                    if let Some(from) = s.imported_from {
                        self.toast(format!("Continuing your save from {from}"));
                    }
                    Some(Mode::Playing(Box::new(s)))
                }
                Err(e) => {
                    eprintln!("lantern: {e}");
                    if e.len() > 90 {
                        self.notice = Some(e);
                    } else {
                        self.toast(e);
                    }
                    None
                }
            },
        }
    }
}

/// The controller's name for a hint's button ("A" = confirm, "B" = back, "X" / "Y" the
/// left / top face buttons), or the hint as written when no controller is connected.
/// Is a Lantern text box being typed in (the on-screen keyboard is up)?
fn typing(mode: &Mode) -> bool {
    match mode {
        Mode::Add(v) => v.typing,
        Mode::Bank(v) => v.typing || v.dex.as_ref().is_some_and(|d| d.typing),
        Mode::Settings(v) => v.typing,
        Mode::Saves(v) => v.typing,
        _ => false,
    }
}

/// Gives a typed character or key to the text box being typed in.
fn feed_text(mode: &mut Mode, ev: &Event) {
    match mode {
        Mode::Add(v) => {
            v.text_event(ev);
        }
        Mode::Bank(v) => match v.dex.as_mut() {
            Some(d) => {
                d.text_event(ev);
            }
            None => {
                v.text_event(ev);
            }
        },
        Mode::Settings(v) => {
            v.text_event(ev);
        }
        Mode::Saves(v) => {
            v.text_event(ev);
        }
        _ => {}
    }
}

/// The physical pad button a hint names (hints use Xbox names).
fn hint_pad(btn: &str, xbox: bool) -> Option<controls::PadB> {
    use controls::PadB;
    if controls::hint_keys() {
        return None;
    }
    Some(match btn {
        "A" => if xbox { PadB::South } else { PadB::East },
        "B" => if xbox { PadB::East } else { PadB::South },
        "X" => PadB::West,
        "Y" => PadB::North,
        "View" => PadB::Back,
        "Start" => PadB::Start,
        "Guide" => PadB::Guide,
        // Esc's job (quit, leave, back out) is the Guide button on a controller (or
        // View + Menu); with only a keyboard it stays the Esc key.
        "Esc" if controls::pad_name().is_some() => PadB::Guide,
        "LB" => PadB::LB,
        "RB" => PadB::RB,
        "LT" => PadB::LT,
        "RT" => PadB::RT,
        _ => return None,
    })
}

/// The keyboard key that does a hint's button (`nav_from_event`).
fn hint_keycap(btn: &str) -> &str {
    match btn {
        "A" => "Enter",
        "B" => "Backspace",
        "X" => "N",
        "Y" => "P",
        "Start" => "S",
        "View" => "V",
        "Guide" | "Menu" => "Esc",
        "LB" => "[",
        "RB" => "]",
        "LT" => "PgUp",
        "RT" => "PgDn",
        "R3" => "H",
        b => b,
    }
}

fn hint_label(btn: &str, xbox: bool) -> String {
    if controls::hint_keys() {
        return hint_keycap(btn).to_string();
    }
    hint_pad(btn, xbox).map(|b| b.label(controls::pad_family()).to_string()).unwrap_or_else(|| btn.to_string())
}

/// What a hint's button is, for the shape of its chip (like the controls themselves).
#[derive(Clone, Copy, PartialEq)]
enum ButtonKind {
    /// A, B, X, Y (or the PlayStation shapes): round.
    Face,
    /// LB / RB, L / R, L1 / R1: a rounded bar.
    Bumper,
    /// LT / RT, ZL / ZR, L2 / R2: rounded on top, flatter below.
    Trigger,
    /// A button shown as an icon: Menu, View, + / −, Share, Home, Guide, the d-pad.
    Icon(deco::PadIcon),
    /// A keyboard key (Esc, Enter…): a keycap.
    Key,
}

fn button_kind(btn: &str, xbox: bool) -> ButtonKind {
    use controls::{Family, PadB};
    use deco::PadIcon;
    let arrow = |c: char| match c {
        '▲' => 1u8,
        '▼' => 2,
        '◀' => 4,
        '▶' => 8,
        _ => 0,
    };
    if controls::hint_keys() {
        return ButtonKind::Key;
    }
    if !btn.is_empty() && btn.chars().all(|c| arrow(c) != 0 || c == ' ') {
        return ButtonKind::Icon(PadIcon::Dpad(btn.chars().fold(0, |m, c| m | arrow(c))));
    }
    // Stick clicks: round, like the stick.
    if matches!(btn, "L3" | "R3") {
        return ButtonKind::Face;
    }
    let fam = if controls::pad_name().is_some() { controls::pad_family() } else { Family::Xbox };
    match hint_pad(btn, xbox) {
        Some(PadB::South | PadB::East | PadB::West | PadB::North) => ButtonKind::Face,
        Some(PadB::LB | PadB::RB) => ButtonKind::Bumper,
        Some(PadB::LT | PadB::RT) => ButtonKind::Trigger,
        Some(PadB::Back) => ButtonKind::Icon(match fam {
            Family::Nintendo => PadIcon::Minus,
            Family::PlayStation => PadIcon::Share,
            _ => PadIcon::View,
        }),
        Some(PadB::Start) => ButtonKind::Icon(if fam == Family::Nintendo { PadIcon::Plus } else { PadIcon::Menu }),
        Some(PadB::Guide) => match fam {
            Family::Nintendo => ButtonKind::Icon(PadIcon::Home),
            // "PS" in a round button.
            Family::PlayStation => ButtonKind::Face,
            // Steam keeps the Deck's own button: Lantern takes both stick clicks.
            Family::SteamDeck => ButtonKind::Bumper,
            Family::Xbox => ButtonKind::Icon(PadIcon::Guide),
        },
        _ => ButtonKind::Key,
    }
}

/// A hint's button chip width at height `ph`.
pub fn button_w(gfx: &mut Gfx, btn: &str, ph: f32, xbox: bool) -> f32 {
    let text = || chip_face(btn, xbox).0;
    match button_kind(btn, xbox) {
        ButtonKind::Face | ButtonKind::Icon(_) => ph,
        ButtonKind::Bumper | ButtonKind::Trigger => (gfx.measure(&text(), ph * 0.53, true).0 + ph * 0.75).max(ph * 1.45),
        ButtonKind::Key => (gfx.measure(&text(), ph * 0.53, true).0 + ph * 0.6).max(ph),
    }
}

/// Draws a hint's button at (x, y), `ph` tall, shaped like the control it names: face
/// buttons round, bumpers as bars, triggers rounded on top, Menu / View / + / − /
/// Share / Home as icons, arrows as a d-pad, keyboard keys as keycaps; a themed chip
/// shape (leaves, flames…) replaces the outline. Returns its width.
pub fn draw_button(gfx: &mut Gfx, btn: &str, x: f32, y: f32, ph: f32, xbox: bool) -> f32 {
    let (shown, fill, ink) = chip_face(btn, xbox);
    let kind = button_kind(btn, xbox);
    let pw = button_w(gfx, btn, ph, xbox);
    draw_chip(gfx, &shown, fill, ink, kind, x, y, pw, ph);
    pw
}

/// A keyboard key's keycap width at height `ph` (always the key, even with a pad in).
pub fn keycap_w(gfx: &mut Gfx, key: &str, ph: f32) -> f32 {
    (gfx.measure(key, ph * 0.53, true).0 + ph * 0.6).max(ph)
}

/// Draws a keyboard key as a keycap, like the hints draw keys, whatever pad is
/// connected (the Guide page names keys and pad buttons side by side). Returns its width.
pub fn draw_keycap(gfx: &mut Gfx, key: &str, x: f32, y: f32, ph: f32) -> f32 {
    let (fill, ink) = plain_chip_colors();
    let pw = keycap_w(gfx, key, ph);
    draw_chip(gfx, key, fill, ink, ButtonKind::Key, x, y, pw, ph);
    pw
}

#[allow(clippy::too_many_arguments)]
fn draw_chip(gfx: &mut Gfx, shown: &str, fill: Color, ink: Color, kind: ButtonKind, x: f32, y: f32, pw: f32, ph: f32) {
    if !deco::chip(gfx, x, y, pw, ph, fill) {
        match kind {
            ButtonKind::Face | ButtonKind::Icon(_) => gfx.pill(x, y, pw, ph, fill),
            ButtonKind::Bumper => gfx.rounded(x, y, pw, ph, ph * 0.3, fill),
            ButtonKind::Trigger => {
                // Rounded on top, nearly square below (chip fills are opaque, so the
                // two shapes overlap without a seam).
                gfx.rounded(x, y, pw, ph, ph * 0.46, fill);
                gfx.rounded(x, y + ph * 0.5, pw, ph * 0.5, ph * 0.14, fill);
            }
            ButtonKind::Key => {
                // A keycap: a darker lip below the face.
                let lip = rgba((fill.r as f32 * 0.72) as u8, (fill.g as f32 * 0.72) as u8, (fill.b as f32 * 0.72) as u8, fill.a);
                gfx.rounded(x, y + ph * 0.12, pw, ph * 0.88, ph * 0.22, lip);
                gfx.rounded(x, y, pw, ph * 0.86, ph * 0.22, fill);
            }
        }
    }
    let (cx, cy) = (x + pw / 2.0, y + ph / 2.0 + deco::chip_bob(x));
    let cy = if kind == ButtonKind::Key { cy - ph * 0.05 } else { cy };
    match kind {
        ButtonKind::Icon(icon) if deco::pad_icon(gfx, icon, cx, cy, ph * 0.6, ink) => {}
        _ => gfx.text_centered(shown, ph * 0.53 * glyph_scale(shown), true, cx, cy, ink),
    }
}

/// The fill and ink of a chip that isn't a coloured face button (Settings → Button Chips).
fn plain_chip_colors() -> (Color, Color) {
    match settings::get().chip_style.as_str() {
        "dark" => (rgba(62, 66, 78, 255), rgba(255, 255, 255, 255)),
        "black" => (rgba(0, 0, 0, 255), rgba(255, 255, 255, 255)),
        _ => (rgba(244, 245, 248, 255), rgba(12, 14, 20, 255)),
    }
}

/// PlayStation's symbols are small in the font; draw them larger.
pub fn glyph_scale(t: &str) -> f32 {
    match t {
        "×" => 1.9,
        "○" | "□" | "△" => 1.45,
        _ => 1.0,
    }
}

/// How a hint's button chip looks: (text, fill, ink). Face buttons take their pad's
/// colours (and PlayStation its symbols); everything else is a white chip.
pub fn chip_face(btn: &str, xbox: bool) -> (String, Color, Color) {
    use controls::{Family, PadB};
    let style = settings::get().chip_style;
    let (plain_fill, plain_ink) = plain_chip_colors();
    let plain = (hint_label(btn, xbox), plain_fill, plain_ink);
    let Some(b) = hint_pad(btn, xbox) else { return plain };
    // Without a controller the hints use Xbox letters, so use Xbox colours too.
    let fam = if controls::pad_name().is_some() { controls::pad_family() } else { Family::Xbox };
    // The Deck's Guide job is both stick clicks (Steam keeps its own button).
    if (fam, b) == (Family::SteamDeck, PadB::Guide) {
        return ("L3+R3".into(), plain.1, plain.2);
    }
    let Some((fill, ink)) = b.colors(fam) else { return plain };
    let (fill, ink) = match style.as_str() {
        "mono" | "dark" => (plain_fill, plain_ink),
        // Black chips, only the letter in the button's colour (the fill, unless the
        // fill is a dark PlayStation / Deck button whose symbol carries the colour).
        "black" => (plain_fill, if fill.r as u32 + fill.g as u32 + fill.b as u32 > 300 { fill } else { ink }),
        _ => (fill, ink),
    };
    let text = match (fam, b) {
        (Family::PlayStation, PadB::South) => "×".to_string(),
        (Family::PlayStation, PadB::East) => "○".to_string(),
        (Family::PlayStation, PadB::West) => "□".to_string(),
        (Family::PlayStation, PadB::North) => "△".to_string(),
        _ => plain.0,
    };
    (text, fill, ink)
}

fn rounded_rect(gfx: &mut Gfx, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color) {
    gfx.rounded(x, y, w, h, r, c);
}

fn wrap(gfx: &mut Gfx, text: &str, px: f32, max_w: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let trial = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if !cur.is_empty() && gfx.measure(&trial, px, true).0 > max_w {
            lines.push(std::mem::replace(&mut cur, word.to_string()));
        } else {
            cur = trial;
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

fn fmt_dur(s: u64) -> String {
    let (h, m) = (s / 3600, (s % 3600) / 60);
    if h > 0 {
        format!("{h}h {m}m played")
    } else {
        format!("{}m played", m.max(1))
    }
}

fn fmt_ago(ts: i64) -> String {
    let d = chrono::Local::now().timestamp() - ts;
    match d {
        d if d < 3600 => "just now".into(),
        d if d < 86400 => format!("{}h ago", d / 3600),
        d if d < 86400 * 2 => "yesterday".into(),
        d => format!("{} days ago", d / 86400),
    }
}

/// The screen, as logs name it.
fn mode_name(mode: &Mode) -> &'static str {
    match mode {
        Mode::Library => "library",
        Mode::Playing(_) => "playing",
        Mode::External { .. } => "external",
        Mode::Bank(v) if v.dex.is_some() => "pokedex",
        Mode::Bank(_) => "bank",
        Mode::Add(_) => "add",
        Mode::Settings(_) => "settings",
        Mode::Controls(_) => "controls",
        Mode::Saves(_) => "saves",
        Mode::Route(_) => "route",
    }
}

/// Lantern turned glthread off for itself (see `main`); PC games get Mesa's default back.
static GLTHREAD_OFF_BY_US: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn main() {
    // Mesa's threaded GL (glthread, on by default for AMD, so the Steam Deck) loses
    // track of the 3DS core's index buffer while Lantern switches between its own GL
    // context and the core's, then reads the indices from a bogus pointer and crashes
    // mid-game. Set before any thread starts and before any GL context exists.
    if std::env::var_os("mesa_glthread").is_none() {
        std::env::set_var("mesa_glthread", "false");
        GLTHREAD_OFF_BY_US.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if let Err(e) = run() {
        eprintln!("lantern: {e}");
        std::process::exit(1);
    }
}

/// `lantern --doctor`: checks every game, core, patch and save, and says what's wrong.
fn doctor(lib: &Library) -> Result<(), String> {
    let mut problems = 0;
    let reports = bank::scan(lib);
    println!("{:<26} {:<9} {:<38} {}", "GAME", "STATUS", "DETAILS", "BANK");
    for g in &lib.games {
        let path = expand(&g.path);
        let mut status = "ok";
        let mut details = String::new();
        if let (Some(b), Some(p)) = (&g.base, &g.patch) {
            if !expand(b).exists() || !expand(p).exists() {
                status = "PROBLEM";
                details = "clean ROM or patch file missing".into();
            } else if !path.exists() {
                details = "not built yet (Lantern builds it at startup)".into();
            }
        }
        if status == "ok" && details.is_empty() && !path.exists() {
            status = "PROBLEM";
            details = format!("file missing: {}", path.display());
        }
        if status == "ok" && details.is_empty() {
            if let Some(core) = lib.cores.get(&g.system).or_else(|| if g.system == "gb" { lib.cores.get("gbc") } else { None }) {
                if !expand(core).exists() {
                    status = "PROBLEM";
                    details = format!("{} core missing", system_label(&g.system));
                }
            }
        }
        if status == "ok" && details.is_empty() {
            details = format!("{} · {}", game_kind(g), system_label(&g.system).to_lowercase());
        }
        if status != "ok" {
            problems += 1;
        }
        let bank = reports
            .iter()
            .find(|r| r.title == g.title)
            .map(|r| {
                let dex = r.dex_max.map(|d| format!("dex ≤{d}")).unwrap_or_else(|| "dex ?".into());
                let save = if !r.mons.is_empty() {
                    format!("{} Pokémon{}", r.mons.len(), if r.writable { ", writable" } else { "" })
                } else {
                    r.note.clone().unwrap_or_default()
                };
                format!("{} · {dex} · {save}", r.engine)
            })
            .unwrap_or_default();
        println!("{:<26} {:<9} {:<38} {}", g.title.replace("Pokémon ", ""), status, details, bank);
    }
    println!("\n{} problem{}. Saves read above were backed up to {}.", problems, if problems == 1 { "" } else { "s" }, bank::backup_root().display());
    Ok(())
}

/// Builds ROM hacks whose output file doesn't exist yet (clean ROM + patch).
fn build_missing(lib: &Library, verbose: bool) -> Result<(), String> {
    for g in &lib.games {
        let (Some(base), Some(p)) = (&g.base, &g.patch) else { continue };
        let out = expand(&g.path);
        if out.exists() {
            if verbose {
                println!("{}: already built", g.title);
            }
            continue;
        }
        println!("{}: building from {} + {} ...", g.title, base, p);
        patch::build(&expand(base), &expand(p), &out, g.patch_checksum.unwrap_or(true))?;
        println!("{}: built {}", g.title, out.display());
    }
    Ok(())
}

/// Lantern's menu over a PC game.
fn pc_menu_items(hooked: bool) -> Vec<&'static str> {
    if hooked { vec!["Resume", "Speed", "Soft reset", "Quit game"] } else { vec!["Resume", "Quit game"] }
}

fn draw_pc_overlay(gfx: &mut Gfx, game: &Game, sel: usize, speed: u32, hooked: bool, st: Option<&pchook::LiveState>, xbox: bool) {
    let th = settings::theme();
    let lw = gfx.lw();
    gfx.canvas.set_draw_color(th.bg);
    gfx.canvas.clear();
    gfx.grad_v(0.0, 0.0, lw, 420.0, settings::with_alpha(th.accent, 255), 60, 0);
    // Over a game the theme stays in the background: decorations much fainter.
    deco::set_strength(0.35);
    deco::ambient(gfx);
    gfx.text(if hooked { "PAUSED" } else { "LANTERN" }, 22.0, true, MARGIN, 120.0, settings::with_alpha(th.accent, 255), Align::Left);
    let tw = gfx.text(&game.title, 52.0, true, MARGIN, 155.0, WHITE, Align::Left);
    deco::underline(gfx, MARGIN, 222.0, tw);
    for (i, item) in pc_menu_items(hooked).iter().enumerate() {
        let y = 290.0 + i as f32 * 62.0;
        let label = match *item {
            "Speed" => format!("Speed: {}", if speed <= 1 { "Normal".to_string() } else { format!("{speed}×") }),
            other => title_case(other),
        };
        if i == sel {
            let (tw, _) = gfx.measure(&label, 30.0, true);
            gfx.pill(MARGIN - 28.0, y - 8.0, tw + 56.0, 54.0, WHITE);
            gfx.text(&label, 30.0, true, MARGIN, y, rgba(12, 14, 20, 255), Align::Left);
            deco::selection(gfx, MARGIN - 28.0, y - 8.0, tw + 56.0, 54.0, 27.0);
        } else {
            gfx.text(&label, 30.0, false, MARGIN, y, rgba(255, 255, 255, 200), Align::Left);
        }
    }
    let note = match (hooked, pc_menu_items(hooked).get(sel).copied()) {
        (_, Some("Resume")) => "Back to the game. The game is paused while this menu is open.".to_string(),
        (_, Some("Speed")) => "Runs the game faster: Normal → 2× → 3× → 4× → 8×. It stays on until you change it here.".to_string(),
        (_, Some("Soft reset")) => "Goes back to the game's title screen. Anything since your last in-game save is lost.".to_string(),
        (_, Some("Quit game")) => "Closes the game. Anything since your last in-game save is lost.".to_string(),
        _ => String::new(),
    };
    let note = if hooked {
        note
    } else {
        format!("{note} This game doesn't run on mkxp-z, so Lantern can't pause it, speed it up or read its routes; this menu can still close it.")
    };
    for (k, l) in wrap(gfx, &note, 19.0, 640.0).iter().enumerate() {
        gfx.text(l, 19.0, false, MARGIN, 520.0 + k as f32 * 27.0, rgba(255, 255, 255, 170), Align::Left);
    }
    // Route info from the game itself.
    // Beside the menu on a wide window, under it on a narrow one.
    let side = lw >= 1640.0;
    let (x, top) = if side { (MARGIN + 760.0, 110.0) } else { (MARGIN + 10.0, 620.0) };
    let w = lw - x - MARGIN + 40.0;
    if hooked && w > 400.0 {
        rounded_rect(gfx, x - 30.0, top, w, 970.0 - top, 20.0, settings::with_alpha(th.panel, 240));
        let dim = rgba(255, 255, 255, 150);
        let Some(st) = st.filter(|s| s.in_game) else {
            gfx.text("ROUTE INFO", 16.0, true, x, top + 30.0, settings::with_alpha(th.accent, 255), Align::Left);
            gfx.text("Route info appears once you're in the game world.", 22.0, false, x, top + 70.0, dim, Align::Left);
            hints(gfx, &[("A", "Select"), ("B", "Resume")], xbox);
            return;
        };
        gfx.text("YOU ARE HERE", 16.0, true, x, top + 30.0, settings::with_alpha(th.accent, 255), Align::Left);
        gfx.text(if st.map.is_empty() { "Unknown map" } else { &st.map }, 34.0, true, x, top + 56.0, WHITE, Align::Left);
        let mut y = top + 112.0;
        let cw = (w - 60.0) / 3.0;
        for (k, (name, lv, hp, max, shiny)) in st.party.iter().enumerate() {
            let cx = x + (k % 3) as f32 * cw;
            let cy = y + (k / 3) as f32 * 52.0;
            let n = if *shiny { format!("★ {name}") } else { name.clone() };
            gfx.text(&n, 19.0, true, cx, cy, WHITE, Align::Left);
            gfx.text(&format!("Lv {lv}"), 16.0, false, cx + cw - 16.0, cy + 2.0, dim, Align::Right);
            let f = if *max > 0 { (*hp as f32 / *max as f32).clamp(0.0, 1.0) } else { 0.0 };
            gfx.fill(cx, cy + 28.0, cw - 16.0, 6.0, rgba(255, 255, 255, 40));
            let c = if f > 0.5 { rgba(90, 210, 120, 255) } else if f > 0.2 { rgba(240, 200, 70, 255) } else { rgba(235, 80, 70, 255) };
            gfx.fill(cx, cy + 28.0, (cw - 16.0) * f, 6.0, c);
        }
        y += ((st.party.len() + 2) / 3) as f32 * 52.0 + 16.0;
        gfx.fill(x, y, w - 60.0, 1.0, rgba(255, 255, 255, 40));
        y += 18.0;
        if st.encs.is_empty() {
            gfx.text("No wild Pokémon on this map.", 20.0, false, x, y, dim, Align::Left);
        }
        let mut last = String::new();
        for (m, sp, lo, hi, ch) in &st.encs {
            if y > 930.0 {
                gfx.text("…", 20.0, true, x, y, dim, Align::Left);
                break;
            }
            if *m != last {
                gfx.text(&pchook::method_words(m).to_uppercase(), 15.0, true, x, y + 6.0, settings::with_alpha(th.accent, 230), Align::Left);
                y += 32.0;
                last = m.clone();
            }
            gfx.text(sp, 19.0, true, x, y, WHITE, Align::Left);
            let lv = if lo == hi { format!("Lv {lo}") } else { format!("Lv {lo}–{hi}") };
            gfx.text(&lv, 17.0, false, x + w - 200.0, y + 1.0, dim, Align::Right);
            gfx.text(&format!("{ch}%"), 19.0, true, x + w - 90.0, y, WHITE, Align::Right);
            y += 30.0;
        }
    }
    hints(gfx, &[("A", "Select"), ("B", "Resume")], xbox);
}

/// Lantern's app icon (an anglerfish with its lure, assets/icons/lantern.svg), built in.
static APP_ICON: &[u8] = include_bytes!("../assets/icons/lantern-256.png");

/// Puts the app icon on the window (taskbar, alt-tab). Skipped quietly if it can't.
fn set_window_icon(window: &mut sdl2::video::Window) {
    let Ok(img) = image::load_from_memory(APP_ICON) else { return };
    let mut rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let surface = sdl2::surface::Surface::from_data(&mut rgba, w, h, w * 4, sdl2::pixels::PixelFormatEnum::ABGR8888);
    if let Ok(s) = surface {
        window.set_icon(s);
    }
}

/// Creates the window and its renderer.
fn make_gfx(video: &sdl2::VideoSubsystem, windowed: bool) -> Result<Gfx, String> {
    // An OpenGL renderer lets GPU-rendered cores (3DS) share the window.
    sdl2::hint::set("SDL_RENDER_DRIVER", "opengl");
    // Test hook: LANTERN_WINDOW=1280x800 sets the window size (e.g. a Steam Deck's screen).
    let (w, h) = std::env::var("LANTERN_WINDOW")
        .ok()
        .and_then(|v| v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))))
        .unwrap_or((1600, 900));
    let mut wb = video.window("Lantern", w, h);
    wb.position_centered().resizable().opengl();
    if !windowed {
        wb.fullscreen_desktop();
    }
    let mut window = wb.build().map_err(|e| e.to_string())?;
    set_window_icon(&mut window);
    let canvas = window
        .into_canvas()
        .accelerated()
        .present_vsync()
        .build()
        .map_err(|e| e.to_string())?;
    Gfx::new(canvas)
}

fn run() -> Result<(), String> {
    if std::env::args().any(|a| a == "--log") {
        // Where Lantern's log is, and its end.
        // Written without println!, which panics when the reader goes away (`| head`).
        use std::io::Write;
        let p = diag::path();
        let text = std::fs::read_to_string(&p).unwrap_or_default();
        let lines: Vec<&str> = text.lines().collect();
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{}", p.display());
        for l in &lines[lines.len().saturating_sub(80)..] {
            if writeln!(out, "{l}").is_err() {
                break;
            }
        }
        return Ok(());
    }
    if std::env::args().any(|a| a == "--version") {
        println!("lantern {}", update::version());
        return Ok(());
    }
    if let Some(a) = std::env::args().find(|a| a == "--check-update" || a == "--update") {
        println!("{}", update::check_blocking(a == "--update"));
        return Ok(());
    }
    if let Some(i) = std::env::args().position(|a| a == "--probe") {
        return probe::run(&std::env::args().skip(i + 1).collect::<Vec<_>>());
    }
    let windowed = std::env::args().any(|a| a == "--windowed");
    // Older installs keep the old ~/Games layout until the player agrees to move into
    // ~/Games/Lantern (asked below, in the window, or with --move-to-lantern-folder).
    lanternfolder::startup();
    if std::env::args().any(|a| a == "--move-to-lantern-folder") {
        if !lanternfolder::can_move() {
            println!("Lantern's files are already in {}", lanternfolder::new_dir().display());
        } else {
            for l in lanternfolder::move_now() {
                println!("{l}");
            }
        }
        return Ok(());
    }
    if std::env::args().any(|a| a == "--keep-folders") {
        if lanternfolder::can_move() {
            lanternfolder::keep();
            println!("Keeping Lantern's files where they are in ~/Games. Settings → Lantern folder moves them any time.");
        } else {
            println!("Lantern's files are already in {}", lanternfolder::new_dir().display());
        }
        return Ok(());
    }
    let mut lib = Library::load()?;
    let args: Vec<String> = std::env::args().collect();
    const FLAGS: [&str; 28] = [
        "--detect", "--scan-art",
        "--windowed", "--fetch-art", "--bank", "--bank-sprites", "--tidy", "--import-pokesprite", "--get-sprites", "--bank-dump", "--analyze-save", "--import", "--rom", "--bank-selftest", "--bank-crosstest", "--pc-unhook", "--setup", "--gifts", "--send-gift", "--patch", "--build", "--doctor",
        "--import-console-files", "--help", "-h", "--version",
        "--move-to-lantern-folder", "--keep-folders",
    ];
    if let Some(bad) = args.iter().skip(1).find(|a| a.starts_with('-') && !FLAGS.contains(&a.as_str())) {
        return Err(format!("unknown option {bad}. Options: {}", FLAGS.join(" ")));
    }
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("lantern [--windowed]\n\nTools:\n  --doctor            check games, patches, cores, saves\n  --build             build ROM hacks from clean ROM + patch\n  --fetch-art         fill in missing artwork\n  --bank              list every Pokémon in every save\n  --analyze-save FILE work out any Pokémon save on its own (add --import to copy its Pokémon into the bank, --rom FILE for a hack's ROM)\n  --import-console-files FILE  import BIOS / firmware files from a zip, 7z, rar, folder or file (like Settings → Import console files)\n  --move-to-lantern-folder  move an older install's files from ~/Games into ~/Games/Lantern\n  --keep-folders      keep an older install's files where they are (don't ask again)");
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--import-console-files") {
        let src = args.get(i + 1).ok_or("--import-console-files needs a zip, 7z, rar, folder or file")?;
        println!("{}", sysfiles::import(Path::new(src))?);
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--detect") {
        for p in &args[i + 1..] {
            match addgame::detect(Path::new(p), &lib) {
                Ok(d) => println!(
                    "{p}\n  → {:?} · “{}” · {} · {}\n    {}\n    goes to: {}{}",
                    d.what,
                    d.title,
                    d.system,
                    d.kind,
                    d.summary,
                    if d.src == d.dest { "(stays where it is) ".to_string() } else { String::new() },
                    d.dest.display()
                ),
                Err(e) => println!("{p}\n  ✗ {e}"),
            }
        }
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--scan-art") {
        let t = args.get(i + 1).ok_or("--scan-art needs a game title")?;
        let g = lib.games.iter().find(|g| &g.title == t).ok_or("no game with that title")?;
        for c in addgame::scan_local_art(&expand(&g.path), &g.title, &g.system) {
            println!("  {} · {}×{} {} · suggested {}", c.label, c.w, c.h, c.ext, c.role);
        }
        return Ok(());
    }
    if args.iter().any(|a| a == "--doctor") {
        return doctor(&lib);
    }
    if args.iter().any(|a| a == "--build") {
        return build_missing(&lib, true);
    }
    // lantern --patch PATCH (GAME TITLE | GAME FILE) [new|replace] [TITLE]
    if let Some(i) = args.iter().position(|a| a == "--patch") {
        let usage = "lantern --patch PATCH (\"Game title\" | game file) [new|replace] [new title]";
        let mut patch = PathBuf::from(args.get(i + 1).ok_or(usage)?);
        let target = args.get(i + 2).ok_or(usage)?;
        let how = args.get(i + 3).map(|s| s.as_str()).unwrap_or("new");
        let lib = Library::load()?;
        let game = lib.games.iter().find(|g| g.title.eq_ignore_ascii_case(target)).cloned();
        let base = match &game {
            Some(g) => addgame::clean_rom_of(g),
            None => PathBuf::from(target),
        };
        // A whole download (zip / 7z / rar): unpack it and use the patch made for this game.
        if patch.is_dir() && !addgame::is_patch_set(&patch) {
            if let Some(set) = patchset::find(&patch) {
                patch = set;
            }
        }
        if matches!(patch.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref(), Some("zip" | "7z" | "rar")) {
            let found = addgame::unpack_patches(&patch, &Default::default())?;
            let fitting: Vec<&PathBuf> = found.iter().filter(|p| addgame::patch_fits(p, &base) == Some(true)).collect();
            patch = match (found.len(), fitting.len()) {
                (1, _) => found[0].clone(),
                (_, 1) => fitting[0].clone(),
                _ => {
                    let list: Vec<String> = found.iter().map(|p| format!("  {}", p.display())).collect();
                    return Err(format!("the download has several patches; pass one of them:\n{}", list.join("\n")));
                }
            };
        }
        let fits = addgame::patch_fits(&patch, &base);
        println!("patch {} onto {}: {}", patch.display(), base.display(), match fits { Some(true) => "made for this file", Some(false) => "made for a different version", None => "can't be checked" });
        let title = args.get(i + 4).cloned().or_else(|| patchset::display_name(&patch).filter(|_| addgame::is_patch_set(&patch))).unwrap_or_else(|| addgame::clean_title(&patch.file_stem().unwrap_or_default().to_string_lossy()));
        let msg = match (how, &game) {
            ("replace", Some(g)) => addgame::patch_replace_game(&patch, &g.title, &lib)?,
            ("replace", None) => format!("added as {}", addgame::patch_replace_file(&patch, &base, &title, &lib)?),
            _ => format!("added as {}", addgame::patch_as_new(&patch, &base, &title, &lib)?),
        };
        println!("{msg}");
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--gifts" || a == "--send-gift") {
        let name = args.get(i + 1).ok_or("give a game title, e.g. --gifts \"Pokémon Black\"")?;
        let g = lib.games.iter().find(|g| g.title.eq_ignore_ascii_case(name)).ok_or(format!("no game called {name}"))?;
        let list = gifts::list(g);
        if args[i] == "--gifts" {
            let waiting = gifts::waiting(g);
            for x in &list {
                println!("{}{} — {}{}", if x.special { "★ " } else { "  " }, x.title, x.what, if waiting.contains(&x.card_id) { "  [waiting]" } else { "" });
            }
            println!("{} cards", list.len());
            // Get every gift Pokémon's sprite ready (from this game, another one, or
            // PokéSprite) and say how many have one: works for any game added later.
            let wants: Vec<sprites::Want> = list
                .iter()
                .filter_map(|x| x.mon.as_ref())
                .map(|m| sprites::Want { national: m.national, species: m.species.clone(), shiny: m.shiny == gifts::GiftShiny::Always, form: 0, female: false, gen: 0 })
                .collect();
            if let Some(h) = sprites::warm_wants(&lib, wants.iter().map(|w| (g.title.clone(), w.clone())).collect()) {
                let _ = h.join();
            }
            let have = wants.iter().filter(|w| sprites::find(&lib, &g.title, w).is_some()).count();
            let shiny = list.iter().filter(|x| x.mon.as_ref().is_some_and(|m| m.shiny == gifts::GiftShiny::Always)).count();
            println!("{} Pokémon gifts ({shiny} always shiny): {have} with a sprite", wants.len());
            return Ok(());
        }
        let want = args.get(i + 2).ok_or("give part of the card's title")?.to_lowercase();
        let gift = list.iter().find(|x| x.title.to_lowercase().contains(&want)).ok_or("no card with that title for this game")?;
        println!("{}", gifts::send(g, gift)?);
        return Ok(());
    }
    if args.iter().any(|a| a == "--setup") {
        for p in firstrun::problems(&lib) {
            println!("✗ {p}");
        }
        for g in &lib.games {
            println!("{}\n   {}", g.title, auto::describe(g).join("\n   "));
            if profiles::supported(g) {
                let own = profiles::sram_path(g, profiles::MAIN);
                if let Some(p) = profiles::shared_save(g) {
                    println!("   ✓ Save: shared with {} ({})", profiles::external_source(&p), p.display());
                    continue;
                }
                match profiles::external_save(g) {
                    _ if own.exists() => println!("   ✓ Save: Lantern's own ({})", own.display()),
                    Some(p) => println!("   ✓ Save: continues from {} ({}) on first launch", profiles::external_source(&p), p.display()),
                    None => println!("   · Save: none yet (starts a new game)"),
                }
            }
        }
        return Ok(());
    }
    if args.iter().any(|a| a == "--pc-unhook") {
        let lib = Library::load()?;
        let done = pchook::uninstall_all(&lib.games);
        println!("{}", if done.is_empty() { "No PC games had Lantern's hook.".to_string() } else { format!("Removed Lantern's hook from: {}", done.join(", ")) });
        return Ok(());
    }
    if args.iter().any(|a| a == "--bank-crosstest") {
        let lib = Library::load()?;
        return bank::ops::cross_selftest(&lib).map(|_| println!("cross-generation transfers: all checks passed"));
    }
    if args.iter().any(|a| a == "--bank-selftest") {
        return bank::ops::selftest(&lib);
    }
    if let Some(i) = args.iter().position(|a| a == "--import-pokesprite") {
        let zip = args.get(i + 1).filter(|a| !a.starts_with("--")).ok_or("--import-pokesprite needs the PokéSprite zip")?;
        println!("{}", sprites::import_pokesprite(Path::new(zip))?);
        return Ok(());
    }
    if args.iter().any(|a| a == "--get-sprites") {
        println!("{}", spritefetch::download(|m| println!("{m}"))?);
        return Ok(());
    }
    if args.iter().any(|a| a == "--tidy") {
        bank::tidy_backups();
        let lines = firstrun::adopt(&lib);
        println!("{}", if lines.is_empty() { format!("Every library file is already in {}", config::games_dir_label()) } else { lines.join("\n") });
        return Ok(());
    }
    if args.iter().any(|a| a == "--bank-sprites") {
        sprites::report(&lib);
        return Ok(());
    }
    if args.iter().any(|a| a == "--bank") {
        bank::print(&lib);
        return Ok(());
    }
    if let Some(i) = args.iter().position(|a| a == "--analyze-save") {
        let file = args.get(i + 1).filter(|a| !a.starts_with("--")).ok_or("--analyze-save needs a save file")?;
        let rom = args.iter().position(|a| a == "--rom").and_then(|r| args.get(r + 1)).map(String::as_str);
        return bank::analyze::run_cli(file, rom, args.iter().any(|a| a == "--import"));
    }
    if let Some(i) = args.iter().position(|a| a == "--bank-dump") {
        let depth = args.get(i + 2).and_then(|d| d.parse().ok()).unwrap_or(3);
        return bank::dump(args.get(i + 1).ok_or("--bank-dump needs a file")?, depth);
    }
    if std::env::args().any(|a| a == "--fetch-art") {
        return art::fetch(&lib);
    }
    // Fill art the library file leaves empty from what --fetch-art found.
    let fetched = art::load_art_file();
    for g in &mut lib.games {
        if let Some(a) = fetched.get(&g.title) {
            g.cover = g.cover.take().or_else(|| a.cover.clone());
            g.hero = g.hero.take().or_else(|| a.hero.clone());
            g.logo = g.logo.take().or_else(|| a.logo.clone());
        }
    }

    // Keep reading the controller while a PC game has the focus, so Guide can open
    // Lantern's menu over it.
    sdl2::hint::set("SDL_JOYSTICK_ALLOW_BACKGROUND_EVENTS", "1");
    // Report face buttons by position (bottom = A in SDL's terms) on every pad, including
    // Nintendo ones, so Lantern's layouts mean the same thing on any controller.
    sdl2::hint::set("SDL_GAMECONTROLLER_USE_BUTTON_LABELS", "0");
    diag::init();
    let sdl = sdl2::init()?;
    let video = sdl.video()?;
    let audio = sdl.audio()?;
    let gc = sdl.game_controller()?;
    // Compile any ROM hacks that aren't built yet (clean ROM + patch).
    if let Err(e) = build_missing(&lib, false) {
        eprintln!("lantern: couldn't build a ROM hack: {e}");
    }
    let mut gfx = make_gfx(&video, windowed)?;
    sdl.mouse().show_cursor(false);

    // Show something while artwork loads.
    gfx.canvas.set_draw_color(settings::theme().bg);
    gfx.canvas.clear();
    gfx.present();

    if std::env::var_os("LANTERN_GLTEST").is_some() {
        let hw = retro::HwRequest { context_type: 3, major: 4, minor: 3, depth: true, stencil: true, bottom_left: true, reset: None, destroy: None };
        let st = GlState::create(gfx.canvas.window(), hw, 1200, 1440)?;
        let mut px = [0u8; 4];
        unsafe {
            gl::BindFramebuffer(gl::FRAMEBUFFER, st.fbo.id);
            gl::ClearColor(0.2, 0.4, 0.6, 1.0);
            gl::Clear(gl::COLOR_BUFFER_BIT);
            gl::ReadPixels(5, 5, 1, 1, gl::RGBA, gl::UNSIGNED_BYTE, px.as_mut_ptr() as *mut _);
            gl::BindFramebuffer(gl::FRAMEBUFFER, 0);
            let v = std::ffi::CStr::from_ptr(gl::GetString(gl::VERSION) as *const _);
            eprintln!("lantern: GL test {:?} read back {:?}", v, px);
        }
        drop(st);
    }
    let arts = load_arts(&gfx, &lib.games);
    let mut app = App {
        gfx,
        stats: Stats::load(),
        arts,
        sel: 0,
        prev_sel: 0,
        fade: 1.0,
        zoom: Vec::new(),
        rows: Vec::new(),
        row: 0,
        cols: Vec::new(),
        row_scroll: 0.0,
        col_scroll: Vec::new(),
        toast: None,
        notice: None,
        notice_link: None,
        folder_ask: lanternfolder::should_ask(),
        quit_confirm: false,
        art_dirty: false,
        drive_rx: None,
        game_menu: None,
        sel_card: (0.0, 0.0, 0.0, 0.0),
        osk: osk::Osk::default(),
        lib,
    };
    // Library files outside ~/Games/Lantern (Downloads, other programs' folders) are kept
    // in ~/Games/Lantern so nothing is lost when those are cleared.
    crate::bank::tidy_backups();
    let pulled = profiles::sync_all(&app.lib);
    if pulled > 0 {
        eprintln!("lantern: {pulled} shared save{} brought in step", if pulled == 1 { "" } else { "s" });
    }
    let kept = firstrun::adopt(&app.lib);
    if !kept.is_empty() {
        if let Ok(l) = Library::load() {
            app.lib = l;
        }
        app.toast(format!("Kept {} game file{} in {}", kept.len(), if kept.len() == 1 { "" } else { "s" }, config::games_dir_label()));
    }
    // Anything that stops games from starting (a missing core, no Wine): say so now
    // rather than when a game is opened.
    if let Some(first) = firstrun::problems(&app.lib).first() {
        app.toast(first.clone());
    }
    app.build_rows();
    // Start on the most recently played game.
    if let Some((i, _)) = app
        .lib
        .games
        .iter()
        .enumerate()
        .filter_map(|(i, g)| app.stats.games.get(&g.title).map(|s| (i, s.last_played)))
        .max_by_key(|x| x.1)
    {
        app.select_game(i);
    }

    let mut pads = Pads { list: Vec::new(), stick_x: 0, stick_y: 0 };
    let (mut cursor_on, mut cursor_t) = (false, Instant::now());
    let (mut repeat_key, mut repeat_at): (Option<Keycode>, Instant) = (None, Instant::now());
    // Test hook: LANTERN_TEST_INPUT="1.0:N;1.5:Return;2.0:click 400,300;2.5:wheel -1;3.0:text ditto"
    let mut test_input: Vec<(f32, String)> = std::env::var("LANTERN_TEST_INPUT")
        .map(|s| s.split(';').filter_map(|e| e.split_once(':').map(|(t, k)| (t.parse().unwrap_or(0.0), k.to_string()))).collect())
        .unwrap_or_default();
    let mut events = sdl.event_pump()?;
    let mut mode = Mode::Library;
    let mut last = Instant::now();
    let mut xbox;
    // Test hook: LANTERN_SHOT=out.png [LANTERN_SHOT_GAME=i] [LANTERN_SHOT_FRAMES=n]
    let shot = std::env::var("LANTERN_SHOT").ok();
    let shot_secs: f32 = std::env::var("LANTERN_SHOT_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(1.5);
    let t0 = Instant::now();
    // Test hook: LANTERN_TEST_DROP=<path>[:<path>…] drops those files on the window after a second.
    let mut test_drop: Option<Vec<String>> = std::env::var("LANTERN_TEST_DROP").ok().map(|v| v.split(':').map(String::from).collect());
    if let Some(i) = std::env::var("LANTERN_SHOT_GAME").ok().and_then(|v| v.parse::<usize>().ok()) {
        app.select_game(i);
        if let Ok(spec) = std::env::var("LANTERN_SHOT_BANK") {
            // "game,row": which list entry and Pokémon row to show selected.
            let mut view = bank_ui::BankView::new(bank::scan(&app.lib), app.lib.clone());
            if let Ok(c) = std::env::var("LANTERN_SHOT_BANK_CLOSED") {
                view.test_close(&c);
            }
            if let Ok(q) = std::env::var("LANTERN_SHOT_BANK_SEARCH") {
                view.test_search(&q);
            }
            if let Ok(f) = std::env::var("LANTERN_SHOT_BANK_FILTER") {
                view.test_filter(&f, std::env::var("LANTERN_SHOT_BANK_FILTER_OPEN").ok().as_deref());
            }
            let mut it = spec.split(',').filter_map(|v| v.parse::<usize>().ok());
            let (g, r) = (it.next().unwrap_or(0), it.next().unwrap_or(0));
            for _ in 0..g { view.nav(false, true, false, false, false); }
            if r > 0 || std::env::var("LANTERN_SHOT_BANK_RIGHT").is_ok() {
                view.nav(false, false, false, true, false);
                for _ in 0..r { view.nav(false, true, false, false, false); }
            }
            if let Ok(n) = std::env::var("LANTERN_SHOT_BANK_MENU").map(|v| v.parse::<usize>().unwrap_or(0)) {
                view.accept();
                for _ in 0..n { view.nav(false, true, false, false, false); }
                if std::env::var("LANTERN_SHOT_BANK_CONFIRM").is_ok() { view.accept(); }
            }
            // LANTERN_SHOT_BANK_DEX=1: the Dex (=n: at species #n).
            if let Ok(v) = std::env::var("LANTERN_SHOT_BANK_DEX") {
                view.open_dex_at(v.parse::<u16>().ok().filter(|&n| n > 1));
            }
            mode = Mode::Bank(Box::new(view));
        }
        // LANTERN_SHOT_ROUTE=n: the selected game's route guide, n places down.
        if let Some(n) = std::env::var("LANTERN_SHOT_ROUTE").ok().and_then(|v| v.parse::<usize>().ok()) {
            if let Some(g) = app.lib.games.get(i).cloned() {
                let mut v = route_ui::RouteView::new(&g);
                v.test_down(n);
                mode = Mode::Route(Box::new(v));
            }
        }
        if let Ok(p) = std::env::var("LANTERN_TEST_ADD") {
            let mut v = add_ui::AddView::new(app.lib.clone(), None);
            v.test_detect(PathBuf::from(p));
            mode = Mode::Add(Box::new(v));
        }
        // Test hook: LANTERN_TEST_IMPORT=1 opens Settings → Import console files.
        if std::env::var_os("LANTERN_TEST_IMPORT").is_some() {
            mode = Mode::Add(Box::new(add_ui::AddView::import_system_files(app.lib.clone())));
        }
        // Test hook: LANTERN_TEST_RENAME=1 opens Rename on the first game (with the on-screen keyboard).
        if std::env::var_os("LANTERN_TEST_RENAME").is_some() {
            if let Some(g) = app.lib.games.first().cloned() {
                mode = Mode::Add(Box::new(add_ui::AddView::rename(app.lib.clone(), g)));
            }
        }
        // Test hook: LANTERN_TEST_BROWSE=<folder> [LANTERN_TEST_PATCH=1] opens the explorer.
        if let Ok(p) = std::env::var("LANTERN_TEST_BROWSE") {
            let mut v = add_ui::AddView::new(app.lib.clone(), None);
            v.test_browse(PathBuf::from(p), std::env::var_os("LANTERN_TEST_PATCH").is_some());
            mode = Mode::Add(Box::new(v));
        }
        if std::env::var("LANTERN_SHOT_PLAY").is_ok() {
            if let Some(m) = app.launch(&audio) {
                mode = m;
            }
        }
    }

    let debug = std::env::var_os("LANTERN_DEBUG").is_some();
    let (mut fps_frames, mut fps_t) = (0u32, Instant::now());
    // The slowest frame in each second, in ms (a hitch shows here, not in the average).
    let (mut frame_t, mut worst_ms) = (Instant::now(), 0.0f32);
    // Test hook: LANTERN_TEST_EXT="cmd" runs it as an external game 3 s in; quits at 15 s.
    let mut test_ext = std::env::var("LANTERN_TEST_EXT").ok();

    let mut next_frame = Instant::now();
    'main: loop {
        // Theme decorations show fully unless a screen tones them down (in-game menus).
        deco::set_strength(1.0);
        xbox = controls::by_letter(&app.lib.button_layout, controls::pad_family());
        if debug {
            fps_frames += 1;
            worst_ms = worst_ms.max(frame_t.elapsed().as_secs_f32() * 1000.0);
            frame_t = Instant::now();
            if fps_t.elapsed() >= Duration::from_secs(1) {
                eprint!("lantern: slowest frame {:.1} ms; ", worst_ms);
                worst_ms = 0.0;
                eprintln!("lantern: {} fps ({})", fps_frames, mode_name(&mode));
                fps_frames = 0;
                fps_t = Instant::now();
            }
        }
        diag::frame(mode_name(&mode));
        if t0.elapsed() > Duration::from_secs(3) && matches!(mode, Mode::Library) {
            if let Some(cmd) = test_ext.take() {
                if let Ok(child) = Command::new("sh").arg("-c").arg(&cmd).spawn() {
                    app.gfx.canvas.window_mut().hide();
                    mode = Mode::External { child, idx: app.sel, started: Instant::now(), hooked: false, overlay: None, speed: 1, menu_seen: 0, checked: Instant::now(), wm: None, raise_in: 0 };
                }
            }
        }
        if std::env::var_os("LANTERN_TEST_EXT").is_some() && t0.elapsed() > Duration::from_secs(15) {
            break 'main;
        }
        let now = Instant::now();
        let dt = (now - last).as_secs_f32().min(0.1);
        last = now;

        // External game: wait for it, then come back.
        if let Mode::External { child, idx, started, hooked, overlay, speed, menu_seen, checked, wm, raise_in } = &mut mode {
            let game = app.lib.games[*idx].clone();
            let mut open = false;
            let mut navs = Vec::new();
            for ev in events.poll_iter() {
                match &ev {
                    Event::Quit { .. } => break 'main,
                    Event::ControllerDeviceAdded { which, .. } => {
                        if let Ok(c) = gc.open(*which) {
                            controls::note_pad(&c);
                            pads.list.push(c);
                        }
                    }
                    _ => {}
                }
                let n = nav_from_event(&ev, &mut pads, xbox);
                if overlay.is_none() {
                    // Guide (or Back + Start, or both stick clicks) opens Lantern's menu over the game.
                    open |= n == Some(Nav::Menu);
                } else if let Some(n) = n {
                    navs.push(n);
                }
            }
            if let Ok(t) = std::env::var("LANTERN_TEST_OVERLAY_AT") {
                if overlay.is_none() && started.elapsed().as_secs_f32() >= t.parse::<f32>().unwrap_or(f32::MAX) {
                    std::env::remove_var("LANTERN_TEST_OVERLAY_AT");
                    open = true;
                }
            }
            // F10 inside a hooked game asks for the menu too.
            if *hooked && overlay.is_none() && checked.elapsed() > Duration::from_millis(300) {
                *checked = Instant::now();
                if let Some(st) = pchook::read_state(&game) {
                    if st.menu != *menu_seen {
                        *menu_seen = st.menu;
                        open = true;
                    }
                }
            }
            if open {
                eprintln!("lantern: opening the menu over {}", game.title);
                if *hooked {
                    pchook::send(&game, *speed, true);
                }
                *wm = hypr::game_window();
                if let Some(g) = wm {
                    hypr::before_menu(g);
                }
                let fullscreen = !windowed;
                match make_gfx(&video, !fullscreen) {
                    Ok(g) => {
                        drop(std::mem::replace(&mut app.gfx, g));
                        app.arts = load_arts(&app.gfx, &app.lib.games);
                        *overlay = Some(0);
                        *raise_in = 3;
                    }
                    Err(e) => eprintln!("lantern: couldn't open the menu over the game ({e})"),
                }
            }
            if let Some(sel) = overlay {
                let items = pc_menu_items(*hooked);
                let mut resume = false;
                for n in navs {
                    match n {
                        Nav::Up => *sel = sel.saturating_sub(1),
                        Nav::Down => *sel = (*sel + 1).min(items.len() - 1),
                        Nav::Back | Nav::Menu => resume = true,
                        Nav::Accept => match items[*sel] {
                            "Speed" => {
                                *speed = match *speed {
                                    1 => 2,
                                    2 => 3,
                                    3 => 4,
                                    4 => 8,
                                    _ => 1,
                                };
                                pchook::send(&game, *speed, true);
                            }
                            "Soft reset" => {
                                pchook::soft_reset(&game, *speed);
                                resume = true;
                            }
                            "Quit game" => {
                                if game.system == "wine" && !cfg!(windows) {
                                    let prefix = expand(game.prefix.as_deref().unwrap_or(&app.lib.wine_prefix));
                                    let _ = Command::new("wineserver").arg("-k").env("WINEPREFIX", prefix).status();
                                }
                                let _ = child.kill();
                                resume = true;
                            }
                            _ => resume = true,
                        },
                        _ => {}
                    }
                }
                if resume {
                    if *hooked {
                        pchook::send(&game, *speed, false);
                    }
                    *overlay = None;
                    app.gfx.canvas.window_mut().hide();
                    if let Some(g) = wm.take() {
                        hypr::back_to_game(&g);
                    }
                } else {
                    let st = if *hooked { pchook::read_state(&game) } else { None };
                    app.gfx.update_scale(); // the window may have just gone fullscreen
                    draw_pc_overlay(&mut app.gfx, &game, *sel, *speed, *hooked, st.as_ref(), xbox);
                    app.draw_toast();
                    if let Some(path) = &shot {
                        if t0.elapsed().as_secs_f32() >= shot_secs {
                            if let Some(img) = app.gfx.screenshot() {
                                let _ = img.save(path);
                            }
                        }
                    }
                    app.gfx.present();
                    if *raise_in > 0 {
                        *raise_in -= 1;
                        if *raise_in == 0 {
                            hypr::raise_menu();
                        }
                    }
                    std::thread::sleep(Duration::from_millis(16));
                    continue;
                }
            }
            if let Ok(Some(_)) = child.try_wait() {                let secs = started.elapsed().as_secs();
                let title = app.lib.games[*idx].title.clone();
                app.stats.add(&title, secs);
                // A Wayland window that was hidden and shown again stops getting frame
                // callbacks from the compositor and drops to ~20 fps, so build a fresh
                // window (and reload artwork for its renderer) instead of re-showing.
                let fullscreen = app.gfx.canvas.window().fullscreen_state() != FullscreenType::Off;
                match make_gfx(&video, !fullscreen) {
                    Ok(g) => {
                        drop(std::mem::replace(&mut app.gfx, g));
                        app.arts = load_arts(&app.gfx, &app.lib.games);
                    }
                    Err(e) => {
                        eprintln!("lantern: could not recreate the window ({e}); re-showing the old one");
                        let w = app.gfx.canvas.window_mut();
                        w.show();
                        w.raise();
                    }
                }
                mode = Mode::Library;
                last = Instant::now();
            } else {
                std::thread::sleep(Duration::from_millis(200));
            }
            continue;
        }

        let mut next: Option<Mode> = None;
        // Gather input, then turn mouse actions and held directions into ordinary key
        // presses so every screen handles them the same way.
        let mut evs: Vec<Event> = events.poll_iter().collect();
        let key = |k: Keycode, repeat: bool| Event::KeyDown {
            timestamp: 0,
            window_id: 0,
            keycode: Some(k),
            scancode: None,
            keymod: sdl2::keyboard::Mod::NOMOD,
            repeat,
        };
        let playing_game = matches!(&mode, Mode::Playing(s) if s.menu.is_none());
        let el = t0.elapsed().as_secs_f32();
        while test_input.first().map(|x| x.0 <= el).unwrap_or(false) {
            let (_, k) = test_input.remove(0);
            if let Some(xy) = k.strip_prefix("click ") {
                let (x, y) = xy.split_once(',').map(|(a, b)| (a.parse().unwrap_or(0), b.parse().unwrap_or(0))).unwrap_or((0, 0));
                evs.push(Event::MouseButtonDown { timestamp: 0, window_id: 0, which: 0, mouse_btn: MouseButton::Left, clicks: 1, x, y });
            } else if let Some(t) = k.strip_prefix("text ") {
                // Typed text, for a search box ("text ditto").
                evs.push(Event::TextInput { timestamp: 0, window_id: 0, text: t.to_string() });
            } else if let Some(n) = k.strip_prefix("wheel ") {
                let y = n.parse().unwrap_or(0);
                evs.push(Event::MouseWheel { timestamp: 0, window_id: 0, which: 0, x: 0, y, direction: sdl2::mouse::MouseWheelDirection::Normal, precise_x: 0.0, precise_y: y as f32, mouse_x: 0, mouse_y: 0 });
            } else if let Some(kc) = Keycode::from_name(&k) {
                evs.push(key(kc, false));
            }
        }
        // Hints follow the keyboard or controller last used (before mouse actions
        // become key presses below).
        for ev in &evs {
            controls::note_input(ev);
        }
        let mut extra: Vec<Event> = Vec::new();
        let mut clicked: Vec<Hit> = Vec::new();
        for ev in &evs {
            match ev {
                Event::MouseMotion { .. } | Event::MouseButtonDown { .. } | Event::MouseWheel { .. } => {
                    cursor_t = Instant::now();
                    if !cursor_on {
                        sdl.mouse().show_cursor(true);
                        cursor_on = true;
                    }
                }
                Event::KeyDown { .. } | Event::ControllerButtonDown { .. } if !playing_game && cursor_on => {
                    sdl.mouse().show_cursor(false);
                    cursor_on = false;
                }
                _ => {}
            }
            if playing_game {
                continue; // in a game the mouse is the touch screen
            }
            // Window pixels -> renderer pixels (HiDPI).
            let to_px = |x: i32, y: i32, gfx: &Gfx| {
                let (ww, wh) = gfx.canvas.window().size();
                let (ow, oh) = gfx.canvas.output_size().unwrap_or((ww, wh));
                (x * ow as i32 / ww.max(1) as i32, y * oh as i32 / wh.max(1) as i32)
            };
            match ev {
                // Hovering does nothing: only clicks (and the wheel) act.
                // Page Up / Page Down move a page, Home / End to the ends of a list.
                Event::KeyDown { keycode: Some(k @ (Keycode::PageUp | Keycode::PageDown | Keycode::Home | Keycode::End)), .. } => {
                    let (dir, n) = match *k {
                        Keycode::PageUp => (Keycode::Up, 8),
                        Keycode::PageDown => (Keycode::Down, 8),
                        Keycode::Home => (Keycode::Up, 400),
                        _ => (Keycode::Down, 400),
                    };
                    for _ in 0..n {
                        extra.push(key(dir, true));
                    }
                }
                Event::MouseWheel { y, mouse_x, .. } if matches!(mode, Mode::Bank(_)) => {
                    let (px, _) = to_px(*mouse_x, 0, &app.gfx);
                    let (lx, _) = app.gfx.to_logical(px, 0);
                    if let Mode::Bank(v) = &mut mode {
                        if *y != 0 {
                            match v.dex.as_mut() {
                                Some(d) => d.wheel(lx, *y < 0),
                                None => v.wheel(lx, *y < 0),
                            }
                        }
                    }
                }
                // The Bank's scroll bar can be dragged.
                Event::MouseButtonDown { mouse_btn: MouseButton::Left, x, y, .. }
                    if {
                        let (px, py) = to_px(*x, *y, &app.gfx);
                        let (lx, ly) = app.gfx.to_logical(px, py);
                        match &mut mode {
                            Mode::Bank(v) => v.bar_press(lx, ly),
                            _ => false,
                        }
                    } => {}
                Event::MouseMotion { y, mousestate, .. } if mousestate.left() && matches!(&mode, Mode::Bank(v) if v.dragging) => {
                    let (_, py) = to_px(0, *y, &app.gfx);
                    if let Mode::Bank(v) = &mut mode {
                        v.bar_drag(app.gfx.to_logical(0, py).1);
                    }
                }
                Event::MouseButtonUp { mouse_btn: MouseButton::Left, .. } if matches!(&mode, Mode::Bank(v) if v.dragging) => {
                    if let Mode::Bank(v) = &mut mode {
                        v.dragging = false;
                    }
                }
                Event::MouseButtonDown { mouse_btn: MouseButton::Right, .. } => extra.push(key(Keycode::Backspace, false)),
                Event::MouseButtonDown { mouse_btn: MouseButton::Left, x, y, .. } => {
                    let (ww, wh) = app.gfx.canvas.window().size();
                    let (ow, oh) = app.gfx.canvas.output_size().unwrap_or((ww, wh));
                    let (px, py) = (*x * ow as i32 / ww.max(1) as i32, *y * oh as i32 / wh.max(1) as i32);
                    if let Some(h) = app.gfx.hit_at(px, py) {
                        clicked.push(h);
                    }
                }
                Event::MouseWheel { x, y, .. } => {
                    let k = if *y > 0 {
                        Some(Keycode::Up)
                    } else if *y < 0 {
                        Some(Keycode::Down)
                    } else if *x > 0 {
                        Some(Keycode::Right)
                    } else if *x < 0 {
                        Some(Keycode::Left)
                    } else {
                        None
                    };
                    if let Some(k) = k {
                        extra.push(key(k, true));
                    }
                }
                _ => {}
            }
        }
        if !playing_game && cursor_on && cursor_t.elapsed() > Duration::from_secs(5) {
            sdl.mouse().show_cursor(false);
            cursor_on = false;
        }
        for h in clicked {
            match (h, &mut mode) {
                (Hit::Key(k), _) => extra.push(key(k, false)),
                (Hit::Item(NOTICE_LINK, _), _) => {
                    if let Some((url, copy)) = app.notice_link.clone() {
                        let _ = video.clipboard().set_clipboard_text(&copy);
                        match sdl2::url::open_url(&url) {
                            Ok(()) => app.toast(format!("Opened {url} · the code is copied, paste it there")),
                            Err(e) => app.toast(format!("Couldn't open a browser ({e}); go to {url} on your phone")),
                        }
                    }
                }
                (Hit::Item(osk::LIST, i), m) if typing(m) => extra.extend(app.osk.click(i)),
                (Hit::Item(ui::POPUP_LIST, i), Mode::Library) if app.game_menu.is_some() => {
                    if let Some(m) = &mut app.game_menu {
                        m.hover(i);
                    }
                    extra.push(key(Keycode::Return, false));
                }
                (Hit::Card(_), Mode::Library) if app.game_menu.is_some() => app.game_menu = None,
                (Hit::Card(i), Mode::Library) => {
                    app.click_game(i);
                    extra.push(key(Keycode::Return, false));
                }
                (Hit::Item(route_ui::LIST, i), Mode::Route(v)) => v.hover(i),
                (Hit::Item(0, i), Mode::Bank(v)) => v.click_game(i),
                (Hit::Item(4, o), Mode::Bank(v)) => v.click_head(o),
                (Hit::Item(l @ (dex_ui::GRID | dex_ui::BAR | dex_ui::PANEL | dex_ui::TABS | dex_ui::MOVES | dex_ui::FOUND | dex_ui::MOVE_ROW | dex_ui::EVOS | dex_ui::EVO_STAGE), i), Mode::Bank(v)) if v.dex.is_some() => {
                    if v.dex.as_mut().is_some_and(|d| d.click(l, i)) {
                        extra.push(key(Keycode::Return, false));
                    }
                }
                (Hit::Item(ui::POPUP_LIST, i), Mode::Bank(v)) if v.dex.is_some() => {
                    if let Some(d) = v.dex.as_mut() {
                        d.popup_click(i);
                    }
                }
                (Hit::Item(5, i), Mode::Bank(v)) => v.click_filter(i),
                (Hit::Item(bank_ui::MOVE, i), Mode::Bank(v)) if v.dex.is_none() => v.click_move(i),
                (Hit::Item(1, i), Mode::Bank(v)) => {
                    if v.click_row(i) {
                        extra.push(key(Keycode::Return, false));
                    }
                }
                (Hit::Item(2, i), Mode::Bank(v)) => {
                    if v.click_menu(i) {
                        extra.push(key(Keycode::Return, false));
                    }
                }
                (Hit::Item(2, i), Mode::Playing(s)) if s.menu_popup.is_none() => {
                    s.menu = Some(i);
                    extra.push(key(Keycode::Return, false));
                }
                (Hit::Item(ui::POPUP_LIST, i), Mode::Playing(s)) => {
                    if let Some(p) = &mut s.menu_popup {
                        p.sel = i.min(p.options.len().saturating_sub(1));
                        extra.push(key(Keycode::Return, false));
                    }
                }
                (Hit::Item(5, i), Mode::Saves(v)) => {
                    if v.click(i) {
                        extra.push(key(Keycode::Return, false));
                    }
                }
                (Hit::Item(4, i), Mode::Settings(v)) => {
                    if v.click(i) {
                        extra.push(key(Keycode::Return, false));
                    }
                }
                (Hit::Item(ui::POPUP_LIST, i), Mode::Settings(v)) => v.popup_click(i, &app.lib),
                (Hit::Item(controls_ui::LIST, i), Mode::Controls(v)) => {
                    if v.click(i) {
                        extra.push(key(Keycode::Return, false));
                    }
                }
                (Hit::Item(ui::POPUP_LIST, i), Mode::Controls(v)) => v.popup_click(i),
                (Hit::Item(6, k), Mode::Add(v)) => v.click_role(k / 3, k % 3),
                (Hit::Item(7, i), Mode::Add(v)) => v.click_mark(i),
                (Hit::Item(add_ui::SIDEBAR, i), Mode::Add(v)) => v.click_side(i),
                (Hit::Item(add_ui::CRUMBS, k), Mode::Add(v)) => v.click_crumb(k),
                (Hit::Item(add_ui::TOOLS, k), Mode::Add(v)) => v.open_tool(k),
                (Hit::Item(ui::POPUP_LIST, i), Mode::Add(v)) => v.popup_click(i),
                (Hit::Item(3, i), Mode::Add(v)) => {
                    if v.click(i) {
                        extra.push(key(Keycode::Return, false));
                    }
                }
                _ => {}
            }
        }
        // Held D-pad / stick: first press comes from the event, then repeat while held.
        if !playing_game {
            let held = pads.list.iter().find_map(|p| {
                let (x, y) = (p.axis(Axis::LeftX), p.axis(Axis::LeftY));
                if p.button(Button::DPadUp) || y < -20000 {
                    Some(Keycode::Up)
                } else if p.button(Button::DPadDown) || y > 20000 {
                    Some(Keycode::Down)
                } else if p.button(Button::DPadLeft) || x < -20000 {
                    Some(Keycode::Left)
                } else if p.button(Button::DPadRight) || x > 20000 {
                    Some(Keycode::Right)
                } else {
                    None
                }
            });
            match held {
                Some(k) if repeat_key == Some(k) => {
                    if Instant::now() >= repeat_at {
                        extra.push(key(k, true));
                        repeat_at = Instant::now() + Duration::from_millis(90);
                    }
                }
                Some(k) => {
                    repeat_key = Some(k);
                    repeat_at = Instant::now() + Duration::from_millis(380);
                }
                None => repeat_key = None,
            }
        }
        evs.extend(extra);
        if t0.elapsed() > Duration::from_secs(1) {
            for filename in test_drop.take().unwrap_or_default() {
                evs.push(Event::DropFile { timestamp: 0, window_id: 0, filename });
            }
        }
        let mut dropped: Vec<PathBuf> = Vec::new();
        let input_step = diag::step("handling input");
        for ev in evs {
            match &ev {
                Event::Quit { .. } => break 'main,
                Event::DropFile { filename, .. } => {
                    dropped.push(PathBuf::from(filename));
                    continue;
                }
                Event::ControllerDeviceAdded { which, .. } => {
                    if let Ok(p) = gc.open(*which) {
                        eprintln!("lantern: controller {} ({})", p.name(), controls::family(&p).name());
                        controls::note_pad(&p);
                        pads.list.push(p);
                    }
                }
                Event::ControllerDeviceRemoved { which, .. } => {
                    pads.list.retain(|p| p.instance_id() != *which);
                    match pads.list.last() {
                        Some(p) => controls::note_pad(p),
                        None => controls::forget_pad(),
                    }
                }
                Event::Window { win_event: sdl2::event::WindowEvent::SizeChanged(..), .. } => {
                    app.gfx.update_scale();
                }
                // F11, or the Mac's own Ctrl+Cmd+F (Mac keyboards send F11 only with Fn).
                Event::KeyDown { keycode: Some(Keycode::F), keymod, .. }
                    if keymod.intersects(sdl2::keyboard::Mod::LGUIMOD | sdl2::keyboard::Mod::RGUIMOD) && keymod.intersects(sdl2::keyboard::Mod::LCTRLMOD | sdl2::keyboard::Mod::RCTRLMOD) =>
                {
                    let w = app.gfx.canvas.window_mut();
                    let ft = if w.fullscreen_state() == FullscreenType::Off { FullscreenType::Desktop } else { FullscreenType::Off };
                    let _ = w.set_fullscreen(ft);
                    continue;
                }
                Event::KeyDown { keycode: Some(Keycode::F11), .. } if !matches!(mode, Mode::Playing(_)) => {
                    let w = app.gfx.canvas.window_mut();
                    let ft = if w.fullscreen_state() == FullscreenType::Off { FullscreenType::Desktop } else { FullscreenType::Off };
                    let _ = w.set_fullscreen(ft);
                }
                _ => {}
            }
            let nav = nav_from_event(&ev, &mut pads, xbox);
            if app.folder_ask {
                match nav {
                    Some(Nav::Accept) => {
                        app.folder_ask = false;
                        let lines = lanternfolder::move_now();
                        app.reload(None);
                        let left: Vec<&String> = lines.iter().filter(|l| !l.starts_with("Moved ")).collect();
                        let moved = lines.len() - left.len();
                        let mut msg = format!("Moved {moved} folder{} into ~/Games/Lantern. Your library points at the new places.", if moved == 1 { "" } else { "s" });
                        for l in left {
                            msg.push('\n');
                            msg.push_str(l);
                        }
                        msg.push_str("\nThe full list is in ~/.local/share/lantern/lantern-folder.log.");
                        app.notice = Some(msg);
                    }
                    Some(Nav::Back) => {
                        app.folder_ask = false;
                        lanternfolder::keep();
                        app.toast("Kept as they are · Settings → Lantern folder moves them any time");
                    }
                    Some(Nav::Menu) => app.folder_ask = false,
                    _ => {}
                }
                continue;
            }
            if app.notice.is_some() {
                if matches!(nav, Some(Nav::Accept | Nav::Back | Nav::Menu)) {
                    app.notice = None;
                }
                continue;
            }
            // A text box has the keyboard: every key, button and stick goes to the
            // on-screen keyboard and the box, nothing else.
            if typing(&mode) {
                let dir = match nav {
                    Some(Nav::Left) => Some((-1, 0)),
                    Some(Nav::Right) => Some((1, 0)),
                    Some(Nav::Up) => Some((0, -1)),
                    Some(Nav::Down) => Some((0, 1)),
                    _ => None,
                };
                for e in app.osk.event(&ev, xbox, dir) {
                    feed_text(&mut mode, &e);
                }
                if let Mode::Saves(v) = &mut mode {
                    if std::mem::take(&mut v.close_now) {
                        mode = Mode::Library;
                    }
                }
                continue;
            }
            match &mut mode {
                Mode::Library if app.game_menu.is_some() => {
                    let m = app.game_menu.as_mut().unwrap();
                    let pick = match nav {
                        Some(Nav::Up) => {
                            m.nav(true, false);
                            game_menu::Pick::None
                        }
                        Some(Nav::Down) => {
                            m.nav(false, true);
                            game_menu::Pick::None
                        }
                        // Left / Right move between columns in a wide list; otherwise they open / go back.
                        Some(Nav::Right) if m.popup.side(true) => game_menu::Pick::None,
                        Some(Nav::Left) if m.popup.side(false) => game_menu::Pick::None,
                        Some(Nav::Accept | Nav::Right) => m.accept(),
                        Some(Nav::Back | Nav::Menu | Nav::Left) => m.back(),
                        _ => game_menu::Pick::None,
                    };
                    let game = m.game.clone();
                    use game_menu::Pick;
                    match pick {
                        Pick::None => {}
                        Pick::Close => app.game_menu = None,
                        Pick::Play => {
                            app.game_menu = None;
                            if let Some(m) = app.launch(&audio) {
                                next = Some(m);
                            }
                        }
                        Pick::Profile(p) => {
                            if let Err(e) = profiles::set_favorite(&game, &p) {
                                app.toast(e);
                            }
                            app.toast(format!("{}: playing save “{}”", game.title, profiles::label(&game, &p)));
                        }
                        Pick::NewSave => {
                            app.game_menu = None;
                            match profiles::create(&game, "Save", None) {
                                Ok(n) => {
                                    if let Err(e) = profiles::set_favorite(&game, &n) {
                                        app.toast(e);
                                    }
                                    next = Some(Mode::Saves(Box::new(saves_ui::SavesView::nickname_for(app.lib.clone(), game, n))));
                                }
                                Err(e) => app.toast(e),
                            }
                        }
                        Pick::ProfilesScreen => {
                            app.game_menu = None;
                            next = Some(Mode::Saves(Box::new(saves_ui::SavesView::profiles_for(app.lib.clone(), game))));
                        }
                        Pick::Gifts => {
                            app.game_menu = None;
                            next = Some(Mode::Saves(Box::new(saves_ui::SavesView::gifts_for(app.lib.clone(), game))));
                        }
                        Pick::CuteCharm => {
                            app.game_menu = None;
                            next = Some(Mode::Saves(Box::new(saves_ui::SavesView::cutecharm_for(app.lib.clone(), game))));
                        }
                        Pick::Bank => {
                            app.game_menu = None;
                            let mut view = bank_ui::BankView::new(bank::scan(&app.lib), app.lib.clone());
                            view.show_game(&game.title);
                            next = Some(Mode::Bank(Box::new(view)));
                        }
                        Pick::Route => {
                            app.game_menu = None;
                            next = Some(Mode::Route(Box::new(route_ui::RouteView::new(&game))));
                        }
                        Pick::Controls => {
                            app.game_menu = None;
                            next = Some(Mode::Controls(Box::new(controls_ui::ControlsView::new(app.lib.clone(), Some(game.title.clone())))));
                        }
                        Pick::DriveSync | Pick::DriveSyncAll => {
                            app.game_menu = None;
                            if app.drive_rx.is_some() {
                                app.toast("Google Drive sync is already running");
                            } else {
                                let games: Vec<config::Game> = if matches!(pick, Pick::DriveSync) {
                                    vec![game.clone()]
                                } else {
                                    app.lib.games.iter().filter(|g| profiles::supported(g)).cloned().collect()
                                };
                                app.toast(if gdrive::linked().is_some() { "Syncing with Google Drive…" } else { "Asking Google for a sign-in code…" });
                                app.drive_rx = Some(gdrive::start(games));
                            }
                        }
                        Pick::DriveUnlink => {
                            app.game_menu = None;
                            match gdrive::unlink() {
                                Ok(()) => app.toast("Google Drive unlinked on this device (the saves stay on Drive)"),
                                Err(e) => app.toast(format!("Couldn't unlink Google Drive: {e}")),
                            }
                        }
                        Pick::Art => {
                            app.game_menu = None;
                            next = Some(Mode::Add(Box::new(add_ui::AddView::art_for(app.lib.clone(), game))));
                        }
                        Pick::Rename => {
                            app.game_menu = None;
                            next = Some(Mode::Add(Box::new(add_ui::AddView::rename(app.lib.clone(), game))));
                        }
                        Pick::ShowFile => {
                            app.game_menu = None;
                            let p = expand(&game.path);
                            let dir = if p.is_dir() { p.clone() } else { p.parent().map(Path::to_path_buf).unwrap_or(p.clone()) };
                            match Command::new(if cfg!(target_os = "macos") { "open" } else if cfg!(windows) { "explorer" } else { "xdg-open" }).arg(&dir).spawn() {
                                Ok(_) => app.toast(format!("Opened {}", dir.display())),
                                Err(e) => app.toast(format!("Couldn't open the file manager: {e}")),
                            }
                        }
                        Pick::Remove(trash) => {
                            app.game_menu = None;
                            match add_ui::remove(&game, trash) {
                                Ok(msg) => {
                                    app.reload(None);
                                    app.notice = Some(msg);
                                }
                                Err(e) => app.notice = Some(format!("Nothing was removed: {e}")),
                            }
                        }
                    }
                }
                Mode::Route(v) => {
                    let act = match nav {
                        Some(Nav::Alt) => {
                            v.toggle_shiny();
                            route_ui::Act::None
                        }
                        Some(n) => v.nav(n == Nav::Up, n == Nav::Down, n == Nav::Left, n == Nav::Right, matches!(n, Nav::Back | Nav::Menu)),
                        None => route_ui::Act::None,
                    };
                    if let route_ui::Act::Close = act {
                        next = Some(Mode::Library);
                    }
                }
                Mode::Library => {
                    match nav {
                        Some(d @ (Nav::Left | Nav::Right | Nav::Up | Nav::Down)) => app.navigate(d),
                        Some(Nav::Accept) if app.quit_confirm => break 'main,
                        Some(Nav::Accept) => {
                            if let Some(g) = app.lib.games.get(app.sel).cloned() {
                                let prof = app.profile_of(&g);
                                let (x, y, w, _) = app.sel_card;
                                app.game_menu = Some(game_menu::GameMenu::new(g, prof, (x + w + 18.0, y)));
                            }
                        }
                        Some(Nav::Back) => app.quit_confirm = false,
                        Some(Nav::Menu) => app.quit_confirm = !app.quit_confirm,
                        Some(Nav::Settings) => next = Some(Mode::Settings(Box::new(settings_ui::SettingsView::new()))),
                        Some(Nav::Saves) => {
                            let cur = app.lib.games.get(app.sel).cloned();
                            next = Some(Mode::Saves(Box::new(saves_ui::SavesView::new(app.lib.clone(), cur))));
                        }
                        Some(d @ (Nav::PrevSave | Nav::NextSave)) => app.cycle_profile(d == Nav::NextSave),
                        Some(Nav::Add) => {
                            let cur = app.lib.games.get(app.sel).cloned();
                            next = Some(Mode::Add(Box::new(add_ui::AddView::new(app.lib.clone(), cur))));
                        }
                        Some(Nav::Alt) => {
                            let view = bank_ui::BankView::new(bank::scan(&app.lib), app.lib.clone());
                            let n = view.backups_made();
                            if n > 0 {
                                app.toast(format!("Backed up {n} save{}", if n == 1 { "" } else { "s" }));
                            }
                            next = Some(Mode::Bank(Box::new(view)));
                        }
                        _ => {}
                    }
                }
                Mode::Saves(v) => {
                    let act = match nav {
                        Some(Nav::Accept) => v.accept(),
                        Some(n) => v.nav(n == Nav::Up, n == Nav::Down, matches!(n, Nav::Back | Nav::Menu | Nav::Saves)),
                        None => saves_ui::Act::None,
                    };
                    if matches!(act, saves_ui::Act::Close) || std::mem::take(&mut v.close_now) {
                        next = Some(Mode::Library);
                    }
                }
                Mode::Settings(v) => {
                    if v.typing && v.text_event(&ev) {
                        continue;
                    }
                    let act = match nav {
                        Some(Nav::Accept) => v.accept(&app.lib),
                        Some(n @ (Nav::Left | Nav::Right)) => {
                            v.popup_side(n == Nav::Right);
                            settings_ui::Act::None
                        }
                        Some(n) => v.nav(n == Nav::Up, n == Nav::Down, matches!(n, Nav::Back | Nav::Menu | Nav::Settings), &app.lib),
                        None => settings_ui::Act::None,
                    };
                    match act {
                        settings_ui::Act::Close => next = Some(Mode::Library),
                        settings_ui::Act::Controls => next = Some(Mode::Controls(Box::new(controls_ui::ControlsView::new(app.lib.clone(), None)))),
                        settings_ui::Act::Import => next = Some(Mode::Add(Box::new(add_ui::AddView::import_system_files(app.lib.clone())))),
                        settings_ui::Act::AddFolder => next = Some(Mode::Add(Box::new(add_ui::AddView::pick_game_folder(app.lib.clone())))),
                        settings_ui::Act::MoveFolder => {
                            app.folder_ask = true;
                            next = Some(Mode::Library);
                        }
                        settings_ui::Act::Restart => match update::restart() {
                            Ok(()) => break 'main,
                            Err(e) => app.toast(e),
                        },
                        settings_ui::Act::None => {}
                    }
                    if let Some(sync) = v.drive.take() {
                        let only_link = std::mem::take(&mut v.drive_link_only);
                        if !sync {
                            match gdrive::unlink() {
                                Ok(()) => app.toast("Google Drive unlinked on this device (the saves stay on Drive)"),
                                Err(e) => app.toast(format!("Couldn't unlink Google Drive: {e}")),
                            }
                        } else if app.drive_rx.is_some() {
                            app.toast("Google Drive sync is already running");
                        } else {
                            let games: Vec<config::Game> = if only_link { Vec::new() } else { app.lib.games.iter().filter(|g| profiles::supported(g)).cloned().collect() };
                            app.toast(if gdrive::linked().is_some() { "Syncing with Google Drive…" } else { "Asking Google for a sign-in code…" });
                            app.drive_rx = Some(gdrive::start(games));
                        }
                    }
                }
                Mode::Controls(v) => {
                    // Waiting for a new binding: every key / button goes to the capture.
                    if v.capture_event(&ev) {
                        continue;
                    }
                    let act = match nav {
                        Some(Nav::Accept) => v.accept(),
                        Some(Nav::Add) => {
                            v.clear();
                            controls_ui::Act::None
                        }
                        Some(Nav::Alt) => {
                            v.use_default();
                            controls_ui::Act::None
                        }
                        Some(n @ (Nav::Left | Nav::Right)) => {
                            v.popup_side(n == Nav::Right);
                            controls_ui::Act::None
                        }
                        Some(n) => v.nav(n == Nav::Up, n == Nav::Down, matches!(n, Nav::Back | Nav::Menu | Nav::Settings)),
                        None => controls_ui::Act::None,
                    };
                    if let controls_ui::Act::Close = act {
                        let mut sv = settings_ui::SettingsView::new();
                        sv.select_label("Controls…", &app.lib);
                        next = Some(Mode::Settings(Box::new(sv)));
                    }
                }
                Mode::Add(v) => {
                    if v.typing && v.text_event(&ev) {
                        continue;
                    }
                    // Space (keyboard) or X (controller) ticks a file to add several at once.
                    if let Event::KeyDown { keycode: Some(Keycode::Space), repeat: false, .. } = &ev {
                        v.toggle_mark();
                        continue;
                    }
                    let act = match nav {
                        Some(Nav::Accept) => v.accept(),
                        Some(Nav::Add) => {
                            v.toggle_mark();
                            add_ui::Act::None
                        }
                        Some(Nav::Alt) => {
                            v.toggle_all();
                            add_ui::Act::None
                        }
                        Some(Nav::Menu) => v.escape(),
                        Some(n) => v.nav(n == Nav::Up, n == Nav::Down, n == Nav::Left, n == Nav::Right, n == Nav::Back),
                        None => add_ui::Act::None,
                    };
                    if matches!(act, add_ui::Act::Close) || v.close_now || (v.direct && v.at_home()) {
                        if let Some(t) = v.reload.take() {
                            // A rename moves play time to the new title on disk.
                            app.stats = config::Stats::load();
                            app.reload(Some(&t));
                        }
                        if let Some(t) = v.toast.take() {
                            app.toast(t);
                        }
                        next = Some(if v.to_folders {
                            Mode::Settings(Box::new(settings_ui::SettingsView::folders(&app.lib)))
                        } else if v.from_settings {
                            let mut sv = settings_ui::SettingsView::new();
                            sv.select_label("Import console files…", &app.lib);
                            Mode::Settings(Box::new(sv))
                        } else {
                            Mode::Library
                        });
                    }
                }
                Mode::Bank(view) => {
                    if view.typing && view.text_event(&ev) {
                        continue;
                    }
                    // Dex: RB / D opens it; inside, the D-pad moves, A shows that
                    // species in the Bank, B / RB / D closes it.
                    let dex_key = matches!(&ev, Event::KeyDown { keycode: Some(Keycode::D), repeat: false, .. }) || nav == Some(Nav::NextSave);
                    if let Some(d) = view.dex.as_mut() {
                        use dex_ui::In;
                        let key_is = |k: Keycode| matches!(&ev, Event::KeyDown { keycode: Some(x), .. } if *x == k);
                        let close = key_is(Keycode::D);
                        let trig = d.trigger(&ev);
                        let input = match nav {
                            _ if close => None,
                            _ if trig.is_some() => trig,
                            _ if key_is(Keycode::F) || key_is(Keycode::Slash) => Some(In::Search),
                            _ if key_is(Keycode::PageUp) => Some(In::PageUp),
                            _ if key_is(Keycode::PageDown) => Some(In::PageDown),
                            Some(Nav::PrevSave) => Some(In::TabPrev),
                            Some(Nav::NextSave) => Some(In::TabNext),
                            Some(Nav::Saves) => Some(In::Filters),
                            Some(Nav::Up) => Some(In::Up),
                            Some(Nav::Down) => Some(In::Down),
                            Some(Nav::Left) => Some(In::Left),
                            Some(Nav::Right) => Some(In::Right),
                            Some(Nav::Accept) => Some(In::Accept),
                            Some(Nav::Back | Nav::Menu) => Some(In::Back),
                            Some(Nav::Add) => Some(In::Expand),
                            Some(Nav::Alt) => Some(In::Shiny),
                            _ => None,
                        };
                        let act = match input {
                            Some(i) => d.input(i),
                            None if close => dex_ui::Act::Close,
                            None => dex_ui::Act::None,
                        };
                        if let Some(t) = d.toast.take() {
                            app.toast(t);
                        }
                        match act {
                            dex_ui::Act::Close => view.dex = None,
                            dex_ui::Act::Show(name) => view.show_species(name),
                            dex_ui::Act::None => {}
                        }
                        continue;
                    }
                    if dex_key {
                        view.open_dex();
                        continue;
                    }
                    // Search: F or / on a keyboard, LB on a controller.
                    if matches!(&ev, Event::KeyDown { keycode: Some(Keycode::F | Keycode::Slash), repeat: false, .. }) || nav == Some(Nav::PrevSave) {
                        view.start_search();
                        continue;
                    }
                    let n = nav;
                    if n == Some(Nav::Accept) {
                        view.accept();
                    }
                    // X: re-read saves that changed since the last scan. Y: re-read every save.
                    if matches!(n, Some(Nav::Add | Nav::Alt)) {
                        let force = n == Some(Nav::Alt);
                        let info = view.rescan(force);
                        let made = view.backups_made();
                        let backed = if made > 0 { format!(" · backed up {made}") } else { String::new() };
                        app.toast(match (force, info.reread.len()) {
                            (true, k) => format!("Force rescanned all {k} saves{backed}"),
                            (false, 0) => format!("No saves changed since the last scan ({} checked)", info.unchanged),
                            (false, 1) => format!("Rescanned {} (changed) · {} unchanged{backed}", info.reread[0], info.unchanged),
                            (false, k) => format!("Rescanned {k} changed saves · {} unchanged{backed}", info.unchanged),
                        });
                        continue;
                    }
                    if let Some(t) = view.toast.take() {
                        app.toast(t);
                    }
                    // Menu (Start) / S / F1: the filter panel; View (Select) / V: list or tiles
                    // (with the filter panel open, View closes it).
                    if n == Some(Nav::Settings) || (n == Some(Nav::Saves) && view.filter_open()) {
                        view.toggle_filter();
                        continue;
                    }
                    if n == Some(Nav::Saves) {
                        view.toggle_tiles();
                        continue;
                    }
                    let act = view.nav(
                        n == Some(Nav::Up),
                        n == Some(Nav::Down),
                        n == Some(Nav::Left),
                        n == Some(Nav::Right),
                        matches!(n, Some(Nav::Back | Nav::Menu)),
                    );
                    if let bank_ui::Action::Close = act {
                        next = Some(Mode::Library);
                    }
                }
                Mode::Playing(s) => {
                    if s.nuz_view.is_some() {
                        if let Some(n) = nav {
                            s.nuz_nav(n);
                        }
                        continue;
                    }
                    if s.browse.is_some() {
                        if let Some(n) = nav {
                            s.browse_nav(n);
                        }
                        continue;
                    }
                    // A row's dropdown is open: it gets the navigation.
                    if let (Some(i), Some(p)) = (s.menu, &mut s.menu_popup) {
                        match nav {
                            Some(Nav::Up) => p.nav(true, false),
                            Some(Nav::Down) => p.nav(false, true),
                            Some(n @ (Nav::Left | Nav::Right)) => { p.side(n == Nav::Right); }
                            Some(Nav::Back | Nav::Menu) => s.menu_popup = None,
                            Some(Nav::Accept) => {
                                let choice = p.options.get(p.sel).cloned().unwrap_or_default();
                                s.menu_popup = None;
                                let item = s.menu_items()[i];
                                s.menu_choose(item, &choice);
                                if s.browse.is_some() || s.nuz_view.is_some() {
                                    s.menu = None;
                                }
                            }
                            _ => {}
                        }
                        continue;
                    }
                    // While the game runs, the Pause-menu hotkey opens the menu (see
                    // Controls); keys and buttons go to the game, not to menu navigation.
                    match (s.menu, nav) {
                        (Some(_), Some(Nav::Menu | Nav::Back)) => {
                            s.close_menu();
                        }
                        (Some(i), Some(Nav::Up)) => s.menu = Some(i.saturating_sub(1)),
                        (Some(i), Some(Nav::Down)) => s.menu = Some((i + 1).min(s.menu_items().len() - 1)),
                        (Some(i), Some(Nav::Accept)) if s.menu_options(s.menu_items()[i]).is_some() => {
                            let item = s.menu_items()[i];
                            let (opts, cur) = s.menu_options(item).unwrap_or_default();
                            if opts.len() == 1 {
                                // Only one thing to do: do it.
                                s.menu_choose(item, &opts[0]);
                                if s.browse.is_some() || s.nuz_view.is_some() {
                                    s.menu = None;
                                }
                            } else if !opts.is_empty() {
                                s.menu_popup = Some(ui::Popup::new(i, opts, cur));
                            }
                        }
                        (Some(i), Some(Nav::Accept)) => match s.menu_items()[i] {
                            "Resume" => {
                                s.close_menu();
                            }
                            "Load state" => {
                                let m = s.load_state(None);
                                app.toast(m);
                                s.close_menu();
                            }
                            "Set as artwork" => {
                                let title = app.lib.games[s.idx].title.clone();
                                match s.screen_art(&title) {
                                    Ok(()) => {
                                        app.toast("Saved this screen as the game's artwork");
                                        app.art_dirty = true;
                                    }
                                    Err(e) => app.toast(format!("Couldn't save artwork: {e}")),
                                }
                            }
                            "Reset" => {
                                s.reset();
                                s.close_menu();
                            }
                            _ => next = Some(Mode::Library),
                        },
                        _ => {}
                    }
                }
                Mode::External { .. } => {}
            }
        }

        // Test hook: LANTERN_TEST_RELAUNCH="game_index@seconds" starts another game from the library.
        if let (Mode::Library, Ok(spec)) = (&mode, std::env::var("LANTERN_TEST_RELAUNCH")) {
            if let Some((gi, t)) = spec.split_once('@') {
                let (gi, t) = (gi.parse::<usize>().unwrap_or(0), t.parse::<f32>().unwrap_or(f32::MAX));
                if t0.elapsed().as_secs_f32() >= t && app.sel != gi + 1000 {
                    app.select_game(gi);
                    if let Some(m) = app.launch(&audio) {
                        next = Some(m);
                    }
                    std::env::remove_var("LANTERN_TEST_RELAUNCH");
                }
            }
        }
        if let (Mode::Playing(_), Ok(t)) = (&mode, std::env::var("LANTERN_TEST_QUIT_AT")) {
            if t0.elapsed().as_secs_f32() >= t.parse::<f32>().unwrap_or(f32::MAX) && next.is_none() {
                eprintln!("lantern: test quitting to library");
                next = Some(Mode::Library);
            }
        }
        if !dropped.is_empty() && next.is_none() {
            let ready = match &mode {
                Mode::Library => true,
                Mode::Add(v) => v.at_home() && !v.from_settings,
                _ => false,
            };
            if ready {
                next = Some(Mode::Add(Box::new(add_ui::AddView::dropped(app.lib.clone(), dropped))));
            } else {
                app.toast("Go back to the library to add games");
            }
        }
        if let Some(m) = next {
            if let Mode::Playing(s) = &mode {
                let title = app.lib.games[s.idx].title.clone();
                let secs = s.played_secs();
                app.stats.add(&title, secs);
            }
            let had_gl = matches!(&mode, Mode::Playing(s) if s.gl.is_some());
            mode = m; // dropping a Session unloads the core and writes the save
            if had_gl {
                // A GPU core (Azahar) leaves the window's OpenGL state broken for SDL's
                // renderer when it shuts down (every image drew as a white box), so build a
                // fresh window and renderer, with SDL's default GL settings, and reload art.
                let attr = video.gl_attr();
                attr.set_context_profile(sdl2::video::GLProfile::Compatibility);
                attr.set_context_version(2, 1);
                attr.set_share_with_current_context(false);
                let fullscreen = app.gfx.canvas.window().fullscreen_state() != FullscreenType::Off;
                match make_gfx(&video, !fullscreen) {
                    Ok(g) => {
                        drop(std::mem::replace(&mut app.gfx, g));
                        app.arts = load_arts(&app.gfx, &app.lib.games);
                    }
                    Err(e) => eprintln!("lantern: could not rebuild the window after the game ({e})"),
                }
            }
            if matches!(mode, Mode::Library) && app.art_dirty {
                app.art_dirty = false;
                let t = app.lib.games.get(app.sel).map(|g| g.title.clone());
                app.reload(t.as_deref());
            }
            last = Instant::now();
            continue;
        }

        drop(input_step);
        let draw_step = diag::step(match mode {
            Mode::Library => "drawing the library",
            Mode::Playing(_) => "running the game",
            Mode::External { .. } => "running a PC game",
            Mode::Bank(ref v) if v.dex.is_some() => "drawing the Dex",
            Mode::Bank(_) => "drawing the Bank",
            Mode::Add(_) => "drawing Add game",
            Mode::Settings(_) => "drawing Settings",
            Mode::Controls(_) => "drawing Controls",
            Mode::Saves(_) => "drawing Saves",
            Mode::Route(_) => "drawing the route guide",
        });
        // Test hook: LANTERN_TEST_STALL="<at seconds>:<for seconds>" blocks the main
        // thread once (inside a marked step), to check the log's freeze report.
        if let Some((at, secs)) = std::env::var("LANTERN_TEST_STALL").ok().and_then(|v| v.split_once(':').and_then(|(a, b)| Some((a.parse::<f32>().ok()?, b.parse::<f32>().ok()?)))) {
            if t0.elapsed().as_secs_f32() >= at {
                std::env::remove_var("LANTERN_TEST_STALL");
                let _s = diag::step("test stall");
                std::thread::sleep(Duration::from_secs_f32(secs));
            }
        }
        app.gfx.hits.clear();
        app.gfx.field = None;
        if let Some(m) = spritefetch::take_finished() {
            app.toast(m);
        }
        match &mut mode {
            Mode::Library => app.draw_library(dt),
            Mode::Route(v) => v.draw(&mut app.gfx, dt, xbox),
            Mode::Bank(view) => {
                view.draw(&mut app.gfx, dt, xbox);
                if view.typing != video.text_input().is_active() {
                    if view.typing { video.text_input().start() } else { video.text_input().stop() }
                }
            }
            Mode::Saves(v) => {
                if v.want_paste {
                    let clip = video.clipboard().clipboard_text().ok();
                    v.paste(clip);
                }
                v.draw(&mut app.gfx, dt, xbox);
                if let Some(t) = v.toast.take() {
                    app.toast(t);
                }
                v.changed = false;
                if v.typing != video.text_input().is_active() {
                    if v.typing { video.text_input().start() } else { video.text_input().stop() }
                }
            }
            Mode::Settings(v) => {
                if v.want_paste {
                    let clip = video.clipboard().clipboard_text().ok();
                    v.paste(clip);
                }
                if v.reload {
                    v.reload = false;
                    let t = app.lib.games.get(app.sel).map(|g| g.title.clone());
                    app.reload(t.as_deref());
                }
                v.draw(&mut app.gfx, &app.lib, xbox);
                if let Some(t) = v.toast.take() {
                    app.toast(t);
                }
                let want = v.typing;
                if want != video.text_input().is_active() {
                    if want { video.text_input().start() } else { video.text_input().stop() }
                }
            }
            Mode::Controls(v) => {
                if v.reload {
                    v.reload = false;
                    let t = app.lib.games.get(app.sel).map(|g| g.title.clone());
                    app.reload(t.as_deref());
                    v.set_library(app.lib.clone());
                }
                v.draw(&mut app.gfx, dt, xbox);
                if let Some(t) = v.toast.take() {
                    app.toast(t);
                }
            }
            Mode::Add(v) => {
                v.draw(&mut app.gfx, dt, xbox);
                if let Some(t) = v.toast.take() {
                    app.toast(t);
                }
                if let Some(title) = v.reload.take() {
                    app.reload(Some(&title));
                    v.set_library(app.lib.clone());
                }
                let want = v.typing;
                if want != video.text_input().is_active() {
                    if want { video.text_input().start() } else { video.text_input().stop() }
                }
            }
            Mode::Playing(s) => {
                // Test hook: LANTERN_TEST_MENU_AT=<seconds> opens the pause menu once.
                if let Some(at) = std::env::var("LANTERN_TEST_MENU_AT").ok().and_then(|v| v.parse::<f32>().ok()) {
                    if s.menu.is_none() && t0.elapsed().as_secs_f32() >= at {
                        std::env::remove_var("LANTERN_TEST_MENU_AT");
                        s.menu = Some(0);
                        s.audio.pause();
                    }
                }
                // Test hook: LANTERN_TEST_STATE_AT=<seconds> loads the save state once.
                if let Some(at) = std::env::var("LANTERN_TEST_STATE_AT").ok().and_then(|v| v.parse::<f32>().ok()) {
                    if t0.elapsed().as_secs_f32() >= at {
                        std::env::remove_var("LANTERN_TEST_STATE_AT");
                        eprintln!("lantern: {}", s.load_state(None));
                    }
                }
                // Test hooks: LANTERN_TEST_HUNT="games@seconds" starts a shiny hunt;
                // LANTERN_TEST_HUNT_KEEP="game@seconds" keeps one of its games.
                for (var, start) in [("LANTERN_TEST_HUNT", true), ("LANTERN_TEST_HUNT_KEEP", false)] {
                    let Some((n, at)) = std::env::var(var).ok().and_then(|v| {
                        let (n, at) = v.split_once('@')?;
                        Some((n.parse::<usize>().ok()?, at.parse::<f32>().ok()?))
                    }) else { continue };
                    if t0.elapsed().as_secs_f32() >= at {
                        std::env::remove_var(var);
                        let msg = if start {
                            s.start_hunt(n).map(|_| format!("hunt started: {n}")).unwrap_or_else(|e| e)
                        } else {
                            s.stop_hunt(n)
                        };
                        eprintln!("lantern: {msg}");
                    }
                }
                if s.menu.is_none() {
                    // The game is laid out in output pixels; on a scaled display (HiDPI)
                    // the mouse comes in window coordinates, so convert it first.
                    let ms = events.mouse_state();
                    let (ww, wh) = app.gfx.canvas.window().size();
                    let (ow, oh) = app.gfx.canvas.output_size().unwrap_or((ww, wh));
                    let (mx, my) = (ms.x() * ow as i32 / ww.max(1) as i32, ms.y() * oh as i32 / wh.max(1) as i32);
                    let fired = s.sample_input(&events.keyboard_state(), &pads, (mx, my, ms.left()));
                    for h in fired {
                        match h {
                            "menu" => {
                                s.menu = Some(0);
                                s.audio.pause();
                            }
                            "ff_toggle" => {
                                s.ff = if s.ff.is_some() { None } else { Some(settings::get().ff_speed) };
                                s.ff_acc = 0.0;
                                app.toast(match s.ff {
                                    Some(v) => format!("Fast-forward on ({})", settings::ff_label(v)),
                                    None => "Fast-forward off".into(),
                                });
                            }
                            "reset" => {
                                s.reset();
                                app.toast("Soft reset");
                            }
                            "save_state" => s.open_save_slots(),
                            "load_state" => {
                                let m = s.load_state(None);
                                app.toast(m);
                            }
                            "route_panel" => s.cycle_hud(),
                            "hunt_count" => match s.counter.active() {
                                Some(_) => s.counter.add(1),
                                None => app.toast("No hunt counter: start one in Pause → Hunt counter"),
                            },
                            "swap_screens" => s.ds_swap = !s.ds_swap,
                            "fullscreen" => {
                                let w = app.gfx.canvas.window_mut();
                                let ft = if w.fullscreen_state() == FullscreenType::Off { FullscreenType::Desktop } else { FullscreenType::Off };
                                let _ = w.set_fullscreen(ft);
                            }
                            _ => {}
                        }
                    }
                    if s.step(s.ff_hold) == 0 {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    s.guide.poll(&mut s.core);
                    for m in s.poll_battle() {
                        app.toast(m);
                    }
                    for m in retro::with_host(|h| std::mem::take(&mut h.messages)).unwrap_or_default() {
                        app.toast(m);
                    }
                }
                if let Some(t) = s.note.take() {
                    app.toast(t);
                }
                s.upload(&mut app.gfx);
                let title = app.lib.games[s.idx].title.clone();
                s.draw(&mut app.gfx, &title);
            }
            Mode::External { .. } => {}
        }
        if let Some(rx) = app.drive_rx.take() {
            let mut keep = true;
            while let Ok(m) = rx.try_recv() {
                match m {
                    gdrive::Msg::Code { url, code } => {
                        app.notice_link = Some((url.clone(), code.clone()));
                        app.toast = None;
                        app.notice = Some(format!(
                            "Link Google Drive\nTap or click the button (it copies the code), or open {} on your phone, and enter:\n          Code:  {code}\nTip: use a new Google account made just for Lantern saves, so nothing else is shared.\nLantern carries on by itself once you allow it (this message can be closed).", url.trim_start_matches("https://").trim_start_matches("www.")
                        ));
                    }
                    gdrive::Msg::Progress(t) => app.toast(t),
                    gdrive::Msg::Done(t) => {
                        keep = false;
                        if app.notice.as_deref().is_some_and(|n| n.starts_with("Link Google Drive")) {
                            app.notice = None;
                        }
                        app.toast(t);
                    }
                    gdrive::Msg::Failed(e) => {
                        keep = false;
                        app.notice_link = None;
                        app.toast = None;
                        app.notice = Some(format!("Google Drive sync didn't finish:\n{e}"));
                    }
                }
            }
            if keep {
                app.drive_rx = Some(rx);
            }
        }
        if typing(&mode) {
            let f = app.gfx.field;
            app.osk.draw(&mut app.gfx, f, xbox);
        } else {
            app.osk.reset();
        }
        app.draw_notice();
        app.draw_folder_ask();
        app.draw_toast();
        if let Some(path) = &shot {
            if t0.elapsed().as_secs_f32() >= shot_secs {
                if let Some(img) = app.gfx.screenshot() {
                    let _ = img.save(path);
                }
                // Test hook: LANTERN_DUMP_RAM=prefix writes main RAM (and GBA IWRAM) to prefix.ewram / prefix.iwram.
                if let (Ok(dump), Mode::Playing(s)) = (std::env::var("LANTERN_DUMP_RAM"), &mut mode) {
                    for (ext, at, len) in [("ewram", 0x0200_0000u32, 0x40_0000usize), ("ewram", 0x0200_0000, 0x4_0000), ("iwram", 0x0300_0000, 0x8000)] {
                        let mut buf = vec![0u8; len];
                        let path = format!("{dump}.{ext}");
                        if s.core.read_mem(at, &mut buf) && (ext == "iwram" || !std::path::Path::new(&path).exists()) {
                            let _ = std::fs::write(&path, &buf);
                        }
                    }
                }
                if let (Ok(dump), Mode::Playing(_)) = (std::env::var("LANTERN_DUMP_FRAME"), &mode) {
                    retro::with_host(|h| {
                        if h.frame_32bit {
                            let px: Vec<u8> = h.frame.chunks(4).flat_map(|p| [p[2], p[1], p[0], 255]).collect();
                            if let Some(img) = image::RgbaImage::from_raw(h.frame_w, h.frame_h, px) { let _ = img.save(&dump); }
                        } else {
                            let px: Vec<u8> = h.frame.chunks(2).flat_map(|p| {
                                let v = u16::from_le_bytes([p[0], p[1]]);
                                [((v >> 11) << 3) as u8, (((v >> 5) & 63) << 2) as u8, ((v & 31) << 3) as u8, 255]
                            }).collect();
                            if let Some(img) = image::RgbaImage::from_raw(h.frame_w, h.frame_h, px) { let _ = img.save(&dump); }
                        }
                    });
                }
                break 'main;
            }
        }
        drop(draw_step);
        let _present = diag::step("presenting the frame");
        app.gfx.present();
        drop(_present);
        // Settings → Frame rate limit: wait out the rest of this frame's time.
        let cap = settings::get().fps_cap;
        if cap > 0 {
            let frame = Duration::from_secs_f64(1.0 / cap as f64);
            let now = Instant::now();
            if next_frame > now {
                std::thread::sleep(next_frame - now);
            }
            next_frame = (next_frame + frame).max(Instant::now());
        }
    }

    if let Mode::Playing(s) = &mode {
        let title = app.lib.games[s.idx].title.clone();
        app.stats.add(&title, s.played_secs());
    }
    drop(mode);
    Ok(())
}

#[cfg(test)]
mod title_case_tests {
    use super::title_case;

    #[test]
    fn buttons_read_as_titles() {
        assert_eq!(title_case("Load state"), "Load State");
        assert_eq!(title_case("Quit to library"), "Quit to Library");
        assert_eq!(title_case("Import Console files…"), "Import Console Files…");
        assert_eq!(title_case("Fast-forward speed"), "Fast-Forward Speed");
        assert_eq!(title_case("Speed: 3×"), "Speed: 3×");
        assert_eq!(title_case("PokéSprite gen 8"), "PokéSprite Gen 8");
        assert_eq!(title_case("✓  FireRed"), "✓  FireRed");
        assert_eq!(title_case("Route guide: panel shown"), "Route Guide: Panel Shown");
    }
}

