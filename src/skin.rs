//! Interface styles: how panels, selections, text and the background are drawn,
//! over whichever palette and theme are picked. Lantern's own look is rounded and
//! soft; the others follow well-known UI styles:
//!
//! | Style    | Shapes                         | Text                    | Background            |
//! |----------|--------------------------------|-------------------------|-----------------------|
//! | Pixel    | square, stepped corners, hard  | blocky, hard shadow     | twinkling pixel stars |
//! |          | drop shadows, white frames     |                         |                       |
//! | Chroma   | square, white hairline, split  | red / cyan split        | glitch bands,         |
//! |          | into red and cyan              |                         | scanlines             |
//! | HUD      | square, cyan hairline, corner  | cyan glow               | grid, sweeping line   |
//! |          | brackets                       |                         |                       |
//! | Cyber    | square, green hairline, a      | green glow, glitches    | horizon grid,         |
//! |          | magenta tag                    |                         | scanlines             |
//! | Organic  | very round, soft shadows       | plain                   | drifting blobs, waves |
//! | Glass    | every fill fogged glass, soft  | plain                   | soft drifting colour  |
//! |          | corners, light rims            |                         | for the glass to fog  |
//!
//! Everything goes through `Gfx::rounded`, `Gfx::text`, `deco::selection`,
//! `deco::ambient` and `deco::overlay`, so every screen follows without changes.

use crate::gfx::Gfx;
use sdl2::pixels::Color;
use std::sync::atomic::{AtomicU32, AtomicU8, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Skin {
    Lantern,
    Pixel,
    Chroma,
    Hud,
    Cyber,
    Organic,
    Glass,
}

/// (setting value, name shown, style, the palette picking it brings).
pub const SKINS: [(&str, &str, Skin, &str); 7] = [
    ("lantern", "Lantern (rounded)", Skin::Lantern, ""),
    ("pixel", "Pixel art", Skin::Pixel, "Arcade"),
    ("chroma", "RGB split", Skin::Chroma, "Chroma"),
    ("hud", "Sci-fi HUD", Skin::Hud, "HUD"),
    ("cyber", "Cyberpunk", Skin::Cyber, "Neon"),
    ("organic", "Organic", Skin::Organic, "Grove"),
    ("glass", "Glass", Skin::Glass, "Glass"),
];

static CUR: AtomicU8 = AtomicU8::new(0);
static SEEN: AtomicU32 = AtomicU32::new(0);

/// The style in effect (cached; LANTERN_STYLE=pixel overrides it for screenshots).
pub fn current() -> Skin {
    let g = crate::settings::generation();
    if SEEN.load(Ordering::Relaxed) != g {
        let s = crate::settings::get();
        let id = std::env::var("LANTERN_STYLE").unwrap_or(s.ui_style);
        // "spatial": Glass's earlier name.
        let id = if id == "spatial" { "glass".to_string() } else { id };
        let i = SKINS.iter().position(|k| k.0 == id).unwrap_or(0);
        CUR.store(i as u8, Ordering::Relaxed);
        SEEN.store(g, Ordering::Relaxed);
    }
    SKINS[CUR.load(Ordering::Relaxed) as usize % SKINS.len()].2
}

/// Picks a style and its palette.
pub fn apply(s: &mut crate::settings::Settings, id: &str) {
    let Some(k) = SKINS.iter().find(|k| k.0 == id) else { return };
    s.ui_style = k.0.into();
    if !k.3.is_empty() {
        s.theme = k.3.into();
    }
}

pub fn name(id: &str) -> &'static str {
    SKINS.iter().find(|k| k.0 == id).map(|k| k.1).unwrap_or(SKINS[0].1)
}

/// Seconds since start, for the style's motion.
fn now() -> f32 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f32()
}

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color::RGBA(r, g, b, a)
}

fn alpha(c: Color, a: f32) -> Color {
    Color::RGBA(c.r, c.g, c.b, (c.a as f32 * a.clamp(0.0, 1.0)) as u8)
}

fn hash(i: u32, salt: u32) -> f32 {
    let mut h = i.wrapping_mul(0x9E37_79B9) ^ salt.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    (h & 0xFFFF) as f32 / 65535.0
}

fn same(a: Color, b: Color) -> bool {
    (a.r, a.g, a.b) == (b.r, b.g, b.b)
}

