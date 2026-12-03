//! The move info card: a move's type, category, power, accuracy, PP, priority, what it
//! does and the game's own description. Opened from the Pokédex's move list and the
//! Bank's Pokémon (A or a click on a move); B, A or a click outside closes it.
//!
//! Data: data/move_details.tsv (tools/gen_moves.py: PokeAPI's data, ripped from the
//! official games), as it was in the game's generation. A game's own numbers, read from
//! its ROM (dexdata.rs), win where Lantern has them, so ROM hacks show their changes.

use crate::bank_ui::{type_badge, TYPES};
use crate::gfx::{Align, Gfx, Hit};
use sdl2::keyboard::Keycode;
use sdl2::pixels::Color;
use std::collections::HashMap;
use std::sync::OnceLock;

/// Hit-list id for the card itself (a click on it does nothing).
pub const CARD: u8 = 21;

#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub name: String,
    /// 0 Normal … 17 Fairy, 18 ???.
    pub ty: u8,
    /// 0: none or varies.
    pub power: u16,
    pub pp: u8,
    /// 0: never misses (or a status move with no check).
    pub acc: u8,
    pub priority: i8,
    /// b'p' physical, b's' special, b'-' status.
    pub class: u8,
    pub effect: String,
    pub text: String,
    /// The numbers are this game's own (read from its ROM).
    pub from_rom: Option<String>,
}

struct Row {
    gen: u8,
    ty: u8,
    power: u16,
    pp: u8,
    acc: u8,
    priority: i8,
    class: u8,
    effect: String,
    text: String,
}

fn table() -> &'static (HashMap<u16, Vec<Row>>, HashMap<String, u16>) {
    static T: OnceLock<(HashMap<u16, Vec<Row>>, HashMap<String, u16>)> = OnceLock::new();
    T.get_or_init(|| {
        let mut rows: HashMap<u16, Vec<Row>> = HashMap::new();
        for l in include_str!("../data/move_details.tsv").lines() {
            let c: Vec<&str> = l.split('\t').collect();
            if c.len() < 10 {
                continue;
            }
            let Ok(id) = c[0].parse::<u16>() else { continue };
            rows.entry(id).or_default().push(Row {
                gen: c[1].parse().unwrap_or(9),
                ty: c[2].parse().unwrap_or(0),
                power: c[3].parse().unwrap_or(0),
                pp: c[4].parse().unwrap_or(0),
                acc: c[5].parse().unwrap_or(0),
                priority: c[6].parse().unwrap_or(0),
                class: c[7].bytes().next().unwrap_or(b'-'),
                effect: c[8].to_string(),
                text: c[9].to_string(),
            });
        }
        let mut ids = HashMap::new();
        for l in include_str!("../data/moves.tsv").lines() {
            let c: Vec<&str> = l.split('\t').collect();
            if let (Some(Ok(id)), Some(name)) = (c.first().map(|s| s.parse::<u16>()), c.get(1)) {
                ids.insert(crate::bank::dex::ident(name), id);
            }
        }
        // Older spellings (Gen 3–5 games' own names).
        for (old, new) in [("faintattack", "feintattack"), ("hijumpkick", "highjumpkick"), ("smellingsalt", "smellingsalts"), ("vicegrip", "visegrip")] {
            if let Some(&id) = ids.get(new) {
                ids.insert(old.to_string(), id);
            }
        }
        (rows, ids)
    })
}

/// The move's id, from its name in any spelling ("THUNDERBOLT", "Thunder-bolt").
pub fn id_of(name: &str) -> Option<u16> {
    table().1.get(&crate::bank::dex::ident(name)).copied()
}

/// What `name` was in generation `gen` (0 or unknown: today's games).
pub fn find(name: &str, gen: u8) -> Option<Info> {
    let id = id_of(name)?;
    let rows = table().0.get(&id)?;
    let gen = if gen == 0 { 99 } else { gen };
    let r = rows.iter().rev().find(|r| r.gen <= gen).or_else(|| rows.first())?;
    let real = crate::bank::dex::dex().move_name(id);
    Some(Info {
        name: if real.starts_with("Move #") { name.to_string() } else { real },
        ty: r.ty,
        power: r.power,
        pp: r.pp,
        acc: r.acc,
        priority: r.priority,
        class: r.class,
        effect: r.effect.clone(),
        text: r.text.clone(),
        from_rom: None,
    })
}

/// The card for `name` in game `title` (generation `gen`): the official data, with the
/// game's own numbers from its ROM over it where Lantern read them. None when Lantern
/// knows nothing of the move.
pub fn for_game(name: &str, title: &str, gen: u8) -> Option<Info> {
    let rom = crate::dexdata::games().into_iter().find(|g| g.title == title).and_then(|g| {
        let want = crate::bank::dex::ident(name);
        g.moves.iter().find(|(n, _)| crate::bank::dex::ident(n) == want).map(|(_, m)| m.clone())
    });
    let mut info = find(name, gen);
    if let Some(m) = rom {
        let i = info.get_or_insert_with(|| Info {
            name: name.to_string(),
            ty: 0,
            power: 0,
            pp: 0,
            acc: 0,
            priority: 0,
            class: b'-',
            effect: String::new(),
            text: String::new(),
            from_rom: None,
        });
        if let Some(t) = m.ty {
            i.ty = t.min(18);
        }
        i.power = if m.power > 1 { m.power as u16 } else { 0 };
        i.acc = if m.acc <= 100 { m.acc } else { 0 };
        if m.pp > 0 {
            i.pp = m.pp;
        }
        if let Some(c) = m.cat {
            i.class = match c {
                0 => b'p',
                1 => b's',
                _ => b'-',
            };
        } else if gen == 3 && i.class != b'-' {
            // Gen 3: physical or special by the move's type.
            i.class = if i.ty <= 8 { b'p' } else { b's' };
        }
        i.from_rom = Some(title.replace("Pokémon ", ""));
    }
    info
}

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    Color::RGBA(r, g, b, a)
}

