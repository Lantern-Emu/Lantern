//! Species / move / item tables (from veekun/pokedex and pret/pokefirered), built in.

use std::collections::HashMap;
use std::sync::OnceLock;

pub struct Species {
    pub name: String,
    pub growth: usize,
    /// -1 genderless, else chance of female in eighths
    pub gender_rate: i8,
    /// PokeAPI's identifier ("nidoran-f", "mr-mime"), as file names use it.
    pub slug: String,
}

pub struct Dex {
    pub species: HashMap<u16, Species>,
    by_ident: HashMap<String, u16>,
    exp: Vec<[u32; 101]>,
    pub moves: HashMap<u16, String>,
    moves_by_ident: HashMap<String, String>,
    items3: HashMap<u16, String>,
    items4: HashMap<u16, String>,
    items_by_ident: HashMap<String, String>,
    gen3: HashMap<u16, u16>,
}

pub use crate::official::{nature_effect, NATURES, STAT_NAMES};

/// Ability names by id (Gen 3–7 numbering, 1–233), from data/abilities.tsv.
fn ability_names() -> &'static [&'static str] {
    static N: OnceLock<Vec<&'static str>> = OnceLock::new();
    N.get_or_init(|| {
        let mut v = vec![""];
        for l in include_str!("../../data/abilities.tsv").lines().filter(|l| !l.starts_with('#')) {
            if let Some((_, name)) = l.split_once('\t') {
                v.push(name);
            }
        }
        v
    })
}

/// An ability's name from its id.
pub fn ability_name(id: u16) -> Option<String> {
    ability_names().get(id as usize).filter(|n| !n.is_empty()).map(|n| n.to_string())
}

/// The official name for an ability written any way ("INTIMIDATE", "intimidate",
/// "Lightning Rod" / "LIGHTNINGROD").
pub fn ability_from_ident(name: &str) -> Option<String> {
    let id = ident(name);
    ability_names().iter().find(|n| !n.is_empty() && ident(n) == id).map(|n| n.to_string())
}

/// Letters to add, drop or change to turn `a` into `b`.
fn edits(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for j in 0..b.len() {
            let cur = row[j + 1];
            row[j + 1] = (prev + (x != b[j]) as usize).min(row[j] + 1).min(cur + 1);
            prev = cur;
        }
    }
    row[b.len()]
}

impl Dex {
    /// An ability named by a fan game (an internal name like INTIMIDATE): the official
    /// name if it's one, else tidied up ("CURSEDSKIN" -> "Cursedskin").
    pub fn ability_named(&self, s: &str) -> String {
        ability_from_ident(s).unwrap_or_else(|| humanize(s))
    }
}

/// Lowercase letters and digits only: "MR_MIME", "mr-mime", "Mr. Mime" -> "mrmime".
pub fn ident(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect()
}

fn rows(text: &str) -> impl Iterator<Item = Vec<&str>> {
    text.lines().filter(|l| !l.is_empty()).map(|l| l.split('\t').collect())
}

pub fn dex() -> &'static Dex {
    static D: OnceLock<Dex> = OnceLock::new();
    D.get_or_init(|| {
        let mut species = HashMap::new();
        let mut by_ident = HashMap::new();
        for r in rows(include_str!("../../data/species.tsv")) {
            let id: u16 = r[0].parse().unwrap_or(0);
            by_ident.insert(ident(r[4]), id);
            by_ident.insert(ident(r[1]), id);
            // Essentials spells the Nidoran pair NIDORANfE / NIDORANmA.
            match r[4] {
                "nidoran-f" => drop(by_ident.insert("nidoranfe".into(), id)),
                "nidoran-m" => drop(by_ident.insert("nidoranma".into(), id)),
                _ => {}
            }
            species.insert(
                id,
                Species {
                    name: r[1].to_string(),
                    growth: r[2].parse().unwrap_or(2),
                    gender_rate: r[3].parse().unwrap_or(-1),
                    slug: r.get(4).map(|s| s.trim().to_string()).unwrap_or_default(),
                },
            );
        }
        let mut exp = vec![[0u32; 101]; 7];
        for r in rows(include_str!("../../data/exp.tsv")) {
            let (g, l, e): (usize, usize, u32) =
                (r[0].parse().unwrap_or(0), r[1].parse().unwrap_or(0), r[2].parse().unwrap_or(0));
            if g < 7 && l <= 100 {
                exp[g][l] = e;
            }
        }
        let mut moves = HashMap::new();
        let mut moves_by_ident = HashMap::new();
        for r in rows(include_str!("../../data/moves.tsv")) {
            moves.insert(r[0].parse().unwrap_or(0), r[1].to_string());
            moves_by_ident.insert(ident(r[2]), r[1].to_string());
        }
        let mut items3 = HashMap::new();
        let mut items_by_ident = HashMap::new();
        for r in rows(include_str!("../../data/items_gen3.tsv")) {
            items3.insert(r[0].parse().unwrap_or(0), r[1].to_string());
        }
        let mut items4 = HashMap::new();
        for r in rows(include_str!("../../data/items_gen4.tsv")) {
            items4.insert(r[0].parse().unwrap_or(0), r[1].to_string());
            if r.len() > 2 {
                items_by_ident.insert(ident(r[2]), r[1].to_string());
            }
        }
        let mut gen3 = HashMap::new();
        for r in rows(include_str!("../../data/gen3_species.tsv")) {
            gen3.insert(r[0].parse().unwrap_or(0), r[1].parse().unwrap_or(0));
        }
        Dex { species, by_ident, exp, moves, moves_by_ident, items3, items4, items_by_ident, gen3 }
    })
}

