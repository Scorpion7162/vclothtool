# Export fitted mesh frames

In Blender, select one mesh with an active UV map in Object Mode. Save the blend file with that selection. Bake cloth first for repeatable simulation, especially when exporting a range that starts after the simulation begins.

Open `scripts/blender_exchange.py` in Blender’s Text Editor and run it to export the scene frame range to `vcloth_frames` beside the saved blend file. The script restores the original frame. Use a fresh folder for each sequence. A folder containing OBJ files is rejected to avoid mixing frames.

For background export, run from the repository root with your own paths and inclusive frame numbers. Omit both numbers to use the scene range.

```powershell
& blender --background --factory-startup --disable-autoexec 'C:/work/fit.blend' --python-exit-code 1 --python scripts/blender_exchange.py -- export 'C:/work/frames' 1 24
```

Each `frame_000001.obj` contains the evaluated, triangulated mesh in Z-up coordinates with UVs. Supply the texture separately in the viewer. Each file stores a full mesh, so start with a short range. No blend file is written.

## Blender exchange smoke test

Run from the repository root. Set BLENDER_EXE to the installed Blender executable if it is outside PATH.

```powershell
$env:BLENDER_EXE = 'D:\SteamLibrary\steamapps\common\Blender\blender.exe'
cargo test blender_exchange -- --ignored --nocapture
```

Tested with Blender 5.3.1. The test uses two separate background processes with factory settings and a temporary directory.

1. Generate an original 96-triangle vest shell in Blender. Fit its three rings around elliptical torso cross sections and check vertex clearance. Translate a single weighted bone and confirm the evaluated mesh moves by 5 cm. Run eight frames of cloth simulation with sideways acceleration and verify a moving hem and pinned collar.
2. Export two pose frames and eight cloth frames. Reopen every frame in the Rust preview, check UVs and topology against the rest mesh and compare the first and last textured renders of each sequence.
3. Remove the cloth modifier, return to the rest pose, then export a Z-up OBJ. Load the geometry through the Rust preview, apply a generated texture, verify visible red pixels and export OBJ, MTL and PNG.
4. Import the result in Blender and check dimensions, triangle count, UV layer, material and texture presence.

The exchange carries static geometry and UVs. Blender handles rigging and simulation locally. This test does not establish rig or animation transfer, collision-free fitting, freemode skeleton compatibility, game resource conversion or in-game behavior. The OBJ reader expects an explicit texture and triangulates polygons as fans. Use triangulated geometry for concave faces.
