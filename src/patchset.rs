//! 3DS "patch sets" (the format of the Legacy patcher, e.g. Pokémon Y Legacy): a folder
//! with `_base_manifest.json` (every file of the clean game with its size, CRC32 and
//! SHA-256), an `.rsf`, and per-file patches: `.bps` for small files and `.garcpatch`
//! (a zip of per-member recipes) for the big GARC archives, loose or packed in
//! `exefs.7z` / `romfs.7z`.
//!
//! Lantern does the whole job itself, offline:
//! 1. reads the game's files straight out of an unencrypted .3ds / .cci / .cxi,
//! 2. checks every one of them against the manifest (the file check),
//! 3. applies the patches (each BPS and GARC patch checks its own result too),
//! 4. writes a new unencrypted .cxi with correct ExeFS / RomFS hashes, which the 3DS
//!    core runs as its own title (the patched exheader gives it its own title ID and
//!    save), leaving the original game untouched.

use crate::config::{data_dir, write_atomic};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

type R<T> = Result<T, String>;
const MU: u64 = 0x200;
const BLOCK: u64 = 0x1000;

fn e<E: std::fmt::Display>(x: E) -> String {
    x.to_string()
}
fn u32le(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn u64le(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}
fn align(x: u64, a: u64) -> u64 {
    x.div_ceil(a) * a
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

// ---- the patch set -------------------------------------------------------------

#[derive(Deserialize, Clone)]
pub struct BaseFile {
    pub path: String,
    pub size: u64,
    pub sha256: String,
    #[serde(default)]
    #[allow(dead_code)]
    pub crc32: String,
}

#[derive(Deserialize)]
struct Manifest {
    #[serde(default)]
    display_name: String,
    format: String,
    files: Vec<BaseFile>,
}

pub struct PatchSet {
    pub dir: PathBuf,
    pub name: String,
    base: Vec<BaseFile>,
}

/// Is this folder a patch set (or does it hold exactly one, one level down)?
pub fn find(dir: &Path) -> Option<PathBuf> {
    if dir.join("_base_manifest.json").is_file() {
        return Some(dir.to_path_buf());
    }
    let mut found = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), 0)];
    while let Some((d, depth)) = stack.pop() {
        for en in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = en.path();
            if p.is_dir() {
                if p.join("_base_manifest.json").is_file() {
                    found.push(p);
                } else if depth < 3 {
                    stack.push((p, depth + 1));
                }
            }
        }
    }
    (found.len() == 1).then(|| found.remove(0))
}

impl PatchSet {
    pub fn open(dir: &Path) -> R<PatchSet> {
        let text = std::fs::read_to_string(dir.join("_base_manifest.json")).map_err(|x| format!("patch set manifest: {x}"))?;
        let m: Manifest = serde_json::from_str(&text).map_err(|x| format!("patch set manifest: {x}"))?;
        if !m.format.starts_with("XY-BASE-MANIFEST") && !m.format.contains("BASE-MANIFEST") {
            return Err(format!("unsupported patch set format {}", m.format));
        }
        let name = if m.display_name.is_empty() { dir.file_name().unwrap_or_default().to_string_lossy().into_owned() } else { m.display_name };
        Ok(PatchSet { dir: dir.to_path_buf(), name, base: m.files })
    }

    fn want(&self, path: &str) -> Option<&BaseFile> {
        self.base.iter().find(|f| f.path == path)
    }
}

// ---- reading a 3DS image -------------------------------------------------------

/// An unencrypted NCCH (inside a .3ds / .cci, or a .cxi) and the files in it.
#[allow(dead_code)] // base, exheader, romfs, l3_off: kept with the parsed header
pub struct Image {
    f: File,
    base: u64,
    header: Vec<u8>,
    exheader: Vec<u8>,
    /// path → (absolute offset, size), for logo / plain / exefs files / romfs files.
    files: BTreeMap<String, (u64, u64)>,
    /// code.bin is stored compressed in the image.
    code_compressed: bool,
    romfs: u64,
    /// RomFS level 3: offset in the image, and its header + metadata tables.
    l3_off: u64,
    l3_meta: Vec<u8>,
    /// file metadata entry offset (within l3_meta) for each romfs path, in data order.
    l3_entries: Vec<(String, usize)>,
}

fn read_at(f: &mut File, off: u64, n: usize) -> R<Vec<u8>> {
    f.seek(SeekFrom::Start(off)).map_err(e)?;
    let mut v = vec![0u8; n];
    f.read_exact(&mut v).map_err(|x| format!("reading the game: {x}"))?;
    Ok(v)
}

fn utf16(b: &[u8]) -> String {
    let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    String::from_utf16_lossy(&u)
}

