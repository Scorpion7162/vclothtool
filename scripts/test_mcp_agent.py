"""Run with an executable path. No installed game, sample assets or third-party modules needed."""
import base64
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
from tempfile import TemporaryDirectory
from threading import Timer
import zipfile
import zlib

from makeup_fixture import create_ink, create_overlays, write_rgba_png


def triangle(scale=1, *, rigged=False):
    """One Legacy RSC7 drawable, as in preview::legacy_mesh::synth."""
    data = bytearray(2048)
    for address, offset in (
        (0x30, 0x40), (0x40, 0x100),                 # drawable dictionary
        (0x150, 0x200), (0x200, 0x210), (0x210, 0x220),  # high LOD
        (0x228, 0x260), (0x260, 0x280), (0x238, 0x400),  # geometry and bounds
        (0x298, 0x300), (0x2B8, 0x350), (0x2E8, 0x380),  # vertex, index and bone buffers
        (0x310, 0x500), (0x330, 0x390), (0x360, 0x3A0),
    ):
        struct.pack_into("<Q", data, address, 0x50000000 + offset)
    for address in (0x38, 0x208, 0x230, 0x2F2):
        data[address] = 1
    data[0x308] = 40
    data[0x318] = data[0x358] = 3
    data[0x380] = 1  # Pelvis region.
    struct.pack_into("<QQ", data, 0x390, 0x4F, 0x5006996)
    struct.pack_into("<3H", data, 0x3A0, 0, 1, 2)
    struct.pack_into("<4f", data, 0x120, 0, 0, 0, scale * 2 ** 0.5)
    for offset in (0x130, 0x400):
        struct.pack_into("<3f4x3f", data, offset, -scale, 0, -scale, scale, 0, scale)
    for i, (x, z) in enumerate([(-1, -1), (1, -1), (0, 1)]):
        struct.pack_into("<3fII5f", data, 0x500 + i * 40, x * scale, 0, z * scale, 255, 0,
                         0, -1, 0, (x + 1) / 2, (1 - z) / 2)
    if rigged:
        # Specular intensity and falloff, then one head bone with identity bind transform.
        for address, offset in ((0x110, 0x600), (0x610, 0x620), (0x620, 0x630), (0x630, 0x650),
                                (0x658, 0x670), (0x668, 0x680), (0x118, 0x700), (0x720, 0x760)):
            struct.pack_into("<Q", data, address, 0x50000000 + offset)
        data[0x618] = data[0x650] = data[0x660] = data[0x75E] = 1
        data[0x640], data[0x644], data[0x380] = 2, 64, 0
        struct.pack_into("<f12xf12xII", data, 0x670, 1, 8, 0xF418334F, 0x87744680)
        struct.pack_into("<f16x3f6xH16xH", data, 0x76C, 1, 1, 1, 1, 0xFFFF, 31086)
    return struct.pack("<4sIII", b"RSC7", 165, 0x08000002, 0) + zlib.compress(data)[2:-4]


def garments(root):
    source = root / "loose"
    source.mkdir()
    create_overlays(root / "overlays")
    for index, overlay in enumerate(sorted((root / "overlays").glob("*.ytd"))):
        (source / f"jbib_{index:03}_u.ydd").write_bytes(triangle())
        (source / f"jbib_diff_{index:03}_a_uni.ytd").write_bytes(overlay.read_bytes())
    return source


