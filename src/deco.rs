//! Themes: decorations drawn over the palette, built from parts you can mix.
//!
//! A theme is a set of choices:
//! - what grows around whatever is selected (`Edge`: vines, flames, chains…),
//! - what runs under the selected game's title (also an `Edge`),
//! - the shape of the button chips (`Chip`: leaf, flame, riveted plate…),
//! - what drifts across the background (`Back`: falling leaves, embers, snow…),
//! - how much of it there is, and how fast it moves.
//!
//! Presets (Grass, Fire, Water, Electric, Ice, Ghost, Steel, Fairy, Dragon) set all of them
//! with a matching palette (`settings.style`); changing a part makes the theme Custom,
//! and the parts are kept in `settings.fx_*`.
//!
//! Every shape is drawn in code: a sprite rendered once from signed-distance shapes
//! (outlines, highlights, gradients, four samples a pixel), then scaled, turned and
//! tinted as it's drawn. On dark palettes flames, sparks and glows are added light;
//! on light palettes they're painted, so they still show. Nothing is downloaded.

use crate::gfx::Gfx;
use image::{Rgba, RgbaImage};
use sdl2::pixels::Color;
use sdl2::render::BlendMode;
use std::cell::RefCell;
use std::collections::HashMap;
use std::f32::consts::PI;
use std::sync::OnceLock;
use std::time::Instant;

// ---- the parts -------------------------------------------------------------------

/// What grows around the selection, or along a title.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Edge {
    None,
    Vines,
    Flames,
    Bubbles,
    Lightning,
    Frost,
    Wisps,
    Chains,
    Hearts,
    Sparkles,
    Scales,
}

/// Button-chip shapes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Chip {
    Pill,
    Leaf,
    Flame,
    Bubble,
    Bolt,
    Crystal,
    Ghost,
    Plate,
    Puffy,
    Lace,
    Scale,
}

/// What drifts across the background.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Back {
    None,
    Leaves,
    Embers,
    Bubbles,
    Sparks,
    Snow,
    Fog,
    Glints,
    Hearts,
    Petals,
    Dragon,
}

/// (setting value, name shown, part).
pub const EDGES: [(&str, &str, Edge); 11] = [
    ("none", "Nothing", Edge::None),
    ("vines", "Vines", Edge::Vines),
    ("flames", "Flames", Edge::Flames),
    ("bubbles", "Bubbles", Edge::Bubbles),
    ("lightning", "Lightning", Edge::Lightning),
    ("frost", "Frost", Edge::Frost),
    ("wisps", "Wisps", Edge::Wisps),
    ("chains", "Chains", Edge::Chains),
    ("hearts", "Hearts and a bow", Edge::Hearts),
    ("sparkles", "Sparkles", Edge::Sparkles),
    ("scales", "Dragon scales", Edge::Scales),
];

pub const CHIPS: [(&str, &str, Chip); 11] = [
    ("pill", "Round", Chip::Pill),
    ("leaf", "Leaves", Chip::Leaf),
    ("flame", "Flames", Chip::Flame),
    ("bubble", "Bubbles", Chip::Bubble),
    ("bolt", "Lightning", Chip::Bolt),
    ("crystal", "Ice crystals", Chip::Crystal),
    ("ghost", "Ghosts", Chip::Ghost),
    ("plate", "Riveted steel", Chip::Plate),
    ("puffy", "Puffy, with a heart", Chip::Puffy),
    ("lace", "Lace", Chip::Lace),
    ("scale", "Dragon scales", Chip::Scale),
];

pub const BACKS: [(&str, &str, Back); 11] = [
    ("none", "Nothing", Back::None),
    ("leaves", "Falling leaves", Back::Leaves),
    ("embers", "Embers", Back::Embers),
    ("bubbles", "Bubbles", Back::Bubbles),
    ("sparks", "Sparks", Back::Sparks),
    ("snow", "Snow", Back::Snow),
    ("fog", "Fog", Back::Fog),
    ("glints", "Metal glints", Back::Glints),
    ("hearts", "Hearts and sparkles", Back::Hearts),
    ("petals", "Blossom petals", Back::Petals),
    ("dragon", "A dragon in flight", Back::Dragon),
];

/// (setting value, name shown).
pub const AMOUNTS: [(&str, &str); 3] = [("light", "Light"), ("normal", "Normal"), ("lush", "Lush")];
pub const MOTIONS: [(&str, &str); 3] = [("full", "Full"), ("calm", "Calm"), ("still", "Still")];

/// A preset: every part, and the palette it brings.
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub palette: &'static str,
    pub select: &'static str,
    pub title: &'static str,
    pub chip: &'static str,
    pub back: &'static str,
}

const fn pre(id: &'static str, name: &'static str, palette: &'static str, select: &'static str, title: &'static str, chip: &'static str, back: &'static str) -> Preset {
    Preset { id, name, palette, select, title, chip, back }
}

/// The presets, then Custom (shown when the parts match none of them).
pub const PRESETS: [Preset; 12] = [
    pre("classic", "Classic", "", "none", "none", "pill", "none"),
    pre("grass", "Grass", "Forest", "vines", "vines", "leaf", "leaves"),
    pre("fire", "Fire", "Ember", "flames", "flames", "flame", "embers"),
    pre("water", "Water", "Ocean", "bubbles", "bubbles", "bubble", "bubbles"),
    pre("electric", "Electric", "Volt", "lightning", "lightning", "bolt", "sparks"),
    pre("ice", "Ice", "Glacier", "frost", "frost", "crystal", "snow"),
    pre("ghost", "Ghost", "Grape", "wisps", "wisps", "ghost", "fog"),
    pre("steel", "Steel", "Steel", "chains", "chains", "plate", "glints"),
    pre("fairy", "Fairy", "Blossom", "hearts", "hearts", "puffy", "hearts"),
    pre("dragon", "Dragon", "Dragon", "scales", "scales", "scale", "dragon"),
    pre("custom", "Custom", "", "", "", "", ""),
    // Older settings files named the theme by type only; these keep them working.
    pre("", "Classic", "", "none", "none", "pill", "none"),
];

/// The type a theme looks most like (the Bank and Dex pictures follow it).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Kind {
    Classic,
    Grass,
    Fire,
    Water,
    Electric,
    Ice,
    Ghost,
    Steel,
    Fairy,
    Dragon,
}

/// The preset (or the custom parts) in effect.
fn parts(s: &crate::settings::Settings) -> (String, String, String, String) {
    match PRESETS.iter().find(|p| p.id == s.style && p.id != "custom" && !p.id.is_empty()) {
        Some(p) => (p.select.into(), p.title.into(), p.chip.into(), p.back.into()),
        None if s.style == "custom" => (s.fx_select.clone(), s.fx_title.clone(), s.fx_chip.clone(), s.fx_back.clone()),
        None => ("none".into(), "none".into(), "pill".into(), "none".into()),
    }
}

/// The choices in effect.
#[derive(Clone, Copy)]
pub struct Look {
    pub select: Edge,
    pub title: Edge,
    pub chip: Chip,
    pub back: Back,
    /// How many leaves, sparkles and particles: 0.5, 1 or 1.8.
    pub amount: f32,
    /// Animation speed: 1, 0.4 or 0 (still).
    pub motion: f32,
}

pub fn look() -> Look {
    let s = crate::settings::get();
    let (sel, title, chip, back) = parts(&s);
    let edge = |v: &str| EDGES.iter().find(|e| e.0 == v).map(|e| e.2).unwrap_or(Edge::None);
    Look {
        select: edge(&sel),
        title: edge(&title),
        chip: CHIPS.iter().find(|c| c.0 == chip).map(|c| c.2).unwrap_or(Chip::Pill),
        back: BACKS.iter().find(|b| b.0 == back).map(|b| b.2).unwrap_or(Back::None),
        amount: match s.fx_amount.as_str() {
            "light" => 0.5,
            "lush" => 1.8,
            _ => 1.0,
        },
        motion: match s.fx_motion.as_str() {
            "calm" => 0.4,
            "still" => 0.0,
            _ => 1.0,
        },
    }
}

/// The type the theme looks most like: the preset's, or for Custom, its chips'.
pub fn current() -> Kind {
    let s = crate::settings::get();
    let id = if s.style == "custom" { CHIPS.iter().find(|c| c.0 == s.fx_chip).map(|c| c.0).unwrap_or("pill") } else { s.style.as_str() };
    match id {
        "grass" | "leaf" => Kind::Grass,
        "fire" | "flame" => Kind::Fire,
        "water" | "bubble" => Kind::Water,
        "electric" | "bolt" => Kind::Electric,
        "ice" | "crystal" => Kind::Ice,
        "ghost" => Kind::Ghost,
        "steel" | "plate" => Kind::Steel,
        "fairy" | "puffy" | "lace" => Kind::Fairy,
        "dragon" | "scale" => Kind::Dragon,
        _ => Kind::Classic,
    }
}

/// Picks a preset: its parts and its palette.
pub fn apply_preset(s: &mut crate::settings::Settings, id: &str) {
    let Some(p) = PRESETS.iter().find(|p| p.id == id && p.id != "custom" && !p.id.is_empty()) else { return };
    s.style = p.id.into();
    s.fx_select = p.select.into();
    s.fx_title = p.title.into();
    s.fx_chip = p.chip.into();
    s.fx_back = p.back.into();
    if !p.palette.is_empty() {
        s.theme = p.palette.into();
    }
}

/// Which part of a theme: 0 selection, 1 title, 2 chips, 3 background.
pub fn set_part(s: &mut crate::settings::Settings, part: usize, value: &str) {
    let (a, b, c, d) = parts(s);
    s.fx_select = a;
    s.fx_title = b;
    s.fx_chip = c;
    s.fx_back = d;
    match part {
        0 => s.fx_select = value.into(),
        1 => s.fx_title = value.into(),
        2 => s.fx_chip = value.into(),
        _ => s.fx_back = value.into(),
    }
    // Back to a preset if the parts now match one exactly.
    s.style = PRESETS
        .iter()
        .find(|p| p.id != "custom" && !p.id.is_empty() && p.select == s.fx_select && p.title == s.fx_title && p.chip == s.fx_chip && p.back == s.fx_back)
        .map(|p| p.id)
        .unwrap_or("custom")
        .into();
}

/// The current parts' setting values: (selection, title, chips, background).
pub fn part_values(s: &crate::settings::Settings) -> (String, String, String, String) {
    parts(s)
}

pub fn preset_name(s: &crate::settings::Settings) -> &'static str {
    PRESETS.iter().find(|p| p.id == s.style && !p.id.is_empty()).map(|p| p.name).unwrap_or("Classic")
}

// ---- time and randomness ---------------------------------------------------------

/// Animation time in seconds: real time scaled by Motion (Still stops it).
fn now() -> f32 {
    static START: OnceLock<Instant> = OnceLock::new();
    static CLOCK: std::sync::Mutex<(f32, f32)> = std::sync::Mutex::new((0.0, 0.0));
    let real = START.get_or_init(Instant::now).elapsed().as_secs_f32();
    let speed = look().motion;
    // Integrated, so changing the speed doesn't make everything jump.
    let mut c = CLOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dt = (real - c.0).clamp(0.0, 0.25);
    c.0 = real;
    c.1 += dt * speed;
    c.1 + 7.3
}

/// A repeatable pseudo-random number in 0..1 for (i, salt).
fn rnd(i: u32, salt: u32) -> f32 {
    let mut h = i.wrapping_mul(0x9E37_79B9) ^ salt.wrapping_mul(0x85EB_CA6B) ^ 0x68E3_1DA4;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h & 0xFFFF) as f32 / 65535.0
}

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color::RGBA(r, g, b, a)
}

fn fade(c: Color, a: f32) -> Color {
    Color::RGBA(c.r, c.g, c.b, (c.a as f32 * a.clamp(0.0, 1.0)) as u8)
}

// ---- shape maths -------------------------------------------------------------------

fn smooth(d: f32, aa: f32) -> f32 {
    (0.5 - d / aa).clamp(0.0, 1.0)
}

pub(crate) fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    b + (a - b) * h - k * h * (1.0 - h)
}

