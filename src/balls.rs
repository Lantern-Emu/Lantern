//! Default game covers: a Poké Ball, its style picked from the game's title.
//!
//! `TABLE` is the list of title words and the ball each one gets, checked in order
//! (version names first, then plain colour words, then themes such as "dark" or
//! "ocean"). Where a real ball has that colour (Great Ball blue, Master Ball purple,
//! Premier Ball white…) the cover is drawn after that ball; other colours get a plain
//! two-tone ball. Titles with no colour word get a ball picked from the title's hash,
//! so every game keeps the same one.

use image::{Rgba, RgbaImage};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ball {
    Poke,
    Great,
    Ultra,
    Master,
    Premier,
    Luxury,
    Dive,
    Net,
    Dusk,
    Moon,
    Love,
    Heal,
    Friend,
    Cherish,
    Gs,
    Quick,
    /// A plain two-tone ball: (top colour).
    Plain([u8; 3]),
}

const GOLD: [u8; 3] = [222, 172, 40];
const SILVER: [u8; 3] = [176, 184, 196];
const EMERALD: [u8; 3] = [24, 160, 96];
const DIAMOND: [u8; 3] = [110, 160, 230];
const PLATINUM: [u8; 3] = [150, 150, 158];
const YELLOW: [u8; 3] = [250, 206, 40];
const ORANGE: [u8; 3] = [246, 132, 36];
const SCARLET: [u8; 3] = [230, 58, 40];
const CYAN: [u8; 3] = [40, 160, 220];
const MAGENTA: [u8; 3] = [204, 40, 110];
const BROWN: [u8; 3] = [160, 104, 56];
const ICE: [u8; 3] = [150, 210, 240];
const BLUE: [u8; 3] = [36, 96, 210];
const PURPLE: [u8; 3] = [112, 52, 168];
const VOID: [u8; 3] = [58, 30, 96];
const LAVENDER: [u8; 3] = [170, 140, 220];
const INDIGO: [u8; 3] = [72, 60, 170];
const NAVY: [u8; 3] = [26, 44, 110];
const TURQUOISE: [u8; 3] = [40, 196, 190];
const MINT: [u8; 3] = [120, 220, 170];
const LIME: [u8; 3] = [150, 210, 40];
const OLIVE: [u8; 3] = [120, 128, 40];
const COPPER: [u8; 3] = [190, 104, 60];
const BRONZE: [u8; 3] = [176, 128, 64];
const MAROON: [u8; 3] = [122, 26, 40];
const CORAL: [u8; 3] = [248, 118, 100];
const PEACH: [u8; 3] = [250, 178, 140];
const SAND: [u8; 3] = [222, 196, 140];
const GREY: [u8; 3] = [120, 124, 132];
const CHARCOAL: [u8; 3] = [56, 58, 64];
const STEEL: [u8; 3] = [130, 150, 170];
const ROSE_GOLD: [u8; 3] = [226, 150, 140];
const CRIMSON: [u8; 3] = [176, 20, 44];
const SKY: [u8; 3] = [110, 180, 240];
const AMBER: [u8; 3] = [240, 160, 30];

