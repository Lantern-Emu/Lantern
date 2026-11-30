//! 3DS CIA decryption, modelled on Batch CIA 3DS Decryptor Redux's flow:
//!   ticket -> title key -> CIA content layer -> NCCH (exheader / ExeFS / RomFS, seeds).
//! Games become decrypted .cxi files; updates and DLC are installed, decrypted, into
//! the 3DS core's virtual SD card.
//!
//! No keys ship with Lantern. They come from the user's own console:
//!   ~/.config/lantern/3ds/aes_keys.txt   (Azahar/Citra format, made on the 3DS)
//!   ~/.config/lantern/3ds/seeddb.bin     (only for titles that use seed crypto)
//! Every step is checked against the hashes the files carry (TMD content SHA-256,
//! NCCH exheader / ExeFS / RomFS hashes), so wrong keys can't produce a silently
//! broken game.

use aes::cipher::{BlockDecryptMut, KeyIvInit, StreamCipher, StreamCipherSeek};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

type Aes128Ctr = ctr::Ctr128BE<aes::Aes128>;
type Aes128CbcDec = cbc::Decryptor<aes::Aes128>;
type R<T> = Result<T, String>;

const MU: u64 = 0x200; // NCCH media unit
const CHUNK: usize = 4 << 20;

pub fn key_dir() -> PathBuf {
    crate::config::config_dir().join("3ds")
}

// ---- keys --------------------------------------------------------------------

pub struct Keys {
    map: HashMap<String, u128>,
    seeds: HashMap<u64, [u8; 16]>,
}

fn hex16(s: &str) -> Option<u128> {
    let s = s.trim();
    (s.len() == 32).then(|| u128::from_str_radix(s, 16).ok()).flatten()
}

impl Keys {
    /// Reads the user's own key files. Says exactly what's missing.
    pub fn load() -> R<Keys> {
        let dir = key_dir();
        let candidates = [
            dir.join("aes_keys.txt"),
            crate::config::data_dir().join("saves/Azahar/sysdata/aes_keys.txt"),
            crate::config::system_files_dir().join("3DS/aes_keys.txt"),
        ];
        let path = candidates.iter().find(|p| p.exists()).ok_or_else(|| {
            format!(
                "no 3DS keys found. Make aes_keys.txt on your own 3DS (see `lantern --decrypt-help`) and put it at {}",
                candidates[0].display()
            )
        })?;
        let mut map = HashMap::new();
        for l in std::fs::read_to_string(path).map_err(|e| e.to_string())?.lines() {
            if let Some((k, v)) = l.split_once('=') {
                if let Some(v) = hex16(v) {
                    map.insert(k.trim().to_ascii_lowercase(), v);
                }
            }
        }
        let mut seeds = HashMap::new();
        if let Ok(b) = std::fs::read(dir.join("seeddb.bin")).or_else(|_| std::fs::read(crate::config::system_files_dir().join("3DS/seeddb.bin"))) {
            let n = u32::from_le_bytes(b.get(0..4).unwrap_or(&[0; 4]).try_into().unwrap()) as usize;
            for i in 0..n {
                let o = 16 + i * 32;
                if let Some(e) = b.get(o..o + 24) {
                    let tid = u64::from_le_bytes(e[0..8].try_into().unwrap());
                    seeds.insert(tid, e[8..24].try_into().unwrap());
                }
            }
        }
        Ok(Keys { map, seeds })
    }

    fn get(&self, names: &[&str]) -> R<u128> {
        names
            .iter()
            .find_map(|n| self.map.get(&n.to_ascii_lowercase()).copied())
            .ok_or_else(|| format!("aes_keys.txt is missing {}", names[0]))
    }

    fn keyx(&self, slot: u8) -> R<u128> {
        self.get(&[&format!("slot0x{slot:02X}KeyX"), &format!("slot0x{slot:02x}KeyX")])
    }

    /// The 3DS hardware key scrambler.
    fn scramble(&self, x: u128, y: u128) -> R<u128> {
        let c = self.get(&["generator", "generatorConstant"])?; // Azahar / Citra name it generatorConstant
        Ok((x.rotate_left(2) ^ y).wrapping_add(c).rotate_left(87))
    }

