# vClothTool MCP server

Use a trusted local MCP client to [import, inspect and build a project](#example-workflow). The [tool catalogue](#tool-catalogue) groups calls by task. Examples give the contents of `arguments` unless they include a JSON-RPC envelope.

## Desktop connection

Choose **Start MCP** to listen on an ephemeral loopback port. **Copy MCP settings** copies private client configuration, including the bearer token. Use HTTP POST to the supplied `/mcp` URL. The listener rejects browser-origin requests. Keep the request body within 65,536 bytes. A restart issues fresh credentials. Choose **Stop MCP** when done. Keep the token private. Tools can read and write local files with your user permissions.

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

## Calling tools

After `initialize` and `notifications/initialized`, use `tools/list` to read each tool’s `inputSchema`. Send its exact `name` and a JSON object in `tools/call`. For example, this request reads 10 rows from a saved project.

```json
{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"inspect_project","arguments":{"project":"D:/work/collection/pack.vcloth","limit":10}}}
```

- Supply a saved `.vcloth` file or a folder containing exactly one such file as `project`. File tools read the last save. Save changes in Studio before using those tools.
- A managed revision needs an unused `destination` folder under an existing parent. Continue with the returned `project` path. File exporters need a new filename. Builds and ports take an existing `output` parent and a fresh `name`.
- Garment, texture, entry, alternate and level-of-detail (LOD) indices start at zero. Camera slots start at 1. The first-person and conditional switch fields use alternate **numbers** starting at 1, with 0 to clear.
- Prefer small pages. Pass `next_offset` as `offset` with the same selection and filters until it is null. Byte-range tools count bytes. Read rows from the project you intend to edit, since importing, reordering or removing items can change indices.
- `list_garment_tags`, `list_garment_groups`, `list_durty_backups`, `list_grzy_backups` and `list_project_revisions` return complete lists by default. Specify `offset` or `limit` for pages with `total` and `next_offset`. Page size defaults to 100 and accepts 1–500.
- Read JSON from the text content block. Object results up to 256 KiB also appear in `structuredContent`. Use one representation. Image tools return a base64 PNG in an image block. Check for a JSON-RPC `error`, then `result.isError` and the returned message before using the payload. A successful validation call can still report `valid: false`.

### Batches, progress and cancellation

Use `batch` for 1–32 sequential calls with known arguments. For example, count tags and get the first ten female garment IDs in one request.

```json
{
  "calls": [
    {"name":"list_garment_tags","arguments":{"project":"D:/work/collection"}},
    {"name":"search_project","arguments":{"project":"D:/work/collection","gender":"female","view":"indices","limit":10}}
  ],
  "stop_on_error": true
}
```

The server checks all schemas before starting and rejects nested batches. By default, a failed step stops later calls. Set `stop_on_error` to false for independent work. Inspect `completed`, `skipped`, `failures` and each row in `results`, including when `isError` is true. A row carries a JSON `result`, an `error` or a `content_index` pointing to an image in the response’s `content` array. The first block is the report.

An early exit sets `stop_reason` to `error`, `cancelled` or `response_limit`. The 16 MiB response threshold stops the batch after the current step. **Earlier writes remain on disk.** Use `edit_garments` for ordered edits that must land in one revision.

Set `params._meta.progressToken` for `notifications/progress` on stdio. The progress number counts status updates. For HTTP streaming, include `application/json, text/event-stream` in the `Accept` header. To cancel, send a separate notification using the original **request ID**. Keep IDs unique across outstanding calls. Progress and cancellation depend on checkpoints in the underlying operation. Publication may already have started. Check the result before retrying.

```json
{"jsonrpc":"2.0","id":42,"method":"tools/call","params":{"name":"check_project","arguments":{"project":"D:/work/collection"},"_meta":{"progressToken":"audit-42"}}}
```

```json
{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":42}}
```

## Example workflow

1. Call `import_project` with `{"source":"D:/clothes","destination":"D:/work/collection","gender":"female","addon":true}`. The destination must be new and its parent must exist. The scanner uses male or female as the fallback gender. The response includes the path to the new pack.vcloth file, item count and scanner warnings. Use false for replacement mode.
2. Call `inspect_project` with `{"project":"D:/work/collection/pack.vcloth","limit":10}` to see ordered items and attached assets. Pass the same arguments to `check_project` for validation findings and a `valid` flag. An empty project also fails validation.
3. Call `preview_item` with `{"project":"D:/work/collection/pack.vcloth","item":0,"texture":0}`. Indices start at zero. Omit texture to use the first available texture or render without an attached texture. The result is an inline PNG, defaulting to 512 × 512 with a transparent background. Set `width` and `height` independently from 128 to 2048, or `transparent: false` for a background.
4. Call `preview_build` with `{"project":"D:/work/collection/pack.vcloth","name":"summer_pack","target":"fivem","limit":100}`. It stages the full export in temporary storage and returns relative paths, byte counts, SHA-256 hashes, warnings, counts and a `preview_id`. Pass that ID and `next_offset` as `offset` for each subsequent page until the offset is null. Page sizes range from 1 to 500 and default to 100. Start a new first page or pass `refresh: true` after editing assets to stage a fresh export.
5. Call `build_project` with `{"project":"D:/work/collection/pack.vcloth","output":"D:/exports","name":"summer_pack"}`. This runs validation again and exports a Legacy resource into D:/exports/summer_pack. Fatal findings or an existing resource directory block the export. The tool returns the output path and warnings. Deployment remains a separate step.

In `check_project` findings and exported validation reports, `project_level: true` identifies project-wide checks such as makeup, tattoo and conditional-switch configuration. Ignore `item` for those entries. The numeric field remains for compatibility. Garment findings omit `project_level` and keep their original row indices for subset reports. A project-wide fatal finding still blocks the build. Start a fresh check if a report ID from an older build no longer resolves.

Use `check_server` with `project`, `source` (local resources folder) and `name` (export name). Set `split_collections` to match the build. Supply `enhanced_folder` for paired files. With only `enhanced: true`, Enhanced sizes are estimates. The scan reads all matching files, including inactive resources, without connecting to FiveM or changing the folder.

## Tool catalogue

The tables list the main inputs and outputs. The running server supplies the full schema, including allowed options, ranges and limits. Where a row says “revision”, pass a new `destination` directory for the result.

[Desktop](#session-and-live-desktop) · [Projects](#projects-and-history) · [Import](#import-and-migration) · [Editing](#garments-tags-and-artwork) · [Models and textures](#models-and-textures) · [Fit and clipping](#fit-to-body-and-clipping) · [Duplicates and validation](#duplicates-and-validation) · [Viewport](#viewport-and-outfits) · [Export](#export-and-distribution)

### Session and live desktop

| Tool | Use |
| --- | --- |
| `batch` | Run up to 32 calls in sequence. See [batch behavior](#batches-progress-and-cancellation). |
| `desktop_state` | HTTP only. Inspect tabs, dirty state, revision, selection, camera, pending work and optional Studio diagnostics. |
| `control_desktop` | HTTP only. Open a project, change tabs, panel, selection and view, check the project, snapshot unsaved work or undo and redo an edit. |
| `preview_desktop` | HTTP only. Render a CPU PNG of the current scene including unsaved changes. UI overlays are omitted. |

### Projects and history

| Tool | Use |
| --- | --- |
| `create_project` | Start an empty project at `destination`. A `template` supplies workflow preferences and author. Set `review_duplicates` to review matching models on desktop import. |
| `inspect_project` | Read the saved manifest. Use `offset` or `limit` for a page, or `shader_item` for Legacy specular settings. |
| `search_project` | Filter by Studio `query`, gender, slot, texture availability or selected rows. Choose `view` of `summary`, `indices` or `full`. |
| `export_editor_preset` | Save workflow, author and renderer options to a new JSON file. Reuse project preferences with `create_project.editor_preset` in place of `template`. |
| `set_project_details` | Save updated metadata, collection names, workflow preferences and export settings. Clear text with an empty string and load order or size limits with null. Map limits follow diffuse, normal, specular order. |
| `snapshot_project` | Copy the last save, including linked assets and available Enhanced files, to an independent revision. |
| `compare_projects` | Compare `project` with `other` by metadata and asset hashes. Moves include `before_index` and `after_index`. |
| `merge_projects` | Merge `other` into a revision using the first project’s settings. Accepts native, ZIP, Durty and grzy inputs. |
| `repair_project` | Locate moved assets under `source` and optional `additional_sources`. Omit `destination` to preview. |
| `list_project_backups` | List local manifests even for a damaged save. Depth 0 is the draft and depths 1–5 are previous saves. |
| `restore_project_backup` | Pass a listed `depth` and `sha256` to recover that manifest into a revision. Referenced assets must still exist. |
| `list_project_revisions` | Read numbered snapshots and `latest` from an existing shared history `root`. |
| `publish_project_revision` | Append a snapshot to `root` if `expected` matches the latest number. Use 0 for new history. |
| `checkout_project_revision` | Copy a numbered `revision` from `root` to a new folder outside history. Omit the number for the latest. |

### Import and migration

| Tool | Use |
| --- | --- |
| `import_project` | Import a folder or static FiveM resource from `source` with fallback `gender`. Choose managed or [linked assets](#linked-imports-and-inspection). |
| `scan_assets` | Review loose YDD, YTD and YLD files, folders, ZIP or RPF archives from `paths`. Supply a `project` to check for matches. |
| `import_assets` | Import all or selected scan rows to a new folder. Supply `project` to add to an existing collection. |
| `import_texture_variations` | Append YTD, PNG, JPEG or DDS `paths` to one `item` in order. Use `texture` and `entry` to select a template, or `template` for an untextured item. |
| `import_project_zip` | Extract a supported archive into a new managed folder. Check `import_warnings` separately from validation findings. |
| `list_durty_backups`, `list_grzy_backups` | Find dated saves in a `source` folder, newest first. Use the returned path for inspection or import. |
| `inspect_durty_project`, `inspect_grzy_project` | Search source records with `query` before paging, without opening referenced assets. Request `include_revision` to guard later selections. |
| `import_durty_project` | Copy unlocked clothing and supported artwork from Durty saves, folders or packages. Use `reject_changed` to stop on known checksum mismatches. |
| `import_grzy_project` | Import selected or all garments from a save or folder. Set `root` for loose JSON and `relocate` to remap original paths. |
| `recover_durty_shop` | Preview default prices, stores and restrictions recoverable from a FiveM resource with matching models and textures. Pass `destination` to save. |
| `recover_durty_flags`, `recover_durty_audio` | Match models under a FiveM resource or parent folder to recover flags or sounds. Omit `destination` for a preview. Conflicts are skipped. |

### Garments, tags and artwork

| Tool | Use |
| --- | --- |
| `edit_project` | Edit one `item` into a revision, including YDD, YTD, YLD, shaders, alternate models, labels, shop fields, masks, lens effects and switches. |
| `bulk_edit_project` | Update `items` in one revision. Supports tags, groups, gender, slot, shop, flags, sound, fitting, prop rendering and overflow splitting. |
| `garment_options` | Look up valid sound presets, shop stores, drawable flag masks, fitting and first-person controls for a `slot`. |
| `edit_garments` | Preview up to 128 ordered `steps` or add `destination` to save. Supports bulk edits, duplication, removal, reordering, renumbering and translated labels. |
| `reserve_slots` | Set ID preferences, reserve Legacy drawables or textures, fill gaps with `fill_missing_from` or fix duplicate IDs with `resolve_ids_from`. Use each repair separately. |
| `list_switches` | Page through conditional triggers, target garments and alternate numbers. |
| `list_garment_tags`, `list_garment_groups` | Count members, including unused declarations. |
| `create_garment_tag`, `create_garment_group` | Declare a `tag` or `group` in a revision before assigning garments. |
| `rename_garment_tag`, `rename_garment_group` | Rename across a project revision. Set `new_name` to an empty string to clear membership. Game behavior tags are protected. |
| `set_tag_build_rule` | Change inclusion, blank slots or metadata omissions for a tag in full FiveM add-on builds. |
| `edit_tattoo` | Create or revise tattoos and badges. Supply a `folder`, append with `name` and `png`, or patch or remove an indexed `tattoo`. |
| `preview_tattoo` | Render artwork on a UV grid or body. Use `pick` to return placement coordinates. |
| `set_tattoo_meshes` | Set a body mesh folder or a gender and zone override in a revision. |
| `export_tattoos` | Build a separate FiveM resource with all tattoos and badges, or pass `tattoos` indices in export order. Supports `tattoo_outputs`, `tattoos_dump` and `inspector`. |
| `edit_makeup` | Create or revise overlay replacements with exactly one of `folder`, `assignments` or `remove`. Pair a source with a target template, or a replacement YTD with an existing `slot` filename. |
| `inspect_makeup` | Inspect a `.vmakeup` stack or supplied layers. Use `preview: true` for a transparent PNG. |
| `save_makeup` | Write the layer stack, a flat PNG or a FiveM resource using a matching overlay template. |
| `makeup_folder` | Convert files under `source` into a new folder using `action` of `extract`, `build` or `png_only`. Build also reads named `.vmakeup` stacks. |

### Models and textures

| Tool | Use |
| --- | --- |
| `inspect_drawable` | Inspect a garment or loose YDD or OBJ. Get a summary or maps, or page through sections, bones, vertices, triangles, UV materials and shaders. |
| `uv_template` | Render UV edges as a transparent PNG or overlay them on a selected texture. |
| `edit_ydd_shaders` | Write a new Legacy YDD with specular intensity or falloff changes. Get indices from `inspect_drawable` with `detail: "shaders"`. |
| `export_obj` | Export a garment, saved outfit or loose model to a folder with OBJ, MTL and diffuse PNGs. The mesh omits rigging. |
| `repack_uv` | Repack a Legacy single-UV garment, its alternates and dictionaries into a revision. |
| `inspect_texture` | List Legacy YTD or embedded YDD entries. Select an `entry` to inspect layers, sample pixels or compare equal-size images. Also reads PNG, JPEG and DDS. |
| `preview_texture` | Render a texture, selected channel or RGBA difference map as an inline PNG. |
| `edit_texture` | Apply ordered layer and paint operations. Save a new container, image or editable `.vclayers` stack. |
| `set_texture_encoding` | Save compression, dimensions, mip levels and size limits for selected `items` or repair stale overrides. See [batch settings](#batch-texture-settings). |
| `export_models` | Copy original YDDs and alternates for `items` with a JSONL index. Set `include_related` for textures, physics and custom mask files. |
| `export_textures` | Save whole YTD dictionaries or extract YTD and embedded YDD entries for `items`. Choose `format` of `ytd`, `png` or `dds`. |

### Fit to Body and clipping

| Tool | Use |
| --- | --- |
| `preview_fit` | Fit one or more Legacy garments in temporary storage. Get quality verdicts and a review ID, or render one result with `render: true`. |
| `fit_to_body` | Apply a reviewed fit to a new managed project or standalone YDD. See [fit workflow](#fit-a-garment-and-check-clipping). |
| `scan_clipping` | Check a pose or sample motion across visible layers. Get peak crossing counts and optional timelines by track. |
| `preview_clipping` | Render intersections from a selected scan layer or pair as a PNG. Use `frame_crossings` only for poses with crossings. |

### Duplicates and validation

| Tool | Use |
| --- | --- |
| `find_duplicates` | Return groups for `kind` of `models`, `exact`, `geometry`, `similar`, `entries`, `visual` or `rendered`. Use `item` to narrow results. |
| `preview_duplicate_merge` | Review mappings, drawable changes and outfit references for `items`, including the row to `keep`. |
| `merge_duplicate_models` | Merge compatible identical models into a revision. Keeps distinct variations, respects ID reservations and writes `merge-impact.json`. |
| `cleanup_duplicates` | Preview exact duplicate removal in an add-on, or set `combine: true` to merge compatible variations across the whole project. Add `destination` to save. |
| `optimise_pack` | Review Legacy conversions and optional merges. Set `keep_files` to protect originals and add `destination` to save a revision and `optimisation.json`. |
| `check_project` | Audit the whole project or selected rows. Use `severity` of `error`, `warning` or `all`. Reuse `report_id` for additional pages. |
| `resource_report` | Compare up to 64 planned `resources` with `view` of `duplicates`, `assets` or `missing`. Each entry needs a project and optional export name. |
| `check_server` | Compare a temporary FiveM export against a local resources folder for file collisions, shared IDs and budget warnings. |
| `verify_resource` | Check the contents of an exported FiveM folder offline, including split and paired layouts. |
| `get_diagnostics` | Read runtime counters, optionally with `project`, fresh validation via `check` or redacted crash information via `include_crash`. |
| `save_report` | Write a new report. Choose `kind` of `validation`, `diagnostics`, `crash`, `resources` (JSON), `verification` or `server` (text). |
| `apply_validation_fixes` | Preview selected repairs for stale overrides, overflow or oversized textures. Supply `destination` to apply the full selection to a revision. |

### Viewport and outfits

| Tool | Use |
| --- | --- |
| `preview_item` | Render a project `item` or loose `model` as an inline PNG. Select `texture`, `entry`, `alternate` and `lod` as needed. |
| `pick_viewport` | Pick a point on a model, item, inline scene or outfit. Returns a triangle, section, vertices and UV, or reports a miss. |
| `set_camera` | Store `camera`, optional `pan` and `garment_focus` in a project revision at `camera_slot` 1–3. Use `clear: true` alone to reset the slot. |
| `list_animations` | Search bundled clips by gender or a local YCD or XML dictionary by `query`. Returns clip indices and supported fitting poses. |
| `save_motion` | Save a gender-specific fitting pose or animation clip as a new `.vmotion` preset. |
| `export_facial_mapping` | Write a JSON template for a rigged model and local clip. Set target tags, then pass the file as `motion.facial_mapping`. |
| `save_outfit` | Save a new `.voutfit` file with an active garment, optional layers, lighting, camera and fitting meshes. |
| `list_outfits` | List named looks for the saved project. Use `include_gaps` to report missing garments. |
| `inspect_outfit` | Resolve an outfit against saved garments. Show layers, bodies, lighting, camera and missing pieces. |
| `edit_outfits` | Apply up to 64 ordered `actions` to named looks in a revision. Rename, delete, import, update or repair missing garments. |
| `preview_outfit` | Render a saved `outfit` or inline `scene` as a square PNG. |
| `export_turntable`, `export_outfit_turntable` | Write a 60-frame 512 × 512 GIF of one garment or a saved look. The single-item GIF uses `variation` for the texture index. |
| `export_thumbnails` | Render first textures at 256 px or `all_variations` at 512 px with a JSONL index. Set `include_alternates` to render those too. |

### Export and distribution

| Tool | Use |
| --- | --- |
| `preview_build` | Stage a build for `project` and `name`. Page through generated paths, sizes and SHA-256 hashes with `preview_id`. |
| `preview_file` | Read a byte range of a generated `file` from the staged build. |
| `build_project` | Validate and export to `output/name` for [one target](#export-targets). |
| `inspect_export_ids` | Page through full FiveM build assignments by variation. An `items` filter retains the IDs of the full build. |
| `export_oiv` | Package replacement clothing as a new OpenIV `.oiv` file. |
| `inspect_custom_assets`, `build_custom_assets` | Check a [prepared Legacy ped, decoration or overlay folder](custom-assets.md) and build a new FiveM resource. Page inspection with `view` of `entries` or `files`. |
| `list_build_profiles` | Read saved FiveM build targets and their digests for a project. |
| `manage_build` | Create or copy a managed build, update an existing target, roll back or redo. See [managed builds](#managed-builds). |
| `preview_port` | Inspect the copy plan for a static FiveM resource. Set `review` to hash every output and obtain a `review_id`. |
| `preview_port_file` | Read a byte range of a planned port file from the current source. |
| `port_resource` | Publish a copy preserving collection names. Pass `review_id` to require the reviewed names and bytes. |
| `export_project_zip` | Package a project and assets, including unfinished projects, into a new archive. |
| `export_resource_zip` | Validate and package FiveM output in a new archive. |
| `export_catalog` | Write collection and shop data, tattoo presets, translations and GXT2 language files. |
| `import_translations` | Apply an edited `translations` file to the matching project and resource name in a new revision. |
| `migrate_clothing_ids` | Compare `old_resource` with `new_resource` and prepare private offline mappings, optionally including appearance edits. |
| `inspect_migration` | Page through a migration folder by `section`, including unresolved records and proposed edits. |
| `check_migration_backup` | Verify the migration’s backup. Add `destination` to restore into a new folder outside the migration. |

## Operate the live window

Only a connected desktop HTTP session lists the live tools. Start with `desktop_state` and `{}`. Wait while `busy` is true. If Studio is unavailable, finish the active dialog or edit, or use `control_desktop` with `{"action":"dismiss_settings"}` for Settings.

1. Use `control_desktop` with `{"action":"open","project":"D:/work/collection"}`. Check `desktop_state` after asynchronous work finishes.
2. Change the view in one call, for example `{"action":"view","item":0,"marked":[0],"panel":"garment","camera":[0.35,0.1,1.2],"wire":true}`. An empty `marked` array clears the marks. Once `loading` is false, call `preview_desktop` with `{"width":768,"height":768}`.
3. To preserve unsaved work for file tools, use `{"action":"snapshot","destination":"D:/work/live-copy.vcloth"}` with a fresh filename. Wait for completion before reading it.

Use `expected_project` and `expected_revision` to guard against changes to the active tab. Copy them from `project` and `revision` in `desktop_state`. Both are required for `undo` and `redo`. Check `can_undo` or `can_redo` first. Refresh state after changes.

Turn on the grid (`floor`) or `turntable` after the selection has loaded. View controls replace at most 4096 marks per call. The live bridge leaves tab closing, overwriting saves, recovery prompts and saved-look undo to Studio.

## Import selected assets and edit in bulk

1. Call `scan_assets` with `{"paths":["D:/incoming/jackets.zip"],"project":"D:/work/collection","include_revision":true,"query":"jbib"}`. Check `rows` for original `index` values and duplicate matches. To page warnings, omit `query` and set `warnings_only: true`.
2. Call `import_assets` with the same `paths` and `project`, the returned `source_revision` as `expected_revision`, selected indices in `items` and a fresh `destination`. Select linked garments together or set `include_related: true`. The `duplicates` policy defaults to `keep`. Choose `error` to stop on a duplicate. The `skip` policy discards the entire incoming row, including any unique textures. The `merge` policy keeps incompatible garments separate.
3. Search the **new** project with `search_project`, for example `{"project":"D:/work/imported","slot":"jbib","gender":"female","view":"indices"}`. The returned `items` are project positions. Continue paging for more than 50 matches, or raise `limit` to at most 500.
4. If the desired rows are 0 and 2, preview this `edit_garments` call. Add `"destination":"D:/work/tagged"` after review.

```json
{
  "project":"D:/work/imported",
  "steps":[
    {"bulk":{"items":[0,2],"add_tags":["summer"]}},
    {"rename":{"items":[0,2],"language":"en","prefix":"Jacket"}}
  ]
}
```

Each step addresses the rows **after** earlier steps. Use `edit` or `bulk` with the fields of `edit_project` or `bulk_edit_project`, omitting their project and destination. Duplicate appends copies without shop IDs or switch links. Remove honours ID reservations. Reorder needs every row exactly once. Use `renumber: true` to reset source IDs by gender and slot. For one bulk change, `bulk_edit_project` also accepts standalone operations such as `shared_ytd_folder`, `mask_edit` or `move_to`.

To reuse shop settings, set `copy_shop` to `{"item":0,"texture":0}` and leave out `shop`. To copy fitting settings to matching slots, set `copy_fitting` to the source row and leave out `fitting`. Use `reset_behavior: true` on its own to reset sound, flags and prop rendering. When using `import_texture_variations`, match template dimensions or explicitly allow stretching with `resize: true`.

## Review duplicate and validation changes

Use `find_duplicates` with `{"project":"D:/work/tagged","kind":"models"}`. For a group containing 2 and 7, preview `{"project":"D:/work/tagged","items":[2,7],"keep":2}` with `preview_duplicate_merge`. Inspect ID changes and affected outfits. To save, call `merge_duplicate_models` with those arguments and a new `destination`. Visual similarity alone does not establish merge compatibility.

For wider cleanup, run `cleanup_duplicates` or `optimise_pack` without a destination first. Both rescan on each page. Review all pages and repeat the same choices with the returned `review_id` and a new `destination`. Cleanup accepts selected `items` only for exact removal. Optimisation keeps merges off by default. Use `merge: true` for all safe merges or pass `remove` row IDs from `merge_candidates` as `merge_rows`. Use `include_maps: true` for per-file texture details and `include_impact: true` for selected and skipped changes.

If all cleaned rows are excluded from builds, `cleanup_duplicates` reports `export_impact: false` and saves the revision without a mapping file. Use `impact` from the saved result when preparing a migration.

Use `check_project` with `severity: "error"` to focus on blockers. The filter changes `total`, while error and warning counts and `valid` cover the whole audit. Repeat the same project, `target` and selection with the returned `report_id` for later pages. Targets match `build_project` and default to `fivem`. Set `refresh: true` to recheck changed assets. Use `preview_build` to test packaging.

Call `apply_validation_fixes` with `{"project":"D:/work/tagged","repair_overrides":true,"resize":"both","max_size":2048}` to preview. Add `split_overflow: true` for add-ons with variations beyond Z. The default scope includes every non-reserved garment. Limit the scope with `items`. Pagination limits reported changes only. A supplied `destination` receives all selected changes if any apply. Recheck the resulting project.

Only diagnostics and crash reports redact paths. Keep other `save_report` outputs private. A validation report checks all saved rows. A full FiveM `check_project` audit applies build exclusions. Use `{"kind":"validation","project":"D:/work/tagged","destination":"D:/reports/audit.json"}` for a full JSON report. The `resources` report takes a `projects` array of paths. The `verification` report needs `source`, and the `server` report needs `project`, `source` and `name`.

## Fit a garment and check clipping

Call `preview_fit` with two Legacy YDD bodies and a Legacy-only project. Every selected base model and its alternates participate.

```json
{
  "project":"D:/work/tagged",
  "items":[2],
  "source_body":"D:/fit/original.ydd",
  "target_body":"D:/fit/target.ydd",
  "strength":1,
  "clearance_mm":2,
  "include_parts":true
}
```

For a loose file, replace `project` and `items` with `garment`. Optional controls include a validated `pair_map` JSON path, selected `regions`, `enhanced_contact`, strength from 0 to 1 and clearance from 0 to 10 mm. For one fitted base PNG, omit `include_parts` and set `render: true` in a separate preview.

Read per-model warnings and quality verdicts. Reserved rows are skipped. A failed or entirely skipped batch cannot publish. Call `fit_to_body` with the reviewed inputs, the returned `review_id` and an unused `destination` folder, or a new `.ydd` filename for a loose garment. A review ID is mandatory for warning-bearing fits. If it no longer matches, preview again.

Check the new garment against the target mesh with `scan_clipping` using a saved outfit or inline scene. Set `between_garments: true` for garment pairs. Leave `sampling` at `pose` for one pose, or use `quick` or `detailed` with a motion and no fixed phase. Track 0 counts unique affected faces. Pair counts can overlap. Pass a peak layer, optional partner and motion phase to `preview_clipping` to inspect the crossings.

## Find a saved outfit

Call `list_outfits` with the saved `project` path. It returns `total` and an `outfits` array sorted by name. Pass a row’s `path` as `outfit` to `preview_outfit` or `export_outfit_turntable` with the same project. The default page contains up to 100 looks. Set `limit` from 1 to 500 and pass `next_offset` as `offset` until it returns null.

Set `include_gaps` to true on `list_outfits` to resolve garments for the returned page. Each row gains `garment_count` and a `missing` array of labels.

Use `edit_outfits` with ordered `actions` in a revision. Each action has an `op` and look `name`. A rename takes `new_name`. Import and update take a saved `outfit` path. For `remove_gap` and `replace_gap`, pass both the current missing-array index as `gap` and its exact `label`. Repair multiple gaps from highest index to lowest. A replacement also needs `item` and can specify `texture`.

By default, `preview_outfit` and `export_outfit_turntable` require every garment to resolve. Set `available_only` to true to skip missing garments without writing to the look. At least one garment must resolve. When the active garment is missing, Studio prefers a visible remaining garment and resets the active alternate, texture entry and detail level.

## Save and render an outfit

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

Use up to 31 distinct additional garments. Camera values are yaw and pitch in radians followed by zoom. Optional switches include `wire`, `skeleton` and `preview_rules`. Set `hide_default_ped` to hide the bundled character and `bulk_only` to keep additional layers marked without rendering them. The preset references the project assets by content. A model renamed within the same slot and collection still resolves if its bytes match. Replaced assets need a new preset.

For the active garment, `alternate` and `entry` select a zero-based alternate model and texture dictionary entry. Omit `alternate` for the base model. Set `lod` to an available level from 0 through 3 or omit it for automatic detail. The optional switches `flat_maps`, `only_active`, `heel`, `hair`, `tint` and `reduce_clipping` use the desktop fitting controls.

Choose `lighting` from `Studio`, `Soft`, `Contrast`, `Rim`, `Overcast`, `Neutral` and `Game`, or set `hour` to an integer from 0 through 23. A local 2:1 HDR or OpenEXR file supplied as `panorama` embeds the lighting samples in the preset. The original panorama file is unnecessary when reopening it.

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

To try a pose without saving anything, call `preview_outfit` with an inline `scene`. Use the same fields as `save_outfit` inside the scene, excluding project and destination. Supply either a scene or an outfit path. Top-level render settings override the scene for one call.

```json
{
  "project":"D:/work/fitted",
  "scene":{"item":2,"bodies":[{"model":"D:/fit/target.ydd"}]},
  "motion":{"pose":"reach_forward","phase":0.5},
  "render_mode":"Clay",
  "size":768
}
```

For a clip, call `list_animations` with the garment gender and optional local dictionary `source`, then select `motion.clip` or `motion.name` with the same dictionary. A saved `.vmotion` path also works as `motion.source`. Phase ranges from 0 to 1. Turntables hold one pose while the camera rotates.

Motion needs compatible bones or UV materials. Fitting poses need a weighted freemode skeleton. For facial tracks, use `export_facial_mapping` with `{"model":"D:/head.ydd","source":"D:/face.ycd","clip":0,"destination":"D:/face.json"}`. Fill in target tags before using the JSON. A local YED file also works as `motion.facial_mapping`, with an optional zero-based `motion.expression` index.

Use `export_outfit_turntable` with `project`, `outfit` and a new `.gif` `destination` to export the saved camera, appearance and visible layers. The background is opaque by default. Set `transparent: true` if needed.

## Edit an existing FiveM resource

Use `import_project` with the resource root as `source`. Omit `addon` to detect base-game freemode replacements, or set it explicitly to override detection. Loose clothing defaults to add-on mode. Paired imports use the Legacy filenames and require managed copies. Static manifests enable recovery of supported local alternate rules, first-person timecycles, masks and clothing expression settings. Check the returned warnings before editing. A rebuild can change collection IDs. Use `preview_port` and `port_resource` to preserve existing names and metadata.

## Inspect generated files before publishing

Call `preview_file` with the exact relative path and `preview_id` returned by `preview_build`. Keep the same project manifest, resource name, target, selection and build options. The ID reads the staged snapshot even if a source asset changes afterward. Use `refresh: true` to rebuild before reading.

```json
{"project":"D:/work/collection/pack.vcloth","name":"summer_pack","target":"fivem","file":"fxmanifest.lua","preview_id":"<returned preview_id>","offset":0,"limit":16384}
```

Without an ID, a file request can reuse the latest matching preview. The temporary cache holds up to four builds and 2 GiB in total. Older previews can expire or be evicted. If an ID expires, start a fresh preview and restart paging. Check the full file SHA-256 against the earlier listing before joining pages. The byte limit defaults to 16384 and accepts 1 through 65536. Use `next_offset` until null. Read `content` according to `encoding`. Text pages use UTF-8. Binary pages and pages that split a UTF-8 character use base64. Only exact generated paths with forward slashes are accepted.

For an existing static FiveM resource, call `preview_port` with `{"source":"D:/exports/summer_pack","name":"summer_copy"}`. It checks the source and reports manifest names, file paths, sizes and hashes. The optional `offset` and `limit` count files as in `preview_build`. By default, only files on the requested page are hashed. Set `review: true` to hash the full output and receive a `review_id`. Pass that ID to `port_resource` with the same source, name and naming options to require the reviewed output bytes and names before publication. Use `preview_port_file` with an exact output path to inspect a byte range. Both commands read the current source directly, so edits between calls can change the results.

For grzy compatibility, pass `"grzy_shop_names": true` to `preview_port`, `preview_port_file` and `port_resource`. A registered `<fullDlcName>_shop.meta` becomes `<fullDlcName>.meta` when the XML confirms the name. Manifest references change in the copy. The option requires explicit shop registrations and rejects conflicting destinations or changes to wildcard coverage. Omit the option to keep the original names.

Use `port_resource` to publish. Each `data_file` wildcard must match at least one asset selected for that edition. A matching Legacy file cannot satisfy a missing Enhanced registration. Optional wildcard entries in `files` may match nothing. If a required registration fails, check the reported pattern against the directory containing that edition’s manifest.

## ZIP archives

Choose unused destination paths under existing directories.

- `export_project_zip` takes `project` and a ZIP `destination`. Project archives can include unfinished work. Review the returned findings.
- `import_project_zip` takes a `source` ZIP and a new folder `destination`. Supported contents include a native project, grzy autosave, Durty project, one or more FiveM clothing resources, loose clothing or named makeup YTD, PNG and DDS files. One wrapper ZIP is supported. Open the returned `project` path to inspect the managed assets. Read `import_warnings` for recovery notes separate from the audit findings.
- `export_resource_zip` takes `project`, resource `name` and ZIP `destination`. Empty projects and fatal findings block this FiveM export. A simple resource has its manifest at the archive root. Split or paired exports can contain several resource folders.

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

Include at least one change. Omitted fields stay unchanged. Tags replace user tags and an empty array clears them. The `conditional-` and `first-person-timecycle:` prefixes are reserved. Their links and variation settings survive a tag edit. Gender and slot change assignments without modifying the model. The tool schema lists supported slots. Detach removes a zero-based variation or leaves a reserved slot according to project preferences. Attach can fill reserved slots. Add-ons can split overflow past 26 variations into additional drawables. Move uses the final zero-based position in the project list.

To replace assets in a new revision, use these optional fields with `edit_project`. All array indices are zero-based. The first numbered alternate is index 0.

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

Use `attach_alternate` for a new alternate path. Set `first_person_alt` to a number from 1 through 255, to 0 to disable or to null to restore automatic selection. Use `replace_physics` for a YLD path or `detach_physics` set to true to remove it. Texture replacement runs before the move, then detach and attach run in that order. A move reindexes linked timecycle effects. Garment reordering runs last.

Each edit saves a self-contained pack.vcloth and managed assets in a new directory. Use the returned project path and item position for subsequent edits. Run `check_project` on the revision before building.

## Edit a dictionary entry

1. Call `inspect_texture` with `{"source":"D:/assets/blue.ytd"}` to find entries. Set `entry` and add `samples` such as `[[0,0],[12,24]]` for pixel values.
2. Paint a short stroke with `edit_texture` and keep the edits as layers. Coordinates are UV pairs, radius is in pixels and colour channels use bytes.

```json
{
  "source":"D:/assets/blue.ytd",
  "entry":0,
  "operations":[{"op":"paint","points":[[0.4,0.5],[0.6,0.5]],"radius":3,"rgba":[255,255,255,255]}],
  "destination":"D:/work/stripe.vclayers"
}
```

3. Check the result with `preview_texture` using `{"source":"D:/assets/blue.ytd","entry":0,"stack":"D:/work/stripe.vclayers"}`. To flatten, call `edit_texture` with those same arguments and `"destination":"D:/work/stripe.ytd"`. Use `edit_project.replace_texture` to attach the edited dictionary at the intended index in a revision.

Layer operations include `paint`, `restore`, `replace`, `half`, `set`, `move`, `remove`, `undo` and `redo`. Supply up to 256 in order. Use `replace` with a matching image. Texture layer opacity ranges from 0 to 255. A DDS export preserves original mipmaps and takes no operations or stack. To create a BC3 YTD from a loose image, supply only the source image, destination and `texture_name`. Each side must be a power of two from 4 to 4096 pixels.

## Place artwork

For tattoos, try `preview_tattoo` with `{"project":"D:/work/collection","tattoo":0,"view":"body","pick":[0.5,0.5]}`. Pick coordinates are fractions measured from the top left. A hit returns the zone and UV position. Preview the placement without `pick` before saving with `edit_tattoo`. Position and scale are UV pairs and rotation uses degrees. Use `set_tattoo_meshes` with `female`, `zone` and a UV-mapped OBJ or YDD `mesh`. An empty mesh clears the override.

In `edit_tattoo`, an empty `template` regenerates the YTD from the PNG. Set `facing` or `update_group` to null to restore zone defaults.

Use `tattoo_outputs` in `create_project` to select companion files. The array accepts `xn_qb`, `illenium`, `esx`, `rcore` and `menyoo`. For example, `["rcore","esx"]` writes both rcore files and the ESX snippet. An empty array keeps GTA shop metadata and skips optional files. Pass the same field to `preview_build`, `preview_file` or `build_project` to override the selection for one export.

Use `inspect_makeup` with `{"layers":[{"path":"D:/assets/brows.png"},{"path":"D:/assets/eyes.png","opacity":50}],"preview":true}`. A stack takes up to eight layers from bottom to top. Each layer uses an image path or an `index` into a source stack. Opacity ranges from 0 to 100. To save with `save_makeup`, replace `preview` with a new `.vmakeup` or `.png` destination. A supplied `mp_fm_faov_*.ytd` template requires a new resource folder instead. Use `makeup` on `preview_item` to try the saved stack on a skin YTD entry.

## Thumbnails and resource ports

- `export_thumbnails` accepts `{"project":"D:/work/collection/pack.vcloth","destination":"D:/work/thumbs"}`. It uses the first available texture per item and writes a 256 × 256 PNG named by slot and project position, such as jbib_0000.png. The new destination appears only after all renders succeed.
- `port_resource` accepts `{"source":"D:/exports/summer_pack","output":"D:/ports","name":"summer_copy"}`. It validates the static manifest and copies supported resource assets with their original collection names. Scripted manifests are unsupported. The output directory must be new.

## Inspection and verification

Use `inspect_drawable` with `project`, `item` and optional `texture` and `lod` to list detail levels, UV statistics and dictionary names. Pass the chosen zero-based `entry` and `lod` to `preview_item`. Use `uv_template` with `project`, `item` and optional `lod` for a transparent PNG.

For a loose YDD or OBJ, supply `model` and optional `texture_path` (YTD, PNG or JPEG) in place of project fields. Use `detail: "sections"` to identify a mesh section. The `shader_index` identifies the global shader for editing. The `shader` field is local to a drawable. Use `edit_ydd_shaders` with `{"model":"D:/assets/top.ydd","destination":"D:/work/shiny.ydd","shaders":[{"index":0,"intensity":0.5,"falloff":8}]}` or use `shaders` in `edit_project` for a managed revision.

To find sibling YTDs for a loose YDD, try `nearby_maps: true` in `inspect_drawable` with `detail: "maps"`, in `export_obj` or in a single-model preview. Omit `texture_path`, `entry` and `lod` for that lookup.

Use `pick_viewport` with the same source, dimensions, camera and pose as the preview. Use `size` for outfits and scenes, `width` and `height` for garments and models. Add `"point":[0.5,0.5]` for the centre. Coordinates start at zero at the top left and must be below 1. Omit transparency and background options. A miss returns `hit: null`. Pass a hit section to a preview as `solo_section` or `hide_section`. To repeat a camera, choose a saved `camera_slot` or supply explicit yaw and pitch in radians, zoom and pan.

Use `repack_uv` with `project`, zero-based `item` and a new `destination` folder to compact unused UV bands in a Legacy garment. Set `texture_limit` to 512, 1024 or 2048 to cap the longest texture edge and apply alpha-aware compression in the same copy. Omit it to keep the original dimensions. The returned `project` points to the separate managed copy.

Use `verify_resource` with `{"source":"D:/exports/summer_pack"}` to check an existing resource offline. For paired or size-split builds pass the outer export folder containing INSTALL.md. Counts include both editions. Extract ZIPs first. See [offline verification](workstation.md#verify-a-fivem-export) for coverage and limits. External collection references may need review.

Use `offset` or `limit` to page verification findings or `check_server` conflicts. The default page contains up to 100 entries, with a maximum of 500. Verification accepts `severity` of `all`, `error` or `warning` and reports errors first. Totals by severity and `valid` cover the complete check. Each page rescans the files. Omitting pagination and severity returns the original full report.

## Export targets

Pass an optional `target` to `preview_build` or `build_project`. The default `fivem` writes Legacy clothing and project tattoos in one resource. The `altv`, `ragemp` and `single_player` targets support Legacy clothing add-ons, tattoos, badges and makeup replacements. Projects containing clothing must use add-on mode. Paired Enhanced output requires FiveM. Each writes a new directory. Nothing is installed into the game.

```json
{"project":"D:/work/collection/pack.vcloth","name":"summer","output":"D:/exports","target":"single_player"}
```

For FiveM exports, `enhanced_folder` supplies matching Enhanced assets for paired output. `split_collections: true` writes separate resources inside the named folder, keeping collections linked by switches or hair rules together. Apply the same options to `preview_build`, `preview_file` and `build_project`. An `items` array selects zero-based garments plus linked rows and excludes tattoos and makeup.

## Catalogs and translations

`export_catalog` takes `project`, `name` and `destination`. Use the same resource name as `build_project`. It creates a new folder containing catalog.json, translations.json and GXT2 language files.

`import_translations` takes the same `project` and `name`, a `translations` path to the edited translations.json and a fresh `destination`. It writes pack.vcloth and managed assets in the new directory. Each provided label replaces that item's language map. Omitting an entire item leaves it unchanged. An unknown key or mismatched asset fingerprint stops the import. Run `export_catalog` on the resulting project to regenerate the text tables.

## Managed builds

Use `build_project` for a new standalone export. For a full saved FiveM project with update history, use `manage_build` with `{"project":"D:/work/collection","action":"create","output":"D:/exports","name":"summer_live"}`. Set optional `inspector` and `enhanced_folder` at creation.

**Update, rollback and redo replace the managed target.** Read `list_build_profiles` for the original project and pass the exact profile `target` and its `digest` as `expected_digest`. Check `can_rollback` and `can_redo` first. An update clears redo history. Keep the sibling `.vcloth-history` directory intact. A `copy` action requires a fresh output location and builds using saved settings. Copy and update accept `source_project` for a newer revision while retaining the original profile owner.

The profile list holds up to five recent targets. Use the new digest after each change. If `profile_saved` is false, the resource was published but profile storage failed. Check the warning and target before retrying.

## Migrate clothing IDs offline

Run `migrate_clothing_ids` with two static FiveM resources and a new private folder outside both. For example, `{"old_resource":"D:/old/summer","new_resource":"D:/exports/summer","destination":"D:/review/summer-ids","appearances":"D:/private/characters.jsonl"}`. Appearance exports can use JSON, JSONL, NDJSON, CSV or TSV. Supply an `offsets` JSON file for global IDs. Optional trusted `optimisation_reports` and a `merge_report` help match intentionally changed assets.

Use `inspect_migration` with `{"source":"D:/review/summer-ids","section":"mapping","status":"unresolved"}`. Only mapping rows support a status filter. Inspect `review`, `appearance_edits`, `held_records`, `unmatched_new`, `skipped_old` and `skipped_new` separately. Verify rollback files with `check_migration_backup` and keep them private. Review candidates before use. These tools leave databases and live servers untouched.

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

For `import_project`, set `link_assets: true` to reference original assets by relative path. Supply a new `.vcloth` filename in or above the source folder as `destination`. Its parent must exist. Existing projects and recovery drafts are rejected. Changes to linked source files affect subsequent reads. Generated assets are copied. Paired Legacy/Enhanced imports require managed copies.

To keep MCP row selections tied to the save you reviewed, set `include_revision: true` on the first `inspect_grzy_project` or `inspect_durty_project` call. Pass the returned `source_revision` as `expected_revision` on later pages and on import or `merge_projects` (the `other` source). If the save changes, inspect it again and reselect rows. The check covers grzy JSON bytes or decoded Durty metadata. It excludes linked files and separately stored archive assets.

Use `inspect_grzy_project` to browse a folder or save without opening garment assets. The default page contains up to 50 garments and the maximum is 500. Follow `next_offset` until it is null. Filtering applies before pagination. Pass the original `index` values from `garments_page` to the importer. Each call parses the save again, so keep the source unchanged while paging. Unfiltered requests only build preview rows for the requested page. A search still checks every garment to report the full `matched` count.

Use `import_grzy_project` for a grzyClothTool folder or JSON save. Supply `source` and a new managed `destination` directory. For JSON saves, `root` is required and must name the authorized local asset directory. For folders it defaults to `source`. Set `relocate: true` to replace the common original asset folder with `root`, preserving filenames and subfolders. Linked imports use `link_assets: true` and a new `.vcloth` destination.

For Durty, use `include_artwork: true` on `inspect_durty_project` to include tattoo, badge and makeup indices after clothing. Use original indices as `items` for import. For `merge_projects`, use `durty_items` or `grzy_items` to match the format of `other`. A reviewed Durty ZIP accepts `durty_items` or `expected_revision`. A matching unlocked garment can act as a blank template when `reserve_locked` is enabled.

`inspect_project` returns the full saved project by default. Supply `offset` or `limit` for pages (default 100, maximum 500). Add the page offset to the item’s position within that page for its project index. For Legacy shader values, use `shader_item` and optionally `shader_alternate`, both zero-based. Shader inspection cannot be combined with pagination.

## Check a local build

From the repository root, run `py -B scripts/test_mcp_agent.py target/debug/vclothtool.exe` against a current debug build. The script uses generated fixtures and a real stdio session. It exercises discovery, invalid requests and multi-step workflows. Live desktop tools require the authenticated HTTP connection.
