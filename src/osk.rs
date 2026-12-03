//! On-screen keyboard for Lantern's own text boxes (never in games). It shows under the
//! box being typed in whenever one is, whatever is used to type. The controller moves a
//! highlight over it and presses keys; a real keyboard lights the key it pressed. Only
//! one key is lit at a time, plus Shift while it's toggled (controller) or held (keyboard).

use crate::gfx::{Align, Gfx, Hit};
use crate::settings::theme;
use sdl2::controller::Button;
use sdl2::event::Event;
use sdl2::keyboard::{Keycode, Mod, Scancode};
use sdl2::pixels::Color;

/// Hit-list id for the keys.
pub const LIST: u8 = 14;

#[derive(Clone, Copy, PartialEq)]
enum K {
    /// (normal, with Shift)
    Ch(&'static str, &'static str),
    Back,
    Enter,
    Shift,
    Space,
    Esc,
}

/// (key, row, x, width) in key units.
fn keys() -> &'static [(K, u8, f32, f32)] {
    use std::sync::OnceLock;
    static KEYS: OnceLock<Vec<(K, u8, f32, f32)>> = OnceLock::new();
    KEYS.get_or_init(|| {
        let mut v = Vec::new();
        let row = |r: u8, x0: f32, chars: &[(&'static str, &'static str)], v: &mut Vec<(K, u8, f32, f32)>| {
            for (i, (a, b)) in chars.iter().enumerate() {
                v.push((K::Ch(a, b), r, x0 + i as f32, 1.0));
            }
        };
        row(0, 0.0, &[("`", "~"), ("1", "!"), ("2", "@"), ("3", "#"), ("4", "$"), ("5", "%"), ("6", "^"), ("7", "&"), ("8", "*"), ("9", "("), ("0", ")"), ("-", "_"), ("=", "+")], &mut v);
        v.push((K::Back, 0, 13.0, 2.0));
        row(1, 0.5, &[("q", "Q"), ("w", "W"), ("e", "E"), ("r", "R"), ("t", "T"), ("y", "Y"), ("u", "U"), ("i", "I"), ("o", "O"), ("p", "P"), ("[", "{"), ("]", "}"), ("\\", "|")], &mut v);
        v.push((K::Ch("é", "É"), 1, 13.5, 1.5));
        row(2, 0.75, &[("a", "A"), ("s", "S"), ("d", "D"), ("f", "F"), ("g", "G"), ("h", "H"), ("j", "J"), ("k", "K"), ("l", "L"), (";", ":"), ("'", "\"")], &mut v);
        v.push((K::Enter, 2, 11.75, 3.25));
        v.push((K::Shift, 3, 0.0, 2.25));
        row(3, 2.25, &[("z", "Z"), ("x", "X"), ("c", "C"), ("v", "V"), ("b", "B"), ("n", "N"), ("m", "M"), (",", "<"), (".", ">"), ("/", "?")], &mut v);
        v.push((K::Esc, 3, 12.25, 2.75));
        v.push((K::Space, 4, 3.0, 9.0));
        v
    })
}

const U: f32 = 58.0;
const GAP: f32 = 6.0;
const PAD: f32 = 16.0;
const COLS: f32 = 15.0;

pub struct Osk {
    /// The lit key (controller highlight, or the last key pressed).
    sel: usize,
    /// Shift toggled with the controller (or by clicking it).
    shift_on: bool,
    /// A real Shift key held down.
    shift_held: bool,
}

impl Default for Osk {
    fn default() -> Self {
        Osk { sel: keys().iter().position(|k| k.0 == K::Ch("q", "Q")).unwrap_or(0), shift_on: false, shift_held: false }
    }
}

fn text_ev(s: &str) -> Event {
    Event::TextInput { timestamp: 0, window_id: 0, text: s.to_string() }
}

fn key_ev(k: Keycode) -> Event {
    Event::KeyDown { timestamp: 0, window_id: 0, keycode: Some(k), scancode: Scancode::from_keycode(k), keymod: Mod::NOMOD, repeat: false }
}

impl Osk {
    fn shift(&self) -> bool {
        self.shift_on || self.shift_held
    }

    /// A real keyboard has its own Shift: its first key drops the controller's toggle so
    /// the keys shown match what it types. Lantern's own stand-in events (held D-pad,
    /// clicks) have timestamp 0 and don't count.
    fn from_keyboard(&mut self, timestamp: u32) {
        if timestamp != 0 {
            self.shift_on = false;
        }
    }

