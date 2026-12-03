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
| Pokémon Essentials fan games | the game's `Graphics` folder, numbered as its `PBS/pokemon.txt` numbers them (animated strips show their first frame) |
| 3DS games, other GBA hacks | none: borrowed from another of your games (official first) |

The main Pokédex borrows only from official games and hacks / fan games that agree with
the official facts; a species none of those has stays blank until the box icons are
downloaded. `lantern --bank-sprites` reports what each game got.

## Box icons (PokéSprite and PKHeX)

The same box icons PKHeX shows, downloaded on request, used for every Pokémon so all
match and keep their relative sizes; held items and item gifts get item icons too. A fan
game's own new Pokémon keep the game's sprite.

| Icons | From |
|---|---|
| #1–905: every form, shiny, female; items | [PokéSprite](https://github.com/msikma/pokesprite) `pokemon-gen8`, `items` |
| #1–1025: every form, shiny, female | [PKHeX](https://github.com/kwsch/PKHeX)'s box icons (same 68×56 canvas) |

**Which set:** **Settings → Pokémon icon style**, switched at once. PokéSprite (default):
PokéSprite's, with PKHeX's for what it lacks (#906–1025, Paldean Tauros / Wooper, Bloodmoon
Ursaluna, Legend Arceus). PKHeX: PKHeX's for every Pokémon and form, PokéSprite's where
PKHeX has none or an older save numbers the form differently (Gen 6 Pikachu). Items are
always PokéSprite's.

**Getting them:** the Poké Bank asks the first time it opens (A downloads, B doesn't ask
again); **Settings → Poké Bank pictures** downloads or repairs them any time, and shows
progress; or `lantern --get-sprites`. About 8 MB, into `~/.local/share/lantern/pokesprite/`.
A PokéSprite zip still imports through **Settings → Import console files…** or
`lantern --import-pokesprite ZIP`; the Poké Bank then offers to fetch the missing PKHeX
icons (once per icon list; a newer Lantern listing more icons asks again).

**Checked:** files come from each repository at a pinned commit, and each one is kept only
if its SHA-256 matches `data/sprite_manifest.tsv` (zip imports too). A changed or swapped
file upstream is never used; running the download again replaces any local file that no
longer matches and removes files the list doesn't name. To move to newer upstream icons,
run `tools/sprite_manifest.py` (new commits) and commit the list; Lantern then fetches
only the files whose hash changed.

**Which icon:** forms and gender are picked the way PKHeX does (`data/sprite_forms.tsv`,
made by `tools/sprite_forms.py`): the save's form number as that generation means it (Gen 6
cosplay vs Gen 7 cap Pikachu, Gen 4 Arceus, Gen 7 totems), female icons where the species
looks different (Hippowdon, Unfezant, Frillish, Pyroar…, Meowstic / Indeedee by form),
the shiny icon if there is one, else the usual colours. Gen 3 saves give gender and
Unown's letter from the personality value; a hack's regional form shows the regional icon
when the species has only one.

Both projects' images are © Nintendo / Creatures Inc. / GAME FREAK Inc., so Lantern
doesn't include them: each person downloads their own copy.
