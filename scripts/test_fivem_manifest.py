"""Offline FiveM deployment checks using only app-generated manifests.

py scripts/test_fivem_manifest.py EXE target/rencloth target/rencloth2
Requires Lua 5.4 on PATH. Paired fixtures use independent copies of the same
assets to exercise layout and packaging, not Enhanced decoding or FXServer.
"""
import argparse
from collections import Counter
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import xml.etree.ElementTree as ET
from zipfile import ZipFile

if __package__:
    from .mcp_driver import mcp_client
else:
    from mcp_driver import mcp_client


# The only globals in the generated manifest's environment are recorders.
# Never run third-party manifests, even with this restricted environment.
RECORDER = r"""
local env = {}
for _, key in ipairs({"fx_version", "game", "file", "data_file", "dependency"}) do
    env[key] = function(value, ...)
        assert(select("#", ...) == 0 and type(value) == "string" and not value:find("%c"))
        if key == "data_file" then
            return function(path, ...)
                assert(select("#", ...) == 0 and type(path) == "string" and not path:find("%c"))
                print(key, value, path)
            end
        end
        print(key, value)
    end
end
local f = assert(load(io.read("a"), "fxmanifest.lua", "t", env))
debug.sethook(function() error("manifest instruction limit") end, "", 50000)
f()
"""


def declarations(lua, source):
    recorded = subprocess.run([lua, "-E", "-e", RECORDER], input=source,
                              stdout=subprocess.PIPE, timeout=5, check=True)
    return Counter(tuple(line.split("\t")) for line in recorded.stdout.decode().splitlines())


def fixture(root, female, male):
    rows, sizes, groups = [], [], {}
    assets = root / "loose"
    assets.mkdir()
    for folder, gender, slot, suffix, colour, count in [
        (female, "female", "lowr", "r", "whi", 12), (male, "male", "jbib", "u", "uni", 4)
    ]:
        model, = folder.glob("*.ydd")
        textures = sorted(folder.glob("*.ytd"))
        assert len(textures) == count, folder
        for src in [model, *textures]:
            shutil.copyfile(src, assets / src.name)
        rows.append(dict(gender=gender, slot=slot, index=0, suffix=suffix,
                         model="loose/" + model.name,
                         textures=["loose/" + p.name for p in textures]))
        sizes.append(sum(p.stat().st_size for p in [model, *textures]))
        prefix = f"mp_{gender[0]}_freemode_01_qa"
        group = {f"{prefix}^{slot}_000_{suffix}.ydd": model.read_bytes()}
        for i, src in enumerate(textures):
            group[f"{prefix}^{slot}_diff_000_{chr(97+i)}_{colour}.ytd"] = src.read_bytes()
        groups[prefix] = group
    path = root / "source.vcloth"
    path.write_text(json.dumps(dict(addon=True, items=rows)), encoding="utf8")
    return path, groups, max(sizes) + 100_000


def commands(data):
    return re.findall(r"^ensure (\S+)\s*$", data.decode(), re.M)


def check_layout(files, lua, groups, paired, cap, label, failures):
    names = ["qa_assets_01", "qa_assets_02", "qa"] if cap else ["qa"]
    editions = ["Legacy/", "Enhanced/"] if paired else [""]
    expected = {edition + (name + "/" if paired or cap else "")
                for edition in editions for name in names}
    actual = {p.removesuffix("fxmanifest.lua") for p in files if p.endswith("fxmanifest.lua")}
    assert actual == expected, (actual, expected)
    guide = files["INSTALL.md"]
    if paired and cap:
        for edition in editions:
            section = guide.split(b"## " + edition[:-1].encode() + b"\n")[1].split(b"\n## ")[0]
            assert commands(section) == names, (edition, section)
    else:
        assert commands(guide) == names, guide
    for edition in editions:
        seen = set()
        for name in names:
            prefix = edition + (name + "/" if paired or cap else "")
            resource = {path[len(prefix):]: data for path, data in files.items()
                        if path.startswith(prefix)}
            if cap:
                assert sum(map(len, resource.values())) <= cap, prefix
            manifest = declarations(lua, resource["fxmanifest.lua"])
            wanted = [("fx_version", "cerulean"), ("game", "gta5")]
            if name == "qa":
                for stem in groups:
                    meta = stem + ".meta"
                    wanted.extend([("file", meta), ("data_file", "SHOP_PED_APPAREL_META_FILE", meta)])
                    shop = ET.fromstring(resource[meta])
                    assert shop.findtext("fullDlcName") == stem
                    assert resource["stream/" + stem + ".ymt"]
            # Neither these clothing files nor their asset shards require any scripts or dependencies.
            assert manifest == Counter(wanted), (prefix, manifest)
            stream = {p.removeprefix("stream/"): data for p, data in resource.items()
                      if p.startswith("stream/") and not p.endswith(".ymt")}
            if cap and name == "qa":
                assert not stream
            else:
                owners = {leaf.split("^")[0] for leaf in stream}
                assert len(owners) == (1 if cap else len(groups)) and owners.isdisjoint(seen)
                assert stream == {k: v for stem in owners for k, v in groups[stem].items()}, prefix
                seen.update(owners)
            if prefix and name == "qa":
                local = resource["INSTALL.md"]
                # Require a working link to the archive root, not a reference to itself.
                link = b"(" + b"../" * prefix.count("/") + b"INSTALL.md)"
                if commands(local) != names and not (cap and not commands(local) and link in local):
                    failures.append(f"{label} {prefix}INSTALL.md lists {commands(local)}, expected {names}")
        assert seen == groups.keys()
    print(f"PASS {label} manifests, metadata, stream bytes and root start order {names}")


