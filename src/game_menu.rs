//! The pop-up that opens on a game in the library (A or a click): Play, Save, Misc and
//! Manage, with Remove asked twice.

use crate::config::Game;
use crate::profiles;
use crate::ui::Popup;

/// What the app should do after a choice.
pub enum Pick {
    None,
    Close,
    Play,
    /// Play this save profile from now on.
    Profile(String),
    /// Start a brand-new empty save for this game (and name it).
    NewSave,
    ProfilesScreen,
    Gifts,
    CuteCharm,
    Bank,
    Route,
    Controls,
    /// Google Drive: sync this game's saves (links first if needed).
    DriveSync,
    /// Google Drive: sync every game's saves.
    DriveSyncAll,
    /// Google Drive: forget the account on this device.
    DriveUnlink,
    Art,
    /// Rename the game in the library.
    Rename,
    ShowFile,
    /// Remove from the library; true = also move the file to the Trash.
    Remove(bool),
}

#[derive(Clone, Copy, PartialEq)]
enum Level {
    Top,
    Save,
    Misc,
    Drive,
    Manage,
    RemoveHow,
    RemoveSure(bool),
}

#[derive(Clone)]
enum Key {
    Play,
    Save,
    Misc,
    Manage,
    Back,
    Profile(String),
    NewSave,
    Profiles,
    Gifts,
    CuteCharm,
    Bank,
    Route,
    Controls,
    Drive,
    DriveSync,
    DriveSyncAll,
    DriveUnlink,
    Art,
    Rename,
    ShowFile,
    Remove,
    RemoveHow(bool),
    Keep,
    Confirm,
}

pub struct GameMenu {
    pub game: Game,
    /// The save profile the library would play now.
    profile: String,
    level: Level,
    keys: Vec<Key>,
    pub popup: Popup,
    /// Where the card is (logical px): the menu opens beside it.
    at: (f32, f32),
}

impl GameMenu {
    pub fn new(game: Game, profile: String, at: (f32, f32)) -> Self {
        let mut m = GameMenu { game, profile, level: Level::Top, keys: Vec::new(), popup: Popup::new(0, Vec::new(), 0), at };
        m.show(Level::Top, 0);
        m
    }

    fn show(&mut self, level: Level, sel: usize) {
        let g = &self.game;
        let mut v: Vec<(String, Key)> = Vec::new();
        let mut title = None;
        match level {
            Level::Top => {
                v.push(("▶  Play".into(), Key::Play));
                if profiles::supported(g) {
                    let fav = profiles::favorite(g);
                    let star = if self.profile == fav { " ★" } else { "" };
                    v.push((format!("Save: {}{star}   ▸", profiles::label(g, &self.profile)), Key::Save));
                }
                v.push(("Misc.   ▸".into(), Key::Misc));
                v.push(("Manage   ▸".into(), Key::Manage));
            }
            Level::Save => {
                title = Some("Which Save?".to_string());
                let fav = profiles::favorite(g);
                for p in profiles::list(g) {
                    let mark = if p == self.profile { "●  " } else { "    " };
                    let star = if p == fav { " ★" } else { "" };
                    let when = profiles::modified(g, &p).map(|d| format!("  ·  {}", d.format("%b %-d, %H:%M"))).unwrap_or_else(|| "  ·  not saved yet".into());
                    v.push((format!("{mark}{}{star}{when}", profiles::label(g, &p)), Key::Profile(p)));
                }
                v.push(("＋  Start a new save…".into(), Key::NewSave));
                v.push(("Manage save profiles…".into(), Key::Profiles));
                v.push(("◀  Back".into(), Key::Back));
            }
            Level::Misc => {
                if crate::gifts::target(g).is_some() {
                    v.push(("Event gifts…".into(), Key::Gifts));
                }
                if crate::cutecharm::supported(g) {
                    v.push(("Cute Charm shinies…".into(), Key::CuteCharm));
                }
                v.push(("Poké Bank".into(), Key::Bank));
                v.push(("Route guide".into(), Key::Route));
                v.push(("Controls for this game".into(), Key::Controls));
                if profiles::supported(g) {
                    v.push(("Sync saves (Google Drive)   ▸".into(), Key::Drive));
                }
                v.push(("◀  Back".into(), Key::Back));
            }
            Level::Drive => {
                match crate::gdrive::linked() {
                    Some(who) => {
                        title = Some(format!("Google Drive: {who}"));
                        v.push(("Sync this game's saves now".into(), Key::DriveSync));
                        v.push(("Sync every game's saves".into(), Key::DriveSyncAll));
                        v.push(("Unlink Google Drive on this device".into(), Key::DriveUnlink));
                    }
                    None => {
                        title = Some("Tip: use a new Google account just for Lantern saves".into());
                        v.push(("Link Google Drive and sync this game…".into(), Key::DriveSync));
                    }
                }
                v.push(("◀  Back".into(), Key::Back));
            }
            Level::Manage => {
                v.push(("Find artwork…".into(), Key::Art));
                v.push(("Rename…".into(), Key::Rename));
                v.push(("Show the file in the file manager".into(), Key::ShowFile));
                v.push(("Remove from Lantern…".into(), Key::Remove));
                v.push(("◀  Back".into(), Key::Back));
            }
            Level::RemoveHow => {
                title = Some(format!("Remove {}? Its saves are always kept.", g.title));
                v.push(("Remove from the library only".into(), Key::RemoveHow(false)));
                if crate::add_ui::can_trash(g) {
                    v.push(("Remove and move the game file to the Trash".into(), Key::RemoveHow(true)));
                }
                v.push(("◀  Back".into(), Key::Back));
            }
            Level::RemoveSure(trash) => {
                title = Some(if trash { "Are you sure? The file goes to the Trash (restorable).".into() } else { "Are you sure? The file stays on this computer.".into() });
                v.push(("No, keep it".into(), Key::Keep));
                v.push((format!("Yes, remove {}", g.title), Key::Confirm));
            }
        }
        self.level = level;
        let (labels, keys): (Vec<String>, Vec<Key>) = v.into_iter().unzip();
        self.keys = keys;
        let mut p = Popup::new(0, labels, sel);
        p.title = title;
        p.x = self.at.0;
        p.y = self.at.1;
        p.w = 380.0;
        self.popup = p;
    }

