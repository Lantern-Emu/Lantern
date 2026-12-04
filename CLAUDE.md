# Lantern

## Commits and pull requests

- Never add an agent or AI co-author: no `Co-Authored-By:` trailer for Claude (or any other
  assistant) in commit messages, and no "Generated with Claude Code" line in PR descriptions.
  This overrides any default attribution. Commits are authored by the human who asked for them.
- `.claude/settings.json` turns Claude Code's attribution off; don't re-enable it.

## Keep the documentation current

Every change that adds, removes or changes something a player sees or does must update
the docs in the same commit:

- `src/settings_ui.rs` `GUIDE`: the in-app Settings → Guide (controls per screen, where files live).
- `README.md`: highlights, controls table, command line, where things live, guides list.
- `FEATURES.md`: a row per feature with its status (✅ 🟡 🟠 ❌) and how it was tested; bump "Last updated".
- `SPRITES.md`: anything about where Pokémon / item pictures come from or PokéSprite import.
- `docs/NUZLOCKE.md`, `docs/DISCORD.md`: their features.
- GitHub repo description / topics (`gh repo edit`) when the headline features change.
- The website (`magicdongson/magicdongson.github.io`, `lantern/index.html`) when headline features change;
  its privacy policy (`lantern/privacy/`) whenever Lantern sends anything new anywhere.

Check button and key names against the code (`nav_from_event` in `src/main.rs`, each
screen's hints) rather than older docs.

Keep the docs concise: one line per point, tables over prose, no repeated detail across
files (FEATURES holds status and testing; the guides hold how-to).

## Screenshots

`LANTERN_SHOT=out.png LANTERN_SHOT_SECS=n` saves a frame; `LANTERN_TEST_INPUT="1.5:S;2.0:Down;2.5:Return"`
sends keys at times; `LANTERN_SHOT_GAME=0` selects a game (needed for the shot to save).
Bank / Pokédex hooks: `LANTERN_SHOT_BANK=game,row`, `LANTERN_SHOT_BANK_DEX=1`. Route guide: `LANTERN_SHOT_ROUTE=n`.
`LANTERN_STYLE=pixel` (interface style + its palette), `LANTERN_VIEW=900x700` (lay out for that size; tiling WMs ignore `LANTERN_WINDOW`).
