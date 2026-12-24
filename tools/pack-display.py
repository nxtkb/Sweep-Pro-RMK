"""Rebuild lossless firmware assets after changing original desktop bitmaps."""
from pathlib import Path
from itertools import groupby
import re
import sys

src = Path(__file__).resolve().parents[1] / "src"


def save(path, data):
    if "--check" in sys.argv:
        if path.read_bytes() != data:
            raise SystemExit(f"Stale asset: {path}")
    else:
        path.write_bytes(data)


def sheets():
    for name, stride, rows, count in [
        ("output", 6, 24, 45), ("center", 19, 82, 2),
        ("layers", 8, 23, 6), ("keys", 11, 23, 32),
    ]:
        path = src / "u3b" / (name + ".bin")
        data = path.read_bytes()
        assert len(data) == stride * rows * count
        pool = {}
        indices = bytearray()
        for i in range(0, len(data), stride):
            row = data[i:i + stride]
            indices.append(pool.setdefault(row, len(pool)))
        save(path.with_suffix(".rows"), indices + b"".join(pool))


def typing():
    # A scanline is a sequence of [start, end) ink spans. High bit ends the row.
    # Each 16-bit reference stores a 12-bit byte offset and repeat count minus 1.
    path = src / "fonts/typing.bin"
    data = path.read_bytes()
    pool = bytearray()
    offsets = {}
    records = bytearray()
    while data:
        ch, w, h = data[:3]
        rows = (42 * h + 35) // 36
        size = (rows * w + 7) // 8
        bits = "".join(f"{x:08b}" for x in data[3:3 + size])
        data = data[3 + size:]
        refs = bytearray()
        for line, group in groupby(bits[i:i + w] for i in range(0, rows * w, w)):
            spans = bytearray(v for m in re.finditer("1+", line) for v in m.span()) or bytearray(2)
            spans[-1] |= 128
            key = bytes(spans)
            if key not in offsets:
                offsets[key] = len(pool)
                pool.extend(key)
            repeats = len(list(group))
            while repeats:
                n = min(repeats, 16)
                refs.extend((offsets[key] | ((n - 1) << 12)).to_bytes(2, "little"))
                repeats -= n
        records.extend([ch, w, h, len(refs)])
        records.extend(refs)
    assert len(pool) <= 4096
    save(path.with_suffix(".rows"), len(pool).to_bytes(2, "little") + pool + records)


sheets()
typing()
