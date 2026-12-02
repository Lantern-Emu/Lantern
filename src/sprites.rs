//! Pokémon sprites for the Poké Bank, read from the player's own games when the Bank
//! scans: GBA ROMs (FireRed and hacks built on it), Gen 4 DS ROMs (Diamond / Pearl /
//! Platinum / HeartGold / SoulSilver and hacks), Gen 5 DS ROMs (Black / White / Black 2 /
//! White 2 and hacks), and Pokémon Essentials fan games (their
//! PNG files). Nothing is bundled with Lantern: each sprite is decoded from the game's
//! files once, saved as a PNG in the cache folder, and works offline after that.
//!
//! The player can also import their own copy of the PokéSprite collection (its zip from
//! GitHub): its box icons go to ~/.local/share/lantern/pokesprite and fill in species
//! no game of theirs has a sprite for. Lantern never ships any of those images.
//!
//! A Pokémon from a game Lantern can't read sprites from (3DS) borrows its
//! species' sprite from another of the player's games that has one.

use crate::bank::dex::ident;
use crate::bank::GameReport;
use crate::config::{data_dir, expand, Game, Library};
use image::{Rgba, RgbaImage};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// One sprite a Pokémon needs: its species (number, or name for fakemon) and shininess.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Want {
    pub national: Option<u16>,
    pub species: String,
    pub shiny: bool,
    /// Alternate form (0 = usual): only PokéSprite has form pictures; games' sprites
    /// are read for the usual form.
    pub form: u8,
}

impl Want {
    fn key(&self) -> String {
        let base = match self.national {
            Some(n) => format!("{n:04}"),
            None => format!("x-{}", ident(&self.species)),
        };
        if self.shiny { format!("{base}-shiny") } else { base }
    }
}

fn game_dir(title: &str) -> PathBuf {
    data_dir().join("sprites").join(ident(title))
}

/// The biggest picture of a species already read from any of the player's games
/// (plain colours), if one has been.
pub fn largest_cached(national: u16) -> Option<PathBuf> {
    let name = format!("{national:04}.png");
    std::fs::read_dir(data_dir().join("sprites"))
        .ok()?
        .flatten()
        .map(|e| e.path().join(&name))
        .filter_map(|p| image::image_dimensions(&p).ok().map(|(w, h)| (w * h, p)))
        .max_by_key(|(area, _)| *area)
        .map(|(_, p)| p)
}

fn cached(title: &str, w: &Want) -> PathBuf {
    game_dir(title).join(format!("{}.png", w.key()))
}

/// Marks a sprite the game turned out not to have, so it isn't looked for again.
fn missing(title: &str, w: &Want) -> PathBuf {
    game_dir(title).join(format!("{}.none", w.key()))
}

/// Where a game's sprites come from.
enum Source {
    Gba(PathBuf),
    Gen4(PathBuf),
    Gen5(PathBuf),
    Essentials(PathBuf),
}

fn source(g: &Game) -> Option<Source> {
    let path = PathBuf::from(expand(&g.path));
    match g.system.as_str() {
        "gba" => Some(Source::Gba(path)),
        // Only Gen 4 cartridges (by the game code in the ROM header; hacks keep it):
        // Diamond ADA, Pearl APA, Platinum CPU, HeartGold IPK, SoulSilver IPG.
        "nds" => {
            let code = nds_code(&path)?;
            if [b"ADA", b"APA", b"CPU", b"IPK", b"IPG"].contains(&&code) {
                Some(Source::Gen4(path))
            } else if [b"IRB", b"IRA", b"IRE", b"IRD"].contains(&&code) {
                // Black IRB, White IRA, Black 2 IRE, White 2 IRD.
                Some(Source::Gen5(path))
            } else {
                None
            }
        }
        "wine" | "native" => {
            let dir = path.parent()?.to_path_buf();
            dir.join("Graphics").is_dir().then_some(Source::Essentials(dir))
        }
        _ => None,
    }
}

/// A DS ROM's game code (header 0x0C), remembered per file (and its size and time) so
/// the ROM isn't opened again on every sprite lookup.
fn nds_code(path: &Path) -> Option<[u8; 3]> {
    type Codes = HashMap<PathBuf, (Option<std::time::SystemTime>, u64, Option<[u8; 3]>)>;
    static CODES: Mutex<Option<Codes>> = Mutex::new(None);
    let meta = std::fs::metadata(path).ok()?;
    let (mtime, len) = (meta.modified().ok(), meta.len());
    if let Some((t, l, c)) = CODES.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).get(path) {
        if *t == mtime && *l == len {
            return *c;
        }
    }
    let read = || -> Option<[u8; 3]> {
        use std::io::{Read, Seek, SeekFrom};
        let mut code = [0u8; 3];
        let mut f = std::fs::File::open(path).ok()?;
        f.seek(SeekFrom::Start(0x0C)).ok()?;
        f.read_exact(&mut code).ok()?;
        Some(code)
    };
    let code = read();
    CODES.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(path.to_path_buf(), (mtime, len, code));
    code
}

/// Highest National Dex number a source's game could have a sprite for.
fn reach(s: &Source) -> u16 {
    match s {
        Source::Gba(_) => 386,
        Source::Gen4(_) => 493,
        Source::Gen5(_) => 649,
        Source::Essentials(_) => 1025,
    }
}

/// The sprite to show for a Pokémon from `title`. Once PokéSprite is imported, its gen 8
/// icon, always (they share one canvas, so every species keeps its size relative to the
/// others); a game's own sprite only for species PokéSprite has no icon of (fan games'
/// own species). Without PokéSprite: the game's sprite, else another game's copy of the
/// species (official games first). None until the scan has made one.
pub fn find(lib: &Library, title: &str, w: &Want) -> Option<PathBuf> {
    // Screens ask for every visible sprite each frame; the answer is remembered for a
    // moment so that isn't several file checks per sprite per frame. Short enough that a
    // sprite decoded in the background shows up almost at once.
    type Found = HashMap<(String, Want), (std::time::Instant, Option<PathBuf>)>;
    static FOUND: Mutex<Option<Found>> = Mutex::new(None);
    let key = (title.to_string(), w.clone());
    if let Some((at, p)) = FOUND.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).get(&key) {
        if at.elapsed().as_millis() < 1500 {
            return p.clone();
        }
    }
    let p = find_now(lib, title, w);
    let mut c = FOUND.lock().unwrap_or_else(|e| e.into_inner());
    let c = c.get_or_insert_with(HashMap::new);
    if c.len() > 20_000 {
        c.clear();
    }
    c.insert(key, (std::time::Instant::now(), p.clone()));
    p
}

