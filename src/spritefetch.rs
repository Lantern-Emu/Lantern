//! Downloads the Poké Bank's Pokémon and item icons, the way PKHeX shows them:
//! PokéSprite's gen 8 box icons (#1–905 and their forms, shiny and female ones, items)
//! and PKHeX's box icons for what PokéSprite lacks (#906–1025, later forms).
//!
//! Lantern ships none of these images. They're fetched only when the player says so
//! (the Poké Bank asks once; Settings → Poké Bank pictures), from each project's
//! repository at a pinned commit, and every file is checked against the SHA-256 in
//! `data/sprite_manifest.tsv` before it's kept: a file changed or swapped upstream is
//! never used. A newer Lantern with a newer list fetches only the files whose hash
//! changed. `tools/sprite_manifest.py` makes the list.

use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

const MANIFEST: &str = include_str!("../data/sprite_manifest.tsv");
/// Largest icon accepted (they're 1–20 KB).
const MAX_BYTES: u64 = 512 * 1024;

pub struct Entry {
    /// "pokesprite" or "pkhex"
    pub source: &'static str,
    /// Path inside the source's repository.
    pub remote: String,
    /// Path under ~/.local/share/lantern/pokesprite.
    pub local: String,
    pub sha256: &'static str,
}

struct Manifest {
    commits: HashMap<&'static str, (&'static str, &'static str)>,
    entries: Vec<Entry>,
    /// remote path -> index, for checking an imported zip's files.
    by_remote: HashMap<String, usize>,
}

fn manifest() -> &'static Manifest {
    static M: OnceLock<Manifest> = OnceLock::new();
    M.get_or_init(|| {
        let mut m = Manifest { commits: HashMap::new(), entries: Vec::new(), by_remote: HashMap::new() };
        let mut dir: Option<(&str, &str, &str)> = None;
        for line in MANIFEST.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
            let f: Vec<&str> = line.split('\t').collect();
            match f.as_slice() {
                ["source", name, repo, commit] => {
                    m.commits.insert(name, (repo, commit));
                }
                ["dir", src, remote, local] => dir = Some((src, remote, local)),
                [file, sha] => {
                    let Some((src, remote, local)) = dir else { continue };
                    let e = Entry { source: src, remote: format!("{remote}/{file}"), local: format!("{local}/{file}"), sha256: sha };
                    m.by_remote.insert(e.remote.clone(), m.entries.len());
                    m.entries.push(e);
                }
                _ => {}
            }
        }
        m
    })
}

/// Where the icons go (the same folders a PokéSprite zip import fills).
pub fn root() -> PathBuf {
    crate::config::data_dir().join("pokesprite")
}

/// A short fingerprint of the list, kept with a finished download: a Lantern with a
/// different list knows to check again.
pub fn manifest_id() -> String {
    hex(&Sha256::digest(MANIFEST.as_bytes()))[..16].to_string()
}

fn stamp() -> PathBuf {
    root().join("MANIFEST")
}

/// Are this list's icons all in place (downloaded, or imported and checked)?
pub fn installed() -> bool {
    std::fs::read_to_string(stamp()).is_ok_and(|s| s.trim() == manifest_id())
}

/// Some icons present (an older list, an interrupted download, or a zip import)?
pub fn some_installed() -> bool {
    root().join("gen8/regular").is_dir()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Does this file hold exactly the bytes the list expects?
fn good(path: &Path, sha: &str) -> bool {
    std::fs::read(path).is_ok_and(|b| hex(&Sha256::digest(&b)) == sha)
}

/// Writes a checked file in place (via a temporary name, so a half-written file never
/// shows).
fn put(e: &Entry, bytes: &[u8]) -> std::io::Result<()> {
    let dest = root().join(&e.local);
    if let Some(d) = dest.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = dest.with_extension("part");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, &dest)
}

/// The places to fetch an entry from, best first.
fn urls(e: &Entry) -> Vec<String> {
    let Some((repo, commit)) = manifest().commits.get(e.source) else { return Vec::new() };
    let path: String = e.remote.split('/').map(|p| p.replace(' ', "%20")).collect::<Vec<_>>().join("/");
    let raw = format!("https://raw.githubusercontent.com/{repo}/{commit}/{path}");
    match e.source {
        // jsDelivr mirrors GitHub at the same commit and copes better with thousands of
        // small files; GitHub itself if it's down.
        "pokesprite" => vec![format!("https://cdn.jsdelivr.net/gh/{repo}@{commit}/{path}"), raw],
        _ => vec![raw],
    }
}