/// A rectangle outline `t` thick, just inside (x, y, w, h).
fn frame(gfx: &mut Gfx, x: f32, y: f32, w: f32, h: f32, t: f32, c: Color) {
    gfx.fill_raw(x, y, w, t, c);
    gfx.fill_raw(x, y + h - t, w, t, c);
    gfx.fill_raw(x, y + t, t, h - 2.0 * t, c);
    gfx.fill_raw(x + w - t, y + t, t, h - 2.0 * t, c);
}

/// L-shaped corner brackets: top-left and bottom-right, or all four.
fn brackets(gfx: &mut Gfx, x: f32, y: f32, w: f32, h: f32, len: f32, t: f32, c: Color, all: bool) {
    let len = len.min(w / 2.0).min(h / 2.0);
    gfx.fill_raw(x, y, len, t, c);
    gfx.fill_raw(x, y, t, len, c);
    gfx.fill_raw(x + w - len, y + h - t, len, t, c);
    gfx.fill_raw(x + w - t, y + h - len, t, len, c);
    if all {
        gfx.fill_raw(x + w - len, y, len, t, c);
        gfx.fill_raw(x + w - t, y, t, len, c);
        gfx.fill_raw(x, y + h - t, len, t, c);
        gfx.fill_raw(x, y + h - len, t, len, c);
    }
}

/// A rectangle with its corners cut in steps, like a sprite's.
fn stepped(gfx: &mut Gfx, x: f32, y: f32, w: f32, h: f32, step: f32, c: Color) {
    let st = step.min(w / 3.0).min(h / 3.0);
    if st < 1.0 {
        gfx.fill_raw(x, y, w, h, c);
        return;
    }
    gfx.fill_raw(x + st, y, w - 2.0 * st, h, c);
    gfx.fill_raw(x, y + st, st, h - 2.0 * st, c);
    gfx.fill_raw(x + w - st, y + st, st, h - 2.0 * st, c);
}

