# vClothTool MCP server

## Find a saved outfit

Call `list_outfits` with the saved `project` path. It returns `total` and an `outfits` array sorted by name. Pass a row’s `path` as `outfit` to `preview_outfit` or `export_outfit_turntable` with the same project. The default page contains up to 100 looks. Set `limit` from 1 to 500 and pass `next_offset` as `offset` until it returns null. Listing leaves the project untouched. Preview checks whether the outfit’s garments still resolve.

Set `include_gaps` to true on `list_outfits` to check the returned page against saved garments. Each row gains `garment_count` and a `missing` array of labels. This optional check reads the preset and resolves its assets.

By default, `preview_outfit` and `export_outfit_turntable` require every garment to resolve. Set `available_only` to true to skip missing garments without writing to the look. At least one garment must resolve. When the active garment is missing, Studio prefers a visible remaining garment and resets the active alternate, texture entry and detail level.

## Desktop connection

Choose **Start MCP** to listen on an ephemeral loopback port. Copy the private client configuration with **Copy MCP settings**. The /mcp endpoint requires a bearer token and rejects browser-origin requests. The token and port change on restart. Stop the listener when done. The enabled tools can read and write local files with your user permissions.

## Stdio connection

Launch the executable with `--mcp` from a trusted MCP client. Example configuration for clients that use `mcpServers` follows. Change the executable path to match your installation.

```json
{
  "mcpServers": {
    "vclothtool": {
      "command": "C:/Tools/vClothTool/vclothtool.exe",
      "args": ["--mcp"]
    }
  }
}
```

The client communicates over stdin and stdout using one JSON-RPC message per line. The server runs with your filesystem access and opens no listening port. Use absolute local paths and trusted project files. The tools read saved snapshots independently of any open editor window. Review client approvals for operations that write files.

Every `project` argument accepts a saved .vcloth path or a folder containing exactly one .vcloth file. When a folder contains multiple projects, specify the file.

## Example workflow

1. Call `import_project` with `{"source":"D:/clothes","destination":"D:/work/collection","gender":"female","addon":true}`. The destination must be new and its parent must exist. The scanner uses male or female as the fallback gender. The response includes the path to the new pack.vcloth file, item count and scanner warnings. Use false for replacement mode.
2. Call `inspect_project` with `{"project":"D:/work/collection/pack.vcloth"}` to see the ordered items and attached assets. Pass the same arguments to `check_project` for validation findings and a valid flag. An empty project also fails validation.
3. Call `preview_item` with `{"project":"D:/work/collection/pack.vcloth","item":0,"texture":0}`. Indices start at zero. Omit texture to use the first available texture or render without an attached texture. The result is an inline PNG, defaulting to 512 × 512 with a transparent background. Set `width` and `height` independently from 128 to 2048, or `transparent: false` for a background.
4. Call `preview_build` with `{"project":"D:/work/collection/pack.vcloth","name":"summer_pack","target":"fivem","limit":100}`. It stages the full export in temporary storage and returns relative paths, byte counts, SHA-256 hashes, warnings, counts and a `preview_id`. Pass that ID and `next_offset` as `offset` for each subsequent page until the offset is null. Page sizes range from 1 to 500 and default to 100. Start a new first page or pass `refresh: true` after editing assets to stage a fresh export.
5. Call `build_project` with `{"project":"D:/work/collection/pack.vcloth","output":"D:/exports","name":"summer_pack"}`. This runs validation again and exports a Legacy resource into D:/exports/summer_pack. Fatal findings or an existing resource directory block the export. The tool returns the output path and warnings. Deployment remains a separate step.

In `check_project` findings and exported validation reports, `project_level: true` identifies project-wide checks such as makeup, tattoo and conditional-switch configuration. Ignore `item` for those entries. The numeric field remains for compatibility. Garment findings omit `project_level` and keep their original row indices for subset reports. A project-wide fatal finding still blocks the build. Start a fresh check if a report ID from an older build no longer resolves.

Text results contain JSON. A tool failure returns `isError: true` with a readable error message.

Use `tattoo_outputs` in `create_project` to select companion files for listed tattoos. The array accepts `xn_qb`, `illenium`, `esx`, `rcore` and `menyoo`. For example, `["rcore","esx"]` writes both rcore files and the ESX snippet. An empty array keeps GTA shop metadata and skips the optional files. Use the same field in `preview_build`, `preview_file` or `build_project` to override the saved selection for one export.

Set `review_duplicates` to true in `create_project` to review matching models on desktop import. Omit it to inherit the template preference.

Use `check_server` with `project`, `source` (local resources folder) and `name` (export name). Set `split_collections` to match the build. Supply `enhanced_folder` for paired files. With only `enhanced: true`, Enhanced sizes are estimates. The scan reads all matching files, including inactive resources, without connecting to FiveM or changing the folder.

