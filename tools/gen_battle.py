#!/usr/bin/env python3
"""Builds the battle panel's and Nuzlocke tracker's data from PokeAPI's CSV data
(moves.csv and pokemon_species.csv from
https://github.com/PokeAPI/pokeapi/tree/master/data/v2/csv):

data/move_info.tsv: move id, type (Lantern's order: 0 Normal … 17 Fairy), power
(0 = none or varies), damage class (p physical, s special, - status).

data/families.tsv: national number, evolution family (the first species of its
line), 1 if legendary or mythical.

    python3 tools/gen_battle.py <folder with the two CSVs>
"""
import csv
import sys

src = sys.argv[1]
CLASS = {"1": "-", "2": "p", "3": "s"}
with open(f"{src}/moves.csv", newline="", encoding="utf-8") as f, open("data/move_info.tsv", "w") as out:
    for r in sorted(csv.DictReader(f), key=lambda r: int(r["id"])):
        i = int(r["id"])
        if i > 10000 or not r["type_id"]:
            continue
        t = int(r["type_id"]) - 1  # PokeAPI 1 Normal … 18 Fairy
        if t > 17:
            continue  # ??? / Shadow
        out.write(f"{i}\t{t}\t{r['power'] or 0}\t{CLASS.get(r['damage_class_id'], '-')}\n")

with open(f"{src}/pokemon_species.csv", newline="", encoding="utf-8") as f:
    rows = {int(r["id"]): r for r in csv.DictReader(f) if int(r["id"]) < 10000}


def base(i):
    while rows[i]["evolves_from_species_id"]:
        i = int(rows[i]["evolves_from_species_id"])
    return i


with open("data/families.tsv", "w") as out:
    for i in sorted(rows):
        r = rows[i]
        legend = "1" if r["is_legendary"] == "1" or r["is_mythical"] == "1" else "0"
        out.write(f"{i}\t{base(i)}\t{legend}\n")
