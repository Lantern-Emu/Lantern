//! VCDIFF (RFC 3284) decoder, as written by xdelta3 (no secondary compression).
//! Verifies xdelta3's per-window Adler-32 checksums when present.

struct Cur<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Cur<'a> {
    fn byte(&mut self) -> Result<u8, String> {
        let v = *self.b.get(self.i).ok_or("patch is truncated")?;
        self.i += 1;
        Ok(v)
    }
    fn int(&mut self) -> Result<usize, String> {
        let mut v: usize = 0;
        for _ in 0..10 {
            let c = self.byte()?;
            v = (v << 7) | (c & 0x7f) as usize;
            if c & 0x80 == 0 {
                return Ok(v);
            }
        }
        Err("bad number in patch".into())
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let s = self.b.get(self.i..self.i + n).ok_or("patch is truncated")?;
        self.i += n;
        Ok(s)
    }
}

fn adler32(d: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in d.chunks(5552) {
        for &x in chunk {
            a += x as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

/// RFC 3284 default code table: (type1, size1, mode1, type2, size2, mode2).
/// Types: 0 NOOP, 1 ADD, 2 RUN, 3 COPY.
fn code_table() -> Vec<(u8, usize, u8, u8, usize, u8)> {
    let mut t = Vec::with_capacity(256);
    t.push((2, 0, 0, 0, 0, 0)); // RUN size 0
    for s in 0..=17 {
        t.push((1, s, 0, 0, 0, 0)); // ADD 0, 1..17
    }
    for m in 0..9u8 {
        t.push((3, 0, m, 0, 0, 0));
        for s in 4..=18 {
            t.push((3, s, m, 0, 0, 0));
        }
    }
    for m in 0..6u8 {
        for a in 1..=4 {
            for c in 4..=6 {
                t.push((1, a, 0, 3, c, m));
            }
        }
    }
    for m in 6..9u8 {
        for a in 1..=4 {
            t.push((1, a, 0, 3, 4, m));
        }
    }
    for m in 0..9u8 {
        t.push((3, 4, m, 1, 1, 0));
    }
    t
}

pub fn decode(patch: &[u8], src: &[u8], verify: bool) -> Result<Vec<u8>, String> {
    let mut c = Cur { b: patch, i: 0 };
    if c.take(3)? != [0xD6, 0xC3, 0xC4] {
        return Err("not a VCDIFF/xdelta patch".into());
    }
    c.byte()?; // version
    let hdr = c.byte()?;
    if hdr & 0x01 != 0 {
        return Err("this patch uses secondary compression, which isn't supported".into());
    }
    if hdr & 0x02 != 0 {
        return Err("this patch uses a custom code table, which isn't supported".into());
    }
    if hdr & 0x04 != 0 {
        let n = c.int()?;
        c.take(n)?; // application header (xdelta: file names)
    }
    let table = code_table();
    let mut out: Vec<u8> = Vec::with_capacity(src.len() + patch.len());
    while c.i < patch.len() {
        let win = c.byte()?;
        let (seg_len, seg_pos) = if win & 0x03 != 0 {
            (c.int()?, c.int()?)
        } else {
            (0, 0)
        };
        let source: &[u8] = if win & 0x01 != 0 {
            src.get(seg_pos..seg_pos + seg_len).ok_or("patch refers past the end of the clean ROM (wrong ROM?)")?
        } else if win & 0x02 != 0 {
            &out[seg_pos..seg_pos + seg_len]
        } else {
            &[]
        };
        let source = source.to_vec();
        let _delta_len = c.int()?;
        let target_len = c.int()?;
        let delta_ind = c.byte()?;
        if delta_ind != 0 {
            return Err("compressed patch sections aren't supported".into());
        }
        let data_len = c.int()?;
        let inst_len = c.int()?;
        let addr_len = c.int()?;
        let checksum = if win & 0x04 != 0 {
            let b = c.take(4)?;
            Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
        } else {
            None
        };
        let data = c.take(data_len)?;
        let inst = c.take(inst_len)?;
        let addr = c.take(addr_len)?;
        let (mut di, mut ai) = (0usize, 0usize);
        let mut ic = Cur { b: inst, i: 0 };
        let mut near = [0usize; 4];
        let mut near_i = 0usize;
        let mut same = vec![0usize; 3 * 256];
        let mut t: Vec<u8> = Vec::with_capacity(target_len);
        while ic.i < inst.len() {
            let code = table[ic.byte()? as usize];
            for (ty, sz0, mode) in [(code.0, code.1, code.2), (code.3, code.4, code.5)] {
                if ty == 0 {
                    continue;
                }
                let size = if sz0 == 0 { ic.int()? } else { sz0 };
                match ty {
                    1 => {
                        t.extend_from_slice(data.get(di..di + size).ok_or("patch data is truncated")?);
                        di += size;
                    }
                    2 => {
                        let v = *data.get(di).ok_or("patch data is truncated")?;
                        di += 1;
                        t.extend(std::iter::repeat(v).take(size));
                    }
                    _ => {
                        let here = source.len() + t.len();
                        let mut ac = Cur { b: addr, i: ai };
                        let a = match mode {
                            0 => ac.int()?,
                            1 => here - ac.int()?,
                            2..=5 => near[(mode - 2) as usize] + ac.int()?,
                            _ => {
                                let b = ac.byte()? as usize;
                                same[(mode as usize - 6) * 256 + b]
                            }
                        };
                        ai = ac.i;
                        near[near_i] = a;
                        near_i = (near_i + 1) % 4;
                        same[a % (3 * 256)] = a;
                        for k in 0..size {
                            let p = a + k;
                            let v = if p < source.len() {
                                source[p]
                            } else {
                                *t.get(p - source.len()).ok_or("bad copy in patch")?
                            };
                            t.push(v);
                        }
                    }
                }
            }
        }
        if t.len() != target_len {
            return Err("patch window size mismatch".into());
        }
        if let (true, Some(want)) = (verify, checksum) {
            if adler32(&t) != want {
                return Err("patched data failed its checksum (the clean ROM isn't the one this patch expects)".into());
            }
        }
        out.extend_from_slice(&t);
    }
    Ok(out)
}
