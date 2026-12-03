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
  <img alt="macOS" src="https://img.shields.io/badge/macOS-ready-232D44?logo=apple&logoColor=white">
  <img alt="Windows" src="https://img.shields.io/badge/Windows-in%20progress-7088BA">
</p>

---

Lantern is a native app (Rust + SDL2) that runs your games through libretro cores:
one place to play, one set of controls, one home for your saves, driven by controller,
mouse or keyboard from the couch. It's also a Pokémon toolbox: it reads the games'
data to show the wild Pokémon where you stand, read every Pokémon in your saves, and
move them between games from FireRed to Ultra Sun.

## Highlights

**🎮 Play**
- GBA, DS and 3DS games inside Lantern (mGBA, melonDS, Azahar); PC fan games (RPG Maker / Essentials) natively or through Wine, with Lantern's menu and a 2×–8× speed-up over them.
- Save states, fast-forward (2×–8×, Max), soft reset, DS screens side by side or stacked.
- Several saves per game (★ the one you play): start a new one from the game menu and nickname each.
- Google Drive save sync (game menu → Misc.): carry saves between computers and a Steam Deck ([docs/SYNC.md](docs/SYNC.md)).
- Saves → Import saves… takes a zip, folder or file: .sav, .srm, DeSmuME .dsv / gzipped .dsz, .sa1, .rxdata.
- Shiny hunt: 2–9 copies of a GBA or DS game side by side, each a few frames apart; keep the one that hits.

**🗺️ Route guide**
- Every wild Pokémon in every official game, FireRed to Ultra Sun, offline; browsable from the library with icons, levels and encounter-rate bars, in two columns on wide screens.
- A side panel follows your place and party live (FireRed, HeartGold, Black and more), and reads hacks' own data (Blaze Black, Heartfelt Gold, Unbound).

**⚔️ Nuzlocke, battles, Discord** ([Nuzlocke guide](docs/NUZLOCKE.md), [Discord guide](docs/DISCORD.md))
- Pause → Nuzlocke tracks first encounters, catches, deaths (where, to what) and wipes, with dupes and shiny clauses.
- In battle the panel shows the foe's types and weaknesses, how moves land both ways, and whether your Nuzlocke lets you catch it (Gen 3 FRLGE, Platinum, HGSS).
- Optional Discord status with your game, place, battles and team (off by default; local Discord app only).

**📦 Poké Bank and Pokédex**
- Reads every Pokémon in every save (official, ROM hacks, Essentials) and copies or moves them between FireRed, HeartGold, Black, Platinum, X/Y, Alpha Sapphire, Sun/Moon and Ultra Sun, converted like the official tools; Gen 7 saves re-signed.
- Checks compatibility first and backs up every save it touches; works out unknown saves (`lantern --analyze-save`).
- Search, filter (type, IVs, EVs, level, nature, shiny), rename into the save; list or tiles; sprites, forms, held items.
- A Pokédex of all 1025 species, coloured in as you catch them, with stats, matchups, entries and moves read from your games, plus one per hack or fan game; hacks that change official species, types or stats stay out of the main one.
- Move info for every move in the Pokédex and on your Pokémon: type, category, power, accuracy, PP, priority, effect and the game's own description, as in that generation (or the hack's ROM).

**🎁 Event gifts**
- PKHeX's Gen 4–7 Wonder Card database built in, filtered per game; Secret Key, Member Card, Oak's Letter (Platinum) and Liberty Pass (Black).
- Cute Charm shinies for Gen 4 (game menu → Misc.): about 1 in 5 wild Pokémon of the natures you pick are shiny.

**🎨 Look**
- Themes after Pokémon types (Grass, Fire, Water, Electric, Ice, Ghost, Steel, Fairy, Dragon) with animated decorations, or your own mix.
- Interface styles over any theme: Lantern, Pixel art, RGB split, Sci-fi HUD, Cyberpunk, Organic, Glass.
- Scales to any window size: narrow windows shrink the layout instead of overlapping it.
- Button hints beside what they do, shaped like the real controls, in your pad's names and colours (Xbox, PlayStation, Nintendo, Steam Deck), or as keys when you last used the keyboard.
- Games without a cover get a Poké Ball styled from their title.

**🧰 Library that sets itself up**
- Drop in a ROM, patch, zip/7z or 3DS package: Lantern recognises it, decrypts 3DS games with your keys, unscrambles raw DS dumps and says what's ready.
- Native IPS, BPS and xdelta patching, including 3DS patch sets like Y Legacy.
- Art from libretro-thumbnails, SteamGridDB, TheGamesDB and the Bulbagarden Archives, or the ROM's own icon.
- Everything lives in `~/Games/Lantern` (`lantern --tidy`); saves from RetroArch, DeSmuME or mGBA are picked up on first play.
- Startup warnings when a game can't start, Settings → Guide for controls, and a log with freeze detection (`lantern --log`).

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
# macOS:           brew install sdl2   (or use the .dmg from Releases)

