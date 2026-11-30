//! Self-updates, two ways:
//!
//! - Release builds (Windows installer, macOS .app, Linux AppImage) update from GitHub
//!   Releases. See below.
//! - Copies built from a git checkout (`cargo build --release`, then the binary copied
//!   somewhere like ~/.local/bin) update from the checkout instead: fetch `origin/main`,
//!   fast-forward, rebuild, and put the new binary where the running one is. This works
//!   with a private repo, since it uses git's own login.
//!
//! Never automatic: nothing is checked, downloaded or installed until the player
//! presses the button in Settings (check, then "Update now", then restart).
//!
//! Only release builds made by CI have the release updater: they're compiled with `--features updater`
//! and the public half of the update-signing key in `LANTERN_UPDATE_PUBKEY`. Lantern
//! downloads `latest.json` from the newest release, and installs an update only if
//! its signature matches that key. The work runs on a background thread.

use std::sync::Mutex;

/// Where each release's manifest lives (CI uploads it with the installers).
#[cfg(feature = "updater")]
const ENDPOINT: &str = "https://github.com/magicdongson/lantern/releases/latest/download/latest.json";

#[derive(Clone, PartialEq)]
#[cfg_attr(not(feature = "updater"), allow(dead_code))]
pub enum State {
    /// Not checked yet (or checks are off).
    Idle,
    Checking,
    UpToDate,
    /// This version can be installed.
    Available(String),
    Installing(String),
    /// Installed; Lantern needs a restart to run it.
    Installed(String),
    Failed(String),
}

static STATE: Mutex<State> = Mutex::new(State::Idle);
#[cfg(feature = "updater")]
static PENDING: Mutex<Option<cargo_packager_updater::Update>> = Mutex::new(None);

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

pub fn state() -> State {
    STATE.lock().map(|s| s.clone()).unwrap_or(State::Idle)
}

fn set(s: State) {
    if let State::Failed(e) = &s {
        eprintln!("lantern: update failed: {e}");
    }
    if let Ok(mut g) = STATE.lock() {
        *g = s;
    }
}

/// Can this copy of Lantern update itself? Release builds with the updater (on Linux
/// only as an AppImage), or a copy built from a git checkout that's still there.
pub fn supported() -> bool {
    release_supported() || source::supported()
}

/// Updates from GitHub Releases rather than from the source checkout.
fn release_supported() -> bool {
    cfg!(feature = "updater")
        && !pubkey().is_empty()
        && (!cfg!(target_os = "linux") || std::env::var_os("APPIMAGE").is_some())
}

/// Why `supported()` is false, for Settings.
pub fn unsupported_reason() -> &'static str {
    if cfg!(feature = "updater") && !pubkey().is_empty() {
        "Lantern updates itself only when it runs as the Lantern AppImage."
    } else {
        "This copy of Lantern was built without the updater, and the source it was built from isn't here any more."
    }
}

fn pubkey() -> &'static str {
    option_env!("LANTERN_UPDATE_PUBKEY").unwrap_or("")
}

/// Badge text for the library's top bar.
pub fn badge() -> Option<String> {
    match state() {
        State::Available(_) => Some("Update available".into()),
        State::Installed(_) => Some("Restart to update".into()),
        _ => None,
    }
}

/// Checks for an update in the background (does nothing if one is already running).
pub fn check() {
    if !supported() || matches!(state(), State::Checking | State::Installing(_) | State::Installed(_)) {
        return;
    }
    set(State::Checking);
    std::thread::spawn(|| set(if release_supported() { check_now() } else { source::check() }));
}

/// `lantern --check-update` (and `--update`, which also installs): works right away
/// and says what happened.
pub fn check_blocking(install: bool) -> String {
    if !supported() {
        return unsupported_reason().into();
    }
    match if release_supported() { check_now() } else { source::check() } {
        State::UpToDate => format!("Lantern {} is up to date", version()),
        State::Available(v) if install => {
            println!("Updating ({v})…");
            match if release_supported() { install_now(v) } else { source::install(v) } {
                State::Installed(v) => format!("Updated ({v}); start Lantern again to use it"),
                State::Failed(e) => format!("Update failed: {e}"),
                _ => "Update did nothing".into(),
            }
        }
        State::Available(v) => format!("Update available ({v})"),
        State::Failed(e) => format!("Update check failed: {e}"),
        _ => "Update check did nothing".into(),
    }
}

