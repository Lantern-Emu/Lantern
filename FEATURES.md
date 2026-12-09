# Lantern — features and how complete they are

Last updated: 2026-12-09

✅ done and tested · 🟡 built, not yet tested in real use · 🟠 partly done · ❌ not started · ⏸ parked

## Playing games

| Feature | Status | Notes |
|---|---|---|
| Built-in GBA / DS emulation (PokeDaisy cores) | ✅ | |
| Built-in 3DS emulation (Azahar) | ✅ | Ultra Sun, Alpha Sapphire, X, Sun boot; Lantern rebuilds its window after a 3DS game so menus stay intact; textures cached for the old window are made again (quitting to the library used to close Lantern). Mesa's threaded GL is off for Lantern (it crashed Azahar mid-game on AMD); Alpha Sapphire played 77 s without a crash, PC games keep Mesa's default |
| Emulator cores in release builds (mGBA, Gambatte, melonDS, Azahar) | ✅ | `tools/fetch_cores.py` gets libretro's nightlies with licenses and a NOTICE; Lantern looks there first, then RetroArch / system. In the v0.1.0 AppImage (checked), .dmg and installer |
| DS screens side by side or stacked; swap (L3 / F3) | ✅ | |
| Pause menu: save / load state (5 slots per save profile; replacing a full slot asks first), reset, set as artwork | ✅ | Slots saved, replaced and loaded on a GBA game; the save hotkey opens the slot list; old single states load as slot 1. 3DS states load without crashing (the core's GL context is current while saving / loading); loaded in Y, Alpha Sapphire, Sun and Ultra Sun |
| Pause menu tidy-up | 🟠 | Header and menu in one panel, save name under the title, rows spaced to fit; description beside it. Screenshotted in Platinum (Lantern and HUD styles). Speed dropdown, one Route guide row, DS Screens (Side by side / Stacked / Swap); "Controls for this game" still to do |
| Fast-forward (2×, 3×, 4×, 8×, Max; hold Tab) | ✅ | |
| Shiny hunt: 2, 4, 6 or 9 copies at once (3DS: 2 or 4) (Pause → Shiny hunt) | 🟡 | Each copy runs its own core on its own thread, getting your buttons 7 frames after the one before so resets land on different RNG. Copies start from a snapshot with the core's settings (PokéDaisy HUD off stays off), never write your save, play no sound; "Keep game N" carries one into the real game. DS shows both screens (top only: toggle). 3DS copies get a hidden OpenGL context each, render at 1× and use a copy of Azahar's folder (so a reset finds the save); the copied core's unique symbols are made weak so its save-state code stays its own. Tested: 9 HeartGold copies, keeping game 3; 4 Black copies show both screens; 4 Alpha Sapphire copies run in step, keeping game 3 (Linux only; on Windows / macOS 3DS copies may hang); no real hunt yet |
| Shiny alert: a shiny wild Pokémon in your game or any shiny-hunt copy opens the pause menu with a notice naming the game, and turns fast-forward off | 🟡 | Uses the battle reader (FireRed, LeafGreen, Emerald and every official DS and 3DS game), once per Pokémon; each copy reads its own battles on its thread, given your party. Tested: notice drawn at 1280×800 on Unbound; a FireRed copy read its wild battle; wild battles read in Black, Black 2, Y, Alpha Sapphire, Sun and Ultra Sun; not yet triggered by a real shiny |
| Shiny starters and gifts: a shiny Pokémon the game makes for you (starter, gift, hatched egg) gives the same alert, once | 🟡 | GBA / DS: all of memory searched once a second (~1 ms) for intact Pokémon with your Trainer and Secret ID, what's already in the save taken as known; HGSS make all three starters as the choice opens, the others make the starter once picked (pokeplatinum / pokeheartgold source). 3DS: a shiny new to the party and met today. Unit-tested; Platinum: Turtwig found the moment it was picked; FireRed (11 shinies in the save), Black, HeartGold, Ultra Sun states raise no false alert. Not yet a real shiny, Ruby / Sapphire untried |
| Hunt counter (Pause → Hunt counter): several hunts per save profile, counting soft resets or wild encounters; = adds one; count over the game | 🟡 | Resets counted from Reset, its hotkey and the console's own reset buttons (GBA A+B+Start+Select, DS L+R+Start+Select, 3DS L+R+Start / Select), one per game in a Shiny hunt grid; encounters from the battle reader, once per wild Pokémon; a shiny alert shows the count and Found it! files the hunt with that species. Unit-tested; FireRed: combo reset and Add one counted, count drawn at 1280×800. Not yet a real hunt or encounter count |
| Save profiles (several saves per game, ★ favorite) | ✅ | |
| Start a new save (game menu → Save ▸ → ＋ Start a new save…) and save nicknames (Saves → Nickname…) | 🟡 | A new save starts the game fresh in its own profile and asks you to name it; nicknames live in profiles.toml and replace the profile name on screen. Not yet played through |
| Long messages shown until dismissed; option descriptions with shiny-hunting notes | ✅ | |
| Live keyboard typing on GBA naming screens | ⏸ | Keyboard pages read from the ROM, but the name buffer wasn't found in RAM. Bank → Rename… covers nicknames |

## Controls

| Feature | Status | Notes |
|---|---|---|
| Cores get only the real console's buttons | ✅ | No L2/R2/L3/R3 on GBA / DS, no L3/R3 on 3DS, so core shortcuts never fire |
| Built-in layouts per console and pad | ✅ | Xbox / PlayStation / Nintendo recognised; face buttons by letter or position (Auto per pad). No clashes on GBA, DS, 3DS |
| Frame rate limit (Settings: 30 / 60 / 90 / 120 / 144 fps or the display's rate; default 60) | ✅ | Caps how often Lantern draws; games keep their speed (paced by sound). Measured 61 / 31 fps at 60 / 30 with LANTERN_DEBUG |
| Lantern hotkeys, keyboard + controller, combos allowed | ✅ | Pause (Guide / Esc), fast-forward hold (Tab) and toggle (both sticks / `), soft reset (Guide + Start / Ctrl+R), save / load state (Guide + RB / LB, F2 / F4), route panel (R3 / H), swap DS screens (L3 / F3), hunt counter +1 (=), full screen (F11; Mac: Ctrl+Cmd+F) |
| Settings → Controls: rebind by pressing; per-game controls | 🟡 | Clashes shown live; "none" / "default" per row; "Settings for" picks a game. Not yet tried with your controller |
| Controller hold-to-repeat in menus | 🟡 | Not tried on a real controller |
| Mouse: clicks only, wheel scrolls the list under the pointer, right-click = back | ✅ | Lists: first click selects, second opens |
| Keyboard: Page Up / Down, Home / End in lists | ✅ | |
| On-screen keyboard for every text box | ✅ | Opens under the box, themed, clickable. Pad: D-pad move, A type, B delete, X space, Y / LB / RB Shift, Start done. Never in games |
| Long dropdowns in columns | ✅ | 6+ entries fill columns of ~5, within the screen. Up / Down walk all; Left / Right jump a column (Settings, Controls, Add Game, Dex, pause menu, the library game menu; there Right opens / Left goes back only in a single column) |

## Button hints

| Feature | Status | Notes |
|---|---|---|
| Hints beside what they do; Title Case labels | ✅ | Bottom bar keeps the main actions; the rest sit on screen by what they act on (Bank search LB, Filter Menu, List / Tiles View, Rescan / Dex top right; Dex chips, page dots, tabs; Library's Bank and Settings by the clock). All clickable |
| Pad's own names and colours | ✅ | Xbox green A / red B / blue X / yellow Y; PlayStation ✕ ○ □ △; Nintendo red A / yellow B / blue X / green Y; Steam Deck grey with L1 / R1 / STEAM |
| Shaped like the controls | 🟡 | Face buttons round, bumpers bars, triggers rounded on top, Menu / View / + / − / Share / Home / Guide as icons, arrows as a d-pad, keys as keycaps. Themed chip shapes still wrap them. With a pad in, the Esc hint shows the Guide button (PS, Home, or L3 + R3 on a Deck). Settings → Guide draws the same way. Not checked on every pad family |
| Follow the last device used | ✅ | Hints show keys after a key press, pad buttons after a button or a firm stick push (pad connected); the mouse never switches them. Settings → Guide and the on-screen keyboard always show pad buttons. Screenshot-checked with LANTERN_TEST_PAD + LANTERN_TEST_INPUT |
| Chip styles (Settings → Button Chips) | ✅ | Controller colours, Monochrome, Dark, or Black with only the letter coloured |

## Route guide and in-game panel

| Feature | Status | Notes |
|---|---|---|
| Wild Pokémon for every official game, FireRed → Ultra Sun | ✅ | Built in, offline (PokeAPI); grass, water, fishing, gifts. Place-less "?" entries left out |
| Live place + party: FireRed, HeartGold, Black | ✅ | |
| Live: Platinum, Black 2, LeafGreen, Emerald, Ruby / Sapphire, SoulSilver, White (2) | 🟡 | Platinum addresses are for a later revision than your copy |
| 3DS games | 🟡 | Place and party (level, HP) read live through Azahar's own memory functions. X / Y, OR / AS: the place name the game last showed (in the game's language; empty after loading a save state until the next place or battle). Sun / Moon, US / UM: the zone of the people around you, looked up in the game's zone table. Checked in Y (Route 2 → Aquacorde Town), Alpha Sapphire (Route 101), Sun and Ultra Sun (Route 1); X, Omega Ruby, Moon and Ultra Moon share their pair's layout |
| Hacks from their own files: Blaze Black, Heartfelt Gold | ✅ | Hack-specific names included |
| Unbound | 🟠 | All 165 areas read; place names need you in the game world (untested) |
| Route guide from the library | ✅ | Official games, Black- and FireRed-based hacks, Essentials fan games; HGSS hacks need the in-game guide. Places panel with counts; detail panel with icons, levels, rate bars, notes; two columns when wide; Y shows shiny icons (X in Pause → Route guide; kept in settings, the panel beside the game follows it). Screenshotted in every style and at 900×700 |
| Hide / show (H, R3, Settings) | ✅ | H / R3 cycle: show → shiny icons → hide (back to usual colours; not yet seen in a running game). Place, area and method names in Title Case |
| Same encounter list everywhere | ✅ | Library guide, panel beside the game and Pause → Route guide share it: icons, levels, rate bars, method counts; full guide uses two columns when the list needs them. Screenshotted in Platinum |

## Nuzlocke, battle panel, Discord ([docs/NUZLOCKE.md](docs/NUZLOCKE.md), [docs/DISCORD.md](docs/DISCORD.md))

| Feature | Status | Notes |
|---|---|---|
| Nuzlocke tracking (Pause → Nuzlocke), per save profile | 🟡 | First encounter per place, catches, deaths (place, level, foe), wipes; dupes (evolution families) and shiny clauses. Unit-tested, tried on FireRed and Platinum; no full run yet. Ruby / Sapphire count every new Pokémon as caught where you stand |
| Battle panel: foe's types, HP, weaknesses, how moves land both ways, trainer's team, Nuzlocke verdict | 🟡 | Checked in battle on FireRed and Platinum (`lantern --probe`); LeafGreen shares FireRed's addresses; Emerald from the decomp, unchecked; HGSS uses Platinum's method, not seen in battle; Black and Black 2 wild battles checked with `--probe` (parties only, no battlers); Diamond / Pearl use the same scan, unchecked; 3DS wild battles checked in Y, Alpha Sapphire, Sun and Ultra Sun (one foe, level from experience, no HP). Generation-correct type chart. Not yet: Ruby / Sapphire, GBA hacks, trainer battles on Gen 5 / 3DS, level caps |
| Discord status (Settings → Discord status: Off / Game only / Game, place and battles / Everything) | 🟡 | Local Discord app only (socket incl. Flatpak / Snap / Canary / Vesktop; Windows pipe). Game, time, place, battles, deaths, team size, lead's sprite, team on hover; ≤ 1 update / 5 s, retries every 20 s. Tested against a pretend Discord; not yet on a real profile; Windows untested. Not for PC fan games or the library |
| `lantern --probe` (developer) | ✅ | Headless run from a state or save with scripted buttons; writes screenshots, RAM and what the readers see |

## Bank

| Feature | Status | Notes |
|---|---|---|
| Reads each game's selected save; Rescan (X) / Force rescan (Y) | ✅ | |
| Read: FireRed, HeartGold, Heartfelt Gold, Black, Essentials fan games | ✅ | |
| Essentials saves found wherever the game keeps them | ✅ | By Game.ini's title with or without its version, any save name (Game.rxdata, "Game - 3 - …", Save A, File B; not backups), newest first; in ~/.local/share, the Wine prefix and every Steam Proton prefix, and the game's folder. Found Rejuvenation's, Unbreakable Ties' and GS Vitro's, which showed "no save yet" before. Numbered moves, items and abilities named from the game's compiled data when it ships no PBS (GS Vitro) |
| Read: Ultra Sun, Alpha Sapphire, X/Y, Sun/Moon | ✅ | Party and boxes verified |
| Read: Black 2 | 🟡 | Black's format; no save yet |
| Read + write: Platinum, Diamond / Pearl | 🟡 | Matches PKHeX; awaiting a real in-game save |
| Read: Unbound | 🟠 | Party only |
| Read + write: 3DS hacks (Y Legacy) | ✅ | Base game's layout (from the title, else the header's product code), the hack's own title ID for its save. Y Legacy: 4 Pokémon read in a sandbox |
| Read: Gen 1/2 | ❌ | |
| Unknown saves worked out (`lantern --analyze-save FILE [--import]`, and on every scan) | ✅ | Fingerprints the save family, tries every known layout, else scans for checksummed Pokémon. Matches the known readers on 7 games; finds Unbound's party with no ROM; nothing in random data. Read-only. Makes Y Legacy readable |
| Transfer between FireRed, HeartGold, Heartfelt Gold, Black | ✅ | All 10 pairs round-trip; games accept the saves |
| Into Black 2 / Platinum / Diamond / Pearl | 🟡 | Tested writers; no real save yet |
| Into X/Y, OR/AS | ✅ | Poké Transporter rules, one-way. 5 Pokémon into Alpha Sapphire; game loads it |
| Into Sun/Moon, USUM | ✅ | Re-signed (MemeCrypto from PKHeX); re-signing an untouched save reproduces it byte for byte. 5 Pokémon from 5 games into Ultra Sun; game loads it |
| Store Unbound Pokémon | ✅ | Species / moves mapped from its ROM (all Gen 1–7 moves; Gen 8+ can't be stored); becomes Gen 5, or 6 / 7 if needed; items dropped. Gible round-tripped through Gen 4–7 |
| pokeemerald-expansion hacks (Lazarus): read, store, write | ✅ | Kept as "pk3x" so Gen 8 species store too; into official games like Unbound's; into the hack's boxes from expansion hacks or Gen 3. Tested on save copies; game loads them |
| Regional forms in expansion hacks | 🟠 | Stored as-is; not converted for official games |
| Gen 4+ into expansion hacks | 🟠 | Only what fits Gen 3 so far |
| Into Unbound | ❌ | |
| Copy / move: pick the action, then the game | ✅ | Games that can't take it are listed last with the reason |
| Compatibility checks; backups before every read and write | ✅ | Newest 5 per game, older in `older-backups.zip` (Settings → Save backups kept, 3–50) |
| Games grouped (Lantern Bank, Official, ROM hacks, Fan & custom…), collapsible | ✅ | Closed sections show their Pokémon count and stay closed |
| Filter (Start / S): game type, Pokémon type, IVs, EVs, level, nature, shiny, eggs | ✅ | Remembered; heading and counts follow it |
| Search (LB / F or /), rename (written to the save) | ✅ | Rename: box Pokémon only; tested on Gen 3/4 copies |
| Evolve by trade (A on a Pokémon) | ✅ | Box and bank Pokémon; uses up the held item; keeps nickname and ability slot; Pokédex not marked. Unit tests Gen 3/4/7, FireRed copy round trip. Karrablast / Shelmet evolve without the other |
| List / tiles (View / V); draggable scroll bar | ✅ | |
| Fakemon check: names matched against #1–#1025 | ✅ | Unofficial names get #??? |
| Forms (Alolan, Rotom, Giratina, Unown…) | ✅ | Gen 4–7, with form types and icons |
| Sprites and item icons ([SPRITES.md](SPRITES.md)) | 🟡 | Read from your GBA, Gen 4 / 5 DS and Essentials games, cached offline; 3DS borrows (the main Dex only from official / agreeing games, else blank). Or downloaded box icons, used for everything at one scale: PokéSprite's (#1–905, forms, shiny, female; 1074 items) and PKHeX's (#906–1025, scaled to PokéSprite's size, used only when neither PokéSprite nor any of your games has the Pokémon; checked: Pokémon Z's gen 9 shows its own battlers). Gen 5 hacks' added species read from the ROM (Boundless Black 2: all 120 species PokéSprite lacks, #906–1025, checked against a contact sheet; the main Dex now shows them), 3984 files each checked by SHA-256; the Bank offers the missing ones after a PokéSprite zip import (download, repair of a changed file and zip import tested on a Steam Deck). With the icons in use, a game's own sprites (hacks' and fan games' new Pokémon) are redrawn to their scale, by how much smaller the icons draw the official species that game has (monomyth checked against the icons). Essentials battlers follow the game's own PBS numbering (Pokémon Z, Axon past #905 checked against their files). Forms and gender picked like PKHeX (form table unit-tested: Vivillon, Gen 6 / 7 Pikachu, Gen 4 Arceus, totems, Minior). The Bank's and Dex's detail panels end with the shown sprite's source (PokéSprite or PKHeX icon, read from or borrowed from a game) and its file (checked by screenshot). Not yet: Unbound's Gible slot, 3DS box icons |
| Japanese / Korean text | ✅ | Full Gen 4 character table; system CJK font |

## Dex (RB / D in the Bank)

| Feature | Status | Notes |
|---|---|---|
| All 1025 species, coloured in when one is in a save | ✅ | Number, types, generation, gender, growth, which saves hold it. A on a caught one shows them in the Bank |
| Chips: Search, Dex, Games, Type, Generation, Gender, Caught, ✦ Shiny, Grey uncaught, Clear | ✅ | View / V jumps to them; Grey uncaught is on by default, kept in settings |
| Main Dex limited to its counted games | ✅ | Lists only species and forms the ticked games can have: an official game up to the end of its generation (by ROM header, else its system), a hack or fan game the species its data lists; Lantern Bank ticked in lifts the limit. Letters stay the same whatever is shown. Checked by screenshot: FireRed alone gives 386 entries, no megas or Alolan forms |
| Forms as their own entries | ✅ | Megas and regional forms get an entry after their species, lettered (#0006a Mega Charizard X, #0006b Mega Y), with their own types and stats (official ones to Gen 7; Galarian and later show none yet), caught when a save has that form. Main Dex: every one in the built-in form table (102 forms, 1127 entries). A game's own Dex: the forms its data lists (Essentials: PBS forms files, species.dat, mons.dat) that are megas, regional or have their own types or stats, with the game's pictures and entry; other games: the official forms their generation can have (Unbound: Alolan Vulpix; a Gen 3 hack: none). Form list and generations unit-tested; main Dex checked by screenshot (Alolan Raichu, Charizard) |
| Details (X): base stats, type matchups, entries from your games, your saves, where Gen 3–7 games have it | ✅ | ◀▶ previous / next; LB / RB game tabs; collapsible level-up moves (A on one: its info card), forms and evolution (their folds kept in settings; checked by screenshot, Charizard). LT / RT turn pages |
| Evolution line in the details | ✅ | Every stage with a picture and how it evolves (level, stone, trade and held item, friendship, time, place…), Gen 3–7 ways first; branches wrap (Eevee's 8). `data/evolutions.tsv` from PokeAPI (tools/gen_evolutions.py). Not for a hack's own Dex. A stage (◀ ▶ then A, or a click) goes to its entry, clearing search and filters that hide it. Regional forms keep to their own line (Alolan Vulpix → Alolan Ninetales, Galarian Meowth → Perrserker; Pikachu → Raichu or Alolan Raichu), from the hand-written `data/regional_evolutions.tsv`; unit-tested, Alolan Ninetales checked by screenshot. Checked by screenshot (Charmeleon, Eevee, Tyrogue; panel and opened out; Charmeleon → Charizard by keys) |
| Found In: a tab per game, sister games paired | ✅ | FireRed / LeafGreen, HeartGold / SoulSilver… share a tab (one list if they agree, else one per game); third versions, hacks and fan games get their own. One row of tabs that slides to keep the picked one in view; it sits joined on a box listing its places in two columns (the page scrolls if long). Details: Down to it, ◀▶ games; or click. Tested on Ditto (11 tabs) and Gloom |
| Opened-out details: a page of its own | ✅ | Clicks on it don't close it (only Less / X / B); wheel and ▲▼ scroll it, following the focus; the whole move list and Found In box shown. Checked by screenshot (Charizard, Pikachu) |
| Move info card (Dex moves, Bank Pokémon's moves) | ✅ | A or click. `data/move_details.tsv` (tools/gen_moves.py, PokeAPI's game-ripped data): stats per Gen 3 / 4 / 5 / today (Tackle 35 → 50 → 40 unit-tested), class by type in Gen 3, the game's own text; the game's ROM numbers win ("Numbers read from HeartGold"). Bank: → onto moves, ▲▼, A. Checked by screenshot |
| Data read from your games | ✅ | Names, stats, types, learnsets, moves, entries and places from GBA, DS, 3DS (X / Y, ORAS, Sun / Moon, USUM and hacks: their RomFS archives) and Essentials games (incl. Lazarus, monomyth; without PBS files, from their compiled Data: GS Vitro, Rejuvenation), cached in `~/.local/share/lantern/dex/`. Read from X, Y, Y Legacy, Omega Ruby, Sun (its 302 Alola Dex entries; Moon its own). monomyth's entries come in its own Dex order, matched through its species-to-Dex table (310 of 310, spot-checked). Not: compressed .zcci, 3DS places, GBA hacks' place names (shown as areas), learnsets of Essentials games up to v18 without PBS (GS Vitro), Heartfelt Gold's learnsets |
| A Dex per hack / fan game; hacks in the main one | ✅ | Made by itself for every hack or fan game added; one Lantern can't read takes its base game's official species (Light Platinum). Y Legacy's Dex checked by screenshot (4 of 721 caught). Main one counts ticked games (official by default); hacks / fan games with species of their own or changed types / stats (vs. Gen 3–9 official data) are ✕, own Dex only. Checked on 17 cached games: all official ones and Boundless Black 2 agree. Essentials: add-on pokemon_*.txt read, metrics files skipped (Chaos Origins: 9 own species, was 43 with repeats) |

## Event gifts

| Feature | Status | Notes |
|---|---|---|
| Gen 4 / 5 Wonder Cards (Saves → Event gifts, `lantern --gifts` / `--send-gift`) | ✅ | PKHeX's database (590 Gen 4 + 709 Gen 5) plus your files in ~/Games/Lantern/Gifts; only cards the game can take |
| WC6 (X/Y, OR/AS) and WC7 (SM, USUM) | ✅ | Volcanion into Alpha Sapphire, Marshadow into Ultra Sun; games load the saves |
| Gift details: sprite, shininess, level, trainer, item, nature, ball, moves | ✅ | Every "Shiny…" card reads as shiny (unit-tested). Panel not yet checked by eye |
| Secret Key, Member Card, Oak's Letter (Platinum); Liberty Pass (Black / Blaze Black) | ✅ | Liberty Pass into Black and Jirachi into HeartGold load in-game |
| Collecting from the deliveryman | 🟡 | Written as PKHeX does; not collected yet |
| Cute Charm shinies (DPPt, HGSS; game menu → Misc.) | ✅ | Sets the hidden Secret ID for one of 20 groups; TID unchanged, Pokémon re-owned, undoable, backed up. Tested on save copies, not in-game |
| Gen 3 events | ❌ | |

## Library and setup

| Feature | Status | Notes |
|---|---|---|
| Drag and drop to add games | ✅ | One file opens the usual confirm screen, several are added together; elsewhere than the library a toast says where to drop. Tested with LANTERN_TEST_DROP (one and two GBA files) |
| Folder sanity check | ✅ | A game whose .exe sits loose in home / Downloads / Desktop etc. is refused; a folder holding several games, ROMs / archives or over 10 GB asks before it's moved whole ("Go back" first); batch adds skip such folders. Tested with mock folders |
| Automatic setup on Add Game or drop-in | ✅ | Recognises the game and reports what's ready. 3DS .cia packages are refused: decrypted dumps only |
| First launch writes library.toml | ✅ | Finds cores (RetroArch Flatpak / native / Steam, system) and Lantern's ROM folders |
| Game folders (Settings → Game folders) | 🟡 | EmuDeck / RetroDECK folders found every start (home or SD card), folders added by hand, hide / remove; searched 3 levels down, skips media folders. Unit-tested (walk, memory); not yet run on the Deck |
| Zipped games in game folders | 🟡 | A zip / 7z with one game is unpacked once into the data folder's `unpacked/`, again when the archive changes. Not yet run on the Deck |
| SD card games while the card is out | 🟡 | Remembered in `found-games.toml`; library says "SD card not inserted", starting one says to put it in. Unit-tested; not yet run on the Deck |
| Empty library screen | ✅ | How to add games, a clickable Add Game button, hints (Add Game, Saves, Quit). Screenshotted on a fresh install; N opens Add Game |
| Shares saves with RetroArch (EmuDeck, RetroDECK, PokeDaisy) both ways | 🟡 | Main save ↔ RetroArch `.srm` / `.sav` by ROM or zip name; newest wins, the other backed up; at start, on every save, Bank scans, Drive sync. Unit-tested (sync, paths); not yet run on the Deck |
| Continues saves from DeSmuME, mGBA (sharing off: RetroArch too) | ✅ | Copied; originals only read |
| `lantern --setup`, `--doctor`; startup warning when a game can't start | ✅ | |
| Shelves (official / hacks / fan games) | ✅ | |
| Game menu: Play · Save ▸ · Misc. ▸ · Manage ▸ | ✅ | Misc.: Event gifts, Cute Charm, Bank, Route guide, Controls. Manage: Find artwork, Show file, Rename…, Remove… |
| Rename a game | ✅ | Play time, profiles, controls and art follow; duplicates refused |
| Remove a game, asked twice | ✅ | Library only, or file to the Trash; saves never deleted; ends on "No, keep it" |
| Add Game: auto-detect, file explorer, several at once | ✅ | Places sidebar, columns, Show / Sort; tick files (X / Space) or a whole folder (Y / P), "Add N ticked", or A on a file adds the ticked ones with it. Tick all screenshot-checked on a folder of 5 DS games; A with files ticked checked (2 GBA files added) |
| Unpacking zip / 7z / rar: unpackers on the computer, progress, cancel, warnings | ✅ | Uses 7-Zip (7zz / 7z / 7za), unrar, bsdtar (macOS / Windows tar) or unzip when found (PATH, Homebrew, Program Files), else Lantern's own; a failed unpacker falls through to the next. Bar in the interface style with size, % and time left; B / Cancel stops it and removes the half-unpacked files (killed helper; Lantern's own 7z / zip mid-file, rar between files). ⚠ before an archive or ticked batch over a minute or 2 GB. Unit-tested against 7-Zip, bsdtar, unzip and Lantern's own; cancel and the bar screenshot-checked (Lantern's own and 7-Zip, Pixel and Lantern styles); Mac and Windows unpackers untested |
| Adding a DS game through art picking | 🟡 | Full flow not confirmed |
| Patches: IPS (also IPS32, EBP) / UPS / BPS / xdelta, from a zip / 7z / rar, onto an existing title or a new one | ✅ | Replace keeps saves and the clean ROM. Tested with Blaze Black; also `lantern --patch`. UPS and IPS32 unit-tested; UPS and BPS find their clean ROM by checksum |
| 3DS patch sets (e.g. Y Legacy) | ✅ | Native: checks the clean game's hashes, applies BPS + GARC, writes a new .cxi. Y Legacy 1.1.0 in 16 s; boots. Needs a cartridge dump |
| Art: offline scan, picker (Cover / Background / Logo), SteamGridDB, TheGamesDB, Bulbagarden, libretro-thumbnails | ✅ | Exact-title matching so hacks never win. SteamGridDB online search 🟡 not confirmed end to end |
| Poké Ball default covers | ✅ | ~220 title words pick a ball (Blue → Great, Black → Luxury…); else by title hash |
| Themes (Settings → Theme…) | ✅ | Presets Grass, Fire, Water, Electric, Ice, Ghost, Steel, Fairy, Dragon (with a perching, flying dragon, both built-in outlines so every computer shows the same one), or Custom: selection, title, chips, palette, pictures, background, amount, motion. Drawn in code; also over the pause menu. Retro palette |
| Interface styles (Settings → Theme… → Interface style) | 🟡 | Lantern, Pixel art, RGB split, Sci-fi HUD, Cyberpunk, Organic, Glass, each with its palette (Arcade, Chroma, HUD, Neon, Grove, Glass); panels, selection, headings, background, scanlines. Type themes' selection edges go round the style's own highlight; both are drawn last, unclipped, over bars and neighbouring pictures (under dialogs). Glass: whatever is behind each shape is blurred (most under big panes, less under controls and the selection) under a thin tint, soft corners, light rims; the picked game card gets a rim, menus no drop shadow; selection is clear glass (bright rim, light text). Screenshotted on library, route guide, Bank, Settings, pause menu; not yet on every screen |
| Sprites decoded a few per frame | ✅ | Dex, Bank and route guide decode at most ~6 ms of sprites per 16 ms; fast Dex scrolling went from ~215 ms frames to ~20 ms (debug build, `LANTERN_DEBUG`) |
| Scales to window size | 🟡 | Layout ≥1500 logical px wide: narrower windows scale down and centre vertically, backgrounds full-bleed. Checked at 900×700 (`LANTERN_VIEW`); in-game panel untested |
| Settings with dropdowns; Import console files… | ✅ | Finds keys / BIOS / firmware by name, checks contents, copies to Lantern and ~/Games/Lantern/System Files; replaced files kept as `.old-<date>`; keys never shown |
| Settings → Emulator cores… (per-core options) | ✅ | Options read from each core without running it (or from its last game, in `core-options/`); dropdowns write `[core_options]`, default removes the line; Reset to defaults. PokéDaisy cores add a HUD Shown / Hidden row (their `settings.ini` `hud=`), tested writing it. Screenshotted on mGBA-based, melonDS-based and Azahar cores; a change saved and restored |
| Settings → Guide | ✅ | Controls per screen (library, playing, Bank, Dex), drawn like the hints; Nuzlocke, Discord, shiny hunt; where files live |
| Save export / import (zip / 7z / rar, folder, file; .sav .srm .dsv .dsz .gz .sa1 .rxdata) | ✅ | 7z / rar unpacked to a scratch folder, read, removed. gzip unpacked and DeSmuME footer cut whatever the name; ROM code in the name picks the game ("SS IPGE" → SoulSilver). Unit-tested; a real 512 KB SoulSilver .dsz checked |
| Everything kept in ~/Games/Lantern (`lantern --tidy`) | ✅ | Moved from Downloads, copied from elsewhere |
| Lantern folder move for older installs | ✅ | Asked once (A move, B keep, Esc later); also Settings and `--move-to-lantern-folder` / `--keep-folders`. Renames only, backs up library / art tomls, updates Steam shortcuts. Tested on 176,796 files (276 GB), none lost |
| Log and freeze watchdog (`lantern --log`) | ✅ | `~/.local/share/lantern/logs/lantern.log`: screens, slow frames / steps, panics. A 2 s freeze logs where the main thread is stuck (and all stacks with gdb / eu-stack). Tested with LANTERN_TEST_STALL |
| Updates | 🟡 | Manual: Settings → Check for updates. Git checkouts pull and rebuild; releases need signed GitHub Releases (RELEASING.md); release CI hasn't run yet |
| App icon (anglerfish, assets/icons/lantern.svg) | ✅ | Window, installers, launcher |

## Steam Deck

| Feature | Status | Notes |
|---|---|---|
| Runs on SteamOS | ✅ | Built on Ubuntu 22.04 for its glibc; installed in ~/Applications/Lantern |
| Non-Steam game with art, in the Emulation collection | ✅ | Added through Steam's API, no restart |
| Controls without the Steam button | ✅ | Pause = both stick clicks (also over PC games); R3 fast-forward, L3 route panel |
| 1280×800 | ✅ | Checked by screenshot |
| Wine games | ❌ | SteamOS has no Wine; would need Proton |

## PC fan games

| Feature | Status | Notes |
|---|---|---|
| Launch through Wine / native | ✅ | |
| Lantern's menu over the game (Guide or Back + Start), paused; speed-up 2×–8× | ✅ | Unbreakable Ties, Rejuvenation |
| Route info: where you are | ✅ | Unbreakable Ties |
| Route info: party and wild Pokémon | 🟡 | Essentials and Rejuvenation; not seen outdoors yet |
| Route guide from the game's files (library) | ✅ | Every Essentials version: Data/encounters.dat (up to v18 and v19+) or PBS/encounters.txt (both layouts); place names from the game's map-name list (english.dat first), PBS/map_metadata.txt, Data/MapInfos.rxdata or encounters.txt's comments; forms read as their species. Read from all 6 on hand (Axon, Z, GS Vitro, Unbreakable Ties, Rejuvenation, Chaos Origins: 35–127 places each); Rejuvenation and GS Vitro screenshotted. The Dex takes its places from it |
| F10 opens the menu | 🟡 | Controller always works |
| Soft reset from Lantern's menu; the game's own reset key off | 🟡 | Rejuvenation's mkxp-z reset on Guide (Lantern's menu button), so mkxp.json gets `enableReset: false` (F12 too). Hook's pause and reset tested headless in Rejuvenation; Guide gate read from its mkxp-z build, not yet pressed on a pad |
| Menu over the game on Hyprland | 🟡 | Takes the game out of fullscreen, focuses and raises Lantern's window, then refocuses the game and restores its fullscreen on resume (Lua dispatchers, plain ones on older Hyprland). Dispatch syntax checked on 0.57; not yet tried with a game on screen |
| Axon, Pokémon Z, GS Vitro (mkxp-z on Ruby 1.8) | 🟡 | Their Game.exe is one mkxp-z build on Ruby 1.8, which loads the hook: Axon wrote its state at the title screen, Z its map. Not yet seen in a battle |
| RPG Maker XP's own player (GameOld.exe, Game_Vanilla.exe) | 🟡 | Can't load the hook; when the game has an mkxp-z build beside it, that one starts instead. Unit-tested with mock files |
| Gamma Emerald | 🟠 | Menu + quit only (Unreal Engine, not RPG Maker) |
| Undo the hook everywhere | ✅ | `lantern --pc-unhook` |

## Save sync ([docs/SYNC.md](docs/SYNC.md))

| Feature | Status | Notes |
|---|---|---|
| Google Drive sync of battery saves (game menu → Misc. → Sync saves, or Settings → Google Drive saves) | 🟡 | Device-code sign-in (works in Game Mode) with a tap / click button that opens google.com/device and copies the code, `drive.file` scope, newest file wins, local copy backed up before it's replaced. Saves in a folder per game; older loose saves moved in. Two-device round trip run against real Drive (temp devices: main + profile save, times kept, loose-save move); not yet on a Steam Deck or Mac. Looser matching (title / folder / file name ignoring case, accents, "Pokémon", region tags; then official game id): unit-tested, not yet against real Drive |
| Import a save from Google Drive (Saves screen): any synced save, or a file by share link | 🟠 | Builds; link parsing unit-tested. Not yet run against real Drive (the build sandbox can't reach Google) |
| RAR archives (Add Game, patch downloads, save import, console files) | ✅ | Bundled unrar library, no helper program. Tested: RAR5 plain, solid, 5-part (from part 3), RAR4, Unicode names; password-protected and corrupt files give clear errors |

## macOS

| Feature | Status | Notes |
|---|---|---|
| Setup guide in the README (collapsible: Linux, Steam Deck, macOS, Windows, cores, games, console files, saves, Drive sync, troubleshooting) | ✅ | Checked against the code and release workflow |
| macOS app (.app / .dmg, arm64 cores) | 🟡 | Built and published (v0.1.0 unsigned: "damaged" on download; v0.1.1 ad-hoc signed with JIT / library entitlements, verified in CI); dylib cores, ~/Library paths, Hiragino fallback font, Finder for “Show the file”, forward-compatible GL 3.2–4.1 for Azahar. Not yet run on a Mac |

## Windows

| Feature | Status | Notes |
|---|---|---|
| Windows packaging | 🟠 | Fonts, folders, Trash, native PC games and SDL in place (simaanc); needs Windows core builds |

## Your console files

Kept in `~/Games/Lantern/System Files/` (with a README and SHA1SUMS) for any emulator;
Lantern uses its own copies in `~/.config/lantern/`. Add more with Settings → Import
console files…. The Gen 7 save-signing key is built in (from PKHeX). Lantern doesn't decrypt games or remove copy protection.

| File | Used for |
|---|---|
| `ds/bios7.bin` | Kept for the DS core |
| `ds/bios9.bin` | Kept for the DS core |
