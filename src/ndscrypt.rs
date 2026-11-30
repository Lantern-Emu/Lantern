//! DS cartridge dumps that still have their "secure area" encrypted (raw dumps).
//!
//! A real DS decrypts the first 2 KB of the ARM9 code at boot (KEY1, a Blowfish variant
//! keyed from the ARM7 BIOS and the game code). Emulators booting without a BIOS can't,
//! and the game shows a white screen. Lantern decrypts those 2 KB in the ROM itself,
//! using a bios7.bin dumped from the user's own console (never bundled), checks the
//! result against the "encryObj" marker every cartridge has, and keeps the original
//! bytes beside the ROM so the change can be undone.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const SECURE: u64 = 0x4000;
const MAGIC: [u32; 2] = [0x7263_6E65, 0x6A62_4F79]; // "encryObj"

/// Where Lantern looks for the user's DS BIOS.
pub fn bios_candidates() -> Vec<PathBuf> {
    let c = crate::config::config_dir().join("ds");
    let sys = crate::config::data_dir().join("system");
    vec![c.join("bios7.bin"), sys.join("bios7.bin"), crate::config::system_files_dir().join("DS/bios7.bin"), crate::config::home().join("Downloads/bios7.bin")]
}

fn find_bios() -> Option<Vec<u8>> {
    bios_candidates().into_iter().find_map(|p| std::fs::read(p).ok()).filter(|b| b.len() >= 0x30 + 0x1048)
}

/// Is this .nds a raw dump whose secure area is still encrypted?
pub fn needs_decrypt(rom: &Path) -> bool {
    let Ok(mut f) = std::fs::File::open(rom) else { return false };
    let mut hdr = [0u8; 0x30];
    if f.read_exact(&mut hdr).is_err() {
        return false;
    }
    // Only cartridges whose ARM9 code starts in the secure area have one.
    let arm9_off = u32::from_le_bytes([hdr[0x20], hdr[0x21], hdr[0x22], hdr[0x23]]) as u64;
    if !(SECURE..0x8000).contains(&arm9_off) {
        return false;
    }
    let mut s = [0u8; 8];
    if f.seek(SeekFrom::Start(SECURE)).is_err() || f.read_exact(&mut s).is_err() {
        return false;
    }
    // Decrypted dumps start 0xE7FFDEFF twice (or are blank); anything else is still encrypted.
    let w0 = u32::from_le_bytes([s[0], s[1], s[2], s[3]]);
    let w1 = u32::from_le_bytes([s[4], s[5], s[6], s[7]]);
    !(w0 == 0xE7FF_DEFF && w1 == 0xE7FF_DEFF) && !(w0 == 0 && w1 == 0) && !(w0 == u32::MAX && w1 == u32::MAX)
}

struct Key1 {
    k: Vec<u32>,
}

impl Key1 {
    fn f(&self, z: u32) -> u32 {
        let k = &self.k;
        let mut x = k[0x12 + (z >> 24) as usize];
        x = x.wrapping_add(k[0x112 + ((z >> 16) & 0xFF) as usize]);
        x ^= k[0x212 + ((z >> 8) & 0xFF) as usize];
        x.wrapping_add(k[0x312 + (z & 0xFF) as usize])
    }

    fn encrypt(&self, a: &mut [u32; 2]) {
        let (mut y, mut x) = (a[0], a[1]);
        for i in 0..16 {
            let z = self.k[i] ^ x;
            x = self.f(z) ^ y;
            y = z;
        }
        a[0] = x ^ self.k[16];
        a[1] = y ^ self.k[17];
    }

    fn decrypt(&self, a: &mut [u32; 2]) {
        let (mut y, mut x) = (a[0], a[1]);
        for i in (2..18).rev() {
            let z = self.k[i] ^ x;
            x = self.f(z) ^ y;
            y = z;
        }
        a[0] = x ^ self.k[1];
        a[1] = y ^ self.k[0];
    }

    fn apply(&mut self, code: &mut [u32; 3], modulo: usize) {
        let mut a = [code[1], code[2]];
        self.encrypt(&mut a);
        code[1] = a[0];
        code[2] = a[1];
        let mut a = [code[0], code[1]];
        self.encrypt(&mut a);
        code[0] = a[0];
        code[1] = a[1];
        for i in 0..0x12 {
            self.k[i] ^= code[i % (modulo / 4)].swap_bytes();
        }
        let mut s = [0u32; 2];
        for i in (0..0x412).step_by(2) {
            self.encrypt(&mut s);
            self.k[i] = s[1];
            self.k[i + 1] = s[0];
        }
    }

