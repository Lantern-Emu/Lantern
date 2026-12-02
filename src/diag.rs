//! Lantern's own log and freeze watchdog, for finding hitches and freezes after the fact.
//!
//! Everything goes to `<data dir>/logs/lantern.log` (the previous one is kept as
//! `lantern.log.1` once it passes 1 MB), and to stderr too with `LANTERN_DEBUG`:
//! - screen changes, so a log shows what led up to a problem;
//! - any frame slower than [`SLOW_FRAME_MS`], and any marked [`step`] slower than
//!   [`SLOW_STEP_MS`], with the steps it ran inside;
//! - panics, with the thread and a backtrace;
//! - freezes: when no frame has been drawn for [`FREEZE_SECS`], a watchdog thread
//!   writes what the main thread is inside and, when `gdb` or `eu-stack` is installed,
//!   every thread's stack (it lets only that one tool attach, only for that moment),
//!   then notes how long the freeze lasted once frames come again.

use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// A frame slower than this is logged.
const SLOW_FRAME_MS: f32 = 500.0;
/// A marked step slower than this is logged.
const SLOW_STEP_MS: f32 = 150.0;
/// No frame for this long counts as a freeze.
const FREEZE_SECS: f32 = 2.0;
const MAX_LOG: u64 = 1 << 20;

struct State {
    file: Option<std::fs::File>,
    path: std::path::PathBuf,
    /// The main thread's open steps (outermost first), with when each began.
    steps: Vec<(&'static str, Instant)>,
    /// The screen the last frame was on.
    screen: &'static str,
}

fn state() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(|| {
        let dir = crate::config::data_dir().join("logs");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("lantern.log");
        Mutex::new(State { file: open(&path), path, steps: Vec::new(), screen: "starting" })
    })
}

fn lock() -> std::sync::MutexGuard<'static, State> {
    state().lock().unwrap_or_else(|e| e.into_inner())
}

/// Opens the log for appending, moving a full one aside first.
fn open(path: &std::path::Path) -> Option<std::fs::File> {
    if std::fs::metadata(path).map(|m| m.len() > MAX_LOG).unwrap_or(false) {
        let _ = std::fs::rename(path, path.with_extension("log.1"));
    }
    std::fs::OpenOptions::new().create(true).append(true).open(path).ok()
}

/// Milliseconds since startup of the last frame (0: no frame yet).
static BEAT: AtomicU64 = AtomicU64::new(0);
static FROZEN: AtomicBool = AtomicBool::new(false);

fn start() -> Instant {
    static T: OnceLock<Instant> = OnceLock::new();
    *T.get_or_init(Instant::now)
}

fn is_main() -> bool {
    std::thread::current().name() == Some("main")
}

/// Writes one line to the log (and to stderr with LANTERN_DEBUG).
pub fn log(msg: impl AsRef<str>) {
    let line = format!("{} {}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S%.3f"), msg.as_ref());
    if std::env::var_os("LANTERN_DEBUG").is_some() {
        eprint!("lantern: {line}");
    }
    let mut s = lock();
    if s.file.as_ref().and_then(|f| f.metadata().ok()).map(|m| m.len() > MAX_LOG).unwrap_or(false) {
        let p = s.path.clone();
        s.file = open(&p);
    }
    if let Some(f) = s.file.as_mut() {
        let _ = f.write_all(line.as_bytes());
    }
}

/// Where the log is.
pub fn path() -> std::path::PathBuf {
    lock().path.clone()
}

/// Starts the log: a header line, panics logged, and the freeze watchdog.
pub fn init() {
    start();
    log(format!("---- Lantern {} started (pid {}) ----", crate::update::version(), std::process::id()));
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current().name().unwrap_or("unnamed").to_string();
        let bt = std::backtrace::Backtrace::force_capture();
        log(format!("PANIC on thread {thread}: {info}\n{bt}"));
        prev(info);
    }));
    let _ = std::thread::Builder::new().name("lantern-watchdog".into()).spawn(watchdog);
}

/// Called once per frame by the main loop, with the screen it's on.
pub fn frame(screen: &'static str) {
    let now = start().elapsed().as_millis() as u64;
    let last = BEAT.swap(now.max(1), Ordering::SeqCst);
    let changed = {
        let mut s = lock();
        let changed = s.screen != screen;
        s.screen = screen;
        changed.then_some(s.steps.is_empty())
    };
    if FROZEN.swap(false, Ordering::SeqCst) {
        log(format!("recovered: frames again after {:.1} s", (now - last) as f32 / 1000.0));
    } else if last > 0 && (now - last) as f32 > SLOW_FRAME_MS {
        log(format!("slow frame: {} ms on {screen}", now - last));
    }
    if changed.is_some() {
        log(format!("screen: {screen}"));
    }
}

/// A named piece of work, logged if slow. Mark one with `let _s = diag::step("…");`;
/// on the main thread the watchdog also names the steps a freeze happened inside.
pub struct Step {
    name: &'static str,
    at: Instant,
    main: bool,
}

pub fn step(name: &'static str) -> Step {
    let at = Instant::now();
    let main = is_main();
    if main {
        lock().steps.push((name, at));
    }
    Step { name, at, main }
}