    fn common_key(&self, index: u8) -> R<u128> {
        let y = self.get(&[&format!("common{index}"), &format!("slot0x3DKeyY{index}")])?;
        self.scramble(self.keyx(0x3D)?, y)
    }
}

// ---- CIA parsing ---------------------------------------------------------------

fn align(x: u64, a: u64) -> u64 {
    (x + a - 1) / a * a
}

fn sig_len(sig_type: u32) -> R<usize> {
    Ok(match sig_type {
        0x10000 | 0x10003 => 0x240,
        0x10001 | 0x10004 => 0x140,
        0x10002 | 0x10005 => 0x80,
        t => return Err(format!("unknown signature type {t:#x}")),
    })
}

pub struct Content {
    pub id: u32,
    pub index: u16,
    pub encrypted: bool,
    pub size: u64,
    pub hash: [u8; 32],
    pub offset: u64,
}

pub struct Cia {
    pub path: PathBuf,
    pub title_id: u64,
    pub version: u16,
    pub enc_title_key: [u8; 16],
    pub common_index: u8,
    pub tmd: Vec<u8>,
    pub contents: Vec<Content>,
}

impl Cia {
    pub fn kind(&self) -> &'static str {
        match self.title_id >> 32 {
            0x0004_0000 => "game",
            0x0004_000E => "update",
            0x0004_008C => "DLC",
            0x0004_0002 => "demo",
            _ => "system title",
        }
    }

    pub fn open(path: &Path) -> R<Cia> {
        let mut f = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut h = [0u8; 0x20];
        f.read_exact(&mut h).map_err(|e| e.to_string())?;
        let u32le = |b: &[u8], o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        let (hdr, cert, tik, tmd) = (u32le(&h, 0) as u64, u32le(&h, 8) as u64, u32le(&h, 12) as u64, u32le(&h, 16) as u64);
        if hdr != 0x2020 {
            return Err("not a CIA file".into());
        }
        let tik_off = align(hdr, 64) + align(cert, 64);
        let tmd_off = tik_off + align(tik, 64);
        let content_off = tmd_off + align(tmd, 64);
        let mut index_bits = vec![0u8; 0x2000];
        f.seek(SeekFrom::Start(0x20)).map_err(|e| e.to_string())?;
        f.read_exact(&mut index_bits).map_err(|e| e.to_string())?;

        let mut t = vec![0u8; tik as usize];
        f.seek(SeekFrom::Start(tik_off)).map_err(|e| e.to_string())?;
        f.read_exact(&mut t).map_err(|e| e.to_string())?;
        let s = sig_len(u32::from_be_bytes(t[0..4].try_into().unwrap()))?;
        let enc_title_key: [u8; 16] = t[s + 0x7F..s + 0x8F].try_into().unwrap();
        let tik_title = u64::from_be_bytes(t[s + 0x9C..s + 0xA4].try_into().unwrap());
        let common_index = t[s + 0xB1];

        let mut m = vec![0u8; tmd as usize];
        f.seek(SeekFrom::Start(tmd_off)).map_err(|e| e.to_string())?;
        f.read_exact(&mut m).map_err(|e| e.to_string())?;
        let s = sig_len(u32::from_be_bytes(m[0..4].try_into().unwrap()))?;
        let title_id = u64::from_be_bytes(m[s + 0x4C..s + 0x54].try_into().unwrap());
        if title_id != tik_title {
            return Err("ticket and TMD are for different titles".into());
        }
        let version = u16::from_be_bytes(m[s + 0x9C..s + 0x9E].try_into().unwrap());
        let count = u16::from_be_bytes(m[s + 0x9E..s + 0xA0].try_into().unwrap()) as usize;
        let mut contents = Vec::new();
        let mut off = content_off;
        for i in 0..count {
            let r = &m[s + 0xC4 + 64 * 36 + i * 0x30..s + 0xC4 + 64 * 36 + (i + 1) * 0x30];
            let index = u16::from_be_bytes(r[4..6].try_into().unwrap());
            let present = index_bits[index as usize / 8] & (0x80 >> (index % 8)) != 0;
            if !present {
                continue;
            }
            let size = u64::from_be_bytes(r[8..16].try_into().unwrap());
            contents.push(Content {
                id: u32::from_be_bytes(r[0..4].try_into().unwrap()),
                index,
                encrypted: u16::from_be_bytes(r[6..8].try_into().unwrap()) & 1 != 0,
                size,
                hash: r[16..48].try_into().unwrap(),
                offset: off,
            });
            off += align(size, 64);
        }
        Ok(Cia { path: path.to_path_buf(), title_id, version, enc_title_key, common_index, tmd: m, contents })
    }

    pub fn title_key(&self, keys: &Keys) -> R<[u8; 16]> {
        let k = keys.common_key(self.common_index)?.to_be_bytes();
        let mut iv = [0u8; 16];
        iv[..8].copy_from_slice(&self.title_id.to_be_bytes());
        let mut b = self.enc_title_key;
        let mut dec = Aes128CbcDec::new(&k.into(), &iv.into());
        dec.decrypt_block_mut((&mut b).into());
        Ok(b)
    }

    /// Strips the CIA layer from one content into `out`, checking its TMD hash.
    fn extract_content(&self, c: &Content, title_key: &[u8; 16], out: &Path, progress: &mut dyn FnMut(u64)) -> R<()> {
        let mut f = File::open(&self.path).map_err(|e| e.to_string())?;
        f.seek(SeekFrom::Start(c.offset)).map_err(|e| e.to_string())?;
        let mut w = File::create(out).map_err(|e| format!("{}: {e}", out.display()))?;
        let mut iv = [0u8; 16];
        iv[..2].copy_from_slice(&c.index.to_be_bytes());
        let mut dec = Aes128CbcDec::new(title_key.into(), &iv.into());
        let mut sha = Sha256::new();
        let mut left = c.size;
        let mut buf = vec![0u8; CHUNK];
        while left > 0 {
            let n = left.min(CHUNK as u64) as usize;
            f.read_exact(&mut buf[..n]).map_err(|e| e.to_string())?;
            if c.encrypted {
                for blk in buf[..n].chunks_exact_mut(16) {
                    dec.decrypt_block_mut(blk.into());
                }
            }
            sha.update(&buf[..n]);
            w.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            left -= n as u64;
            progress((c.size - left) * 100 / c.size.max(1));
        }
        if sha.finalize().as_slice() != c.hash {
            return Err(format!(
                "content {:08x} didn't match its TMD hash: the title key is wrong (check common keys / slot0x3DKeyX in aes_keys.txt)",
                c.id
            ));
        }
        Ok(())
    }
}