impl Image {
    pub fn open(path: &Path) -> R<Image> {
        let mut f = File::open(path).map_err(|x| format!("{}: {x}", path.display()))?;
        let mut base = 0;
        if read_at(&mut f, 0x100, 4)? == b"NCSD" {
            base = u32le(&read_at(&mut f, 0x120, 4)?, 0) as u64 * MU;
        }
        let header = read_at(&mut f, base, 0x200)?;
        if &header[0x100..0x104] != b"NCCH" {
            return Err("not a 3DS game image (.3ds / .cci / .cxi)".into());
        }
        if header[0x18F] & 4 == 0 {
            return Err("this 3DS game is still encrypted: use a decrypted dump".into());
        }
        let exheader = read_at(&mut f, base + 0x200, 0x800)?;
        let mut files = BTreeMap::new();
        files.insert("exheader.bin".into(), (base + 0x200, 0x800));
        let region = |o: usize| (u32le(&header, o) as u64 * MU, u32le(&header, o + 4) as u64 * MU);
        let (lo, ls) = region(0x198);
        if ls > 0 {
            files.insert("logo.bin".into(), (base + lo, ls));
        }
        let (po, ps) = region(0x190);
        if ps > 0 {
            files.insert("plain.bin".into(), (base + po, ps));
        }
        let (eo, _) = region(0x1A0);
        let eh = read_at(&mut f, base + eo, 0x200)?;
        for i in 0..10 {
            let name = String::from_utf8_lossy(&eh[i * 16..i * 16 + 8]).trim_end_matches('\0').to_string();
            if name.is_empty() {
                continue;
            }
            let (off, size) = (u32le(&eh, i * 16 + 8) as u64, u32le(&eh, i * 16 + 12) as u64);
            let n = if name == ".code" { "code".to_string() } else { name };
            files.insert(format!("exefs/{n}.bin"), (base + eo + 0x200 + off, size));
        }
        let code_compressed = exheader[0xD] & 1 != 0;
        // RomFS: IVFC header, then level 3 (the file system) first.
        let (ro, _) = region(0x1B0);
        let romfs = base + ro;
        let iv = read_at(&mut f, romfs, 0x60)?;
        if &iv[0..4] != b"IVFC" {
            return Err("the game's RomFS is missing or encrypted".into());
        }
        let master = u32le(&iv, 8) as u64;
        let l3_bs = 1u64 << u32le(&iv, 0x0C + 2 * 0x18 + 0x10);
        let l3_off = romfs + align(0x60 + master, l3_bs);
        let h3 = read_at(&mut f, l3_off, 0x28)?;
        let meta_len = u32le(&h3, 0x24) as usize; // file data offset = end of the tables
        let l3_meta = read_at(&mut f, l3_off, meta_len)?;
        let (dmeta, fmeta, data) = (u32le(&l3_meta, 0x0C) as usize, u32le(&l3_meta, 0x1C) as usize, u32le(&l3_meta, 0x24) as u64);
        let mut l3_entries = Vec::new();
        // Walk directories from the root.
        let mut stack = vec![(0usize, "romfs".to_string())];
        while let Some((d, path)) = stack.pop() {
            let de = dmeta + d;
            let child = u32le(&l3_meta, de + 8);
            let mut file = u32le(&l3_meta, de + 12);
            while file != 0xFFFF_FFFF {
                let fe = fmeta + file as usize;
                let nl = u32le(&l3_meta, fe + 0x1C) as usize;
                let name = utf16(&l3_meta[fe + 0x20..fe + 0x20 + nl]);
                let p = format!("{path}/{name}");
                let (off, size) = (u64le(&l3_meta, fe + 8), u64le(&l3_meta, fe + 0x10));
                files.insert(p.clone(), (l3_off + data + off, size));
                l3_entries.push((p, fe));
                file = u32le(&l3_meta, fe + 4);
            }
            let mut c = child;
            while c != 0xFFFF_FFFF {
                let ce = dmeta + c as usize;
                let nl = u32le(&l3_meta, ce + 0x14) as usize;
                let name = utf16(&l3_meta[ce + 0x18..ce + 0x18 + nl]);
                stack.push((c as usize, format!("{path}/{name}")));
                c = u32le(&l3_meta, ce + 4);
            }
        }
        l3_entries.sort_by_key(|(_, fe)| u64le(&l3_meta, fe + 8));
        Ok(Image { f, base, header, exheader, files, code_compressed, romfs, l3_off, l3_meta, l3_entries })
    }

    /// A whole file from the image (code.bin decompressed, logo / plain cut to size).
    pub fn read(&mut self, path: &str, size_hint: Option<u64>) -> R<Vec<u8>> {
        let (off, size) = *self.files.get(path).ok_or_else(|| format!("{path} isn't in the game"))?;
        let n = size_hint.filter(|h| *h <= size && !path.starts_with("romfs/")).unwrap_or(size);
        let mut v = read_at(&mut self.f, off, n as usize)?;
        if path == "exefs/code.bin" && self.code_compressed {
            v = blz_decompress(&v)?;
        }
        Ok(v)
    }

    /// SHA-256 of a file, streamed (romfs files can be a gigabyte).
    fn sha(&mut self, path: &str, size_hint: Option<u64>) -> R<(u64, String)> {
        let (off, size) = *self.files.get(path).ok_or_else(|| format!("{path} isn't in the game"))?;
        if !path.starts_with("romfs/") {
            let v = self.read(path, size_hint)?;
            return Ok((v.len() as u64, hex(&Sha256::digest(&v))));
        }
        self.f.seek(SeekFrom::Start(off)).map_err(e)?;
        let mut h = Sha256::new();
        let mut left = size;
        let mut buf = vec![0u8; 1 << 20];
        while left > 0 {
            let n = left.min(buf.len() as u64) as usize;
            self.f.read_exact(&mut buf[..n]).map_err(e)?;
            h.update(&buf[..n]);
            left -= n as u64;
        }
        Ok((size, hex(&h.finalize())))
    }

}

/// The members of a GARC archive (each member's first copy). None if it isn't one.
pub fn garc_files(b: &[u8]) -> Option<Vec<&[u8]>> {
    let u32at = |o: usize| b.get(o..o + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()));
    if b.get(..4)? != b"CRAG" {
        return None;
    }
    let (fato, data) = (u32at(4)? as usize, u32at(0x10)? as usize);
    if b.get(fato..fato + 4)? != b"OTAF" {
        return None;
    }
    let count = u16::from_le_bytes(b.get(fato + 8..fato + 10)?.try_into().ok()?) as usize;
    let fatb = fato + u32at(fato + 4)? as usize;
    if b.get(fatb..fatb + 4)? != b"BTAF" {
        return None;
    }
    (0..count)
        .map(|i| {
            let e = fatb + 12 + u32at(fato + 12 + 4 * i)? as usize;
            let (start, len) = (u32at(e + 4)? as usize, u32at(e + 12)? as usize);
            b.get(data + start..data + start + len)
        })
        .collect()
}

/// The pieces of a "WD" / "BM" mini archive (packed inside one GARC member). None if it isn't one.
pub fn mini_files(b: &[u8]) -> Option<Vec<&[u8]>> {
    if !matches!(b.get(..2)?, b"WD" | b"BM") {
        return None;
    }
    let count = u16::from_le_bytes(b.get(2..4)?.try_into().ok()?) as usize;
    let at = |i: usize| b.get(4 + 4 * i..8 + 4 * i).map(|x| u32::from_le_bytes(x.try_into().unwrap()) as usize);
    (0..count).map(|i| b.get(at(i)?..at(i + 1)?)).collect()
}

