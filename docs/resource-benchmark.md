# Three-hat FiveM resource comparison

On 20 December 2026, Studio imported a Durty 3.2.0.5 add-on with three female head props, three YTDs and first-person metadata. The installed grzyClothTool 1.0.0 build df4f9d51 reported no matching YDD files when opening `mp_f_freemode_01_mp_f_hatcheck_shop.meta`. Its Open addon dialog accepted a disposable copy of the same metadata after removing the trailing `_shop` in the filename. Both metadata files had SHA-256 `5a90d413c0320b5d15bb1621a6686d594e0f81802f26cd87d6a92290bb29764c`. This control tested file selection only. Renaming metadata alone would invalidate the manifest.

Studio's editable import and add-on build produced `mp_f_freemode_01_mp_f_hatcheck.meta` with a matching manifest. All six YDD and YTD contents matched by digest and multiplicity. grzy Open addon reported success on the rebuilt file. This checks acceptance in the desktop UI. It does not establish fidelity of every field inside grzy.

## Studio timings

A fresh desktop launch of grzy build `df4f9d51` stopped at its updater splash during this check. Durty `3.2.0.8` opened its project window with the license indicator off. Neither launch produced an equivalent timed workflow.

The packaged build `850df1d3ca4a` completed six fresh trials on the same three-hat fixture. Median elapsed times were 20.67 ms for import, 17.89 ms for edit and save, 39.62 ms for preview, and 28.53 ms for build. Maximum process working sets were 12.16, 11.73, 13.47, and 13.27 MiB respectively. The raw results are in `target/compare-hats-850df1d3.log`. The latest competitor review identified the installations and fixture but did not collect equivalent measurements.

Six trials per build in alternating order on Windows. Each operation starts a new MCP process. Each cell gives median elapsed milliseconds and maximum process peak working set in MiB across the six runs. Memory excludes child processes and GPU allocations. The preview is a PNG request, separate from interactive viewport performance.

| Operation | 6823c4fa | a9e35ba3 |
| --- | ---: | ---: |
| Managed folder import | 37.78 / 13.42 | 32.99 / 12.25 |
| Tag one item and save a new revision | 36.87 / 13.16 | 30.40 / 11.73 |
| Render first item at 512 × 512 | 46.78 / 15.24 | 46.21 / 13.58 |
| Audit and build FiveM resource | 31.04 / 14.85 | 28.88 / 13.28 |

The small fixture emphasizes process startup. A representative large collection needs separate measurement. grzy reported 1.043 seconds for the renamed control and 0.109 seconds for Studio output in different sessions. Durty opened a previous project on startup. Neither observation supplies equivalent timings or comparable memory figures for a three-way ranking.

## Repeat on the local fixture

```powershell
py scripts/benchmark_resource.py target/compare-hats dist/vClothTool.exe dist/studio/vclothtool-v0.1.0-windows-x64.exe --runs 6
```

The script accepts a self-contained add-on folder and one or more Studio executables. Use a project with a renderable first item and unchanged source assets on export. Confirm build hashes before comparing.

## Captured measurements

```text
Asset counts Counter({'.ydd': 3, '.ytd': 3})
vClothTool.exe 1 {'import_project': (46.61, 13.39), 'edit_project': (35.58, 13.16), 'preview_item': (48.28, 15.21), 'build_project': (30.79, 14.7)}
vclothtool-v0.1.0-windows-x64.exe 1 {'import_project': (35.73, 12.21), 'edit_project': (30.57, 11.72), 'preview_item': (46.13, 13.55), 'build_project': (28.43, 13.2)}
vclothtool-v0.1.0-windows-x64.exe 2 {'import_project': (32.82, 12.19), 'edit_project': (31.53, 11.7), 'preview_item': (46.28, 13.57), 'build_project': (29.75, 13.23)}
vClothTool.exe 2 {'import_project': (37.63, 13.42), 'edit_project': (39.52, 13.16), 'preview_item': (46.38, 15.24), 'build_project': (30.16, 14.78)}
vClothTool.exe 3 {'import_project': (36.94, 13.42), 'edit_project': (37.0, 13.16), 'preview_item': (44.52, 15.17), 'build_project': (31.29, 14.85)}
vclothtool-v0.1.0-windows-x64.exe 3 {'import_project': (31.98, 12.25), 'edit_project': (28.8, 11.72), 'preview_item': (46.36, 13.58), 'build_project': (28.87, 13.28)}
vclothtool-v0.1.0-windows-x64.exe 4 {'import_project': (33.08, 12.23), 'edit_project': (39.99, 11.73), 'preview_item': (45.42, 13.5), 'build_project': (28.65, 13.18)}
vClothTool.exe 4 {'import_project': (39.17, 13.39), 'edit_project': (35.16, 13.16), 'preview_item': (47.09, 15.21), 'build_project': (31.89, 14.6)}
vClothTool.exe 5 {'import_project': (37.93, 13.38), 'edit_project': (36.74, 13.15), 'preview_item': (48.3, 15.17), 'build_project': (29.04, 14.6)}
vclothtool-v0.1.0-windows-x64.exe 5 {'import_project': (33.04, 12.19), 'edit_project': (30.23, 11.73), 'preview_item': (46.04, 13.57), 'build_project': (35.96, 13.24)}
vclothtool-v0.1.0-windows-x64.exe 6 {'import_project': (32.94, 12.18), 'edit_project': (28.61, 11.72), 'preview_item': (46.32, 13.55), 'build_project': (28.89, 13.2)}
vClothTool.exe 6 {'import_project': (36.72, 13.39), 'edit_project': (37.12, 13.16), 'preview_item': (46.47, 15.18), 'build_project': (32.23, 14.71)}
6823c4fa median ms / max working set MiB
import_project 37.78 13.42
edit_project 36.870000000000005 13.16
preview_item 46.78 15.24
build_project 31.04 14.85
a9e35ba3 median ms / max working set MiB
import_project 32.989999999999995 12.25
edit_project 30.4 11.73
preview_item 46.205 13.58
build_project 28.880000000000003 13.28
```
