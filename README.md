<p align="center">
  <img src="assets/steam/wide.png" alt="Lantern" width="720">
</p>

<p align="center">
  <b>An all-in-one, controller-first home for your Pokémon games.</b><br>
  Play GBA, DS and 3DS games and PC fan games, follow a live route guide, and move Pokémon between generations with a built-in Bank.
</p>

<p align="center">
  <img alt="Rust" src="https://img.shields.io/badge/Rust-2021-c06a3b?logo=rust&logoColor=white">
  <img alt="Linux" src="https://img.shields.io/badge/Linux-ready-232D44?logo=linux&logoColor=white">
  <img alt="Steam Deck" src="https://img.shields.io/badge/Steam%20Deck-ready-232D44?logo=steamdeck&logoColor=white">
  <img alt="macOS" src="https://img.shields.io/badge/macOS-ready-232D44?logo=apple&logoColor=white">
  <img alt="Windows" src="https://img.shields.io/badge/Windows-in%20progress-7088BA">
</p>

<p align="center">
  <a href="https://lantern-emu.github.io/"><b>Website</b></a> ·
  <a href="https://github.com/Lantern-Emu/Lantern/releases/latest"><b>Download</b></a> ·
  <a href="#setup-guide"><b>Setup guide</b></a> ·
  <a href="docs/SYNC.md"><b>Save sync</b></a> ·
  <a href="https://lantern-emu.github.io/privacy/"><b>Privacy</b></a>
</p>

---

Lantern is a native app (Rust + SDL2) that runs your games through libretro cores:
one place to play, one set of controls, one home for your saves, driven by controller,
mouse or keyboard from the couch. It's also a Pokémon toolbox: it reads the games'
data to show the wild Pokémon where you stand, read every Pokémon in your saves, and
move them between games from FireRed to Ultra Sun.

## Highlights

