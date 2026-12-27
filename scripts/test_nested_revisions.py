"""Exclude nested managed revisions when importing and porting a real resource."""
from pathlib import Path
import shutil
import sys
import tempfile

from mcp_driver import mcp_client

exe, source = map(Path, sys.argv[1:3])

call = mcp_client(exe.resolve(), timeout=90)

with tempfile.TemporaryDirectory() as temp:
    root = Path(temp)
    assets = root / "assets"
    assets.mkdir()
    for pattern, name in (("*jbib_000_u.ydd", "jbib_000_u.ydd"),
                          ("*jbib_diff_000_a_uni.ytd", "jbib_diff_000_a_uni.ytd")):
        shutil.copyfile(next(source.glob(pattern)), assets / name)
    project = root / "original"
    call("import_project", source=str(assets), destination=str(project),
         gender="female", addon=True)
    call("build_project", project=str(project), output=str(root), name="wardrobe")
    resource = root / "wardrobe"
    originals = {p.relative_to(resource): p.read_bytes()
                 for p in resource.rglob("*") if p.is_file()}
    nested = resource / "stream" / "old.VCLOTH.assets" / "0"
    nested.mkdir(parents=True)
    for relative in originals:
        if relative.suffix.lower() in (".ydd", ".ytd"):
            shutil.copyfile(resource / relative, nested / relative.name)
    assert len(list(nested.iterdir())) == 2
    report = call("import_project", source=str(resource),
                  destination=str(root / "reimport"), gender="female", addon=True)
    assert report["count"] == 1, report
    recovered = call("import_project", source=str(nested.parent), destination=str(root / "recovered"),
                     gender="female", addon=True)
    assert recovered["count"] == 1, recovered
    call("port_resource", source=str(resource), output=str(root), name="ported")
    ported = root / "ported"
    assert not any(".vcloth.assets" in p.name.lower() for p in ported.rglob("*"))
    for suffix in (".ydd", ".ytd"):
        assert len(list(ported.rglob("*" + suffix))) == 1
    for relative, expected in originals.items():
        assert (resource / relative).read_bytes() == expected, relative
        if relative.suffix in (".ydd", ".ytd"):
            assert (ported / relative).read_bytes() == expected, relative
    assert len(list(nested.iterdir())) == 2
    print("Nested revision import and port exclusion, and original preservation passed")
