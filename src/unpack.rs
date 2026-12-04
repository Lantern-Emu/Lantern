//! Unpacking .zip, .7z and .rar archives: with an unpacker already on the computer when
//! there is one (7-Zip, unrar, bsdtar, unzip: much faster than Lantern's own 7z decoder),
//! else inside Lantern. Either way it can be cancelled and its progress watched.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;

/// Shared between work on another thread and the screen showing it.
#[derive(Default)]
pub struct Progress {
    cancel: AtomicBool,
    /// Bytes the archive holds unpacked (0 = not known).
    pub total: AtomicU64,
    /// Where it's being unpacked: its size on disk is the progress so far.
    pub dest: Mutex<Option<PathBuf>>,
    /// What's being worked on, for a batch ("2 of 5: Pokémon Y").
    pub note: Mutex<String>,
    /// The unpacker at work ("7-Zip", "Lantern").
    pub tool: Mutex<&'static str>,
}

impl Progress {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    pub fn set_note(&self, s: String) {
        *self.note.lock().unwrap() = s;
    }
}

pub const CANCELLED: &str = "cancelled";

fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Unpacks `src` into `dest`. On failure or cancel, `dest` is removed.
pub fn extract(src: &Path, dest: &Path, p: &Progress) -> Result<(), String> {
    p.total.store(unpacked_size(src).unwrap_or(0), Ordering::Relaxed);
    *p.dest.lock().unwrap() = Some(dest.to_path_buf());
    let r = extract_inner(src, dest, p);
    *p.dest.lock().unwrap() = None;
    let r = if p.cancelled() { Err(CANCELLED.to_string()) } else { r };
    if r.is_err() {
        let _ = std::fs::remove_dir_all(dest);
    }
    r
}

fn extract_inner(src: &Path, dest: &Path, p: &Progress) -> Result<(), String> {
    let x = ext(src);
    if !["zip", "7z", "rar"].contains(&x.as_str()) {
        return Err(format!(".{x} archives aren't supported (use .zip, .7z or .rar)"));
    }
    for h in helpers(&x) {
        *p.tool.lock().unwrap() = h.tool.name();
        let _ = std::fs::remove_dir_all(dest);
        std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
        if run_helper(&h, src, dest, p) {
            return Ok(());
        }
        if p.cancelled() {
            return Err(CANCELLED.into());
        }
    }
    // No unpacker on the computer, or none managed it: Lantern's own.
    *p.tool.lock().unwrap() = "Lantern";
    let _ = std::fs::remove_dir_all(dest);
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    match x.as_str() {
        "zip" => {
            let f = std::fs::File::open(src).map_err(|e| e.to_string())?;
            let mut z = zip::ZipArchive::new(Stoppable(f, p)).map_err(|e| format!("not a readable zip: {e}"))?;
            for i in 0..z.len() {
                let mut e = z.by_index(i).map_err(|e| stopped(p, e))?;
                // enclosed_name() refuses paths that would escape the destination.
                let Some(rel) = e.enclosed_name() else { continue };
                let out = dest.join(rel);
                if e.is_dir() {
                    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
                } else {
                    std::fs::create_dir_all(out.parent().unwrap_or(dest)).map_err(|e| e.to_string())?;
                    let mut w = std::fs::File::create(&out).map_err(|e| e.to_string())?;
                    std::io::copy(&mut e, &mut w).map_err(|e| stopped(p, e))?;
                }
            }
            Ok(())
        }
        "7z" => {
            let f = std::fs::File::open(src).map_err(|e| e.to_string())?;
            sevenz_rust::decompress(Stoppable(f, p), dest).map_err(|e| stopped(p, e))
        }
        _ => extract_rar(src, dest, p),
    }
}

fn stopped(p: &Progress, e: impl std::fmt::Display) -> String {
    if p.cancelled() { CANCELLED.into() } else { format!("unpacking failed: {e}") }
}

/// Reads the archive, stopping with an error once the work is cancelled.
struct Stoppable<'a, R>(R, &'a Progress);

impl<R: Read> Read for Stoppable<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.1.cancelled() {
            return Err(std::io::Error::other(CANCELLED));
        }
        self.0.read(buf)
    }
}

impl<R: Seek> Seek for Stoppable<'_, R> {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.0.seek(pos)
    }
}