fn find_now(lib: &Library, title: &str, w: &Want) -> Option<PathBuf> {
    if let Some(p) = gen8_icon(w.national, &w.species, w.form, w.shiny) {
        return Some(p);
    }
    // Older imports (Lantern-numbered files).
    if let Some(n) = w.national {
        let kind = if w.shiny { "shiny" } else { "regular" };
        let suffix = (w.form > 0).then(|| crate::bank::dex::form_name(n, w.form).map(|f| f.1)).flatten();
        for name in [suffix.map(|s| format!("{n:04}-{s}.png")), Some(format!("{n:04}.png"))].into_iter().flatten() {
            let p = pokesprite_dir().join(kind).join(name);
            if p.exists() {
                return Some(p);
            }
        }
    }
    let own = cached(title, &Want { form: 0, ..w.clone() });
    if own.exists() {
        return Some(own);
    }
    w.national?;
    fallbacks(lib, title).into_iter().map(|t| cached(&t, &Want { form: 0, ..w.clone() })).find(|p| p.exists())
}

// ---- PokéSprite (the player's own copy) -------------------------------------

fn pokesprite_dir() -> PathBuf {
    data_dir().join("pokesprite")
}

/// The gen 8 icons, as imported: gen8/regular/<name>.png, gen8/shiny/…, and female
/// variants in …/female/.
fn gen8_dir() -> PathBuf {
    pokesprite_dir().join("gen8")
}

/// Is PokéSprite imported (so its icons are used)?
pub fn pokesprite_first() -> bool {
    gen8_dir().join("regular").is_dir() || pokesprite_dir().join("regular").is_dir()
}

/// PokéSprite's gen 8 icon for a species (and form), by PokéSprite's own file names
/// ("charizard", "raichu-alola"); species without a number are tried by name.
pub fn gen8_icon(national: Option<u16>, name: &str, form: u8, shiny: bool) -> Option<PathBuf> {
    let dir = gen8_dir().join(if shiny { "shiny" } else { "regular" });
    let slug = match national {
        Some(n) => crate::bank::dex::dex().species.get(&n)?.slug.clone(),
        None => name.trim().to_lowercase().replace(['.', '\'', '’', ':'], "").replace(' ', "-").replace('♀', "-f").replace('♂', "-m"),
    };
    if slug.is_empty() {
        return None;
    }
    if let Some((_, suffix)) = national.filter(|_| form > 0).and_then(|n| crate::bank::dex::form_name(n, form)) {
        let p = dir.join(format!("{slug}-{suffix}.png"));
        if p.exists() {
            return Some(p);
        }
    }
    let p = dir.join(format!("{slug}.png"));
    p.exists().then_some(p)
}

/// A species' megas and regional forms that PokéSprite has pictures of: (label, usual
/// picture, shiny picture), e.g. ("Mega X", …), ("Alolan", …), ("Galarian Zen", …).
pub fn variants(national: u16) -> Vec<(String, PathBuf, Option<PathBuf>)> {
    // Asked for every frame the Pokédex shows a species: kept for a moment.
    type Kept = Option<(u16, std::time::Instant, Vec<(String, PathBuf, Option<PathBuf>)>)>;
    static KEPT: Mutex<Kept> = Mutex::new(None);
    if let Some((n, at, v)) = KEPT.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        if *n == national && at.elapsed().as_millis() < 1500 {
            return v.clone();
        }
    }
    let v = variants_now(national);
    *KEPT.lock().unwrap_or_else(|e| e.into_inner()) = Some((national, std::time::Instant::now(), v.clone()));
    v
}

fn variants_now(national: u16) -> Vec<(String, PathBuf, Option<PathBuf>)> {
    let Some(slug) = crate::bank::dex::dex().species.get(&national).map(|s| s.slug.clone()) else { return Vec::new() };
    if slug.is_empty() {
        return Vec::new();
    }
    let dir = gen8_dir().join("regular");
    let shiny_dir = gen8_dir().join("shiny");
    let mut v: Vec<(usize, String, PathBuf, Option<PathBuf>)> = variant_files()
        .iter()
        .filter_map(|f| {
            let suffix = f.strip_prefix(&slug)?.strip_prefix('-')?;
            let parts: Vec<&str> = suffix.split('-').collect();
            let (rank, first) = match parts[0] {
                "mega" => (0, "Mega"),
                "alola" => (1, "Alolan"),
                "galar" => (2, "Galarian"),
                "hisui" => (3, "Hisuian"),
                "paldea" => (4, "Paldean"),
                _ => return None,
            };
            // Not separate forms: Hisui's noble (alpha) pictures, Pikachu's caps.
            if parts[1..].iter().any(|p| ["noble", "cap"].contains(p)) {
                return None;
            }
            let rest: Vec<String> = parts[1..].iter().map(|p| if p.len() == 1 { p.to_uppercase() } else { p[..1].to_uppercase() + &p[1..] }).collect();
            let label = std::iter::once(first.to_string()).chain(rest).collect::<Vec<_>>().join(" ");
            let shiny = shiny_dir.join(format!("{f}.png"));
            Some((rank, label, dir.join(format!("{f}.png")), shiny.exists().then_some(shiny)))
        })
        .collect();
    v.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    v.into_iter().map(|(_, l, p, s)| (l, p, s)).collect()
}

