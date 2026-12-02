//! Drawing helpers: text, images, gradients, rounded shapes. Layout is done in a
//! 1080-pixel-tall logical space and scaled to the window by `s`.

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
}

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

/// Is the renderer still there? Its textures go with it, so after that a `Tex` must not
/// free its own again.
static RENDERER_ALIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// A texture that frees itself when dropped. Lantern builds SDL with `unsafe_textures`,
/// where a plain `Texture` is never freed: every sprite, card and text texture a screen
/// dropped stayed in video memory until new ones could no longer be made (and text, made
/// on demand, stopped showing).
pub struct Tex(std::mem::ManuallyDrop<Texture>);

impl Tex {
    pub fn new(t: Texture) -> Tex {
        Tex(std::mem::ManuallyDrop::new(t))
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
        if RENDERER_ALIVE.load(std::sync::atomic::Ordering::SeqCst) {
            // SAFETY: the renderer that made it is still alive (single renderer).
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
        RENDERER_ALIVE.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

impl Gfx {
    pub fn new(canvas: Canvas<Window>) -> Result<Gfx, String> {
        sdl2::hint::set("SDL_RENDER_SCALE_QUALITY", "1");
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
        let mut g = Gfx { hits: Vec::new(), field: None, canvas, tc, regular, bold, fallback, cjk: None, text: HashMap::new(), ink: HashMap::new(), grad_v, grad_h, circle, s: 1.0 };
        g.update_scale();
        Ok(g)
    }

    /// Renderer pixels per logical pixel.
    pub fn scale(&self) -> f32 {
        self.s
    }

    pub fn update_scale(&mut self) {
        let (_, h) = self.canvas.output_size().unwrap_or((1920, 1080));
        self.s = h as f32 / 1080.0;
    }

    /// Logical width of the window (height is always 1080).
    pub fn lw(&self) -> f32 {
        let (w, _) = self.canvas.output_size().unwrap_or((1920, 1080));
        w as f32 / self.s
    }

    pub fn r(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        let s = self.s;
        Rect::new(
            (x * s).round() as i32,
            (y * s).round() as i32,
            ((w * s).round() as u32).max(1),
            ((h * s).round() as u32).max(1),
        )
    }

    /// A logical rect in window pixels without rounding, for things that move
    /// smoothly (drawn with the float copies, so they glide between pixels).
    pub fn rf(&self, x: f32, y: f32, w: f32, h: f32) -> sdl2::rect::FRect {
        let s = self.s;
        sdl2::rect::FRect::new(x * s, y * s, (w * s).max(0.5), (h * s).max(0.5))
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
    pub fn rounded(&mut self, x: f32, y: f32, w: f32, h: f32, rad: f32, c: Color) {
        let c = crate::settings::adapt(c);
        let s = self.s;
        let (x0, y0) = ((x * s).round() as i32, (y * s).round() as i32);
        let (x1, y1) = (((x + w) * s).round() as i32, ((y + h) * s).round() as i32);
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
                    layout.append(&fonts, &fontdue::layout::TextStyle::new(&run, size as f32, run_font));
                    run.clear();
                }
                run_font = fi;
                run.push(ch);
            }
            if !run.is_empty() {
                layout.append(&fonts, &fontdue::layout::TextStyle::new(&run, size as f32, run_font));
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
            let t = texture_from_rgba(&self.tc, &img)?;
            // Centre on the part above the baseline, so descenders (p, g) don't lift a word.
            let base = layout.lines().and_then(|l| l.first().map(|l| l.baseline_y.ceil() as u32));
            if let Some(b) = base {
                if ink.3 > b && ink.1 < b {
                    ink.3 = b;
                }
            }
            self.ink.insert(key.clone(), if ink.0 == u32::MAX { (0, 0, w, h) } else { ink });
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

    /// Draws text with its top edge at y. Returns the drawn width.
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
        let r = Rect::new((x * sc).round() as i32, (y * sc).round() as i32, q.width, q.height);
        // text_tex returned a shared borrow; re-fetch mutably for colour mods.
        let size = (px * sc).round().max(4.0) as u32;
        if let Some(t) = self.text.get_mut(&(s.to_string(), size, bold)) {
            t.set_color_mod(c.r, c.g, c.b);
            t.set_alpha_mod(c.a);
            let _ = self.canvas.copy(t, None, r);
        }
        w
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
