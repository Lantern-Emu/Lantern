//! ROM patching: xdelta3 / VCDIFF, IPS (also IPS32 and EBP), UPS and BPS. Used to build ROM hacks from a clean
//! ROM plus the hack's patch, so the library can list "base + patch" instead of a
//! pre-patched file.

use std::path::Path;

pub fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for i in 0..256u32 {
        let mut c = i;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        table[i as usize] = c;
    }
    !data.iter().fold(!0u32, |c, &b| table[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8))
}

/// IPS, IPS32 (4-byte offsets, for files over 16 MiB) and EBP (IPS with a JSON tail).
/// Three bytes after the end marker are Lunar IPS's truncated length.
fn ips(src: &[u8], p: &[u8]) -> Result<Vec<u8>, String> {
    let (mut i, width, end): (usize, usize, &[u8]) = if p.starts_with(b"PATCH") {
        (5, 3, b"EOF")
    } else if p.starts_with(b"IPS32") {
        (5, 4, b"EEOF")
    } else {
        return Err("not an IPS patch".into());
    };
    let short = || "IPS patch is truncated".to_string();
    let mut out = src.to_vec();
    loop {
        let rec = p.get(i..i + width).ok_or_else(short)?;
        if rec == end {
            i += width;
            break;
        }
        let off = rec.iter().fold(0usize, |a, &b| a << 8 | b as usize);
        let size = p.get(i + width..i + width + 2).map(|b| u16::from_be_bytes([b[0], b[1]]) as usize).ok_or_else(short)?;
        i += width + 2;
        let data: Vec<u8> = if size == 0 {
            let r = p.get(i..i + 3).ok_or_else(short)?;
            i += 3;
            vec![r[2]; u16::from_be_bytes([r[0], r[1]]) as usize]
        } else {
            let d = p.get(i..i + size).ok_or_else(short)?.to_vec();
            i += size;
            d
        };
        if out.len() < off + data.len() {
            out.resize(off + data.len(), 0);
        }
        out[off..off + data.len()].copy_from_slice(&data);
    }
    if width == 3 && p.len() == i + 3 {
        out.truncate((p[i] as usize) << 16 | (p[i + 1] as usize) << 8 | p[i + 2] as usize);
    }
    Ok(out)
}

/// The variable-length number BPS and UPS both use.
fn varint(p: &[u8], i: &mut usize) -> Result<usize, String> {
    let (mut data, mut shift) = (0usize, 1usize);
    loop {
        let x = *p.get(*i).ok_or("patch is truncated")? as usize;
        *i += 1;
        data = data.checked_add((x & 0x7f).checked_mul(shift).ok_or("patch is damaged")?).ok_or("patch is damaged")?;
        if x & 0x80 != 0 {
            return Ok(data);
        }
        shift = shift.checked_shl(7).ok_or("patch is damaged")?;
        data += shift;
    }
}

fn footer(p: &[u8], n: usize) -> u32 {
    let at = p.len() - 12 + n * 4;
    u32::from_le_bytes(p[at..at + 4].try_into().unwrap())
}

/// UPS: XOR runs between skips. `verify` off builds it even when the source checksum
/// differs (a close-enough dump), as xdelta does.
fn ups(src: &[u8], p: &[u8], verify: bool) -> Result<Vec<u8>, String> {
    if !p.starts_with(b"UPS1") || p.len() < 18 {
        return Err("not a UPS patch".into());
    }
    if crc32(&p[..p.len() - 4]) != footer(p, 2) {
        return Err("the UPS patch file is damaged (its checksum doesn't match)".into());
    }
    let mut i = 4;
    let src_size = varint(p, &mut i)?;
    let dst_size = varint(p, &mut i)?;
    if verify && (src.len() != src_size || crc32(src) != footer(p, 0)) {
        return Err("this patch is for a different ROM (source checksum doesn't match)".into());
    }
    let foot = p.len() - 12;
    let mut out = src.to_vec();
    out.resize(dst_size, 0);
    let mut o = 0usize;
    while i < foot {
        o = o.saturating_add(varint(p, &mut i)?);
        loop {
            let x = *p.get(i).filter(|_| i < foot).ok_or("UPS patch is truncated")?;
            i += 1;
            if x == 0 {
                o += 1;
                break;
            }
            if let Some(b) = out.get_mut(o) {
                *b ^= x;
            }
            o += 1;
        }
    }
    if verify && crc32(&out) != footer(p, 1) {
        return Err("patched result failed its checksum".into());
    }
    Ok(out)
}

pub fn bps(src: &[u8], p: &[u8]) -> Result<Vec<u8>, String> {
    if !p.starts_with(b"BPS1") || p.len() < 16 {
        return Err("not a BPS patch".into());
    }
    let mut i = 4;
    let num = |i: &mut usize| varint(p, i);
    let src_size = num(&mut i)?;
    let dst_size = num(&mut i)?;
    let meta = num(&mut i)?;
    i += meta;
    let foot = p.len() - 12;
    let want_src = u32::from_le_bytes(p[foot..foot + 4].try_into().unwrap());
    let want_dst = u32::from_le_bytes(p[foot + 4..foot + 8].try_into().unwrap());
    if src.len() != src_size || crc32(src) != want_src {
        return Err("this patch is for a different ROM (source checksum doesn't match)".into());
    }
    let mut out = vec![0u8; dst_size];
    let (mut o, mut src_rel, mut dst_rel) = (0usize, 0isize, 0isize);
    while i < foot {
        let d = num(&mut i)?;
        let (cmd, len) = (d & 3, (d >> 2) + 1);
        match cmd {
            0 => out[o..o + len].copy_from_slice(&src[o..o + len]),
            1 => {
                out[o..o + len].copy_from_slice(&p[i..i + len]);
                i += len;
            }
            2 | 3 => {
                let v = num(&mut i)?;
                let delta = if v & 1 != 0 { -((v >> 1) as isize) } else { (v >> 1) as isize };
                if cmd == 2 {
                    src_rel += delta;
                    out[o..o + len].copy_from_slice(&src[src_rel as usize..src_rel as usize + len]);
                    src_rel += len as isize;
                } else {
                    dst_rel += delta;
                    for k in 0..len {
                        out[o + k] = out[dst_rel as usize + k];
                    }
                    dst_rel += len as isize;
                }
            }
            _ => unreachable!(),
        }
        o += len;
    }
    if crc32(&out) != want_dst {
        return Err("patched result failed its checksum".into());
    }
    Ok(out)
}