class Client:
    """Keep one stdio session so later requests can consume earlier reports and review IDs."""

    def __init__(self, proc):
        self.proc = proc
        self.sequence = 0

    def send(self, method, **fields):
        message = dict(jsonrpc="2.0", method=method, **fields)
        self.proc.stdin.write(json.dumps(message, default=os.fspath).encode() + b"\n")
        self.proc.stdin.flush()

    def expect_error(self, request_id, code):
        line = self.proc.stdout.readline()
        assert line, ("MCP exited instead of returning an error", request_id, code)
        reply = json.loads(line)
        assert reply["jsonrpc"] == "2.0" and reply["id"] == request_id and reply["error"]["code"] == code, reply

    def request(self, method, *, cancel=False, **params):
        self.sequence += 1
        request_id = f"agent-{self.sequence}"
        self.send(method, id=request_id, params=params)
        token = params.get("_meta", {}).get("progressToken")
        progress = []
        while True:
            line = self.proc.stdout.readline()
            assert line, ("MCP exited before replying", method, params)
            reply = json.loads(line)
            assert reply["jsonrpc"] == "2.0", reply
            if reply.get("method") != "notifications/progress":
                break
            event = reply["params"]
            assert token is not None and event["progressToken"] == token, reply
            assert "id" not in reply and (not progress or event["progress"] >= progress[-1]), reply
            if cancel and not progress:
                self.send("notifications/cancelled", params={"requestId": request_id})
            progress.append(event["progress"])
        assert reply["id"] == request_id and "error" not in reply, (method, params, str(reply)[:500])
        if token is not None:
            assert progress, (method, params)
        return reply["result"]

    def call(self, tool, *, reject=False, progress=False, **arguments):
        meta = {"_meta": {"progressToken": "stage-1"}} if progress else {}
        result = self.request("tools/call", name=tool, arguments=arguments, **meta)
        assert result.get("isError", False) is reject, (tool, arguments, str(result)[:500])
        entry, = result["content"]
        if reject:
            assert entry["type"] == "text" and entry["text"].strip(), result
            assert result["structuredContent"] == {"error": entry["text"], "tool": tool}, result
            return entry["text"]
        if entry["type"] == "image":
            image = base64.b64decode(entry["data"], validate=True)
            assert entry["mimeType"] == "image/png" and image.startswith(b"\x89PNG\r\n\x1a\n")
            return struct.unpack_from(">II", image, 16)
        assert entry["type"] == "text"
        value = json.loads(entry["text"])
        if isinstance(value, dict):
            assert result["structuredContent"] == value, (tool, str(result)[:500])
        return value


def catalogue(client):
    handshake = client.request("initialize", protocolVersion="2025-11-25",
                               capabilities={}, clientInfo={"name": "test", "version": "1"})
    assert handshake["protocolVersion"] == "2025-11-25" and "tools" in handshake["capabilities"]
    client.send("notifications/initialized")
    client.proc.stdin.write(b'{bad json\n')
    client.send("unknown", id=0)
    client.send("tools/list", id=1, params={"cursor": "invalid"})
    client.expect_error(None, -32700)
    client.expect_error(0, -32601)
    client.expect_error(1, -32602)
    client.call("unknown_tool", reject=True)
    assert client.request("tools/call", name="get_diagnostics", arguments=[])["isError"]
    page = client.request("tools/list")
    tools = list(page["tools"])
    while page.get("nextCursor"):
        page = client.request("tools/list", cursor=page["nextCursor"])
        tools.extend(page["tools"])
    names = set()
    for tool in tools:
        name = tool["name"]
        assert name.isidentifier() and name not in names and tool["description"].strip(), name
        names.add(name)
        assert type(tool["annotations"]["readOnlyHint"]) is bool, tool
        schema = tool["inputSchema"]
        assert schema["type"] == "object" and schema["additionalProperties"] is False, tool
        required = schema.get("required", [])
        assert set(required) <= schema["properties"].keys(), tool
        if required:
            error = client.call(name, reject=True)
            assert any(key in error for key in required), (name, required, error)
        else:
            client.call(name, reject=True, nonexistent_option=True)
    assert client.request("ping") == {}
    print(f"Validated {len(tools)} tool definitions and rejection of missing or unknown arguments")


def transport_workflow(client, root, project):
    destination = root / "batch"
    create = dict(name="snapshot_project", arguments=dict(project=project, destination=destination))
    invalid = dict(name="search_project", arguments=dict(project=destination, limit=False))
    assert "calls[1]" in client.call("batch", calls=[create, invalid], reject=True)
    client.call("batch", calls=[create, {"name": "batch"}], reject=True)
    assert not destination.exists()
    inspect = dict(name="search_project", arguments=dict(project=destination, view="indices"))
    result = client.call("batch", calls=[create, inspect], progress=True)
    assert result["results"][1]["result"]["items"] == [0, 1], result
    preview = dict(name="preview_item", arguments=dict(project=destination, item=0, width=128, height=128))
    for stop in (True, False):
        arguments = {"calls": [create, preview]}
        if not stop:
            arguments["stop_on_error"] = False
        result = client.request("tools/call", name="batch", arguments=arguments)
        report = result["structuredContent"]
        assert result["isError"] and report == json.loads(result["content"][0]["text"])
        assert report["failures"] == 1 and report["results"][0]["error"] and report["skipped"] == int(stop)
        if not stop:
            image = result["content"][report["results"][1]["content_index"]]
            assert image["mimeType"] == "image/png"
    gif = root / "cancelled.gif"
    result = client.request("tools/call", name="export_turntable", cancel=True, _meta={"progressToken": 0},
                            arguments=dict(project=project, item=0, destination=gif))
    assert result["isError"] and "cancel" in result["content"][0]["text"].lower(), result
    assert not gif.exists() and client.request("ping") == {}