    /// Typing ended: forget a held Shift (its key-up may go elsewhere).
    pub fn reset(&mut self) {
        self.shift_held = false;
    }

    /// Presses the lit key: the events to give the text box.
    fn press(&mut self) -> Vec<Event> {
        let Some(&(k, ..)) = keys().get(self.sel) else { return Vec::new() };
        match k {
            K::Ch(a, b) => vec![text_ev(if self.shift() { b } else { a })],
            K::Space => vec![text_ev(" ")],
            K::Back => vec![key_ev(Keycode::Backspace)],
            K::Enter => vec![key_ev(Keycode::Return)],
            K::Esc => vec![key_ev(Keycode::Escape)],
            K::Shift => {
                self.shift_on = !self.shift_on;
                Vec::new()
            }
        }
    }

    /// A click on key i.
    pub fn click(&mut self, i: usize) -> Vec<Event> {
        if i < keys().len() {
            self.sel = i;
            return self.press();
        }
        Vec::new()
    }

    /// Moves the highlight; up / down go to the nearest key in that row.
    fn step(&mut self, dx: i32, dy: i32) {
        let ks = keys();
        let (_, r, x, w) = ks[self.sel];
        if dx != 0 {
            let mut row: Vec<usize> = (0..ks.len()).filter(|&i| ks[i].1 == r).collect();
            row.sort_by(|a, b| ks[*a].2.total_cmp(&ks[*b].2));
            let p = row.iter().position(|&i| i == self.sel).unwrap_or(0) as i32;
            let n = row.len() as i32;
            self.sel = row[(p + dx).rem_euclid(n) as usize];
            return;
        }
        let rows = 5i32;
        let nr = (r as i32 + dy).rem_euclid(rows) as u8;
        let cx = x + w / 2.0;
        if let Some(i) = (0..ks.len()).filter(|&i| ks[i].1 == nr).min_by(|&a, &b| {
            let d = |i: usize| (ks[i].2 + ks[i].3 / 2.0 - cx).abs();
            d(a).total_cmp(&d(b))
        }) {
            self.sel = i;
        }
    }

    /// Lights the key a real keyboard pressed.
    fn light(&mut self, k: Keycode) {
        let name = k.name().to_lowercase();
        let name = name.strip_prefix("keypad ").unwrap_or(&name).to_string();
        let found = keys().iter().position(|(key, ..)| match key {
            K::Ch(a, b) => *a == name || *b == name,
            K::Back => k == Keycode::Backspace,
            K::Enter => matches!(k, Keycode::Return | Keycode::KpEnter),
            K::Space => k == Keycode::Space,
            K::Esc => k == Keycode::Escape,
            K::Shift => false,
        });
        if let Some(i) = found {
            self.sel = i;
        }
    }

    /// Handles one event while a text box is being typed in. Returns the events the text
    /// box should get (a real keyboard's go through as they are; the controller's become
    /// typed text and keys).
    pub fn event(&mut self, ev: &Event, xbox: bool, nav_dir: Option<(i32, i32)>) -> Vec<Event> {
        match ev {
            Event::KeyDown { keycode: Some(k), timestamp, .. } => match { self.from_keyboard(*timestamp); *k } {
                Keycode::Left => self.step(-1, 0),
                Keycode::Right => self.step(1, 0),
                Keycode::Up => self.step(0, -1),
                Keycode::Down => self.step(0, 1),
                Keycode::LShift | Keycode::RShift => self.shift_held = true,
                _ => {
                    self.light(*k);
                    return vec![ev.clone()];
                }
            },
            Event::KeyUp { keycode: Some(Keycode::LShift | Keycode::RShift), .. } => self.shift_held = false,
            Event::TextInput { text, timestamp, .. } => {
                self.from_keyboard(*timestamp);
                if let Some(i) = keys().iter().position(|(key, ..)| matches!(key, K::Ch(a, b) if a == text || b == text)) {
                    self.sel = i;
                }
                return vec![ev.clone()];
            }
            Event::ControllerButtonDown { button, .. } => {
                let (accept, back) = if xbox { (Button::A, Button::B) } else { (Button::B, Button::A) };
                match *button {
                    Button::DPadLeft => self.step(-1, 0),
                    Button::DPadRight => self.step(1, 0),
                    Button::DPadUp => self.step(0, -1),
                    Button::DPadDown => self.step(0, 1),
                    b if b == accept => return self.press(),
                    b if b == back => {
                        self.light(Keycode::Backspace);
                        return vec![key_ev(Keycode::Backspace)];
                    }
                    Button::X => {
                        self.light(Keycode::Space);
                        return vec![text_ev(" ")];
                    }
                    Button::Y | Button::LeftShoulder | Button::RightShoulder => self.shift_on = !self.shift_on,
                    Button::Start => {
                        self.light(Keycode::Return);
                        return vec![key_ev(Keycode::Return)];
                    }
                    Button::Guide | Button::Back => {
                        self.light(Keycode::Escape);
                        return vec![key_ev(Keycode::Escape)];
                    }
                    _ => {}
                }
            }
            Event::ControllerAxisMotion { .. } => {
                if let Some((dx, dy)) = nav_dir {
                    self.step(dx, dy);
                }
            }
            _ => {}
        }
        Vec::new()
    }

