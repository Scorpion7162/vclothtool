# Garment preview

Open **Camera and lighting** in the viewport or use **Ctrl+K** to search by command.

## Read viewport performance

Orbit, play a clip or start automatic rotation for at least 0.75 seconds. The status bar shows fresh viewport images drawn per second alongside the last render time. Hover over the renderer status after stopping to see the last completed sample. A redraw of the same image does not count as a new frame.

The millisecond reading includes work preparing that render. A newly selected pose or the high-quality still after a drag can cost more than subsequent motion frames. The rate measures application draws. The monitor and desktop compositor can present fewer frames.

## Browse large outfits

In 0.1.55, **Outfit → Layers** lists eight garments per page. Use **First**, **‹**, **›** and **Last** to move between pages. Pins come first, followed by visible marks and individually hidden layers. A marked pin appears once. The active garment has its own controls above the list.

The viewer fits up to 32 layers including the active garment and body parts. A skipped pin may be over this limit or its file may have failed to load. Choose **Select** to make that garment active, or **Hide** on other layers to free space. Changing pages leaves the outfit intact. **Unpin** removes the pin from the project and supports undo.

## Frame and save a view

Select a garment and press **F**. When other outfit layers are visible, the camera now uses the selected mesh as its centre and scale reference. The character and other layers stay visible. The camera uses the garment’s rest position to avoid following every stride.

Turn on **Fit on selection** for automatic reframing as you move through the list. **Reset camera** returns to the full outfit. **Only selected garment** temporarily hides the other layers.

Select **View 1**, **View 2** or **View 3**, position the camera and choose **Save camera**. A dot marks each occupied slot. Selecting an occupied slot immediately recalls its view, so choose the slot before adjusting the camera. Each bookmark stores rotation, zoom, pan and garment focus. Save the project to retain these settings.

## Motion resolution

Use **Ctrl+K → Toggle native motion resolution** or the **Native motion resolution** button in the viewport settings. GPU camera movement normally limits the longer edge to 1,280 pixels. Turn this on to keep fine seams and patterns visible during rotation and zoom. Editor presets include the setting.

The normal viewport limits still apply (3,072 pixels per edge and 4,194,304 pixels overall). Motion uses one sample per pixel. The selected anti-aliasing returns when the camera settles. Software rendering retains its 960-pixel motion limit. Animation playback already uses the panel resolution.

## Compare two versions

1. Pause playback, choose a garment and select **Pin render**.
2. Switch to the other version. Leave the camera unchanged for a direct comparison.
3. Choose **Wipe** or search for **Before/after wipe**. Drag the divider to reveal the pinned image on the left and the live image on the right.
4. Press **Esc** to return to the live image. Choose **Clear pin** to release the reference.

The pin is a still image. Orbiting the live view does not rotate the pin. **Side by side** is useful for comparing different angles.

### Match the camera on both sides

In 0.1.35, choose **View → Pin 3D reference** or search for it with Ctrl+K. The left pane retains the original garment, outfit, materials and pose in memory. Change the live garment or optimise it, then orbit, zoom or pan on the right. The reference redraws after the camera settles. During movement and playback the previous reference stays visible. Pause playback to inspect a still. The same camera also applies to **Before/after wipe**.

Use the same pose and framing on both versions when judging texture changes. Different mesh bounds can affect automatic framing. **Esc** returns to one pane and keeps the reference. **Clear pin** releases the retained scene. Pinning a still or a game screenshot replaces the 3D reference.

## Compare a local game screenshot

Open a garment, press **Ctrl+K** and choose **Compare game screenshot**. Select a PNG, JPEG or WebP file from your PC. This replaces the pinned image, switches the live view to game preview lighting and places the reference on the left. Use the live camera to match the distance and angle. Open **View → Wipe** to drag the dividing line across both images, or press Escape to leave the comparison. **Clear pin** releases the reference. The screenshot stays local and is not stored in the project.

Use matching poses and camera framing. Differences in sun direction, weather and post-processing can change highlights. The viewer preserves the screenshot aspect ratio and scales references larger than 4096 pixels on a side for display.

## Save a comparison

Pause playback and automatic rotation. Once both views have finished drawing, choose **Save comparison** above the viewport or **Ctrl+K → Save comparison PNG**. Choose a new filename. Side by side places the reference on the left and the current view on the right. Wipe preserves the divider position without the drag handle. The PNG uses the displayed frame resolution and background. **Save PNG** and **Save 4K** still export just the live view.

