"""Run the complete Windows release checks, optionally updating the portable build."""
import argparse
import hashlib
import json
import os
import re
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

if __package__:
    from . import release_assets
else:
    import release_assets


ROOT = Path(__file__).resolve().parents[1]
OFFSCREEN_TESTS = (
    "headless_project::gpu_selection_after_orbit",
    "acceptance::gpu_garment_switch_framing",
    "acceptance::gpu_garment_comparison",
    "acceptance::hardware_gpu_recovery",
    "preview::gpu::tests::hardware_draw_rgba_depth_cutout_repeat_and_barycentrics",
    "preview::gpu::tests::hardware_orbit_duplicate_maps",
    "preview::tangent_tests::hardware_mirrored_tangents",
    "preview::playback::hardware_live_skinning",
    "preview::rig::intersections::tests::hardware_orbit_preserves_crossings_in_inspection_modes",
    "preview::gpu::tests::hardware_resident_orbit_reprojects_and_resets",
    "preview::tests::hardware_hdr_materials",
    "preview::tests::hardware_skin_highlights",
    "preview::tests::hardware_outfit_orbit_matches_projected_geometry",
    "preview::worker::tests::hardware_frame_delivery",
)
PACKAGED_WORKER_TESTS = (
    "acceptance::gpu_garment_comparison",
    "preview::tests::hardware_hdr_materials",
    "preview::tests::hardware_skin_highlights",
    "preview::animation::tests::hardware_uv_playback",
    "preview::animation::tests::hardware_uv_native",
    "preview::animation::tests::hardware_uv_and_bone",
)
# Explicit names prevent new desktop, GPU or scale tests from running in this mode.
ASSET_TESTS = (
    "acceptance::garment_round_trip",
    "dictionary_workflow::real_dictionary_edit",
    "library_images::tests::thumbnail_from_real_garment",
    "library_images::tests::variation_images_use_their_own_dictionary",
    "outfit_test::freemode_outfits",
    "pack::port::tests::compare_local_resource",
    "pack::replace::tests::replacement_keeps_indices_and_links",
    "preview::animation::native::legacy_binary_clip_sample",
    "preview::animation::native::legacy_binary_uv_clip_sample",
    "preview::animation::retarget::tests::native_ambient_face",
    "preview::animation::retarget::tests::native_expression_retargets_to_weighted_mesh",
    "preview::animation::tests::ycd_xml_animates_owned_weighted_mesh",
    "preview::material::legacy_specular",
    "preview::materials::tests::legacy_material_fixtures",
    "preview::rig::legacy_rig_sample",
    "preview::tests::legacy_lod_sample",
    "preview::tests::legacy_texture_sample",
    "preview::uv::uv_real_garment",
    "tattoo::tests::legacy_tattoo_sample",
    "texture::dds::tests::exports_owned_legacy_textures",
    "texture::export_limits_leave_project_sources_untouched",
    "texture::extract_real_embedded_textures",
    "texture::real_model_export_limit",
    "texture::tests::packed_ydd_edit_roundtrip",
    "tools::rule_tests::background_variation_selection",
    "uv_repack::tests::real_uv_repack",
)
ASSET_FIXTURES = (
    "VCLOTH_OUTFITS VCLOTH_SAMPLE VCLOTH_YDD VCLOTH_LOD_SAMPLE VCLOTH_FACE_FIXTURES "
    "VCLOTH_TEXTURE_SAMPLE VCLOTH_RIG_SAMPLE VCLOTH_EMBEDDED_SAMPLE VCLOTH_PACKED_YDD "
    "VCLOTH_TATTOO_TEMPLATE VCLOTH_MATERIAL_YDD VCLOTH_MATERIAL_YTD VCLOTH_EMBEDDED_YDD "
    "VCLOTHTOOL_PORT_FIXTURE VCLOTH_YCD_SAMPLE VCLOTH_YCD_RIG_SAMPLE VCLOTH_YCD_UV_SAMPLE "
    "VCLOTH_FACIAL_YCD_SAMPLE"
).split()


FIXTURES = ASSET_FIXTURES + (
    "VCLOTH_DCT_ASSETS VCLOTH_DCT_PROJECT VCLOTH_DCT_SINGLE VCLOTH_SCALE_MANIFEST "
    "VCLOTH_MODEL VCLOTH_RECOVERY_PROJECT VCLOTH_REPLACE_SAMPLE VCLOTH_DLC_SAMPLE VCLOTH_MASK_YTYP "
    "VCLOTH_PED_DIR"
).split()


DIRECTORY_FIXTURES = {
    "VCLOTH_OUTFITS", "VCLOTH_SAMPLE", "VCLOTH_FACE_FIXTURES", "VCLOTHTOOL_PORT_FIXTURE",
    "VCLOTH_DCT_ASSETS", "VCLOTH_DLC_SAMPLE", "VCLOTH_PED_DIR",
}