pub(crate) fn seg(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let t = (((px - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
    ((px - ax - t * dx).powi(2) + (py - ay - t * dy).powi(2)).sqrt()
}

/// Signed distance to a polygon (negative inside).
pub(crate) fn poly(px: f32, py: f32, pts: &[(f32, f32)]) -> f32 {
    let mut d = f32::MAX;
    let mut inside = false;
    let n = pts.len();
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        d = d.min(seg(px, py, a.0, a.1, b.0, b.1));
        if (a.1 > py) != (b.1 > py) && px < (b.0 - a.0) * (py - a.1) / (b.1 - a.1) + a.0 {
            inside = !inside;
        }
    }
    if inside { -d } else { d }
}

/// Rounded box centred at 0, half-size (hx, hy), corner radius r.
fn rbox(x: f32, y: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = x.abs() - hx + r;
    let qy = y.abs() - hy + r;
    (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r
}

/// A teardrop flame: a circle of radius r at (cx, cy) drawn up to a point at (cx, top).
pub(crate) fn flame(x: f32, y: f32, cx: f32, cy: f32, r: f32, top: f32) -> f32 {
    let circle = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - r;
    let tip = poly(x, y, &[(cx - r * 0.95, cy), (cx + (top - cy) * -0.08, top), (cx + r * 0.95, cy)]);
    smin(circle, tip, 0.18)
}

/// A pointed leaf along x (a lens) of half-thickness k.
fn lens(x: f32, y: f32, k: f32) -> f32 {
    let r = (1.0 + k * k) / (2.0 * k);
    (x * x + (y.abs() + (r - k)).powi(2)).sqrt() - r
}

/// A heart centred at 0 (point down), about 1 across.
fn heart(x: f32, y: f32) -> f32 {
    let (qx, qy) = (x.abs(), y + 0.1);
    let lobe = ((qx - 0.42).powi(2) + (qy + 0.25).powi(2)).sqrt() - 0.46;
    let inside = (-0.2..=0.9).contains(&qy) && qx <= 0.86 * (0.9 - qy) / 1.1;
    let e = seg(qx, qy, 0.0, -0.2, 0.86, -0.2).min(seg(qx, qy, 0.86, -0.2, 0.0, 0.9));
    smin(lobe, if inside { -e } else { e }, 0.08)
}

fn mixc(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn c3(r: u8, g: u8, b: u8) -> [f32; 3] {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
}

/// Polished steel from the top (t = 0) to the bottom (t = 1), lightly brushed.
fn metal(t: f32, x: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    let base = if t < 0.35 {
        mixc(c3(238, 242, 248), c3(168, 176, 190), t / 0.35)
    } else if t < 0.55 {
        mixc(c3(168, 176, 190), c3(118, 126, 140), (t - 0.35) / 0.2)
    } else {
        mixc(c3(118, 126, 140), c3(66, 72, 86), (t - 0.55) / 0.45)
    };
    let brush = ((x * 90.0).sin() * 0.5 + 0.5) * 0.04;
    [base[0] + brush, base[1] + brush, base[2] + brush]
}

// ---- sprites -----------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Shape {
    Disc,
    Glow,
    Leaf,
    Flower,
    Bud,
    Curl,
    Flame,
    Bubble,
    Spark,
    Bolt,
    Flake,
    Shard,
    Wisp,
    Ghost,
    LinkFace,
    LinkEdge,
    Nut,
    Heart,
    Bow,
    Petal,
    Scale,
    Rock,
    Ring,
    Crack,
    // Controller button icons for the hints (drawn in the hint's ink).
    IconMenu,
    IconView,
    IconPlus,
    IconMinus,
    IconHome,
    IconShare,
    IconGuide,
    /// A d-pad with these arms lit: bit 0 up, 1 down, 2 left, 3 right.
    Dpad(u8),
    // Chip shapes, made at the chip's own size.
    LeafChip,
    FlameChip,
    BubbleChip,
    BoltChip,
    CrystalChip,
    GhostChip,
    PlateChip,
    LaceChip,
    ScaleChip,
}

impl Shape {
    /// Interface pieces (button icons): never dimmed with the decorations.
    fn is_ui(self) -> bool {
        self.is_chip() || matches!(self, Shape::IconMenu | Shape::IconView | Shape::IconPlus | Shape::IconMinus | Shape::IconHome | Shape::IconShare | Shape::IconGuide | Shape::Dpad(_))
    }

    fn is_chip(self) -> bool {
        matches!(self, Shape::LeafChip | Shape::FlameChip | Shape::BubbleChip | Shape::BoltChip | Shape::CrystalChip | Shape::GhostChip | Shape::PlateChip | Shape::LaceChip | Shape::ScaleChip)
    }
}

/// One sample of a sprite: (r, g, b, a) in 0..1 at x, y in -1..1. `aa` is a pixel's
/// size in those units, `asp` the sprite's width / height. Grey shapes are tinted as
/// they're drawn; coloured ones are drawn with a white tint.
fn pixel(s: Shape, x: f32, y: f32, aa: f32, asp: f32) -> [f32; 4] {
    let grey = |t: f32, a: f32| [t, t, t, a];
    let col = |c: [f32; 3], a: f32| [c[0], c[1], c[2], a];
    match s {
        Shape::Disc => grey(1.0, smooth((x * x + y * y).sqrt() - 1.0, aa * 1.5)),
        Shape::Glow => grey(1.0, (1.0 - (x * x + y * y).sqrt()).clamp(0.0, 1.0).powf(2.2)),
        Shape::Leaf | Shape::LeafChip => {
            // A lens leaf: dark outline, midrib, side veins, a sheen on its upper half.
            let k = if s == Shape::LeafChip { 0.62 } else { 0.48 };
            let d = lens(x, y, k);
            let a = smooth(d, aa * 1.5);
            let edge = smooth(d + 0.07, aa * 2.0);
            let rib = smooth(y.abs() - 0.025, aa) * (x.abs() < 0.9) as u8 as f32;
            let vein_x = (x * 5.5 - y.abs() * 4.0).rem_euclid(1.0);
            let vein = smooth((vein_x - 0.5).abs() - 0.46, 0.04) * (y.abs() > 0.05) as u8 as f32 * smooth(d + 0.12, aa);
            let sheen = (1.0 - ((x + 0.15).powi(2) * 1.5 + (y + 0.22).powi(2) * 6.0)).clamp(0.0, 1.0);
            let base = 0.62 + 0.125 * (1.0 - y).clamp(0.0, 1.0) + 0.13 * (x * 0.5 + 0.5);
            grey((base * (0.55 + 0.45 * edge) - 0.2 * rib - 0.09 * vein + 0.22 * sheen).clamp(0.0, 1.0), a)
        }
        Shape::Flower => {
            // Five petals, white at the heart going pink, a speckled yellow centre.
            let r = (x * x + y * y).sqrt();
            let th = y.atan2(x);
            let pr = 0.62 + 0.36 * (2.5 * th).cos().abs().powf(0.6);
            let d = r - pr;
            let a = smooth(d, aa * 1.5);
            let rim = smooth(d + 0.06, aa * 2.0);
            let pink = mixc(c3(255, 250, 252), c3(244, 120, 176), (r / pr).powf(1.4));
            let crease = (1.0 - (2.5 * th).sin().abs()).clamp(0.0, 1.0).powi(8) * 0.25;
            let mut c = mixc(c3(200, 70, 130), pink, rim);
            c = mixc(c, c3(210, 90, 150), crease * (r > 0.25) as u8 as f32);
            let centre = smooth(r - 0.24, aa * 1.5);
            let dots = ((x * 30.0).sin() * (y * 30.0).sin() > 0.6) as u8 as f32 * 0.25;
            col(mixc(c, mixc(c3(255, 224, 90), c3(230, 150, 30), (r / 0.24) + dots), centre), a)
        }
        Shape::Bud => {
            let d = flame(x, -y, 0.0, -0.2, 0.55, 1.0).min((x.powi(2) + (y - 0.4).powi(2)).sqrt() - 0.35);
            col(mixc(c3(246, 140, 190), c3(80, 150, 70), (y > 0.2) as u8 as f32), smooth(d, aa * 1.5))
        }
        Shape::Curl => {
            // A tendril: a spiral tapering toward its tip.
            let n = 48;
            let pt = |i: usize| {
                let t = i as f32 / n as f32;
                let th = t * 2.6 * PI;
                let r = 0.9 - 0.72 * t;
                (r * th.cos() * 0.95, r * th.sin() * 0.95, t)
            };
            let mut d = f32::MAX;
            let mut prev = pt(0);
            for i in 1..=n {
                let cur = pt(i);
                d = d.min(seg(x, y, prev.0, prev.1, cur.0, cur.1) - 0.11 * (1.0 - prev.2 * 0.7));
                prev = cur;
            }
            grey(0.65 + 0.35 * smooth(d + 0.03, aa), smooth(d, aa * 1.5))
        }
        Shape::Flame => {
            // Layers of light: deep red, orange, a white-yellow core.
            let d = flame(x, y, 0.0, 0.42, 0.5, -1.0);
            let outer = smooth(d, 0.22);
            let mid = smooth(d + 0.2, 0.18);
            let core = smooth(d + 0.42, 0.16) * (y > -0.1) as u8 as f32;
            let c = mixc(mixc(c3(200, 40, 10), c3(255, 140, 30), mid), c3(255, 244, 200), core);
            col(c, (outer * 0.85 + mid * 0.15).min(1.0))
        }
        Shape::Bubble => {
            let r = (x * x + y * y).sqrt();
            let rim = (1.0 - ((r - 0.9).abs() / 0.1)).clamp(0.0, 1.0).powf(1.5);
            let body = if r < 0.9 { 0.1 + 0.18 * (r / 0.9).powi(3) } else { 0.0 };
            let hi = (1.0 - (((x + 0.38).powi(2) + (y + 0.4).powi(2)).sqrt() / 0.2)).clamp(0.0, 1.0);
            let hi2 = (1.0 - (((x - 0.45).powi(2) * 3.0 + (y - 0.5).powi(2)).sqrt() / 0.12)).clamp(0.0, 1.0) * 0.6;
            let a = (rim * 0.9 + body + hi + hi2).min(1.0) * smooth(r - 1.0, aa);
            col(mixc(c3(220, 245, 255), c3(255, 255, 255), hi + hi2), a)
        }
        Shape::Spark => {
            // A four-point star of light, fainter diagonals, a soft halo.
            let rays = (1.0 - (x.abs() * 7.0 + y.abs()).min(y.abs() * 7.0 + x.abs())).clamp(0.0, 1.0).powf(1.5);
            let (u, v) = ((x + y) * 0.707, (x - y) * 0.707);
            let diag = (1.0 - (u.abs() * 9.0 + v.abs() * 1.8).min(v.abs() * 9.0 + u.abs() * 1.8)).clamp(0.0, 1.0).powi(2) * 0.4;
            let halo = (1.0 - (x * x + y * y).sqrt()).clamp(0.0, 1.0).powi(3) * 0.6;
            grey(1.0, (rays + diag + halo).min(1.0))
        }
        Shape::Bolt => {
            // A lightning bolt with a lit edge.
            let d = poly(x, y, &[(-0.15, -1.0), (0.55, -1.0), (0.1, -0.15), (-0.5, 0.1)]).min(poly(x, y, &[(-0.5, 0.1), (0.1, -0.15), (0.6, -0.15), (-0.35, 1.0), (0.0, 0.1)]));
            grey(0.8 + 0.2 * smooth(d + 0.06, aa * 2.0), smooth(d, aa * 1.5))
        }
        Shape::Flake => {
            // Six arms, each with two pairs of branches, round a hexagonal heart.
            let r = (x * x + y * y).sqrt();
            let mut d = f32::MAX;
            for k in 0..6 {
                let ang = k as f32 * PI / 3.0;
                let (c, sn) = (ang.cos(), ang.sin());
                d = d.min(seg(x, y, 0.0, 0.0, c * 0.95, sn * 0.95) - 0.055);
                for (at, len) in [(0.42, 0.3), (0.68, 0.2)] {
                    let (bx, by) = (c * at, sn * at);
                    for side in [0.75f32, -0.75] {
                        let (ex, ey) = (bx + (ang + side).cos() * len, by + (ang + side).sin() * len);
                        d = d.min(seg(x, y, bx, by, ex, ey) - 0.045);
                    }
                }
            }
            let hex: Vec<(f32, f32)> = (0..6)
                .map(|k| {
                    let a = k as f32 * PI / 3.0 + PI / 6.0;
                    (a.cos() * 0.2, a.sin() * 0.2)
                })
                .collect();
            d = d.min(poly(x, y, &hex));
            grey(0.75 + 0.25 * smooth(d + 0.025, aa), smooth(d, aa * 1.5) * smooth(r - 1.0, aa))
        }
        Shape::Shard => {
            // An ice crystal pointing up: a lit face, a shaded face, a bright edge.
            let d = poly(x, y, &[(0.0, -1.0), (0.32, -0.15), (0.2, 0.95), (-0.2, 0.95), (-0.32, -0.15)]);
            let edge = smooth(d + 0.05, aa * 2.0);
            let face = if x < 0.02 * (1.0 - y) {
                mixc(c3(240, 252, 255), c3(170, 220, 250), (y + 1.0) / 2.0)
            } else {
                mixc(c3(150, 205, 240), c3(90, 150, 210), (y + 1.0) / 2.0)
            };
            col(mixc(c3(255, 255, 255), face, edge), smooth(d, aa * 1.5) * 0.95)
        }
        Shape::Wisp => {
            let head = ((x - 0.45).powi(2) + y * y).sqrt();
            let tail = seg(x, y, -0.95, (x * 3.0).sin() * 0.15, 0.45, 0.0);
            grey(1.0, (1.0 - head / 0.5).clamp(0.0, 1.0).powf(1.5).max((1.0 - tail / (0.1 + (x + 1.0) * 0.12)).clamp(0.0, 1.0).powi(2) * 0.55))
        }
        Shape::Ghost => {
            // A little sheet ghost: wavy hem, two eyes, rosy cheeks.
            let top = (x.powi(2) + (y + 0.15).powi(2)).sqrt() - 0.75;
            let body = if y < -0.15 { top } else { x.abs() - 0.75 };
            let d = body.max(y - (0.72 + 0.14 * (x * 9.0).cos()));
            let shade = mixc(c3(250, 246, 255), c3(196, 178, 236), ((x + 0.3).powi(2) + (y + 0.3).powi(2)).sqrt() * 0.8);
            let eye = |ex: f32| ((x - ex).powi(2) / 0.012 + (y + 0.12).powi(2) / 0.03).sqrt() - 1.0;
            let e = smooth(eye(-0.25).min(eye(0.25)) * 0.12, aa);
            let blush = (1.0 - (((x.abs() - 0.42).powi(2) + (y - 0.12).powi(2)).sqrt() / 0.12)).clamp(0.0, 1.0) * 0.5;
            let c = mixc(mixc(shade, c3(250, 150, 190), blush), c3(40, 30, 60), e);
            col(mixc(c3(140, 110, 200), c, smooth(d + 0.05, aa * 2.0)), smooth(d, aa * 1.5) * 0.95)
        }
        Shape::LinkFace => {
            // A chain link face on: an oval ring of polished steel.
            let o = ((x / 0.95).powi(2) + (y / 0.62).powi(2)).sqrt() - 1.0;
            let i = ((x / 0.58).powi(2) + (y / 0.26).powi(2)).sqrt() - 1.0;
            let d = (o * 0.6).max(-i * 0.3);
            let m = metal((y + 0.62) / 1.24 + if y.abs() < 0.3 && x.abs() < 0.7 { 0.2 } else { 0.0 }, x);
            col(mixc(c3(36, 40, 50), m, smooth(d + 0.04, aa * 2.0)), smooth(d, aa * 1.5))
        }
        Shape::LinkEdge => {
            // A link edge on: a rounded bar.
            let d = rbox(x, y, 0.95, 0.24, 0.22);
            col(mixc(c3(36, 40, 50), metal((y + 0.24) / 0.48, x), smooth(d + 0.04, aa * 2.0)), smooth(d, aa * 1.5))
        }
        Shape::Nut => {
            let pts: Vec<(f32, f32)> = (0..6)
                .map(|k| {
                    let a = k as f32 * PI / 3.0;
                    (a.cos() * 0.95, a.sin() * 0.95)
                })
                .collect();
            let hex = poly(x, y, &pts);
            let hole = (x * x + y * y).sqrt() - 0.38;
            let d = hex.max(-hole);
            let bevel = smooth(hex + 0.18, aa * 2.0);
            let m = if hole < 0.08 { metal(1.0 - (y + 0.4) / 0.8, x) } else { metal((y + 1.0) / 2.0 * (0.6 + 0.4 * bevel), x) };
            col(mixc(c3(36, 40, 50), m, smooth(d + 0.06, aa * 2.0)), smooth(d, aa * 1.5))
        }
        Shape::Heart => {
            let d = heart(x, y);
            let hi = (1.0 - (((x + 0.4).powi(2) + (y + 0.35).powi(2)).sqrt() / 0.18)).clamp(0.0, 1.0);
            let c = mixc(mixc(c3(255, 255, 255), c3(225, 225, 225), (y + 1.0) / 2.0), c3(255, 255, 255), hi);
            [c[0] * (0.7 + 0.3 * smooth(d + 0.05, aa * 2.0)), c[1] * (0.7 + 0.3 * smooth(d + 0.05, aa * 2.0)), c[2] * (0.7 + 0.3 * smooth(d + 0.05, aa * 2.0)), smooth(d, aa * 1.5)]
        }
        Shape::Bow => {
            // A ribbon bow: two loops, a knot, two tails.
            let loop_ = |sx: f32| (((x - sx * 0.48) / 0.48).powi(2) + ((y + 0.15) / 0.38).powi(2)).sqrt() - 1.0;
            let hole = |sx: f32| (((x - sx * 0.5) / 0.2).powi(2) + ((y + 0.15) / 0.12).powi(2)).sqrt() - 1.0;
            let loops = (loop_(-1.0) * 0.38).max(-hole(-1.0) * 0.12).min((loop_(1.0) * 0.38).max(-hole(1.0) * 0.12));
            let tails = poly(x, y, &[(-0.1, 0.0), (0.1, 0.0), (-0.3, 0.95), (-0.5, 0.82)]).min(poly(x, y, &[(-0.1, 0.0), (0.1, 0.0), (0.5, 0.82), (0.3, 0.95)]));
            let knot = ((x / 0.2).powi(2) + ((y + 0.12) / 0.22).powi(2)).sqrt() - 1.0;
            let d = loops.min(tails).min(knot * 0.2);
            let fold = 0.75 + 0.25 * (1.0 - (x.abs() * 1.4)).clamp(0.0, 1.0);
            let t = if knot < 0.0 { 1.0 } else { fold };
            grey(t * (0.7 + 0.3 * smooth(d + 0.04, aa * 2.0)), smooth(d, aa * 1.5))
        }
        Shape::Petal => {
            // A cherry-blossom petal, notched at its tip.
            let d = lens(y, x, 0.55).max(-((x.powi(2) + (y + 1.05).powi(2)).sqrt() - 0.22));
            grey(0.8 + 0.2 * (1.0 - (y + 1.0) / 2.0), smooth(d, aa * 1.5))
        }
        Shape::Scale => {
            // A dragon scale pointing outward (down in the sprite): a rounded root, a
            // pointed tip, a ridge down the middle, fine striations running to the tip,
            // a bright rim and a dark outline.
            let d = flame(x, -y, 0.0, 0.25, 0.66, -1.0).max(-y - 0.96);
            let outline = smooth(d + 0.07, aa * 1.5);
            let rim = smooth(d + 0.12, aa * 2.0);
            let hw = if y < -0.25 { 0.66 } else { (0.66 * (1.0 - (y + 0.25) / 1.25)).max(0.04) };
            let u = x / hw;
            let stripe = smooth((((u * 3.0 + 0.5).rem_euclid(1.0)) - 0.5).abs() - 0.07, 0.06) * (1.0 - ((y + 1.0) / 2.0).powi(3));
            let ridge = (1.0 - x.abs() / 0.09).clamp(0.0, 1.0) * 0.22;
            let body = 0.42 + 0.38 * ((y + 1.0) / 2.0).powf(1.2) + ridge - stripe * 0.16;
            let lit = if y > -0.4 { 0.88 } else { 0.6 };
            let t = 0.2 + (lit - 0.2) * outline;
            grey((t + (body - t) * rim).clamp(0.0, 1.0), smooth(d, aa * 1.5))
        }
        Shape::Crack => {
            // Shattered glass: straight cracks with sharp kinks radiating from the
            // impact, straight chords between them making broken polygonal rings, a
            // crushed centre. Thinner toward the edge.
            let r = (x * x + y * y).sqrt();
            const N: usize = 10;
            const STEPS: usize = 7;
            // Each crack's kinked path, out from the middle.
            let point = |k: usize, j: usize| -> (f32, f32) {
                let base = k as f32 * PI * 2.0 / N as f32 + (rnd(k as u32, 3) - 0.5) * 0.4;
                let mut ang = base;
                for s in 1..=j {
                    ang += (rnd((k * 31 + s) as u32, 4) - 0.5) * 0.32;
                }
                let rr = 0.06 + j as f32 * (0.94 / STEPS as f32) * (0.88 + 0.12 * rnd(k as u32, 5));
                (ang.cos() * rr, ang.sin() * rr)
            };
            let mut d = f32::MAX;
            for k in 0..N {
                let len = STEPS - (rnd(k as u32, 6) * 2.5) as usize;
                for j in 0..len {
                    let (a, b) = (point(k, j), point(k, j + 1));
                    let w = 0.013 * (1.0 - j as f32 / STEPS as f32 * 0.55);
                    d = d.min(seg(x, y, a.0, a.1, b.0, b.1) - w);
                }
                // A short branch off the middle of it.
                let (bx, by) = point(k, 3);
                let ang = by.atan2(bx) + (rnd(k as u32, 7) - 0.5) * 1.6;
                d = d.min(seg(x, y, bx, by, bx + ang.cos() * 0.22, by + ang.sin() * 0.22) - 0.009);
            }
            // Rings: straight chords between neighbouring cracks, some missing.
            for ring in [1usize, 3, 5] {
                for k in 0..N {
                    if rnd((k * 7 + ring) as u32, 8) < 0.72 {
                        let (a, b) = (point(k, ring), point((k + 1) % N, ring));
                        d = d.min(seg(x, y, a.0, a.1, b.0, b.1) - 0.011 * (1.0 - ring as f32 * 0.1));
                    }
                }
            }
            // The crushed centre: a dark chip of glass.
            d = d.min(r - 0.05);
            grey(1.0, smooth(d, aa * 1.2) * smooth(r - 0.98, 0.05))
        }
        Shape::IconMenu => {
            // ≡: three bars with round ends.
            let d = [-0.42f32, 0.0, 0.42].iter().map(|&by| seg(x, y, -0.6, by, 0.6, by) - 0.1).fold(f32::MAX, f32::min);
            grey(1.0, smooth(d, aa * 1.5))
        }
        Shape::IconView => {
            // Two overlapping windows: the back one an outline, the front one filled.
            let back = rbox(x + 0.18, y + 0.18, 0.5, 0.42, 0.1);
            let front = rbox(x - 0.16, y - 0.16, 0.5, 0.42, 0.1);
            let ring = back.abs() - 0.07;
            let d = ring.max(-(front - 0.12)).min(front);
            grey(1.0, smooth(d, aa * 1.5))
        }
        Shape::IconPlus => {
            let d = (seg(x, y, -0.62, 0.0, 0.62, 0.0) - 0.13).min(seg(x, y, 0.0, -0.62, 0.0, 0.62) - 0.13);
            grey(1.0, smooth(d, aa * 1.5))
        }
        Shape::IconMinus => grey(1.0, smooth(seg(x, y, -0.62, 0.0, 0.62, 0.0) - 0.13, aa * 1.5)),
        Shape::IconHome => {
            // A house: a roof, walls, a door.
            let roof = poly(x, y, &[(0.0, -0.78), (0.78, -0.06), (-0.78, -0.06)]);
            let walls = rbox(x, y - 0.32, 0.5, 0.4, 0.05);
            let door = rbox(x, y - 0.5, 0.14, 0.24, 0.03);
            let d = roof.min(walls).max(-door);
            grey(1.0, smooth(d, aa * 1.5))
        }
        Shape::IconShare => {
            // An arrow up out of an open tray.
            let tray = (seg(x, y, -0.6, 0.05, -0.6, 0.65) - 0.1).min(seg(x, y, -0.6, 0.65, 0.6, 0.65) - 0.1).min(seg(x, y, 0.6, 0.65, 0.6, 0.05) - 0.1);
            let shaft = seg(x, y, 0.0, -0.25, 0.0, 0.35) - 0.1;
            let head = poly(x, y, &[(0.0, -0.78), (0.36, -0.3), (-0.36, -0.3)]);
            grey(1.0, smooth(tray.min(shaft).min(head), aa * 1.5))
        }
        Shape::IconGuide => {
            // A tapered X: two strokes, thickest where they cross, narrowing to fine
            // points at the tips.
            let stroke = |ax: f32, ay: f32, bx: f32, by: f32| {
                let (dx, dy) = (bx - ax, by - ay);
                let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
                let d = ((x - ax - t * dx).powi(2) + (y - ay - t * dy).powi(2)).sqrt();
                d - 0.17 * (1.0 - (2.0 * t - 1.0).abs()).powf(0.7).max(0.12)
            };
            let d = stroke(-0.72, -0.72, 0.72, 0.72).min(stroke(-0.72, 0.72, 0.72, -0.72));
            grey(1.0, smooth(d, aa * 1.5))
        }
        Shape::Dpad(lit) => {
            // A cross; lit arms solid with an arrow cut in, the rest faint.
            let cross = rbox(x, y, 0.32, 0.95, 0.1).min(rbox(x, y, 0.95, 0.32, 0.1));
            let a = smooth(cross, aa * 1.5);
            let arm = if y < -0.32 { Some(0) } else if y > 0.32 { Some(1) } else if x < -0.32 { Some(2) } else if x > 0.32 { Some(3) } else { None };
            let on = arm.is_some_and(|k| lit & (1 << k) != 0);
            let arrow = match arm {
                Some(0) => poly(x, y, &[(0.0, -0.8), (0.18, -0.52), (-0.18, -0.52)]),
                Some(1) => poly(x, y, &[(0.0, 0.8), (-0.18, 0.52), (0.18, 0.52)]),
                Some(2) => poly(x, y, &[(-0.8, 0.0), (-0.52, -0.18), (-0.52, 0.18)]),
                Some(3) => poly(x, y, &[(0.8, 0.0), (0.52, 0.18), (0.52, -0.18)]),
                _ => f32::MAX,
            };
            let cut = if on { smooth(arrow, aa * 1.5) } else { 0.0 };
            grey(1.0, a * if on { 1.0 - cut * 0.85 } else { 0.32 })
        }
        Shape::Ring => {
            // A shock ring: a bright thin edge fading inward.
            let r = (x * x + y * y).sqrt();
            let edge = (1.0 - ((r - 0.9).abs() / 0.1)).clamp(0.0, 1.0);
            let inner = ((r - 0.45) / 0.45).clamp(0.0, 1.0).powi(2) * 0.25 * (r < 0.9) as u8 as f32;
            grey(1.0, (edge.powf(1.5) + inner).min(1.0))
        }
        Shape::Rock => {
            // A meteor's rock: lumpy, cratered, glowing hot on its leading side.
            let th = y.atan2(x);
            let r = (x * x + y * y).sqrt();
            let edge = 0.8 + 0.07 * (5.0 * th).sin() + 0.05 * (3.0 * th + 1.0).cos() + 0.03 * (9.0 * th).sin();
            let d = r - edge;
            let mut c = mixc(c3(255, 176, 110), c3(200, 84, 44), ((x - y) * 0.5 + 0.5).clamp(0.0, 1.0));
            for (cx, cy, cr) in [(-0.3, -0.25, 0.18), (0.25, 0.2, 0.22), (0.35, -0.35, 0.12), (-0.2, 0.4, 0.1), (0.0, 0.0, 0.08)] {
                let dd = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() - cr;
                let rim = smooth(dd.abs() - 0.025, aa * 1.5);
                c = mixc(c, c3(170, 64, 36), smooth(dd, aa * 1.5) * 0.7);
                c = mixc(c, c3(255, 190, 130), rim * 0.5 * (cx < cy) as u8 as f32);
            }
            col(mixc(c3(120, 40, 24), c, smooth(d + 0.06, aa * 1.5)), smooth(d, aa * 1.5))
        }
        Shape::ScaleChip => {
            // A bevelled chip covered in rows of overlapping scales.
            let (fx, fy) = (x * asp, y);
            let d = rbox(fx, fy, asp * 0.98, 0.96, 0.45);
            let row = ((fy + 1.0) / 0.55).floor();
            let off = if row as i32 % 2 == 0 { 0.0 } else { 0.3 };
            let cx = ((fx + off) / 0.6).round() * 0.6 - off;
            let cy = row * 0.55 - 1.0;
            let arc = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
            let line = smooth((arc - 0.33).abs() - 0.03, aa * 1.5) * (fy > cy) as u8 as f32;
            let bevel = smooth(d + 0.12, aa * 2.5);
            let lit = if fy < 0.0 { 1.0 } else { 0.72 };
            let t = lit + (0.86 - lit) * bevel - line * 0.22 * bevel;
            grey(t.clamp(0.0, 1.0), smooth(d, aa * asp * 1.2))
        }
        Shape::FlameChip => {
            // A rounded chip whose top rises into tongues of flame.
            let (fx, fy) = (x * asp, y);
            let hw = (asp - 0.5).max(0.05);
            let mut d = rbox(fx, fy - 0.5, hw + 0.46, 0.5, 0.46);
            let n = ((asp * 2.2).round() as i32).max(1);
            for i in 0..n {
                let cx = if n == 1 { 0.0 } else { -hw * 0.85 + 2.0 * hw * 0.85 * i as f32 / (n - 1) as f32 };
                d = smin(d, flame(fx, fy, cx, 0.02, 0.36, if i % 2 == 0 { -1.0 } else { -0.8 }), 0.3);
            }
            let glow = 0.7 + 0.3 * ((fy + 1.0) / 2.0);
            grey((glow * (0.7 + 0.3 * smooth(d + 0.08, aa * 3.0))).min(1.0), smooth(d, aa * asp.max(1.0) * 1.2))
        }
        Shape::BubbleChip => {
            let (fx, fy) = (x * asp, y);
            let d = rbox(fx, fy, asp * 0.98, 0.98, 0.98);
            let a = smooth(d, aa * asp * 1.2);
            let rim = smooth(d + 0.12, aa * 4.0);
            let hi = (1.0 - ((fx + asp * 0.55 - 0.3).powi(2) * 0.5 + (fy + 0.5).powi(2) * 6.0).sqrt()).clamp(0.0, 1.0);
            grey((0.75 + 0.25 * (1.0 - rim) + hi * 0.25).min(1.0), (a * (0.78 + 0.22 * (1.0 - rim) + hi * 0.3)).min(1.0))
        }
        Shape::BoltChip => {
            let (fx, fy) = (x * asp, y);
            let (w, e) = (asp, 0.9);
            let d = poly(fx, fy, &[(-w, 0.0), (-w + e, -0.95), (w - e, -0.95), (w, 0.0), (w - e, 0.95), (-w + e, 0.95)]);
            let bevel = smooth(d + 0.12, aa * 3.0);
            let t = if fy < 0.0 { 0.95 } else { 0.78 };
            grey((t * (0.75 + 0.25 * bevel) + (1.0 - bevel) * 0.2 * (fy < 0.0) as u8 as f32).min(1.0), smooth(d, aa * asp * 1.2))
        }
        Shape::CrystalChip => {
            let (fx, fy) = (x * asp, y);
            let (w, e) = (asp, 0.55);
            let d = poly(fx, fy, &[(-w, -0.4), (-w + e, -1.0), (w - e, -1.0), (w, -0.4), (w, 0.4), (w - e, 1.0), (-w + e, 1.0), (-w, 0.4)]);
            let rim = smooth(d + 0.14, aa * 3.0);
            let facet = if fy < -0.15 && fx < w * 0.2 { 1.0 } else if fy > 0.35 { 0.78 } else { 0.9 };
            grey((facet * (0.8 + 0.2 * rim) + (1.0 - rim) * 0.15).min(1.0), smooth(d, aa * asp * 1.2))
        }
        Shape::GhostChip => {
            let (fx, fy) = (x * asp, y);
            let qx = (fx.abs() - (asp - 1.0).max(0.0)).max(0.0);
            let top = if fy < 0.0 { (qx * qx + fy * fy).sqrt() - 1.0 } else { qx - 1.0 };
            let d = top.max(fy - (0.75 + 0.18 * (fx * 2.6).cos()));
            grey(0.82 + 0.18 * smooth(d + 0.1, aa * 3.0) - 0.08 * (fy + 1.0) / 2.0, smooth(d, aa * asp * 1.2))
        }
        Shape::PlateChip => {
            // Riveted steel: a bevelled, brushed plate, a rivet in each corner.
            let (fx, fy) = (x * asp, y);
            let w = asp;
            let d = rbox(fx, fy, w * 0.98, 0.96, 0.3);
            let bevel = smooth(d + 0.14, aa * 2.5);
            let lit = if fy < 0.0 { 1.0 } else { 0.72 };
            let brush = ((fy * 40.0 + (fx * 3.0).sin()).sin() * 0.5 + 0.5) * 0.06;
            let mut t = lit + (0.86 + brush - lit) * bevel;
            if w > 1.6 {
                for (rx, ry) in [(-w + 0.38, -0.58), (w - 0.38, -0.58), (-w + 0.38, 0.58), (w - 0.38, 0.58)] {
                    if ((fx - rx).powi(2) + (fy - ry).powi(2)).sqrt() < 0.16 {
                        t = 0.6 + 0.4 * (1.0 - ((fx - rx + 0.05).powi(2) + (fy - ry + 0.05).powi(2)).sqrt() / 0.16);
                    }
                }
            }
            grey(t.clamp(0.0, 1.0), smooth(d, aa * asp * 1.2))
        }
        Shape::LaceChip => {
            // A pill with a scalloped edge and a stitched line inside it.
            let (fx, fy) = (x * asp, y);
            let w = asp;
            let base = rbox(fx, fy, w * 0.9, 0.84, 0.84);
            let scallop = 0.1 * ((fx * 6.0).cos() * (fy.abs() > 0.3) as u8 as f32 + (fy * 5.0).cos() * (fx.abs() > w * 0.9 - 0.5) as u8 as f32).abs();
            let stitch = smooth((base + 0.22).abs() - 0.025, aa * 1.5) * ((fx * 8.0).sin() > 0.0) as u8 as f32;
            grey(1.0 - stitch * 0.22, smooth(base - scallop, aa * asp * 1.2))
        }
    }
}

/// For the Bank and Dex pictures: a shape's (shade, coverage) at u, v in 0..1 of
/// a w×h sprite.
pub(crate) fn shade(s: Shape, u: f32, v: f32, w: f32, h: f32) -> (f32, f32) {
    let p = pixel(s, u * 2.0 - 1.0, v * 2.0 - 1.0, 2.0 / w.min(h).max(1.0), w / h.max(1.0));
    ((p[0] + p[1] + p[2]) / 3.0, p[3])
}

/// Shapes drawn as added light on dark palettes.
fn glows(s: Shape) -> bool {
    matches!(s, Shape::Glow | Shape::Flame | Shape::Spark | Shape::Wisp | Shape::Ring)
}

fn build(s: Shape, w: u32, h: u32) -> RgbaImage {
    let (wf, hf) = (w as f32, h as f32);
    let aa = 2.0 / wf.min(hf);
    let asp = wf / hf;
    // Four samples a pixel, for smooth edges.
    RgbaImage::from_fn(w, h, |px, py| {
        let mut acc = [0.0f32; 4];
        for (ox, oy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
            let p = pixel(s, (px as f32 + ox) / wf * 2.0 - 1.0, (py as f32 + oy) / hf * 2.0 - 1.0, aa, asp);
            for k in 0..4 {
                acc[k] += p[k] * 0.25;
            }
        }
        let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u8;
        Rgba([c(acc[0]), c(acc[1]), c(acc[2]), c(acc[3])])
    })
}

thread_local! {
    static SPRITES: RefCell<HashMap<(Shape, u32, u32), crate::gfx::Tex>> = RefCell::new(HashMap::new());
    /// When each selection (by its rounded rect) first showed, and when last drawn.
    /// Decorations growing in: (centre x, centre y, w, h as last drawn, started, last drawn).
    static GROWN: RefCell<Vec<(f32, f32, f32, f32, f32, f32)>> = const { RefCell::new(Vec::new()) };
}

// ---- strength -------------------------------------------------------------------

thread_local! {
    /// How strongly decorations show this frame (1 = fully).
    static STRENGTH: std::cell::Cell<f32> = const { std::cell::Cell::new(1.0) };
}

/// Sets how strongly the theme's decorations show from here on (1 = fully). The
/// in-game menus tone them right down so the game stays the focus; Lantern sets it
/// back to 1 at the start of every frame. Button hints always show fully.
pub fn set_strength(k: f32) {
    STRENGTH.with(|s| s.set(k.clamp(0.0, 1.0)));
}

fn strength() -> f32 {
    STRENGTH.with(|s| s.get())
}

// ---- building sprites in the background -----------------------------------------
//
// Rendering a sprite takes a few milliseconds to tens of them (the cracks, the
// silhouettes), too long for one frame: a worker thread builds them, urgent requests
// first, then a warm-up of every shape at the usual sizes; the main thread only
// uploads what's finished. Until then a sprite is skipped (a chip falls back to its
// plain round shape).

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Job {
    Sprite(Shape, u32, u32),
    /// The dragon: 0 standing, 1 flying.
    Silhouette(usize),
}

enum Done {
    Sprite((Shape, u32, u32), RgbaImage),
    Silhouette(usize, Option<RgbaImage>),
}

struct Worker {
    jobs: std::sync::Mutex<std::collections::VecDeque<Job>>,
    ready: std::sync::Condvar,
    done: std::sync::Mutex<Vec<Done>>,
}

fn worker() -> &'static Worker {
    static W: OnceLock<&'static Worker> = OnceLock::new();
    W.get_or_init(|| {
        let w: &'static Worker = Box::leak(Box::new(Worker { jobs: Default::default(), ready: Default::default(), done: Default::default() }));
        std::thread::Builder::new()
            .name("lantern-deco".into())
            .spawn(move || loop {
                let job = {
                    let mut q = w.jobs.lock().unwrap_or_else(|e| e.into_inner());
                    loop {
                        if let Some(j) = q.pop_front() {
                            break j;
                        }
                        q = w.ready.wait(q).unwrap_or_else(|e| e.into_inner());
                    }
                };
                let out = match job {
                    Job::Sprite(s, pw, ph) => Done::Sprite((s, pw, ph), build(s, pw, ph)),
                    Job::Silhouette(0) => Done::Silhouette(0, silhouette_img()),
                    Job::Silhouette(_) => Done::Silhouette(1, flying_img()),
                };
                w.done.lock().unwrap_or_else(|e| e.into_inner()).push(out);
            })
            .ok();
        w
    })
}

thread_local! {
    /// Jobs asked for and not back yet.
    static PENDING: RefCell<std::collections::HashSet<Job>> = RefCell::new(std::collections::HashSet::new());
}

/// Asks the worker for a job (once); `urgent` ones jump the queue.
fn request(job: Job, urgent: bool) {
    let new = PENDING.with(|p| p.borrow_mut().insert(job));
    if new {
        let w = worker();
        let mut q = w.jobs.lock().unwrap_or_else(|e| e.into_inner());
        if urgent {
            q.push_front(job);
        } else {
            q.push_back(job);
        }
        w.ready.notify_one();
    }
}

/// Uploads whatever the worker has finished. The first time, also queues a warm-up
/// of every shape at its usual sizes and both silhouettes.
fn collect(gfx: &mut Gfx) {
    static WARMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !WARMED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        request(Job::Silhouette(1), false);
        request(Job::Silhouette(0), false);
        use Shape::*;
        for s in [Disc, Glow, Leaf, Flower, Bud, Curl, Flame, Bubble, Spark, Flake, Shard, Wisp, Ghost, LinkFace, LinkEdge, Nut, Heart, Bow, Petal, Scale, Rock, Ring, Crack] {
            for side in [64, 128] {
                request(Job::Sprite(s, sprite_dims(s, side).0, sprite_dims(s, side).1), false);
            }
        }
    }
    let done = std::mem::take(&mut *worker().done.lock().unwrap_or_else(|e| e.into_inner()));
    for d in done {
        match d {
            Done::Sprite(key, img) => {
                PENDING.with(|p| p.borrow_mut().remove(&Job::Sprite(key.0, key.1, key.2)));
                if let Some(t) = crate::gfx::texture_from_rgba(&gfx.tc, &img) {
                    SPRITES.with(|m| m.borrow_mut().insert(key, t));
                }
            }
            Done::Silhouette(which, img) => {
                PENDING.with(|p| p.borrow_mut().remove(&Job::Silhouette(which)));
                let tex = img.and_then(|i| crate::gfx::texture_from_rgba(&gfx.tc, &i));
                SILHOUETTES.with(|m| m.borrow_mut()[which] = Some(tex));
            }
        }
    }
}

/// A (non-chip) sprite's pixel size for a given side.
fn sprite_dims(s: Shape, side: u32) -> (u32, u32) {
    match s {
        Shape::LinkFace => (side, side * 2 / 3),
        Shape::LinkEdge => (side, side / 3),
        Shape::Shard => (side / 2, side),
        Shape::Wisp => (side, side / 2),
        _ => (side, side),
    }
}

/// Draws sprite `s` centred at (cx, cy), size w×h (logical), turned `deg`, tinted `c`.
/// False if it isn't built yet (it's been asked for).
#[allow(clippy::too_many_arguments)]
fn sprite(gfx: &mut Gfx, s: Shape, cx: f32, cy: f32, w: f32, h: f32, deg: f32, c: Color) -> bool {
    let c = if s.is_ui() { c } else { fade(c, strength()) };
    if w < 0.6 || h < 0.6 || c.a == 0 {
        return true;
    }
    collect(gfx);
    let (pw, ph) = if s.is_chip() {
        (((w * gfx.s).round() as u32).max(4), ((h * gfx.s).round() as u32).max(4))
    } else {
        sprite_dims(s, if w.max(h) * gfx.s > 48.0 { 128 } else { 64 })
    };
    let add = glows(s) && !crate::settings::light().is_some();
    let r = gfx.rf(cx - w / 2.0, cy - h / 2.0, w, h);
    SPRITES.with(|m| {
        let mut m = m.borrow_mut();
        if m.len() > 400 {
            m.retain(|k, _| !k.0.is_chip());
        }
        let key = (s, pw, ph);
        if m.get(&key).is_some_and(|t| !t.live()) {
            m.clear();
        }
        match m.get_mut(&key) {
            Some(t) => {
                t.set_blend_mode(if add { BlendMode::Add } else { BlendMode::Blend });
                t.set_color_mod(c.r, c.g, c.b);
                t.set_alpha_mod(c.a);
                let _ = gfx.canvas.copy_ex_f(t, None, r, deg as f64, None, false, false);
                true
            }
            None => {
                request(Job::Sprite(s, pw, ph), true);
                false
            }
        }
    })
}

thread_local! {
    /// The dragon's silhouettes: standing (from a picture of it), flying (drawn here).
    static SILHOUETTES: RefCell<[Option<Option<crate::gfx::Tex>>; 2]> = const { RefCell::new([None, None]) };
    /// Places the dragon can perch, as last drawn: the selection, the title, the chips.
    static LAST_SEL: RefCell<Option<(f32, f32, f32, f32, f32)>> = const { RefCell::new(None) };
    static LAST_TITLE: RefCell<Option<(f32, f32, f32, f32)>> = const { RefCell::new(None) };
    static CHIPS_NOW: RefCell<Vec<(f32, f32, f32, f32)>> = const { RefCell::new(Vec::new()) };
    static CHIPS_LAST: RefCell<Vec<(f32, f32, f32, f32)>> = const { RefCell::new(Vec::new()) };
    /// Every library card as last drawn: game index → (x, y, w, h, when).
    static CARDS: RefCell<HashMap<usize, (f32, f32, f32, f32, f32)>> = RefCell::new(HashMap::new());
}

/// The dragon standing: its outline only (a white mask, no colours), built in so it looks
/// the same on every computer whatever games each has scanned.
static STANDING_PNG: &[u8] = include_bytes!("../assets/dragon-standing.png");

/// The dragon's silhouette: the built-in outline enlarged, smoothed and filled white, so
/// it can be tinted.
fn silhouette_img() -> Option<RgbaImage> {
    let icon = image::load_from_memory(STANDING_PNG).ok()?.to_rgba8();
    // Crop to the drawn part, with room for the blur.
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, p) in icon.enumerate_pixels() {
        if p.0[3] > 40 {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
    }
    if x0 > x1 {
        return None;
    }
    let pad = 3;
    let (w, h) = (x1 - x0 + 1 + pad * 2, y1 - y0 + 1 + pad * 2);
    let mut a = RgbaImage::from_pixel(w, h, Rgba([255, 255, 255, 0]));
    for y in y0..=y1 {
        for x in x0..=x1 {
            a.put_pixel(x - x0 + pad, y - y0 + pad, Rgba([255, 255, 255, icon.get_pixel(x, y).0[3]]));
        }
    }
    let scale = (640 / w.max(h)).clamp(4, 12);
    let big = image::imageops::resize(&a, w * scale, h * scale, image::imageops::FilterType::CatmullRom);
    let soft = image::imageops::blur(&big, scale as f32 * 0.32);
    // Threshold the softened alpha into a clean edge.
    Some(RgbaImage::from_fn(soft.width(), soft.height(), |x, y| {
        let v = soft.get_pixel(x, y).0[3] as f32 / 255.0;
        let t = ((v - 0.38) / 0.2).clamp(0.0, 1.0);
        let t = t * t * (3.0 - 2.0 * t);
        Rgba([255, 255, 255, (t * 255.0) as u8])
    }))
}

/// The dragon in flight, side on, facing left and climbing a little: a white mask on
/// transparent, cut from the silhouette the player chose (assets/dragon-flying.png).
static FLYING_PNG: &[u8] = include_bytes!("../assets/dragon-flying.png");

fn flying_img() -> Option<RgbaImage> {
    image::load_from_memory(FLYING_PNG).ok().map(|i| i.to_rgba8())
}

/// Draws a silhouette (0 standing, 1 flying) with its bottom centre at (cx, bottom):
/// standing `size` tall, flying `size` long; `ws` / `hs` squash it, `flip` faces it
/// right. False if there isn't one.
/// Also turning `deg` about its top centre when `from_top` (hanging and swinging from
/// its claws) instead of its middle.
#[allow(clippy::too_many_arguments)]
fn silhouette_at(gfx: &mut Gfx, which: usize, cx: f32, bottom: f32, size: f32, ws: f32, hs: f32, deg: f32, c: Color, flip: bool, from_top: bool) -> bool {
    let c = fade(c, strength());
    if size < 1.0 || c.a == 0 {
        return true;
    }
    collect(gfx);
    SILHOUETTES.with(|m| {
        let mut m = m.borrow_mut();
        if matches!(&m[which], Some(Some(t)) if !t.live()) {
            m[which] = None;
        }
        if m[which].is_none() {
            request(Job::Silhouette(which), true);
            return false;
        }
        let Some(Some(t)) = m[which].as_mut() else { return false };
        let q = t.query();
        let asp = q.width as f32 / q.height as f32;
        let (w, h) = if which == 0 { (size * asp, size) } else { (size, size / asp) };
        let (w, h) = (w * ws, h * hs);
        t.set_blend_mode(BlendMode::Blend);
        t.set_color_mod(c.r, c.g, c.b);
        t.set_alpha_mod(c.a);
        // The flying picture climbs nose-up; level it most of the way.
        let deg = if which == 1 { deg + if flip { 15.0 } else { -15.0 } } else { deg };
        let r = gfx.rf(cx - w / 2.0, bottom - h, w, h);
        let pivot = from_top.then(|| sdl2::rect::FPoint::new(r.width() / 2.0, 0.0));
        let _ = gfx.canvas.copy_ex_f(t, None, r, deg as f64, pivot, flip, false);
        true
    })
}

/// The library tells where each game card is drawn, so the dragon can ride one.
pub fn card(i: usize, x: f32, y: f32, w: f32, h: f32) {
    let t = now();
    CARDS.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 400 {
            c.retain(|_, v| t - v.4 < 1.0);
        }
        c.insert(i, (x, y, w, h, t));
    });
}

