//! Drawing helpers: text, images, gradients, rounded shapes. Layout is done in a
//! 1080-pixel-tall logical space, at least `MIN_LW` wide, scaled to the window by `s`.
//! A window narrower than that keeps the whole layout: it's scaled down to fit the
//! width and centred in the height (`oy`), so nothing overlaps or runs off the side.

use image::{imageops, RgbaImage};
use sdl2::pixels::{Color, PixelFormatEnum};
use sdl2::rect::Rect;
use sdl2::render::{BlendMode, Canvas, Texture, TextureCreator};
use sdl2::video::{Window, WindowContext};
use std::collections::HashMap;
use std::path::Path;

/// Something on screen the mouse can click.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    /// Acts like pressing this key.
    Key(sdl2::keyboard::Keycode),
    /// Library card (game index).
    Card(usize),
    /// Entry in a list (list id, index): 0 bank games, 1 bank rows, 2 menus, 3 add-game rows, 4 settings rows / bank sections, 5 bank filter.
    Item(u8, usize),
}

pub struct Gfx {
    /// Clickable areas drawn this frame (window pixels).
    pub hits: Vec<(Rect, Hit)>,
    /// The text box being typed in this frame (logical x, y, w, h): the on-screen
    /// keyboard opens under it.
    pub field: Option<(f32, f32, f32, f32)>,
    pub canvas: Canvas<Window>,
    pub tc: TextureCreator<WindowContext>,
    /// This renderer's number (see `RENDERER`).
    renderer: u32,
    regular: fontdue::Font,
    bold: fontdue::Font,
    /// Used per character when the main font lacks a glyph (♂ ♀ ★ ✓ …).
    fallback: Option<fontdue::Font>,
    /// A Japanese / Korean font from the system, loaded the first time a character
    /// needs it (None inside: looked for, not there). Lantern doesn't ship one.
    cjk: Option<Option<fontdue::Font>>,
    text: HashMap<(String, u32, bool), Tex>,
    /// Where each rendered text's ink sits in its texture (x0, y0, x1, y1), pixels.
    ink: HashMap<(String, u32, bool), (u32, u32, u32, u32)>,
    grad_v: Tex,
    grad_h: Tex,
    circle: Tex,
    /// Window pixels per logical pixel.
    pub s: f32,
    /// Window pixels from the top of the window to logical y = 0 (a narrow window
    /// centres the 1080-tall layout).
    pub oy: f32,
    /// The area Lantern draws in, window pixels (the whole window, or a test size).
    view: (u32, u32),
    /// The interface style the cached text was drawn for (pixel text differs).
    text_skin: crate::skin::Skin,
    /// A soft round glow (white, alpha falling off to the edge).
    glow: Tex,
    /// Rounded-corner outlines by (radius, thickness) in pixels: one quarter ring each.
    rings: HashMap<(u32, u32), Tex>,
    /// Glass: the frame is drawn into this texture (not straight to the window) so
    /// glass can blur what's behind it; `present` copies it to the window.
    frame: Option<Tex>,
    /// Blur scratch: index k is 1/2^k of the frame's size (0 is full size).
    blur: Vec<Tex>,
    /// Blurs done this frame (capped, so a screen full of small glass stays smooth).
    blurs: u32,
}

/// The narrowest logical width layouts get: narrower windows scale everything down.
pub const MIN_LW: f32 = 1500.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// UI fonts, built into the binary so Lantern looks the same on every system
/// (see assets/fonts/README.md for their licenses).
static FONT_REGULAR: &[u8] = include_bytes!("../assets/fonts/NotoSans-Regular.ttf");
static FONT_BOLD: &[u8] = include_bytes!("../assets/fonts/NotoSans-Bold.ttf");
/// Used per character when Noto Sans lacks a glyph (♂ ♀ ★ ✓ …).
static FONT_FALLBACK: &[u8] = include_bytes!("../assets/fonts/DejaVuSans.ttf");

/// A font installed on the system that has Japanese and Korean (Noto Sans CJK, Source
/// Han Sans, Yu Gothic, Malgun Gothic, Hiragino…): fontconfig's pick on Linux, else the
/// usual places. Font collections (.ttc) use their first face.
fn system_cjk_font() -> Option<fontdue::Font> {
    let mut paths: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(o) = std::process::Command::new("fc-match").args(["-f", "%{file}", "sans-serif:lang=ja"]).output() {
        let p = String::from_utf8_lossy(&o.stdout).trim().to_string();
        if !p.is_empty() {
            paths.push(p.into());
        }
    }
    for p in [
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/adobe-source-han-sans/SourceHanSans-Regular.ttc",
        "C:\\Windows\\Fonts\\YuGothR.ttc",
        "C:\\Windows\\Fonts\\msgothic.ttc",
        "C:\\Windows\\Fonts\\malgun.ttf",
        "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        "/System/Library/Fonts/AppleSDGothicNeo.ttc",
    ] {
        paths.push(p.into());
    }
    paths.into_iter().find_map(|p| {
        let bytes = std::fs::read(&p).ok()?;
        let font = fontdue::Font::from_bytes(bytes, fontdue::FontSettings { collection_index: 0, ..Default::default() }).ok()?;
        // Only worth keeping if it really has kana and Hangul.
        (font.lookup_glyph_index('あ') != 0).then_some(font)
    })
}