/// File stems in PokéSprite's gen 8 folder that are megas or regional forms; listed again
/// when the folder changes (a new import).
fn variant_files() -> Vec<String> {
    static CACHE: Mutex<Option<(Option<std::time::SystemTime>, Vec<String>)>> = Mutex::new(None);
    let dir = gen8_dir().join("regular");
    let mtime = std::fs::metadata(&dir).and_then(|m| m.modified()).ok();
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((t, v)) = c.as_ref() {
        if *t == mtime {
            return v.clone();
        }
    }
    let v: Vec<String> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.strip_suffix(".png").map(String::from))
        .filter(|n| ["-mega", "-alola", "-galar", "-hisui", "-paldea"].iter().any(|k| n.contains(k)))
        .collect();
    *c = Some((mtime, v.clone()));
    v
}

fn items_dir() -> PathBuf {
    pokesprite_dir().join("items")
}

/// An item name as a lookup key: lowercase letters and digits ("Poké Ball" -> "pokeball",
/// "King's Rock" -> "kingsrock", "BlackGlasses" -> "blackglasses").
fn item_key(s: &str) -> String {
    s.to_lowercase().replace(['é', 'É'], "e").chars().filter(|c| c.is_ascii_alphanumeric()).collect()
}

/// PokéSprite's icon for an item, by its name as a game spells it ("Oran Berry",
/// "Master Ball", "Leftovers", "Charizardite X").
pub fn item_icon(name: &str) -> Option<PathBuf> {
    type Index = (Option<std::time::SystemTime>, HashMap<String, PathBuf>);
    static INDEX: std::sync::Mutex<Option<Index>> = std::sync::Mutex::new(None);
    let dir = items_dir();
    let stamp = std::fs::metadata(&dir).and_then(|m| m.modified()).ok();
    let mut g = INDEX.lock().ok()?;
    if g.as_ref().is_none_or(|(t, _)| *t != stamp) {
        // Each icon under its own name (the first folder wins when two have it: hold
        // items, then the rest), and with its category's word added when the game's name
        // has it ("oran" + "berry", "master" + "ball", "fire" + "gem").
        let mut cats: Vec<PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
        cats.sort_by_key(|p| (p.file_name().is_none_or(|n| n != "hold-item"), p.clone()));
        let mut m: HashMap<String, PathBuf> = HashMap::new();
        let mut suffixed = HashMap::new();
        for cat in cats {
            let c = cat.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let word = match c.as_str() {
                "berry" | "ball" | "gem" | "plate" | "memory" | "mail" | "fossil" | "apricorn" | "incense" | "mulch" | "drive" => Some(c.clone()),
                _ => None,
            };
            let mut files: Vec<PathBuf> = std::fs::read_dir(&cat).into_iter().flatten().flatten().map(|e| e.path()).collect();
            files.sort();
            for p in files {
                let stem = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                m.entry(item_key(&stem)).or_insert(p.clone());
                if let Some(w) = &word {
                    suffixed.insert(item_key(&format!("{stem}{w}")), p.clone());
                }
            }
        }
        m.extend(suffixed);
        *g = Some((stamp, m));
    }
    let m = &g.as_ref()?.1;
    let key = item_key(name);
    if let Some(p) = m.get(&key) {
        return Some(p.clone());
    }
    // A name PokéSprite only has variants of ("Secret Key" -> "secret-key-kanto").
    if key.len() >= 6 {
        let mut v: Vec<(&String, &PathBuf)> = m.iter().filter(|(k, _)| k.starts_with(&key)).collect();
        v.sort();
        return v.first().map(|(_, p)| (*p).clone());
    }
    None
}

/// Is this zip the PokéSprite collection?
pub fn is_pokesprite(zip: &Path) -> bool {
    std::fs::File::open(zip)
        .ok()
        .and_then(|f| zip::ZipArchive::new(f).ok())
        .is_some_and(|z| z.file_names().any(|n| n.contains("pokemon-gen8/regular/")))
}

