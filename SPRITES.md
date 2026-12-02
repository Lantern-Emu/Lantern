# Poké Bank sprites

The Poké Bank shows a picture of each Pokémon in its detail panel. Lantern doesn't ship
any Pokémon images: every picture comes from files already on your computer.

## Where the pictures come from

When the Bank scans your saves (when you open it, or with X / Y), Lantern reads the
sprites your Pokémon need and keeps a copy in `~/.local/share/lantern/sprites`, so it
works offline after that. Each Pokémon is matched by National Dex number and shininess
(fakemon by name).

| Your game | Where its sprites come from |
|---|---|
| FireRed, and GBA hacks built on it (Unbound…) | The ROM's own sprite tables |
| Diamond / Pearl / Platinum / HeartGold / SoulSilver, and hacks | The ROM's sprite archive |
| Black / White / Black 2 / White 2, and hacks | The ROM's sprite archive |
| Pokémon Essentials fan games | The game's `Graphics` folder |
| 3DS games, other GBA hacks | No sprites of their own: see below |

A Pokémon whose game has no sprite uses, in order:

1. a **PokéSprite** box icon, if you've imported PokéSprite (below);
2. the same species' sprite from another of your games.

Settings → **Poké Bank pictures** chooses which comes first when both exist: the sprite
from the Pokémon's own game (the default), or the PokéSprite icon.

To see what each game got: `lantern --bank-sprites`.

## Adding PokéSprite icons

[PokéSprite](https://github.com/msikma/pokesprite) is a collection of the Pokémon box
icons from the main games, normal and shiny, for every species up to Sword / Shield.
Lantern can use your own copy of it.

1. Go to <https://github.com/msikma/pokesprite>, press **Code → Download ZIP**, and save
   `pokesprite-master.zip` (about 9 MB) anywhere, e.g. Downloads.
2. In Lantern: **Settings → Import console files…**, then pick the zip. Lantern
   recognises it and imports the icons. Or from a terminal:

   ```sh
   lantern --import-pokesprite ~/Downloads/pokesprite-master.zip
   ```

3. Open the Poké Bank. Pokémon without a sprite from their own game now show their box
   icon (or every Pokémon does, with Settings → Poké Bank pictures → PokéSprite icons
   first).

Lantern only takes the PNGs in PokéSprite's `pokemon-gen8/regular` and `shiny` folders
that are named after a species, and saves them as `~/.local/share/lantern/pokesprite/
regular/0025.png` and so on. Nothing else in the zip is read or run. Importing again
replaces them; deleting that folder removes them. A copy of the zip itself is kept in
`~/Games/Lantern/Imports/PokéSprite`, so clearing Downloads doesn't lose it.

PokéSprite's code is MIT-licensed, but its sprite images are © Nintendo / Creatures Inc.
/ GAME FREAK Inc. (see its readme). That's why Lantern doesn't include them and each
person imports their own copy for their own use.
