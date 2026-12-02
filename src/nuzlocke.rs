//! Nuzlocke run tracking, from what the route tracker and battle reader see.
//!
//! - A Pokémon that joins your party is filed under the place you're in. If it is the
//!   wild Pokémon you were just fighting, it's a catch and uses that place's first
//!   encounter; otherwise (starters, gifts, trades, eggs) it's a gift and doesn't.
//! - The first wild battle in a place uses that place's encounter even when you don't
//!   catch it, unless the dupes clause or shiny clause lets you skip it.
//! - A Pokémon at 0 HP is dead for the rest of the run (killer: the Pokémon it was
//!   facing, if Lantern could see the battle). All of the party at 0 HP is a wipe.
//!
//! Runs are kept per game and save profile in ~/.local/share/lantern/nuzlocke.

use crate::battle::Battle;
use crate::routes::PartyMon;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{Duration, Instant};

#[derive(Serialize, Deserialize, Clone)]
pub struct Rules {
    /// A first encounter with a family you already caught doesn't count.
    pub dupes: bool,
    /// A shiny first encounter can always be caught, and doesn't use the place.
    pub shiny: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Rules { dupes: true, shiny: true }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub enum Outcome {
    /// Caught: the Pokémon's personality value.
    Caught(u32),
    /// Met this species and didn't catch it (fainted, fled, or went to a full party's PC).
    Missed(u16),
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Area {
    pub place: String,
    pub outcome: Outcome,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Mon {
    pub pid: u32,
    pub species: u16,
    pub place: String,
    pub level: u8,
    /// Joined without a wild battle (starter, gift, trade, egg).
    pub gift: bool,
    /// Caught after the place's first encounter was used (against the rules).
    pub extra: bool,
    pub dead: Option<Death>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Death {
    pub place: String,
    pub level: u8,
    /// The Pokémon it was facing.
    pub killer: Option<u16>,
    pub trainer: bool,
}

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Run {
    pub rules: Rules,
    pub started: String,
    pub areas: Vec<Area>,
    pub mons: Vec<Mon>,
    /// The whole party fainted.
    pub wiped: bool,
    /// Ended from the pause menu.
    pub over: bool,
}

/// What the side panel says about the place you're in.
pub enum PlaceState<'a> {
    Open,
    Caught(&'a Mon),
    Missed(u16),
}

/// What a wild Pokémon in front of you means for the run.
pub enum CatchRule {
    /// First encounter here: catch it.
    Allowed,
    /// You already have its family (dupes clause): this one doesn't count.
    Dupe,
    /// Shiny clause: catch it anyway.
    Shiny,
    /// This place's encounter is used.
    Used,
}

impl Run {
    pub fn area(&self, place: &str) -> Option<&Area> {
        self.areas.iter().find(|a| a.place == place)
    }

    pub fn mon(&self, pid: u32) -> Option<&Mon> {
        self.mons.iter().find(|m| m.pid == pid)
    }

    pub fn place_state(&self, place: &str) -> PlaceState<'_> {
        match self.area(place).map(|a| &a.outcome) {
            Some(Outcome::Caught(pid)) => self.mon(*pid).map(PlaceState::Caught).unwrap_or(PlaceState::Open),
            Some(Outcome::Missed(s)) => PlaceState::Missed(*s),
            None => PlaceState::Open,
        }
    }

    fn owns_family(&self, species: u16) -> bool {
        let f = crate::battle::family(species).0;
        self.mons.iter().any(|m| !m.extra && crate::battle::family(m.species).0 == f)
    }

    /// Whether the run's rules let you catch this wild Pokémon here.
    pub fn catch_rule(&self, place: Option<&str>, foe: &PartyMon) -> CatchRule {
        if self.rules.shiny && foe.shiny {
            return CatchRule::Shiny;
        }
        if place.is_some_and(|p| self.area(p).is_some()) {
            return CatchRule::Used;
        }
        if self.rules.dupes && self.owns_family(foe.species) {
            return CatchRule::Dupe;
        }
        CatchRule::Allowed
    }

    pub fn deaths(&self) -> usize {
        self.mons.iter().filter(|m| m.dead.is_some()).count()
    }

    pub fn active(&self) -> bool {
        !self.wiped && !self.over
    }
}

/// A run and the live state that follows it.
pub struct Tracker {
    pub run: Run,
    path: PathBuf,
    /// The wild battle going on (or last seen): its place and the Pokémon out.
    wild: Option<(Option<String>, PartyMon)>,
    /// The last battle's Pokémon out and when it ended, for deaths noticed just after.
    last_foe: Option<(u16, bool, Instant)>,
    in_battle: bool,
    /// Pokémon seen at 0 HP, waiting a moment in case it's a party mid-update.
    fainting: Vec<(u32, Instant)>,
}

/// The place recorded for the Pokémon you had when the run started.
pub const STARTING_TEAM: &str = "Starting team";

pub fn run_path(stem: &str) -> PathBuf {
    crate::config::data_dir().join("nuzlocke").join(format!("{stem}.json"))
}

impl Tracker {
    /// The run saved for this game and profile, if there is one.
    pub fn load(stem: &str) -> Option<Tracker> {
        let path = run_path(stem);
        let run: Run = serde_json::from_slice(&std::fs::read(&path).ok()?).ok()?;
        Some(Tracker::with(run, path))
    }

    pub fn start(stem: &str, party: &[PartyMon]) -> Tracker {
        let run = Run { started: chrono::Local::now().format("%Y-%m-%d").to_string(), ..Default::default() };
        let mut t = Tracker::with(run, run_path(stem));
        // What you already have counts as your starting team.
        for m in party.iter().filter(|m| !m.egg) {
            t.run.mons.push(Mon {
                pid: m.pid,
                species: m.species,
                place: STARTING_TEAM.to_string(),
                level: m.level,
                gift: true,
                extra: false,
                dead: None,
            });
        }
        t.save();
        t
    }

    fn with(run: Run, path: PathBuf) -> Tracker {
        Tracker { run, path, wild: None, last_foe: None, in_battle: false, fainting: Vec::new() }
    }

    pub fn save(&self) {
        if let Some(d) = self.path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Ok(j) = serde_json::to_vec_pretty(&self.run) {
            let _ = crate::config::write_atomic(&self.path, &j);
        }
    }

    /// Deletes the saved run.
    pub fn forget(self) {
        let _ = std::fs::remove_file(&self.path);
    }

    /// Takes in the latest reading. Returns messages worth a toast. `battles` says
    /// whether Lantern can read battles in this game; without them every new Pokémon
    /// counts as caught where you're standing.
    pub fn update(&mut self, place: Option<&str>, party: &[PartyMon], battle: Option<&Battle>, battles: bool, name: &dyn Fn(u16) -> String) -> Vec<String> {
        let mut out = Vec::new();
        if !self.run.active() || party.is_empty() {
            return out;
        }
        let mut changed = false;
        // Battles.
        match battle {
            Some(b) => {
                self.in_battle = true;
                let out_front = b.foe.as_ref().map(|f| f.species).or_else(|| b.foes.iter().find(|m| m.hp > 0).map(|m| m.species));
                if let Some(s) = out_front {
                    self.last_foe = Some((s, !b.wild, Instant::now()));
                }
                if b.wild {
                    if let Some(f) = b.foes.first() {
                        if self.wild.as_ref().map(|w| w.1.pid) != Some(f.pid) {
                            self.wild = Some((place.map(str::to_string), f.clone()));
                        }
                    }
                }
            }
            None if self.in_battle => {
                self.in_battle = false;
                if let Some((s, trainer, _)) = self.last_foe {
                    self.last_foe = Some((s, trainer, Instant::now()));
                }
                // A wild battle ended: if the Pokémon didn't join, the place is used anyway.
                if let Some((at, foe)) = self.wild.take() {
                    if !party.iter().any(|m| m.pid == foe.pid) {
                        if let Some(p) = at {
                            if let CatchRule::Allowed = self.run.catch_rule(Some(&p), &foe) {
                                self.run.areas.push(Area { place: p.clone(), outcome: Outcome::Missed(foe.species) });
                                out.push(format!("Nuzlocke: {p}'s encounter is used ({} not caught)", name(foe.species)));
                                changed = true;
                            }
                        }
                    } else {
                        self.wild = Some((at, foe)); // caught: filed below
                    }
                }
            }
            None => {}
        }
        // New Pokémon.
        for m in party.iter().filter(|m| !m.egg) {
            if self.run.mon(m.pid).is_some() {
                continue;
            }
            let caught = self.wild.as_ref().filter(|w| w.1.pid == m.pid).cloned().or_else(|| (!battles).then(|| (place.map(str::to_string), m.clone())));
            let at = caught.as_ref().and_then(|w| w.0.clone()).or(place.map(str::to_string)).unwrap_or_else(|| "Unknown place".into());
            let mut extra = false;
            if let Some((_, foe)) = &caught {
                match self.run.catch_rule(Some(&at), foe) {
                    CatchRule::Allowed => {
                        self.run.areas.push(Area { place: at.clone(), outcome: Outcome::Caught(m.pid) });
                        out.push(format!("Nuzlocke: caught {} in {at}", name(m.species)));
                    }
                    CatchRule::Shiny => out.push(format!("Nuzlocke: shiny {} caught (shiny clause)", name(m.species))),
                    CatchRule::Dupe | CatchRule::Used => {
                        extra = true;
                        out.push(format!("Nuzlocke: {} wasn't {at}'s first encounter; the rules say let it go", name(m.species)));
                    }
                }
                self.wild = None;
            }
            self.run.mons.push(Mon { pid: m.pid, species: m.species, place: at, level: m.level, gift: caught.is_none(), extra, dead: None });
            changed = true;
        }
        // Deaths: at 0 HP for a moment (not a party being rewritten).
        let now = Instant::now();
        self.fainting.retain(|(pid, _)| party.iter().any(|m| m.pid == *pid && m.hp == 0 && m.max_hp > 0));
        for m in party.iter().filter(|m| !m.egg && m.hp == 0 && m.max_hp > 0) {
            if !self.fainting.iter().any(|f| f.0 == m.pid) {
                self.fainting.push((m.pid, now));
            }
        }
        let recent = self.last_foe.filter(|l| self.in_battle || l.2.elapsed() < Duration::from_secs(20));
        for (pid, since) in self.fainting.clone() {
            if since.elapsed() < Duration::from_millis(700) {
                continue;
            }
            let Some(m) = self.run.mons.iter_mut().find(|m| m.pid == pid && m.dead.is_none()) else { continue };
            m.dead = Some(Death {
                place: place.unwrap_or("Unknown place").to_string(),
                level: m.level.max(party.iter().find(|p| p.pid == pid).map(|p| p.level).unwrap_or(0)),
                killer: recent.map(|r| r.0),
                trainer: recent.map(|r| r.1).unwrap_or(false),
            });
            let by = recent.map(|r| format!(" to {}", name(r.0))).unwrap_or_default();
            out.push(format!("☠ {} fainted{by}. It's gone for this run", name(m.species)));
            changed = true;
        }
        // Wipe: every Pokémon in the party down.
        let alive = party.iter().filter(|m| !m.egg).any(|m| m.hp > 0 || m.max_hp == 0);
        if !alive && self.fainting.iter().all(|f| f.1.elapsed() >= Duration::from_millis(700)) && !self.fainting.is_empty() {
            self.run.wiped = true;
            out.push("Nuzlocke: your whole party fainted. The run is over".into());
            changed = true;
        }
        if changed {
            self.save();
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pm(species: u16, pid: u32, hp: u16) -> PartyMon {
        PartyMon { species, level: 5, hp, max_hp: 20, shiny: false, egg: false, pid, moves: [0; 4] }
    }

    fn wild(foe: PartyMon) -> Battle {
        Battle { wild: true, foes: vec![foe], mine: None, foe: None }
    }

    impl Tracker {
        fn update_t(&mut self, place: Option<&str>, party: &[PartyMon], battle: Option<&Battle>, name: &dyn Fn(u16) -> String) -> Vec<String> {
            self.update(place, party, battle, true, name)
        }
    }

    #[test]
    fn without_battle_reading() {
        let n = |s: u16| s.to_string();
        let mut t = tracker();
        t.update(Some("Route 1"), &[pm(155, 1, 20), pm(16, 2, 20)], None, false, &n);
        assert_eq!(t.run.area("Route 1").unwrap().outcome, Outcome::Caught(2));
        assert!(!t.run.mon(2).unwrap().gift);
    }

    fn tracker() -> Tracker {
        let dir = std::env::temp_dir().join(format!("lantern-nuz-{}", std::process::id()));
        let mut t = Tracker::with(Run::default(), dir.join("t.json"));
        t.run.mons.push(Mon { pid: 1, species: 155, place: "Start".into(), level: 5, gift: true, extra: false, dead: None });
        t
    }

    #[test]
    fn catch_then_miss_then_dupe() {
        let n = |s: u16| s.to_string();
        let mut t = tracker();
        let me = pm(155, 1, 20);
        // Wild Pidgey on Route 29, caught.
        t.update_t(Some("Route 29"), &[me.clone()], Some(&wild(pm(16, 2, 20))), &n);
        let msgs = t.update_t(Some("Route 29"), &[me.clone(), pm(16, 2, 20)], None, &n);
        assert!(msgs[0].contains("caught 16 in Route 29"), "{msgs:?}");
        assert_eq!(t.run.area("Route 29").unwrap().outcome, Outcome::Caught(2));
        // Wild Rattata on Route 30, ran away: the place is used.
        t.update_t(Some("Route 30"), &[me.clone()], Some(&wild(pm(19, 3, 20))), &n);
        t.update_t(Some("Route 30"), &[me.clone()], None, &n);
        assert_eq!(t.run.area("Route 30").unwrap().outcome, Outcome::Missed(19));
        // Pidgeotto on Route 31: you have Pidgey's family, so it doesn't use the place.
        t.update_t(Some("Route 31"), &[me.clone()], Some(&wild(pm(17, 4, 20))), &n);
        t.update_t(Some("Route 31"), &[me.clone()], None, &n);
        assert!(t.run.area("Route 31").is_none());
    }

    #[test]
    fn death_and_wipe() {
        let n = |s: u16| s.to_string();
        let mut t = tracker();
        t.update_t(Some("Route 29"), &[pm(155, 1, 0)], Some(&wild(pm(16, 2, 20))), &n);
        std::thread::sleep(Duration::from_millis(750));
        let msgs = t.update_t(Some("Route 29"), &[pm(155, 1, 0)], Some(&wild(pm(16, 2, 20))), &n);
        let d = t.run.mon(1).unwrap().dead.clone().unwrap();
        assert_eq!(d.killer, Some(16));
        assert!(t.run.wiped, "{msgs:?}");
    }
}