## Inspect lighting and intersections

For garments with a normal map, the viewport and wardrobe tiles use the tangent directions stored in supported Legacy models. During playback, the surface directions follow the same weighted bones as the fabric. This preserves raised detail across curved fabric and mirrored UVs. Animated UVs, compressed hair and missing or inconsistent tangent data use the triangle’s UV coordinates to calculate the directions. The preview leaves the model file unchanged.

From 0.1.57, the viewport and wardrobe tiles use up to four samples along the direction where a texture shrinks most. This keeps details such as seams and narrow stripes clearer at shallow angles. The GPU uses hardware anisotropic filtering. Software estimates the footprint per triangle, so individual pixels can differ. Texture inspection, cutout coverage and picking still use the original texels. Cached wardrobe tiles refresh on first use.

The Direct3D viewport uses the smaller images stored in a texture (mip levels) for distant views of colour, normal and specular maps. When the chain stops early, the GPU generates the rest from the last usable image. When the texture budget drops, the viewer can start at a smaller authored image. A custom resize without a matching level uses generated images. This leaves the original files and exported textures unchanged.

The GPU cache compares all supplied levels. Two maps can look the same close up and differ at a distance. Software renders and wardrobe tiles also use authored levels first, with up to 32 MiB of temporary pixel storage per draw for missing levels. Filtering can differ between renderers.

On the development build after 0.1.44, an isolated Windows desktop test drew an eight-layer outfit at 1920 × 1080 with native motion resolution on. Each result counts distinct application draws over five seconds. It does not measure display presentation, minimum instantaneous rates or other GPUs.

| Lighting | Orbit | Turntable | Run |
| --- | ---: | ---: | ---: |
| Studio | 122.6 FPS | 125.0 FPS | 143.7 FPS |
| HDR | 130.0 FPS | 143.2 FPS | 142.5 FPS |

The local test used `scripts/isolated_desktop.py scripts/test_windows_dialog.py target/release/vclothtool.exe --outfit-perf --hdr-orbit --outfit-drawn --full-canvas --live-pose` with the local sample and rig paths configured. The separate Direct3D stripe test checks the rendered values of all three map types both at a distance and close up.

The viewport uses the nearest diffuse texel to decide whether a point is visible. A texel with alpha below 32 is a hole. The colour filter ignores hidden neighbours, including across repeating UV seams. This keeps transparent padding from leaving a dark or coloured outline. The material maps have separate rules. Specular alpha varies the highlight falloff smoothly. Glossy highlights are calculated per pixel even when a surface has no normal or specular map. This keeps narrow highlights visible between vertices as you rotate a garment. Directional highlights fade when the surface turns away from the light. The picker still reads the original texel and the viewer does not rewrite any source textures.