fn load_font(bytes: &'static [u8]) -> Result<fontdue::Font, String> {
    fontdue::Font::from_bytes(bytes, fontdue::FontSettings::default()).map_err(|e| e.to_string())
}

/// Which renderer is alive (0: none). Its textures go with it, so a `Tex` from an
/// earlier one (the window is rebuilt after a 3DS game) must neither be drawn nor freed.
static RENDERER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static RENDERERS_MADE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// A texture that frees itself when dropped. Lantern builds SDL with `unsafe_textures`,
/// where a plain `Texture` is never freed: every sprite, card and text texture a screen
/// dropped stayed in video memory until new ones could no longer be made (and text, made
/// on demand, stopped showing).
pub struct Tex(std::mem::ManuallyDrop<Texture>, u32);

impl Tex {
    pub fn new(t: Texture) -> Tex {
        Tex(std::mem::ManuallyDrop::new(t), RENDERER.load(std::sync::atomic::Ordering::SeqCst))
    }

    /// Made by the renderer in use (caches drop the rest and build them again).
    pub fn live(&self) -> bool {
        self.1 == RENDERER.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl std::ops::Deref for Tex {
    type Target = Texture;
    fn deref(&self) -> &Texture {
        &self.0
    }
}

impl std::ops::DerefMut for Tex {
    fn deref_mut(&mut self) -> &mut Texture {
        &mut self.0
    }
}

impl Drop for Tex {
    fn drop(&mut self) {
        // SAFETY: the texture is taken once, here, and never used again.
        let t = unsafe { std::mem::ManuallyDrop::take(&mut self.0) };
        if self.live() {
            // SAFETY: the renderer that made it is still alive.
            unsafe { t.destroy() };
        }
    }
}

pub fn texture_from_rgba(tc: &TextureCreator<WindowContext>, img: &RgbaImage) -> Option<Tex> {
    let mut t = Tex::new(tc.create_texture_static(PixelFormatEnum::ABGR8888, img.width(), img.height()).ok()?);
    t.update(None, img.as_raw(), img.width() as usize * 4).ok()?;
    t.set_blend_mode(BlendMode::Blend);
    Some(t)
}

impl Drop for Gfx {
    fn drop(&mut self) {
        // Runs before the fields go: the canvas (and with it every texture) goes then.
        // A newer renderer may already be the live one.
        let _ = RENDERER.compare_exchange(self.renderer, 0, std::sync::atomic::Ordering::SeqCst, std::sync::atomic::Ordering::SeqCst);
    }
}

impl Gfx {
    pub fn new(canvas: Canvas<Window>) -> Result<Gfx, String> {
        sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", "1");
        let renderer = RENDERERS_MADE.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        RENDERER.store(renderer, std::sync::atomic::Ordering::SeqCst);
        let tc = canvas.texture_creator();
        let regular = load_font(FONT_REGULAR)?;
        let bold = load_font(FONT_BOLD)?;
        let fallback = load_font(FONT_FALLBACK).ok();
        let ramp: Vec<u8> = (0..256).flat_map(|a| [255, 255, 255, a as u8]).collect();
        let grad_v = texture_from_rgba(&tc, &RgbaImage::from_raw(1, 256, ramp.clone()).unwrap())
            .ok_or("texture")?;
        let grad_h =
            texture_from_rgba(&tc, &RgbaImage::from_raw(256, 1, ramp).unwrap()).ok_or("texture")?;
        let n = 128u32;
        let circle_img = RgbaImage::from_fn(n, n, |x, y| {
            let c = n as f32 / 2.0;
            let d = ((x as f32 + 0.5 - c).powi(2) + (y as f32 + 0.5 - c).powi(2)).sqrt();
            let a = (c - d).clamp(0.0, 1.0);
            image::Rgba([255, 255, 255, (a * 255.0) as u8])
        });
        let circle = texture_from_rgba(&tc, &circle_img).ok_or("texture")?;
        let glow_img = RgbaImage::from_fn(n, n, |x, y| {
            let c = n as f32 / 2.0;
            let d = (((x as f32 + 0.5 - c).powi(2) + (y as f32 + 0.5 - c).powi(2)).sqrt() / c).min(1.0);
            image::Rgba([255, 255, 255, ((1.0 - d).powi(2) * 255.0) as u8])
        });
        let glow = texture_from_rgba(&tc, &glow_img).ok_or("texture")?;
        let mut g = Gfx { hits: Vec::new(), field: None, canvas, tc, regular, bold, fallback, cjk: None, text: HashMap::new(), ink: HashMap::new(), grad_v, grad_h, circle, s: 1.0, oy: 0.0, view: (1920, 1080), text_skin: crate::skin::current(), glow, rings: HashMap::new(), frame: None, blur: Vec::new(), blurs: 0, renderer };
        g.update_scale();
        Ok(g)
    }

    /// Shows the frame. With the Glass style the next frame is drawn into a texture
    /// (so glass can blur what's behind it), copied to the window here.
    pub fn present(&mut self) {
        crate::deco::flush_edges(self);
        if let Some(f) = &self.frame {
            // SAFETY: the renderer is alive; null is the window.
            unsafe { sdl2::sys::SDL_SetRenderTarget(self.canvas.raw(), std::ptr::null_mut()) };
            let _ = self.canvas.copy(f, None, None);
        }
        self.canvas.present();
        self.blurs = 0;
        if crate::skin::current() != crate::skin::Skin::Glass {
            self.frame = None;
            self.blur.clear();
            return;
        }
        let size = self.canvas.output_size().unwrap_or((1, 1));
        if self.frame.as_ref().map(|f| (f.query().width, f.query().height)) != Some(size) {
            self.blur.clear();
            self.frame = self.target(size.0, size.1);
        }
        if let Some(f) = &self.frame {
            // SAFETY: the renderer is alive and made this target texture.
            unsafe { sdl2::sys::SDL_SetRenderTarget(self.canvas.raw(), f.raw()) };
        }
    }

    /// A texture to draw into, smoothly scaled, copied without blending.
    fn target(&self, w: u32, h: u32) -> Option<Tex> {
        let mut t = Tex::new(self.tc.create_texture_target(PixelFormatEnum::ARGB8888, w.max(1), h.max(1)).ok()?);
        t.set_blend_mode(BlendMode::None);
        // SAFETY: a live texture.
        unsafe { sdl2::sys::SDL_SetTextureScaleMode(t.raw(), sdl2::sys::SDL_ScaleMode::SDL_ScaleModeLinear) };
        Some(t)
    }

    /// Frosts what's already drawn behind the rounded rectangle (x, y, w, h): `level`
    /// 1 (a light blur) to 5 (heavy). Only while the frame is drawn into a texture
    /// (the Glass style); otherwise nothing.
    pub fn blur_behind(&mut self, x: f32, y: f32, w: f32, h: f32, rad: f32, level: u32) {
        let Some(fq) = self.frame.as_ref().map(|f| f.query()) else { return };
        if self.blurs >= 40 {
            return;
        }
        let s = self.s;
        let (x0, y0) = ((x * s).round() as i32, (y * s + self.oy).round() as i32);
        let (x1, y1) = (((x + w) * s).round() as i32, ((y + h) * s + self.oy).round() as i32);
        let (fw, fh) = (fq.width as i32, fq.height as i32);
        let level = level.clamp(1, 5) as usize;
        // Sample a margin round it, so the edges don't pull in unrelated pixels.
        let pad = 2 << level;
        let (bx0, by0, bx1, by1) = ((x0 - pad).max(0), (y0 - pad).max(0), (x1 + pad).min(fw), (y1 + pad).min(fh));
        let (bw, bh) = (bx1 - bx0, by1 - by0);
        if x1 - x0 < 4 || y1 - y0 < 4 || bw <= 0 || bh <= 0 {
            return;
        }
        while self.blur.len() <= 5 {
            let k = self.blur.len() as u32;
            match self.target((fq.width >> k).max(1), (fq.height >> k).max(1)) {
                Some(t) => self.blur.push(t),
                None => return,
            }
        }
        self.blurs += 1;
        let clip = self.canvas.clip_rect();
        let dims = |k: usize| (((bw + (1 << k) - 1) >> k).max(1) as u32, ((bh + (1 << k) - 1) >> k).max(1) as u32);
        let raw = self.canvas.raw();
        let Gfx { canvas, frame, blur, .. } = self;
        let frame = frame.as_ref().unwrap();
        // Halve it `level` times, then double it back: each step smooths a little more.
        // SAFETY (each SDL_SetRenderTarget): the renderer is alive and made these targets.
        unsafe { sdl2::sys::SDL_SetRenderTarget(raw, blur[1].raw()) };
        let (w1, h1) = dims(1);
        let _ = canvas.copy(frame, Rect::new(bx0, by0, bw as u32, bh as u32), Rect::new(0, 0, w1, h1));
        for k in 2..=level {
            let ((pw, ph), (dw, dh)) = (dims(k - 1), dims(k));
            unsafe { sdl2::sys::SDL_SetRenderTarget(raw, blur[k].raw()) };
            let _ = canvas.copy(&blur[k - 1], Rect::new(0, 0, pw, ph), Rect::new(0, 0, dw, dh));
        }
        for k in (0..level).rev() {
            let ((pw, ph), (dw, dh)) = (dims(k + 1), dims(k));
            unsafe { sdl2::sys::SDL_SetRenderTarget(raw, blur[k].raw()) };
            let _ = canvas.copy(&blur[k + 1], Rect::new(0, 0, pw, ph), Rect::new(0, 0, dw, dh));
        }
        unsafe { sdl2::sys::SDL_SetRenderTarget(raw, frame.raw()) };
        canvas.set_clip_rect(clip);
        // Back in place, row bands shaped to the rounded corners.
        let (pw, ph) = (x1 - x0, y1 - y0);
        let r = ((rad * s).round() as i32).clamp(0, pw.min(ph) / 2);
        let mut band = |ya: i32, yb: i32, inset: i32| {
            if yb > ya && pw > 2 * inset {
                let src = Rect::new(x0 + inset - bx0, ya - by0, (pw - 2 * inset) as u32, (yb - ya) as u32);
                let _ = canvas.copy(&blur[0], src, Rect::new(x0 + inset, ya, (pw - 2 * inset) as u32, (yb - ya) as u32));
            }
        };
        band(y0 + r, y1 - r, 0);
        let inset = |i: i32| {
            let d = r as f32 - i as f32 - 0.5;
            (r as f32 - (r as f32 * r as f32 - d * d).max(0.0).sqrt()).round() as i32
        };
        let mut i = 0;
        while i < r {
            let n = inset(i);
            let mut j = i + 1;
            while j < r && inset(j) == n {
                j += 1;
            }
            band(y0 + i, y0 + j, n);
            band(y1 - j, y1 - i, n);
            i = j;
        }
    }

    /// Renderer pixels per logical pixel.
    pub fn scale(&self) -> f32 {
        self.s
    }

    /// Works out the scale for the window's size: 1080 logical pixels tall, unless the
    /// window is too narrow for `MIN_LW`, when the width decides and the layout is
    /// centred top to bottom. Test hook: LANTERN_VIEW=800x600 lays out for that size
    /// in the window's top-left corner (a tiling window manager may ignore LANTERN_WINDOW).
    pub fn update_scale(&mut self) {
        let (ow, oh) = self.canvas.output_size().unwrap_or((1920, 1080));
        let test = std::env::var("LANTERN_VIEW").ok().and_then(|v| v.split_once('x').and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?))));
        let (w, h) = test.map(|(w, h)| (w.min(ow), h.min(oh))).unwrap_or((ow, oh));
        self.view = (w.max(1), h.max(1));
        self.s = (h as f32 / 1080.0).min(w as f32 / MIN_LW).max(0.05);
        self.oy = ((h as f32 - 1080.0 * self.s) / 2.0).max(0.0).floor();
    }

    /// Logical width of the window (the layout is always 1080 tall).
    pub fn lw(&self) -> f32 {
        self.view.0 as f32 / self.s
    }

    /// The whole drawing area in logical pixels (x, y, w, h): taller than 0..1080 when
    /// the window is narrow, so backgrounds and dimming can cover all of it.
    pub fn screen(&self) -> (f32, f32, f32, f32) {
        (0.0, -self.oy / self.s, self.lw(), self.view.1 as f32 / self.s)
    }

    /// The drawing area in window pixels.
    pub fn view_px(&self) -> (u32, u32) {
        self.view
    }

    /// A window-pixel point in logical pixels.
    pub fn to_logical(&self, px: i32, py: i32) -> (f32, f32) {
        (px as f32 / self.s, (py as f32 - self.oy) / self.s)
    }

    /// Covers the whole drawing area (dims a screen under a dialog).
    pub fn fill_screen(&mut self, c: Color) {
        crate::deco::flush_edges(self);
        let (x, y, w, h) = self.screen();
        self.fill(x, y, w, h, c);
    }

    /// The frame as an image (screenshots).
    pub fn screenshot(&mut self) -> Option<RgbaImage> {
        crate::deco::flush_edges(self);
        let (w, h) = self.view;
        let px = self.canvas.read_pixels(Rect::new(0, 0, w, h), PixelFormatEnum::ABGR8888).ok()?;
        RgbaImage::from_raw(w, h, px)
    }

    /// A soft round glow centred at (cx, cy), `r` logical pixels in radius. Not turned
    /// round on light palettes; `add` adds light instead of painting.
    pub fn glow(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, c: Color, add: bool) {
        let r = self.rf(cx - rx, cy - ry, rx * 2.0, ry * 2.0);
        self.glow.set_blend_mode(if add { BlendMode::Add } else { BlendMode::Blend });
        self.glow.set_color_mod(c.r, c.g, c.b);
        self.glow.set_alpha_mod(c.a);
        let _ = self.canvas.copy_f(&self.glow, None, r);
    }

    /// A rectangle from x0 to x1 and y0 to y1 with each edge snapped on its own, so
    /// spans side by side meet without gaps or overlaps. Exactly this colour.
    pub fn fill_span(&mut self, x0: f32, x1: f32, y0: f32, y1: f32, c: Color) {
        let s = self.s;
        let (a, b) = ((x0 * s).round() as i32, (x1 * s).round() as i32);
        let (t, u) = ((y0 * s + self.oy).round() as i32, (y1 * s + self.oy).round() as i32);
        if b <= a || u <= t {
            return;
        }
        self.canvas.set_blend_mode(BlendMode::Blend);
        self.canvas.set_draw_color(c);
        let _ = self.canvas.fill_rect(Rect::new(a, t, (b - a) as u32, (u - t) as u32));
    }

    /// A plain rectangle in exactly this colour (not turned round on light palettes).
    pub fn fill_raw(&mut self, x: f32, y: f32, w: f32, h: f32, c: Color) {
        let r = self.r(x, y, w, h);
        self.canvas.set_blend_mode(BlendMode::Blend);
        self.canvas.set_draw_color(c);
        let _ = self.canvas.fill_rect(r);
    }

    pub fn r(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        let s = self.s;
        Rect::new(
            (x * s).round() as i32,
            (y * s + self.oy).round() as i32,
            ((w * s).round() as u32).max(1),
            ((h * s).round() as u32).max(1),
        )
    }

    /// A logical rect in window pixels without rounding, for things that move
    /// smoothly (drawn with the float copies, so they glide between pixels).
    pub fn rf(&self, x: f32, y: f32, w: f32, h: f32) -> sdl2::rect::FRect {
        let s = self.s;
        sdl2::rect::FRect::new(x * s, y * s + self.oy, (w * s).max(0.5), (h * s).max(0.5))
    }

    /// Registers a clickable logical rect.
    pub fn hit(&mut self, x: f32, y: f32, w: f32, h: f32, what: Hit) {
        let r = self.r(x, y, w, h);
        self.hits.push((r, what));
    }

    /// Topmost clickable thing under a window-pixel point.
    pub fn hit_at(&self, x: i32, y: i32) -> Option<Hit> {
        self.hits.iter().rev().find(|(r, _)| r.contains_point((x, y))).map(|(_, h)| *h)
    }

    pub fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, c: Color) {
        let c = crate::settings::adapt(c);
        let r = self.r(x, y, w, h);
        self.canvas.set_blend_mode(BlendMode::Blend);
        self.canvas.set_draw_color(c);
        let _ = self.canvas.fill_rect(r);
    }

    /// Vertical gradient: alpha a0 at the top to a1 at the bottom.
    pub fn grad_v(&mut self, x: f32, y: f32, w: f32, h: f32, c: Color, a0: u8, a1: u8) {
        let c = crate::settings::adapt(c);
        let r = self.r(x, y, w, h);
        let (lo, hi, flip) = if a0 <= a1 { (a0, a1, false) } else { (a1, a0, true) };
        let src = Rect::new(0, lo as i32, 1, (hi - lo).max(1) as u32);
        self.grad_v.set_color_mod(c.r, c.g, c.b);
        self.grad_v.set_alpha_mod(c.a);
        let _ = self.canvas.copy_ex(&self.grad_v, src, r, 0.0, None, false, flip);
    }

    /// Horizontal gradient: alpha a0 at the left to a1 at the right.
    pub fn grad_h(&mut self, x: f32, y: f32, w: f32, h: f32, c: Color, a0: u8, a1: u8) {
        let c = crate::settings::adapt(c);
        let r = self.r(x, y, w, h);
        let (lo, hi, flip) = if a0 <= a1 { (a0, a1, false) } else { (a1, a0, true) };
        let src = Rect::new(lo as i32, 0, (hi - lo).max(1) as u32, 1);
        self.grad_h.set_color_mod(c.r, c.g, c.b);
        self.grad_h.set_alpha_mod(c.a);
        let _ = self.canvas.copy_ex(&self.grad_h, src, r, 0.0, None, flip, false);
    }

    /// Pill: a rectangle with fully rounded ends.
    pub fn pill(&mut self, x: f32, y: f32, w: f32, h: f32, c: Color) {
        self.rounded(x, y, w, h, h / 2.0, c);
    }

    /// Rounded rectangle. Drawn as nine pieces that tile without overlapping (four
    /// corner quarter-circles, a centre column and two side strips), all snapped to
    /// the same whole-pixel edges, so a translucent colour is blended exactly once
    /// everywhere and no seams show.
    /// The interface style (skin.rs) may square it off, frame it or recolour it.
    pub fn rounded(&mut self, x: f32, y: f32, w: f32, h: f32, rad: f32, c: Color) {
        crate::skin::rounded(self, x, y, w, h, rad, c);
    }

    /// The outline of a rounded rectangle, `t` logical pixels thick, just inside
    /// (x, y, w, h), in exactly colour `c`. The corners are anti-aliased quarter rings.
    pub fn rounded_outline(&mut self, x: f32, y: f32, w: f32, h: f32, rad: f32, t: f32, c: Color) {
        let s = self.s;
        let (x0, y0) = ((x * s).round() as i32, (y * s + self.oy).round() as i32);
        let (x1, y1) = (((x + w) * s).round() as i32, ((y + h) * s + self.oy).round() as i32);
        let (pw, ph) = (x1 - x0, y1 - y0);
        if pw <= 2 || ph <= 2 {
            return;
        }
        let r = ((rad * s).round() as i32).clamp(1, pw.min(ph) / 2);
        let tp = (t * s).max(1.0);
        let ti = tp.round().max(1.0) as i32;
        let key = (r as u32, (tp * 4.0).round() as u32);
        if !self.rings.contains_key(&key) {
            if self.rings.len() > 64 {
                self.rings.clear();
            }
            let n = r as u32;
            // Top-left quarter: centre at (n, n).
            let img = RgbaImage::from_fn(n, n, |px, py| {
                let mut a = 0.0;
                for (sx, sy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                    let d = ((px as f32 + sx - n as f32).powi(2) + (py as f32 + sy - n as f32).powi(2)).sqrt();
                    if d <= n as f32 && d >= n as f32 - tp {
                        a += 0.25;
                    }
                }
                image::Rgba([255, 255, 255, (a * 255.0) as u8])
            });
            if let Some(t) = texture_from_rgba(&self.tc, &img) {
                self.rings.insert(key, t);
            }
        }
        self.canvas.set_blend_mode(BlendMode::Blend);
        self.canvas.set_draw_color(c);
        let rect = |x: i32, y: i32, w: i32, h: i32| Rect::new(x, y, w.max(0) as u32, h.max(0) as u32);
        // Straight edges between the corners.
        let _ = self.canvas.fill_rect(rect(x0 + r, y0, pw - 2 * r, ti));
        let _ = self.canvas.fill_rect(rect(x0 + r, y1 - ti, pw - 2 * r, ti));
        let _ = self.canvas.fill_rect(rect(x0, y0 + r, ti, ph - 2 * r));
        let _ = self.canvas.fill_rect(rect(x1 - ti, y0 + r, ti, ph - 2 * r));
        if let Some(ring) = self.rings.get_mut(&key) {
            ring.set_color_mod(c.r, c.g, c.b);
            ring.set_alpha_mod(c.a);
            // Bottom-right is turned 180° (SDL's bindings can't flip both ways at once).
            for (dx, dy, deg, fh, fv) in [(x0, y0, 0.0, false, false), (x1 - r, y0, 0.0, true, false), (x0, y1 - r, 0.0, false, true), (x1 - r, y1 - r, 180.0, false, false)] {
                let _ = self.canvas.copy_ex(ring, None, rect(dx, dy, r, r), deg, None, fh, fv);
            }
        }
    }

    /// A rounded rectangle exactly as asked (no interface style); `adapt` turns greys
    /// round on light palettes.
    pub fn rounded_plain(&mut self, x: f32, y: f32, w: f32, h: f32, rad: f32, c: Color, adapt: bool) {
        let c = if adapt { crate::settings::adapt(c) } else { c };
        let s = self.s;
        let oy = self.oy;
        let (x0, y0) = ((x * s).round() as i32, (y * s + oy).round() as i32);
        let (x1, y1) = (((x + w) * s).round() as i32, ((y + h) * s + oy).round() as i32);
        let (pw, ph) = (x1 - x0, y1 - y0);
        if pw <= 0 || ph <= 0 {
            return;
        }
        let r = ((rad * s).round() as i32).clamp(0, pw.min(ph) / 2);
        self.canvas.set_blend_mode(BlendMode::Blend);
        self.canvas.set_draw_color(c);
        let rect = |x: i32, y: i32, w: i32, h: i32| Rect::new(x, y, w as u32, h as u32);
        if r == 0 {
            let _ = self.canvas.fill_rect(rect(x0, y0, pw, ph));
            return;
        }
        // Corners: one quadrant of the circle texture each.
        let q = (self.circle.query().width / 2) as i32;
        self.circle.set_color_mod(c.r, c.g, c.b);
        self.circle.set_alpha_mod(c.a);
        for (sx, sy, dx, dy) in [(0, 0, x0, y0), (q, 0, x1 - r, y0), (0, q, x0, y1 - r), (q, q, x1 - r, y1 - r)] {
            let _ = self.canvas.copy(&self.circle, rect(sx, sy, q, q), rect(dx, dy, r, r));
        }
        // Centre column (full height) and the strips between the corners.
        if pw > 2 * r {
            let _ = self.canvas.fill_rect(rect(x0 + r, y0, pw - 2 * r, ph));
        }
        if ph > 2 * r {
            let _ = self.canvas.fill_rect(rect(x0, y0 + r, r, ph - 2 * r));
            let _ = self.canvas.fill_rect(rect(x1 - r, y0 + r, r, ph - 2 * r));
        }
    }

    fn text_tex(&mut self, s: &str, px: f32, bold: bool) -> Option<&Tex> {
        if s.is_empty() {
            return None;
        }
        let size = (px * self.s).round().max(4.0) as u32;
        let key = (s.to_string(), size, bold);
        let skin = crate::skin::current();
        if skin != self.text_skin {
            // Only Pixel draws letters differently: other changes keep the cache.
            if (skin == crate::skin::Skin::Pixel) != (self.text_skin == crate::skin::Skin::Pixel) {
                self.text.clear();
                self.ink.clear();
            }
            self.text_skin = skin;
        }
        // Pixel style: drawn small and blown up in square blocks.
        let pixel = skin == crate::skin::Skin::Pixel;
        let block = if pixel { (size / 12).max(1) } else { 1 };
        if !self.text.contains_key(&key) {
            if self.text.len() > 600 {
                // The ink boxes go with their textures: a label whose texture stayed
                // while its ink box went would never be drawn by text_centered again
                // (the hint buttons' letters went missing that way).
                self.text.clear();
                self.ink.clear();
            }
            // Characters neither bundled font has (Japanese, Korean): load the
            // system's CJK font the first time one turns up.
            let missing = |f: &fontdue::Font, ch: char| f.lookup_glyph_index(ch) == 0 && !ch.is_whitespace();
            if self.cjk.is_none() && s.chars().any(|ch| missing(&self.regular, ch) && self.fallback.as_ref().is_none_or(|f| missing(f, ch))) {
                self.cjk = Some(system_cjk_font());
            }
            let font = if bold { &self.bold } else { &self.regular };
            let mut fonts: Vec<&fontdue::Font> = vec![font];
            let dejavu = self.fallback.as_ref().map(|f| {
                fonts.push(f);
                fonts.len() - 1
            });
            let cjk = self.cjk.as_ref().and_then(|c| c.as_ref()).map(|f| {
                fonts.push(f);
                fonts.len() - 1
            });
            let mut layout =
                fontdue::layout::Layout::new(fontdue::layout::CoordinateSystem::PositiveYDown);
            // Split into runs: main font where it has the glyph, fallback otherwise.
            let mut run = String::new();
            let mut run_font = 0usize;
            for ch in s.chars() {
                // The first font that has the character: Noto Sans, DejaVu, then CJK.
                let fi = if !missing(font, ch) {
                    0
                } else if let Some(i) = dejavu.filter(|&i| !missing(fonts[i], ch)) {
                    i
                } else {
                    cjk.filter(|&i| !missing(fonts[i], ch)).unwrap_or(0)
                };
                if fi != run_font && !run.is_empty() {
                    layout.append(&fonts, &fontdue::layout::TextStyle::new(&run, size as f32 / block as f32, run_font));
                    run.clear();
                }
                run_font = fi;
                run.push(ch);
            }
            if !run.is_empty() {
                layout.append(&fonts, &fontdue::layout::TextStyle::new(&run, size as f32 / block as f32, run_font));
            }
            let glyphs = layout.glyphs();
            let w = glyphs
                .iter()
                .map(|g| (g.x + g.width as f32).ceil() as i32)
                .max()
                .unwrap_or(1)
                .max(1) as u32
                + 2;
            let h = layout.height().ceil().max(1.0) as u32 + 2;
            let mut img = RgbaImage::from_pixel(w, h, image::Rgba([255, 255, 255, 0]));
            let mut ink = (u32::MAX, u32::MAX, 0u32, 0u32);
            for g in glyphs {
                if g.width == 0 {
                    continue;
                }
                let (_, cov) = fonts[g.font_index].rasterize_config(g.key);
                for gy in 0..g.height {
                    for gx in 0..g.width {
                        let x = g.x as i32 + gx as i32;
                        let y = g.y as i32 + gy as i32;
                        if x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h {
                            let a = cov[gy * g.width + gx];
                            if a > 40 {
                                let (x, y) = (x as u32, y as u32);
                                ink = (ink.0.min(x), ink.1.min(y), ink.2.max(x + 1), ink.3.max(y + 1));
                            }
                            let p = img.get_pixel_mut(x as u32, y as u32);
                            p.0[3] = p.0[3].max(a);
                        }
                    }
                }
            }
            if pixel {
                for p in img.pixels_mut() {
                    p.0[3] = if p.0[3] >= 72 { 255 } else { 0 };
                }
            }
            if block > 1 {
                img = imageops::resize(&img, w * block, h * block, imageops::FilterType::Nearest);
                if ink.0 != u32::MAX {
                    ink = (ink.0 * block, ink.1 * block, ink.2 * block, ink.3 * block);
                }
            }
            let t = texture_from_rgba(&self.tc, &img)?;
            // Centre on the part above the baseline, so descenders (p, g) don't lift a word.
            let base = layout.lines().and_then(|l| l.first().map(|l| l.baseline_y.ceil() as u32));
            if let Some(b) = base.map(|b| b * block) {
                if ink.3 > b && ink.1 < b {
                    ink.3 = b;
                }
            }
            self.ink.insert(key.clone(), if ink.0 == u32::MAX { (0, 0, w * block, h * block) } else { ink });
            self.text.insert(key.clone(), t);
        }
        self.text.get(&key)
    }

    /// Size of rendered text in logical pixels.
    pub fn measure(&mut self, s: &str, px: f32, bold: bool) -> (f32, f32) {
        let sc = self.s;
        match self.text_tex(s, px, bold) {
            Some(t) => {
                let q = t.query();
                (q.width as f32 / sc, q.height as f32 / sc)
            }
            None => (0.0, 0.0),
        }
    }

    /// Draws text with the middle of its ink (not its line box) at (cx, cy), so short
    /// labels and symbols sit exactly in the centre of a chip.
    pub fn text_centered(&mut self, s: &str, px: f32, bold: bool, cx: f32, cy: f32, c: Color) {
        let sc = self.s;
        if self.text_tex(s, px, bold).is_none() {
            return;
        }
        let size = (px * sc).round().max(4.0) as u32;
        let key = (s.to_string(), size, bold);
        // No ink box (shouldn't happen): centre the whole text box rather than skip it.
        let whole = self.text.get(&key).map(|t| t.query()).map(|q| (0, 0, q.width, q.height));
        let Some((x0, y0, x1, y1)) = self.ink.get(&key).copied().or(whole) else { return };
        let x = cx - (x0 + x1) as f32 / 2.0 / sc;
        let y = cy - (y0 + y1) as f32 / 2.0 / sc;
        self.text(s, px, bold, x, y, c, Align::Left);
    }

    /// Draws text with its top edge at y. Returns the drawn width. The interface style
    /// may add a shadow, glow or colour split to large light text.
    pub fn text(&mut self, s: &str, px: f32, bold: bool, x: f32, y: f32, c: Color, align: Align) -> f32 {
        let c = crate::settings::adapt(c);
        let sc = self.s;
        let Some(t) = self.text_tex(s, px, bold) else { return 0.0 };
        let q = t.query();
        let w = q.width as f32 / sc;
        let x = match align {
            Align::Left => x,
            Align::Center => x - w / 2.0,
            Align::Right => x - w,
        };
        // Dark letters on a see-through selection (Glass) turn light.
        let c = crate::skin::text_on_selection(x, y, w, q.height as f32 / sc, c);
        for (dx, dy, col, add) in crate::skin::text_fx(px, c) {
            self.text_at(s, px, bold, x + dx, y + dy, col, add);
        }
        self.text_at(s, px, bold, x, y, c, false);
        w
    }

    /// One copy of a rendered text, top-left at (x, y), in exactly colour `c`.
    fn text_at(&mut self, s: &str, px: f32, bold: bool, x: f32, y: f32, c: Color, add: bool) {
        let sc = self.s;
        let Some(t) = self.text_tex(s, px, bold) else { return };
        let q = t.query();
        let r = Rect::new((x * sc).round() as i32, (y * sc + self.oy).round() as i32, q.width, q.height);
        // text_tex returned a shared borrow; re-fetch mutably for colour mods.
        let size = (px * sc).round().max(4.0) as u32;
        if let Some(t) = self.text.get_mut(&(s.to_string(), size, bold)) {
            t.set_blend_mode(if add { BlendMode::Add } else { BlendMode::Blend });
            t.set_color_mod(c.r, c.g, c.b);
            t.set_alpha_mod(c.a);
            let _ = self.canvas.copy(t, None, r);
        }
    }

    /// Draws `tex` to cover the logical rect (cropping, keeping aspect).
    pub fn image_cover(&mut self, tex: &mut Texture, x: f32, y: f32, w: f32, h: f32, alpha: u8) {
        let q = tex.query();
        let (tw, th) = (q.width as f32, q.height as f32);
        let scale = (w / tw).max(h / th);
        let (cw, ch) = (w / scale, h / scale);
        let src = Rect::new(((tw - cw) / 2.0) as i32, ((th - ch) / 2.0) as i32, cw as u32, ch as u32);
        tex.set_alpha_mod(alpha);
        let _ = self.canvas.copy(tex, src, self.r(x, y, w, h));
    }

    /// Draws `tex` fitted inside the logical box, anchored left/top. Returns drawn size.
    pub fn image_fit(&mut self, tex: &mut Texture, x: f32, y: f32, w: f32, h: f32, alpha: u8) -> (f32, f32) {
        let q = tex.query();
        let scale = (w / q.width as f32).min(h / q.height as f32);
        let (dw, dh) = (q.width as f32 * scale, q.height as f32 * scale);
        tex.set_alpha_mod(alpha);
        let _ = self.canvas.copy(tex, None, self.r(x, y + (h - dh), dw, dh));
        (dw, dh)
    }
}

