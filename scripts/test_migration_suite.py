"""Headless migration checks. Run from the repository with the native fixtures in target.
Set VCLOTH_REPLACE_SAMPLE to a Legacy YDD with an embedded texture used by a shader.
"""
from copy import deepcopy
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import uuid


ROOT = Path(__file__).resolve().parents[1]
DEPS = ROOT / "target/dctinspect"
sys.path.insert(0, str(DEPS))
import lz4.block
import msgpack


def main():
    exe = Path(sys.argv[1]).resolve(strict=True)
    native = ROOT / "target/durty-native-export"
    assets = native / "clothproject_jj/data"
    source = native / "single.dctproj"
    sample = Path(os.getenv("VCLOTH_REPLACE_SAMPLE", ""))
    if not sample.is_file() or sample.suffix.lower() != ".ydd":
        raise SystemExit("Set VCLOTH_REPLACE_SAMPLE to a Legacy YDD with a shader-linked embedded texture")
    env = os.environ.copy()
    env["VCLOTH_REPLACE_SAMPLE"] = str(sample.resolve())
    env.pop("PYTHONOPTIMIZE", None)
    env["PYTHONIOENCODING"] = "utf-8"
    env["PYTHONPATH"] = os.pathsep.join(filter(None, [str(DEPS), env.get("PYTHONPATH")]))
    failures = []
    passed = []

    def run(case, *args):
        script = ROOT / f"scripts/test_{case}.py"
        print(f"Running {case}", flush=True)
        result = subprocess.run(
            [sys.executable, str(script), str(exe), *args], env=env, cwd=ROOT,
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0), timeout=300)
        sys.stdout.buffer.write(result.stdout)
        sys.stdout.buffer.flush()
        (failures if result.returncode else passed).append(case)

    for case in ("grzy_advice", "grzy_backups", "grzy_encrypted_slots", "grzy_images",
                 "grzy_port", "grzy_rename", "grzy_reservations", "grzy_select",
                 "grzy_texture_ids", "grzy_zip", "native_durty", "durty_mask",
                 "durty_placement", "durty_sidecars", "durty_sounds", "durty_backups"):
        run(case)
    run("grzy_folder", "--groups")
    run("durty_zip", source, assets)

    # The native save includes artwork. Keep the clothing record and original
    # checksums so the relink test only needs to resolve two files.
    encoded = msgpack.unpackb(source.read_bytes(), strict_map_key=False)
    sizes = msgpack.Unpacker()
    sizes.feed(encoded[0].data)
    payload = b"".join(lz4.block.decompress(b, n)
                       for b, n in zip(encoded[1:], sizes, strict=True))
    data = msgpack.unpackb(payload, strict_map_key=False)
    data.update(DecorationData=[], FacialoverlayData=[])
    row, = data["ClothData"]
    texture, = row["Textures"]
    model = assets / row["MainPath"]
    dictionary = assets / texture["FilePath"]
    assert model.parent == assets and dictionary.parent == assets

    def write(path):
        raw = msgpack.packb(data)
        path.write_bytes(msgpack.packb([msgpack.ExtType(98, msgpack.packb(len(raw))),
                                        lz4.block.compress(raw, store_size=False)]))

    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        single = root / "one.dctproj"
        write(single)
        run("durty_relink", single, model, dictionary)
        folder = root / "multiple"
        files = folder / "data"
        files.mkdir(parents=True)
        data["ClothData"] = []
        for index in range(3):
            item = deepcopy(row)
            item.update(Id=str(uuid.uuid4()), Position=index)
            item["Textures"][0]["Id"] = str(uuid.uuid4())
            for obj, field, original in [(item, "MainPath", model),
                                         (item["Textures"][0], "FilePath", dictionary)]:
                obj[field] = str(uuid.uuid4()) + original.suffix
                shutil.copyfile(original, files / obj[field])
            data["ClothData"].append(item)
        write(folder / "lastautobackup.dctproj")
        run("durty_folder", folder)

        # Cross a page boundary without copying 101 models. The skipped rows
        # deliberately point at absent assets, including the end of page one.
        for index in range(3, 101):
            item = deepcopy(row)
            item.update(Id=str(uuid.uuid4()), Position=index)
            item["Textures"][0]["Id"] = str(uuid.uuid4())
            if index != 100:
                item["MainPath"] = f"missing_{index}.ydd"
                item["Textures"][0]["FilePath"] = f"missing_{index}.ytd"
            data["ClothData"].append(item)
        for original in (model, dictionary):
            shutil.copyfile(original, files / original.name)
        paged = root / "paged.dctproj"
        write(paged)
        run("dct_selection", paged, "--root", files)
    print(f"{len(passed)} migration checks passed")
    if failures:
        raise SystemExit("Failed cases " + ", ".join(failures))


if __name__ == "__main__":
    main()
