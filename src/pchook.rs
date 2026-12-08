//! Lantern's features for PC fan games built on RPG Maker XP + mkxp-z (Pokémon Essentials):
//! speed-up, pausing behind Lantern's menu, soft reset from it, and live map / party / wild Pokémon.
//!
//! mkxp-z runs any "preloadScript" from mkxp.json before the game's own scripts, so
//! Lantern drops `lantern_hook.rb` next to the game and adds it there (mkxp.json is backed
//! up to mkxp.json.lantern-bak first; `lantern --pc-unhook` puts it back). It also turns off
//! mkxp-z's own reset key there, because builds like Rejuvenation's reset on the controller's
//! Guide button, which is Lantern's menu button; Lantern's menu has Soft reset instead. The script wraps
//! Graphics.update and talks to Lantern through two small files in
//! ~/.local/share/lantern/live/: `<game>.cmd` (speed / pause / reset, written by Lantern) and
//! `<game>.state` (map, party, wild Pokémon, written by the game). It does nothing unless
//! Lantern started the game (LANTERN_LIVE is set), and every part of it fails quietly.

use crate::config::{data_dir, expand, write_atomic, Game};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// Soft resets asked for since the game started; the hook resets when this changes.
static RESETS: AtomicU32 = AtomicU32::new(0);

pub const HOOK_RB: &str = r#"# Added by Lantern: speed-up, pause and live map / party / wild Pokemon for Lantern's menu.
# It only runs when Lantern starts the game. Remove it with `lantern --pc-unhook`.
module LanternHook
  @dir = (ENV['LANTERN_LIVE'] || '').to_s
  @speed = 1
  @paused = false
  @resets = nil
  @reset = false
  @n = 0
  @menu = 0
  @last = nil
  @enc = nil
  ENCNAMES = %w[Land Cave Water RockSmash OldRod GoodRod SuperRod HeadbuttLow HeadbuttHigh LandMorning LandDay LandNight BugContest]
  class << self
    def active?; !@dir.empty?; end
    def path(ext); @dir + ext; end

    def read_cmd
      f = path('.cmd')
      return unless File.exist?(f)
      File.read(f).each_line do |l|
        k, v = l.strip.split(' ', 2)
        case k
        when 'speed' then @speed = [[v.to_i, 1].max, 16].min
        when 'pause' then @paused = (v == '1')
        when 'reset'
          @reset = true if @resets && v.to_i != @resets
          @resets = v.to_i
        end
      end
    rescue StandardError
    end

    def sp_name(s)
      s = s[0] if s.is_a?(Array)
      (GameData::Species.get(s).name rescue nil) || (getMonName(s) rescue nil) || ($cache.pkmn[s].name rescue nil) ||
        (PBSpecies.getName(s) rescue nil) || (s.is_a?(Symbol) ? s.to_s.capitalize : s.to_s)
    end

    def type_name(i)
      ((EncounterTypes::EncTypeOrder[i] rescue nil) || ENCNAMES[i] || i).to_s
    end

    def party
      t = (defined?($player) && $player) || (defined?($Trainer) && $Trainer)
      return [] unless t && t.respond_to?(:party)
      t.party.compact.map do |pk|
        egg = (pk.egg? rescue false)
        name = egg ? 'Egg' : ((pk.speciesName rescue nil) || sp_name(pk.species))
        [name, (pk.level rescue 0), (pk.hp rescue 0), (pk.totalhp rescue 0), ((pk.shiny? rescue false) ? 1 : 0)].join("\t")
      end
    rescue StandardError
      []
    end

    def encounters(map_id)
      out = []
      if defined?(GameData::Encounter)
        ver = ($PokemonGlobal.encounter_version rescue 0) || 0
        e = (GameData::Encounter.get(map_id, ver) rescue nil) || (GameData::Encounter.get(map_id, 0) rescue nil)
        if e && e.respond_to?(:types)
          e.types.each do |type, slots|
            total = slots.inject(0) { |a, s| a + s[0].to_i }
            slots.each { |s| out << [type.to_s, sp_name(s[1]), s[2], s[3], total > 0 ? (s[0].to_i * 100.0 / total).round : s[0]].join("\t") }
          end
        end
      elsif defined?($PokemonEncounters) && $PokemonEncounters
        ($PokemonEncounters.setup(map_id) rescue nil)
        types = $PokemonEncounters.instance_variable_get(:@enctypes) || []
        chances = (EncounterTypes::EnctypeChances rescue [])
        types.each_with_index do |slots, i|
          if slots.is_a?(Hash)
            # Reborn / Rejuvenation: {species => [[weight, min, max], ...]}
            rows = []
            slots.each { |key, list| (list || []).each { |y| rows << [key, y[1], y[2], y[0].to_i] if y.is_a?(Array) } }
            total = rows.inject(0) { |a, r| a + r[3] }
            rows.each { |k, lo, hi, w| out << [type_name(i), sp_name(k), lo, hi, total > 0 ? (w * 100.0 / total).round : w].join("\t") }
          elsif slots.is_a?(Array)
            slots.each_with_index do |s, j|
              next unless s.is_a?(Array)
              out << [type_name(i), sp_name(s[0]), s[1], s[2], ((chances[i] || [])[j] rescue 0)].join("\t")
            end
          end
        end
      end
      out
    rescue StandardError
      out
    end

    def write_state
      lines = ["speed\t#{@speed}", "menu\t#{@menu}", "frames\t#{(Graphics.frame_count rescue 0)}"]
      if defined?($game_map) && $game_map && ($game_map.map_id rescue 0) > 0
        id = ($game_map.map_id rescue 0)
        name = ($game_map.name rescue nil) || (pbGetMapNameFromId(id) rescue '')
        lines << "map\t#{id}\t#{name}"
        party.each { |p| lines << "party\t#{p}" }
        @enc = [id, encounters(id)] unless @enc && @enc[0] == id
        @enc[1].each { |e| lines << "enc\t#{e}" }
      end
      text = lines.join("\n") + "\n"
      return if text == @last
      tmp = path('.state.tmp')
      File.open(tmp, 'wb') { |f| f.write(text) }
      begin
        File.rename(tmp, path('.state'))
      rescue StandardError
        File.open(path('.state'), 'wb') { |f| f.write(text) }
      end
      @last = text
    rescue StandardError
    end

    def menu_key?
      Input.respond_to?(:triggerex?) && Input.triggerex?(:F10)
    rescue StandardError
      false
    end

    def tick
      @n += 1
      read_cmd if @n % 10 == 0
      if menu_key?
        @menu += 1
        @last = nil
        write_state
      end
      write_state if @n % 30 == 0
      if @paused
        fc = (Graphics.frame_count rescue nil)
        while @paused
          yield
          @n += 1
          read_cmd if @n % 5 == 0
        end
        (Graphics.frame_count = fc) rescue nil if fc
      end
      if @reset && defined?(Reset)
        @reset = false
        raise Reset
      end
      if @speed > 1 && @n % @speed != 0
        (Graphics.frame_count += 1) rescue nil
        return
      end
      yield
    end
  end
