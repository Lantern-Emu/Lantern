//! Discord Rich Presence: shows what you're playing on your Discord profile, the way
//! Minecraft mods do. See docs/DISCORD.md for the player's side of it.
//!
//! How it talks to Discord
//! -----------------------
//! The Discord app on this computer listens on a local socket (Linux / macOS:
//! `discord-ipc-0` … `discord-ipc-9` in the runtime or temp folder; Windows: the named
//! pipe `\\.\pipe\discord-ipc-N`). Nothing goes over the network from Lantern; the
//! Discord app passes the status on to Discord itself. Each message is a frame:
//!
//! ```text
//! u32 LE opcode | u32 LE length | JSON (length bytes)
//! ```
//!
//! Opcodes: 0 handshake, 1 frame (commands and replies), 2 close, 3 ping, 4 pong.
//! The handshake is `{"v":1,"client_id":"<application id>"}`; Discord answers with a
//! READY event (opcode 1), or closes (opcode 2) with a reason, e.g. an unknown
//! application id. After that, `SET_ACTIVITY` commands set the status; Discord answers
//! each one. Closing the connection clears the status.
//!
//! Threading
//! ---------
//! A background thread owns the connection. The game loop calls [`Presence::set`]
//! as often as it likes; the thread keeps only the newest status, sends it when it
//! differs from the last one sent, at most once every [`MIN_GAP`] (Discord allows 5
//! updates per 20 s), and reconnects every [`RETRY`] while Discord isn't running.
//! Dropping the [`Presence`] ends the thread, which closes the connection.
//!
//! What the status says
//! --------------------
//! [`activity`] builds it from an [`Info`] (filled from the route tracker, the
//! battle reader and the Nuzlocke run), at the detail level chosen in Settings:
//!
//! | Level   | Shows                                                              |
//! |---------|--------------------------------------------------------------------|
//! | `game`  | the game, and for how long                                         |
//! | `place` | + where you are, wild / trainer battles and what you're fighting, Nuzlocke deaths |
//! | `full`  | + your team: lead Pokémon picture, team size, every Pokémon's level on hover |

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Least time between two status updates sent to Discord.
pub const MIN_GAP: Duration = Duration::from_secs(5);
/// How often to look for Discord again while it isn't running.
pub const RETRY: Duration = Duration::from_secs(20);
/// The picture asset key used for the large image (uploaded to the Discord
/// application under Rich Presence → Art Assets, see docs/DISCORD.md).
pub const LARGE_IMAGE: &str = "lantern";

/// Detail levels (settings value, name shown in Settings).
pub const LEVELS: [(&str, &str); 4] = [
    ("off", "Off"),
    ("game", "Game only"),
    ("place", "Game, place and battles"),
    ("full", "Everything, team included"),
];

/// Where the application id is kept (Settings → Discord app ID writes it).
pub fn app_id_path() -> std::path::PathBuf {
    crate::config::config_dir().join("discord-app-id.txt")
}

/// The Discord application id: LANTERN_DISCORD_APP_ID, else the saved one.
pub fn app_id() -> Option<String> {
    std::env::var("LANTERN_DISCORD_APP_ID")
        .ok()
        .or_else(|| std::fs::read_to_string(app_id_path()).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| valid_app_id(s))
}

/// Discord ids are snowflakes: 17 to 20 digits.
pub fn valid_app_id(s: &str) -> bool {
    (17..=20).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
}

// ---- what to show ----------------------------------------------------------------

/// One party Pokémon, as the status shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Member {
    pub name: String,
    pub species: u16,
    pub level: u8,
    pub hp: u16,
    pub max_hp: u16,
    pub shiny: bool,
    /// Dead in the Nuzlocke run.
    pub dead: bool,
}

/// The battle, as the status shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Fight {
    pub wild: bool,
    pub foe: String,
    pub level: u8,
    /// A trainer's Pokémon still standing.
    pub left: usize,
}

/// Everything the status can say.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Info {
    pub game: String,
    pub place: Option<String>,
    pub party: Vec<Member>,
    pub battle: Option<Fight>,
    /// Nuzlocke: Some((deaths, wiped, over)).
    pub nuzlocke: Option<(usize, bool, bool)>,
    /// When the game started (Unix seconds), for the "elapsed" timer.
    pub started: u64,
    /// "game", "place" or "full".
    pub level: String,
}

/// Seconds since 1970, for [`Info::started`].
pub fn now_unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Cuts text to Discord's limits (128 characters for most fields), on a character boundary.
fn cut(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max - 1).collect();
    out.push('…');
    out
}

