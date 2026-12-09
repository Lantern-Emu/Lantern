//! Pokémon sprites for the Bank, read from the player's own games when the Bank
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
    /// Female: PokéSprite's female icon where the species looks different (games'
    /// sprites are read for the usual one).
    pub female: bool,
    /// The generation whose form numbering `form` uses (0: the newest); see `gen_of`.
    pub gen: u8,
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

fn cached(title: &str, w: &Want) -> PathBuf {
    game_dir(title).join(format!("{}.png", w.key()))
}

/// Drops a game's cached sprites once per `mark`, to be read again: Essentials sprites
/// cached before battlers followed the game's own numbering ("pbs-numbers": wrong past
/// #905 in Pokémon Z, Axon…) or before sheets were cut to their front ("sheet-quarters":
/// Rejuvenation's showed all four views).
fn forget_cached(title: &str, mark: &str) {
    let mark = game_dir(title).join(mark);
    if mark.exists() {
        return;
    }
    // Pictures and missing marks have an extension; the other marks don't, and stay.
    for e in std::fs::read_dir(game_dir(title)).into_iter().flatten().flatten() {
        if e.path().extension().is_some() {
            let _ = std::fs::remove_file(e.path());
        }
    }
    let _ = std::fs::create_dir_all(game_dir(title));
    let _ = std::fs::write(mark, b"");
}

/// Forgets, once per `mark`, which sprites a game turned out not to have, so a reader
/// that now finds more (Gen 5 hacks' added species) looks again.
fn retry_missing(title: &str, mark: &str) {
    let mark = game_dir(title).join(mark);
    if mark.exists() {
        return;
    }
    for e in std::fs::read_dir(game_dir(title)).into_iter().flatten().flatten() {
        if e.path().extension().is_some_and(|x| x == "none") {
            let _ = std::fs::remove_file(e.path());
        }
    }
    let _ = std::fs::create_dir_all(game_dir(title));
    let _ = std::fs::write(mark, b"");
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
/// the ROM isn't opened again on every sprite lookup. A hack with a code of its own
/// (Boundless Black 2's IMW) gets its base game's when its files are laid out like a
/// Gen 5 game's: Black 2's (IRE) when its species names include Black 2's Pokéstar
/// props, else Black's (IRB).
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
        const KNOWN: [&[u8; 3]; 9] = [b"ADA", b"APA", b"CPU", b"IPK", b"IPG", b"IRB", b"IRA", b"IRE", b"IRD"];
        if KNOWN.contains(&&code) {
            return Some(code);
        }
        let mut nds = crate::romguide::Nds::open(path)?;
        let gen5 = nds.file("a/0/0/4").and_then(|d| crate::romguide::narc(&d)).is_some_and(|m| m.len() >= 14285);
        let names = if gen5 { crate::dexdata::gen5_species_names(&mut nds) } else { Vec::new() };
        if names.is_empty() {
            return Some(code);
        }
        Some(if names.iter().any(|n| n == "Brycen-Man") { *b"IRE" } else { *b"IRB" })
    };
    let code = read();
    CODES.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(path.to_path_buf(), (mtime, len, code));
    code
}

/// Highest National Dex number a source's game could have a sprite for. Gen 5 hacks add
/// species past #649 (Boundless Black 2 to #1025).
fn reach(s: &Source, official: bool) -> u16 {
    match s {
        Source::Gba(_) => 386,
        Source::Gen4(_) => 493,
        Source::Gen5(_) if official => 649,
        Source::Gen5(_) | Source::Essentials(_) => 1025,
    }
}

/// The sprite to show for a Pokémon from `title`, best first: PokéSprite's gen 8 icon
/// (one canvas, so every species keeps its size relative to the others); the game's own
/// sprite; another game's copy (official games first); PKHeX's icon only when none of
/// those has the species. None until the scan has made one.
pub fn find(lib: &Library, title: &str, w: &Want) -> Option<PathBuf> {
    remembered(lib, title, w, false)
}

/// The same for the main Dex: the downloaded icon, else a sprite from `title` or
/// another game only when the main Dex may draw on it (official games and those
/// that agree with the official facts; see dexdata::agrees). None otherwise.
pub fn find_official(lib: &Library, title: &str, w: &Want) -> Option<PathBuf> {
    remembered(lib, title, w, true)
}