/// The library card that's the selection, if the selection is a card.
fn selected_card(t: f32) -> Option<usize> {
    let (sx, sy, sw, sh, at) = LAST_SEL.with(|l| *l.borrow())?;
    if t - at > 0.5 {
        return None;
    }
    let (cx, cy) = (sx + sw / 2.0, sy + sh / 2.0);
    CARDS.with(|c| {
        c.borrow()
            .iter()
            .filter(|(_, v)| t - v.4 < 0.5)
            .map(|(i, v)| (*i, ((v.0 + v.2 / 2.0 - cx).abs() + (v.1 + v.3 / 2.0 - cy).abs())))
            .filter(|(_, d)| *d < 8.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    })
}

/// The dragon's standing height and its length in flight (the same dragon, side on).
const TALL: f32 = 84.0;
const LONG: f32 = 124.0;

/// Somewhere the dragon can perch.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Perch {
    /// On the selected game's title flourish.
    Title,
    /// On top of whatever is selected (a game card, a Pokémon, a row).
    Sel,
    /// On button hint n (counted from the last drawn).
    Chip(usize),
    /// On library card n (the game it landed on, even once it's no longer selected).
    Card(usize),
    /// Off the left or right edge of the screen.
    Off(bool),
}

/// Where a perch is now, as (x, bottom), if it's on screen.
fn perch_at(p: Perch, t: f32, lw: f32) -> Option<(f32, f32)> {
    match p {
        Perch::Title => LAST_TITLE.with(|l| *l.borrow()).filter(|l| t - l.3 < 0.5).map(|(x, y, w, _)| (x + w * 0.8, y - 2.0)),
        Perch::Sel => LAST_SEL.with(|l| *l.borrow()).filter(|l| t - l.4 < 0.5).map(|(x, y, w, _, _)| (x + w / 2.0, y + 6.0)),
        Perch::Chip(n) => CHIPS_LAST.with(|c| {
            let c = c.borrow();
            (!c.is_empty()).then(|| {
                let (x, y, w, h) = c[n % c.len()];
                // A top hint: where its body hangs below (it flies straight there).
                if y < 140.0 { (x + w / 2.0, y + h * 0.72 + TALL) } else { (x + w / 2.0, y + 2.0) }
            })
        }),
        Perch::Card(i) => CARDS.with(|c| c.borrow().get(&i).copied()).filter(|v| t - v.4 < 0.5).map(|(x, y, w, _, _)| (x + w / 2.0, y + 6.0)),
        Perch::Off(left) => Some((if left { -200.0 } else { lw + 200.0 }, 250.0)),
    }
}

