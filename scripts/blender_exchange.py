"""Export a selected mesh sequence or run the isolated exchange smoke test."""

import math
import sys
from pathlib import Path

import bpy

def export_sequence(folder, first, last):
    selected = bpy.context.selected_objects
    if len(selected) != 1 or selected[0].type != "MESH" or selected[0].mode != "OBJECT":
        raise ValueError("Select exactly one fitted mesh in Object Mode")
    if not 0 <= first <= last <= 999999:
        raise ValueError("Choose ascending frame numbers from 0 through 999999")
    folder.mkdir(parents=True, exist_ok=True)
    if any(folder.glob("*.obj")):
        raise FileExistsError("Use a fresh output folder without existing OBJ frames")
    scene = bpy.context.scene
    original = scene.frame_current, scene.frame_subframe
    try:
        for frame in range(first, last+1):
            scene.frame_set(frame)
            obj = selected[0].evaluated_get(bpy.context.evaluated_depsgraph_get())
            if not obj.data.uv_layers.active:
                raise ValueError(f"No active UV map on frame {frame}")
            target = folder/f"frame_{frame:06}.obj"
            result = bpy.ops.wm.obj_export(
                filepath=str(target), export_selected_objects=True,
                export_materials=False, apply_modifiers=True, export_uv=True,
                export_triangulated_mesh=True, forward_axis="NEGATIVE_Y", up_axis="Z")
            if "FINISHED" not in result or not target.is_file():
                raise RuntimeError(f"Failed to export {target}")
    finally:
        scene.frame_set(original[0], subframe=original[1])


def bounds(obj):
    return [(min(v.co[i] for v in obj.data.vertices),
             max(v.co[i] for v in obj.data.vertices)) for i in range(3)]


def check_dimensions(obj):
    assert len(obj.data.polygons) == 96
    for actual, expected in zip(bounds(obj), [(-.24, .24), (-.17, .17), (0., .55)]):
        assert all(abs(a-b) < 1e-5 for a, b in zip(actual, expected)), actual
    assert obj.data.uv_layers.active is not None


def generate(folder):
    # A three-ring sleeveless shell fitted around elliptical torso sections.
    n = 24
    sections = [(.22, .15, 0.), (.18, .13, .25), (.21, .14, .55)]
    verts = []
    faces = []
    for j, (_, _, z) in enumerate(sections):
        for i in range(n):
            angle = math.tau*i/n
            verts.append((.12*math.cos(angle), .12*math.sin(angle), z))
            if j:
                a, b = (j-1)*n+i, (j-1)*n+(i+1)%n
                faces.extend([(a, b, a+n), (b, b+n, a+n)])

    mesh = bpy.data.meshes.new("Vest")
    mesh.from_pydata(verts, [], faces)
    vest = bpy.data.objects.new("Vest", mesh)
    bpy.context.collection.objects.link(vest)
    for v in mesh.vertices:
        rx, ry, _ = sections[v.index//n]
        v.co.x *= (rx+.02)/.12
        v.co.y *= (ry+.02)/.12
        assert (v.co.x/rx)**2 + (v.co.y/ry)**2 > 1.
    uv = mesh.uv_layers.new()
    for loop in mesh.loops:
        v = mesh.vertices[loop.vertex_index]
        uv.data[loop.index].uv = (v.co.x+.5, v.co.z)
    check_dimensions(vest)

    bpy.ops.object.armature_add()
    rig = bpy.context.object
    bone = rig.pose.bones[0]
    group = vest.vertex_groups.new(name=bone.name)
    group.add(list(range(len(verts))), 1., "REPLACE")
    vest.modifiers.new("Test rig", "ARMATURE").object = rig
    bone.location.x = .05
    bpy.context.view_layer.update()
    posed = vest.evaluated_get(bpy.context.evaluated_depsgraph_get())
    assert abs(bounds(posed)[0][1]-.29) < 1e-5
    bone.location.x = 0.
    bpy.context.view_layer.update()
    bpy.ops.object.select_all(action="DESELECT")
    vest.select_set(True)
    bpy.context.view_layer.objects.active = vest
    bone.rotation_mode = "XYZ"
    bone.keyframe_insert(data_path="rotation_euler", frame=1)
    bone.rotation_euler.y = .65
    bone.keyframe_insert(data_path="rotation_euler", frame=2)
    export_sequence(folder/"posed", 1, 2)
    rig.animation_data_clear()
    bone.rotation_euler.y = 0.
    bpy.context.view_layer.update()
    # Pull the free hem sideways with constant acceleration while the collar stays pinned.
    pin = vest.vertex_groups.new(name="Collar")
    pin.add(list(range(2*n, 3*n)), 1., "REPLACE")
    cloth = vest.modifiers.new("Cloth", "CLOTH")
    cloth.settings.vertex_group_mass = pin.name
    scene = bpy.context.scene
    scene.gravity = (5., 0., -9.81)
    export_sequence(folder/"cloth", 1, 8)
    for frame in range(1, 9):
        scene.frame_set(frame)
        sim = vest.evaluated_get(bpy.context.evaluated_depsgraph_get())
        hem = sim.data.vertices[0].co.copy()
        collar = sim.data.vertices[2*n].co.copy()
    assert (hem-mesh.vertices[0].co).length > .001, hem
    assert (collar-mesh.vertices[2*n].co).length < .001, collar
    vest.modifiers.remove(cloth)
    scene.frame_set(1)
    bpy.ops.object.select_all(action="DESELECT")
    vest.select_set(True)
    bpy.context.view_layer.objects.active = vest
    bpy.ops.wm.obj_export(filepath=str(folder/"vest.obj"), export_selected_objects=True,
                          export_materials=False, forward_axis="NEGATIVE_Y", up_axis="Z")


def main():
    scene = bpy.context.scene
    if not bpy.app.background:
        if not bpy.data.filepath:
            raise ValueError("Save the blend file first to locate the output folder")
        export_sequence(Path(bpy.path.abspath("//vcloth_frames")), scene.frame_start, scene.frame_end)
        return

    mode, output, *frames = sys.argv[sys.argv.index("--") + 1:]
    folder = Path(output)
    if mode == "export":
        first, last = map(int, frames) if frames else (scene.frame_start, scene.frame_end)
        export_sequence(folder, first, last)
        return
    if bpy.data.filepath:
        raise RuntimeError("Run the fixture only in a fresh Blender process")
    bpy.ops.wm.read_factory_settings(use_empty=True)
    if mode == "generate":
        generate(folder)
    elif mode == "verify":
        bpy.ops.wm.obj_import(filepath=str(folder/"returned.obj"),
                              forward_axis="NEGATIVE_Y", up_axis="Z")
        obj, = bpy.context.selected_objects
        check_dimensions(obj)
        assert obj.data.materials[0] is not None
        assert any(image.name.startswith("returned_0") and image.size[0] == 4
                   for image in bpy.data.images)
    else:
        raise ValueError(mode)


if __name__ == "__main__":
    main()
