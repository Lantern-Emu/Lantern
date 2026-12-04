//! Shiny-hunt grid: extra copies of the game you're playing, shown beside it and
//! driven by the same buttons, so every soft reset checks several Pokémon at once.
//!
//! Each copy runs on its own thread from its own copy of the core library (a core
//! keeps its emulator in globals, so two copies of one library would share a console).
//! A copy gets the player's input a few frames late, copy k by `k * LAG` frames.
//! Shininess comes from a random number fixed by exact timing (Gen 3 from the title-
//! screen timer, Gen 4/5 from the clock and the frames before Continue), so pressing
//! the same buttons on different frames gives each copy a different Pokémon; copies
//! that got identical input would all show the same one.
//!
//! Copies start from a snapshot of the game, never write its save (each has its own
//! scratch save folder), and play no sound. "Keep copy k" moves that copy's game and
//! save memory into the real game, which saves as usual.
//!
//! Each copy also reads its own battles, so a shiny in any game can pause the hunt.

use crate::battle;
use crate::retro;
use crate::routes::PartyMon;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// Frames between one copy's input and the next copy's (7 frames ≈ 0.12 s at 60 fps).
pub const LAG: usize = 7;
/// Choices for the total number of games on screen, the real one included.
pub const SIZES: [usize; 4] = [2, 4, 6, 9];

/// One frame of input, as given to a core.
#[derive(Clone, Copy, Default)]
pub struct Input {
    pub buttons: u16,
    pub analog: [[i16; 2]; 2],
    pub pointer: (i16, i16, bool),
}

/// What's needed to start another copy of the running game.
#[derive(Clone)]
pub struct Source {
    pub core_path: PathBuf,
    pub rom: PathBuf,
    pub sys_dir: PathBuf,
    pub overrides: HashMap<String, String>,
    /// Reads the game's battles (each copy gets its own).
    pub battles: battle::Reader,
}

/// A copy's latest picture: tightly packed RGB565 or XRGB8888.
pub struct Frame {
    pub data: Vec<u8>,
    pub w: u32,
    pub h: u32,
    pub is32: bool,
}

enum Job {
    Run(Vec<Input>),
    Reset,
    LoadState(Arc<Vec<u8>>),
    Snapshot,
    /// The player's party, which tells their side of a battle from the other.
    Party(Vec<PartyMon>),
}

enum Reply {
    Ready(Result<(), String>),
    /// The latest picture, and a shiny wild Pokémon met since the last one.
    Frame(Option<Frame>, Option<PartyMon>),
    Snapshot { state: Option<Vec<u8>>, sram: Option<Vec<u8>> },
}

struct Twin {
    tx: Option<Sender<Job>>,
    rx: Receiver<Reply>,
    thread: Option<JoinHandle<()>>,
    /// A Run was sent and its picture not collected yet.
    busy: bool,
    lag: usize,
    pub frame: Option<Frame>,
    pub fresh: bool,
    /// A shiny wild Pokémon this copy met, not yet taken.
    shiny: Option<PartyMon>,
}

pub struct Hunt {
    copies: Vec<Twin>,
    /// Input of the game's recent frames; `history[i]` is frame `base + i`.
    history: VecDeque<Input>,
    base: usize,
    /// Frames the game has run since the hunt started.
    frames: usize,
    /// The party last handed to the copies (personality values).
    party: Vec<u32>,
}

impl Hunt {
    /// Starts `extra` copies of the game from `state` (a save state of it) and its save
    /// memory `sram`. Blocks until all are running.
    pub fn start(src: &Source, extra: usize, state: Vec<u8>, sram: Option<Vec<u8>>) -> Result<Hunt, String> {
        let extra = extra.min(retro::SLOTS - 1);
        let state = Arc::new(state);
        let sram = Arc::new(sram);
        let mut copies = Vec::new();
        for k in 1..=extra {
            let lib = core_copy(&src.core_path, k)?;
            let save_dir = crate::config::data_dir().join("hunt").join(format!("saves-{k}"));
            let _ = std::fs::create_dir_all(&save_dir);
            copy_core_settings(&save_dir);
            let (jtx, jrx) = channel::<Job>();
            let (rtx, rrx) = channel::<Reply>();
            let (src, state, sram) = (src.clone(), state.clone(), sram.clone());
            let thread = std::thread::Builder::new()
                .name(format!("hunt-{k}"))
                .spawn(move || worker(k, lib, save_dir, src, state, sram, jrx, rtx))
                .map_err(|e| format!("could not start copy {}: {e}", k + 1))?;
            copies.push(Twin { tx: Some(jtx), rx: rrx, thread: Some(thread), busy: false, lag: k * LAG, frame: None, fresh: false, shiny: None });
        }
        let hunt = Hunt { copies, history: VecDeque::new(), base: 0, frames: 0, party: Vec::new() };
        for (i, c) in hunt.copies.iter().enumerate() {
            match c.rx.recv() {
                Ok(Reply::Ready(Ok(()))) => {}
                Ok(Reply::Ready(Err(e))) => return Err(format!("copy {}: {e}", i + 2)),
                _ => return Err(format!("copy {} stopped while starting", i + 2)),
            }
        }
        Ok(hunt)
    }

