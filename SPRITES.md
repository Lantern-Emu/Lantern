# Pokémon pictures

The Poké Bank (list, tiles, details), the Pokédex and the gift screen show each Pokémon
the same way, at one scale. Lantern ships no Pokémon images: every picture comes from
files already on your computer.

## From your games

When the Bank scans your saves (on opening, or X / Y), Lantern reads the sprites your
Pokémon need and caches them in `~/.local/share/lantern/sprites`, so they work offline
after that. Pokémon are matched by National Dex number and shininess (fakemon by name).

| Your game | Sprites from |
|---|---|
| FireRed and GBA hacks built on it (Unbound…) | the ROM's sprite tables |
| Diamond / Pearl / Platinum / HeartGold / SoulSilver and hacks | the ROM's sprite archive |
| Black / White / Black 2 / White 2 and hacks | the ROM's sprite archive |
| Pokémon Essentials fan games | the game's `Graphics` folder (animated strips show their first frame) |
| 3DS games, other GBA hacks | none: borrowed from another of your games (official first) |

`lantern --bank-sprites` reports what each game got.

## PokéSprite icons

Import your own copy of [PokéSprite](https://github.com/msikma/pokesprite) and its icons
are used for every Pokémon and form (normal, shiny, female, megas, regional forms), so
all match and keep their relative sizes; held items and item gifts get item icons too.
A fan game's own new Pokémon keep the game's sprite. Settings → **Poké Bank pictures**
shows which set is in use.

1. On <https://github.com/msikma/pokesprite>, **Code → Download ZIP** (about 9 MB).
2. In Lantern, **Settings → Import console files…** and pick the zip, or:

   ```sh
   lantern --import-pokesprite ~/Downloads/pokesprite-master.zip
   ```

Only plainly named PNGs (a–z, 0–9, -) from `pokemon-gen8` (~1,330) and `items` (~1,070)
are taken; each is decoded and re-saved under `~/.local/share/lantern/pokesprite/gen8/`
and `…/items/`, so nothing in the zip decides where files go, and nothing else in it is
read or run. Importing again replaces them; deleting the folder removes them. The zip is
kept in `~/Games/Lantern/Imports/PokéSprite`.

PokéSprite's code is MIT-licensed, but its images are © Nintendo / Creatures Inc. /
GAME FREAK Inc., so Lantern doesn't include them: each person imports their own copy.