/// What a sprite `find` returned is, for the detail panels: "PokéSprite box icon,
/// shiny", "Read from FireRed", "Borrowed from Platinum"… `title` is the game the
/// Pokémon was asked for ("" for none).
pub fn source_label(lib: &Library, title: &str, path: &Path) -> String {
    let sprites = data_dir().join("sprites");
    let icon = if path.starts_with(gen8_dir()) {
        Some("PokéSprite box icon")
    } else if path.starts_with(pkhex_dir()) {
        Some("PKHeX box icon")
    } else if path.starts_with(sprites.join("~pkhex-fit-v1")) {
        Some("PKHeX box icon, resized to PokéSprite's scale")
    } else {
        None
    };
    if let Some(icon) = icon {
        let parts: Vec<String> = path.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
        let stem = path.file_stem().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
        let mut tags = Vec::new();
        if parts.iter().any(|p| p == "shiny") || stem.split('~').next().is_some_and(|s| s.starts_with("a_") && s.ends_with('s')) {
            tags.push("shiny");
        }
        if parts.iter().any(|p| p == "female") || stem.split('~').next().is_some_and(|s| s.starts_with("a_") && s.trim_end_matches('s').ends_with('f')) {
            tags.push("female");
        }
        if stem.split('~').next().is_some_and(|s| s.contains('-')) {
            tags.push("form");
        }
        return if tags.is_empty() { icon.into() } else { format!("{icon} · {}", tags.join(", ")) };
    }
    let scaled_dir = sprites.join("~icon-scale-v1");
    let scaled = path.starts_with(&scaled_dir);
    let home = if scaled { scaled_dir } else { sprites };
    let dir = path.parent().filter(|d| d.parent() == Some(home.as_path())).and_then(|d| d.file_name()).map(|d| d.to_string_lossy().into_owned());
    let Some(d) = dir else { return "Imported picture".into() };
    let game = lib.games.iter().find(|g| ident(&g.title) == d).map(|g| g.title.clone()).unwrap_or(d.clone());
    let stem = path.file_stem().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    let mut tags = String::new();
    if stem.contains("-shiny") {
        tags += ", shiny";
    }
    if stem.contains("-form") {
        tags += ", form";
    }
    if scaled {
        tags += ", resized to the icons' scale";
    }
    if ident(title) == d {
        format!("Read from {game}{tags}")
    } else if title.is_empty() {
        format!("From {game}{tags}")
    } else {
        format!("Borrowed from {game}{tags} ({title} has none)")
    }
}

fn remembered(lib: &Library, title: &str, w: &Want, official_only: bool) -> Option<PathBuf> {
    // Screens ask for every visible sprite each frame; the answer is remembered for a
    // moment so that isn't several file checks per sprite per frame. Short enough that a
    // sprite decoded in the background shows up almost at once.
    let key = (format!("{}{title}", if official_only { "\u{1}" } else { "" }), w.clone());
    if let Some((at, p)) = FOUND.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).get(&key) {
        if at.elapsed().as_millis() < 1500 {
            return p.clone();
        }
    }
    let p = find_now(lib, title, w, official_only);
    let mut c = FOUND.lock().unwrap_or_else(|e| e.into_inner());
    let c = c.get_or_insert_with(HashMap::new);
    if c.len() > 20_000 {
        c.clear();
    }
    c.insert(key, (std::time::Instant::now(), p.clone()));
    p
}

type Found = HashMap<(String, Want), (std::time::Instant, Option<PathBuf>)>;
static FOUND: Mutex<Option<Found>> = Mutex::new(None);

/// Forgets remembered answers (new icons were downloaded or imported).
pub fn forget() {
    *FOUND.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// In order: PokéSprite's icon, the game's own sprite, another game's copy, PKHeX's icon.
fn find_now(lib: &Library, title: &str, w: &Want, official_only: bool) -> Option<PathBuf> {
    if let Some(p) = icon(w) {
        return Some(p);
    }
    let base = Want { form: 0, female: false, gen: 0, ..w.clone() };
    let own = cached(title, &base);
    if own.exists() && (!official_only || crate::dexdata::agrees(lib, title)) {
        return Some(icon_scale(own));
    }
    w.national?;
    match fallbacks(lib, title, official_only).into_iter().map(|t| cached(&t, &base)).find(|p| p.exists()) {
        Some(p) => Some(icon_scale(p)),
        None => pkhex_icon(w),
    }
}

/// A game's sprite at the downloaded icons' scale, when they're in use: battle sprites
/// fill their canvas where PokéSprite's icons keep species to one scale, so a hack's own
/// Pokémon would stand twice the size of the icons beside them. Each is redrawn (once,
/// into the sprite cache) by how much smaller PokéSprite draws the official species that
/// game has (`game_scale`), on the icons' canvas and ground line.
fn icon_scale(sprite: PathBuf) -> PathBuf {
    if !pokesprite_first() {
        return sprite;
    }
    let (Some(dir), Some(name)) = (sprite.parent(), sprite.file_name()) else { return sprite };
    let out = data_dir().join("sprites").join("~icon-scale-v1").join(dir.file_name().unwrap_or_default()).join(name);
    let newer = |a: &Path, b: &Path| std::fs::metadata(a).and_then(|m| m.modified()).ok() >= std::fs::metadata(b).and_then(|m| m.modified()).ok();
    if out.exists() && newer(&out, &sprite) {
        return out;
    }
    let Some(art) = image::open(&sprite).ok().map(|i| first_frame(i.to_rgba8())) else { return sprite };
    let Some(a) = content(&art) else { return sprite };
    let (aw, ah) = ((a.2 - a.0) as f32, (a.3 - a.1) as f32);
    let scale = game_scale(dir).min(64.0 / aw).min(54.0 / ah);
    redraw(&art, a, scale, 34.0, 54.0, &out).unwrap_or(sprite)
}

/// PokéSprite's content height over the game's, the median over (up to 40 of) the
/// official species a game's sprite folder has; 0.5 (a typical battle sprite) without.
fn game_scale(dir: &Path) -> f32 {
    static M: Mutex<Option<HashMap<PathBuf, f32>>> = Mutex::new(None);
    if let Some(&k) = M.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).get(dir) {
        return k;
    }
    let dex = crate::bank::dex::dex();
    let mut ratios: Vec<f32> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let n: u16 = name.strip_suffix(".png").filter(|s| s.len() == 4)?.parse().ok()?;
            let slug = dex.species.get(&n).map(|s| s.slug.clone()).filter(|s| !s.is_empty())?;
            let ic = gen8_dir().join("regular").join(format!("{slug}.png"));
            let a = content(&image::open(&ic).ok()?.to_rgba8())?;
            let b = content(&first_frame(image::open(e.path()).ok()?.to_rgba8()))?;
            Some((a.3 - a.1) as f32 / (b.3 - b.1).max(1) as f32)
        })
        .take(40)
        .collect();
    ratios.sort_by(|a, b| a.total_cmp(b));
    let k = ratios.get(ratios.len() / 2).copied().unwrap_or(0.5);
    M.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(dir.to_path_buf(), k);
    k
}