def import_workflow(call, root, source):
    seed = call("create_project", destination=root / "empty", gender="female", addon=True,
                author="MCP", keep_ids_on_remove=False, map_limits=[None, 1024, None])
    preset = root / "settings.json"
    call("export_editor_preset", project=seed["project"], destination=preset, samples=2)
    project = call("create_project", destination=root / "base", gender="female", addon=True,
                   editor_preset=preset)["project"]
    options = dict(project=project, paths=[source])
    scan = call("scan_assets", **options, limit=1, include_revision=True)
    assert scan["total"] == 2 and scan["next_offset"] == 1, scan
    options["expected_revision"] = scan["source_revision"]
    more = call("scan_assets", **options, offset=scan["next_offset"])
    assert more["next_offset"] is None and more["rows"][0]["index"] == 1, more
    destination = root / "imported"
    call("import_assets", **options, duplicates="error", destination=destination, reject=True)
    first, second = sorted(source.glob("*.ytd"))
    original = first.read_bytes()
    first.write_bytes(second.read_bytes())
    error = call("import_assets", **options, destination=destination, reject=True)
    assert "changed" in error.lower() and not destination.exists(), error
    first.write_bytes(original)
    saved = call("import_assets", **options, destination=destination)
    assert saved["count"] == 2 and call("search_project", project=project)["total"] == 0
    return saved["project"]


def edit_workflow(call, root, project, texture):
    assert call("garment_options", slot="jbib")["prop"] is False
    selected = call("search_project", project=project, slot="jbib", gender="female", view="indices")
    assert selected["items"] == [0, 1], selected
    call("search_project", project=project, limit=0, reject=True)
    assert call("search_project", project=project, offset=2**64-1)["items"] == []
    assert call("find_duplicates", project=project)["groups"][0]["items"] == selected["items"]
    cleanup = call("cleanup_duplicates", project=project, combine=True)
    assert cleanup["total"] == 1, cleanup
    cleaned = call("cleanup_duplicates", project=project, combine=True,
                   review_id=cleanup["review_id"], destination=root / "cleaned")
    assert Path(cleaned["impact"]).is_file()
    assert call("search_project", project=cleaned["project"])["total"] == 1
    plan = call("optimise_pack", project=project, limit=1)
    assert len(plan["review_id"]) == 64 and len(plan["files"]) == 1, plan
    steps = [{"duplicate": [0]}, {"reorder": [2, 1, 0]}, {"remove": [2]}, {"renumber": True},
             {"edit": {"item": 1, "texture_label": {"texture": 0, "name": "Slate"}}},
             {"bulk": {"items": selected["items"], "add_tags": ["Reviewed"]}},
             {"rename": {"items": [0, 1], "prefix": "Uniform"}}]
    preview = call("edit_garments", project=project, steps=steps)
    assert preview["preview"] and preview["before"] == preview["after"] == 2, preview
    dest = root / "edited"
    call("edit_garments", project=project, destination=dest, steps=steps + [{"remove": [2]}], reject=True)
    assert not dest.exists()
    saved = call("edit_garments", project=project, destination=dest, steps=steps)
    assert saved["steps"] == preview["steps"], saved
    query = dict(query="tag:Reviewed", limit=1, view="indices")
    assert call("search_project", project=project, **query)["total"] == 0
    first = call("search_project", project=dest, **query)
    assert first["total"] == 2 and first["items"] == [0], first
    assert call("search_project", project=dest, offset=first["next_offset"], **query)["items"] == [1]
    updated = call("import_texture_variations", project=saved["project"], paths=[texture],
                   item=0, destination=root / "variations")
    assert updated["added"] == 1 and updated["textures"] == 2, updated
    assert call("inspect_drawable", project=updated["project"], item=1)["texture_labels"] == ["Slate"]
    return updated["project"]


