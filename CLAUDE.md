# Lantern

A controller-first emulator front end for fan-favourite handheld RPGs: GBA, DS, 3DS and
PC fan games in one library, with a save Bank, a Dex, a live route guide, Nuzlocke
tracking and Google Drive save sync. Rust + SDL2, games run through libretro cores.
Built for the Steam Deck; also Linux, macOS and Windows.

Read these first, and keep them open while you work:

- `README.md`: what players see, controls, command line, where files live.
- `FEATURES.md`: every feature with its status and how it was tested.
- `RELEASING.md`: how a version is built, signed and published, and the known quirks.
- `docs/HANDOFF.md`: the latest round of work, accounts and settings, what's left.
- `SPRITES.md`, `docs/NUZLOCKE.md`, `docs/DISCORD.md`, `docs/SYNC.md`: one feature each.

## Cardinal rules

These aren't negotiable.

1. **Stay on the right side of the law.** Lantern never includes, downloads or links to
   games, BIOS files or console keys, and never decrypts games or removes copy protection:
   players bring dumps of games they own. Nintendo's images (box icons, artwork) are
   downloaded on request from their public sources, never committed or bundled. In the
   interface and docs our features are the **Bank** and the **Dex**; don't name them after
   official products. Keep the "not affiliated" line wherever the project presents itself.
2. **License and credit.** Lantern is GPL-3.0-or-later because it includes GPL code and
   data (PKHeX, PokeDaisy). Anything taken from another project keeps its license and gets
   a line in README's Credits; check that its license allows it before adding it.
3. **Docs change with the code.** Anything a player sees or does changes the docs in the
   same commit (see [Keep the documentation current](#keep-the-documentation-current)).
4. **Controller first.** Every screen works with a gamepad alone, at Steam Deck size
   (1280×800), and shows its button hints. Mouse, touch and keyboard come on top.
5. **One job per file; reuse before adding.** Search the repo before writing something
   new. Never keep two copies of the same logic or data.
6. **Generated data is regenerated, not hand-edited.** A file in `data/` that a script in
   `tools/` produces is changed by fixing the script and running it again.
7. **Nothing leaves the machine silently.** Any new network request is something the player
   asked for or can turn off, and it updates the website's privacy policy.
8. **Updates must keep working.** Bump `version` in `Cargo.toml` for a release; never
   change the update endpoint, the signing key or `latest.json`'s shape without reading
   `RELEASING.md` first. A broken updater strands every installed copy.

## Repo map

| Path | Purpose |
|---|---|
| `src/main.rs` | Start-up, the command line, the library screen, the screen loop and input (`nav_from_event`). |
| `src/*_ui.rs` | One screen each: add game, Bank, Dex, route guide, saves, settings, controls. |
| `src/bank/` | Reading and writing saves per generation, conversion between games. |
| `src/retro.rs` | The libretro core host. |
| `src/update.rs`, `build.rs` | The signed in-app updater and the commit it was built from. |
| `data/` | Built-in game data (species, moves, items, encounters, gifts), mostly generated. |
| `tools/` | Scripts that regenerate `data/` and fetch the emulator cores. |
| `assets/` | Fonts, icons, Steam artwork, macOS bundle files. |
| `.github/` | The release workflow and its manifest script. |

## Build and test

- `cargo build --release`, `cargo test --release`. Needs SDL2 and current stable Rust.
- `python3 tools/fetch_cores.py <platform>` puts the emulator cores in `cores/` to run games.
- Test on the Steam Deck (or a 1280×800 window) when a screen's layout changes.

## Commits and pull requests

- Subject: `Area: what changed`, plain words, 72 characters or fewer, no final period
  (for example `Drive sync: match a save by its own file name too`). The body says why.
- Never add an agent or AI co-author: no `Co-Authored-By:` trailer for Claude (or any other
  assistant), no `Claude-Session:` or other tool trailers, and no "Generated with Claude
  Code" line in PR descriptions. This overrides any default attribution. Commits are
  authored by the human who asked for them.
- `.claude/settings.json` turns Claude Code's attribution off; don't re-enable it.
- Work on a branch and open a pull request; a normal merge is fine.
- Never skip hooks or checks (`--no-verify`).

## Code style

- Code should read on its own. Comment the *why* when it isn't obvious, never the *what*.
- Delete dead code instead of commenting it out.
- Player-facing text is short and plain: say what happens, not how it works.

## Keep the documentation current

Every change that adds, removes or changes something a player sees or does must update
the docs in the same commit:

- `src/settings_ui.rs` `GUIDE`: the in-app Settings → Guide (controls per screen, where files live).
- `README.md`: highlights, controls table, command line, where things live, guides list.
- `FEATURES.md`: a row per feature with its status (✅ 🟡 🟠 ❌) and how it was tested; bump "Last updated".
- `SPRITES.md`: anything about where Pokémon / item pictures come from or PokéSprite import.
- `docs/NUZLOCKE.md`, `docs/DISCORD.md`, `docs/SYNC.md`: their features.
- GitHub repo description (`gh repo edit`) when the headline features change.
- The website (`Lantern-Emu/lantern-emu.github.io`, `index.html`) when headline features change;
  its privacy policy (`privacy/`) whenever Lantern sends anything new anywhere.

Check button and key names against the code (`nav_from_event` in `src/main.rs`, each
screen's hints) rather than older docs.

Keep the docs concise: one line per point, tables over prose, no repeated detail across
files (FEATURES holds status and testing; the guides hold how-to).

## Screenshots

`LANTERN_SHOT=out.png LANTERN_SHOT_SECS=n` saves a frame; `LANTERN_TEST_INPUT="1.5:S;2.0:Down;2.5:Return"`
sends keys at times; `LANTERN_SHOT_GAME=0` selects a game (needed for the shot to save).
Bank / Dex hooks: `LANTERN_SHOT_BANK=game,row`, `LANTERN_SHOT_BANK_DEX=1` (`=133`: at that species). Route guide: `LANTERN_SHOT_ROUTE=n`.
`LANTERN_STYLE=pixel` (interface style + its palette), `LANTERN_VIEW=900x700` (lay out for that size; tiling WMs ignore `LANTERN_WINDOW`).
Without a display: `SDL_VIDEODRIVER=offscreen`.