impl Drop for Step {
    fn drop(&mut self) {
        let ms = self.at.elapsed().as_secs_f32() * 1000.0;
        let inside = if self.main {
            let mut s = lock();
            if let Some(i) = s.steps.iter().rposition(|(n, t)| *n == self.name && *t == self.at) {
                s.steps.truncate(i);
            }
            s.steps.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(" > ")
        } else {
            String::new()
        };
        if ms > SLOW_STEP_MS {
            let thread = std::thread::current().name().unwrap_or("unnamed").to_string();
            let within = if inside.is_empty() { String::new() } else { format!(" (inside {inside})") };
            log(format!("slow step: {} took {ms:.0} ms on {thread}{within}", self.name));
        }
    }
}

/// Watches for the main loop stopping, and says where it is when it does.
fn watchdog() {
    loop {
        std::thread::sleep(Duration::from_millis(250));
        let last = BEAT.load(Ordering::SeqCst);
        if last == 0 || FROZEN.load(Ordering::SeqCst) {
            continue;
        }
        let now = start().elapsed().as_millis() as u64;
        let gap = now.saturating_sub(last) as f32 / 1000.0;
        if gap < FREEZE_SECS {
            continue;
        }
        FROZEN.store(true, Ordering::SeqCst);
        let (screen, steps) = {
            let s = lock();
            let steps: Vec<String> = s.steps.iter().map(|(n, t)| format!("{n} ({:.1} s)", t.elapsed().as_secs_f32())).collect();
            (s.screen, steps)
        };
        let inside = if steps.is_empty() { "no marked step".to_string() } else { steps.join(" > ") };
        log(format!("FREEZE: no frame for {gap:.1} s on {screen}; main thread inside: {inside}"));
        match stacks() {
            Some(t) => log(format!("thread stacks:\n{t}")),
            None => log("(install gdb or elfutils' eu-stack to get thread stacks in this log)"),
        }
    }
}

/// Every thread's stack, from gdb or eu-stack attached to this process for a moment.
fn stacks() -> Option<String> {
    let pid = std::process::id().to_string();
    let tools: [(&str, Vec<&str>); 2] = [
        ("gdb", vec!["-p", &pid, "-batch", "-nx", "-ex", "set pagination off", "-ex", "thread apply all bt 30"]),
        ("eu-stack", vec!["-p", &pid]),
    ];
    for (tool, args) in tools {
        let Some(exe) = which(tool) else { continue };
        let _allow = AllowTrace::new();
        let mut child = std::process::Command::new(exe).args(&args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().ok()?;
        // Don't hang the watchdog on a stuck debugger.
        let t = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if t.elapsed() < Duration::from_secs(20) => std::thread::sleep(Duration::from_millis(100)),
                _ => {
                    let _ = child.kill();
                    break;
                }
            }
        }
        let out = child.wait_with_output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        if text.trim().is_empty() {
            continue;
        }
        // gdb's own chatter isn't useful; the "Thread …" blocks and frames are.
        let keep: Vec<&str> = text.lines().filter(|l| l.starts_with("Thread ") || l.starts_with('#') || l.starts_with("TID ") || l.trim_start().starts_with('#')).collect();
        if keep.is_empty() {
            return Some(text);
        }
        // One block per thread; the main thread (its id is the process id) first.
        let mut blocks: Vec<Vec<&str>> = Vec::new();
        for l in keep {
            if l.starts_with("Thread ") || l.starts_with("TID ") || blocks.is_empty() {
                blocks.push(Vec::new());
            }
            if let Some(b) = blocks.last_mut() {
                b.push(l);
            }
        }
        let is_main = |b: &Vec<&str>| b.first().is_some_and(|h| h.contains(&format!("(LWP {pid})")) || *h == format!("TID {pid}:"));
        blocks.sort_by_key(|b| !is_main(b));
        return Some(blocks.into_iter().map(|b| b.join("\n")).collect::<Vec<_>>().join("\n"));
    }
    None
}

fn which(tool: &str) -> Option<std::path::PathBuf> {
    std::env::var_os("PATH").and_then(|p| std::env::split_paths(&p).map(|d| d.join(tool)).find(|p| p.is_file()))
}

/// Linux with Yama ptrace_scope 1 only lets a process's ancestors attach to it; this lets
/// any process of the same user attach while it lives (just for the stack dump).
struct AllowTrace;

#[cfg(target_os = "linux")]
impl AllowTrace {
    fn new() -> AllowTrace {
        extern "C" {
            fn prctl(option: i32, arg2: u64, arg3: u64, arg4: u64, arg5: u64) -> i32;
        }
        const PR_SET_PTRACER: i32 = 0x5961_6d61;
        // SAFETY: prctl with PR_SET_PTRACER only changes who may trace this process.
        unsafe { prctl(PR_SET_PTRACER, u64::MAX, 0, 0, 0) };
        AllowTrace
    }
}

#[cfg(target_os = "linux")]
impl Drop for AllowTrace {
    fn drop(&mut self) {
        extern "C" {
            fn prctl(option: i32, arg2: u64, arg3: u64, arg4: u64, arg5: u64) -> i32;
        }
        const PR_SET_PTRACER: i32 = 0x5961_6d61;
        // SAFETY: as above; 0 puts back the default (ancestors only).
        unsafe { prctl(PR_SET_PTRACER, 0, 0, 0, 0) };
    }
}

#[cfg(not(target_os = "linux"))]
impl AllowTrace {
    fn new() -> AllowTrace {
        AllowTrace
    }
}
