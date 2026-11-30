//! Lantern's features for PC fan games built on RPG Maker XP + mkxp-z (Pokémon Essentials):
//! speed-up, pausing behind Lantern's menu, and live map / party / wild Pokémon.
//!
//! mkxp-z runs any "preloadScript" from mkxp.json before the game's own scripts, so
//! Lantern drops `lantern_hook.rb` next to the game and adds it there (mkxp.json is backed
//! up to mkxp.json.lantern-bak first; `lantern --pc-unhook` puts it back). The script wraps
//! Graphics.update and talks to Lantern through two small files in
//! ~/.local/share/lantern/live/: `<game>.cmd` (speed / pause, written by Lantern) and
//! `<game>.state` (map, party, wild Pokémon, written by the game). It does nothing unless
//! Lantern started the game (LANTERN_LIVE is set), and every part of it fails quietly.

use crate::config::{data_dir, expand, write_atomic, Game};
use std::path::{Path, PathBuf};

pub const HOOK_RB: &str = r#"# Added by Lantern: speed-up, pause and live map / party / wild Pokemon for Lantern's menu.
# It only runs when Lantern starts the game. Remove it with `lantern --pc-unhook`.
module LanternHook
  @dir = (ENV['LANTERN_LIVE'] || '').to_s
  @speed = 1
  @paused = false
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

fn game_dir(g: &Game) -> Option<PathBuf> {
    expand(&g.path).parent().map(Path::to_path_buf)
}

/// Can Lantern hook this game (an mkxp-z game: it has an mkxp.json)?
pub fn supported(g: &Game) -> bool {
    matches!(g.system.as_str(), "wine" | "native") && game_dir(g).map(|d| d.join("mkxp.json").exists()).unwrap_or(false)
}

fn safe(s: &str) -> String {
    s.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect()
}

/// Where the game and Lantern exchange files (without extension).
pub fn live_base(g: &Game) -> PathBuf {
    data_dir().join("live").join(safe(&g.title))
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
    if !text.contains("lantern_hook.rb") {
        // Another active preloadScript line: don't fight the game's own setup.
        if text.lines().any(|l| !l.trim_start().starts_with("//") && l.contains("\"preloadScript\"")) {
            return Err("this game already uses its own preload script, so Lantern left it alone".into());
        }
        if !dir.join(BACKUP).exists() {
            write_atomic(&dir.join(BACKUP), text.as_bytes()).map_err(|e| e.to_string())?;
        }
        let at = text.find('{').ok_or("mkxp.json has no settings block")?;
        let new = format!("{}\n    \"preloadScript\": [\"lantern_hook.rb\"],{}", &text[..=at], &text[at + 1..]);
        write_atomic(&json, new.as_bytes()).map_err(|e| e.to_string())?;
    }
    let base = live_base(g);
    std::fs::create_dir_all(base.parent().unwrap()).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(base.with_extension("state"));
    write_atomic(&base.with_extension("cmd"), b"speed 1\npause 0\n").map_err(|e| e.to_string())?;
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
    let _ = write_atomic(&live_base(g).with_extension("cmd"), format!("speed {speed}\npause {}\n", paused as u8).as_bytes());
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