/// Title words → ball, first match wins. A word matches a whole title word, its
/// plural ("flames"), or, for words of four letters or more, the end of a title word
/// ("SoulSilver", "Deepblue"). The order matters: version names come first, so
/// "Blaze Black" is Black and "Ultra Moon" is Ultra.
pub const TABLE: &[(&str, Ball)] = &[
    // Real balls named in a title.
    ("master", Ball::Master),
    ("ultra", Ball::Ultra),
    ("premier", Ball::Premier),
    ("luxury", Ball::Luxury),
    ("great", Ball::Great),
    ("quick", Ball::Quick),
    ("dive", Ball::Dive),
    ("dusk", Ball::Dusk),
    ("heal", Ball::Heal),
    ("friend", Ball::Friend),
    ("cherish", Ball::Cherish),
    ("net", Ball::Net),
    // Version names.
    ("firered", Ball::Poke),
    ("leafgreen", Ball::Friend),
    ("heartgold", Ball::Plain(GOLD)),
    ("soulsilver", Ball::Plain(SILVER)),
    ("omegaruby", Ball::Cherish),
    ("alphasapphire", Ball::Dive),
    ("crystal", Ball::Gs),
    ("gold", Ball::Plain(GOLD)),
    ("silver", Ball::Plain(SILVER)),
    ("ruby", Ball::Cherish),
    ("sapphire", Ball::Dive),
    ("emerald", Ball::Plain(EMERALD)),
    ("diamond", Ball::Plain(DIAMOND)),
    ("pearl", Ball::Heal),
    ("platinum", Ball::Plain(PLATINUM)),
    ("black", Ball::Luxury),
    ("white", Ball::Premier),
    ("x", Ball::Plain(BLUE)),
    ("y", Ball::Poke),
    ("sun", Ball::Plain(ORANGE)),
    ("moon", Ball::Moon),
    ("sword", Ball::Plain(CYAN)),
    ("shield", Ball::Plain(MAGENTA)),
    ("scarlet", Ball::Plain(SCARLET)),
    ("violet", Ball::Master),
    ("pikachu", Ball::Plain(YELLOW)),
    ("eevee", Ball::Plain(BROWN)),
    ("colosseum", Ball::Plain(SAND)),
    ("xd", Ball::Dusk),
    ("arceus", Ball::Plain(BROWN)),
    // Plain colour words.
    ("red", Ball::Poke),
    ("blue", Ball::Great),
    ("yellow", Ball::Plain(YELLOW)),
    ("green", Ball::Friend),
    ("orange", Ball::Plain(ORANGE)),
    ("purple", Ball::Master),
    ("pink", Ball::Love),
    ("brown", Ball::Plain(BROWN)),
    ("grey", Ball::Plain(GREY)),
    ("gray", Ball::Plain(GREY)),
    ("cyan", Ball::Plain(CYAN)),
    ("magenta", Ball::Plain(MAGENTA)),
    // Shades and named colours.
    ("crimson", Ball::Plain(CRIMSON)),
    ("vermilion", Ball::Plain(SCARLET)),
    ("vermillion", Ball::Plain(SCARLET)),
    ("cinnabar", Ball::Plain(SCARLET)),
    ("maroon", Ball::Plain(MAROON)),
    ("burgundy", Ball::Plain(MAROON)),
    ("wine", Ball::Plain(MAROON)),
    ("cherry", Ball::Cherish),
    ("rose", Ball::Love),
    ("blush", Ball::Love),
    ("fuchsia", Ball::Plain(MAGENTA)),
    ("coral", Ball::Plain(CORAL)),
    ("salmon", Ball::Plain(CORAL)),
    ("peach", Ball::Plain(PEACH)),
    ("apricot", Ball::Plain(PEACH)),
    ("amber", Ball::Plain(AMBER)),
    ("saffron", Ball::Plain(AMBER)),
    ("honey", Ball::Plain(AMBER)),
    ("goldenrod", Ball::Plain(GOLD)),
    ("golden", Ball::Plain(GOLD)),
    ("lemon", Ball::Plain(YELLOW)),
    ("citrine", Ball::Plain(YELLOW)),
    ("topaz", Ball::Plain(AMBER)),
    ("lime", Ball::Plain(LIME)),
    ("chartreuse", Ball::Plain(LIME)),
    ("olive", Ball::Plain(OLIVE)),
    ("olivine", Ball::Plain(OLIVE)),
    ("moss", Ball::Plain(OLIVE)),
    ("jade", Ball::Plain(EMERALD)),
    ("viridian", Ball::Plain(EMERALD)),
    ("celadon", Ball::Plain(MINT)),
    ("mint", Ball::Plain(MINT)),
    ("teal", Ball::Net),
    ("turquoise", Ball::Plain(TURQUOISE)),
    ("aquamarine", Ball::Plain(TURQUOISE)),
    ("cerulean", Ball::Plain(SKY)),
    ("azure", Ball::Dive),
    ("cobalt", Ball::Plain(BLUE)),
    ("navy", Ball::Plain(NAVY)),
    ("indigo", Ball::Plain(INDIGO)),
    ("lavender", Ball::Plain(LAVENDER)),
    ("lilac", Ball::Plain(LAVENDER)),
    ("mauve", Ball::Plain(LAVENDER)),
    ("plum", Ball::Plain(PURPLE)),
    ("amethyst", Ball::Plain(PURPLE)),
    ("orchid", Ball::Plain(LAVENDER)),
    ("ivory", Ball::Premier),
    ("pearly", Ball::Heal),
    ("opal", Ball::Plain(MINT)),
    ("quartz", Ball::Heal),
    ("garnet", Ball::Plain(MAROON)),
    ("onyx", Ball::Luxury),
    ("obsidian", Ball::Luxury),
    ("jet", Ball::Luxury),
    ("ebony", Ball::Luxury),
    ("charcoal", Ball::Plain(CHARCOAL)),
    ("ash", Ball::Plain(GREY)),
    ("ashen", Ball::Plain(GREY)),
    ("slate", Ball::Plain(CHARCOAL)),
    ("pewter", Ball::Plain(GREY)),
    ("steel", Ball::Plain(STEEL)),
    ("iron", Ball::Plain(STEEL)),
    ("chrome", Ball::Plain(SILVER)),
    ("titanium", Ball::Plain(STEEL)),
    ("mercury", Ball::Plain(SILVER)),
    ("copper", Ball::Plain(COPPER)),
    ("rust", Ball::Plain(COPPER)),
    ("bronze", Ball::Plain(BRONZE)),
    ("brass", Ball::Plain(BRONZE)),
    ("sienna", Ball::Plain(COPPER)),
    ("umber", Ball::Plain(BROWN)),
    ("mahogany", Ball::Plain(MAROON)),
    ("ochre", Ball::Plain(AMBER)),
    ("sepia", Ball::Plain(BROWN)),
    ("tan", Ball::Plain(SAND)),
    ("beige", Ball::Plain(SAND)),
    ("sand", Ball::Plain(SAND)),
    ("desert", Ball::Plain(SAND)),
    ("rainbow", Ball::Plain(ROSE_GOLD)),
    ("prism", Ball::Plain(ROSE_GOLD)),
    ("radiant", Ball::Plain(GOLD)),
    // Space, light and dark.
    ("void", Ball::Plain(VOID)),
    ("abyss", Ball::Plain(VOID)),
    ("cosmic", Ball::Plain(VOID)),
    ("cosmos", Ball::Plain(VOID)),
    ("galaxy", Ball::Plain(INDIGO)),
    ("nebula", Ball::Plain(PURPLE)),
    ("astral", Ball::Plain(INDIGO)),
    ("star", Ball::Plain(NAVY)),
    ("stellar", Ball::Plain(NAVY)),
    ("eclipse", Ball::Dusk),
    ("dark", Ball::Dusk),
    ("darkness", Ball::Dusk),
    ("shadow", Ball::Dusk),
    ("night", Ball::Dusk),
    ("midnight", Ball::Plain(NAVY)),
    ("twilight", Ball::Plain(INDIGO)),
    ("nether", Ball::Plain(VOID)),
    ("chaos", Ball::Plain(VOID)),
    ("phantom", Ball::Plain(VOID)),
    ("ghost", Ball::Plain(VOID)),
    ("spirit", Ball::Plain(LAVENDER)),
    ("dream", Ball::Love),
    ("lunar", Ball::Moon),
    ("solar", Ball::Plain(ORANGE)),
    ("dawn", Ball::Plain(PEACH)),
    ("sunrise", Ball::Plain(PEACH)),
    ("sunset", Ball::Plain(ORANGE)),
    ("light", Ball::Premier),
    ("holy", Ball::Premier),
    ("angel", Ball::Premier),
    ("cloud", Ball::Premier),
    ("sky", Ball::Plain(SKY)),
    ("heaven", Ball::Plain(SKY)),
    // Elements and Pokémon types.
    ("fire", Ball::Poke),
    ("flame", Ball::Poke),
    ("blaze", Ball::Poke),
    ("inferno", Ball::Poke),
    ("ember", Ball::Plain(ORANGE)),
    ("magma", Ball::Plain(SCARLET)),
    ("lava", Ball::Plain(SCARLET)),
    ("volcano", Ball::Plain(SCARLET)),
    ("phoenix", Ball::Plain(ORANGE)),
    ("water", Ball::Dive),
    ("ocean", Ball::Dive),
    ("sea", Ball::Dive),
    ("aqua", Ball::Dive),
    ("tide", Ball::Dive),
    ("wave", Ball::Dive),
    ("rain", Ball::Dive),
    ("storm", Ball::Plain(STEEL)),
    ("thunder", Ball::Quick),
    ("lightning", Ball::Quick),
    ("electric", Ball::Quick),
    ("volt", Ball::Quick),
    ("spark", Ball::Quick),
    ("grass", Ball::Friend),
    ("leaf", Ball::Friend),
    ("forest", Ball::Friend),
    ("clover", Ball::Friend),
    ("flora", Ball::Friend),
    ("jungle", Ball::Friend),
    ("gaia", Ball::Friend),
    ("nature", Ball::Friend),
    ("uranium", Ball::Plain(LIME)),
    ("toxic", Ball::Plain(LIME)),
    ("poison", Ball::Plain(PURPLE)),
    ("psychic", Ball::Love),
    ("fairy", Ball::Love),
    ("dragon", Ball::Plain(INDIGO)),
    ("ice", Ball::Plain(ICE)),
    ("snow", Ball::Plain(ICE)),
    ("frost", Ball::Plain(ICE)),
    ("frozen", Ball::Plain(ICE)),
    ("glacier", Ball::Plain(ICE)),
    ("glazed", Ball::Plain(ICE)),
    ("winter", Ball::Plain(ICE)),
    ("rock", Ball::Plain(BROWN)),
    ("stone", Ball::Plain(GREY)),
    ("earth", Ball::Plain(BROWN)),
    ("ground", Ball::Plain(BROWN)),
    ("blood", Ball::Plain(CRIMSON)),
    ("love", Ball::Love),
    ("heart", Ball::Love),
    ("sweet", Ball::Love),
    ("candy", Ball::Love),
    ("blossom", Ball::Love),
    ("sakura", Ball::Love),
];