/// What `Gfx::rounded` draws for this style. Panels (filled in the palette's panel
/// colour) get the style's frame; pure white fills (selected rows) its highlight.
pub fn rounded(gfx: &mut Gfx, x: f32, y: f32, w: f32, h: f32, rad: f32, c: Color) {
    let skin = current();
    if skin == Skin::Lantern {
        gfx.rounded_plain(x, y, w, h, rad, c, true);
        return;
    }
    let th = crate::settings::theme();
    let panel = same(c, th.panel) && w >= 120.0 && h >= 60.0;
    let white = (c.r, c.g, c.b, c.a) == (255, 255, 255, 255) && !th.light;
    let c = crate::settings::adapt(c);
    match skin {
        Skin::Lantern => {}
        Skin::Pixel => {
            let fill = if white { rgba(255, 255, 0, 255) } else { c };
            if panel {
                gfx.fill_raw(x + 10.0, y + 10.0, w, h, rgba(0, 0, 0, 210));
                gfx.fill_raw(x, y, w, h, fill);
                frame(gfx, x - 4.0, y - 4.0, w + 8.0, h + 8.0, 4.0, rgba(255, 255, 255, 235));
                // Bevel: a darker bottom-right inside edge.
                gfx.fill_raw(x, y + h - 4.0, w, 4.0, rgba(0, 0, 0, 70));
                gfx.fill_raw(x + w - 4.0, y, 4.0, h - 4.0, rgba(0, 0, 0, 70));
            } else if white {
                stepped(gfx, x + 4.0, y + 4.0, w, h, 4.0, rgba(0, 0, 0, 220));
                stepped(gfx, x, y, w, h, 4.0, fill);
            } else {
                stepped(gfx, x, y, w, h, if rad > 2.0 { 4.0 } else { 0.0 }, fill);
            }
        }
        Skin::Chroma => {
            gfx.fill_raw(x, y, w, h, c);
            if panel || white {
                let k = if white { 3.0 } else { 2.0 };
                frame(gfx, x - k, y, w, h, 1.0, rgba(255, 0, 0, 170));
                frame(gfx, x + k, y, w, h, 1.0, rgba(0, 255, 255, 170));
                frame(gfx, x, y, w, h, 1.0, rgba(255, 255, 255, 230));
            }
        }
        Skin::Hud => {
            let fill = if white { rgba(0, 255, 255, 255) } else { c };
            gfx.fill_raw(x, y, w, h, if panel { alpha(fill, 0.86) } else { fill });
            if panel {
                frame(gfx, x, y, w, h, 1.0, rgba(0, 255, 255, 80));
                brackets(gfx, x - 6.0, y - 6.0, w + 12.0, h + 12.0, 26.0, 2.0, rgba(0, 255, 255, 230), false);
                // A tick-mark ruler along the top edge.
                let mut tx = x + 40.0;
                while tx < x + w - 40.0 {
                    gfx.fill_raw(tx, y, 1.0, 5.0, rgba(0, 255, 255, 90));
                    tx += 16.0;
                }
            }
        }
        Skin::Cyber => {
            let fill = if white { rgba(0, 255, 0, 255) } else { c };
            if white {
                gfx.glow(x + w / 2.0, y + h / 2.0, w * 0.6, h * 1.2, rgba(0, 255, 0, 70), true);
            }
            gfx.fill_raw(x, y, w, h, fill);
            if panel {
                frame(gfx, x, y, w, h, 1.0, rgba(0, 255, 0, 85));
                // Magenta tag on the top-left corner, yellow notch bottom-right.
                gfx.fill_raw(x, y - 3.0, 64.0f32.min(w / 3.0), 3.0, rgba(255, 0, 255, 240));
                gfx.fill_raw(x - 3.0, y, 3.0, 28.0f32.min(h / 3.0), rgba(255, 0, 255, 240));
                gfx.fill_raw(x + w - 18.0, y + h - 3.0, 18.0, 3.0, rgba(255, 215, 0, 220));
            }
        }
        Skin::Organic => {
            let r = if panel { rad.max(26.0) } else { rad.max(h.min(w) * 0.3) };
            if panel {
                gfx.rounded_plain(x, y + 8.0, w, h, r, rgba(20, 83, 45, 26), false);
                gfx.rounded_plain(x - 2.0, y - 2.0, w + 4.0, h + 4.0, r + 2.0, rgba(34, 139, 34, 70), false);
            }
            gfx.rounded_plain(x, y, w, h, r, c, false);
        }
        Skin::Glass => {
            // Fogged glass: whatever's behind shows through, milky and soft. A faint
            // light rim, then the fill thinned and washed toward white.
            let r = if panel { rad.max(26.0) } else { rad.max((h.min(w) * 0.3).min(20.0)) }.min(h.min(w) / 2.0);
            if white {
                // The selection: clear glass. A thin frosted wash, light gathered
                // along the top, a bright rim and a faint inner bevel; its letters
                // are drawn light (text_on_selection).
                gfx.blur_behind(x, y, w, h, r, 2);
                gfx.glow(x + w / 2.0, y + h / 2.0, w * 0.62, h * 1.1, rgba(170, 200, 255, 34), true);
                gfx.rounded_plain(x, y, w, h, r, rgba(255, 255, 255, 30), false);
                gfx.glow(x + w / 2.0, y + h * 0.18, w * 0.46, h * 0.5, rgba(255, 255, 255, 30), true);
                gfx.rounded_outline(x, y, w, h, r, 1.6, rgba(255, 255, 255, 190));
                gfx.rounded_outline(x + 2.0, y + 2.0, w - 4.0, h - 4.0, (r - 2.0).max(1.0), 1.0, rgba(255, 255, 255, 40));
                note_selection(x, y, w, h);
                return;
            }
            let fog = |v: u8| (v as f32 + (255.0 - v as f32) * 0.16) as u8;
            let a = c.a as f32 / 255.0;
            // Frosted: what's behind is blurred (more for big panes), then a thin tint.
            if w * h >= 1600.0 {
                gfx.blur_behind(x, y, w, h, r, if panel { 5 } else if w * h > 20000.0 { 4 } else { 3 });
            }
            gfx.rounded_plain(x, y, w, h, r, rgba(fog(c.r), fog(c.g), fog(c.b), (c.a as f32 * if panel { 0.2 } else { 0.32 }) as u8), false);
            // Frost: a faint white haze, and a thin light rim.
            gfx.rounded_plain(x, y, w, h, r, rgba(255, 255, 255, if panel { 8 } else { 6 }), false);
            gfx.rounded_outline(x, y, w, h, r, 1.0, rgba(255, 255, 255, (60.0 * a) as u8));
        }
    }
}

