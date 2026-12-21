"""Smoke-test the packaged images, including the two independent USB services."""
from pathlib import Path
import sys
from uf2 import verify_uf2


def verify(path, required):
    image = verify_uf2(Path(path).read_bytes())
    missing = [marker for marker in required if marker.encode() not in image]
    if missing:
        raise SystemExit(f"{path}: missing {', '.join(missing)}")
    print(f"{path}: verified UF2 and {', '.join(required)}")


if __name__ == "__main__":
    verify(sys.argv[1], ["INK1", "AI01", "CLK1", "HOM1", "TYP1", "TPD1", "TPH1"])
    verify(sys.argv[2], ["Sweep Pro RMK Right Debug"])