/// Balls a title with no colour word can get.
const ANY: [Ball; 8] = [Ball::Poke, Ball::Great, Ball::Ultra, Ball::Premier, Ball::Luxury, Ball::Dive, Ball::Net, Ball::Quick];

/// The ball for a game title.
pub fn pick(title: &str) -> Ball {
    matched(title).unwrap_or_else(|| {
        // FNV-1a: the same title always gets the same ball.
        let mut h: u32 = 0x811c9dc5;
        for b in title.bytes() {
            h = (h ^ b as u32).wrapping_mul(0x01000193);
        }
        ANY[(h % ANY.len() as u32) as usize]
    })
}

/// The ball `TABLE` gives a title, if one of its words is listed.
fn matched(title: &str) -> Option<Ball> {
    let lower = title.to_lowercase().replace("pokémon", " ").replace("pokemon", " ");
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    for (key, ball) in TABLE {
        let hit = words.iter().any(|w| {
            *w == *key || w.strip_suffix('s') == Some(key) || w.strip_suffix("es") == Some(key) || (key.len() >= 4 && w.len() > key.len() && w.ends_with(key))
        });
        if hit {
            return Some(*ball);
        }
    }
    None
}

// ---- drawing ------------------------------------------------------------------

struct Look {
    top: [u8; 3],
    bottom: [u8; 3],
    band: [u8; 3],
    /// The button's centre.
    button: [u8; 3],
}