Create an outfit with `save_outfit`. The destination must be a new file. Set `floor` for the desktop fitting grid or specify `pinned_floor` in model coordinates to enable and lock it. Set `highlight_missing` to flag unresolved maps. Image exports omit the grid.

This saves garment 0 with garment 2 hidden and ready to show in the desktop app.

```json
{
  "project": "D:/work/collection/pack.vcloth",
  "destination": "D:/looks/summer.voutfit",
  "item": 0,
  "texture": 0,
  "layers": [{"item": 2, "texture": 1, "hidden": true}],
  "camera": [0.35, 0.1, 1.2],
  "pan": [0, 0],
  "render_mode": "Lit"
}
```

Use up to 31 distinct additional garments. Camera values are yaw and pitch in radians followed by zoom. Optional switches include `wire`, `skeleton` and `preview_rules`. The preset references the project assets by content. A model renamed within the same slot and collection still resolves if its bytes match. Replaced assets need a new preset.

For the active garment, `alternate` and `entry` select a zero-based alternate model and texture dictionary entry. Omit `alternate` for the base model. Set `lod` to an available level from 0 through 3 or omit it for automatic detail. The optional switches `flat_maps`, `only_active`, `heel`, `hair`, `tint` and `reduce_clipping` use the desktop fitting controls.

Choose `lighting` from `Studio`, `Soft`, `Contrast` and `Rim`, or set `hour` to an integer from 0 through 23. A local 2:1 HDR or OpenEXR file supplied as `panorama` embeds the lighting samples in the preset. The original panorama file is unnecessary when reopening it.

Add `bodies` to embed local YDD or OBJ fitting meshes. Each mesh can have its own list of YTD, PNG, DDS or JPEG textures. The zero-based `texture` choice defaults to the first file. Use `hidden` to keep a body part available without showing it. The preset holds up to 64 body parts and 32 visible meshes including garments. Each embedded file can use up to 128 MiB, with 512 MiB total for body assets.

```json
{
  "project": "D:/work/collection/pack.vcloth",
  "destination": "D:/looks/fitted.voutfit",
  "item": 0,
  "bodies": [
    {"model": "D:/fit/torso.obj", "textures": ["D:/fit/a.png", "D:/fit/b.png"], "texture": 1},
    {"model": "D:/fit/head.ydd", "hidden": true}
  ]
}
```

For a complete outfit, call `preview_outfit` with `{"project":"D:/work/collection/pack.vcloth","outfit":"D:/looks/summer.voutfit","size":1024,"transparent":true}`. The CPU renderer returns an inline square PNG using the saved camera, lighting, visible layers and variations. Size defaults to 512 and accepts integers from 128 to 2048. Omit `transparent` for a dark background. The project must contain the matching models and textures. Missing or ambiguous matches return an error.

## Edit an existing FiveM resource

Use `import_project` with the resource root as `source`. Omit `addon` to detect base-game freemode replacements, or set it explicitly to override detection. Loose clothing defaults to add-on mode. Paired imports use the Legacy filenames and require managed copies. Static manifests enable recovery of supported local alternate rules, first-person timecycles, masks and clothing expression settings. Check the returned warnings before editing. A rebuild can change collection IDs. Use `preview_port` and `port_resource` to preserve existing names and metadata.

## Inspect generated files before publishing

Call `preview_file` with the exact relative path and `preview_id` returned by `preview_build`. Keep the same project path, resource name and target. The ID reads the staged snapshot even if a source asset changes afterward. Use `refresh: true` to rebuild before reading.

```json
{"project":"D:/work/collection","name":"summer_pack","file":"fxmanifest.lua","offset":0,"limit":16384}
```

Each request stages the build again. Check the full file SHA-256 against the earlier listing before joining pages. The byte limit defaults to 16384 and accepts 1 through 65536. Use `next_offset` until null. Read `content` according to `encoding`. Text pages use UTF-8. Binary pages and pages that split a UTF-8 character use base64. Only exact generated paths with forward slashes are accepted.

For an existing static FiveM resource, call `preview_port` with `{"source":"D:/exports/summer_pack","name":"summer_copy"}`. It checks the source and reports manifest names, file paths, sizes and hashes. The optional `offset` and `limit` count files as in `preview_build`. By default, only files on the requested page are hashed. Set `review: true` to hash the full output and receive a `review_id`. Pass that ID to `port_resource` with the same source, name and naming options to require the reviewed output bytes and names before publication. Use `preview_port_file` with an exact output path to inspect a byte range. Both commands read the current source directly, so edits between calls can change the results.

For grzy compatibility, pass `"grzy_shop_names": true` to `preview_port`, `preview_port_file` and `port_resource`. A registered `<fullDlcName>_shop.meta` becomes `<fullDlcName>.meta` when the XML confirms the name. Manifest references change in the copy. The option requires explicit shop registrations and rejects conflicting destinations or changes to wildcard coverage. Omit the option to keep the original names.

