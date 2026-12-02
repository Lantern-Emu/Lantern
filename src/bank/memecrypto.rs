//! Gen 7 save signing ("MemeCrypto"), ported from PKHeX (GPLv3,
//! https://github.com/kwsch/PKHeX, Saves/Encryption/MemeCrypto). Sun/Moon and Ultra
//! Sun/Ultra Moon keep a signed SHA-256 of the save's block-checksum table; without a
//! fresh signature the game reports "The saved game data is corrupted".
//!
//! The key below is PKHeX's `PokedexAndSaveFile` key (public modulus and the private
//! exponent PKHeX ships). It signs save data only; it decrypts nothing.

use aes::cipher::{generic_array::GenericArray, BlockEncrypt, KeyInit};
#[cfg(test)]
use aes::cipher::BlockDecrypt;
use sha1::Sha1;
use sha2::{Digest, Sha256};

const DER: [u8; 126] = [
    0x30, 0x7C, 0x30, 0x0D, 0x06, 0x09, 0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x01, 0x05,
    0x00, 0x03, 0x6B, 0x00, 0x30, 0x68, 0x02, 0x61, 0x00, 0xB6, 0x1E, 0x19, 0x20, 0x91, 0xF9, 0x0A,
    0x8F, 0x76, 0xA6, 0xEA, 0xAA, 0x9A, 0x3C, 0xE5, 0x8C, 0x86, 0x3F, 0x39, 0xAE, 0x25, 0x3F, 0x03,
    0x78, 0x16, 0xF5, 0x97, 0x58, 0x54, 0xE0, 0x7A, 0x9A, 0x45, 0x66, 0x01, 0xE7, 0xC9, 0x4C, 0x29,
    0x75, 0x9F, 0xE1, 0x55, 0xC0, 0x64, 0xED, 0xDF, 0xA1, 0x11, 0x44, 0x3F, 0x81, 0xEF, 0x1A, 0x42,
    0x8C, 0xF6, 0xCD, 0x32, 0xF9, 0xDA, 0xC9, 0xD4, 0x8E, 0x94, 0xCF, 0xB3, 0xF6, 0x90, 0x12, 0x0E,
    0x8E, 0x6B, 0x91, 0x11, 0xAD, 0xDA, 0xF1, 0x1E, 0x7C, 0x96, 0x20, 0x8C, 0x37, 0xC0, 0x14, 0x3F,
    0xF2, 0xBF, 0x3D, 0x7E, 0x83, 0x11, 0x41, 0xA9, 0x73, 0x02, 0x03, 0x01, 0x00, 0x01,
];
const D: [u8; 97] = [
    0x00, 0x77, 0x54, 0x55, 0x66, 0x8F, 0xFF, 0x3C, 0xBA, 0x30, 0x26, 0xC2, 0xD0, 0xB2, 0x6B, 0x80,
    0x85, 0x89, 0x59, 0x58, 0x34, 0x11, 0x57, 0xAE, 0xB0, 0x3B, 0x6B, 0x04, 0x95, 0xEE, 0x57, 0x80,
    0x3E, 0x21, 0x86, 0xEB, 0x6C, 0xB2, 0xEB, 0x62, 0xA7, 0x1D, 0xF1, 0x8A, 0x3C, 0x9C, 0x65, 0x79,
    0x07, 0x76, 0x70, 0x96, 0x1B, 0x3A, 0x61, 0x02, 0xDA, 0xBE, 0x5A, 0x19, 0x4A, 0xB5, 0x8C, 0x32,
    0x50, 0xAE, 0xD5, 0x97, 0xFC, 0x78, 0x97, 0x8A, 0x32, 0x6D, 0xB1, 0xD7, 0xB2, 0x8D, 0xCC, 0xCB,
    0x2A, 0x3E, 0x01, 0x4E, 0xDB, 0xD3, 0x97, 0xAD, 0x33, 0xB8, 0xF2, 0x8C, 0xD5, 0x25, 0x05, 0x42,
    0x51,
];

const SIG_LEN: usize = 0x60;
const REGION: usize = 0x80;

// ---- a small unsigned big-number modular exponentiation (768-bit RSA) ----------

type Big = Vec<u32>; // little-endian limbs

fn from_be(b: &[u8]) -> Big {
    let mut v: Big = b.rchunks(4).map(|c| c.iter().fold(0u32, |a, x| a << 8 | *x as u32)).collect();
    while v.len() > 1 && *v.last().unwrap() == 0 {
        v.pop();
    }
    v
}