/// A button hint for the dragon to fly to: random, or LANTERN_TEST_DRAGON_CHIP=n (a
/// test hook).
fn pick_chip(seed: u32) -> Perch {
    if let Some(n) = std::env::var("LANTERN_TEST_DRAGON_CHIP").ok().and_then(|v| v.parse().ok()) {
        return Perch::Chip(n);
    }
    let chips = CHIPS_LAST.with(|c| c.borrow().len()).max(1);
    Perch::Chip((rnd(seed, 93) * chips as f32) as usize)
}

/// A button hint too near the top of the screen to stand on: the dragon hangs from it
/// instead. Its (x, y, w, h) if so.
fn hang_from(p: Perch) -> Option<(f32, f32, f32, f32)> {
    let Perch::Chip(n) = p else { return None };
    CHIPS_LAST.with(|c| {
        let c = c.borrow();
        (!c.is_empty()).then(|| c[n % c.len()]).filter(|ch| ch.1 < 140.0)
    })
}

/// What the dragon is doing.
#[derive(Clone, Copy)]
enum Doing {
    /// Away until this time.
    Away(f32),
    /// In the air: from a point, to a perch, since a time, taking this long.
    Flying { from: (f32, f32), to: Perch, since: f32, dur: f32 },
    /// On a perch since a time: where it landed (to tell if the perch moves) and
    /// which way it faced.
    Perched { on: Perch, since: f32, landed: (f32, f32), right: bool },
}

struct DragonState {
    doing: Doing,
    /// Perches still to visit this pass.
    plan: Vec<Perch>,
    /// Which way it'll leave, and how many passes it has flown.
    exit_left: bool,
    passes: u32,
    /// Take-offs, for their dust and sonic boom: (x, bottom, when).
    booms: Vec<(f32, f32, f32)>,
    /// Set while flying off a hint it hung from (its pose fades out hanging).
    from_hang: bool,
    /// Cracks its claws left in a hint it hung from: (x, y, size, when it grabbed,
    /// when it let go, the hint's rect to keep them inside).
    cracks: Vec<(f32, f32, f32, f32, Option<f32>, (f32, f32, f32, f32))>,
}

thread_local! {
    static DRAGON_STATE: RefCell<Option<DragonState>> = const { RefCell::new(None) };
}