    /// Draws the keyboard under the text box at `field` (x, y, w, h), or above it when
    /// there's no room below.
    pub fn draw(&self, gfx: &mut Gfx, field: Option<(f32, f32, f32, f32)>, xbox: bool) {
        let th = theme();
        let w = COLS * U + 2.0 * PAD;
        let h = 5.0 * U + 2.0 * PAD + 34.0;
        let (fx, fy, fw, fh) = field.unwrap_or((gfx.lw() / 2.0 - w / 2.0, 1040.0 - h - 12.0, w, 0.0));
        let x = (fx + fw.min(w) / 2.0 - w / 2.0).max(fx.min(24.0)).clamp(24.0, (gfx.lw() - w - 24.0).max(24.0));
        let y = if fy + fh + 12.0 + h <= 1060.0 { fy + fh + 12.0 } else { (fy - h - 12.0).max(12.0) };
        let panel = lighten(th.panel, 8);
        crate::rounded_rect(gfx, x + 6.0, y + 8.0, w, h, 18.0, Color::RGBA(0, 0, 0, 255));
        crate::rounded_rect(gfx, x - 2.0, y - 2.0, w + 4.0, h + 4.0, 20.0, th.accent);
        crate::rounded_rect(gfx, x, y, w, h, 18.0, panel);
        // Readable text on the accent (Graphite's accent is light grey).
        let lum = (th.accent.r as u32 * 299 + th.accent.g as u32 * 587 + th.accent.b as u32 * 114) / 1000;
        let on_ink = if lum > 150 { Color::RGBA(12, 14, 20, 255) } else { Color::RGBA(255, 255, 255, 255) };
        let shift = self.shift();
        for (i, &(k, r, kx, kw)) in keys().iter().enumerate() {
            let bx = x + PAD + kx * U;
            let by = y + PAD + r as f32 * U;
            let (bw, bh) = (kw * U - GAP, U - GAP);
            let lit = i == self.sel || (k == K::Shift && shift);
            gfx.hit(bx, by, bw, bh, Hit::Item(LIST, i));
            crate::rounded_rect(gfx, bx, by, bw, bh, 10.0, if lit { th.accent } else { lighten(th.panel, 26) });
            let label = match k {
                K::Ch(a, b) => if shift { b } else { a },
                K::Back => "⌫",
                K::Enter => "Done",
                K::Shift => "⇧ Shift",
                K::Space => "Space",
                K::Esc => "Esc",
            };
            let c = if lit { on_ink } else { Color::RGBA(255, 255, 255, 230) };
            let px = if matches!(k, K::Ch(..)) { 24.0 } else { 20.0 };
            gfx.text(label, px, true, bx + bw / 2.0, by + bh / 2.0 - px * 0.62, c, Align::Center);
        }
        let hint = crate::controls::with_pad_hints(|| format!(
            "{} type   {} delete   {} space   {} shift   {} done",
            crate::hint_label("A", xbox),
            crate::hint_label("B", xbox),
            crate::hint_label("X", xbox),
            crate::hint_label("Y", xbox),
            crate::hint_label("Start", xbox)
        ));
        gfx.text(&hint, 16.0, true, x + w / 2.0, y + h - PAD - 22.0, crate::settings::with_alpha(Color::RGBA(255, 255, 255, 255), 150), Align::Center);
    }
}

fn lighten(c: Color, by: u8) -> Color {
    Color::RGBA(c.r.saturating_add(by), c.g.saturating_add(by), c.b.saturating_add(by), 255)
}