fn to_be(x: &Big, len: usize) -> Vec<u8> {
    let mut out = vec![0u8; len];
    for (i, limb) in x.iter().enumerate() {
        for k in 0..4 {
            let pos = i * 4 + k;
            if pos < len {
                out[len - 1 - pos] = (limb >> (8 * k)) as u8;
            }
        }
    }
    out
}

fn bits(x: &Big) -> usize {
    let top = x.iter().rposition(|l| *l != 0).map(|i| i + 1).unwrap_or(0);
    if top == 0 { 0 } else { (top - 1) * 32 + 32 - x[top - 1].leading_zeros() as usize }
}

fn geq(a: &Big, b: &Big) -> bool {
    let n = a.len().max(b.len());
    for i in (0..n).rev() {
        let (x, y) = (*a.get(i).unwrap_or(&0), *b.get(i).unwrap_or(&0));
        if x != y {
            return x > y;
        }
    }
    true
}

fn sub_in(a: &mut Big, b: &Big) {
    let mut borrow = 0i64;
    for i in 0..a.len() {
        let v = a[i] as i64 - *b.get(i).unwrap_or(&0) as i64 - borrow;
        borrow = (v < 0) as i64;
        a[i] = (v + (borrow << 32)) as u32;
    }
}

fn mulmod(a: &Big, b: &Big, n: &Big) -> Big {
    let mut p = vec![0u32; a.len() + b.len() + 1];
    for (i, x) in a.iter().enumerate() {
        let mut carry = 0u64;
        for (j, y) in b.iter().enumerate() {
            let t = p[i + j] as u64 + *x as u64 * *y as u64 + carry;
            p[i + j] = t as u32;
            carry = t >> 32;
        }
        p[i + b.len()] = carry as u32;
    }
    // Shift-subtract reduction.
    let mut r: Big = vec![0u32; n.len() + 1];
    for bit in (0..bits(&p)).rev() {
        let mut c = (p[bit / 32] >> (bit % 32)) & 1;
        for l in r.iter_mut() {
            let nc = *l >> 31;
            *l = *l << 1 | c;
            c = nc;
        }
        if geq(&r, n) {
            sub_in(&mut r, n);
        }
    }
    r
}

fn modpow(m: &Big, e: &Big, n: &Big) -> Big {
    let mut result: Big = vec![1];
    let base = mulmod(m, &vec![1], n);
    for bit in (0..bits(e)).rev() {
        result = mulmod(&result, &result, n);
        if (e[bit / 32] >> (bit % 32)) & 1 == 1 {
            result = mulmod(&result, &base, n);
        }
    }
    result
}

fn modulus() -> Big {
    from_be(&DER[0x18..0x18 + 0x61])
}

// ---- MemeCrypto ------------------------------------------------------------------

fn aes_key(payload: &[u8]) -> aes::Aes128 {
    let mut h = Sha1::new();
    h.update(DER);
    h.update(payload);
    let k = h.finalize();
    aes::Aes128::new(GenericArray::from_slice(&k[..16]))
}

fn xor(a: &mut [u8], b: &[u8]) {
    for (x, y) in a.iter_mut().zip(b) {
        *x ^= y;
    }
}

fn sub_key(temp: &[u8; 16]) -> [u8; 16] {
    let mut s = [0u8; 16];
    let mut i = 0;
    while i < 16 {
        let (b1, b2) = (temp[i], temp[i + 1]);
        s[i] = b1.wrapping_mul(2).wrapping_add(b2 >> 7);
        s[i + 1] = b2.wrapping_mul(2);
        if i + 2 < 16 {
            s[i + 1] = s[i + 1].wrapping_add(temp[i + 2] >> 7);
        }
        i += 2;
    }
    if temp[0] & 0x80 != 0 {
        s[15] ^= 0x87;
    }
    s
}

fn aes_encrypt(data: &mut [u8]) {
    let n = data.len();
    let (payload, sig) = data.split_at_mut(n - SIG_LEN);
    let aes = aes_key(payload);
    let mut temp = [0u8; 16];
    for c in sig.chunks_mut(16) {
        xor(c, &temp);
        aes.encrypt_block(GenericArray::from_mut_slice(c));
        temp.copy_from_slice(c);
    }
    xor(&mut temp, &sig[..16]);
    let next = sub_key(&temp);
    for c in sig.chunks_mut(16) {
        xor(c, &next);
    }
    let mut temp = [0u8; 16];
    for c in sig.chunks_mut(16).rev() {
        let mut keep = [0u8; 16];
        keep.copy_from_slice(c);
        aes.encrypt_block(GenericArray::from_mut_slice(c));
        xor(c, &temp);
        temp = keep;
    }
}