def texture_workflow(call, root):
    image = root / "colour.png"
    texture = root / "converted.ytd"
    layers = root / "brush.vclayers"
    write_rgba_png(image, (255, 0, 0, 255), size=16)
    call("edit_texture", source=image, destination=texture, texture_name="shirt_diff")
    assert call("inspect_texture", source=texture)["total"] == 1
    point = [[8, 8]]
    assert call("inspect_texture", source=texture, samples=point)["rgba"] == [[255, 0, 0, 255]]
    call("inspect_texture", source=texture, samples=[[16, 0]], reject=True)
    brush = dict(op="paint", radius=3, rgba=[0, 255, 0, 255], points=[[0.5, 0.5]])
    call("edit_texture", source=texture, destination=layers, operations=[brush, {"op": "remove", "layer": 50}],
         reject=True)
    assert not layers.exists()
    call("edit_texture", source=texture, destination=layers, operations=[brush, {"op": "undo"}, {"op": "redo"}])
    changed = call("inspect_texture", source=texture, stack=layers, compare=texture, samples=point)
    assert changed["rgba"] == [[0, 255, 0, 255]] and 0 < changed["changed_pixels"] < 256, changed
    assert call("preview_texture", source=texture, stack=layers, channel="green", size=8) == (8, 8)
    flattened = root / "painted.ytd"
    call("edit_texture", source=texture, stack=layers, destination=flattened)
    assert call("inspect_texture", source=flattened, compare=texture)["changed_pixels"] > 0
    stack = root / "makeup.vmakeup"
    overlay = root / "overlay.png"
    write_rgba_png(overlay, (255, 0, 0, 128), size=16)
    call("save_makeup", layers=[dict(path=overlay, name="Base", opacity=75)], destination=stack)
    assert call("inspect_makeup", source=stack)["layers"][0]["opacity"] == 75
    assert call("inspect_makeup", source=stack, preview=True, size=8) == (8, 8)
    return flattened


def model_workflow(call, root):
    source = root / "head.ydd"
    source.write_bytes(triangle(rigged=True))
    model = root / "edited.ydd"
    call("edit_ydd_shaders", model=source, shaders=[dict(index=0, intensity=0.25)], destination=model)
    for path, expected in ((source, 1), (model, 0.25)):
        shader, = call("inspect_drawable", model=path, detail="shaders")["rows"]
        assert shader["intensity"] == expected and shader["falloff"] == 8, shader
    clip = root / "face.xml"
    clip.write_text("""<ClipDictionary><Animations><Item>
      <Hash>face</Hash><FrameCount value="1"/><SequenceFrameLimit value="1"/><Duration value="0"/>
      <BoneIds><Item><BoneId value="31086"/><Track value="24"/></Item></BoneIds>
      <Sequences><Item><SequenceData><Item><Channels>
      <Item><Type value="StaticFloat"/><Value value="0.25"/></Item>
      </Channels></Item></SequenceData></Item></Sequences>
    </Item></Animations></ClipDictionary>""", encoding="utf8")
    mapping = root / "mapping.json"
    call("export_facial_mapping", model=model, source=clip, clip=0, destination=mapping)
    assert json.loads(mapping.read_bytes())["bindings"] == [{"source": 31086, "target": 31086}]
    motion = dict(source=clip, clip=0, facial_mapping=mapping)
    assert call("preview_item", model=model, motion=motion, width=128, height=128) == (128, 128)