end

# Test hook (LANTERN_TEST_PRESS set): the confirm button reads as pressed every few seconds.
if LanternHook.active? && ENV['LANTERN_TEST_PRESS']
  module LanternHook
    def self.test_press?; @n > 300 && @n < 2400 && @n % 150 == 0; end
  end
  module Input
    class << self
      alias_method :lantern_trigger, :trigger?
      def trigger?(k)
        return true if k == Input::C && LanternHook.test_press?
        lantern_trigger(k)
      end
    end
  end
end

if LanternHook.active?
  module Graphics
    class << self
      alias_method :lantern_update, :update
      def update
        LanternHook.tick { lantern_update }
      end
    end
  end
end
"#;

const BACKUP: &str = "mkxp.json.lantern-bak";
/// Turns off mkxp-z's reset key (F12, and Guide in some builds).
const NO_RESET: &str = "\"enableReset\": false,";

fn is_active(l: &str) -> bool {
    !l.trim_start().starts_with("//")
}

fn active_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().filter(|l| is_active(l))
}

/// Adds a line at the top of mkxp.json's settings block.
fn insert_setting(text: &str, line: &str) -> Result<String, String> {
    let at = text.find('{').ok_or("mkxp.json has no settings block")?;
    Ok(format!("{}\n    {line}{}", &text[..=at], &text[at + 1..]))
}

fn game_dir(g: &Game) -> Option<PathBuf> {
    expand(&g.path).parent().map(Path::to_path_buf)
}

/// RPG Maker XP's own player ("RGSS Player", under 1 MB): it runs the game's scripts as
/// they are and reads no mkxp.json, so the hook can't load in it.
pub fn is_rgss_player(exe: &Path) -> bool {
    std::fs::metadata(exe).is_ok_and(|m| m.len() < 1 << 20) && std::fs::read(exe).is_ok_and(|b| b.windows(11).any(|w| w == b"RGSS Player"))
}