impl Dex {
    pub fn name(&self, national: u16) -> String {
        self.species.get(&national).map(|s| s.name.clone()).unwrap_or_else(|| format!("#{national}"))
    }
    pub fn national_from_ident(&self, s: &str) -> Option<u16> {
        self.by_ident.get(&ident(s)).copied()
    }

    /// The National Dex number of an official Pokémon, by its species name as a game
    /// spells it ("Nidoran♀", "NIDORANfE", "MR_MIME"), or None when no official Pokémon
    /// has that name (a fakemon). Older games fit names in 10 letters, cut ("Fletchindr")
    /// or squeezed ("Flechinder", "Blacefalon"), so a name of 9 letters or more also
    /// matches the one official name it starts, or else the one nearest official name a
    /// letter or two longer and at most two letters off. Every reader matches names here.
    pub fn official(&self, name: &str) -> Option<u16> {
        let key = ident(&name.replace('♀', "f").replace('♂', "m"));
        if key.is_empty() {
            return None;
        }
        if let Some(&n) = self.by_ident.get(&key) {
            return Some(n);
        }
        if key.len() < 9 {
            return None;
        }
        let mut hits = self.species.iter().filter(|(_, s)| ident(&s.name).starts_with(&key)).map(|(&n, _)| n);
        if let (Some(n), None) = (hits.next(), hits.next()) {
            return Some(n);
        }
        let mut near: Vec<(usize, u16)> = self
            .species
            .iter()
            .filter_map(|(&n, s)| {
                let o = ident(&s.name);
                (o.len() > key.len() && o.len() <= key.len() + 2).then(|| (edits(&key, &o), n))
            })
            .filter(|(d, _)| *d <= 2)
            .collect();
        near.sort();
        match near.as_slice() {
            [(d, n), rest @ ..] if rest.first().is_none_or(|(d2, _)| d2 > d) => Some(*n),
            _ => None,
        }
    }

    /// Sanity check for a species from a game that may have fakemon: the name, when the
    /// game gives one, decides (an official name gets its number, any other name gets
    /// none); a bare number has to be a real National Dex number.
    pub fn checked(&self, national: Option<u16>, name: Option<&str>) -> Option<u16> {
        match name.map(str::trim).filter(|n| !n.is_empty()) {
            Some(n) => self.official(n),
            None => national.filter(|n| self.species.contains_key(n)),
        }
    }
    pub fn gen3_national(&self, internal: u16) -> Option<u16> {
        self.gen3.get(&internal).copied()
    }
    pub fn item3(&self, idx: u16) -> Option<String> {
        self.items3.get(&idx).filter(|s| !s.is_empty()).cloned()
    }
    pub fn item4(&self, idx: u16) -> Option<String> {
        self.items4.get(&idx).filter(|s| !s.is_empty()).cloned()
    }
    pub fn move_name(&self, id: u16) -> String {
        self.moves.get(&id).cloned().unwrap_or_else(|| format!("Move #{id}"))
    }
    pub fn move_from_ident(&self, s: &str) -> Option<String> {
        self.moves_by_ident.get(&ident(s)).cloned()
    }
    pub fn item_from_ident(&self, s: &str) -> Option<String> {
        self.items_by_ident.get(&ident(s)).cloned()
    }
    /// Experience at the start of `level` for this species' growth rate.
    pub fn exp_for(&self, national: u16, level: u8) -> u32 {
        let g = self.species.get(&national).map(|s| s.growth).unwrap_or(2).min(6);
        self.exp[g][(level as usize).clamp(1, 100)]
    }
    pub fn level(&self, national: u16, exp: u32) -> u8 {
        let g = self.species.get(&national).map(|s| s.growth).unwrap_or(2).min(6);
        let t = &self.exp[g];
        (1..=100).rev().find(|&l| t[l] <= exp).unwrap_or(1) as u8
    }
}