/// The box around a picture's visible pixels: (x0, y0, x1, y1).
fn content(img: &RgbaImage) -> Option<(u32, u32, u32, u32)> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, p) in img.enumerate_pixels() {
        if p[3] > 0 {
            (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
        }
    }
    (x1 > x0).then_some((x0, y0, x1, y1))
}

/// Draws `art`'s content (box `a`) `scale` times its size on PokéSprite's 68×56 canvas,
/// centred on `cx`, standing on `ground`. Drawn at twice the size to keep detail
/// (sprite_texture scales by canvas height); saved to `out`.
fn redraw(art: &RgbaImage, a: (u32, u32, u32, u32), scale: f32, cx: f32, ground: f32, out: &Path) -> Option<PathBuf> {
    const M: u32 = 2;
    let (aw, ah) = ((a.2 - a.0) as f32, (a.3 - a.1) as f32);
    let crop = image::imageops::crop_imm(art, a.0, a.1, a.2 - a.0, a.3 - a.1).to_image();
    let (nw, nh) = (((aw * scale * M as f32).round() as u32).max(1), ((ah * scale * M as f32).round() as u32).max(1));
    let small = image::imageops::resize(&crop, nw, nh, image::imageops::FilterType::Lanczos3);
    let mut canvas = RgbaImage::new(68 * M, 56 * M);
    let x = (cx * M as f32 - nw as f32 / 2.0).round() as i64;
    let y = (ground * M as f32).round() as i64 - nh as i64;
    image::imageops::overlay(&mut canvas, &small, x, y);
    std::fs::create_dir_all(out.parent()?).ok()?;
    canvas.save(out).ok()?;
    Some(out.to_path_buf())
}

// ---- Downloaded icons (PokéSprite and PKHeX; see spritefetch.rs) ------------

fn pokesprite_dir() -> PathBuf {
    crate::spritefetch::root()
}

/// PokéSprite's gen 8 icons: gen8/regular/<name>.png, gen8/shiny/…, female ones in
/// …/female/.
fn gen8_dir() -> PathBuf {
    pokesprite_dir().join("gen8")
}

/// PKHeX's icons for what PokéSprite lacks: pkhex/regular/a_<n>[-<form>].png and
/// pkhex/shiny/a_<n>[-<form>]s.png.
fn pkhex_dir() -> PathBuf {
    pokesprite_dir().join("pkhex")
}

/// Are the downloaded (or imported) icons here, so they're used for every Pokémon?
pub fn pokesprite_first() -> bool {
    gen8_dir().join("regular").is_dir() || pkhex_dir().join("regular").is_dir()
}

/// Which PokéSprite icon each species' form shows (data/sprite_forms.tsv, from PKHeX's
/// form numbering): (national, generation or 0 for any, form) -> file name.
fn form_table() -> &'static HashMap<(u16, u8, u8), &'static str> {
    static T: std::sync::OnceLock<HashMap<(u16, u8, u8), &'static str>> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        include_str!("../data/sprite_forms.tsv")
            .lines()
            .filter(|l| !l.starts_with('#'))
            .filter_map(|l| {
                let f: Vec<&str> = l.split('\t').collect();
                let [n, g, k, file] = f.as_slice() else { return None };
                let g = if *g == "*" { 0 } else { g.parse().ok()? };
                Some(((n.parse().ok()?, g, k.parse().ok()?), *file))
            })
            .collect()
    })
}

/// The generation whose form numbering a save format uses (0: the newest).
pub fn gen_of(format: &str) -> u8 {
    match format {
        "pk3" | "pk3x" | "cfru" => 3,
        "pk4" => 4,
        "pk5" => 5,
        "pk6" => 6,
        "pk7" => 7,
        _ => 0,
    }
}