**🎮 Play**
- GBA, DS and 3DS games inside Lantern (mGBA, melonDS, Azahar); PC fan games (RPG Maker / Essentials) natively or through Wine, with Lantern's menu, a 2×–8× speed-up and Soft reset over them (on Hyprland too).
- Save states (5 slots per save, asks before replacing one), fast-forward (2×–8×, Max), soft reset, DS screens side by side or stacked.
- Several saves per game (★ the one you play): start a new one from the game menu and nickname each.
- Google Drive save sync (game menu → Misc., or Settings → Google Drive saves): carry saves between computers and a Steam Deck ([docs/SYNC.md](docs/SYNC.md)).
- Saves → Import saves… takes a zip / 7z / rar, folder or file: .sav, .srm, DeSmuME .dsv / gzipped .dsz, .sa1, .rxdata; or a save from Google Drive (synced ones, or any file by its share link).
- Shiny hunt: 2–9 copies of a GBA or DS game (2 or 4 of a 3DS game) side by side, each a few frames apart; keep the one that hits.
- Pause → Hunt counter: several hunts per save, each counting soft resets (counted as you reset, the game's own reset buttons too) or wild encounters (counted where battles are read); = adds one by hand; the count shows over the game.
- A shiny wild Pokémon, in your game or any shiny-hunt copy, pauses the game with a notice saying which game and turns fast-forward off (FireRed, LeafGreen, Emerald and every official DS and 3DS game).
- A shiny starter or gift does the same the moment the game makes it, in every official game: HeartGold / SoulSilver make all three starters when the choice opens, so a shiny one you weren't hunting can still be picked.

**🗺️ Route guide**
- Every wild Pokémon in every official game, FireRed to Ultra Sun, and in Essentials fan games (read from their own files), offline; browsable from the library with icons (Y for shiny ones), levels and encounter-rate bars, in two columns on wide screens.
- A side panel follows your place and party live (FireRed, HeartGold, Black, Y, Sun and more), and reads hacks' own data (Blaze Black, Heartfelt Gold, Unbound).

**⚔️ Nuzlocke, battles, Discord** ([Nuzlocke guide](docs/NUZLOCKE.md), [Discord guide](docs/DISCORD.md))
- Pause → Nuzlocke tracks first encounters, catches, deaths (where, to what) and wipes, with dupes and shiny clauses.
- In battle the panel shows the foe's types and weaknesses, how moves land both ways, and whether your Nuzlocke lets you catch it (FireRed, LeafGreen, Emerald and every official DS and 3DS game; no HP bar on 3DS).
- Optional Discord status with your game, place, battles and team (off by default; local Discord app only).

**📦 Bank and Dex**
- Reads every Pokémon in every save (official, ROM hacks, Essentials) and copies or moves them between FireRed, HeartGold, Black, Platinum, X/Y, Alpha Sapphire, Sun/Moon and Ultra Sun, converted like the official tools; Gen 7 saves re-signed.
- Checks compatibility first and backs up every save it touches; works out unknown saves (`lantern --analyze-save`).
- Search, filter (type, IVs, EVs, level, nature, shiny), rename into the save; list or tiles; sprites, forms, held items.
- Evolve by trade: Haunter, Kadabra, Onix with a Metal Coat… evolve in their own save, no second console needed.
- A Dex of all 1025 species, coloured in as you catch them (or all in colour), with evolution lines (regional forms' their own; click or press A on a stage to go to it), stats, matchups, entries and moves read from your games, and an entry for each mega and regional form (#0006a Mega Charizard X), plus one made by itself for every hack or fan game you add, with only the forms that game has; the main one lists only what the games it counts can have (FireRed alone: #1–386, no megas), and hacks that change official species, types or stats stay out of it.
- Move info for every move in the Dex and on your Pokémon: type, category, power, accuracy, PP, priority, effect and the game's own description, as in that generation (or the hack's ROM).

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
- Drop in a ROM, patch or zip / 7z / rar: Lantern recognises it and says what's ready. 3DS games must be decrypted dumps of your own cartridges (.3ds / .cci / .cxi); Lantern doesn't decrypt games or remove copy protection.
- Native IPS, UPS, BPS and xdelta patching, including 3DS patch sets like Y Legacy.
- Art from libretro-thumbnails, SteamGridDB, TheGamesDB and the Bulbagarden Archives, or the ROM's own icon.
- Your games can stay where they are: EmuDeck's and RetroDECK's folders (SD card too) and any you add in **Settings → Game folders**, zipped games included. Lantern's own things live in `~/Games/Lantern` (`lantern --tidy`).
- Saves are shared with RetroArch both ways (EmuDeck, RetroDECK, PokeDaisy): play anywhere, newest save wins, the other is backed up first.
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

## Setup guide

Click a section to open it. Do them in order the first time; after that, only the one you need.

<details>
<summary><b>1. Install on Linux</b></summary>

**Release (easiest):** download the `.AppImage` from [Releases](https://github.com/Lantern-Emu/Lantern/releases), then:

```sh
chmod +x lantern_*.AppImage
./lantern_*.AppImage
```

The AppImage includes SDL2 and the four tested emulator cores. Updates: **Settings → Check for updates**.

**From source:** you need Rust (stable, via [rustup](https://rustup.rs)) and SDL2.

```sh
# Debian / Ubuntu: sudo apt install libsdl2-dev
# Arch:            sudo pacman -S sdl2
# Fedora:          sudo dnf install SDL2-devel
git clone https://github.com/Lantern-Emu/Lantern.git
cd lantern
python3 tools/fetch_cores.py linux/x86_64   # the emulator cores (step 5)
cargo build --release
./target/release/lantern                     # --windowed for a window
```

`git pull && cargo build --release` updates a source install (or **Settings → Check for updates**).
</details>

<details>
<summary><b>2. Install on Steam Deck</b></summary>

1. Hold the power button → **Switch to Desktop**.
2. In Firefox, download the AppImage from [Releases](https://github.com/Lantern-Emu/Lantern/releases) (built for SteamOS's older glibc).
3. Move it somewhere permanent, e.g. `~/Applications/`. Right-click → **Properties → Permissions → Is executable**.
4. Open Steam (desktop) → **Games → Add a Non-Steam Game to My Library… → Browse** → pick the AppImage → **Add Selected Programs**.
5. Optional art: right-click Lantern in Steam → **Properties** / **Manage → Set custom artwork**, using the images in [`assets/steam/`](assets/steam) (capsule, wide, hero, logo).
6. **Return to Gaming Mode** and launch Lantern from your library.

| On the Deck | Do |
|---|---|
| Pause menu | click **both sticks** (Steam keeps the Steam button) |
| Fast-forward on / off | click the right stick |
| Route guide panel (again: shiny icons, again: hide) | click the left stick |
| Typing | Lantern's on-screen keyboard opens by itself |

EmuDeck and RetroDECK users: Lantern finds RetroArch's Flatpak cores and your ROM folders (internal drive or SD card) on every start, and shares each game's save with RetroArch. Games on an SD card that's out stay listed as "SD card not inserted".
</details>

<details>
<summary><b>3. Install on macOS</b></summary>

**Release:** download the `.dmg` from [Releases](https://github.com/Lantern-Emu/Lantern/releases) (Apple Silicon), open it and drag **Lantern** to **Applications**.

The app is signed but not notarized (no Apple Developer account), so macOS blocks the first launch:

1. Open Lantern once; macOS says it can't verify the developer. Click **Done**.
2. **System Settings → Privacy & Security**, scroll down, **Open Anyway**, then confirm.
3. Says the app **"is damaged"** (v0.1.0, which wasn't signed)? In Terminal: `xattr -cr /Applications/Lantern.app`, then open it.

**From source** (Intel or Apple Silicon):

```sh
xcode-select --install          # compilers
brew install sdl2 rust          # or rustup from rustup.rs
git clone https://github.com/Lantern-Emu/Lantern.git
cd lantern
python3 tools/fetch_cores.py apple/osx/arm64   # Intel: apple/osx/x86_64
cargo build --release
./target/release/lantern
```

Files live in `~/Library/Application Support/lantern` and `~/Games/Lantern`.
</details>

<details>
<summary><b>4. Install on Windows (in progress)</b></summary>

The `-setup.exe` from [Releases](https://github.com/Lantern-Emu/Lantern/releases) installs Lantern with its cores. Windows support is still being finished ([FEATURES.md](FEATURES.md#windows)); from source, install Rust and build with `cargo build --release --features static-sdl` (SDL2 is built in, no DLL needed).
</details>

<details>
<summary><b>5. Emulator cores</b></summary>

Release builds include the four tested libretro cores (licenses in `cores/NOTICE.txt`). From source, run `python3 tools/fetch_cores.py <platform>` (`linux/x86_64`, `windows/x86_64`, `apple/osx/arm64`), or install them through RetroArch or your distro's `libretro-*` packages; those are used when bundled ones aren't there.

| System | Core |
|---|---|
| GBA | mGBA |
| GB / GBC | Gambatte (or SameBoy, mGBA) |
| DS | melonDS |
| 3DS | Azahar (Citra works as a fallback) |

On first launch Lantern finds installed cores and writes `library.toml`; EmuDeck's and RetroDECK's ROM folders are found on every start. **Settings → Emulator cores…** shows each core's own options as dropdowns (saved to `[core_options]` in `library.toml`), plus a HUD switch for PokéDaisy cores. `lantern --doctor` checks that every game has a working core.
</details>

<details>
<summary><b>6. Add your games</b></summary>

- **Add Game** (X / N) in the library: pick a ROM, patch, zip / 7z / rar, 3DS package or fan-game folder. Lantern recognises it, sets it up and says what's ready. To add several, tick them in the file list (X / Space, or Y / P for the whole folder) and pick **Add the ticked files** or press A on any of them. Archives unpack with 7-Zip, unrar, bsdtar or unzip if your computer has one (much faster for big 3DS games), else with Lantern's own; a bar shows progress and B cancels. Lantern warns first when it'll take over a minute. You can also drag files or folders from your file manager onto the window. Lantern won't take your Downloads, Desktop or home folder as a game, and asks first before taking a folder that looks like more than one game.
- Or keep them where they are: **Settings → Game folders…** lists the folders games come from (Lantern's `~/Games/Lantern/ROMs`, EmuDeck's, RetroDECK's, `rom_dirs` in `library.toml`) and **Add a folder…** adds any other. Other programs' folders are searched three levels down; a zip or 7z with one game in it is unpacked once into Lantern's cache. A hides a folder's games (nothing is deleted).
- **ROM hacks:** add the clean ROM and the patch (IPS, UPS, BPS, xdelta, 3DS patch sets); Lantern patches it.
- **PC fan games (Essentials / RPG Maker):** add the folder or zip; they run natively or through Wine.
- **Artwork:** game menu → Manage → Find artwork… (SteamGridDB and TheGamesDB need a free key in Settings).
- `lantern --setup` lists what's ready per game and which save it will use.
</details>

<details>
<summary><b>7. Console files (BIOS, firmware)</b></summary>

Some cores can use BIOS / firmware files dumped from your own consoles (`bios7.bin`, `bios9.bin`, `firmware.bin`, `gba_bios.bin`, `boot9.bin` / `boot11.bin`). Import them once with **Settings → Import console files…**, or:

```sh
lantern --import-console-files "System Files.zip"
```

Copies go to Lantern's config folder and `~/Games/Lantern/System Files/` for any emulator. Don't share these files.
</details>

<details>
<summary><b>8. Bring saves from another emulator</b></summary>

- **Shared with RetroArch** (Settings → Share saves with other emulators, on by default): a game's Main save is kept the same as RetroArch's `.srm` (EmuDeck's, RetroDECK's, PokeDaisy's) or a `.sav` next to the ROM, both ways. The newer one wins, checked when a game starts, every time it saves, when the Bank looks at saves and on Drive sync; the one replaced is backed up first. Other save slots stay Lantern's own.
- Without sharing, saves from RetroArch, DeSmuME and mGBA (next to the ROM) are copied in on first play; DeSmuME's `.dsv` is always only read.
- Anything else: **Saves (View / V) → Import saves…** takes a zip / 7z / rar, folder or `.sav .srm .dsv .dsz .sa1 .rxdata` file.
- On Google Drive: **Saves → Import a save from Google Drive…** (any synced save), or **… from a Google Drive link…** for one you uploaded yourself (share it as "Anyone with the link").
- Unknown save? `lantern --analyze-save FILE` works out what it is.
</details>

<details>
<summary><b>9. Sync saves between devices (Google Drive)</b></summary>

Play on a PC, carry on on a Steam Deck or Mac. Full details: [docs/SYNC.md](docs/SYNC.md).

1. **Make a new Google account just for Lantern saves** (recommended: nothing from your main account is involved).
2. On the first device: **Settings → Google Drive saves → Link Google Drive** (or game menu → **Misc. → Sync saves (Google Drive) → Link Google Drive and sync this game…**)
3. Lantern shows a code. Tap or click **Open google.com/device** (it copies the code too), or open it on your phone; sign in with that account, enter the code and **Allow**. Lantern carries on by itself.
4. On every other device, do the same with the **same account**: saves already on Drive come down.
5. From then on: **Sync this game's saves now** (or **Sync every game's saves**, or Settings → **Sync all games now**) before you stop playing, and again on the device you pick up.

Newest wins per save file; a local save is backed up before it's replaced. Saves go in **Lantern Saves** on Drive, a folder per game. Building Lantern yourself? You need your own Google API client first ([docs/SYNC.md](docs/SYNC.md#the-google-api-client-once-by-whoever-builds-lantern)).
</details>

<details>
<summary><b>10. Bank sprites</b></summary>

Sprites are read from your own GBA, DS and Essentials games. For one matching set of box icons like PKHeX's (every species to #1025, forms, shiny and female looks, items), the Bank offers to download them the first time it opens (about 3 MB), or **Settings → Bank pictures**, or `lantern --get-sprites`. Every file is checked by SHA-256. Lantern includes no Pokémon images; see [SPRITES.md](SPRITES.md).
</details>

<details>
<summary><b>11. Troubleshooting</b></summary>

| Problem | Try |
|---|---|
| A game won't start | `lantern --doctor`; check its core in **Settings → Emulator cores…** |
| 3DS game says it's encrypted | Lantern only runs decrypted dumps (.3ds / .cci / .cxi) of your own games |
| Wrong buttons on a controller | **Settings → Controls…**; button layout *Auto*, *By letter* or *By position* |
| macOS "can't be opened" or "is damaged" | step 3: Privacy & Security → Open Anyway; "damaged" needs the `xattr -cr` command |
| Steam Deck: AppImage won't run | make it executable (step 2.3); use the release AppImage, not a build from a newer distro |
| Drive sync "needs a Google API client" | your build has no client: see [docs/SYNC.md](docs/SYNC.md) |
| Drive sync shows other devices' saves missing | link the **same** Google account and the same Lantern release on each device; or Saves → Import a save from Google Drive… and pick it |
| A save uploaded on drive.google.com isn't found | Lantern can't see files it didn't make: share it by link, then Saves → Import a save from a Google Drive link… |
| Something froze or crashed | `lantern --log` prints the log's location and last lines; attach it to an issue |
</details>

## Controls

Everything can be changed in **Settings → Controls**, for all games or for one.

| Action | Keyboard | Controller | Steam Deck |
|---|---|---|---|
| Pause menu | Esc | Guide / Home | Click both sticks |
| Add Game / Bank / Saves / Settings (library) | N / P / V / S | X / Y / View / Start | same |
| Fast-forward (hold) | Tab | | |
| Fast-forward on / off | ` | Click both sticks | Click right stick |
| Save state (pick a slot) / Load newest state | F2 / F4 | Guide + RB / Guide + LB | Pause menu |
| Soft reset | Ctrl + R | Guide + Start | Pause menu |
| Route guide panel (again: shiny icons, again: hide) | H | Click right stick | Click left stick |
| Hunt counter +1 | = | Set in Controls | Set in Controls |
| Swap DS screens | F3 | Click left stick | Set in Controls |
| Full screen | F11 (Mac: Ctrl + Cmd + F, or Fn + F11) | | |

Game buttons follow the console: the arrow keys, X / Z / S / A for A / B / X / Y,
Q / W for L / R, Enter for Start and Right Shift for Select. On a controller, face
buttons go by letter (Xbox) or by position (Nintendo); **Auto** picks for the pad you
plug in.

In the Bank: Start / S filter, View / V list or tiles, LB / F search, X / N rescan,
Y / P rescan from scratch, RB / D Dex, → on a Pokémon then A for a move's info. Settings → **Guide** lists every screen's
buttons.

## Steam Deck

Runs in Game Mode as a non-Steam game; pause with **both stick clicks**. Setup: [Setup guide → 2](#setup-guide).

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
lantern --import-console-files F import BIOS / firmware from a zip, 7z, rar, folder or file
lantern --pc-unhook              remove Lantern's hook from every PC game
lantern --tidy                   keep every library file in ~/Games/Lantern
lantern --move-to-lantern-folder move an older install into ~/Games/Lantern
lantern --keep-folders           keep an older install as it is (don't ask)
lantern --bank-sprites           get Bank sprites ready and report coverage
lantern --get-sprites            download (or repair) the Bank's box icons
lantern --import-pokesprite ZIP  import your PokéSprite icons from its zip
lantern --check-update / --update  check for / install an update
lantern --version
```

## Where things live

| | Linux | Windows | macOS |
|---|---|---|---|
| Library, settings, controls, console files | `~/.config/lantern` | `%APPDATA%\lantern` | `~/Library/Application Support/lantern` |
| Saves, states, profiles, play time, Nuzlocke runs, hunt counters, Dex cache, core options seen, log | `~/.local/share/lantern` | `%LOCALAPPDATA%\lantern` | `~/Library/Application Support/lantern` |
| Your games (ROMs, Fan Games), patches, gifts, art, console files, imports | `~/Games/Lantern` | `%USERPROFILE%\Games\Lantern` | `~/Games/Lantern` |
| Games from zips in game folders (unpacked copies), games remembered from an SD card | `~/.local/share/lantern/unpacked`, `found-games.toml` | `%LOCALAPPDATA%\lantern\…` | `~/Library/Application Support/lantern/…` |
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
| [lantern-emu.github.io](https://lantern-emu.github.io/) | the website and privacy policy (source: [lantern-emu.github.io](https://github.com/Lantern-Emu/lantern-emu.github.io)) |
| [docs/HANDOFF.md](docs/HANDOFF.md) | Drive sync, macOS, website, accounts and release setup: what was done and why |

## Project layout

```
src/            the app (main.rs runs the screens; bank/ is the Bank)
data/           built-in game data: species, moves, items, encounters, event gifts
assets/         fonts, app icon, Steam artwork
tools/          scripts that regenerate data/
.github/        release workflow
```

## Credits

Lantern stands on a lot of community work:

- **[PKHeX](https://github.com/kwsch/PKHeX)** (GPL-3.0): save layouts, the event-gift database, the Gen 7 save-signing key, personal data and Sun / Moon's place names.
- **[pk3DS](https://github.com/kwsch/pk3DS)** (GPL-3.0): where 3DS games keep their species, move and text archives, and how their text is stored.
- **[PokeAPI](https://github.com/PokeAPI/pokeapi)**: encounter tables and map names for the route guide, and the Dex's evolution lines.
- **[PokeReader](https://github.com/zaksabeast/PokeReader)** (GPL-3.0): memory locations in the 3DS games.
- **[PokeDaisy](https://github.com/keewhi/pokedaisy-brick)** (GPL-3.0): memory locations for live tracking and Unbound's species table.
- **[libretro](https://www.libretro.com)** cores: mGBA, melonDS, Azahar and others.
- **[libretro-thumbnails](https://github.com/libretro-thumbnails)**, **[SteamGridDB](https://www.steamgriddb.com)**, **[TheGamesDB](https://thegamesdb.net)** and the **[Bulbagarden Archives](https://archives.bulbagarden.net)**: artwork.
- **[PokéSprite](https://github.com/msikma/pokesprite)** (code MIT; images © Nintendo / Creatures / GAME FREAK): optional box icons, downloaded on request (with PKHeX's for #906–1025). Not included with Lantern.
- **Noto Sans** and **DejaVu Sans** fonts ([licenses](assets/fonts)).

Pokémon and all related names are trademarks of Nintendo, Game Freak and The Pokémon
Company. Lantern is a fan project and isn't affiliated with or endorsed by them.

## License

Lantern is free software under the [GNU General Public License v3.0 or later](LICENSE)
(it includes GPL-3.0 code and data from PKHeX and PokeDaisy). The bundled emulator cores
keep their own licenses (`cores/NOTICE.txt` in release builds); the fonts theirs
([assets/fonts](assets/fonts)).

Lantern doesn't include or download games, BIOS files or keys, and doesn't decrypt games
or remove copy protection: use dumps of games you own.
