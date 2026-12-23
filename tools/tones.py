#!/usr/bin/env python3
"""Prints how loud given tones are in raw 16-bit sound, in dB.

Usage: tones.py FILE RATE CHANNELS HERTZ...
"""

import array
import cmath
import math
import sys


def loudness(samples, rate, hertz):
    turn = cmath.exp(-2j * math.pi * hertz / rate)
    # Averages short pieces, as the tone does not have to be there all the time.
    size, total, pieces = rate // 10, 0.0, 0
    for start in range(0, len(samples) - size + 1, size):
        total_piece, phase = 0j, 1 + 0j
        for sample in samples[start:start + size]:
            total_piece += sample * phase
            phase *= turn
        total += abs(2 * total_piece / size / 32768)
        pieces += 1
    return 20 * math.log10(max(total / max(pieces, 1), 1e-5))


path, rate, channels, *tones = sys.argv[1:]
samples = array.array("h")
with open(path, "rb") as file:
    samples.frombytes(file.read())
left = samples[::int(channels)]
print(f"{len(left) / int(rate):.2f}", *(round(loudness(left, int(rate), int(hertz))) for hertz in tones))
