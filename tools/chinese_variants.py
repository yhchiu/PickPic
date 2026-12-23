#!/usr/bin/env python3
"""Writes the table that tells traditional from simplified Chinese letters.

Usage: chinese_variants.py FOLDER > crates/pickpic-core/src/ocr/chinese.txt
FOLDER holds STCharacters.txt, TSCharacters.txt and TWVariants.txt from
data/dictionary of OpenCC (https://github.com/BYVoid/OpenCC, Apache License 2.0).
"""

import pathlib
import sys


def table(name):
    lines = (pathlib.Path(sys.argv[1]) / name).read_text(encoding="utf-8").splitlines()
    pairs = (line.split("\t") for line in lines if line and not line.startswith("#"))
    return {key: values.split() for key, values in pairs}


simplified, traditional, taiwan = table("STCharacters.txt"), table("TSCharacters.txt"), table("TWVariants.txt")
only_traditional = [key for key, values in traditional.items() if key not in values and key not in simplified]
# Those with a single equivalent, in the form that is usual in Taiwan.
pairs = [
    key + taiwan.get(values[0], values)[0]
    for key, values in simplified.items()
    if len(values) == 1 and values != [key] and key not in traditional
]
# None from outside of the first plane of Unicode, which nobody will miss.
common = lambda text: all(ord(letter) < 0x10000 for letter in text)
print("".join(filter(common, only_traditional)))
print("".join(filter(common, pairs)))
