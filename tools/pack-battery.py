"""Deduplicate 16-byte pairs of scanlines in the 200 battery tiles."""
from pathlib import Path
from struct import pack

base = Path(__file__).resolve().parents[1] / 'src/u3b'
data = (base / 'battery.bin').read_bytes()
assert len(data) == 200 * 112
blocks = {}
indices = bytearray()
for i in range(0, len(data), 16):
    part = data[i:i+16]
    indices.extend(pack('<H', blocks.setdefault(part, len(blocks))))
(base / 'battery.packed').write_bytes(indices + b''.join(blocks))