/// Imports the whole pokemon-gen8 folder of the player's PokéSprite zip: every species
/// and form, usual and shiny, and the female variants, under PokéSprite's own names.
/// Only PNGs with plain names (a–z, 0–9, -) are taken, each decoded and saved again, so
/// nothing in the zip decides where a file goes. Icons from an older import are removed.
pub fn import_pokesprite(zip: &Path) -> Result<String, String> {
    let f = std::fs::File::open(zip).map_err(|e| format!("couldn't open {}: {e}", zip.display()))?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| format!("not a zip file: {e}"))?;
    let dir = gen8_dir();
    let tmp = pokesprite_dir().join("gen8.importing");
    let items_tmp = pokesprite_dir().join("items.importing");
    let _ = std::fs::remove_dir_all(&tmp);
    let _ = std::fs::remove_dir_all(&items_tmp);
    let plain = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-');
    let (mut regular, mut shiny, mut female, mut items, mut bad) = (0, 0, 0, 0, 0);
    for i in 0..z.len() {
        let Ok(mut e) = z.by_index(i) else { continue };
        let name = e.name().to_string();
        // Item icons: items/<category>/<name>.png.
        if let Some(rest) = name.split_once("/items/").map(|(_, r)| r) {
            let parts: Vec<&str> = rest.split('/').collect();
            let [cat, file] = parts.as_slice() else { continue };
            let Some(stem) = file.strip_suffix(".png") else { continue };
            if !plain(cat) || !plain(stem) || e.size() > 64 * 1024 {
                continue;
            }
            let mut b = Vec::new();
            let img = std::io::Read::read_to_end(&mut e, &mut b).ok().and_then(|_| image::load_from_memory_with_format(&b, image::ImageFormat::Png).ok());
            let Some(img) = img else {
                bad += 1;
                continue;
            };
            let out = items_tmp.join(cat);
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            img.to_rgba8().save(out.join(format!("{stem}.png"))).map_err(|e| e.to_string())?;
            items += 1;
            continue;
        }
        let Some(rest) = name.split_once("pokemon-gen8/").map(|(_, r)| r) else { continue };
        let parts: Vec<&str> = rest.split('/').collect();
        let (kind, fem, file) = match parts.as_slice() {
            [k, f] => (*k, false, *f),
            [k, "female", f] => (*k, true, *f),
            _ => continue,
        };
        let Some(stem) = file.strip_suffix(".png") else { continue };
        if !(kind == "regular" || kind == "shiny") || !plain(stem) {
            continue;
        }
        if e.size() > 256 * 1024 {
            bad += 1;
            continue;
        }
        let mut b = Vec::new();
        if std::io::Read::read_to_end(&mut e, &mut b).is_err() {
            bad += 1;
            continue;
        }
        let Ok(img) = image::load_from_memory_with_format(&b, image::ImageFormat::Png) else {
            bad += 1;
            continue;
        };
        let mut out = tmp.join(kind);
        if fem {
            out = out.join("female");
        }
        std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
        img.to_rgba8().save(out.join(format!("{stem}.png"))).map_err(|e| e.to_string())?;
        match (kind, fem) {
            (_, true) => female += 1,
            ("shiny", _) => shiny += 1,
            _ => regular += 1,
        }
    }
    if regular == 0 {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err("no Pokémon icons found in this zip (expected PokéSprite's pokemon-gen8 folder)".into());
    }
    // Swap the new set in; drop the old one and an older import's numbered files.
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::rename(&tmp, &dir).map_err(|e| e.to_string())?;
    for old in ["regular", "shiny"] {
        let _ = std::fs::remove_dir_all(pokesprite_dir().join(old));
    }
    if items > 0 {
        let _ = std::fs::remove_dir_all(items_dir());
        std::fs::rename(&items_tmp, items_dir()).map_err(|e| e.to_string())?;
    }
    let _ = std::fs::write(pokesprite_dir().join("SOURCE.txt"), format!("Imported from {} on {}\nPokéSprite images are © Nintendo/Creatures Inc./GAME FREAK Inc. For your own use; Lantern doesn't ship them.\n", zip.display(), chrono::Local::now().format("%Y-%m-%d")));
    // Keep the zip itself in ~/Games/Lantern/Imports, so clearing Downloads doesn't lose it and
    // it can be imported again later.
    let keep = crate::addgame::games_dir().join("Imports/PokéSprite");
    if !zip.starts_with(&keep) {
        if let Some(name) = zip.file_name() {
            let _ = std::fs::create_dir_all(&keep);
            let _ = std::fs::copy(zip, keep.join(name));
        }
    }
    let mut msg = format!("✓ PokéSprite gen 8: {regular} icons (species and forms), {shiny} shiny and {female} female ones, and {items} item icons imported; Lantern uses them everywhere");
    if bad > 0 {
        msg += &format!(" ({bad} files skipped: not readable images)");
    }
    Ok(msg)
}

/// Other games to borrow a species' sprite from, best first: official DS, official GBA,
/// then the rest.
fn fallbacks(lib: &Library, title: &str) -> Vec<String> {
    let mut v: Vec<(u8, String)> = lib
        .games
        .iter()
        .filter(|g| g.title != title)
        .filter_map(|g| {
            let s = source(g)?;
            let official = crate::game_kind(g) == "official";
            let rank = match (&s, official) {
                (Source::Gen4(_), true) => 0,
                (Source::Gen5(_), true) => 1,
                (Source::Gba(_), true) => 2,
                (Source::Gen4(_) | Source::Gen5(_) | Source::Gba(_), false) => 3,
                (Source::Essentials(_), _) => 4,
            };
            Some((rank, g.title.clone()))
        })
        .collect();
    v.sort();
    v.into_iter().map(|(_, t)| t).collect()
}

static RUNNING: AtomicBool = AtomicBool::new(false);

/// For the Pokédex: decodes, in the background, a sprite of every real species (from
/// the best of the player's games that has it), after any run already going.
pub fn warm_dex(lib: &Library) {
    let lib = lib.clone();
    std::thread::spawn(move || {
        while RUNNING.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        // Usual colours first, then shiny ones.
        for shiny in [false, true] {
            while RUNNING.load(Ordering::SeqCst) {
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
            let wants = (1..=crate::bank_ui::DEX_MAX).map(|n| (String::new(), Want { national: Some(n), species: String::new(), shiny, form: 0 })).collect();
            if let Some(h) = warm_wants(&lib, wants) {
                let _ = h.join();
            }
        }
    });
}

/// Decodes these sprites in the background once any run already going has finished
/// (for a ROM hack's or fan game's own Pokédex).
pub fn warm_queue(lib: &Library, wants: Vec<(String, Want)>) {
    let lib = lib.clone();
    std::thread::spawn(move || {
        while RUNNING.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        if let Some(h) = warm_wants(&lib, wants) {
            let _ = h.join();
        }
    });
}

/// After a Bank scan: decodes, in the background, every sprite the scanned Pokémon need
/// and that isn't cached yet. Does nothing while an earlier run is still going.
pub fn warm(lib: &Library, reports: &[GameReport]) -> Option<std::thread::JoinHandle<()>> {
    let wants = reports
        .iter()
        .flat_map(|r| r.mons.iter().map(|m| (r.title.clone(), Want { national: m.national, species: m.species.clone(), shiny: m.shiny, form: m.form })))
        .collect();
    warm_wants(lib, wants)
}

/// Decodes, in the background, the sprites for these (game title, species) pairs that
/// aren't cached yet: from that game when it has sprites, plus a borrowed copy from the
/// best other game. Used by the Bank scan and by a game's gift list, so any game added
/// later is covered the first time either screen shows it. Does nothing while an
/// earlier run is still going.
pub fn warm_wants(lib: &Library, wants: Vec<(String, Want)>) -> Option<std::thread::JoinHandle<()>> {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return None;
    }
    let _s = crate::diag::step("planning sprite decoding");
    // (game title, sprites it should provide)
    let mut jobs: HashMap<String, HashSet<Want>> = HashMap::new();
    let icons_first = pokesprite_first();
    for (title, w) in wants {
        let w = Want { form: 0, ..w };
        // PokéSprite's icon is used first: no need to decode the game's.
        if icons_first && gen8_icon(w.national, &w.species, 0, w.shiny).is_some() {
            continue;
        }
        if lib.games.iter().any(|g| g.title == title && source(g).is_some()) {
            jobs.entry(title.clone()).or_default().insert(w.clone());
        }
        // Borrowed copies: the best other game that can have this species.
        if let Some(n) = w.national {
            if let Some(t) = fallbacks(lib, &title).into_iter().find(|t| {
                lib.games.iter().find(|g| &g.title == t).and_then(source).is_some_and(|s| reach(&s) >= n)
            }) {
                jobs.entry(t).or_default().insert(w);
            }
        }
    }
    let games: Vec<Game> = lib.games.clone();
    Some(std::thread::spawn(move || {
        for (title, wants) in jobs {
            let todo: Vec<Want> = wants.into_iter().filter(|w| !cached(&title, w).exists() && !missing(&title, w).exists()).collect();
            if todo.is_empty() {
                continue;
            }
            let Some(src) = games.iter().find(|g| g.title == title).and_then(source) else { continue };
            let _ = std::fs::create_dir_all(game_dir(&title));
            // A game the decoders trip over mustn't stop the run (RUNNING would stay set
            // and no sprite would be decoded again until restart); its sprites are marked
            // missing so it isn't decoded again on every rescan.
            let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match &src {
                Source::Gba(p) => std::fs::read(p).ok().map(|rom| gba_sprites(&rom, &todo)),
                Source::Gen4(p) => gen4_sprites(p, &todo),
                Source::Gen5(p) => gen5_sprites(p, &todo),
                Source::Essentials(d) => Some(todo.iter().map(|w| (w.clone(), essentials_sprite(d, w))).collect()),
            }))
            .unwrap_or_else(|_| Some(todo.iter().map(|w| (w.clone(), None)).collect()));
            for (w, img) in made.unwrap_or_default() {
                match img {
                    Some(img) => {
                        let _ = img.save(cached(&title, &w));
                    }
                    None => {
                        let _ = std::fs::write(missing(&title, &w), b"");
                    }
                }
            }
        }
        RUNNING.store(false, Ordering::SeqCst);
    }))
}

