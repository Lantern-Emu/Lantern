# Poké Bank sprites

The Poké Bank (list rows, tiles and the detail panel), the Pokédex and the event-gift
screen show a picture of each Pokémon, all drawn the same way and at one scale. Lantern
doesn't ship any Pokémon images: every picture comes from files already on your computer.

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

Without PokéSprite, a Pokémon whose game has no sprite borrows the same species' sprite
from another of your games (official games first).

Once you've imported **PokéSprite** (below), its icons are used for every Pokémon and
form, so they all match and keep their sizes relative to each other (a Charmander is
smaller than a Charizard). A fan game's own new Pokémon still use the game's sprite.
Settings → **Poké Bank pictures** shows which set is in use.

Sprites animated in strips (some fan games) show their first frame.

To see what each game got: `lantern --bank-sprites`.

## Adding PokéSprite icons

[PokéSprite](https://github.com/msikma/pokesprite) is a collection of the Pokémon box
icons from the main games (normal, shiny and female, megas and regional forms) and item
icons. Lantern can use your own copy of it.

1. Go to <https://github.com/msikma/pokesprite>, press **Code → Download ZIP**, and save
   `pokesprite-master.zip` (about 9 MB) anywhere, e.g. Downloads.
2. In Lantern: **Settings → Import console files…**, then pick the zip. Lantern
   recognises it and imports the icons. Or from a terminal:

   ```sh
   lantern --import-pokesprite ~/Downloads/pokesprite-master.zip
   ```

3. Open the Poké Bank or Pokédex: every Pokémon now shows its box icon, and held items
   and item gifts show their item icon.

Lantern only takes PNGs with plain names (a–z, 0–9, -) from PokéSprite's `pokemon-gen8`
folder (about 1,330 species and forms: regular, shiny, female) and its `items` folder
(about 1,070 icons). Each is decoded and saved again under
`~/.local/share/lantern/pokesprite/gen8/` and `…/pokesprite/items/`, so nothing in the
zip decides where a file goes. Nothing else in the zip is read or run. Importing again
replaces them; deleting that folder removes them. A copy of the zip itself is kept in
`~/Games/Lantern/Imports/PokéSprite`, so clearing Downloads doesn't lose it.

PokéSprite's code is MIT-licensed, but its sprite images are © Nintendo / Creatures Inc.
/ GAME FREAK Inc. (see its readme). That's why Lantern doesn't include them and each
person imports their own copy for their own use.