// ---- image preparation -----------------------------------------------------

pub fn open_image(path: &Path) -> Option<RgbaImage> {
    image::open(path).ok().map(|i| i.to_rgba8())
}

/// Center-crop to the aspect w:h and resize to exactly w x h.
pub fn crop_to(img: &RgbaImage, w: u32, h: u32) -> RgbaImage {
    let (iw, ih) = (img.width() as f32, img.height() as f32);
    let target = w as f32 / h as f32;
    let (cw, ch) = if iw / ih > target { (ih * target, ih) } else { (iw, iw / target) };
    let cropped = imageops::crop_imm(
        img,
        ((iw - cw) / 2.0) as u32,
        ((ih - ch) / 2.0) as u32,
        cw as u32,
        ch as u32,
    )
    .to_image();
    imageops::resize(&cropped, w, h, imageops::FilterType::Triangle)
}

pub fn round_corners(img: &mut RgbaImage, r: f32) {
    let (w, h) = (img.width() as f32, img.height() as f32);
    for (x, y, p) in img.enumerate_pixels_mut() {
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        let cx = if fx < r { r } else if fx > w - r { w - r } else { continue };
        let cy = if fy < r { r } else if fy > h - r { h - r } else { continue };
        let d = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
        let a = (r - d + 0.5).clamp(0.0, 1.0);
        p.0[3] = (p.0[3] as f32 * a) as u8;
    }
}

/// A soft, dark backdrop from any artwork.
pub fn backdrop(img: &RgbaImage) -> RgbaImage {
    let small = crop_to(img, 320, 180);
    let mut b = imageops::blur(&small, 5.0);
    for p in b.pixels_mut() {
        for c in 0..3 {
            p.0[c] = (p.0[c] as f32 * 0.55) as u8;
        }
        p.0[3] = 255;
    }
    b
}

#[cfg(test)]
mod tests {
    /// The system's CJK font (if there is one) is found and covers kana and Hangul.
    /// Skipped unless run with --ignored, since it depends on the machine's fonts.
    #[test]
    #[ignore]
    fn system_cjk_font_found() {
        let t = std::time::Instant::now();
        let f = super::system_cjk_font().expect("no CJK font installed");
        println!("loaded in {:.2}s", t.elapsed().as_secs_f32());
        for ch in ['あ', 'ポ', '갑', 'Ｖ'] {
            assert!(f.lookup_glyph_index(ch) != 0, "missing {ch}");
        }
    }
}
