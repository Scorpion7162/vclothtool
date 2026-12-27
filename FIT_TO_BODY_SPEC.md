# Fit to Body | vClothTool implementation specification

**Antigravity handoff • Revision 2 • Experimental Legacy MVP • Design only**

## 1. Decision and scope

Implement a deterministic CPU fitter for clothing authored against a known reference body in a shared rest frame. Bind the garment to the **source** surface once. Transport the offset through corresponding triangles, regularize the displacement on the garment graph, then solve contact against the actual **target**. Patch a copy of the original YDD. Keep the existing viewer and build pipeline.

**First task for Antigravity: complete phase 0 and report the evidence.** Prove the fit headlessly on Ashe’s actual clothing before building a writer or interface. Phases 0–3 deliver the MVP. Implement one phase at a time. The phase assignments below govern the detailed engineering notes throughout this document.

**Product test:** select the original trousers, choose Female Freemode and a custom BBL target, press **Fit**, inspect Before/After and export a new YDD. A recognized pair requires no pairing dialog, landmarks, rig confirmation, Blender or advanced settings. A recognized pair has an exact, validated profile or passes the automatic correspondence checks below. Names alone establish nothing about a body. No claim about Durty’s internals.

|Scope|Build only what this stage needs|
|---|---|
|Prototype • 0–1|Read-only inventory, actual pair correspondence, one garment at finest level, displacement transfer, simple contact correction, numeric report and comparison views. No UI, persistent map editor, batch scheduler or binary writer.|
|Safe export • 2|One standalone Legacy garment YDD, every populated level and drawable, shading, bounds, protected-byte comparison, independent reopen and FiveM verification.|
|Quick Fit • 3|Single-file workflow, background solve, A/B, reset, undo/redo and reviewed export. Reuse scratch reload. No project schema change.|
|Advanced Fit • 4|Optional regional controls, manual registration, difficult shells, full contact solver, diagnostic overlays and project-copy workflow including alternates.|
|Scale • 5|Batch, persistent performance tuning and any justified preview fast path.|

Indexed matching is a fast path. If the primary real pair is remeshed, **automatic cross-topology fitting for that pair is a phase 1 requirement**. If the primary pair is indexed, use a second remeshed pair to assess demand and record coverage separately. Do not claim general custom-body support from one successful pair.

**Evidence convention.** §2 reports local observations. External references in §§3 and 8 describe prior techniques and format evidence. All APIs, limits, algorithms, UI, pass thresholds and milestones below are proposals. Values are initial engineering targets, not measured results. §11 lists assumptions to validate.

|User outcome|Acceptance contract|
|---|---|
|Choose bodies|Select source and target YDDs or saved body profiles. Resolve compatible parts and rig automatically. Explain unsupported pairs in plain language.|
|Fit automatically|One Fit command after preflight. Same settings and input bytes reproduce the same inflated payload on the same build and CPU. Zero strength is byte-identical.|
|Control fit|Quick Fit defaults to 100% strength and 2 mm minimum clearance. Advanced adds feathered regions and pins. Excluded positions remain fixed.|
|Inspect|A/B switch with locked camera, texture, LOD, pose and unmodified target. Display problem locations and counts per file and LOD.|
|Recover|Undo/redo session edits, reset and cancel without disk changes to inputs. Save only to unused destinations.|
|Convert many (phase 5)|Preflight selection, reuse body pair, cancel, review item outcomes. All variants of each item succeed together.|
|Use in game|Reopen every exported file and pass §7 safety gates. Independently inspect and equip representative outputs in FiveM before releasing a profile.|

Exclude skeleton retargeting, new weights, simulation, remeshing, Enhanced writes, arbitrary pose conversion, automatic garment segmentation and texture baking. Loose skirts bridging legs, thick folded jackets, rigid accessories, embedded skin and cloth physics require explicit handling below. Do not advertise universal fitting.

## 2. Repository map and integration boundaries

Local working tree inspected by filesystem. At review time most source was untracked. Git HEAD alone omits the application. Preserve local work. The root Cargo package is a Rust 2024 application. Cargo.toml already supplies glam, rayon, anyhow, tempfile, sha2, serde/json, rfd, same-file and local GPUI. Windows rendering uses D3D11. Keep the solver independent of UI and GPU. No new runtime, Blender bridge, ML model or numerical package is needed.

|Existing path and symbol|Observed behavior and integration consequence|
|---|---|
|src/main.rs • Action, Studio, install_preview, queue_preview, viewport_camera|Desktop state and command dispatch. Follow RepackUv through enum, menu, dispatch, enablement and labels. Add mod fit and a tab-bound session.|
|src/tools.rs • RepackUv button, src/workbench.rs • Studio::repack_uv_copy|Existing mesh tool and saved-project copy flow. Add Fit to Body beside UV tools. Reuse destination checks, scratch lifetime and project-copy policy. Move costly work to background.|
|src/pack.rs • Item, export, src/project.rs • save_copy, src/project/history.rs • Snapshot|Item.model and alternates identify model files. Project history exchanges project state. It cannot restore overwritten external bytes. Use immutable originals and a separate fit history. save_copy stages managed assets and looks.|
|src/outfit.rs • Scene, Appearance, Loaded|Scene.base, body_choices, body_textures, hidden_bodies, alt and lod describe viewer state. Offer visible base layers as candidates. Retain TempDir ownership for extracted bodies. Appearance.reduce_clipping must be off during assessment.|
|src/preview.rs • Resource::open, buffers, Buffers, drawable_lod, Preview::load_resource, load_at, lod_stats, available_lods|Resource holds inflated bytes and system-page size. Viewer selects a level and can fall back. It flattens per-geometry vertices to [x,y,z,u,v], normals, skin, u32 triangles, sections and surfaces. Audit and reuse paths can omit arrays. Preserve original physical addresses separately.|
|src/preview/rig.rs • Rig::read, src/preview/animation.rs, src/preview/playback.rs|Private rig includes hierarchy, tag, transforms and inverse bind. Skin bytes resolve through geometry palettes. Add a narrow checked adapter inside preview for rest metadata and pose tests.|
|src/preview/materials.rs, layer_cache.rs, gpu_frame.rs, gpu.rs, viewport.hlsl, worker.rs|Materials and layered preview feed rendering, including resident orbit and skinned worker paths. Use ordinary fresh Preview loads and immutable distinct paths. No solver in shaders or worker protocol.|
|src/preview/clipping.rs • Preview::reduce_body_clipping, src/preview.rs • fit_outfit|First operates on body layers for display. Second applies heel/floor offsets. Neither supplies garment writeback or contact validation.|
|src/preview/exchange.rs • load_obj, export_obj|OBJ interchange loses binary identity and skin information. Never round-trip through OBJ.|
|src/uv_repack.rs • Mesh::read, repack_with, Mesh::write, src/texture.rs • write_resource|Closest existing guarded all-level binary edit. Reuse traversal checks and original header compression. UV packing modifies unrelated data and must never run as part of fitting.|
|src/progress.rs • checkpoint, src/verify.rs, src/resource_report.rs, src/package.rs, src/publish.rs|Use existing cancellation and downstream resource/build checks. No new archive writer. src/mcp.rs exposes UV tools separately. Leave remote mutation out of desktop scope.|