/// A Pokémon's picture: PokeAPI's sprite collection on GitHub (Discord shows images
/// from https links). Only the species number goes into the link.
pub fn sprite_url(species: u16, shiny: bool) -> String {
    let s = if shiny { "shiny/" } else { "" };
    format!("https://raw.githubusercontent.com/PokeAPI/sprites/master/sprites/pokemon/{s}{species}.png")
}

/// The status for `info`, as Discord's activity object.
pub fn activity(info: &Info) -> Value {
    let place_level = info.level == "place" || info.level == "full";
    let full = info.level == "full";
    // Top line: the game, and the Nuzlocke run.
    let mut details = info.game.clone();
    if let (true, Some((deaths, wiped, over))) = (place_level, info.nuzlocke) {
        details.push_str(" · Nuzlocke");
        if wiped {
            details.push_str(" (wiped out)");
        } else if over {
            details.push_str(" (ended)");
        } else if deaths > 0 {
            details.push_str(&format!(" ({deaths} lost)"));
        }
    }
    let mut act = json!({
        "details": cut(&details, 128),
        "timestamps": { "start": info.started },
        "assets": { "large_image": LARGE_IMAGE, "large_text": cut(&info.game, 128) },
    });
    if !place_level {
        return act;
    }
    // Second line: the battle, else where you are and who leads.
    let alive: Vec<&Member> = info.party.iter().filter(|m| !m.dead && m.hp > 0).collect();
    let state = match &info.battle {
        Some(b) if b.wild => format!("Wild battle: {} Lv {}", b.foe, b.level),
        Some(b) if b.left > 1 => format!("Trainer battle: {} Lv {} ({} left)", b.foe, b.level, b.left),
        Some(b) => format!("Trainer battle: {} Lv {}", b.foe, b.level),
        None => match (&info.place, full.then(|| alive.first()).flatten()) {
            (Some(p), Some(lead)) => format!("{p} · {} Lv {}", lead.name, lead.level),
            (Some(p), None) => p.clone(),
            (None, Some(lead)) => format!("{} Lv {}", lead.name, lead.level),
            (None, None) => String::new(),
        },
    };
    let state = match (&info.battle, &info.place) {
        (Some(_), Some(p)) if state.chars().count() + p.chars().count() + 3 <= 128 => format!("{state} · {p}"),
        _ => state,
    };
    if !state.is_empty() {
        act["state"] = json!(cut(&state, 128));
    }
    if !full || info.party.is_empty() {
        return act;
    }
    // Team: "(5 of 6)" after the second line, the whole team on hover over the big
    // picture, and the lead Pokémon as the small picture.
    act["party"] = json!({ "id": "lantern-team", "size": [alive.len().max(1), 6] });
    let team: Vec<String> = info
        .party
        .iter()
        .map(|m| format!("{}{}{} {}", if m.dead { "☠" } else { "" }, if m.shiny { "★" } else { "" }, m.name, m.level))
        .collect();
    act["assets"]["large_text"] = json!(cut(&format!("{} · {}", info.game, team.join(", ")), 128));
    if let Some(lead) = alive.first().copied().or(info.party.first()) {
        act["assets"]["small_image"] = json!(sprite_url(lead.species, lead.shiny));
        let hp = if lead.max_hp > 0 { format!(" · {}/{} HP", lead.hp, lead.max_hp) } else { String::new() };
        act["assets"]["small_text"] = json!(cut(&format!("{}{} Lv {}{hp}", if lead.shiny { "★ " } else { "" }, lead.name, lead.level), 128));
    }
    act
}

// ---- the connection ----------------------------------------------------------------

#[cfg(unix)]
type Conn = std::os::unix::net::UnixStream;
#[cfg(windows)]
type Conn = std::fs::File;

/// Every place the Discord app (and the common repackagings of it) puts its socket.
#[cfg(unix)]
pub fn socket_paths() -> Vec<std::path::PathBuf> {
    let mut bases: Vec<std::path::PathBuf> = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
        .iter()
        .filter_map(|v| std::env::var_os(v).map(std::path::PathBuf::from))
        .collect();
    bases.push("/tmp".into());
    // Flatpak and Snap builds of Discord, Discord Canary and Vesktop keep it in a subfolder.
    let subs = [
        "",
        "app/com.discordapp.Discord",
        "app/com.discordapp.DiscordCanary",
        "app/dev.vencord.Vesktop",
        ".flatpak/dev.vencord.Vesktop/xdg-run",
        "snap.discord",
        "snap.discord-canary",
    ];
    let mut out = Vec::new();
    for b in &bases {
        for s in subs {
            for i in 0..10 {
                out.push(b.join(s).join(format!("discord-ipc-{i}")));
            }
        }
    }
    out
}