    /// KEY1 at `level` for a game code (the BIOS table, then 1-3 rounds of keying).
    fn new(bios7: &[u8], gamecode: u32, level: u32) -> Key1 {
        let k = (0..0x412).map(|i| u32::from_le_bytes(bios7[0x30 + i * 4..0x34 + i * 4].try_into().unwrap())).collect();
        let mut key = Key1 { k };
        let mut code = [gamecode, gamecode >> 1, gamecode << 1];
        if level >= 1 {
            key.apply(&mut code, 8);
        }
        if level >= 2 {
            key.apply(&mut code, 8);
        }
        code[1] <<= 1;
        code[2] >>= 1;
        if level >= 3 {
            key.apply(&mut code, 8);
        }
        key
    }
}

/// Decrypts the 2 KB secure area in place. Returns the 2 KB as it was before.
pub fn decrypt_secure(area: &mut [u8], gamecode: u32, bios7: &[u8]) -> Result<Vec<u8>, String> {
    let before = area[..0x800].to_vec();
    let mut words: Vec<u32> = area[..0x800].chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
    let k2 = Key1::new(bios7, gamecode, 2);
    let mut first = [words[0], words[1]];
    k2.decrypt(&mut first);
    let k3 = Key1::new(bios7, gamecode, 3);
    k3.decrypt(&mut first);
    if first != MAGIC {
        return Err("the secure area didn't decrypt to the marker every cartridge has (is bios7.bin from a DS / DSi / 3DS?)".into());
    }
    words[0] = 0xE7FF_DEFF;
    words[1] = 0xE7FF_DEFF;
    for i in (2..0x200).step_by(2) {
        let mut a = [words[i], words[i + 1]];
        k3.decrypt(&mut a);
        words[i] = a[0];
        words[i + 1] = a[1];
    }
    for (i, w) in words.iter().enumerate() {
        area[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    Ok(before)
}

/// Fixes a raw dump in place (2 KB at 0x4000), keeping the original 2 KB as
/// `<rom>.secure-area.bak`. Ok(false) when there was nothing to do.
pub fn fix_rom(rom: &Path) -> Result<bool, String> {
    if !needs_decrypt(rom) {
        return Ok(false);
    }
    let bios = find_bios().ok_or_else(|| HELP.to_string())?;
    let mut f = std::fs::OpenOptions::new().read(true).write(true).open(rom).map_err(|e| e.to_string())?;
    let mut code = [0u8; 4];
    f.seek(SeekFrom::Start(0x0C)).map_err(|e| e.to_string())?;
    f.read_exact(&mut code).map_err(|e| e.to_string())?;
    let mut area = vec![0u8; 0x800];
    f.seek(SeekFrom::Start(SECURE)).map_err(|e| e.to_string())?;
    f.read_exact(&mut area).map_err(|e| e.to_string())?;
    let before = decrypt_secure(&mut area, u32::from_le_bytes(code), &bios)?;
    let bak = PathBuf::from(format!("{}.secure-area.bak", rom.display()));
    if !bak.exists() {
        crate::config::write_atomic(&bak, &before).map_err(|e| format!("couldn't save the original bytes: {e}"))?;
    }
    f.seek(SeekFrom::Start(SECURE)).map_err(|e| e.to_string())?;
    f.write_all(&area).map_err(|e| e.to_string())?;
    f.sync_all().map_err(|e| e.to_string())?;
    Ok(true)
}

pub const HELP: &str = "This DS game is a raw cartridge dump: its copy protection (the first 2 KB of the game code) is still scrambled, so emulators show a white screen. \
Lantern can unscramble it with the DS BIOS from your own console. Dump bios7.bin from a DS, DSi or your 3DS (in DSi mode with TWiLight Menu++, a BIOS dumper such as dsibiosdumper), \
then put bios7.bin in ~/.config/lantern/ds/ (or Downloads) and start the game again. Lantern fixes the ROM once and keeps the original bytes beside it.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blowfish_inverts() {
        // Any table: decrypt must undo encrypt at every key level.
        let mut bios = vec![0u8; 0x30 + 0x1048];
        let mut x: u32 = 0x1234_5678;
        for b in bios.iter_mut() {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            *b = x as u8;
        }
        for level in 1..=3 {
            let k = Key1::new(&bios, 0x4555_5043, level);
            let mut a = [0xDEAD_BEEF, 0x0BAD_F00D];
            k.encrypt(&mut a);
            k.decrypt(&mut a);
            assert_eq!(a, [0xDEAD_BEEF, 0x0BAD_F00D]);
        }
    }
}