/// The dragon, every 25 s or so: streaks in from one side and visits the title, the
/// selected game and a button hint in turn. On each it lands with a dip, breathes,
/// turns to face the next, crouches and launches in a fast arc with speed streaks, a
/// dust cloud and a sonic boom; then it flies off the far side. It remembers where it
/// is, so picking another game doesn't reset it: if its perch moves (the selection or
/// the title changes) it hops straight to where that perch is now, and it steers
/// toward a perch that moves while it's flying there. Standing and flying are drawn at
/// the same scale.
fn dragon(gfx: &mut Gfx, t: f32, lw: f32) {
    const HOP: f32 = 0.55; // seconds in the air between perches
    const EDGE: f32 = 0.85; // flying in or out
    const STAY: f32 = 3.6; // seconds on a perch
    const GAP: f32 = 22.0; // seconds away between passes
    let th = crate::settings::theme();
    let deep = |a: u8, b: u8| ((a as f32) * 0.72 + (b as f32) * 0.28) as u8;
    let tint = if crate::settings::light().is_some() { rgba(40, 36, 80, 200) } else { rgba(deep(th.bg.r, th.accent.r), deep(th.bg.g, th.accent.g), deep(th.bg.b, th.accent.b), 240) };
    let glow = Color::RGBA(th.accent.r, th.accent.g, th.accent.b, 150);
    let draw_a = |gfx: &mut Gfx, which: usize, x: f32, b: f32, ws: f32, hs: f32, deg: f32, flip: bool, a: f32, from_top: bool| {
        let size = if which == 0 { TALL } else { LONG };
        // An even rim: the shape in the palette's colour, nudged out each way.
        for (ox, oy) in [(-1.6, 0.0), (1.6, 0.0), (0.0, -1.6), (0.0, 1.6)] {
            silhouette_at(gfx, which, x + ox, b + oy, size, ws, hs, deg, fade(glow, 0.6 * a), flip, from_top);
        }
        silhouette_at(gfx, which, x, b, size, ws, hs, deg, fade(tint, a), flip, from_top);
    };
    let draw = |gfx: &mut Gfx, which: usize, x: f32, b: f32, ws: f32, hs: f32, deg: f32, flip: bool| draw_a(gfx, which, x, b, ws, hs, deg, flip, 1.0, false);
    // Hanging: the same, swinging from its top.
    let hang = |gfx: &mut Gfx, x: f32, b: f32, ws: f32, hs: f32, deg: f32, flip: bool| draw_a(gfx, 0, x, b, ws, hs, deg, flip, 1.0, true);
    // Poses blend for a moment as it lands and takes off, instead of swapping.
    const BLEND: f32 = 0.14;
    DRAGON_STATE.with(|c| {
        let mut c = c.borrow_mut();
        // First seen: away for a few seconds.
        let ch = c.get_or_insert_with(|| DragonState { doing: Doing::Away(t + 4.0), plan: Vec::new(), exit_left: false, passes: 0, booms: Vec::new(), cracks: Vec::new(), from_hang: false });
        // Time can jump back if Motion changes; start over then.
        if let Doing::Away(until) = ch.doing {
            if until - t > GAP + 5.0 {
                ch.doing = Doing::Away(t + 2.0);
            }
        }
        // Launch from `from` to the next perch in the plan (or off the far edge).
        let launch = |ch: &mut DragonState, from: (f32, f32), t: f32, boom: bool| {
            let to = loop {
                match ch.plan.first().copied() {
                    Some(p) if perch_at(p, t, lw).is_some() => {
                        ch.plan.remove(0);
                        break p;
                    }
                    Some(_) => {
                        ch.plan.remove(0);
                    }
                    None => break Perch::Off(ch.exit_left),
                }
            };
            if boom {
                ch.booms.push((from.0, from.1, t));
            }
            for c in ch.cracks.iter_mut().filter(|c| c.4.is_none()) {
                c.4 = Some(t);
            }
            let dur = if matches!(to, Perch::Off(_)) { EDGE } else { HOP };
            ch.from_hang = false;
            ch.doing = Doing::Flying { from, to, since: t, dur };
        };
        match ch.doing {
            Doing::Away(until) => {
                if t >= until {
                    // A new pass: in from one side, the perches in a new order.
                    ch.passes += 1;
                    let from_left = ch.passes % 2 == 1;
                    ch.exit_left = !from_left;
                    let chip = pick_chip(ch.passes * 7 + 1);
                    let mut plan = vec![Perch::Title, Perch::Sel, chip];
                    let r = (rnd(ch.passes, 5) * 3.0) as usize % 3;
                    plan.rotate_left(r);
                    ch.plan = plan;
                    let start = perch_at(Perch::Off(from_left), t, lw).unwrap_or((-200.0, 250.0));
                    launch(ch, start, t, false);
                    if let Doing::Flying { dur, .. } = &mut ch.doing {
                        *dur = EDGE;
                    }
                }
            }
            Doing::Flying { to, since, dur, .. } => {
                if t - since >= dur {
                    match perch_at(to, t, lw) {
                        _ if matches!(to, Perch::Off(_)) => ch.doing = Doing::Away(t + GAP),
                        Some(at) => {
                            let from = match ch.doing {
                                Doing::Flying { from, .. } => from,
                                _ => at,
                            };
                            // Landing on the selected game: hold on to that card.
                            let on = if to == Perch::Sel { selected_card(t).map(Perch::Card).unwrap_or(to) } else { to };
                            let landed = perch_at(on, t, lw).unwrap_or(at);
                            // Hanging from a hint: its claws dig in, cracking it.
                            if let Some(r) = hang_from(on) {
                                for side in [-1.0f32, 1.0] {
                                    ch.cracks.push((landed.0 + side * r.3 * 0.38, r.1 + r.3 * 0.7, r.3 * 2.2, t, None, r));
                                }
                            }
                            ch.doing = Doing::Perched { on, since: t, landed, right: at.0 > from.0 };
                        }
                        // Its perch went away mid-flight: on to the next.
                        None => {
                            let from = match ch.doing {
                                Doing::Flying { from, .. } => from,
                                _ => (lw / 2.0, 250.0),
                            };
                            launch(ch, from, t, false);
                        }
                    }
                }
            }
            Doing::Perched { on, since, landed, .. } => {
                // Picking other games along the row doesn't move it: it rides its card.
                // But if the card scrolls up or down a row, disappears, or nears the
                // screen's edge, it hops to a button hint (they stay put); a selection
                // that isn't a card (a list row) works the same way.
                let here = perch_at(on, t, lw);
                let shifted = match on {
                    Perch::Card(_) | Perch::Sel => match here {
                        Some(h) => (h.1 - landed.1).abs() > 30.0 || h.0 < 50.0 || h.0 > lw - 50.0 || (on == Perch::Sel && (h.0 - landed.0).abs() > 30.0),
                        None => true,
                    },
                    _ => false,
                };
                let hung = hang_from(on);
                if shifted {
                    ch.plan.insert(0, pick_chip((t * 1000.0) as u32));
                    let from = here.unwrap_or(landed);
                    launch(ch, from, t, true);
                } else if here.is_none() || t - since >= STAY {
                    launch(ch, here.unwrap_or(landed), t, true);
                }
                // Off a hint it hung from: the dust and boom come from its claws.
                if let (Some(r), Doing::Flying { .. }) = (hung, ch.doing) {
                    ch.from_hang = true;
                    if let Some(b) = ch.booms.last_mut() {
                        b.1 = r.1 + r.3;
                    }
                }
            }
        }
        ch.booms.retain(|b| t - b.2 < 0.8);
        // Draw: the take-off effects, then the dragon.
        for &(fx, fy, at) in &ch.booms {
            let since = t - at;
            let e = since / 0.8;
            let fadeout = (1.0 - e).powi(2);
            // Dust: puffs thrown out sideways along the perch, rising and spreading.
            for j in 0..12u32 {
                let side = if j % 2 == 0 { 1.0 } else { -1.0 };
                let reach = (20.0 + rnd(j, 71) * 50.0) * (1.0 - (1.0 - e).powi(3));
                let px = fx + side * reach;
                let py = fy - 4.0 - e * (8.0 + rnd(j, 72) * 18.0);
                let sz = (14.0 + rnd(j, 73) * 16.0) * (0.5 + e);
                let dust = if crate::settings::light().is_some() { rgba(150, 140, 130, 255) } else { rgba(200, 190, 210, 255) };
                sprite(gfx, Shape::Glow, px, py, sz * 1.3, sz, 0.0, fade(dust, fadeout * 0.9));
            }
            // The boom: a flattened ring blasting out, a fainter one behind it.
            for (lag, a) in [(0.0, 0.9), (0.12, 0.5)] {
                let k = ((since - lag) / 0.5).clamp(0.0, 1.0);
                if since > lag && k < 1.0 {
                    let w = 30.0 + 220.0 * (1.0 - (1.0 - k).powi(2));
                    sprite(gfx, Shape::Ring, fx, fy - 30.0, w, w * 0.42, 0.0, fade(rgba(235, 240, 255, 255), (1.0 - k) * a));
                }
            }
        }
        // Cracks: spread fast as the claws dig in, fade a second after it lets go.
        ch.cracks.retain(|c| c.4.is_none_or(|l| t - l < 1.2));
        for &(cx, cy, size, at, left, (rx, ry, rw, rh)) in &ch.cracks {
            // Only on the hint itself, like cracked glass.
            gfx.canvas.set_clip_rect(Some(gfx.r(rx, ry, rw, rh)));
            let grow = ((t - at) / 0.15).clamp(0.0, 1.0);
            let a = left.map(|l| 1.0 - (t - l) / 1.2).unwrap_or(1.0).clamp(0.0, 1.0);
            let sz = size * (0.3 + 0.7 * grow);
            let spin = rnd((cx * 7.0) as u32, 9) * 360.0;
            // A pale edge under a dark line, so it shows on light and dark hints.
            sprite(gfx, Shape::Crack, cx + 0.8, cy + 0.8, sz, sz, spin, fade(rgba(255, 255, 255, 255), a * 0.55));
            sprite(gfx, Shape::Crack, cx, cy, sz, sz, spin, fade(rgba(16, 14, 22, 255), a * 0.9));
            gfx.canvas.set_clip_rect(None);
            // Falling glass: a burst as the claws dig in, a shard now and then while it
            // hangs, a last few as it lets go; each tumbles, glints and fades.
            let mut drops: Vec<(f32, u32)> = (0..3).map(|j| (at, j)).collect();
            let end = left.unwrap_or(t);
            let mut k = 1;
            while at + k as f32 * 1.8 < end {
                drops.push((at + k as f32 * 1.8, 100 + k));
                k += 1;
            }
            if let Some(l) = left {
                drops.extend((0..2).map(|j| (l, 200 + j)));
            }
            for (born, j) in drops {
                let age = t - born;
                if !(0.0..1.4).contains(&age) {
                    continue;
                }
                let seed = j + (cx * 3.0) as u32;
                let vx = (rnd(seed, 11) - 0.5) * 90.0;
                let x = cx + (rnd(seed, 12) - 0.5) * size * 0.4 + vx * age;
                let y = cy + 10.0 * age + 0.5 * 900.0 * age * age;
                let sz = 5.0 + rnd(seed, 13) * 7.0;
                let spin = rnd(seed, 14) * 360.0 + age * (rnd(seed, 15) - 0.5) * 900.0;
                let fadeout = (1.0 - age / 1.4).clamp(0.0, 1.0);
                sprite(gfx, Shape::Shard, x, y, sz * 0.5, sz, spin, fade(rgba(230, 236, 245, 255), fadeout));
                // A glint as it turns.
                let gl = ((age * 14.0 + rnd(seed, 16) * 6.0).sin()).max(0.0).powi(8);
                if gl > 0.1 {
                    sprite(gfx, Shape::Spark, x, y, sz * 1.8 * gl, sz * 1.8 * gl, 0.0, fade(rgba(255, 255, 255, 255), fadeout));
                }
            }
        }
        match ch.doing {
            Doing::Away(_) => {}
            Doing::Flying { from, to, since, dur } => {
                // A quick arc to wherever the perch is now, nose along the way it's
                // going, speed streaks behind.
                let Some(b) = perch_at(to, t, lw) else { return };
                let a = from;
                let k = ((t - since) / dur).clamp(0.0, 1.0);
                let pos = |k: f32| {
                    let e = k * k * (3.0 - 2.0 * k);
                    let dist = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
                    let lift = (40.0 + dist * 0.12).min(130.0) * (k * PI).sin();
                    (a.0 + (b.0 - a.0) * e, a.1 + (b.1 - a.1) * e - lift)
                };
                let (x, y) = pos(k);
                let (x2, y2) = pos((k + 0.02).min(1.0));
                let right = b.0 > a.0;
                let ang = (y2 - y).atan2((x2 - x).abs().max(0.01)).to_degrees().clamp(-35.0, 35.0);
                let deg = if right { ang } else { -ang };
                let speed = (k * PI).sin();
                for st in 0..7u32 {
                    // Each streak keeps its lane and stretches smoothly.
                    let off = (rnd(st, 17) - 0.5) * 30.0 + (t * 6.0 + st as f32 * 1.7).sin() * 2.0;
                    let len = 55.0 + 35.0 * (t * 9.0 + st as f32 * 2.3).sin() + rnd(st + 9, 18) * 25.0;
                    let back = if right { -1.0 } else { 1.0 };
                    let (hx, hy) = (x + back * (LONG * 0.45 + len * 0.5), y - 18.0 + off);
                    sprite(gfx, Shape::Glow, hx, hy, len, 2.4, deg, fade(rgba(230, 236, 255, 255), speed * 0.75));
                }
                let since_off = t - since;
                let blend = (since_off / BLEND).clamp(0.0, 1.0);
                // (Not from off screen; from a top hint, the hanging pose.)
                if blend < 1.0 && from.0 > -100.0 && from.0 < lw + 100.0 {
                    draw_a(gfx, 0, from.0, from.1, 1.0, 1.0, 0.0, right, 1.0 - blend, ch.from_hang);
                }
                draw_a(gfx, 1, x, y + 12.0, 1.0, 1.0, deg, right, blend.max(0.25), false);
            }
            Doing::Perched { on, since, landed, right } => {
                // Rides its card or hint. On the title it keeps its spot, stepping in
                // only if a shorter title would leave it standing on nothing.
                let (x, b) = match on {
                    Perch::Title => {
                        let end = LAST_TITLE.with(|l| *l.borrow()).map(|(x, _, w, _)| x + w - 12.0).unwrap_or(landed.0);
                        (landed.0.min(end), landed.1)
                    }
                    _ => perch_at(on, t, lw).unwrap_or(landed),
                };
                let clock = t - since;
                // Turns to face the next perch (squashing partway, never vanishing).
                let next = ch.plan.iter().find_map(|p| perch_at(*p, t, lw)).or_else(|| perch_at(Perch::Off(ch.exit_left), t, lw));
                let next_right = next.map(|n| n.0 > x).unwrap_or(right);
                let land = (1.0 - (clock / 0.25).min(1.0)) * 0.12;
                let crouch = ((clock - (STAY - 0.3)) / 0.3).clamp(0.0, 1.0) * 0.12;
                let breathe = (clock * 2.6).sin() * 0.025;
                let turn = ((clock - 1.6) / 0.5).clamp(0.0, 1.0);
                let facing = if right == next_right || turn < 0.5 { right } else { next_right };
                let ws = if right == next_right { 1.0 } else { 0.45 + 0.55 * (turn * PI).cos().abs() };
                // Just landed: the flying pose fades into the standing one.
                let blend = (clock / BLEND).clamp(0.0, 1.0);
                if blend < 1.0 {
                    draw_a(gfx, 1, x, b + 12.0, 1.0, 1.0, 0.0, right, 1.0 - blend, false);
                }
                if let Some((_, cy, _, chh)) = hang_from(on) {
                    // Hanging: claws dug into the hint's lower edge, body dangling below
                    // it and swinging from its grip like a pendulum — a big swing as it
                    // catches hold, settling into a gentle sway; a pull-up before it
                    // lets go.
                    let swing = (16.0 * (-clock * 1.3).exp() + 5.0) * (clock * 2.4).sin();
                    let pull = crouch * 2.0 * TALL * 0.15;
                    let bottom = cy + chh * 0.72 + TALL * (1.0 + breathe) - pull;
                    hang(gfx, x, bottom, ws, 1.0 + breathe, swing * (1.0 - crouch * 6.0).max(0.0), facing);
                } else {
                    draw(gfx, 0, x, b, ws, 1.0 + breathe - land - crouch, 0.0, facing);
                }
            }
        }
    });
}

// ---- paths -------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct P {
    x: f32,
    y: f32,
    /// Outward normal.
    nx: f32,
    ny: f32,
}

/// Points every `step` round a rounded rect, `pad` outside it, clockwise from the
/// middle of the bottom edge (the left side comes first).
fn rect_path(x: f32, y: f32, w: f32, h: f32, r: f32, pad: f32, step: f32) -> Vec<P> {
    let (x0, y0, x1, y1) = (x - pad, y - pad, x + w + pad, y + h + pad);
    let r = (r + pad).min((x1 - x0) / 2.0).min((y1 - y0) / 2.0).max(0.5);
    let corners = [(x0 + r, y0 + r, PI), (x1 - r, y0 + r, PI * 1.5), (x1 - r, y1 - r, 0.0), (x0 + r, y1 - r, PI * 0.5)];
    let mut pts = Vec::new();
    let mut carry = 0.0f32;
    for k in 0..4 {
        let (cx, cy, a0) = corners[k];
        let (sx, sy) = (cx + r * a0.cos(), cy + r * a0.sin());
        let prev = corners[(k + 3) % 4];
        let pa = prev.2 + PI / 2.0;
        let (px, py) = (prev.0 + r * pa.cos(), prev.1 + r * pa.sin());
        let len = ((sx - px).powi(2) + (sy - py).powi(2)).sqrt();
        let mut d = carry;
        while d < len {
            let t = d / len.max(1e-3);
            pts.push(P { x: px + (sx - px) * t, y: py + (sy - py) * t, nx: a0.cos(), ny: a0.sin() });
            d += step;
        }
        carry = d - len;
        let arc = r * PI / 2.0;
        let mut d = carry;
        while d < arc {
            let a = a0 + d / r;
            pts.push(P { x: cx + r * a.cos(), y: cy + r * a.sin(), nx: a.cos(), ny: a.sin() });
            d += step;
        }
        carry = d - arc;
    }
    let mid = (x0 + x1) / 2.0;
    let start = pts
        .iter()
        .enumerate()
        .filter(|(_, p)| p.ny > 0.99)
        .min_by(|a, b| (a.1.x - mid).abs().total_cmp(&(b.1.x - mid).abs()))
        .map(|(i, _)| i)
        .unwrap_or(0);
    pts.rotate_left(start);
    pts
}

