# Performance audit for low-spec clients

29 December 2026 · Windows x64 · baseline commit `a6871ce`

Thirty parallel reviews covered application modules, shaders, the vendored GPUI and macro sources, build and release tooling, scripts, and installer. The priority was keeping editor interaction responsive under RAM and VRAM pressure. The tables describe changes in this working tree. Complexity is per operation. Hash table costs are expected costs. Buffer sizes describe payloads and exclude allocator, driver and process overhead.

## Good

| Existing choice | Why keep it |
| --- | --- |
| Virtualised library and paged review lists | Constructing V visible controls costs O(V). Every visible row needs drawing. Eagerly constructing hidden rows would add work and retain more state. |
| Cached query results and grouped row positions | Unchanged queries reuse the same shared rows. A grouped position lookup costs O(1), the lower bound for returning an index. Revision and identity checks keep edits visible. |
| Resident Direct3D geometry and native frame delivery | Orbiting a static garment needs zero new mesh uploads. Native surfaces avoid transferring every pixel through CPU memory. The software path remains available for older adapters. |
| Bounded queues, latest-request cancellation and byte-limited caches | Discarding obsolete results prevents requests from building up behind a slow device. Unbounded caching could save some recomputation at the cost of paging. |
| Streamed hashing, copy and validation | Checking every byte of B bytes requires Ω(B) work. A single pass with fixed scratch is optimal in time and auxiliary space for that guarantee. |
| Spatial partitions for clipping and fitting | Pruning by bounds avoids most unrelated faces while preserving exact tests. Approximation could be faster but might miss intersections. |
| Existing pack link grouping and reorder permutations | Connecting each member to a representative avoids a cross product. A full reorder visits each row once, optimal when every row can move. |
| Build-time shaders, frame-by-frame Blender export and single-payload installer | These remove shader compilation from native startup, keep live export frames independent of sequence length and avoid a second installation payload. |

## The ugly

These were the highest growth or memory risks. The fixes below are implemented.

| Area | Failure mode | Fix and cost |
| --- | --- | --- |
| Preview lifetime and GPUI atlases | Replacing tattoo and embedded images could leave old tiles resident. One 512×512 BGRA frame carries 1 MiB. Windows shared pages stranded freed buckets and invalid requests could allocate unusable pages. Metal retained stale keys. | Track both previews in window eviction, free shared buckets, reject invalid dimensions and remove Metal keys on first release. Expected O(1) key removal. Partially occupied atlas pages can still retain free space. |
| GPU upload and worker | Compaction duplicated 152-byte vertices. The worker also retained uploaded geometry. | Store two 32-bit offsets per input vertex and write directly to mapped memory. At two million vertices the two compaction arrays need up to 16 MB versus 312 MB for the old payload. Release up to 304 MB of CPU vertices after upload. Keep counts and ranges for swaps. These maxima occur at different stages. |
| CPU clipping and body fitting | Many poses repeatedly skinned excluded layers and calculated unused normals. Recursive BVH sorting cost O(F log² F) for F faces. Registration repeatedly cloned meshes and rebuilt connectivity. | Reuse position buffers and skeleton calculations, skin participating layers only, partition at medians in O(F log F), share the target tree and compute only required normals. Use linear selection for percentiles. |
| Texture dictionaries and duplicate scans | E entries could trigger E+1 inflations of a B-byte resource and quadratic bounds checks. Batch renames rescanned entries per request. | Inflate once, sort bounds and process one image at a time. Ordinary artwork work is O(B + E log E + decoded pixels). Batch metadata is O(E log E + R log R) for R edits. Unusual layouts retain conservative validation. |
| Large images | Equal-size comparisons made four redundant RGBA buffers. Painting used a byte per covered pixel. | Borrow input pixels and crop into the output, avoiding roughly 126.6 MiB at 3840×2160. Pack stroke coverage into bits, reducing 4096² masks from 16 to 2 MiB. Both remain O(pixels). |
| UV repacking | Ordered maps per triangle corner and repeated cell lookup per pixel wasted CPU. | Direct vertex indexing changes O(I log V) to O(I + V) for I indices and V vertices. Precompute atlas addressing with O(width + height) scratch. Writing pixels remains linear. |
| Import and recovery | Ambiguous names repeatedly hashed candidate bytes. Mask recovery rescanned directories and tattoo recovery searched a growing list. | Cache fingerprints within a plan and revalidate at approval. Scan mask directories once per resource. Index tattoo names for expected O(existing + incoming) time and space. |
| Bulk operations and review | Small edits cloned entire projects. Each optimisation checkbox rescanned all files and maps. Reservation appends rescanned a growing list. | Stage selected payloads only, with O(N) borrowed references when cross-row checks are needed. Maintain review totals incrementally. Appending A reservations to N garments takes expected O(N + A) instead of O(AN + A²). |
| Catalog, journal and verification | Serialized trees, cloned paths and decompressed assets overlapped in memory. Verification could retain 256 MiB merely to count decoded bytes. | Stream catalog rows and journal records, borrow path keys and move decoded strings. Verify DEFLATE into a sink with 64 KiB scratch plus decoder state. Keep exact length checks. |
| Migration and packaging | R changes scanned B offsets each. Manifest edits repeatedly shifted the remaining text. ZIP verification issued roughly two system calls per entry. | Sort offsets once and binary-search in O((B + R) log B). Rebuild manifests in one pass after sorting edits. Buffer central records in 64 KiB chunks. Oversized records and truncation remain checked. |
| Generated tattoo configuration | Loading A additions into E existing entries repeatedly searched a growing list, O(AE + A²). | Temporary per-list indexes take expected O(E + A) time and space and preserve duplicate handling in both Lua integrations. |