/// Draws the card over the screen. `game`: the game it's for ("Platinum"), shown with
/// its description.
pub fn draw(gfx: &mut Gfx, info: &Info, game: Option<&str>, xbox: bool) {
    let th = crate::settings::theme();
    let white = rgba(255, 255, 255, 255);
    let dim = rgba(255, 255, 255, 130);
    let lw = gfx.lw();
    gfx.fill_screen(rgba(5, 6, 10, 170));
    // A click outside closes it (as B); on it, nothing.
    gfx.hit(0.0, 0.0, lw, 1080.0, Hit::Key(Keycode::Backspace));
    let w = 760.0f32.min(lw - 160.0);
    let x = (lw - w) / 2.0;
    let pad = 36.0;
    let tw = w - 2.0 * pad;
    let effect = crate::wrap(gfx, &info.effect, 19.0, tw);
    let text = crate::wrap(gfx, &info.text, 19.0, tw);
    let h = 210.0 + if effect.is_empty() { 0.0 } else { 34.0 + effect.len() as f32 * 26.0 } + if text.is_empty() { 0.0 } else { 34.0 + text.len() as f32 * 26.0 } + 70.0;
    let y = ((1080.0 - h) / 2.0).max(40.0);
    crate::rounded_rect(gfx, x, y, w, h, 22.0, th.panel);
    gfx.hit(x, y, w, h, Hit::Item(CARD, 0));

    // Name and type.
    gfx.text(&info.name, 34.0, true, x + pad, y + 26.0, white, Align::Left);
    if (info.ty as usize) < TYPES.len() {
        type_badge(gfx, info.ty as usize, x + w - pad - 132.0, y + 32.0);
    } else {
        gfx.pill(x + w - pad - 132.0, y + 32.0, 132.0, 32.0, rgba(90, 160, 140, 255));
        gfx.text("???", 16.0, true, x + w - pad - 66.0, y + 39.0, white, Align::Center);
    }

    // The numbers, in boxes.
    let class = match info.class {
        b'p' => "Physical",
        b's' => "Special",
        _ => "Status",
    };
    let dash = "—".to_string();
    let mut boxes: Vec<(&str, String)> = vec![
        ("CATEGORY", class.to_string()),
        ("POWER", if info.power > 1 { info.power.to_string() } else { dash.clone() }),
        ("ACCURACY", if info.acc > 0 && info.acc <= 100 { format!("{}%", info.acc) } else { dash.clone() }),
        ("PP", if info.pp > 0 { info.pp.to_string() } else { dash.clone() }),
    ];
    if info.priority != 0 {
        boxes.push(("PRIORITY", format!("{:+}", info.priority)));
    }
    let by = y + 90.0;
    let gap = 10.0;
    let bw = (tw - gap * (boxes.len() - 1) as f32) / boxes.len() as f32;
    for (i, (k, v)) in boxes.iter().enumerate() {
        let bx = x + pad + i as f32 * (bw + gap);
        gfx.rounded(bx, by, bw, 72.0, 12.0, crate::settings::with_alpha(white, 18));
        gfx.text(k, 12.0, true, bx + bw / 2.0, by + 10.0, dim, Align::Center);
        gfx.text(v, 24.0, true, bx + bw / 2.0, by + 32.0, white, Align::Center);
    }
    let mut yy = by + 100.0;
    if !effect.is_empty() {
        gfx.text("WHAT IT DOES", 13.0, true, x + pad, yy, dim, Align::Left);
        yy += 24.0;
        for l in &effect {
            gfx.text(l, 19.0, false, x + pad, yy, rgba(255, 255, 255, 225), Align::Left);
            yy += 26.0;
        }
        yy += 10.0;
    }
    if !text.is_empty() {
        let head = match game {
            Some(g) => format!("IN {}", g.to_uppercase()),
            None => "IN THE GAMES".into(),
        };
        gfx.text(&head, 13.0, true, x + pad, yy, dim, Align::Left);
        yy += 24.0;
        for l in &text {
            gfx.text(l, 19.0, false, x + pad, yy, rgba(255, 255, 255, 200), Align::Left);
            yy += 26.0;
        }
    }
    let note = match &info.from_rom {
        Some(g) => format!("Numbers read from {g}"),
        None => "From the official games".into(),
    };
    gfx.text(&note, 14.0, false, x + pad, y + h - 44.0, rgba(255, 255, 255, 90), Align::Left);
    let cw = crate::button_chip_width(gfx, "B", "Close", 16.0, xbox);
    crate::button_chip(gfx, "B", "Close", x + w - pad - cw, y + h - 50.0, 16.0, xbox, Some(Hit::Key(Keycode::Backspace)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn by_generation() {
        // Tackle: 35 power, 95% until Gen 5, 50 / 100% then, 40 today.
        let t = find("TACKLE", 3).unwrap();
        assert_eq!((t.power, t.acc, t.class), (35, 95, b'p'));
        assert_eq!(find("Tackle", 5).unwrap().power, 50);
        assert_eq!(find("Tackle", 0).unwrap().power, 40);
        // Gen 3: Fire moves are special; Gen 4 on, Fire Punch is physical.
        assert_eq!(find("Fire Punch", 3).unwrap().class, b's');
        assert_eq!(find("Fire Punch", 4).unwrap().class, b'p');
        assert_eq!(find("FAINT ATTACK", 3).unwrap().name, "Feint Attack");
        assert!(!find("Thunderbolt", 4).unwrap().text.is_empty());
    }
}