/// Points every `step` along a straight line, normal pointing up.
fn line_path(x: f32, y: f32, w: f32, step: f32) -> Vec<P> {
    let n = (w / step).max(1.0) as usize;
    (0..=n).map(|i| P { x: x + i as f32 * step, y, nx: 0.0, ny: -1.0 }).collect()
}

/// How far a selection has grown in (0..1), timed from when it first showed.
fn growth(x: f32, y: f32, w: f32, h: f32, secs: f32) -> f32 {
    if look().motion == 0.0 {
        return 1.0;
    }
    let t = now();
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    GROWN.with(|g| {
        let mut g = g.borrow_mut();
        g.retain(|v| t - v.5 < 0.3);
        // The same decoration as last frame if it's only moved a little: a title
        // sliding in or a card zooming keeps growing instead of starting over. A jump
        // (another card, a new title's width) starts fresh.
        let i = g.iter().position(|v| (v.0 - cx).abs() < 40.0 && (v.1 - cy).abs() < 40.0 && (v.2 - w).abs() < 12.0 && (v.3 - h).abs() < 12.0);
        let i = i.unwrap_or_else(|| {
            g.push((cx, cy, w, h, t, t));
            g.len() - 1
        });
        let e = &mut g[i];
        *e = (cx, cy, w, h, e.4, t);
        ((t - e.4) / secs).clamp(0.0, 1.0)
    })
}

fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

// ---- edges -------------------------------------------------------------------------

/// Draws an edge decoration along a path. `closed`: a loop round a selection, grown
/// from the bottom both ways; otherwise a line, grown left to right. `bounds` is the
/// thing decorated (x, y, w, h).
fn edge(gfx: &mut Gfx, e: Edge, path: &[P], closed: bool, g: f32, bounds: (f32, f32, f32, f32)) {
    let n = path.len();
    if n < 2 || e == Edge::None {
        return;
    }
    let t = now();
    let amt = look().amount;
    let (bx, by, bw, bh) = bounds;
    // The points grown in so far: (index, how far along 0..1, which front).
    let reach: Vec<(usize, f32, usize)> = if closed {
        let half = n / 2;
        let k = (half as f32 * g) as usize;
        let mut v = Vec::with_capacity(k * 2);
        for s in 0..k {
            v.push((s, s as f32 / half as f32, 0));
            v.push((n - 1 - s, s as f32 / half as f32, 1));
        }
        v
    } else {
        (0..(n as f32 * g) as usize).map(|s| (s, s as f32 / n as f32, 0)).collect()
    };
    match e {
        Edge::None => {}
        Edge::Vines => {
            let front = reach.iter().map(|r| r.1).fold(0.0f32, f32::max);
            // The stem: a dark outline pass, then the green core, tapering as it climbs.
            for pass in 0..2 {
                for &(i, d, f) in &reach {
                    let p = path[i];
                    let wob = (i as f32 * 0.08 + f as f32 * 2.0).sin() * 3.0;
                    let (vx, vy) = (p.x + p.nx * wob, p.y + p.ny * wob);
                    let thick = 6.0 - 2.5 * d;
                    if pass == 0 {
                        sprite(gfx, Shape::Disc, vx, vy, thick + 2.2, thick + 2.2, 0.0, rgba(22, 60, 26, 255));
                    } else {
                        let c = if (i / 7) % 2 == 0 { rgba(70, 150, 60, 255) } else { rgba(84, 166, 66, 255) };
                        sprite(gfx, Shape::Disc, vx, vy, thick, thick, 0.0, c);
                    }
                }
            }
            // Leaves (pairs when lush), tendrils and buds along it.
            let every = ((24.0 / amt.max(0.4)) as usize).max(4);
            for &(i, d, f) in &reach {
                let s = if f == 0 { i } else { n - 1 - i };
                if s % every != every / 2 {
                    continue;
                }
                let p = path[i];
                let k = (s / every) as u32 + f as u32 * 1000;
                let side = if k % 2 == 0 { 1.0 } else { -1.0 };
                let dir = if f == 0 { 1.0 } else { -1.0 };
                let (tx, ty) = (-p.ny * dir, p.nx * dir);
                let grow = ((front - d) * 12.0).clamp(0.0, 1.0);
                if rnd(k, 3) < 0.12 && closed {
                    let ang = ty.atan2(tx) + side * 1.2;
                    let sz = 16.0 * grow;
                    sprite(gfx, Shape::Curl, p.x + p.nx * side * 9.0, p.y + p.ny * side * 9.0, sz, sz, ang.to_degrees() + (t * 0.8 + k as f32).sin() * 6.0, rgba(70, 150, 60, 255));
                    continue;
                }
                for (j, sd) in [side, -side].iter().enumerate() {
                    if j == 1 && rnd(k, 7) > 0.3 * amt {
                        break;
                    }
                    let ang = ty.atan2(tx) + sd * 0.95 + (t * 1.4 + k as f32).sin() * 0.07;
                    let len = (26.0 + rnd(k, 5 + j as u32) * 12.0) * grow;
                    let (lx, ly) = (p.x + ang.cos() * len * 0.48, p.y + ang.sin() * len * 0.48);
                    let tone = [rgba(96, 186, 76, 255), rgba(70, 160, 64, 255), rgba(130, 200, 90, 255)][(rnd(k, 9 + j as u32) * 2.99) as usize];
                    sprite(gfx, Shape::Leaf, lx, ly, len, len * 0.6, ang.to_degrees(), tone);
                }
                if g > 0.95 && rnd(k, 11) < 0.12 * amt {
                    sprite(gfx, Shape::Bud, p.x + p.nx * 6.0, p.y + p.ny * 6.0, 10.0, 13.0, (p.ny.atan2(p.nx) + PI / 2.0).to_degrees(), rgba(255, 255, 255, 255));
                }
            }
            // Flowers where the vines meet, and a corner or two.
            if g > 0.97 {
                let spots: Vec<usize> = if closed { vec![n / 2, n / 8, n * 7 / 8] } else { vec![n - 1] };
                for (j, &i) in spots.iter().enumerate() {
                    if j > 0 && amt < 1.0 {
                        break;
                    }
                    let p = path[i];
                    let s = if j == 0 { 26.0 } else { 18.0 };
                    sprite(gfx, Shape::Flower, p.x + p.nx * 2.0, p.y + p.ny * 2.0, s, s, (t * 0.25 + j as f32).sin() * 8.0, rgba(255, 255, 255, 255));
                }
            }
        }
        Edge::Flames => {
            // A glow along the base, flickering flames, embers rising.
            for &(i, _, _) in reach.iter().step_by(3) {
                let p = path[i];
                if p.ny < -0.5 && closed {
                    continue;
                }
                sprite(gfx, Shape::Glow, p.x, p.y, 34.0, 34.0, 0.0, rgba(255, 90, 20, 60));
            }
            let step = ((5.0 / amt.sqrt()) as usize).max(2);
            for &(i, _, _) in &reach {
                if i % step != 0 {
                    continue;
                }
                let p = path[i];
                if p.ny < -0.5 && closed {
                    continue;
                }
                let low = if closed { ((p.y - by) / bh.max(1.0)).clamp(0.0, 1.0) } else { 0.6 };
                let k = i as u32;
                let fl = (t * 8.0 + rnd(k, 1) * 6.0).sin() * 0.5 + (t * 13.0 + rnd(k, 2) * 6.0).sin() * 0.3;
                let size = (20.0 + 22.0 * low) * (0.85 + 0.3 * rnd(k, 3)) * (1.0 + fl * 0.18);
                let lean = if closed { p.nx * 14.0 } else { 0.0 } + fl * 5.0;
                let (fx, fy) = (p.x + p.nx * 4.0, p.y + p.ny.max(0.0) * 4.0 - size * 0.32);
                sprite(gfx, Shape::Flame, fx, fy, size * 0.72, size, lean, rgba(255, 255, 255, 235));
            }
            for e in 0..(14.0 * amt) as u32 {
                let life = (t * (0.5 + rnd(e, 4) * 0.4) + rnd(e, 3)) % 1.0;
                let ex = bx + rnd(e, 1) * bw + (t * 2.0 + e as f32).sin() * 10.0;
                let ey = by - if closed { 0.0 } else { 6.0 } - life * 90.0;
                let s = 4.0 + rnd(e, 6) * 5.0;
                sprite(gfx, Shape::Glow, ex, ey, s * 3.0, s * 3.0, 0.0, fade(rgba(255, 140, 40, 255), (1.0 - life) * g * 0.8));
                sprite(gfx, Shape::Disc, ex, ey, s * 0.5, s * 0.5, 0.0, fade(rgba(255, 230, 160, 255), (1.0 - life) * g));
            }
        }
        Edge::Bubbles => {
            // A rippling ring of light, bubbles rising past.
            for &(i, _, _) in &reach {
                let p = path[i];
                let wv = (i as f32 * 0.11 - t * 3.5).sin() * 2.8;
                let shimmer = 0.6 + 0.4 * (i as f32 * 0.05 + t * 2.0).sin();
                sprite(gfx, Shape::Glow, p.x + p.nx * wv, p.y + p.ny * wv, 9.0, 9.0, 0.0, fade(rgba(80, 180, 255, 255), shimmer * 0.7));
                sprite(gfx, Shape::Disc, p.x + p.nx * wv, p.y + p.ny * wv, 2.6, 2.6, 0.0, fade(rgba(200, 240, 255, 255), shimmer));
            }
            for b in 0..(16.0 * amt) as u32 {
                let life = (t * (0.18 + rnd(b, 4) * 0.2) + rnd(b, 5)) % 1.0;
                let s = (6.0 + rnd(b, 8).powi(2) * 18.0) * g;
                let (px, py) = if closed {
                    let left = rnd(b, 6) < 0.5;
                    (if left { bx - 8.0 - rnd(b, 7) * 20.0 } else { bx + bw + 8.0 + rnd(b, 7) * 20.0 }, by + bh - life * (bh + 40.0))
                } else {
                    (bx + rnd(b, 7) * bw, by - life * 60.0)
                };
                let wob = (t * 2.5 + b as f32 * 1.3).sin() * 5.0;
                let a = if life > 0.85 { (1.0 - life) / 0.15 } else { 1.0 };
                sprite(gfx, Shape::Bubble, px + wob, py, s, s, 0.0, fade(rgba(190, 232, 255, 255), a));
            }
        }
        Edge::Lightning => {
            // A bolt round the edge, re-struck a dozen times a second: a wide glow, a
            // white-hot core, forks reaching out, sparks.
            let strike = (t * 12.0) as u32;
            let jitter = |i: usize| -> f32 {
                let seg_i = (i / 7) as u32;
                let f = (i % 7) as f32 / 7.0;
                let a = rnd(seg_i, strike) * 2.0 - 1.0;
                let b = rnd(seg_i + 1, strike) * 2.0 - 1.0;
                (a + (b - a) * f) * 8.0 + (rnd(i as u32, strike + 77) - 0.5) * 2.0
            };
            for &(i, _, _) in &reach {
                let p = path[i];
                let j = jitter(i);
                sprite(gfx, Shape::Glow, p.x + p.nx * j, p.y + p.ny * j, 22.0, 22.0, 0.0, rgba(255, 220, 60, 70));
            }
            for &(i, _, _) in &reach {
                let p = path[i];
                let j = jitter(i);
                sprite(gfx, Shape::Disc, p.x + p.nx * j, p.y + p.ny * j, 3.2, 3.2, 0.0, rgba(255, 255, 235, 255));
            }
            if !reach.is_empty() {
                for f in 0..(4.0 * amt) as u32 {
                    let r = reach[(rnd(f, strike + 3) * reach.len() as f32) as usize % reach.len()];
                    let p = path[r.0];
                    let j = jitter(r.0);
                    let (mut x, mut y) = (p.x + p.nx * j, p.y + p.ny * j);
                    let len = 8 + (rnd(f, strike + 4) * 10.0) as u32;
                    let side = rnd(f, strike + 6) - 0.5;
                    for k in 0..len {
                        x += p.nx * 2.6 - p.ny * side * 2.0 + (rnd(k, strike + f * 31) - 0.5) * 4.0;
                        y += p.ny * 2.6 + p.nx * side * 2.0 + (rnd(k + 99, strike + f * 31) - 0.5) * 4.0;
                        let a = 1.0 - k as f32 / len as f32;
                        sprite(gfx, Shape::Glow, x, y, 12.0, 12.0, 0.0, fade(rgba(255, 220, 60, 255), a * 0.3));
                        sprite(gfx, Shape::Disc, x, y, 2.2, 2.2, 0.0, fade(rgba(255, 255, 220, 255), a));
                    }
                }
                for k in 0..4u32 {
                    if rnd(k, strike) < 0.5 * g {
                        let (i, _, _) = reach[(rnd(k + 9, strike) * reach.len() as f32) as usize % reach.len()];
                        let p = path[i];
                        let s = 18.0 + rnd(k + 9, strike) * 18.0;
                        sprite(gfx, Shape::Spark, p.x, p.y, s, s, rnd(k, strike + 1) * 90.0, rgba(255, 245, 160, 255));
                    }
                }
            }
        }
        Edge::Frost => {
            // An icy rim, crystal clusters growing out (the corners, or along a line),
            // snowflakes, glints.
            for &(i, _, _) in &reach {
                let p = path[i];
                let a = 0.55 + 0.45 * ((i as f32 * 0.9).sin() * (i as f32 * 0.37).cos()).abs();
                sprite(gfx, Shape::Glow, p.x, p.y, 10.0, 10.0, 0.0, fade(rgba(140, 210, 255, 255), a * 0.6));
                sprite(gfx, Shape::Disc, p.x, p.y, 3.0, 3.0, 0.0, fade(rgba(235, 250, 255, 255), a));
            }
            let spots: Vec<(f32, f32, f32)> = if closed {
                vec![(bx, by, -135.0), (bx + bw, by, -45.0), (bx, by + bh, 135.0), (bx + bw, by + bh, 45.0)]
            } else {
                (0..((bw * g / 110.0) as usize).max(1)).map(|k| (bx + 30.0 + k as f32 * 110.0, by, -90.0)).collect()
            };
            for (k, &(cx, cy, dir)) in spots.iter().enumerate() {
                for s in 0..5u32 {
                    let r = rnd(k as u32 * 7 + s, 21);
                    let ang = dir + (s as f32 - 2.0) * 22.0 + (r - 0.5) * 14.0;
                    let len = (16.0 + r * 22.0) * g * if closed { 1.0 } else { 0.7 };
                    let rad = ang.to_radians();
                    sprite(gfx, Shape::Shard, cx + rad.cos() * len * 0.45, cy + rad.sin() * len * 0.45, len * 0.42, len, ang + 90.0, rgba(255, 255, 255, 240));
                }
                let fs = 22.0 * g;
                sprite(gfx, Shape::Flake, cx, cy, fs, fs, t * 10.0 + k as f32 * 20.0, rgba(235, 248, 255, 255));
            }
            for e in 0..(6.0 * amt) as u32 {
                let tw = ((t * 1.2 + rnd(e, 4) * 9.0).sin() * 0.5 + 0.5).powi(6);
                let p = path[(rnd(e, (t * 0.3) as u32) * n as f32) as usize % n];
                sprite(gfx, Shape::Spark, p.x, p.y, 22.0 * tw, 22.0 * tw, 0.0, rgba(255, 255, 255, 255));
            }
        }
        Edge::Wisps => {
            // Glowing wisps chasing round with long tails; a little ghost peeks out.
            let count = if closed { 3 } else { 2 };
            for k in 0..count {
                let head = ((t * 0.16 + k as f32 / count as f32) % 1.0 * n as f32) as usize;
                for tail in 0..26usize {
                    let i = (head + n * 4 - tail * 2) % n;
                    if !closed && i > head {
                        continue;
                    }
                    let p = path[i];
                    let fd = 1.0 - tail as f32 / 26.0;
                    let bob = (t * 3.0 + k as f32 * 2.0 + tail as f32 * 0.2).sin() * 5.0;
                    let s = (26.0 * fd + 6.0) * g;
                    let c = if k % 2 == 0 { rgba(170, 120, 255, 255) } else { rgba(110, 200, 255, 255) };
                    sprite(gfx, Shape::Glow, p.x + p.nx * bob, p.y + p.ny * bob, s, s, 0.0, fade(c, fd * 0.55));
                }
                let p = path[head.min(n - 1)];
                sprite(gfx, Shape::Glow, p.x, p.y, 12.0 * g, 12.0 * g, 0.0, rgba(255, 255, 255, 200));
            }
            if closed && g > 0.9 {
                let peek = ((t * 0.5).sin() * 0.5 + 0.5).powf(2.0);
                sprite(gfx, Shape::Ghost, bx + bw - 6.0, by + 18.0 - peek * 22.0, 30.0, 34.0, (t * 1.5).sin() * 8.0, rgba(255, 255, 255, (170.0 + 85.0 * peek) as u8));
            }
        }
        Edge::Chains => {
            // Links round the edge, face-on and edge-on in turn, a nut at each corner,
            // a glint of light running along the steel.
            let link = 21.0;
            let every = 5usize;
            let mut idx: Vec<usize> = reach.iter().filter(|r| (if r.2 == 0 { r.0 } else { n - 1 - r.0 }) % every == 0).map(|r| r.0).collect();
            idx.sort_unstable();
            idx.dedup();
            let glint = (t * 0.35) % 1.0;
            for &i in &idx {
                let p = path[i];
                let ang = p.ny.atan2(p.nx).to_degrees() + 90.0;
                let sway = (t * 1.3 + i as f32 * 0.15).sin() * 1.2;
                let (cx, cy) = (p.x + p.nx * (2.0 + sway), p.y + p.ny * (2.0 + sway));
                if (i / every) % 2 == 0 {
                    sprite(gfx, Shape::LinkFace, cx, cy, link * 1.25, link * 0.8, ang, rgba(255, 255, 255, 255));
                } else {
                    sprite(gfx, Shape::LinkEdge, cx, cy, link * 1.2, link * 0.34, ang, rgba(255, 255, 255, 255));
                }
                let near = 1.0 - (((i as f32 / n as f32) - glint).abs() * 14.0).min(1.0);
                if near > 0.0 {
                    sprite(gfx, Shape::Glow, cx, cy, 22.0, 22.0, 0.0, fade(rgba(220, 235, 255, 255), near * 0.7));
                }
            }
            if g > 0.9 {
                let corners: Vec<(f32, f32)> = if closed { vec![(bx, by), (bx + bw, by), (bx, by + bh), (bx + bw, by + bh)] } else { vec![(bx, by), (bx + bw, by)] };
                for (k, (cx, cy)) in corners.into_iter().enumerate() {
                    sprite(gfx, Shape::Nut, cx, cy, 20.0, 20.0, k as f32 * 17.0, rgba(255, 255, 255, 255));
                }
            }
        }
        Edge::Hearts => {
            // A ring (or ribbon) of hearts beating in turn, a bow on top, sparkles.
            let every = 8usize;
            for &(i, _, f) in &reach {
                let s = if f == 0 { i } else { n - 1 - i };
                if s % every != 0 {
                    continue;
                }
                let p = path[i];
                let k = (s / every) as f32;
                let beat = 1.0 + ((t * 3.0 - k * 0.35).sin().max(0.0)).powi(4) * 0.35;
                let sz = 14.0 * beat;
                let c = if (s / every) % 2 == 0 { rgba(255, 112, 170, 250) } else { rgba(255, 176, 208, 250) };
                sprite(gfx, Shape::Heart, p.x + p.nx * 2.0, p.y + p.ny * 2.0, sz, sz, (k * 0.7 + t).sin() * 12.0, c);
            }
            if g > 0.9 {
                let (cx, cy) = if closed { (bx + bw / 2.0, by - 6.0) } else { (bx + bw * g, by) };
                let sway = (t * 2.0).sin() * 4.0;
                sprite(gfx, Shape::Bow, cx, cy, 42.0, 30.0, sway, rgba(255, 96, 160, 255));
            }
            for e in 0..(6.0 * amt) as u32 {
                let tw = ((t * 1.6 + rnd(e, 4) * 7.0).sin() * 0.5 + 0.5).powi(3);
                let p = path[(rnd(e, (t * 0.5) as u32) * n as f32) as usize % n];
                sprite(gfx, Shape::Spark, p.x + p.nx * 14.0, p.y + p.ny * 14.0, 18.0 * tw * g, 18.0 * tw * g, 0.0, rgba(255, 236, 160, 255));
            }
        }
        Edge::Scales => {
            // Two staggered rows of dragon scales, pointing outward, a shimmer passing
            // along them; the dragon perched on the corner once they're all in.
            let every = 5usize;
            let shimmer = (t * 0.3) % 1.0;
            for row in 0..2 {
                for &(i, _, f) in &reach {
                    let s = if f == 0 { i } else { n - 1 - i };
                    if (s + row * 2) % every != 0 {
                        continue;
                    }
                    let p = path[i];
                    let out = if row == 0 { 7.0 } else { 1.0 };
                    let ang = p.ny.atan2(p.nx).to_degrees() - 90.0;
                    let near = 1.0 - (((i as f32 / n as f32) - shimmer).abs() * 10.0).min(1.0);
                    let base = if (s / every + row) % 2 == 0 { (70.0, 92.0, 190.0) } else { (52.0, 70.0, 160.0) };
                    let lift = near * 70.0;
                    let c = rgba((base.0 + lift) as u8, (base.1 + lift) as u8, (base.2 + lift * 0.6) as u8, 255);
                    sprite(gfx, Shape::Scale, p.x + p.nx * out, p.y + p.ny * out, 17.0, 22.0, ang, c);
                }
            }
        }
        Edge::Sparkles => {
            // Twinkling stars in soft colours, a glittering comet, hearts floating up.
            let colours = [rgba(255, 170, 220, 255), rgba(200, 170, 255, 255), rgba(170, 240, 220, 255), rgba(255, 240, 180, 255)];
            for s in 0..(18.0 * amt) as u32 {
                let i = (rnd(s, 1) * n as f32) as usize % n;
                if !closed && (i as f32 / n as f32) > g {
                    continue;
                }
                let p = path[i];
                let tw = ((t * (1.5 + rnd(s, 2) * 2.0) + rnd(s, 3) * 9.0).sin() * 0.5 + 0.5).powi(3);
                let off = (rnd(s, 4) - 0.3) * 14.0;
                let sz = (10.0 + rnd(s, 5) * 18.0) * tw * g;
                sprite(gfx, Shape::Spark, p.x + p.nx * off, p.y + p.ny * off, sz, sz, rnd(s, 6) * 45.0, colours[s as usize % 4]);
            }
            let head = ((t * 0.22) % 1.0 * n as f32) as usize;
            for tail in 0..30usize {
                let i = (head + n * 4 - tail * 2) % n;
                if !closed && i > head {
                    continue;
                }
                let p = path[i];
                let fd = 1.0 - tail as f32 / 30.0;
                let jx = (rnd(tail as u32, (t * 20.0) as u32) - 0.5) * 6.0;
                sprite(gfx, Shape::Glow, p.x + jx, p.y + jx * 0.5, 10.0 * fd + 2.0, 10.0 * fd + 2.0, 0.0, fade(colours[tail % 4], fd * g));
            }
            if closed {
                for h in 0..(4.0 * amt) as u32 {
                    let life = (t * 0.25 + rnd(h, 8)) % 1.0;
                    let hx = bx + rnd(h, 9) * bw + (t * 2.0 + h as f32).sin() * 8.0;
                    let s = (10.0 + rnd(h, 10) * 8.0) * g;
                    sprite(gfx, Shape::Heart, hx, by - life * 60.0 + 10.0, s, s, (t * 2.0 + h as f32).sin() * 12.0, fade(rgba(255, 130, 180, 255), (1.0 - life) * 0.9));
                }
            }
        }
    }
}

