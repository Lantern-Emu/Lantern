# Lantern — features and how complete they are

Last updated: 2026-12-02

✅ done and tested · 🟡 built, not yet tested in real use · 🟠 partly done · ❌ not started

## Playing games

| Feature | Status | Notes |
|---|---|---|
| Built-in GBA / DS emulation (PokeDaisy cores) | ✅ | |
| Built-in 3DS emulation (Azahar) | ✅ | Ultra Sun, Alpha Sapphire, X, Sun boot |
| Menus stay intact after quitting a 3DS game | ✅ | Lantern rebuilds its window after a 3DS game |
| DS screens side by side or stacked; "Swap DS screens" hotkey (L3 / F3) swaps them | ✅ | |
| Raw DS dumps unscrambled with your own `bios7.bin` | ✅ | Platinum and Black 2 fixed and booting; originals kept as `.secure-area.bak` |
| Encrypted 3DS games decrypted with your own `aes_keys.txt` | ✅ | X (+ update 1.5) and Sun (+ update 1.2) done |
| 3DS games that use seed encryption (Pokémon Sun) | ✅ | Uses your `seeddb.bin` |
| Pause menu: save/load state, reset, set as artwork | ✅ | |
| Fast-forward (2×, 3×, 4×, 8×, Max; hold Tab) | ✅ | |
| Option descriptions with shiny-hunting notes | ✅ | |
| Shiny hunt: 2, 4, 6 or 9 copies of the game at once (Pause → Shiny hunt) | 🟡 | Each copy runs its own copy of the core on its own thread and gets your buttons 7 frames later than the one before, so resets land on different random numbers. Copies start from a snapshot, never write your save and play no sound; "Keep game N" carries a copy into the real game. DS shows top screens only (toggle). Not for 3DS. Tested: 9 HeartGold copies run and keeping game 3 works; not yet tried on a real shiny hunt |
| Save profiles (several saves per game, ★ favorite) | ✅ | |
| Start a new save from the game menu (Save ▸ → ＋ Start a new save…), and save nicknames (Saves → Nickname…) | 🟡 | A new save starts the game fresh in its own profile and asks you to name it; nicknames are kept in profiles.toml and shown in place of the profile's name. Built; not yet played through |
| Long messages shown in a box until dismissed | ✅ | |
| Controller hold-to-repeat in menus | 🟡 | Not tried with a real controller yet |

## Controls