## Bad

| Area | Waste removed and remaining cost |
| --- | --- |
| Grid and inspector | Ordered filtered-row lookups use O(log N) binary search instead of O(N). Recent visits preserve their custom order. Layout iterates source indices without a copy. Auto-sized GPUI lists avoid a second sample measurement. Closed sections skip control creation and review totals reuse counters. |
| Rendering | CPU picking samples alpha without shading. Wireframe lengths are calculated once per triangle. Wrapped taps replace integer remainder with a bounded correction. Windows reuses zero-offset buffer views and avoids formatting success diagnostics. Pixel work still depends on coverage. |
| Animation and IPC | Direct bone-slot lookup replaces repeated tree searches. Validate vertices while decoding hot blocks. Cached layer clones run outside the lock. Resize reports reuse known texture totals. |
| Image and file I/O | Read thumbnails into the final allocation, bypass row processing for packed DDS, borrow unchanged images and avoid discarded mip work. Stream OBJ lines and compressed import blocks. Scratch still scales with the longest line or largest block. |
| Project operations | Skip serialization of identical rows while checking referenced assets. Compare mesh bytes in 32 KiB chunks. Probe the smaller conflict set. Same-name relinking uses batches of 128 identity handles plus a probe, bounding open files at the cost of additional passes. |
| Pack, outfit and audit | Index requested outfit lookups for larger workloads. Restrict removal maps to affected slots. Parse variation effects once, batch lens edits and merge sorted removals linearly. Reuse staging directories and release nested filename indexes early. |
| Search and tools | Refine change queries from previous matches on append and rescan on deletion. Share Quick Look paths, bound paste scratch, avoid unnecessary snapshots and sort issues by borrowed keys. Single-row shader and turntable calls validate selected assets and shared metadata. Missing unrelated assets no longer block those calls. |
| Startup and distribution | Reuse progress buffers and verified rollback digests, buffer diagnostic JSON and compare release files in chunks. Activation still verifies the staged pair. Sandbox packaging streams payloads instead of retaining both executables. |

## Remaining limits