fn look(b: Ball) -> Look {
    let (white, black, red) = ([246, 246, 246], [28, 28, 30], [232, 36, 44]);
    let l = |top, bottom, band, button| Look { top, bottom, band, button };
    match b {
        Ball::Poke => l(red, white, black, white),
        Ball::Great => l([40, 104, 216], white, black, white),
        Ball::Ultra => l([30, 30, 34], white, black, white),
        Ball::Master => l([118, 60, 170], white, black, white),
        Ball::Premier => l(white, white, red, white),
        Ball::Luxury => l([24, 24, 26], [24, 24, 26], [24, 24, 26], [226, 180, 60]),
        Ball::Dive => l([34, 110, 210], white, black, white),
        Ball::Net => l([30, 170, 170], white, black, white),
        Ball::Dusk => l([30, 30, 34], [30, 30, 34], black, [100, 200, 90]),
        Ball::Moon => l([52, 64, 96], white, black, white),
        Ball::Love => l([240, 120, 170], white, black, white),
        Ball::Heal => l([244, 150, 196], white, [244, 150, 196], white),
        Ball::Friend => l([60, 170, 80], white, black, white),
        Ball::Cherish => l([200, 30, 40], [160, 20, 30], black, white),
        Ball::Gs => l(GOLD, SILVER, black, white),
        Ball::Quick => l([40, 110, 210], white, black, white),
        Ball::Plain(c) => l(c, white, black, white),
    }
}

