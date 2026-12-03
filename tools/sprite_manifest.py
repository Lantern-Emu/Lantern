#!/usr/bin/env python3
"""Writes data/sprite_manifest.tsv: every Pokémon / item icon Lantern downloads, at a
pinned commit of each source, with its SHA-256. Lantern only keeps a downloaded (or
imported) file whose hash matches, so a changed or tampered file upstream is never used.

    python3 tools/sprite_manifest.py [POKESPRITE_COMMIT] [PKHEX_COMMIT] > data/sprite_manifest.tsv

To move to newer upstream icons: run it with the new commits (default: each repo's
current default branch), check the diff, commit. Lantern re-downloads only the files whose
hash changed.

Sources:
- msikma/pokesprite: pokemon-gen8 (regular, shiny, female) for #1-905 and their forms,
  and items/.
- kwsch/PKHeX: its "Artwork" box icons (same 68x56 canvas) for what PokéSprite lacks:
  #906-1025 and the later forms of older species (Paldean Tauros / Wooper, Bloodmoon
  Ursaluna, Legend Arceus).
"""
import concurrent.futures
import hashlib
import json
import os
import re
import sys
import urllib.parse
import urllib.request

POKESPRITE = "msikma/pokesprite"
PKHEX = "kwsch/PKHeX"
PKHEX_IMG = "PKHeX.Drawing.PokeSprite/Resources/img"
# Forms of species before #906 that PokéSprite has no icon for.
PKHEX_EXTRA = {"128-1", "128-2", "128-3", "194-1", "901-1", "493-18"}
PLAIN = re.compile(r"^[a-z0-9-]+\.png$")


def api(path):
    h = {"Accept": "application/vnd.github+json", "User-Agent": "lantern-sprite-manifest"}
    if os.environ.get("GITHUB_TOKEN"):  # optional: the API allows 60 calls an hour without one
        h["Authorization"] = f"Bearer {os.environ['GITHUB_TOKEN']}"
    with urllib.request.urlopen(urllib.request.Request(f"https://api.github.com/{path}", headers=h), timeout=60) as r:
        return json.load(r)


def head(repo):
    return api(f"repos/{repo}/commits/HEAD")["sha"]


TREES = {}


def tree(repo, commit, path):
    """(name, type) of the entries in one folder of a commit. One recursive listing per
    top folder, found by walking down from the root (a few API calls per repo)."""
    top = PKHEX_IMG if repo == PKHEX else ""
    key = (repo, commit)
    if key not in TREES:
        sha = api(f"repos/{repo}/git/commits/{commit}")["tree"]["sha"]
        for part in filter(None, top.split("/")):
            t = api(f"repos/{repo}/git/trees/{sha}")
            sha = next(e["sha"] for e in t["tree"] if e["path"] == part and e["type"] == "tree")
        t = api(f"repos/{repo}/git/trees/{sha}?recursive=1")
        if t.get("truncated"):
            raise SystemExit(f"{repo}: file listing truncated")
        TREES[key] = [(f"{top}/{e['path']}" if top else e["path"], e["type"]) for e in t["tree"]]
    pre = path + "/"
    return [(p[len(pre):], t) for p, t in TREES[key] if p.startswith(pre) and "/" not in p[len(pre):]]


def url(src, commit, path):
    if src == "pokesprite":
        return f"https://cdn.jsdelivr.net/gh/{POKESPRITE}@{commit}/{urllib.parse.quote(path)}"
    return f"https://raw.githubusercontent.com/{PKHEX}/{commit}/{urllib.parse.quote(path)}"


def sha256(u):
    for _ in range(3):
        try:
            with urllib.request.urlopen(urllib.request.Request(u, headers={"User-Agent": "lantern-sprite-manifest"}), timeout=60) as r:
                b = r.read()
            if not b.startswith(b"\x89PNG"):
                raise ValueError("not a PNG")
            return hashlib.sha256(b).hexdigest()
        except Exception as e:  # noqa: BLE001
            err = e
    raise SystemExit(f"couldn't fetch {u}: {err}")


def main():
    ps = sys.argv[1] if len(sys.argv) > 1 else head(POKESPRITE)
    pk = sys.argv[2] if len(sys.argv) > 2 else head(PKHEX)
    dirs = []  # (src, remote dir, local dir, [files])
    for kind in ["regular", "shiny"]:
        for sub, local in [(f"pokemon-gen8/{kind}", f"gen8/{kind}"), (f"pokemon-gen8/{kind}/female", f"gen8/{kind}/female")]:
            files = sorted(n for n, t in tree(POKESPRITE, ps, sub) if t == "blob" and PLAIN.match(n))
            dirs.append(("pokesprite", sub, local, files))
    for cat, t in tree(POKESPRITE, ps, "items"):
        if t == "tree" and re.match(r"^[a-z0-9-]+$", cat):
            files = sorted(n for n, tt in tree(POKESPRITE, ps, f"items/{cat}") if tt == "blob" and PLAIN.match(n))
            dirs.append(("pokesprite", f"items/{cat}", f"items/{cat}", files))

    def wanted(n, shiny):
        m = re.match(r"^a_(\d+)((?:-\d+)?)(f?)" + ("s" if shiny else "") + r"\.png$", n)
        return bool(m) and (int(m[1]) >= 906 or f"{m[1]}{m[2]}" in PKHEX_EXTRA)

    for folder, local, shiny in [("Artwork Pokemon Sprites", "pkhex/regular", False), ("Artwork Shiny Sprites", "pkhex/shiny", True)]:
        files = sorted(n for n, t in tree(PKHEX, pk, f"{PKHEX_IMG}/{folder}") if t == "blob" and wanted(n, shiny))
        dirs.append(("pkhex", f"{PKHEX_IMG}/{folder}", local, files))

    jobs = [(i, f, url(src, ps if src == "pokesprite" else pk, f"{remote}/{f}")) for i, (src, remote, _, files) in enumerate(dirs) for f in files]
    with concurrent.futures.ThreadPoolExecutor(16) as ex:
        hashes = dict(zip([(i, f) for i, f, _ in jobs], ex.map(lambda j: sha256(j[2]), jobs)))

    print("# Pokémon and item icons Lantern downloads, with their SHA-256 (tools/sprite_manifest.py).")
    print("# source <name> <repo> <commit>; dir <source> <remote folder> <local folder>; then <file> <sha256>.")
    print(f"source\tpokesprite\t{POKESPRITE}\t{ps}")
    print(f"source\tpkhex\t{PKHEX}\t{pk}")
    for i, (src, remote, local, files) in enumerate(dirs):
        if not files:
            continue
        print(f"dir\t{src}\t{remote}\t{local}")
        for f in files:
            print(f"{f}\t{hashes[(i, f)]}")
    print(f"{len(jobs)} files", file=sys.stderr)


if __name__ == "__main__":
    main()