/// `lantern --bank-sprites`: decodes every sprite the Bank needs now and says, for each
/// game, how many it has and how many it doesn't.
pub fn report(lib: &Library) {
    let (reports, _) = crate::bank::scan_with(lib, false);
    if let Some(h) = warm(lib, &reports) {
        let _ = h.join();
    }
    for r in &reports {
        if r.mons.is_empty() {
            continue;
        }
        let (mut own, mut icons, mut borrowed, mut none) = (0, 0, 0, 0);
        for m in &r.mons {
            let w = Want { national: m.national, species: m.species.clone(), shiny: m.shiny, form: m.form };
            match find(lib, &r.title, &w) {
                Some(p) if p.starts_with(game_dir(&r.title)) => own += 1,
                Some(p) if p.starts_with(pokesprite_dir()) => icons += 1,
                Some(_) => borrowed += 1,
                None => none += 1,
            }
        }
        println!("{}: {own} from the game, {icons} PokéSprite icons, {borrowed} borrowed, {none} without a sprite", r.title);
    }
    println!("cache: {}", data_dir().join("sprites").display());
}

/// Removes everything decoded so far (so the next scan decodes again).
#[allow(dead_code)]
pub fn clear_cache() {
    let _ = std::fs::remove_dir_all(data_dir().join("sprites"));
}

// ---- GBA -------------------------------------------------------------------

fn u16le(b: &[u8], o: usize) -> u16 {
    b.get(o..o + 2).map(|s| u16::from_le_bytes([s[0], s[1]])).unwrap_or(0)
}

fn u32le(b: &[u8], o: usize) -> u32 {
    b.get(o..o + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])).unwrap_or(0)
}

fn gba_ptr(rom: &[u8], o: usize) -> Option<usize> {
    let v = u32le(rom, o) as usize;
    (0x0800_0000..0x0800_0000 + rom.len()).contains(&v).then(|| v - 0x0800_0000)
}

/// GBA LZ77 (type 0x10) decompression.
fn lz77(rom: &[u8], o: usize) -> Option<Vec<u8>> {
    if *rom.get(o)? != 0x10 {
        return None;
    }
    let n = u32le(rom, o) as usize >> 8;
    if n > 0x10000 {
        return None;
    }
    let mut out = Vec::with_capacity(n);
    let mut i = o + 4;
    while out.len() < n {
        let flags = *rom.get(i)?;
        i += 1;
        for b in 0..8 {
            if out.len() >= n {
                break;
            }
            if flags & (0x80 >> b) != 0 {
                let (a, c) = (*rom.get(i)? as usize, *rom.get(i + 1)? as usize);
                i += 2;
                let len = (a >> 4) + 3;
                let back = ((a & 0xF) << 8 | c) + 1;
                if back > out.len() {
                    return None;
                }
                for _ in 0..len {
                    out.push(out[out.len() - back]);
                }
            } else {
                out.push(*rom.get(i)?);
                i += 1;
            }
        }
    }
    out.truncate(n);
    Some(out)
}

/// Is there a picture table ({pointer, size 0x800, tag = index}) at `o`?
fn pic_table_at(rom: &[u8], o: usize) -> bool {
    (1..8).all(|k| u16le(rom, o + 8 * k + 4) == 0x800 && u16le(rom, o + 8 * k + 6) == k as u16 && gba_ptr(rom, o + 8 * k).is_some())
}

/// Is there a palette table ({pointer to LZ77 data, tag, pad}) at `o`?
fn pal_table_at(rom: &[u8], o: usize, shiny: bool) -> bool {
    (1..8).all(|k| {
        let tag = u16le(rom, o + 8 * k + 4);
        let ok_tag = if shiny { tag == k as u16 || tag == k as u16 + 500 } else { tag == k as u16 };
        ok_tag && gba_ptr(rom, o + 8 * k).is_some_and(|p| rom.get(p) == Some(&0x10))
    })
}

