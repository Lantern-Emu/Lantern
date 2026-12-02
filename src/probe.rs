//! `lantern --probe CORE ROM STATE OUTDIR SCRIPT`: runs a game headless from a save
//! state (or a battery save, .srm / .sav; `-` for neither), pressing buttons from a script, and writes screenshots, RAM dumps and what
//! the route tracker and battle reader see. A developer tool for finding and checking
//! memory addresses.
//!
//! SCRIPT is a list of steps separated by commas:
//!   `wait N`            run N frames with no buttons
//!   `hold BTN[+BTN] N`  hold buttons (a b start select up down left right l r x y) for N frames
//!   `tap BTN`           press for 6 frames, then let go for 20
//!   `walk N`            step left and right (in grass) for up to N frames, stopping when a battle starts
//!   `shot NAME`         write OUTDIR/NAME.png
//!   `dump NAME`         write OUTDIR/NAME.ram (GBA: EWRAM + IWRAM; DS: main RAM)
//!   `read`              print the tracker's place / party and the battle reader's view
//!   `state NAME`        write OUTDIR/NAME.state

use crate::retro::{self, Core};
use std::path::{Path, PathBuf};

fn btn(name: &str) -> u16 {
    let id = match name {
        "b" => 0,
        "y" => 1,
        "select" => 2,
        "start" => 3,
        "up" => 4,
        "down" => 5,
        "left" => 6,
        "right" => 7,
        "a" => 8,
        "x" => 9,
        "l" => 10,
        "r" => 11,
        _ => return 0,
    };
    1 << id
}

fn frames(core: &mut Core, buttons: u16, n: usize) {
    retro::with_host(|h| h.buttons = buttons);
    for _ in 0..n {
        core.run();
    }
    retro::with_host(|h| h.buttons = 0);
}

fn shot(path: &Path) -> Result<(), String> {
    let (data, w, h, is32) = retro::with_host(|h| (h.frame.clone(), h.frame_w, h.frame_h, h.frame_32bit)).ok_or("no core")?;
    let mut img = image::RgbImage::new(w, h);
    for (i, p) in img.pixels_mut().enumerate() {
        *p = if is32 {
            let v = u32::from_le_bytes([data[i * 4], data[i * 4 + 1], data[i * 4 + 2], data[i * 4 + 3]]);
            image::Rgb([(v >> 16) as u8, (v >> 8) as u8, v as u8])
        } else {
            let v = u16::from_le_bytes([data[i * 2], data[i * 2 + 1]]);
            let (r, g, b) = ((v >> 11) & 31, (v >> 5) & 63, v & 31);
            image::Rgb([(r << 3 | r >> 2) as u8, (g << 2 | g >> 4) as u8, (b << 3 | b >> 2) as u8])
        };
    }
    img.save(path).map_err(|e| e.to_string())
}

pub fn run(args: &[String]) -> Result<(), String> {
    let [core_path, rom, state, out, script] = args else {
        return Err("usage: lantern --probe CORE ROM STATE OUTDIR SCRIPT".into());
    };
    let out = PathBuf::from(out);
    std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
    let scratch = out.join("save");
    std::fs::create_dir_all(&scratch).map_err(|e| e.to_string())?;
    let mut core = Core::load(Path::new(core_path), Path::new(rom), &crate::config::system_files_dir(), &scratch, Default::default())?;
    if state.ends_with(".srm") || state.ends_with(".sav") {
        // A battery save: into the core's save memory before the game starts.
        let data = std::fs::read(state).map_err(|e| format!("{state}: {e}"))?;
        let dst = core.sram().ok_or("this core has no save memory")?;
        let n = data.len().min(dst.len());
        dst[..n].copy_from_slice(&data[..n]);
    } else if state != "-" {
        frames(&mut core, 0, 2);
        let data = std::fs::read(state).map_err(|e| format!("{state}: {e}"))?;
        if !core.load_state(&data) {
            return Err("the core refused the state".into());
        }
    }
    let game = crate::config::Game {
        title: String::new(),
        system: if rom.ends_with(".gba") { "gba".into() } else { "nds".into() },
        path: rom.clone(),
        ..Default::default()
    };
    let mut tracker = crate::routes::Tracker::new(&game);
    let mut reader = crate::battle::Reader::new(&game, tracker.version);
    let gba = game.system == "gba";
    let mut t = 0usize;
    for step in script.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let w: Vec<&str> = step.split_whitespace().collect();
        let num = |k: usize| w.get(k).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
        match w[0] {
            "wait" => frames(&mut core, 0, num(1)),
            "hold" => frames(&mut core, w.get(1).unwrap_or(&"").split('+').map(btn).fold(0, |a, b| a | b), num(2)),
            "tap" => {
                frames(&mut core, btn(w.get(1).unwrap_or(&"")), 6);
                frames(&mut core, 0, 20);
            }
            "walk" => {
                let n = num(1);
                let mut k = 0;
                while k < n {
                    let dir = if (k / 16) % 2 == 0 { "left" } else { "right" };
                    frames(&mut core, btn(dir), 16);
                    k += 16;
                    if reader.read(&mut core, &tracker.party).is_some() {
                        println!("battle after {k} frames");
                        break;
                    }
                }
            }
            "shot" => shot(&out.join(format!("{}.png", w.get(1).unwrap_or(&"shot"))))?,
            "dump" => {
                let mut buf = Vec::new();
                let regions: &[(u32, usize)] = if gba { &[(0x0200_0000, 0x40000), (0x0300_0000, 0x8000)] } else { &[(0x0200_0000, 0x40_0000)] };
                for (a, n) in regions {
                    let mut b = vec![0u8; *n];
                    if !core.read_mem(*a, &mut b) {
                        println!("can't read {a:#x}");
                    }
                    buf.extend(b);
                }
                std::fs::write(out.join(format!("{}.ram", w.get(1).unwrap_or(&"ram"))), buf).map_err(|e| e.to_string())?;
            }
            "state" => {
                let s = core.save_state().ok_or("no state")?;
                std::fs::write(out.join(format!("{}.state", w.get(1).unwrap_or(&"probe"))), s).map_err(|e| e.to_string())?;
            }
            "read" => {
                // The tracker re-reads at most every 400 ms of wall time.
                std::thread::sleep(std::time::Duration::from_millis(410));
                tracker.poll(&mut core);
                println!("[{t}] place {:?}", tracker.place);
                for m in &tracker.party {
                    println!("  party {} Lv{} {}/{} pid {:08x}", tracker.species_label(m.species), m.level, m.hp, m.max_hp, m.pid);
                }
                match reader.read(&mut core, &tracker.party) {
                    Some(b) => {
                        println!("  battle: wild {}", b.wild);
                        for (who, f) in [("mine", &b.mine), ("out ", &b.foe)] {
                            if let Some(f) = f {
                                println!("  {who} {} Lv{} {}/{} types {:?} moves {:?}", tracker.species_label(f.species), f.level, f.hp, f.max_hp, f.types, f.moves);
                            }
                        }
                        for m in &b.foes {
                            println!("  foe {} Lv{} {}/{} pid {:08x}", tracker.species_label(m.species), m.level, m.hp, m.max_hp, m.pid);
                        }
                    }
                    None => println!("  no battle"),
                }
            }
            other => return Err(format!("unknown step {other}")),
        }
        t += 1;
    }
    Ok(())
}
