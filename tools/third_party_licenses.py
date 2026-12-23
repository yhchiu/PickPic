#!/usr/bin/env python3
"""Prints the licences of every library compiled into the program, and of its data.

Usage: third_party_licenses.py TARGET_TRIPLE
Fails if a library carries no licence text and none is known to apply.
"""

import json
import pathlib
import subprocess
import sys

# Not libraries, and all under the Apache License 2.0.
DATA = """
The models that read text, in the folder "models":
PP-OCRv6 small, part of PaddleOCR: Apache-2.0  https://github.com/PaddlePaddle/PaddleOCR
Copyright (c) PaddlePaddle Authors. All Rights Reserved.

The table of traditional and simplified Chinese letters, shortened by PickPic:
OpenCC: Apache-2.0  https://github.com/BYVoid/OpenCC
Copyright (c) BYVoid and the OpenCC contributors.

The text of the Apache License 2.0 is among those below."""

COMMON = ("LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "OFL", "UFL", "UNLICENSE")


def main():
    target = sys.argv[1]
    command = ["cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target]
    metadata = json.loads(subprocess.run(command, check=True, stdout=subprocess.PIPE).stdout)
    packages = {p["id"]: p for p in metadata["packages"]}
    nodes = {n["id"]: n for n in metadata["resolve"]["nodes"]}

    # Only what ends up in the program: no build scripts, macros or tests.
    start = next(p["id"] for p in metadata["packages"] if p["name"] == "pickpic")
    found, queue = set(), [start]
    while queue:
        current = queue.pop()
        if current in found:
            continue
        found.add(current)
        for dependency in nodes[current]["deps"]:
            normal = any(kind["kind"] is None for kind in dependency["dep_kinds"])
            macro = any("proc-macro" in t["kind"] for t in packages[dependency["pkg"]]["targets"])
            if normal and not macro:
                queue.append(dependency["pkg"])

    print("PickPic contains the following open-source libraries.\n")
    texts, unlicensed = {}, []
    for package in sorted((packages[i] for i in found), key=lambda p: (p["name"], p["version"])):
        if package["source"] is None:  # Part of this project.
            continue
        name = f"{package['name']} {package['version']}"
        print(f"{name}: {package['license'] or 'see below'}  {package['repository'] or ''}".rstrip())
        files = [f for f in pathlib.Path(package["manifest_path"]).parent.rglob("*") if f.is_file()]
        for file in sorted(files):
            if file.name.upper().startswith(COMMON) and file.suffix.lower() in ("", ".txt", ".md", ".mit"):
                texts.setdefault(file.read_text(errors="replace").strip(), []).append(name)
        if not package["license"] and not any(name in names for names in texts.values()):
            unlicensed.append(name)
    print(DATA)
    if not any("TERMS AND CONDITIONS FOR USE, REPRODUCTION" in t and "Apache License" in t for t in texts):
        sys.exit("the text of the Apache License is missing")
    for text, names in texts.items():
        print(f"\n{'=' * 78}\n{', '.join(sorted(set(names)))}\n{'=' * 78}\n\n{text}")
    if unlicensed:
        sys.exit(f"no licence found for {', '.join(unlicensed)}")


if __name__ == "__main__":
    main()