/// (front pictures, palettes, shiny palettes). FireRed and the hacks built on it keep
/// pointers to these at 0x128 / 0x130 / 0x134; otherwise the ROM is searched (front
/// pictures come before back pictures, as in every official GBA game).
fn gba_tables(rom: &[u8]) -> Option<(usize, usize, usize)> {
    let header = (gba_ptr(rom, 0x128), gba_ptr(rom, 0x130), gba_ptr(rom, 0x134));
    if let (Some(f), Some(p), Some(s)) = header {
        if pic_table_at(rom, f) && pal_table_at(rom, p, false) && pal_table_at(rom, s, true) {
            return Some((f, p, s));
        }
    }
    let scan = |test: &dyn Fn(usize) -> bool| (0..rom.len().saturating_sub(80)).step_by(4).find(|&o| test(o));
    let front = scan(&|o| u16le(rom, o + 6) == 0 && pic_table_at(rom, o))?;
    let pal = scan(&|o| pal_table_at(rom, o, false) && (1..8).all(|k| u16le(rom, o + 8 * k + 4) == k as u16))?;
    let shiny = scan(&|o| o != pal && pal_table_at(rom, o, true))?;
    Some((front, pal, shiny))
}

/// A 64×64 4bpp tiled picture with a 16-colour palette (colour 0 is see-through).
fn gba_image(pixels: &[u8], palette: &[u8]) -> Option<RgbaImage> {
    if pixels.len() < 0x800 || palette.len() < 32 {
        return None;
    }
    let colors: Vec<Rgba<u8>> = (0..16).map(|i| bgr555(u16le(palette, i * 2), i != 0)).collect();
    let mut img = RgbaImage::new(64, 64);
    for tile in 0..64 {
        let (tx, ty) = (tile % 8 * 8, tile / 8 * 8);
        for p in 0..64 {
            let b = pixels[tile * 32 + p / 2];
            let idx = if p % 2 == 0 { b & 15 } else { b >> 4 };
            img.put_pixel((tx + p % 8) as u32, (ty + p / 8) as u32, colors[idx as usize]);
        }
    }
    Some(img)
}

fn bgr555(c: u16, opaque: bool) -> Rgba<u8> {
    let f = |v: u16| ((v & 31) * 255 / 31) as u8;
    Rgba([f(c), f(c >> 5), f(c >> 10), if opaque { 255 } else { 0 }])
}

fn gba_sprites(rom: &[u8], wants: &[Want]) -> Vec<(Want, Option<RgbaImage>)> {
    let Some((front, pal, shiny)) = gba_tables(rom) else {
        return wants.iter().map(|w| (w.clone(), None)).collect();
    };
    // The game's own species numbers, matched to what each Pokémon needs.
    let t = crate::bank::gen3::CfruTables::from_rom(rom);
    let mut by_national = HashMap::new();
    let mut by_name = HashMap::new();
    // Hacks leave gaps in the table (unused slots); the end is a long run of them.
    let mut gap = 0;
    for sp in 1..1500u16 {
        if !pic_table_at_entry(rom, front, sp) {
            gap += 1;
            if gap > 64 {
                break;
            }
            continue;
        }
        gap = 0;
        match t.national(sp) {
            Some(n) => {
                by_national.entry(n).or_insert(sp);
            }
            None => {
                by_name.entry(ident(&t.species_name(sp))).or_insert(sp);
            }
        }
    }
    wants
        .iter()
        .map(|w| {
            let sp = match w.national {
                Some(n) => by_national.get(&n),
                None => by_name.get(&ident(&w.species)),
            };
            let img = sp.and_then(|&sp| {
                let pixels = lz77(rom, gba_ptr(rom, front + sp as usize * 8)?)?;
                let table = if w.shiny { shiny } else { pal };
                let palette = lz77(rom, gba_ptr(rom, table + sp as usize * 8)?)?;
                gba_image(&pixels, &palette)
            });
            (w.clone(), img)
        })
        .collect()
}

/// Does the picture table at `front` still have a valid entry for species `sp`?
fn pic_table_at_entry(rom: &[u8], front: usize, sp: u16) -> bool {
    let o = front + sp as usize * 8;
    u16le(rom, o + 4) == 0x800 && gba_ptr(rom, o).is_some()
}

// ---- Gen 4 DS ---------------------------------------------------------------

fn gen4_sprites(path: &Path, wants: &[Want]) -> Option<Vec<(Want, Option<RgbaImage>)>> {
    let mut nds = crate::romguide::Nds::open(path)?;
    // HeartGold / SoulSilver, Platinum, Diamond / Pearl.
    let archive = ["a/0/0/4", "poketool/pokegra/pl_pokegra.narc", "poketool/pokegra/pokegra.narc"]
        .iter()
        .find_map(|n| nds.file(n).and_then(|d| crate::romguide::narc(&d)))
        .filter(|m| m.len() >= 6 * 494)?;
    Some(
        wants
            .iter()
            .map(|w| {
                let img = w.national.filter(|&n| (1..=493).contains(&n)).and_then(|n| {
                    let base = n as usize * 6;
                    // Male front, or the female one for species that only have that.
                    let pic = [3, 2].iter().map(|k| &archive[base + k]).find(|d| d.len() > 0x30)?;
                    let pal = &archive[base + if w.shiny { 5 } else { 4 }];
                    gen4_image(pic, pal)
                });
                (w.clone(), img)
            })
            .collect(),
    )
}

/// Undoes the games' sprite scrambling: each 16-bit word is XORed with a running LCG,
/// seeded from the first word (Platinum, HeartGold / SoulSilver) or the last (Diamond /
/// Pearl). Both are tried; the one with see-through edges wins.
fn gen4_unscramble(data: &[u8]) -> Vec<u8> {
    let words: Vec<u16> = data.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let run = |from_end: bool| -> Vec<u8> {
        let mut w = words.clone();
        let order: Vec<usize> = if from_end { (0..w.len()).rev().collect() } else { (0..w.len()).collect() };
        let mut seed = order.first().map(|&i| w[i] as u32).unwrap_or(0);
        for i in order {
            w[i] ^= seed as u16;
            seed = seed.wrapping_mul(0x41C6_4E6D).wrapping_add(0x6073);
        }
        w.iter().flat_map(|v| v.to_le_bytes()).collect()
    };
    let (a, b) = (run(false), run(true));
    let blank = |d: &[u8]| d.iter().take(320).filter(|&&x| x == 0).count();
    if blank(&a) >= blank(&b) { a } else { b }
}