def view_workflow(call, root, project):
    args = dict(project=project, item=0, texture=1)
    vertices = call("inspect_drawable", **args, detail="vertices", limit=2)
    assert vertices["next_offset"] == 2 and vertices["total"] == 3, vertices
    assert call("uv_template", **args, overlay="texture") == (16, 16)
    assert call("preview_item", **args, width=160, height=128) == (160, 128)
    camera = call("set_camera", project=project, destination=root / "camera",
                  camera_slot=2, camera=[0, 0, 1])
    picked = call("pick_viewport", project=camera["project"], item=0, camera_slot=2, point=[0.5, 0.5])
    assert picked["hit"]["triangle"] == 0, picked
    call("pick_viewport", **args, point=[0.5, 1], reject=True)
    library = call("list_animations", gender="female", query="run_up", limit=1)
    assert library["total"] and "sit" in library["poses"], library
    motion = root / "pose.vmotion"
    call("save_motion", gender="female", pose="sit", destination=motion)
    assert motion.is_file()
    call("save_motion", gender="female", pose="sit", destination=motion, reject=True)
    call("export_obj", **args, destination=root / "obj")
    assert call("inspect_drawable", model=root / "obj/model.obj")["triangles"] == 1
    # The executable adds a bundled body when an outfit has no explicit body meshes.
    assert call("preview_outfit", project=project, scene={"item": 0}, size=128) == (128, 128)
    assert call("scan_clipping", project=project, scene={"item": 0})["samples"] == 1
    call("scan_clipping", project=project, scene={"item": 0, "hide_default_ped": True}, reject=True)
    crossing = root / "crossing.obj"
    crossing.write_text("v 0 -1 0\nv 0 1 0\nv 0.1 1 0\nf 1 2 3\n", encoding="utf8")
    scene = dict(item=0, texture=1, bodies=[dict(model=crossing)])
    scan = call("scan_clipping", project=project, scene=scene, timeline_track=0)
    assert scan["samples"] == 1 and scan["tracks"][0]["peak_faces"] == 1, scan
    assert call("preview_clipping", project=project, scene=scene, size=128) == (128, 128)
    outfit = root / "look.voutfit"
    call("save_outfit", project=project, **scene, destination=outfit)
    assert call("inspect_outfit", project=project, outfit=outfit)["texture"] == 1
    assert call("preview_outfit", project=project, outfit=outfit, size=128) == (128, 128)
    actions = [dict(op="import", name="Sample", outfit=outfit), dict(op="rename", name="Sample", new_name="New")]
    saved = call("edit_outfits", project=project, actions=actions, destination=root / "looks")
    listed = call("list_outfits", project=saved["project"], include_gaps=True)
    row, = listed["outfits"]
    assert row["name"] == "New" and row["missing"] == [], row


def tattoo_workflow(call, root):
    call("preview_tattoo", png=root / "colour.png", reject=True)  # Fully opaque artwork.
    artwork, template = create_ink(root)
    call("edit_tattoo", name="mark", png=artwork, template=template, destination=root / "ink",
         zone="Torso", female=True)
    saved = call("set_tattoo_meshes", project=root / "ink", destination=root / "ink-mesh",
                 mesh=root / "obj/model.obj", female=True, zone="Torso")
    assert saved["zone_count"] == 1
    assert call("preview_tattoo", project=saved["project"], tattoo=0) == (512, 512)
    call("export_tattoos", project=saved["project"], destination=root / "ink-resource",
         tattoos=[0], tattoo_outputs=["esx"], inspector=True)
    assert (root / "ink-resource/esx-tattooshop.lua.txt").is_file()


def fit_workflow(call, root, project):
    body = root / "body.ydd"
    body.write_bytes(triangle(scale=3))
    options = dict(source_body=body, target_body=body, project=project, items=[0], strength=0)
    call("preview_fit", **options, regions=["torso", "torso"], reject=True)
    review = call("preview_fit", **options, include_parts=True)
    assert review["failed"] == 0 and review["items"][0]["models"][0]["parts"], review
    destination = root / "fitted"
    call("fit_to_body", **options, destination=destination, review_id="0"*64, reject=True)
    assert not destination.exists()
    saved = call("fit_to_body", **options, destination=destination, review_id=review["review_id"])
    assert call("inspect_drawable", project=saved["project"], item=0)["triangles"] == 1