#[cfg(test)]
fn aes_decrypt(data: &mut [u8]) {
    let n = data.len();
    let (payload, sig) = data.split_at_mut(n - SIG_LEN);
    let aes = aes_key(payload);
    let mut temp = [0u8; 16];
    for c in sig.chunks_mut(16).rev() {
        xor(&mut temp, c);
        aes.decrypt_block(GenericArray::from_mut_slice(&mut temp));
        c.copy_from_slice(&temp);
    }
    let last: [u8; 16] = sig[SIG_LEN - 16..].try_into().unwrap();
    xor(&mut temp, &last);
    let next = sub_key(&temp);
    for c in sig.chunks_mut(16) {
        xor(c, &next);
    }
    let mut prev = [0u8; 16];
    for c in sig.chunks_mut(16) {
        let mut keep = [0u8; 16];
        keep.copy_from_slice(c);
        aes.decrypt_block(GenericArray::from_mut_slice(c));
        xor(c, &prev);
        prev = keep;
    }
}

fn sign_region(data: &mut [u8]) {
    let n = data.len();
    let h = Sha1::digest(&data[..n - 8]);
    data[n - 8..].copy_from_slice(&h[..8]);
    aes_encrypt(data);
    let sig = &mut data[n - SIG_LEN..];
    sig[0] &= 0x7F;
    let s = modpow(&from_be(sig), &from_be(&D), &modulus());
    sig.copy_from_slice(&to_be(&s, SIG_LEN));
}

#[cfg(test)]
fn verify_region(data: &[u8]) -> Option<Vec<u8>> {
    let n = data.len();
    let e = from_be(&DER[0x7B..0x7E]);
    let m = to_be(&modpow(&from_be(&data[n - SIG_LEN..]), &e, &modulus()), SIG_LEN);
    for top in [false, true] {
        let mut out = data.to_vec();
        out[n - SIG_LEN..].copy_from_slice(&m);
        if top {
            out[n - SIG_LEN] |= 0x80;
        }
        aes_decrypt(&mut out);
        let h = Sha1::digest(&out[..n - 8]);
        if h[..8] == out[n - 8..] {
            return Some(out);
        }
    }
    None
}

/// Where the signature and the signed checksum table are in a Gen 7 save.
fn places(save: &[u8]) -> Option<(usize, usize, usize)> {
    match save.len() {
        0x6BE00 => Some((0x6BA00 + 0x100, save.len() - 0x200, 0x140)), // Sun / Moon
        0x6CC00 => Some((0x6C000 + 0x100, save.len() - 0x200, 0x150)), // Ultra Sun / Ultra Moon
        _ => None,
    }
}

/// Re-signs a Sun/Moon/Ultra save after its block checksums are final.
pub fn sign_save(save: &mut [u8]) -> Result<(), String> {
    let (sig, chk, len) = places(save).ok_or("not a Sun/Moon or Ultra Sun/Ultra Moon save")?;
    let hash = Sha256::digest(&save[chk..chk + len]);
    let region = &mut save[sig..sig + REGION];
    region.fill(0);
    region[..0x20].copy_from_slice(&hash);
    sign_region(region);
    Ok(())
}

/// Is the save's signature valid for its current checksum table?
#[cfg(test)]
pub fn verify_save(save: &[u8]) -> bool {
    let Some((sig, chk, len)) = places(save) else { return false };
    let hash = Sha256::digest(&save[chk..chk + len]);
    verify_region(&save[sig..sig + REGION]).map(|d| d[..0x20] == hash[..]).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_then_verify() {
        let mut save = vec![0u8; 0x6CC00];
        for (i, b) in save.iter_mut().enumerate() {
            *b = (i * 7 % 251) as u8;
        }
        sign_save(&mut save).unwrap();
        assert!(verify_save(&save));
        save[0x6CC00 - 0x200 + 4] ^= 1;
        assert!(!verify_save(&save));
    }
}

#[cfg(test)]
mod real_save {
    /// LANTERN_SIG_FILE=<a Gen 7 main save> cargo test -- --ignored real_signature
    #[test]
    #[ignore]
    fn real_signature() {
        let p = std::env::var("LANTERN_SIG_FILE").expect("set LANTERN_SIG_FILE");
        let save = std::fs::read(p).unwrap();
        assert!(super::verify_save(&save), "the game's own signature doesn't verify");
        let mut again = save.clone();
        super::sign_save(&mut again).unwrap();
        assert!(super::verify_save(&again));
        println!("same bytes as the game's signature: {}", again == save);
    }
}
