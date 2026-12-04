# Nuzlocke runs and the battle panel

Lantern tracks a Nuzlocke run while you play and shows what you're up against in
battles. It reads the running game's memory, so there's nothing to type in.

## Starting a run

1. Start your game and load your save (or start a new one and pick your starter).
2. Pause (**Guide** or **Esc**) → **Nuzlocke → Start a Nuzlocke run**.

Your party at that moment is the **starting team** and uses no place. The panel beside
the game turns on (**H** / **R3** hides it). The pause menu shows the run at a glance:
`Nuzlocke: on · 2 lost`.

| Pause → Nuzlocke | Does |
|---|---|
| Show the run | Team, graveyard and places used ([below](#show-the-run)) |
| Dupes clause / Shiny clause | On by default |
| End the run | Keeps it, read-only |
| Start a new run | Deletes this run; starts again with your current party |

Each **save profile** has its own run, so a normal playthrough and a Nuzlocke of the
same game can sit side by side (switch profiles with LB / RB in the library).

## The rules

- **First encounter per place.** Only the first wild Pokémon you battle in a place may
  be caught. Catch it → `Caught here: Pidgey`. Run, knock it out or let it flee → the
  place is still used: `Used: met Rattata`. Gifts, trades, eggs and events use no place
  (a catch is told from a gift by matching the personality value of the Pokémon you
  were fighting).
- **Faint = dead.** 0 HP means dead for the rest of the run, revived or not. Lantern
  records place, level and the foe: `☠ Charizard (Lv 31): Mt. Moon to Geodude`.
- **Wipe.** Every party Pokémon down at once ends the run.
- **Dupes clause.** A first encounter from an evolution family you already have
  (starting team included) doesn't count; the place stays open.
- **Shiny clause.** A shiny can always be caught and uses no place.
- **Breaking the rules** isn't blocked: the Pokémon is marked (orange in the panel,
  "not a first encounter" in Show the run) so you know to release it.

## The panel beside the game

```
YOU ARE HERE
Ruin Valley
NUZLOCKE · First encounter open · 2 lost        ← green: you may still catch here
★ Charizard  Lv 90    Lapras   Lv 67
☠ Zapdos     Lv 68    Spearow  Lv 44            ← red: dead in this run
```

The line under the place is `First encounter open` (green), `Caught here: …`,
`Used: met …`, or `WIPED OUT` / `ENDED`.

## The battle panel

In a battle the panel shows the battle instead of the wild list, with or without a run:

```
WILD BATTLE
Spearow                                  Lv 44
[NORMAL] [FLYING]   ████████████ (its HP)
Nuzlocke: first encounter here, catch it!
Weak to Rock, Electric, Ice
Resists Bug, Grass
Immune to Ground, Ghost
CHARIZARD'S MOVES
Wing Attack                Flying ×1 · STAB
ITS MOVES ON CHARIZARD
Drill Peck                        Flying ×1
```

- **The foe**: name, level, types and HP read from the battle (form and type changes
  count); ★ shiny, "Legendary" for legendaries and mythicals. Trainer battles list the
  whole team (fainted greyed) and how many are left.
- **Nuzlocke line**: green first encounter, gold shiny, grey dupe (doesn't count), red
  place used.
- **Weak to / Resists / Immune to**: every attacking type at ≥×2 (×4 first), ≤½, ×0.
- **Your moves** on it and **its real moves** on you: green super effective, white
  neutral, red not very effective (on you: red hits hard), grey no effect / status.
  STAB marked.
- The type chart follows the generation: no Fairy before Gen 6 (Clefairy is Normal,
  Charm is a Normal move), and Steel resists Ghost and Dark there.
- Types only: no damage numbers, abilities, items, weather or stat changes.

## Show the run

Pause → Nuzlocke → **Show the run** (▲▼ scroll, B back): the **team** (level, where
each came from), the **graveyard** (level, place, killer, trainer or wild) and **places**
used, under a header with the start date, catches, deaths and clauses.

## Which games work

| Game | Run tracking | Failed encounters, catch vs gift, killers | Battle panel |
|---|---|---|---|
| FireRed, LeafGreen | ✓ | ✓ | ✓ (checked on FireRed) |
| Emerald | ✓ | ✓ | ✓ (decomp addresses, unchecked) |
| Ruby, Sapphire | ✓ | | |
| Platinum | ✓ | ✓ | ✓ (checked) |
| HeartGold, SoulSilver and HGSS hacks | ✓ | ✓ | ✓ (method checked on Platinum) |
| Diamond, Pearl | | ✓ (unchecked) | ✓ (unchecked) |
| Black, White, Black 2, White 2 and hacks | ✓ | ✓ | ✓ (no battlers: party HP only) |
| X, Y, Omega Ruby, Alpha Sapphire, Sun, Moon, Ultra Sun, Ultra Moon | ✓ | ✓ | ✓ (no foe HP) |
| GBA hacks (Unbound…), PC fan games | | | |

Without battle reading, every new Pokémon counts as caught where you stand (gifts too),
failed encounters go unnoticed, and deaths have no killer.

## Known gaps

- A catch sent straight to a full party's PC is filed as "met, not caught".
- A Pokémon withdrawn from the PC that wasn't in the run joins as a gift.
- Trainer vs wild is read from the game but only checked on wild battles.
- Not yet: level caps, nicknames in the panel, SoulLink.

## Where runs are kept

`~/.local/share/lantern/nuzlocke/<save name>.json` (`…@Profile.json` for other
profiles), saved on every change. Plain JSON you can fix by hand:

```json
{
  "rules": { "dupes": true, "shiny": true },
  "started": "2026-12-02",
  "areas": [
    { "place": "Route 1", "outcome": { "Caught": 3166391882 } },
    { "place": "Route 22", "outcome": { "Missed": 19 } }
  ],
  "mons": [
    { "pid": 3166391882, "species": 16, "place": "Route 1", "level": 3,
      "gift": false, "extra": false,
      "dead": { "place": "Viridian Forest", "level": 9, "killer": 13, "trainer": false } }
  ],
  "wiped": false,
  "over": false
}
```

`species`, `killer` and `Missed` are National Dex numbers; `pid` is the personality value.

---

## For developers

| File | Does |
|---|---|
| [`src/nuzlocke.rs`](../src/nuzlocke.rs) | The run: rules, catches, deaths, wipes, saving |
| [`src/battle.rs`](../src/battle.rs) | Battle reading, type chart, move and family data |
| [`src/routes.rs`](../src/routes.rs) | Live place and party (with personality values and moves) |
| `src/main.rs` | `poll_battle`, pause-menu entries, the panel, Show the run |
| `data/move_info.tsv`, `data/families.tsv` | From PokeAPI via `tools/gen_battle.py` |
| [`src/probe.rs`](../src/probe.rs) | `lantern --probe`, for finding and checking addresses |

**Each poll (~2.5×/s)** reads place and party, asks the battle reader for the other side,
then `nuzlocke::Tracker::update`: a wild battle starting remembers place and foe; ending
without it joining uses the place (clauses permitting); a new personality value in the
party is a catch if it's the foe, else a gift; a run Pokémon at 0 HP for 0.7 s is dead
(killer: the foe out now, or within the last 20 s); all down is a wipe.

**Gen 3** uses fixed decomp addresses. Battlers are trusted only when they match a party
Pokémon, so a wrong address shows less, not nonsense.

| | FireRed / LeafGreen | Emerald |
|---|---|---|
| `gMain` (in battle: bit 1 of +0x439) | `0x030030F0` | `0x030022C0` |
| `gEnemyParty` (6 × 100 bytes, encrypted) | `0x0202402C` | `0x02024744` |
| `gBattleTypeFlags` (bit 3: trainer) | `0x02022B4C` | `0x02022FEC` |
| `gBattleMons` (0x58 each: species +0, moves +0xC, types +0x21/22, HP +0x28, level +0x2A, max HP +0x2C) | `0x02023BE4` | `0x02024084` |

**Gen 4** battle code is an overlay (16 in Platinum, 12 in HGSS). Lantern finds the
loaded-overlay table by its shape (`(id, 1)` pairs after two empty words; Platinum
`0x021BF370`, HeartGold `0x021D0DF0`), so other versions and hacks need no new
addresses. The table, not leftover heap data, decides whether a battle is on. While
loaded, the heap (`0x02200000`–`0x02400000`) is scanned for:

- parties: `capacity 6, count 1–6`, then Pokémon with valid checksums;
- the battle's party lists: a pointer to a party with yours, then one with none of yours
  (of the two copies, the one with less HP left is live; the word before is the battle
  type, bit 0 trainer);
- battlers, 0xC0 each, yours first (species +0, moves +0xC, stat stages +0x18, types
  +0x24/25, level +0x34, HP +0x4C, max HP +0x50), found by a party Pokémon's species and
  moves.

**Diamond / Pearl** use the same heap scan without the overlay check (their battle
overlay isn't known yet).

**Gen 5** (Black / White, Black 2 / White 2) keeps the same party lists on the heap, with
220-byte Pokémon, and only during a battle, so no overlay check is needed. Wild or
trainer comes from the foe's trainer IDs (a wild Pokémon carries yours).

**3DS** games are read through Azahar's own exported functions
(`Core::System::s_instance`, `System::Memory()`, `MemorySystem::GetPointer`), since it
gives libretro no memory. Addresses are the game's virtual addresses:

| | X / Y | Omega Ruby / Alpha Sapphire | Sun / Moon | Ultra Sun / Ultra Moon |
|---|---|---|---|---|
| First party Pokémon | `0x08CE1CF8` | `0x08CF727C` | `0x34195E10` | `0x33F7FA44` |
| The Pokémon you're facing | `0x08805614` | `0x08805638` | `0x3002F7B8` | `0x3002F9A0` |
| Place | name `0x08CFA47E` | name `0x08D10392` | people `0x341977C4`, zones `0x341BB2C4` | people `0x33F81438`, zones `0x33FA609C` |

Party Pokémon are 0x1E4 apart: 232 bytes of stored data, with level / HP 0x158 bytes in
(both encrypted with the encryption constant, as in a PK6 / PK7). The foe is stored data
only; its heap block header 0x30 bytes before reads `DU` during the battle and `FR`
after, which decides whether a battle is on.

The place: X / Y and OR / AS keep the name they last showed (UTF-16, after a u16 that
is 1 once set). Sun / Moon keep no name: the 35 people on the map (pointers, from
PokeReader) each hold their zone at +0x4C, and the zone table (0x54 bytes a zone, after a
`DU` heap header with its size) gives the place-name id at +0x1C, named by
`data/places_sm.tsv`. The most common zone wins; people keep it through a battle.

Gen 3 / 4 types have "???" at 9; Lantern shifts them into its own order.

### `lantern --probe`

```bash
lantern --probe CORE ROM STATE|SAVE|- OUTDIR "SCRIPT"
```

Runs the game headless from a save state or battery save (`.srm` / `.sav`) and prints
what the tracker and battle reader see. Steps: `wait N`, `hold BTN[+BTN] N`
(`a b start select up down left right l r x y`), `tap BTN`, `walk N` (until a battle
starts), `shot` / `dump` / `state NAME` (PNG, RAM, save state), `read`.

```bash
lantern --probe ~/PokeDaisy/pokedaisy_gba_libretro.so \
  ~/Games/Lantern/ROMs/"Pokemon - FireRed Version (USA, Europe) (Rev 1).gba" \
  ~/.local/share/lantern/states/"Pokemon - FireRed Version (USA, Europe) (Rev 1).state" \
  /tmp/probe "wait 60, read, walk 3000, read, shot battle"
```

Use the core your library uses (`[cores]` in library.toml): states only load in the core
that made them.

### Tests

`cargo test nuzlocke` and `cargo test battle`: run rules (`catch_then_miss_then_dupe`,
`death_and_wipe`, `without_battle_reading`) and battle data (`matchups`,
`fairy_before_gen6`, `families`, `overlay_table_shape`).