/// The lines of a Gen 6 / 7 text file (decrypted). Text variables are dropped and page
/// breaks become spaces; None if it isn't one.
pub fn ctr_text(b: &[u8]) -> Option<Vec<String>> {
    let u16at = |o: usize| b.get(o..o + 2).map(|x| u16::from_le_bytes([x[0], x[1]]));
    let u32at = |o: usize| b.get(o..o + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()));
    if u16at(0)? != 1 {
        return None;
    }
    let lines = u16at(2)? as usize;
    let section = u32at(0x0C)? as usize;
    let mut key: u16 = 0x7C89;
    let mut out = Vec::with_capacity(lines);
    for i in 0..lines {
        let (off, len) = (u32at(section + 4 + i * 8)? as usize, u16at(section + 8 + i * 8)? as usize);
        let mut k = key;
        let mut chars = Vec::with_capacity(len);
        for j in 0..len {
            chars.push(u16at(section + off + 2 * j)? ^ k);
            k = k.rotate_left(3);
        }
        let mut s = String::new();
        let mut j = 0;
        while j < chars.len() && chars[j] != 0 {
            match chars[j] {
                // A variable: its length (in characters), then its code and arguments.
                0x10 => {
                    let n = chars.get(j + 1).copied().unwrap_or(0) as usize;
                    if matches!(chars.get(j + 2), Some(0xBE00 | 0xBE01)) {
                        s.push(' ');
                    }
                    j += 2 + n;
                    continue;
                }
                0xE08E => s.push('♂'),
                0xE08F => s.push('♀'),
                c => s.extend(char::from_u32(c as u32).filter(|c| !c.is_control() || *c == '\n')),
            }
            j += 1;
        }
        out.push(s);
        key = key.wrapping_add(0x2983);
    }
    Some(out)
}

/// 3DS code.bin "backwards LZ" decompression.
pub fn blz_decompress(data: &[u8]) -> R<Vec<u8>> {
    if data.len() < 8 {
        return Err("code.bin too short".into());
    }
    let n = data.len();
    let enc = u32le(data, n - 8);
    let inc = u32le(data, n - 4) as usize;
    let (hdr, enc_len) = ((enc >> 24) as usize, (enc & 0xFF_FFFF) as usize);
    let mut out = data.to_vec();
    out.resize(n + inc, 0);
    let (mut src, mut dst) = (n - hdr, n + inc);
    let stop = n.checked_sub(enc_len).ok_or("bad code.bin compression header")?;
    while src > stop {
        src -= 1;
        let mut flag = out[src];
        for _ in 0..8 {
            if src <= stop {
                break;
            }
            if flag & 0x80 != 0 {
                src -= 2;
                let v = out[src] as usize | (out[src + 1] as usize) << 8;
                let (len, disp) = ((v >> 12) + 3, (v & 0xFFF) + 3);
                for _ in 0..len {
                    dst = dst.checked_sub(1).ok_or("bad compressed code.bin")?;
                    out[dst] = *out.get(dst + disp).ok_or("bad compressed code.bin")?;
                }
            } else {
                src -= 1;
                dst -= 1;
                out[dst] = out[src];
            }
            flag <<= 1;
        }
    }
    Ok(out)
}

/// Standard LZ11 (type 0x11) decompression, as used inside GARC archives.
pub fn lz11_decode(src: &[u8]) -> R<Vec<u8>> {
    if src.len() < 4 || src[0] != 0x11 {
        return Err("not LZ11 data".into());
    }
    let mut size = (u32le(src, 0) >> 8) as usize;
    let mut p = 4;
    if size == 0 {
        size = u32le(src, 4) as usize;
        p = 8;
    }
    let mut out = Vec::with_capacity(size);
    let byte = |p: &mut usize| -> R<u8> {
        let b = *src.get(*p).ok_or("truncated LZ11 data")?;
        *p += 1;
        Ok(b)
    };
    while out.len() < size {
        let flags = byte(&mut p)?;
        for bit in (0..8).rev() {
            if out.len() >= size {
                break;
            }
            if flags & (1 << bit) == 0 {
                out.push(byte(&mut p)?);
                continue;
            }
            let b1 = byte(&mut p)? as usize;
            let (len, disp) = match b1 >> 4 {
                0 => {
                    let b2 = byte(&mut p)? as usize;
                    let b3 = byte(&mut p)? as usize;
                    (((b1 & 0xF) << 4 | b2 >> 4) + 0x11, ((b2 & 0xF) << 8 | b3) + 1)
                }
                1 => {
                    let b2 = byte(&mut p)? as usize;
                    let b3 = byte(&mut p)? as usize;
                    let b4 = byte(&mut p)? as usize;
                    (((b1 & 0xF) << 12 | b2 << 4 | b3 >> 4) + 0x111, ((b3 & 0xF) << 8 | b4) + 1)
                }
                hi => {
                    let b2 = byte(&mut p)? as usize;
                    (hi + 1, ((b1 & 0xF) << 8 | b2) + 1)
                }
            };
            let start = out.len().checked_sub(disp).ok_or("bad LZ11 back-reference")?;
            for k in 0..len {
                let c = out[start + k];
                out.push(c);
            }
        }
    }
    out.truncate(size);
    Ok(out)
}

fn zlib(data: &[u8]) -> R<Vec<u8>> {
    let mut v = Vec::new();
    flate2::read::ZlibDecoder::new(data).read_to_end(&mut v).map_err(|x| format!("corrupt patch data: {x}"))?;
    Ok(v)
}

