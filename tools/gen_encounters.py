#!/usr/bin/env python3
"""Builds Lantern's offline route data (data/encounters.tsv, data/places_*.tsv, data/gen3_mapsec.tsv).

  gen_encounters.py <pokeapi csv dir> <pokedaisy kotlin dir> <lantern data dir> <pkhex locations dir>

Encounters come from PokeAPI's CSVs (github.com/PokeAPI/pokeapi, data/v2/csv). The DS map-number ->
place-name tables come from PokeDaisy's companion (GPL-3.0, keewhi/pokedaisy-brick, companion/data).
Sun / Moon's place-name ids come from PokeAPI's location_game_indices, with the ids it lacks named
from PKHeX's English location list (GPL-3.0, kwsch/PKHeX,
PKHeX.Core/Resources/text/locations/gen7/text_sm_00000_en.txt).
"""
import csv, re, sys
from collections import defaultdict

api, pd, out, pkhex = sys.argv[1:5]
def rows(n): return list(csv.DictReader(open(f"{api}/{n}.csv", encoding="utf-8")))

VERSIONS = {int(r["id"]): r["identifier"] for r in rows("versions")}
KEEP = [v for v in range(7, 31) if v not in (19, 20)]  # Gen 3 to Gen 7
loc_name = {r["location_id"]: r["name"] for r in rows("location_names") if r["local_language_id"] == "9"}
areas = {r["id"]: r for r in rows("location_areas")}
slots = {r["id"]: r for r in rows("encounter_slots")}
methods = {r["id"]: r["identifier"] for r in rows("encounter_methods")}
species = {r["id"]: r["species_id"] for r in rows("pokemon")}
cond_name = {r["encounter_condition_value_id"]: r["name"] for r in rows("encounter_condition_value_prose") if r["local_language_id"] == "9"}
# The default states (no swarm, radio off, ...) say nothing; the rest get short names.
NEUTRAL = {"2", "7", "8", "14", "36", "38", "43"}
SHORT = {"In the morning": "Morning", "During the day": "Day", "At night": "Night", "During a swarm": "Swarm",
         "Using PokéRadar": "Poké Radar", "During Spring": "Spring", "During Summer": "Summer",
         "During Autumn": "Autumn", "During Winter": "Winter",
         "Headbutt Tree (Common)": "Common trees", "Headbutt Tree (Rare)": "Rare trees"}
conds = defaultdict(list)
for r in rows("encounter_condition_value_map"):
    v = r["encounter_condition_value_id"]
    if v not in NEUTRAL:
        n = cond_name.get(v, "")
        conds[r["encounter_id"]].append(SHORT.get(n, n))

def area_label(ident):
    if not ident: return ""
    words = []
    for w in ident.split("-"):
        words.append(w.upper() if re.fullmatch(r"b?\d+f|[a-z]?\d+[a-z]?", w) and any(c.isdigit() for c in w) and w.endswith("f") else w.capitalize())
    return " ".join(words)

# (version, location, area, method) -> species -> {condition-set: (rate, min, max)}
table = defaultdict(lambda: defaultdict(dict))
seen = set()
for r in rows("encounters"):
    v = int(r["version_id"])
    if v not in KEEP: continue
    a = areas[r["location_area_id"]]
    s = slots[r["encounter_slot_id"]]
    key = (VERSIONS[v], loc_name.get(a["location_id"], "?"), area_label(a["identifier"]), methods[s["encounter_method_id"]])
    c = " + ".join(sorted(set(x for x in conds.get(r["id"], []) if x)))
    sp = species.get(r["pokemon_id"], r["pokemon_id"])
    rate = int(s["rarity"] or 0)
    seen_key = (key, sp, c, r["encounter_slot_id"])
    if seen_key in seen: continue  # same slot listed again under a neutral condition
    seen.add(seen_key)
    old = table[key][sp].get(c)
    lo, hi = int(r["min_level"]), int(r["max_level"])
    if old: table[key][sp][c] = (old[0] + rate, min(old[1], lo), max(old[2], hi))
    else: table[key][sp][c] = (rate, lo, hi)

