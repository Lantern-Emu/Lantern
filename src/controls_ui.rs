//! Settings → Controls: game buttons and Lantern hotkeys, for the keyboard or the
//! controller, for all games or one game. Every binding can be a combination (hold
//! several keys / buttons together), and clashes are shown as you go.

use crate::config::Library;
use crate::controls::{self, Chord, Dev, Family, Inp, PadB, Source, Stored};
use crate::gfx::{Align, Gfx, Hit};
use crate::settings::{theme, with_alpha};
use crate::ui::{self, Popup};
use sdl2::controller::Axis;
use sdl2::event::Event;
use sdl2::pixels::Color;
use std::collections::BTreeSet;
use std::time::Instant;

const WHITE: Color = Color::RGBA(255, 255, 255, 255);
const INK: Color = Color::RGBA(12, 14, 20, 255);
pub const LIST: u8 = 9;

pub enum Act {
    None,
    Close,
}

#[derive(Clone, PartialEq)]
enum Row {
    Scope,
    Device,
    Console,
    Face,
    Heading(&'static str),
    Bind(&'static str),
    ResetAll,
}

struct Capture {
    id: &'static str,
    held: BTreeSet<Inp>,
    all: BTreeSet<Inp>,
    since: Instant,
}

pub struct ControlsView {
    lib: Library,
    st: Stored,
    /// None = all games, else a game's title.
    scope: Option<String>,
    dev: Dev,
    /// Console whose buttons are shown when editing all games.
    console: &'static str,
    sel: usize,
    scroll: f32,
    popup: Option<Popup>,
    capture: Option<Capture>,
    pub toast: Option<String>,
    /// library.toml changed (face-button setting): the app reloads it.
    pub reload: bool,
}

const CONSOLES: [(&str, &str); 3] = [("gba", "Game Boy Advance"), ("nds", "Nintendo DS"), ("3ds", "Nintendo 3DS")];

impl ControlsView {
    /// `game`: open on this game's own controls (from its pause menu), else all games.
    pub fn new(lib: Library, game: Option<String>) -> Self {
        let dev = if controls::pad_name().is_some() { Dev::Pad } else { Dev::Keyboard };
        let mut v = ControlsView { lib, st: controls::load(), scope: None, dev, console: "gba", sel: 0, scroll: 0.0, popup: None, capture: None, toast: None, reload: false };
        if let Some(g) = game {
            v.set_scope(Some(g));
        }
        v.sel = v.first_bind();
        v
    }

    pub fn set_library(&mut self, lib: Library) {
        self.lib = lib;
    }

    fn games(&self) -> Vec<(String, String)> {
        self.lib.games.iter().filter(|g| matches!(g.system.as_str(), "gba" | "gb" | "gbc" | "nds" | "3ds")).map(|g| (g.title.clone(), g.system.clone())).collect()
    }

    fn set_scope(&mut self, s: Option<String>) {
        if let Some(sys) = s.as_ref().and_then(|t| self.lib.games.iter().find(|g| &g.title == t)).map(|g| g.system.clone()) {
            self.console = match sys.as_str() {
                "nds" => "nds",
                "3ds" => "3ds",
                _ => "gba",
            };
        }
        self.scope = s;
    }

    fn system(&self) -> &str {
        self.console
    }

    fn letters(&self) -> bool {
        controls::by_letter(&self.lib.button_layout, controls::pad_family())
    }

    fn fam(&self) -> Family {
        controls::pad_family()
    }

    fn rows(&self) -> Vec<Row> {
        let mut v = vec![Row::Scope, Row::Device];
        if self.scope.is_none() {
            v.push(Row::Console);
        }
        if self.dev == Dev::Pad {
            v.push(Row::Face);
        }
        v.push(Row::Heading("GAME BUTTONS"));
        v.extend(controls::game_buttons(self.system()).into_iter().map(|a| Row::Bind(a.id)));
        v.push(Row::Heading("LANTERN HOTKEYS"));
        v.extend(controls::HOTKEYS.iter().filter(|h| h.id != "swap_screens" || self.system() == "nds").map(|h| Row::Bind(h.id)));
        v.push(Row::ResetAll);
        v
    }

    fn first_bind(&self) -> usize {
        self.rows().iter().position(|r| matches!(r, Row::Bind(_))).unwrap_or(0)
    }

    fn scope_label(&self) -> String {
        self.scope.clone().unwrap_or_else(|| "All games".into())
    }

    fn face_label(&self) -> String {
        match self.lib.button_layout.as_str() {
            "xbox" => "By letter".into(),
            "nintendo" => "By position".into(),
            _ => format!("Auto ({})", if self.letters() { "by letter" } else { "by position" }),
        }
    }

    fn dev_label(&self) -> String {
        match self.dev {
            Dev::Keyboard => "Keyboard".into(),
            Dev::Pad => match controls::pad_name() {
                Some(n) => format!("Controller · {n}"),
                None => "Controller (none connected)".into(),
            },
        }
    }

    // ---- input -----------------------------------------------------------------

    pub fn click(&mut self, i: usize) -> bool {
        if self.capture.is_some() || self.popup.is_some() {
            return false;
        }
        if matches!(self.rows().get(i), Some(Row::Heading(_)) | None) {
            return false;
        }
        self.sel = i;
        true
    }

    /// Left / Right in an open dropdown: the next column over (a long list).
    pub fn popup_side(&mut self, right: bool) {
        if let Some(p) = &mut self.popup {
            p.side(right);
        }
    }

    pub fn popup_hover(&mut self, i: usize) {
        if let Some(p) = &mut self.popup {
            p.sel = i.min(p.options.len().saturating_sub(1));
        }
    }

    pub fn popup_click(&mut self, i: usize) {
        self.popup_hover(i);
        self.accept();
    }

    pub fn nav(&mut self, up: bool, down: bool, back: bool) -> Act {
        if self.capture.is_some() {
            return Act::None;
        }
        if let Some(p) = &mut self.popup {
            if back {
                self.popup = None;
            } else {
                p.nav(up, down);
            }
            return Act::None;
        }
        if back {
            return Act::Close;
        }
        let rows = self.rows();
        let step = |mut i: usize, d: isize| -> usize {
            loop {
                let n = i as isize + d;
                if n < 0 || n as usize >= rows.len() {
                    return i;
                }
                i = n as usize;
                if !matches!(rows[i], Row::Heading(_)) {
                    return i;
                }
            }
        };
        if up {
            self.sel = step(self.sel, -1);
        }
        if down {
            self.sel = step(self.sel, 1);
        }
        Act::None
    }

    /// Y: back to the inherited binding (the default, or All games for one game).
    pub fn use_default(&mut self) {
        if let Some(Row::Bind(id)) = self.rows().get(self.sel).cloned() {
            controls::set(&mut self.st, self.scope.as_deref(), id, self.dev, None);
            self.store();
            self.toast = Some(format!("{} uses {} again", name(id), if self.scope.is_some() { "the All-games setting" } else { "the built-in default" }));
        }
    }

    /// X: no binding at all for this action.
    pub fn clear(&mut self) {
        if let Some(Row::Bind(id)) = self.rows().get(self.sel).cloned() {
            controls::set(&mut self.st, self.scope.as_deref(), id, self.dev, Some(vec![]));
            self.store();
            self.toast = Some(format!("{} has no {} binding now", name(id), if self.dev == Dev::Pad { "controller" } else { "keyboard" }));
        }
    }

    pub fn accept(&mut self) -> Act {
        if self.capture.is_some() {
            return Act::None;
        }
        if let Some(p) = self.popup.take() {
            self.choose(p.owner, p.sel);
            return Act::None;
        }
        let rows = self.rows();
        let Some(row) = rows.get(self.sel).cloned() else { return Act::None };
        let opts: Option<(Vec<String>, usize)> = match row {
            Row::Scope => {
                let mut o = vec!["All games".to_string()];
                o.extend(self.games().into_iter().map(|(t, _)| t));
                let cur = self.scope.as_ref().and_then(|s| o.iter().position(|x| x == s)).unwrap_or(0);
                Some((o, cur))
            }
            Row::Device => Some((vec!["Keyboard".into(), "Controller".into()], (self.dev == Dev::Pad) as usize)),
            Row::Console => Some((CONSOLES.iter().map(|c| c.1.to_string()).collect(), CONSOLES.iter().position(|c| c.0 == self.console).unwrap_or(0))),
            Row::Face => Some((
                vec![
                    format!("Auto (your {} controller: {})", self.fam().name(), if controls::by_letter("auto", self.fam()) { "by letter" } else { "by position" }),
                    "By letter (Xbox A = game A)".into(),
                    "By position (right button = A, like a DS)".into(),
                ],
                match self.lib.button_layout.as_str() {
                    "xbox" => 1,
                    "nintendo" => 2,
                    _ => 0,
                },
            )),
            Row::Bind(id) => {
                self.capture = Some(Capture { id, held: BTreeSet::new(), all: BTreeSet::new(), since: Instant::now() });
                None
            }
            Row::ResetAll => {
                controls::clear_level(&mut self.st, self.scope.as_deref(), self.dev);
                self.store();
                self.toast = Some(format!("{} controls for {} are back to {}", if self.dev == Dev::Pad { "Controller" } else { "Keyboard" }, self.scope_label(), if self.scope.is_some() { "the All-games settings" } else { "Lantern's defaults" }));
                None
            }
            Row::Heading(_) => None,
        };
        if let Some((o, cur)) = opts {
            self.popup = Some(Popup::new(self.sel, o, cur));
        }
        Act::None
    }

    fn choose(&mut self, owner: usize, i: usize) {
        match self.rows().get(owner) {
            Some(Row::Scope) => {
                let g = if i == 0 { None } else { self.games().get(i - 1).map(|g| g.0.clone()) };
                self.set_scope(g);
            }
            Some(Row::Device) => self.dev = if i == 1 { Dev::Pad } else { Dev::Keyboard },
            Some(Row::Console) => self.console = CONSOLES[i.min(2)].0,
            Some(Row::Face) => {
                let v = ["auto", "xbox", "nintendo"][i.min(2)];
                if let Err(e) = crate::settings_ui::set_library_value("button_layout", v) {
                    self.toast = Some(e);
                }
                self.lib.button_layout = v.into();
                self.reload = true;
            }
            _ => {}
        }
        // Keep the highlight on a real row after the list changed shape.
        let n = self.rows().len();
        self.sel = self.sel.min(n - 1);
    }

    fn store(&mut self) {
        if let Err(e) = controls::save(&self.st) {
            self.toast = Some(format!("Couldn't save controls: {e}"));
        }
    }

    /// Raw keyboard / controller events while waiting for a new binding. Returns true
    /// when the event was used.
    pub fn capture_event(&mut self, ev: &Event) -> bool {
        let Some(c) = &mut self.capture else { return false };
        let dev = self.dev;
        let (down, inp) = match ev {
            Event::KeyDown { scancode: Some(s), repeat: false, .. } => (true, Inp::Key(*s as i32)),
            Event::KeyUp { scancode: Some(s), .. } => (false, Inp::Key(*s as i32)),
            Event::ControllerButtonDown { button, .. } => match PadB::from_button(*button) {
                Some(b) => (true, Inp::Pad(b)),
                None => return true,
            },
            Event::ControllerButtonUp { button, .. } => match PadB::from_button(*button) {
                Some(b) => (false, Inp::Pad(b)),
                None => return true,
            },
            Event::ControllerAxisMotion { axis: a @ (Axis::TriggerLeft | Axis::TriggerRight), value, .. } => {
                let b = if *a == Axis::TriggerLeft { PadB::LT } else { PadB::RT };
                let on = *value > 16000;
                if on == c.held.contains(&Inp::Pad(b)) {
                    return true;
                }
                (on, Inp::Pad(b))
            }
            Event::KeyDown { .. } | Event::KeyUp { .. } | Event::TextInput { .. } | Event::ControllerAxisMotion { .. } => return true,
            Event::MouseButtonDown { mouse_btn: sdl2::mouse::MouseButton::Right, .. } => {
                self.capture = None;
                self.toast = Some("Not changed".into());
                return true;
            }
            _ => return false,
        };
        let right_device = matches!((dev, inp), (Dev::Keyboard, Inp::Key(_)) | (Dev::Pad, Inp::Pad(_)));
        if !right_device {
            // The other device cancels: Esc while setting a controller button, B / Back on
            // the controller while setting a key.
            if down {
                self.capture = None;
                self.toast = Some("Not changed".into());
            }
            return true;
        }
        if down {
            c.held.insert(inp);
            c.all.insert(inp);
        } else {
            c.held.remove(&inp);
            if c.held.is_empty() && !c.all.is_empty() {
                let chord: Chord = c.all.iter().copied().collect();
                let id = c.id;
                self.capture = None;
                controls::set(&mut self.st, self.scope.as_deref(), id, dev, Some(vec![chord.clone()]));
                self.store();
                let clash = self.problems().into_iter().find(|(a, _)| *a == id).map(|(_, why)| why);
                self.toast = Some(match clash {
                    Some(why) => format!("{} → {} · ⚠ {why}", name(id), controls::chord_label(&chord, self.fam())),
                    None => format!("{} → {}", name(id), controls::chord_label(&chord, self.fam())),
                });
            }
        }
        true
    }

    /// Gives up on a capture nobody answered.
    fn tick(&mut self) {
        if let Some(c) = &self.capture {
            if c.all.is_empty() && c.since.elapsed().as_secs_f32() > 8.0 {
                self.capture = None;
                self.toast = Some("Not changed (nothing was pressed)".into());
            }
        }
    }

    fn problems(&self) -> Vec<(&'static str, String)> {
        controls::conflicts(&self.st, self.scope.as_deref(), self.system(), self.dev, self.letters(), self.fam())
    }

    // ---- drawing -----------------------------------------------------------------

    pub fn draw(&mut self, gfx: &mut Gfx, dt: f32, xbox: bool) {
        self.tick();
        let th = theme();
        let lw = gfx.lw();
        gfx.canvas.set_draw_color(th.bg);
        gfx.canvas.clear();
        gfx.grad_v(0.0, 0.0, lw, 420.0, with_alpha(th.accent, 255), 70, 0);
        crate::deco::ambient(gfx);
        let m = 100.0;
        gfx.text("SETTINGS · CONTROLS", 20.0, true, m, 50.0, with_alpha(WHITE, 170), Align::Left);
        gfx.text(&format!("Controls for {}", self.scope_label()), 40.0, true, m, 84.0, WHITE, Align::Left);
        let sub = match &self.scope {
            Some(_) => "Changes here apply to this game only. Rows marked “all games” follow the All-games settings.",
            None => "Changes here apply to every game, unless a game has its own. Hold several keys or buttons together to set a combination.",
        };
        gfx.text(sub, 19.0, false, m, 140.0, with_alpha(WHITE, 160), Align::Left);

        let rows = self.rows();
        let problems = self.problems();
        let fam = self.fam();
        let letters = self.letters();
        let w = (lw - 2.0 * m).min(1500.0);
        let top: f32 = 200.0;
        let row_h: f32 = 52.0;
        let visible = ((1080.0 - top - 230.0) / row_h).floor() as usize;
        let target = (self.sel as f32 - visible as f32 / 2.0 + 1.0).clamp(0.0, rows.len().saturating_sub(visible) as f32);
        self.scroll += (target - self.scroll) * (1.0 - (-dt * 14.0).exp());
        gfx.canvas.set_clip_rect(Some(gfx.r(m - 30.0, top - 10.0, w + 60.0, visible as f32 * row_h + 10.0)));
        let mut popup_at = None;
        for (i, r) in rows.iter().enumerate() {
            let y = top + (i as f32 - self.scroll) * row_h;
            if y < top - row_h || y > top + visible as f32 * row_h {
                continue;
            }
            if let Row::Heading(t) = r {
                ui::heading(gfx, t, m, y);
                continue;
            }
            let on = i == self.sel && self.popup.is_none() || self.popup.as_ref().map(|p| p.owner == i).unwrap_or(false);
            gfx.hit(m - 18.0, y - 6.0, w, row_h - 6.0, Hit::Item(LIST, i));
            if on {
                crate::rounded_rect(gfx, m - 18.0, y - 6.0, w, row_h - 6.0, 14.0, WHITE);
            }
            let c = if on { INK } else { WHITE };
            match r {
                Row::Scope | Row::Device | Row::Console | Row::Face => {
                    let (label, value) = match r {
                        Row::Scope => ("Settings for", self.scope_label()),
                        Row::Device => ("Device", self.dev_label()),
                        Row::Console => ("Console layout shown", CONSOLES.iter().find(|c| c.0 == self.console).map(|c| c.1).unwrap_or("").to_string()),
                        _ => ("Face buttons", self.face_label()),
                    };
                    let bx = ui::dropdown_row(gfx, label, &value, m, y + 2.0, w, on, true);
                    if self.popup.as_ref().map(|p| p.owner == i).unwrap_or(false) {
                        popup_at = Some((bx, y + 40.0));
                    }
                }
                Row::Bind(id) => {
                    let a = controls::action(id);
                    let (chords, src) = controls::effective(&self.st, self.scope.as_deref(), id, self.dev, letters);
                    let mut nm = a.map(|a| a.name).unwrap_or(id).to_string();
                    if *id == "zl" && self.system() != "3ds" || *id == "zr" && self.system() != "3ds" {
                        nm = if *id == "zl" { "L2".into() } else { "R2".into() };
                    }
                    gfx.text(&crate::title_case(&nm), 22.0, on, m, y + 4.0, c, Align::Left);
                    let capturing = self.capture.as_ref().map(|c| c.id == *id).unwrap_or(false);
                    let value = if capturing {
                        let cap = self.capture.as_ref().unwrap();
                        if cap.all.is_empty() {
                            format!("Press {}…", if self.dev == Dev::Pad { "a button or several together" } else { "a key or several together" })
                        } else {
                            controls::chord_label(&cap.all.iter().copied().collect(), fam)
                        }
                    } else if chords.is_empty() {
                        "— none —".into()
                    } else {
                        chords.iter().map(|c| controls::chord_label(c, fam)).collect::<Vec<_>>().join("   or   ")
                    };
                    let vx = m + 320.0;
                    let vc = if capturing { Color::RGBA(250, 190, 40, 255) } else { c };
                    gfx.text(&value, 21.0, true, vx, y + 5.0, vc, Align::Left);
                    let tag = match src {
                        Source::Default => "",
                        Source::AllGames if self.scope.is_some() => "all games",
                        Source::AllGames => "changed",
                        Source::ThisGame => "this game",
                    };
                    let mut rx = m + w - 40.0;
                    if let Some((_, why)) = problems.iter().find(|(a, _)| a == id) {
                        let t = format!("⚠ {why}");
                        let tw = gfx.text(&t, 17.0, true, rx, y + 8.0, if on { Color::RGBA(170, 60, 20, 255) } else { Color::RGBA(255, 150, 90, 255) }, Align::Right);
                        rx -= tw + 24.0;
                    }
                    if !tag.is_empty() {
                        gfx.text(tag, 16.0, true, rx, y + 9.0, if on { with_alpha(INK, 150) } else { with_alpha(th.accent, 255) }, Align::Right);
                    }
                }
                Row::ResetAll => {
                    let t = format!("Reset {} {} controls", if self.dev == Dev::Pad { "controller" } else { "keyboard" }, if self.scope.is_some() { "for this game" } else { "for all games" });
                    gfx.text(&crate::title_case(&t), 22.0, on, m, y + 4.0, c, Align::Left);
                }
                Row::Heading(_) => {}
            }
        }
        gfx.canvas.set_clip_rect(None);

        // Description of the highlighted row.
        let dy = top + visible as f32 * row_h + 24.0;
        crate::rounded_rect(gfx, m - 18.0, dy - 12.0, w, 120.0, 16.0, th.panel);
        let desc: String = if let Some(c) = &self.capture {
            format!(
                "Setting {}: press it now (hold several together for a combination, then let go). {}",
                name(c.id),
                if self.dev == Dev::Pad { "Esc or right-click cancels." } else { "The controller's B button or right-click cancels." }
            )
        } else {
            match rows.get(self.sel) {
                Some(Row::Scope) => "Pick a game to give it its own controls. Everything not changed for it follows the All-games settings.".into(),
                Some(Row::Device) => "Edit the keyboard or the controller. Both always work at the same time.".into(),
                Some(Row::Console) => "Which console's buttons to list. DS adds X / Y; 3DS also has ZL / ZR.".into(),
                Some(Row::Face) => format!(
                    "Your controller looks {}. By letter: the button marked A is the game's A. By position: the right-hand face button is A, exactly where it is on a DS, 3DS or GBA.",
                    match controls::pad_name() { Some(_) => fam.name(), None => "not connected (keyboard only)" }
                ),
                Some(Row::Bind(id)) => {
                    let a = controls::action(id);
                    let base = a.map(|a| a.desc).filter(|d| !d.is_empty()).map(|d| d.to_string()).unwrap_or_else(|| format!("The {} button in the game.", a.map(|a| a.name).unwrap_or(id)));
                    base
                }
                Some(Row::ResetAll) => "Removes every change on this page for this device.".into(),
                _ => String::new(),
            }
        };
        let on_bind = matches!(rows.get(self.sel), Some(Row::Bind(_)));
        let chips = on_bind && self.capture.is_none() && self.popup.is_none();
        for (k, l) in crate::wrap(gfx, &desc, 19.0, w - 40.0).iter().enumerate().take(if chips { 2 } else { 3 }) {
            gfx.text(l, 19.0, false, m, dy + k as f32 * 27.0, with_alpha(WHITE, 200), Align::Left);
        }
        if chips {
            // What X and Y do to this binding, in its description panel.
            let y_label = if self.scope.is_some() { "Use All-games setting" } else { "Default" };
            crate::button_row_right(gfx, &[("X", "None", None), ("Y", y_label, None)], m - 18.0 + w - 22.0, dy + 62.0, 17.0, xbox);
        }
        if let (Some(p), Some((x, y))) = (&mut self.popup, popup_at) {
            p.x = x;
            p.y = y;
            p.w = 420.0;
        }
        if let Some(p) = &self.popup {
            p.draw(gfx);
        }
        if self.capture.is_some() {
            crate::hints(gfx, &[], xbox);
        } else if self.popup.is_some() {
            crate::hints(gfx, &[("A", "Choose"), ("B", "Close")], xbox);
        } else if on_bind {
            crate::hints(gfx, &[("A", "Change"), ("B", "Back")], xbox);
        } else {
            crate::hints(gfx, &[("A", "Open"), ("B", "Back")], xbox);
        }
    }
}

fn name(id: &str) -> &'static str {
    controls::action(id).map(|a| a.name).unwrap_or("That")
}
