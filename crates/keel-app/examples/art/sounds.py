#!/usr/bin/env python3
"""Writes the warning example's sounds to ../assets/sounds/ (22.05 kHz,
16-bit mono WAV). Deterministic: running it again gives the same files.

    python3 crates/keel-app/examples/art/sounds.py
"""

import math
import random
import struct
import wave
from pathlib import Path

RATE = 22050
OUT = Path(__file__).resolve().parent.parent / "assets" / "sounds"


def write(name, samples):
    OUT.mkdir(parents=True, exist_ok=True)
    with wave.open(str(OUT / f"{name}.wav"), "wb") as f:
        f.setnchannels(1)
        f.setsampwidth(2)
        f.setframerate(RATE)
        f.writeframes(b"".join(
            struct.pack("<h", round(max(-1.0, min(1.0, s)) * 32767)) for s in samples
        ))


def mark():
    """A rising two-tone chirp: the boss marks the ground."""
    n = int(RATE * 0.28)
    phase = 0.0
    for i in range(n):
        t = i / n
        freq = 440 + 440 * t
        phase += freq / RATE
        square = 1.0 if (phase % 1.0) < 0.5 else -1.0
        envelope = min(1.0, i / 200) * (1.0 - t) ** 0.5
        yield 0.35 * square * envelope


def hit():
    """A noisy thump: the marked circle strikes the player."""
    rng = random.Random(7)
    n = int(RATE * 0.22)
    phase = 0.0
    for i in range(n):
        t = i / n
        phase += (120 - 70 * t) / RATE
        thump = math.sin(2 * math.pi * phase)
        noise = rng.uniform(-1.0, 1.0)
        envelope = min(1.0, i / 40) * (1.0 - t) ** 2
        yield 0.8 * envelope * (0.7 * thump + 0.5 * noise)


write("mark", mark())
write("hit", hit())
