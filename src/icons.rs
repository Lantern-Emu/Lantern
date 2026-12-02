//! Pictures for the Poké Bank and Pokédex buttons: a storage box and a Pokédex, drawn
//! for the theme and palette. Retro is the plain classic look (a red Pokédex, a white
//! taped box); Fairy turns them pink with a smiling face; each type theme puts its
//! emblem (a leaf, a flame…) on a sticker and the Pokédex screen.
//!
//! Like deco.rs, they're drawn once from signed-distance shapes, in a 100×100 design
//! space, at the size they're shown, and kept as textures.

use crate::deco::{self, poly, seg, Kind, Shape};
use crate::gfx::Gfx;
use crate::settings::Theme;
use image::{Rgba, RgbaImage};
use sdl2::render::Texture;
use std::cell::RefCell;
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Icon {
    /// The Poké Bank: a box.
    Bank,
    Pokedex,
}

/// The picture for a button label, if it has one and pictures are on.
pub fn for_label(label: &str) -> Option<Icon> {
    if !crate::settings::get().menu_pictures {
        return None;
    }
    match label {
        "Poké Bank" => Some(Icon::Bank),
        "Pokédex" => Some(Icon::Pokedex),
        _ => None,
    }
}

thread_local! {
    static CACHE: RefCell<HashMap<(Icon, &'static str, &'static str, u32), Texture>> = RefCell::new(HashMap::new());
}

/// Draws `icon` with its top-left at (x, y), `size` logical pixels square.
pub fn draw(gfx: &mut Gfx, icon: Icon, x: f32, y: f32, size: f32) {
    let px = ((size * gfx.s).round() as u32).clamp(8, 512);
    let kind = deco::current();
    let th = crate::settings::theme();
    let key = (icon, kind_name(kind), th.name, px);
    let r = gfx.r(x, y, size, size);
    CACHE.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 40 {
            m.clear();
        }
        if !m.contains_key(&key) {
            if let Some(t) = crate::gfx::texture_from_rgba(&gfx.tc, &render(icon, kind, &th, px)) {
                m.insert(key, t);
            }
        }
        if let Some(t) = m.get(&key) {
            let _ = gfx.canvas.copy(t, None, r);
        }
    });
}

fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Classic => "classic",
        Kind::Grass => "grass",
        Kind::Fire => "fire",
        Kind::Water => "water",
        Kind::Electric => "electric",
        Kind::Ice => "ice",
        Kind::Ghost => "ghost",
        Kind::Steel => "steel",
        Kind::Dragon => "dragon",
        Kind::Fairy => "fairy",
    }
}

// ---- a tiny painter ---------------------------------------------------------------

type C = [u8; 3];

struct Paint {
    img: RgbaImage,
    /// Design units per pixel.
    unit: f32,
}

impl Paint {
    fn new(px: u32) -> Self {
        Paint { img: RgbaImage::from_pixel(px, px, Rgba([0, 0, 0, 0])), unit: 100.0 / px as f32 }
    }

    /// Coverage from `f` (alpha 0..1 at a design-space point), painted over.
    fn cover(&mut self, c: C, a: f32, f: impl Fn(f32, f32) -> f32) {
        let u = self.unit;
        for (px, py, p) in self.img.enumerate_pixels_mut() {
            let cov = f((px as f32 + 0.5) * u, (py as f32 + 0.5) * u).clamp(0.0, 1.0) * a;
            if cov <= 0.0 {
                continue;
            }
            let da = p.0[3] as f32 / 255.0;
            let oa = cov + da * (1.0 - cov);
            for k in 0..3 {
                let v = (c[k] as f32 * cov + p.0[k] as f32 * da * (1.0 - cov)) / oa.max(1e-6);
                p.0[k] = v.round() as u8;
            }
            p.0[3] = (oa * 255.0).round() as u8;
        }
    }

    /// A signed-distance shape (negative inside), anti-aliased.
    fn fill(&mut self, c: C, d: impl Fn(f32, f32) -> f32) {
        let u = self.unit;
        self.cover(c, 1.0, |x, y| 0.5 - d(x, y) / u);
    }

    /// A shape with an outline of width `w` round it.
    fn shape(&mut self, fill: C, line: C, w: f32, d: impl Fn(f32, f32) -> f32) {
        self.fill(line, |x, y| d(x, y) - w);
        self.fill(fill, d);
    }