Use `port_resource` to publish. Each `data_file` wildcard must match at least one asset selected for that edition. A matching Legacy file cannot satisfy a missing Enhanced registration. Optional wildcard entries in `files` may match nothing. If a required registration fails, check the reported pattern against the directory containing that edition’s manifest.

## ZIP archives

Choose unused destination paths under existing directories.

- `export_project_zip` takes `project` and a ZIP `destination`. Project archives can include unfinished work. Review the returned findings.
- `import_project_zip` takes a vClothTool project ZIP or single FiveM clothing resource ZIP as `source` and a new folder `destination`. FiveM imports create an editable add-on and exclude scripts. A wrapper directory is allowed. Open the returned `project` path to inspect the managed assets. Read `import_warnings` for recovery notes separate from the audit findings.
- `export_resource_zip` takes `project`, resource `name` and ZIP `destination`. Empty projects and fatal findings block this FiveM export. The manifest is at the archive root.

## Save an edited revision

Call `edit_project` with the following arguments to edit the first item and move it to the second position in a project with at least two items.

```json
{
  "project": "D:/work/collection/pack.vcloth",
  "destination": "D:/work/revision-2",
  "item": 0,
  "tags": ["summer", "formal"],
  "gender": "female",
  "slot": "jbib",
  "detach_texture": 0,
  "attach_texture": "D:/textures/jbib_diff_000_a_uni.ytd",
  "move_to": 1
}
```

Include at least one change. Omitted fields stay unchanged. Tags replace user tags and an empty array clears them. The conditional- and first-person-timecycle: prefixes are reserved. Their links and variation settings survive a tag edit. Gender and slot change assignments without modifying the model. The tool schema lists supported slots. Detach removes a zero-based variation before attach appends the new YTD. A maximum of 26 textures is supported. Move uses the final zero-based position in the project list.

For an in-place replacement, use these optional fields with `edit_project`. All array indices are zero-based. The first numbered alternate is index 0.

```json
{
  "project": "D:/work/collection",
  "destination": "D:/work/revision2",
  "item": 0,
  "replace_model": "D:/assets/new.ydd",
  "replace_texture": {"index": 1, "path": "D:/assets/blue.ytd"},
  "replace_alternate": {"index": 0, "path": "D:/assets/alt.ydd"},
  "move_texture": {"from": 1, "to": 0}
}
```

Use `attach_alternate` for a new alternate path. Use `replace_physics` for a YLD path or `detach_physics` set to true to remove it. Texture replacement runs before the move, then detach and attach run in that order. A move reindexes linked timecycle effects. Garment reordering runs last.

Each edit saves a self-contained pack.vcloth and managed assets in a new directory. Use the returned project path and item position for subsequent edits. Run `check_project` on the revision before building.

## Thumbnails and resource ports

- `export_thumbnails` accepts `{"project":"D:/work/collection/pack.vcloth","destination":"D:/work/thumbs"}`. It uses the first available texture per item and writes a 256 × 256 PNG named by slot and project position, such as jbib_0000.png. The new destination appears only after all renders succeed.
- `port_resource` accepts `{"source":"D:/exports/summer_pack","output":"D:/ports","name":"summer_copy"}`. It validates the static manifest and copies supported resource assets with their original collection names. Scripted manifests are unsupported. The output directory must be new.

## Inspection and verification

Use `inspect_drawable` with `project`, `item` and optional `texture` and `lod` to list detail levels, UV statistics and dictionary names. Pass the chosen zero-based `entry` and `lod` to `preview_item`. Use `uv_template` with `project`, `item` and optional `lod` for a transparent PNG.

Use `repack_uv` with `project`, zero-based `item` and a new `destination` folder to compact unused UV bands in a Legacy garment. Set `texture_limit` to 512, 1024 or 2048 to cap the longest texture edge and apply alpha-aware compression in the same copy. Omit it to keep the original dimensions. The returned `project` points to the separate managed copy.