// ---- what callers use --------------------------------------------------------------

/// Decorates a selected rect (a game card, a Pokémon tile, a list row): drawn after it.
pub fn selection(gfx: &mut Gfx, x: f32, y: f32, w: f32, h: f32, radius: f32) {
    // The style's mark is drawn later too, unclipped (flush_edges): it sits outside the rect.
    PENDING_MARKS.with(|p| p.borrow_mut().push((x, y, w, h, radius)));
    // The theme's edge goes round the style's own highlight, so both show.
    let o = crate::skin::selection_outset();
    let (x, y, w, h, radius) = (x - o, y - o, w + 2.0 * o, h + 2.0 * o, radius + o);
    let e = look().select;
    if e == Edge::None {
        return;
    }
    let now_t = now();
    LAST_SEL.with(|l| *l.borrow_mut() = Some((x, y, w, h, now_t)));
    let g = ease(growth(x, y, w, h, 1.0));
    let pad = match e {
        Edge::Chains => 2.0,
        Edge::Vines => 3.0,
        Edge::Flames => 0.0,
        Edge::Hearts => 6.0,
        _ => 4.0,
    };
    let path = rect_path(x, y, w, h, radius, pad, 3.0);
    // Drawn later, on top of whatever the screen draws after it (flush_edges).
    let _ = gfx;
    PENDING_EDGES.with(|p| p.borrow_mut().push((e, path, g, (x, y, w, h))));
}

thread_local! {
    /// Selection edges waiting to be drawn on top: (edge, path, growth, bounds).
    static PENDING_EDGES: RefCell<Vec<(Edge, Vec<P>, f32, (f32, f32, f32, f32))>> = const { RefCell::new(Vec::new()) };
    /// Interface-style selection marks waiting to be drawn: (x, y, w, h, radius).
    static PENDING_MARKS: RefCell<Vec<(f32, f32, f32, f32, f32)>> = const { RefCell::new(Vec::new()) };
}

/// Draws the selection edges held back this frame, over everything drawn so far and
/// unclipped, so other pictures and bars don't hide them. Runs before anything that
/// covers the screen (a dialog's dimming, a pop-up), the overlay and the frame's end.
pub fn flush_edges(gfx: &mut Gfx) {
    let pending = PENDING_EDGES.with(|p| std::mem::take(&mut *p.borrow_mut()));
    let marks = PENDING_MARKS.with(|p| std::mem::take(&mut *p.borrow_mut()));
    if pending.is_empty() && marks.is_empty() {
        return;
    }
    let clip = gfx.canvas.clip_rect();
    gfx.canvas.set_clip_rect(None);
    for (x, y, w, h, r) in marks {
        crate::skin::selection(gfx, x, y, w, h, r);
    }
    for (e, path, g, bounds) in pending {
        edge(gfx, e, &path, true, g, bounds);
    }
    gfx.canvas.set_clip_rect(clip);
}

/// Decorates the line under a title, from x to x + w at y.
pub fn underline(gfx: &mut Gfx, x: f32, y: f32, w: f32) {
    let e = look().title;
    if e == Edge::None || w < 10.0 {
        return;
    }
    let now_t = now();
    LAST_TITLE.with(|l| *l.borrow_mut() = Some((x, y, w, now_t)));
    let g = ease(growth(x, y, w, 1.0, 1.2));
    let path = line_path(x, y, w, 3.0);
    edge(gfx, e, &path, false, g, (x, y, w, 0.0));
}

/// Draws a button chip's shape. False for the plain round chip (the caller draws it).
pub fn chip(gfx: &mut Gfx, x: f32, y: f32, w: f32, h: f32, fill: Color) -> bool {
    CHIPS_NOW.with(|c| c.borrow_mut().push((x, y, w, h)));
    let c = look().chip;
    if c == Chip::Pill {
        return false;
    }
    // Turned round on a light palette, like the letters on it.
    let fill = crate::settings::adapt(fill);
    let t = now();
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    // False until the shaped chip is built: the caller draws a plain one meanwhile.
    let mut drawn = true;
    match c {
        Chip::Pill => {}
        Chip::Leaf => {
            let (lw, lh) = (w * 1.25 + h * 0.3, h * 1.15);
            let sway = (t * 1.4 + x * 0.05).sin() * 3.0;
            sprite(gfx, Shape::Curl, x - h * 0.05, cy + h * 0.35, h * 0.45, h * 0.45, 200.0, rgba(60, 120, 50, 255));
            drawn = sprite(gfx, Shape::LeafChip, cx, cy, lw, lh, -5.0 + sway, fill);
        }
        Chip::Flame => {
            let flick = (t * 8.0 + x * 0.1).sin() * 0.04;
            sprite(gfx, Shape::Glow, cx, cy, w * 1.6, h * 1.8, 0.0, fade(fill, 0.35));
            drawn = sprite(gfx, Shape::FlameChip, cx, cy - h * 0.2, w * 1.1, h * (1.4 + flick), 0.0, fill);
        }
        Chip::Bubble => drawn = sprite(gfx, Shape::BubbleChip, cx, cy, w * 1.06, h * 1.06, 0.0, fill),
        Chip::Bolt => {
            drawn = sprite(gfx, Shape::BoltChip, cx, cy, w * 1.15, h, 0.0, fill);
            if rnd(x as u32, (t * 6.0) as u32) < 0.18 {
                sprite(gfx, Shape::Spark, x + w * 1.05, y + 2.0, h * 0.7, h * 0.7, 0.0, rgba(255, 245, 150, 255));
            }
        }
        Chip::Crystal => {
            drawn = sprite(gfx, Shape::CrystalChip, cx, cy, w * 1.12, h, 0.0, fill);
            let tw = ((t * 1.1 + x * 0.03).sin() * 0.5 + 0.5).powi(6);
            sprite(gfx, Shape::Spark, x + w * 0.85, y + h * 0.15, h * 0.7 * tw, h * 0.7 * tw, 0.0, rgba(255, 255, 255, 255));
        }
        Chip::Ghost => drawn = sprite(gfx, Shape::GhostChip, cx, cy + chip_bob(x) + h * 0.06, w * 1.05, h * 1.18, 0.0, fade(fill, 0.92)),
        Chip::Plate => drawn = sprite(gfx, Shape::PlateChip, cx, cy, w * 1.12, h * 1.02, 0.0, fill),
        Chip::Puffy => {
            // A puffy round chip with a little heart pinned to its corner.
            drawn = sprite(gfx, Shape::BubbleChip, cx, cy, w * 1.08, h * 1.08, 0.0, fill);
            let beat = 1.0 + ((t * 3.0 + x * 0.02).sin().max(0.0)).powi(4) * 0.3;
            sprite(gfx, Shape::Heart, x + w + h * 0.02, y + h * 0.08, h * 0.42 * beat, h * 0.42 * beat, 15.0, rgba(255, 110, 170, 255));
        }
        Chip::Scale => drawn = sprite(gfx, Shape::ScaleChip, cx, cy, w * 1.1, h * 1.04, 0.0, fill),
        Chip::Lace => {
            drawn = sprite(gfx, Shape::LaceChip, cx, cy, w * 1.18, h * 1.12, 0.0, fill);
            let tw = ((t * 1.7 + x * 0.05).sin() * 0.5 + 0.5).powi(4);
            sprite(gfx, Shape::Spark, x + w * 0.92, y + h * 0.1, h * 0.6 * tw, h * 0.6 * tw, 0.0, rgba(255, 200, 235, 255));
        }
    }
    drawn
}

/// A controller button icon in a hint, centred at (cx, cy), `size` across, in `c`.
/// False until it's built (the caller shows the button's name meanwhile).
pub fn pad_icon(gfx: &mut Gfx, icon: PadIcon, cx: f32, cy: f32, size: f32, c: Color) -> bool {
    let s = match icon {
        PadIcon::Menu => Shape::IconMenu,
        PadIcon::View => Shape::IconView,
        PadIcon::Plus => Shape::IconPlus,
        PadIcon::Minus => Shape::IconMinus,
        PadIcon::Home => Shape::IconHome,
        PadIcon::Share => Shape::IconShare,
        PadIcon::Guide => Shape::IconGuide,
        PadIcon::Dpad(lit) => Shape::Dpad(lit),
    };
    sprite(gfx, s, cx, cy, size, size, 0.0, c)
}

/// Icons for controller buttons that aren't letters.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PadIcon {
    /// ≡ (Xbox / Steam Deck Menu, PlayStation Options).
    Menu,
    /// Two windows (Xbox / Steam Deck View).
    View,
    Plus,
    Minus,
    Home,
    /// PlayStation Share / Create.
    Share,
    Guide,
    /// D-pad with arms lit: bit 0 up, 1 down, 2 left, 3 right.
    Dpad(u8),
}

/// How far a chip's letters move with it this frame (ghost chips bob).
pub fn chip_bob(x: f32) -> f32 {
    if look().chip == Chip::Ghost { (now() * 2.2 + x * 0.04).sin() * 2.0 } else { 0.0 }
}

