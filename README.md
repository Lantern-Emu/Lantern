<p align="center">
  <img src="assets/steam/wide.png" alt="Lantern" width="720">
</p>

<p align="center">
  <b>An all-in-one, controller-first home for your Pokémon games.</b><br>
  Play GBA, DS and 3DS games and PC fan games, follow a live route guide, and move Pokémon between generations with a built-in Poké Bank.
</p>

<p align="center">
  <img alt="Rust" src="https://img.shields.io/badge/Rust-2021-c06a3b?logo=rust&logoColor=white">
  <img alt="Linux" src="https://img.shields.io/badge/Linux-ready-232D44?logo=linux&logoColor=white">
  <img alt="Steam Deck" src="https://img.shields.io/badge/Steam%20Deck-ready-232D44?logo=steamdeck&logoColor=white">
  <img alt="Windows and macOS" src="https://img.shields.io/badge/Windows%20%2F%20macOS-in%20progress-7088BA">
</p>

---

Lantern is a native app (Rust + SDL2) that runs your games inside itself through
libretro cores, so there's one place to play, one set of controls, and one place
your saves live. It's built for the couch: a TV-style shelf of games you can drive
entirely with a controller, a mouse, or a keyboard.

It's also a Pokémon toolbox. Lantern knows where the games keep their data, so it
can show you the wild Pokémon on your current route, read every Pokémon in your
saves, and move them between games, from FireRed to Ultra Sun.

## Highlights

**🎮 Play everything in one place**
- GBA, DS and 3DS games run inside Lantern (mGBA, melonDS and Azahar libretro cores).
- PC fan games (RPG Maker / Pokémon Essentials) launch natively or through Wine, with Lantern's menu and a 2×–8× speed-up laid over the game.
- Save states, fast-forward (2×, 3×, 4×, 8×, Max), soft reset, and several save profiles per game (★ marks the one you play). Start a new save from the game menu and give each save a nickname.
- Shiny hunt: run 2–9 copies of a GBA or DS game side by side (Pause → Shiny hunt), each a few frames behind the last, and keep the one that hits.
- DS screens side by side or stacked, swappable on the fly.

**🗺️ Route guide**
- Every wild Pokémon in every official game from FireRed to Ultra Sun: grass, water, fishing and gifts. Built in and offline.
- A side panel follows where you are and your party live as you play (FireRed, HeartGold, Black and more).
- Reads ROM hacks' own data too: Blaze Black, Heartfelt Gold, Unbound.
- Browse it from the library without starting the game.

**⚔️ Nuzlocke, battle panel and Discord status**
- Pause → Nuzlocke tracks a run as you play: first encounters per place, catches, deaths (where, and to what), wipes, with dupes and shiny clauses.
- In battle the panel beside the game shows the opponent's types and weaknesses, how your moves land and how its moves land on you, and whether your Nuzlocke lets you catch it (FireRed, LeafGreen, Emerald, Platinum, HeartGold, SoulSilver).
- Discord status: your game, place, battles, Nuzlocke deaths and team on your Discord profile, like Minecraft mods do (off by default; talks only to the Discord app on your computer).
- Guides: [docs/NUZLOCKE.md](docs/NUZLOCKE.md) and [docs/DISCORD.md](docs/DISCORD.md).

**📦 Poké Bank**
- Reads every Pokémon in every save: official games, ROM hacks, and Essentials fan games.
- Copy or move Pokémon between FireRed, HeartGold, Black, Platinum, X/Y, Alpha Sapphire, Sun/Moon and Ultra Sun, converted the way the real transfer tools do it.
- Gen 7 saves are re-signed (MemeCrypto), so the games accept them.
- Checks compatibility before writing, and backs up every save before it touches it.
- Works out saves it has never seen (new hacks, moved layouts): `lantern --analyze-save`.
- Search by name, filter by game, type, IVs, EVs, level, nature or shiny, and rename Pokémon (written into the save).
- Shows each Pokémon's sprite (read from your own games, or your imported PokéSprite icons), held item, types, form (Alolan and others) and where else it can go. List or tile view.
- A Pokédex of all 1025 species (RB / D in the Bank), coloured in as you catch them: stats, type matchups, Pokédex entries and level-up moves read from your own games, and a separate Pokédex for each ROM hack or fan game.
- Japanese and Korean text drawn with your system's CJK font.