Use `verify_resource` with `{"source":"D:/exports/summer_pack"}` to check an existing resource offline. For paired or size-split builds pass the outer export folder containing INSTALL.md. Counts include both editions. Extract ZIPs first. See [offline verification](workstation.md#verify-a-fivem-export) for coverage and limits. External collection references may need review.

## Export targets

Pass an optional `target` to `preview_build` or `build_project`. The default `fivem` writes Legacy clothing and project tattoos in one resource. The `altv`, `ragemp` and `single_player` targets support Legacy clothing add-ons, tattoos, badges and makeup replacements. Projects containing clothing must use add-on mode. Paired Enhanced output requires FiveM. Each writes a new directory. Nothing is installed into the game.

```json
{"project":"D:/work/collection/pack.vcloth","name":"summer","output":"D:/exports","target":"single_player"}
```

## Catalogs and translations

`export_catalog` takes `project`, `name` and `destination`. Use the same resource name as `build_project`. It creates a new folder containing catalog.json, translations.json and GXT2 language files.

`import_translations` takes the same `project` and `name`, a `translations` path to the edited translations.json and a fresh `destination`. It writes pack.vcloth and managed assets in the new directory. Each provided label replaces that item's language map. Omitting an entire item leaves it unchanged. An unknown key or mismatched asset fingerprint stops the import. Run `export_catalog` on the resulting project to regenerate the text tables.

## Batch texture settings

Use `set_texture_encoding` to save Legacy export settings in a new managed project. This example applies DXT5 to the first YTD variation of two garments.

```json
{
  "project": "C:/Packs/wardrobe/pack.vcloth",
  "destination": "C:/Packs/wardrobe-edited",
  "items": [0, 2],
  "texture": 0,
  "compression": "Dxt5",
  "dimensions": [1024, 512],
  "mip_levels": 8
}
```

Use zero-based indices. For an embedded entry, omit `texture` and supply its unique YDD name in `embedded`. Add `"alternate": 0` for the first alternate model, or omit `alternate` for the base model. Use `alternate` with `limit` to cap that model’s textures proportionally. Add `embedded` to override one entry. A zero limit removes only the targeted ceiling. With an alternate index and no entry, `reset: true` clears that model’s proportional limits, preserving explicit dimensions and compression. Formats include `AutoAlpha`, `Dxt1`, `Dxt3`, `Dxt5`, `Rgba`, `Bc4` and `Bc5`. Each dimension accepts 1–4096 pixels. Mip levels accept 1–15 and stop at the smallest valid mip.

Use `repair_missing: true` alone with `project`, `destination` and `items` to remove missing or ambiguous embedded texture overrides from the base and alternate YDDs. The response reports the number of repaired names per model summed across the selection. Unreadable dictionaries stop the repair before publication.

Omitted fields retain their values. Use `reset: true` instead of encoding values to clear the selected entry’s overrides. The independent `limit` accepts 512, 1024 or 2048 pixels, or 0 to clear. Exact dimensions take precedence. Without a texture target, the limit applies to the base model. Set `auto_compress` to enable or disable automatic DXT for each selected garment. An invalid selection cancels the whole revision.

## Linked imports and inspection

For `import_project`, set `link_assets: true` to reference original assets by relative path. Supply a new `.vcloth` filename in or above the source folder as `destination`, rather than a new directory. Its parent must exist; existing projects and recovery drafts are rejected. Changes to linked source files affect subsequent reads. Generated assets are copied, and paired Legacy/Enhanced imports require managed copies instead.

To keep MCP row selections tied to the save you reviewed, set `include_revision: true` on the first `inspect_grzy_project` or `inspect_durty_project` call. Pass the returned `source_revision` as `expected_revision` on later pages and on import or `merge_projects` (the `other` source). If the save changes, inspect it again and reselect rows. The check covers grzy JSON bytes or decoded Durty metadata. It excludes linked files and separately stored archive assets.

Use `inspect_grzy_project` to browse a folder or save without opening garment assets. The default page contains up to 50 garments and the maximum is 500. Follow `next_offset` until it is null. Filtering applies before pagination. Pass the original `index` values from `garments_page` to the importer. Each call parses the save again, so keep the source unchanged while paging. Unfiltered requests only build preview rows for the requested page. A search still checks every garment to report the full `matched` count.

Use `import_grzy_project` for a grzyClothTool folder or JSON save. Supply `source` and a new managed `destination` directory. For JSON saves, `root` is required and must name the authorized local asset directory; for folders it defaults to `source`. Set `relocate: true` to replace the common original asset folder with `root`, preserving filenames and subfolders. Linked imports use `link_assets: true` and a new `.vcloth` destination.

`inspect_project` returns the full saved project by default. Supply `offset` or `limit` for pages (default 100, maximum 500); follow `next_offset` until null. Returned item indices remain positions in the original project. For Legacy shader values, use `shader_item` and optionally `shader_alternate`, both zero-based. Shader inspection cannot be combined with pagination.

For FiveM exports, `enhanced_folder` supplies matching Enhanced assets for paired output. `split_collections: true` writes separate resources inside the named folder, keeping collections linked by switches or hair rules together. Apply the same options to `preview_build`, `preview_file` and `build_project`. An `items` array selects zero-based garments plus linked switches and excludes tattoos.

Use `export_outfit_turntable` with `project`, `outfit` and a new `.gif` `destination` to export the saved camera, appearance and visible layers as a 60-frame 512 × 512 GIF. The background is opaque by default; set `transparent: true` if needed.
