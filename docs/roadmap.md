# vClothTool private release coverage

## Roadmap at a glance

| Priority | Area | Available in the private build | Remaining checks or limits |
|---|---|---|---|
| P0 | [Rendering](viewport.md) | Material maps, lighting, shadows and a game screenshot reference with PNG export | Match captures from the same scene in game |
| P0 | [Project recovery](workstation.md) | Atomic save, recovery drafts, relinking and persistent undo | Undo has size and depth limits. External links still need their source files |
| P0 | FiveM compatibility | Offline resource verification, export and damage checks | Real server and client testing and genuine Enhanced files |
| P1 | [Pack optimisation](workstation.md) | Paged review, estimates, DXT1 or DXT5 copies and undo | VRAM figures are estimates. Check possible unused maps before removal |
| P1 | [Duplicates](workstation.md#compare-duplicates-safely) | Preview pairs, review affected IDs, merge compatible variations and see skipped reasons | Conflicts require a decision. Genders stay separate |
| P1 | Visual browser | List, grid, catalogue, comparison, favourites and cached previews | First previews require rendering |
| P1 | [ID migration](migration.md) | Offline mappings, saved outfit checks, candidate edits and rollback | Review unresolved records before deployment |
| P2 | Clipping | Body intersection scans and highlighting | Inspect flagged areas in motion |
| P2 | Animation and lighting | Supplied movement clips, fitted crouch and sit poses and five lighting presets | Fitted poses approximate the movement |
| P2 | Workspace | Saved layouts, camera bookmarks and resizable panels | Settings are local |
| P2 | Everyday controls | Shortcuts, garment property copying, batch rename preview and quick commands | See the [workstation guide](workstation.md) |

See the [0.1.47 test record](../dist/studio/QA-0.1.47.md) for Windows graphics dependencies. See the [0.1.46 test record](../dist/studio/QA-0.1.46.md) for catalogue caching and database exports. See the [0.1.45 test record](../dist/studio/QA-0.1.45.md) for material filtering, thumbnail rendering and native 1080p timing. See the [0.1.44 test record](../dist/studio/QA-0.1.44.md) for collection-aware migration and complete-record candidates. See the [0.1.43 test record](../dist/studio/QA-0.1.43.md) for texture scaling, edge filtering and bulk review. See the [0.1.42 test record](../dist/studio/QA-0.1.42.md) for selective pack optimisation and texture comparison. See the [0.1.41 test record](../dist/studio/QA-0.1.41.md) for background project opening and linked imports. See the [0.1.40 test record](../dist/studio/QA-0.1.40.md) for background imports and project merges. See the [0.1.39 test record](../dist/studio/QA-0.1.39.md) for automatic validation after external changes. See the [0.1.38 test record](../dist/studio/QA-0.1.38.md) for skin highlights and multi-pass migration. See the [0.1.37 test record](../dist/studio/QA-0.1.37.md) for duplicate cleanup, merge previews and optimisation decisions. See the [0.1.36 test record](../dist/studio/QA-0.1.36.md) for motion resolution, HDR and validation. See the [0.1.35 test record](../dist/studio/QA-0.1.35.md) for disconnected recovery, linked camera comparison, detailed scans and private updates. See the [0.1.34 test record](../dist/studio/QA-0.1.34.md) for CSV migration, pack findings and installer checks. Use the [workstation guide](workstation.md) for controls, [0.1.30 test record](../dist/studio/QA-0.1.30.md) for clip search and gender switching, [0.1.29 test record](../dist/studio/QA-0.1.29.md) for migration after optimisation, [0.1.28 test record](../dist/studio/QA-0.1.28.md) for frame pacing, [0.1.27 test record](../dist/studio/QA-0.1.27.md) for export IDs, background imports and validation timings, [0.1.26 test record](../dist/studio/QA-0.1.26.md) for saved looks, duplicate checks and screenshot comparison, [0.1.25 test record](../dist/studio/QA-0.1.25.md) for batch review and duplicate handling, [0.1.24 test record](../dist/studio/QA-0.1.24.md) for recovery, migration and browser checks, [0.1.23 test record](../dist/studio/QA-0.1.23.md) for update checks and [0.1.22 measurements](../dist/studio/QA-0.1.22.md) for optimisation. The following describes what you can exercise locally and where a result still needs independent verification.

## P0 · Rendering and project safety

- **Materials and lighting.** [Viewport controls](viewport.md) cover studio, daylight, overcast, night and neutral lighting, material and skin highlights, normal and specular maps, alpha, fabric and metal shading, ground shadow and game preview. The [material tests](../dist/studio/QA-0.1.15.md) and 12-format decoding tests exercise different parts of that pipeline. [0.1.57](../dist/studio/QA-0.1.57.md) preserves angled fabric detail with anisotropic filtering. Game preview is an approximation. No matched in-game captures were taken for this build.
- **Project integrity.** Atomic saves, autosave recovery, backups, external change detection, relinking, diagnostics and operation history cover common failures. Restart history is bounded to 40 steps and 128 MiB. Saving checkpoints outfit edits and renames alongside garment changes. Undo still checks the original project and outfit files before writing. The [0.1.31 recovery tests](../dist/studio/QA-0.1.31.md) cover repairing missing managed assets directly from a newer draft. The [0.1.48 build](../dist/studio/QA-0.1.48.md) also preserves edits on manual save I/O failures and copies temporary generated assets into local recovery storage. Ordinary linked assets still require the originals or relinking. Undo can restore project links without removing already exported files. See [recovery checks](../dist/studio/QA-0.1.17.md).
- **FiveM.** Verify resource checks local manifests, metadata, asset grouping and recognised Legacy payloads. [Eight layouts](../dist/studio/QA-0.1.18.md) cover folder and ZIP output, single and paired editions and splitting. Deliberately damaged files exercise failure reporting. Paired fixtures reuse Legacy assets. Loading on a real server and client and testing genuine Enhanced assets remain open.

In [0.1.62](../dist/studio/QA-0.1.62.md), ground shadows follow the feet during animation. The packaged viewer sustained 144.6 to 154.9 distinct draws per second across six five-second 1080p checks.

[0.1.63](../dist/studio/QA-0.1.63.md) adds interactive undo and redo columns. When a referenced asset changes between saving and reopening, the panel identifies the affected step and file.

[0.1.64](../dist/studio/QA-0.1.64.md) fixes a crash when applying export limits, refreshes Issues when warning limits change and reuses unchanged texture inspections.

[0.1.65](../dist/studio/QA-0.1.65.md) checks Windows file identities and change numbers on supported volumes when restoring undo and redo after restart.

[0.1.66](../dist/studio/QA-0.1.66.md) extends change detection to preview layers, linked image auto reload and persistent wardrobe thumbnails.

[0.1.67](../dist/studio/QA-0.1.67.md) adds sortable map memory and file size changes to the whole-pack optimisation review.

## P1 · Editing large packs

- **Optimise entire pack** analyses map sizes, mip chains, alpha, duplicate artwork, possible unused maps, geometry and LODs. Compare staged textures with a draggable wipe or difference view and keep individual originals. Review disk and texture memory estimates, per-map caps and proposed changes. Changed textures use DXT1 or DXT5. Cancelling leaves the project unchanged. Applying writes copies and a report. Check unused candidates manually. The [0.1.50 review](../dist/studio/QA-0.1.50.md) supports individual and filtered merge decisions. It can consolidate compatible byte-identical models within one gender and slot before relinking.
- **Duplicate review** distinguishes exact content, shared geometry, shared pixels, visual similarity and [small mesh edits](workstation.md#compare-duplicates-safely). Inspect the ID impact before merging variations. Compatibility, reference and game limits still apply. The [0.1.33 build](../dist/studio/QA-0.1.33.md) adds three-view rendering and bounds comparisons to the texture preview scan available in 0.1.32. It checks all usable texture variations and opens each matching look in the browser and viewport.
- **Wardrobe** offers list, grid, catalogue and marked comparisons, adjustable tiles, background thumbnails and local caching for garment and character previews. [0.1.59](../dist/studio/QA-0.1.59.md) displays up to four marked garments together with a shared angle. Combine search, collection, category, gender and issues. Use favourites, recent items, Ctrl or Shift selection and drag to organise.
- **[ID migration](migration.md)** compares static resources and maps collection, drawable and texture IDs. Version 0.1.38 follows multiple trusted optimisation reports. An isolated Windows check used the 16 supplied variations, a simulated earlier lossless pass and the actual optimisation report. It verified a cross-collection appearance edit, both rollback reports, the original resource and undo. Inspect exported appearance JSON, JSON Lines or NDJSON (plus [CSV](migration.md#csv-database-exports) and [searchable results](migration.md#reviewing-changes-in-the-app) in 0.1.34), review uncertain outfit entries and keep the rollback copy. Supported fields include common illenium-appearance, fivem-appearance, qb-clothing and ESX formats. Version 0.1.46 also accepts semicolon-separated CSV and tab-separated TSV. SQL dumps, live database writes and automatic matching of changed artwork are outside this workflow.

The [0.1.60 merge report](../dist/studio/QA-0.1.60.md) includes retained texture slots and saved outfit references.

[0.1.61](../dist/studio/QA-0.1.61.md) uses that report to migrate saved appearances across a duplicate merge. See [Migrate merged clothing IDs](migration.md#after-merging-duplicate-garments).

[0.1.68](../dist/studio/QA-0.1.68.md) adds a ranked pair view for clipping between garments.

[0.1.69](../dist/studio/QA-0.1.69.md) keeps the Motion flyout clear of the character when the viewport is narrow and the right sidebar is visible.

[0.1.70](../dist/studio/QA-0.1.70.md) shows the viewport draw rate while orbiting, rotating and playing animations.

[0.1.71](../dist/studio/QA-0.1.71.md) reduces skin highlights selectively on matching mixed fabric and skin materials.

[0.1.72](../dist/studio/QA-0.1.72.md) supports [combined merge and optimisation migration](migration.md#when-you-merged-and-then-optimised).

[0.1.73](../dist/studio/QA-0.1.73.md) supports [automatic merge migration](migration.md#migrate-after-optimisation).

[0.1.74](../dist/studio/QA-0.1.74.md) supports [migration across renamed resources](migration.md#renamed-resources).

## P2 · Fitting and everyday use

- **Fitting** includes automatic garment framing, three camera bookmarks, a pinned reference with wipe or side-by-side comparison, and [intersection scans](../dist/studio/QA-0.1.16.md). [0.1.56](../dist/studio/QA-0.1.56.md) adds garment-to-garment checks. The [0.1.51 scan](../dist/studio/QA-0.1.51.md) isolates individual outfit layers at the same frame. A pinned frame stays still. Pin 3D reference follows the settled camera while retaining the original pose and materials. Sampled collisions cannot predict every frame or in-game deformation.
- **Motion** uses supplied movement dictionaries for locomotion. [Crouch and sit](../dist/studio/QA-0.1.14.md) use fitted poses. Play clip cycles between the held pose and standing with planted feet. Use [preset search](../dist/studio/QA-0.1.58.md) to recall a saved frame by name. Save [named fitting frames](viewport.md#save-a-named-fitting-frame) from imported or bundled movements. The editor also supports [custom crouch and sit shortcuts](viewport.md#set-your-own-crouch-and-sit-clips) for imported movements. [0.1.53](../dist/studio/QA-0.1.53.md) adds sustained crouched and seated loops with saved frames. The supplied movement dictionaries do not include dedicated sitting or crouching sequences.
- **Workspace** supports [reusable layouts and paged batch naming](../dist/studio/QA-0.1.52.md) and remembers panel widths and visibility, camera and garment selection. Use the expanded viewport, [shortcut settings](shortcuts.md), context menus, middle-click tab close, double-click rename, numeric dragging, property copy and paste, batch rename preview and open containing folder. Recent project thumbnails depend on a rendered frame at close.

[0.1.75](../dist/studio/QA-0.1.75.md) keeps [unchanged file inspections](validation-timing.md) after edits in the same folder.

[0.1.76](../dist/studio/QA-0.1.76.md) reuses content summaries on relaunch for large projects.

[0.1.77](../dist/studio/QA-0.1.77.md) prioritises the selected garment under GPU memory pressure with Textures · Auto.

[0.1.78](../dist/studio/QA-0.1.78.md) keeps quick samples in detailed scans and adds local pose refinement for clipping.

[0.1.79](../dist/studio/QA-0.1.79.md) adds forward reach, overhead reach and torso twist for sleeve and waist fitting.

[0.1.80](../dist/studio/QA-0.1.80.md) prioritises large asset folders and monitors up to 256 local folders per active check.

[0.1.81](../dist/studio/QA-0.1.81.md) adds manifest author names to the Windows notice inventory and checks the sandbox copy against the executable.

[0.1.82](../dist/studio/QA-0.1.82.md) adds [verification and restore](migration.md#verify-and-restore-a-backup) for new migration backups.

[0.1.83](../dist/studio/QA-0.1.83.md) adds whole-file savings filters and fixes merged texture warning totals in the pack review.

[0.1.84](../dist/studio/QA-0.1.84.md) adds independent texture arrows to marked comparisons and synchronises browser thumbnails with the preview.

[0.1.85](../dist/studio/QA-0.1.85.md) allows saved garments to receive compatible colours in whole-pack merges and checks saved layers against the proposed layout.

[0.1.86](../dist/studio/QA-0.1.86.md) extends saved-layer checks to manual merges, exact cleanup and automated project copies.

[0.1.87](../dist/studio/QA-0.1.87.md) adds background texture conversion, expanded shortcuts and comparison menus, and preserves the selected garment pair during clipping refinement.

[0.1.88](../dist/studio/QA-0.1.88.md) adds paged review and selective resizing for imported texture variations.

[0.1.89](../dist/studio/QA-0.1.89.md) adds content checks for missing assets in an open project.

[0.1.90](../dist/studio/QA-0.1.90.md) improves duplicate review for re-exported meshes with reordered vertices and triangles.

[0.1.91](../dist/studio/QA-0.1.91.md) reduces renderer memory spikes while browsing. See the [desktop stability checks](desktop-stability.md).

[0.1.92](../dist/studio/QA-0.1.92.md) groups [batch actions](workstation.md#batch-edit) into five collapsible sections.

[0.1.93](../dist/studio/QA-0.1.93.md) adds [affected outfit records](migration.md#affected-records) to clothing ID migration.

[0.1.94](../dist/studio/QA-0.1.94.md) keeps saved outfit undo and redo across restarts after a project save.

[0.1.95](../dist/studio/QA-0.1.95.md) shows the next outfit action in Operation history and includes source file notices in the exported inventory.

[0.1.96](../dist/studio/QA-0.1.96.md) uses authored mip levels in the Direct3D viewport.

[0.1.97](../dist/studio/QA-0.1.97.md) monitors up to 2,048 folders during background validation, including separate physics folders.

[0.1.98](../dist/studio/QA-0.1.98.md) keeps monitored folders active across the former 30-second validation cut-off.

[0.1.99](../dist/studio/QA-0.1.99.md) fixes wardrobe links after optimisation, explains skipped duplicates and excludes invisible materials from clipping checks.

[0.1.100](../dist/studio/QA-0.1.100.md) adds transparent diffuse findings, cut-out checks, variation outcomes in merge previews and embedded asset verification.

[0.1.101](../dist/studio/QA-0.1.101.md) adds page navigation, corrects reserved texture previews, protects newer recovery copies, and checks migration and resource conflicts.

[0.1.102](../dist/studio/QA-0.1.102.md) adds fixed camera focus on clipping, native RGBA differences and saved hairstyle migration.

[0.1.103](../dist/studio/QA-0.1.103.md) preserves framing between duplicate models, improves sparse artwork comparison and keeps clipping diagnostics visible during GPU orbit.

[0.1.104](../dist/studio/QA-0.1.104.md) adds private diagnostic snapshots, checks recovery and rollback identity and reuses character layers in the browser.

[0.1.105](../dist/studio/QA-0.1.105.md) adds direct comparison exit, bulk duplicate merging, project-owned optimisation and automatic clipping checks for the displayed pose.

[0.1.106](../dist/studio/QA-0.1.106.md) adds texture ID exports for bulk cleanup, protects downstream IDs and preserves saved looks during individual and marked optimisation.

[0.1.107](../dist/studio/QA-0.1.107.md) keeps valid duplicate groups actionable when other models or companion assets are unavailable and checks saved looks before creating optimised copies.

[0.1.108](../dist/studio/QA-0.1.108.md) lists unreadable files in the whole-pack review and allows conversion of readable resources while keeping all garment rows.

[0.1.109](../dist/studio/QA-0.1.109.md) measured a 72.0 ms median for repeated validation of 1,500 garments and clears stale results on cancellation.

[0.1.110](../dist/studio/QA-0.1.110.md) adds paged in-app reviews for garment and marked texture changes and export limits. The first garment appeared in 662 ms on a local 1,500-garment fixture with warm files.

[0.1.111](../dist/studio/QA-0.1.111.md) uses authored tangent directions on supported static garments, retains external outfit links during duplicate merging and limits batch optimisation to reviewed files that need resizing.

[0.1.112](../dist/studio/QA-0.1.112.md) previews folder merges with filtered export IDs and restores the selected garment and colour after reopening a shared model.

[0.1.113](../dist/studio/QA-0.1.113.md) attaches rigid props during animation, previews shifted IDs and saved outfits when merging a folder, separates shared-model favourites and protects incomplete appearance records.

[0.1.114](../dist/studio/QA-0.1.114.md) lets compatible duplicates merge into garments used in saved looks, keeps optimised assets in place on save and separates catalogue thumbnails by hat and heel settings.

[0.1.115](../dist/studio/QA-0.1.115.md) adds persistent update status, verified startup switching, recovery after an interrupted launch and four component attribution texts.

[0.1.116](../dist/studio/QA-0.1.116.md) keeps comparison pairs visible while editing marks, restores default clothing when pinned layers fail and refreshes cross-project warnings. A 1,500-garment library took 58.2 ms at the median to recheck. The denser 43,500-file fixture took 160.8 ms.

[0.1.117](../dist/studio/QA-0.1.117.md) brings both 1,500-garment fixtures below the 100 ms repeated validation target. The 43,500-file fixture took 39.9 ms at the median. Duplicate cleanup identifies specific differences and an unchanged optimisation review offers a report-only save.

[0.1.118](../dist/studio/QA-0.1.118.md) carries authored surface directions through skeletal playback, avoids replacing undrawn motion frames, checks catalogue source revisions and protects backup rotation and sparse outfit migration.

[0.1.119](../dist/studio/QA-0.1.119.md) restores the previous selection after duplicate review, exports split and wipe comparisons and reveals the latest optimisation report.

[0.1.120](../dist/studio/QA-0.1.120.md) restores shortcuts with active filters, interrupts obsolete garment decoding and preserves previous package checksums during updates.

[0.1.121](../dist/studio/QA-0.1.121.md) shares body textures and skeletons across garments, coalesces orbit timers and measures first selections through the matching window draw.

[0.1.122](../dist/studio/QA-0.1.122.md) preserves changed backups, rechecks staged imports before publication and flags conflicting clothing slots during ID migration.

[0.1.123](../dist/studio/QA-0.1.123.md) keeps Exit comparison available when saving a view or adjusting texture warnings. Escape restores the previous marks and browser layout.

[0.1.124](../dist/studio/QA-0.1.124.md) restores fitted framing and the active camera bookmark. Linked looks follow repeated optimisation even while an archive is away. A 10,000-row project reopened in 542–609 ms.

## Performance and distribution

The [0.1.123 performance checks](../dist/studio/QA-0.1.123.md#performance-on-the-rtx-3080) measured 149.1–164.5 distinct draws per second with eight layers at native 1080p. Repeat validation of 1,500 garments took 43.6–48.8 ms after initial analysis.

The [wardrobe timing comparison](wardrobe-timing.md) covers [0.1.49 search and navigation](../dist/studio/QA-0.1.49.md) and 0.1.48 selection latency. Large manifests use a persistent index tied to the source digest. Background scanning of folders, selected clothing files and dropped model sets allows navigation during discovery. ZIP and FiveM resource imports with an open project stage a new project in the background. Version 0.1.40 also scans Durty and grzy folders, project files and garment lists in the background with a project open. Managed copies, selected garments and project merges are prepared in a temporary folder and published after the original document passes the revision check. Version 0.1.41 also stages linked grzy imports, opens new project tabs and renders their first frame in the background. Native prompts can still interrupt navigation. Validation reuses unchanged results. In the [0.1.32 tests](../dist/studio/QA-0.1.32.md), 20 repeated validations of 1,500 garments took 107.8 ms at the median, above the 100 ms target. A [development comparison](validation-timing.md) measured a 59.7 ms median over ten checks with folder change tracking. The slowest took 102.7 ms. [0.1.54](../dist/studio/QA-0.1.54.md) prepares animated, rule-driven and painted outfits on a worker for up to 32 preview rows. [0.1.55](../dist/studio/QA-0.1.55.md) extends worker assembly to larger outfits and pages the layer inspector. Preview requests superseded by newer selections are discarded. Automatic GPU budgeting and mip selection limit transfers while retaining decoded sources in system memory.

The [earlier physical display test](../dist/studio/QA-0.1.13.md) is historical. The [three-hour 0.1.25 test](../dist/studio/QA-0.1.25.md#three-hour-stability-test) covered rendering and validation through MCP. On [0.1.21](../dist/studio/QA-0.1.21.md), cached switches completed application draws within 30 ms in the measured cases. Capturing and checking those pixels can take longer. Integrated and lower-end graphics remain untested.

[Private updates](workstation.md#private-offline-updates) can automatically stage a local build using an independently trusted digest. Ctrl+K also offers manual preparation, verification and rollback. After you confirm a specific release, the original launcher opens it automatically. A failed first launch falls back to the original on the next start. The installer and portable executable are unsigned. The [0.1.124 build evidence](release-dependencies.md) separates the Cargo metadata, compiled dependencies and matching Windows linker records. The [dependency review](dependency-licences.md) lists unresolved declarations and attribution checks alongside dependency paths. Public release still needs signing, a complete licence and asset redistribution review, clean Windows 10 and 11 installations, broader hardware testing and live FiveM validation.