/// Rebuilds the exact packed LZ11 bytes from the raw data and a "LZR2" recipe (the
/// original compressor's flag bytes and back-references; literals come from `raw`).
fn lz11_from_recipe(raw: &[u8], recipe: &[u8]) -> R<Vec<u8>> {
    if recipe.len() < 28 || &recipe[0..4] != b"LZR2" {
        return Err("invalid LZ11 recipe".into());
    }
    let (raw_size, target, flags_len, refs_len) = (u64le(recipe, 4) as usize, u64le(recipe, 12) as usize, u32le(recipe, 20) as usize, u32le(recipe, 24) as usize);
    if 28 + flags_len + refs_len != recipe.len() || raw.len() != raw_size {
        return Err("LZ11 recipe doesn't fit this data".into());
    }
    let flags = &recipe[28..28 + flags_len];
    let refs = &recipe[28 + flags_len..];
    let mut out = vec![0u8; target];
    out[0..4].copy_from_slice(&[0x11, raw_size as u8, (raw_size >> 8) as u8, (raw_size >> 16) as u8]);
    let (mut o, mut r, mut rp) = (4usize, 0usize, 0usize);
    let put = |out: &mut Vec<u8>, o: &mut usize, b: &[u8]| -> R<()> {
        out.get_mut(*o..*o + b.len()).ok_or("LZ11 recipe output overflow")?.copy_from_slice(b);
        *o += b.len();
        Ok(())
    };
    'f: for &flag in flags {
        if r >= raw_size {
            break;
        }
        put(&mut out, &mut o, &[flag])?;
        if flag == 0 {
            let n = 8.min(raw_size - r);
            put(&mut out, &mut o, &raw[r..r + n])?;
            r += n;
            continue;
        }
        for bit in (0..8).rev() {
            if r >= raw_size {
                continue 'f;
            }
            if flag & (1 << bit) == 0 {
                put(&mut out, &mut o, &raw[r..r + 1])?;
                r += 1;
                continue;
            }
            let b1 = *refs.get(rp).ok_or("truncated LZ11 recipe")? as usize;
            let (tl, len) = match b1 >> 4 {
                0 => (3, ((b1 & 0xF) << 4 | (*refs.get(rp + 1).ok_or("truncated LZ11 recipe")? as usize) >> 4) + 17),
                1 => {
                    let (b2, b3) = (*refs.get(rp + 1).ok_or("truncated LZ11 recipe")? as usize, *refs.get(rp + 2).ok_or("truncated LZ11 recipe")? as usize);
                    (4, ((b1 & 0xF) << 12 | b2 << 4 | b3 >> 4) + 273)
                }
                hi => (2, hi + 1),
            };
            put(&mut out, &mut o, refs.get(rp..rp + tl).ok_or("truncated LZ11 recipe")?)?;
            rp += tl;
            r = raw_size.min(r + len);
        }
    }
    if r != raw_size || rp != refs.len() || o != target {
        return Err("LZ11 recipe output mismatch".into());
    }
    Ok(out)
}

/// "RDP2" raw delta: copies from the source and literal runs.
fn apply_delta(src: &[u8], blob: &[u8]) -> R<Vec<u8>> {
    let p = zlib(blob)?;
    if p.len() < 28 || &p[0..4] != b"RDP2" {
        return Err("invalid raw delta".into());
    }
    let (ss, ts, ops) = (u64le(&p, 4) as usize, u64le(&p, 12) as usize, u32le(&p, 24));
    if src.len() != ss {
        return Err("raw delta source size mismatch".into());
    }
    let mut out = Vec::with_capacity(ts);
    let mut pos = 28;
    for _ in 0..ops {
        let kind = *p.get(pos).ok_or("truncated raw delta")?;
        pos += 1;
        match kind {
            0 => {
                let (off, len) = (u64le(&p, pos) as usize, u64le(&p, pos + 8) as usize);
                pos += 16;
                out.extend_from_slice(src.get(off..off + len).ok_or("raw copy outside source")?);
            }
            1 => {
                let len = u64le(&p, pos) as usize;
                pos += 8;
                out.extend_from_slice(p.get(pos..pos + len).ok_or("truncated raw literal")?);
                pos += len;
            }
            _ => return Err("unknown raw delta operation".into()),
        }
    }
    if out.len() != ts {
        return Err("raw delta target size mismatch".into());
    }
    Ok(out)
}

#[derive(Deserialize, Clone)]
struct GarcRecord {
    entry_index: usize,
    sub_index: u32,
    mode: String,
    #[serde(default)]
    source_offset: u64,
    #[serde(default)]
    source_length: u64,
    #[serde(default)]
    source_encoding: String,
    #[serde(default)]
    raw_mode: String,
    #[serde(default)]
    raw_size: usize,
    #[serde(default)]
    raw_blob: String,
    #[serde(default)]
    recipe_blob: String,
    #[serde(default)]
    target_encoding: String,
    #[serde(default)]
    blob: String,
    target_length: u64,
    target_padded_length: u64,
}

#[derive(Deserialize)]
struct GarcManifest {
    format: String,
    garc_version: u16,
    entry_count: usize,
    records: Vec<GarcRecord>,
    source_size: u64,
    source_sha256: String,
    target_size: u64,
    target_sha256: String,
}

