#!/usr/bin/env python3
"""Builds data/move_details.tsv, the move info card's data, from PokeAPI's CSV data
(ripped from the official games; https://github.com/PokeAPI/pokeapi/tree/master/data/v2/csv):
moves.csv, move_changelog.csv, move_flavor_text.csv, move_effect_prose.csv.

One row per move per generation it changed in (3, 4, 5, then 9 for today's games);
a game uses the row with the highest generation not above its own:

    id  gen  type  power  pp  accuracy  priority  class  effect  description

type: Lantern's order (0 Normal … 17 Fairy, 18 ???); power / accuracy 0 = none, varies
or never misses; class p physical, s special, - status (Gen 3 by the move's type); effect: what
it does (PokeAPI's short effect); description: the game's own text (Emerald, HeartGold /
SoulSilver, Black 2 / White 2, then the newest game with one).

    python3 tools/gen_moves.py <folder with the CSVs>
"""
import csv
import re
import sys

src = sys.argv[1]
EN = "9"
GENS = [(3, 6), (4, 10), (5, 14), (9, None)]  # generation, version group for its text
CLASS = {"1": "-", "2": "p", "3": "s"}


def rows(name):
    with open(f"{src}/{name}.csv", newline="", encoding="utf-8") as f:
        return list(csv.DictReader(f))


moves = {int(r["id"]): r for r in rows("moves") if int(r["id"]) < 10000 and r["type_id"] and int(r["type_id"]) <= 18}
changes = rows("move_changelog")
vgs = rows("version_groups")
gen_of_vg = {int(r["id"]): int(r["generation_id"]) for r in vgs}
order = {int(r["id"]): int(r["order"]) for r in vgs}  # ids aren't in release order
texts = {}
for r in rows("move_flavor_text"):
    if r["language_id"] == EN:
        texts.setdefault(int(r["move_id"]), {})[int(r["version_group_id"])] = r["flavor_text"]
effects = {r["move_effect_id"]: r["short_effect"] for r in rows("move_effect_prose") if r["local_language_id"] == EN}


def clean(t):
    t = t.replace("\xad\n", "").replace("-\n", "-").replace("\n", " ").replace("\x0c", " ").replace("\xad", "")
    t = re.sub(r"\[([^\]]*)\]\{[a-z]+:([a-z0-9-]+)\}", lambda m: m.group(1) or m.group(2).replace("-", " "), t)
    return re.sub(r"\s+", " ", t).strip()


def text_for(mid, vg):
    t = texts.get(mid, {})
    if vg is not None:
        # That game's text, else the nearest earlier one of the same generation.
        for v in sorted((v for v in t if order[v] <= order[vg] and gen_of_vg[v] == gen_of_vg[vg]), key=lambda v: -order[v]):
            return t[v]
        return ""
    return t[max(t, key=order.get)] if t else ""


out = []
for mid in sorted(moves):
    m = moves[mid]
    prev = None
    for gen, vg in GENS:
        if int(m["generation_id"]) > gen:
            continue
        v = {k: m[k] for k in ("type_id", "power", "pp", "accuracy", "priority", "effect_id", "effect_chance")}
        # A changelog row holds the values from before its game: apply the newest first,
        # so the oldest one after this generation wins.
        last = max(order[x] for x, g in gen_of_vg.items() if g == gen)
        mine = [c for c in changes if int(c["move_id"]) == mid and order[int(c["changed_in_version_group_id"])] > last]
        for c in sorted(mine, key=lambda c: -order[int(c["changed_in_version_group_id"])]):
            for k in v:
                if c.get(k):
                    v[k] = c[k]
        ty = int(v["type_id"]) - 1
        if ty > 17:
            ty = 18  # ??? (Curse before Gen 5)
        cls = CLASS.get(m["damage_class_id"], "-")
        if gen == 3 and cls != "-":
            cls = "p" if ty <= 8 else "s"
        eff = effects.get(v["effect_id"], "").replace("$effect_chance", v["effect_chance"] or "")
        row = [ty, v["power"] or 0, v["pp"] or 0, v["accuracy"] or 0, v["priority"] or 0, cls, clean(eff), clean(text_for(mid, vg) or "")]
        if row != prev:
            out.append("\t".join(map(str, [mid, gen] + row)))
        prev = row

with open("data/move_details.tsv", "w", encoding="utf-8") as f:
    f.write("\n".join(out) + "\n")
print(len(out), "rows")