- From 0.1.38, open **Camera and lighting → Skin shine** in Lit mode with surface maps enabled. **Matte** removes specular highlights, **Soft** reduces them and **Original** follows the authored intensity under the current light. Ctrl+K also finds each option by searching for `skin highlights`. Saved looks remember the setting. Older looks default to Soft.
- The setting applies to whole head and upper-body layers (`head` and `uppr`) and the bundled default leg and foot layers (`lowr_015_r` and `feet_005_r`). A tattoo or clothing detail on that same layer shares its treatment. From 0.1.71, leg and foot materials with matching freemode normal, specular and `_whi` diffuse maps and the 1/250 gloss profile use a preview estimate. Soft and Matte reduce highlights in the skin-like regions of the specular map. Custom maps can use these channels differently. Select Original to check the authored response. Other slots keep their own materials. Game preview keeps the original highlights. Disabling surface maps also disables highlights from editable YDD shaders.
- **Studio** uses Soft skin highlights by default. **Neutral** helps with colour checks. **Overcast** softens highlights. Use **Unlit** for texture colours without lighting.
- In 0.1.36, **Load HDR** accepts a 2:1 Radiance HDR or OpenEXR panorama and keeps your current shading mode. In lit mode with material maps enabled, rough surfaces spread reflected light over a wider area. Polished surfaces retain sharper reflections. The preview blends between three prefiltered levels and the original preview panorama using specular falloff. **Clear HDR** returns to the previous lighting preset. Saved looks store the panorama and regenerate the filtered levels on load.
- **Game preview** switches to lit mode, enables material maps and uses the authored specular intensity under directional light. It approximates material response. GTA V weather, timecycle settings and post-processing can change the result.
- Rigid props such as watches, glasses and hats follow the matching character bone during playback. With no compatible skeleton they remain in the rest pose. The viewer preserves existing skin weights and leaves source files untouched.
- **Ground shadow** adds a projected soft contact shadow to the lit viewport. Each foot casts a darker contact patch that softens and fades as the ankle rises. With a suitable skeleton the shadows follow the character during root motion. A garment without foot joints uses one soft footprint and hides it during root motion. These are approximate contact shadows. Floor measurements and PNG exports omit them.
- In **Motion**, click **Against body** to switch to **Between garments**. Pin a shirt and select trousers, for example. You can hide the character. The scan compares each pair of visible, supported clothing layers once. It skips the body and crossings within a single garment. Switch back for a body check.
- Enable **Auto-check** in Motion or search for **Auto-check clipping** with Ctrl+K. After you select a garment or pause playback, the upper-right badge reports crossing garment faces for the visible pose. Select a warning to highlight the intersections. The check follows **Against body** or **Between garments** and pauses during playback and manual scans. The setting applies to the current tab. A clear pose does not rule out clipping during movement.
- **Highlight intersections** marks crossing triangles in orange. For a garment pair, both sides light up. The total includes each affected garment triangle once, even where three layers meet. Check multiple poses. Hidden layers and missing body meshes cannot be inspected. Intersection checks add work during animation, so turn them off after inspection.
- In narrow layouts and split previews, the Motion flyout opens over the right sidebar when it is visible. Press Escape to uncover the sidebar without losing the selected pose. In an expanded viewport the flyout stays on the canvas.
- Open **Motion → Scan clipping** or use **Ctrl+K → Scan motion for clipping**. The scan pauses playback and samples 24 evenly spaced poses in the loaded clip. Without a clip it checks the current pose once. For **Against body**, keep the body and garment visible.
- **Detailed scan** includes both endpoints and uses the clip duration and animation rate to choose between 49 and 241 poses. The timeline reads left to right, then top to bottom. Amber bars show crossing counts relative to the peak in this scan. Grey marks indicate no detected crossings. Hover for a time and count, or click any sample to inspect it on the character.
- Scans and the crossing overlay skip materials whose diffuse map is entirely below the visibility threshold. For small static UV regions the scan checks the entire bounding rectangle and neighbouring pixels, including across texture seams. It keeps uncertain triangles, including animated UVs and large regions. Check those cut-outs visually.
- Scans and the overlay share a bounded cache of texture visibility. Fully opaque maps skip per-triangle UV checks. Editing a texture triggers a fresh check the next time it is used.
- **Worst** jumps to the sample with the most intersecting garment triangles. **Prev** and **Next** wrap through affected samples in time order. **Clear** dismisses the results and restores the previous highlight setting. Resuming playback also clears the scan.
- Select an affected pose and choose **Frame crossings** in Motion or **Ctrl+K → Frame crossings** to centre the highlighted garment faces. To assign a key, open **Ctrl+K → Keyboard shortcuts → Frame crossings**.
- The camera stays on that region as you step through poses, switch layers, toggle wireframe or change lighting. Choose **Frame crossings** again to centre a new region. To leave the close-up, use **Fit garment** (**F**), **Reset camera** or a saved view. These camera changes keep the timeline unless a different level of detail loads.
- **Clear** or playback removes the temporary focus and closes the timeline. Manual camera adjustments remain in effect. Saved views omit the temporary focus.
- Detailed scans include all 24 quick samples and retain your selected pose and garment pair when switching from a quick scan. Select a bar and choose **Refine pose** to inspect 25 poses between its neighbours. At either end of the clip the range stops at the endpoint. Use **Full timeline** to return to the original sample and layer or pair without rescanning. These actions are also in Ctrl+K. Brief crossings can still occur between samples.
- With multiple supported garments, use the arrows above the timeline to switch between **All garments** and each individual layer. Ctrl+K also offers **Next clipping layer** and **Previous clipping layer**. The selected layer controls the bars, counts, jumps and highlighted crossings. A selected sample stays fixed when switching layers. Without an existing sample, the first switch selects the layer’s peak or its first clean sample. Switching layers reuses the scan.
- In **Between garments**, choose **Pairs** after a scan to isolate two garments that crossed. Use the arrows to move through affected pairs, ordered by their highest number of crossing faces. Hover over the label for both filenames. **Worst** jumps to that pair’s peak, and **Layers** returns to the overall view. Switching views preserves the selected pose. The button appears only when the scan finds crossings.
- A face touching two garments counts once in each pair and once in the overall total. Adding pair counts can therefore overstate the total.
- Counts include eligible pinned garments. A crossing count depends on mesh density and does not measure penetration depth. Brief crossings between samples, coplanar surfaces and fully enclosed geometry may go undetected. Scans leave source meshes unchanged.