// ---- NCCH ----------------------------------------------------------------------

fn apply_ctr(f: &mut File, key: u128, ctr: [u8; 16], start: u64, len: u64, stream_pos: u64) -> R<()> {
    let mut c = Aes128Ctr::new(&key.to_be_bytes().into(), &ctr.into());
    c.seek(stream_pos);
    let mut buf = vec![0u8; CHUNK];
    let mut done = 0u64;
    while done < len {
        let n = (len - done).min(CHUNK as u64) as usize;
        f.seek(SeekFrom::Start(start + done)).map_err(|e| e.to_string())?;
        f.read_exact(&mut buf[..n]).map_err(|e| e.to_string())?;
        c.apply_keystream(&mut buf[..n]);
        f.seek(SeekFrom::Start(start + done)).map_err(|e| e.to_string())?;
        f.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        done += n as u64;
    }
    Ok(())
}

fn hash_region(f: &mut File, start: u64, len: u64) -> R<[u8; 32]> {
    let mut sha = Sha256::new();
    let mut buf = vec![0u8; CHUNK];
    let mut done = 0;
    f.seek(SeekFrom::Start(start)).map_err(|e| e.to_string())?;
    while done < len {
        let n = (len - done).min(CHUNK as u64) as usize;
        f.read_exact(&mut buf[..n]).map_err(|e| e.to_string())?;
        sha.update(&buf[..n]);
        done += n as u64;
    }
    Ok(sha.finalize().into())
}