/// "MR_MIME" / "mrmime" style symbol to something readable when we have no table entry.
pub fn humanize(sym: &str) -> String {
    sym.split(['_', '-'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A form's name and PokéSprite's file suffix for it: ("Alolan", "alola"). None for the
/// usual form and for forms Lantern doesn't name.
pub fn form_name(national: u16, form: u8) -> Option<(&'static str, &'static str)> {
    if form == 0 {
        return None;
    }
    const ALOLAN: [u16; 18] = [19, 20, 26, 27, 28, 37, 38, 50, 51, 52, 53, 74, 75, 76, 88, 89, 103, 105];
    if ALOLAN.contains(&national) && form == 1 {
        return Some(("Alolan", "alola"));
    }
    let pick = |names: &[(&'static str, &'static str)]| names.get(form as usize - 1).copied();
    match national {
        201 => {
            const UNOWN: [&str; 27] = ["b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s", "t", "u", "v", "w", "x", "y", "z", "exclamation", "question"];
            UNOWN.get(form as usize - 1).map(|s| (*s, *s))
        }
        351 => pick(&[("Sunny", "sunny"), ("Rainy", "rainy"), ("Snowy", "snowy")]),
        386 => pick(&[("Attack", "attack"), ("Defense", "defense"), ("Speed", "speed")]),
        412 | 413 => pick(&[("Sandy Cloak", "sandy"), ("Trash Cloak", "trash")]),
        422 | 423 => pick(&[("East Sea", "east")]),
        479 => pick(&[("Heat", "heat"), ("Wash", "wash"), ("Frost", "frost"), ("Fan", "fan"), ("Mow", "mow")]),
        487 => pick(&[("Origin", "origin")]),
        492 => pick(&[("Sky", "sky")]),
        550 => pick(&[("Blue-Striped", "blue-striped")]),
        555 => pick(&[("Zen Mode", "zen")]),
        585 | 586 => pick(&[("Summer", "summer"), ("Autumn", "autumn"), ("Winter", "winter")]),
        641 | 642 | 645 => pick(&[("Therian", "therian")]),
        646 => pick(&[("White", "white"), ("Black", "black")]),
        647 => pick(&[("Resolute", "resolute")]),
        648 => pick(&[("Pirouette", "pirouette")]),
        681 => pick(&[("Blade", "blade")]),
        720 => pick(&[("Unbound", "unbound")]),
        741 => pick(&[("Pom-Pom", "pom-pom"), ("Pa'u", "pau"), ("Sensu", "sensu")]),
        745 => pick(&[("Midnight", "midnight"), ("Dusk", "dusk")]),
        800 => pick(&[("Dusk Mane", "dusk-mane"), ("Dawn Wings", "dawn-wings"), ("Ultra", "ultra")]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::dex;

    #[test]
    fn official_names_and_fakemon() {
        let d = dex();
        assert_eq!(d.official("Pikachu"), Some(25));
        assert_eq!(d.official("NIDORANfE"), Some(29));
        assert_eq!(d.official("Nidoran♂"), Some(32));
        assert_eq!(d.official("MR_MIME"), Some(122));
        assert_eq!(d.official("Farfetch'd"), Some(83));
        assert_eq!(d.official("Flabébé"), Some(669));
        assert_eq!(d.official("Crabominab"), Some(740)); // cut to 10 letters
        assert_eq!(d.official("Pecharunt"), Some(1025));
        assert_eq!(d.official("Orchynx"), None); // a fakemon
        assert_eq!(d.official("Garchompite"), None);
        // A name decides over a number; a bare number has to be real.
        assert_eq!(d.checked(Some(25), Some("Orchynx")), None);
        assert_eq!(d.checked(Some(1), Some("Charmander")), Some(4));
        assert_eq!(d.checked(Some(1200), None), None);
        assert_eq!(d.checked(Some(150), None), Some(150));
        assert_eq!(super::form_name(26, 1), Some(("Alolan", "alola")));
        assert_eq!(super::form_name(479, 2), Some(("Wash", "wash")));
        assert_eq!(super::form_name(25, 0), None);
        assert_eq!(crate::bank::convert::types_form(26, 1), Some((12, 13)));
        assert_eq!(crate::bank::convert::types_form(19, 1), Some((16, 0)));
        assert_eq!(crate::bank::convert::types_form(26, 0), Some((12, 12)));
    }
}

#[cfg(test)]
mod form_live {
    /// Lists the player's Pokémon that have an alternate form (skipped unless --ignored).
    #[test]
    #[ignore]
    fn forms_in_saves() {
        let lib = crate::config::Library::load().unwrap();
        for r in crate::bank::scan(&lib) {
            for m in r.mons.iter().filter(|m| m.form > 0) {
                println!("{}: {} form {} = {:?}", r.title, m.species, m.form, m.national.and_then(|n| super::form_name(n, m.form)));
            }
        }
    }
}

#[cfg(test)]
mod nature_tests {
    use super::nature_effect;

    #[test]
    fn effects() {
        assert_eq!(nature_effect("Adamant"), Some((1, 3))); // +Atk -SpA
        assert_eq!(nature_effect("Modest"), Some((3, 1))); // +SpA -Atk
        assert_eq!(nature_effect("Jolly"), Some((5, 3))); // +Spe -SpA
        assert_eq!(nature_effect("Timid"), Some((5, 1))); // +Spe -Atk
        assert_eq!(nature_effect("Bold"), Some((2, 1))); // +Def -Atk
        assert_eq!(nature_effect("Calm"), Some((4, 1))); // +SpD -Atk
        assert_eq!(nature_effect("Brave"), Some((1, 5))); // +Atk -Spe
        assert_eq!(nature_effect("Hardy"), None);
        assert_eq!(nature_effect("Quirky"), None);
        assert_eq!(nature_effect("nonsense"), None);
    }
}