/// PokéSprite's file name for a species' form, as PKHeX picks it: the generation's own
/// meaning of the form number first (Gen 6 cosplay Pikachu, Gen 4 Arceus, Gen 7 totems),
/// then the newest games'. None: no picture of that form (the species' usual one is used).
fn form_file(national: u16, form: u8, gen: u8) -> Option<&'static str> {
    let t = form_table();
    let form = match national {
        // Gen 3 Deoxys: the form comes from the game, not the save (not known here).
        386 if gen == 3 => 0,
        _ => form,
    };
    t.get(&(national, gen, form)).or_else(|| t.get(&(national, 0, form))).copied()
}

/// PokéSprite's icon for a Pokémon, chosen the way PKHeX does: its form's icon (female
/// one where the species looks different), else PKHeX's icon of that form when
/// PokéSprite lacks it (games only give usual forms, so it's the only right picture);
/// a shiny one if there is one, else the usual colours; else the species' usual form.
/// Species without a number are tried by name. PKHeX's icon of a usual form isn't
/// tried here: it comes last, after the games' own sprites (`pkhex_icon`). A PKHeX
/// icon comes back fitted to PokéSprite's footprint (see `fitted`).
pub fn icon(w: &Want) -> Option<PathBuf> {
    let p = icon_from(w)?;
    if !p.starts_with(pkhex_dir()) {
        return Some(p);
    }
    // PokéSprite's usual-form icon of the species, when it has one, to match in size.
    let like = w.national.and_then(|_| icon_from(&Want { form: 0, female: false, ..w.clone() })).filter(|q| !q.starts_with(pkhex_dir()));
    Some(fitted(&p, like.as_deref()).unwrap_or(p))
}

/// PKHeX's artwork fills its 68×56 canvas whatever the species (Caterpie as tall as
/// Steelix), where PokéSprite's icons share one scale. So each PKHeX icon is redrawn to
/// the footprint of PokéSprite's icon of the same Pokémon (`like`): as large as fits in
/// it, centred on it, on the same ground line. Without one (#906 on) it's scaled by the
/// two sets' usual ratio. Drawn on a canvas twice the size to keep the artwork's detail
/// (sprite_texture scales by canvas height), once, into the sprite cache.
fn fitted(pk: &Path, like: Option<&Path>) -> Option<PathBuf> {
    const TYPICAL: f32 = 0.6; // median PokéSprite ÷ PKHeX content height, #1–905
    let stem = pk.file_stem()?.to_string_lossy();
    let name = match like.and_then(|l| l.file_stem()) {
        Some(l) => format!("{stem}~{}.png", l.to_string_lossy()),
        None => format!("{stem}.png"),
    };
    let out = data_dir().join("sprites").join("~pkhex-fit-v1").join(name);
    if out.exists() {
        return Some(out);
    }
    let art = image::open(pk).ok()?.to_rgba8();
    let a = content(&art)?;
    let (aw, ah) = ((a.2 - a.0) as f32, (a.3 - a.1) as f32);
    let (scale, cx, ground) = match like.and_then(|l| image::open(l).ok()).and_then(|i| content(&i.to_rgba8())) {
        Some(p) => (((p.2 - p.0) as f32 / aw).min((p.3 - p.1) as f32 / ah), (p.0 + p.2) as f32 / 2.0, p.3 as f32),
        None => (TYPICAL, 34.0, a.3 as f32),
    };
    redraw(&art, a, scale, cx, ground, &out)
}

fn icon_from(w: &Want) -> Option<PathBuf> {
    // A hack's regional form Lantern knows only as "Zorua (regional form)": the species'
    // regional icon when it has just one (Hisuian Zorua), else its usual one.
    if w.national.is_none() {
        if let Some(base) = w.species.strip_suffix(" (regional form)").and_then(|b| crate::bank::dex::dex().national_from_ident(b)) {
            let regional: Vec<u8> = form_table()
                .iter()
                .filter(|((n, g, _), f)| *n == base && *g == 0 && ["-alola", "-galar", "-hisui", "-paldea"].iter().any(|r| f.ends_with(r)))
                .map(|((_, _, k), _)| *k)
                .collect();
            let form = if regional.len() == 1 { regional[0] } else { 0 };
            return icon(&Want { national: Some(base), form, gen: 0, ..w.clone() });
        }
    }
    let slug = match w.national {
        Some(n) => crate::bank::dex::dex().species.get(&n).map(|s| s.slug.clone()).unwrap_or_default(),
        None => w.species.trim().to_lowercase().replace(['.', '\'', '’', ':'], "").replace(' ', "-").replace('♀', "-f").replace('♂', "-m"),
    };
    let file = w.national.and_then(|n| form_file(n, w.form, w.gen));
    let mut tries: Vec<PathBuf> = Vec::new();
    for shiny in if w.shiny { vec![true, false] } else { vec![false] } {
        let kind = if shiny { "shiny" } else { "regular" };
        let dir = gen8_dir().join(kind);
        let pk = |form: u8, fem: bool| {
            let n = w.national.unwrap_or(0);
            let f = if form > 0 { format!("-{form}") } else { String::new() };
            pkhex_dir().join(kind).join(format!("a_{n}{f}{}{}.png", if fem { "f" } else { "" }, if shiny { "s" } else { "" }))
        };
        match file {
            Some(f) => {
                if let Some(rest) = f.strip_prefix("female/") {
                    tries.push(dir.join("female").join(format!("{rest}.png")));
                } else {
                    if w.female {
                        tries.push(dir.join("female").join(format!("{f}.png")));
                    }
                    tries.push(dir.join(format!("{f}.png")));
                }
            }
            None if w.form > 0 && w.national.is_some() => {
                tries.push(pk(w.form, w.female));
                tries.push(pk(w.form, false));
            }
            None => {}
        }
        if !slug.is_empty() {
            if w.female {
                tries.push(dir.join("female").join(format!("{slug}.png")));
            }
            tries.push(dir.join(format!("{slug}.png")));
        }
    }
    tries.into_iter().find(|p| p.exists())
}

