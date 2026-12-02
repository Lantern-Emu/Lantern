//! Importing the user's own console files (3DS keys, seed database, DS / GBA BIOS…) from a
//! zip, a 7z, a folder or a single file.
//!
//! Each file is recognised by its name *and* checked by its contents (size, layout), then
//! copied to the two places Lantern uses: its own config folder (`~/.config/lantern/3ds`,
//! `ds`, `gba`) and the shared `~/Games/Lantern/System Files` folder (with SHA1SUMS refreshed).
//! A different file already in place is renamed `<name>.old-<date>`, never overwritten.
//! Key values are never printed.

use crate::config::{config_dir, system_files_dir};
use std::io::Read;
use std::path::Path;

/// Nothing Lantern imports is bigger than this (DS firmware is at most 512 KB).
const MAX: u64 = 1 << 20;

/// A console file Lantern knows.
struct Kind {
    /// The file's usual name, used for both copies.
    name: &'static str,
    /// What it is, for the report.
    what: &'static str,
    /// Sub-folder: in ~/.config/lantern and in ~/Games/Lantern/System Files.
    lantern_dir: &'static str,
    shared_dir: &'static str,
    /// Only the owner may read it (keys).
    private: bool,
}

const KINDS: [Kind; 8] = [
    Kind { name: "aes_keys.txt", what: "3DS keys", lantern_dir: "3ds", shared_dir: "3DS", private: true },
    Kind { name: "seeddb.bin", what: "3DS seed database", lantern_dir: "3ds", shared_dir: "3DS", private: false },
    Kind { name: "boot9.bin", what: "3DS ARM9 boot ROM", lantern_dir: "3ds", shared_dir: "3DS", private: true },
    Kind { name: "boot11.bin", what: "3DS ARM11 boot ROM", lantern_dir: "3ds", shared_dir: "3DS", private: true },
    Kind { name: "bios7.bin", what: "DS ARM7 BIOS", lantern_dir: "ds", shared_dir: "DS", private: false },
    Kind { name: "bios9.bin", what: "DS ARM9 BIOS", lantern_dir: "ds", shared_dir: "DS", private: false },
    Kind { name: "firmware.bin", what: "DS firmware", lantern_dir: "ds", shared_dir: "DS", private: false },
    Kind { name: "gba_bios.bin", what: "GBA BIOS", lantern_dir: "gba", shared_dir: "GBA", private: false },
];

/// Which known file this is, from its name and contents. Err(reason) when the name says
/// what it should be but the contents don't fit.
fn classify(name: &str, b: &[u8]) -> Option<Result<usize, String>> {
    let n = name.to_ascii_lowercase();
    let stem = n.rsplit_once('.').map(|(s, _)| s).unwrap_or(&n);
    let ext = n.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    let bin = ["bin", "rom", ""].contains(&ext);
    let size = |i: usize, ok: bool, want: &str| Some(if ok { Ok(i) } else { Err(format!("{name}: looks like the {} by its name, but it's {} bytes (expected {want})", KINDS[i].what, b.len())) });
    if ext == "txt" && (stem.contains("aes_keys") || stem.contains("aeskeys")) || (ext == "txt" && is_aes_keys(b)) {
        return Some(if is_aes_keys(b) { Ok(0) } else { Err(format!("{name}: no 3DS key lines (slot0x…KeyX=…) inside")) });
    }
    if !bin {
        return None;
    }
    if stem.contains("seeddb") {
        return size(1, is_seeddb(b), "a seed count followed by 32-byte entries");
    }
    if stem == "boot9" || stem == "boot9_prot" {
        return size(2, b.len() == 0x10000 || b.len() == 0x8000, "65536 or 32768");
    }
    if stem == "boot11" {
        return size(3, b.len() == 0x10000, "65536");
    }
    // GBA before DS: "gba_bios" has no 7/9 in it, and both GBA and bios7 are 16 KB.
    if stem.contains("gba") && stem.contains("bios") {
        return size(7, b.len() == 0x4000, "16384");
    }
    if stem.contains("bios7") || stem == "biosnds7" || stem.contains("arm7") && stem.contains("bios") {
        return size(4, b.len() == 0x4000, "16384");
    }
    if stem.contains("bios9") || stem == "biosnds9" || stem.contains("arm9") && stem.contains("bios") {
        return size(5, b.len() == 0x1000, "4096");
    }
    if stem == "firmware" || stem.contains("firmware") && stem.contains("ds") {
        return size(6, [0x20000, 0x40000, 0x80000].contains(&b.len()), "128, 256 or 512 KB");
    }
    None
}