/// A 160×80 sprite sheet (two 80×80 frames side by side, 4bpp, not tiled): the first frame.
fn gen4_image(ncgr: &[u8], nclr: &[u8]) -> Option<RgbaImage> {
    let c = find_bytes(ncgr, b"RAHC")?;
    let (h, w) = (u16le(ncgr, c + 8) as usize * 8, u16le(ncgr, c + 10) as usize * 8);
    let len = u32le(ncgr, c + 0x18) as usize;
    let data = gen4_unscramble(ncgr.get(c + 0x20..c + 0x20 + len)?);
    let t = find_bytes(nclr, b"TTLP")?;
    let palette = nclr.get(t + 0x18..t + 0x18 + 32)?;
    let colors: Vec<Rgba<u8>> = (0..16).map(|i| bgr555(u16le(palette, i * 2), i != 0)).collect();
    let side = h.min(w).min(80);
    let mut img = RgbaImage::new(side as u32, side as u32);
    for y in 0..side {
        for x in 0..side {
            let p = y * w + x;
            let b = *data.get(p / 2)?;
            let idx = if p % 2 == 0 { b & 15 } else { b >> 4 };
            img.put_pixel(x as u32, y as u32, colors[idx as usize]);
        }
    }
    Some(img)
}

// ---- Gen 5 DS ---------------------------------------------------------------

/// Black / White / Black 2 / White 2 keep 20 files per species in a/0/0/4: 0 is the
/// still front picture (1 the female one, when it differs), 18 / 19 the normal / shiny
/// palettes. The rest are the pieces of the battle animation, not needed here.
fn gen5_sprites(path: &Path, wants: &[Want]) -> Option<Vec<(Want, Option<RgbaImage>)>> {
    let mut nds = crate::romguide::Nds::open(path)?;
    let archive = nds.file("a/0/0/4").and_then(|d| crate::romguide::narc(&d)).filter(|m| m.len() >= 20 * 650)?;
    Some(
        wants
            .iter()
            .map(|w| {
                let img = w.national.filter(|&n| (1..=649).contains(&n)).and_then(|n| {
                    let base = n as usize * 20;
                    let pic = [0, 1].iter().find_map(|k| uncompress(&archive[base + k]))?;
                    let pal = uncompress(&archive[base + if w.shiny { 19 } else { 18 }])?;
                    gen5_image(&pic, &pal)
                });
                (w.clone(), img)
            })
            .collect(),
    )
}

/// DS files are stored plain or LZ-compressed (types 0x10 and 0x11).
fn uncompress(d: &[u8]) -> Option<Vec<u8>> {
    match d.first()? {
        0x10 => lz77(d, 0),
        0x11 => lz11(d),
        _ if d.len() > 0x30 => Some(d.to_vec()),
        _ => None,
    }
}

/// DS LZ11 decompression (LZ77 with longer copies).
fn lz11(src: &[u8]) -> Option<Vec<u8>> {
    let n = u32le(src, 0) as usize >> 8;
    if n > 0x40000 {
        return None;
    }
    let mut out = Vec::with_capacity(n);
    let mut i = 4;
    while out.len() < n {
        let flags = *src.get(i)?;
        i += 1;
        for b in 0..8 {
            if out.len() >= n {
                break;
            }
            if flags & (0x80 >> b) == 0 {
                out.push(*src.get(i)?);
                i += 1;
                continue;
            }
            let at = |k: usize| src.get(i + k).map(|&v| v as usize);
            let a = at(0)?;
            let (len, back) = match a >> 4 {
                0 => {
                    let (b1, b2) = (at(1)?, at(2)?);
                    i += 3;
                    ((((a & 0xF) << 4) | (b1 >> 4)) + 0x11, (((b1 & 0xF) << 8) | b2) + 1)
                }
                1 => {
                    let (b1, b2, b3) = (at(1)?, at(2)?, at(3)?);
                    i += 4;
                    ((((a & 0xF) << 12) | (b1 << 4) | (b2 >> 4)) + 0x111, (((b2 & 0xF) << 8) | b3) + 1)
                }
                ind => {
                    let b1 = at(1)?;
                    i += 2;
                    (ind + 1, (((a & 0xF) << 8) | b1) + 1)
                }
            };
            if back > out.len() {
                return None;
            }
            for _ in 0..len {
                out.push(out[out.len() - back]);
            }
        }
    }
    out.truncate(n);
    Some(out)
}

/// A 96×96 picture in 8×8 tiles (4bpp, not scrambled) with a 16-colour palette.
fn gen5_image(ncgr: &[u8], nclr: &[u8]) -> Option<RgbaImage> {
    let c = find_bytes(ncgr, b"RAHC")?;
    let (th, tw) = (u16le(ncgr, c + 8) as usize, u16le(ncgr, c + 10) as usize);
    let len = u32le(ncgr, c + 0x18) as usize;
    let data = ncgr.get(c + 0x20..c + 0x20 + len)?;
    if th == 0 || tw == 0 || len < th * tw * 32 {
        return None;
    }
    let t = find_bytes(nclr, b"TTLP")?;
    let palette = nclr.get(t + 0x18..t + 0x18 + 32)?;
    let colors: Vec<Rgba<u8>> = (0..16).map(|i| bgr555(u16le(palette, i * 2), i != 0)).collect();
    // Where each stored tile goes. The 96×96 pictures are kept as the hardware sprites
    // that draw them: a 64×64 block, then 32×64 to its right, 64×32 below, and 32×32 in
    // the corner, each row by row. Other sizes are plain rows of tiles.
    let blocks: Vec<(usize, usize, usize, usize)> =
        if (tw, th) == (12, 12) { vec![(0, 0, 8, 8), (8, 0, 4, 8), (0, 8, 8, 4), (8, 8, 4, 4)] } else { vec![(0, 0, tw, th)] };
    let places: Vec<(usize, usize)> =
        blocks.iter().flat_map(|&(x0, y0, bw, bh)| (0..bw * bh).map(move |i| ((x0 + i % bw) * 8, (y0 + i / bw) * 8))).collect();
    let mut img = RgbaImage::new((tw * 8) as u32, (th * 8) as u32);
    for (tile, &(tx, ty)) in places.iter().enumerate() {
        for p in 0..64 {
            let b = data[tile * 32 + p / 2];
            let idx = if p % 2 == 0 { b & 15 } else { b >> 4 };
            img.put_pixel((tx + p % 8) as u32, (ty + p / 8) as u32, colors[idx as usize]);
        }
    }
    Some(img)
}

