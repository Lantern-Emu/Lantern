//! Self-updates from GitHub Releases (Windows installer, macOS .app, Linux AppImage).
//!
//! Never automatic: nothing is checked, downloaded or installed until the player
//! presses the button in Settings (check, then "Update now", then restart).
//!
//! Only release builds made by CI have it: they're compiled with `--features updater`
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

/// Can this copy of Lantern update itself? Not for builds without the updater (from
/// source, distro packages, Flatpak), and on Linux only when running as an AppImage.
pub fn supported() -> bool {
    cfg!(feature = "updater")
        && !pubkey().is_empty()
        && (!cfg!(target_os = "linux") || std::env::var_os("APPIMAGE").is_some())
}

/// Why `supported()` is false, for Settings.
pub fn unsupported_reason() -> &'static str {
    if !cfg!(feature = "updater") || pubkey().is_empty() {
        "This copy of Lantern was built without the updater (from source, or by a package manager that updates it for you)."
    } else {
        "Lantern updates itself only when it runs as the Lantern AppImage."
    }
}

fn pubkey() -> &'static str {
    option_env!("LANTERN_UPDATE_PUBKEY").unwrap_or("")
}

/// Badge text for the library's top bar.
pub fn badge() -> Option<String> {
    match state() {
        State::Available(v) => Some(format!("Update {v} available")),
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
    std::thread::spawn(|| set(check_now()));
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
    std::thread::spawn(move || set(install_now(v)));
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
        .unwrap_or_else(std::env::current_exe)
        .map_err(|e| e.to_string())?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::Command::new(exe).args(args).spawn().map(|_| ()).map_err(|e| format!("couldn't start the new version: {e}"))
}