def build_workflow(call, root, project):
    diagnostic = call("get_diagnostics", project=project, check=True)
    assert diagnostic["project"]["last_check"]["valid"] and root.name not in str(diagnostic), diagnostic
    report_file = root / "audit.json"
    call("save_report", project=project, kind="validation", destination=report_file)
    assert json.loads(report_file.read_bytes())
    call("save_report", project=project, kind="diagnostics", destination=report_file, reject=True)
    repair = call("apply_validation_fixes", project=project, split_overflow=True, destination=root / "repair")
    assert not repair["applied"] and not (root / "repair").exists()
    report = call("check_project", project=project, limit=1)
    assert report["valid"] and len(report["findings"]) == 1, report
    if report["next_offset"] is not None:
        page = call("check_project", project=project, report_id=report["report_id"],
                    offset=report["next_offset"], limit=1)
        assert page["report_id"] == report["report_id"] and page["offset"] == 1, page
    options = dict(project=project, name="generated")
    plan = call("inspect_export_ids", **options, limit=1)
    assert plan["total"] == 3 and plan["next_offset"] == 1, plan
    preview = call("preview_build", **options, limit=1, progress=True)
    assert preview["next_offset"] == 1, preview
    first, = preview["files"]
    page = call("preview_file", **options, file=first["path"], preview_id=preview["preview_id"])
    assert page["sha256"] == first["sha256"], page
    saved = call("build_project", **options, output=root)
    resource = Path(saved["resource"])
    assert hashlib.sha256((resource / first["path"]).read_bytes()).hexdigest() == first["sha256"]
    assert call("verify_resource", source=resource)["valid"]
    call("build_project", **options, output=root, reject=True)
    assert call("verify_resource", source=resource)["valid"]
    managed = call("manage_build", project=project, action="create", output=root, name="managed")
    profile, = call("list_build_profiles", project=project)["profiles"]
    assert managed["profile"] == profile and managed["profile_saved"]
    call("manage_build", project=project, action="update", target=profile["target"],
         expected_digest="0"*64, reject=True)
    migration = root / "migration"
    call("migrate_clothing_ids", old_resource=resource, new_resource=profile["target"], destination=migration)
    assert call("inspect_migration", source=migration, limit=1)["total"] == 3
    assert call("check_migration_backup", source=migration)["verified"]
    replacement = call("set_project_details", project=project, addon=False, destination=root / "replacement")
    archive = root / "replace.oiv"
    call("export_oiv", project=replacement["project"], destination=archive, items=[0])
    with zipfile.ZipFile(archive) as package:
        assert "assembly.xml" in package.namelist() and package.testzip() is None
    source = root / "overlays"
    files = call("inspect_custom_assets", source=source, view="files")
    assert files["total"] == 2, files
    custom = root / "custom"
    call("build_custom_assets", source=source, destination=custom)
    assert (custom / "fxmanifest.lua").is_file()


def exercise(client, root):
    catalogue(client)
    call = client.call
    source = garments(root)
    assets = {p: p.read_bytes() for p in source.iterdir()}
    project = import_workflow(call, root, source)
    manifest = Path(project).read_bytes()
    transport_workflow(client, root, project)
    texture = texture_workflow(call, root)
    updated = edit_workflow(call, root, project, texture)
    model_workflow(call, root)
    view_workflow(call, root, updated)
    tattoo_workflow(call, root)
    fit_workflow(call, root, updated)
    build_workflow(call, root, updated)
    assert Path(project).read_bytes() == manifest
    assert assets == {p: p.read_bytes() for p in source.iterdir()}
    client.proc.stdin.write(b'{"method":"\xff","id":2}\n')
    client.proc.stdin.flush()
    client.expect_error(None, -32700)
    assert client.request("ping") == {}
    print(f"PASS {client.sequence} requests plus protocol errors, generated assets and manifest unchanged")


def main(exe):
    if not __debug__:
        raise RuntimeError("Run without -O to keep assertions enabled")
    with TemporaryDirectory() as tmp:
        env = dict(os.environ, APPDATA=tmp, LOCALAPPDATA=tmp, TEMP=tmp, TMP=tmp, TMPDIR=tmp,
                   XDG_CACHE_HOME=tmp, XDG_CONFIG_HOME=tmp, XDG_DATA_HOME=tmp)
        with subprocess.Popen([exe, "--mcp"], cwd=tmp, env=env, stdin=subprocess.PIPE,
                              stdout=subprocess.PIPE) as proc:
            timeout = Timer(180, proc.kill)
            timeout.start()
            try:
                exercise(Client(proc), Path(tmp).resolve())
                proc.stdin.close()
                assert proc.wait(timeout=10) == 0 and not proc.stdout.read()
            finally:
                timeout.cancel()
                if proc.poll() is None:
                    proc.kill()


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve(strict=True))