Exact software rasterisation can still approach O(triangles × pixels) under heavy overdraw. Fully overlapping geometry, coincident seams and near-identical duplicate candidates can still require quadratic comparisons. Bounds and early rejection help ordinary cases. Any further pruning must preserve exact hit, seam and duplicate decisions. Very large shared-name groups may still require repeated probes. Reports that reflect external edits still inspect live files. These are residual costs and useful targets for workload-specific profiling.

## Verification and measurements

The locked Windows release build succeeded. The Rust suite with `ui-tests` passed 1,029 tests. Of 93 opt-in tests, 20 additional GPU and worker checks passed separately with the matching release executable, leaving 73 unrun. Those include external assets, desktop, Blender and profiling cases. The release and licence script checks passed 23 tests. The macOS atlas change was reviewed statically on Windows.

### Direct measurements

| Workload | Before | After | Scope |
| --- | ---: | ---: | --- |
| ZIP directory verification | 285–319 ms | 2–4 ms | Four runs of extracted optimized Rust functions, 100,001 synthetic 96-byte records with a warm filesystem cache |
| Illenium tattoo list | 1.330 s | 0.014 s | Lua 5.4.6, 5,000 additions followed by a duplicate load, one synthetic run |
| ESX tattoo list | 1.134 s | 0.012 s | Same test, one run |
| Sandbox package peak | 200.08 MiB | 104.18 MiB | Python traced allocations for a 79,768,064-byte executable and 40,225,861-byte installer, extracted contents checked |
| First page of 50,000 garments | 28.30 ms | 23.52 ms | Median of three fresh processes on an 8,088,916-byte synthetic project |
| Warm page | 5.88 ms | 5.84 ms | Median of three per-process medians. Same-size edits and missing-file checks passed |

Page and GPU comparisons used the previous local release binary (SHA-256 prefix `3a117b8a52ca`, exact source revision unverified) and the new locked release (`a9a6331f4af5`). The page fixture shares a single model. It does not simulate 1.4 million distinct texture files. Cold page timings varied substantially. Use these as smoke checks.

### Windows native delivery

The machine had an RTX 3080. The synthetic VCL6 grid used 24,576 vertices and a 1024² texture. Both workers used the same direct surface path. Each size had five warmups and 50 timed submissions per run. Values are medians across ten runs per worker in alternating ABBA order. Each worker's shared output was checked against its buffered result. Times include the worker response and surface fence, excluding app layout and final presentation.

| Size | Before median, ms | After median, ms | Before p95, ms | After p95, ms |
| --- | ---: | ---: | ---: | ---: |
| 800×800 | 0.2094 | 0.2171 | 0.3109 | 0.3280 |
| 1280×720 | 0.1361 | 0.1351 | 0.2609 | 0.2654 |
| 1280×1280 | 0.1322 | 0.1337 | 0.2127 | 0.2178 |
| 1920×1080 | 0.1285 | 0.1360 | 0.2085 | 0.2189 |
| 2048×2048 | 0.1299 | 0.1314 | 0.1909 | 0.2000 |

Four median times and all five p95 times increased slightly. The largest median increase was 0.0077 ms. Keep the reduced geometry footprint for memory-constrained clients and remeasure on integrated graphics. This test establishes no FPS gain. Peak application memory under real low-end hardware pressure remains unmeasured.

### Reproduction

Run `cargo build --locked --release` and `cargo test --locked --features ui-tests -- --test-threads=4`. Set `VCLOTH_WORKER_EXE` to the absolute release executable for the additional tests.

```powershell
cargo test --features ui-tests --locked -- --ignored --test-threads=1 preview::gpu::tests::hardware_ preview::worker::tests::hardware_ preview::worker::tests::isolated_ hardware_uv_and_bone hardware_uv_playback hardware_orbit_preserves_crossings hardware_mirrored_tangents hardware_adaptive_outfit hardware_hdr_materials hardware_image_plane hardware_skin_highlights
py -B scripts/benchmark_project_pages.py BEFORE.exe AFTER.exe AFTER.exe BEFORE.exe BEFORE.exe AFTER.exe --count 50000
```