fn is_aes_keys(b: &[u8]) -> bool {
    let Ok(t) = std::str::from_utf8(b) else { return false };
    t.lines().filter(|l| {
        let l = l.trim().to_ascii_lowercase();
        let Some((k, v)) = l.split_once('=') else { return false };
        (k.starts_with("slot0x") || k.starts_with("common")) && v.trim().len() == 32 && v.trim().chars().all(|c| c.is_ascii_hexdigit())
    })
    .count()
        >= 2
}

fn is_seeddb(b: &[u8]) -> bool {
    b.len() >= 0x10 && {
        let n = u32::from_le_bytes(b[0..4].try_into().unwrap()) as usize;
        n > 0 && b.len() == 0x10 + n * 0x20
    }
}

/// Everything small enough to be a console file in `src`: (name shown, bytes).
fn gather(src: &Path) -> Result<Vec<(String, Vec<u8>)>, String> {
    let ext = src.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let mut out = Vec::new();
    if src.is_dir() {
        walk(src, src, 0, &mut out);
    } else if ext == "zip" {
        let f = std::fs::File::open(src).map_err(|e| e.to_string())?;
        let mut z = zip::ZipArchive::new(f).map_err(|e| format!("not a readable zip: {e}"))?;
        for i in 0..z.len() {
            let mut e = z.by_index(i).map_err(|e| e.to_string())?;
            if e.is_dir() || e.size() > MAX {
                continue;
            }
            let Some(rel) = e.enclosed_name() else { continue };
            let mut b = Vec::new();
            e.read_to_end(&mut b).map_err(|e| format!("unpacking failed: {e}"))?;
            out.push((rel.to_string_lossy().into_owned(), b));
        }
    } else if ext == "7z" {
        let tmp = config_dir().join(format!("import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let r = sevenz_rust::decompress_file(src, &tmp).map_err(|e| format!("unpacking failed: {e}"));
        if r.is_ok() {
            walk(&tmp, &tmp, 0, &mut out);
        }
        let _ = std::fs::remove_dir_all(&tmp);
        r?;
    } else if ext == "rar" {
        return Err("RAR archives aren't supported; unpack it first (or use .zip / .7z)".into());
    } else {
        let md = std::fs::metadata(src).map_err(|e| e.to_string())?;
        if md.len() > MAX {
            return Err(format!("{} is too big to be a console file", src.display()));
        }
        let b = std::fs::read(src).map_err(|e| e.to_string())?;
        out.push((src.file_name().unwrap_or_default().to_string_lossy().into_owned(), b));
    }
    Ok(out)
}

fn walk(root: &Path, dir: &Path, depth: usize, out: &mut Vec<(String, Vec<u8>)>) {
    if depth > 4 {
        return;
    }
    let mut es: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    es.sort();
    for p in es {
        if p.is_symlink() {
            continue;
        }
        if p.is_dir() {
            walk(root, &p, depth + 1, out);
        } else if std::fs::metadata(&p).map(|m| m.len() <= MAX).unwrap_or(false) {
            if let Ok(b) = std::fs::read(&p) {
                out.push((p.strip_prefix(root).unwrap_or(&p).to_string_lossy().into_owned(), b));
            }
        }
    }
}

/// True if a folder holds something worth importing (for the explorer's "Import this folder").
pub fn folder_has_some(dir: &Path) -> bool {
    std::fs::read_dir(dir).into_iter().flatten().flatten().any(|e| {
        let n = e.file_name().to_string_lossy().into_owned();
        e.metadata().map(|m| m.is_file() && m.len() <= MAX).unwrap_or(false) && std::fs::read(e.path()).ok().and_then(|b| classify(&n, &b)).map(|r| r.is_ok()).unwrap_or(false)
    })
}

/// Files the explorer offers for import.
pub fn pickable(p: &Path) -> bool {
    let e = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    ["zip", "7z", "txt", "bin", "rom"].contains(&e.as_str())
}

/// Puts `b` at `dest`. Ok(true) = written, Ok(false) = the same file was already there.
fn place(dest: &Path, b: &[u8], private: bool, read_only: bool) -> Result<bool, String> {
    if std::fs::read(dest).map(|old| old == b).unwrap_or(false) {
        return Ok(false);
    }
    let dir = dest.parent().unwrap();
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    if dest.exists() {
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let old = dir.join(format!("{}.old-{stamp}", dest.file_name().unwrap().to_string_lossy()));
        std::fs::rename(dest, &old).map_err(|e| format!("couldn't set the old {} aside: {e}", dest.display()))?;
    }
    let tmp = dir.join(format!(".{}.new", dest.file_name().unwrap().to_string_lossy()));
    std::fs::write(&tmp, b).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = match (private, read_only) {
            (true, true) => 0o400,
            (true, false) => 0o600,
            (false, true) => 0o444,
            (false, false) => 0o644,
        };
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(mode));
    }
    std::fs::rename(&tmp, dest).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Rewrites ~/Games/Lantern/System Files/SHA1SUMS for every console file in it.
fn refresh_sums(root: &Path) {
    use sha1::{Digest, Sha1};
    let mut lines = Vec::new();
    for k in &KINDS {
        let p = root.join(k.shared_dir).join(k.name);
        if let Ok(b) = std::fs::read(&p) {
            let h: String = Sha1::digest(&b).iter().map(|x| format!("{x:02x}")).collect();
            lines.push(format!("{h}  {}/{}", k.shared_dir, k.name));
        }
    }
    lines.sort_by(|a, b| a[42..].cmp(&b[42..]));
    let _ = std::fs::write(root.join("SHA1SUMS"), lines.join("\n") + "\n");
}

/// Imports every console file found in `src` (zip, 7z, folder or one file). Returns the
/// report, one line per file.
pub fn import(src: &Path) -> Result<String, String> {
    // The player's PokéSprite zip goes to the Poké Bank's sprites instead.
    if src.is_file() && crate::sprites::is_pokesprite(src) {
        return crate::sprites::import_pokesprite(src);
    }
    import_into(src, &config_dir(), &system_files_dir())
}

fn import_into(src: &Path, lantern: &Path, shared: &Path) -> Result<String, String> {
    let files = gather(src)?;
    let mut done = [false; KINDS.len()];
    let mut lines = Vec::new();
    let mut skipped = Vec::new();
    for (name, b) in &files {
        let short = Path::new(name).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| name.clone());
        match classify(&short, b) {
            None => skipped.push(short),
            Some(Err(e)) => lines.push(format!("✗ {e}")),
            Some(Ok(i)) if done[i] => lines.push(format!("✗ {name}: a second {} in the same import; kept the first", KINDS[i].what)),
            Some(Ok(i)) => {
                done[i] = true;
                let k = &KINDS[i];
                let a = place(&lantern.join(k.lantern_dir).join(k.name), b, k.private, false);
                let s = place(&shared.join(k.shared_dir).join(k.name), b, k.private, true);
                lines.push(match (a, s) {
                    (Ok(false), Ok(false)) => format!("✓ {} ({}): you already have this exact file", k.what, k.name),
                    (Ok(_), Ok(_)) => format!("✓ {} ({}) imported", k.what, k.name),
                    (Err(e), _) | (_, Err(e)) => format!("✗ {} ({}): {e}", k.what, k.name),
                });
            }
        }
    }
    if done.iter().any(|d| *d) {
        refresh_sums(shared);
    }
    if lines.is_empty() {
        return Err(format!(
            "No console files found in {}. Lantern imports aes_keys.txt, seeddb.bin, boot9.bin / boot11.bin (3DS), bios7.bin, bios9.bin, firmware.bin (DS) and gba_bios.bin (GBA).",
            src.file_name().unwrap_or_default().to_string_lossy()
        ));
    }
    let any_new = lines.iter().any(|l| l.ends_with(" imported"));
    if any_new {
        lines.push(String::new());
        lines.push(format!("Copied to Lantern's own folder and to {}. Anything they replaced was kept as .old-<date>.", short_path(shared)));
    }
    if !skipped.is_empty() {
        lines.push(format!("Left alone (not console files): {}", if skipped.len() > 6 { format!("{} and {} more", skipped[..6].join(", "), skipped.len() - 6) } else { skipped.join(", ") }));
    }
    Ok(lines.join("\n"))
}