/// Unpacks a .rar (RAR 2.9 to 5, solid or not; a multi-part set from any of its parts)
/// into `dest`. Entries whose path would leave `dest` are skipped. A cancel takes effect
/// between files.
fn extract_rar(src: &Path, dest: &Path, p: &Progress) -> Result<(), String> {
    use std::path::Component;
    let bad = |e: unrar::error::UnrarError| match e.code {
        unrar::error::Code::MissingPassword | unrar::error::Code::BadPassword => "this RAR is password-protected; unpack it yourself first".to_string(),
        unrar::error::Code::EOpen => "a part of this multi-part RAR is missing (keep every .partN.rar together)".to_string(),
        _ => format!("unpacking the RAR failed: {e}"),
    };
    let mut ar = unrar::Archive::new(src).as_first_part().open_for_processing().map_err(|e| match e.code {
        unrar::error::Code::BadArchive | unrar::error::Code::UnknownFormat => "not a readable RAR archive".to_string(),
        _ => bad(e),
    })?;
    while let Some(at) = ar.read_header().map_err(bad)? {
        if p.cancelled() {
            return Err(CANCELLED.into());
        }
        let rel = at.entry().filename.clone();
        let safe = !rel.as_os_str().is_empty() && rel.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
        ar = if at.entry().is_file() && safe {
            let out = dest.join(&rel);
            std::fs::create_dir_all(out.parent().unwrap_or(dest)).map_err(|e| e.to_string())?;
            at.extract_to(&out).map_err(bad)?
        } else {
            at.skip().map_err(bad)?
        };
    }
    Ok(())
}

// ---- unpackers on the computer ----------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Tool {
    SevenZip,
    Unrar,
    Bsdtar,
    Unzip,
}

struct Helper {
    tool: Tool,
    exe: PathBuf,
}

/// Folders a program may be in besides PATH (apps started from a desktop or Finder
/// often don't get the shell's PATH).
fn extra_dirs() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"].iter().map(PathBuf::from).collect();
    if cfg!(windows) {
        for var in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
            if let Some(d) = std::env::var_os(var) {
                v.push(PathBuf::from(&d).join("7-Zip"));
                v.push(PathBuf::from(&d).join("WinRAR"));
            }
        }
        if let Some(d) = std::env::var_os("SystemRoot") {
            v.push(PathBuf::from(d).join("System32"));
        }
    }
    v
}

fn find(name: &str) -> Option<PathBuf> {
    let file = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    let path = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).unwrap_or_default();
    path.into_iter().chain(extra_dirs()).map(|d| d.join(&file)).find(|p| p.is_file())
}

/// bsdtar reads zip, 7z and rar; GNU tar reads none of them. macOS's and Windows' tar
/// are bsdtar.
fn bsdtar() -> Option<PathBuf> {
    find("bsdtar").or_else(|| {
        let t = find("tar")?;
        let v = quiet(Command::new(&t).arg("--version")).output().ok()?;
        String::from_utf8_lossy(&v.stdout).contains("bsdtar").then_some(t)
    })
}

/// The unpackers on this computer that can open this kind of archive, best first.
fn helpers(x: &str) -> Vec<Helper> {
    if std::env::var_os("LANTERN_NO_UNPACKER").is_some() {
        return Vec::new();
    }
    let seven = ["7zz", "7z", "7za"].iter().find_map(|n| find(n));
    let mut v = Vec::new();
    let mut add = |tool, exe: Option<PathBuf>| {
        if let Some(exe) = exe {
            v.push(Helper { tool, exe });
        }
    };
    match x {
        "7z" => {
            add(Tool::SevenZip, seven);
            add(Tool::Bsdtar, bsdtar());
        }
        "rar" => {
            add(Tool::Unrar, find("unrar").or_else(|| find("UnRAR")));
            add(Tool::SevenZip, seven);
            add(Tool::Bsdtar, bsdtar());
        }
        _ => {
            add(Tool::SevenZip, seven);
            add(Tool::Bsdtar, bsdtar());
            add(Tool::Unzip, find("unzip"));
        }
    }
    v
}

impl Tool {
    fn name(self) -> &'static str {
        match self {
            Tool::SevenZip => "7-Zip",
            Tool::Unrar => "unrar",
            Tool::Bsdtar => "bsdtar",
            Tool::Unzip => "unzip",
        }
    }
}

/// No console window on Windows, nothing to read from or print to.
fn quiet(c: &mut Command) -> &mut Command {
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

/// Runs one unpacker to the end (or until cancelled). Whether it unpacked everything.
fn run_helper(h: &Helper, src: &Path, dest: &Path, p: &Progress) -> bool {
    let mut c = Command::new(&h.exe);
    // Password-protected archives fail instead of waiting for a password nobody can type.
    match h.tool {
        Tool::SevenZip => c.arg("x").arg("-y").arg("-bd").arg("-p-").arg(format!("-o{}", dest.display())).arg("--").arg(src),
        Tool::Unrar => c.arg("x").arg("-o+").arg("-p-").arg("-y").arg("-idq").arg(src).arg(format!("{}{}", dest.display(), std::path::MAIN_SEPARATOR)),
        Tool::Bsdtar => c.arg("-xf").arg(src).arg("-C").arg(dest),
        Tool::Unzip => c.arg("-o").arg("-qq").arg("-P").arg("").arg(src).arg("-d").arg(dest),
    };
    let Ok(mut child) = quiet(&mut c).spawn() else { return false };
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if p.cancelled() => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(_) => return false,
        }
    }
}

