"""Negative controls for the large-project verifier, on disposable managed assets."""
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import json
import sys

from test_large_pack import exercise, check, import_order


def main(exe):
    if not __debug__:
        raise RuntimeError("Run verification with Python assertions enabled")
    args = SimpleNamespace(exe=Path(exe).resolve(strict=True), models=21, textures=28,
                           workers=4, resume_first=False, reuse_source=False,
                           verify_only=False, folder_first=False, source_root=None)
    with TemporaryDirectory() as tmp:
        root = Path(tmp).resolve()
        exercise(args, root)
        folder = root / "previous"
        manifest = folder / "pack.vcloth"
        original = manifest.read_bytes()
        data = json.loads(original)
        # Row zero is outside the last 20 records returned by inspect_project.
        row = data["items"][0]
        paths = row["textures"]
        last = folder / paths[-1]
        original_bytes = last.read_bytes()

        def verify():
            check(args, folder, import_order(args.models))

        def expect_failure(label):
            try:
                verify()
            except (AssertionError, ValueError, FileNotFoundError) as error:
                print(f"Detected {label} ({type(error).__name__})")
                return
            raise RuntimeError(f"Verifier missed {label}")

        verify()
        data["items"][0], data["items"][1] = data["items"][1], data["items"][0]
        manifest.write_text(json.dumps(data, indent=2), encoding="utf-8")
        expect_failure("swapped garments with identical drawable numbers")
        data["items"][0], data["items"][1] = data["items"][1], data["items"][0]
        manifest.write_bytes(original)
        last.write_bytes(bytes([original_bytes[0] ^ 1]) + original_bytes[1:])
        expect_failure("same-size texture corruption")
        last.write_bytes(original_bytes)
        row["textures"] = paths[:-2] + paths[-2:][::-1]
        manifest.write_text(json.dumps(data, indent=2), encoding="utf-8")
        expect_failure("swapped variations 27 and 28")
        row["textures"] = paths[:-1]
        manifest.write_text(json.dumps(data, indent=2), encoding="utf-8")
        expect_failure("missing variation 28")
        manifest.write_bytes(original)
        last.rename(folder / "missing.ytd")
        expect_failure("missing managed texture")
        (folder / "missing.ytd").rename(last)
        verify()


if __name__ == "__main__":
    main(sys.argv[1])
