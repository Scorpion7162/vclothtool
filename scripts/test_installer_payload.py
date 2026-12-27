"""Compare this project's single-file Inno Setup 7.1.1 package with its portable EXE."""
import argparse
from hashlib import sha256
import lzma
from pathlib import Path
import re


def restore_branches(data):
    # Inno converts x86 relative call/jump operands in independent 64 KiB blocks.
    output = bytearray(data)
    branch = re.compile(rb"[\xe8\xe9]....", re.DOTALL)
    for start in range(0, len(data), 65536):
        for match in branch.finditer(data, start, start + 65536):
            pos = match.start() + 1
            if data[pos + 3] not in (0, 255):
                continue
            relative = int.from_bytes(data[pos:pos + 3], "little") - (pos + 4)
            if relative & 0x800000:
                output[pos + 3] ^= 255
            output[pos:pos + 3] = (relative & 0xffffff).to_bytes(3, "little")
    return output


def check_bundled_assets(payload):
    assets = Path(__file__).resolve().parents[1] / "assets"
    for name in ("THIRD-PARTY-NOTICES.txt", "freemode.zip", "motion/move_f@generic.ycd", "motion/move_m@generic.ycd"):
        data = (assets / name).read_bytes()
        copies = payload.count(data)
        if copies != 1:
            raise ValueError(f"Expected one copy of {name}, found {copies}")
        print(f"Verified {name}, {len(data)} bytes, SHA-256 {sha256(data).hexdigest()}")


def verify(setup, portable):
    package = setup.read_bytes()
    expected = portable.read_bytes()
    marker = b"zlb\x1a"
    if b"Inno Setup Setup Data (7.1.1)" not in package or package.count(marker) != 1:
        raise ValueError("Expected a single Inno Setup 7.1.1 payload")
    offset = package.index(marker) + len(marker)
    if package[offset] != 22:
        raise ValueError("Expected the release LZMA2 dictionary size of 8 MiB")
    decoder = lzma.LZMADecompressor(
        format=lzma.FORMAT_RAW, filters=[dict(id=lzma.FILTER_LZMA2, dict_size=1 << 23)]
    )
    data = decoder.decompress(memoryview(package)[offset + 1:], max_length=len(expected) + 1)
    if not decoder.eof or len(data) != len(expected) or restore_branches(data) != expected:
        raise ValueError("Installer payload differs from portable executable")
    check_bundled_assets(expected)
    print(f"Matched {len(expected)} bytes, SHA-256 {sha256(expected).hexdigest()}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("setup", type=Path)
    parser.add_argument("portable", type=Path)
    args = parser.parse_args()
    verify(args.setup, args.portable)
