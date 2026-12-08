//! Shiny hunt counters: named hunts that count soft resets or wild encounters, kept per
//! game and save profile in ~/.local/share/lantern/hunts. One hunt is active at a time;
//! the others wait to be picked up again. Counting is automatic where Lantern can see it
//! (resets always, encounters where it reads battles) and by hand everywhere.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Method {
    Resets,
    Encounters,
}

impl Method {
    /// "412 soft resets", "1 encounter".
    pub fn count_label(self, n: u32) -> String {
        let (one, many) = match self {
            Method::Resets => ("soft reset", "soft resets"),
            Method::Encounters => ("encounter", "encounters"),
        };
        format!("{n} {}", if n == 1 { one } else { many })
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Hunt {
    pub name: String,
    pub method: Method,
    pub count: u32,
    pub started: String,
    /// The day it was marked found.
    #[serde(default)]
    pub found: Option<String>,
    /// The shiny it ended on, if Lantern saw one.
    #[serde(default)]
    pub species: Option<u16>,
}

#[derive(Serialize, Deserialize, Default)]
pub struct Hunts {
    pub list: Vec<Hunt>,
    /// Index of the hunt being counted.
    pub active: Option<usize>,
    /// The count is drawn over the game.
    #[serde(default = "yes")]
    pub shown: bool,
    /// The last shiny seen while a hunt was active, offered when it's marked found.
    #[serde(skip)]
    pub last_shiny: Option<u16>,
    #[serde(skip)]
    path: PathBuf,
}

fn yes() -> bool {
    true
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

impl Hunts {
    /// The hunts saved for this game and save profile (`stem`: the save file's name).
    pub fn load(stem: &str) -> Hunts {
        let path = crate::config::data_dir().join("hunts").join(format!("{stem}.json"));
        let mut h: Hunts = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Hunts { shown: true, ..Default::default() });
        if h.active.is_some_and(|i| i >= h.list.len()) {
            h.active = None;
        }
        h.path = path;
        h
    }

    fn save(&self) {
        if let Some(d) = self.path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Ok(j) = serde_json::to_vec_pretty(self) {
            let _ = crate::config::write_atomic(&self.path, &j);
        }
    }

    pub fn active(&self) -> Option<&Hunt> {
        self.list.get(self.active?)
    }

    /// Hunts not yet found, other than the active one: (index, hunt).
    pub fn waiting(&self) -> impl Iterator<Item = (usize, &Hunt)> {
        self.list.iter().enumerate().filter(move |(i, h)| h.found.is_none() && Some(*i) != self.active)
    }

    /// Starts a new hunt and makes it the active one. `place` names it.
    pub fn start(&mut self, method: Method, place: Option<&str>) {
        let kind = match method {
            Method::Resets => "Soft resets",
            Method::Encounters => "Encounters",
        };
        let n = self.list.iter().filter(|h| h.method == method).count() + 1;
        let name = match place {
            Some(p) => format!("{kind} · {p}"),
            None => format!("{kind} {n}"),
        };
        self.list.push(Hunt { name, method, count: 0, started: today(), found: None, species: None });
        self.active = Some(self.list.len() - 1);
        self.last_shiny = None;
        self.save();
    }

    pub fn switch(&mut self, i: usize) {
        if i < self.list.len() {
            self.active = Some(i);
            self.last_shiny = None;
            self.save();
        }
    }

    /// Adds `n` (negative takes off) to the active hunt, never below 0.
    pub fn add(&mut self, n: i64) {
        let Some(h) = self.active.and_then(|i| self.list.get_mut(i)) else { return };
        h.count = (h.count as i64 + n).clamp(0, u32::MAX as i64) as u32;
        self.save();
    }

    /// Counts `n` for the active hunt when it counts `method`.
    pub fn bump(&mut self, method: Method, n: u32) {
        if self.active().is_some_and(|h| h.method == method) {
            self.add(n as i64);
        }
    }

    /// Ends the active hunt as found, with the last shiny seen. Returns its summary.
    pub fn found(&mut self) -> Option<String> {
        let shiny = self.last_shiny.take();
        let h = self.list.get_mut(self.active.take()?)?;
        h.found = Some(today());
        h.species = shiny;
        let msg = format!("Found after {}", h.method.count_label(h.count));
        self.save();
        Some(msg)
    }

    /// Deletes the active hunt.
    pub fn delete(&mut self) {
        if let Some(i) = self.active.take() {
            self.list.remove(i);
            self.save();
        }
    }

    pub fn toggle_shown(&mut self) {
        self.shown = !self.shown;
        self.save();
    }
}

/// The console's own soft-reset buttons (libretro ids) are all held: A+B+Start+Select on
/// GB / GBA, L+R+Start+Select on DS, L+R and Start or Select on 3DS.
pub fn reset_combo(system: &str, buttons: u16) -> bool {
    let has = |ids: &[u16]| ids.iter().all(|&i| buttons & (1 << i) != 0);
    const B: u16 = 0;
    const SELECT: u16 = 2;
    const START: u16 = 3;
    const A: u16 = 8;
    const L: u16 = 10;
    const R: u16 = 11;
    match system {
        "nds" => has(&[L, R, START, SELECT]),
        "3ds" => has(&[L, R]) && (has(&[START]) || has(&[SELECT])),
        "gb" | "gbc" | "gba" => has(&[A, B, START, SELECT]),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hunts() -> Hunts {
        Hunts { shown: true, path: std::env::temp_dir().join(format!("lantern-hunts-{}.json", std::process::id())), ..Default::default() }
    }

    #[test]
    fn counts_only_its_method() {
        let mut h = hunts();
        h.start(Method::Resets, Some("Route 1"));
        assert_eq!(h.active().unwrap().name, "Soft resets · Route 1");
        h.bump(Method::Encounters, 1);
        h.bump(Method::Resets, 4);
        h.add(-10);
        h.add(2);
        assert_eq!(h.active().unwrap().count, 2);
        h.start(Method::Encounters, None);
        assert_eq!(h.waiting().count(), 1);
        h.bump(Method::Encounters, 1);
        h.last_shiny = Some(25);
        assert_eq!(h.found().as_deref(), Some("Found after 1 encounter"));
        assert!(h.active.is_none());
        assert_eq!(h.list[1].species, Some(25));
        assert_eq!(h.waiting().count(), 1);
        let _ = std::fs::remove_file(&h.path);
    }

    #[test]
    fn reset_combos() {
        let b = |ids: &[u16]| ids.iter().fold(0u16, |a, &i| a | 1 << i);
        assert!(reset_combo("gba", b(&[0, 2, 3, 8])));
        assert!(!reset_combo("gba", b(&[0, 2, 3])));
        assert!(reset_combo("nds", b(&[10, 11, 2, 3])));
        assert!(reset_combo("3ds", b(&[10, 11, 3])));
        assert!(!reset_combo("pc", u16::MAX));
    }
}