## Test a garment in motion

Choose **Motion** below the viewport. The 12 movement shortcuts use the bundled dictionary for the selected character. **Starts, stops and turns** reveals 16 more clips, including quick stops, walk-to-run transitions and running turns.

Choose **Find animation clip** from Motion or **Ctrl+K** to search the current dictionary. Type `run up` to find `run_up`. Exact names appear first. Check the source and duration, use the arrow keys to select a clip, then press Enter to load it or Esc to cancel.

Bundled clips start playing immediately. Changing gender switches dictionaries and looks for the same clip, including after using **Next clip** or **Prev clip**. An imported YCD or XML stays selected across garment changes. Its clips open paused so you can check the pose before playing.

### Save a named fitting frame

Pause a built-in fitting cycle, bundled movement or imported skeletal clip at the frame you want to inspect. Choose **Motion → Save preset** and give the file a name such as `Jacket sleeve at full stride.vmotion`. **Open preset** restores that clip and frame paused. Ctrl+K also offers **Save motion preset** and **Open motion preset**.

Choose **Motion → Find preset** or **Ctrl+K → Find motion preset** to search the current character’s default folder. The newest saves appear first. Type words in any order, use ↑ and ↓ to choose a result and press Enter to restore the paused frame. For example, `stride jacket` matches `Jacket sleeve at full stride.vmotion`. Reopen the search to refresh the list after moving files. Use **Open preset** for files saved elsewhere.

The default folders are `%LOCALAPPDATA%\vClothTool\Motions\Female` and `%LOCALAPPDATA%\vClothTool\Motions\Male`. A built-in fitting preset stores the cycle and frame in under 100 bytes. A dictionary preset includes its entire source dictionary so it can be reopened after the original moves. Saving multiple frames from one large dictionary uses a separate copy per frame. Presets are specific to the character gender and stay outside project saves and pack exports. Switching gender clears a recalled frame. Use **Play animation** to continue playback.

### Set your own crouch and sit clips

Choose **Load YCD or XML** in Motion. Use **Find animation clip** to select a movement. Pause at the frame you want to inspect, then choose **Use for crouch** or **Use for sit**. The shortcut remembers the clip and frame. Press **Crouch** or **Sit** to recall it paused, then play to inspect the full motion.

Each gender has its own pair of shortcuts. Switching gender stops a recalled shortcut. Choose the pose again on the new character. Each assignment replaces that shortcut’s previous local copy. The original dictionary is copied to this PC under `%LOCALAPPDATA%\vClothTool` and stays outside the project and exported packs. The maximum source size for a shortcut is 256 MiB for YCD and 32 MiB for XML.

Use **Reset crouch** or **Reset sit** to remove the shortcut for the current gender. These commands are also available through Ctrl+K even if a local copy is damaged. Choose the pose again to use the built-in version.

### Built-in fitting poses

From **Motion**, choose **Forward reach** for sleeve length and shoulder seams, **Overhead reach** for underarms and hems or **Torso twist** for the waist. These are editor-generated cycles. They open paused at full extension or rotation. Choose **Play clip** to move through the range with both feet planted. For a closer check use **Scan clipping**, select a sample and choose **Refine pose**. **Save preset** remembers the movement and frame. The camera reserves space for the arms throughout each reach.

Choose **Crouched idle** or **Seated idle** from Motion or Ctrl+K, then press **Play clip**. The character stays low while breathing, shifting weight and looking around. Crouched idle lasts 5.6 seconds and seated idle lasts 7.2 seconds. Both loop in place. These editor-generated movements remain available when you assign your own clips to Crouch and Sit.