/// GARC header and tables in the canonical (pk3DS-style) layout for these members.
fn garc_prefix(version: u16, entry_count: usize, recs: &[GarcRecord]) -> R<Vec<u8>> {
    let mut by_entry: Vec<Vec<&GarcRecord>> = vec![Vec::new(); entry_count];
    for r in recs {
        if r.entry_index >= entry_count || r.sub_index >= 32 {
            return Err("invalid GARC member index".into());
        }
        by_entry[r.entry_index].push(r);
    }
    let (mut fato, mut fatb_size, mut cursor, mut big, mut big_pad) = (Vec::new(), 0u32, 0u64, 0u64, 0u64);
    let mut rows = Vec::new();
    for ent in by_entry.iter_mut() {
        ent.sort_by_key(|r| r.sub_index);
        fato.push(fatb_size);
        fatb_size += 4;
        let mut vector = 0u32;
        let mut rr = Vec::new();
        for r in ent.iter() {
            vector |= 1 << r.sub_index;
            rr.push((cursor, cursor + r.target_padded_length, r.target_length));
            cursor += r.target_padded_length;
            big = big.max(r.target_length);
            big_pad = big_pad.max(r.target_padded_length);
            fatb_size += 12;
        }
        rows.push((vector, rr));
    }
    let header_size: u32 = if version == 0x600 { 36 } else { 28 };
    let mut out = Vec::new();
    out.extend_from_slice(b"CRAG");
    out.extend_from_slice(&header_size.to_le_bytes());
    out.extend_from_slice(&0xFEFFu16.to_le_bytes());
    out.extend_from_slice(&version.to_le_bytes());
    out.extend_from_slice(&4u32.to_le_bytes());
    out.extend_from_slice(&[0u8; 12]);
    if version == 0x600 {
        out.extend_from_slice(&[0u8; 8]);
    }
    out.extend_from_slice(b"OTAF");
    out.extend_from_slice(&(12 + entry_count as u32 * 4).to_le_bytes());
    out.extend_from_slice(&(entry_count as u16).to_le_bytes());
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    for o in fato {
        out.extend_from_slice(&o.to_le_bytes());
    }
    out.extend_from_slice(b"BTAF");
    out.extend_from_slice(&(12 + fatb_size).to_le_bytes());
    out.extend_from_slice(&(recs.len() as u32).to_le_bytes());
    for (vector, rr) in rows {
        out.extend_from_slice(&vector.to_le_bytes());
        for (s, en, l) in rr {
            out.extend_from_slice(&(s as u32).to_le_bytes());
            out.extend_from_slice(&(en as u32).to_le_bytes());
            out.extend_from_slice(&(l as u32).to_le_bytes());
        }
    }
    out.extend_from_slice(b"BMIF");
    out.extend_from_slice(&12u32.to_le_bytes());
    out.extend_from_slice(&(cursor as u32).to_le_bytes());
    let data_start = out.len() as u32;
    out[16..20].copy_from_slice(&data_start.to_le_bytes());
    out[20..24].copy_from_slice(&((data_start as u64 + cursor) as u32).to_le_bytes());
    if version == 0x400 {
        out[24..28].copy_from_slice(&(big as u32).to_le_bytes());
    } else {
        out[24..28].copy_from_slice(&(big_pad as u32).to_le_bytes());
        out[28..32].copy_from_slice(&(big as u32).to_le_bytes());
        out[32..36].copy_from_slice(&4u32.to_le_bytes());
    }
    Ok(out)
}

/// Applies a .garcpatch to the GARC at `src_off` in the image, writing the result to `out`.
fn apply_garc(img: &mut Image, src_off: u64, patch: &Path, out: &Path, progress: &dyn Fn(String)) -> R<u64> {
    let f = File::open(patch).map_err(e)?;
    let mut z = zip::ZipArchive::new(f).map_err(|x| format!("{}: {x}", patch.display()))?;
    let read_member = |z: &mut zip::ZipArchive<File>, name: &str| -> R<Vec<u8>> {
        let mut v = Vec::new();
        z.by_name(name).map_err(|x| format!("{name}: {x}"))?.read_to_end(&mut v).map_err(e)?;
        Ok(v)
    };
    let m: GarcManifest = serde_json::from_slice(&read_member(&mut z, "manifest.json")?).map_err(e)?;
    if !m.format.starts_with("XY-GARC-PATCH-2") {
        return Err(format!("unsupported GARC patch format {}", m.format));
    }
    let _ = (&m.source_size, &m.source_sha256);
    let prefix = garc_prefix(m.garc_version, m.entry_count, &m.records)?;
    let mut w = std::io::BufWriter::with_capacity(1 << 20, File::create(out).map_err(e)?);
    let mut sha = Sha256::new();
    let mut total = 0u64;
    let mut emit = |w: &mut std::io::BufWriter<File>, b: &[u8]| -> R<()> {
        w.write_all(b).map_err(e)?;
        sha.update(b);
        total += b.len() as u64;
        Ok(())
    };
    emit(&mut w, &prefix)?;
    let n = m.records.len();
    for (i, r) in m.records.iter().enumerate() {
        if i % 200 == 0 {
            progress(format!("{}: member {}/{}", patch.file_name().unwrap_or_default().to_string_lossy(), i, n));
        }
        let packed = match r.mode.as_str() {
            "copy_packed" => {
                if r.source_length != r.target_length {
                    return Err("packed-copy GARC member length mismatch".into());
                }
                read_at(&mut img.f, src_off + r.source_offset, r.source_length as usize)?
            }
            "literal_packed" => read_member(&mut z, &r.blob)?,
            "rebuild_raw" => {
                let packed_src = read_at(&mut img.f, src_off + r.source_offset, r.source_length as usize)?;
                let raw = match r.source_encoding.as_str() {
                    "lz11" => lz11_decode(&packed_src)?,
                    "raw" => packed_src,
                    x => return Err(format!("unknown GARC source encoding {x}")),
                };
                let target_raw = match r.raw_mode.as_str() {
                    "same" => raw,
                    "xor_zlib" => {
                        let x = zlib(&read_member(&mut z, &r.raw_blob)?)?;
                        if raw.len() != r.raw_size || x.len() != r.raw_size {
                            return Err("XOR patch size mismatch".into());
                        }
                        raw.iter().zip(&x).map(|(a, b)| a ^ b).collect()
                    }
                    "delta" => apply_delta(&raw, &read_member(&mut z, &r.raw_blob)?)?,
                    x => return Err(format!("unknown GARC reconstruction mode {x}")),
                };
                if target_raw.len() != r.raw_size {
                    return Err("rebuilt GARC member size mismatch".into());
                }
                match r.target_encoding.as_str() {
                    "raw" => target_raw,
                    "lz11" => lz11_from_recipe(&target_raw, &zlib(&read_member(&mut z, &r.recipe_blob)?)?)?,
                    x => return Err(format!("unknown GARC target encoding {x}")),
                }
            }
            x => return Err(format!("unknown GARC patch member mode {x}")),
        };
        if packed.len() as u64 != r.target_length {
            return Err("rebuilt GARC member length mismatch".into());
        }
        emit(&mut w, &packed)?;
        let pad = r.target_padded_length - r.target_length;
        if pad > 0 {
            emit(&mut w, &vec![0xFF; pad as usize])?;
        }
    }
    w.flush().map_err(e)?;
    if total != m.target_size {
        return Err("GARC patch did not rebuild every byte".into());
    }
    if hex(&sha.finalize()) != m.target_sha256.to_lowercase() {
        return Err("GARC patch result failed its SHA-256 check".into());
    }
    Ok(total)
}

