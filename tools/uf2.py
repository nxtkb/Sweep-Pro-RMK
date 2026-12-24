"""Package this project's ARM application only; never emit bootloader blocks."""

import argparse
import hashlib
import struct
from pathlib import Path


APP_START = 0x26000
APP_END = 0xAD000  # nice!nano 0.6.0 USER_FLASH_END, exclusive
FAMILY = 0xADA52840
FLASH_PAYLOAD = 256
BLOCK_SIZE = 512
START_MAGIC = (0x0A324655, 0x9E5D5157)
END_MAGIC = 0x0AB16F30
HDR = struct.Struct("<8I")


def load_application(elf):
    if elf[:7] != b"\x7fELF\x01\x01\x01":
        raise ValueError("expected a 32-bit little-endian ELF")
    if struct.unpack_from("<H", elf, 18)[0] != 40:
        raise ValueError("expected ARM machine code")
    phoff = struct.unpack_from("<I", elf, 28)[0]
    phentsize, phnum = struct.unpack_from("<HH", elf, 42)
    segments = []
    for index in range(phnum):
        kind, offset, vaddr, paddr, size, _, flags, _ = struct.unpack_from(
            "<8I", elf, phoff + index * phentsize
        )
        if kind != 1 or size == 0:
            continue
        if not (APP_START <= paddr < paddr + size <= APP_END and offset + size <= len(elf)):
            raise ValueError(f"unexpected file-backed LOAD segment: {paddr:#x}+{size:#x}")
        segments.append((paddr, elf[offset : offset + size]))
    if not segments or min(address for address, _ in segments) != APP_START:
        raise ValueError("expected application vector table at 0x26000")
    end = max(address + len(data) for address, data in segments)
    end = (end + FLASH_PAYLOAD - 1) & -FLASH_PAYLOAD
    image = bytearray(b"\xff" * (end - APP_START))
    for address, data in sorted(segments):
        offset = address - APP_START
        image[offset : offset + len(data)] = data
    stack, reset = struct.unpack_from("<II", image)
    if not (0x20000000 < stack <= 0x20040000 and APP_START <= reset < end and reset & 1):
        raise ValueError("invalid Cortex-M application vectors")
    return bytes(image)


def pack_image(image):
    count = len(image) // FLASH_PAYLOAD
    return b"".join(
        (
            HDR.pack(*START_MAGIC, 0x2000, APP_START + i * FLASH_PAYLOAD, FLASH_PAYLOAD, i, count, FAMILY)
            + image[i * FLASH_PAYLOAD : (i + 1) * FLASH_PAYLOAD]
            + bytes(BLOCK_SIZE - HDR.size - FLASH_PAYLOAD - 4)
            + struct.pack("<I", END_MAGIC)
        )
        for i in range(count)
    )


def verify_uf2(blob):
    if not blob or len(blob) % BLOCK_SIZE:
        raise ValueError("invalid UF2 length")
    count = len(blob) // BLOCK_SIZE
    out = []
    for i in range(count):
        off = i * BLOCK_SIZE
        a, b, flags, addr, size, index, total, family = HDR.unpack_from(blob, off)
        expected = APP_START + i * FLASH_PAYLOAD
        if (
            (a, b) != START_MAGIC
            or flags != 0x2000 or family != FAMILY or index != i or total != count
            or addr != expected or size != FLASH_PAYLOAD or addr + size > APP_END
            or struct.unpack_from("<I", blob, off + BLOCK_SIZE - 4)[0] != END_MAGIC
        ):
            raise ValueError(f"invalid/out of range UF2 block {i}")
        off += HDR.size
        out.append(blob[off : off + size])
    return b"".join(out)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("elf", type=Path)
    parser.add_argument("uf2", type=Path)
    args = parser.parse_args()
    image = load_application(args.elf.read_bytes())
    blob = pack_image(image)
    if verify_uf2(blob) != image:
        raise ValueError("UF2 round-trip failed")
    args.uf2.parent.mkdir(parents=True, exist_ok=True)
    args.uf2.write_bytes(blob)
    digest = hashlib.sha256(blob).hexdigest()
    args.uf2.with_suffix(".sha256").write_text(f"{digest}  {args.uf2.name}\n")
    print(f"{args.uf2}: {len(blob) // BLOCK_SIZE} blocks, nRF52840 family {FAMILY:#x}")
    print(f"Flash: [{APP_START:#07x}, {APP_START + len(image):#07x}), {len(image):,} bytes")
    print(f"SHA-256: {digest}")


if __name__ == "__main__":
    main()