// ---- sizes and times ------------------------------------------------------------

/// How much an archive holds unpacked, from its index.
pub fn unpacked_size(src: &Path) -> Option<u64> {
    match ext(src).as_str() {
        "zip" => {
            let mut z = zip::ZipArchive::new(std::fs::File::open(src).ok()?).ok()?;
            Some((0..z.len()).filter_map(|i| z.by_index_raw(i).ok().map(|e| e.size())).sum())
        }
        "7z" => {
            let r = sevenz_rust::SevenZReader::open(src, sevenz_rust::Password::empty()).ok()?;
            Some(r.archive().files.iter().map(|f| f.size()).sum())
        }
        "rar" => {
            let list = unrar::Archive::new(src).open_for_listing().ok()?;
            Some(list.flatten().map(|h| h.unpacked_size).sum())
        }
        _ => None,
    }
}

/// Bytes a folder takes on disk (the files in it, all the way down).
pub fn dir_size(p: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(p) else { return 0 };
    rd.flatten()
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => dir_size(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

/// Roughly how long adding this file takes, in seconds, and how big it is unpacked.
/// Lantern's own 7z decoder can be slow (a few MB/s on big 3DS games); unpackers on the computer and copies are fast.
pub fn estimate(src: &Path, copy: bool) -> (u64, f64) {
    const MB: f64 = 1024.0 * 1024.0;
    let x = ext(src);
    if ["zip", "7z", "rar"].contains(&x.as_str()) {
        let size = unpacked_size(src).unwrap_or_else(|| std::fs::metadata(src).map(|m| m.len()).unwrap_or(0));
        let rate = match (x.as_str(), !helpers(&x).is_empty()) {
            (_, true) => 60.0,
            ("7z", false) => 10.0,
            _ => 40.0,
        };
        (size, size as f64 / (rate * MB))
    } else {
        let size = if src.is_dir() { dir_size(src) } else { std::fs::metadata(src).map(|m| m.len()).unwrap_or(0) };
        (size, if copy { size as f64 / (150.0 * MB) } else { 0.0 })
    }
}

/// "1.2 GB", "340 MB".
pub fn size_label(b: u64) -> String {
    let mb = b as f64 / (1024.0 * 1024.0);
    if mb >= 1000.0 { format!("{:.1} GB", mb / 1024.0) } else { format!("{:.0} MB", mb.max(1.0)) }
}

/// "about 8 minutes", "under a minute".
pub fn time_label(secs: f64) -> String {
    match secs {
        s if s < 60.0 => "under a minute".into(),
        s if s < 90.0 => "about a minute".into(),
        s if s < 3600.0 => format!("about {} minutes", (s / 60.0).round()),
        s => format!("about {:.1} hours", s / 3600.0),
    }
}

/// A warning for a big or slow add, or None.
pub fn warning(bytes: u64, secs: f64) -> Option<String> {
    (secs >= 60.0 || bytes >= 2 << 30).then(|| format!("{} · takes {} (you can cancel)", size_label(bytes), time_label(secs)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        assert_eq!(size_label(1536 * 1024 * 1024), "1.5 GB");
        assert_eq!(size_label(5 * 1024 * 1024), "5 MB");
        assert_eq!(time_label(30.0), "under a minute");
        assert_eq!(time_label(480.0), "about 8 minutes");
        assert!(warning(100 << 20, 10.0).is_none());
        assert!(warning(3 << 30, 10.0).is_some());
    }

    /// A zip made here unpacks the same with every unpacker on this computer and Lantern's own.
    #[test]
    fn unpackers_agree() {
        let dir = std::env::temp_dir().join(format!("lantern-unpack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let zip_path = dir.join("t.zip");
        {
            let mut w = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
            w.start_file::<_, ()>("a/b.txt", zip::write::FileOptions::default()).unwrap();
            std::io::Write::write_all(&mut w, b"hello").unwrap();
            w.finish().unwrap();
        }
        assert_eq!(unpacked_size(&zip_path), Some(5));
        let p = Progress::default();
        for h in helpers("zip") {
            let out = dir.join(format!("{:?}", h.tool));
            std::fs::create_dir_all(&out).unwrap();
            assert!(run_helper(&h, &zip_path, &out, &p), "{:?}", h.tool);
            assert_eq!(std::fs::read(out.join("a/b.txt")).unwrap(), b"hello", "{:?}", h.tool);
        }
        std::env::set_var("LANTERN_NO_UNPACKER", "1");
        let out = dir.join("own");
        extract(&zip_path, &out, &p).unwrap();
        std::env::remove_var("LANTERN_NO_UNPACKER");
        assert_eq!(std::fs::read(out.join("a/b.txt")).unwrap(), b"hello");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