/// Distance from p to the segment a–b.
fn seg(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let t = (((px - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    ((px - ax - t * dx).powi(2) + (py - ay - t * dy).powi(2)).sqrt()
}

/// Coverage of a shape from its signed distance (negative inside), in pixels.
fn cov(d: f32) -> f32 {
    (0.5 - d).clamp(0.0, 1.0)
}

/// The colour a ball's pattern paints at (x, y) on its top half, if any, with its
/// coverage. Coordinates are in pixels; `w` is the image width, `band` the band's y.
fn pattern(b: Ball, x: f32, y: f32, w: f32, band: f32) -> Option<([u8; 3], f32)> {
    let u = w / 100.0;
    let cx = w / 2.0;
    match b {
        Ball::Great => {
            // Red flaps on both sides of the top.
            let d = |ex: f32| {
                let (rx, ry) = (34.0 * u, 26.0 * u);
                let (dx, dy) = ((x - ex) / rx, (y - (band - 30.0 * u)) / ry);
                ((dx * dx + dy * dy).sqrt() - 1.0) * rx.min(ry)
            };
            let c = cov(d(4.0 * u)).max(cov(d(w - 4.0 * u)));
            (c > 0.0).then_some(([232, 46, 52], c))
        }
        Ball::Ultra => {
            // The yellow "H": two side bars and the bar joining them.
            let side = |sx: f32| {
                let dx = (x - sx).abs() - 9.0 * u;
                let dy = (y - (band - 62.0 * u)).abs() - 60.0 * u;
                dx.max(dy)
            };
            let bar = ((x - cx).abs() - 30.0 * u).max((y - (band - 42.0 * u)).abs() - 7.0 * u);
            let d = side(cx - 30.0 * u).min(side(cx + 30.0 * u)).min(bar);
            let c = cov(d);
            (c > 0.0).then_some(([250, 204, 40], c))
        }
        Ball::Master => {
            // Pink bumps and a white M.
            let r = 11.0 * u;
            let bump = |bx: f32| ((x - bx).powi(2) + (y - (band - 64.0 * u)).powi(2)).sqrt() - r;
            let cb = cov(bump(cx - 30.0 * u)).max(cov(bump(cx + 30.0 * u)));
            let (my, mh, mw) = (band - 44.0 * u, 18.0 * u, 12.0 * u);
            let t = 3.2 * u;
            let m = seg(x, y, cx - mw, my + mh / 2.0, cx - mw, my - mh / 2.0)
                .min(seg(x, y, cx - mw, my - mh / 2.0, cx, my + mh / 4.0))
                .min(seg(x, y, cx, my + mh / 4.0, cx + mw, my - mh / 2.0))
                .min(seg(x, y, cx + mw, my - mh / 2.0, cx + mw, my + mh / 2.0))
                - t;
            let cm = cov(m);
            if cm > 0.0 {
                Some(([250, 250, 250], cm))
            } else {
                (cb > 0.0).then_some(([236, 96, 170], cb))
            }
        }
        Ball::Luxury => {
            // A red stripe with a gold line above it.
            let red = (y - (band - 16.0 * u)).abs() - 6.0 * u;
            let gold = (y - (band - 30.0 * u)).abs() - 2.0 * u;
            if cov(red) > 0.0 {
                Some(([210, 36, 40], cov(red)))
            } else {
                (cov(gold) > 0.0).then_some(([226, 180, 60], cov(gold)))
            }
        }
        Ball::Dive => {
            // Light-blue waves.
            let wave = |k: f32| (y - (band - k * u - (x / (14.0 * u)).sin() * 4.0 * u)).abs() - 4.0 * u;
            let d = wave(22.0).min(wave(48.0)).min(wave(74.0));
            (cov(d) > 0.0).then_some(([120, 200, 250], cov(d)))
        }
        Ball::Net => {
            // A dark net.
            let cell = 16.0 * u;
            let gx = ((x + y * 0.5) % cell - cell / 2.0).abs();
            let gy = ((x - y * 0.5).rem_euclid(cell) - cell / 2.0).abs();
            let d = (cell / 2.0 - gx).min(cell / 2.0 - gy) - 1.6 * u;
            (cov(d) > 0.0).then_some(([20, 40, 44], cov(d)))
        }
        Ball::Dusk => {
            // Green flashes either side.
            let d = |ex: f32| {
                let (rx, ry) = (24.0 * u, 34.0 * u);
                let (dx, dy) = ((x - ex) / rx, (y - (band - 34.0 * u)) / ry);
                ((dx * dx + dy * dy).sqrt() - 1.0) * rx.min(ry)
            };
            let c = cov(d(0.0)).max(cov(d(w)));
            (c > 0.0).then_some(([86, 190, 80], c))
        }
        Ball::Moon => {
            // A yellow crescent.
            let (my, r) = (band - 58.0 * u, 18.0 * u);
            let outer = ((x - cx).powi(2) + (y - my).powi(2)).sqrt() - r;
            let inner = ((x - cx - 9.0 * u).powi(2) + (y - my + 5.0 * u).powi(2)).sqrt() - r * 0.85;
            let d = outer.max(-inner);
            (cov(d) > 0.0).then_some(([250, 214, 70], cov(d)))
        }
        Ball::Love => {
            // A heart.
            let (hx, hy, s) = (cx, band - 50.0 * u, 16.0 * u);
            let (qx, qy) = ((x - hx).abs() / s, (y - hy) / s);
            let lobe = ((qx - 0.45).powi(2) + (qy + 0.2).powi(2)).sqrt() - 0.5;
            // The point: a triangle from the lobes' widest line down to (0, 1).
            let edge = seg(qx, qy, 0.0, 0.0, 0.93, 0.0).min(seg(qx, qy, 0.93, 0.0, 0.0, 1.0));
            let inside = qy >= 0.0 && qy <= 1.0 && qx <= 0.93 * (1.0 - qy);
            let point = if inside { -edge } else { edge };
            let d = lobe.min(point) * s;
            (cov(d) > 0.0).then_some(([250, 250, 250], cov(d)))
        }
        Ball::Friend => {
            // Red leaves either side.
            let d = |ex: f32| {
                let (rx, ry) = (20.0 * u, 30.0 * u);
                let (dx, dy) = ((x - ex) / rx, (y - (band - 36.0 * u)) / ry);
                ((dx * dx + dy * dy).sqrt() - 1.0) * rx.min(ry)
            };
            let c = cov(d(cx - 26.0 * u)).max(cov(d(cx + 26.0 * u)));
            (c > 0.0).then_some(([214, 60, 44], c))
        }
        Ball::Cherish => {
            // Darker red ribbons.
            let d = ((y - (band - 30.0 * u)).abs() - 3.0 * u).min((y - (band - 70.0 * u)).abs() - 3.0 * u);
            (cov(d) > 0.0).then_some(([150, 16, 26], cov(d)))
        }
        Ball::Quick => {
            // Yellow lightning patches.
            let d = |ex: f32, ey: f32| ((x - ex).abs() + (y - ey).abs()) - 16.0 * u;
            let c = cov(d(cx - 30.0 * u, band - 40.0 * u)).max(cov(d(cx + 30.0 * u, band - 40.0 * u))).max(cov(d(cx, band - 80.0 * u)));
            (c > 0.0).then_some(([250, 210, 40], c))
        }
        _ => None,
    }
}

fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    [f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2])]
}