**🎁 Event gifts**
- PKHeX's official event database is built in (Gen 4–7 Wonder Cards), filtered to what each game can receive.
- Special-event keys: Secret Key, Member Card and Oak's Letter for Platinum; Liberty Pass for Black.
- Cute Charm shinies: set up Gen 4's Cute Charm glitch (Diamond to SoulSilver) from Misc., so about 1 in 5 wild Pokémon of the natures you pick are shiny.

**🎨 Themes**
- Settings → Theme… dresses Lantern after a Pokémon type (Grass, Fire, Water, Electric, Ice, Ghost, Steel, Fairy, Dragon), with drawn, animated decorations, or mix the parts your own way.
- Button hints sit beside what they do, shaped like the real controls (round face buttons, bumpers, triggers, Menu / View / Home icons, a d-pad, keycaps) in your controller's own names and colours (Xbox, PlayStation, Nintendo, Steam Deck).
- Games with no cover get a Poké Ball styled from their title.

**🧰 Library that sets itself up**
- Drop in a ROM, patch, zip/7z or 3DS package and Lantern recognises it, decrypts 3DS games with your own keys, unscrambles raw DS dumps, and tells you what's ready.
- Patches IPS, BPS and xdelta, including 3DS patch sets such as Pokémon Y Legacy (done natively, no external tools).
- Cover art, backgrounds and logos from libretro-thumbnails, SteamGridDB, TheGamesDB and the Bulbagarden Archives, or offline from the ROM's own icon.
- Keeps every game, patch and import in its own folder, `~/Games/Lantern`, so clearing Downloads loses nothing and nothing mixes with your other games (`lantern --tidy`).
- Warns at startup when a game can't start (no core, no Wine), and Settings → Guide explains the controls and where everything is.
- Keeps a log and notices freezes (`lantern --log` shows where it is and its last lines, for bug reports).
- Continues saves you already have in RetroArch, DeSmuME or mGBA the first time you start a game.

See **[FEATURES.md](FEATURES.md)** for the full list and how tested each piece is.

## Games

| | Games |
|---|---|
| **Official** | FireRed / LeafGreen, Ruby / Sapphire / Emerald, Diamond / Pearl / Platinum, HeartGold / SoulSilver, Black / White, Black 2 / White 2, X / Y, Omega Ruby / Alpha Sapphire, Sun / Moon, Ultra Sun / Ultra Moon |
| **ROM hacks** | Unbound, Lazarus, Heartfelt Gold, Blaze Black, Y Legacy, and other GBA / DS / 3DS hacks |
| **Fan games** | Pokémon Essentials and other RPG Maker games (Unbreakable Ties, Rejuvenation…) |

How much works varies by game (route tracking, Bank read/write, gifts); FEATURES.md has the details.

> Lantern doesn't include any games, BIOS files or console keys. Use dumps of games
> and consoles you own. Don't share yours: posted files end up a simple Google search
> away for anyone.

## Getting started

### Build

You need Rust (stable) and SDL2.

```sh
# Debian / Ubuntu: sudo apt install libsdl2-dev
# Arch / SteamOS:  sudo pacman -S sdl2
# Fedora:          sudo dnf install SDL2-devel

git clone https://github.com/magicdongson/lantern.git
cd lantern
cargo build --release
./target/release/lantern
```

### Emulator cores