def fixture_errors(keys):
    errors = []
    if os.getenv("VCLOTH_HEAD_WEIGHTED_SAMPLE"):
        keys = [*keys, "VCLOTH_HEAD_WEIGHTED_SAMPLE"]
    for key in keys:
        path = Path(os.getenv(key, ""))
        directory = key in DIRECTORY_FIXTURES
        if not path.is_absolute() or not (path.is_dir() if directory else path.is_file()):
            errors.append(f"{key} ({'directory' if directory else 'file'})")
        elif key == "VCLOTH_FACE_FIXTURES":
            for name in ("ambient.yed", "ambient-bindings.json", "base-head.ydd", "base-face.ycd"):
                if not (path / name).is_file():
                    errors.append(f"{key}/{name}")
    return errors


def missing_offscreen_samples(sample):
    # Match the case-sensitive suffixes used by selection_bursts and
    # hardware_outfit_orbit_matches_projected_geometry, including DLC prefixes.
    required = {sample: {"jbib_000_u.ydd", "jbib_040_u.ydd",
                         "jbib_diff_000_a_uni.ytd", "jbib_diff_000_b_uni.ytd"}}
    for slot in ("jbib", "lowr"):
        required.setdefault(sample.parent / slot, set()).update(
            (f"{slot}_000_u.ydd", f"{slot}_diff_000_a_uni.ytd"))
    missing = []
    for folder, suffixes in required.items():
        names = [p.name for p in folder.iterdir() if p.is_file()] if folder.is_dir() else []
        missing.extend(str(folder / ("*" + suffix)) for suffix in suffixes
                       if not any(name.endswith(suffix) for name in names))
    return sorted(missing)


def configure_ped_fixtures():
    ped = Path(os.environ["VCLOTH_PED_DIR"])
    root = Path(os.environ.get("VCLOTH_PED_ROOT", ped.parent))
    if not root.is_absolute():
        return ["VCLOTH_PED_ROOT (absolute directory)"]
    required = {ped / name for name in ("head_000_r.ydd", "hair_004_u.ydd", "lowr_000_r.ydd", "uppr_000_r.ydd")}
    for gender in ("f", "m"):
        required.update(root / f"mp_{gender}_freemode_01" / name
                        for name in ("head_000_r.ydd", "lowr_000_r.ydd"))
    missing = sorted(str(path) for path in required if not path.is_file())
    if not missing:
        os.environ["VCLOTH_PED_ROOT"] = str(root)
    return missing


def run(*args):
    env = os.environ.copy()
    env.pop("PYTHONOPTIMIZE", None)
    subprocess.run(args, cwd=ROOT, check=True, env=env)