| Feature | Status | Notes |
|---|---|---|
| Emulator cores' own shortcuts removed | ✅ | Cores only get the buttons the real console has (no L2/R2/L3/R3 on GBA / DS, no L3/R3 on 3DS), so their screen-swap / touch-mode buttons never fire |
| Built-in layouts true to each console, for the detected controller | ✅ | Xbox / PlayStation / Nintendo pads recognised; face buttons by letter or by position (Auto picks per pad). Tested: no clashes on GBA, DS, 3DS for keyboard and controller |
| Lantern hotkeys, keyboard + controller, combinations allowed | ✅ | Pause menu (Guide / Esc), fast-forward hold (Tab) and on/off (both sticks / `), soft reset (Guide + Start / Ctrl+R), save / load state (Guide + RB / LB, F2 / F4), route panel (R3 / H), swap DS screens (L3 / F3), full screen (F11) |
| Settings → Controls: rebind anything by pressing it | 🟡 | Clashes shown as you set them; "none" and "default" per row. Built and screenshotted; rebinding not yet tried with your controller |
| Controls for a single game | 🟡 | "Settings for" dropdown on the Controls screen; game changes override All games. Applied when the game starts |
| Button hints use your controller's names (Circle, +, Home…) | ✅ | |
| Windows packaging | 🟠 | Groundwork in (simaanc): built-in fonts, cross-platform folders and Trash, PC games run directly on Windows, SDL linked in for release builds. Still needs Windows builds of the emulator cores |
| Updates | 🟡 | Manual only: Settings → Check for updates → Update now → Restart (never automatic); `lantern --check-update` / `lantern --update` from a terminal. Copies built from a git checkout update from it (fetch main, fast-forward, rebuild, swap the binary; works with the private repo). Release builds update from signed GitHub Releases (`--features updater`; Linux as an AppImage); release CI in `.github/workflows/release.yml` needs the signing key (RELEASING.md) and hasn't run yet |

## Route guide and in-game panel

| Feature | Status | Notes |
|---|---|---|
| Wild Pokémon for every official game, FireRed → Ultra Sun (grass, water, fishing, gifts…) | ✅ | Built in, offline (PokeAPI data). PokeAPI's place-less “?” entries (Ranger egg, Colosseum bonus disc) are left out |
| Follows location + party live: FireRed, HeartGold, Black | ✅ | |
| Live tracking: Platinum, Black 2, LeafGreen, Emerald, Ruby/Sapphire, SoulSilver, White (2) | 🟡 | Platinum addresses are for a later revision than your copy |
| 3DS games | 🟠 | Lists work; you pick the place in the pause menu (no live tracking) |
| Hacks read from their own files: Blaze Black, Heartfelt Gold | ✅ | Hack-specific Pokémon names included |
| Unbound wild-Pokémon lists | 🟠 | All 165 areas read; place names need you in the game world (untested) |
| Hide / show (H, right-stick click, Settings) | ✅ | |

## Nuzlocke and battle panel

| Feature | Status | Notes |
|---|---|---|
| Nuzlocke run tracking (Pause → Nuzlocke), kept per save profile in ~/.local/share/lantern/nuzlocke. Guide: docs/NUZLOCKE.md | 🟡 | Your party when the run starts is the starting team. Catches are filed under their place; the first wild battle in a place uses it even if you don't catch it; gifts don't use a place. A Pokémon at 0 HP is dead (with place, level and the Pokémon it faced); the whole party down ends the run. Dupes clause (evolution families, from PokeAPI via `tools/gen_battle.py`) and shiny clause, each switchable. Unit-tested and tried in the app on FireRed and Platinum; not yet played through a real run. A Pokémon taken out of the PC counts as a gift; a catch sent to a full party's PC shows as "met, not caught". Games without battle reading (Ruby / Sapphire, Gen 5) count every new Pokémon as caught where you stand and can't see failed encounters |
| Battle panel beside the game: the opponent (types, HP, legendary, shiny), its weaknesses / resistances / immunities, how your moves land and how its moves land on you (STAB marked), a trainer's whole team, and in a Nuzlocke whether you may catch it | 🟡 | FireRed and Platinum checked in battle (`lantern --probe`); LeafGreen shares FireRed's addresses; Emerald addresses from the decomp, not yet checked; HeartGold / SoulSilver use the same method as Platinum (battle overlay 12; the overlay table was found in HeartGold) but haven't been seen in a battle. Trainer vs wild read from the game, checked only on wild battles. Type chart follows the generation (no Fairy before Gen 6, Steel resisting Ghost and Dark). Not yet: Gen 5, Ruby / Sapphire, GBA hacks, 3DS, level caps |
| Discord status (Rich Presence): Settings → Discord status (Off / Game only / Game, place and battles / Everything, team included) and Settings → Discord app ID | 🟡 | Talks only to the local Discord app (Unix socket, incl. Flatpak / Snap / Canary / Vesktop paths; Windows named pipe). Shows the game, elapsed time, place, battles, Nuzlocke deaths, team size "(5 of 6)", the lead's sprite (PokeAPI on GitHub) and the whole team on hover. Updates at most every 5 s, retries every 20 s, clears on quit. Tested against a pretend Discord socket (unit test, and the real app in a sandbox); not yet seen on a real Discord profile; Windows pipe untested. Needs a Discord application the player makes once. PC fan games and the library screen don't show a status yet. Guide: docs/DISCORD.md |
| `lantern --probe CORE ROM STATE OUTDIR SCRIPT` (developer tool) | ✅ | Runs a game headless from a save state or battery save, pressing buttons from a script; writes screenshots, RAM dumps and what the tracker and battle reader see |

## Poké Bank

| Feature | Status | Notes |
|---|---|---|
| Reads the favorited save for each game | ✅ | |
| Rescan changed saves (X) / Force rescan (Y) | ✅ | |
| Long lists scroll (games, Pokémon, actions menu) with scroll bars; only visible rows clickable | ✅ | |
| Game-list sections (Lantern Bank, Official games, ROM hacks, …) open and close like dropdowns | ✅ | A or a click on a heading toggles it; Left closes, Right opens. Closed ones show how many games they hold and stay closed between visits (settings). Opening the Bank on a game opens its section. Tested with screenshots |
| Filter (View / V, or click the filter line) with dropdowns: Game type, Pokémon type (#1–#807), IVs (how many are 31), EVs (none / some / 510), Level, Nature, Other (Shiny only, Hide eggs), Clear | ✅ | Ticks in one dropdown widen the match, dropdowns narrow it. Filter and open dropdowns remembered (settings). Heading says how many match; every game's count follows the filter. Types come from the USUM species table. Tested with screenshots |
| Fakemon sanity check: species names from fan games and hacks are matched against the official list (#1–#1025, `data/species.tsv` from PokeAPI via `tools/gen_species.py`) | ✅ | An official name gets its National Dex number, any other name gets none (shown #???), a bare number must be a real one. Handles Essentials NIDORANfE/mA and Gen 3 names cut to 10 letters. Unit-tested; no change on the current saves (the fan games with fakemon have no saves yet) |
| Type badges in the filter | ✅ | Lantern's own coloured badges (not the games' artwork) |
| Pokémon sprites in the detail panel, read from the player's own games on scan | 🟡 | GBA (FireRed and hacks built on it: table pointers at 0x128–0x134, else a ROM search), Gen 4 DS (by header code ADA/APA/CPU/IPK/IPG; unscrambled sprite sheets), Gen 5 DS (header code IRB/IRA/IRE/IRD; the still 96×96 front picture, LZ11), Essentials fan games (Front / Front shiny, Battlers/###, Rejuvenation folders). Shinies use shiny palettes. Cached as PNGs in ~/.local/share/lantern/sprites (works offline after the first scan); games with no reader (3DS) borrow the species' sprite from another game. `lantern --bank-sprites` reports coverage. Not yet: Unbound's Gible slot. 3DS box icons parked: in X they're likely romfs a/0/9/3 (945 LZ11 CLIM entries, 40×30, format 7), but only the first 8 rows decode, so the format isn't understood yet; Sun not searched |
| Import your own PokéSprite zip (Settings → Import console files…, or `lantern --import-pokesprite <zip>`) | ✅ | Box icons (normal and shiny, #1–#905) go to ~/.local/share/lantern/pokesprite; used after the Pokémon's own game and before borrowing, or before the game's sprite with Settings → Poké Bank pictures → PokéSprite icons first. Only PNGs in pokemon-gen8/regular and /shiny named after a species are read, decoded and saved under Lantern's own names. Lantern never ships the images (they're © Nintendo/Creatures/GAME FREAK) |
| Read FireRed, HeartGold, Heartfelt Gold, Black | ✅ | |
| Read Black 2 | 🟡 | Same format as Black; no save yet |
| Read Ultra Sun, Alpha Sapphire, X/Y, Sun/Moon | ✅ | Party and boxes verified |
| Read Unbound | 🟠 | Party only; PC boxes not readable yet |
| Store Unbound Pokémon in the bank (and from there into other games) | ✅ | Its own species and move numbers are matched to official ones from its ROM (731 of its moves, every Gen 1–7 one; Gen 8+ moves can't be stored); becomes a Gen 5 Pokémon, or Gen 6 / 7 when its species or moves need it. Keeps the level the game shows; held items aren't kept. Tested: your Gible stored, then converted to Gen 4 / 5 / 6 / 7 and read back intact |
| Read Essentials fan games | ✅ | |
| Read + write Platinum, Diamond/Pearl | 🟡 | Layout matches PKHeX exactly and passes a made-up-save test; confirm once you save Platinum in-game |
| Read Gen 1/2 | ❌ | |
| Works out unknown saves on its own (new games, hacks with new header codes or moved layouts): `lantern --analyze-save FILE [--import]`, and automatically in the Bank on every scan (normal or forced) for any game whose own reader can't make sense of its save, including PC games (looks for save files in the game folder and Wine prefix) | ✅ | Fingerprints the save family (Gen 3 sectors, learning the signature; Gen 4 footers; Gen 5 checksums; 3DS block table; Gen 1/2 checksums) and tries every known layout; if none fits cleanly, scans the file for Pokémon (checksum + sanity checks, party told apart by its stats). Tested: scanning finds exactly the same Pokémon as the known layouts on FireRed, HeartGold, Heartfelt Gold, Platinum, Black, Ultra Sun, Y Legacy; Unbound's party found with no ROM; nothing found in random data or a ROM. Y Legacy now readable in the Bank. Read-only: Pokémon can be copied into the bank, the save is never written. CFRU Pokémon (Unbound) are shown but can't be stored (their species numbering lives in the ROM) |
| Transfer + convert between FireRed, HeartGold, Heartfelt Gold, Black | ✅ | All 10 pairs round-trip; games accept the edited saves |
| Transfer into Black 2 | 🟡 | Uses Black's tested writer |
| Transfer into Platinum / Diamond / Pearl | 🟡 | Same converter as HeartGold; waiting on a real Platinum save |
| Transfer into X/Y, Omega Ruby / Alpha Sapphire (from FireRed, HeartGold, Heartfelt Gold, Black, Black 2, Platinum) | ✅ | Converted the official way (Poké Transporter rules); one-way like the real games. Tested: 5 Pokémon copied into Alpha Sapphire and the game loads the save |
| Transfer into Sun/Moon, Ultra Sun/Ultra Moon | ✅ | Saves are re-signed (MemeCrypto, ported from PKHeX with its save key, built in). Re-signing your untouched Ultra Sun save reproduces the game's own bytes exactly. Tested: 5 Pokémon from FireRed, HeartGold, Heartfelt Gold, Black and Alpha Sapphire into Ultra Sun; the game loads the save |
| pokeemerald-expansion hacks (Lazarus): read, store, write | ✅ | Spotted automatically (species by National Dex). Their Pokémon are kept as they are ("pk3x"), so Gen 8 species (Arctovish, Snom…) can be stored too; into official games they convert like Unbound's (Gen 5–7, items dropped). Pokémon can be put into the hack's PC boxes: as they are from expansion hacks, or from official games through Gen 3 (renumbered, ball and ability moved, item dropped). Tested on copies of your Lazarus save with the Bank self-test (incl. Arctovish there and back), and the game loads the edited save |
| Regional forms in expansion hacks (Hisuian Zorua…) | 🟠 | Shown and stored as they are, and go back into expansion hacks; not converted for official games |
| Gen 4+ Pokémon into expansion hacks | 🟠 | Only what fits Gen 3 (species up to #386, Gen 3 moves) so far; a direct Gen 5–7 → expansion converter would lift that |
| Transfer into Unbound | ❌ | |
| Games sorted by origin: Lantern Bank, Official, ROM hacks, Fan & custom, Nothing to read yet; by generation inside each | ✅ | Uses the library's shelves, so Heartfelt Gold / Y Legacy / Unbound sit with ROM hacks |
| Copy / move: pick the action first (Copy to a game…, Move to a game…), then the game | ✅ | The game list shows where each comes from (“Official · Gen 4”), games that can't take it last with the reason. Detail panel lists only games it fits, plus one line for fan games Lantern can't check |
| Compatibility checks with reasons before writing | ✅ | |
| Backups before every read and write | ✅ | |
| Event gifts (Wonder Cards) for DS games: Saves screen → Event gifts, or `lantern --gifts` / `--send-gift` | ✅ | PKHeX's official event database bundled (590 Gen 4 + 709 Gen 5 cards) plus your files in ~/Games/Lantern/Gifts; only cards the game can receive are listed |
| Gift details: the highlighted gift shows its sprite, shininess (always / never / usual odds; Gen 4 "decided when received"), level, trainer and ID ("Your trainer" when the card uses yours), held item, nature, ball and moves | ✅ | Read from the cards (PGF shiny byte 0x37; WC6/7 0xA3, fixed PIDs checked). Every "Shiny…" card in the databases reads as always shiny (unit-tested). Sprites come from the Poké Bank's sprite system and are prepared when a game's gift list opens, for any game; `lantern --gifts "<game>"` lists the cards and reports sprite coverage (Platinum 108/108, Black 258/258, X 401/401). Gen 4 titles decode with the full DS character table (Japanese kana, Korean Hangul, full-width), and Japanese / Korean text is drawn with the system's CJK font when one is installed (Lantern ships none). Panel not yet checked by eye |
| Special-event keys: Secret Key (Rotom), Member Card (Darkrai), Oak's Letter (Shaymin) for Platinum; Liberty Pass (Victini) for Black / Blaze Black | ✅ | Tested: Liberty Pass into Black and Jirachi into HeartGold, both games load the edited saves |
| Collecting a gift from the in-game deliveryman | 🟡 | Written exactly as PKHeX does; not yet collected in a playthrough |
| Cute Charm shinies (Diamond, Pearl, Platinum, HeartGold, SoulSilver): game menu → Misc. → Cute Charm shinies | ✅ | Sets the save's hidden Secret ID so one of the 20 Cute Charm shiny groups (Smogon's tables) is shiny; Trainer ID unchanged, your Pokémon re-owned (unless that would flip their shininess), lead checked, original ID can be put back, backup first. Tested on copies of real HeartGold, Heartfelt and Platinum saves (all groups write and read back); not yet tried in-game |
| Event gifts for X/Y, Omega Ruby / Alpha Sapphire (WC6) | ✅ | PKHeX's WC6 database bundled (only cards the game can receive are listed). Tested: Volcanion into Alpha Sapphire, game loads the save |
| Event gifts for Sun/Moon, Ultra Sun/Ultra Moon (WC7) | ✅ | PKHeX's WC7 database bundled. Tested: Marshadow into Ultra Sun, save signed and loaded by the game (collecting it in-game not yet tried) |
| Gen 3 events | ❌ | |
| Search by species or nickname (F or /, LB on a controller) | ✅ | Works with the filter |
| Rename Pokémon (actions menu → Rename…) | ✅ | Written into the save through the backed-up write; box Pokémon only. Tested on Gen 3/4 save copies |
| Forms (Alolan forms, Rotom, Giratina, Unown and more) | ✅ | Read from Gen 4–7 saves; form name, form types and PokéSprite form icons. Unit-tested |

## Steam Deck

| Feature | Status | Notes |
|---|---|---|
| Runs on SteamOS | ✅ | Built on Ubuntu 22.04 (glibc 2.34) so it runs on SteamOS's glibc; installed in ~/Applications/Lantern |
| Non-Steam game in Game Mode, in the Emulation collection, with cover / wide / hero / logo art | ✅ | Added through Steam's own API (no Steam restart). Art in assets/steam/ |
| Controls without the Steam button | ✅ | Pause menu = both stick clicks (also over PC games); R3 fast-forward, L3 route panel; swap DS screens from the pause menu |
| 1280×800 screen | ✅ | Library, Settings and game menu checked by screenshot at 1280×800 |
| Wine games on the Deck | ❌ | SteamOS has no Wine; would need Proton |

## Windows / PC fan games

| Feature | Status | Notes |
|---|---|---|
| Launch through Wine / native | ✅ | |
| Lantern's menu over the game (Guide or Back+Start), game paused | ✅ | Tested on Unbreakable Ties |
| Speed-up 2×–8× | ✅ | Measured on Rejuvenation |
| Route info: where you are | ✅ | Unbreakable Ties |
| Route info: party and wild Pokémon | 🟡 | Coded for Essentials and Rejuvenation's engine; not seen on an outdoor map yet |
| F10 opens the menu | 🟡 | Controller button always works |
| Axon, Gamma Emerald | 🟠 | Menu + quit only (not mkxp-z games) |
| Undo the hook in every game | ✅ | `lantern --pc-unhook` |

## Library and setup

| Feature | Status | Notes |
|---|---|---|
| Automatic setup when game files are added (Add Game or dropped into the game folders) | ✅ | Recognises the game from its header, decrypts 3DS packages (games added, updates/DLC installed), unscrambles raw DS dumps, then shows what's ready (route data, live tracking, Poké Bank). Tested with a scrambled DS dump and a 3DS update |
| Background pickup of waiting files (at startup, then every minute on the library screen) | ✅ | Handled files are remembered in `auto-done.txt` |
| `lantern --setup`: what's set up for every game | ✅ | Also says which save each game will use |
| First launch without a library.toml | ✅ | Writes one from the installed libretro cores (RetroArch Flatpak / native / Steam, system) and ROM folders (incl. EmuDeck's on the SD card). Tested on a Steam Deck |
| Saves from other emulators | ✅ | A game with no Lantern save continues the newest RetroArch / EmuDeck / DeSmuME / mGBA save for the same ROM (copied; the original is only read). Found your Lazarus save on the Deck |
| Shelves (official / hacks / fan games), mouse + keyboard | ✅ | |
| Game menu: A or a click on a game opens Play · Save ▸ · Misc. ▸ · Manage ▸ | ✅ | Save ▸ picks which save profile to play (becomes the ★). Misc. ▸ has Event gifts (games that take them), Cute Charm shinies (Gen 4), Poké Bank (opens on that game), Route guide, Controls for this game. Manage ▸ has Find artwork, Show the file in the file manager, Remove… (asked twice; the last question starts on “No, keep it”). Tested with screenshots in a sandbox, including a real remove-to-Trash |
| Route guide from the library (no need to start the game) | ✅ | Places on the left, wild Pokémon on the right. Official games, Black-based and FireRed-based hacks; HeartGold-based hacks still need the in-game guide |
| Add Game auto-detect (ROMs, patches, archives, 3DS packages, PC games) | ✅ | |
| Add Game file explorer: places sidebar (Home, Downloads, Games, ROMs, Patches, drives…), clickable path, Name / Kind / Size / Modified columns, Show and Sort dropdowns | ✅ | ◀ moves to places, B goes up a folder, Esc leaves |
| On-screen keyboard for Lantern's text boxes (titles, rename, Bank search / nickname, Settings keys) | ✅ | Opens under the box whenever one is typed in, keyboard or not; themed. Controller: D-pad / stick move, A type, B delete, X space, Y (or LB / RB) Shift, Start done. A real key lights its key; only one key lit at a time, plus Shift while toggled or held. Clickable. Never shown in games. Checked with screenshots (`LANTERN_SHOT_GAME=0 LANTERN_TEST_RENAME=1`) |
| Poké Bank sections (Official games, ROM hacks…) count the Pokémon in their saves, not the games | ✅ | Follows the filter and search, like the per-game counts |
| Pokédex in the Poké Bank (RB / D) | ✅ | All 1025 real species; greyed out until one is in a save right now (eggs don't count), coloured in when one is. Each shows number, types, generation, gender ratio, growth rate, and which saves hold it (count, shinies). A on a caught one shows them all in the Bank. Sprites come from your own games / PokéSprite, decoded in the background. Screenshot hook: `LANTERN_SHOT_GAME=0 LANTERN_SHOT_BANK=0 LANTERN_SHOT_BANK_DEX=1` |
| Pokédex filters, search and details | ✅ | Plain chips above the grid: Search (LB / F, on-screen keyboard), Pokédex, Games, Type (each type in its colour), Generation, Gender, Caught, ✦ Shiny (a toggle: only species with a shiny in a save, shown shiny), Clear. Y turns to the shiny sprite; each sprite is in colour when one like it is caught (the shiny one when a shiny is). Megas and regional forms are shown with PokéSprite's pictures. Type matchups use full type names. Details are compact beside the grid; X (or a click) opens them out (◀▶ previous / next): base stats + total (#1–#807), what it takes from each type (weak ×2 / ×4, resists ½ / ¼, immune), Pokédex entries read from your own games (same text grouped by game), your saves holding it, and where the official Gen 3–7 games have it. Entries are read once in the background and cached in ~/.local/share/lantern/dex/: GBA (FireRed, Emerald, Unbound…), Gen 4 / 5 DS (HeartGold, Platinum, Black, Black 2 and hacks) and Essentials games with PBS/pokemon.txt. Not read yet: Lazarus and monomyth (a different layout), 3DS games, Essentials games without PBS |
| Pokédex read from the games themselves | ✅ | For every GBA, DS and Essentials game in the library: species names, base stats, types, level-up moves, move data, Pokédex entries and places, found by their shapes (FireRed / Emerald / Unbound's 3-byte learnsets; HeartGold, Platinum, Black, Black 2 and hacks; Essentials PBS), cached in ~/.local/share/lantern/dex/. A new game fills in by itself. Lazarus (pokeemerald-expansion: one record per species, its layout worked out from well-known species) and monomyth (its own species order and record sizes, found by shape) read too; monomyth has no Pokédex entries in the ROM. Not read: 3DS games, Essentials games without PBS, Heartfelt Gold's level-up moves |
| Pokédex screen: filter chips (View / V jumps to them), a page of the grid at a time (LT / RT or PageUp / PageDown turn it, dots show where you are), picks up new games and re-read saves while open, shiny carousel (Y), one coloured tab per game for its entry and moves (LB / RB), collapsible scrolling level-up moves with type, category, power, accuracy | ✅ | X opens the details out; there ▲▼ go between the tabs, the moves header (A opens / closes) and the list. Checked with screenshots |
| A Pokédex per ROM hack / fan game, and hacks in the main Pokédex | ✅ | "Pokédex" chip: the main one or a hack's own (its species incl. its own new ones, its saves, its data). The main one counts the games ticked in its "Games" list, every game in the library by its home-page name plus Lantern Bank storage: official games are ticked by default (new ones too), hacks / fan games / Lantern Bank when ticked (kept in settings) |
| PokéSprite gen 8 icons for every Pokémon, at one scale | ✅ | Importing takes the whole pokemon-gen8 folder (1332 species and forms, shiny, female) under PokéSprite's own names; once imported the Bank and Pokédex use only those icons (a fan game's own Pokémon keep the game's sprite). All icons share one canvas, drawn whole at one scale and standing on one ground line, so a Charmander is smaller than a Charizard. Settings → Poké Bank pictures shows which is in use |
| Poké Bank tiles view and draggable scroll bar | ✅ | The View button (V on a keyboard) switches between list and tiles, also in the filter panel → View; Menu / Start (S / F1) opens the filter. Tiles show the Pokémon as a grid of tiles (level, shiny mark, held item); the D-pad moves around it. The list's scroll bar can be dragged with the mouse |
| Button hints beside what they do, Title Case labels | ✅ | The bottom bar keeps only the main actions (A / B, and the Library's Options, Add Game, Saves, Quit). The rest sit on screen: the Bank's search bar (LB), Filter (Menu), List / Tiles (View), Rescan / Force Rescan / Pokédex (top right); the Pokédex's View by its chips, LT / RT by the page dots, X More by the name, Y Shiny by the sprite, LB / RB by the entry tabs; the Library's Poké Bank and Settings by the clock. Each can be clicked. Buttons, menus, dropdowns and Settings rows read in Title Case ("Load State") |
| Button hints in the pad's own colours | ✅ | Face-button chips match the connected controller: Xbox green A / red B / blue X / yellow Y; PlayStation ✕ ○ □ △ symbols in their colours; Nintendo red A / yellow B / blue X / green Y; Steam Deck grey buttons with L1 / R1 / L2 / R2 and STEAM. Shoulders and triggers use each pad's names (L1, L / ZL…) |
| Button hints shaped like the controls | 🟡 | Every hint (bottom bar and on-screen) uses one drawer: face buttons round, bumpers as bars, triggers rounded on top, Menu / View / + / − / Share / Home / Guide as drawn icons (Guide a tapered X), arrows as a d-pad, keyboard keys as keycaps with a darker lip. Themed chip shapes (leaves, flames…) still wrap them. With a controller the Esc hint shows the Guide button (PS, Home, or L3 + R3 on a Steam Deck); keyboard only, it stays Esc. Not yet checked on every pad family |
| Button chip styles, Retro palette | ✅ | Settings → Button Chips: Controller colours, Monochrome (white), Dark, or Black with only the letter coloured. Chip letters and symbols are centred on their ink. New Retro palette in an old handheld's screen green |
| Themes after Pokémon types, mixed your own way | ✅ | Settings → Theme… opens its own page with a live preview. Presets set everything at once with a matching palette: Grass (vines with leaves, tendrils, buds and flowers; leaf chips; falling leaves), Fire (flickering flames and embers; flame-crowned chips), Water (rippling light and rising bubbles; bubble chips), Electric (re-striking lightning with forks and sparks; pointed chips), Ice (frost rim, ice-crystal clusters, snowflakes; cut-crystal chips; snow), Ghost (glowing wisps and a peeking ghost; bobbing ghost chips; fog), Steel (polished chain links with nuts at the corners and a glint running along; riveted steel chips; turning nuts), Fairy (beating hearts with a bow; puffy chips with a heart; hearts and sparkles). Dragon (pointed, striated dragon scales round the selection and under the title; scale-patterned chips; violet embers and Draco Meteor rocks streaking down with flaming tails; and one Garchomp: every 25 s or so it streaks in, lands on the title, the selected game and a button hint in turn, breathes, turns to face its next perch, crouches and launches in a fast arc with speed streaks, kicking up a dust cloud and a sonic boom, then flies off. It remembers where it is, so picking another game never resets it: picking other games along a row doesn't move it (it rides its card as the row scrolls, and stays on the title), but when the rows scroll up or down, or its card nears the screen's edge, it hops to a button hint, which stays put; on the hints at the very top of the screen it digs its claws in and hangs beneath them, swinging from its grip like a pendulum (a big swing as it catches hold, settling into a gentle sway), cracking the hint like glass, with shards of glass breaking off and tumbling down as it grabs, hangs and lets go (the cracks fade after); and it steers toward a perch that moves while it's in the air. It's the same size standing and flying; the flying shape is a silhouette the player chose (assets/garchomp-flying.png), the standing one made from the biggest Garchomp picture already read from your games, or PokéSprite's icon). Or mix the parts yourself (Custom): what grows round the selection, what runs under the title, the chip shape and colours, the palette, the Bank / Pokédex pictures, the background, the amount (Light / Normal / Lush) and the motion (Full / Calm / Still). Shapes are drawn in code with outlines, highlights and gradients; on dark palettes flames, sparks and glows add light, on light palettes they're painted. Settings rows scroll, and each is matched by name. The in-game pause menu (and the menu over PC games) uses the palette and the theme too: its background, drifting particles, the title flourish and the selected row |
| Poké Ball default covers | ✅ | A game with no cover gets a Poké Ball styled from its title (src/balls.rs `TABLE`, about 220 words: version names, colour and gem names, Kanto / Johto colour towns, space words like void and galaxy, elements and types): FireRed / Y → Poké Ball, Blue → Great Ball, Crystal → GS Ball, Ruby → Cherish Ball, Sapphire → Dive Ball, Pearl → Heal Ball, Black → Luxury Ball, White → Premier Ball, Moon → Moon Ball, Violet / purple → Master Ball, Ultra → Ultra Ball, X → blue, Gold / Silver / Emerald… → plain balls in that colour; dark / ocean / leaf / love… words pick Dusk, Dive, Friend, Love Balls. Titles with no colour word get a ball from the title's hash. The title is written under the button, and the background glows in the ball's colours |
| Same sprites everywhere, and item icons | ✅ | The Bank's list rows (a small icon per Pokémon), its detail panel (top right, beside the name), the Pokédex and the gift screen all draw sprites the same way, at one scale. PokéSprite's 1074 item icons are imported too and shown for held items (Bank rows and details, gift Pokémon) and item gifts; names match the games' spellings (Gen 3 "BlackGlasses", "Poké Ball", "King's Rock", "Secret Key"…) |
| Rename a game (Manage → Rename…) | ✅ | Play time, save profiles, per-game controls and fetched art move to the new name; saves and states follow the file. Empty names and names already in the library are refused |
| Add a patch: patch file or zip → an existing title or a game file → create a new title or override (patches picked through Add games… get the same choice) | ✅ | Library games are checked against the patch (made-for ✓ listed first). Replace keeps the game's saves and states and the clean ROM. Tested all three ways with Blaze Black on copies; also `lantern --patch` |
| 3DS patch sets (the Legacy patcher's format, e.g. Pokémon Y Legacy): folder, zip or 7z | ✅ | Done natively, offline (no makerom / downloaded tools): every file of the clean game checked against `_base_manifest.json` (SHA-256), BPS + GARC patches applied (each checked), result written as a new unencrypted .cxi with correct ExeFS / RomFS hashes and its own title + save. Tested: Y Legacy 1.1.0 onto your Y cartridge dump in 16 s; independent hash checks pass and it boots in the 3DS core. Needs a cartridge dump (.3ds / .cci); the eShop .cxi has a different exheader |
| Patch from a whole zip / 7z download | ✅ | Unpacked into ~/Games/Lantern/Patches/<download>/ and kept there; one patch inside is used directly, several are listed by name and folder to pick from (`lantern --patch` picks the one made for the game). Tested: Blaze Black zip → byte-identical to your existing Blaze Black build |
| Remove a game (game menu → Manage → Remove…), asked twice | ✅ | Library only, or also move the game file to the Trash (restorable); the final "Are you sure?" starts on "No, keep it". Saves, states and profiles are never deleted; library.toml.bak keeps the previous list. Tested both ways in a sandbox |
| Add several files at once (tick with Space / X / the box, then "Add N ticked") | ✅ | Each one gets the automatic setup; results listed together |
| Mouse: clicks only (hovering does nothing), wheel scrolls the list under the pointer, right-click = back | ✅ | One click on a game opens its menu; one click on a menu entry or button acts; in file and Pokémon lists the first click selects and a second click opens, like a file manager |
| Keyboard: Page Up / Page Down, Home / End in lists | ✅ | |
| Adding a DS game all the way through art picking | 🟡 | Full flow not confirmed |
| ROM patching (IPS / BPS / xdelta) | ✅ | |
| Art: offline scan and picker with previews | ✅ | |
| Art picker: Cover / Background / Logo buttons on each image (one image can fill several) | ✅ | Click, or ◀ ▶ and A |
| Art: online search (SteamGridDB, box art) | 🟡 | Not confirmed end to end |
| TheGamesDB artwork (optional free API key: Settings → TheGamesDB key) | ✅ | Box art (front), fan art and clear logos for GB / GBC / GBA / DS / 3DS games, searched by title on that console; used after SteamGridDB and before libretro-thumbnails, in Fetch Art and Add Game's online search. Exact title match only (ignoring accents and "Version"), so similarly named ROM hacks never win; titles ending in a number are also searched as "… Version N". Tried live: FireRed, Platinum, HeartGold, Black, Black 2, X, Ultra Sun and Unbound all matched; `cargo test tgdb_live -- --ignored` repeats it with your key |
| Bulbagarden Archives box art in Search the internet (no key) | ✅ | Official games only: files named "<game> <region> boxart" (English first, then other regions), so LeafGreen never shows for FireRed. Live: FireRed, Platinum, Black 2 and Ultra Sun found; Unbound correctly nothing |
| Settings (themes, SteamGridDB key, speeds, panel) with dropdowns | ✅ | 8 rows instead of 10; Add Game's Shelf and Copy / Move are dropdowns too |
| Long dropdowns in columns | ✅ | Every dropdown with 6 or more entries fills columns top to bottom, about five rows each, never wider or taller than the screen. Up / Down walk every entry; Left / Right jump a column in Settings, Controls, Add Game, the Pokédex and the pause menu |
| Settings → Import console files…: pick a zip, 7z, folder or single file | ✅ | Finds aes_keys.txt, seeddb.bin, boot9 / boot11 (3DS), bios7, bios9, firmware (DS) and gba_bios (GBA) by name, checks each by its contents (size / layout), and copies it into Lantern's folder and ~/Games/Lantern/System Files (SHA1SUMS refreshed). A different file already there is kept as `.old-<date>`; other files in the zip are left alone; key values are never shown. Tested with a zip of copies of your files: checksums match, and importing it again changes nothing |
| Pause menu tidy-up | 🟠 | Speed is a dropdown (Normal, 2×–8×, Max); Route guide and its panel are one row; DS Screens has Side by side / Stacked / Swap. Builds, not yet seen with a game running. "Controls for this game" still to do (needs Controls to open over a running game) |
| Save export / import (zip) | ✅ | |
| `lantern --doctor` health check | ✅ | |
| Log and freeze watchdog (`lantern --log`) | ✅ | ~/.local/share/lantern/logs/lantern.log: screen changes, frames over 500 ms, marked steps over 150 ms (with what they ran inside), panics with a backtrace. When no frame is drawn for 2 s it logs the screen and step the main thread is stuck in, and every thread's stack if gdb or eu-stack is installed (it lets only that tool attach, only then), then how long the freeze lasted. Tested with LANTERN_TEST_STALL |
| App icon: an original anglerfish with a glowing lure (assets/icons/lantern.svg) | ✅ | On the window (taskbar / alt-tab), in the installers (PNG + Windows .ico), and in your app launcher |
| Every library file kept in ~/Games/Lantern (`lantern --tidy`, also at startup) | ✅ | Moved from Downloads, copied from other folders. Fan games go in Fan Games/, the PokéSprite zip in Imports/ |
| Lantern folder: older installs asked before anything moves | ✅ | Installs from before ~/Games/Lantern are asked once at startup: A moves, B keeps the old ~/Games layout (remembered, never asked again), Esc asks next launch. Also Settings → Lantern folder, `--move-to-lantern-folder`, `--keep-folders`. Moving only renames (never copies or deletes), merges into folders already there, leaves anything whose name is taken where it is (the library keeps pointing at it), backs up library.toml / art.toml as `*.before-lantern-folder`, and rewrites only paths that moved; only Game Art the library uses moves. On Linux, Steam shortcuts to moved fan games follow (app ids kept, so Proton saves stay linked; waits while Steam is open). Log: ~/.local/share/lantern/lantern-folder.log. Tested on a real install (176,796 files, 276 GB: none lost, same inodes, every library and Steam path resolves) and in the window on a fake older install (A, B, relaunch) |
| Startup warning when games can't start (no core, no Wine) | ✅ | Also listed by `lantern --setup` |
| Save backups: newest 5 per game as files, older ones in older-backups.zip | ✅ | Settings → Save backups kept (3–50); nothing is deleted |
| Settings → Guide | ✅ | Controls for each screen (library, playing, Poké Bank, Pokédex), drawn like the hints (shaped buttons, keycaps), Nuzlocke / Discord / shiny hunt, and where every file lives |
| Japanese / Korean text | ✅ | Full Gen 4 character table; system CJK font loaded when needed |

## Your console files

Kept together in `~/Games/Lantern/System Files/` (3DS/, DS/, README with where each emulator wants them, SHA1SUMS), ready for any emulator. Add more with Settings → Import console files…. Lantern uses its own copies in `~/.config/lantern/` and falls back to that folder (tested with a fresh home). They stay out of Lantern itself. The Gen 7 save-signing key is built in (from PKHeX).

| File | Used for |
|---|---|
| `ds/bios7.bin` | Unscrambling raw DS dumps (done for Platinum and Black 2) |
| `ds/bios9.bin` | Kept for later; not needed by anything yet |
| `3ds/aes_keys.txt` | Decrypting 3DS games and updates |
| `3ds/seeddb.bin` | Seed-encrypted 3DS games (used for Pokémon Sun) |
| Emulator cores included in release builds (mGBA, Gambatte, melonDS, Azahar) | 🟡 | `tools/fetch_cores.py` downloads libretro's official nightly builds for the platform with each core's license and a NOTICE (license, source repository, build date); the release workflow packs them into the installers and Lantern looks there first, then RetroArch / system folders. Tested from the source tree; not yet tried in a built installer (the release workflow needs its signing keys) |
| Live keyboard typing on GBA naming screens | ⏸ | Parked. The keyboard pages are read from the ROM (lower / upper / symbols, 8×4); a FireRed naming-screen state showed it opens on uppercase at A, but the name buffer in RAM wasn't found, so cursor rules are unconfirmed. Bank → Rename… covers nicknames meanwhile |