// ---- the whole job ----------------------------------------------------------------

/// Quick check: is this image the game the set was made for? (code.bin + exheader)
pub fn quick_match(set: &PatchSet, rom: &Path) -> R<bool> {
    let mut img = Image::open(rom)?;
    for p in ["exefs/code.bin", "exheader.bin"] {
        let Some(w) = set.want(p).cloned() else { continue };
        let (size, sha) = img.sha(p, Some(w.size))?;
        if size != w.size || sha != w.sha256.to_lowercase() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The patch files of a set: relative game path → patch file (unpacking exefs.7z /
/// romfs.7z into a work folder first).
fn patch_files(set: &PatchSet, work: &Path) -> R<BTreeMap<String, PathBuf>> {
    for a in ["exefs.7z", "romfs.7z"] {
        let p = set.dir.join(a);
        if p.is_file() {
            sevenz_rust::decompress_file(&p, work).map_err(|x| format!("unpacking {a}: {x}"))?;
        }
    }
    let mut out = BTreeMap::new();
    for root in [set.dir.clone(), work.to_path_buf()] {
        let mut stack = vec![root.clone()];
        while let Some(d) = stack.pop() {
            for en in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let p = en.path();
                if p.is_dir() {
                    if d == set.dir && p == work {
                        continue;
                    }
                    stack.push(p);
                    continue;
                }
                let rel = p.strip_prefix(&root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
                for ext in [".bps", ".garcpatch"] {
                    if let Some(t) = rel.strip_suffix(ext) {
                        out.insert(t.to_string(), p.clone());
                    }
                }
            }
        }
    }
    if out.is_empty() {
        return Err("no patches found in the patch set".into());
    }
    Ok(out)
}

/// Builds the patched game as a new .cxi at `out`. `progress` gets short status lines.
pub fn build(set: &PatchSet, rom: &Path, out: &Path, progress: &dyn Fn(String)) -> R<String> {
    let mut img = Image::open(rom)?;
    // 1. Every file of the clean game must be exactly what the set expects.
    progress("Checking every file of the game against the patch set…".into());
    let mut bad = Vec::new();
    let n = set.base.len();
    for (i, w) in set.base.iter().enumerate() {
        if i % 50 == 0 {
            progress(format!("Checking the game's files ({i}/{n})…"));
        }
        match img.sha(&w.path, Some(w.size)) {
            Ok((size, sha)) if size == w.size && sha == w.sha256.to_lowercase() => {}
            Ok(_) => bad.push(format!("{} is different", w.path)),
            Err(_) => bad.push(format!("{} is missing", w.path)),
        }
    }
    let extra: Vec<String> = img.files.keys().filter(|p| p.starts_with("romfs/") && set.want(p).is_none()).cloned().collect();
    if !bad.is_empty() || !extra.is_empty() {
        let mut lines = bad;
        lines.extend(extra.into_iter().map(|p| format!("{p} isn't part of the expected game")));
        let more = if lines.len() > 6 { format!("\n  … and {} more", lines.len() - 6) } else { String::new() };
        lines.truncate(6);
        return Err(format!("This isn't the exact game the patch set was made for:\n  {}{more}", lines.join("\n  ")));
    }
    // 2. Patches.
    let work = data_dir().join("patchwork").join(format!("{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(e)?;
    let result = build_inner(set, &mut img, out, &work, progress);
    let _ = std::fs::remove_dir_all(&work);
    result
}

fn build_inner(set: &PatchSet, img: &mut Image, out: &Path, work: &Path, progress: &dyn Fn(String)) -> R<String> {
    progress("Unpacking the patches…".into());
    let patches = patch_files(set, &work.join("unpacked"))?;
    // Patched non-romfs files in memory; romfs files as files on disk.
    let mut small: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut romfs_new: BTreeMap<String, PathBuf> = BTreeMap::new();
    let total = patches.len();
    for (k, (target, patch)) in patches.iter().enumerate() {
        progress(format!("Patching {target} ({}/{total})…", k + 1));
        let garc = patch.extension().map(|x| x == "garcpatch").unwrap_or(false);
        if garc {
            let (off, _) = *img.files.get(target.as_str()).ok_or_else(|| format!("{target} isn't in the game"))?;
            let dest = work.join(format!("garc{k}"));
            apply_garc(img, off, patch, &dest, progress)?;
            romfs_new.insert(target.clone(), dest);
            continue;
        }
        let p = std::fs::read(patch).map_err(e)?;
        let src = match set.want(target) {
            Some(w) => img.read(target, Some(w.size))?,
            None => Vec::new(), // a file the patch adds
        };
        let res = crate::patch::bps(&src, &p).map_err(|x| format!("{target}: {x}"))?;
        if target.starts_with("romfs/") {
            if !img.files.contains_key(target.as_str()) {
                return Err(format!("{target}: patches that add new RomFS files aren't supported yet"));
            }
            let dest = work.join(format!("file{k}"));
            write_atomic(&dest, &res).map_err(e)?;
            romfs_new.insert(target.clone(), dest);
        } else {
            small.insert(target.clone(), res);
        }
    }
    progress("Building the patched game…".into());
    let title = write_cxi(img, &small, &romfs_new, out, progress)?;
    Ok(format!("{} built: {} (title {title:016X}, its own save)", set.name, out.display()))
}

/// Writer that hashes whole 0x1000 blocks as they go by (for the RomFS hash tree).
struct BlockHasher<W: Write> {
    w: W,
    cur: Sha256,
    fill: u64,
    hashes: Vec<[u8; 32]>,
    written: u64,
}

impl<W: Write> BlockHasher<W> {
    fn new(w: W) -> Self {
        BlockHasher { w, cur: Sha256::new(), fill: 0, hashes: Vec::new(), written: 0 }
    }
    fn put(&mut self, mut b: &[u8]) -> R<()> {
        self.w.write_all(b).map_err(e)?;
        self.written += b.len() as u64;
        while !b.is_empty() {
            let n = ((BLOCK - self.fill) as usize).min(b.len());
            self.cur.update(&b[..n]);
            self.fill += n as u64;
            b = &b[n..];
            if self.fill == BLOCK {
                self.hashes.push(std::mem::take(&mut self.cur).finalize().into());
                self.fill = 0;
            }
        }
        Ok(())
    }
    /// Pads with zeros to the end of the block.
    fn finish_block(&mut self) -> R<()> {
        if self.fill > 0 {
            let pad = vec![0u8; (BLOCK - self.fill) as usize];
            self.put(&pad)?;
        }
        Ok(())
    }
}

fn hash_level(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for c in data.chunks(BLOCK as usize) {
        let mut b = c.to_vec();
        b.resize(BLOCK as usize, 0);
        out.extend_from_slice(&Sha256::digest(&b));
    }
    out
}

/// Writes an unencrypted NCCH (.cxi): header, exheader, logo, plain region, ExeFS,
/// RomFS (with its full IVFC hash tree). Returns the title ID.
fn write_cxi(img: &mut Image, small: &BTreeMap<String, Vec<u8>>, romfs_new: &BTreeMap<String, PathBuf>, out: &Path, progress: &dyn Fn(String)) -> R<u64> {
    let get = |img: &mut Image, p: &str| -> R<Vec<u8>> {
        match small.get(p) {
            Some(v) => Ok(v.clone()),
            None => img.read(p, None),
        }
    };
    let mut exheader = get(img, "exheader.bin")?;
    exheader.resize(0x800, 0);
    // code.bin is stored uncompressed: clear the "compressed code" flag.
    exheader[0xD] &= !1;
    let title = u64le(&exheader, 0x200);
    let logo = get(img, "logo.bin").unwrap_or_default();
    let plain = get(img, "plain.bin").unwrap_or_default();
    // ExeFS.
    let mut exefs_files: Vec<(String, Vec<u8>)> = Vec::new();
    for n in ["code", "banner", "icon", "logo"] {
        let p = format!("exefs/{n}.bin");
        if img.files.contains_key(&p) || small.contains_key(&p) {
            exefs_files.push((if n == "code" { ".code".into() } else { n.to_string() }, get(img, &p)?));
        }
    }
    let mut exefs = vec![0u8; 0x200];
    let mut off = 0u64;
    for (i, (name, data)) in exefs_files.iter().enumerate() {
        let h = &mut exefs[i * 16..i * 16 + 16];
        h[..name.len()].copy_from_slice(name.as_bytes());
        h[8..12].copy_from_slice(&(off as u32).to_le_bytes());
        h[12..16].copy_from_slice(&(data.len() as u32).to_le_bytes());
        let hash = Sha256::digest(data);
        let at = 0x200 - (i + 1) * 32;
        exefs[at..at + 32].copy_from_slice(&hash);
        off = align(off + data.len() as u64, MU);
    }
    for (_, data) in &exefs_files {
        let start = exefs.len();
        exefs.extend_from_slice(data);
        exefs.resize(start + align(data.len() as u64, MU) as usize, 0);
    }
    // Layout (media units of 0x200).
    let logo_off = 0xA00u64;
    let plain_off = align(logo_off + logo.len() as u64, MU);
    let exefs_off = align(plain_off + plain.len() as u64, MU);
    let romfs_off = align(exefs_off + exefs.len() as u64, BLOCK);

    // RomFS level 3: same tables, new file offsets / sizes, data in the original order.
    let mut meta = img.l3_meta.clone();
    let data_base = u32le(&meta, 0x24) as u64;
    let mut layout = Vec::new();
    let mut cursor = 0u64;
    for (path, fe) in &img.l3_entries {
        let size = match romfs_new.get(path) {
            Some(p) => std::fs::metadata(p).map_err(e)?.len(),
            None => u64le(&meta, fe + 0x10),
        };
        cursor = align(cursor, 0x10);
        meta[fe + 8..fe + 16].copy_from_slice(&cursor.to_le_bytes());
        meta[fe + 0x10..fe + 0x18].copy_from_slice(&size.to_le_bytes());
        layout.push((path.clone(), cursor, size));
        cursor += size;
    }
    let l3_size = data_base + cursor;
    let iv_master_len = {
        // master hash covers level 1; level sizes follow from level 3.
        let l2 = l3_size.div_ceil(BLOCK) * 32;
        let l1 = l2.div_ceil(BLOCK) * 32;
        l1.div_ceil(BLOCK) * 32
    };
    let l3_start = align(0x60 + iv_master_len, BLOCK);

    let file = File::create(out).map_err(|x| format!("{}: {x}", out.display()))?;
    let mut w = std::io::BufWriter::with_capacity(4 << 20, file);
    // Placeholders for everything before the RomFS level 3; rewritten at the end.
    w.write_all(&vec![0u8; (romfs_off + l3_start) as usize]).map_err(e)?;
    let mut bh = BlockHasher::new(w);
    bh.put(&meta)?;
    let mut buf = vec![0u8; 1 << 20];
    let n = layout.len();
    for (k, (path, at, size)) in layout.iter().enumerate() {
        if k % 100 == 0 {
            progress(format!("Writing the game's files ({k}/{n})…"));
        }
        let pos = data_base + at;
        if bh.written < pos {
            let gap = (pos - bh.written) as usize;
            bh.put(&vec![0u8; gap])?;
        }
        let mut src: Box<dyn Read> = match romfs_new.get(path) {
            Some(p) => Box::new(File::open(p).map_err(e)?),
            None => {
                let (o, _) = img.files[path.as_str()];
                let mut f = img.f.try_clone().map_err(e)?;
                f.seek(SeekFrom::Start(o)).map_err(e)?;
                Box::new(f.take(*size))
            }
        };
        let mut left = *size;
        while left > 0 {
            let k = left.min(buf.len() as u64) as usize;
            src.read_exact(&mut buf[..k]).map_err(e)?;
            bh.put(&buf[..k])?;
            left -= k as u64;
        }
    }
    bh.finish_block()?;
    // Levels 2 and 1 follow level 3.
    let l2: Vec<u8> = bh.hashes.iter().flatten().copied().collect();
    let l2_size = l2.len() as u64;
    let l1 = hash_level(&l2);
    let l1_size = l1.len() as u64;
    let master = hash_level(&l1);
    let mut w = bh.w;
    let pad_to = |w: &mut std::io::BufWriter<File>, data: &[u8]| -> R<()> {
        w.write_all(data).map_err(e)?;
        let extra = align(data.len() as u64, BLOCK) - data.len() as u64;
        w.write_all(&vec![0u8; extra as usize]).map_err(e)
    };
    pad_to(&mut w, &l1)?;
    pad_to(&mut w, &l2)?;
    let end = w.stream_position().map_err(e)?;
    let end_aligned = align(end, MU);
    w.write_all(&vec![0u8; (end_aligned - end) as usize]).map_err(e)?;
    let romfs_size = end_aligned - romfs_off;

    // IVFC header: logical offsets L1 = 0, L2 and L3 each block-aligned after the last.
    let mut iv = vec![0u8; 0x60];
    iv[0..4].copy_from_slice(b"IVFC");
    iv[4..8].copy_from_slice(&0x10000u32.to_le_bytes());
    iv[8..12].copy_from_slice(&(master.len() as u32).to_le_bytes());
    let l2_logical = align(l1_size, BLOCK);
    let l3_logical = align(l2_logical + l2_size, BLOCK);
    for (i, (lo, sz)) in [(0u64, l1_size), (l2_logical, l2_size), (l3_logical, l3_size)].iter().enumerate() {
        let b = 0x0C + i * 0x18;
        iv[b..b + 8].copy_from_slice(&lo.to_le_bytes());
        iv[b + 8..b + 16].copy_from_slice(&sz.to_le_bytes());
        iv[b + 16..b + 20].copy_from_slice(&12u32.to_le_bytes());
    }
    iv[0x54..0x58].copy_from_slice(&0x5Cu32.to_le_bytes());
    let mut super_block = iv.clone();
    super_block.extend_from_slice(&master);
    let romfs_hash_region = align(super_block.len() as u64, MU);
    super_block.resize(romfs_hash_region as usize, 0);

    // NCCH header: the original one with new sizes, offsets and hashes.
    let mut h = img.header.clone();
    let mu = |x: u64| ((x / MU) as u32).to_le_bytes();
    h[0x104..0x108].copy_from_slice(&mu(end_aligned));
    h[0x108..0x110].copy_from_slice(&title.to_le_bytes());
    h[0x118..0x120].copy_from_slice(&title.to_le_bytes());
    h[0x130..0x150].copy_from_slice(&Sha256::digest(&logo));
    h[0x160..0x180].copy_from_slice(&Sha256::digest(&exheader[..0x400]));
    h[0x180..0x184].copy_from_slice(&0x400u32.to_le_bytes());
    h[0x18F] = (h[0x18F] | 4) & !0x21; // no encryption, no fixed key, no seed
    h[0x18B] = 0; // no seed crypto
    h[0x190..0x194].copy_from_slice(&mu(plain_off));
    h[0x194..0x198].copy_from_slice(&mu(align(plain.len() as u64, MU)));
    h[0x198..0x19C].copy_from_slice(&mu(logo_off));
    h[0x19C..0x1A0].copy_from_slice(&mu(align(logo.len() as u64, MU)));
    h[0x1A0..0x1A4].copy_from_slice(&mu(exefs_off));
    h[0x1A4..0x1A8].copy_from_slice(&mu(exefs.len() as u64));
    h[0x1A8..0x1AC].copy_from_slice(&1u32.to_le_bytes());
    h[0x1B0..0x1B4].copy_from_slice(&mu(romfs_off));
    h[0x1B4..0x1B8].copy_from_slice(&mu(romfs_size));
    h[0x1B8..0x1BC].copy_from_slice(&((romfs_hash_region / MU) as u32).to_le_bytes());
    h[0x1C0..0x1E0].copy_from_slice(&Sha256::digest(&exefs[..0x200]));
    h[0x1E0..0x200].copy_from_slice(&Sha256::digest(&super_block));

    let put = |w: &mut std::io::BufWriter<File>, at: u64, data: &[u8]| -> R<()> {
        w.seek(SeekFrom::Start(at)).map_err(e)?;
        w.write_all(data).map_err(e)
    };
    put(&mut w, 0, &h)?;
    put(&mut w, 0x200, &exheader)?;
    put(&mut w, logo_off, &logo)?;
    put(&mut w, plain_off, &plain)?;
    put(&mut w, exefs_off, &exefs)?;
    put(&mut w, romfs_off, &super_block[..0x60 + master.len()])?;
    w.flush().map_err(e)?;
    Ok(title)
}

/// The title the patched game should get in the library.
pub fn display_name(dir: &Path) -> Option<String> {
    PatchSet::open(dir).ok().map(|s| s.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lz11_recipe_round_trip() {
        // "abcabcabcabc" packed by hand: flags 0b0001_0000 (4th token is a reference).
        let raw = b"abcabcabcabc".to_vec();
        let packed = vec![0x11, 12, 0, 0, 0b0001_0000, b'a', b'b', b'c', 0x80, 0x02];
        assert_eq!(lz11_decode(&packed).unwrap(), raw);
        let mut recipe = b"LZR2".to_vec();
        recipe.extend_from_slice(&12u64.to_le_bytes());
        recipe.extend_from_slice(&(packed.len() as u64).to_le_bytes());
        recipe.extend_from_slice(&1u32.to_le_bytes());
        recipe.extend_from_slice(&2u32.to_le_bytes());
        recipe.push(0b0001_0000);
        recipe.extend_from_slice(&[0x80, 0x02]);
        assert_eq!(lz11_from_recipe(&raw, &recipe).unwrap(), packed);
    }
}
