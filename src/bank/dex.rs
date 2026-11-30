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

pub const NATURES: [&str; 25] = [
    "Hardy", "Lonely", "Brave", "Adamant", "Naughty", "Bold", "Docile", "Relaxed", "Impish", "Lax",
    "Timid", "Hasty", "Serious", "Jolly", "Naive", "Modest", "Mild", "Quiet", "Bashful", "Rash",
    "Calm", "Gentle", "Sassy", "Careful", "Quirky",
];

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
    /// has that name (a fakemon). Gen 3 ROMs cut names to 10 letters, so a name that
    /// long also matches the one official name it starts.
    pub fn official(&self, name: &str) -> Option<u16> {
        let key = ident(&name.replace('♀', "f").replace('♂', "m"));
        if key.is_empty() {
            return None;
        }
        if let Some(&n) = self.by_ident.get(&key) {
            return Some(n);
        }
        if key.len() >= 9 {
            let mut hits = self.species.iter().filter(|(_, s)| ident(&s.name).starts_with(&key)).map(|(&n, _)| n);
            if let (Some(n), None) = (hits.next(), hits.next()) {
                return Some(n);
            }
        }
        None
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
    }
}
