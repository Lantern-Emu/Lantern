#!/usr/bin/env python3
"""Downloads the libretro cores Lantern ships with into cores/ (for the release builds).

    python3 tools/fetch_cores.py linux/x86_64        # or windows/x86_64, apple/osx/arm64

Each core is libretro's official nightly build from buildbot.libretro.com. Next to them
go each core's license (fetched from its source repository) and NOTICE.txt, which says
what each core is, its license, and where its source code is, as their licenses ask.
"""
import io
import json
import os
import sys
import time
import urllib.error
import urllib.request
import zipfile

# (core file name, what it runs, source repository on GitHub). The license is read
# from the repository itself.
CORES = [
    ("mgba", "Game Boy Advance", "libretro/mgba"),
    ("gambatte", "Game Boy / Game Boy Color", "libretro/gambatte-libretro"),
    ("melonds", "Nintendo DS", "libretro/melonDS"),
    ("azahar", "Nintendo 3DS", "azahar-emu/azahar"),
]
EXT = {"linux": "so", "windows": "dll", "apple": "dylib"}
UA = {"User-Agent": "Lantern-release-build (open-source emulator front end)"}


def get(url):
    headers = dict(UA)
    # GitHub's API allows few anonymous calls per shared CI address; use the workflow's
    # token when there is one.
    token = os.environ.get("GITHUB_TOKEN")
    if token and url.startswith("https://api.github.com/"):
        headers["Authorization"] = f"Bearer {token}"
    for attempt in range(4):
        try:
            with urllib.request.urlopen(urllib.request.Request(url, headers=headers), timeout=120) as r:
                return r.read()
        except urllib.error.HTTPError as e:
            if e.code not in (403, 429, 500, 502, 503) or attempt == 3:
                raise
            time.sleep(15 * (attempt + 1))


def main():
    platform = sys.argv[1] if len(sys.argv) > 1 else "linux/x86_64"
    ext = EXT[platform.split("/")[0]]
    out = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "cores")
    os.makedirs(os.path.join(out, "licenses"), exist_ok=True)
    notice = [
        "Emulator cores included with Lantern",
        "",
        f"Official libretro nightly builds for {platform} from https://buildbot.libretro.com/nightly/{platform}/latest/",
        "Each is free software under its own license (in licenses/). The source code of",
        "each core is at the repository listed; the libretro build server builds it from there.",
        "",
    ]
    for name, what, repo in CORES:
        fname = f"{name}_libretro.{ext}"
        url = f"https://buildbot.libretro.com/nightly/{platform}/latest/{fname}.zip"
        data = get(url)
        with zipfile.ZipFile(io.BytesIO(data)) as z:
            member = next(n for n in z.namelist() if n.endswith(fname))
            info = z.getinfo(member)
            with open(os.path.join(out, fname), "wb") as f:
                f.write(z.read(member))
            built = "%04d-%02d-%02d" % info.date_time[:3]
        license_text = json.loads(get(f"https://api.github.com/repos/{repo}/license"))
        lic = license_text["license"]["spdx_id"]
        body = __import__("base64").b64decode(license_text["content"])
        with open(os.path.join(out, "licenses", f"{name}-{lic}.txt"), "wb") as f:
            f.write(body)
        notice += [f"{fname}", f"  {what} · {lic} · source: https://github.com/{repo} · built {built}", ""]
        print(f"{fname}: {len(data) // 1024} KB zipped, built {built}, {lic}")
    with open(os.path.join(out, "NOTICE.txt"), "w", encoding="utf-8") as f:
        f.write("\n".join(notice))


if __name__ == "__main__":
    main()
