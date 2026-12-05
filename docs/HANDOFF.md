# Handoff: macOS, Google Drive save sync, website and first release

Written 2026-12-03 for Chris, so you can pick this up without asking. It covers everything done in
this round: what changed, why, where every setting and account lives, what's tested, and what's left.
Updated 2026-12-04 with the next rounds: [shiny pause, 3DS reading, adding games](#round-2-shiny-pause-3ds-reading-adding-games)
[3DS crash fix and 3DS shiny hunt](#round-3-3ds-crash-fix-and-3ds-shiny-hunt) (v0.1.10)
and [route guide shiny icons, Dex grey-out toggle](#round-4-route-guide-shiny-icons-dex-grey-out-toggle).

Start with [At a glance](#at-a-glance), then jump to the part you need.

## At a glance

| Area | State | Details |
|---|---|---|
| Google Drive save sync | Built; sign-in tested against Google; first real sync pending | [Drive sync](#google-drive-save-sync) |
| Google Cloud project | Published (production), non-sensitive scope only | [Google Cloud](#google-cloud-project) |
| macOS | Code fixes in; built only by CI; never run on a Mac | [macOS](#macos) |
| README setup guide | 11 collapsible sections | [README](#readme-setup-guide) |
| Website + privacy policy | Live at lantern-emu.github.io (moved from magicdongson.github.io/lantern); set as the repo's homepage and linked from the README | [Website](#website) |
| Lantern repo | Made public | [GitHub](#github-repo-settings) |
| Update signing | Key generated; secrets set in GitHub | [Releases](#releases-and-update-signing) |
| First release (v0.1.0) | **Published** 2026-12-04 on the third build: AppImage, .dmg, Windows installer | [Releases](#releases-and-update-signing) |
| Shiny pause, battle and party reading in every DS / 3DS game | Built; checked in-app in Black, Black 2, Y, Alpha Sapphire, Sun, Ultra Sun | [Round 2](#round-2-shiny-pause-3ds-reading-adding-games) |
| 3DS route guide follows the player | Built; checked in Y, Alpha Sapphire, Sun, Ultra Sun | [Round 2](#round-2-shiny-pause-3ds-reading-adding-games) |
| Adding games: tick a folder, unpack with system tools, progress, cancel, warnings | Built; tested on Linux | [Round 2](#round-2-shiny-pause-3ds-reading-adding-games) |
| Frame rate limit (default 60) | Built | [Round 2](#round-2-shiny-pause-3ds-reading-adding-games) |
| 3DS games crashing mid-game on AMD (Steam Deck) | Fixed in v0.1.10 (Mesa glthread off); 77 s played without a crash | [Round 3](#round-3-3ds-crash-fix-and-3ds-shiny-hunt) |
| Shiny hunt on 3DS (2 or 4 games); DS hunts show both screens | Built in v0.1.10; tested on Linux only | [Round 3](#round-3-3ds-crash-fix-and-3ds-shiny-hunt) |
| Route guide shiny icons (Y); Dex Grey uncaught chip | Built; not yet released | [Round 4](#round-4-route-guide-shiny-icons-dex-grey-out-toggle) |

Commits in this round, oldest first:

| Commit | What |
|---|---|
| `e4a75fe` | Google Drive save sync (game menu → Misc.) and macOS fixes |
| `336b6eb` | Collapsible step-by-step setup guide in the README |
| `51d2d9b` | Drive sign-in notice: tappable button opens google.com/device and copies the code |
| `bf12210` | This handoff doc |
| `9155ab7` | Release: fetch cores with the workflow's token, retry rate limits |
| `5666190` | Release: CMake 4 vs SDL2 (Windows, macOS); AppImage tools executable (Linux) |
| (latest) | Website linked from the repo, release quirks in RELEASING.md, this doc updated |

## Google Drive save sync

**What a player sees:** game menu → **Misc. → Sync saves (Google Drive) ▸**

| Not linked yet | Linked |
|---|---|
| Link Google Drive and sync this game… | Sync this game's saves now |
| | Sync every game's saves |
| | Unlink Google Drive on this device |

Settings → **Google Drive saves** does the same for all games (Link / Link and sync all games; when linked: Sync all games now / Unlink this device) and shows the linked address.

The submenu title shows the linked address, or the tip to use a new Google account just for saves.
It appears only for games whose saves Lantern manages (`profiles::supported`: GBA, GB, GBC, DS).
3DS and PC games aren't covered.

**Linking (first time on a device):**
1. Lantern asks Google for a device code (background thread) and shows a notice: the code, the URL and an **Open google.com/device ↗** button.
2. Tapping / clicking the button opens the browser (`sdl2::url::open_url`) and copies the code to the clipboard. Touch screens work because SDL turns taps into clicks.
3. The player signs in on any device (usually their phone), enters the code, allows.
4. Lantern polls Google every few seconds, stores the refresh token, closes the notice and goes on to the sync.

### How sync decides

Per save file, comparing the local file's modified time with Drive's `modifiedTime`:

| Situation | Action |
|---|---|
| Only on this device | Upload |
| Only on Drive | Download |
| Both, within 2 s | Nothing (same save) |
| Local newer | Upload over the Drive file |
| Drive newer | Back up the local file (`bank::backup`, i.e. `bank/backups/<game>/`), then download |

- Uploads set Drive's `modifiedTime` to the local file's time; downloads set the local file's time to Drive's. That's what makes the comparison work across devices.
- Every profile syncs: `saves/<rom>.srm` (Main) and `saves/<rom>@<profile>.srm`.
- Matching: by ROM file name first. If nothing matches: `appProperties.title` exactly, then title / folder name loosely (`gdrive::loose`), then `appProperties.version` (official game id, set on upload by builds after v0.1.3) — best kind wins, newest per profile.
- Manual: Saves → Import a save from Google Drive (`gdrive::all_saves`) or from a link (`gdrive::fetch_link`: the API if Lantern may open it, else the public `drive.google.com/uc` download).
- Save **states** are not synced on purpose: they depend on the core build and can break across versions.
- Sync is manual. There's no automatic sync on game exit (a possible follow-up, see [What's left](#whats-left)).

### Why it's built this way

| Decision | Why |
|---|---|
| Device-code sign-in (Google "TVs and Limited Input devices" flow) | Works in Steam Deck Game Mode with no browser; the player uses their phone. EmuSync (the app the user pointed to) uses a browser redirect instead, which doesn't suit Game Mode |
| `drive.file` scope only | Lantern sees only files it created. It's a non-sensitive scope, so Google needs no review and shows no scary warnings |
| Visible "Lantern Saves" folder (not the hidden appData folder) | Players can see and download their saves from drive.google.com |
| Newest wins + backup before overwrite | Simple to explain; nothing is ever lost (local backups, plus Drive's own version history) |
| Recommend a new Google account | Keeps players' main accounts out of it entirely; the in-app tip, README and docs all say so |

### Code map

| File | What |
|---|---|
| `src/gdrive.rs` | Everything Drive: credentials (`client`), sign-in (`link`, `refresh`), `Drive` API calls (folder, list, download, multipart upload), `sync_game`, `unlink` (also revokes the token at Google), a unit test for profile file names |
| `src/game_menu.rs` | `Level::Drive` submenu; picks `DriveSync`, `DriveSyncAll`, `DriveUnlink` |
| `src/settings_ui.rs` | "Google Drive saves" row; sets `drive` / `drive_link_only`, which main.rs turns into `gdrive::start` / `unlink` |
| `src/main.rs` | Runs the job (`app.drive_rx`, polled each frame like `auto_rx`); shows the code notice with the link button (`notice_link`, hit id `NOTICE_LINK = 24`); toasts progress, results and errors |
| `.github/workflows/release.yml` | Passes `LANTERN_GDRIVE_CLIENT_ID` / `_SECRET` repository variables into release builds |
| `docs/SYNC.md` | Player guide + how to make a Google client |

The job runs on its own thread and talks back over a channel (`gdrive::Msg`: `Code`, `Progress`, `Done`, `Failed`).
HTTP is `ureq` (already a dependency). No new crates were added.

### Where the Google client comes from

`gdrive::client()` checks, in order:
1. `LANTERN_GDRIVE_CLIENT_ID` / `LANTERN_GDRIVE_CLIENT_SECRET` environment variables at run time
2. `client_id` / `client_secret` in `<config>/gdrive.toml`
3. the same variables at **build** time (`option_env!`), which is how release builds get it

Without any of them, choosing Sync shows: *"Google Drive sync needs a Google API client first: see docs/SYNC.md"*.

For a device-flow client the "secret" isn't secret: Google expects it to ship inside the app. It's still kept out of the
repo (only in GitHub variables and local `gdrive.toml`) so it can be rotated without a code change.

### Files it writes

| Where | What |
|---|---|
| `<config>/gdrive.toml` (`~/.config/lantern`, `%APPDATA%\lantern`, `~/Library/Application Support/lantern`) | optional client, refresh token, linked address. Mode 600 on Linux / macOS |
| `<data>/bank/backups/<game>/` | local saves replaced by a download |
| Drive: `Lantern Saves/<game title>/<rom>.srm`, `<rom>@<profile>.srm` | the synced saves, `appProperties.title` = game title. Matching searches every folder (ROM name, then title); new files go in the title's folder (`Tree::game_folder`); files loose in the top folder (v0.1.2 and older) are moved into it (`move_file`) |

### Tested so far

| Check | Result |
|---|---|
| Builds clean, all tests pass (57 + the new `profile_suffix` test) | ✅ |
| Menu and submenu in the real app (screenshots) | ✅ |
| No client → clear message | ✅ |
| Client accepted by Google (device code issued) | ✅ |
| Code notice with the tappable button (screenshot) | ✅ |
| Sign-in blocked while the consent screen was in Testing without the account as a test user | Seen; fixed by publishing |
| Full sign-in → upload → download on a second device | **Not yet**: do this next (see [What's left](#whats-left)) |
| Clicking the button actually opening a browser | Not clicked in tests (it would open a browser on the dev machine) |

## Google Cloud project

| | |
|---|---|
| Project ID | `luminous-span-516723-d7` |
| API enabled | Google Drive API |
| OAuth client | type **TVs and Limited Input devices**; ID starts `353181987988-`. Secret lives only in GitHub variables and local `gdrive.toml` |
| Scope | `https://www.googleapis.com/auth/drive.file` (non-sensitive) |
| Publishing status | **In production** (published 2026-12-03). In Testing, Google re-asks every 7 days and only listed test users can sign in |
| App name | Lantern |
| Support / developer email | `lanternsaves@gmail.com` (the dedicated saves account) |
| Logo | **None on purpose**: uploading one forces Google's verification review |
| Home page | https://lantern-emu.github.io/ |
| Privacy policy | https://lantern-emu.github.io/privacy/ |
| Authorized domain | `lantern-emu.github.io` (**to do in Google Cloud**: the consent screen still lists magicdongson.github.io until changed) |

**If Google asks to verify the domain:** Search Console → HTML file method → add the file it gives to the root of the
`lantern-emu.github.io` repo and push.

**Rotating the client secret:** Credentials → the client → add a new secret, then update the GitHub variable
`LANTERN_GDRIVE_CLIENT_SECRET` and local `gdrive.toml` files, release, then delete the old secret.

**If we ever ask for more Drive access** (e.g. the full `drive` scope), it becomes a restricted scope: Google review,
a security assessment, and the privacy policy must change. Stay on `drive.file`.

## macOS

Most Mac support already existed (dylib cores, `~/Library/...` paths, Hiragino CJK font, `.app` / `.dmg` in the release
workflow, cores from `apple/osx/arm64`). Two gaps were fixed:

| Fix | Where |
|---|---|
| "Show the file in the file manager" called `xdg-open` everywhere; now `open` on macOS, `explorer` on Windows | `src/main.rs` (`Pick::ShowFile`) |
| GPU cores (Azahar, 3DS) asking for an OpenGL core context: macOS only makes forward-compatible 3.2–4.1 contexts, so Lantern now sets the flag and clamps the version there | `src/main.rs` (`GlState::create`) |

**Untested:** Lantern has never been compiled or run on a Mac by us; the first CI release build is the first compile.
v0.1.0's app was unsigned, so a downloaded copy said it **"is damaged"** (fix: `xattr -cr /Applications/Lantern.app`). From v0.1.1 it is
ad-hoc signed (`signing-identity = "-"`, entitlements for JIT and unsigned cores in `assets/macos/entitlements.plist`);
the first launch then needs **Privacy & Security → Open Anyway** (README step 3), because it still isn't notarized.
Intel Macs only get a build from source.

## README setup guide

`README.md` → **Setup guide**: 11 `<details>` sections replacing the old "Getting started": Linux, Steam Deck,
macOS, Windows, emulator cores, adding games, console files, saves from other emulators, Drive sync, Bank
sprites, troubleshooting. The old Steam Deck section is now a one-line pointer to it. The in-app Settings → Guide
points there too.

## Website

| | |
|---|---|
| Repo | `Lantern-Emu/lantern-emu.github.io` (public; separate from Lantern) |
| Old site | `magicdongson/magicdongson.github.io` `/lantern/`: should redirect to lantern-emu.github.io |
| URLs | `/` home page; `/privacy/` privacy policy |
| Hosting | GitHub Pages, built from `main`, live a minute after each push |
| Linked from | the Lantern repo's homepage field, the README's top links and Guides table, and Google's consent screen |
| Editing | clone the repo, edit `index.html` (one self-contained page: CSS inline, fonts from Google Fonts), push |
| Images | `*.jpg`: Lantern screenshots (library, Bank, Dex, route guide) with **no game artwork**: Lantern's own covers, no sprite cache (`sprites` / `pokesprite` blocked in a sandbox), Bank in list view; `icon.png` from `assets/icons` |

The privacy policy is what Google's consent screen links to. **Keep it true:** if Lantern starts sending anything new
anywhere (new sites, analytics, more Drive access), update `privacy/index.html` in the same change.

Retake screenshots the same way: separate `HOME` / XDG dirs, no `Game Art`, `sprites` and `pokesprite` made plain files so nothing is extracted, `--windowed` with `LANTERN_WINDOW=1600x900`. Older images with box art and sprites are still in the site repo's git history.

## GitHub repo settings

| Setting | Value |
|---|---|
| Visibility | **Public** (needed: the updater downloads releases without logging in, and the website links to Releases) |
| Description | mentions Linux, Steam Deck, macOS and Google Drive save sync |
| New topics | `macos`, `save-sync`, `google-drive` |
| Variable `LANTERN_GDRIVE_CLIENT_ID` | the OAuth client ID |
| Variable `LANTERN_GDRIVE_CLIENT_SECRET` | the OAuth client secret |
| Variable `LANTERN_UPDATE_PUBKEY` | update-signing public key |
| Secret `LANTERN_UPDATE_PRIVATE_KEY` | update-signing private key |
| Secret `LANTERN_UPDATE_PRIVATE_KEY_PASSWORD` | its password |

Going public also made the full commit history visible, including the author emails on old commits.
The history was scanned for keys and tokens before the switch; none were found.

## Releases and update signing

See [RELEASING.md](../RELEASING.md) for the general process. What was done for the first release:

1. `cargo install cargo-packager --locked --version 0.11.8`
2. `cargo packager signer generate`: key pair at `~/.lantern-update.key` (private) and `~/.lantern-update.key.pub`, password in `~/.lantern-update.key.password` (all mode 600, on the dev machine only).
3. Public key → variable `LANTERN_UPDATE_PUBKEY`; private key and password → the two secrets.
4. Tagged `v0.1.0` (Cargo.toml was already 0.1.0) and pushed: the workflow builds the AppImage, `.dmg` / `.app.tar.gz` and Windows installer, signs them, writes `latest.json` and publishes the release.

**Back up the three key files somewhere safe** (a password manager). Lose the private key or password and every
installed copy will refuse future updates; the only way out is a new key and asking everyone to reinstall.

**Next release:** bump `version` in `Cargo.toml`, commit, `git tag v0.2.0 && git push origin v0.2.0`.

## First release log

| Try | Run | Result | Fix |
|---|---|---|---|
| 1 | tag push | macOS: core download hit GitHub's anonymous API limit | `fetch_cores.py` uses `GITHUB_TOKEN` and retries |
| 2 | manual (moved tags don't trigger) | Windows, macOS: CMake 4 refuses SDL2; Linux: AppImage tool refuses non-executable AppRun | `CMAKE_POLICY_VERSION_MINIMUM=3.5`; pre-download AppImage tools as 755 |
| 3 | [47238928520](https://github.com/Lantern-Emu/Lantern/actions/runs/47238928520) | **All jobs passed; [v0.1.0 published](https://github.com/Lantern-Emu/Lantern/releases/tag/v0.1.0)** | |

The quirks are also in [RELEASING.md](../RELEASING.md#build-quirks-fixed-in-the-workflow) so they're found next time.
`v0.1.0` was moved to each fix commit; nothing had been published, so no one has an older 0.1.0.

**Published files:** `lantern_0.1.0_x86_64.AppImage`, `Lantern_0.1.0_aarch64.dmg`, `Lantern.app.tar.gz`, `lantern_0.1.0_x64-setup.exe`,
their `.sig` files, and `latest.json` (platforms: linux-x86_64, windows-x86_64, macos-aarch64). The website's Download buttons work.

**Checked after publishing (on the dev machine):** the AppImage starts (`--version` → `lantern 0.1.0`), carries the four cores with
licenses and NOTICE.txt, and has the Google Drive client built in. The `.dmg` and the Windows installer haven't been run yet.

**v0.1.1 (2026-12-04):** the Mac app said "is damaged" on download (no signature). Fixed with ad-hoc signing (see [macOS](#macos));
a test build ran first without publishing, and the CI step "Check the Mac app's signature" confirmed a valid signature with the entitlements.

**v0.1.2 (2026-12-04):** from the first real Mac run: the empty library had no hints or Add Game button (on every OS); there was no way out of
full screen on a Mac (now Ctrl+Cmd+F); the Dragon theme's dragon came from whatever sprites that computer had cached (now a built-in outline). Also new: Settings → Google Drive saves.

**v0.1.3 (2026-12-04):** Drive sync puts each game's saves in its own folder in Lantern Saves; loose saves from older versions move in at the next sync.

**From now on, never move a published tag:** bump `version` in `Cargo.toml` for the next release instead. A failed, unpublished
build can still be retried with
`git tag -f vX.Y.Z && git push -f origin vX.Y.Z && gh workflow run release.yml -R Lantern-Emu/Lantern --ref vX.Y.Z -f publish=true`.

## Round 2: shiny pause, 3DS reading, adding games

Commits (on `main`, oldest first; the last one is this round's docs and the unpacking work):

| Commit | What |
|---|---|
| `4e53405` | Save states: make a 3DS core's GL context current to save or load (fixed a crash loading 3DS states) |
| `2ea831d` | A shiny wild Pokémon pauses the game (and every shiny-hunt copy); battle reading for Gen 5 and 3DS; 3DS party |
| `ac2dfad` | The route guide and Nuzlocke places follow the player in the 3DS games |
| `d924665` | Add Game: Y / P ticks every game in a folder |
| (latest) | Unpacking with system tools, progress bar, cancel, size / time warnings; Settings → Frame rate limit |

**Shiny pause.** `Session::check_shiny` (src/main.rs) watches the battle reader and each shiny-hunt
copy (`Hunt::take_shinies`); a new shiny opens the pause menu with a gold "★ SHINY" box, turns
fast-forward off and pauses the sound. Works wherever battles are read: FireRed, LeafGreen, Emerald,
every official DS game and every 3DS game. Not Ruby / Sapphire (no battle reader yet).

**3DS memory.** Azahar gives libretro no memory map, so `retro::Azahar` calls its exported C++
functions (`System::s_instance`, `System::Memory()`, `MemorySystem::GetPointer`) and reads page by
page. Addresses per game, and how the party, foe and place are found, are in
[NUZLOCKE.md](NUZLOCKE.md#for-developers) (party / foe addresses from PokeReader, GPL-3.0,
credited in the README). Place: X / Y and OR / AS keep the shown place name as text (English copies
match the guide); Sun / Moon keep only zones, named through the zone table in memory and
`data/places_sm.tsv` (made by `tools/gen_encounters.py`, which now also needs PKHeX's location
lists as a fourth argument).

**Adding games.** `src/unpack.rs` is new: it unpacks zip / 7z / rar with the first unpacker found
(7-Zip, unrar, bsdtar, unzip; PATH plus Homebrew and Program Files), else Lantern's own decoders, and
holds the shared `Progress` (cancel flag, total size, folder being written, batch note, tool name).
The Add Game screen (`add_ui.rs`: `work_stoppable`, `draw_progress`, `Page::BatchAsk`) draws the bar
with `gfx.rounded`, so every interface style restyles it. Cancel kills the helper or stops Lantern's
own decoder at its next read; RAR without a helper stops only between files. `LANTERN_NO_UNPACKER=1`
forces Lantern's own decoders (for testing).

**Frame rate limit.** `settings.fps_cap` (default 60; 0 = the display's rate); the main loop sleeps
after `present()`. Emulation is paced by the sound queue, so games keep their speed at any cap.

**Testing tips.** Run test builds with their own `XDG_CONFIG_HOME` / `XDG_DATA_HOME` and
`SDL_GAMECONTROLLER_IGNORE_DEVICES_EXCEPT=0x0000/0x0000`, or a controller on the desk drives the test
window too. 3DS needs a GL display: a headless `weston --backend=headless --renderer=gl` works.

**Not done (official games missing features):**

| Gap | Games |
|---|---|
| Nothing live, no route data | Red, Blue, Yellow, Green, Gold, Silver, Crystal |
| No live place / party (no Nuzlocke run tracking) | Diamond, Pearl |
| No battle reading (no shiny pause, no battle panel) | Ruby, Sapphire |
| Addresses checked only on US copies; any region is accepted | GBA and DS games |
| Recognised by English title only | 3DS games (could use the program ID in the file instead) |
| Untested pairs (share their partner's layout) | X, Omega Ruby, Moon, Ultra Moon; D / P battles |

## Round 3: 3DS crash fix and 3DS shiny hunt

Released as **v0.1.10**.

| Commit | What |
|---|---|
| `28424c6` | 3DS: turn off Mesa's threaded GL to stop mid-game crashes |
| `9a80ad2` | Shiny hunt: 3DS games, and both DS screens by default |
| `b7e9602` | Release: 0.1.10 |

**3DS crash.** Five core dumps (`coredumpctl list`) all died in Mesa's glthread inside Azahar's draw
calls: glthread lost track of the core's index buffer while Lantern switched between its own GL
context and the core's, then copied indices from a bogus pointer. `main` sets `mesa_glthread=false`
unless the player set it; PC games launched from Lantern get Mesa's default back. To read such a
dump: fetch Mesa's debug file by build ID from `debuginfod.cachyos.org` and run `addr2line` on the
offsets.

**DS hunt screens.** DS hunts used to start top-screen-only; they now show both (Pause → Shiny hunt
→ "Show the top screen only" toggles).

**3DS shiny hunt.** How the copies work (`src/hunt.rs`, `src/glctx.rs`):

| Piece | Why |
|---|---|
| Hidden window + GL context per copy, made on the main thread, made current on the copy's | SDL windows must be made on the main thread; each copy renders on its own |
| Copies render at 1× (`citra_resolution_factor` override) into a framebuffer of twice the base size | 4 copies at 3× would swamp the GPU; Azahar's max size is for 18× |
| `saves/Azahar` mirrored into `hunt/saves-N/Azahar` (changed files only) | A soft reset reads the game's save from there; copies never write the real one |
| Copies open their core with `RTLD_DEEPBIND` (Linux) | Otherwise C++ template code in the copy resolves to the game's library |
| `unique_to_weak` rewrites the copied file's `STB_GNU_UNIQUE` symbols as weak | glibc shares unique symbols across every library; Azahar's Boost save-state registries were the game's, so a copy loading a state spun forever |

Gaps:

| Gap | Notes |
|---|---|
| A real 3DS hunt to a shiny | Copies should differ after a reset (the game's seed comes from the host's random numbers), unconfirmed |
| 3DS hunt on Windows / macOS | The DEEPBIND and unique-symbol fixes are Linux only; copies may hang there |
| 3DS hunt on the Steam Deck | 4 games is likely too much for it |
| DS both screens seen in a menu | Tile shape checked; Black's touch screen was blank in every test shot (intro) |

## Round 4: route guide shiny icons, Dex grey-out toggle

Commit `6dc7379`. Not in a release yet.

| Change | Where | Setting (`settings.toml`) |
|---|---|---|
| Library route guide: Y / P switches encounter icons to shiny colours (X / N in Pause → Route guide; the panel beside the game follows it); hint reads Shiny / Usual Colours | `route_ui.rs` (`toggle_shiny`, `draw_encounters`' `shiny`) | `route_shiny`, default off |
| Dex: Grey uncaught chip; off shows every species in colour (grid, carousel, forms) | `dex_ui.rs` (`Chip::Grey`) | `dex_grey`, default on |

Tested: sandboxed screenshots (HeartGold route guide with shiny icons, Dex with grey off); `cargo test` passes.

| Gap | Notes |
|---|---|
| Panel beside the game | Follows the setting; H / R3 cycles show → shiny → hide; also X / N in Pause → Route guide. Neither seen in a running game yet |
| Hacks with their own species names (Unbound) | No icons in either mode, as before |

## Accounts and where things live

| Thing | Where | Who has it |
|---|---|---|
| Lantern code | github.com/Lantern-Emu/Lantern (public) | magicdongson (owner), simaanc (collaborator) |
| Website code | github.com/Lantern-Emu/lantern-emu.github.io (public) | Lantern-Emu |
| Google Cloud project `luminous-span-516723-d7` | console.cloud.google.com | the account that created it (the dev's) |
| Saves account | `lanternsaves@gmail.com`: test account, support + developer contact on the consent screen | the dev |
| OAuth client secret | GitHub variable + `~/.config/lantern/gdrive.toml` on the dev machine | never in git |
| Update-signing key + password | `~/.lantern-update.key`, `.pub`, `.password` on the dev machine; copies in GitHub secrets / variable | **back these up** |
| Release build tools | GitHub Actions (`release.yml`); `cargo-packager` 0.11.8 also installed on the dev machine | |

## What's left

| Task | Notes |
|---|---|
| Real Drive round trip | Link on PC → sync a game → link on the Deck (or a second user account) → sync → play → sync back. Check the backup lands in `bank/backups` |
| Try v0.1.0 on real hardware | AppImage on the Steam Deck (Game Mode, Drive link via the button), `.dmg` on a Mac, installer on Windows. Then Settings → Check for updates should say up to date |
| Run Lantern on a real Mac | Launch, add a GBA / DS game, a 3DS game (GL fix), "Show the file", Drive sync |
| Optional: sync on game exit | Call `gdrive::start(vec![game])` when a session ends, if linked; needs a setting to turn it off |
| Optional: 3DS saves | Azahar keeps saves in its own folder tree; not covered by sync yet |
| Optional: Windows | Still 🟠 in FEATURES.md |
| Round 2 gaps | See the table at the end of [Round 2](#round-2-shiny-pause-3ds-reading-adding-games) |
| Round 3 gaps | See the table at the end of [Round 3](#round-3-3ds-crash-fix-and-3ds-shiny-hunt) |
| Unpacking on Mac and Windows | Check bsdtar (built in) and 7-Zip are found and used; cancel kills them |
| Optional: notarize the Mac app | Needs an Apple Developer account ($99/yr); removes the Open Anyway step. Set `APPLE_ID` / `APPLE_PASSWORD` / `APPLE_TEAM_ID` and a real signing identity; cargo-packager then notarizes |
