#!/usr/bin/env python3
"""Writes latest.json, the manifest Lantern's updater reads from the newest release.

Usage: make_manifest.py VERSION REPO DIST_DIR OUT_FILE

DIST_DIR holds the signed installers that CI built (each next to its .sig file).
"""

import datetime
import json
import pathlib
import sys

version, repo, dist, out = sys.argv[1:5]
dist = pathlib.Path(dist)
base = f"https://github.com/{repo}/releases/download/v{version}"

# Updater target ("<os>-<arch>"), file-name ending, and update format.
KINDS = [
    ("linux-x86_64", "_amd64.AppImage", "appimage"),
    ("linux-x86_64", "_x86_64.AppImage", "appimage"),
    ("windows-x86_64", "_x64-setup.exe", "nsis"),
    ("macos-aarch64", ".app.tar.gz", "app"),
]

platforms = {}
for target, suffix, fmt in KINDS:
    for f in sorted(dist.rglob(f"*{suffix}")):
        sig = f.with_name(f.name + ".sig")
        if not sig.exists():
            sys.exit(f"{f.name} has no signature ({sig.name}); was CARGO_PACKAGER_SIGN_PRIVATE_KEY set?")
        if target in platforms:
            sys.exit(f"two {target} packages: {f.name}")
        platforms[target] = {
            "url": f"{base}/{f.name}",
            "signature": sig.read_text().strip(),
            "format": fmt,
        }

if not platforms:
    sys.exit(f"no packages found in {dist}")

manifest = {
    "version": version,
    "notes": f"https://github.com/{repo}/releases/tag/v{version}",
    "pub_date": datetime.datetime.now(datetime.timezone.utc).replace(microsecond=0).isoformat(),
    "platforms": platforms,
}
pathlib.Path(out).write_text(json.dumps(manifest, indent=2) + "\n")
print(json.dumps(manifest, indent=2))
