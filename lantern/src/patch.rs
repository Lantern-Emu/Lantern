//! ROM patching: xdelta3 / VCDIFF, IPS and BPS. Used to build ROM hacks from a clean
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

fn ips(src: &[u8], p: &[u8]) -> Result<Vec<u8>, String> {
    if !p.starts_with(b"PATCH") {
        return Err("not an IPS patch".into());
    }
    let mut out = src.to_vec();
    let mut i = 5;
    loop {
        let rec = p.get(i..i + 3).ok_or("IPS patch is truncated")?;
        if rec == b"EOF" {
            break;
        }
        let off = (rec[0] as usize) << 16 | (rec[1] as usize) << 8 | rec[2] as usize;
        let size = u16::from_be_bytes([p[i + 3], p[i + 4]]) as usize;
        i += 5;
        let (data, n): (Vec<u8>, usize) = if size == 0 {
            let run = u16::from_be_bytes([p[i], p[i + 1]]) as usize;
            (vec![p[i + 2]; run], 3)
        } else {
            (p.get(i..i + size).ok_or("IPS patch is truncated")?.to_vec(), size)
        };
        i += n;
        if out.len() < off + data.len() {
            out.resize(off + data.len(), 0);
        }
        out[off..off + data.len()].copy_from_slice(&data);
    }
    Ok(out)
}

pub fn bps(src: &[u8], p: &[u8]) -> Result<Vec<u8>, String> {
    if !p.starts_with(b"BPS1") || p.len() < 16 {
        return Err("not a BPS patch".into());
    }
    let mut i = 4;
    let mut num = |i: &mut usize| -> Result<usize, String> {
        let (mut data, mut shift) = (0usize, 1usize);
        loop {
            let x = *p.get(*i).ok_or("BPS patch is truncated")? as usize;
            *i += 1;
            data += (x & 0x7f) * shift;
            if x & 0x80 != 0 {
                return Ok(data);
            }
            shift <<= 7;
            data += shift;
        }
    };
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

/// Does this BPS patch's source checksum match `rom`?
pub fn bps_source_matches(p: &[u8], rom: &Path) -> bool {
    if !p.starts_with(b"BPS1") || p.len() < 12 {
        return false;
    }
    let foot = p.len() - 12;
    let want = u32::from_le_bytes(p[foot..foot + 4].try_into().unwrap());
    std::fs::read(rom).map(|b| crc32(&b) == want).unwrap_or(false)
}

/// Applies `patch` to `base`, writing `out`. Format is chosen from the patch's contents.
pub fn build(base: &Path, patch: &Path, out: &Path, verify: bool) -> Result<(), String> {
    let src = std::fs::read(base).map_err(|e| format!("clean ROM {}: {e}", base.display()))?;
    let p = std::fs::read(patch).map_err(|e| format!("patch {}: {e}", patch.display()))?;
    let result = if p.starts_with(b"PATCH") {
        ips(&src, &p)?
    } else if p.starts_with(b"BPS1") {
        bps(&src, &p)?
    } else if p.starts_with(&[0xD6, 0xC3, 0xC4]) {
        // VCDIFF / xdelta3. Its own Adler-32 check rejects a wrong source ROM.
        crate::vcdiff::decode(&p, &src, verify)?
    } else {
        return Err(format!("{} isn't an IPS, BPS or xdelta patch", patch.display()));
    };
    crate::config::write_atomic(out, &result).map_err(|e| e.to_string())
}