def isolated_tests(executable, filters=(), skip=(), *, assets_only=False, offscreen=False):
    # Each GPUI application needs its own process and exclusive desktop access.
    command = [executable, "--list", "--ignored", "--format", "terse", *filters]
    for pattern in skip:
        command.extend(["--skip", pattern])
    flags = 0
    if assets_only or offscreen:
        command.append("--exact")
        if os.name == "nt":
            flags = subprocess.CREATE_NO_WINDOW | subprocess.BELOW_NORMAL_PRIORITY_CLASS
    listing = subprocess.check_output(command, cwd=ROOT, text=True, creationflags=flags)
    names = [line.removesuffix(": test") for line in listing.splitlines()
             if line.endswith(": test")]
    if (assets_only or offscreen) and set(names) != set(filters):
        raise RuntimeError(f"Unexpected test inventory. Missing {sorted(set(filters) - set(names))}")
    if not names:
        raise RuntimeError(f"No integration tests discovered in {executable}")
    failures = []
    for name in names:
        env = os.environ.copy()
        # The facial clip animates SKEL_Head. A shirt can include the bone in its
        # skeleton without assigning a single vertex to it.
        if (name == "preview::animation::retarget::tests::native_expression_retargets_to_weighted_mesh"
                and env.get("VCLOTH_FACE_FIXTURES")):
            env["VCLOTH_RIG_SAMPLE"] = env.get("VCLOTH_HEAD_WEIGHTED_SAMPLE") or str(
                Path(env["VCLOTH_FACE_FIXTURES"]) / "base-head.ydd")
        args = [executable, "--ignored", "--exact", name, "--test-threads=1"]
        if offscreen:
            args.append("--nocapture")
        result = subprocess.run(args, timeout=90 if offscreen else None,
                                cwd=ROOT, env=env, creationflags=flags, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        if offscreen and not result.returncode:
            print(result.stdout.decode(errors="replace"), flush=True)
        if result.returncode or b"test result: ok. 1 passed;" not in result.stdout:
            failures.append(name)
            print(result.stdout.decode(errors="replace"), flush=True)
        else:
            print("Passed", name, flush=True)
    if failures:
        raise RuntimeError("Failed integration tests: " + ", ".join(failures))


def release_integrations(filters=(), skip=(), *, packaged_worker=False):
    profile = [] if packaged_worker else ["--release"]
    artifacts = subprocess.check_output(
        ["cargo", "test", *profile, "--locked", "--no-run", "--message-format=json"],
        cwd=ROOT, encoding="utf-8")
    binaries = [entry["executable"] for entry in map(json.loads, artifacts.splitlines())
                if entry.get("reason") == "compiler-artifact" and entry.get("executable")
                and entry["profile"]["test"]]
    if not binaries:
        raise RuntimeError("Cargo returned no test executables")
    for binary in binaries:
        isolated_tests(binary, filters, skip, offscreen=packaged_worker)


def mcp_checks(exe):
    # Manifest fixtures deliberately change the resource and exit early.
    # Keep the complete tool inventory and both manifest syntax checks independent.
    env = os.environ.copy()
    env.pop("PYTHONOPTIMIZE", None)
    for script, flags in (
        ("test_mcp_agent.py", []),
        ("test_mcp.py", ["--distinct-variations"]),
        ("test_mcp.py", ["--manifest-calls"]),
        ("test_mcp.py", ["--manifest-glob"]),
        ("test_advice_mcp.py", []),
        ("test_build_tag_rules.py", []),
        ("test_grzy_folder.py", ["--groups"]),
        ("test_outfit_copies.py", []),
        ("test_merge_duplicates.py", []),
        ("test_uv_repack.py", []),
        ("test_uv_islands.py", []),
    ):
        print("Running", script, *flags, flush=True)
        result = subprocess.run(
            [sys.executable, ROOT / "scripts" / script, exe, *flags],
            cwd=ROOT, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
            creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        sys.stdout.buffer.write(result.stdout)
        sys.stdout.buffer.flush()
        result.check_returncode()


DESKTOP_CASES = (
    ("Reordered mesh", ["--project-frame", "--mesh-matches", "--reordered-geometry"],
     ["Shared geometry matched renumbered vertices and reordered faces"]),
    ("Relink by content", ["--project-frame", "--locate-live", "--digest-live"],
     ["Rejected the wrong same-name YTD", "Recovered the unique digest"]),
    ("Relink retry", ["--project-frame", "--locate-live", "--retry-live"],
     ["Rejected a healthy asset and ambiguous copies before retrying"]),
    ("Variation size review", ["--project-frame", "--ux-size-review"],
     [f"Size review {choice} verified 1024x1024" for choice in ("skip", "resize", "selective")]),
    ("Comparison controls", ["--project-frame", "--ux-compare-marked"],
     ["Independent texture steps and wrap passed", "Compared five garments"]),
    ("Background resource", ["--project-frame", "--ux-background-resource"],
     ["Background FiveM import published independent model and texture copies with the original tab intact"]),
    ("Background ZIP", ["--project-frame", "--ux-background-zip"],
     ["Background ZIP published a standalone garment and kept the open project and archive unchanged"]),
    ("Pack optimisation", ["--project-frame", "--ux-pack-plan"], ["Filtered texture rows, cleared search and navigated findings", "Verified duplicate rows, disk bytes", "Whole-pack review cancelled, applied DXT1 and DXT5, undid links and saved original bytes"]),
    ("Skin highlights", ["--project-frame", "--ux-skin-highlights"], ["Skin highlights changed in studio and respected game preview"]),
    ("Pack merge", ["--project-frame", "--ux-pack-merge"],
     ["Default merge retained both distinct textures and undo restored all three original garments"]),
    ("Skipped merges", ["--project-frame", "--ux-pack-merge", "--ux-skipped"], ["Skipped model search, cancel, apply and one-based pair report passed"]),
    ("Cross-gender duplicates", ["--project-frame", "--ux-pack-merge", "--cross-gender"],
     ["Identical male model retained separately without a duplicate or skipped merge",
      "Undo restored all four original garments across genders"]),
    ("Cleanup saved look", ["--project-frame", "--ux-clean-all", "--cleanup-look"],
     ["Saved outfit retained colour A while merging B, after restart and after Undo",
      "Remove all duplicates kept both textures once, preserved the other gender and restored four rows on Undo"]),
    ("Cleanup missing model", ["--project-frame", "--ux-clean-all", "--cleanup-missing"],
     ["Cleanup skipped the missing YDD, preserved its metadata and both textures, merged valid duplicates and restored five rows on Undo"]),
    ("Cleanup migration", ["--project-frame", "--ux-clean-all", "--cleanup-map", "--cleanup-migrate"],
     ["Cleanup mapping retained A, redirected B to variation 1 and repeated A to 0, excluding the male row",
      "Migrated two female clothing IDs, verified all four exported model and texture pairs, preserved the male ID and rollback input"]),
    ("Texture context menu", ["--project-frame", "--ux-context"],
     ["Texture menu Escape cancelled, Preview rendered variation 2 and project closed unchanged."]),
    ("Browser keys", ["--project-frame", "--distinct-models", "--ux-browser-keys"],
     ["Up and Down followed folded folders and frozen Recent order"]),
    ("Portable HDR outfit", ["--fit", "--outfit-look"],
     ["Reopened identical outfit after app restart and removal of the original HDR",
      "feet fitting, hundredth precision, undo, save and reopen passed"]),
    ("Detached recovery", ["--detached-recovery"],
     ["Recovered local edits to a managed project with the original folder disconnected"]),
    ("Local recovery repair", ["--repair-retry", "--draft-repair", "--local-repair", "--split-repair"],
     ["Both selected replacement folders recovered", "Local emergency copy retained after explicit managed save",
      "Missing draft textures restored, saved and reopened without another recovery prompt"]),
    ("Local recovery changed during repair", ["--repair-retry", "--draft-repair", "--local-repair", "--changed-draft-repair"],
     ["Concurrent same-size draft replacement preserved during folder selection"]),
    ("Draft repair", ["--repair-retry", "--draft-repair", "--split-repair"],
     ["Both selected replacement folders recovered", "Missing draft textures restored, saved and reopened without another recovery prompt"]),
    ("Cancel draft repair", ["--repair-retry", "--draft-repair", "--cancel-draft-repair"],
     ["Cancelled draft repair and opened the saved project with both copies intact"]),
    ("Concurrent draft repair", ["--repair-retry", "--draft-repair", "--changed-draft-repair"],
     ["Concurrent same-size draft replacement preserved during folder selection"]),
    ("Competing recovery", ["--welcome-frame", "--competing-recovery", "--stop-after-reopen"],
     ["Newest emergency copy won and damaged local copy fell back to draft after confirmation"]),
    ("Locked save", ["--project-frame", "--ux-locked-save"],
     ["recovered after lock release"]),
    ("Offline save", ["--project-frame", "--ux-offline-save", "--restart-offline"],
     ["recovered after restart"]),
    ("History restart", ["--project-frame", "--ux-journal"],
     ["History panel undid and redid after restart"]),
    ("Look history", ["--project-frame", "--ux-look-history"],
     ["Saved look undone after restart"]),
    ("Catalogue cache", ["--project-frame", "--ux-wardrobe", "--catalogue-cache", "--keep-tile-time"],
     ["Both catalogue tiles persisted across restart"]),
    ("Texture worker", ["--project-frame", "--ux-texture-worker"],
     ["Background conversion committed only to the original garment"]),
    ("Automatic clipping", ["--project-frame", "--ux-auto-clipping", "--distinct-models", "--trace-validation"],
     ["Automatic clipping checked both garments, then stopped without editing the project"]),
    ("Workspace layouts", ["--project-frame", "--ux-layouts"],
     ["Rejected occupied and reserved shortcuts", "Assigned Ctrl+F7",
      "Recalled layouts across projects, restored the inspector after restart and reset a customised slot"]),
    ("Rename series", ["--project-frame", "--ux-rename-series"],
     ["Reviewed three rename pages, cancelled, kept row 11, preserved French labels and undid in one step"]),
    ("Diagnostics export", ["--project-frame", "--ux-diagnostics"],
     ["Diagnostics checked version, garment and texture counts, ready-frame timing, scene and privacy without editing the project"]),
    ("Wardrobe", ["--project-frame", "--ux-wardrobe"], ["Wardrobe list, grid, catalogue and favourite changes verified on screen"]),
    ("Viewport tools", ["--project-frame", "--ux-viewport"], ["Lighting, pinned/live wipe, divider drag, Escape, shadow and garment framing verified"]),
    ("Alternate repair", ["--project-frame", "--ux-alternate"],
     ["Files replaced only alternate 2, undo restored all three models and sources stayed intact"]),
    ("Persistent Tools", ["--project-frame", "--ux-tools"],
     ["Tools stayed open across Project and Garment, Escape dismissed it"]),
    ("Editor preset", ["--editor-preset"],
     ["Verified bundled notices via Ctrl+K", "viewer settings passed"]),
    ("Visual matches", ["--project-frame", "--mesh-matches", "--rendered-matches"],
     ["Visual review followed both colour pairs across opposite variation orders",
      "Visual review exported only the two matching garments"]),
    ("Similar meshes", ["--project-frame", "--mesh-matches"],
     ["Similar meshes selected the 2 mm edit, excluded the 40 mm edit and left source bytes intact"]),
    ("Duplicate groups", ["--duplicate-groups"],
     ["Bulk cleanup cancelled, compacted and reserved IDs", "tagged rows and undo passed"]),
    ("Camera bookmarks", ["--project-frame", "--camera-slots"],
     ["Three saved camera angles matched their rendered views after reopening"]),
    ("Compare camera", ["--project-frame", "--compare-issues", "--compare-camera"],
     ["Saved a camera during comparison and restored the full browser with Escape"]),
    ("Compare issues", ["--project-frame", "--compare-issues", "--search-issue-step"],
     ["Filtered page two changed the rendered garment and switched to the original",
      "F8 advanced the filtered issue counter and garment during library search"]),
    ("New Project", ["--welcome-frame", "--new-burst", "--stop-after-reopen"],
     ["Three rapid New Project", "Editor toolbar New opened", "Reopen and exit passed"]),
    ("Keyboard", ["--start-keys"], ["Keyboard New project, Stable IDs"]),
    ("Setup", ["--guided-setup"], ["First replacement import and undo passed", "Guided setup presets"]),
    ("GPU", ["--project-frame", "--resize-frame", "--resize-orbit", "--fit-key",
             "--camera-burst", "--selection-burst", "--require-gpu"],
     ["portrait six centered", "wide six centered", "restored six centered",
      "Both mesh inspection results matched after rapid resize",
      "Fit restored the rotated model", "79 arrow inputs", "70 rapid garment switches",
      "42 texture switches", "GPU badge present across sampled viewport and timing frames",
      "visible changes/s", "Turntable changed across"]),
    ("First selection draws", ["--project-frame", "--first-visits", "--warm-visits", "--require-gpu",
                               "--trace-switch", "--trace-cold"],
     ["Cold key to matching window draw ms", "Rapid reverse navigation returned to first garment",
      "Verified selection cache hits 12 of 12", "Key to matching window draw ms"]),
    ("Cached switches", ["--project-frame", "--first-visits", "--warm-visits", "--require-gpu",
                         "--trace-switch", "--replace-warm"],
     ["Verified selection cache hits 12 of 12", "Key to matching window draw ms",
      "Replacing cached model and texture refreshed the viewport"]),
    ("Distinct models", ["--project-frame", "--selection-burst", "--distinct-models", "--require-gpu"],
     ["Distinct YDD fixtures", "Switching garments after orbit matched both stable reference views.",
      "70 rapid garment switches", "All sampled switch frames showed the GPU renderer indicator",
      "GPU badge present across sampled viewport and timing frames"]),
    ("Makeup repair", ["--map-limits", "--profile-art", "--repair-makeup"],
     ["Makeup-only repair, cancellation, undo, redo, save and build preserved source files"]),
    ("Mixed checks", ["--project-frame", "--project-issue"],
     ["Palette report separated the makeup error from garment findings"]),
    ("Large clean close", ["--project-frame", "--close-clean", "100000"],
     ["Clean tab close to changed panel ms", "Close WM_NULL", "Clean close returned to Welcome with unchanged manifest and assets"]),
    ("Tab orbit", ["--project-frame", "--distinct-models", "--tab-cycles", "1", "--tab-settle", "--tab-retire", "--require-gpu"],
     ["Full frame after returning to interrupted orbit", "Tab cycle 1", "Cancelling Open released the prewarmed worker", "Last tab released GPU worker and reopened the same garment"]),
    ("Linked comparison", ["--project-frame", "--side-view", "--linked-pin"],
     ["Linked reference and live model aligned after orbit and zoom",
      "Dragged the linked wipe and cleared the reference"]),
    ("Side by side", ["--project-frame", "--side-view"],
     ["split captured ms", "restore captured ms", "Persistent side by side",
      "Side by side retained the selected garment and orbit after Up"]),
    ("Split pins", ["--project-frame", "--split-pin"],
     ["Split all over 26 textures", "Undo project edit", "Redo project edit"]),
    ("Looks", ["--project-frame", "--project-looks"], ["Named look saved, reopened"]),
    ("Game screenshot", ["--project-frame", "--ux-game-capture"],
     ["Game screenshot retained both colour channels, split, wipe, Escape and cancel passed",
      "Split and wipe PNG exports kept the reference on the left and the live view on the right"]),
    ("UV", ["--project-frame", "--repack-uv"], ["UV project copy opened"]),
    ("Switch private release", ["--project-frame", "--ux-updates", "--saved-channel", "--switch-update"],
     ["Verified staged startup, project handoff and return to the original executable"]),
    ("Saved private channel", ["--project-frame", "--ux-updates", "--saved-channel"],
     ["Saved channel rejected wrong checksums and a changed manifest, disabling retained staged files",
      "Rejected mismatched update, staged a trusted copy and restored the original executable byte for byte"]),
    ("Portable updates", ["--project-frame", "--ux-updates"],
     ["Automatic staging verified both files and rejected a replaced backup and receipt",
      "Rejected mismatched update, staged a trusted copy and restored the original executable byte for byte"]),
    ("Invalid settings", ["--project-frame", "--invalid-manifest"],
     ["Invalid setting reported without relinking or overwriting the project"]),
    ("Backup recovery", ["--project-frame", "--older-recovery", "--browse-versions"],
     ["Compared the autosave and refreshed backup history without saving", "Recovered third backup past corrupt and missing assets"]),
    ("Paired ZIP", ["--merge", "--marked-build", "--marked-zip", "--dual"],
     ["Paired Windows ZIP import and independent rebuild passed.",
      "Desktop paired project reopen exported both editions"]),
)


def desktop_checks(exe, selected=()):
    """Run native tests serially, each on its own non-interactive Windows desktop."""
    env = dict(os.environ, PYTHONIOENCODING="utf-8", VCLOTH_MEASURE_FPS="1", VCLOTH_INPUT_TIMING="1")
    env.pop("PYTHONOPTIMIZE", None)
    digest = hashlib.sha256(exe.read_bytes()).hexdigest()
    folder = ROOT / "target" / "desktop-checks" / digest[:12] / str(time.time_ns())
    folder.mkdir(parents=True, exist_ok=True)
    print(f"Desktop checks for {digest}", flush=True)
    failures = []
    cases = list(DESKTOP_CASES)
    cases.append(("Workspace colour", ["--project-frame", "--workspace-colour"],
                  ["Reopened the second garment and colour on a shared model", "verified unchanged sources"]))
    cases.append(("Shared favourite", ["--project-frame", "--ux-shared-favourite"],
                  ["Favourites kept only the second garment sharing a model and restored both when cleared"]))
    cases.append(("Folder merge", ["--folder-merge", "--folder-pages"],
                  ["Folder merge refreshed nine rows after a texture changed on page two and required a second approval",
                   "Folder duplicate Merge textures imported one garment with both textures and undo passed"]))
    library = Path(env["VCLOTH_SAMPLE"]).parent
    if any(Path(env["VCLOTH_SAMPLE"]).glob("*jbib_diff_085_b_uni.ytd")):
        cases.append(("External look", ["--project-frame", "--distinct-models", "--ux-optimise-look", "--repeat-look"],
                      ["Returned external look resolved after two separate optimisations",
                       "Saved look restored its converted YTD and garment after optimisation, save and restart"]))
    if all(any((library / slot).glob(f"*{slot}_{suffix}"))
           for slot, suffix in (("lowr", "000_u.ydd"), ("lowr", "diff_000_a_uni.ytd"),
                                ("hair", "000_u.ydd"), ("hair", "000_u_1.ydd"),
                                ("hair", "diff_000_a_*.ytd"), ("berd", "000_u.ydd"),
                                ("berd", "diff_000_a_*.ytd"))):
        cases.append(("Review models", ["--review-models"],
                      ["Partial mask and hair selection blocked, both linked models then imported",
                       "Unique model selection, empty guard and undo passed"]))
    cases.append(("Batch review pages", ["--project-frame", "--ux-optimize", "--batch-pages"],
                  ["cancelled and applied from page two", "verified all nine dictionaries and Undo"]))
    if any(Path(env["VCLOTH_SAMPLE"]).glob("*jbib_diff_080_a_uni.ytd")):
        cases.append(("Mixed YTD sizes", ["--project-frame", "--ux-optimize", "--mixed-ytd"],
                      ["kept the 64 px link and original bytes", "restored both links on Undo"]))
    if all((ROOT / "target" / folder).is_dir() for folder in ("rencloth", "rencloth2")):
        cases.append(("Two-page optimisation", ["--project-frame", "--ux-pack-supplied"],
                      ["Supplied pack 16 variations", "undo verified"]))
        cases.append(("Motion library", ["--project-frame", "--ux-motion-library"],
                      ["Saved the imported frame, recalled it after crouching and reset the male sit shortcut",
                       "Searched female and male movement clips, played and paused an imported dictionary without editing the project"]))
        cases.append(("CSV appearance migration", ["--project-frame", "--verify-export",
                      "target/rencloth", "target/rencloth2", "--migrate-split", "--csv-appearance"],
                      ["Migrated all 16 split variations and a global ID. Selected edition and appearance rollback matched.",
                       "Desktop verified 40 assets across both editions and identified the damaged texture"]))
        cases.append(("Optimised migration", ["--project-frame", "--ux-optimised-migration"],
                      ["Migrated an optimised texture across collections and IDs.", "undo verified"]))
        cases.append(("Multi-pass migration", ["--project-frame", "--ux-optimised-migration", "--ux-report-chain"],
                      ["Two-pass picker, candidate and rollback reports verified", "undo verified"]))
        cases.append(("Optimised look", ["--project-frame", "--ux-optimise-look"],
                      ["Saved look restored its converted YTD and garment after optimisation, save and restart. Original archive intact."]))
    # Hardware-specific timing runs are opt-in. Keep normal desktop checks
    # usable on hosts without the full fixture library or a high-refresh GPU.
    if selected:
        cases.extend([
            ("Indexed reopen timing", ["--project-frame", "--library-pace", "10000", "--reopen-index"],
             ["Indexed project 10000 rows, relaunch to visible garment ms"]),
            ("Native outfit draws", ["--outfit-perf", "--hdr-orbit", "--outfit-drawn",
                                     "--full-canvas", "--live-pose"],
             [f"{scene} {action} 8 layers" for scene in ("Studio", "HDR")
              for action in ("orbit", "turntable", "run")]),
            ("Library search timing", ["--project-frame", "--library-pace", "10000",
                                       "--search-pace", "--require-gpu"],
             ["Cold search ms", "Search median ms"]),
            ("Incremental validation timing", ["--project-frame", "--full-check", "1500",
                                               "--real-library", "--validation-repeats", "3",
                                               "--trace-validation", "--validation-auto",
                                               "--validation-folders", "--per-garment-folders",
                                               "--check-incremental"],
             ["Validate project Enter to results ms", "Verified incremental opens"]),
        ])
        unknown = set(selected) - {case[0] for case in cases}
        if unknown:
            raise ValueError(f"Unknown or unavailable desktop cases: {sorted(unknown)}")
        cases = [case for case in cases if case[0] in selected]
    for name, flags, expected in cases:
        print(f"Running {name}", flush=True)
        process = subprocess.Popen(
            [sys.executable, "-B", "-u", ROOT / "scripts/isolated_desktop.py",
             ROOT / "scripts/test_windows_dialog.py", exe, *flags],
            cwd=ROOT, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
            encoding="utf-8", errors="replace")
        log = folder / f"{name}.log"
        try:
            output, _ = process.communicate(timeout=180)
        except subprocess.TimeoutExpired as error:
            partial = (error.stdout or b"").decode("utf-8", errors="replace")
            log.write_text(partial + "\nTimed out after 180 seconds\n", encoding="utf-8")
            # Kill only this test's process tree, including its app and GPU worker.
            # Do not proceed to another desktop test after a timeout.
            if process.poll() is None:
                try:
                    subprocess.run(["taskkill.exe", "/PID", str(process.pid), "/T", "/F"],
                                   timeout=10, creationflags=subprocess.CREATE_NO_WINDOW)
                finally:
                    if process.poll() is None:
                        process.kill()
                    process.wait(timeout=10)
            raise RuntimeError(f"{name} timed out. See {log}") from error
        log.write_text(output, encoding="utf-8")
        print(output, flush=True)
        missing = [marker for marker in ["Verified isolated desktop vcloth-test-", *expected] if marker not in output]
        if process.returncode or missing:
            failures.append((name, process.returncode, missing))
    if failures:
        raise RuntimeError(f"Desktop failures (case, exit code, missing checks) {failures}")
    if hashlib.sha256(exe.read_bytes()).hexdigest() != digest:
        raise RuntimeError("Executable changed during desktop verification")
    print(f"All {len(cases)} desktop cases passed. Logs saved in {folder}")


def smoke(exe):
    run(sys.executable, "-B", ROOT / "scripts/isolated_desktop.py", ROOT / "scripts/test_windows_dialog.py", exe, "--gpu", "--cancel", "--resource")
    mcp_checks(exe)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--package", action="store_true",
                      help="Replace dist/vClothTool.exe only after all tests pass")
    mode.add_argument("--mcp-only", type=Path, metavar="EXE",
                      help="Run headless MCP checks against an existing executable without packaging")
    mode.add_argument("--desktop-only", type=Path, metavar="EXE",
                      help="Use isolated desktops to test New Project, setup, GPU switching, looks and UVs without rebuilding")
    mode.add_argument("--assets-only", type=Path, metavar="RUST_TEST_EXE",
                      help="Run only the serial headless asset checks against a compiled Rust test binary")
    mode.add_argument("--offscreen-gpu", type=Path, metavar="RUST_TEST_EXE",
                      help="Run serial D3D11 checks using VCLOTH_WORKER_EXE without opening the desktop")
    parser.add_argument("--case", action="append", default=[], help="Exact desktop case name, repeatable with --desktop-only")
    args = parser.parse_args()
    if args.case and not args.desktop_only:
        parser.error("--case requires --desktop-only")
    if args.desktop_only:
        sample = Path(os.getenv("VCLOTH_SAMPLE", ""))
        if not args.desktop_only.is_file() or not sample.is_absolute() or not all(
                any(sample.glob(pattern)) for pattern in
                ("*jbib_000_u.ydd", "*jbib_diff_000_a_uni.ytd", "*jbib_diff_000_b_uni.ytd")):
            parser.error("Choose a built executable and set VCLOTH_SAMPLE to the female jbib folder with variations A and B")
        rig = Path(os.getenv("VCLOTH_RIG_SAMPLE", ""))
        if not rig.is_absolute() or not rig.is_file() or rig.suffix.lower() != ".ydd" or (
                rig.read_bytes() == next(sample.glob("*jbib_000_u.ydd")).read_bytes()):
            parser.error("Set VCLOTH_RIG_SAMPLE to a different female jbib YDD for rapid switching")
        desktop_checks(args.desktop_only.resolve(), args.case)
        return
    if args.assets_only or args.offscreen_gpu:
        binary = args.assets_only or args.offscreen_gpu
        if not binary.is_file() or not re.fullmatch(
                r"vclothtool-[0-9a-f]{16}(?:\.exe)?", binary.name):
            parser.error("Use the hashed vclothtool test binary from cargo test --release --no-run")
        if args.offscreen_gpu:
            if os.name != "nt" or os.getenv("VCLOTH_CPU_ONLY") == "1":
                parser.error("Use GPU-enabled Windows with VCLOTH_CPU_ONLY unset")
            for key in ("VCLOTH_WORKER_EXE", "VCLOTH_RIG_SAMPLE", "VCLOTH_REPLACE_SAMPLE", "VCLOTH_MATERIAL_YDD",
                        "VCLOTH_MATERIAL_YTD", "VCLOTH_EMBEDDED_YDD", "VCLOTH_SAMPLE"):
                path = Path(os.getenv(key, ""))
                if not path.is_absolute() or not (path.is_dir() if key == "VCLOTH_SAMPLE" else path.is_file()):
                    parser.error(f"Set an absolute path for {key}")
            missing = missing_offscreen_samples(Path(os.environ["VCLOTH_SAMPLE"]))
            if missing:
                parser.error("Missing offscreen GPU fixtures: " + ", ".join(missing))
            isolated_tests(binary.resolve(), OFFSCREEN_TESTS, offscreen=True)
            return
        missing = fixture_errors(ASSET_FIXTURES)
        if missing:
            parser.error("Set absolute asset paths for " + ", ".join(missing))
        isolated_tests(args.assets_only.resolve(), ASSET_TESTS, assets_only=True)
        return
    if args.mcp_only:
        if not args.mcp_only.is_file():
            parser.error("Choose an existing MCP executable")
        sample = Path(os.getenv("VCLOTH_SAMPLE", ""))
        if not sample.is_absolute() or not sample.is_dir():
            parser.error("Set VCLOTH_SAMPLE to the absolute female jbib sample folder")
        if bool(os.getenv("VCLOTH_REPLACE_SAMPLE")) != bool(os.getenv("VCLOTH_REPLACE_NAME")):
            parser.error("Provide both VCLOTH_REPLACE_SAMPLE and VCLOTH_REPLACE_NAME or omit both")
        mcp_checks(args.mcp_only.resolve())
        return
    missing = fixture_errors(FIXTURES)
    if not shutil.which(os.getenv("BLENDER_EXE", "blender")):
        missing.append("BLENDER_EXE")
    if missing:
        parser.error("Set absolute fixture paths for " + ", ".join(missing))
    missing_parts = configure_ped_fixtures()
    if missing_parts:
        parser.error("Missing freemode components for motion tests: " + ", ".join(missing_parts))
    if not os.getenv("VCLOTH_REPLACE_NAME"):
        parser.error("Set VCLOTH_REPLACE_NAME to the embedded texture name in VCLOTH_REPLACE_SAMPLE")
    if not os.getenv("VCLOTH_MASK_MODEL") or not os.getenv("VCLOTH_MASK_YTD"):
        parser.error("Set VCLOTH_MASK_MODEL and VCLOTH_MASK_YTD to the model name and referenced dictionary filename")
    run("cargo", "fmt", "--check")
    run("cargo", "clippy", "--locked", "--all-targets", "--", "-D", "warnings")
    run("cargo", "rustc", "--locked", "--release", "--bin", "vclothtool", "--",
        "-C", "target-feature=+crt-static", "-C", "link-arg=/NODEFAULTLIB:MSVCRT")
    exe = ROOT / os.getenv("CARGO_TARGET_DIR", "target") / "release" / "vclothtool.exe"
    smoke(exe)
    run(sys.executable, ROOT / "scripts" / "test_native_viewport.py", exe, "--bundled")
    run(sys.executable, ROOT / "scripts" / "test_native_viewport.py", exe,
        "--standalone", "--output", ROOT / "target" / "standalone")
    run(sys.executable, ROOT / "scripts" / "test_native_viewport.py", exe,
        "--empty-overrides", "--female", "--output", ROOT / "target" / "empty-overrides")
    run(sys.executable, ROOT / "scripts" / "test_pack_integrity.py", exe)
    run(sys.executable, ROOT / "scripts" / "test_large_pack.py", exe)
    os.environ["VCLOTH_WORKER_EXE"] = str(exe.resolve())
    run("cargo", "test", "--locked", "--features", "ui-tests", "--", "--test-threads=1")
    run("cargo", "test", "--release", "--locked", "--", "--test-threads=1")
    release_integrations()
    digest = hashlib.sha256(exe.read_bytes()).hexdigest()
    if args.package:
        output = ROOT / "dist" / "vClothTool.exe"
        output.parent.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=output.parent) as folder:
            candidate = Path(folder) / output.name
            shutil.copyfile(exe, candidate)
            payload = candidate.read_bytes()
            release_assets.check_payload(payload)
            if hashlib.sha256(payload).hexdigest() != digest:
                raise RuntimeError("The candidate differs from the tested build")
            # Windows can briefly hold a newly copied executable open.
            for attempt in range(6):
                try:
                    candidate.replace(output)
                    break
                except PermissionError:
                    if attempt == 5:
                        raise
                    time.sleep(0.2 * 2**attempt)
        if hashlib.sha256(output.read_bytes()).hexdigest() != digest:
            raise RuntimeError("The installed executable differs from the tested build")
        smoke(output)
        os.environ["VCLOTH_WORKER_EXE"] = str(output.resolve())
        release_integrations(PACKAGED_WORKER_TESTS, packaged_worker=True)
    print("Verified SHA-256", digest)


if __name__ == "__main__":
    main()