    pub fn nav(&mut self, up: bool, down: bool) {
        self.popup.nav(up, down);
    }

    pub fn hover(&mut self, i: usize) {
        if i < self.keys.len() {
            self.popup.sel = i;
        }
    }

    /// B / Esc / ◀: up one level, or close.
    pub fn back(&mut self) -> Pick {
        match self.level {
            Level::Top => Pick::Close,
            Level::Save => self.up(Level::Top, 1),
            Level::Misc => self.up(Level::Top, 1 + profiles::supported(&self.game) as usize),
            Level::Drive => {
                let i = self.misc_drive_row();
                self.up(Level::Misc, i)
            }
            Level::Manage => self.up(Level::Top, 2 + profiles::supported(&self.game) as usize),
            Level::RemoveHow => self.up(Level::Manage, 3),
            Level::RemoveSure(_) => self.up(Level::RemoveHow, 0),
        }
    }

    /// Where "Sync saves" sits in the Misc list.
    fn misc_drive_row(&self) -> usize {
        3 + crate::gifts::target(&self.game).is_some() as usize + crate::cutecharm::supported(&self.game) as usize
    }

    fn up(&mut self, l: Level, sel: usize) -> Pick {
        self.show(l, sel);
        Pick::None
    }

    pub fn accept(&mut self) -> Pick {
        let Some(k) = self.keys.get(self.popup.sel).cloned() else { return Pick::None };
        match k {
            Key::Play => Pick::Play,
            Key::Save => {
                let cur = profiles::list(&self.game).iter().position(|p| *p == self.profile).unwrap_or(0);
                self.up(Level::Save, cur)
            }
            Key::Misc => self.up(Level::Misc, 0),
            Key::Manage => self.up(Level::Manage, 0),
            Key::Back => self.back(),
            Key::Profile(p) => {
                self.profile = p.clone();
                self.show(Level::Top, 0);
                Pick::Profile(p)
            }
            Key::NewSave => Pick::NewSave,
            Key::Profiles => Pick::ProfilesScreen,
            Key::Gifts => Pick::Gifts,
            Key::CuteCharm => Pick::CuteCharm,
            Key::Bank => Pick::Bank,
            Key::Route => Pick::Route,
            Key::Controls => Pick::Controls,
            Key::Drive => self.up(Level::Drive, 0),
            Key::DriveSync => Pick::DriveSync,
            Key::DriveSyncAll => Pick::DriveSyncAll,
            Key::DriveUnlink => Pick::DriveUnlink,
            Key::Art => Pick::Art,
            Key::Rename => Pick::Rename,
            Key::ShowFile => Pick::ShowFile,
            Key::Remove => self.up(Level::RemoveHow, 0),
            Key::RemoveHow(t) => self.up(Level::RemoveSure(t), 0),
            Key::Keep => Pick::Close,
            Key::Confirm => match self.level {
                Level::RemoveSure(t) => Pick::Remove(t),
                _ => Pick::None,
            },
        }
    }
}