    /// How many games are on screen, the real one included.
    pub fn size(&self) -> usize {
        self.copies.len() + 1
    }

    /// Records the input the game ran one frame with.
    pub fn push(&mut self, input: Input) {
        self.history.push_back(input);
        self.frames += 1;
        let keep = self.copies.len() * LAG + 256;
        while self.history.len() > keep {
            self.history.pop_front();
            self.base += 1;
        }
    }

    /// Input the game ran with on frame `f` (nothing pressed before the hunt began).
    fn input_at(&self, f: isize) -> Input {
        if f < self.base as isize {
            return Input::default();
        }
        self.history.get(f as usize - self.base).copied().unwrap_or_default()
    }

    /// The game just ran its last `n` frames: run each copy `n` frames too, with its
    /// lagged input. Collects the pictures from the previous call first, so copies
    /// emulate while the game does.
    pub fn run(&mut self, n: usize) {
        self.collect();
        if n == 0 {
            return;
        }
        let end = self.frames as isize;
        for i in 0..self.copies.len() {
            let lag = self.copies[i].lag as isize;
            let inputs: Vec<Input> = (end - n as isize..end).map(|f| self.input_at(f - lag)).collect();
            let c = &mut self.copies[i];
            if let Some(tx) = &c.tx {
                if tx.send(Job::Run(inputs)).is_ok() {
                    c.busy = true;
                }
            }
        }
    }

    /// Waits for the copies' outstanding pictures.
    fn collect(&mut self) {
        for c in &mut self.copies {
            if !c.busy {
                continue;
            }
            c.busy = false;
            if let Ok(Reply::Frame(f, shiny)) = c.rx.recv() {
                if f.is_some() {
                    c.frame = f;
                    c.fresh = true;
                }
                c.shiny = shiny.or(c.shiny.take());
            }
        }
    }

    /// Latest picture of copy `i` (0 = the first extra copy), and whether it's new
    /// since the last call.
    pub fn frame(&mut self, i: usize) -> (Option<&Frame>, bool) {
        match self.copies.get_mut(i) {
            Some(c) => (c.frame.as_ref(), std::mem::take(&mut c.fresh)),
            None => (None, false),
        }
    }

    fn send_all(&mut self, job: impl Fn() -> Job) {
        self.collect();
        for c in &self.copies {
            if let Some(tx) = &c.tx {
                let _ = tx.send(job());
            }
        }
    }

    /// Hands the copies the player's party when it changed (copies share the save, so
    /// theirs is the same).
    pub fn set_party(&mut self, party: &[PartyMon]) {
        let pids: Vec<u32> = party.iter().map(|m| m.pid).collect();
        if pids != self.party {
            self.party = pids;
            let p = party.to_vec();
            self.send_all(|| Job::Party(p.clone()));
        }
    }

    /// Shiny wild Pokémon the copies met: each one's game number (2 = the first copy)
    /// and the Pokémon.
    pub fn take_shinies(&mut self) -> Vec<(usize, PartyMon)> {
        self.copies.iter_mut().enumerate().filter_map(|(i, c)| c.shiny.take().map(|m| (i + 2, m))).collect()
    }

    /// Soft-resets every copy (the game is reset by the caller).
    pub fn reset(&mut self) {
        self.send_all(|| Job::Reset);
    }

    /// Loads a save state into every copy.
    pub fn load_state(&mut self, state: &[u8]) {
        let st = Arc::new(state.to_vec());
        self.send_all(|| Job::LoadState(st.clone()));
    }

    /// Copy `i`'s game (save state) and save memory, to carry it into the real game.
    pub fn snapshot(&mut self, i: usize) -> Option<(Vec<u8>, Option<Vec<u8>>)> {
        self.collect();
        let c = self.copies.get(i)?;
        c.tx.as_ref()?.send(Job::Snapshot).ok()?;
        match c.rx.recv() {
            Ok(Reply::Snapshot { state: Some(s), sram }) => Some((s, sram)),
            _ => None,
        }
    }
}

