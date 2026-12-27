"""Run with test_windows_dialog.py PACKAGED_EXE --shop-recovery-desktop."""

import json
from pathlib import Path
import subprocess
import time
import xml.etree.ElementTree as ET


def build_fixture(exe, root, env):
    def mcp(tool_name, **arguments):
        request = dict(jsonrpc="2.0", id=1, method="tools/call",
                       params=dict(name=tool_name, arguments=arguments))
        result = json.loads(subprocess.check_output(
            [exe, "--mcp"], input=(json.dumps(request) + "\n").encode(),
            env=env, creationflags=subprocess.CREATE_NO_WINDOW, timeout=30,
        ))["result"]
        assert not result.get("isError"), result
        return json.loads(result["content"][0]["text"])

    # Use the RSC7 fixture header accepted by the packaged FiveM builder.
    (root / "reference.ydd").write_bytes(b"RSC7abcdefghijklm")
    (root / "reference.ytd").write_bytes(b"RSC7abcdefghijklT")
    source = root / "reference.vcloth"
    row = dict(gender="female", slot="jbib", index=0, suffix="u",
               model="reference.ydd", textures=["reference.ytd"])
    source.write_text(json.dumps(dict(addon=True, items=[row])), encoding="utf-8")
    priced = root / "priced"
    mcp("edit_project", project=str(source), destination=str(priced),
        item=0, shop_price=dict(texture=0, price=100))
    priced_project = priced / "pack.vcloth"
    data = json.loads(priced_project.read_bytes())
    entries = data["items"][0]["shop_entries"]
    entries["0"] = entries["0"].replace("CLO_SHOP_NONE", "CLO_SHOP_HIGH")
    priced_project.write_text(json.dumps(data), encoding="utf-8")
    resource = Path(mcp("build_project", project=str(priced_project),
                        output=str(root), name="shop_reference")["resource"])

    # Both Durty rows match the same FiveM evidence, as in the Rust test.
    model, = (resource / "stream").rglob("*.ydd")
    texture, = (resource / "stream").rglob("*.ytd")
    project = root / "shop-review.vcloth"
    items = [
        dict(row, index=index, model=model.relative_to(root).as_posix(),
             textures=[texture.relative_to(root).as_posix()], tags=[name],
             durty_origin=dict(model=name, drawable=0, slot="jbib",
                               gender="female", textures=[]))
        for index, name in enumerate(("first", "second"))
    ]
    project.write_text(json.dumps(dict(addon=True, items=items)), encoding="utf-8")
    return project, resource


def verify_recovery(project, resource, hwnd, key, command, waitfor, select_folder, capture):
    from PIL import Image, ImageChops

    def until(predicate, description):
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline:
            if predicate():
                return
            time.sleep(.1)
        raise AssertionError(description)

    def items():
        return json.loads(project.read_bytes())["items"]

    def review_visible():
        # The active review row has a solid scrollbar-independent cursor fill.
        frame = capture(hwnd)
        cursor = Image.new("RGB", frame.size, (0x30, 0x44, 0x5E))
        red, green, blue = ImageChops.difference(frame, cursor).split()
        return ImageChops.lighter(ImageChops.lighter(red, green), blue).histogram()[0] > 1000

    def open_review():
        command("Recover Durty shop from FiveM")
        title = "Choose a FiveM resource or parent folder"
        dialog = waitfor(lambda text, cls: cls == "#32770" and text.startswith(title))
        select_folder(dialog, resource, title)
        until(review_visible, "Shop review did not render")

    def save_and_wait(check, description):
        before = project.stat().st_mtime_ns
        command("Save project")
        until(lambda: project.stat().st_mtime_ns != before and check(), description)

    time.sleep(1)
    save_and_wait(lambda: len(items()) == 2, "Could not save the initial desktop project")
    baseline = items()
    open_review()
    key(0x1B)  # Escape
    until(lambda: not review_visible(), "Escape did not dismiss the shop review")
    assert items() == baseline, "Cancelled recovery changed saved rows"

    open_review()
    key(0x20)  # Exclude the first row, leaving the second selected.
    time.sleep(.2)
    key(0x0D)
    until(lambda: not review_visible(), "Applying the selection did not close the review")
    save_and_wait(lambda: bool(items()[1].get("shop_entries")), "Selected row was not saved")
    applied = items()
    assert applied[0] == baseline[0], ("Excluded row changed", applied[0])
    entries = applied[1]["shop_entries"]
    assert set(entries) == {"0"}, entries
    record = ET.fromstring(entries["0"])
    assert record.find("cost").get("value") == "100", entries
    assert record.findtext("eShopEnum") == "CLO_SHOP_HIGH", entries
    assert {k: v for k, v in applied[1].items() if k != "shop_entries"} == baseline[1]

    command("Undo")
    save_and_wait(lambda: items() == baseline, "Undo did not restore both saved rows")
    command("Redo")
    save_and_wait(lambda: items() == applied, "Redo did not restore the selective recovery")
    print("Desktop shop recovery passed cancel, selective apply, save, undo and redo")
