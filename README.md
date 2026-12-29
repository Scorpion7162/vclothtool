# vClothTool

**System requirements**

Both builds require Windows 10 version 1803 (build 17134) or later on x64. The desktop interface uses Direct3D 11 even when the preview runs on the CPU. A feature level 11.0 or newer adapter supports accelerated previews. A feature level 10.1 adapter can run the interface if the driver also supports [compute shaders and raw and structured buffers](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/ns-d3d11-d3d11_feature_data_d3d10_x_hardware_options). On that hardware the model preview uses the CPU.

The [workstation guide](docs/workstation.md) covers the wardrobe, pack optimisation, duplicate review, recovery and offline updates. See also [viewport controls](docs/viewport.md), [ID migration](docs/migration.md) and [custom shortcuts](docs/shortcuts.md).

Download the installer, portable executable and SHA256SUMS.txt from the [latest GitHub release](https://github.com/Scorpion7162/vclothtool/releases/latest). Both builds are unsigned. Compare the output of `Get-FileHash` with the published checksums. The installer adds Start menu and Open With integration. The portable build runs without installation.

Starting with v0.1.127, vClothTool checks GitHub in the background when it opens. When a newer release is available, choose **Yes** to update and restart. You can also use **File → Check for updates**. No installer, GitHub account or GitHub CLI is needed for these updates.

The editor downloads the standalone executable, checks its size and SHA-256 digest, then asks about unsaved projects before restarting. Cancel the save prompt to stay on the current version. The application folder needs to be writable. Installed and portable copies update in place and keep their original filename. The previous executable stays in a `.vcloth-update-*` folder beside the app. If the replacement fails to open, the editor attempts to restore the previous version automatically.

Users on v0.1.126 will see Setup once more. If you have v0.1.125 or earlier, download the latest release manually once. The offline private update channel remains available.

## Local Windows releases

Use PowerShell 7, Rust MSVC, Visual Studio C++ build tools, Python 3 with the py launcher, Inno Setup and GitHub CLI. The release script uses the existing packaging checks. Pass `-Compiler 'C:\path\to\ISCC.exe'` if Inno Setup is outside the standard locations.

1. Set a new numeric version in Cargo.toml, run `cargo check` to refresh Cargo.lock, and commit your changes on master.
2. Run `./scripts/release.ps1` for a local build under `dist/releases`.
3. When ready, run `./scripts/release.ps1 -Publish`. This builds locally, checks the files, pushes the clean master commit and creates a GitHub release with both executables and checksums. Existing remote tags are protected. No Actions workflow is required.

See the [roadmap](docs/roadmap.md) and [third-party notices](assets/THIRD-PARTY-NOTICES.txt).

Both versions include the male and female preview characters, textures and running clips. Studio prepares the models in `%LOCALAPPDATA%\vClothTool\cache\freemode` on first use. Custom `peds` folders take precedence when they contain a recognised body model. Empty folders and texture-only folders fall back to the next available character source.

## Share an editable project

1. Save the project and any named outfits. Keep linked source files accessible during export.
2. Choose **File → Project ZIP**. Send the full ZIP and either the installer or the portable executable. A selection-only ZIP omits saved outfits.
3. On the receiving PC, open Studio and choose **File → Import → Clothing ZIPs, RPFs or project ZIP**. Select the archive and an unused destination. Keep the resulting project folder together with its assets.

## Find a command

Press **F1** or **Ctrl+K** and type what you want to do. Try **Quick preview** or **Import FiveM resource** from the welcome screen. With a project open, try **Choose files**, **Import YDD YTD**, **Search library**, **Check project** or **Export resource**. Existing command names take priority. Use the arrow keys to select a result, **Enter** to run it or **Esc** to close the list.

## Preview rendering

Use **Up** and **Down** to step through garments, **Space** and **Shift+Space** to step through texture variations and **F8** to jump to the next issue. Drag to orbit, right-drag to pan and scroll to zoom. **Left** and **Right** rotate the model. Press **F** to centre and fit it at the current angle. The command palette also offers **Tilt up**, **Tilt down**, **Zoom in** and **Zoom out**.

The viewport toolbar provides **Front**, **Side**, **Back**, **Fit garment** and **Hide character**. Use **Motion** to select a clip or inspect a pose. **View tools** reveals wireframe, the floor, rotation and background controls. Open **View tools → Camera and lighting** for the renderer, saved views, lighting and image export settings. Press **Esc** to close the panel.

In **Outfit → Layers**, add supporting body meshes to access **Reduce clipping**. This experimental preview option moves nearby skin vertices inward at shallow garment intersections. It starts off and is saved with an outfit. Check exposed skin and moving poses. It does not modify the source clothing or game resource.

By default a separate Direct3D 11 process renders supported scenes. Studio reuses geometry and textures during camera moves and discards late frames when you change garments. The CPU handles fitting, animation timing and picking. To switch renderers, choose **Use CPU** or **Use GPU** in **Camera and lighting**, or press **Ctrl+K** and search for **renderer**.

The studio footer shows the renderer and elapsed render time for the displayed preview. Hover for GPU adapter details or the fallback reason. **CPU fallback** means acceleration was requested but the frame used software rendering. Press **Ctrl+K** and search for **renderer** to switch or retry. The time includes renderer setup and transfer when needed and does not measure display FPS.

Windows uses the GPU by default for supported previews. For troubleshooting or headless checks, set `VCLOTH_CPU_ONLY=1` before starting Studio or the MCP server. This forces software rendering for previews and turntable GIF exports. Clear the variable and restart the app or server to restore GPU rendering.

Lighting presets and HDR panoramas support GPU normal and specular maps for both embedded and external textures. Choose **Disable surface maps** to compare the base material. Picking uses the CPU. Texture previews use the GPU when they fit the device and memory limits. If the worker exits or times out, the tab falls back to the CPU. The next eligible frame after two seconds retries automatically. Choose **Retry GPU** to reconnect immediately. The editor can pause for up to 15 seconds waiting for a stalled worker.

### Texture names and shop settings

Set up a texture, then use **F1 → Copy shop to all variations** or **Copy shop to marked garments**. Confirm the number of affected textures to copy price, store and restrictions together. Reserved drawables and texture slots are skipped. Existing identifiers stay intact. Ctrl+Z reverses the entire copy. MCP `bulk_edit_project` accepts a `shop` object such as `{"price":725,"store":"CLO_SHOP_HIGH","restrictions":["ALLOW_TIES"]}`. Omit fields to keep their current values or pass an empty list to clear restrictions.

Choose **Textures → Texture options → Restrictions** or **F1 → Edit shop restrictions**. Search by name, using spaces for underscores, and press Enter to toggle a tag. Search **Clear all** to remove the list. MCP `edit_project` accepts `"shop_restrictions":{"texture":0,"tags":["ALLOW_TIES"]}`. The picker uses 474 distinct identifiers from [DurtyFree’s GTA data dump](https://github.com/DurtyFree/gta-v-data-dumps/blob/master/pedApparelRestrictionTags.json). Named Durty restrictions import on supported garments. Numeric lists and unfamiliar XML layouts are unsupported for editing. The exported Item list has been checked offline only.

Search the grzy and Durty selection windows by texture name before linking files. Studio preserves grzy texture display names by variation letter, including gaps.

Choose **Textures → Texture options → Edit texture name** or search F1 for **Edit texture name**. Enter saves and Esc cancels. Search the library by the new name. This changes the display name and clothing information export while keeping the source filename and shop hash intact. MCP `edit_project` accepts `"texture_label":{"texture":0,"name":"Ocean"}`. An empty name clears it. Read names with `inspect_drawable`.

Choose **Textures → Texture options → Store** or **F1 → Assign texture store**, type a store name and press Enter. Choose **None** to clear the assignment. MCP `edit_project` accepts `"shop_store":{"texture":0,"store":"CLO_SHOP_CASINO"}`. A new store entry starts at zero unless you set a price. Review imported Durty assignments because the numeric mapping follows [GTA shop order](https://github.com/Loled69/gta-Source/blob/main/commands_extrametadata.sch) and only Casino has been confirmed against a Durty build here. When Durty’s texture-name setting is enabled, Studio uses the saved original texture name for uniqueNameHash on supported shop entries. Reserved textures are skipped.

Select an add-on texture and use **Textures → Texture options → Shop price** or **F1 → Set texture shop price**. Enter a whole amount and press Enter. MCP `edit_project` accepts `"shop_price":{"texture":0,"price":375}` before texture moves. Existing shop assignments stay intact. New entries for clothing, hats, glasses and ears start with `CLO_SHOP_NONE`. Setting a price alone does not place an item in a store.

If you have a previous FiveM export, use **F1 → Recover Durty sounds from FiveM** or **Recover from FiveM** on a garment with a pending preset. Select one exported resource or a parent folder of resources. Studio compares model bytes, gender and category across the project and offers matching primary sounds in one undoable edit. Conflicts, missing models and silent matches stay pending. The Legacy resource supplies sounds for paired exports.

MCP `recover_durty_audio` takes `project` and a resource or parent folder as `source`. Preview the report first, then supply a new `destination` folder to save a recovered copy. No matches leaves the destination untouched.

Choose **F1 → Preview GTA defaults** or use **Sound & flags** on a current or marked selection. Studio previews changes for hats, bags and heads using the [freemode defaults documented by Durty](https://docs.gta.clothing/game-mechanics/behaviour-flags). Other categories and reserved rows stay unchanged. Confirm to apply or Ctrl+Z to undo. For MCP, pass `usual_flags: true` to `bulk_edit_project` without explicit flag masks. These presets can remove custom behaviour flags.

Studio restores 64 Durty sound IDs across [86 garment and preset combinations](docs/durty-audio-v5.tsv) captured from Durty 3.2.0.5. Opening an older project resolves recognised pending IDs when no sound is assigned. After importing a Durty save, search **audio-pending** to find unassigned numeric presets. Select a garment and use **F1 → Mark matching Durty audio presets** to replace your marks with garments in the same category using that preset. Choose a GTA sound or **none**. Unassigned presets produce a warning and export without a custom sound.

Mark garments and use **F1 → Clear marked garments and keep IDs** to replace them with blank Legacy drawables in one undoable edit. This clears their textures and switches. Blank copies retain model data, so only distribute templates you can share.

MCP `reserve_slots` writes a new project revision. Pass `project` and a new `destination` with any combination of `keep_ids_on_remove`, `fill_reserved_ids`, `clear_drawables` (indices), `append_drawables` (template indices), or `textures` such as `[{"item":0,"texture":1,"append":true}]`. Indices start at zero. Omit `append` to clear that variation in place. MCP `edit_project` honours the project preferences when detaching and attaching textures.

Press **F1** and choose **Toggle keep IDs on remove** to keep individual Legacy drawable and texture slots. Delete asks before replacing a garment with a blank copy. Use **Clear slot** for textures. This project setting defaults to off and follows compatible Durty imports. Bulk cleanup and reordering remain separate operations.

Use **F1 → Toggle fill reserved IDs on import** for add-on projects. Clothing imports fill empty reserved drawables of the same gender, category and collection in project order. A streamed filename matching an existing explicit collection uses that collection. Other loose files use the project default. Extra garments append. Adding textures to a garment also fills its earliest reserved texture slots before appending. Search **reserved** to find both kinds of placeholders. The app tracks new reservations and imported Durty dummy textures through moves and splits. Older blank YTDs without markers need to be reserved again. Merging duplicate garments with reserved slots is disabled until those slots are filled. Reservations with textures or conditional switches stay untouched. Compatible Durty saves carry this preference over.

Under **Garment → Advanced model and export IDs → Model files and physics**, choose **Reserve ID** to append a blank drawable or **Clear, keep ID** to remove the garment and its switches while preserving the slot. Fill it with **Replace base YDD** and attach the new textures. Each Legacy reservation keeps the template rig and collapses the triangles at every LOD. The copy can still contain source model and embedded texture data. Only distribute templates you can share.

Under **Textures → Texture options**, choose **Clear slot** to replace a variation with a transparent YTD while keeping later IDs. **Reserve slot** appends a transparent variation. **Replace YTD** fills a reserved slot. Each reservation uses the selected dictionary’s names with 4×4 transparent DXT5 entries. Materials that ignore alpha may still show the underlying model.

New FiveM resource imports distinguish missing texture letters from deliberately cleared slots. A replacement containing only B and D exports only B and D, leaving game textures A and C untouched. Filling A adds it to the build. Add-ons still include blank placeholders to keep the sequence continuous. Older project files lack this distinction. Reimport the source resource to recover missing letters automatically.

Drag a garment onto another library row to take its place. For a longer move, choose **Move…** or press F1 and search for **Move garment to position**. Enter a position starting at 1 in the full project, even when filtered. Moving keeps drawable IDs unchanged. Ctrl+Z restores the previous order.

Choose **F1 → Browse garment groups** to see counts. Select a name to filter the library, or search `group:Summer street` for an exact group. Use `group:` to find ungrouped garments. **Rename group** changes every member. Enter another existing group name to combine the groups. **Clear group** removes membership from all members and keeps the garments. Ctrl+Z undoes the edit.

Before importing, open **Tags and groups** to create names. In **Batch**, choose **Browse tags** or **Browse groups**. Imported grzy names without assignments show a count of zero. Choose **Use** and press Enter to apply the name to marked garments or the current garment. **Rename** updates matching assignments. **Remove** forgets an unused name. Imported tags that would trigger clothing behaviour receive a `grzy ` prefix.

In **Browse tags**, toggle **Skip build** beside a tag to exclude its garments and props from full FiveM add-on builds. The project retains its garments and the build retains tattoos and makeup. If Remove from the build or Keep slot would separate linked garments, the build stops and names the affected rows. Check the build preview for drawable ID changes before publishing. **Build marked** uses the explicit selection and its links. MCP can save the rule in a new revision with `set_tag_build_rule`.

Use **Keep slot** when existing outfits depend on the garment's drawable number. This rule wins when a tag also matches **Remove from the build**. Full FiveM Legacy add-on builds generate a blank drawable from the source Legacy YDD. The model must be readable. For a paired build, also supply an Enhanced blank YDD in the selected Enhanced source folder. Name it after the reserved row’s original model with `.keep-slot.ydd` in place of `.ydd`, for example `jbib_001_u.keep-slot.ydd`. Matching is case-insensitive across the folder and its subfolders. Use unique original basenames for distinct source files. Supply the name shown for the current project’s model, including any managed rename. The ordinary Enhanced counterpart is used for filled rows. Studio copies the explicit blank bytes for reserved rows and generates only the Legacy blank. Supply a drawable already authored as a blank in Enhanced format. The build does not verify its geometry, edition, or in-game behaviour.

Choose **Metadata** beside a tag, then choose which generated data to skip for a tag. These rules preserve streamed files and drawable IDs. Alternate switches are omitted if the tagged drawable is either the trigger or the target. The MCP setter accepts `omit_shop`, `omit_alternate_variations`, `omit_creature`, `omit_first_person`, and `omit_clothes_dump`.

MCP `list_garment_groups` and `list_garment_tags` return names and counts, including unused entries. Use `create_garment_group` or `create_garment_tag` to declare a name before assigning garments. Provide `project`, a `group` or `tag` name and a new `destination` folder.

Use `rename_garment_group` or `rename_garment_tag` with the same fields plus `new_name`. An existing name merges memberships. An empty string removes the name and clears its assignments. Each command writes a separate project revision and reports how many garments changed. Use the garment controls for reserved behaviour tags.

To group garments, mark them and choose **Move marked garments to position** in F1. Enter the first position for the group. Marks keep their original project order. MCP clients can use `bulk_edit_project` with `items` and a zero-based `move_to` in a separate revision from other edits.

### Texture optimisation and preview quality

To resize embedded and external textures together, select a garment or mark several. In **Textures → Optimise for FiveM**, set **Max res** to 512, 1024 or 2048 and choose **Optimise garment** or **Optimise marked**. Review the changes and apply them to the open project. Only changed Legacy models, alternates and YTDs get copies. Loose images stay linked.

For a [whole-pack review](docs/workstation.md#check-and-optimise), choose **Optimise entire pack**. Check the savings and proposed merges, then choose **Apply all**, **Apply choices** or **Cancel**. Optimisation chooses the destination automatically. For a saved project such as `wardrobe.vcloth`, each run writes its copies under `wardrobe.vcloth.assets/optimised-<id>/`. Whole-pack runs also write `optimisation.json` there.

**Save** keeps the new links when you reopen the project. For an unsaved tab, Save also brings the temporary copies into the project. **Ctrl+Z** restores the previous links and any merged rows. Save again to keep the reversal. The original files remain intact.

When a compressed texture shares the end of its declared mip chain with the next image, painting and saving keeps only complete mip levels.

In **View tools → Camera and lighting**, click the texture quality button or press **F1** and search for **Cycle texture quality**. The setting applies to the current tab.

- **Stable** keeps the same texture detail while zooming. The maximum edge is 2048 pixels at 128 MiB and 4096 at larger budgets.
- **Auto** matches the viewport to a power-of-two texture size. The 800-pixel preview requests 1024 pixels. Zooming past 2× or exporting at 4K requests the stable maximum.
- **Original** is the default and starts with the top level for close inspection. All modes remain subject to the frame memory budget.

For smaller previews the renderer prefers suitable mipmaps stored in the YTD or YDD. The status reports how many textures used a stored lower level before budget adjustments. Missing or unreadable levels fall back to cached resizing. Painting replaces the preview texture and clears older levels. The CPU renderer and picking use full-resolution pixels.

### Antialiasing and GPU memory

In **View tools**, select **Background** or run **Cycle background colour** from F1 to switch between Studio, Grey, White and Black. For a solid backdrop in PNG and GIF exports, click **Transparent** in **Camera and lighting** until it reads **Opaque**. Editor presets remember the colour. MCP garment and outfit previews and turntables accept `background` set to `studio`, `gray`, `white` or `black` with `transparent` set to false.

New tabs start with **MSAA 4×** and a **1024 MiB** GPU budget. In **View tools → Camera and lighting**, click the MSAA button to cycle between off, 2× and 4×. Click the memory button to choose 128, 256, 512 or 1024 MiB. You can also press **Ctrl+K** and search for **antialiasing** or **budget**. Either command enables GPU rendering for the current tab unless CPU rendering is forced. Transparent PNG exports always use one sample.

The renderer status shows the actual sample count and estimated GPU memory for the frame. The estimate includes vertex data, textures, render targets and readback. CPU copies and driver overhead are separate. If a frame exceeds the budget, the renderer lowers the sample count first, then shrinks the largest texture copies. Source files stay intact. Unsupported hardware can also lower the sample count. Geometry and targets that cannot fit use CPU fallback.

## Recovery and diagnostics

Use **Ctrl+K** and **Browse project backups** to compare or restore a draft or previous save. [Recovery controls](docs/workstation.md#recovery-and-settings) include shortcuts and undo.

**Draft autosave** is on by default. Use **Toggle draft autosave** in the command palette to change it for the current project. Ctrl+S saves the project and the preference. Durty imports honour an explicit `AutoSaveProjectEnabled` value. With drafts off, edits since your last manual save may be lost after a crash. Turning drafts off leaves existing recovery files intact.

After an interrupted session, launch without a project argument to reopen the last active saved project. A newer draft still prompts before loading. If you decline recovery, the next save or autosave preserves that draft as a recovery-*.vcloth file beside the project. Keep the original managed assets with it. Other open instances keep their projects. Unsaved layers and changes since the last draft may be lost. A clean close removes the session marker.

If a save fails, the editor tries to keep an emergency copy locally. New copies record the SHA-256 of the last saved `.vcloth` file, or that the file was missing. On reopening, an existing project must match that saved file. A copy made while the project was missing cannot replace a new project at the same path. If the file is still missing, recovery can use an available draft or previous save.

If the project changed or the original drive is unavailable, choose **Ctrl+K → Recover local edits** and save to a new folder. Reconnect or locate the referenced assets first. Older emergency copies lack the saved-file check, so verify the project identity before saving.

Press Ctrl+K and choose **Export diagnostics** to save a local JSON snapshot of the build, renderer, recent drawing rate, garment and texture counts, recovery state and check results. You can use it before opening a project. It excludes filenames, project names, paths, tags and error messages. Nothing is uploaded. Choose a fresh filename for each report.

After a Rust panic, press Ctrl+K and choose **Save crash report**. The local JSON contains the build version, OS, CPU architecture and source line. The app never uploads this report. Forced termination and power loss do not generate panic reports.

## Share editor settings

Choose **Project → Export editor preset** and save a new JSON file. Press **Ctrl+K**, choose **New from editor preset**, open the JSON and choose a fresh .vcloth filename.

The preset includes the author, default gender, build and import rules, tattoo outputs, texture quality, antialiasing, GPU budget and PNG size and transparency. Preview settings apply to the new tab for this session. The file excludes garments, paths, project notes, collection names and MCP credentials. Review the author before sharing.

## Quick preview

Choose **Quick preview** on the home screen or drop a YDD model there. Include one or more YTD files to try textures, or open YTD files alone to inspect dictionary entries. You can also launch the EXE with a single YDD or YTD path.

You can switch variations or leave Quick preview while a camera redraw is pending. A late redraw from the previous view is ignored. If a new file fails to open, the existing preview stays available.

Open a YDD alone to find missing maps automatically. For `shirt.ydd`, Quick preview keeps embedded maps, then checks `shirt+hi.ytd` and `shirt.ytd` in that order. Other YTDs in the same folder can supply a map only when its name is unique. Folders with more than 256 YTDs skip this wider search. Select a dictionary explicitly to preview a particular variation. Automatic matches are preview-only.

Drag a model to rotate it or a standalone texture to pan. Right-drag to pan either view. Scroll to zoom, **F** to fit the current angle and **R** to reset. Press **B** to change the background.

Middle-click a visible model surface to inspect its mesh, shader, triangle and UV coordinates. **H** hides or shows that mesh, **S** isolates it and **A** restores all meshes. These controls only change the preview. Press **W** for model wireframe. Standalone textures use the original pixels and fall back to CPU rendering when they exceed the GPU budget or 8192 pixels on either side. Use **Left** and **Right** for texture entries, **Ctrl+O** to choose other files and **Esc** to return home. Quick preview is read-only. Use the preview keys without modifiers. For example, **W** toggles wireframe and **Ctrl+W** leaves the view unchanged. Drops into an open project still use the importer.

## First project

1. Choose **New clothing pack** on the welcome screen. To reuse the current author, default gender, build mode, category folders and ID preferences, choose **Project → New from settings**. This opens an empty tab with fresh project details, collection names and load order. MCP `create_project` takes a new `destination` folder, optional `template` project and optional `title`, `author`, `gender`, `addon`, `category_folders`, `keep_ids_on_remove` and `fill_reserved_ids` overrides. Use a short filename such as `city_uniforms.vcloth`. The stem becomes the export name.
2. Choose **Add-on** to add clothing, **Stable IDs** to reserve removed slots and reuse them on import, or **Replacement** to use IDs in filenames. Select **Male** or **Female** for files without a gender prefix. Import a folder or select loose files together. After importing, use **Import settings** to change this default or choose more files. Place a model such as `jbib_000_u.ydd` and its textures such as `jbib_diff_000_a_uni.ytd` in the same folder. A freemode prefix before ^ overrides the fallback.
3. Save to copy assets beside the project. Keep the .vcloth file and .assets folder together. If they move apart, open the project and select its original .assets folder when prompted. Save to copy recovered files beside the project. A loose folder works for unique filenames. Keep numbered revision folders intact when multiple files share a name. The .bak file preserves the previous distinct save. Keep the adjacent .history folder and managed assets with the project for four more restore points. Linked files still depend on their source locations. Every 45 seconds the editor queues pending project snapshots for background writes to .draft. Each tab tracks its own revision. Edits made during a write remain pending. Failed writes retry on the next cycle. If another instance changes the draft, use **Save snapshot** to preserve your own version. Apply texture or material changes before leaving the editor.
4. Review **Issues**. Click a finding to select the affected item. Resolve errors before building. Duplicate detection compares file bytes. Nothing merges automatically.
5. Choose **Build pack** and select a parent folder. Open **INSTALL.md** in the output for the exact folder layout and [FiveM server commands](https://docs.fivem.net/docs/server-manual/server-commands/). Paired exports include a guide at the root and inside each edition.

**Update resource** checks the existing folder for external edits and stages the new version. Unchanged streamed models, textures and physics files can share storage with earlier exports via hard links. Unsupported volumes fall back to copies. Keep the managed output and `.vcloth-history` untouched. Editing a hard-linked file in place can change multiple versions and invalidate rollback. The original project assets stay independent. Use **Roll back export** for the previous managed version. Existing output directories are protected. Earlier and Later change add-on order. Replacement mode uses original indices until you choose **Source and export IDs → Renumber all by gender and slot**. You can also find Renumber with **Ctrl+K**.

## Package an artwork project

Use **Project ZIP** to share editable artwork and **Resource ZIP** to package FiveM files. Both work without clothing models. In F1, choose **Export project ZIP** or **Export FiveM ZIP**.

## Build a single design

Choose **Build** beside a saved tattoo, badge or makeup entry. In F1, use **Build saved tattoo or badge** or **Build selected makeup**. Choose a new FiveM resource folder. The build uses the saved design, so apply any placement changes first. For paired output, enable **Legacy + Enhanced** and supply the matching Enhanced assets. Split collections retain your tattoo shop and dump settings. The export leaves the project and its full rebuild destination unchanged.

## Build marked garments

Mark garments, open **Project → Build → Build marked** or search Ctrl+K for **Build marked garments**. Choose a new resource folder and check the linked garment count before confirming. The build includes every garment connected through alternate switches in either direction, keeps project order and excludes tattoos. Selecting a hair-hiding mask or one of its linked hairstyles includes the connected masks and hair models with alternates for that gender. This also applies to marked ZIPs. Add-on drawable numbers can change when you build a subset. Replacement IDs are retained. Partial builds stay separate from managed full-project updates.

Use **Import ZIP / RPF** on the welcome screen to create one project from several clothing ZIPs or RPFs. In an open project, select several archives or drop them together to add their garments in one batch. Use the clothing file picker to add a single clothing ZIP to the current project. Opening one ZIP through the archive command still creates a separate project. Open saved project ZIPs individually.

The scanner searches subfolders for YDD models, YTD textures and YLD physics, including files in nested unencrypted RPF7 archives. Keep matching files together in the same folder. Freemode filename prefixes take priority over folder names such as `Male`, `Female`, `M` and `F`. The project gender applies when no gender is identifiable. Each archive has its own extraction directory, so identical paths in separate ZIPs stay distinct. Save the project to keep the extracted assets.

For a single ZIP, the importer also supports makeup. Makeup replacements named mp_fm_faov_* can be YTD, PNG or DDS files. Include one file per slot, alone or with clothing. The importer converts PNG and DDS artwork to editable YTD files. One enclosing ZIP containing only the inner ZIP is supported. MCP `import_project_zip` accepts `gender` for the same purpose. Choose **Merge projects into a new copy** to add a loose clothing ZIP to an existing project.

For an editable archive, choose **Project → Share → Package marked**. The app asks before including linked items. Both full and marked project ZIPs automatically include matching YDD, YTD, YLD, YDR and YTYP files from the project's adjacent `Enhanced/stream` folder. Missing counterparts stay missing. MCP `export_project_zip` reports the number included as `enhanced_assets`. Use this version or newer to open an editable ZIP containing Enhanced files. For a FiveM resource, choose **Project → Build → Export marked ZIP** and use a new ZIP filename. Its stem becomes the resource name. The confirmation shows how many linked garments will be included.

Use MCP `list_switches` with a project and optional offset and limit to inspect explicit clothing switches. In `edit_project`, set `item` to the target garment and pass `"conditional_switch":{"source":1,"alternate":2}` to select the second alternate when garment 1 is worn. Garment indices start at zero. Set alternate to zero to clear that pair. Use `"detach_alternate":0` to remove the first alternate without deleting its source. Removal runs before other alternate edits and updates both switches and first-person references. Switches use garment indices before `move_to`.

MCP `check_project`, `preview_build`, `preview_file`, `build_project`, `export_project_zip` and `export_resource_zip` accept the same optional `items` list of unique zero-based indices. With a selection, `included_items` returns the original project indices in build order, including linked garments. Finding indices refer to the original project. Omit `items` for the full project.

## Reuse a managed export

For clothing projects, open **Project → Exports**. Use **Next profile** to select a previous export. The panel shows the destination, mode, editions and inspector setting. **Build copy elsewhere** builds the current project in a new parent folder using that resource's name, inspector setting and Enhanced source. Match the project's add-on or replacement mode to the profile first. The destination must be new and outside the original resource.

Each copy has its own update history. **Update resource** changes the selected folder. **Roll back export** restores its previous build. **Redo export** brings back the newer build, even after reopening the project. Both commands are available in **Project → Exports** and **Ctrl+K** when a version is available. Check the destination before confirming. Each step verifies the current resource and the saved version before swapping them. Publishing a changed update after rolling back clears the redo list for that destination. Older folders remain on disk in `.vcloth-history`.

For projects with only artwork, press **Ctrl+K** or **F1** and search for **Build copy elsewhere**, **Update managed resource** or **Next export profile**. These commands also work with clothing. The last command appears when the project has multiple saved profiles.

## Package Legacy and Enhanced together

In **Project → Build**, switch **Legacy only** to **Legacy + Enhanced**. Choose **Export resource ZIP** or **Export marked ZIP**, then select a folder with matching Enhanced assets. Each referenced asset needs one unique matching filename. The app copies supplied counterparts and does no edition conversion. Tattoo templates require Legacy only.

For paired tattoos and badges, supply an Enhanced YTD matching each generated Legacy dictionary filename. Use the exact streamed filename from a Legacy build, including generated names for duplicate presets. Keep the internal texture names consistent across editions. Studio shares the placement and shop metadata and copies Enhanced files unchanged. Update those files separately after editing the PNG artwork.

The ZIP contains `Legacy/<resource>/` and `Enhanced/<resource>/`. Install the folder for your edition. To edit both together, open the paired ZIP directly with **Import ZIP**. The importer opens Legacy for editing and keeps matching YDD, YTD, YLD, YDR and YTYP files under `Enhanced` beside the new project. Choose that folder for your next paired build. Changes to Legacy assets do not update their Enhanced counterparts automatically. MCP `import_project_zip` returns `enhanced_folder` for a paired import. **Merge projects** copies matching counterparts from paired ZIPs and adjacent `Enhanced/stream` folders into the combined project. Missing counterparts appear in Checks. Conflicting files with the same name stop the merge. When files are copied, MCP `merge_projects` returns `enhanced_folder` and `enhanced_complete`. Completeness describes filename coverage only. To automate paired FiveM builds, pass `enhanced_folder` to `preview_build`, `preview_file`, `build_project` or `export_resource_zip`. File previews use edition-prefixed paths such as `Enhanced/wardrobe/fxmanifest.lua`.

## Merge projects

When importing a folder or ZIP containing clothing and a separate tattoo resource, Studio recovers the tattoo settings and placement dump from the resource that owns the artwork. Merged resources keep each listed tattoo in its original shop formats. The project shows the combined selection. Turning a format off disables it for the project. Turning it back on restores each design’s selection. In the tattoo editor, select a listed design and use **This design** to choose among enabled **Project files**. **Follow project** includes future formats as well. Press **Update** for an existing design or **Add to project** for a new one. MCP `edit_tattoo` takes `companion_formats` (for example, `["esx"]` or `[]` for none) or `inherit_formats: true` to follow the project. These choices leave native shop registration unchanged. Placement dumps apply to all collections when enabled. Review these before rebuilding. Importing more artwork into a desktop project that already contains designs keeps the project's current choices.

To keep working from original files, save the project above your source folders and choose **Ctrl+K → Toggle linked assets** before importing. Files beneath the project folder stay linked by relative path. Other files and existing managed revisions stay managed. Edits to originals can affect every linked project. Toggle off and save to copy the current files. Project ZIPs and snapshots include independent copies. Folder imports and FiveM porting skip nested `.vcloth.assets` folders to avoid duplicates. Select a revision folder directly to recover its files.

For MCP `import_project`, set `link_assets` to true and use a new `.vcloth` file in the source directory or its parent as `destination`. Generated assets still use managed storage. Leave the flag out to create a managed project in a new directory.

Open the first project. Press Ctrl+K and choose **Merge projects into a new copy**. Pick another `.vcloth`, a full or marked project ZIP, a FiveM clothing resource ZIP, a Durty v5 `.dctproj` or a grzy save JSON. Enter an unused folder name. For Durty and grzy saves, select the folder containing the linked assets when prompted. The app extracts the ZIP temporarily and copies the assets into the combined project. Review any FiveM import warnings in **Issues**. The combined project opens with its own assets, the first project's details and camera, and both sets of garments and tattoos. The second project's links stay within its own garments.

Use two add-on projects or two replacement projects. FiveM resource ZIPs, Durty and grzy saves import as add-ons. Add-on index collisions get new numbers. Replacement conflicts, duplicate tattoo names and conflicting placement meshes stop the merge before it writes the new project. For MCP, call `merge_projects` with `project`, `other` and a new `destination` directory. For Durty or grzy saves, also supply the asset `root`. Set `relocate` for moved grzy links or `allow_original_names` for verified Durty filename matches. Both default to false.

## Check footwear clearance

Select a reference garment, turn on **Floor grid** and choose **Pin floor under garment**. Switch to another aligned model or use **Preview +5 cm** in Outfit. The readout measures the lowest vertex of the selected rest mesh against that fixed plane in millimetres, assuming metre-scale assets. It excludes marked layers and animation. **Release floor** returns to automatic placement. Turning the grid off clears the reference.

**Save outfit** stores grid visibility, pinned height and missing-map highlighting. Loading an older outfit clears these inspection settings. The grid stays out of exported images and turntables.

Studio checks that a new outfit can be displayed before replacing the current view. If a mesh or skin fails to load, the previous outfit stays open. Desktop saves also check the staged preset before replacing an existing file.

Durty hat imports preserve signed hair compression, including fitted values saved with both hair switches off. Studio shows the positive magnitude and writes the negative value to YMT.

In **Garment**, adjust heel height or hat hair compression by 0.1 or 0.01. Ctrl+K also finds **Increase heel height**, **Decrease hair compression**, **Undo project edit** and **Redo project edit**. Save the project to retain the settings. Heel height ranges from −3.00 to +3.00 in steps of 0.01. Use a negative value to lower the character for floating shoes. The preview estimates 5 cm per unit and moves the whole outfit against a fixed floor. The selected shoes take priority, followed by the first marked pair for the same gender. **Preview +5 cm** adds a temporary lift. Only the signed heel value is exported. Actual in-game posture can vary with rigging.

For a mask or hat, choose **F1 → Try with hair**. This marks a matching hairstyle and enables outfit switches for preview. Masks require hair with an alternate. Use **Hide hair with mask** to export the switch or **Keep hair** to remove the default switch. Explicit links take priority. Hats use the saved compression.

To reuse a setting, mark garments of the same kind and select the reference item. Choose **F1 → Copy fit to marked** or search Ctrl+K. This copies heel height for shoes, hair compression for hats or hide-hair for masks, including an off setting. A mixed selection stops the edit. Undo restores the entire selection in one step.

## Editor

Open **Project details** from Ctrl+K to edit title, author, version and notes. Tab or Shift+Tab moves between fields. Ctrl+Enter applies changes, Esc cancels and Ctrl+S saves the project. Details travel with the project and full or marked project ZIPs. FiveM builds omit them.

Editable imports of a single FiveM resource or resource ZIP read static manifest `name`, `author`, `version` and `description` into these fields. Paired imports use the Legacy manifest. Conflicting values are skipped with a warning. Dynamic Lua is never executed. Direct resource ports preserve the original manifest.

If every clothing model uses a base freemode prefix such as `mp_f_freemode_01^jbib_042_u.ydd` or `mp_m_freemode_01_p^p_head_017.ydd`, the imported project opens in replacement mode and retains the original drawable numbers. Mixed packs open as add-ons with a warning. Separate the replacements before rebuilding to avoid renumbering them.

MCP `set_project_details` takes a `project` and a new `destination` directory. Supply any of `title`, `author`, `version` and `notes`. Omitted fields keep their values. An empty string clears a field.

- **Garment** lets you mark multiple models, flip their gender, add searchable tags or sort by source group. Sorting changes add-on order. Use the tag `high-heels` on feet or `hair-scale` on hats for creature metadata.
- **Outfit** layers marked items with the selected garment. Supply aligned body meshes in YDD or OBJ format. The viewer uses Legacy geometry and the selected dictionary entry and detail level. On models with compatible embedded rigs, show the skeleton and play a weighted pose. Pin a render to compare changes. Heel offset and hair compression are fit approximations. [Blender exchange](scripts/README.md) covers fitted meshes, poses and cloth frames.
- **Textures** supports PNG exchange, brush painting, undo, resolution reduction and comparison with the original. Memory figures include mipmaps. Optimised files retain their resource page allocations. Apply edits to a new YTD. For compatible Legacy version 165 YDDs, use the arrows under **Specular highlight** to choose one shader or **All shaders**. Light and Falloff adjust the preview. All shaders applies the same increment to each value, with a minimum of zero. Choose **Apply to new YDD** to keep edits before switching models. Lighting is approximate.
- **Issues** exports JSON findings and compares planned output with a selected server directory. The budget estimates cover naming and collection allocation. Runtime pools and game-specific limits remain unknown.
- **Project** provides optional paired builds, OpenIV replacement packages, [ped and overlay packaging](docs/custom-assets.md), and revision history. Paired builds require separate Enhanced files with matching names. The editor does not convert formats. The optional inspector is off by default.
- **Publish revision** writes a self-contained numbered snapshot to a dedicated local or shared directory. **Pull** loads its newest revision. If publishing reports a conflict, save local work before pulling. For paired projects, Pull opens an independent working folder with matching Enhanced files. For other projects, Undo restores your local work. **Open numbered revision** copies a selected folder such as `r2` into a new working directory outside shared history. MCP provides `list_project_revisions`, `publish_project_revision` with the expected latest number, and `checkout_project_revision` with an optional revision number. Use a share that supports file locks and atomic directory renames.

## Catalog, fitting and texture workflows

### Save and repair a project look

1. Open a saved project, choose a garment and its texture, then add any other layers you want to wear. Enable marked layers if you want them included.
2. Choose **Save look** and enter a new name. Keep the suggested folder. For `uniform.vcloth`, the file goes in `uniform.vcloth.outfits` beside the project. Move that folder with the project. Use **Load outfit** for a portable `.voutfit` stored elsewhere.
3. Choose **Open look** to wear it again. If some garments are missing or reserved, choose **Yes** to wear what remains without editing the saved look. Choose **No** to review replacements. If everything is missing, Studio goes straight to repair.
4. To repair a gap, select a replacement of the same gender and slot, choose its texture and reopen the look. Confirm the replacement when prompted. Replacing the active item resets its alternate, texture entry and detail level.
5. To drop a missing item permanently, choose **Remove gap**, pick the look and confirm the item. Studio keeps at least one garment in every look. Removing the active item promotes a remaining garment.

A repair changes the saved look only. To replace an entire look, choose **Save look**, select its existing filename and confirm **Replace saved look?** Studio checks the new outfit and camera before replacing the file. Use a new name to keep both versions.

If a saved texture moves and several copies match in the original garment, use **Open look or repair missing garments** to choose the variation. Studio leaves the choice unresolved even if another collection has a single matching copy.

Use **Rename saved look** or **Delete saved look** from Ctrl+K. Rename requires a different, unused name; deletion asks for confirmation and leaves garments and project files intact.

Project edits and saved look changes share a chronological undo/redo history, limited to 40 entries per tab for the session. A new edit clears redo. If a look changes on disk or a rename destination is occupied, the operation or undo/redo reports a conflict instead of overwriting it; resolve the conflict before retrying.

Desktop **Save As** and project snapshots copy named looks alongside the new project, including looks that still need repair. Choose a fresh name without an existing outfit folder, backup or history. A UV-repacked copy can require repairing looks that reference changed model or texture bytes.

Full editable project ZIPs include named looks and their embedded body assets. Marked-only project ZIPs and game resource exports omit them. MCP snapshots and staged project revisions copy the current outfit library. Restoring an older garment backup can require repairing a current look.

### Restore ped defaults

Load numbered body meshes such as `hair_003_u.ydd` and their textures. Show one variant, choose its texture and click **Set slot default**. Use **Clear slot default** to forget just that slot for the mesh’s gender. Unlabelled meshes use the active garment’s gender. Clearing a default leaves the outfit unchanged.

**Restore ped defaults** applies available choices for the active gender and keeps slots occupied by project garments. If a saved mesh or texture is unavailable or ambiguous, Studio names the affected slot and keeps its current choice.

Use **Save visible defaults** to replace the active gender’s saved slots with the visible numbered meshes and their selected textures. Show one mesh per slot first. **Clear defaults** removes that gender’s saved choices and leaves the current outfit alone. Both commands ask for confirmation.

Defaults live in `%LOCALAPPDATA%\vClothTool\ped-defaults.json`. Load the meshes and dictionaries before restoring. Studio checks loaded paths first. If a saved path has moved, it can recognize a unique byte-for-byte match among the loaded candidates. Ambiguous matches stay unresolved.

### Repack unused UV space

Select a filled garment in a saved Legacy-only project. Press **Ctrl+K**, choose **Repack UVs in a project copy** and give the copy a new `.vcloth` filename. Studio opens the copy and leaves the original untouched.

Studio checks all LODs and alternate models together. It moves separate UV islands when their padded rectangles fit in a smaller area than removing empty rows and columns alone. Islands keep their orientation. Overlapping rectangles stay together. If padding touches a texture edge, Studio only removes empty rows and columns. It remaps embedded textures and YTD variations at their existing pixel dimensions. For a smaller copy, choose **Repack UVs + Auto DXT in a project copy** instead. Set **Maximum size for optimized copies** in Textures to 512, 1024 or 2048 pixels. The default is 1024. Check each variation and LOD for visible seams before publishing.

This operation requires a supported Legacy YDD v165 mesh with one static UV channel inside the unit square. It rejects paired Enhanced projects, tiled or animated UVs and layouts without enough unused space after padding. It does not rearrange individual UV islands.

### Check a folder before importing

Press **Ctrl+K** and search for **Toggle duplicate model review** to check folder imports and dropped clothing automatically. Matching models open for review before anything is added. Durty v5 imports inherit the confirmation preference when present.

During review, press **K** to keep matches, **S** to skip matches, **M** to preview a texture merge, **Enter** to import or **Esc** to cancel.

Open **Import settings → Review folder** or press **Ctrl+K** and search for **Review folder**. Press **Ctrl+F** or **F3**, type a library search and press **Enter**. Holding Enter applies the filter once. Release it and press Enter again when you are ready to import. **Esc** backs out of typing or clears the filter. Use **↑** and **↓** to move through visible models and **Space** to toggle a row. **G** includes visible models and **X** clears them. **K** keeps visible matches and **S** skips them. Hidden selections and artwork stay unchanged. Import includes all selected models, even those hidden by the filter. Linked models must be kept or skipped together. Matching models can have different textures. **Import selected** adds separate garments. **Preview merge** (**M**) shows how compatible matches would combine with the project or an earlier model in the folder. Use **Previous** or **Next** to check every page. **Back** returns to the selection. Choose **Import** to confirm all pages. The merge keeps existing variation order and compares file contents and per-texture settings. A match that would exceed 26 textures or has conflicting settings stays separate. **Esc** cancels the review. One undo reverses the import.

Drop a .vcloth file onto the window to open it. Drop folders or loose YDD, YTD and YLD files into an open project to import them together. The library only renders visible rows. Filter with Ctrl+F, press Enter to select the first match, and use the arrow keys to navigate matches.

### Preserve existing garment assignments

In **Issues**, select a texture warning to open the affected variation. Review warnings flag dimensions above the selected limit (default 1024 px), non-power-of-two dimensions and missing mipmaps. These warnings alone allow builds.

Under **Issues → Texture warning limits**, toggle **YTD tips** for external dictionaries or **Embedded tips** for maps inside models. The report refreshes in the background. Both start enabled. Turning off tips keeps missing files and decoding problems visible and leaves export sizes unchanged. Per-garment hiding still applies. MCP `set_project_details` accepts `mute_ytd_advice` and `mute_embedded_advice` as independent booleans.

**Issues → Texture warning limits** sets separate diffuse, normal and specular thresholds for this project. Save to retain them. Choose **Auto** to follow the optimisation size, initially 1024 px. The Issues panel updates automatically. The thresholds alone leave export sizes unchanged. Studio uses shader bindings for embedded maps and recognises YTD names such as `cloth_normal`, `cloth_bump` and `cloth_spec`. Unrecognised entries use the diffuse threshold.

Choose **Resize** beside a warning to preview all oversized maps on that garment. Each map uses its own threshold. Accept the list to link the resized copies automatically. Undo restores the original links. Manual optimisation still uses the single size set in Textures.

Choose **Apply to export** or **Apply to marked** to copy the current three limits onto garments for Legacy builds. Apply again after changing the warning thresholds to update those garments. **Clear limits** removes the copied limits. MCP `set_texture_encoding` accepts `apply_map_limits` with `true` to apply or `false` to clear. Explicit dimensions and size overrides take priority.

For a whole pack, choose **Mark over limits** in the same panel or search for **Mark garments over map limits** in Ctrl+K. Studio checks source dimensions in YTD dictionaries, base models and alternates. It skips reserved garments and reports unreadable rows. A successful match replaces the marks. If nothing matches, existing marks stay selected. Review the selection before choosing **Apply to marked**.

Studio halves oversized maps until they fit. Shared embedded maps use the smallest limit among their shader roles. Unbound embedded textures and supplied Enhanced files stay unchanged by this option. Checks still report the original source sizes.

MCP `check_project` uses the saved limits. Use `set_project_details` to change them in a managed copy. Set `texture_limit` to 512, 1024 or 2048, or use `null` to reset it. The `map_limits` array lists diffuse, normal and specular in that order. Each entry accepts 512, 1024, 2048, 4096 or `null` for Auto. For example, `[null, 512, 2048]` keeps diffuse on Auto. Omit either field to keep its saved value.

**Issues → Select blocked garments** shows garments with blocking findings across every page. Project-wide issues and warnings stay in **Issues**. **Batch → Mark over 26 textures** finds garments with too many variations without scanning file contents. Both actions replace marks when matches exist and open the marked view. If no garments match, existing marks stay unchanged.

FiveM add-on export automatically splits garments with more than 26 textures in the output only. Replacement projects must stay within 26. To edit the extra drawables in your project, choose **Batch → Split above 26 textures** on the current or marked garments. Press Escape to cancel before the changes are applied. The first 26 stay on the original drawable. Remaining textures move to additional drawables at the end of the project. Check exported indices after splitting. The importer accepts `aa` and `ab` after `z` as staging labels. Each exported drawable uses only a–z. Conditional switches follow all split drawables and preserve the chosen alternate. The MCP equivalent is `bulk_edit_project` with `split_overflow` set to true.

Open **Tools → Project panel**. Choose **Build** for FiveM and other export formats, **Project** for archives and shared revisions, or **Tools** for imports, catalogues and overlays. After a successful resource build or ZIP export, use **Show in Explorer** or **Copy path** beside the last export. This shortcut belongs to the current open project.

**Garment** shows the original slot and number under Source. Export shows the planned FiveM collection and zero-based drawable and texture IDs. Variation button 1 corresponds to texture ID 0. Reordering and splitting can change the planned IDs.

Choose **F1 → Side by side** to pin the current render on the left. Rotate or switch garments on the right. **Pin render** replaces the reference. While **Loading preview** appears, the last garment stays visible. Wait for the new garment before pinning, painting or inspecting a mesh. Esc returns to one live view and keeps the reference until **Clear pinned render** or a project change.

Use **F1 → Pin texture** on a YTD entry. Select another variation or garment, then choose **F1 → Compare textures**. The pinned entry appears on the left. Equal-size images also have a **Difference** view. It counts changes to color and transparency at full resolution and highlights changed areas in white or gray. Esc returns to the garment. The pin references a file and entry, so comparison reads the current saved pixels.

Drop YTD, PNG, JPEG or supported DDS files onto an open garment, or use **Textures → Add texture** to choose them together. Including a model in the drop starts clothing import instead. Drag a numbered variation onto another number to reorder it. The selected texture follows the move, including any first-person effect. Images must match the selected YTD entry’s dimensions. With no attached dictionary, the first selected YTD supplies the template. If you only select images and the model has one identifiable missing clothing diffuse, the app creates a Legacy BC3 YTD per image using the shader name. Use power-of-two dimensions from 4 to 4096. Ambiguous models prompt for a template. MCP edit_project accepts the same image formats in attach_texture and requires a single entry for existing dictionaries. Save the project to keep the converted dictionaries. One undo removes the batch. Add-on projects can hold 28 or more variations for editing. To split the project manually, run **Issues → Split all over 26** to split every oversized garment in the add-on project. This preserves marks and appends extra drawables in garment order. Ctrl+Z undoes the whole split. For a smaller selection, use **Batch → Split above 26 textures** on the marked garments or the current item.

In **Textures**, each numbered texture tile shows the base garment wearing that variation. Hover for a larger preview and filename. Click a tile to load it in the viewport. Space steps forward and Shift+Space steps back. Previewing a texture preserves export order.

Open **Garment → Advanced model and export IDs → Model files and physics** to replace a base YDD, attach physics or remove a model. Use **Textures → Texture options → Replace texture** to replace a whole YTD or supply a matching PNG, JPEG or DDS image. For a multi-entry dictionary, select the target in **Textures** first. MCP `edit_project` accepts `replace_texture` with a zero-based variation `index`, image `path` and zero-based dictionary `entry`. Omit `entry` for whole YTDs. Replacing a file keeps the garment's position and variation count. **Add alternate YDD** adds a numbered model. Cycle alternates in **Outfit** and return to **Garment** to replace the displayed alternate. The link to its trigger stays intact. A YLD must contain a readable resource, but the editor cannot determine whether its cloth simulation fits the model.

Open **Source and export IDs** for the selected variation’s collection, drawable and texture numbers after automatic splitting. F1 finds both sections by name.

**Move earlier** and **Move later** reorder textures and move their first-person effects with them. Saved outfits that reference the old texture numbers may need updates. **Remove model** shows how many remaining garments would change collection page or drawable ID, examples of the changes and affected conditional switches. Cancel to keep all assignments. Ctrl+Z undoes an accepted change.

Choose **Garment → Change category** and select a clothing or prop name. Each name shows its GTA code. For a batch, mark garments and turn on **Apply to marked** before choosing the category. Undo reverses the batch in one step. Unmark reserved drawables first. MCP accepts the same GTA code as `slot` in `bulk_edit_project`. This updates the export slot and every variation’s shop category while preserving prices, stores and restrictions. Rigging stays unchanged. Converting a prop to clothing stops if it would lose forced or variant prop links. To consolidate assets, mark the duplicates and select the one whose index should survive. **Merge marked duplicates** checks the model, assignment, suffix, physics and alternates before prompting. It appends distinct texture data and tags, keeps the active entry and removes the other marked entries from the project. Undo restores them. Original files remain on disk.

In **Outfit → Layers**, mark garments to preview them together. Select a marked garment to edit it, or unmark it to remove it from the layered selection. Use **View** for camera, lighting and mesh inspection, **Motion** for clips and skeletons, and **Rules** for alternates and first-person effects.

For one 256 × 256 PNG per garment, use **F1 → Export thumbnails** and name a new folder. Marks limit the export to those garments. With no marks, all garments are included. The first filled texture uses your camera, lighting and background. Esc cancels before publication.

Use **F1 → Toggle alternate thumbnails** to include every alternate alongside the base model in either thumbnail export for this tab. MCP clients can set `include_alternates` to true in `export_thumbnails`. The first alternate adds `_alt1` to the filename and has `"alternate": 0` in the variation index. Base records omit that field. Alternates share their base garment’s drawable and texture IDs.

Choose **F1 → Export variation thumbnails** and give the new folder a name. The app exports one 512×512 PNG per variation of each marked garment, or the whole project if nothing is marked. A model without a YTD gets one thumbnail. The current camera, lighting and background apply. The accompanying `thumbnails.jsonl` lists each image, its source filenames, translations and export IDs. For oversized add-on garments, `variation` keeps the original zero-based position and `texture_id` restarts at zero for each exported drawable. Esc cancels before publication.

Choose **Camera and lighting → Export turntable GIF** or search **turntable GIF** in F1. Frame the outfit first, then choose a new filename. The camera rotates around the current pose in a three-second loop at 20 frames per second. GIF uses 512×512 pixels and supports fully transparent or fully opaque pixels. Choose a solid background for smoother edges. Existing GIFs stay untouched.

For a saved outfit, call MCP `export_outfit_turntable` with `project`, `outfit` (a .voutfit file), and `destination` (a new .gif path). Set `transparent` to true for a cutout. The 512 × 512 loop starts at the saved camera angle and uses the saved appearance and visible layers for all 60 frames.

For a single saved garment, MCP `export_turntable` takes `project`, zero-based `item` and a new `destination` GIF path. Optional settings include zero-based `variation`, `transparent`, `yaw` and `pitch` in radians, and `zoom`.

Choose **Camera and lighting → Save four views PNG** or search **four views** with F1. The 2×2 sheet starts with your current view and rotates 90° per panel from left to right. It uses the current zoom, pan, pitch, background and output size.

**Save PNG**, **Save four views PNG** and **Export turntable GIF** capture the garment and camera when you start the export. You can switch garments or keep editing while the file saves. The status bar shows GIF frame progress. Choose **Cancel GIF** or press **Esc** in the viewer to stop before the file is published. Finish or cancel the current export before starting another image export. If you try to close Studio with unsaved changes during export, Studio waits until the export finishes or is cancelled before asking about those edits. A clean window stays open.

In **Outfit → Layers**, choose **Add folder** or search F1 for **Add body folder**. Select a folder of numbered YDD components and matching YTD variations. Studio scans subfolders, skips models marked for the other gender and keeps existing mesh selections. Choose **Add body meshes** for individual YDD or OBJ files. Numbered components such as `uppr_000_u.ydd` and `uppr_001_u.ydd` share one card. **Previous** and **Next** switch the visible variant. Male and female freemode prefixes form separate groups. **All meshes** gives individual visibility and removal controls. Meshes without a recognized component name stay independent. Choose **Add textures** on a body mesh and select YTD, PNG, JPEG or DDS variations. Use the arrows to cycle them. **Replace** changes the set and **Clear** restores the mesh’s original appearance. These preview choices travel with the outfit, including textures on hidden meshes. They do not change the exported clothing pack.

Use **Scan server folder** to check a local resources folder for conflicting stream files before exporting. The scan includes inactive resources.

MCP can create and render outfits without opening a window. See [save_outfit and preview_outfit](docs/mcp.md) for the project, preset, image size and transparency options.

In **Outfit**, choose **Hide** on a marked garment to remove it from the preview while keeping its texture choice and batch selection. Fitting prefers a visible marked hairstyle over a hidden one. Hidden garments no longer trigger clothing switches, compress hair or set heel height. Choose **Show**, select that garment, or use **F1 → Show hidden outfit garments** to restore visibility. Outfit presets remember hidden layers.

Use the texture arrows on a marked garment to change its variation without leaving the active garment. **Save outfit** stores mesh names, hidden variants, garment texture choices, preview rules, lighting, shading, surface maps, skeleton visibility and active-only display. HDR presets include a lighting sample up to 256 × 128 pixels. The original panorama path is omitted. Use F1 and search for **Save outfit** or **Load outfit**. Renamed models can reopen at the same collection and slot when their contents match. Presets also remember which variation was selected when several use the same file. Older presets reopen with their original numbered archive names.

In the viewport, drag the mesh to orbit, right-drag to pan, middle-click a surface to inspect it and scroll to zoom. In **View tools → Camera and lighting**, choose **Only selected garment** to hide other garments and body meshes while painting or inspecting. **Restore outfit** brings them back with the same framing, marks and texture choices. Both actions are available through Ctrl+K. Choose **Show floor** beside **Auto rotate** in **View tools** to judge orientation. The grid follows the camera and stays out of exports. F10 hides or restores the side panels. F11 toggles fullscreen. Choose **View 1**, **View 2** or **View 3** in **Camera and lighting** or search for **Camera view** with Ctrl+K. Selecting a saved slot recalls its angle, zoom and pan. An empty slot keeps your current framing. Choose **Save camera** to store or replace the selected view, then save the project. **Recall** returns to that slot after you move the camera. Projects open on View 1. Outfit archives also preserve pan. Switch between 1600 × 1600 and 3840 × 2160 PNG output, and between transparent and opaque backgrounds, before saving. The wide export extends the horizontal view around the same vertical framing. Use **Outfit → Layers → Export file** to write a .voutfit archive. Under **Outfit → Layers**, use **Add body meshes** to add YDD or OBJ files. Hide, show or remove each mesh independently. Presets include hidden meshes and remember their visibility. Garments and texture variations are matched to the open project by filename and SHA-256. Use **Import file** after reopening or reordering a project. Unresolvable or ambiguous matches stop loading. The mesh statistics and 2048 × 2048 transparent UV template describe the active garment only. UVs outside the first tile can be intentional.

In **Textures**, select a preset or choose **Hex**, type or paste a color such as #35A1BF and press Enter. **Pick** samples the selected texture on the garment without lighting or shadows. Press Escape to cancel. Choose **Paint on model** and drag across the garment. Each drag is one undoable stroke. Select a layer to rename, hide, reorder or delete it. Paint and PNG layers support opacity. Ctrl+Z and Ctrl+Y use the texture history while editing. Apply writes a flattened copy of the YTD or embedded YDD. Save your layers before applying if you want to edit them later.

Choose **Restore brush** and drag to bring back the original texture’s color and transparency in just that area. Each drag adds a **Restore original** layer. Lower its opacity for a partial correction, or hide it to see the paint underneath. **Paint on model** switches back to the color brush.

### Save editable texture layers

Use **Undo layer** and **Redo layer** to step through texture edits. The buttons stay in place and dim when unavailable. **Show original** pauses painting. Choose **Return to edits** and select a brush to resume.

While the texture editor is active, **Ctrl+S** opens **Save layers**. Choose an unused `.vclayers` filename. Outside texture editing, Ctrl+S saves the project as usual. The layer file is separate from the project. Keep the original dictionary or model alongside it.

Restore layers sample the base texture you open the stack on. Use the same base for an exact match. Earlier builds cannot open stacks containing restore layers.

Open the original texture entry and choose **Load layers** to restore strokes, replacement pixels, resolution changes, ordering, names, visibility and opacity. The base dimensions and pixel hash must match. Loading replaces the current layers in one undoable step. The file omits external paths and undo history. Limits are 256 MiB, 4096 layers and 1,048,576 brush samples.

### Work in an external image editor

1. Choose **Export and link PNG** to create a new PNG from the visible result. It becomes a replacement layer above the existing stack. Hide this layer to see changes underneath. Use **Link image** for an existing PNG, JPEG or supported 2D DDS matching the current texture size. JPEG has no alpha channel. JPEG and DDS links support up to 4096 pixels per side.
2. Select a linked layer, click **Open in editor…** and choose a trusted image editor executable. It receives the linked image path as its only argument. Choose an editor that supports the file format.
3. Save the image at its original size and choose **Reload linked images**. The app checks every linked file before updating the stack. If any file is missing or invalid, all layers stay unchanged. One undo reverses the refresh.

Enable **Auto reload** to check linked files in the background about once a second. The app pauses checks during painting and original-image comparison. A file that is missing or still being written will be checked again. Undo, redo, loading a stack or removing the last link turns monitoring off. Re-enable it when ready. On supported Windows drives, Auto reload detects changes even when the editor preserves file size and modification time. On other drives, use **Reload linked images** for these edits. Only use **Open in editor…** with an executable you trust.

## Existing resources and projects

### Durty Cloth Tool

Drop a Durty save onto the window or choose **Open project**. You can also search **Durty** with Ctrl+K. Select a version 5 `.dctproj`, then the folder containing the linked models and textures. Confirm the import and give the managed copy a new folder name. Your source project stays untouched.

Durty import compares linked base models and textures with the checksums in the save. Direct imports check the bytes as the managed copy is written. If files differ, review the prompt before the new folder is published. Merges verify the incoming files before combining projects. Relinking ambiguous or missing files can require additional reads. Search `durty-changed` for mismatches and open **Source and export IDs** to see which original positions differed. This records the import result and does not monitor later edits. MCP `import_durty_project` accepts `reject_changed: true` to stop before publication on mismatches. Files without recorded checksums count as unverified.

After a new Durty import, search by original model or texture filename, or enter `durty` to find garments with import history. **Source and export IDs** shows the original names and positions. The project stores these under `durty_origin` and catalog.json includes `durtyOrigin`. This history stays with the garment after renumbering, reordering or splitting.

When Durty texture positions have gaps, the editable list follows the source order. Each texture keeps its own filename label and unnamed variations stay blank. Reserved garments retain their names and any available creator and filename history. Choosing to reserve locked garments uses only descriptive metadata and a blank generated from an unlocked model of the same gender and category.

**Resolve source IDs** in F1 works on the selected add-on garment’s gender, category and collection with source IDs 0–127. It keeps the first occurrence of each ID, assigns repeats to the nearest free ID (higher wins ties) and sorts that group by source ID. Review the confirmation because export order may change. **Fill missing IDs** is a separate step for remaining gaps. MCP `reserve_slots` accepts `resolve_ids_from` with a zero-based garment row.

Importing a FiveM add-on resource restores matching clothing and tattoo information files. Clothing names are recovered when the complete file matches preset 75 and the resource IDs. Tattoo placement from shop XML takes priority. A mismatched file raises a warning and leaves that file’s metadata out of the project.

When importing a loose Durty project, put the latest matching `tattoos_dump.json` in the selected asset folder to restore unknown facing and update group codes. For a ZIP, place one dump beside the .dctproj or inside its data subfolder. Both ZIP import routes enforce a 32 MiB dump limit and reject competing copies. The dump must match either the selected presets or the full source collection of supported, unlocked overlays. The importer checks names, hashes, genders, types and zones for every listed preset, including unselected rows. Only selected artwork is imported. Confirmed project codes take priority. Review placement before publishing because an older export can have the same identities.

Use **F1 → Toggle Durty tattoos dump** to include `tattoos_dump.json` with FiveM tattoos and badges. MCP accepts `tattoos_dump` for project setup, previews and builds. With multiple collections, Studio writes one `tattoos_dump_<collection>.json` per collection. Durty imports retain the collection, original preset spelling for the dump and the saved information-file preference. Review warnings for unmapped facing and update group values, which use zone defaults. Shop listings stay opt-in.

Use **F1 → Toggle Durty clothes dump** to include `clothes_dump.json` with a FiveM add-on. MCP accepts `clothes_dump: true` on setup, preview and build. The global IDs assume Durty v5 preset 75 and no other custom packs. Use collection-relative IDs if load order differs. Studio restores this option automatically for matching Durty projects. For other presets the importer leaves it off and warns you. Durty imports now include the male and female collection prefixes when the save explicitly enables them.

In the FiveM build panel, **Collection** sets the shared clothing collection and **Female** overrides it for female garments. Enter saves the value. Clear the shared value to use the resource name or clear the female value to use the shared collection. Durty imports preserve both names. FiveM folder and ZIP imports preserve multiple collections per gender when every streamed model prefix matches a YMT in the stream root. Each collection numbers its own drawables. In Item, choose **Collection** or **Set marked**, type a name and press Enter. Clear the field to restore project defaults. Esc cancels. Search `collection:winter` for explicitly assigned items or `collection:` for those using defaults. MCP `edit_project` and `bulk_edit_project` accept `collection` with an empty string restoring the default. Review warnings for incomplete resources. Managed FiveM folder and ZIP imports reserve missing letters before the last available Legacy YTD when variation letters are unambiguous and in the range a–z, aa, ab. The placeholders retain template data with blank pixels. Loose files keep their existing ordering. For 28-color add-on drafts, edit and reserve AA and AB as usual, then use **Batch → Split above 26 textures** before export. The last two colors become A and B on the next drawable. For a drawable gap in a Legacy add-on, select a template in the affected category and choose **Fill missing IDs** or **F1 → Fill missing drawable IDs**. It inserts invisible copies retaining model data within that gender, collection and category. Source IDs must be increasing and below 128. Repair stops if another category would move. MCP `reserve_slots` accepts `fill_missing_from` with the zero-based template row as a separate edit. FiveM MCP previews and builds accept `collection_name` and `female_collection_name` overrides. Catalogs and conflict checks use the saved names.

Use **Other tools → Category folders** or **F1 → Toggle FiveM category folders** to group models, textures, alternates and physics under folders such as `stream/jbib`. Durty v5 imports preserve this preference. Other projects default to a flat stream folder. MCP `preview_build`, `preview_file` and `build_project` accept a Boolean `category_folders` override for FiveM.

The importer looks for Durty asset IDs first, then original filenames in the chosen folder and its subfolders. If neither name exists, the importer searches the selected folder for a unique checksum match of the same file type. This can take longer for large folders. The import preview reports recovered files. MCP callers must enable `allow_original_names` for fallback searches and can read `migration.checksum_matches` from the import result. If several files share a model or texture name, the importer uses the saved checksum to identify a single match. If none or several match, choose a more specific folder. Missing required unlocked assets stop the import. For mixed projects, confirm the import to omit locked clothing and keep its IDs as blank slots. Each slot requires an unlocked Legacy model of the same gender and category. All-locked projects cannot be imported. MCP requires `reserve_locked` set to true for mixed projects. A dummy garment requires an unlocked Legacy template of the same gender and category in the project. Dummy texture entries can use another Legacy YTD on the same garment as a template. A garment with only dummy textures needs a real template before conversion.

Search the library by creator name. Project files and catalog rows retain Durty creator details under the garment origin. The copy includes clothing, props, names, gender, slot, position, skin suffix, texture order, supported per-texture first-person effects, linked alternate models and physics. Recheck behavior, audio, overlays and build settings before export. Use **From grzy / Durty** for a ZIP containing exactly one version 5 `.dctproj` and its YDD, YTD and YLD files. MCP `import_durty_project` only needs `source` and `destination` for such archives. All assets must be inside the archive. The picker and MCP also import native Durty 3.2.0.5 `.dctexport` archives and version 1 `.dctpackage` files. Tested with one unlocked garment and its texture. Alternate models and physics with UUID filenames matching embedded asset IDs passed a synthetic package test only. For other layouts, use the original loose project and asset folder.

If Checks reports an inactive hair variant, the extra model is included in the build. Link a trigger in **Outfit** to activate it. Missing model files still block the build.

For facial replacements, the v5 importer recognizes explicitly unlocked PNG, DDS and YTD records when MainPath, OriginalFileName, TxdHash or TxtHash names an mp_fm_faov_ slot. Numeric hashes cannot identify a slot. All recognized names must agree. The report counts these in `supported_makeup`. Locked or ambiguous records are excluded. A duplicate slot or mismatched saved checksum stops import. This path has synthetic fixture coverage only.

For a read-only migration report, call `inspect_durty_project` with the save path in `source`. This counts records without opening linked assets. Review locked or dummy records, excluded decorations and facial overlays, and recognized non-default audio, shop and behavior settings. The report cannot confirm asset availability or identify every proprietary option.

**Durty 4 projects** can use a DCTF container with the same `.dctproj` extension as older saves. Studio cannot read that container directly. For editable project data, select a Durty 3 backup in save version 5. If you have a built FiveM pack, choose **From FiveM resource** to recover the published assets and supported resource metadata. That route cannot restore editor-only settings.

The report lists Durty’s numeric validation rules in `source_checks`, including each ID, enabled state, type and original threshold. A null threshold means no numeric value was supplied. `source_disabled_options` lists disabled output and validation options. Studio warns during import when these settings could change the results. It keeps its own validation limits because the source IDs and units have not been verified.

For MCP use `import_durty_project` with `source` (save), `root` (local asset folder) and `destination` (new directory). Asset IDs must match unless you explicitly set `allow_original_names` to true. Inspect `original_name_matches` and `warnings` in the response before exporting.

### Existing clothing resources

In add-on projects, **Import folder** and **Review folder** recover supported tattoos and badges from FiveM resources, even without garments. Existing designs with the same collection and name stay unchanged. In **Review folder**, use **A** for all artwork or **N** for none. Toggle individual entries with **1–4**, change pages with **←** and **→**, then press **Enter** to import or **Esc** to cancel.

Import folder and Review folder include named mp_fm_faov_ makeup replacements in YTD, PNG or DDS format. One undo reverses the entire import. Existing slots stay unchanged. Use **Add makeup to project** to replace them explicitly.

Choose **Import folder** on a parent directory to bring several unpacked FiveM clothing resources into the same project. The importer reads each manifest separately and keeps loose garments alongside those resources. For a paired export, choose the parent of `Legacy/name` and `Enhanced/name`. The app creates a managed add-on project from Legacy and copies matching assets into the project's Enhanced folder. When the adjacent Enhanced stream has every matching file, reopening enables both editions automatically. **Build → Change Enhanced folder** overrides the source for the current tab. The confirmation shows the selected path. Save As and snapshots copy matching managed Enhanced files into a sibling folder named after the copy, such as `winter.vcloth.enhanced`. Keep that folder with the project. MCP edits carry matching assets into the revision's Enhanced folder. A manually selected build folder is a temporary override. For linked files or replacement mode, select one edition directly.

To **edit** an existing clothing resource, create an add-on project and choose **Import folder** or drop the resource root containing its manifest and stream folder. The importer reads static manifest registrations, matches local drawables by ped, collection, slot and index, and restores supported conditional alternates, first-person tints and mask models with offsets. It reads heel height and hair scale from compatible variation YMTs when the shop metadata declares creature metadata. Missing or ambiguous models no longer discard sounds, flags and fit settings for other garments in the same YMT. Review **Issues** for skipped metadata, then save the project. A new build assigns collection names and indices from the new project. Importing just the stream folder skips manifest metadata.

Scripted manifests fall back to clothing file discovery with a warning. The importer never runs Lua. Unknown game metadata, external references, overlays and custom scripts are outside the editable clothing import. Zero heel height is indistinguishable from an unset value in the variation table.

Folder, loose-file and drag-and-drop clothing imports skip models whose paths are already in the project. Use **Cancel** or **Esc** during scanning and matching to leave the project unchanged. Files with identical contents at different paths can still appear as duplicates in **Issues**.

Open **Sound & flags** on a garment or search for **sound** with Ctrl+K. Choose **Primary sound** or **Second sound** on a supported component, then pick a preset. Choose **none** to clear only that channel. MCP `bulk_edit_project` accepts `sound` and `secondary_sound` independently. Props have no second channel. You can also toggle drawable flags or select Alpha, Decal or Cutout for a prop. To edit several garments, mark them first and switch from **Current** to **Marked**. Choose **Enable** or **Disable** before selecting a flag. Sound and prop choices must work for every marked garment. Each change has one undo step. These settings are written to add-on YMT files. Sound playback depends on the game. **From FiveM** recovers these settings from registered shop variation files, including packs without creature metadata. Unrecognized sound IDs appear as hashes and survive rebuilding. Reset sound and flags also clears the secondary sound ID.

### grzyClothTool

Choose **From grzy / Durty** on the welcome screen or search for **grzy** with Ctrl+K. Select a grzyClothTool JSON save, the local folder containing its assets, then a new project folder. The importer copies models, textures, first-person alternates and physics into a managed project. Relative paths start at the chosen asset folder. If the original folder moved, select its new location. For a FiveM folder you can select the resource root, its stream folder or the collection itself. The importer checks the original subfolder names and asks for a more specific folder when multiple locations match. Confirm the old and new folders in **Reconnect moved clothing?** to replace the common folder of the absolute paths. Keep all filenames and subfolders unchanged. The importer uses TxtNumber for texture order and generates blank YTDs for missing positions within IDs 0–27. A gap requires a usable YTD template. Duplicate or partially supplied TxtNumber values stop the import. Older saves without TxtNumber keep the previous Number ordering. Reserved entries keep their source positions and groups. The importer generates blanks using a real Legacy model of the same gender and category in the save. It skips references to grzy’s reservedDrawable.ydd and placeholder textures. Missing real assets, absent templates, links beneath the folder and encrypted garments stop the import. The original save stays untouched.

The importer reads Groups and Addons, garment names, tags, slots, gender, variation order and supported hair, heel, audio, drawable flag and prop rendering settings. Reserved slots retain their own display names, tags and texture warning preferences even when they share the same generated blank model. If you explicitly reserve an encrypted row, only its slot and organizational metadata are imported. The encrypted assets stay untouched.

Tag names reserved for game behavior receive a `grzy ` prefix on import. For example, the label `hides-hair` becomes `grzy hides-hair` and does not change hair visibility.

Linked PNG, JPEG and DDS variations become YTDs in the managed copy. With no YTD in the garment, the model must identify one missing clothing diffuse and the images must use power-of-two dimensions from 4 to 4096 pixels. When a YTD is present, images must match the template entry dimensions. A multi-entry template requires an unambiguous diffuse name.

Enabled grzy optimization settings carry over exact dimensions, supported compression and mip counts. Dimensions must be 1–4096 pixels per axis. The app counts the base image as level one. Embedded entries match by unique name. Review the imported project before building.

Linked embedded replacements are applied to a managed copy of the base YDD during import. Keep replacement images under the selected clothing folder. The importer accepts PNG, JPEG and 2D DDS files in DXT1, DXT3, DXT5, BC4, BC5, BC7 (DX10 UNORM or sRGB) BGRA8888, BGRX8888, ARGB1555, A8, RGBA8888 or L8, up to 4096 pixels per side and 128 MiB per input. It reads the base image and rebuilds mipmaps. Missing images and ambiguous replacement targets stop import. Replacing the external file later will not change the saved project.

If a selected grzy row is marked encrypted, the desktop offers to skip its files and reserve its ID. Include an unlocked garment with the same gender and category for each blank. To skip those IDs entirely, select only unlocked rows. For MCP `import_grzy_project` and `merge_projects`, set `reserve_locked` to true to opt in to blanks. The default rejects selected encrypted rows.

For MCP use `import_grzy_project` with `source` (JSON file), `root` (allowed clothing folder) and `destination` (unused folder). Set `relocate` to `true` only when replacing the common original folder. The default rejects absolute paths outside the chosen folder.

When a grzy save declares an external project, Studio offers **Keep grzy asset links?** Choose **Yes** and save the new `.vcloth` in or above the clothing folder to keep using the originals. Moving those originals later will break the links. Files outside the project tree, converted images and generated blank slots are copied into managed storage. Choose **No** for an independent copy.

MCP `inspect_grzy_project` reports the source preference as `external`. To opt in, pass `link_assets: true` to `import_grzy_project` and use a new `.vcloth` filename for `destination`. Omitting the option creates a managed copy even for external saves.

### FiveM projects

On the welcome screen, choose **From FiveM** or drop a clothing resource folder containing a manifest and a stream folder. Choose an unused folder outside the resource. Its name becomes the editable add-on project name. Unmarked assets default to male. Review **Issues** for metadata that could not be recovered. Rebuilding an editable project can change collection IDs.

In an open project, choose **Tools → Port FiveM resource** to preserve an existing clothing resource. Select the folder containing fxmanifest.lua or a static legacy __resource.lua. For paired builds select the parent containing Legacy and Enhanced. Choose a new destination outside the source. The application rejects scripted or dynamic manifests. For editable imports, choose **Import folder** instead. See [porting details](docs/porting.md).

Use **Port for grzy** to open a Durty resource in grzyClothTool when **Open addon** reports missing YDDs. Choose the resource folder, review the destination names, then press Enter. In grzy, open the new shop metadata file. The copy keeps the original model and texture bytes.

Use Tab or Shift+Tab to move between welcome actions and the main setup choices, including artwork slots and export buttons. Enter or Space activates the highlighted button. Escape clears the highlight. **grzy / Durty** imports a complete project. **Pick garments** imports a selection.

The welcome screen lists up to five recent projects. Open a folder containing a single top-level .vcloth project by dropping it onto the window or executable. When several projects are present, the Windows picker lets you choose one. Use **Import ZIP** or drop an archive onto the app. A project ZIP restores the saved project. A FiveM clothing ZIP becomes an editable add-on in a new folder. Include one or more clothing resources, each with its own manifest and stream folder. The importer reads each resource separately and combines them in folder order. Keep a paired Legacy and Enhanced export in its own ZIP. Scripts are excluded. Both ZIP types support up to 3,000,001 entries including the manifest and 16 GiB of uncompressed data. For larger packs, package marked garments in separate archives. Project ZIPs must contain only referenced files. You can also launch the executable with a FiveM clothing folder to create an editable copy. Saving switches the active project and matching undo references to the managed asset copies. If files moved, choose the replacement directory on open. The original revision folders take priority over loose filename matches. Save to adopt the repaired paths. If another instance saves first, a conflicting save creates an independent snapshot and leaves the other version intact.

**Project → Share → Reload from disk** refreshes the active tab after an external save. You can also search for it with Ctrl+K. If you have unsaved edits, choose a new snapshot filename first. Cancel keeps your tab unchanged. Ctrl+Z restores the previous project contents after a change. F5 refreshes only the preview. Use **Compare with saved** to review changes from disk to your current tab. **Compare projects** compares the current tab with another .vcloth file. Filter by garment name, category, filename or field. Click a row to expand its values and exact JSON path. Use the arrow keys or Home and End to navigate. Enter opens the expanded garment or the first result on the page in your current project. Comparison first matches identical models with the same gender, slot, collection and source ID. It then matches remaining identical models, followed by replacements at the same clothing ID. Duplicate matches use project order. Position changes appear separately from edits. JSON reports use zero-based before_index and after_index for moves, additions and removals. A missing side is null. The @position marker denotes a move. Rows found only in the other project cannot be opened. **F2** saves every change to a new JSON file regardless of the filter. **Esc** returns to the project. The desktop holds the differences in memory while the comparison is open. **Restore snapshot** loads a chosen .vcloth into this tab after confirmation. The snapshot stays untouched. Use Ctrl+Z to reverse the restore or Save to keep it. **Restore backup** in the command palette loads the last .bak. Type **Restore backup 2** through **Restore backup 5** to go further back. Use Ctrl+Z to undo or Save to keep the restored version. Repeated identical saves and drafts leave this history unchanged.

## Edit saved tattoo details

Use **Details** beside a saved design in the tattoo editor. For projects with one design, **F1 → Edit tattoo details** opens the same form. Set the preset name, collection, shop ID and exact price. Leave the collection or shop ID blank for automatic assignment. Tab moves between fields, Ctrl+Enter applies, and Ctrl+S saves the project. Changing identifiers may affect scripts that reference them.

## Reopen FiveM tattoos

Use **From FiveM resource** or import a FiveM ZIP. The importer reads static `PED_OVERLAY_FILE` registrations for `TYPE_TATTOO` presets and matching `TATTOO_SHOP_DLC_FILE` prices. It copies the Legacy YTD and extracts editable PNG artwork. Both tattoo-only and mixed clothing projects are supported. Review import warnings for duplicate names, unsupported formats, missing textures or artwork without usable alpha. Rebuilding preserves supported collection names and numeric shop IDs. Multiple presets can share a collection. The importer reads the collection name from XML first and falls back to the filename. Preset names must be unique within each collection. When collections share a preset name, the exporter generates separate dictionary filenames and label keys. Set explicit shop IDs if scripts rely on stable numbers as you add or remove collections.

## MCP

To keep MCP row selections tied to the save you reviewed, set `include_revision: true` on the first `inspect_grzy_project` or `inspect_durty_project` call. Pass the returned `source_revision` as `expected_revision` on later pages and on import or `merge_projects` (the `other` source). If the save changes, inspect it again and reselect rows. The check covers grzy JSON bytes or decoded Durty metadata. It excludes linked files and separately stored archive assets.

Pass `query` to `inspect_grzy_project` or `inspect_durty_project` to search before linking assets. All words must match. Search includes garment and texture names, categories, grzy tags and add-ons, and Durty creator names and mapped sound presets. Use `matched` and `next_offset` to page through results. Use the original `index` from each row for import or merge.

For `export_thumbnails`, pass `items` as unique zero-based project indices or omit it for every garment. Set `all_variations` to true for 512 × 512 PNGs and a `thumbnails.jsonl` index with one-based project rows, collection names, drawable and texture IDs. Selection preserves full-project numbering. The default renders the first filled texture at 256 × 256. Replacement exports skip missing letters and keep the original IDs. For example, B and D produce IDs 1 and 3.

Use `camera_slot` 1, 2 or 3 with `preview_item`, `export_thumbnails` or `export_turntable` to use a saved project angle, zoom and pan. Omit the slot for the default framing. Empty slots return an error. For turntables choose either a slot or explicit yaw, pitch and zoom. Item previews accept independent `width` and `height` values from 128 to 2048 pixels and `transparent` (default true).

Use `edit_tattoo` with a new `destination`, a unique `name`, a `png` and optionally a Legacy YTD `template` of matching dimensions. The template entry defaults to zero. Optionally set `collection` and `shop_id` to preserve external references. Use distinct shop IDs for each design. Omit `project` for a tattoo-only project or supply an existing add-on project to append. For revisions, specify `project`, a fresh `destination`, and a zero-based `tattoo` index. Supply only changed fields, or use `remove: true` alone with those three arguments. Use `build_project` to export the saved revision.

Example arguments for a placement change

```json
{"project":"E:/Ink/pack.vcloth","destination":"E:/InkRevision","tattoo":0,"zone":"LeftArm","position":[0.25,0.75],"scale":[0.15,0.15],"rotation":45,"cost":325}
```

For batch fitting, pass one `fitting` setting to `bulk_edit_project`. Use `{"heel_height":1.25}` for shoes (−3 to +3), `{"hair_scale":0.37}` for hats (−1 to +1) or `{"hide_hair":true}` for masks. A numeric setting can be cleared with `null`. All selected items must support the setting.

`bulk_edit_project` accepts `sound` (preset ID or `none`), `set_flags` and `clear_flags` (non-overlapping drawable bitmasks), and `prop_render` (0 alpha, 1 decal, 2 cutout). For example, `set_flags: 512` enables Armoured and preserves other flags. The tool creates a separate revision and rejects incompatible selections before publication.

`check_project` returns up to 500 findings. Set `severity` to `all`, `error` or `warning`, and pass `report_id` and `next_offset` back as `report_id` and `offset` with the same filter until the offset is null. The ID pages the original audit snapshot. Start a new first page or use `refresh: true` after editing assets. `total` counts filtered matches. `errors`, `warnings` and `valid` cover the entire project. ZIP results include the first 500 findings. Continue with `check_project` on the project path. Build and preview responses include up to 500 warnings and a separate `next_warning_offset` for the warning filter.

MCP `edit_project` accepts `"first_person_mask":{"model":"prop_mask_motobike_b","offset":[0,-0.023,-0.045]}` for add-on hats or glasses. For authored models, include a `custom` object with `drawable` (YDR), `archetypes` (YTYP) and `texture` (YTD) file paths. Include the YTD when the archetype references an external dictionary. Omit it for embedded textures. Use `"clear_first_person_mask":true` to remove a mask. Clear incompatible lens effects and fitting settings before switching categories.

For hats and glasses in add-on projects, choose a first-person modifier and use **Copy to all colors** or **Clear all**. Reserved variations stay unchanged. MCP `edit_project` accepts `"lens":{"name":"glasses_blue","intensity":0.4}` for all colors. Include `"texture":1` inside the lens object for just the second variation. Use `"lens":{}` to clear all available variations.

For Legacy YDD highlights, call `inspect_project` with `project` and `shader_item` (zero-based garment number). Pass `shaders` to `edit_project` alongside `project`, `destination` and `item`. For example, `[{"index":0,"intensity":0.375},{"index":1,"falloff":19.5}]` changes two fields in a new revision. To target an alternate, include `shader_alternate` in both calls. Use `0` for the first alternate. Omit it for the base model. Attach, remove or replace alternate files in a separate edit. Each shader index can appear once. Use the returned indices directly, as the desktop labels start at one.

Use `preview_file` to read generated output, `preview_port` to check a FiveM port, `preview_port_file` to read its staged bytes, and the ZIP tools to share projects or package resources. Use `compare_projects` for field-level changes with SHA-256 asset comparison. Pass `offset` and `limit` to `inspect_project` to return at most 500 items at a time. Each request still opens and validates the project. Use `bulk_edit_project` with a new destination and an array of zero-based item indices to change groups, add or remove tags, flip gender or split extra textures. A saved project folder works wherever a project file is accepted by MCP if it contains exactly one .vcloth file.

Desktop port reviews check every output path and file’s contents before publication. To enable the same check in MCP, call `preview_port` with `"review": true` and pass the returned `review_id` to `port_resource` with the same resource name and grzy options. This reads the whole resource even for a one-file page. If any output changes, the destination stays unpublished. Review the updated files before retrying.

Use `preview_build` to check the exact file list, sizes and hashes before publishing a saved project. It runs the selected exporter using temporary storage. [MCP usage and arguments](docs/mcp.md) cover all four targets.

Use **Start MCP** on the welcome screen or Project panel to start an optional authenticated loopback endpoint. **Copy MCP settings** places credentials on the clipboard. Share them only with a trusted local client. **Stop MCP** revokes the session. The executable also supports stdio via `--mcp`. See [MCP configuration and tools](docs/mcp.md). Most tools use saved files. The desktop connection also exposes live controls. Use `desktop_state` to check for unsaved work, `preview_desktop` to render the current scene and `control_desktop` to adjust the view or save an independent snapshot. Trusted clients can also update managed builds and undo or redo project changes.

## Keyboard

**Ctrl+Shift+S** outside the texture editor saves the current edits as a new project and opens it in a separate tab. The original keeps its unsaved edits and undo history. **Save snapshot** writes a copy without switching tabs. Both require a new filename.

For a headless snapshot, call MCP `snapshot_project` with `project` set to the saved file or project folder and `destination` set to an unused folder. It creates an independent `pack.vcloth` with managed copies of linked assets and available Enhanced files. It reads the last saved version and leaves unsaved drafts alone.

After importing garments, tattoos or makeup, choose **Check project** in the status bar or press F8. Press F8 again to open the next issue, or Shift+F8 to go back. Garment issues select the affected model or variation. Artwork-only projects show the file and issue in the status bar. Use **Ctrl+K → Save validation report** for a JSON list of artwork issues. After repairing an external file, use **Ctrl+K → Validate project** to refresh the results.

Ctrl+N creates a project. Ctrl+O opens one. Ctrl+I imports, Ctrl+S saves and Ctrl+B builds. Ctrl+Z undoes. Ctrl+Y or Ctrl+Shift+Z redoes. Ctrl+F filters by filename, gender, component, index, tag or group. Include the .ytd or .ydd extension to find texture or alternate model filenames. In the library or import review, put an exact filename in double quotes to match spaces, punctuation and words that would otherwise act as filters. For example, `female "male prop (1).ydd"` finds a female garment with that filename. Matching ignores case. Escape dismisses the open picker or comparison before resetting filters. Up and Down select models. Left and Right rotate. Space cycles textures. F5 reloads the preview. Delete removes a project entry.

Alt+F opens File. Use Up and Down to choose an action, Right for Import, and Left or Escape to return. Enter activates the focused row. F6 cycles through Library, Preview, Inspector and Project. Use Tab or Shift+Tab within a region. With the library visible, Alt+Down opens the category list. Use the arrows or Page Up and Page Down to move, then Enter to select. Shift+F10 opens the selected garment's context menu. In Commands, use Page Up and Page Down or the mouse wheel to reach later results.

In Settings, use Left and Right to change sections, then Up and Down and Space to choose an option. In Build pack, use Up and Down for the target, Tab and Space for options and Ctrl+Enter to continue. In the optimisation review, Ctrl+Up and Ctrl+Down move between rows. Space previews a row or changes the proposed merge. Ctrl+Enter applies the reviewed choices.

In a 3D view, Ctrl+arrows pan, Ctrl+Shift+arrows orbit and + or − zoom. In Quick Look, Tab and Shift+Tab step through meshes, H hides or shows a mesh, S solos it and A restores all meshes.

Press **M** over a 3D garment in Studio or Quick Look to inspect a surface without a mouse. Move the target with the arrow keys. Hold Shift for larger steps. Home centres the target. Enter or Space reports the mesh, triangle and UV coordinates at that point. Escape leaves inspection and keeps the preview open.

| Texture editor keys | Action |
| --- | --- |
| B, E, I, C | Paint, restore, sample a colour or enter a hex colour |
| Arrows, Alt+arrows | Move the reticle by 1 or 16 logical pixels |
| Space, Shift+arrows | Dab or sample at the reticle, or draw while moving |
| [ and ] | Decrease or increase the brush radius |
| Page Up and Page Down | Select the previous or next layer. Hold Shift to reorder |
| F2, V, O | Rename the selected layer, toggle visibility or compare the original |
| Ctrl+Enter, Ctrl+Delete | Apply to a copy or request confirmation to discard layers |

In Wipe, Shift+Left and Shift+Right move the divider. Escape returns to the live preview. In the tattoo editor, arrows move the design and Shift+arrows make smaller adjustments. Ctrl+Left or Ctrl+Right adjusts width and Ctrl+Up or Ctrl+Down adjusts height. Q and E rotate by 15 degrees, or one degree with Shift. X changes gender and Z changes zone. In 3D, use Ctrl+Shift+arrows to orbit and + or − to zoom without moving the artwork.

Press **F7** to explore visible controls in the current panel or dialog. A double outline marks the current control. Use **Tab** or **Shift+Tab** to move, then **Enter** or **Space** to activate it. Escape or F7 leaves this mode. Press F7 again to explore the next set of controls after an action. F6 still offers faster access to common actions, including all six inspector tabs.

**Alt+Page Up** and **Alt+Page Down** scroll the inspector or open tool panel. **Alt+Home** and **Alt+End** jump to its ends. To resize a panel without dragging, press **Ctrl+K**, type **resize sidebar** and choose which panel to widen or narrow.

Windows UI Automation exposes the current context and individual visible controls. Screen readers and other automation clients can inspect button names, disabled states, checkbox states and edit values. Supported fields accept replacement text. Editing a draft still requires the usual confirmation to apply it.

In shared single-line fields, click to place the caret, drag or Shift-click to extend a selection, and double-click to select the field. Windows text automation lets assistive tools read, find and select text in these fields. In Project details, Notes supports the same selection gestures. Up and Down follow wrapped lines, Home and End jump within a line, and Ctrl+Home and Ctrl+End move to the beginning and end of the notes. Hold Shift to extend a selection.

Studio follows light and dark Windows contrast themes and adjusts colour pairs that would make labels difficult to read. Preview and brush colours stay unchanged. Larger Windows text settings also enlarge controls when there is space. At the largest setting, a 2,000 × 1,280 logical client area can display text at 225%. Maximise the window or enlarge it to give the interface more room.

If Windows interrupts an import, retry with the same destination. Studio can clean up matching temporary files that it can verify against the retry. Changed or unrecognised folders are left alone.

## Development

To check both retained revisions again without creating millions of files, use the same model and texture counts with `--root` and `--verify-only`. For example, run `py scripts/test_large_pack.py dist/studio/vclothtool-v0.1.124-windows-x64.exe --root target/stress100 --models 100000 --textures 28 --workers 4 --verify-only --folder-first` for the original folder-ordered fixture. Omit `--folder-first` for new imports. The harness logs the executable and script hashes. Its worker count controls fixture generation and byte verification. Studio chooses its own storage worker count.

Build with Rust MSVC, Visual Studio C++ build tools and `cargo build --release --locked`. The GPUI revision and stacksafe bridge follow vWeaponsStudio. Draft file writes run on a background worker. Import, validation and explicit save use the operation screen. Undo snapshots share unchanged garment records. Filtered lists reuse matches until the project or query changes. Large snapshots, rendering, and saving during window close can still pause the UI. The release suite exercises 2,000 garments with repeated filenames through fresh MCP processes. Run `py scripts/test_large_pack.py dist/studio/vclothtool-v0.1.124-windows-x64.exe` to measure storage on a local disk. For the extended storage workload use `py scripts/test_large_pack.py dist/studio/vclothtool-v0.1.124-windows-x64.exe --models 100000 --textures 28 --workers 6`. This creates 2.9 million source files and two managed revisions, with millions of filesystem entries per revision. Allow several hours and ample disk space. Use a dedicated empty folder with `--root` to retain outputs. Small synthetic files test order, portable paths and byte integrity only. Rendering and native asset decoding have separate fixtures.

Run `cargo test --locked` for portable tests. The full suite also needs a Windows desktop, Blender and owned sample assets.

### Offscreen GPU checks

On Windows with D3D11, unset `VCLOTH_CPU_ONLY` and set these variables to absolute paths for the packaged build and your Legacy fixtures.

| Variable | Path |
| --- | --- |
| `VCLOTH_WORKER_EXE` | Packaged vClothTool executable from the same revision |
| `VCLOTH_REPLACE_SAMPLE` | Standalone YDD for renderer recovery |
| `VCLOTH_RIG_SAMPLE` | Weighted YDD with a skeleton for live GPU playback and repeated-pose comparisons |
| `VCLOTH_MATERIAL_YDD`, `VCLOTH_MATERIAL_YTD` | Matching garment and texture dictionary with normal and specular maps |
| `VCLOTH_EMBEDDED_YDD` | Visually distinct garment with embedded normal and specular maps |
| `VCLOTH_SAMPLE` | Female `jbib` folder beside `lowr`, each containing drawable `000_u` and texture `diff_000_a_uni` for its slot. The switching check also uses `jbib_040_u.ydd` and `jbib_diff_000_b_uni.ytd`. |

Use the hashed test executable printed by the first command in place of the example filename.

```powershell
cargo test --release --locked --no-run
py scripts/test_release.py --offscreen-gpu target/release/deps/vclothtool-0123456789abcdef.exe
```

These serial checks use the GPU without opening the editor. They cover portrait and landscape framing, garment switching, materials, outfit orbit and worker recovery. The headless GPUI check compares the final frame and camera after each burst of garment and texture changes. Switch timings measure rendering of loaded garments. Desktop input latency and native dialogs require separate checks.

Full release validation with `py scripts/test_release.py` requires `VCLOTH_PED_DIR` to point to the female freemode component folder containing `head_000_r.ydd`, `hair_004_u.ydd`, `lowr_000_r.ydd` and `uppr_000_r.ydd`. Run animation checks also need the head and lower body files under both `mp_f_freemode_01` and `mp_m_freemode_01`. The script looks for those folders beside each other and checks them before compiling. Set `VCLOTH_PED_ROOT` to their absolute parent directory if they are elsewhere.

## Inspection shortcuts

Press **Ctrl+K** outside the texture editor to search commands. Use the arrow keys and Enter to run one, or Esc to close the menu. Right-click the live model to inspect the visible triangle, layer, vertices, weights and UV coordinates.

In **Textures**, choose a maximum of **512**, **1024** (default) or **2048** pixels. Optimisation halves oversized textures until both dimensions fit. Smaller textures keep their resolution.

Under **Mark oversized garments in project**, choose **YTD textures** for external variations or **YDD models** for embedded textures including alternates. The scan checks the whole project, even when search is active. Matches replace existing marks. If nothing matches, marks stay unchanged. Garments with unreadable metadata are counted and skipped. The scan reads dimensions only and cannot detect damaged pixel data.

- **Optimise YTDs only** processes every variation. Mark several garments to use **Optimise selected YTDs**. Repeated references to the same path share one copy.
- **Optimise YDD** writes a new Legacy YDD for the displayed drawable only when resizing is needed.
- **Optimise selected YDDs** checks marked Legacy models and their alternates. It skips models without embedded textures and writes one copy per changed source path. A failed batch leaves assignments untouched.
- **Extract PNGs** asks for a new export folder for the indexed images and `names.json`.

During a size scan or batch optimisation, click **Cancel** or press **Esc**. The worker finishes the current garment or file before stopping. Once **Finishing** appears, the app is applying the results. Undo restores the original assignments. Copies already written to the project’s asset folder stay on disk.

## Working across projects

New, Open and project ZIP imports open a tab. Opening an existing tab returns to its unsaved state. Use **Ctrl+Tab** or **Ctrl+Shift+Tab** to switch projects and **Ctrl+W** to close one. You can also search for **Close project tab** with F1 or Ctrl+K. Closing the last tab gives you five seconds to reopen a project before the studio releases the GPU preview worker. After that, Open starts the GPU worker while you choose a file. Cancelling the picker restores the idle timeout. Other previews restart the worker on demand. When you close a saved tab, the studio releases its library and edit history in the background. The dot indicates unsaved changes. Closing the window offers to save or discard all listed projects together. Studio keeps the window responsive during the prompt and save, with editing paused. Cancel keeps the tabs open. If a later save fails, earlier successful saves remain on disk and Studio shows the project that needs attention. Apply or discard active paint layers before switching.

To change a highlight, display the base garment or a numbered alternate and open **Textures → Encoding, UVs and specular → Specular highlight**. Choose one shader or all shaders, adjust intensity and falloff, then choose **Apply to new YDD** before switching models. Only the displayed model changes. Press **Ctrl+Z** to restore its previous file.

Choose **View YDD textures**, then select an entry by name. Extraction and optimization target the displayed base model or alternate. Use **Edit embedded texture** to paint the selected Legacy YDD entry. Apply writes a new model. Legacy previews match named diffuse textures to geometry using the shader table. Painting targets only triangles mapped to the selected entry. Mapped normal and specular textures contribute to lighting. Switch **Disable surface maps** on the Outfit page to compare the diffuse-only result. The CPU renderer approximates the game shaders. Unmapped materials may use a fallback texture.

In an add-on project, **Build alt:V resource** writes freemode clothing and prop folders plus resource.toml and stream.toml. Choose a new folder with a name starting with a letter, followed by letters, digits or underscores, up to 43 characters. Names are lowercased. This export uses Legacy assets.

## Tattoo overlays

Use **Configs only** to include a tattoo in selected framework or Menyoo files without adding a GTA shop entry. **Shop on** includes both the native listing and selected files. Turn both off to export only the artwork and overlay metadata. Badges stay outside all shop files. In MCP, use `edit_tattoo` with `configs_only: true` or `shop: true`. To exclude a design from both, set `shop: false`.

Durty imports use **Configs only** when a supported companion file was explicitly enabled in the save. Check the selected output formats before building.

FiveM exports with **Configs only** designs or mixed shop formats include `vcloth-tattoo-configs.json`. Keep it with the resource to restore those selections, prices and labels when importing a folder or ZIP. The importer matches collection, preset, gender and zone. A conflict with a badge, a native shop entry or a missing or repeated preset skips the entire settings file and produces a warning. Without this file, third-party scripts cannot establish per-design choices. Keep the original project for editing.

Use **Import tattoo folder** in F1 or press **F** in the tattoo editor. Each PNG becomes a design with an automatic YTD. Use unique filenames with 1–48 letters, numbers or underscores. Optional subfolders such as `Female/Left_Arm` or `Male/Right-Leg` override the editor’s gender and zone. Other folders inherit the current settings. One undo removes the whole import. MCP `edit_tattoo` accepts `folder` with optional collection, placement, shop, gender, zone and price settings.

Enable **Shop on** for the designs you want listed. Choose **Companion files for listed tattoos** in the tattoo editor. Highlighted formats are included in FiveM builds. Turn all five off to keep only GTA shop metadata. New Studio projects start with all five enabled. Durty imports use the saved choices when available. xnTattoos and QB share one file. Keep the original shop data and merge only the new designs.

**Menyoo** — Merge each generated `OVERLAY` entry from `PedDecalOverlays.xml` into the matching freemode character and body zone under `TYPE_TATTOO` in [Menyoo’s existing file](https://github.com/MAFINS/MenyooSP/blob/master/Solution/source/_Build/bin/Release/menyooStuff/PedDecalOverlays.xml). Keep the existing presets. The XML lists the new tattoos and assumes their overlay assets are already installed.

**xnTattoos and qb-tattooshop** — Merge the entries from `AllTattoos.json` into the array in [xnTattoos](https://github.com/smallo92/xnTattoos/blob/master/xnTattoos/AllTattoos.json) or [qb-tattooshop](https://github.com/havenstadrp/qb-tattooshop/blob/main/AllTattoos.json). Replace matching entries by collection and gender hash when updating. Each design uses its shop price.

**ESX-Collection esx_tattooshop** — Append `esx-tattooshop.lua.txt` after both tables in [client/tattooList.lua](https://github.com/ESX-Collection/esx_tattooshop/blob/master/client/tattooList.lua). Each design gets one category with a gender suffix. The snippet skips existing collections. Replace the previous snippet on updates. Camera offsets are starting points for each body zone. Adjust them for your artwork.

**rcore_tattoos** — Copy `rcoreAddonTattoos_vcloth.json` to `rcore_tattoos/assets/tattooLists/` and add the filename to `Config.TattooLists` in `config.lua`. Give each pack its own filename before copying. Paste the entries from `rcore-tattooNames.lua.txt` inside the table in `locales/tattooNames.lua`. Each listed tattoo has unrestricted access by default. Add job or identifier restrictions in the JSON if needed. The purchase key comes from the collection and preset. Keep those stable after deployment and edit display labels instead. See [rcore list setup](https://documentation.rcore.cz/paid-resources/rcore_tattoos/troubleshooting) and [tattoo settings](https://documentation.rcore.cz/paid-resources/rcore_tattoos/configs/tattoo).

**illenium-appearance** — Append the contents of `illenium-tattoos.lua.txt` after the existing `Config.Tattoos` table in [shared/tattoos.lua](https://github.com/iLLeniumStudios/illenium-appearance/blob/main/shared/tattoos.lua). The snippet leaves existing entries intact. Replace your previous snippet when updating a pack. The clothing manifest does not execute it. Prices in the generated GTA shop metadata are independent of the appearance resource's pricing settings.

Choose **Create tattoo** in an empty project or the project inspector. Press **P** to choose a transparent PNG. Automatic YTD creation accepts power-of-two dimensions from 4 to 4096 pixels. To use an existing Legacy YTD, select an entry with alpha support. **Auto YTD** clears the template selection. Set gender, body zone, position, size and rotation. When using a template, match the entry dimensions. Drag the artwork on the zone grid. **Zone mesh** loads a supplied OBJ or Legacy YDD with UVs matching the selected tattoo zone. **Load zone set** imports aligned meshes from male and female folders. Name files head, torso, left_arm, right_arm, left_leg or right_leg with an .obj or .ydd extension. A name like male_torso.obj also works in the selected folder. Loading a set replaces matching zones and keeps the others. The project stores these preview assets. Picking the visible surface selects its zone and UV coordinates. Drag on its surface to position the design, right-drag to orbit and scroll to zoom. Use the width, height and rotation controls to refine placement. A clothing mesh with different UVs cannot predict tattoo placement on a freemode body. **Build this design** exports the current preview. Choose a new folder with a name of up to 48 letters, numbers or underscores. This name identifies the dictionary and preset. The output includes overlay XML, a YTD and a FiveM manifest. Shop registration is on by default at a cost of 50. Toggle **Shop off** for a preset that should only be addressable by hash. Shop label keys use the uppercase preset for names up to 15 characters. Longer names get a deterministic TAT_ key to avoid truncation collisions. Shop IDs are derived from the preset name. Check for conflicts with other packs before deployment. The tool does not install shop scripts or localization files.

**Add to project (A)** uses the PNG filename stem as the preset name. Each design keeps its own template entry, body zone, placement, gender and price. Select a saved design, adjust the controls and click **Update** to keep the changes. Ctrl+S saves copies of the PNGs and templates beside the project. **Export saved tattoos** builds only the saved designs. FiveM Legacy builds and resource ZIPs also include the project's clothing. Marked-item packages contain only the selected clothing.

## Clothing behavior

### Select garments from a Durty save

**Import ZIP** also accepts self-contained grzy and Durty projects. Include the grzy autosave and its `project_assets` directory together, or a Durty v5 save and linked files. Keep projects and exported resources in separate ZIPs. Use the dedicated import tools for external links, locked rows or selected garments. MCP supports these ZIPs through `import_project_zip` and `merge_projects`.

Drop a Durty project folder onto Studio or choose **Import Durty folder** in F1. Select garments from the list. Studio uses the folder's `data` directory when present. For folders and supported ZIP archives, a single primary `.dctproj` takes precedence over `lastautobackup.dctproj`. A backup alone also works. To choose between multiple primary saves, open the desired file directly. MCP accepts the folder as `source` for Durty inspection or import and as `other` for merge.

Open the project folder to browse the primary save, automatic backup and dated backups. Before selecting garments, use **Older save** (→) or **Newer save** (←). These controls remain available when a save cannot be previewed. Clear the selection before changing versions. If both root saves are absent and the folder has `data`, Studio opens the newest dated file in `backups`.

MCP `list_durty_backups` returns dated paths newest first. Pass a returned path or the project's `lastautobackup.dctproj` to `import_durty_project` to use the original project’s `data` folder.

When importing a Durty ZIP, Studio chooses the primary save, then the automatic backup, then the newest dated file under `backups`. To choose a specific older version, extract the folder and browse its saves. The managed copy dialog suggests the original DLC name when it is valid for both FiveM and Windows.

Full Durty imports accept PNG, DDS and Legacy YTD tattoo and badge artwork from unlocked records. Supported TxdHash and TxtHash names are normalized to lowercase. Designs sharing a dictionary name receive distinct generated filenames so they can be edited independently. YTD imports preserve the original dictionary and extract an editable PNG. When the PNG matches the original entry, builds copy the dictionary without recompression. For multi-entry dictionaries, TxtHash must identify a unique texture by name. Studio checks the original artwork against any valid saved checksum before converting DDS to an editable PNG.

Durty selection includes unlocked, supported tattoos, badges and makeup after clothing rows. To list these rows through MCP, set include_artwork to true in inspect_durty_project. Use the returned indices to import artwork alone or alongside clothing.

When a Durty save includes validation settings, press **F2** in the garment picker to review them before importing or merging. Disabled options appear first. Page Up and Page Down scroll the settings. Esc closes the settings and keeps your selection. Numeric check IDs, types and thresholds come from the save. Studio keeps its own validation limits.

Choose **Select Durty or grzy garments** on the start screen. In F1, search for **Select grzy garments** or **Select Durty garments**. For grzy JSON, search by group or display name. Studio uses the garment’s Group and DisplayName when present, falling back to the add-on name and original garment name. Missing files on unselected rows are ignored. Include a matching real garment when importing reserved IDs. Type a name, filename or category to filter the list. Use ↑ and ↓ to move or Page Up and Page Down for ten rows. Ctrl+Space toggles a garment. Space also toggles when the search is empty and separates words when typing. Ctrl+A selects visible matches and Ctrl+D clears visible matches. Filtering keeps your earlier selections. Tab opens **Review selected** across all filters. Space removes one row in review. Release it before removing another row. Tab returns to the previous search. **Clear all** clears even hidden selections. Enter imports the selected garments in source order into a new managed project. With an add-on project open, choose **Merge into copy** or press Insert to append the selection to a new copy of your current wardrobe. The original projects stay unchanged. Esc cancels. Loose saves need their clothing folder. Supported ZIP containers supply their own assets.

If Studio reports **Project changed**, reopen the selection and review it against the new save. Desktop import and merge check the grzy save bytes or decoded Durty metadata before using the selected row numbers. This check does not compare the referenced model or texture files.

Drop a grzy folder onto Studio or choose **Import grzy folder** in F1. Studio reads `autosave.json` and its `project_assets` directory. For `autosave.external.json`, choose the linked clothing folder when prompted. If both saves exist, open the desired JSON directly through **From grzy / Durty**.

If a folder autosave fails, Studio offers the newest readable backup from the same managed or external history. Confirm the filename to save a new copy. To choose a specific version, open its timestamped JSON in `save-backups` and select the project folder for managed saves or the clothing folder for external saves. MCP `list_grzy_backups` accepts the project folder as `source` and lists versions by filename timestamp, including damaged files. Inspect or import the returned path to check the version.

MCP also accepts the folder as `source` on inspect and import, or `other` on merge. The folder becomes the default asset root. Supply `root` for external assets or when opening JSON directly.

For MCP, call `inspect_grzy_project` with `source` and optional `offset` and `limit` (1–500). Read the zero-based `index` values in `garments_page` and follow `next_offset` until null. Send the chosen indices as `items` to `import_grzy_project` or `grzy_items` to `merge_projects`. Omit the selection to use every garment.

#### MCP selection

Call `inspect_durty_project` with `source`, `offset` and `limit` (1–500, default 50). Read `garments_page` and follow `next_offset` until null. Use the zero-based `index` values in `import_durty_project.items` or `merge_projects.durty_items`. The importer keeps source order, skips unselected asset references and checks the selected files. Include a real model of the same category and gender for reserved rows. Add-on export renumbers a subset. Omit the selection to import everything.

Use **Equip blink** beside the first-person mask controls to enable the default blink on equip and removal. Available for add-on hats, glasses, masks and undershirts. MCP `bulk_edit_project` accepts `equip_blink`. Studio recovers Durty’s default paired blink effects and warns on unsupported custom animations.

Search `options-pending` after Durty import. On fresh Durty v5 imports Studio merges enabled head-prop vehicle removal, motorcycle helmet, bulletproof and airplane hat settings into the raw flag mask. Durty 3.2.0.5 exports airplane hats with Pilot equipment (262144) and bulletproof helmets with Armoured (512). Disabled switches leave explicit flags intact. Behavior still lists unresolved switches such as equip animations on unsupported slots for review. Existing Studio projects keep earlier manual choices. With an existing FiveM export, choose **Recover flags from FiveM** or **F1 → Recover Durty flags from FiveM**. Check the proposed flags before confirming. Studio adds missing known drawable flags to unreviewed garments with identical model bytes, gender and slot. Conflicting matches are skipped. Existing flags remain set. Review the result manually because other switches can affect more than drawable flags. Ctrl+Z reverses the entire edit.

MCP `recover_durty_flags` previews changes from `project` and a FiveM resource or parent folder in `source`. Each change gives the garment index and the bit mask to add. Supply a new `destination` to create a managed copy.

### Recover shop details from FiveM

Durty imports keep valid restriction tags even if the same list includes invalid entries. Search `options-pending` to review unsupported store IDs and invalid tags in Behavior.

In an add-on project, choose **Textures → Texture options → Recover shop from FiveM** or search for **Recover Durty shop**. Select a resource or a folder containing several resources. Studio matches imported Durty garments by gender, slot, model contents and texture contents. It skips conflicting matches.

**Review shop changes** lists the proposed fields for each variation. All rows start selected. Exclude any variations where you want to keep a zero price, unassigned store or empty restriction list. Use ↑ and ↓ to move, Space to toggle a row, and ← and → to change pages. Enter applies the selection. Esc cancels without editing the project. Ctrl+Z undoes the batch.

For a variation-by-variation preview, call MCP `recover_durty_shop` with `project` and `source`. Each proposed change lists zero-based item and variation indices and the fields to fill. Add a new `destination` to save a managed copy when there are changes. Older imports without Durty source information need a fresh import to qualify.

 **Mark reviewed** clears the warning while retaining the source choices. **Reopen review** restores it. Neither action changes exported flags.

Use **Mark matching settings** to select garments with the same category, imported switches and review status. In **Marked** mode, enable or disable the desired flags, then choose **Review marked settings**. Ctrl+Z undoes the review separately from flag edits. **Reopen marked reviews** returns those rows to the pending list. New imports retain unrecognized first-person mask references so different models stay distinct.

MCP `bulk_edit_project` accepts `reviewed_options` alongside `set_flags` and `clear_flags`. Set it to true to acknowledge imported settings or false to reopen them. Each selected garment must have imported settings. MCP applies the explicit selection even when switch lists differ.

To preview hair under a hat, mark the hair in **Outfit**, select a matching head prop and adjust **Garment → Fit & behaviour → Hair compression**. Positive compression flattens the crown of matching hair. Negative compression raises it. When several hats are visible, the highest numeric setting wins. Studio stores the opposite sign to the YMT expression. Durty’s saved HairCutValue takes priority over its hair switches, including explicit zero. **Test 50% hair compression** temporarily overrides the hat setting. Choose **Use hat settings** to restore it. This approximation does not reproduce the game’s full expression system.

To choose a first-person model, open **Outfit**, select **Cycle alternate** until the model is visible, then choose **Use shown alternate**. **Off** keeps the files without registering a first-person switch. **Automatic** uses the first alternate when available. Static FiveM resources follow the manifest. Missing models and conflicting first-person assignments appear in Checks. The first valid assignment for each garment is retained. MCP `edit_project` accepts `first_person_alt` with a one-based number or zero for Off.

In **Outfit**, mark one trigger garment, select the garment with numbered alternate models, use **Cycle alternate** to select a model and click **Link alternate to marked**. The base selection links alternate 1. Keep numbered files consecutive, for example jbib_000_u_1.ydd and jbib_000_u_2.ydd. Both garments must be components in different slots for the same gender. Use **Preview outfit switches** to check the selected outfit and hide-hair mask alternations. Use **Detach alternate** to remove the current numbered model from the project. Its rules are removed and higher rules follow their models as the slots shift. Undo restores the assignments. Unlink before merging or splitting a linked pair. Export requires add-on mode.

Head and eye props support first-person timecycle modifiers. Select the texture variation, choose a modifier or type a custom name, then set its intensity between 0.1 and 1.0. The viewport does not simulate the game's post-processing. Detaching a texture keeps the settings on the remaining variations. Identical texture bytes with different modifiers remain separate during merges.

## Single-player and RAGE Multiplayer

Choose **Load order** under **Other formats** to set the single-player DLC order in `setup2.xml`. Type a whole number and press Enter. An empty entry resets to 100. Durty imports preserve `SingleplayerSetupOrder`. With MCP, set `single_player_order` on a single-player preview or build to override the saved number for that request. RAGE MP keeps order 100.

Use **Build single-player DLC** or **Build RAGE MP DLC** in the project inspector. These build Legacy clothing add-ons, tattoos, badges and makeup replacements in a new directory. For projects containing only tattoos, badges or makeup, open Other tools or use F1 to choose alt:V, single-player or RAGE MP. The alt:V build lists each dictionary and registers overlay collections in stream.toml. RAGE MP and single-player packs store tattoo dictionaries in a dedicated nested RPF. Tattoo shop metadata is included for listed designs. Badges stay out of the shop. The other two include a separate overlay archive inside dlc.rpf. Single-player output includes a dlclist entry and a mods/update/x64/dlcpacks folder. RAGE MP uses client_packages/game_resources/dlcpacks. Both produce unencrypted RPF7 archives. The application leaves game installations untouched. Offline archive tests cannot establish how a particular client loads the pack.

## Mesh inspection

Middle-click a visible triangle to select its mesh in **Outfit**. Use **Prev mesh** and **Next mesh** to navigate by layer, drawable and shader. **Hide** excludes the selected mesh from rendering, picking and painting. **Solo** isolates it. **Show all** restores the full view. The preview treats each YDD geometry as a section and each imported OBJ as one section. Visibility affects the preview PNG and resets when the scene reloads. Project models and exported game files keep all geometry.

## Lighting

In **View tools → Camera and lighting**, choose **Lit** for normal shading, **Unlit** for texture colours, **Clay** for shape, **Normals** for surface directions or **UV grid** to see stretching. Red triangles in UV grid have missing coordinates. These modes keep alpha cutouts and affect viewport PNGs. Starting an edit from Clay, Normals or UV grid switches to Unlit until the edit ends.

**Load HDR** accepts a 2:1 Radiance HDR or OpenEXR environment up to 8192 × 4096 pixels. It lights the model and its specular reflections while preserving the selected PNG background. **Clear HDR** restores the last preset. Lighting stays with the open tab and resets on project reload.

## Bulk selection and reports

In an add-on project, choose **Issues → Remove all duplicates** to check the entire project, including rows outside the current filter. Review the count before confirming. Cleanup keeps the first occurrence and compares ordered textures, companion files, labels, groups, tags and behaviour settings. It protects garments used by saved outfits, including hidden layers, and skips garments with conditional links or custom mask assets. If a saved outfit cannot be read, repair it before continuing.

By default cleanup closes gaps, so export numbers can change. With **Keep slot IDs stable when deleting** enabled, eligible copies become blank drawables. Copies with more than 26 variations or tags excluding them from the build stay in place in this mode. Studio stops the edit if it would move a protected export ID. Ctrl+Z restores the original rows. Source files stay on disk.

**Batch → Inspect duplicate groups** compares model bytes across the project and groups matching gender, category and suffix. Use **Previous** and **Next** to review one group at a time in the library. For add-ons, **Remove exact copies in group** rechecks the marked group and asks for confirmation. Garments with different textures, labels, collection names, tags or imported settings stay separate. Ctrl+Z restores the removed rows. Run the inspector again after an edit to refresh the list.

Select a garment and choose **Batch → Find matching models** to review identical model files in the same category and gender. The results include the current garment, even when textures differ. Matching replaces the marks only when another copy is found. **Merge marked duplicates** checks fit, masks, physics, alternates, translations, imported settings, source groups and collections before asking for confirmation. Removal stops if it would shift a later reserved drawable ID. Add-on projects keep the merged variations together in Studio and split them on export. Replacement projects require at most 26 textures.

In the merge review, **Export mapping** (Ctrl+S) saves all pages to a new JSON file without applying the merge. The report includes selected variations from the retained garment, affected drawable IDs and saved outfit references. Rows and variation indices in the structured mappings start at zero. The review labels start at one. A model without an external texture has a null file. Check the appearance when its new slot gains an external texture.

MCP `preview_duplicate_merge` accepts `project`, `items` and `keep`. The same `offset` and `limit` apply to each of the three report arrays. Follow `next_offset` until it is null. MCP `merge_duplicate_models` takes `project`, a new `destination` folder, zero-based `items` and a `keep` row included in that selection. The kept row’s textures come first. Other distinct variations follow in project order. The returned `keep` is the row in the new project. The `impact` path points to the complete `merge-impact.json`. Keep IDs on remove reserves blank slots in add-on projects. The result separates reserved slots from removed rows.

Mark garments, then choose **Batch → Rename marked**. Enter a prefix such as Jacket to preview Jacket 001 through the last number in project order. Tab selects a language code. Enter applies the names in that language only. Ctrl+Z reverses the entire batch.

Press **Ctrl+D** to duplicate the selected garment or prop, or choose **F1 → Duplicate garment or prop**. The copy appears at the end, with a new source index. It shares the original file references until you replace them. Clothing switches stay with the original. Use **Ctrl+Z** to undo.

Use **F1 → Edit garment name** to give a garment a display name. Choose a language code such as `fr` for a translation. Search finds any translation or the original GTA filename.

**View marked** clears the search and shows every garment affected by a batch edit. Use Up and Down to move between marks. Ctrl+A leaves the selection unchanged in this view. **Show all** or Escape restores the full library without clearing marks.

Open **Batch edit → Browse project tags** to see every tag and its garment count. Select a tag to filter the library or search for `tag:Summer` with Ctrl+F. **Rename** changes that tag across the entire project, even when only some garments are marked. An existing destination tag merges with the renamed tag. Ctrl+Z restores the original names.

The clothing list shows a small 3D preview of each visible garment using its base model and first filled texture. A placeholder appears while the preview loads. **N/A** means the model could not be previewed. Select it for inspection or press F5 after fixing a source file. The library keeps up to 128 thumbnails per window.

Press Ctrl+F to filter the library. Click **Male** or **Female**, then **Clothing** or **Props** to narrow the list. Click an active filter again to release it. **Clear** or Esc resets the search. The count shows how many garments match.

Drag the library scrollbar from anywhere on its thumb. Click the empty track to jump to that position. The bar appears when the rows no longer fit.

Try `male blue tops` or `female p_head`. Words can match different fields in any order. Gender and game slot codes match exactly. For numbered assets, try `jbib003` to find `jbib_003` or `jbib-003`. Numbered searches include the model path, so a folder match can disappear when you save imported assets into managed storage. Use `tag:Summer street` to match a complete tag. F1 opens commands while your filter stays active.

Project-wide errors such as invalid makeup or tattoo artwork still block export. They stay in **Issues** without marking an unrelated garment. **Select blocked garments** appears only when a blocking finding links to a garment. To save the full JSON report, press F1 or Ctrl+K and choose **Save validation report**.

The library **Issues** count shows how many garments in the current results have a warning or error. A garment with several findings counts once. The project header counts individual findings, including project-wide advice.

**Mark results** or Ctrl+A replaces the marked set with the matches. With Issues enabled, only matching garments with issues are marked. Search Enter, Next, Previous and Shift-click ranges also respect the filter. Shift-click follows the order on screen and skips folded groups. If the starting garment is hidden, Shift-click marks just the clicked garment. Right-click a garment to set its group or optimize its textures without applying the change to other marked garments. Use **Optimize Marked Garments** in Textures for a batch. It keeps the viewport on the current garment so large selections remain editable. **Show marked layers** previews a selection that fits within the 32-layer limit, including body meshes. Use **Clear** to return to individual edits.

In **View tools → Camera and lighting**, select Studio, Soft, Rim or Contrast for fixed lighting. Choose Noon, Golden hour or Night and step by one hour to inspect highlights and colour shifts. This simulated day affects previews and renders only. Selecting a preset clears the HDR panorama.

On the viewport toolbar, choose **Front**, **Side** or **Back**. Press **R** to rotate a 3D garment once every 12 seconds. Press **R** again to pause, or drag to take control. Rotation starts off and can run alongside a motion clip. Ctrl+K also offers the opposite side view.

**View tools → Camera and lighting → Highlight missing maps** marks surfaces with unresolved diffuse, normal or specular references in pink and lists the map names. **Shared YTDs** searches up to 256 dictionaries in one chosen folder. Only unique internal names fill gaps. Choose the folder again after changing its files. Preview lookup stays local to the tab. Use **Attach YTD** for one garment or **To marked** for a selection, then save. This copies the entire matching dictionary. Existing variations, reserved garments, ambiguous diffuse names and matches spanning several dictionaries are skipped. MCP supports the same matching through bulk_edit_project with shared_ytd_folder as the only edit.

**Change LOD** cycles through the selected model’s detail levels and shows triangle and vertex counts for each one. Click a numbered level to jump directly to it. **Auto LOD** uses zoom to select the nearest available detail for each drawable in the outfit. Lower numbers mean more detail. While painting, the current geometry stays fixed. MCP `inspect_drawable` returns the same counts in `lod_stats`.

Open **Garment** (Ctrl+1), **Textures** (Ctrl+4), **Outfit** (Ctrl+2) or **Issues** (Ctrl+3). Use Ctrl+5 for **Project** and Ctrl+6 for **Batch**. Opening a panel restores the inspector when the preview is expanded.

Search with Ctrl+F using category names such as Tops or Shoes, or game codes such as jbib or feet. In **Batch**, **Add tag**, **Remove tag**, **Set group** and **Flip gender** apply to marked garments or the active garment when nothing is marked. Press Enter to apply text or Escape to cancel. A bulk edit is one undo step. Use the relevant garment controls to modify hair, heel, timecycle and conditional behavior. Linked garments need matching genders.

Choose **Project → Resource report** or find it with Ctrl+K. The local JSON compares open tabs including unsaved edits. It lists asset paths, byte sizes and missing files, and groups conflicts by resource name, collection, streamed model, texture, physics file and clothing slot. It also checks makeup slots, tattoo and badge presets, overlay dictionaries and tattoo shop IDs. Clothing names include the extra drawables generated for more than 26 variations. Shared source model names are informational. Check the paths before sharing.

For saved projects, call MCP `resource_report` with a `resources` array of up to 64 distinct projects. Each entry takes a `project` path and an optional planned FiveM resource `name`. Without a name, the report uses the project filename stem. Use `next_offset` as the next request's `offset` until it is null. The default page contains up to 100 findings and the maximum is 500. This read-only comparison checks project exports against each other. The default `view` is `duplicates`. Choose `"view":"assets"` to list files by project and descending size, or `"view":"missing"` to find missing and unreadable files. Each row in `assets` contains a zero-based `project_index` into `projects`, a path, a byte count and an error if reading failed. Keep the same view when paging. Use `check_server` to compare a planned export with an existing resources directory.

## Export size, compression and mipmaps

Choose **Textures → Encoding, UVs and specular → YTD format & custom size** for one YTD, or **View YDD textures** and select a name before opening **YDD format & custom size**. Choose **Exact size**, type the width, press Tab, type the height and press Enter. Escape cancels. Exact sizing can change the aspect ratio. **Auto size** returns to the usual limits.

For proportional downsizing, choose a 512, 1024 or 2048 pixel ceiling and **Limit on export** for a variation or **Limit selected model** for the displayed base or alternate YDD. **Limit selected** overrides that model’s ceiling for one embedded texture. **Use default** clears that override. **Reset sizes** clears proportional limits on the selected model and its entries. Explicit dimensions still take priority. The source and supplied Enhanced assets stay unchanged.


The editor supports padded rows in Legacy 32-bit YTD and embedded YDD textures. Painting at the original resolution preserves padding and neighboring textures.

**Viewing textures** supports BC1 (DXT1), BC2 (DXT3), BC3 (DXT5), BC4 (ATI1), BC5 (ATI2), BC7, BGRA8888, BGRX8888, ARGB1555, A8, RGBA8888 and L8 in YTD files and embedded YDD dictionaries. A8 uses white with the stored opacity. L8 and BC4 display as greyscale. BC5 displays red and green. Unedited textures keep their original data.

**Optimisation** uses DXT1 for opaque entries and DXT5 for entries with transparency. A resize leaves entries already within their limits alone. Use Auto DXT to convert without resizing. Explicit DXT1 loses smooth transparency. A YTD setting affects every entry in that variation.

In **Textures**, set the format, dimensions or mip count on one variation. **Copy to marked · same slot** applies those choices to the same variation number on each marked garment. **All YTDs** covers the marked garments or the current garment when none are marked. It skips reserved slots and loose images. For embedded textures, select the base model or an alternate before setting its format, dimensions or mip count. **Copy to marked · same name** targets the same model slot on each marked garment. A missing or ambiguous match cancels the copy. Unset fields keep their existing values. Undo restores the batch in one step.

After replacing a model, run **Check project**. If a texture name is missing or ambiguous, restore the original YDD or use **F1 → Repair texture overrides**. Repair removes unmatched size and encoding settings from the current garment and its alternates. With marks, it applies to all marked garments. Ctrl+Z undoes the batch.

MCP `set_texture_encoding` saves export choices to a new managed copy. See [batch texture settings](docs/mcp.md#batch-texture-settings).

**Auto DXT** uses DXT1 for opaque entries and DXT5 when any pixel has transparency. Enable it for a garment or marked selection in Textures. It covers Legacy base and alternate YDDs and YTD variations. Supplied Enhanced files keep their formats. If an unsupported format prevents checking for overlapping pixels, automatic compression leaves that buffer and later buffers in the same dictionary unchanged. Explicit formats take priority. Durty v5 automatic compression enables this setting for imported garments and future clothing imports.

Use **F1 → Toggle Auto DXT on import** to change the default for new garments. Existing garments keep their settings. MCP supports `auto_compress_imports` on `create_project` and `edit_project`.

**Default** follows the garment setting and otherwise retains the source format. **Auto mips** adjusts the existing chain when downsizing. Explicit counts include the base image and stop at the smallest valid mip. **Reset encoding** clears exact dimensions, compression and mip choices. Proportional ceilings stay in place.

Larger textures can expand the graphics pages. If the result cannot fit safely within the resource layout or the 256 MiB resource limit, export stops. Choose smaller dimensions or a more compact format.

## Export original models and textures in bulk

Use the JSONL index to match files back to the project. Each row includes the zero-based project item, collection, drawable ID, gender, slot and reservation status. Variation rows include `texture_label` when a label is available. For PNG and DDS exports, `name` identifies the texture dictionary entry. Two entries can share a variation label and still have different names.

Choose **Batch → Export originals → All source files** to copy the current garment or all marked garments. Each folder includes its base and alternate YDDs, YTD variations, any YLD physics file and custom first-person mask assets. The `assets.jsonl` index maps the numbered files to source names, collections, drawable IDs and variation positions. In MCP, set `"include_related": true` on `export_models`.

For models alone, choose **Batch → Export originals → YDD** or search Ctrl+K for **Export original YDD models**. The `models.jsonl` index maps numbered files to their source names. For MCP, use `export_models` with a `project`, an unused `destination` directory and a list of zero-based `items`.

Choose **Batch → Export originals → YTD** to copy intact texture dictionaries for marked garments or the current garment. This preserves compression, mipmaps and all entries together. The `textures.jsonl` index records each variation’s zero-based position and whether the slot is reserved. In MCP, use `export_textures` with `"format": "ytd"`, a project, a new destination and the selected item indices.

To extract individual images, mark garments in the library. Open **Batch → Export originals**, choose **PNG** or **DDS**, then enter a new folder name. With no marks the export uses the current garment. Ctrl+K also finds **Export source textures**.

Each garment gets its own folder with numbered entries from its base model, alternate models and texture dictionaries. The export reads the saved source assets, so apply any pending edits first. DDS preserves supported source compression and complete mip levels. The export cancels as a unit if a source cannot be read.

The `textures.jsonl` index maps each output file to its original entry name, garment, source filename and position. Item and variation indices start at zero. Garment folder numbers and alternate numbers start at one. For MCP call `export_textures` with a project path, a new destination, an array of zero-based `items` and `format` set to `png` or `dds`.

## DDS export

Open **Textures** and choose **View YTD textures** or **View YDD textures**. Select an entry by name. **Export DDS** reads the current YTD. **Export embedded DDS** reads the selected YDD. In the layer editor, **Export original DDS** excludes pending layer edits. Apply the layers to a new dictionary first to include them. The exporter copies compressed blocks or raw texels and keeps complete mip levels. A message reports truncated chains when an allocation ends before the declared last mip.

## Skeletal and UV animation

In-place animation previews fit the posed mesh. Root motion and heel measurement views keep the camera anchored so movement stays visible.

Use **Ctrl+K → Load OBJ frame sequence** to select a folder of `frame_*.obj` meshes. Trailing frame numbers sort numerically, so 2 comes before 10 with or without zero padding. Use **Previous OBJ frame** and **Next OBJ frame** to step through the loop, then **Close OBJ frame sequence** to return to the garment. Normal playback targets 24 frames per second.

Open **Motion** on the viewport toolbar with a rigged Legacy model or layered outfit. The speed button beside Play cycles through half, quarter, double and normal speed. Use **Ctrl+K** and search for **Animation speed** to select a rate directly. This changes preview timing for skeletal motion, UV animation and OBJ sequences. It leaves the source clip unchanged. **Load YCD or XML** accepts a Legacy YCD animation dictionary (RSC7 version 46) or a CodeWalker ClipDictionary export (.ycd.xml, up to 32 MiB). It prefers the first clip targeting bones that influence visible vertices, their parents, or a compatible UV material. If none match, it falls back to skeleton tags so you can inspect other clips. Use **Play motion**, the clip selectors and the 5% controls to inspect a pose. **Unload** restores the built-in pose controls. This supports skeletal translation, rotation and scale. Use **Follow root motion** on supported clips to include root translation and rotation. Facial channels require matching nonzero rig tags. For animated clothing textures, the model needs a shader with globalAnimUV rows and the clip needs UV tracks. Single-target clips bind automatically. Tracks 17 and 18 move the texture and the corresponding paint coordinates. For clips with multiple UV targets, use **Material →** to select the layer, drawable and shader. Cycle **Target →** to assign a track ID or return that material to Static. These assignments last for the current preview and reset on model reload or when loading a new animation library. For a Legacy version 25 YED, choose **Load face map** and open the dictionary. Studio selects the expression with the most matching facial channels and rig tags. Use **Prev** and **Next** to try other compatible expressions. When several Euler controls drive one joint, Studio adds their angles before rotating it. This approximates the motion in Legacy ambient expressions. Direct bindings can send translation and rotation to different bones. To create a manual JSON map, select **Face template**. The template fills matching tags automatically. When loading on a different rig, missing numeric targets can resolve by unique bone name. In the JSON, replace each desired null target in bindings with a nonzero numeric tag from rig_tags. Leave unused rows empty. Choose **Load face map** and scrub the clip to inspect it. Manual JSON binding targets must be unique. **Clear face map** restores direct tags. The map stays loaded while browsing the current library. Compatible clips reuse it and remember their selected expression. Unmatched clips use direct tags. Loading another library or unloading the current one clears the map. The mapping applies motion directly and does not implement the game’s expression graph.

## First-person masks

Mark compatible garments and open the source garment in Outfit. **Model** keeps each existing offset and uses the source offset for new assignments. **Offset** requires a model on every marked garment. **Both** copies the full assignment. F1 also offers **Clear marked first person masks**. Undo reverses the batch together. MCP bulk_edit_project accepts mask_edit (model, offset, both or clear) and a zero-based mask_source for copy operations.

When importing a Durty v5 project, include the custom first-person model’s matching `.ydr` and `.ytyp` files in the selected asset folder or project ZIP. For example, `studio_visor` needs `studio_visor.ydr`. Studio looks for `studio_visor.ytyp` first. If it is absent, Studio looks for a single Legacy YTYP declaring that model. Multiple masks can share the same dictionary and manifest registration. Include the texture dictionary named by the archetype if it uses external textures. Studio checks the archetype and leaves ambiguous or missing references pending in **Behavior**. Review the files and adjust the default zero offset before export.

Select an add-on mask, undershirt, hat or glasses and open **Outfit**. Press F1 and search for “first person mask” to set, import or clear the model. Choose **Presets** for the 13 [documented stock models](https://docs.gta.clothing/game-mechanics/prop-mask-models), use **Name** to enter an existing game archetype or **Import mask** to select an authored YDR, a matching YTYP and an optional YTD together. The YDR filename stem identifies the model. Adjust the XYZ offsets in 0.01 increments. Custom masks travel with project snapshots and project ZIPs. FiveM and alt:V export their assets and register the archetype. Single-player and RAGE Multiplayer mount a separate mask archive for Legacy YDR version 165, YTYP version 2 and optional YTD version 13. All four exporters check that the Legacy base archetype references the selected drawable and any required texture dictionary. Durty imports recognize exact stock names in FpsPropModel and start at zero offset. Other reference formats require manual selection. Actual camera alignment requires checking the target environment.

## Shop catalogs and translations

Choose **Tools → Project panel → Tools → Export catalogue** or search for it with Ctrl+K. Use the same project name and item order that you plan to build. The new folder contains three types of files.

Enable **Inspector** on a FiveM build or set `inspector: true` in MCP build and preview commands to include **clothes-info.json** for garments and **tattoos-info.json** for tattoos. Clothing rows list packed paths, collection and local IDs, tags, labels, shop fields and reservations. The warnings array covers staged pack verification. Tattoo rows include unlisted designs. Review these files before sharing the folder. They are omitted by default through MCP.

- **catalog.json** lists FiveM collection names, local drawable IDs, component or prop IDs, variation counts and tattoo presets. Its garment labels are integration keys for your own shop. Use each garment’s **variations** array for selectable colors. Each entry carries the original zero-based texture ID, price, store key and restrictions. Missing prices and stores are null. Treat null restrictions as unreadable and review before listing. Reserved drawables have **reserved** set to true and no choices. **textureCount** includes reserved color positions.
- **translations.json** maps the label keys to asset fingerprints and editable names. Keep each fingerprint intact. Edit the names, for example `{"en":"Summer jacket","fr":"Veste d'été"}`. Use lowercase language codes such as en, fr or pt-br.
- **labels-en.gxt2** and other GXT2 files contain one text table per language with an English fallback. These are standalone outputs. The app leaves your game and server configuration untouched.

Choose **Import translations**, select the edited translations.json, then save the project. Export the catalog again into a new folder to generate the updated text tables. If assignments changed, refresh the catalog before translating. Project packages retain translated names.

## Makeup replacements

Use **Makeup folder** in setup or **F1 → Add makeup to project** to select a folder containing Legacy YTDs, transparent PNGs or supported DDS artwork. Use one file per slot, such as `mp_fm_faov_eyebrowm_006.png`. Images must have power-of-two dimensions from 4 to 4096. The app converts artwork to BC3 and keeps existing YTDs intact. Review replacements and save to keep local copies. Ctrl+Z undoes the entire import. MCP `edit_makeup` accepts the same folders.

Use **F1 → Assign makeup file** to choose artwork and then an existing `mp_fm_faov_*.ytd` slot. Transparent PNG and DDS artwork must match the template dimensions. A source YTD must contain exactly one diffuse entry matching the target slot. Studio preserves that dictionary byte for byte.

To repair a missing or damaged makeup dictionary, press **F8** and choose **Replace YTD** for the affected slot. A backup can have a different filename if its diffuse entry matches. Close any editor writing to the backup, choose a YTD up to 256 MiB and confirm the replacement. You can undo the change. The original files stay untouched.

MCP `edit_makeup` takes a new `destination`, an optional source `project` and exactly one of `folder`, `assignments` or `remove`. Use the full YTD filename for `remove`. The following arguments assign two files in a single revision. A duplicate target or invalid file cancels the batch.

```json
{
  "project": "C:/Packs/Original/pack.vcloth",
  "destination": "C:/Packs/Revision",
  "assignments": [
    {"source": "C:/Art/day.png", "template": "C:/Slots/mp_fm_faov_eyebrowm_006.ytd"},
    {"source": "C:/Art/night.dds", "template": "C:/Slots/mp_fm_faov_eyebrowm_007.ytd"}
  ]
}
```

The source project stays unchanged. These managed assets support standalone or mixed resources and project or resource ZIPs. For paired builds supply a separate Enhanced dictionary for every makeup slot, named after the target slot. Studio copies the supplied files without converting or certifying their edition. Split FiveM clothing builds write one separate `<name>_makeup` resource alongside the collections. Paired builds include a copy for each edition. The name prefix is limited to 41 characters.

Select a head with a Legacy skin YTD and choose **F1 → Preview makeup layer**. Pick a transparent PNG or a matching mp_fm_faov_*.ytd dictionary. The preview blends up to eight layers in order on the current skin entry, preserving skin alpha. The layer list opens in **Project → Tools** with the top layer first. Use **Hide** or **Show** to compare a layer, **−** and **+** to adjust opacity in 10% steps, and **Up**, **Down** or **Remove** to change the stack. F1 also provides top-layer controls. **Save preview PNG** captures the result. **Remove last makeup layer** removes the current top layer. Switching models, skin dictionaries or entries pauses the preview. Return to the original head, dictionary and entry to resume. Studio offers to save unsaved layers before replacing the stack, closing its tab or exiting. Cancel either prompt to keep editing. Reloading or restoring a clothing project retains the stack in its tab. The editable stack is separate from clothing project saves and builds. This previews the selected mesh UVs without game-specific tinting or facial deformation.

**Save makeup stack** creates a portable `.vmakeup` file with lossless PNG copies of each layer and its name, order, visibility and opacity. Choose a head with a skin YTD and use **Open makeup stack** to restore it or try it on a different head. A stack contains no head model or skin. Original layer files are unnecessary after saving. Opening a stack asks before replacing existing preview layers.

**Export makeup layers PNG** saves just the visible layers on transparency at the dimensions of the largest visible layer. **Build makeup layers** fits them to an existing Legacy overlay dictionary and writes a separate FiveM replacement resource. The selected YTD sets the slot name and resolution. Visibility, opacity and stacking order apply to both exports. Choose a new output path to preserve existing files.

**Build makeup from PNG folder or DDS images** in F1 creates Legacy BC3 dictionaries and a resource from transparent PNG or supported DDS images named after existing slots, such as mp_fm_faov_eyebrowm_006.png. Use power-of-two dimensions from 4 to 4096. Only matching PNG and DDS images directly inside the chosen folder are included. MCP makeup_folder accepts both formats through the existing png_only action. Each generated dictionary contains just the diffuse texture. Use the template workflow below to retain other entries. The app cannot verify whether a given slot exists in your game.

Press F1 and choose **Extract makeup folder**. Select a folder containing Legacy mp_fm_faov_*.ytd files and choose a new folder for editable PNGs and template copies. Edit PNGs at their original size with transparency. Keep each matching YTD beside its PNG. **Build makeup folder** creates a new FiveM replacement resource. Unchanged images keep their original dictionaries byte for byte. Duplicate names or missing pairs stop the build. MCP makeup_folder accepts source, destination and action (extract or build).

Use **Tools → Makeup from PNG** with an existing Legacy mp_fm_faov_*.ytd and a transparent PNG matching its diffuse texture dimensions. Select a new output folder. This replaces a known overlay slot and keeps the source YTD intact. **Build ped or makeup** also accepts already prepared replacement dictionaries. It also packages ped decorations such as tattoos from overlay XML. See [custom assets](docs/custom-assets.md).

## Replace embedded artwork

In Textures, list embedded textures for the base or alternate YDD. Choose **Replace selected** for one PNG, JPEG or DDS. Choose **Replace by name** to select several images named after dictionary entries. Keep numbered exports such as `texture_001.png` beside their original `names.json`. Save to a new YDD. Undo returns to the previous model.

## Embedded texture edits over MCP

Use `inspect_drawable` to list YDD names in `embedded`. The MCP tools `inspect_drawable`, `preview_item`, `uv_template` and `export_turntable` accept a zero-based `alternate` and `lod`. Omit `alternate` for the base model. To select a YTD use `texture` for previews or `variation` for turntables, with `entry` for the texture inside it. Use `export_textures` to see alternate entries in `textures.jsonl`. Pass `embedded_textures` to `edit_project` with the project, item and a new destination. Each entry takes an exact `name` and an image `path`, a `new_name`, or both. For example, `"embedded_textures":[{"name":"normal","new_name":"jacket_normal"}]` updates the Legacy YDD dictionary and linked shader references. In the desktop app, select the embedded texture, choose **Rename embedded texture**, type the new name, then press Enter and save a new YDD. Ctrl+Z restores the previous model. Omit `alternate` for the base model or supply a zero-based alternate index. All changes are saved together in a new managed revision.

In **Issues**, use **Mute tips for this garment** to silence embedded map size advice and YTD size, power-of-two and missing mipmap suggestions. The list refreshes automatically. Studio imports this preference from grzy `IgnoreWarnings`. Broken files, invalid mipmaps and blocking issues stay visible.

Multi-add-on grzy imports use the saved project name and original add-on number for each collection. For example, selecting only the third add-on from City Pack keeps `city_pack_03`. Missing names default to `grzy`. Studio replaces unsupported characters with underscores and shortens long names to fit 48 characters. A single add-on uses the normal build name.

## Separate FiveM resources

Use **Build separate collections** from Project or the command palette. Choose a new parent folder. Each independent collection gets its own resource folder and manifest. Male and female garments sharing a collection stay together. Legacy tattoos use an additional resource. Collections connected by switches or mask and hair rules stay together in the first linked collection’s folder. MCP accepts `split_collections: true` on `build_project`, `preview_build` and `preview_file`.

Enable **Group folders** in Project to organize FiveM clothing by gender, group and slot, for example `stream/[female]/Police/Patrol/jbib`. Use either slash direction for nested groups. MCP accepts `group_folders: true` when creating a project, previewing or building.

When all imported models use the gender and category folder structure, Studio restores the nested group names and enables group folders in an empty add-on project. Importing into an existing project keeps its export preference. Drawable IDs take precedence over alphabetical folder names.

## Repair missing project assets

If files move while you are editing, press **Ctrl+K** and choose **Locate missing assets**. Select the moved `.assets` folder or the folders containing replacement files. The editor keeps unsaved edits and existing files. A missing or ambiguous match cancels the entire repair. Review the preview and press **Ctrl+S** to save or **Ctrl+Z** to undo.

For **linked projects** with repeated filenames, select the one folder that now contains all the missing subfolders. For example, if `suppliers/north/model.ydd` and `suppliers/south/model.ydd` moved to `new-suppliers`, choose `new-suppliers`. Studio looks for both `north/model.ydd` and `south/model.ydd` there. Missing branches cancel the repair. MCP `repair_project` accepts that same folder as `source`.

When opening a damaged project, choose the moved .assets folder alone, or hold Ctrl to select multiple replacement folders. Search up to 64 separate folders. Each search includes subfolders, so avoid selecting a folder together with its parent. In MCP, call `repair_project` with `project` and `source` for a preview including the relinked reference count and first 100 audit findings. Use `additional_sources` for an array of extra replacement folders. Add `destination` to write a new managed project. Existing files take precedence. A moved asset tree preserves revision paths. For loose files, names must be unique even when only ASCII letter case differs. If a folder has missing or ambiguous matches, choose another folder in the same recovery dialog. Check the audit before building because matching names alone cannot confirm the original artwork.

Both Durty recovery commands check matching model bytes across all detected resources. Conflicting assignments stay pending. A matched Legacy and Enhanced pair counts once. MCP reports the number of resources scanned in `report.resources`.

## Recover tattoos from a FiveM export

Select a saved tattoo with **Select** or **1–9**. Press **C** to cycle through front, right, back, left and the zone default. Press **G** to edit the shop update group. Enter a GTA group token such as `ARM_LEFT_UPPER` or paste it with **Ctrl+V**. Press **Enter** to apply, **Esc** to cancel or choose **Zone default** to remove the override. Choose **Update** (**U**) and save the project. Imported Durty designs show the original numeric facing and update group for reference. The project keeps these as `durty_facing` and `durty_update_group` even after edits. Unknown codes use zone defaults on export unless overridden.

Studio preserves tattoo shop camera facing and update group when importing a resource. Changing the body zone resets both to the new zone defaults. MCP `edit_tattoo` accepts `facing` and `update_group` overrides.

Choose **Import tattoo folder** and select the folder containing the resource manifest. Studio reads registered tattoo presets and shop settings without adding clothing. Save to keep local artwork and YTD copies. MCP accepts the same resource in `edit_tattoo.folder`. Omit PNG defaults when importing registered presets. Full Durty v5 imports accept unlocked PNG tattoos and badges. Change the type in the tattoo editor or set `badge: true` with MCP `edit_tattoo`. Badges export as `TYPE_BADGE` and stay out of tattoo shops. Switching back to Tattoo leaves shop registration off until enabled. **Game tint** preserves the overlay’s usesTintColor flag. MCP accepts `uses_tint_color` on `edit_tattoo`. The actual colour depends on the game. Studio generates dictionaries and leaves shop registration off. Clothing-only selection excludes tattoos. Facial overlays still require separate handling.

**Build makeup folder** accepts saved layer stacks named for existing facial overlay slots, such as `mp_fm_faov_eyebrowm_006.vmakeup`. Include a matching YTD to preserve template dimensions. Otherwise the largest visible layer determines the new BC3 dictionary size. Use one PNG or one stack per slot. MCP uses `makeup_folder` with action `build`.

### Keep garments in the preview

Use **View tools** to toggle **Wireframe**. You can change it while the next pinned outfit loads. The new frame uses your latest choice.

With default character files installed, use the arrows beside a body part in **Outfit → Layers** to change its appearance. The viewer keeps your chosen variant while you browse garments with a preview pin.

Choose a garment and its texture, then open **Outfit → Layers**. Click **Keep in preview** beside **Mark**. The same pin control is available under **View**. Browse other garments to see them together. Pins stay separate from marks used by bulk edits and exports. Use **Unpin garment** on the original row or press F1 and search for **Clear preview pins**. Save the project to keep the changes. Imported grzy Keep preview flags start on the first available texture, skipping leading reserved slots. If you remove a pinned texture, the pin moves to the first remaining unreserved variation when available. When you split a garment, its pin follows the same texture to the new drawable. If two garments have different variations pinned, unpin one before merging them. Exact duplicate cleanup keeps rows with different pins or variation names. Loading an outfit shows its own saved layers.
In Outfit, use Hide, Select, Unpin or the texture arrows on pinned layers. If a pin fails, the warning offers to unpin that row. Failed pins are skipped independently. The viewport fits up to 32 layers including body meshes and the active garment. Hide or unpin layers to make room for additional ones. Selecting the damaged model itself still requires repairing or replacing it.

### Recover local projects through MCP

Call `list_project_backups` with the original `project` path, even if the current manifest is damaged. Depth 0 is the unsaved draft, 1 is the previous save and 2–5 are older saves. The timestamp reports when the backup file was written. Pass the chosen `depth` and `sha256` with the same `project` and a new `destination` folder to `restore_project_backup`. If saves have rotated, list them again. Recovery creates a managed pack.vcloth and copies the referenced assets. The digest identifies the manifest only. External files must still be available and may have changed since the save.
If a project cannot open, the desktop editor checks up to five previous saves and offers the newest one whose manifest and asset paths load successfully. Choose Save snapshot to keep a separate copy. F1 → Restore autosaved draft also loads an older draft into the active tab if one exists. Save explicitly to keep it.
When loading a preview, the editor checks the model, selected texture and shared dictionaries before reusing decoded layers. On supported Windows drives it checks file IDs and change numbers as well as file sizes and modification times. Saved thumbnails use the same checks when read from disk. Press F5 to refresh an already open preview or to force a reload on drives without change numbers.

### First-person equip effects

For add-on hats, glasses, masks, legs or undershirts, open **Outfit → Rules** and choose **Put on** or **Take off**. Enter the timecycle name, intensity from 0 to 1, duration and delay in seconds. Tab and Shift+Tab move between fields. Delete clears a field, Enter applies, and Esc cancels. Remove clears only the selected effect. Turning off the equip toggle clears both custom effects. Turning it on again uses the default blink.

MCP bulk_edit_project accepts equip_effects with put_on and/or take_off objects containing name, intensity, duration and delay. Omit equip_blink when setting custom values. The project stores these values and FiveM porting reads them from first-person asset metadata.

### FiveM resource size cap

Open **FiveM resource size cap** beside the build options and enter a limit
in MB. Leave the field blank to disable the cap. The setting applies to
FiveM builds and resource ZIP exports. MCP callers can set or override
`resource_size_cap_bytes` in `preview_build`, `preview_file`,
`build_project`, and `export_resource_zip`.

The cap counts the uncompressed bytes of every file in each deployable
resource, including its manifest. If the build fits, it keeps the usual
layout. When it exceeds the cap, the output becomes a deployment folder
containing the main resource and numbered sibling resources such as
`gear_assets_01`. The main resource retains the clothing metadata and
overlays. Each drawable moves together with its textures, alternate models,
and physics file. A drawable or main resource that cannot fit blocks the
whole build before publication.

Paired Legacy and Enhanced builds apply the cap independently to the files
of each edition. Use the root `INSTALL.md` to deploy and start the full
resource set for the matching edition. Collection names, drawable IDs, and
asset basenames are preserved. FiveM runtime loading of the split set still
needs validation on the intended server and client.

Size splitting is available in FiveM add-on mode with the inspector disabled.
Replacement builds, `split_collections`, and other export targets do not
support the cap. Import ZIP opens complete split exports that include the vClothTool split index.
Paired ZIPs open Legacy for editing and keep the matching Enhanced files.
Older split exports need to be exported again to include the index. ZIP import
does not verify that the combined deployment loads in FiveM.