Lantern uses libretro cores. The release builds (AppImage, Windows installer, macOS
app) come with the four it's tested with, so they play games with nothing else
installed; their licenses and source links are in the `cores` folder (`NOTICE.txt`).
Building from source, run `python3 tools/fetch_cores.py linux/x86_64` (or
`windows/x86_64`, `apple/osx/arm64`) to get them, or install them through RetroArch
(or your distro's `libretro-*` packages). Cores you install yourself are used when
the bundled ones aren't there:

| System | Core |
|---|---|
| GBA | mGBA |
| GB / GBC | Gambatte (or SameBoy, mGBA) |
| DS | melonDS |
| 3DS | Azahar (Citra works as a fallback) |

On first launch Lantern finds installed cores and ROM folders (including RetroArch's
Flatpak and EmuDeck's folders) and writes `library.toml` for you.

### Add games

Use **Add Game** in the library, or put files in `~/Games/Lantern/ROMs`. Lantern also scans
the folders listed in `rom_dirs` in `library.toml`.

### Console files

3DS games need your console's `aes_keys.txt` (and `seeddb.bin` for some), and raw DS
dumps need `bios7.bin`. Import them once with **Settings → Import console files…**, or:

```sh
lantern --import-console-files "System Files.zip"
```

Lantern keeps copies in its config folder and in `~/Games/Lantern/System Files/`, ready for
any emulator. Key values are never shown. Don't share these files: posted files end up a simple Google
search away for anyone.

### Poké Bank sprites

The Poké Bank and Pokédex show each Pokémon's sprite, read from your own games when the
Bank scans (GBA, DS and Pokémon Essentials fan games). For one consistent set of icons
(every species and form, all at one scale, plus held-item icons), add your own copy of
[PokéSprite](https://github.com/msikma/pokesprite): download its ZIP, then pick it in
**Settings → Import console files…**, or:

```sh
lantern --import-pokesprite ~/Downloads/pokesprite-master.zip
```

Lantern doesn't include any Pokémon images. See **[SPRITES.md](SPRITES.md)** for where
pictures come from and step-by-step instructions.

## Controls

Everything can be changed in **Settings → Controls**, for all games or for one.

| Action | Keyboard | Controller | Steam Deck |
|---|---|---|---|
| Pause menu | Esc | Guide / Home | Click both sticks |
| Add Game / Poké Bank / Saves / Settings (library) | N / P / V / S | X / Y / View / Start | same |
| Fast-forward (hold) | Tab | | |
| Fast-forward on / off | ` | Click both sticks | Click right stick |
| Save state / Load state | F2 / F4 | Guide + RB / Guide + LB | Pause menu |
| Soft reset | Ctrl + R | Guide + Start | Pause menu |
| Route guide panel | H | Click right stick | Click left stick |
| Swap DS screens | F3 | Click left stick | Set in Controls |
| Full screen | F11 | | |

Game buttons follow the console: the arrow keys, X / Z / S / A for A / B / X / Y,
Q / W for L / R, Enter for Start and Right Shift for Select. On a controller, face
buttons go by letter (Xbox) or by position (Nintendo); **Auto** picks for the pad you
plug in.

In the Poké Bank: Start / S filter, View / V list or tiles, LB / F search, X / N rescan,
Y / P rescan from scratch, RB / D Pokédex. Settings → **Guide** lists every screen's
buttons.

## Steam Deck

Lantern runs in Game Mode as a non-Steam game:

- The Steam button belongs to Steam in Game Mode, so on a Deck the pause menu is
  **both stick clicks together** (also over PC games).
- It finds RetroArch's Flatpak cores and EmuDeck's ROM folders on the SD card by itself.
- Steam library art (cover, wide cover, banner and logo) is in [`assets/steam/`](assets/steam).
- Build on an older distro (or use the release AppImage) so the binary runs on
  SteamOS's glibc.

## Command line

```
lantern                          start (full screen; --windowed for a window)
lantern --setup                  what's ready for each game, and which save it will use
lantern --doctor                 check games, patches, cores and saves
lantern --log                    where Lantern's log is, and its last lines
lantern --build                  build ROM hacks from a clean ROM + patch
lantern --patch                  patch a game
lantern --fetch-art              fill in missing artwork
lantern --bank                   list every Pokémon in every save
lantern --analyze-save FILE      work out any Pokémon save (--import, --rom FILE)
lantern --gifts / --send-gift    list or send event gifts
lantern --decrypt [FILES]        decrypt 3DS CIAs with your console's keys
lantern --import-console-files F import keys / BIOS from a zip, 7z, folder or file
lantern --pc-unhook              remove Lantern's hook from every PC game
lantern --tidy                   keep every library file in ~/Games/Lantern
lantern --move-to-lantern-folder move an older install into ~/Games/Lantern
lantern --keep-folders           keep an older install as it is (don't ask)
lantern --bank-sprites           get Poké Bank sprites ready and report coverage
lantern --import-pokesprite ZIP  import your PokéSprite icons
lantern --check-update / --update  check for / install an update
lantern --version
```

## Where things live

| | Linux | Windows | macOS |
|---|---|---|---|
| Library, settings, controls, console files | `~/.config/lantern` | `%APPDATA%\lantern` | `~/Library/Application Support/lantern` |
| Saves, states, profiles, play time, Nuzlocke runs, Pokédex cache, log | `~/.local/share/lantern` | `%LOCALAPPDATA%\lantern` | `~/Library/Application Support/lantern` |
| Your games (ROMs, Fan Games), patches, gifts, art, console files, imports | `~/Games/Lantern` | `%USERPROFILE%\Games\Lantern` | `~/Games/Lantern` |
| Save backups (newest 5 per game, older ones in `older-backups.zip`) | `~/.local/share/lantern/bank/backups` | `%LOCALAPPDATA%\lantern\bank\backups` | `~/Library/Application Support/lantern/bank/backups` |

Coming from a version that kept these loose in `~/Games`? Lantern asks once at startup
whether to move them into `~/Games/Lantern`. Say no and nothing changes: it keeps using
`~/Games` exactly as before. Say yes (then or later from **Settings → Lantern folder**,
or `lantern --move-to-lantern-folder`) and the folders are renamed, never copied or
deleted; `library.toml` and `art.toml` are backed up as `*.before-lantern-folder`, Steam
shortcuts to moved fan games are updated on Linux (once Steam is closed), and what moved is
listed in `~/.local/share/lantern/lantern-folder.log`. Art and folders Lantern doesn't
use stay put. `lantern --keep-folders` answers no without opening the window.

## Updates

Lantern never updates by itself. Release builds have a **Settings → Check for
updates** button: if there's a newer version it becomes **Update now**, and updates
are installed only when they're signed with Lantern's release key. See
[RELEASING.md](RELEASING.md) for how releases are built and signed.

## Guides

| | |
|---|---|
| [FEATURES.md](FEATURES.md) | every feature, and how tested it is |
| [SPRITES.md](SPRITES.md) | where Pokémon pictures come from; importing PokéSprite |
| [docs/NUZLOCKE.md](docs/NUZLOCKE.md) | Nuzlocke runs and the battle panel |
| [docs/DISCORD.md](docs/DISCORD.md) | showing your game on Discord |
| [RELEASING.md](RELEASING.md) | building and signing releases |

## Project layout

```
src/            the app (main.rs runs the screens; bank/ is the Poké Bank)
data/           built-in game data: species, moves, items, encounters, event gifts
assets/         fonts, app icon, Steam artwork
tools/          scripts that regenerate data/
.github/        release workflow
```

## Credits

Lantern stands on a lot of community work:

- **[PKHeX](https://github.com/kwsch/PKHeX)** (GPL-3.0): save layouts, the event-gift database, the Gen 7 save-signing key and personal data.
- **[PokeAPI](https://github.com/PokeAPI/pokeapi)**: encounter tables and map names for the route guide.
- **[PokeDaisy](https://github.com/keewhi/pokedaisy-brick)** (GPL-3.0): memory locations for live tracking and Unbound's species table.
- **[libretro](https://www.libretro.com)** cores: mGBA, melonDS, Azahar and others.
- **[libretro-thumbnails](https://github.com/libretro-thumbnails)**, **[SteamGridDB](https://www.steamgriddb.com)**, **[TheGamesDB](https://thegamesdb.net)** and the **[Bulbagarden Archives](https://archives.bulbagarden.net)**: artwork.
- **[PokéSprite](https://github.com/msikma/pokesprite)** (code MIT; images © Nintendo / Creatures / GAME FREAK): optional box icons you can import from your own download. Not included with Lantern.
- **Noto Sans** and **DejaVu Sans** fonts ([licenses](assets/fonts)).

Pokémon and all related names are trademarks of Nintendo, Game Freak and The Pokémon
Company. Lantern is a fan project and isn't affiliated with or endorsed by them.