/// A meteor in slot `k`: one every five to nine seconds per slot, falling steeply
/// across the screen in about 1.4 s with a flaming tail.
fn meteor(gfx: &mut Gfx, t: f32, k: u32, lw: f32) {
    let period = 5.0 + rnd(k, 31) * 4.0;
    let n = ((t + rnd(k, 32) * period) / period).floor() as u32;
    let p = (t + rnd(k, 32) * period) - n as f32 * period;
    let life = 1.4;
    if p > life || rnd(n, k + 40) < 0.35 {
        return;
    }
    let f = p / life;
    let leftward = rnd(n, k + 41) < 0.5;
    let ang = (62.0 + rnd(n, k + 42) * 14.0).to_radians();
    let (dx, dy) = (ang.cos() * if leftward { -1.0 } else { 1.0 }, ang.sin());
    let sx = rnd(n, k + 43) * lw;
    let travel = 1500.0;
    let (x, y) = (sx - dx * 300.0 + dx * travel * f, -120.0 + dy * travel * f);
    let size = 22.0 + rnd(n, k + 44) * 18.0;
    // Tail: hot light, then layered flames trailing back.
    let tail_deg = (-dx).atan2(dy).to_degrees();
    for j in 0..26u32 {
        let back = j as f32 * size * 0.38;
        let (tx, ty) = (x - dx * back, y - dy * back);
        let fd = 1.0 - j as f32 / 26.0;
        let c = if j < 5 { rgba(255, 240, 190, 255) } else if j < 12 { rgba(255, 170, 60, 255) } else { rgba(230, 70, 40, 255) };
        let wob = ((t * 17.0 + j as f32 * 0.9).sin() * 0.6 + (t * 29.0 + j as f32 * 2.1).sin() * 0.4) * size * 0.15;
        sprite(gfx, Shape::Glow, tx - dy * wob, ty + dx * wob, size * 1.6 * fd + 4.0, size * 1.6 * fd + 4.0, 0.0, fade(c, fd * 0.55));
    }
    for j in 0..5u32 {
        let back = size * (0.9 + j as f32 * 0.75);
        let wob = (t * 13.0 + j as f32 * 1.4).sin() * size * 0.25;
        let (tx, ty) = (x - dx * back - dy * wob, y - dy * back + dx * wob);
        let len = size * (2.6 - j as f32 * 0.3);
        sprite(gfx, Shape::Flame, tx, ty, len * 0.5, len, tail_deg, rgba(255, 255, 255, 230));
    }
    sprite(gfx, Shape::Glow, x, y, size * 3.2, size * 3.2, 0.0, rgba(255, 200, 120, 150));
    sprite(gfx, Shape::Rock, x, y, size, size, t * 120.0 + k as f32 * 50.0, rgba(255, 255, 255, 255));
    // Sparks shed as it goes.
    for j in 0..6u32 {
        let sp = (p * 3.0 + rnd(j, k + 60)) % 1.0;
        let (ex, ey) = (x - dx * size * (1.0 + sp * 6.0) + (rnd(j, n + 61) - 0.5) * 40.0 * sp, y - dy * size * (1.0 + sp * 6.0) + (rnd(j, n + 62) - 0.5) * 40.0 * sp);
        sprite(gfx, Shape::Disc, ex, ey, 3.0, 3.0, 0.0, fade(rgba(255, 220, 150, 255), 1.0 - sp));
    }
}

/// Drawn in front of a screen's content, just before its button hints: the dragon's
/// flight, for the Dragon background.
pub fn overlay(gfx: &mut Gfx) {
    flush_edges(gfx);
    crate::skin::overlay(gfx);
    // Chips drawn since the last overlay are this frame's perches.
    let chips = CHIPS_NOW.with(|c| std::mem::take(&mut *c.borrow_mut()));
    if !chips.is_empty() {
        CHIPS_LAST.with(|c| *c.borrow_mut() = chips);
    }
    if look().back == Back::Dragon {
        let lw = gfx.lw();
        dragon(gfx, now(), lw);
    }
}

/// Particles drifting across the background (behind the screen's content).
pub fn ambient(gfx: &mut Gfx) {
    crate::skin::backdrop(gfx);
    let l = look();
    if l.back == Back::None {
        return;
    }
    let t = now();
    let (lw, lh) = (gfx.lw(), 1080.0);
    for i in 0..(28.0 * l.amount) as u32 {
        let (a, b, c) = (rnd(i, 11), rnd(i, 12), rnd(i, 13));
        // Nearer ones are bigger, brighter and faster.
        let depth = 0.4 + 0.6 * b;
        match l.back {
            Back::None => {}
            Back::Leaves => {
                let life = (t * (0.03 + depth * 0.04) + a) % 1.0;
                let x = c * lw + (t * 0.7 + i as f32).sin() * 50.0 * depth;
                let y = life * (lh + 80.0) - 40.0;
                let s = 20.0 + depth * 24.0;
                // Turning over as it falls: its width squashes and returns.
                let flip = (t * (1.0 + b) + i as f32).cos();
                let col = [rgba(150, 196, 74, 255), rgba(86, 164, 70, 255), rgba(206, 170, 70, 255)][i as usize % 3];
                sprite(gfx, Shape::Leaf, x, y, s, s * 0.55 * (0.3 + 0.7 * flip.abs()), (t * 30.0 * (b - 0.5) + i as f32 * 40.0) % 360.0, fade(col, 0.25 + 0.3 * depth));
            }
            Back::Embers => {
                let life = (t * (0.05 + depth * 0.07) + a) % 1.0;
                let x = c * lw + (t * 1.3 + i as f32).sin() * 25.0;
                let y = lh - life * (lh + 60.0);
                let s = 3.0 + depth * 6.0;
                let fl = 0.6 + 0.4 * (t * 9.0 + i as f32).sin();
                sprite(gfx, Shape::Glow, x, y, s * 4.0, s * 4.0, 0.0, fade(rgba(255, 110, 30, 255), (1.0 - life) * 0.45 * fl));
                sprite(gfx, Shape::Disc, x, y, s * 0.6, s * 0.6, 0.0, fade(rgba(255, 220, 150, 255), (1.0 - life) * fl));
            }
            Back::Bubbles => {
                let life = (t * (0.025 + depth * 0.04) + a) % 1.0;
                let x = c * lw + (t * 0.9 + i as f32).sin() * 14.0;
                let s = 8.0 + depth * 26.0;
                sprite(gfx, Shape::Bubble, x, lh - life * (lh + 60.0), s, s, 0.0, fade(rgba(170, 220, 255, 255), 0.2 + 0.3 * depth));
            }
            Back::Sparks => {
                let phase = t * 1.2 + a * 10.0;
                let slot = phase as u32;
                let on = phase.fract();
                if on < 0.18 {
                    let x = rnd(i, slot) * lw;
                    let y = rnd(i + 50, slot) * lh;
                    let s = (14.0 + depth * 20.0) * (1.0 - on / 0.18);
                    sprite(gfx, Shape::Spark, x, y, s, s, rnd(i, slot + 1) * 90.0, fade(rgba(255, 236, 120, 255), 0.6 * depth));
                    sprite(gfx, Shape::Glow, x, y, s * 2.0, s * 2.0, 0.0, fade(rgba(255, 220, 60, 255), 0.2));
                }
            }
            Back::Snow => {
                let life = (t * (0.02 + depth * 0.035) + a) % 1.0;
                let x = c * lw + (t * 0.5 + i as f32).sin() * 40.0 * depth;
                let y = life * (lh + 40.0) - 20.0;
                let s = 6.0 + depth * 16.0;
                if depth > 0.7 {
                    sprite(gfx, Shape::Flake, x, y, s, s, t * 25.0 * (b - 0.5), fade(rgba(235, 248, 255, 255), 0.35 + 0.3 * depth));
                } else {
                    sprite(gfx, Shape::Disc, x, y, s * 0.35, s * 0.35, 0.0, fade(rgba(235, 248, 255, 255), 0.3 + 0.4 * depth));
                }
            }
            Back::Fog => {
                let p = (t * (0.01 + depth * 0.015) + a) % 1.0;
                let x = p * (lw + 600.0) - 300.0;
                let y = c * lh + (t * 0.4 + i as f32).sin() * 40.0;
                let s = 120.0 + depth * 160.0;
                let col = if i % 2 == 0 { rgba(150, 110, 230, 255) } else { rgba(100, 160, 230, 255) };
                sprite(gfx, Shape::Wisp, x, y, s, s * 0.4, 0.0, fade(col, 0.07 + 0.06 * depth));
            }
            Back::Glints => {
                // Far-off nuts turning slowly, catching the light now and then.
                let p = (t * (0.008 + depth * 0.01) + a) % 1.0;
                let x = c * lw;
                let y = p * (lh + 80.0) - 40.0;
                let s = 8.0 + depth * 16.0;
                sprite(gfx, Shape::Nut, x, y, s, s, t * 20.0 * (b - 0.5), fade(rgba(255, 255, 255, 255), 0.12 + 0.2 * depth));
                let gl = ((t * 0.9 + a * 13.0).sin() * 0.5 + 0.5).powi(12);
                if gl > 0.05 {
                    sprite(gfx, Shape::Spark, x - s * 0.2, y - s * 0.2, s * 2.2 * gl, s * 2.2 * gl, 0.0, rgba(220, 235, 255, 200));
                }
            }
            Back::Hearts => {
                // Hearts floating up, swaying, sparkles blinking between them.
                let life = (t * (0.03 + b * 0.035) + a) % 1.0;
                let x = c * lw + (t * 0.9 + i as f32).sin() * 26.0;
                let y = lh - life * (lh + 60.0);
                if i % 3 == 0 {
                    let tw = ((t * 1.8 + a * 9.0).sin() * 0.5 + 0.5).powi(4);
                    sprite(gfx, Shape::Spark, x, y, 18.0 * tw, 18.0 * tw, 0.0, rgba(255, 220, 150, 150));
                } else {
                    let s = 12.0 + b * 16.0;
                    sprite(gfx, Shape::Heart, x, y, s, s, (t * 1.3 + i as f32).sin() * 15.0, rgba(255, 140, 190, 80));
                }
            }
            Back::Dragon => {
                // Meteors: now and then a flaming rock streaks down the sky.
                if i < 3 {
                    meteor(gfx, t, i, lw);
                }
                // Violet embers drifting up; once, the dragon gliding across far off.
                let life = (t * (0.04 + depth * 0.05) + a) % 1.0;
                let x = c * lw + (t * 1.1 + i as f32).sin() * 30.0;
                let y = lh - life * (lh + 60.0);
                let s = 3.0 + depth * 5.0;
                sprite(gfx, Shape::Glow, x, y, s * 4.0, s * 4.0, 0.0, fade(rgba(140, 110, 255, 255), (1.0 - life) * 0.4));
                sprite(gfx, Shape::Disc, x, y, s * 0.6, s * 0.6, 0.0, fade(rgba(210, 200, 255, 255), (1.0 - life) * 0.9));
            }
            Back::Petals => {
                let life = (t * (0.025 + depth * 0.035) + a) % 1.0;
                let x = c * lw + (t * 0.8 + i as f32).sin() * 60.0 * depth;
                let y = life * (lh + 60.0) - 30.0;
                let s = 9.0 + depth * 12.0;
                let flip = (t * (1.3 + b) + i as f32).cos();
                if i % 4 == 0 {
                    let tw = ((t * 2.0 + a * 9.0).sin() * 0.5 + 0.5).powi(4);
                    sprite(gfx, Shape::Spark, x, y, s * 1.6 * tw, s * 1.6 * tw, 0.0, fade(rgba(255, 210, 240, 255), 0.6));
                } else {
                    sprite(gfx, Shape::Petal, x, y, s * (0.3 + 0.7 * flip.abs()), s * 1.2, (t * 40.0 * (b - 0.5) + i as f32 * 50.0) % 360.0, fade(rgba(255, 186, 214, 255), 0.35 + 0.35 * depth));
                }
            }
        }
    }
}

/// A sample for the Theme screen at (x, y), w wide: a title with its flourish, a
/// selected card, and a row of button chips.
pub fn preview(gfx: &mut Gfx, x: f32, y: f32, w: f32, xbox: bool) {
    let th = crate::settings::theme();
    let (cw, ch) = (170.0, 240.0);
    let cx = x + (w - cw) / 2.0;
    let cy = y + 100.0;
    let tw = gfx.text("Pokémon Lantern", 34.0, true, x, y, Color::RGBA(255, 255, 255, 255), crate::gfx::Align::Left);
    underline(gfx, x, y + 52.0, tw);
    // A selected card with a Poké Ball on it.
    gfx.rounded(cx - 5.0, cy - 5.0, cw + 10.0, ch + 10.0, 17.0, Color::RGBA(255, 255, 255, 235));
    gfx.rounded(cx, cy, cw, ch, 12.0, th.panel);
    gfx.grad_v(cx, cy, cw, ch * 0.53, th.accent, 255, 150);
    gfx.fill(cx, cy + ch * 0.53, cw, 8.0, Color::RGBA(24, 24, 28, 255));
    sprite(gfx, Shape::Disc, cx + cw / 2.0, cy + ch * 0.53 + 4.0, 46.0, 46.0, 0.0, Color::RGBA(24, 24, 28, 255));
    sprite(gfx, Shape::Disc, cx + cw / 2.0, cy + ch * 0.53 + 4.0, 26.0, 26.0, 0.0, Color::RGBA(240, 240, 240, 255));
    selection(gfx, cx, cy, cw, ch, 12.0);
    let items = [("A", "Play", None), ("B", "Back", None), ("Y", "Bank", None), ("Start", "Menu", None)];
    crate::button_row_right(gfx, &items, x + w, cy + ch + 56.0, 20.0, xbox);
}

#[cfg(test)]
mod sheet {
    /// Writes every shape side by side: LANTERN_DECO_OUT=path cargo test deco_sheet -- --ignored
    #[test]
    #[ignore]
    fn deco_sheet() {
        use super::*;
        let Ok(out) = std::env::var("LANTERN_DECO_OUT") else { return };
        let shapes = [
            Shape::Disc, Shape::Glow, Shape::Leaf, Shape::Flower, Shape::Bud, Shape::Curl, Shape::Flame, Shape::Bubble, Shape::Spark, Shape::Bolt,
            Shape::Flake, Shape::Shard, Shape::Wisp, Shape::Ghost, Shape::LinkFace, Shape::LinkEdge, Shape::Nut, Shape::Heart, Shape::Bow, Shape::Petal,
        ];
        let chips = [Shape::LeafChip, Shape::FlameChip, Shape::BubbleChip, Shape::BoltChip, Shape::CrystalChip, Shape::GhostChip, Shape::PlateChip, Shape::LaceChip];
        let mut img = RgbaImage::from_pixel(10 * 130, 2 * 130 + 2 * 90, Rgba([34, 36, 44, 255]));
        for (i, s) in shapes.iter().enumerate() {
            let (w, h) = match s {
                Shape::LinkFace => (128, 82),
                Shape::LinkEdge => (128, 42),
                Shape::Shard => (64, 128),
                Shape::Wisp => (128, 64),
                _ => (128, 128),
            };
            image::imageops::overlay(&mut img, &build(*s, w, h), ((i % 10) * 130) as i64, ((i / 10) * 130) as i64);
        }
        for (i, s) in chips.iter().enumerate() {
            image::imageops::overlay(&mut img, &build(*s, 64, 64), (i * 150) as i64, 268);
            image::imageops::overlay(&mut img, &build(*s, 130, 50), (i * 150) as i64, 352);
        }
        img.save(&out).unwrap();
        flying_img().unwrap().save(out.replace(".png", "-fly.png")).unwrap();
        let mut sc = RgbaImage::from_pixel(560, 200, Rgba([34, 36, 44, 255]));
        image::imageops::overlay(&mut sc, &build(Shape::Scale, 128, 160), 10, 20);
        image::imageops::overlay(&mut sc, &build(Shape::ScaleChip, 260, 100), 180, 50);
        let mut cr = RgbaImage::from_pixel(260, 260, Rgba([240, 240, 240, 255]));
        let crack = build(Shape::Crack, 240, 240);
        for (x, y, p) in crack.enumerate_pixels() {
            let a = p.0[3] as f32 / 255.0;
            let q = cr.get_pixel_mut(x + 10, y + 10);
            for k in 0..3 {
                q.0[k] = (q.0[k] as f32 * (1.0 - a) + 20.0 * a) as u8;
            }
        }
        cr.save(out.replace(".png", "-crack.png")).unwrap();
        let icons = [Shape::IconMenu, Shape::IconView, Shape::IconPlus, Shape::IconMinus, Shape::IconHome, Shape::IconShare, Shape::IconGuide, Shape::Dpad(4), Shape::Dpad(3)];
        let mut ic = RgbaImage::from_pixel(icons.len() as u32 * 80, 80, Rgba([240, 240, 240, 255]));
        for (i, sh) in icons.iter().enumerate() {
            let img = build(*sh, 64, 64);
            for (x, y, p) in img.enumerate_pixels() {
                let a = p.0[3] as f32 / 255.0;
                let q = ic.get_pixel_mut(i as u32 * 80 + 8 + x, 8 + y);
                for k in 0..3 {
                    q.0[k] = (q.0[k] as f32 * (1.0 - a) + 20.0 * a * p.0[k] as f32 / 255.0) as u8;
                }
            }
        }
        ic.save(out.replace(".png", "-icons.png")).unwrap();
        sc.save(out.replace(".png", "-scale.png")).unwrap();
    }
}