/// A section's header bar (it folds the section under it): a band a shade off the
/// panel, lifted by the style's own shadow; brighter when it has the focus.
pub fn header_bar(gfx: &mut Gfx, x: f32, y: f32, w: f32, h: f32, focused: bool) {
    let th = crate::settings::theme();
    let p = th.panel;
    // Toward white on dark palettes, toward black on light ones.
    let k = if focused { 0.2 } else { 0.09 };
    let to = if th.light { 0.0 } else { 255.0 };
    let mix = |v: u8| (v as f32 + (to - v as f32) * k) as u8;
    let fill = rgba(mix(p.r), mix(p.g), mix(p.b), 255);
    let acc = th.accent;
    match current() {
        Skin::Lantern => {
            gfx.rounded_plain(x, y + 3.0, w, h, h / 2.0, rgba(0, 0, 0, 70), false);
            gfx.rounded_plain(x, y, w, h, h / 2.0, fill, false);
        }
        Skin::Pixel => {
            stepped(gfx, x + 4.0, y + 4.0, w, h, 4.0, rgba(0, 0, 0, 200));
            stepped(gfx, x, y, w, h, 4.0, fill);
            gfx.fill_raw(x + 4.0, y + h - 3.0, w - 8.0, 3.0, rgba(0, 0, 0, 60));
            if focused {
                gfx.fill_raw(x, y + 4.0, 4.0, h - 8.0, alpha(acc, 1.0));
            }
        }
        Skin::Chroma => {
            gfx.fill_raw(x - 2.0, y + 2.0, w, h, rgba(255, 0, 0, 90));
            gfx.fill_raw(x + 2.0, y + 2.0, w, h, rgba(0, 255, 255, 90));
            gfx.fill_raw(x, y, w, h, fill);
            gfx.fill_raw(x, y + h - 1.0, w, 1.0, rgba(255, 255, 255, if focused { 230 } else { 120 }));
        }
        Skin::Hud => {
            gfx.fill_raw(x + 3.0, y + 3.0, w, h, rgba(0, 0, 0, 120));
            gfx.fill_raw(x, y, w, h, fill);
            gfx.fill_raw(x, y + h - 1.0, w, 1.0, rgba(0, 255, 255, if focused { 220 } else { 110 }));
            gfx.fill_raw(x, y, 3.0, h, rgba(0, 255, 255, if focused { 240 } else { 140 }));
        }
        Skin::Cyber => {
            gfx.fill_raw(x + 3.0, y + 3.0, w, h, rgba(255, 0, 255, if focused { 150 } else { 90 }));
            gfx.fill_raw(x, y, w, h, fill);
            gfx.fill_raw(x, y, 3.0, h, rgba(0, 255, 0, 230));
        }
        Skin::Organic => {
            let r = h / 2.0;
            gfx.rounded_plain(x, y + 4.0, w, h, r, rgba(20, 83, 45, 60), false);
            gfx.rounded_plain(x, y, w, h, r, fill, false);
        }
        Skin::Glass => {
            let r = (h / 2.0).min(12.0);
            gfx.rounded_plain(x, y + 3.0, w, h, r, rgba(0, 0, 0, 45), false);
            gfx.blur_behind(x, y, w, h, r, 3);
            gfx.rounded_plain(x, y, w, h, r, rgba(255, 255, 255, if focused { 46 } else { 22 }), false);
            gfx.rounded_outline(x, y, w, h, r, 1.0, rgba(255, 255, 255, if focused { 150 } else { 70 }));
        }
    }
}