    /// One of deco's sprites, centred at (cx, cy), `s` across.
    fn sprite(&mut self, shape: Shape, cx: f32, cy: f32, s: f32, c: C) {
        let u = self.unit;
        let n = s / u;
        self.cover(c, 1.0, |x, y| {
            let (uu, vv) = ((x - cx) / s + 0.5, (y - cy) / s + 0.5);
            if !(0.0..=1.0).contains(&uu) || !(0.0..=1.0).contains(&vv) {
                return 0.0;
            }
            deco::shade(shape, uu, vv, n, n).1
        });
    }
}

fn circle(cx: f32, cy: f32, r: f32) -> impl Fn(f32, f32) -> f32 {
    move |x, y| ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - r
}

fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32) -> impl Fn(f32, f32) -> f32 {
    move |x, y| (((x - cx) / rx).powi(2) + ((y - cy) / ry).powi(2)).sqrt() * rx.min(ry) - rx.min(ry)
}

fn rect(x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> impl Fn(f32, f32) -> f32 {
    move |x, y| {
        let (cx, cy, hx, hy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0, (x1 - x0) / 2.0 - r, (y1 - y0) / 2.0 - r);
        let qx = (x - cx).abs() - hx;
        let qy = (y - cy).abs() - hy;
        (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r
    }
}

fn polygon(pts: &'static [(f32, f32)]) -> impl Fn(f32, f32) -> f32 {
    move |x, y| poly(x, y, pts)
}

fn mix(a: C, b: C, t: f32) -> C {
    [0, 1, 2].map(|k| (a[k] as f32 + (b[k] as f32 - a[k] as f32) * t).round() as u8)
}

fn dark(c: C, f: f32) -> C {
    mix(c, [0, 0, 0], f)
}

fn light(c: C, f: f32) -> C {
    mix(c, [255, 255, 255], f)
}

fn rgb(c: sdl2::pixels::Color) -> C {
    [c.r, c.g, c.b]
}

/// The theme's emblem and its colour (None for Classic).
fn emblem(k: Kind) -> Option<(Shape, C)> {
    Some(match k {
        Kind::Classic => return None,
        Kind::Grass => (Shape::Leaf, [86, 176, 72]),
        Kind::Fire => (Shape::Flame, [240, 104, 40]),
        Kind::Water => (Shape::Flame, [64, 150, 235]),
        Kind::Electric => (Shape::Bolt, [246, 200, 30]),
        Kind::Ice => (Shape::Flake, [110, 190, 235]),
        Kind::Ghost => (Shape::GhostChip, [150, 110, 220]),
        Kind::Steel => (Shape::Nut, [150, 166, 186]),
        Kind::Dragon => (Shape::Scale, [96, 88, 220]),
        Kind::Fairy => (Shape::Heart, [244, 104, 160]),
    })
}

fn render(icon: Icon, k: Kind, th: &Theme, px: u32) -> RgbaImage {
    let mut p = Paint::new(px);
    // Outlines stay at least about a pixel wide at small sizes.
    let lw = (2.2f32).max(p.unit * 1.1);
    match icon {
        Icon::Bank => bank(&mut p, k, th, lw),
        Icon::Pokedex => dex(&mut p, k, th, lw),
    }
    p.img
}

// ---- the box ----------------------------------------------------------------------

fn bank(p: &mut Paint, k: Kind, th: &Theme, lw: f32) {
    let retro = th.name == "Retro";
    let accent = rgb(th.accent);
    let cardboard: C = [214, 150, 92];
    let base = if retro {
        [252, 252, 250]
    } else {
        match k {
            Kind::Fairy => mix([250, 186, 210], accent, 0.12),
            Kind::Ghost => mix(cardboard, [150, 112, 220], 0.5),
            Kind::Classic => mix(cardboard, accent, 0.15),
            _ => mix(mix(cardboard, emblem(k).map(|e| e.1).unwrap_or(accent), 0.22), accent, 0.1),
        }
    };
    let line = if retro {
        [38, 40, 48]
    } else if k == Kind::Fairy {
        [150, 80, 110]
    } else {
        dark(base, 0.62)
    };
    let side = if retro { [226, 226, 222] } else { dark(base, 0.14) };
    let top = if retro { [242, 242, 238] } else { light(base, 0.22) };

    if retro {
        // A plain closed box, taped shut (like a line drawing).
        p.shape(top, line, lw, polygon(&[(8.0, 40.0), (48.0, 30.0), (93.0, 38.0), (54.0, 50.0)]));
        p.shape(base, line, lw, polygon(&[(8.0, 40.0), (54.0, 50.0), (54.0, 94.0), (8.0, 82.0)]));
        p.shape(side, line, lw, polygon(&[(54.0, 50.0), (93.0, 38.0), (93.0, 80.0), (54.0, 94.0)]));
        let tape: C = [214, 196, 150];
        p.shape(tape, line, lw * 0.6, polygon(&[(26.0, 44.0), (36.0, 46.6), (75.0, 35.4), (65.0, 33.6)]));
        p.shape(tape, line, lw * 0.6, polygon(&[(26.0, 44.0), (36.0, 46.6), (36.0, 60.0), (26.0, 57.6)]));
    } else {
        // An open box, its flaps folded out.
        p.shape(top, line, lw, polygon(&[(8.0, 40.0), (48.0, 30.0), (41.0, 15.0), (1.0, 26.0)]));
        p.shape(top, line, lw, polygon(&[(48.0, 30.0), (93.0, 38.0), (99.0, 24.0), (55.0, 16.0)]));
        p.shape(dark(base, 0.5), line, lw, polygon(&[(8.0, 40.0), (48.0, 30.0), (93.0, 38.0), (54.0, 50.0)]));
        // The back walls inside, catching some light.
        p.fill(dark(base, 0.3), polygon(&[(9.5, 40.5), (48.0, 31.4), (91.0, 38.6), (48.0, 36.5)]));
        p.shape(base, line, lw, polygon(&[(8.0, 40.0), (54.0, 50.0), (54.0, 94.0), (8.0, 82.0)]));
        p.shape(side, line, lw, polygon(&[(54.0, 50.0), (93.0, 38.0), (93.0, 80.0), (54.0, 94.0)]));
        p.shape(top, line, lw, polygon(&[(8.0, 40.0), (54.0, 50.0), (47.0, 61.0), (1.0, 50.0)]));
        p.shape(light(base, 0.1), line, lw, polygon(&[(54.0, 50.0), (93.0, 38.0), (99.0, 49.0), (61.0, 62.0)]));
    }

    // The front face runs from (8, 40–82) to (54, 50–94); y climbs 0.22 per x.
    let fy = |x: f32, y: f32| (x, y + (x - 8.0) * 0.22);
    match k {
        Kind::Fairy => {
            // A smiling face with rosy cheeks, and a heart sticker on the side.
            let ink = [90, 52, 60];
            for ex in [22.0, 40.0] {
                let (x, y) = fy(ex, 64.0);
                p.fill(ink, circle(x, y, 3.0));
                p.fill([255, 255, 255], circle(x - 0.9, y - 1.0, 0.9));
            }
            let (mx, my) = fy(31.0, 66.0);
            p.fill(ink, move |x, y| {
                let d = ((x - mx).powi(2) + (y - my).powi(2)).sqrt();
                let ring = (d - 3.0).abs() - 0.9;
                if y < my { ring.max(my - y) } else { ring }
            });
            for bx in [17.0, 46.0] {
                let (x, y) = fy(bx, 70.0);
                p.cover([255, 140, 160], 0.75, move |px, py| 1.0 - (((px - x) / 5.0).powi(2) + ((py - y) / 3.2).powi(2)).sqrt());
            }
            sticker(p, Shape::Heart, [244, 96, 150], 74.0, 64.0, 18.0, None, line, lw);
            p.fill([255, 236, 160], move |x, y| poly(x, y, &[(83.0, 50.0), (84.2, 53.0), (87.0, 54.0), (84.2, 55.0), (83.0, 58.0), (81.8, 55.0), (79.0, 54.0), (81.8, 53.0)]));
        }
        Kind::Classic => {
            // "This way up", and a label in the palette's colour.
            let arrow: C = if retro { [40, 40, 48] } else { dark(base, 0.55) };
            let (ax, ay) = fy(30.0, 70.0);
            p.fill(arrow, move |x, y| {
                let shaft = seg(x, y, ax, ay - 6.0, ax, ay + 12.0) - 2.6;
                let head = poly(x, y, &[(ax - 7.0, ay - 3.0), (ax, ay - 13.0), (ax + 7.0, ay - 3.0)]);
                shaft.min(head)
            });
            let lab = if retro { [96, 160, 230] } else { light(accent, 0.25) };
            p.shape(lab, line, lw * 0.7, polygon(&[(66.0, 54.0), (84.0, 48.5), (84.0, 64.0), (66.0, 69.5)]));
        }
        _ => {
            if let Some((shape, c)) = emblem(k) {
                let (x, y) = fy(31.0, 64.0);
                sticker(p, shape, c, x, y, 26.0, Some([255, 255, 250]), line, lw);
            }
            if k == Kind::Ghost && !retro {
                // Two hollow eyes peering out of the side.
                for ex in [67.0, 79.0] {
                    let y = 62.0 - (ex - 54.0) * 0.3;
                    p.fill([40, 24, 60], ellipse(ex, y, 2.6, 4.2));
                }
            }
        }
    }
}

/// A round sticker with `shape` on it (or the shape alone without a backing).
#[allow(clippy::too_many_arguments)]
fn sticker(p: &mut Paint, shape: Shape, c: C, x: f32, y: f32, s: f32, back: Option<C>, line: C, lw: f32) {
    if let Some(b) = back {
        p.shape(b, line, lw * 0.7, circle(x, y, s * 0.5));
    }
    let k = if back.is_some() { 0.72 } else { 1.0 };
    p.sprite(shape, x, y, s * k, c);
}

// ---- the Pokédex ------------------------------------------------------------------

fn dex(p: &mut Paint, k: Kind, th: &Theme, lw: f32) {
    let retro = th.name == "Retro";
    let accent = rgb(th.accent);
    let body: C = if retro {
        [222, 44, 56]
    } else {
        match k {
            Kind::Fairy => [246, 140, 182],
            Kind::Classic => accent,
            _ => mix(accent, emblem(k).map(|e| e.1).unwrap_or(accent), 0.35),
        }
    };
    let line = if k == Kind::Fairy && !retro { [140, 60, 96] } else { dark(body, 0.6) };
    let hinge = dark(body, 0.22);
    let lens: C = match k {
        Kind::Fairy if !retro => [255, 214, 232],
        _ => [92, 150, 232],
    };

    // The case: the top-left part stands taller, and the hinge runs down the right.
    p.shape(body, line, lw, |x, y| {
        let main = rect(10.0, 18.0, 90.0, 96.0, 5.0)(x, y);
        let top = rect(10.0, 4.0, 52.0, 30.0, 5.0)(x, y);
        let ramp = poly(x, y, &[(46.0, 4.0), (52.0, 4.0), (66.0, 18.0), (60.0, 30.0), (46.0, 30.0)]);
        main.min(top).min(ramp)
    });
    p.fill(hinge, rect(82.0, 19.5, 88.5, 94.5, 2.0));
    p.fill(light(body, 0.25), move |x, y| poly(x, y, &[(12.0, 7.0), (14.0, 6.0), (14.0, 92.0), (12.0, 92.0)]));
    // The line where the top part steps down.
    p.fill(line, |x, y| seg(x, y, 10.0, 31.0, 54.0, 31.0).min(seg(x, y, 54.0, 31.0, 60.0, 31.0)) - 0.9);
    // The big lens and three small lights.
    p.shape([250, 250, 250], line, lw * 0.7, circle(22.0, 17.0, 9.5));
    p.fill(lens, circle(22.0, 17.0, 7.0));
    p.fill(light(lens, 0.6), circle(19.5, 14.5, 2.2));
    for (i, c) in [[232u8, 52, 52], [250, 214, 60], [80, 200, 100]].iter().enumerate() {
        p.shape(*c, line, lw * 0.5, circle(37.0 + i as f32 * 6.0, 11.0, 2.3));
    }
    // The screen.
    p.shape([224, 224, 222], line, lw * 0.8, rect(18.0, 38.0, 76.0, 72.0, 3.0));
    let (scr, glow) = match k {
        _ if retro => ([62, 64, 72], None),
        Kind::Fairy => ([255, 222, 236], Some([255, 200, 222])),
        Kind::Ghost => ([44, 34, 66], None),
        Kind::Classic => ([132, 196, 96], None),
        _ => ([56, 60, 70], None),
    };
    p.fill(scr, rect(23.0, 42.0, 71.0, 67.0, 1.5));
    if let Some(g) = glow {
        p.cover(g, 0.8, |x, y| 1.0 - (((x - 47.0) / 20.0).powi(2) + ((y - 54.0) / 10.0).powi(2)).sqrt());
    }
    match k {
        Kind::Fairy if !retro => {
            // A happy face on the screen.
            let ink = [120, 50, 86];
            p.fill(ink, circle(40.0, 52.0, 2.2));
            p.fill(ink, circle(54.0, 52.0, 2.2));
            p.fill(ink, |x, y| {
                let d = ((x - 47.0).powi(2) + (y - 55.0).powi(2)).sqrt();
                let ring = (d - 3.2).abs() - 0.8;
                if y < 55.0 { ring.max(55.0 - y) } else { ring }
            });
            p.cover([255, 140, 170], 0.7, |x, y| 1.0 - (((x - 35.0) / 3.5).powi(2) + ((y - 57.0) / 2.2).powi(2)).sqrt());
            p.cover([255, 140, 170], 0.7, |x, y| 1.0 - (((x - 59.0) / 3.5).powi(2) + ((y - 57.0) / 2.2).powi(2)).sqrt());
        }
        _ => {
            if let Some((shape, c)) = emblem(k) {
                p.sprite(shape, 47.0, 54.5, 20.0, c);
            } else {
                // A glint on a plain screen.
                p.fill(light(scr, 0.4), polygon(&[(26.0, 45.0), (34.0, 45.0), (27.0, 53.0), (26.0, 53.0)]));
            }
        }
    }
    // A speaker grille, and the buttons below.
    for i in 0..3 {
        let y = 64.5 + i as f32 * 2.0;
        p.fill([150, 150, 150], move |x, yy| seg(x, yy, 60.0, y, 69.0, y) - 0.45);
    }
    let blue: C = if k == Kind::Fairy && !retro { [255, 236, 246] } else { [92, 140, 226] };
    p.shape(blue, line, lw * 0.6, circle(23.0, 83.0, 5.5));
    p.shape([232, 52, 52], line, lw * 0.5, rect(33.0, 77.0, 43.0, 80.5, 1.7));
    p.shape([80, 200, 100], line, lw * 0.5, rect(46.0, 77.0, 56.0, 80.5, 1.7));
    p.shape([60, 130, 70], line, lw * 0.6, rect(33.0, 84.0, 54.0, 92.0, 2.0));
    p.shape(blue, line, lw * 0.6, |x, y| rect(61.0, 81.0, 79.0, 87.0, 1.0)(x, y).min(rect(67.0, 75.0, 73.0, 93.0, 1.0)(x, y)));
    if k == Kind::Fairy && !retro {
        p.sprite(Shape::Heart, 70.0, 84.0, 7.0, [244, 96, 150]);
    }
}

#[cfg(test)]
mod sheet {
    /// Every picture for every theme and palette: LANTERN_ICON_OUT=path cargo test icon_sheet -- --ignored
    #[test]
    #[ignore]
    fn icon_sheet() {
        use super::*;
        use crate::settings::PALETTES;
        let Ok(out) = std::env::var("LANTERN_ICON_OUT") else { return };
        let kinds = [Kind::Classic, Kind::Grass, Kind::Fire, Kind::Water, Kind::Electric, Kind::Ice, Kind::Ghost, Kind::Steel, Kind::Fairy, Kind::Dragon];
        let (cell, sz) = (140u32, 120u32);
        let mut img = RgbaImage::from_pixel(kinds.len() as u32 * 2 * cell, PALETTES.len() as u32 * cell, Rgba([0, 0, 0, 255]));
        for (r, th) in PALETTES.iter().enumerate() {
            for (c, k) in kinds.iter().enumerate() {
                for (j, icon) in [Icon::Bank, Icon::Pokedex].iter().enumerate() {
                    let x = (c as u32 * 2 + j as u32) * cell;
                    let y = r as u32 * cell;
                    for py in 0..cell {
                        for pxl in 0..cell {
                            img.put_pixel(x + pxl, y + py, Rgba([th.bg.r, th.bg.g, th.bg.b, 255]));
                        }
                    }
                    image::imageops::overlay(&mut img, &render(*icon, *k, th, sz), (x + 10) as i64, (y + 10) as i64);
                }
            }
        }
        img.save(out).unwrap();
    }
}