TIMES = ["Morning", "Day", "Night"]
SEASONS = ["Spring", "Summer", "Autumn", "Winter"]
n = 0
with open(f"{out}/encounters.tsv", "w", encoding="utf-8") as f:
    f.write("# version\tlocation\tarea\tmethod\tspecies\tmin\tmax\trate%\tonly when\n")
    for key in sorted(table):
        groups = set()
        for per in table[key].values(): groups.update(per)
        all_terms = set(t for c in groups for t in c.split(" + ") if t)
        def kind(t): return "time" if t in TIMES else "season" if t in SEASONS else "special"
        out_rows = []
        for sp, per in table[key].items():
            normal = {c: v for c, v in per.items() if not any(kind(t) == "special" for t in c.split(" + ") if t)}
            use = normal or per
            rates = [x[0] for x in use.values()]
            lo = min(x[1] for x in use.values()); hi = max(x[2] for x in use.values())
            if normal:
                notes = []
                for k, pool in (("time", TIMES), ("season", SEASONS)):
                    present = [t for t in pool if t in all_terms]
                    if "" in normal or not present: continue
                    have = [t for t in present if any(t in c.split(" + ") for c in normal)]
                    if have and len(have) < len(present): notes.append(" / ".join(have))
                note = ", ".join(notes)
            else:
                mine = set(t for c in per for t in c.split(" + ") if t and kind(t) == "special")
                every = set(t for t in all_terms if kind(t) == "special")
                note = "" if mine == every and not any("" == c for c in groups) else " / ".join(sorted(mine))
            rate = f"{min(rates)}-{max(rates)}" if min(rates) != max(rates) else str(rates[0])
            out_rows.append((0 if normal else 1, -max(rates), sp, lo, hi, rate, note))
        for _, _, sp, lo, hi, rate, note in sorted(out_rows, key=lambda r: (r[0], r[1])):
            f.write("\t".join([*key, str(sp), str(lo), str(hi), rate, note]) + "\n"); n += 1
print("encounter rows", n)

# Gen 3: region map section id -> location name.
with open(f"{out}/gen3_mapsec.tsv", "w", encoding="utf-8") as f:
    for r in rows("location_game_indices"):
        if r["generation_id"] == "3" and r["location_id"] in loc_name:
            f.write(f"{r['game_index']}\t{loc_name[r['location_id']]}\n")

# DS: map header / zone id -> place name.
def kmap(text, name):
    m = re.search(rf"val {name}: Map<Int, String> = mapOf\((.*?)\n\)", text, re.S)
    return {int(a): b for a, b in re.findall(r'(\d+) to "((?:[^"\\]|\\.)*)"', m.group(1))}
def kids(text, const):
    m = re.search(rf'const val {const} =\s*((?:"[^"]*"\s*\+?\s*)+)', text)
    s = "".join(re.findall(r'"([^"]*)"', m.group(1)))
    return [int(x) for x in s.split(",")]
def write(name, d):
    with open(f"{out}/places_{name}.tsv", "w", encoding="utf-8") as f:
        for k in sorted(d): f.write(f"{k}\t{d[k]}\n")
t = open(f"{pd}/Gen4TablesPlatinum.kt", encoding="utf-8").read(); write("platinum", kmap(t, "mapPlacesPlatinum"))
t = open(f"{pd}/Gen4TablesHeartGold.kt", encoding="utf-8").read(); write("heartgold", kmap(t, "mapPlacesHeartGold"))
for game, f_, ids, names in [("black", "Gen5TablesBlack", "MAP_PLACE_IDS_BLACK", "placeNamesBlack"), ("black2", "Gen5TablesBlack2", "MAP_PLACE_IDS_BLACK2", "placeNamesBlack2")]:
    t = open(f"{pd}/{f_}.kt", encoding="utf-8").read()
    nm = kmap(t, names)
    write(game, {z: nm.get(p, "") for z, p in enumerate(kids(t, ids)) if nm.get(p, "").strip("－ ")})

# Sun / Moon and Ultra Sun / Ultra Moon: place-name id (a zone's place, and a Pokémon's met
# location) -> place name. X / Y and Omega Ruby / Alpha Sapphire show the name itself.
pk = [l.rstrip("\n") for l in open(f"{pkhex}/gen7/text_sm_00000_en.txt", encoding="utf-8-sig")]
d = {i: n for i, n in enumerate(pk) if i % 2 == 0 and n.strip() and i > 2}
for r in rows("location_game_indices"):
    i = int(r["game_index"])
    if r["generation_id"] == "7" and i < 30000 and r["location_id"] in loc_name:
        d[i] = loc_name[r["location_id"]]
write("sm", d)
print("ok")