fn find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

// ---- Essentials ------------------------------------------------------------

/// Case-insensitive file lookup in a folder.
fn lookup(dir: &Path, name: &str) -> Option<PathBuf> {
    let want = name.to_lowercase();
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| p.file_name().is_some_and(|f| f.to_string_lossy().to_lowercase() == want))
}

/// The species' front sprite from an Essentials game's Graphics folder. Newer games keep
/// Graphics/Pokemon/Front/SPECIES.png (shinies in "Front shiny"); older ones
/// Graphics/Battlers/025.png and 025s.png; Rejuvenation a folder per species.
fn essentials_sprite(dir: &Path, w: &Want) -> Option<RgbaImage> {
    let g = dir.join("Graphics");
    let sym = match w.national {
        Some(29) => "NIDORANfE".to_string(),
        Some(32) => "NIDORANmA".to_string(),
        _ => ident(&w.species).to_uppercase(),
    };
    let mut tries: Vec<PathBuf> = Vec::new();
    let pk = g.join("Pokemon");
    let front = if w.shiny { lookup(&pk, "Front shiny") } else { lookup(&pk, "Front") };
    if let Some(f) = front {
        tries.extend(lookup(&f, &format!("{sym}.png")));
    }
    let bat = g.join("Battlers");
    if let Some(n) = w.national {
        let s = if w.shiny { "s" } else { "" };
        tries.extend(lookup(&bat, &format!("{n:03}{s}.png")));
        let sub = if w.shiny { "FrontShiny" } else { "Front" };
        if let Some(f) = lookup(&bat, sub) {
            tries.extend(lookup(&f, &format!("{n:03}.png")));
            tries.extend(lookup(&f, &format!("{sym}.png")));
        }
    }
    if let Some(f) = lookup(&bat, &ident(&w.species)) {
        tries.extend(lookup(&f, if w.shiny { "0s.png" } else { "0.png" }));
        if !w.shiny {
            tries.extend(lookup(&f, "000.png"));
        }
    }
    let img = tries.iter().find_map(|p| image::open(p).ok())?.to_rgba8();
    Some(first_frame(img))
}

/// Animated sprites are strips of (nearly) square frames; keep the first. A strip isn't
/// always an exact multiple of its height (Axon's 1227×76 is 16 frames of ~76.7), so
/// any strip whose length is within a pixel per frame of a whole number of squares
/// counts.
pub(crate) fn first_frame(img: RgbaImage) -> RgbaImage {
    let (w, h) = img.dimensions();
    let (long, short) = (w.max(h), w.min(h));
    if short == 0 {
        return img;
    }
    let frames = (long as f32 / short as f32).round() as u32;
    if frames < 2 || long.abs_diff(frames * short) > frames {
        return img;
    }
    let side = long / frames;
    if w > h {
        image::imageops::crop_imm(&img, 0, 0, side, h).to_image()
    } else {
        image::imageops::crop_imm(&img, 0, 0, w, side).to_image()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_frame_of_uneven_strips() {
        let dims = |w, h| first_frame(RgbaImage::new(w, h)).dimensions();
        assert_eq!(dims(1227, 76), (76, 76));
        assert_eq!(dims(4498, 90), (89, 90));
        assert_eq!(dims(192, 64), (64, 64));
        assert_eq!(dims(64, 128), (64, 64));
        // Not strips: left alone.
        assert_eq!(dims(96, 96), (96, 96));
        assert_eq!(dims(100, 70), (100, 70));
        assert_eq!(dims(300, 100 + 40), (300, 140));
    }

    #[test]
    fn lz11_literal_and_short_copy() {
        // "abcabcabc": 3 literals, then a copy of 6 from 3 back (short form: len-1 in the
        // top nibble).
        let data = [0x11, 9, 0, 0, 0b0001_0000, b'a', b'b', b'c', 0x50, 0x02];
        assert_eq!(lz11(&data).unwrap(), b"abcabcabc");
    }

    #[test]
    fn lz77_roundtrip_literal_and_copy() {
        // "abcabcabc": 3 literals, then a copy of 6 from 3 back.
        let data = [0x10, 9, 0, 0, 0b0001_0000, b'a', b'b', b'c', 0x30, 0x02];
        assert_eq!(lz77(&data, 0).unwrap(), b"abcabcabc");
    }
}

#[cfg(test)]
mod item_tests {
    /// Item names as games spell them find PokéSprite's icons. Needs PokéSprite imported;
    /// run with --ignored --nocapture.
    #[test]
    #[ignore]
    fn item_names() {
        let names = ["Oran Berry", "ORAN BERRY", "Poké Ball", "Master Ball", "Leftovers", "King's Rock", "Exp. Share", "BlackGlasses", "Black Glasses", "TwistedSpoon", "Charizardite X", "Fire Gem", "Flame Plate", "Lucky Egg", "Rare Candy", "Liberty Pass", "Secret Key", "Choice Scarf", "Life Orb", "Quick Claw", "Mystic Water", "Soothe Bell", "Amulet Coin", "SilverPowder", "Metal Coat"];
        let mut miss = Vec::new();
        for n in names {
            match super::item_icon(n) {
                Some(p) => println!("{n:16} {}", p.display()),
                None => miss.push(n),
            }
        }
        println!("missing: {miss:?}");
    }
}
