#!/usr/bin/env python3
"""Builds data/species.tsv (every official Pokémon, National Dex order) from PokeAPI's
CSV data: pokemon_species.csv and pokemon_species_names.csv from
https://github.com/PokeAPI/pokeapi/tree/master/data/v2/csv

Columns: national number, English name, growth rate id, gender rate, identifier.

    python3 tools/gen_species.py <folder with the two CSVs> > data/species.tsv
"""
import csv
import sys

src = sys.argv[1]
names = {}
with open(f"{src}/pokemon_species_names.csv", newline="", encoding="utf-8") as f:
    for r in csv.DictReader(f):
        if r["local_language_id"] == "9":  # English
            names[int(r["pokemon_species_id"])] = r["name"]
with open(f"{src}/pokemon_species.csv", newline="", encoding="utf-8") as f:
    rows = sorted(csv.DictReader(f), key=lambda r: int(r["id"]))
# The games' own species tables list these as their male form (always male; the female
# form is a separate entry), which is what save conversion needs.
GENDER = {678: "0", 876: "0"}  # Meowstic, Indeedee
for r in rows:
    i = int(r["id"])
    if i > 10000:  # PokeAPI's extra forms, not species
        continue
    print(f"{i}\t{names[i]}\t{r['growth_rate_id']}\t{GENDER.get(i, r['gender_rate'])}\t{r['identifier']}")
