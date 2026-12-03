#!/usr/bin/env python3
"""Writes data/sprite_forms.tsv: which PokéSprite gen 8 icon each species' form shows.

Form numbers are the games' own (as saves store them, and as PKHeX numbers them), so a
form's meaning can depend on the game: those rows carry the generation they apply to.

    python3 tools/sprite_forms.py MAPPING.txt > data/sprite_forms.tsv

MAPPING.txt lists `N slug: 0=file, 1=file, ...` per species (the Gen 8+ numbering),
then context sections ("# Gen7 totem contexts:", "Arceus Gen4:", "Pikachu Gen6:") and the
single-mega list. File names are PokéSprite's (pokemon-gen8/regular/<file>.png); a
"female/" prefix means the female folder.
"""
import re
import sys

rows = []  # (national, ctx, form, file)
section = "default"
for line in open(sys.argv[1], encoding="utf-8"):
    line = line.rstrip("\n")
    if line.startswith("# Gen6/7 single-mega"):
        section = "mega"
        continue
    if line.startswith("# Gen7 totem"):
        section = "7"
        continue
    if line.startswith("Arceus Gen4:"):
        for k, v in re.findall(r"(\d+)=([\w/-]+)", line.split(":", 1)[1]):
            rows.append((493, "4", int(k), v))
        continue
    if line.startswith("Pikachu Gen6:"):
        for k, v in re.findall(r"(\d+)=([\w/-]+)", line.split(":", 1)[1]):
            rows.append((25, "6", int(k), v))
        continue
    if line.startswith("Alcremie") or line.startswith("form ") or line.startswith("#") or not line.strip():
        continue
    if section == "mega":
        m = re.match(r"\s*(\d+): (\S+) (\S+)$", line)
        if m:  # Charizard / Mewtwo: mega X, mega Y
            rows.append((int(m[1]), "*", 1, m[2]))
            rows.append((int(m[1]), "*", 2, m[3]))
            continue
        for n, f in re.findall(r"(\d+):([\w-]+)", line):
            rows.append((int(n), "*", 1, f))
        continue
    m = re.match(r"(\d+) [\w-]+: (.*)$", line)
    if not m:
        continue
    n = int(m[1])
    ctx = "7" if section == "7" else "*"
    for k, v in re.findall(r"(\d+)=([\w/-]+)", m[2]):
        rows.append((n, ctx, int(k), v))

# Alcremie: Lantern reads no Gen 8 saves, so there's no decoration; show the strawberry one.
creams = ["vanilla-cream", "ruby-cream", "matcha-cream", "mint-cream", "lemon-cream", "salted-cream", "ruby-swirl", "caramel-swirl", "rainbow-swirl"]
for i, c in enumerate(creams):
    rows.append((869, "*", i, f"alcremie-{c}-strawberry"))

seen = set()
print("# Which PokéSprite gen 8 icon each form shows (tools/sprite_forms.py; from PKHeX's form")
print("# numbering and PokéSprite's file names). national, games (* = any, else that generation's")
print("# saves only), form, file in pokemon-gen8/<regular|shiny>/ (female/… = the female folder).")
for n, ctx, k, v in sorted(rows, key=lambda r: (r[0], r[1] != "*", r[1], r[2])):
    if (n, ctx, k) in seen:
        continue
    seen.add((n, ctx, k))
    print(f"{n}\t{ctx}\t{k}\t{v}")