/// Decrypts an NCCH file in place (exheader, ExeFS, RomFS) and marks it NoCrypto.
pub fn decrypt_ncch(path: &Path, keys: &Keys) -> R<&'static str> {
    let mut f = std::fs::OpenOptions::new().read(true).write(true).open(path).map_err(|e| e.to_string())?;
    let mut h = [0u8; 0x200];
    f.read_exact(&mut h).map_err(|e| e.to_string())?;
    if &h[0x100..0x104] != b"NCCH" {
        return Err("not an NCCH (the CIA layer didn't decrypt correctly)".into());
    }
    let u32le = |o: usize| u32::from_le_bytes(h[o..o + 4].try_into().unwrap()) as u64;
    let mut flags: [u8; 8] = h[0x188..0x190].try_into().unwrap();
    if flags[7] & 0x04 != 0 {
        return Ok("already decrypted");
    }
    let version = u16::from_le_bytes([h[0x112], h[0x113]]);
    let program_id = u64::from_le_bytes(h[0x118..0x120].try_into().unwrap());
    let key_y = u128::from_be_bytes(h[0..16].try_into().unwrap());

    let (primary, secondary) = if flags[7] & 0x01 != 0 {
        (0u128, 0u128) // fixed (zero) key titles
    } else {
        let sec_slot = match flags[3] {
            0x00 => 0x2C,
            0x01 => 0x25,
            0x0A => 0x18,
            0x0B => 0x1B,
            m => return Err(format!("unknown NCCH crypto method {m:#x}")),
        };
        let mut sec_y = key_y;
        if flags[7] & 0x20 != 0 {
            let seed = keys.seeds.get(&program_id).ok_or_else(|| {
                format!("this title uses seed crypto: add seeddb.bin from your 3DS to {}", key_dir().display())
            })?;
            let mut chk = Sha256::new();
            chk.update(seed);
            chk.update(program_id.to_le_bytes());
            if chk.finalize()[..4] != h[0x114..0x118] {
                return Err("the seed in seeddb.bin doesn't match this title".into());
            }
            let mut s = Sha256::new();
            s.update(key_y.to_be_bytes());
            s.update(seed);
            sec_y = u128::from_be_bytes(s.finalize()[..16].try_into().unwrap());
        }
        (keys.scramble(keys.keyx(0x2C)?, key_y)?, keys.scramble(keys.keyx(sec_slot)?, sec_y)?)
    };

    let ctr_for = |kind: u8, section_off: u64| -> [u8; 16] {
        let mut c = [0u8; 16];
        if version == 1 {
            c[..8].copy_from_slice(&h[0x108..0x110]);
            c[12..].copy_from_slice(&(section_off as u32).to_be_bytes());
        } else {
            let mut pid = [0u8; 8];
            pid.copy_from_slice(&h[0x108..0x110]);
            pid.reverse();
            c[..8].copy_from_slice(&pid);
            c[8] = kind;
        }
        c
    };

    // Exheader (+ access descriptor): primary key.
    let exh = u32le(0x180);
    if exh > 0 {
        apply_ctr(&mut f, primary, ctr_for(1, 0x200), 0x200, 0x800, 0)?;
        if hash_region(&mut f, 0x200, exh)? != h[0x160..0x180] {
            return Err("exheader hash mismatch after decryption: wrong keys (slot0x2CKeyX / generator)".into());
        }
    }

    // ExeFS: header and most files with the primary key, .code with the secondary.
    let (exefs_off, exefs_len) = (u32le(0x1A0) * MU, u32le(0x1A4) * MU);
    if exefs_len > 0 {
        let mut ex = vec![0u8; exefs_len as usize];
        f.seek(SeekFrom::Start(exefs_off)).map_err(|e| e.to_string())?;
        f.read_exact(&mut ex).map_err(|e| e.to_string())?;
        let ctr = ctr_for(2, exefs_off);
        let mut hdr = ex[..0x200].to_vec();
        let mut c = Aes128Ctr::new(&primary.to_be_bytes().into(), &ctr.into());
        c.apply_keystream(&mut hdr);
        for i in 0..10 {
            let e = &hdr[i * 16..i * 16 + 16];
            let name = String::from_utf8_lossy(&e[..8]).trim_end_matches('\0').to_string();
            let (off, size) = (
                u32::from_le_bytes(e[8..12].try_into().unwrap()) as usize + 0x200,
                u32::from_le_bytes(e[12..16].try_into().unwrap()) as usize,
            );
            if name.is_empty() || size == 0 || off + size > ex.len() {
                continue;
            }
            let key = if name == ".code" { secondary } else { primary };
            let mut c = Aes128Ctr::new(&key.to_be_bytes().into(), &ctr.into());
            c.seek(off as u64);
            c.apply_keystream(&mut ex[off..off + size]);
        }
        ex[..0x200].copy_from_slice(&hdr);
        f.seek(SeekFrom::Start(exefs_off)).map_err(|e| e.to_string())?;
        f.write_all(&ex).map_err(|e| e.to_string())?;
        let hlen = u32le(0x1A8) * MU;
        if hash_region(&mut f, exefs_off, hlen)? != h[0x1C0..0x1E0] {
            return Err("ExeFS hash mismatch after decryption: wrong keys or seed".into());
        }
    }

    // RomFS: secondary key.
    let (romfs_off, romfs_len) = (u32le(0x1B0) * MU, u32le(0x1B4) * MU);
    if romfs_len > 0 {
        apply_ctr(&mut f, secondary, ctr_for(3, romfs_off), romfs_off, romfs_len, 0)?;
        let hlen = u32le(0x1B8) * MU;
        if hash_region(&mut f, romfs_off, hlen)? != h[0x1E0..0x200] {
            return Err("RomFS hash mismatch after decryption: wrong keys or seed".into());
        }
    }

    // Mark as decrypted: no crypto method, NoCrypto flag, no seed.
    flags[3] = 0;
    flags[7] = (flags[7] & !0x21) | 0x04;
    f.seek(SeekFrom::Start(0x188)).map_err(|e| e.to_string())?;
    f.write_all(&flags).map_err(|e| e.to_string())?;
    Ok("decrypted")
}