git clone https://github.com/magicdongson/lantern.git
cd lantern
cargo build --release
./target/release/lantern
```

### Emulator cores

Release builds (AppImage, Windows installer, macOS app) include the four tested
libretro cores (licenses in `cores/NOTICE.txt`). From source, run
`python3 tools/fetch_cores.py linux/x86_64` (or `windows/x86_64`, `apple/osx/arm64`), or
install them through RetroArch or your distro's `libretro-*` packages; those are used
when bundled ones aren't there:

| System | Core |
|---|---|
| GBA | mGBA |
| GB / GBC | Gambatte (or SameBoy, mGBA) |
| DS | melonDS |
| 3DS | Azahar (Citra works as a fallback) |

On first launch Lantern finds installed cores and ROM folders (RetroArch's Flatpak and
EmuDeck's included) and writes `library.toml`. **Settings → Emulator cores…** shows each
core's own options as dropdowns (saved to `[core_options]` in `library.toml`), plus a
HUD switch for PokéDaisy cores.

### Add games

**Add Game** in the library, or put files in `~/Games/Lantern/ROMs` (or any folder in
`rom_dirs` in `library.toml`).

### Console files

3DS games need your console's `aes_keys.txt` (and `seeddb.bin` for some), and raw DS
dumps need `bios7.bin`. Import them once with **Settings → Import console files…**, or:

```sh
lantern --import-console-files "System Files.zip"
```

Copies go to Lantern's config folder and `~/Games/Lantern/System Files/` for any
emulator. Key values are never shown. Don't share these files.

### Poké Bank sprites

Sprites are read from your own GBA, DS and Essentials games. For one matching set of
box icons like PKHeX's (every species to #1025, forms, shiny and female looks, items), the
Poké Bank offers to download them the first time it opens (about 3 MB), or **Settings →
Poké Bank pictures**, or `lantern --get-sprites`. Every file is checked by SHA-256.

Lantern includes no Pokémon images; see **[SPRITES.md](SPRITES.md)**.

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
Y / P rescan from scratch, RB / D Pokédex, → on a Pokémon then A for a move's info. Settings → **Guide** lists every screen's
buttons.

## Steam Deck

Lantern runs in Game Mode as a non-Steam game. Steam keeps the Steam button, so the
pause menu is **both stick clicks** (over PC games too). It finds RetroArch's Flatpak
cores and EmuDeck's SD-card ROM folders itself; Steam art is in
[`assets/steam/`](assets/steam). Use the release AppImage (or build on an older distro)
to match SteamOS's glibc.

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
lantern --get-sprites            download (or repair) the Poké Bank's box icons
lantern --import-pokesprite ZIP  import your PokéSprite icons from its zip
lantern --check-update / --update  check for / install an update
lantern --version
```

## Where things live

| | Linux | Windows | macOS |
|---|---|---|---|
| Library, settings, controls, console files | `~/.config/lantern` | `%APPDATA%\lantern` | `~/Library/Application Support/lantern` |
| Saves, states, profiles, play time, Nuzlocke runs, Pokédex cache, core options seen, log | `~/.local/share/lantern` | `%LOCALAPPDATA%\lantern` | `~/Library/Application Support/lantern` |
| Your games (ROMs, Fan Games), patches, gifts, art, console files, imports | `~/Games/Lantern` | `%USERPROFILE%\Games\Lantern` | `~/Games/Lantern` |
| Google Drive sign-in | `~/.config/lantern/gdrive.toml` | `%APPDATA%\lantern\gdrive.toml` | `~/Library/Application Support/lantern/gdrive.toml` |
| Save backups (newest 5 per game, older ones in `older-backups.zip`) | `~/.local/share/lantern/bank/backups` | `%LOCALAPPDATA%\lantern\bank\backups` | `~/Library/Application Support/lantern/bank/backups` |

**Older installs** that kept these loose in `~/Games` are asked once whether to move
them into `~/Games/Lantern`. No keeps everything as it was (`--keep-folders` answers no
without the window). Yes (now, or later from **Settings → Lantern folder** /
`--move-to-lantern-folder`) only renames folders, never copies or deletes; it backs up
`library.toml` and `art.toml` as `*.before-lantern-folder`, updates Steam shortcuts to
moved fan games on Linux (once Steam is closed), and logs moves in
`~/.local/share/lantern/lantern-folder.log`.

## Updates

Never automatic: **Settings → Check for updates** becomes **Update now** when there's a
newer release, installed only if signed with Lantern's release key
([RELEASING.md](RELEASING.md)).

## Guides

| | |
|---|---|
| [FEATURES.md](FEATURES.md) | every feature, and how tested it is |
| [SPRITES.md](SPRITES.md) | where Pokémon pictures come from; importing PokéSprite |
| [docs/NUZLOCKE.md](docs/NUZLOCKE.md) | Nuzlocke runs and the battle panel |
| [docs/DISCORD.md](docs/DISCORD.md) | showing your game on Discord |
| [docs/SYNC.md](docs/SYNC.md) | Google Drive save sync between devices |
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
- **[PokéSprite](https://github.com/msikma/pokesprite)** (code MIT; images © Nintendo / Creatures / GAME FREAK): optional box icons, downloaded on request (with PKHeX's for #906–1025). Not included with Lantern.
- **Noto Sans** and **DejaVu Sans** fonts ([licenses](assets/fonts)).

Pokémon and all related names are trademarks of Nintendo, Game Freak and The Pokémon
Company. Lantern is a fan project and isn't affiliated with or endorsed by them.