/// PKHeX's icon of a species' usual form (the shiny one if it has one), fitted to
/// PokéSprite's scale: the last resort, after PokéSprite and every game's own sprite.
pub fn pkhex_icon(w: &Want) -> Option<PathBuf> {
    let n = w.national?;
    let shinies = if w.shiny { vec![true, false] } else { vec![false] };
    let p = shinies.into_iter().flat_map(|shiny| {
        let kind = if shiny { "shiny" } else { "regular" };
        let s = if shiny { "s" } else { "" };
        let fem = w.female.then(|| pkhex_dir().join(kind).join(format!("a_{n}f{s}.png")));
        fem.into_iter().chain(std::iter::once(pkhex_dir().join(kind).join(format!("a_{n}{s}.png"))))
    }).find(|p| p.exists())?;
    Some(fitted(&p, None).unwrap_or(p))
}

/// PokéSprite's gen 8 icon for a species' usual form (the library's decorations).
pub fn gen8_icon(national: Option<u16>, name: &str, form: u8, shiny: bool) -> Option<PathBuf> {
    icon(&Want { national, species: name.to_string(), shiny, form, female: false, gen: 0 })
}

/// A species' megas and regional forms, as PKHeX numbers its forms: (form, label), e.g.
/// (1, "Mega X"), (1, "Alolan"), (3, "Galarian Zen"). From the built-in form table, so
/// they're known whether or not PokéSprite's pictures are there.
pub fn official_forms(national: u16) -> Vec<(u8, String)> {
    let Some(slug) = crate::bank::dex::dex().species.get(&national).map(|s| s.slug.clone()) else { return Vec::new() };
    if slug.is_empty() {
        return Vec::new();
    }
    let mut v: Vec<(u8, String)> = form_table()
        .iter()
        .filter(|((n, g, form), _)| *n == national && *g == 0 && *form > 0)
        .filter_map(|(&(_, _, form), file)| {
            let parts: Vec<&str> = file.strip_prefix(&slug)?.strip_prefix('-')?.split('-').collect();
            let first = match parts[0] {
                "mega" => "Mega",
                "alola" => "Alolan",
                "galar" => "Galarian",
                "hisui" => "Hisuian",
                "paldea" => "Paldean",
                _ => return None,
            };
            // Not separate forms: Hisui's noble (alpha) pictures, Pikachu's caps.
            if parts[1..].iter().any(|p| ["noble", "cap"].contains(p)) {
                return None;
            }
            let rest = parts[1..].iter().map(|p| if p.len() == 1 { p.to_uppercase() } else { p[..1].to_uppercase() + &p[1..] });
            Some((form, std::iter::once(first.to_string()).chain(rest).collect::<Vec<_>>().join(" ")))
        })
        .collect();
    v.sort();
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

/// Imports the player's PokéSprite zip: its gen 8 Pokémon icons (every species and form,
/// usual, shiny and female) and item icons. Only files whose SHA-256 is on Lantern's list
/// (data/sprite_manifest.tsv) are kept, saved where the download would put them, so
/// nothing in the zip decides where a file goes and a changed file is never used.
/// PKHeX's icons for #906 on aren't in the zip: Settings → Bank pictures fetches them.
pub fn import_pokesprite(zip: &Path) -> Result<String, String> {
    let f = std::fs::File::open(zip).map_err(|e| format!("couldn't open {}: {e}", zip.display()))?;
    let mut z = zip::ZipArchive::new(f).map_err(|e| format!("not a zip file: {e}"))?;
    let (mut pokemon, mut items, mut changed) = (0, 0, 0);
    for i in 0..z.len() {
        let Ok(mut e) = z.by_index(i) else { continue };
        let Some(entry) = crate::spritefetch::entry_for_zip_path(e.name()) else { continue };
        if e.size() > 512 * 1024 {
            changed += 1;
            continue;
        }
        let mut b = Vec::new();
        if std::io::Read::read_to_end(&mut e, &mut b).is_err() {
            changed += 1;
            continue;
        }
        match crate::spritefetch::import_checked(entry, &b)? {
            true if entry.local.starts_with("items/") => items += 1,
            true => pokemon += 1,
            false => changed += 1,
        }
    }
    if pokemon == 0 {
        return Err("no Pokémon icons found in this zip (expected PokéSprite's pokemon-gen8 folder)".into());
    }
    let missing = crate::spritefetch::finish_import();
    // Keep the zip itself in ~/Games/Lantern/Imports, so clearing Downloads doesn't lose it and
    // it can be imported again later.
    let keep = crate::addgame::games_dir().join("Imports/PokéSprite");
    if !zip.starts_with(&keep) {
        if let Some(name) = zip.file_name() {
            let _ = std::fs::create_dir_all(&keep);
            let _ = std::fs::copy(zip, keep.join(name));
        }
    }
    let mut msg = format!("✓ PokéSprite: {pokemon} Pokémon and {items} item icons imported, each checked against Lantern's list");
    if changed > 0 {
        msg += &format!("; {changed} skipped (not the files Lantern expects)");
    }
    if missing > 0 {
        msg += &format!("; {missing} more (#906 on, from PKHeX) come with Settings → Bank pictures");
    }
    Ok(msg)
}

/// Other games to borrow a species' sprite from, best first: official DS, official GBA,
/// then the rest.
/// Other games to borrow a species' sprite from, best first; with `official_only`, only
/// those the main Dex may draw on.
fn fallbacks(lib: &Library, title: &str, official_only: bool) -> Vec<String> {
    let mut v: Vec<(u8, String)> = lib
        .games
        .iter()
        .filter(|g| g.title != title && (!official_only || crate::dexdata::agrees(lib, &g.title)))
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

/// For the Dex: decodes, in the background, a sprite of every real species (from
/// the best of the player's games that has it), after any run already going.
pub fn warm_dex(lib: &Library) {
    let lib = lib.clone();
    std::thread::spawn(move || {
        // Which games agree with the official facts (and so may lend sprites) is known
        // once their Dexes are read.
        while RUNNING.load(Ordering::SeqCst) || crate::dexdata::reading() {
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        // Usual colours first, then shiny ones.
        for shiny in [false, true] {
            while RUNNING.load(Ordering::SeqCst) {
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
            let wants = (1..=crate::bank_ui::DEX_MAX).map(|n| (String::new(), Want { national: Some(n), species: String::new(), shiny, form: 0, female: false, gen: 0 })).collect();
            if let Some(h) = warm_from(&lib, wants, true) {
                let _ = h.join();
            }
        }
    });
}

/// Decodes these sprites in the background once any run already going has finished
/// (for a ROM hack's or fan game's own Dex).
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
        .flat_map(|r| r.mons.iter().map(|m| (r.title.clone(), Want { national: m.national, species: m.species.clone(), shiny: m.shiny, form: m.form, female: m.female, gen: crate::sprites::gen_of(&m.format) })))
        .collect();
    warm_wants(lib, wants)
}

/// Decodes, in the background, the sprites for these (game title, species) pairs that
/// aren't cached yet: from that game when it has sprites, plus a borrowed copy from the
/// best other game. Used by the Bank scan and by a game's gift list, so any game added
/// later is covered the first time either screen shows it. Does nothing while an
/// earlier run is still going.
pub fn warm_wants(lib: &Library, wants: Vec<(String, Want)>) -> Option<std::thread::JoinHandle<()>> {
    warm_from(lib, wants, false)
}

/// warm_wants; with `official_only`, borrowed copies come only from games the main
/// Dex may draw on.
fn warm_from(lib: &Library, wants: Vec<(String, Want)>, official_only: bool) -> Option<std::thread::JoinHandle<()>> {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return None;
    }
    let _s = crate::diag::step("planning sprite decoding");
    // (game title, sprites it should provide)
    let mut jobs: HashMap<String, HashSet<Want>> = HashMap::new();
    let icons_first = pokesprite_first();
    for (title, w) in wants {
        let w = Want { form: 0, female: false, gen: 0, ..w };
        // PokéSprite's icon is used first: no need to decode the game's.
        if icons_first && gen8_icon(w.national, &w.species, 0, w.shiny).is_some() {
            continue;
        }
        if lib.games.iter().any(|g| g.title == title && source(g).is_some()) {
            jobs.entry(title.clone()).or_default().insert(w.clone());
        }
        // Borrowed copies: the best other game that can have this species.
        if let Some(n) = w.national {
            if let Some(t) = fallbacks(lib, &title, official_only).into_iter().find(|t| {
                lib.games.iter().find(|g| &g.title == t).is_some_and(|g| source(g).is_some_and(|s| reach(&s, crate::game_kind(g) == "official") >= n))
            }) {
                jobs.entry(t).or_default().insert(w);
            }
        }
    }
    let games: Vec<Game> = lib.games.clone();
    Some(std::thread::spawn(move || {
        for (title, wants) in jobs {
            match games.iter().find(|g| g.title == title).and_then(source) {
                Some(Source::Essentials(_)) => {
                    forget_cached(&title, "pbs-numbers");
                    forget_cached(&title, "sheet-quarters");
                }
                Some(Source::Gen5(_)) => retry_missing(&title, "gen5-added-species"),
                _ => {}
            }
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
                Source::Essentials(d) => {
                    let nums = crate::bank::essentials::species_numbers(d);
                    Some(todo.iter().map(|w| (w.clone(), essentials_sprite(d, nums.as_ref(), w))).collect())
                }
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
            let w = Want { national: m.national, species: m.species.clone(), shiny: m.shiny, form: m.form, female: m.female, gen: crate::sprites::gen_of(&m.format) };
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
/// Black / White (2) and their hacks: 20 files per species in a/0/0/4 (front picture
/// first, palettes 18 and 19), in the game's own species order. Hacks that add species
/// (Boundless Black 2) put theirs after the base game's archive, one entry for each
/// species past the base game's species table, in that order; which species each is
/// comes from the ROM's name table.
fn gen5_sprites(path: &Path, wants: &[Want]) -> Option<Vec<(Want, Option<RgbaImage>)>> {
    // (files in the base game's archive, entries in its species table)
    let base_game = match nds_code(path).as_ref().map(|c| &c[..]) {
        Some(b"IRB" | b"IRA") => Some((14285, 669)),
        Some(b"IRE" | b"IRD") => Some((15065, 710)),
        _ => None,
    };
    let mut nds = crate::romguide::Nds::open(path)?;
    let archive = nds.file("a/0/0/4").and_then(|d| crate::romguide::narc(&d)).filter(|m| m.len() >= 20 * 650)?;
    // The game's species index of each National Dex number (first one wins), and of
    // its own species by name.
    let dex = crate::bank::dex::dex();
    let (mut by_national, mut by_name) = (HashMap::new(), HashMap::new());
    for (i, n) in crate::dexdata::gen5_species_names(&mut nds).iter().enumerate().skip(1) {
        if !n.chars().any(char::is_alphabetic) {
            continue;
        }
        match dex.official(n) {
            Some(k) => {
                by_national.entry(k).or_insert(i);
            }
            None => {
                by_name.entry(ident(n)).or_insert(i);
            }
        }
    }
    let entry = |i: usize| -> Option<usize> {
        match base_game {
            _ if i < 650 => Some(i * 20),
            Some((files, species)) if i >= species && archive.len() > files => Some(files + 20 * (i - species)),
            _ => None,
        }
    };
    Some(
        wants
            .iter()
            .map(|w| {
                let i = match w.national {
                    Some(n) => by_national.get(&n).copied().or_else(|| (1..=649).contains(&n).then_some(n as usize)),
                    None => by_name.get(&ident(&w.species)).copied(),
                };
                let img = i.and_then(entry).and_then(|base| {
                    let pic = [0, 1].iter().find_map(|k| archive.get(base + k).and_then(|d| uncompress(d)))?;
                    let pal = uncompress(archive.get(base + if w.shiny { 19 } else { 18 })?)?;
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
/// Graphics/Battlers/025.png and 025s.png, numbered as the game's PBS numbers them
/// (`nums`; the National Dex without one); Rejuvenation a folder per species. Form n
/// (`w.form`) is SPECIES_n.png, 025_n.png, 025s_n.png, or n.png in the species' folder.
fn essentials_sprite(dir: &Path, nums: Option<&HashMap<String, u16>>, w: &Want) -> Option<RgbaImage> {
    let g = dir.join("Graphics");
    let sym = match w.national {
        Some(29) => "NIDORANfE".to_string(),
        Some(32) => "NIDORANmA".to_string(),
        _ => ident(&w.species).to_uppercase(),
    };
    let f = if w.form > 0 { format!("_{}", w.form) } else { String::new() };
    let mut tries: Vec<PathBuf> = Vec::new();
    let pk = g.join("Pokemon");
    let front = if w.shiny { lookup(&pk, "Front shiny") } else { lookup(&pk, "Front") };
    if let Some(d) = front {
        tries.extend(lookup(&d, &format!("{sym}{f}.png")));
    }
    let bat = g.join("Battlers");
    let own = match nums {
        Some(m) => m.get(&ident(&sym)).copied(),
        None => w.national,
    };
    if let Some(n) = own {
        let s = if w.shiny { "s" } else { "" };
        tries.extend(lookup(&bat, &format!("{n:03}{s}{f}.png")));
        let sub = if w.shiny { "FrontShiny" } else { "Front" };
        if let Some(d) = lookup(&bat, sub) {
            tries.extend(lookup(&d, &format!("{n:03}{f}.png")));
            tries.extend(lookup(&d, &format!("{sym}{f}.png")));
        }
    }
    let mut sheet = None;
    if let Some(d) = lookup(&bat, &ident(&w.species)) {
        if w.shiny {
            tries.extend(lookup(&d, &format!("{}s.png", w.form)));
        }
        sheet = lookup(&d, &format!("{}.png", w.form)).or_else(|| lookup(&d, &format!("{:03}.png", w.form)));
    }
    if let Some(img) = tries.iter().find_map(|p| image::open(p).ok()) {
        return Some(first_frame(img.to_rgba8()));
    }
    // Rejuvenation keeps one 2×2 sheet per form: front and shiny front on top, their
    // backs below.
    let img = image::open(sheet?).ok()?.to_rgba8();
    Some(sheet_quarter(img, w.shiny))
}

/// A fan game's own picture of form `w.form` (an Essentials game's battler), decoded
/// once into the sprite cache.
pub fn game_form_picture(lib: &Library, title: &str, w: &Want) -> Option<PathBuf> {
    let base = Want { female: false, gen: 0, ..w.clone() };
    let path = game_dir(title).join(format!("{}-form{}.png", base.key(), w.form));
    let none = path.with_extension("none");
    if path.exists() {
        return Some(icon_scale(path));
    }
    if none.exists() {
        return None;
    }
    let Some(Source::Essentials(d)) = lib.games.iter().find(|g| g.title == title).and_then(source) else { return None };
    let nums = crate::bank::essentials::species_numbers(&d);
    let _ = std::fs::create_dir_all(game_dir(title));
    match essentials_sprite(&d, nums.as_ref(), &base) {
        Some(img) => img.save(&path).ok().map(|_| icon_scale(path)),
        None => {
            let _ = std::fs::write(&none, b"");
            None
        }
    }
}

/// The front (or shiny front) quarter of a square 2×2 sprite sheet; other pictures as
/// they are.
fn sheet_quarter(img: RgbaImage, shiny: bool) -> RgbaImage {
    let (w, h) = img.dimensions();
    if w != h || w < 128 {
        return first_frame(img);
    }
    let half = w / 2;
    image::imageops::crop_imm(&img, if shiny { half } else { 0 }, 0, half, half).to_image()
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
    fn sheet_quarter_takes_the_front() {
        let mut img = RgbaImage::new(384, 384);
        img.put_pixel(0, 0, Rgba([1, 0, 0, 255]));
        img.put_pixel(192, 0, Rgba([2, 0, 0, 255]));
        let front = sheet_quarter(img.clone(), false);
        assert_eq!(front.dimensions(), (192, 192));
        assert_eq!(front.get_pixel(0, 0)[0], 1);
        assert_eq!(sheet_quarter(img, true).get_pixel(0, 0)[0], 2);
        assert_eq!(sheet_quarter(RgbaImage::new(192, 64), false).dimensions(), (64, 64));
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

#[cfg(test)]
mod form_tests {
    use super::form_file;

    #[test]
    fn forms_follow_pkhex_numbering() {
        // Vivillon's form 0 is Icy Snow; PokéSprite's plain icon is Meadow (form 6).
        assert_eq!(form_file(666, 0, 6), Some("vivillon-icy-snow"));
        assert_eq!(form_file(666, 6, 7), Some("vivillon"));
        // Pikachu: cosplay in Gen 6 saves, caps in Gen 7.
        assert_eq!(form_file(25, 1, 6), Some("pikachu-rock-star"));
        assert_eq!(form_file(25, 1, 7), Some("pikachu-original-cap"));
        // Arceus: Gen 4 has the ??? type at 9.
        assert_eq!(form_file(493, 9, 4), Some("arceus-unknown"));
        assert_eq!(form_file(493, 9, 5), Some("arceus-fire"));
        // Gen 7 totems show the usual (or Alolan) icon.
        assert_eq!(form_file(20, 2, 7), Some("raticate-alola"));
        assert_eq!(form_file(778, 2, 7), Some("mimikyu"));
        // Minior: Meteor forms share one icon, cores have their own.
        assert_eq!(form_file(774, 3, 7), Some("minior"));
        assert_eq!(form_file(774, 10, 7), Some("minior-green"));
        // Gender kept as a form.
        assert_eq!(form_file(678, 1, 6), Some("female/meowstic"));
        // Gen 3 Deoxys: the save doesn't say.
        assert_eq!(form_file(386, 2, 3), Some("deoxys"));
        assert_eq!(form_file(386, 2, 4), Some("deoxys-defense"));
        assert_eq!(form_file(19, 1, 7), Some("rattata-alola"));
    }

    #[test]
    fn regional_form_by_name() {
        // Only checks which file is asked for, so works without the icons downloaded.
        let only_one: Vec<u8> = super::form_table().iter().filter(|((n, g, _), f)| *n == 570 && *g == 0 && f.ends_with("-hisui")).map(|((_, _, k), _)| *k).collect();
        assert_eq!(only_one, vec![1]);
    }

    #[test]
    fn gender_and_unown_from_pid() {
        use crate::bank::convert::{female_from_pid, unown3};
        // Pyroar is 7/8 female: female below 223.
        assert!(female_from_pid(Some(668), 0x10));
        assert!(!female_from_pid(Some(668), 0xF0));
        // Bulbasaur is 1/8 female: female below 31.
        assert!(female_from_pid(Some(1), 0x05));
        assert!(!female_from_pid(Some(1), 0x40));
        assert!(!female_from_pid(Some(81), 0x00)); // genderless
        assert!(female_from_pid(Some(113), 0xFF)); // always female
        assert_eq!(unown3(0), 0);
        assert_eq!(unown3(0x0300_0000), 0xC0 % 28);
    }
}

#[cfg(test)]
mod form_list_tests {
    use super::official_forms;

    #[test]
    fn megas_and_regional_forms_only() {
        assert_eq!(official_forms(26), vec![(1, "Alolan".to_string())]);
        assert_eq!(official_forms(6), vec![(1, "Mega X".to_string()), (2, "Mega Y".to_string())]);
        assert!(official_forms(25).is_empty());
        assert!(official_forms(1).is_empty());
    }
}
