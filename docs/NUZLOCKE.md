# Nuzlocke runs and the battle panel

Lantern can keep track of a Nuzlocke run for you while you play, and shows what you're
up against in battles. Nothing to type in: it reads the running game's memory.

- [Starting a run](#starting-a-run)
- [The rules Lantern follows](#the-rules-lantern-follows)
- [The panel beside the game](#the-panel-beside-the-game)
- [The battle panel](#the-battle-panel)
- [Show the run](#show-the-run)
- [Which games work](#which-games-work)
- [Known gaps](#known-gaps)
- [Where runs are kept](#where-runs-are-kept)
- [How it works](#how-it-works) (for developers)

---

## Starting a run

1. Start your game and load your save (or start a new one and pick your starter).
2. Open the pause menu: **Guide** button or **Esc**.
3. **Nuzlocke → Start a Nuzlocke run.**

Whatever is in your party right then becomes your **starting team** (doesn't use up any
place). The panel beside the game turns on if it was hidden (**H** or **R3** hides it).

Everything else happens by itself as you play. The pause menu row shows the run at a
glance: `Nuzlocke: on · 2 lost`.

Pause → Nuzlocke also has:

| Choice | Does |
|---|---|
| Show the run | Your team, graveyard and the places you've used ([below](#show-the-run)). |
| Dupes clause: on / off | See the rules. On by default. |
| Shiny clause: on / off | See the rules. On by default. |
| End the run | Marks the run as ended (kept, read-only). |
| Start a new run (forgets this one) | Deletes this run and starts a fresh one with your current party. |

Each **save profile** has its own run, so you can keep a normal playthrough and a
Nuzlocke of the same game side by side (switch profiles in the library with LB / RB).

---

## The rules Lantern follows

**First encounter per place.** The first wild Pokémon you battle in a place is the only
one you may catch there.

- Catch it → it's filed under that place: `Caught here: Pidgey`.
- Run from it, knock it out, or it flees → the place is still used: `Used: met Rattata`.
- A Pokémon from a gift, trade, egg or in-game event joins without using the place.

Lantern tells a catch from a gift by checking whether the Pokémon that joined is the
very one you were just fighting (same personality value).

**Faint = dead.** A Pokémon that reaches 0 HP is dead for the rest of the run, even if
you revive it or heal it at a Pokémon Center. Lantern records the place, its level and
the Pokémon it was facing (`☠ Charizard (Lv 31): Mt. Moon to Geodude`). Box it.

**Wipe.** If every Pokémon in your party is down at once, the run is over
(`Nuzlocke: wiped out`).

**Dupes clause** (on by default). If the first Pokémon you meet in a place is from an
evolution family you already have (counting your starting team), it doesn't count:
the place stays open and you can keep looking. Families follow evolution lines:
Pichu, Pikachu and Raichu are one family.

**Shiny clause** (on by default). A shiny can always be caught, and doesn't use the
place.

**Catching against the rules.** Lantern doesn't stop you; it marks that Pokémon
(orange name in the panel; "not a first encounter" in Show the run) so you know to
let it go.

---

## The panel beside the game

With a run going, the panel adds:

```
YOU ARE HERE
Ruin Valley
NUZLOCKE · First encounter open · 2 lost        ← green: you may still catch here
★ Charizard  Lv 90    Lapras   Lv 67
☠ Zapdos     Lv 68    Spearow  Lv 44            ← ☠ red: dead in this run
```

The line under the place says one of:

| Line | Meaning |
|---|---|
| `First encounter open` (green) | Nothing caught or met here yet. |
| `Caught here: Pidgey` | This place's encounter was a catch. |
| `Used: met Rattata` | You met this one and didn't catch it. |
| `WIPED OUT` / `ENDED` | The run is over. |

---

## The battle panel

In a battle the panel swaps the wild-Pokémon list for the battle. Works with or
without a Nuzlocke run.

```
WILD BATTLE
Spearow                                  Lv 44
[NORMAL] [FLYING]
████████████████████████████████  (its HP)
Nuzlocke: first encounter here, catch it!
Weak to Rock, Electric, Ice
Resists Bug, Grass
Immune to Ground, Ghost
CHARIZARD'S MOVES
Wing Attack                Flying ×1 · STAB
Flamethrower                 Fire ×1 · STAB
ITS MOVES ON CHARIZARD
Drill Peck                        Flying ×1
Agility                              status
```

| Part | What it is |
|---|---|
| Wild / Trainer battle | A trainer battle also says how many of their Pokémon are left, and lists their team (fainted ones greyed). |
| Name, level, types, HP | The Pokémon in front of you, read from the battle itself (so form and type changes count). ★ shiny, "Legendary" for legendaries and mythicals. |
| Nuzlocke line | Green: first encounter, catch it. Gold: shiny, catch it. Grey: dupe, doesn't count. Red: place used, don't catch. |
| Weak to / Resists / Immune to | Every attacking type at ×2 or more, ½ or less, and ×0. ×4 is listed first. |
| Your moves | How each of your active Pokémon's moves hits it: green super effective, white neutral, red not very effective, grey no effect or a status move. STAB = same type as your Pokémon (×1.5). |
| Its moves on you | The opponent's actual moves (read from the game) and how they hit your active Pokémon. Here red means it hits you hard. |

**Generation rules.** The type chart follows the game: before Gen 6 there's no Fairy
type (Clefairy is Normal, Marill is Water, Togekiss is Normal / Flying; Charm, Sweet Kiss
and Moonlight are Normal moves), and Steel resists Ghost and Dark.

**What it doesn't do.** No damage numbers, abilities, held items, weather or stat
changes; just types.

---

## Show the run

Pause → Nuzlocke → **Show the run** (▲▼ scroll, B back):

- **Team**: every living Pokémon in the run, its level and where it came from
  ("caught in Route 1", "joined in Pallet Town", "starting team").
- **Graveyard**: who died, at what level, where, and to what (and whether a trainer's).
- **Places**: every place used, with what was caught or met there.

The header has the start date, catches, deaths and which clauses are on.

---

## Which games work

| Game | Run tracking (catches, deaths, wipes) | Failed encounters, catch vs gift, killers | Battle panel |
|---|---|---|---|
| FireRed, LeafGreen | ✓ | ✓ | ✓ (checked on FireRed) |
| Emerald | ✓ | ✓ | ✓ (addresses from the decomp, not yet checked) |
| Ruby, Sapphire | ✓ | | |
| Platinum | ✓ | ✓ | ✓ (checked) |
| HeartGold, SoulSilver, Heartfelt Gold and other HGSS hacks | ✓ | ✓ | ✓ (method checked on Platinum; not yet seen in an HGSS battle) |
| Black, White, Black 2, White 2, Blaze Black and other hacks | ✓ | | |
| GBA hacks (Unbound…), 3DS, PC fan games | | | |

Without battle reading (the empty middle column), every new Pokémon counts as a catch
in the place you're standing (so a gift uses up its place too), failed encounters aren't
noticed (just don't catch anything else there), and deaths have no killer.

---

## Known gaps

- **Full party.** A catch that goes straight to the PC never appears in your party, so
  Lantern files it as "met, not caught". The place is used either way.
- **PC withdrawals.** A Pokémon you take out of the PC that wasn't part of the run is
  added as a gift where you're standing.
- **Trainer vs wild** is read from the game but has only been checked on wild battles.
- **Level caps** aren't tracked yet.
- **Nicknames** aren't read (the panel shows species names).
- **SoulLink** (linked runs with friends) isn't built; see FEATURES.md.

If something's wrong in a run, the run file is plain JSON you can edit (below).

---

## Where runs are kept

`~/.local/share/lantern/nuzlocke/<save name>.json`: one per game and save profile,
named after the save file (e.g. `Pokemon - FireRed Version (USA, Europe) (Rev 1).json`,
or `…@Profile name.json`). Saved whenever something changes.

```json
{
  "rules": { "dupes": true, "shiny": true },
  "started": "2026-12-02",
  "areas": [
    { "place": "Route 1", "outcome": { "Caught": 3166391882 } },
    { "place": "Route 22", "outcome": { "Missed": 19 } }
  ],
  "mons": [
    { "pid": 710483432, "species": 4, "place": "Starting team", "level": 5,
      "gift": true, "extra": false, "dead": null },
    { "pid": 3166391882, "species": 16, "place": "Route 1", "level": 3,
      "gift": false, "extra": false,
      "dead": { "place": "Viridian Forest", "level": 9, "killer": 13, "trainer": false } }
  ],
  "wiped": false,
  "over": false
}
```

`species` and `killer` are National Dex numbers; `pid` is the Pokémon's personality
value (unique per Pokémon); `Missed` holds the species you met.

---

## How it works

| File | Does |
|---|---|
| [`src/nuzlocke.rs`](../src/nuzlocke.rs) | The run (rules, catches, deaths, wipes), saving and loading. Unit-tested. |
| [`src/battle.rs`](../src/battle.rs) | Reading battles from memory; the type chart; move and family data. Unit-tested. |
| [`src/routes.rs`](../src/routes.rs) | Live place and party reading (now with each Pokémon's personality value and moves). |
| `src/main.rs` | `poll_battle`, the Nuzlocke pause-menu entries, the panel and Show the run. |
| `data/move_info.tsv`, `data/families.tsv` | Move types / power / class and evolution families, made by `tools/gen_battle.py` from PokeAPI's CSVs. |
| [`src/probe.rs`](../src/probe.rs) | `lantern --probe`, the tool used to find and check the memory addresses. |

### Every poll (about 2.5 times a second)

1. The route tracker reads your place and party (species, level, HP, personality value, moves).
2. The battle reader says whether a battle is on, and reads the other side.
3. `nuzlocke::Tracker::update` compares with what it knew:
   - a wild battle starts → remember the place and the Pokémon;
   - that battle ends and the Pokémon didn't join → the place is used (unless a clause says otherwise);
   - a new personality value in the party → the wild one you were fighting means a catch, anything else a gift;
   - a run Pokémon at 0 HP for 0.7 s → dead (the wait skips the moment a game rewrites its party); the killer is the Pokémon out in this battle, or the last one within 20 s;
   - every party Pokémon down → wipe.

### Reading battles

**Gen 3 (FireRed / LeafGreen, Emerald).** Fixed addresses from the decompilations:

| | FireRed / LeafGreen | Emerald |
|---|---|---|
| `gMain` (in battle: bit 1 of +0x439) | `0x030030F0` | `0x030022C0` |
| `gEnemyParty` (6 × 100 bytes, encrypted like the player's) | `0x0202402C` | `0x02024744` |
| `gBattleTypeFlags` (bit 3: trainer) | `0x02022B4C` | `0x02022FEC` |
| `gBattleMons` (0x58 bytes each: species +0, moves +0xC, types +0x21/+0x22, HP +0x28, level +0x2A, max HP +0x2C) | `0x02023BE4` | `0x02024084` |

The battlers are only trusted when they match a party Pokémon, so a wrong address
shows less, not nonsense.

**Gen 4 (Platinum, HeartGold / SoulSilver).** The battle code is an *overlay*, loaded
only for battles: overlay 16 in Platinum, 12 in HGSS. The game keeps a table of loaded
overlays, `(id, 1)` pairs after two empty words (Platinum `0x021BF370`, HeartGold
`0x021D0DF0`); Lantern finds it by that shape once, so other versions and hacks work
without new addresses. While the battle overlay is loaded, Lantern scans the heap
(`0x02200000`–`0x02400000`) for:

- parties: `capacity 6, count 1–6`, then Pokémon whose checksums are right;
- the battle's party list: a pointer to a party with your Pokémon followed by a pointer to
  one with none of yours (the battle keeps two such lists; the one with less HP left is the
  live copy). The word before the first list is the battle type (bit 0: trainer);
- the battlers: 0xC0 bytes each, yours first, theirs next (species +0, moves +0xC, stat
  stages +0x18, types +0x24/+0x25, level +0x34, HP +0x4C, max HP +0x50), found by a party
  Pokémon's species and moves and remembered.

The heap keeps old battles' data after they end, which is why the overlay table, not
the data, decides whether a battle is on.

Gen 3 and 4 store types with a "???" type at 9; Lantern shifts them into its own order
(Normal … Fairy).

### Checking addresses with `lantern --probe`

```bash
lantern --probe CORE ROM STATE|SAVE|- OUTDIR "SCRIPT"
```

Runs the game headless from a save state (or a battery save, `.srm` / `.sav`), pressing
buttons from the script, and prints what the tracker and battle reader see.

| Step | Does |
|---|---|
| `wait N` | run N frames |
| `hold BTN[+BTN] N` | hold buttons (`a b start select up down left right l r x y`) for N frames |
| `tap BTN` | press for 6 frames, release for 20 |
| `walk N` | step left / right for up to N frames, stopping when a battle starts |
| `shot NAME` / `dump NAME` / `state NAME` | write `OUTDIR/NAME.png`, RAM (`.ram`: GBA EWRAM + IWRAM, DS main RAM) or a save state |
| `read` | print place, party and battle |

```bash
lantern --probe ~/PokeDaisy/pokedaisy_gba_libretro.so \
  ~/Games/Lantern/ROMs/"Pokemon - FireRed Version (USA, Europe) (Rev 1).gba" \
  ~/.local/share/lantern/states/"Pokemon - FireRed Version (USA, Europe) (Rev 1).state" \
  /tmp/probe "wait 60, read, walk 3000, read, shot battle"
```

Its output in a FireRed battle:

```
[1] place Some("Ruin Valley")
  party Charizard Lv90 254/277 pid 2a591de8
  battle: wild true
  mine Charizard Lv90 254/277 types (9, 2) moves [17, 53, 163, 82]
  out  Spearow Lv44 90/90 types (0, 2) moves [332, 119, 65, 97]
  foe Spearow Lv44 90/90 pid c2cf4afa
```

Use the same core your library uses (the `[cores]` section of library.toml): save states
only load in the core that made them.

### Tests

```bash
cargo test nuzlocke
cargo test battle
cargo test discord
```

`catch_then_miss_then_dupe`, `death_and_wipe`, `without_battle_reading` (run rules); `matchups`,
`fairy_before_gen6`, `families`, `overlay_table_shape` (battle data).