fn fetch(agent: &ureq::Agent, e: &Entry) -> Result<(), String> {
    let mut last = String::from("no source");
    for u in urls(e) {
        for _ in 0..2 {
            let resp = match agent.get(&u).call() {
                Ok(r) => r,
                Err(ureq::Error::Status(c, _)) => {
                    last = format!("HTTP {c}");
                    break; // a 404 won't change on retry
                }
                Err(err) => {
                    last = err.to_string();
                    continue;
                }
            };
            let mut b = Vec::new();
            if let Err(err) = std::io::Read::read_to_end(&mut std::io::Read::take(resp.into_reader(), MAX_BYTES + 1), &mut b) {
                last = err.to_string();
                continue;
            }
            if b.len() as u64 > MAX_BYTES {
                return Err(format!("{}: too big", e.remote));
            }
            if hex(&Sha256::digest(&b)) != e.sha256 {
                // Not what the list says: never kept. Another mirror may still have it right.
                last = "SHA-256 doesn't match".into();
                break;
            }
            return put(e, &b).map_err(|err| format!("{}: {err}", e.local));
        }
    }
    Err(format!("{}: {last}", e.remote))
}

// ---- progress, for the screens ----------------------------------------------

static RUNNING: AtomicBool = AtomicBool::new(false);
static DONE: AtomicUsize = AtomicUsize::new(0);
static TOTAL: AtomicUsize = AtomicUsize::new(0);
static FINISHED: Mutex<Option<String>> = Mutex::new(None);

/// (files handled, files to handle) while a download runs.
pub fn progress() -> Option<(usize, usize)> {
    RUNNING.load(Ordering::Relaxed).then(|| (DONE.load(Ordering::Relaxed), TOTAL.load(Ordering::Relaxed)))
}

/// What the last download did, once (for a toast).
pub fn take_finished() -> Option<String> {
    FINISHED.lock().ok()?.take()
}

/// Settings' line for the pictures row.
pub fn status_line() -> String {
    if let Some((d, t)) = progress() {
        return format!("Downloading {d} / {t}…");
    }
    if installed() {
        "Downloaded ✓".into()
    } else if some_installed() {
        "Partly downloaded".into()
    } else {
        "From your games".into()
    }
}

/// Starts the download in the background (nothing if one is running).
pub fn start() {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    DONE.store(0, Ordering::Relaxed);
    TOTAL.store(manifest().entries.len(), Ordering::Relaxed);
    std::thread::spawn(|| {
        let msg = match download(|_| {}) {
            Ok(m) => m,
            Err(e) => format!("Pokémon icons: {e}"),
        };
        if let Ok(mut f) = FINISHED.lock() {
            *f = Some(msg);
        }
        RUNNING.store(false, Ordering::SeqCst);
    });
}