// ---- top level -----------------------------------------------------------------

pub fn describe(c: &Cia) -> String {
    format!(
        "{} {:016X} v{} ({}.{}.{}), {} content(s), {:.1} GB",
        c.kind(),
        c.title_id,
        c.version,
        c.version >> 10,
        (c.version >> 4) & 0x3F,
        c.version & 0xF,
        c.contents.len(),
        c.contents.iter().map(|x| x.size).sum::<u64>() as f64 / 1e9
    )
}

/// Where the 3DS core keeps installed titles (its virtual SD card).
pub fn sdmc_title_dir(title_id: u64) -> PathBuf {
    let z = "00000000000000000000000000000000";
    crate::config::data_dir()
        .join("saves/Azahar/sdmc/Nintendo 3DS")
        .join(z)
        .join(z)
        .join("title")
        .join(format!("{:08x}", title_id >> 32))
        .join(format!("{:08x}", title_id & 0xFFFF_FFFF))
}

/// Decrypts one CIA. Games -> `<out_dir>/<name>.cxi`; updates/DLC -> installed into the core.
pub fn process(path: &Path, out_dir: &Path, keys: &Keys) -> R<(String, Option<PathBuf>)> {
    let cia = Cia::open(path)?;
    let tk = cia.title_key(keys)?;
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut progress = |p: u64| {
        eprint!("\r  {p:3}%");
    };
    match cia.kind() {
        "game" | "demo" => {
            let c = cia.contents.iter().find(|c| c.index == 0).ok_or("no main content")?;
            std::fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
            let out = out_dir.join(format!("{stem}.cxi"));
            let tmp = out.with_extension("cxi.part");
            let res = cia
                .extract_content(c, &tk, &tmp, &mut progress)
                .and_then(|_| decrypt_ncch(&tmp, keys));
            eprintln!();
            match res {
                Ok(_) => {
                    std::fs::rename(&tmp, &out).map_err(|e| e.to_string())?;
                    Ok((format!("decrypted game → {}", out.display()), Some(out)))
                }
                Err(e) => {
                    let _ = std::fs::remove_file(&tmp);
                    Err(e)
                }
            }
        }
        "update" | "DLC" => {
            let dir = sdmc_title_dir(cia.title_id).join("content");
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            for c in &cia.contents {
                let out = dir.join(format!("{:08x}.app", c.id));
                let tmp = out.with_extension("app.part");
                let res = cia.extract_content(c, &tk, &tmp, &mut progress).and_then(|_| decrypt_ncch(&tmp, keys));
                eprintln!();
                if let Err(e) = res {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(e);
                }
                std::fs::rename(&tmp, &out).map_err(|e| e.to_string())?;
            }
            std::fs::write(dir.join("00000000.tmd"), &cia.tmd).map_err(|e| e.to_string())?;
            Ok((format!("installed {} into the 3DS core ({})", cia.kind(), dir.display()), None))
        }
        k => Err(format!("{k}s aren't handled")),
    }
}