#[cfg(unix)]
fn open() -> Option<Conn> {
    for p in socket_paths() {
        if let Ok(c) = Conn::connect(&p) {
            let _ = c.set_read_timeout(Some(Duration::from_secs(5)));
            let _ = c.set_write_timeout(Some(Duration::from_secs(5)));
            return Some(c);
        }
    }
    None
}

#[cfg(windows)]
fn open() -> Option<Conn> {
    (0..10).find_map(|i| std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{i}")).ok())
}

fn send(c: &mut Conn, op: u32, body: &Value) -> std::io::Result<()> {
    let data = serde_json::to_vec(body)?;
    let mut frame = Vec::with_capacity(8 + data.len());
    frame.extend(op.to_le_bytes());
    frame.extend((data.len() as u32).to_le_bytes());
    frame.extend(data);
    c.write_all(&frame)
}

fn recv(c: &mut Conn) -> std::io::Result<(u32, Value)> {
    let mut head = [0u8; 8];
    c.read_exact(&mut head)?;
    let op = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
    let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
    if len > 1 << 20 {
        return Err(std::io::Error::other("Discord sent an oversized frame"));
    }
    let mut body = vec![0u8; len];
    c.read_exact(&mut body)?;
    Ok((op, serde_json::from_slice(&body).unwrap_or(Value::Null)))
}

/// Reads replies until the one to `nonce`, answering pings on the way.
fn reply(c: &mut Conn, nonce: &str) -> std::io::Result<Value> {
    loop {
        let (op, v) = recv(c)?;
        match op {
            2 => return Err(std::io::Error::other(format!("Discord closed the connection: {}", v["message"].as_str().unwrap_or("no reason")))),
            3 => send(c, 4, &v)?,
            1 if v["nonce"].as_str() == Some(nonce) => return Ok(v),
            _ => {}
        }
    }
}

/// Connects and says hello. Errors say why, for the log.
fn connect(app_id: &str) -> Result<Conn, String> {
    let mut c = open().ok_or("Discord isn't running (no discord-ipc socket found)")?;
    send(&mut c, 0, &json!({ "v": 1, "client_id": app_id })).map_err(|e| e.to_string())?;
    match recv(&mut c).map_err(|e| e.to_string())? {
        (1, v) if v["evt"] == "READY" => Ok(c),
        (2, v) => Err(format!("Discord refused the connection: {} (check the application ID in Settings)", v["message"].as_str().unwrap_or("no reason"))),
        (op, v) => Err(format!("unexpected answer from Discord (op {op}): {v}")),
    }
}

/// Sets (Some) or clears (None) the status on a connection.
fn set_activity(c: &mut Conn, act: Option<&Value>, nonce: u64) -> Result<(), String> {
    let nonce = nonce.to_string();
    let msg = json!({
        "cmd": "SET_ACTIVITY",
        "args": { "pid": std::process::id(), "activity": act },
        "nonce": nonce,
    });
    send(c, 1, &msg).map_err(|e| e.to_string())?;
    let r = reply(c, &nonce).map_err(|e| e.to_string())?;
    if r["evt"] == "ERROR" {
        return Err(format!("Discord didn't take the status: {}", r["data"]["message"].as_str().unwrap_or("no reason")));
    }
    Ok(())
}

/// The status shown on Discord while a game runs.
pub struct Presence {
    tx: Sender<Value>,
}

impl Presence {
    /// Starts the background thread for this application id.
    pub fn start(app_id: String) -> Presence {
        let (tx, rx) = channel::<Value>();
        std::thread::Builder::new()
            .name("discord".into())
            .spawn(move || worker(app_id, rx))
            .ok();
        Presence { tx }
    }

    /// Shows this status (sent when it changes, at most every [`MIN_GAP`]).
    pub fn set(&self, info: &Info) {
        let _ = self.tx.send(activity(info));
    }
}

fn worker(app_id: String, rx: Receiver<Value>) {
    let mut conn: Option<Conn> = None;
    let mut want: Option<Value> = None;
    let mut sent: Option<Value> = None;
    let mut last_send = Instant::now() - MIN_GAP;
    let mut last_try = Instant::now() - RETRY;
    let mut told = false;
    let mut nonce = 0u64;
    loop {
        // Wait for news, but wake up to send what's waiting once the gap has passed.
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(v) => want = Some(v),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break, // the game ended
        }
        while let Ok(v) = rx.try_recv() {
            want = Some(v);
        }
        if want.is_none() || want == sent || last_send.elapsed() < MIN_GAP {
            continue;
        }
        if conn.is_none() {
            if last_try.elapsed() < RETRY {
                continue;
            }
            last_try = Instant::now();
            match connect(&app_id) {
                Ok(c) => {
                    eprintln!("lantern: Discord status on");
                    conn = Some(c);
                    told = false;
                }
                Err(e) => {
                    // Say it once, not every 20 seconds.
                    if !told {
                        eprintln!("lantern: Discord status: {e}");
                        told = true;
                    }
                    continue;
                }
            }
        }
        let Some(c) = conn.as_mut() else { continue };
        nonce += 1;
        last_send = Instant::now();
        match set_activity(c, want.as_ref(), nonce) {
            Ok(()) => sent = want.clone(),
            Err(e) => {
                eprintln!("lantern: Discord status: {e}");
                conn = None; // reconnect next time
                sent = None;
            }
        }
    }
    // Closing the connection clears the status; say so politely first.
    if let Some(c) = conn.as_mut() {
        let _ = set_activity(c, None, nonce + 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(name: &str, species: u16, level: u8, hp: u16) -> Member {
        Member { name: name.into(), species, level, hp, max_hp: 100, shiny: false, dead: false }
    }

    fn info(level: &str) -> Info {
        Info {
            game: "Pokémon FireRed".into(),
            place: Some("Ruin Valley".into()),
            party: vec![member("Charizard", 6, 90, 80), member("Lapras", 131, 67, 0)],
            battle: None,
            nuzlocke: Some((2, false, false)),
            started: 1_700_000_000,
            level: level.into(),
        }
    }

    #[test]
    fn levels() {
        let g = activity(&info("game"));
        assert_eq!(g["details"], "Pokémon FireRed");
        assert!(g.get("state").is_none());
        assert!(g.get("party").is_none());

        let p = activity(&info("place"));
        assert_eq!(p["details"], "Pokémon FireRed · Nuzlocke (2 lost)");
        assert_eq!(p["state"], "Ruin Valley");
        assert!(p.get("party").is_none());

        let f = activity(&info("full"));
        assert_eq!(f["state"], "Ruin Valley · Charizard Lv 90");
        assert_eq!(f["party"]["size"], json!([1, 6]));
        assert_eq!(f["assets"]["large_text"], "Pokémon FireRed · Charizard 90, Lapras 67");
        assert_eq!(f["assets"]["small_image"], sprite_url(6, false));
        assert_eq!(f["assets"]["small_text"], "Charizard Lv 90 · 80/100 HP");
        assert_eq!(f["timestamps"]["start"], 1_700_000_000);
    }

    #[test]
    fn battles() {
        let mut i = info("place");
        i.battle = Some(Fight { wild: true, foe: "Spearow".into(), level: 44, left: 1 });
        assert_eq!(activity(&i)["state"], "Wild battle: Spearow Lv 44 · Ruin Valley");
        i.battle = Some(Fight { wild: false, foe: "Onix".into(), level: 14, left: 2 });
        assert_eq!(activity(&i)["state"], "Trainer battle: Onix Lv 14 (2 left) · Ruin Valley");
    }

    #[test]
    fn limits_and_ids() {
        let mut i = info("full");
        i.party = (0..6).map(|k| member("Abcdefghijklmnopqrstuvwxyz", 1, 50 + k, 10)).collect();
        let a = activity(&i);
        assert!(a["assets"]["large_text"].as_str().unwrap().chars().count() <= 128);
        assert!(valid_app_id("1234567890123456789"));
        assert!(!valid_app_id("12345"));
        assert!(!valid_app_id("12345678901234567a"));
    }

    /// A pretend Discord on a local socket: checks the handshake and SET_ACTIVITY frames.
    #[cfg(unix)]
    #[test]
    fn talks_to_discord() {
        use std::os::unix::net::UnixListener;
        let dir = std::env::temp_dir().join(format!("lantern-ipc-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let sock = dir.join("discord-ipc-0");
        let _ = std::fs::remove_file(&sock);
        let l = UnixListener::bind(&sock).unwrap();
        let server = std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let (op, hello) = recv(&mut s).unwrap();
            assert_eq!(op, 0);
            assert_eq!(hello["client_id"], "1234567890123456789");
            send(&mut s, 1, &json!({ "cmd": "DISPATCH", "evt": "READY" })).unwrap();
            let (op, cmd) = recv(&mut s).unwrap();
            assert_eq!(op, 1);
            assert_eq!(cmd["cmd"], "SET_ACTIVITY");
            send(&mut s, 1, &json!({ "cmd": "SET_ACTIVITY", "nonce": cmd["nonce"], "data": {} })).unwrap();
            cmd["args"]["activity"]["state"].as_str().unwrap().to_string()
        });
        std::env::set_var("XDG_RUNTIME_DIR", &dir);
        let mut c = connect("1234567890123456789").expect("connect");
        set_activity(&mut c, Some(&activity(&info("place"))), 1).expect("set");
        assert_eq!(server.join().unwrap(), "Ruin Valley");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
