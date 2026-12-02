# Lantern

## Keep the documentation current

Every change that adds, removes or changes something a player sees or does must update
the docs in the same commit:

- `src/settings_ui.rs` `GUIDE`: the in-app Settings → Guide (controls per screen, where files live).
- `README.md`: highlights, controls table, command line, where things live, guides list.
- `FEATURES.md`: a row per feature with its status (✅ 🟡 🟠 ❌) and how it was tested; bump "Last updated".
- `SPRITES.md`: anything about where Pokémon / item pictures come from or PokéSprite import.
- `docs/NUZLOCKE.md`, `docs/DISCORD.md`: their features.
- GitHub repo description / topics (`gh repo edit`) when the headline features change.

Check button and key names against the code (`nav_from_event` in `src/main.rs`, each
screen's hints) rather than older docs.