/// Colour for a title written on the ball's bottom half.
pub fn title_ink(b: Ball) -> [u8; 3] {
    let c = look(b).bottom;
    if c[0] as u32 + c[1] as u32 + c[2] as u32 > 400 { [28, 28, 32] } else { [250, 250, 250] }
}

/// A w×h cover for this ball, laid out like the top of a Poké Ball seen close up:
/// the coloured top, the band a little below the middle, the button on the band.
pub fn cover(b: Ball, w: u32, h: u32) -> RgbaImage {
    let lk = look(b);
    let (wf, hf) = (w as f32, h as f32);
    let band = hf * 0.53;
    let band_h = wf * 0.06;
    let (bx, by) = (wf / 2.0, band);
    let (ring, inner) = (wf * 0.17, wf * 0.10);
    let ring_c = if matches!(b, Ball::Premier) { [232, 36, 44] } else { lk.band };
    RgbaImage::from_fn(w, h, |x, y| {
        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
        // Halves, then the pattern on the top half.
        let t_top = (band - py).clamp(0.0, 1.0);
        let mut c = mix(lk.bottom, lk.top, t_top);
        if py < band {
            if let Some((pc, a)) = pattern(b, px, py, wf, band - band_h / 2.0) {
                c = mix(c, pc, a);
            }
        }
        // Band.
        c = mix(c, lk.band, cov((py - band).abs() - band_h / 2.0));
        // Button: ring, then its centre.
        let d = ((px - bx).powi(2) + (py - by).powi(2)).sqrt();
        c = mix(c, ring_c, cov(d - ring));
        c = mix(c, lk.button, cov(d - inner));
        Rgba([c[0], c[1], c[2], 255])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_by_title() {
        assert_eq!(pick("Pokémon FireRed"), Ball::Poke);
        assert_eq!(pick("Pokémon LeafGreen"), Ball::Friend);
        assert_eq!(pick("Pokémon X"), Ball::Plain(BLUE));
        assert_eq!(pick("Pokémon Y"), Ball::Poke);
        assert_eq!(pick("Pokémon Crystal"), Ball::Gs);
        assert_eq!(pick("Pokémon HeartGold"), Ball::Plain(GOLD));
        assert_eq!(pick("Pokémon Violet"), Ball::Master);
        assert_eq!(pick("Pokémon Blaze Black"), Ball::Luxury);
        assert_eq!(pick("Pokémon Volt White"), Ball::Premier);
        assert_eq!(pick("Pokémon Ultra Moon"), Ball::Ultra);
        assert_eq!(pick("Lazarus"), pick("Lazarus"));
        assert_eq!(pick("Pokémon Void"), Ball::Plain(VOID));
        assert_eq!(pick("Pokémon Radical Red"), Ball::Poke);
        assert_eq!(pick("Pokémon Clover"), Ball::Friend);
        assert_eq!(pick("Pokémon Uranium"), Ball::Plain(LIME));
        assert_eq!(pick("Pokémon Glazed"), Ball::Plain(ICE));
        assert_eq!(pick("Pokémon Flames"), Ball::Poke);
        assert_eq!(pick("Pokémon Stars"), Ball::Plain(NAVY));
        assert_eq!(pick("Pokémon Sacred Phoenix"), Ball::Plain(ORANGE));
        assert_eq!(pick("Pokémon Inclement Emerald"), Ball::Plain(EMERALD));
        // Short words only match whole words: "Hundred" isn't red, "Price" isn't ice.
        assert_eq!(matched("Hundred Price"), None);
    }
}

#[cfg(test)]
mod gallery {
    /// Writes every ball side by side: LANTERN_BALLS_OUT=path cargo test gallery -- --ignored
    #[test]
    #[ignore]
    fn gallery() {
        use super::*;
        let Ok(out) = std::env::var("LANTERN_BALLS_OUT") else { return };
        let all = [Ball::Poke, Ball::Great, Ball::Ultra, Ball::Master, Ball::Premier, Ball::Luxury, Ball::Dive, Ball::Net, Ball::Dusk, Ball::Moon, Ball::Love, Ball::Heal, Ball::Friend, Ball::Cherish, Ball::Gs, Ball::Quick, Ball::Plain(GOLD), Ball::Plain(EMERALD)];
        let (w, h) = (240u32, 360u32);
        let mut img = RgbaImage::new(w * 9, h * 2);
        for (i, b) in all.iter().enumerate() {
            image::imageops::overlay(&mut img, &cover(*b, w, h), ((i % 9) as u32 * w) as i64, ((i / 9) as u32 * h) as i64);
        }
        img.save(out).unwrap();
    }
}