/// The program to start a PC game with. Essentials games often ship RPG Maker XP's
/// player next to an mkxp-z build (GameOld.exe / Game_Vanilla.exe beside Game.exe, the
/// latter even on Ruby 1.8): when the library points at the player, the mkxp-z build in
/// the same folder runs instead, so the hook loads.
pub fn launch_exe(g: &Game) -> PathBuf {
    let exe = expand(&g.path);
    let Some(dir) = exe.parent().filter(|d| d.join("mkxp.json").exists()) else { return exe };
    if !is_rgss_player(&exe) {
        return exe;
    }
    let mut others: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| *p != exe && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) && !is_rgss_player(p))
        .collect();
    others.sort();
    others.into_iter().find(|p| std::fs::read(p).is_ok_and(|b| b.windows(9).any(|w| w == b"mkxp.json"))).unwrap_or(exe)
}

/// Can Lantern hook this game (it runs on mkxp-z: an mkxp.json, and not RPG Maker XP's
/// own player)?
pub fn supported(g: &Game) -> bool {
    matches!(g.system.as_str(), "wine" | "native") && game_dir(g).is_some_and(|d| d.join("mkxp.json").exists()) && !is_rgss_player(&launch_exe(g))
}

fn safe(s: &str) -> String {
    s.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect()
}

/// Where the game and Lantern exchange files (without extension).
pub fn live_base(g: &Game) -> PathBuf {
    data_dir().join("live").join(safe(&g.title))
}

/// mkxp.json with Lantern's hook added and mkxp-z's reset key off.
fn hooked_json(text: &str) -> Result<String, String> {
    let mut new = text.to_string();
    if !new.contains("lantern_hook.rb") {
        // Another active preloadScript line: don't fight the game's own setup.
        if active_lines(&new).any(|l| l.contains("\"preloadScript\"")) {
            return Err("this game already uses its own preload script, so Lantern left it alone".into());
        }
        new = insert_setting(&new, "\"preloadScript\": [\"lantern_hook.rb\"],")?;
    }
    if !new.contains(NO_RESET) {
        // The game's own setting would win over ours, so comment it out.
        new = new.lines().map(|l| if is_active(l) && l.contains("\"enableReset\"") { format!("//{l}") } else { l.to_string() }).collect::<Vec<_>>().join("\n");
        new = insert_setting(&new, NO_RESET)?;
    }
    Ok(new)
}

/// Puts the hook in place (idempotent). Returns the value for LANTERN_LIVE.
pub fn install(g: &Game) -> Result<String, String> {
    let dir = game_dir(g).ok_or("no game folder")?;
    let json = dir.join("mkxp.json");
    let text = std::fs::read_to_string(&json).map_err(|e| format!("mkxp.json: {e}"))?;
    let rb = dir.join("lantern_hook.rb");
    if std::fs::read_to_string(&rb).ok().as_deref() != Some(HOOK_RB) {
        write_atomic(&rb, HOOK_RB.as_bytes()).map_err(|e| format!("couldn't add lantern_hook.rb: {e}"))?;
    }
    let new = hooked_json(&text)?;
    if new != text {
        if !dir.join(BACKUP).exists() {
            write_atomic(&dir.join(BACKUP), text.as_bytes()).map_err(|e| e.to_string())?;
        }
        write_atomic(&json, new.as_bytes()).map_err(|e| e.to_string())?;
    }
    let base = live_base(g);
    std::fs::create_dir_all(base.parent().unwrap()).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(base.with_extension("state"));
    RESETS.store(0, Ordering::Relaxed);
    send(g, 1, false);
    let s = base.to_string_lossy().into_owned();
    // Wine sees the Linux file system as drive Z:.
    Ok(if g.system == "wine" { format!("Z:{s}") } else { s })
}

/// Puts every hooked game back the way it was.
pub fn uninstall_all(games: &[Game]) -> Vec<String> {
    let mut done = Vec::new();
    for g in games {
        let Some(dir) = game_dir(g) else { continue };
        let bak = dir.join(BACKUP);
        if bak.exists() {
            if std::fs::copy(&bak, dir.join("mkxp.json")).is_ok() {
                let _ = std::fs::remove_file(&bak);
                let _ = std::fs::remove_file(dir.join("lantern_hook.rb"));
                done.push(g.title.clone());
            }
        }
    }
    done
}

#[derive(Default, Clone)]
pub struct LiveState {
    pub map: String,
    pub speed: u32,
    pub menu: u32,
    pub frames: u64,
    /// The game is on a map (not the title screen).
    pub in_game: bool,
    /// (name, level, hp, max hp, shiny)
    pub party: Vec<(String, u32, u32, u32, bool)>,
    /// (method, species, min, max, chance %)
    pub encs: Vec<(String, String, u32, u32, u32)>,
}