def verify_output(call, base, paired, cap):
    def verify():
        return call("verify_resource", source=base)

    def damaged(path, data, expected):
        original = path.read_bytes()
        try:
            if data is None:
                path.unlink()
            else:
                path.write_bytes(data)
            report = verify()
            assert not report["valid"] and any(expected in e for e in report["errors"]), report
        finally:
            path.write_bytes(original)

    clean = verify()
    assert clean["valid"] and clean["collections"] == (4 if paired else 2), clean
    assert clean["assets"] == (40 if paired else 20), clean
    parent = base / "Enhanced" if paired else base
    resource = parent / "qa" if paired or cap else parent
    stream = (parent / "qa_assets_01" if cap else resource) / "stream"
    model = next(stream.rglob("*.ydd"))
    texture = next(stream.rglob("*.ytd"))
    # Both variation tables have a valid "qa" collection hash. Substituting
    # the male table must expose the missing female shirt it now references.
    female_table = resource / "stream/mp_f_freemode_01_qa.ymt"
    male_table = resource / "stream/mp_m_freemode_01_qa.ymt"
    damaged(female_table, male_table.read_bytes(),
            "Missing streamed asset mp_f_freemode_01_qa^jbib_000_u.ydd")
    damaged(model, None, model.name)
    damaged(texture, b"", texture.name)
    damaged(model, model.read_bytes()[:128], model.name)
    damaged(texture, texture.read_bytes()[:128], texture.name)
    if cap:
        shard = parent / "qa_assets_02"
        assert not call("verify_resource", source=shard)["valid"]
        damaged(shard / "fxmanifest.lua", b"", "qa_assets_02")
        damaged(base / "INSTALL.md", (base / "INSTALL.md").read_bytes().replace(
            b"ensure qa_assets_01", b"ensure qa_assets_02"), "order")
        duplicate = shard / "stream" / model.name
        assert not duplicate.exists()
        try:
            shutil.copyfile(model, duplicate)
            assert any("Duplicate streamed name" in e for e in verify()["errors"])
        finally:
            duplicate.unlink()
        misplaced = shard / "stream" / texture.name
        assert not misplaced.exists()
        texture.rename(misplaced)
        try:
            assert any("spans" in e for e in verify()["errors"])
        finally:
            misplaced.rename(texture)
    if paired:
        enhanced = base / "Enhanced"
        moved = base.parent / "withheld"
        enhanced.rename(moved)
        try:
            report = verify()
            assert not report["valid"] and any("Enhanced" in e for e in report["errors"]), report
        finally:
            moved.rename(enhanced)
    assert verify() == clean
    print("PASS complete folder verification and damage detection", base.parent.name)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("exe", "female", "male"):
        parser.add_argument(arg, type=Path)
    args = parser.parse_args()
    lua = shutil.which("lua")
    if not lua:
        parser.error("Lua 5.4 required")
    print(args.exe.name, sha256(args.exe.read_bytes()).hexdigest(), lua)
    failures = []
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        project, groups, limit = fixture(root, args.female, args.male)
        counterpart = shutil.copytree(root / "loose", root / "counterpart")
        call = mcp_client(args.exe.resolve(), timeout=90, cwd=temp,
                          env=dict(os.environ, APPDATA=temp, LOCALAPPDATA=temp))
        for paired in (False, True):
            for cap in (None, limit):
                case = ("paired" if paired else "legacy") + ("-split" if cap else "")
                out = root / case
                out.mkdir()
                opts = dict(project=project, name="qa")
                if paired:
                    opts["enhanced_folder"] = counterpart
                if cap:
                    opts["resource_size_cap_bytes"] = cap
                call("build_project", output=out, **opts)
                base = out / "qa"
                files = {p.relative_to(base).as_posix(): p.read_bytes()
                         for p in base.rglob("*") if p.is_file()}
                check_layout(files, lua, groups, paired, cap, case + " folder", failures)
                verify_output(call, base, paired, cap)
                archive = out / "qa.zip"
                call("export_resource_zip", destination=archive, **opts)
                with ZipFile(archive) as z:
                    packed = {m.filename: z.read(m) for m in z.infolist() if not m.is_dir()}
                    assert len(packed) == sum(not m.is_dir() for m in z.infolist())
                if cap:
                    assert packed.pop("vcloth-split-v2.json")
                assert files == packed, case
                check_layout(packed, lua, groups, paired, cap, case + " ZIP", failures)
    if failures:
        raise SystemExit("\n".join(failures))
    print("PASS all eight layouts and all nested installation guides")


if __name__ == "__main__":
    main()