For the delivery comparison use [benchmark_native_viewer.py](../scripts/benchmark_native_viewer.py)'s `measure(test, worker, fixture, True)` with both workers and a fixture created via `bench(None, b"VCL6")`. The script's default previous-worker mode uses buffered delivery, so calling the helper directly matters. See the [earlier audit](performance-audit.md) for the separate full asset stress workload.

## Viewport follow-up

The earlier delivery comparison found a small slowdown. A repeat with the fixes below reversed the median regression. The original experiment used one shared client and a single opaque batch. It bypassed editor camera fitting and cannot identify which original change caused the slowdown.

### What changed

- **Camera framing.** The resident scene now remembers the exact extrema for the last rotation. The previous block scan touched at least one point per 128 vertices and could visit all V. An eligible fixed-angle pan, zoom or resize now retrieves the extrema in O(1) time and O(1) additional space. Changes of angle still cost O(V) worst case. Static bounds remain limited to 128 through 1,000,000 points. Immutable posed points use the block accelerator too. The floor grid keeps its bind-space framing. A moving pose can still need new positions.
- **Shadows.** Resolve immutable foot contacts once per resident pose. Later requests reuse them in O(1) instead of searching the rig. Projecting contacts remains camera dependent.
- **Submission.** Reuse one-slot IPC queues, omit empty cache-discard commands and avoid repeated profiling setup. The renderer keeps unchanged geometry, shader and material bindings across plain resident draws and skips overlay setup when there are no lines. Changes of scene, skinning or overlays invalidate the relevant bindings. Submission still scales with batches, overlay lines and palette size. GPU work still depends on vertex count, coverage and overdraw.

### Measurements

An optimized Rust microbenchmark compared the old and new projection functions using the same synthetic curve as the bounds unit test, with a fixed rotation and prebuilt blocks. The median of seven timed loops at 1,000 / 10,000 / 100,000 / 1,000,000 points was 772 / 5,962 / 17,354 / 159,517 ns before and 11 / 8 / 8 / 7 ns for warm cache hits. The test checked equal extrema. These times isolate bounds lookup.

For native delivery the same RTX 3080 and VCL6 grid were used again. Each pair ran ten times per build in ABBA order. Times below are microseconds. The audited release was `a9a6331f4af5` and the fixed release was `c3554fc567e1`. Each used its matching UI test client. The last two columns hold the new client constant for a separate comparison.

| Size | Audited median | Fixed median | Audited p95 | Fixed p95 | Worker only, audited median | Worker only, fixed median |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 800×800 | 219.25 | 203.50 | 301.35 | 306.75 | 219.10 | 208.90 |
| 1280×720 | 155.90 | 136.35 | 250.35 | 241.80 | 150.10 | 141.80 |
| 1280×1280 | 148.45 | 135.60 | 205.15 | 185.75 | 145.65 | 140.05 |
| 1920×1080 | 152.45 | 133.70 | 215.10 | 179.65 | 152.45 | 138.90 |
| 2048×2048 | 145.20 | 128.55 | 200.35 | 176.55 | 149.15 | 136.90 |

Median delivery fell 7.2–12.5% across sizes. Paired p95 rose 5.4 µs at 800×800 and fell at the other four sizes. All five worker-only medians and p95s fell. Against the earlier pre-audit executable in a separate paired run, medians fell 8.2–11.0% and all p95s fell. These comparisons cover frame delivery on this workstation. They do not establish low-end FPS.

The release build, 1,029 regular tests with UI features, and 20 opt-in hardware checks passed after the fixes. The remaining 73 opt-in tests were outside this run. The fixture test now rejects blank output and checks the direct surface against buffered pixels. To repeat, preserve the test and worker binaries from both builds and run the following command. Supply the same test binary twice to isolate worker changes.

```powershell
py -B scripts/benchmark_native_viewer.py --direct-pairs OLD_TEST.exe OLD_WORKER.exe NEW_TEST.exe NEW_WORKER.exe
```