/// Checks what's already here, fetches the rest (16 at a time) and drops files the list
/// doesn't name. `lantern --get-sprites` runs it directly.
pub fn download(report: impl Fn(&str) + Sync) -> Result<String, String> {
    let _s = crate::diag::step("downloading Pokémon icons");
    let m = manifest();
    if m.entries.is_empty() {
        return Err("Lantern's icon list is empty".into());
    }
    let todo: Vec<&Entry> = m.entries.iter().filter(|e| !good(&root().join(&e.local), e.sha256)).collect();
    let have = m.entries.len() - todo.len();
    DONE.store(have, Ordering::Relaxed);
    report(&format!("{have} of {} icons already here; fetching {}", m.entries.len(), todo.len()));
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(30))
        .user_agent(&format!("Lantern/{} (Pokémon icon download)", env!("CARGO_PKG_VERSION")))
        .build();
    let next = AtomicUsize::new(0);
    let errors: Mutex<Vec<String>> = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..16 {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(e) = todo.get(i) else { break };
                if let Err(err) = fetch(&agent, e) {
                    errors.lock().unwrap_or_else(|p| p.into_inner()).push(err);
                }
                let d = DONE.fetch_add(1, Ordering::Relaxed) + 1;
                if d % 500 == 0 {
                    report(&format!("{d} / {}", m.entries.len()));
                }
            });
        }
    });
    let errors = errors.into_inner().unwrap_or_default();
    prune();
    if errors.is_empty() {
        let _ = std::fs::write(stamp(), manifest_id());
        let _ = std::fs::write(
            root().join("SOURCE.txt"),
            format!(
                "Downloaded by Lantern on {} from {} and {}, each file checked against Lantern's SHA-256 list.\nImages © Nintendo / Creatures Inc. / GAME FREAK Inc. For your own use; Lantern doesn't ship them.\n",
                chrono::Local::now().format("%Y-%m-%d"),
                m.commits.get("pokesprite").map(|c| format!("{}@{}", c.0, &c.1[..7])).unwrap_or_default(),
                m.commits.get("pkhex").map(|c| format!("{}@{}", c.0, &c.1[..7])).unwrap_or_default(),
            ),
        );
        crate::sprites::forget();
        Ok(format!("✓ Pokémon icons ready ({} checked, {} downloaded)", m.entries.len(), todo.len()))
    } else {
        for e in errors.iter().take(20) {
            crate::diag::log(&format!("icon download: {e}"));
        }
        crate::sprites::forget();
        Err(format!("{} of {} files couldn't be downloaded (first: {}). The rest are in place; try again later.", errors.len(), todo.len(), errors[0]))
    }
}

/// Removes files in the icon folders that the list doesn't name (an older list's, or an
/// older import's), so only checked files are ever shown.
fn prune() {
    let keep: std::collections::HashSet<PathBuf> = manifest().entries.iter().map(|e| root().join(&e.local)).collect();
    for top in ["gen8", "items", "pkhex"] {
        prune_dir(&root().join(top), &keep);
    }
    // Lantern's first PokéSprite imports used numbered files here.
    for old in ["regular", "shiny"] {
        let _ = std::fs::remove_dir_all(root().join(old));
    }
}

fn prune_dir(dir: &Path, keep: &std::collections::HashSet<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            prune_dir(&p, keep);
            let _ = std::fs::remove_dir(&p); // only if now empty
        } else if !keep.contains(&p) {
            let _ = std::fs::remove_file(&p);
        }
    }
}

/// For a PokéSprite zip import: the list's entry for a path inside the zip
/// ("pokesprite-master/pokemon-gen8/regular/pikachu.png"), if any.
pub fn entry_for_zip_path(name: &str) -> Option<&'static Entry> {
    let m = manifest();
    // Strip the zip's top folder (its name depends on how it was downloaded).
    let rest = name.split_once('/').map(|(_, r)| r)?;
    m.by_remote.get(rest).map(|&i| &m.entries[i])
}

/// Keeps an imported file if its bytes are the ones the list expects.
pub fn import_checked(e: &Entry, bytes: &[u8]) -> Result<bool, String> {
    if hex(&Sha256::digest(bytes)) != e.sha256 {
        return Ok(false);
    }
    put(e, bytes).map_err(|err| err.to_string())?;
    Ok(true)
}

/// After an import: if every listed file is now in place, mark the set complete.
pub fn finish_import() -> usize {
    let missing = manifest().entries.iter().filter(|e| !good(&root().join(&e.local), e.sha256)).count();
    prune();
    if missing == 0 {
        let _ = std::fs::write(stamp(), manifest_id());
    }
    crate::sprites::forget();
    missing
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_parses() {
        let m = manifest();
        assert!(m.entries.len() > 3500, "{}", m.entries.len());
        assert!(m.commits.contains_key("pokesprite") && m.commits.contains_key("pkhex"));
        assert!(m.entries.iter().all(|e| e.sha256.len() == 64 && !e.local.contains("..")));
        assert!(m.by_remote.contains_key("pokemon-gen8/regular/pikachu.png"));
        assert!(m.entries.iter().any(|e| e.local == "pkhex/regular/a_1025.png"));
        assert!(m.entries.iter().any(|e| e.local == "gen8/shiny/female/pyroar.png"));
        assert_eq!(entry_for_zip_path("pokesprite-master/pokemon-gen8/regular/pikachu.png").map(|e| e.local.as_str()), Some("gen8/regular/pikachu.png"));
    }
}