#[cfg(feature = "updater")]
fn check_now() -> State {
    let config = cargo_packager_updater::Config {
        endpoints: vec![ENDPOINT.parse().expect("update endpoint")],
        pubkey: pubkey().into(),
        windows: Some(cargo_packager_updater::WindowsConfig {
            // Show the installer's progress bar but ask nothing.
            install_mode: Some(cargo_packager_updater::WindowsUpdateInstallMode::Passive),
            ..Default::default()
        }),
    };
    let current = match version().parse() {
        Ok(v) => v,
        Err(e) => return State::Failed(format!("bad version {}: {e}", version())),
    };
    let updater = match cargo_packager_updater::UpdaterBuilder::new(current, config)
        .timeout(std::time::Duration::from_secs(20))
        .build()
    {
        Ok(u) => u,
        Err(e) => return State::Failed(e.to_string()),
    };
    match updater.check() {
        Ok(Some(u)) => {
            let v = u.version.clone();
            if let Ok(mut p) = PENDING.lock() {
                *p = Some(u);
            }
            State::Available(v)
        }
        Ok(None) => State::UpToDate,
        Err(e) => State::Failed(e.to_string()),
    }
}

#[cfg(not(feature = "updater"))]
fn check_now() -> State {
    State::Idle
}

/// Downloads and installs the update found by `check`, in the background. On Windows
/// the installer takes over and closes Lantern; elsewhere the new version is in place
/// once the state is `Installed` and runs after `restart`.
pub fn install() {
    let State::Available(v) = state() else { return };
    set(State::Installing(v.clone()));
    std::thread::spawn(move || set(if release_supported() { install_now(v) } else { source::install(v) }));
}

#[cfg(feature = "updater")]
fn install_now(v: String) -> State {
    let Some(u) = PENDING.lock().ok().and_then(|p| p.clone()) else {
        return State::Failed("no update to install".into());
    };
    match u.download_and_install() {
        Ok(()) => State::Installed(v),
        Err(e) => State::Failed(e.to_string()),
    }
}

#[cfg(not(feature = "updater"))]
fn install_now(_v: String) -> State {
    State::Idle
}

/// Starts the freshly installed Lantern. The caller then quits the way it normally
/// does, so play time and settings are saved.
pub fn restart() -> Result<(), String> {
    // An AppImage was replaced at $APPIMAGE; elsewhere the executable's own path
    // (inside the replaced .app on macOS) points at the new version.
    let exe = std::env::var_os("APPIMAGE")
        .map(std::path::PathBuf::from)
        .map(Ok)
        .unwrap_or_else(source::running_exe)
        .map_err(|e| e.to_string())?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::Command::new(exe).args(args).spawn().map(|_| ()).map_err(|e| format!("couldn't start the new version: {e}"))
}

/// Updating a copy built from a git checkout: the checkout is where Cargo.toml was at
/// build time, and the binary remembers the commit it was built from (build.rs).
mod source {
    use super::State;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    const BUILT: &str = env!("LANTERN_GIT_COMMIT");
    const BRANCH: &str = "main";