Other repository areas include import/migration (dct, grzy, pack/recover), metadata, project persistence, texture tools, DLC/alt:V/OIV packaging, audits, scripts, installer, vendored compatibility and generated target/dist outputs. None needs a second deformation path. Consult docs/viewer-native-audit.md and docs/viewer-performance-audit.md for renderer regression context. Keep generated files and third-party GPUI untouched.

## 3. Technique selection and research

|Approach|Quality and cost|Decision|
|---|---|---|
|Nearest target vertex or closest target surface alone|Fast spatial search. Snaps wrinkles and switches sides at crotch, armpits and folds. Cannot tell where a point on the old hip belongs.|Use closest triangles on source for binding and target for contact only.|
|Paired triangular surfaces with barycentric anchors|Local, linear after binding, preserves authored stand-off. Depends on semantic correspondence. Hard face frames can cause ridges.|Primary method with smooth frames, confidence gates and graph regularization.|
|Triangle deformation gradients plus global reconstruction|[Sumner and Popović](https://people.csail.mit.edu/sumner/research/deftransfer/) use correspondence and optimization to transfer deformation. More flexible but requires a global solve and constraints.|Borrow local frame transport. Avoid a sparse factorization dependency.|
|Cage with mean value coordinates|A coarse enclosing cage can move loose fabric smoothly. Requires paired cages, reliable enclosure and possible dense vertex-by-cage storage. See [cage survey](https://onlinelibrary.wiley.com/doi/10.1111/cgf.15060).|Defer until loose garments justify authored cages.|
|Radial basis interpolation|For landmarks c, solve D(x)=Ax+b+Σ w_j φ(‖x−c_j‖) with affine side constraints. Dense setup O(k³), storage O(k²), evaluation O(Vk). Sparse controls can move opposite limbs and miss contact. [RBF documentation](https://docs.scipy.org/doc/scipy/reference/generated/scipy.interpolate.RBFInterpolator.html).|No default RBF. Regional landmarks can initialize registration without a global interpolant.|
|ARAP or cloth simulation|[ARAP](https://igl.ethz.ch/projects/ARAP/arap_web.pdf) alternates local rotations and a global position solve. Rigidity conflicts with required stretch. Simulation also needs fabric, seams, rest lengths and collision parameters absent from the preview.|Use bounded displacement smoothing and strain checks. Revisit ARAP only on measured failures.|

Use a flat triangle AABB tree for distance and overlap queries, following the [CGAL query model](https://doc.cgal.org/latest/AABB_tree/index.html) without linking CGAL. Build by longest centroid axis, stable median split, leaves ≤8 faces. Traverse near child first using squared point-box lower bounds. Break ties by stable face ID. Retain other plausible regions until ambiguity is resolved. Exclude degenerate body faces and report holes. A tree accelerates search, it does not determine inside/outside.

## 4. Input contract and correspondence

1. Snapshot selected Item rows, project revision, resolved files and body part choices. Hash bytes with SHA-256 while staging. Reject missing/locked inputs, reserved drawables, unsupported resources, mixed Enhanced projects for copy export, and unavailable linked files. Never modify caches or links. Decode from the snapshot.
2. Work in raw rest coordinates. No camera, heel, floor, animation, centering or preview normalization. Require a known same-space rig profile. Match weighted joints by unique tag, hierarchy and rest matrices, including parents, across models. Require translation differences ≤0.5 mm, rotation ≤0.5°, relative scale ≤0.1% after unit validation. Allow reordered palettes. Reject unresolved nonzero influences, invalid weight sums outside 255±2 for supported normalized bytes, noninvertible transforms, reflection and unexplained scale. Missing embedded skeleton requires a validated external profile mapping palette indices to the same rest rig. Never guess from gender. Compare only relevant chains, allowing extra unrelated bones.
3. Use finest populated level for each body part. Automatically group compatible surfaces by resolved bone-region coverage and rest-space extent across geometry partitions, excluding duplicate surfaces and hidden clothing. Record alignment diagnostics for the prototype and Advanced view. Validate normals against winding, manifold orientation and reviewed outward direction per component. Reject inconsistent orientation or require corrected input. Identify boundaries after logical seam stitching. Record uncovered areas.
4. **Indexed mode.** Require paired vertex counts, identical ordered triangle indices in local space, consistent part partition, matching side and dominant bone regions, and verified rest alignment. Check mapped triangles for collapses, reversals relative to local rest orientation and implausible edge ratios. Equal counts alone fail. Hash ordered topology separately from content. Reordered buffers need a map.
5. **Mapped mode.** Store a target triangle and barycentric triple per source body vertex. Indexed pairs can instead store direct target indices. Evaluate these to form a target proxy with source connectivity. Use the actual target triangles for final collision. A proxy may bridge a cavity. Sample both directions at vertices, edge midpoints and centroids in the covered region. Require p95 distance ≤2 mm and max ≤5 mm, no flipped or collapsed mapped elements, valid region labels and any independent reference landmarks within 3 mm. Reject holes in required coverage. No silent switch to garment-to-target snapping.
6. **Automatic mapped mode, phase 1 when needed.** Try an exact profile hash match first. Otherwise group all target faces by resolved anatomical region across buffers. For each shared region compute a skin-weighted centroid and 5th–95th percentile extents in the common rest axes. Initialize source vertices by blending region-local centroid translations and extent ratios using normalized source skin weights. Clamp ratios to [0.6,1.8], leave axes with negligible extent unscaled. Use this only to seed body registration. Keep garment coordinates unchanged. Reject missing required regions.
7. On this proxy run up to 20 region-restricted nearest-triangle iterations. Require normal dot ≥0.5, compatible side and motion ≤30 mm per iteration. Move 35% toward projected positions, then apply two §6.3 smoothing passes to displacement from the original body. Backtrack flips. Stop below 0.05 mm maximum change. Project once more and store target PartKey, local face ID and barycentrics per source vertex. Check §4 step 5 plus side consistency, waist/crotch/knee correspondence, and round-trip drift by registering in reverse and interpolating the reverse map at forward hits (initial p95 ≤5 mm). Check independent anatomical landmarks on benchmark pairs. Low distance alone cannot rule out a tangential slide. Reject ambiguous maps. These thresholds require calibration on the phase 0 fixtures.
8. **Advanced recovery, phase 4.** Allow importing reviewed maps and picking matching waist, crotch, hip, knee and ankle landmarks. Pin those constraints during the same registration pass. Show front, rear and inner-leg overlay for approval. Save only validated maps keyed by both body digests and profile version. Manual registration must never be a prerequisite for the primary Quick Fit benchmark.

Use profile-defined semantic bone tag sets for pelvis, left/right thigh, calf, torso and arms. Resolve through the palette first. Derive normalized region weights by summing skin contributions. Interpolate body weights barycentrically. A pelvis weight cannot distinguish seat from abdomen. For a seat-only region add a reviewed source-body face mask with feathered values at vertices, stored with the pair. No hard-coded global axis cut or invented bone IDs.

## 5. Proposed Rust boundaries

Start with src/fit.rs with fit/{binding,bvh,solve,quality,export}.rs only as complexity requires. The following API describes the eventual system. Start with owned surfaces, in-memory anchors, solve and report. Defer JSON persistence and the full module split. Put checked binary traversal in src/preview/legacy_mesh.rs so it can access private helpers. Expose only crate-visible owned data. Extract common UV traversal only after parity tests. Keep UV-specific validation separate. Put GPUI handlers in workbench.rs and panel in tools.rs or a fit_panel submodule.

~~~rust
// Proposed signatures, illustrative types. All indices validated before indexing.
struct PartKey { drawable: u32, lod: u8, model: u32, geometry: u32 }
struct Stream { base: usize, count: usize, stride: usize, fields: Vec<Field> }
struct Part { key: PartKey, stream: usize, tri: Vec<[u32;3]>, palette: Vec<u16> }
struct LegacyMesh { header: [u8;16], resource: Resource, streams: Vec<Stream>,
                    parts: Vec<Part>, bounds: Vec<BoundsRef> }
enum Anchor { Vertex { part: PartKey, index: u32 }, Face { part: PartKey, id: u32, bary: [f64;3] } }
struct PairMap { version: u32, source_hash: String, target_hash: String,
                 parts: Vec<PartMap>, profile_hash: String }
struct BodyPair { source: Surface, proxy: Surface, target: Surface, map: PairMap }
struct Binding { face: u32, bary: [f64;3], residual: DVec3,
                 confidence: f64, mask: f64 }
struct Settings { strength: f64, clearance_mm: f64, regions: Vec<RegionId>,
                  pins: Vec<VertexId>, profile: ProfileId }
struct Candidate { positions: Vec<Vec<DVec3>>, report: FitReport }
fn inspect(path: &Path) -> Result<LegacyMesh>;
fn prepare(src: &[BodyPart], dst: &[BodyPart], map: PairMap) -> Result<BodyPair>;
fn bind(mesh: &LegacyMesh, pair: &BodyPair, cfg: &Settings) -> Result<Bindings>;
fn solve(mesh: &LegacyMesh, pair: &BodyPair, b: &Bindings,
         cfg: &Settings, cancel: &AtomicBool) -> Result<Candidate>;
fn stage_checked(mesh: LegacyMesh, fit: &Candidate, path: &Path) -> Result<FitReport>;
~~~

VertexId is (physical stream ID, local index). PartMap contains source key and allowed target part keys, ordered topology hashes, anchors in source index order, region data and landmark pairs. Face IDs use original file order including skipped faces. JSON schema v1 uses zero-based integers, hashes as lowercase hex, finite triples in [0,1] summing to 1±1e−6. Validate counts and references against decoded bodies. Reject unknown versions, stale hashes, duplicate part keys and oversize arrays before allocation. Store map separately by explicit Save Map. No project schema change. Cache bindings independently of editable masks by storing source region weights and recomputing mask on edit.

FitReport records algorithm version, input digests, unit profile, settings, status, timings, per-part coverage, error quantiles, contacts, strain, seam and bounds checks, worst face/vertex IDs and actionable diagnostics. Use typed reason codes such as RigMismatch, AmbiguousBind, UnsupportedStream, BoundsSpaceUnknown, ContactUnresolved and StaleInput with path, PartKey and remediation. Distinguish unsupported, failed, review, passed and cancelled.

## 6. Numerical procedure

All equations use one rest frame. Convert mm via a confirmed units-per-metre profile. Use f64 for predicates, solves and reference comparisons, f32 at serialization. Let H be the profile's full reference height, never the height of a cropped leg mesh. Use ε=max(1e−9 units, 1e−7 H) for point coincidence and reject triangles with altitude ≤ε. Start each solve from immutable x.

### 6.1 Connectivity and binding

Build unique edges and incident faces from indices. Keep physical duplicates. Create logical equality groups for seam copies within ε with equivalent resolved weights (L1 ≤2/255), compatible attachment, matching boundary edge endpoints and coincident adjacent surface continuation. Do not merge opposing lining, nearby shells, separate LODs or mere point contacts. Preserve hard normal splits. Reject conflicting pinned/seam constraints. Use a spatial hash with neighbor cells. Track original disconnected islands and small components.

For each logical point x find closest point q on eligible source triangles. For a,b,c set e=b−a, f=c−a, r=x−a. Solve the 2×2 Gram system [e·e,e·f; e·f,f·f](u,v)ᵀ=(e·r,f·r)ᵀ. If (1−u−v,u,v) is outside the simplex, compare clamped projections on all three segments. The winning weights β give q=Σβᵢsᵢ. Avoid componentwise clamping of barycentrics.

Filter left/right contradictions when both sides have >0.7 dominance. Rank by squared distance plus (10 mm)² times squared L1 region mismatch. Prefer neighboring continuous patches on ties. If nonadjacent candidates within 2 mm of best distance predict displacements differing by >5 mm, mark uncertain. Also flag open-boundary projections, poor region agreement (L1>1), or distance >0.05H. Confidence 1 for accepted anchors, 0 for uncertain. Fill uncertain displacement only within the same garment graph from accepted neighbors by normalized Jacobi propagation, up to 12 rings. Target ≥98% direct coverage per active panel. Warn on lower coverage when interpolation is reliable. Stop on unfilled active groups or unresolved anatomical ambiguity. Reject unsupported isolated islands. Explicit rigid trim may follow a single translation averaged from approved attachment anchors, with no per-vertex correction. Warn on intersecting trim.

### 6.2 Offset transport and controls

For paired target proxy t compute q'=Σβᵢtᵢ. Interpolate normalized angle-weighted body normals n,n' with matched winding. Fall back to face normals on near-zero interpolation only if orientation is known. Let d=x−q, h=d·n and τ=d−hn. Use shortest-arc unit quaternion R=normalize([n×n',1+n·n']) in xyzw order. Reject near-opposite normals. Destination y=q'+Rτ+hn'. This maps identity exactly, preserves signed stand-off and avoids scaling thickness with hip width. Minimal twist assumes shared rest orientation. Reject large tangential rotations instead of inventing correspondence. Negative h is recorded for correction. Do not flatten all vertices to a uniform gap.

Mask m is the selected region sum clamped to [0,1], multiplied by any source face mask. Feather inside selected support using smoothstep(0,25 mm,graph distance to excluded boundary), computed by multi-source Dijkstra with rest edge lengths. Full-body selection has no artificial boundary. Pins set m=0. Use the same value across seam groups. α=strength×m. Initial displacement d₀=α(y−x). Strength range 0–1, default 1. Minimum clearance c=0–10 mm, default 2 mm. It is a lower bound, never an additive inflation on existing larger offsets. Strength zero bypasses all edits including bounds, normals and contact. Identity with insufficient gap may move at nonzero strength.

### 6.3 Regularization and large changes

Smooth **displacements** with four double-buffered Jacobi iterations. For free group i use dᵏ⁺¹ᵢ=(d₀ᵢ+λΣwᵢⱼdᵏⱼ)/(1+λ), λ=0.35, row-normalized inverse rest edge lengths capped at the inverse of 0.25 times local median length. Pinned values remain zero. Exclude unrelated components and sharp fold crossings. Include seam equality. This approximates a screened graph solve, preserves translations and leaves original wrinkles in x. Do not iteratively smooth x.

For large changes only, when one-step tests show folding, use continuation. For proxy travel >20 mm use N=ceil(max travel/20 mm) substeps, cap 12 then require intermediate authored bodies. Evaluate proxy s+t(proxy−s) at t=k/N, recomputing frames, using the original β and residual. Increment current positions by differences of successive regularized goals, retaining previous corrections. Check intermediate proxy degeneracy and strain. Use intermediate proxy for contacts and real target at final step. Backtrack proposed increments by halves up to six times on flips or collapsed faces, then subdivide the remaining step within budget or fail. Never save a partially reached target. A narrow waist and large seat may require a wider feather or a different garment. Do not compensate by changing weights.

### 6.4 Contact and thickness

**Prototype and Quick Fit.** Start with vertex contacts on the unchanged target BVH. Use the signed local gap below on reliable interior hits. For up to four passes move a free vertex outward by min(3 mm, 0.8 × max(0,c−g)) times its mobility. Apply one common correction per seam group. Skip uncertain signs, record affected sites and stop if a step creates a collapse or flip. Recheck sampled vertices, edge midpoints and face centroids after correction. Report remaining clipping under §7. Label this a sampled check. It cannot certify intersection-free surfaces. No shell pairing, full triangle-pair solve or self-collision tree required for MVP.

**Advanced solver, phase 4.** Use the following when the basic pass is insufficient.

For outward-oriented target compute closest p and signed local gap g=(z−p)·n_p at candidate z. Use face normals in interiors, normalized incident normals on edges and angle-weighted pseudonormals at vertices. For closed consistently oriented components cross-check inside/outside using parity with deterministic perturbed rays and deduplicated edge hits. Use signed Euclidean distance there. On open parts trust only interior local sheets with agreement among neighboring normals. Flag nearest boundary, conflicting signs or deep ambiguous points. Require coverage for the active region and adjacent contact bands. Never classify an open leg by global parity.

Check every vertex plus edge midpoints and face centroids. Traverse overlapping BVH boxes for exact body/garment triangle crossings and triangle distance within c, including edge-edge, vertex-face and coplanar cases. Use robust orientation tolerances, dominant-plane 2D overlap for coplanar triangles and flag indeterminate predicates. Use all body parts for collision, including the opposite leg. Broad phase for self-contact uses refitted garment boxes and excludes topologically adjacent and logical seam neighbors. Compare against pre-existing self-pairs. Do not ignore new intersections between independent layers.

For each violating sample with garment barycentrics b and mobility μᵢ=αᵢ, distribute normal correction Δzᵢ=μᵢbᵢ max(0,c−g)n_p / Σμⱼbⱼ². For crossing witnesses use the outward face normal and a small positive separation even at c=0. Zero denominator is a pinned conflict. Average concurrent corrections per group in stable order, relax by 0.8, cap movement at 3 mm per iteration and cumulative correction at 15 mm times α per step relative to the goal. Alternate with one weak neighbor pass on corrections (0.1), ending with contact. Recheck strain and intersections after every pass. Stop after 12 passes or two stagnant passes (<0.01 mm improvement with unchanged pair count). Report residual crossings, limited correction and missed clearance as quality warnings under §7. Never silently force full strength.

For explicit double shells pair corresponding inner/outer vertices from a reviewed profile or mutual nearest opposing faces with unique normal-ray hit, consistent region and rest spacing 0.5–8 mm. Freeze pair identity. Enforce signed separation along transported inner-to-outer direction within ±10% of rest spacing by equal and opposite mobility-weighted corrections before each contact pass. Recheck layer ordering and triangle intersections. Reject ambiguous thick shells for automatic export. A single sheet has surface offset only. No invented physical thickness.

### 6.5 LODs and shading

Bind each populated garment LOD independently to the same high-resolution body pair. If visible popping persists in phase 4, for coarser points also sample the fitted finest garment's displacement using closest rest triangle, matching region and shell within 10 mm. Blend 75% fine displacement and 25% independent goal where compatible, before contact. Never copy indices across levels. Validate every level independently. Process sparse levels and drawable variants. Project operations from phase 4 also include alternates and first-person models. If shared physical records receive incompatible goals (>0.1 mm) reject instead of last-writer-wins.

For moved neighborhoods compute angle-weighted geometric normals before and after per authored smoothing group. Rotate authored normals by the shortest arc between geometric normals to retain custom shading. Rotate tangent xyz likewise, project off new normal and normalize. Preserve tangent handedness, normal padding and mirrored UV splits. Block unsupported tangent/binormal encodings. For a singular frame preserve valid original shading and warn. Block invalid encoded data. Validate against UV-derived tangent directions on nondegenerate textured faces and inspect normal maps. Keep untouched records binary identical. Pinned boundary shading can change where incident faces moved.

## 7. Workflow and job lifecycle

### Quick Fit • phase 3

1. Open **Fit to Body** on one selected garment or browse for a YDD. For an Item with alternates, label the active file and explain that standalone export covers this file only. Never silently replace a project row.
2. Show **Source body** and **Target body** with recent validated profiles, visible body candidates and Browse. Resolve by digest, run preflight in the background and enable **Fit**. Keep strength and clearance at their defaults under an optional Adjust disclosure. For an unsupported pair, explain the specific mismatch and offer Choose another body. Never prompt for raw indices or rig tags.
3. Press **Fit** once. Keep the viewport responsive, show Cancel and display the validated scratch result when ready. Use a persistent Before/After toggle with locked camera, texture, LOD, lighting and target. Disable body clipping reduction and unrelated layers until exit. Reset restores the original. Undo/Redo restores settings and recomputes from original bytes. Changes invalidate export immediately.
4. Show a short result summary, **Export fitted YDD** and a new-file picker. Use the policy below. Leave the source project unchanged. Test the recognized path with no additional confirmation except destination choice and any actual warnings.

### Export policy • all phases

Classify the final decoded candidate by the highest severity across all included parts. This table controls publication. §10 quality targets evaluate the algorithm and do not independently veto an individual export.

|Verdict|Conditions|Action|
|---|---|---|
|Blocked|Corrupt structure, invalid or nonfinite vertex data, unsafe layout or bounds, incompatible rig, unresolved correspondence, unsupported dependencies, stale input, protected-byte mismatch, missing levels, incomplete safety checks, unsafe destination, or catastrophic geometry|Disable publication. Identify file and cause. No override.|
|Review|Residual clipping, uncertain local contact signs on otherwise mapped surfaces, missed clearance, excessive finite stretch, small LOD discrepancies, isolated orientation defects or cosmetic shading issues with valid data|Show affected level, count, worst measurement and suggested adjustment. Offer **Export with warnings** after explicit review.|
|Ready|Current candidate passes safety checks without detected quality issues|Enable ordinary export. State which checks ran.|

Define catastrophic geometry initially as any newly degenerate formerly valid face (altitude ≤ε), or new inversions affecting ≥1% of a connected panel’s rest area relative to transported normals. A local inversion below that threshold triggers review. Compare against baseline, exclude existing degenerates from ratios and record them. Calibrate on real assets before release. A warning acknowledgement applies only to the current input hashes, settings and output digest. Clear it on any change. No unchecked batch override.

### Advanced Fit • phase 4 and later
1. Left panel has Source and Target lists, Add YDD, Use visible body, part pairing, map status and alignment overlay. Mark visible layers explicitly. A target must include enough surrounding anatomy for contact. Body files are references only. Never package them automatically.
2. Center viewport defaults to original garment over target. Hold Space for Before, release for After while panel focused. Separate Source overlay and target visibility. Keep orbit, pan, zoom, floor, lighting and selected texture synchronized. Freeze animation for solve. Provide explicit LOD and alternate selectors, wireframe and selectable issue markers projected from report positions. Use a labelled legend for penetration, strain and uncertain binding. Clicking an issue focuses its component. Disable display clipping reduction and unrelated outfit layers, restore on exit.
3. Right panel shows strength, clearance in mm, region checkboxes, pin selected section, Reset, Undo/Redo, progress and quality summary. Default all covered regions. Coalesce a drag into one history entry. Keep 32 settings snapshots with body/map references. Undo recomputes from the immutable original. Reset restores original view and defaults with no active result. Cancel discards scratch. Exporting creates a separate artifact. Returning to the source project recovers original state.
4. For all modes increment generation on edits, cancel old work and label the previous frame Updating. Debounce by 100 ms. Solve all levels and reload a unique staged YDD with Preview::load_at or load_with_maps. Keep scratch alive until workers release it. Discard stale completions. Only if phase 5 profiling warrants it, add selected-level drafts mapped by PartKey/local index into fresh Preview vertices before pose and GPU creation. Invalidate geometry caches and bounds. Final A/B always uses decoded bytes.
5. Phase 4 adds Save project copy for a whole Item. Phase 5 adds batch selection. Enable publication only for current full validation. Show unresolved warnings with affected item, level, observed value and suggested remedy. Require explicit review for nonblocking warnings. Batch lists Passed, Review, Failed, Skipped and Cancelled. Default all-or-nothing. Allow explicit Save passed only after listing unchanged rows. Never replace just one failed alternate. Offer JSON report without absolute paths by default.

~~~text
// Full project and batch lifecycle. MVP uses a single frozen file.
snapshot = freeze(tab_id, revision, selected_rows, staged_inputs, generation)
pair = prepare(verified_parts, reviewed_map)
for item in stable_selection_order:
    checkpoint()
    for file in [item.model] + item.alternates:
        mesh = inspect(snapshot[file])
        binding = cache_or_bind(mesh, pair, settings)
        fit = solve_from_original(mesh, pair, binding, settings, cancellation)
        validate_geometry(fit, actual_target)
        stage_checked(mesh, fit, unique_scratch_path)
    mark_item_ready_only_if_every_file_passed()
on_ui_completion:
    discard_if_tab_revision_generation_or_hash_changed()
    install_current_preview_and_report()
on_explicit_save:
    recheck_inputs_and_unused_destination()
    publish_validated_copy()
~~~

## 8. YDD patching and publication

**Observed layout.** Follow src/uv_repack.rs Mesh::read and src/preview.rs Preview::load_resource. Require RSC7 and Legacy version 165, preserve the original 16-byte header. Read header and inflated data from the same frozen file. Use Buffers pointer translation, never file offsets into compressed bytes. Dictionary list at 0x30 → drawable +0x50+8×level for levels 0..3 → model list → list at model+8. Skip null/empty levels only. Never use nearest_lod as a write iterator.

|Structure|Fields relative to structure start|
|---|---|
|Geometry|VB +0x18, IB +0x38, palette pointer +0x68/count +0x72, optional stream alias +0x78|
|VB|u16 stride +8, Data1 +0x10, u32 count +0x18, Data2 +0x20, declaration +0x30|
|IB|u32 index count +8, data +0x10, little-endian u16 local indices|
|Declaration|flags at 0, packed u64 types at +8, four bits per semantic. Position bit 0 type 6 float3. Skin slots 1/2, normal 3, UV0 6.|

**Writer policy.** Walk all enabled semantics in order. Widths in the existing reader are 4 for 1/2/8/9/10, 8 for 3/5, 12 for 6 and 16 for 7. Verify full declaration including tangent slot 14 and any slot 15 against independent fixtures before enabling. Start with normal float3/float4 or signed normalized byte4 type 10 and tangent float4 type 7 after verification. Preserve fourth components. Encode signed xyz by round(clamp(v,−1,1)×127). Unknown layout, conflicting Data1/Data2, inconsistent aliases, unexpected additional active buffers, unsupported dynamic cloth or morph dependencies block write. Require checked addition/multiplication, valid pointer domains, complete spans, counts and every index in range. Stay within UV repacker's system-page stream policy and 8M cumulative vertex+index limit, and viewer's 400k vertex and triangle limits per loaded view. Deduplicate exact spans only with identical stride, declaration and compatible resolved skin. Reject partial overlap with other streams, indices, declarations, metadata or bounds. Preserve unreferenced records.

**Bounds require an independent gate.** [CodeWalker Drawable.cs](https://github.com/dexyfex/CodeWalker/blob/master/CodeWalker.Core/GameFiles/Resources/Drawable.cs) describes DrawableBase, DrawableModel and geometry bounds. Candidate Legacy fields are drawable center +0x20, radius +0x2c, min +0x30, max +0x40 and model bounds pointer +0x18. Model entries are 32-byte min/max vectors, one entry for one geometry, otherwise aggregate then one per geometry. Verify against a pinned reference revision and multiple representative YDDs before writing. In a read-only local spot check of target/base-head.ydd, first stream Z range was approximately 0.4998–0.8160, first model bounds matched, drawable Z was 1.4998–1.8160. Drawable padding included NaN bits. This generated head sample is not evidence for a universal translation. Never infer +1 or validate padding as a float.

For each supported profile prove the transform from rest vertices to each bounds space using independent decoded fixtures. If existing bounds already contain all transformed new vertices, leave intact. Otherwise union old bounds with new extents rounded outward, preserve padding and validated duplicate lanes, retain sphere center and expand radius to max(old radius, farthest transformed point distance plus ε). Include all levels and shared models. Validate containment again after f32 encoding. Reject unknown spaces, unexplained duplicate fields, or attached collision/physics data requiring updates. Do not rewrite skeleton bounds by guesswork.

**Integrity transaction.** Build a sorted byte-range allowlist for moved XYZ, affected shading XYZ and necessary verified bounds components only. Apply patches once after resolving aliases. Compare inflated buffers byte-for-byte outside those ranges, all graphics pages, header, lengths, index order, drawables, shader references, UV channels, colors, weights, bones, palettes, textures, LOD distances and unknown data. For no-op copy original compressed bytes. Otherwise use crate::texture::write_resource, reopen with Resource::open, compare entire inflated result to planned bytes and inspect all levels again. Check Preview::lod_stats, available_lods and load_at plus exact traversal because fallback can hide missing levels. Rerun safety checks and classify quality warnings on decoded values under §7.

For standalone output use a temporary directory on the destination filesystem, validate, then persist without clobbering using NamedTempFile::persist_noclobber. Reject same-file aliases and occupied destinations. For projects clone self.p, set link_assets=false, replace only validated model and alternate paths in the clone, retain original filenames in unique per-item directories and scratch ownership through project::save_copy. Follow workbench.rs checks for enhanced_folder, open_paths::occupied and unused .vcloth destinations. Verify reopened copy, managed paths, original textures, outfit references and item ordering. Do not auto-publish a resource. Use normal build afterward. On error clean only owned scratch, report any published copy that could not be reopened, never delete user paths. Cancellation stops before publication or waits for an already-started save to finish.

## 9. Performance plan

Keep solve work off the UI thread from phase 3. Measure these targets early. Defer cache budgets, parallel tuning and batch machinery to phase 5 unless profiling identifies a concrete blocker.

- Build source and actual target trees once per immutable pair. Cache by ordered content hashes, part selection, level, rig/units profile, map and algorithm version. Bind key adds garment digest, stream identity and seam policy. Settings changes reuse anchors. Evict by bytes, not item count. Drop tab references on close.
- Use one bounded background job per active session and Rayon indexed chunks of 1024 vertices. Leave one logical CPU available where possible. Use per-thread query stacks and ordered reductions. No shared atomic float additions. Serial stable BVH build first. Process batch files sequentially with inner parallelism. Avoid nested pools and GPU readback. Check cancellation at each chunk, tree phase, iteration, LOD and before writes. Call progress::checkpoint at orchestration boundaries and propagate a job-local atomic flag into workers.
- For B body faces, V garment vertices, E edges, F faces and I iterations, typical tree build O(B log B), binding O(V log B), smoothing O(IE), contact roughly O(I((V+F) log B + candidate pairs)), plus self-tree costs. Dense overlaps may be quadratic. Stream pair tests, abort with TooManyContacts above 5M candidates per level per pass. Memory O(B+V+E+F) plus resources and caches. Budget roughly 96 bytes per binding and 24 per DVec3 array entry, count adjacency, tree nodes and actual Vec capacities separately. Never retain inflated batch history. Initial cache cap 256 MiB, job estimate cap 768 MiB excluding viewer. Evict before declining oversized jobs.
- Benchmark Windows release on recorded 8-core CPU, 16 GB RAM, SSD, 50k garment vertices, 100k target triangles and four garment levels totaling ≤100k vertices. Target p95 warm draft ≤200 ms excluding debounce, full typical indexed fit ≤5 s including reopen, cancellation acknowledgement ≤250 ms outside blocking I/O. Track cold load, tree, bind, solve, validation, compression and render separately over 30 runs. Keep camera interactive during solve. If draft misses budget, use explicitly labelled coarse LOD while dragging. Never relax final validation.

## 10. Tests and release gates

Use synthetic generated geometry for CI. Keep licensed binary fixtures local with a hash manifest and permission to use. Add Rust unit tests beside the modules, a headless fixture harness following scripts/test_uv_repack.py and viewer regression tests following scripts/test_native_viewport.py. Run cargo test fit, cargo test uv_repack, cargo test preview, cargo test --features ui-tests and full cargo test on Windows. New harness must fail or explicitly report missing licensed coverage. Never count skipped runtime tests as passes.

|Test|Target and interpretation under §7|
|---|---|
|Analytic triangle, edge, vertex, skinny face, plane offset, cylinder expansion, translation and identity|BVH matches brute force within 1e−6 H on randomized small meshes. Barycentrics sum within 1e−9. Identity with adequate gap and zero strength separately preserve entire file. Constant translations within 0.01 mm away from pins.|
|Region, seam and thickness|Outside mask XYZ bitwise unchanged. Seam drift ≤0.05 mm. Explicit shell spacing within 10% and no layer reversal. On smooth fitted fixtures p95 absolute error against max(original signed gap,c) ≤1 mm in fully active clean regions.|
|Target contact|MVP goal is sampled active gap ≥c−0.25 mm and penetration ≤0.1 mm. Report area and depth of misses. Phase 4 additionally targets zero transverse crossings and new self-intersections. Residual clipping triggers review.|
|Shape and shading|No new collapsed or inverted triangles relative to transported rest normals. For nondegenerate rest edges record stretch ratio new/old. Review outside [0.75,1.35] at p1/p99, also warn on any edge outside [0.5,2]. Review face area ratios outside [0.5,2]. Decoded unit normals within 0.015 and absolute tangent-normal dot ≤0.02. Inspect checker and normal maps.|
|LOD consistency|All original levels and aliases retained. For comparable same-shell samples p95 difference from finest-level displacement ≤2 mm. Review larger discrepancies and visible popping during zoom. No fallback-only passes.|
|Binary adversarial|Data2-only, shared spans, malformed pointer/count, conflicting palettes, separate streams, packed normals, sparse LODs, multiple drawables, NaN XYZ, unknown bounds and corrupt compressed input. Supported cases preserve every protected byte. Others fail without panic or publication.|
|Body pairing|Test same count with shuffled indices, opposite limbs, altered bind, open waist, missing thigh, swapped landmarks, stale map and remeshed pair. Wrong pairs stop. Approved proxy meets §4 step 5.|
|UX (3) and batch (5)|Rapid edits, tab switch, source changed during job, undo/reset, linked paths, destination races, disk full and cancellation. No stale display or source mutation. One failed alternate blocks item. Repeated 50-item run has bounded memory and equivalent results at 1 and 8 threads.|
|Expanded matrix (4–5)|At least three trouser cuts, two seat enlargement magnitudes, one shrink, one top, split seams, multiple materials, alternate and low LOD. Include intentionally unsupported skirt and rigid belt. Require all designated supported fixtures to pass and record rejects separately.|

For pose QA use existing preview skinning with matching body/garment animation at rest, walk, run, squat and seated positions. Compare to original on source at identical times. Sample at least 10 frames per clip. Record maximum depth and affected area fraction per region. Block release on new visible sustained breakthrough or >0.5 percentage-point increase in penetrated area for supported fixtures. Skin weights remaining identical does not guarantee posed fit. If compatible clips are unavailable label pose coverage unverified.

Independently reopen with CodeWalker or a trusted Legacy importer, compare geometry counts, materials, normals, bounds and skeleton, build through the normal FiveM project pipeline and equip on a test server with the actual target body and original YTDs. Inspect front/back, crotch, waist, knees, texture variants, animation, distance switching, culling and first-person alternates. Record game build, fixture hashes and screenshots. Structural decoding alone cannot establish runtime compatibility.

## 11. Implementation sequence and decision gates

### Phase 0 • Gather real evidence before choosing the first correspondence path

Request authorized local copies from Ashe. Keep them outside source control. No representative production conversion was established by this review.

|Fixture|What to establish|
|---|---|
|Original female freemode body and exact custom BBL target, including relevant adjoining parts|Actual units, rest frame, supported tags, geometry partitions, topology and coverage|
|Original trousers and matching Durty-converted trousers with the same texture variant|Practical reference for silhouette, stand-off, clipping, detail retention and speed|
|One difficult garment Durty struggles with|Failure modes and regression case independent of the easy example|
|Second substantially different custom body, preferably remeshed|Whether the selected approach transfers beyond one pair|

Record file digests, provenance, version, per-level topology, material and skin layouts, rest transforms, bounds conventions and matching source/target regions. Pin the independent format reference revision. Classify each pair as indexed, mapped or incompatible with reasons. If files are missing, record the missing evidence and continue synthetic unit work only. Do not infer compatibility from generated head fixtures. The original body, target and original garment are required to pass phase 0. Missing competitor output prevents comparative claims, not an absolute quality assessment.

**Exit:** deliver a pair inventory and a written choice of prototype path. If the primary pair needs registration, include §4 steps 6–7 immediately. If it requires a different skeleton, report that scope conflict before investing in the writer.

### Phase 1 • Headless proof and go/no-go

Use an opt-in Rust test harness with environment-provided paths and a temporary output directory. Call the same library functions intended for desktop use. Save metrics as JSON and matched front, rear, side and crotch views using the existing offscreen preview path with an in-memory position replacement. No YDD publication. Exercise the real trousers and the difficult garment when available.

Compare original-on-target, prototype-on-target and available Durty-on-target with identical camera, target visibility, pose, material, texture and LOD. Disable body hiding and clipping reduction. Use the original-on-source as the detail reference. Sample 20,000 area-weighted points per garment with a fixed seed. Report valid sample coverage, penetrated area fraction, p95 and maximum penetration depth, p95 absolute gap error, edge stretch distribution, seam drift, catastrophic defects and elapsed time. Compare stretch and detail per vertex only where original connectivity matches. Otherwise compare silhouette and sampled surface metrics. Measure cold and warm timings separately on the same machine. Record manual steps separately. Durty output is a comparison baseline, never a map or required shape.

**Provisional go/no-go:** primary pair succeeds without manual landmarks, no blocked findings, ≥98% reliable sample coverage, seam drift ≤0.05 mm and no visible loss of waistband or fold detail in reviewer A/B. Target ≤1% sampled penetrated area and p95 depth among penetrating samples ≤2 mm (zero if none). With a comparator, investigate any regression >0.5 percentage points in penetrated area or >1 mm in p95 depth before advancing. Document any accepted trade-off and reviewer rationale. Report difficult cases separately. If the primary fit fails, iterate on correspondence or deformation and repeat the same benchmark before building UI or writeback. These are development gates, separate from user export permissions.

### Remaining phases

|Phase|Depends on|Completion criterion|
|---|---|---|
|2 • Safe writeback|Phase 1 go decision|§8 single-file transaction across all levels. Pass protected-byte and adversarial tests, independent reopen and FiveM smoke test on the primary fixture. Record any unavailable runtime evidence as pending.|
|3 • Quick Fit MVP|2|Recognized pair completes §7 without technical dialogs. A/B, reset, undo/redo, cancellation, warning acknowledgement and destination safety pass. Repeat phase 1 comparisons on decoded output. Record actual timings.|
|4 • Advanced Fit|3|Add region controls, approved maps, difficult contact cases and project copies incrementally against observed failures. Pass expanded asset, pose and alternate tests for each advertised profile.|
|5 • Batch and optimization|4|Per-item atomicity, explicit partial selection, 50-item stress and §9 benchmarks. Optimize measured bottlenecks only.|

**Evidence still needed:** actual custom-body topology and rig coverage, unit conversion, certified bounds transforms and shading layouts, real comparison outputs, pose coverage, FiveM behavior and measured performance. Keep unverified profiles labelled unsupported. No benchmark or runtime success is implied by this document.