pub const HELP: &str = "\
Lantern decrypts 3DS CIAs with keys from YOUR OWN console. None ship with Lantern.

Make the two key files on your 3DS (custom firmware with GodMode9 started via boot9strap):
  1. Get the GodMode9 key-dump script that Citra shipped (DumpKeys.gm9, in Citra's
     dist/dumpkeys folder; mirrored at git.openpunk.com/OpenPunk/citra/src/branch/master/dist/dumpkeys).
  2. Copy it to the SD card at /gm9/scripts/ and run it in GodMode9:
     HOME button → Scripts... → DumpKeys.
  3. It writes /gm9/aes_keys.txt and /gm9/seeddb.bin to the SD card.
     (seeddb.bin holds the seeds for games installed on that 3DS; only seed-crypto
     titles need it.)
  4. Copy both files to ~/.config/lantern/3ds/ on this computer, then run:
       lantern --decrypt

Check first with:  lantern --decrypt-inspect   (lists the CIAs, needs no keys)
";

// ---- self-test -----------------------------------------------------------------

/// Builds a synthetic encrypted CIA with made-up keys, runs the real pipeline on it and
/// checks the result is byte-identical to the plaintext. No Nintendo keys involved.
pub fn selftest(dir: &Path) -> R<()> {
    use aes::cipher::BlockEncryptMut;
    type Enc = cbc::Encryptor<aes::Aes128>;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut rng = 0x1234_5678_9abc_def0u64;
    let mut rnd = |n: usize| -> Vec<u8> {
        (0..n)
            .map(|_| {
                rng ^= rng << 13;
                rng ^= rng >> 7;
                rng ^= rng << 17;
                rng as u8
            })
            .collect()
    };
    let mut keys = Keys { map: HashMap::new(), seeds: HashMap::new() };
    for (k, v) in [("slot0x2ckeyx", 0x11u8), ("slot0x25keyx", 0x22), ("slot0x3dkeyx", 0x33), ("generator", 0x44), ("common0", 0x55)] {
        keys.map.insert(k.into(), u128::from_be_bytes([v; 16]) ^ 0x0123_4567_89ab_cdef);
    }
    // Plain NCCH: header, exheader, ExeFS (.code + icon), RomFS spanning several chunks.
    let (exefs_mu, romfs_mu): (u32, u32) = (8, (9 << 20) / 0x200);
    let exefs_off = 0x200u32 * 6 / 0x200 * 0x200; // 6 media units in
    let romfs_off = exefs_off + exefs_mu * 0x200;
    let total = romfs_off as usize + romfs_mu as usize * 0x200;
    let mut plain = rnd(total);
    plain[0x100..0x104].copy_from_slice(b"NCCH");
    plain[0x112..0x114].copy_from_slice(&2u16.to_le_bytes());
    plain[0x180..0x184].copy_from_slice(&0x400u32.to_le_bytes());
    let mut flags = [0u8; 8];
    flags[3] = 0x01; // secondary key slot 0x25
    plain[0x188..0x190].copy_from_slice(&flags);
    plain[0x1A0..0x1A4].copy_from_slice(&(exefs_off / 0x200).to_le_bytes());
    plain[0x1A4..0x1A8].copy_from_slice(&exefs_mu.to_le_bytes());
    plain[0x1A8..0x1AC].copy_from_slice(&1u32.to_le_bytes());
    plain[0x1B0..0x1B4].copy_from_slice(&(romfs_off / 0x200).to_le_bytes());
    plain[0x1B4..0x1B8].copy_from_slice(&romfs_mu.to_le_bytes());
    plain[0x1B8..0x1BC].copy_from_slice(&romfs_mu.to_le_bytes());
    let e = exefs_off as usize;
    plain[e..e + 0x200].fill(0);
    plain[e..e + 8].copy_from_slice(b".code\0\0\0");
    plain[e + 8..e + 12].copy_from_slice(&0u32.to_le_bytes());
    plain[e + 12..e + 16].copy_from_slice(&0x400u32.to_le_bytes());
    plain[e + 16..e + 24].copy_from_slice(b"icon\0\0\0\0");
    plain[e + 24..e + 28].copy_from_slice(&0x400u32.to_le_bytes());
    plain[e + 28..e + 32].copy_from_slice(&0x200u32.to_le_bytes());
    let sha = |b: &[u8]| -> [u8; 32] { Sha256::digest(b).into() };
    let h1 = sha(&plain[0x200..0x600]);
    plain[0x160..0x180].copy_from_slice(&h1);
    let h2 = sha(&plain[e..e + 0x200]);
    plain[0x1C0..0x1E0].copy_from_slice(&h2);
    let r = romfs_off as usize;
    let h3 = sha(&plain[r..total]);
    plain[0x1E0..0x200].copy_from_slice(&h3);
    let mut expect = plain.clone();
    expect[0x188 + 3] = 0;
    expect[0x188 + 7] |= 0x04;

    // Encrypt NCCH sections exactly the way decrypt_ncch undoes them (CTR is symmetric).
    let path_ncch = dir.join("ncch.bin");
    std::fs::write(&path_ncch, &plain).map_err(|e| e.to_string())?;
    {
        // Re-use the decryptor on the plaintext to produce ciphertext, then restore flags.
        let saved = plain[0x188..0x190].to_vec();
        let mut probe = plain.clone();
        // Pretend-hash: decrypt_ncch checks hashes after decrypting, so compute
        // ciphertext by XORing with the same keystreams directly instead.
        let key_y = u128::from_be_bytes(plain[0..16].try_into().unwrap());
        let p = keys.scramble(keys.keyx(0x2C)?, key_y)?;
        let s = keys.scramble(keys.keyx(0x25)?, key_y)?;
        let mut pid = [0u8; 8];
        pid.copy_from_slice(&plain[0x108..0x110]);
        pid.reverse();
        let ctr = |kind: u8| {
            let mut c = [0u8; 16];
            c[..8].copy_from_slice(&pid);
            c[8] = kind;
            c
        };
        let ks = |key: u128, kind: u8, pos: u64, buf: &mut [u8]| {
            let mut c = Aes128Ctr::new(&key.to_be_bytes().into(), &ctr(kind).into());
            c.seek(pos);
            c.apply_keystream(buf);
        };
        ks(p, 1, 0, &mut probe[0x200..0xA00]);
        ks(s, 2, 0x200, &mut probe[e + 0x200..e + 0x600]); // .code
        ks(p, 2, 0x600, &mut probe[e + 0x600..e + 0x800]); // icon
        ks(p, 2, 0, &mut probe[e..e + 0x200]); // header
        ks(s, 3, 0, &mut probe[r..total]);
        probe[0x188..0x190].copy_from_slice(&saved);
        plain = probe;
    }

    // Wrap it in a CIA: ticket with an encrypted title key, TMD with the content hash.
    let title_id = 0x0004_0000_00AB_CD00u64;
    let title_key = rnd(16);
    let content_plain = plain.clone();
    let content_hash = sha(&content_plain);
    let mut content_enc = content_plain.clone();
    let mut iv = [0u8; 16];
    iv[..2].copy_from_slice(&0u16.to_be_bytes());
    let mut enc = Enc::new(title_key.as_slice().into(), &iv.into());
    for b in content_enc.chunks_exact_mut(16) {
        enc.encrypt_block_mut(b.into());
    }
    let ck = keys.common_key(0)?.to_be_bytes();
    let mut tiv = [0u8; 16];
    tiv[..8].copy_from_slice(&title_id.to_be_bytes());
    let mut etk: [u8; 16] = title_key.clone().try_into().unwrap();
    Enc::new(&ck.into(), &tiv.into()).encrypt_block_mut((&mut etk).into());
    let s = 0x140;
    let mut tik = vec![0u8; s + 0x210];
    tik[0..4].copy_from_slice(&0x10004u32.to_be_bytes());
    tik[s + 0x7F..s + 0x8F].copy_from_slice(&etk);
    tik[s + 0x9C..s + 0xA4].copy_from_slice(&title_id.to_be_bytes());
    let mut tmd = vec![0u8; s + 0xC4 + 64 * 36 + 0x30];
    tmd[0..4].copy_from_slice(&0x10004u32.to_be_bytes());
    tmd[s + 0x4C..s + 0x54].copy_from_slice(&title_id.to_be_bytes());
    tmd[s + 0x9E..s + 0xA0].copy_from_slice(&1u16.to_be_bytes());
    let rec = s + 0xC4 + 64 * 36;
    tmd[rec..rec + 4].copy_from_slice(&0x1234u32.to_be_bytes());
    tmd[rec + 6..rec + 8].copy_from_slice(&1u16.to_be_bytes());
    tmd[rec + 8..rec + 16].copy_from_slice(&(content_enc.len() as u64).to_be_bytes());
    tmd[rec + 16..rec + 48].copy_from_slice(&content_hash);
    let mut cia = vec![0u8; 0x2040];
    cia[0..4].copy_from_slice(&0x2020u32.to_le_bytes());
    cia[12..16].copy_from_slice(&(tik.len() as u32).to_le_bytes());
    cia[16..20].copy_from_slice(&(tmd.len() as u32).to_le_bytes());
    cia[24..32].copy_from_slice(&(content_enc.len() as u64).to_le_bytes());
    cia[0x20] = 0x80; // content index 0 present
    let pad = |v: &mut Vec<u8>| v.resize((v.len() + 63) / 64 * 64, 0);
    pad(&mut tik);
    pad(&mut tmd);
    cia.extend_from_slice(&tik);
    cia.extend_from_slice(&tmd);
    cia.extend_from_slice(&content_enc);
    let cia_path = dir.join("selftest.cia");
    std::fs::write(&cia_path, &cia).map_err(|e| e.to_string())?;

    let c = Cia::open(&cia_path)?;
    let tk = c.title_key(&keys)?;
    if tk.as_slice() != title_key.as_slice() {
        return Err("title key round-trip failed".into());
    }
    let out = dir.join("selftest.cxi");
    c.extract_content(&c.contents[0], &tk, &out, &mut |_| {})?;
    decrypt_ncch(&out, &keys)?;
    let got = std::fs::read(&out).map_err(|e| e.to_string())?;
    if got != expect {
        let first = got.iter().zip(&expect).position(|(a, b)| a != b);
        return Err(format!("output differs from plaintext (first difference at {first:?})"));
    }
    let _ = std::fs::remove_file(&cia_path);
    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&path_ncch);
    Ok(())
}

#[cfg(test)]
mod key_lookup {
    /// HOME=<home> cargo test -- --ignored keys_found  (checks the key / BIOS search)
    #[test]
    #[ignore]
    fn keys_found() {
        let k = super::Keys::load();
        assert!(k.is_ok(), "{:?}", k.err());
        assert!(crate::ndscrypt::bios_candidates().iter().any(|p| p.exists()), "no bios7.bin found");
        println!("3DS keys and DS BIOS found");
    }
}