thread_local! {
    /// See-through selections drawn in the last moments: (x, y, w, h, when).
    static SELECTED: std::cell::RefCell<Vec<(f32, f32, f32, f32, Instant)>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn note_selection(x: f32, y: f32, w: f32, h: f32) {
    SELECTED.with(|v| {
        let mut v = v.borrow_mut();
        v.retain(|r| r.4.elapsed().as_millis() < 60 && (r.0, r.1) != (x, y));
        v.push((x, y, w, h, Instant::now()));
    });
}

/// Text drawn dark (meant for a white selection) inside a see-through Glass
/// selection is drawn white instead, so it reads on the glass.
pub fn text_on_selection(x: f32, y: f32, w: f32, h: f32, c: Color) -> Color {
    if current() != Skin::Glass || crate::settings::theme().light {
        return c;
    }
    let luma = c.r as f32 * 0.3 + c.g as f32 * 0.59 + c.b as f32 * 0.11;
    if luma > 90.0 || c.a < 120 {
        return c;
    }
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let inside = SELECTED.with(|v| v.borrow().iter().any(|r| r.4.elapsed().as_millis() < 60 && cx >= r.0 && cx <= r.0 + r.2 && cy >= r.1 && cy <= r.1 + r.3));
    if inside { Color::RGBA(255, 255, 255, c.a) } else { c }
}

/// Extra copies drawn under a line of text: (dx, dy, colour, added light). Only
/// headings and other large light text get them.
pub fn text_fx(px: f32, c: Color) -> Vec<(f32, f32, Color, bool)> {
    let skin = current();
    if skin == Skin::Lantern || skin == Skin::Organic || skin == Skin::Glass || px < 26.0 {
        return Vec::new();
    }
    let luma = c.r as f32 * 0.3 + c.g as f32 * 0.59 + c.b as f32 * 0.11;
    if luma < 140.0 || c.a < 120 {
        return Vec::new();
    }
    let a = c.a as f32 / 255.0;
    let t = now();
    match skin {
        Skin::Pixel => {
            let d = (px / 14.0).round().max(2.0);
            let acc = crate::settings::theme().accent;
            vec![(d, d, alpha(acc, a), false)]
        }
        Skin::Chroma => {
            // Steady split, with a short burst every few seconds.
            let burst = if (t % 3.2) < 0.18 { 3.0 } else { 1.0 };
            let d = (px / 24.0).max(1.5) * burst;
            vec![(-d, 0.0, alpha(rgba(255, 0, 0, 255), 0.85 * a), true), (d, 0.0, alpha(rgba(0, 255, 255, 255), 0.85 * a), true)]
        }
        Skin::Hud | Skin::Cyber => {
            let g = if skin == Skin::Hud { rgba(0, 255, 255, 255) } else { rgba(0, 255, 0, 255) };
            let r = (px / 18.0).max(1.5);
            let mut v: Vec<(f32, f32, Color, bool)> = (0..8)
                .map(|k| {
                    let ang = k as f32 * std::f32::consts::FRAC_PI_4;
                    (ang.cos() * r, ang.sin() * r, alpha(g, 0.16 * a), true)
                })
                .collect();
            if skin == Skin::Cyber && (t % 4.7) < 0.12 {
                v.push((-2.0, 0.0, alpha(rgba(255, 0, 255, 255), a), true));
                v.push((2.0, 0.0, alpha(rgba(0, 255, 255, 255), a), true));
            }
            v
        }
        _ => Vec::new(),
    }
}

/// How far the style's selection mark reaches outside the selected rect: the type
/// theme's edge is drawn beyond it.
pub fn selection_outset() -> f32 {
    match current() {
        Skin::Lantern | Skin::Glass => 0.0,
        Skin::Pixel => 12.0,
        Skin::Chroma => 12.0,
        Skin::Hud => 12.0,
        Skin::Cyber => 12.0,
        Skin::Organic => 8.0,
    }
}

/// Marks the selected rect, on top of it.
pub fn selection(gfx: &mut Gfx, x: f32, y: f32, w: f32, h: f32, radius: f32) {
    let t = now();
    match current() {
        Skin::Lantern => {}
        Skin::Pixel => {
            // A blinking 4 px white frame, 4 px out, in steps.
            if (t * 2.0) as u32 % 2 == 0 {
                frame(gfx, x - 8.0, y - 8.0, w + 16.0, h + 16.0, 4.0, rgba(255, 255, 255, 240));
            } else {
                frame(gfx, x - 8.0, y - 8.0, w + 16.0, h + 16.0, 4.0, rgba(255, 255, 0, 240));
            }
        }
        Skin::Chroma => {
            let j = if (t % 3.2) < 0.18 { 6.0 } else { 3.0 };
            frame(gfx, x - 4.0 - j, y - 4.0, w + 8.0, h + 8.0, 2.0, rgba(255, 0, 0, 200));
            frame(gfx, x - 4.0 + j, y - 4.0, w + 8.0, h + 8.0, 2.0, rgba(0, 255, 255, 200));
            frame(gfx, x - 4.0, y - 4.0, w + 8.0, h + 8.0, 2.0, rgba(255, 255, 255, 240));
        }
        Skin::Hud => {
            let p = 6.0 + (t * 3.0).sin() * 3.0;
            brackets(gfx, x - p, y - p, w + 2.0 * p, h + 2.0 * p, 22.0, 3.0, rgba(0, 255, 255, 240), true);
        }
        Skin::Cyber => {
            gfx.glow(x + w / 2.0, y + h / 2.0, w * 0.7, h * 0.7, rgba(0, 255, 0, 40), true);
            frame(gfx, x - 4.0, y - 4.0, w + 8.0, h + 8.0, 2.0, rgba(0, 255, 0, 255));
            gfx.fill_raw(x - 4.0, y - 10.0, 40.0f32.min(w), 4.0, rgba(255, 0, 255, 255));
        }
        Skin::Organic => {
            gfx.rounded_plain(x - 6.0, y - 6.0, w + 12.0, h + 12.0, radius + 6.0, rgba(34, 139, 34, 90), false);
        }
        Skin::Glass => {}
    }
}

/// The style's background, behind everything else on a screen.
pub fn backdrop(gfx: &mut Gfx) {
    let skin = current();
    if skin == Skin::Lantern {
        return;
    }
    let (sx, sy, sw, sh) = gfx.screen();
    let t = now();
    match skin {
        Skin::Lantern => {}
        Skin::Pixel => {
            // Square stars that blink on and off in steps.
            for i in 0..70u32 {
                let on = ((t * 1.5 + hash(i, 3) * 10.0) as u32 + i) % 4 != 0;
                if !on {
                    continue;
                }
                let size = if hash(i, 4) < 0.2 { 8.0 } else { 4.0 };
                let (x, y) = (sx + hash(i, 1) * sw, sy + hash(i, 2) * sh);
                let c = if hash(i, 5) < 0.3 { rgba(255, 255, 0, 150) } else { rgba(255, 255, 255, 110) };
                gfx.fill_raw((x / 4.0).floor() * 4.0, (y / 4.0).floor() * 4.0, size, size, c);
            }
            // A blocky ground line along the bottom.
            let mut x = sx;
            let mut k = 0u32;
            while x < sx + sw {
                let hgt = 8.0 + (hash(k, 9) * 3.0).floor() * 8.0;
                gfx.fill_raw(x, sy + sh - hgt, 16.0, hgt, rgba(24, 32, 168, 120));
                x += 16.0;
                k += 1;
            }
        }
        Skin::Chroma => {
            for i in 0..3u32 {
                let y = sy + ((t * (18.0 + i as f32 * 9.0) + hash(i, 7) * sh) % sh);
                gfx.fill_raw(sx, y, sw, 2.0, rgba(255, 0, 0, 22));
                gfx.fill_raw(sx, y + 3.0, sw, 2.0, rgba(0, 255, 255, 22));
            }
            // A glitch slice now and then.
            if (t % 5.3) < 0.15 {
                let y = sy + hash((t / 5.3) as u32, 8) * sh;
                gfx.fill_raw(sx + 40.0, y, sw * 0.6, 14.0, rgba(0, 255, 255, 30));
                gfx.fill_raw(sx + 10.0, y + 14.0, sw * 0.4, 6.0, rgba(255, 0, 0, 34));
            }
        }
        Skin::Hud => {
            let cell = 50.0;
            let mut x = 0.0;
            while x < sw {
                gfx.fill_raw(sx + x, sy, 1.0, sh, rgba(0, 255, 255, 12));
                x += cell;
            }
            let mut y = (sy / cell).floor() * cell;
            while y < sy + sh {
                gfx.fill_raw(sx, y, sw, 1.0, rgba(0, 255, 255, 12));
                y += cell;
            }
            let sweep = sy + (t * 90.0) % sh;
            gfx.grad_v(sx, sweep - 60.0, sw, 60.0, rgba(0, 255, 255, 255), 0, 18);
            gfx.fill_raw(sx, sweep, sw, 1.0, rgba(0, 255, 255, 40));
            brackets(gfx, sx + 24.0, sy + 24.0, sw - 48.0, sh - 48.0, 60.0, 2.0, rgba(0, 255, 255, 70), true);
        }
        Skin::Cyber => {
            // A neon horizon: a magenta haze and a grid running to it.
            let hy = sy + sh * 0.72;
            gfx.grad_v(sx, hy - 160.0, sw, 160.0, rgba(255, 0, 255, 255), 0, 26);
            gfx.fill_raw(sx, hy, sw, 2.0, rgba(255, 0, 255, 90));
            let ground = sy + sh - hy;
            for k in 1..9 {
                let f = (k as f32 / 9.0 + (t * 0.08) % (1.0 / 9.0)).powi(2);
                gfx.fill_raw(sx, hy + f * ground, sw, 1.0, rgba(255, 0, 255, (20.0 + 50.0 * f) as u8));
            }
            let cx = sx + sw / 2.0;
            for k in -12..=12 {
                let x0 = cx + k as f32 * 40.0;
                let x1 = cx + k as f32 * 260.0;
                let n = 24;
                for j in 0..n {
                    let f = j as f32 / n as f32;
                    gfx.fill_raw(x0 + (x1 - x0) * f, hy + f * ground, 2.0, ground / n as f32, rgba(255, 0, 255, (12.0 + 30.0 * f) as u8));
                }
            }
        }
        Skin::Organic => {
            let cols = [rgba(107, 142, 35, 34), rgba(34, 139, 34, 30), rgba(139, 69, 19, 20), rgba(218, 165, 32, 26)];
            for i in 0..6u32 {
                let rx = 160.0 + hash(i, 1) * 220.0;
                let ry = rx * (0.7 + hash(i, 2) * 0.3);
                let cx = sx + hash(i, 3) * sw + (t * 0.15 + i as f32).sin() * 60.0;
                let cy = sy + hash(i, 4) * sh + (t * 0.11 + i as f32 * 2.0).cos() * 40.0;
                gfx.rounded_plain(cx - rx, cy - ry, rx * 2.0, ry * 2.0, ry, cols[i as usize % 4], false);
            }
            // Two waves along the bottom.
            for (k, a) in [(0u32, 30u8), (1, 22)] {
                let base = sy + sh - 70.0 + k as f32 * 30.0;
                let mut x = sx;
                while x < sx + sw {
                    let y = base + ((x + t * 30.0 * (k as f32 + 1.0)) * 0.006 + k as f32).sin() * 18.0;
                    gfx.fill_span(x, x + 6.0, y, sy + sh, rgba(34, 139, 34, a));
                    x += 6.0;
                }
            }
        }
        // Soft colour drifting behind, for the glass to fog.
        Skin::Glass => {
            let tints = [rgba(110, 140, 255, 46), rgba(200, 120, 255, 36), rgba(80, 210, 220, 32), rgba(255, 160, 120, 26)];
            for (i, c) in tints.iter().enumerate() {
                let i = i as f32;
                let cx = sx + (0.15 + 0.25 * i) * sw + (t * 0.05 + i * 1.7).sin() * 160.0;
                let cy = sy + (0.35 + 0.3 * (i % 2.0)) * sh + (t * 0.04 + i).cos() * 110.0;
                gfx.glow(cx, cy, sw * 0.32, sh * 0.42, *c, false);
            }
        }
    }
}

/// Drawn over a whole screen, before its button hints: scanlines and flicker.
pub fn overlay(gfx: &mut Gfx) {
    let (step, c) = match current() {
        Skin::Chroma => (3, rgba(0, 0, 0, 34)),
        Skin::Cyber => (4, rgba(0, 255, 0, 10)),
        Skin::Hud => (4, rgba(0, 0, 0, 30)),
        _ => return,
    };
    // In window pixels, so the lines stay fine at any size.
    let (w, h) = gfx.view_px();
    gfx.canvas.set_blend_mode(sdl2::render::BlendMode::Blend);
    gfx.canvas.set_draw_color(c);
    let rects: Vec<sdl2::rect::Rect> = (0..h as i32).step_by(step).map(|y| sdl2::rect::Rect::new(0, y, w, 1)).collect();
    let _ = gfx.canvas.fill_rects(&rects);
    if current() == Skin::Chroma && (now() % 2.7) < 0.06 {
        gfx.canvas.set_draw_color(rgba(255, 255, 255, 10));
        let _ = gfx.canvas.fill_rect(sdl2::rect::Rect::new(0, 0, w, h));
    }
}