fn is_vcdiff(p: &[u8]) -> bool {
    p.starts_with(&[0xD6, 0xC3, 0xC4])
}

/// Is `rom` the exact clean ROM this patch was made for? None when the format can't
/// tell (IPS) or the ROM can't be read.
pub fn fits(p: &[u8], rom: &Path) -> Option<bool> {
    if (p.starts_with(b"BPS1") || p.starts_with(b"UPS1")) && p.len() >= 16 {
        let want = footer(p, 0);
        Some(crc32(&std::fs::read(rom).ok()?) == want)
    } else if is_vcdiff(p) {
        Some(crate::vcdiff::decode(p, &std::fs::read(rom).ok()?, true).is_ok())
    } else {
        None
    }
}

/// Applies `patch` to `base`, writing `out`. Format is chosen from the patch's contents.
pub fn build(base: &Path, patch: &Path, out: &Path, verify: bool) -> Result<(), String> {
    let src = std::fs::read(base).map_err(|e| format!("clean ROM {}: {e}", base.display()))?;
    let p = std::fs::read(patch).map_err(|e| format!("patch {}: {e}", patch.display()))?;
    let result = if p.starts_with(b"PATCH") || p.starts_with(b"IPS32") {
        ips(&src, &p)?
    } else if p.starts_with(b"BPS1") {
        bps(&src, &p)?
    } else if p.starts_with(b"UPS1") {
        ups(&src, &p, verify)?
    } else if is_vcdiff(&p) {
        // VCDIFF / xdelta3. Its own Adler-32 check rejects a wrong source ROM.
        crate::vcdiff::decode(&p, &src, verify)?
    } else {
        return Err(format!("{} isn't an IPS, UPS, BPS or xdelta patch", patch.display()));
    };
    crate::config::write_atomic(out, &result).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn varint_bytes(mut n: usize, out: &mut Vec<u8>) {
        loop {
            let x = (n & 0x7f) as u8;
            n >>= 7;
            if n == 0 {
                out.push(0x80 | x);
                return;
            }
            out.push(x);
            n -= 1;
        }
    }

    fn ups_patch(src: &[u8], dst: &[u8]) -> Vec<u8> {
        let mut p = b"UPS1".to_vec();
        varint_bytes(src.len(), &mut p);
        varint_bytes(dst.len(), &mut p);
        let (mut last, mut o) = (0, 0);
        while o < dst.len() {
            let x = src.get(o).copied().unwrap_or(0) ^ dst[o];
            if x == 0 {
                o += 1;
                continue;
            }
            varint_bytes(o - last, &mut p);
            while o < dst.len() && src.get(o).copied().unwrap_or(0) != dst[o] {
                p.push(src.get(o).copied().unwrap_or(0) ^ dst[o]);
                o += 1;
            }
            p.push(0);
            o += 1;
            last = o;
        }
        p.extend(crc32(src).to_le_bytes());
        p.extend(crc32(dst).to_le_bytes());
        p.extend(crc32(&p).to_le_bytes());
        p
    }

    #[test]
    fn ups_grows_and_checks() {
        let src = [1u8, 2, 3, 4, 5, 6];
        let dst = [1u8, 9, 9, 4, 5, 6, 7, 0, 8];
        let p = ups_patch(&src, &dst);
        assert_eq!(ups(&src, &p, true).unwrap(), dst);
        assert!(ups(&[0u8; 6], &p, true).is_err());
        let mut bad = p.clone();
        bad[6] ^= 1;
        assert!(ups(&src, &bad, true).is_err());
    }

    #[test]
    fn ups_shrinks() {
        let src = [1u8, 2, 3, 4, 5, 6];
        let dst = [1u8, 2, 7];
        assert_eq!(ups(&src, &ups_patch(&src, &dst), true).unwrap(), dst);
    }

    #[test]
    fn ips_rle_truncate_and_ips32() {
        let src = [0u8; 8];
        let mut p = b"PATCH".to_vec();
        p.extend([0, 0, 1, 0, 2, 0xAA, 0xBB]);
        p.extend([0, 0, 4, 0, 0, 0, 3, 0xCC]);
        p.extend(b"EOF");
        assert_eq!(ips(&src, &p).unwrap(), [0, 0xAA, 0xBB, 0, 0xCC, 0xCC, 0xCC, 0]);
        p.extend([0, 0, 3]);
        assert_eq!(ips(&src, &p).unwrap(), [0, 0xAA, 0xBB]);
        let mut p32 = b"IPS32".to_vec();
        p32.extend([0, 0, 0, 9, 0, 1, 0xDD]);
        p32.extend(b"EEOF");
        assert_eq!(ips(&src, &p32).unwrap().len(), 10);
        assert!(ips(&src, b"PATCH\0\0\x01\0\x05").is_err());
    }
}