impl Drop for Hunt {
    fn drop(&mut self) {
        self.collect();
        for c in &mut self.copies {
            c.tx = None; // the worker's loop ends and its core is unloaded on its thread
        }
        for c in &mut self.copies {
            if let Some(t) = c.thread.take() {
                let _ = t.join();
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn worker(
    slot: usize,
    lib: PathBuf,
    save_dir: PathBuf,
    src: Source,
    state: Arc<Vec<u8>>,
    sram: Arc<Option<Vec<u8>>>,
    jobs: Receiver<Job>,
    out: Sender<Reply>,
) {
    retro::set_slot(slot);
    let mut core = match retro::Core::load(&lib, &src.rom, &src.sys_dir, &save_dir, src.overrides.clone()) {
        Ok(c) => c,
        Err(e) => {
            let _ = out.send(Reply::Ready(Err(e)));
            return;
        }
    };
    if core.hw.is_some() {
        let _ = out.send(Reply::Ready(Err("this core draws with the graphics card; copies need a software core".into())));
        return;
    }
    if let (Some(dst), Some(bytes)) = (core.sram(), sram.as_ref()) {
        let n = bytes.len().min(dst.len());
        dst[..n].copy_from_slice(&bytes[..n]);
    }
    if !core.load_state(&state) {
        let _ = out.send(Reply::Ready(Err("the game's state could not be loaded into the copy".into())));
        return;
    }
    let _ = out.send(Reply::Ready(Ok(())));
    let mut battles = src.battles.clone();
    let mut party: Vec<PartyMon> = Vec::new();
    let mut checked = std::time::Instant::now();
    let mut wild_seen = None;
    while let Ok(job) = jobs.recv() {
        match job {
            Job::Run(inputs) => {
                for i in inputs {
                    retro::with_host(|h| {
                        h.buttons = i.buttons;
                        h.analog = i.analog;
                        h.pointer = i.pointer;
                    });
                    core.run();
                    retro::with_host(|h| {
                        h.audio.clear();
                        h.messages.clear();
                    });
                }
                let frame = retro::with_host(|h| {
                    (h.frame_dirty && h.frame_w > 0).then(|| {
                        h.frame_dirty = false;
                        Frame { data: h.frame.clone(), w: h.frame_w, h: h.frame_h, is32: h.frame_32bit }
                    })
                })
                .flatten();
                // A few times a second, like the game's own battle reading.
                let mut shiny = None;
                if checked.elapsed() >= std::time::Duration::from_millis(400) {
                    checked = std::time::Instant::now();
                    let b = battles.read(&mut core, &party);
                    if let Some(m) = b.as_ref().and_then(|b| b.wild_mon()) {
                        if wild_seen != Some(m.pid) {
                            wild_seen = Some(m.pid);
                            shiny = m.shiny.then(|| m.clone());
                        }
                    }
                }
                if out.send(Reply::Frame(frame, shiny)).is_err() {
                    break;
                }
            }
            Job::Party(p) => party = p,
            Job::Reset => core.reset(),
            Job::LoadState(st) => {
                core.load_state(&st);
            }
            Job::Snapshot => {
                let state = core.save_state();
                let sram = core.sram().map(|s| s.to_vec());
                if out.send(Reply::Snapshot { state, sram }).is_err() {
                    break;
                }
            }
        }
    }
}

/// Copy `k`'s own copy of the core library. Opening the same file twice gives the
/// same loaded library (and the same emulator globals), so each copy needs its own
/// file. Written once per run of Lantern: a library still loaded must not change.
/// Gives a copy the game's core settings: cores such as PokéDaisy keep theirs in
/// `saves/<core>/settings.ini`, and without it a copy starts with the defaults (its HUD
/// shown even when you turned it off).
fn copy_core_settings(save_dir: &Path) {
    let main = crate::config::data_dir().join("saves");
    let Ok(dirs) = std::fs::read_dir(&main) else { return };
    for d in dirs.flatten() {
        let ini = d.path().join("settings.ini");
        if ini.is_file() {
            let dst = save_dir.join(d.file_name());
            let _ = std::fs::create_dir_all(&dst);
            let _ = std::fs::copy(&ini, dst.join("settings.ini"));
        }
    }
}

fn core_copy(core: &Path, k: usize) -> Result<PathBuf, String> {
    static DONE: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);
    let dir = crate::config::data_dir().join("hunt");
    std::fs::create_dir_all(&dir).map_err(|e| format!("could not make {}: {e}", dir.display()))?;
    let stem = core.file_stem().unwrap_or_default().to_string_lossy();
    let ext = core.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let dst = dir.join(format!("{stem}-copy{k}{ext}"));
    let mut done = DONE.lock().unwrap_or_else(|e| e.into_inner());
    let done = done.get_or_insert_with(HashSet::new);
    if done.contains(&dst) {
        return Ok(dst);
    }
    // A new file (rename over the old) so a mapping left from an earlier run is untouched.
    let tmp = dir.join(format!(".{stem}-copy{k}{ext}.tmp"));
    std::fs::copy(core, &tmp).map_err(|e| format!("could not copy the core: {e}"))?;
    std::fs::rename(&tmp, &dst).map_err(|e| format!("could not copy the core: {e}"))?;
    done.insert(dst.clone());
    Ok(dst)
}