pub fn read_state(g: &Game) -> Option<LiveState> {
    let text = std::fs::read_to_string(live_base(g).with_extension("state")).ok()?;
    let mut s = LiveState::default();
    for l in text.lines() {
        let f: Vec<&str> = l.split('\t').collect();
        let n = |i: usize| f.get(i).and_then(|v| v.parse().ok()).unwrap_or(0);
        match f.first().copied() {
            Some("map") => {
                s.map = f.get(2).unwrap_or(&"").to_string();
                s.in_game = true;
            }
            Some("frames") => s.frames = f.get(1).and_then(|v| v.parse().ok()).unwrap_or(0),
            Some("speed") => s.speed = n(1),
            Some("menu") => s.menu = n(1),
            Some("party") => s.party.push((f.get(1).unwrap_or(&"?").to_string(), n(2), n(3), n(4), n(5) == 1)),
            Some("enc") => s.encs.push((f.get(1).unwrap_or(&"").to_string(), f.get(2).unwrap_or(&"?").to_string(), n(3), n(4), n(5))),
            _ => {}
        }
    }
    Some(s)
}

pub fn send(g: &Game, speed: u32, paused: bool) {
    let resets = RESETS.load(Ordering::Relaxed);
    let _ = write_atomic(&live_base(g).with_extension("cmd"), format!("speed {speed}\npause {}\nreset {resets}\n", paused as u8).as_bytes());
}

/// Resumes the game with a soft reset (back to its title screen).
pub fn soft_reset(g: &Game, speed: u32) {
    RESETS.fetch_add(1, Ordering::Relaxed);
    send(g, speed, false);
}

/// "Land" / :LandMorning / "OldRod" -> words for the menu.
pub fn method_words(m: &str) -> String {
    let m = m.trim_start_matches(':');
    match m {
        "Land" => "Grass".into(),
        "Cave" => "Cave".into(),
        "Water" => "Surfing".into(),
        "RockSmash" => "Rock Smash".into(),
        "OldRod" => "Old Rod".into(),
        "GoodRod" => "Good Rod".into(),
        "SuperRod" => "Super Rod".into(),
        "HeadbuttLow" | "HeadbuttHigh" => "Headbutt".into(),
        "LandMorning" => "Grass (morning)".into(),
        "LandDay" => "Grass (day)".into(),
        "LandNight" => "Grass (night)".into(),
        "BugContest" => "Bug Contest".into(),
        other => {
            let mut out = String::new();
            for (i, c) in other.chars().enumerate() {
                if i > 0 && c.is_uppercase() {
                    out.push(' ');
                }
                out.push(c);
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hooked_json_adds_hook_and_turns_reset_off_once() {
        let orig = "{\n  \"rgssVersion\": 1,\n  \"enableReset\": true,\n  // \"preloadScript\": [],\n}\n";
        let once = hooked_json(orig).unwrap();
        assert!(once.contains("\"preloadScript\": [\"lantern_hook.rb\"],"));
        assert!(once.contains(NO_RESET));
        assert!(once.contains("//  \"enableReset\": true,"));
        assert_eq!(hooked_json(&once).unwrap(), once);
        assert!(hooked_json("{\n \"preloadScript\": [\"x.rb\"],\n}").is_err());
    }
}

#[cfg(test)]
mod launch_tests {
    use super::*;

    #[test]
    fn rgss_player_gives_way_to_the_mkxp_build_beside_it() {
        let d = std::env::temp_dir().join(format!("lantern-pchook-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("GameOld.exe"), b"MZ...RGSS Player...").unwrap();
        std::fs::write(d.join("Game.exe"), b"MZ...reads mkxp.json...").unwrap();
        std::fs::write(d.join("Setup.exe"), b"MZ...").unwrap();
        let g = |exe: &str| Game { system: "wine".into(), path: d.join(exe).to_string_lossy().into_owned(), ..Default::default() };
        // No mkxp.json: the game is left as it is.
        assert_eq!(launch_exe(&g("GameOld.exe")), d.join("GameOld.exe"));
        assert!(!supported(&g("GameOld.exe")));
        std::fs::write(d.join("mkxp.json"), b"{}").unwrap();
        assert!(is_rgss_player(&d.join("GameOld.exe")) && !is_rgss_player(&d.join("Game.exe")));
        assert_eq!(launch_exe(&g("GameOld.exe")), d.join("Game.exe"));
        assert_eq!(launch_exe(&g("Game.exe")), d.join("Game.exe"));
        assert!(supported(&g("GameOld.exe")));
        // Only the player: nothing to switch to, so no hook.
        std::fs::remove_file(d.join("Game.exe")).unwrap();
        assert_eq!(launch_exe(&g("GameOld.exe")), d.join("GameOld.exe"));
        assert!(!supported(&g("GameOld.exe")));
        let _ = std::fs::remove_dir_all(&d);
    }
}
