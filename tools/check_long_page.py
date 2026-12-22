#!/usr/bin/env python3
"""Checks a scrolling capture of testdata/long-page.html.

Every line must be there exactly once, in order and undistorted.
Usage: check_long_page.py IMAGE LINES
"""

import sys

import numpy
from PIL import Image

LINE, MARKER = 37, 20


def main():
    Image.MAX_IMAGE_PIXELS = None
    pixels = numpy.asarray(Image.open(sys.argv[1]).convert("RGB")).astype(int)
    expected = int(sys.argv[2])
    marker = (pixels == (255, 0, 255)).all(axis=2)
    columns = marker.sum(axis=0)
    if columns.max() < MARKER:
        sys.exit(f"{pixels.shape[1]}x{pixels.shape[0]}: no complete line found")
    x = int(numpy.flatnonzero(columns == columns.max())[0]) + 4
    edges = numpy.flatnonzero(numpy.diff(numpy.concatenate(([0], marker[:, x].astype(int), [0]))))
    runs = [(int(top), int(bottom - top)) for top, bottom in zip(edges[::2], edges[1::2])]
    numbers = [int(pixels[top + size // 2, x + 16, 1] * 256 + pixels[top + size // 2, x + 16, 2]) for top, size in runs]
    problems = []
    for (top, size), number in zip(runs, numbers):
        if size != MARKER:
            problems.append(f"line {number} at row {top} is {size} pixels high")
    for (a, _), (b, _), m, n in zip(runs, runs[1:], numbers, numbers[1:]):
        if n != m + 1 or b - a != LINE:
            problems.append(f"line {n} follows line {m} after {b - a} rows")
    if numbers[0] != 1 or numbers[-1] != expected:
        problems.append(f"has lines {numbers[0]} to {numbers[-1]} instead of 1 to {expected}")
    print(f"{pixels.shape[1]}x{pixels.shape[0]}, {len(runs)} lines, {len(problems)} problem(s)")
    for problem in problems[:6]:
        print(f"  {problem}")
    sys.exit(bool(problems))


if __name__ == "__main__":
    main()