fn short_path(p: &Path) -> String {
    match p.strip_prefix(crate::config::home()) {
        Ok(r) => format!("~/{}", r.display()),
        Err(_) => p.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_keys() -> Vec<u8> {
        b"slot0x25KeyX=00112233445566778899AABBCCDDEEFF\nslot0x2CKeyX=FFEEDDCCBBAA99887766554433221100\n".to_vec()
    }

    #[test]
    fn recognises_files() {
        assert_eq!(classify("aes_keys.txt", &fake_keys()).unwrap().unwrap(), 0);
        assert!(classify("aes_keys.txt", b"hello").unwrap().is_err());
        assert!(classify("readme.txt", b"hello").is_none());
        let mut seed = vec![0u8; 0x10 + 2 * 0x20];
        seed[0] = 2;
        assert_eq!(classify("seeddb.bin", &seed).unwrap().unwrap(), 1);
        assert_eq!(classify("bios7.bin", &[0; 0x4000]).unwrap().unwrap(), 4);
        assert_eq!(classify("biosnds9.rom", &[0; 0x1000]).unwrap().unwrap(), 5);
        assert_eq!(classify("gba_bios.bin", &[0; 0x4000]).unwrap().unwrap(), 7);
        assert!(classify("bios9.bin", &[0; 0x4000]).unwrap().is_err());
        assert!(classify("game.bin", &[0; 0x4000]).is_none());
    }

    #[test]
    fn imports_a_zip_and_keeps_old_files() {
        let t = std::env::temp_dir().join(format!("lantern-sysfiles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        std::fs::create_dir_all(&t).unwrap();
        let zp = t.join("dump.zip");
        {
            let mut z = zip::ZipWriter::new(std::fs::File::create(&zp).unwrap());
            let o = zip::write::SimpleFileOptions::default();
            use std::io::Write;
            z.start_file("gm9/aes_keys.txt", o).unwrap();
            z.write_all(&fake_keys()).unwrap();
            z.start_file("melonDS/bios7.bin", o).unwrap();
            z.write_all(&[7u8; 0x4000]).unwrap();
            z.start_file("notes.md", o).unwrap();
            z.write_all(b"hi").unwrap();
            z.finish().unwrap();
        }
        let (l, s) = (t.join("cfg"), t.join("sys"));
        std::fs::create_dir_all(s.join("DS")).unwrap();
        std::fs::write(s.join("DS/bios7.bin"), [1u8; 0x4000]).unwrap();
        let r = import_into(&zp, &l, &s).unwrap();
        assert!(r.contains("3DS keys (aes_keys.txt) imported"), "{r}");
        assert!(r.contains("notes.md"), "{r}");
        assert!(!r.contains("00112233"), "key value leaked: {r}");
        assert_eq!(std::fs::read(l.join("ds/bios7.bin")).unwrap(), vec![7u8; 0x4000]);
        assert_eq!(std::fs::read(s.join("DS/bios7.bin")).unwrap(), vec![7u8; 0x4000]);
        assert!(std::fs::read_dir(s.join("DS")).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("bios7.bin.old-")));
        assert!(std::fs::read_to_string(s.join("SHA1SUMS")).unwrap().contains("3DS/aes_keys.txt"));
        // Again: nothing changes.
        let r2 = import_into(&zp, &l, &s).unwrap();
        assert!(r2.contains("already have this exact file") && !r2.contains(" imported"), "{r2}");
        let _ = std::fs::remove_dir_all(&t);
    }
}

#[cfg(test)]
mod real {
    /// LANTERN_IMPORT_SRC=<zip/folder> LANTERN_IMPORT_TO=<empty dir>: imports real files
    /// into a throwaway place and prints the report.
    #[test]
    #[ignore]
    fn import_real() {
        let src = std::path::PathBuf::from(std::env::var("LANTERN_IMPORT_SRC").unwrap());
        let to = std::path::PathBuf::from(std::env::var("LANTERN_IMPORT_TO").unwrap());
        println!("{}", super::import_into(&src, &to.join("cfg"), &to.join("sys")).unwrap());
        println!("--- again ---\n{}", super::import_into(&src, &to.join("cfg"), &to.join("sys")).unwrap());
    }
}