Choose **Crouch** or **Sit** to hold a fitting pose. **Play clip** brings the character to standing and back again. Crouch takes 3.2 seconds per cycle at normal speed and sit takes 4 seconds. These two cycles use the character’s skeleton and preserve the original ankle positions. They are generated by the editor. There is no chair in the scene.

Use **Pause** and **−5%** or **+5%** to inspect a fold at a repeatable point. **Rest pose** clears the fitting cycle. The preview keeps the camera anchored to the rest position during playback. If a close-up moves out of frame, reset the camera before starting the cycle.

## Manage GPU memory

**GPU auto** uses the Windows graphics memory budget for the default adapter. The editor checks the budget at most once every five seconds during rendering. It selects a supported tier between 128 and 1024 MiB, with headroom for other rendering work. If the Windows query fails, it retains the previous value or starts at 512 MiB. Cycle the budget button to force a fixed limit.

**Textures · Auto** selects a mip level according to zoom, viewport size and the estimated memory pressure from visible layers. From 0.1.77, when the full set exceeds the texture allowance, Auto checks which material maps the scene uses. It reserves spare resolution for the active garment first. If needed, it can lower the surrounding layers by one more mip level to sharpen the active garment. This applies during orbit, playback and still previews. The final frame budget can still reduce texture resolution or multisampling.

The renderer transfers the selected level to its GPU worker. Decoded source textures remain available in system memory. This setting does not modify exported textures. Use **Textures · Original** for fine detail checks, subject to the final GPU frame budget.

## Local acceptance checks

- Select shoes, glasses and a full outfit in turn. Check that **F** centres each selection and that orbiting keeps the subject in view.
- Save a focused camera in View 3. Reset, recall, save the project and reopen it. Confirm that View 3 restores the framing.
- Pin a garment and switch texture variations. Drag the comparison divider fully across the panel, resize the window, then use **Esc** and **Clear pin**.
- Try the ground shadow in lit mode and compare a transparent PNG export. The shadow should be absent from the PNG.
- Cycle the GPU budget with **Textures · Auto** selected. Check the renderer status while changing garments and zooming. Repeat on integrated graphics before claiming broad hardware compatibility.

## Measure cached switching

The active window can keep the last two full-quality garment stills in its image atlas. Switching between those garments at the same viewport size can reuse both uploads. Decoding and source checks still run before a cached image is accepted. The per-tab still cache remains limited to eight images and 32 MiB of pixels.

For a repeatable Windows check, use the female shirt fixture directory described under VCLOTH_SAMPLE in the [README](../README.md). Run at 100% desktop scaling. From the project root, use the following commands in PowerShell.

```powershell
$exe = 'dist/vClothTool.exe'
py -B scripts/isolated_desktop.py scripts/test_windows_dialog.py $exe --project-frame --first-visits --warm-visits --warm-pairs 30 --require-gpu --trace-switch --replace-warm --cache-cycles 6 --switch-during-load
py -B scripts/isolated_desktop.py scripts/test_windows_dialog.py $exe --project-frame --browse-outfit --require-gpu --trace-switch --invalidate-layer
```

The first test checks the visible garment after every cache eviction and compares two warm selections with previously captured reference images. The second needs sibling garment folders, including lowr, to build a pinned outfit. The tests replace only temporary copies.

Read **Key to matching window draw** as the time from the test sending an arrow key to observing a completed platform draw with the expected image ID. **Repeat visits including capture** also includes copying and comparing the client pixels. Neither metric measures physical display latency.

For optional image timing, GPUI_TRACE_IMAGES records the RenderImage IDs painted into each frame and emits them after the platform draw returns. The editor's VCLOTH_PROFILE cache-hit event includes the selected ID. The desktop test matches these events and checks the resulting pixels. This measures an application draw, without establishing when the display presented it. Leave both variables unset for normal use.


## Rotation and frame timing

Press **R** to rotate the camera once every 12 seconds. Press **R** again to stop and let the viewer refine the still. The GPU turntable and skeletal playback target 165 updates per second. Actual throughput depends on the scene and hardware. Software rendering targets 60 updates per second. Imported OBJ sequences use their playback speed. Changing the update rate does not change the angle covered per second or the exported GIF.

See [measuring viewport motion](../scripts/display_probe.md) for isolated application timing and physical display tests.