    fn repo() -> &'static Path {
        Path::new(env!("CARGO_MANIFEST_DIR"))
    }

    /// Unix only: elsewhere a running program can't be replaced in place.
    pub fn supported() -> bool {
        cfg!(unix) && !BUILT.is_empty() && repo().join(".git").exists() && repo().join("Cargo.toml").exists()
    }

    /// The running binary's path. On Linux, once it has been replaced, the kernel's
    /// name for it gains " (deleted)", which isn't part of the real path.
    pub fn running_exe() -> std::io::Result<PathBuf> {
        let p = std::env::current_exe()?;
        let s = p.to_string_lossy();
        Ok(match s.strip_suffix(" (deleted)") {
            Some(t) => PathBuf::from(t),
            None => p,
        })
    }

    /// Runs git in the checkout; stdout trimmed, or the error's last line.
    fn git(args: &[&str]) -> Result<String, String> {
        let o = Command::new("git")
            .arg("-C")
            .arg(repo())
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .output()
            .map_err(|e| format!("couldn't run git: {e}"))?;
        if o.status.success() {
            Ok(String::from_utf8_lossy(&o.stdout).trim().to_string())
        } else {
            Err(last_line(&o.stderr).unwrap_or_else(|| format!("git {} failed", args.join(" "))))
        }
    }

    fn is_ancestor(a: &str, b: &str) -> bool {
        git(&["merge-base", "--is-ancestor", a, b]).is_ok()
    }

    fn last_line(b: &[u8]) -> Option<String> {
        String::from_utf8_lossy(b).lines().rev().find(|l| !l.trim().is_empty()).map(|l| l.trim().to_string())
    }

    fn remote() -> String {
        format!("origin/{BRANCH}")
    }

    /// Asks GitHub for the branch, and says whether it has commits this binary lacks.
    pub fn check() -> State {
        if let Err(e) = git(&["fetch", "-q", "origin", BRANCH]) {
            return State::Failed(format!("couldn't reach GitHub: {e}"));
        }
        let new = match git(&["rev-parse", &remote()]) {
            Ok(c) => c,
            Err(e) => return State::Failed(e),
        };
        if new == BUILT || is_ancestor(&new, BUILT) {
            return State::UpToDate;
        }
        if !is_ancestor(BUILT, &new) {
            // The build has commits GitHub hasn't got; the checkout may still fast-forward.
            let head = git(&["rev-parse", "HEAD"]).unwrap_or_default();
            if !is_ancestor(&head, &new) {
                return State::Failed("this copy and GitHub have both changed; pull and merge by hand".into());
            }
        }
        let n = git(&["rev-list", "--count", &format!("{BUILT}..{new}")]).unwrap_or_default();
        State::Available(match n.as_str() {
            "1" => "1 change".into(),
            "" => "new changes".into(),
            n => format!("{n} changes"),
        })
    }

    /// Fast-forwards the checkout, rebuilds, and puts the new binary in place of the
    /// running one (atomically: the old one keeps running until the restart).
    pub fn install(v: String) -> State {
        match install_inner() {
            Ok(()) => State::Installed(v),
            Err(e) => State::Failed(e),
        }
    }

    fn install_inner() -> Result<(), String> {
        let head = git(&["rev-parse", "HEAD"])?;
        let new = git(&["rev-parse", &remote()])?;
        if head != new && is_ancestor(&head, &new) {
            if git(&["rev-parse", "--abbrev-ref", "HEAD"])? != BRANCH {
                return Err(format!("the Lantern source isn't on the {BRANCH} branch"));
            }
            if !git(&["status", "--porcelain", "--untracked-files=no"])?.is_empty() {
                return Err("the Lantern source has uncommitted edits; commit or stash them first".into());
            }
            git(&["merge", "-q", "--ff-only", &remote()])?;
        }
        let out = Command::new(cargo())
            .args(["build", "--release", "--quiet"])
            .current_dir(repo())
            .output()
            .map_err(|e| format!("couldn't run cargo: {e}"))?;
        if !out.status.success() {
            return Err(format!("the new version didn't build: {}", last_line(&out.stderr).unwrap_or_default()));
        }
        let built = repo().join("target/release/lantern");
        let dest = running_exe().map_err(|e| e.to_string())?;
        if same_file(&built, &dest) {
            return Ok(()); // running straight from target/release: the build replaced it
        }
        let tmp = dest.with_extension("new");
        std::fs::copy(&built, &tmp).map_err(|e| format!("couldn't copy the new version: {e}"))?;
        std::fs::rename(&tmp, &dest).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("couldn't install the new version: {e}")
        })
    }

    fn same_file(a: &Path, b: &Path) -> bool {
        matches!((a.canonicalize(), b.canonicalize()), (Ok(x), Ok(y)) if x == y)
    }

    /// cargo, even when Lantern was started from a menu without ~/.cargo/bin on PATH.
    fn cargo() -> PathBuf {
        let in_path = std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).any(|d| d.join("cargo").is_file()))
            .unwrap_or(false);
        match dirs::home_dir().map(|h| h.join(".cargo/bin/cargo")) {
            Some(c) if !in_path && c.is_file() => c,
            _ => PathBuf::from("cargo"),
        }
    }
}
