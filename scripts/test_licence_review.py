"""Run with py -B scripts/test_licence_review.py."""
import unittest
from hashlib import sha256
from pathlib import Path
import subprocess
import tarfile
import tempfile

import package_sandbox
import release_assets
import release_notices as inventory
import struct

import release_evidence as evidence

import licence_review as audit


class LicenceReviewTests(unittest.TestCase):
    def test_separate_package_credit_requires_matching_version_and_scope(self):
        def issues(version, scope):
            package = dict(name="half", version=version, license="MIT OR Apache-2.0")
            data = (f"Test\nDependency inventory\n\nhalf {version}\n"
                    "  LICENSE-MIT [T001]\n  .reuse/dep5:1-7 [T002]\n\nSource texts\n"
                    "\n=== T001 ===\n\nPermission is hereby granted. The software is provided.\n"
                    f"\n=== T002 ===\n\nFiles: {scope}\nCopyright: 2021 Kathryn Long <example@example.org>\n"
                    "License: MIT OR Apache-2.0\n").encode()
            record, = audit.entries_with_evidence([package], data)
            return record[3]
        problem = "Check MIT attribution in T001"
        self.assertNotIn(problem, issues("2.7.1", "*"))
        self.assertIn(problem, issues("2.7.1", "tests/*"))
        self.assertIn(problem, issues("2.7.2", "*"))

    def test_source_credits_require_pinned_archive_and_valid_ranges(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            folder = root / "fixture-1"
            (folder / "src").mkdir(parents=True)
            (folder / "Cargo.toml").write_bytes(b"[package]")
            name = "src/lib.rs"
            path = folder / name
            path.write_bytes(b"intro\ncredit\nterms\nimplementation")
            archive = root / "fixture.crate"
            with tarfile.open(archive, "w:gz") as out:
                out.add(folder, arcname=folder.name)
            digest = sha256(archive.read_bytes()).hexdigest()
            inventory.check_archive(folder, archive, digest, sources=[name])
            self.assertEqual(list(inventory.source_notices(folder, {"2-3": [name]})),
                             [("src/lib.rs:2-3", "credit\nterms")])
            for groups in [{"0-2": [name]}, {"1-5": [name]}, {"1-2": [name, name]},
                           {"1-2": ["src/../../outside.rs"]}]:
                with self.assertRaises(ValueError):
                    list(inventory.source_notices(folder, groups))
            path.write_bytes(b"edited")
            with self.assertRaisesRegex(ValueError, "Unverified"):
                inventory.check_archive(folder, archive, digest, sources=[name])

    def test_embedded_characters_and_motion_are_required(self):
        parts = [(release_assets.ASSETS / name).read_bytes() for name in release_assets.EXPECTED]
        payload = b"".join(parts)
        release_assets.check_payload(payload)
        for i, name in enumerate(release_assets.EXPECTED):
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, name):
                release_assets.check_payload(b"".join(parts[:i] + parts[i + 1:]))
        with self.assertRaisesRegex(ValueError, "move_m@generic"):
            release_assets.check_payload(payload + parts[-1])

    def test_sandbox_rejects_missing_stale_or_duplicate_notices(self):
        notices = b"current notice"
        package_sandbox.check_notices(b"MZ" + notices + b"tail", notices)
        for payload, text in [(b"MZ", b""), (b"MZold", notices), (notices * 2, notices)]:
            with self.assertRaisesRegex(ValueError, "embedded inventory"):
                package_sandbox.check_notices(payload, text)

    def test_manifest_authors_do_not_supply_missing_credits(self):
        names = inventory.author_names({"authors": [
            "Alex <alex@example.com>", "Alex", "Sam\nJones", "anon@example.com", "<only@example.com>"
        ]})
        self.assertEqual(names, ["Alex", "Sam Jones"])
        data = ("Test\nDependency inventory\n\nexample 1\n  Cargo authors: Alex\n\n"
                "Source texts\n").encode()
        pkg = dict(name="example", version="1", license="MIT")
        entry, = audit.entries_with_evidence([pkg], data)
        self.assertIn("Missing top-level licence text", entry[3])

    def test_parent_and_nested_material_cannot_clear_a_gap(self):
        files = [("VENDOR.md", "notes"), ("examples/LICENSE", "other"), ("AUTHORS", "A")]
        self.assertEqual(audit.review(None, files, True), [
            "Missing Cargo declaration", "Unresolved file reference",
            "Missing top-level licence text"])

    def test_component_attribution_is_verified_separately_from_package_licence(self):
        files = [("ATTRIBUTION.md", "Copyright Example\nPermission is hereby granted. "
                  "The software is provided as is.")]
        self.assertTrue(inventory.NOTICE.match(files[0][0]))
        self.assertEqual(audit.review("MIT", files), ["Missing top-level licence text"])
        self.assertEqual(audit.evidence("MIT", files), {"MIT": []})

    def test_multiple_supplements_and_short_notices(self):
        files = [("Upstream", "Permission is hereby granted… the software is provided…"),
                 ("Upstream", "Apache License… End of terms and conditions")]
        self.assertEqual(audit.review("MIT OR Apache-2.0", files), [])
        self.assertEqual(audit.review("MIT/Apache-2.0", files[:1]), ["Check Apache text"])
        self.assertEqual(audit.review("MIT-0", files[1:]), [])

    def test_cargo_declaration_over_sibling_texts(self):
        self.assertIn("Review declared copyleft terms", audit.review(
            "GPL-3.0-or-later", [("LICENSE-APACHE", "Apache")]))
        for expression in ("Apache-2.0 WITH LLVM-exception", "(MIT OR Apache-2.0) AND Unicode-3.0"):
            self.assertIn("Exception or combined terms", audit.review(expression, []))

    def test_coverage_distinguishes_alternatives_and_unknown_terms(self):
        terms = audit.evidence(
            "(MIT OR Apache-2.0) AND Unicode-3.0",
            [("LICENSE", "Permission is hereby granted. The software is provided."),
             ("example/LICENSE", "Apache license terms and conditions for use end of terms and conditions"),
             ("LICENSE-UNICODE", "Unicode License V3 copyright and permission notice permission is hereby granted")])
        self.assertEqual(terms, {"MIT": [0], "Apache-2.0": [], "Unicode-3.0": [2]})
        self.assertEqual(audit.evidence("Other", [("LICENSE", "Other")]), {"Other": []})

    def test_gpl_cross_reference_is_not_a_gpl_notice(self):
        term = "GPL-3.0-or-later"
        title = "GNU GENERAL PUBLIC LICENSE\n    Version 3, 29 June 2007"
        wrong = ("GNU AFFERO GENERAL PUBLIC LICENSE\nVersion 3, 19 November 2007\n"
                 "the GNU General Public License version 3\nEND OF TERMS AND CONDITIONS")
        right = title + "\nEND OF TERMS AND CONDITIONS"
        files = [("LICENSE-AGPL", wrong), ("LICENSE-GPL", right)]
        self.assertEqual(audit.evidence(term, files), {term: [1]})

    def test_mit_disclaimer_cannot_supply_its_own_attribution(self):
        text = ("Permission is hereby granted. The above copyright notice "
                "shall be included. THE SOFTWARE IS PROVIDED AS IS.\nCOPYRIGHT HOLDERS BE LIABLE")
        for prefix in ("", "Copyright (c) 2021", "Copyright [yyyy] [name of copyright owner]"):
            self.assertFalse(audit.has_mit_attribution(prefix + "\n" + text))
        for prefix in ("© Example Ltd", "Copyright Mozilla Foundation", "Copyright (C) 2020–2024 Contributors"):
            self.assertTrue(audit.has_mit_attribution(prefix + "\n" + text))
        data = ("Test\nDependency inventory\n\nexample 1\n  LICENSE [T001]\n\n"
                "Source texts\n\n=== T001 ===\n\n" + text).encode()
        pkg = dict(name="example", version="1", license="MIT")
        entry, = audit.entries_with_evidence([pkg], data)
        self.assertIn("Check MIT attribution in T001", entry[3])

    def test_grouped_attribution_preserves_package_scope_and_exact_locations(self):
        data = b"Header\n\n=== T003 ===\n\nOne\n\n=== T123 ===\n\nTwo"
        pending = [("first 1", "MIT OR Apache-2.0", ["T003", "T123"]),
                   ("second 2", "MIT", ["T003"])]
        lines = audit.attribution_index(data, pending)
        self.assertIn("2 package reviews reference 2 distinct texts", lines[2])
        self.assertIn("T003](../assets/THIRD-PARTY-NOTICES.txt#L3) | 2 | second 2 | 1 |", lines[-3])
        self.assertIn("T123](../assets/THIRD-PARTY-NOTICES.txt#L7) | 1 | — | 1 |", lines[-2])
        self.assertEqual(audit.attribution_index(data, []), [])
        with self.assertRaisesRegex(ValueError, "Missing source heading"):
            audit.attribution_index(b"", pending)
        with self.assertRaisesRegex(ValueError, "Duplicate source heading"):
            audit.attribution_index(data + b"\n=== T003 ===", pending)

    def test_locked_archive_drives_the_notice_set(self):
        with tempfile.TemporaryDirectory() as root:
            folder = Path(root) / "test-1"
            folder.mkdir()
            manifest = folder / "Cargo.toml"
            manifest.write_bytes(b"[package]")
            licence = folder / "LICENSE"
            licence.write_bytes(b"original")
            archive = Path(root) / "test.crate"
            with tarfile.open(archive, "w:gz") as crate:
                crate.add(folder, arcname=folder.name)
            checksum = sha256(archive.read_bytes()).hexdigest()
            check = inventory.check_archive
            self.assertEqual(check(folder, archive, checksum), 1)
            with self.assertRaisesRegex(ValueError, "archive hash"):
                check(folder, archive, "wrong")
            for path in [licence, manifest]:
                original = path.read_bytes()
                path.write_bytes(b"changed")
                with self.assertRaisesRegex(ValueError, "Unverified"):
                    check(folder, archive, checksum)
                path.unlink()
                with self.assertRaisesRegex(ValueError, "Unverified"):
                    check(folder, archive, checksum)
                path.write_bytes(original)
            (folder / "NOTICE").write_bytes(b"extra")
            with self.assertRaisesRegex(ValueError, "inventory mismatch"):
                check(folder, archive, checksum)

    def test_pinned_git_link_target_is_checked(self):
        with tempfile.TemporaryDirectory() as root:
            def git(*args):
                return subprocess.check_output(["git", "-C", root, *args]).decode().strip()

            git("init", "-q")
            folder = Path(root) / "crate"
            folder.mkdir()
            manifest = folder / "Cargo.toml"
            manifest.write_bytes(b"[package]")
            (folder / "LICENSE").write_bytes(b"../LICENSE")
            (Path(root) / "fallback").mkdir()
            fallback = Path(root) / "fallback" / "Cargo.toml"
            fallback.write_bytes(b"[package]")
            (Path(root) / "NOTICE").mkdir()
            (Path(root) / "NOTICE" / "index").write_bytes(b"directory")
            custom = Path(root) / "terms.txt"
            custom.write_bytes(b"declared licence")
            licence = Path(root) / "LICENSE"
            licence.write_bytes(b"terms\n")
            git("-c", "core.autocrlf=false", "add", ".")
            revision = git("-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid",
                           "commit-tree", git("write-tree"), "-m", "Fixture")
            git("update-ref", "HEAD", revision)
            packages = [{"source": "git+file://fixture#" + revision, "manifest_path": str(manifest)}]
            second = [dict(packages[0], manifest_path=str(fallback))]
            declared = [dict(packages[0], license_file=str(custom))]
            inventory.verify_git(declared)
            custom.write_bytes(b"modified")
            with self.assertRaisesRegex(ValueError, "Changed Git source"):
                inventory.verify_git(declared)
            licence.write_bytes(b"terms\r\n")
            inventory.verify_git(second)
            inventory.verify_git(packages)
            licence.write_bytes(b"replacement")
            with self.assertRaisesRegex(ValueError, "Changed Git source"):
                inventory.verify_git(second)
            with self.assertRaisesRegex(ValueError, "Changed Git source"):
                inventory.verify_git(packages)
            licence.unlink()
            with self.assertRaisesRegex(ValueError, "Missing or external"):
                inventory.verify_git(second)
            with self.assertRaisesRegex(ValueError, "Missing or external"):
                inventory.verify_git(packages)

    def test_routes(self):
        def edge(key, kind=None):
            return {"pkg": key, "dep_kinds": [{"kind": kind}]}

        deps = {
            "root": [edge("discard", "dev"), edge("both", "build"), edge("library"), edge("macro")],
            "library": [edge("both")], "both": [], "macro": [edge("helper")], "helper": [],
        }
        graph = {"packages": [
            {"name": k, "id": k, "targets": [{"kind": ["proc-macro" if k == "macro" else "lib"]}]}
            for k in deps], "resolve": {"root": "root", "nodes": [
                {"id": k, "deps": v} for k, v in deps.items()]}}
        paths = audit.routes(graph)
        self.assertNotIn("discard", paths)
        self.assertEqual(paths["both"], ("Normal", ("root", "library", "both")))
        self.assertEqual(paths["helper"], ("Build or macro", ("root", "macro", "helper")))


class EvidenceTests(unittest.TestCase):
    def test_downloads_match_both_recorded_files_and_preserve_old_copy(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            studio = root / "studio"
            studio.mkdir()
            (studio / "app.exe").write_bytes(b"current")
            setup = studio / "app-setup.exe"
            setup.write_bytes(b"installer")
            checks = [f"{evidence.digest(p)}  {p.name}" for p in studio.iterdir()]
            latest = root / "vClothTool-latest.exe"
            installer = root / "vClothTool-setup.exe"
            latest.write_bytes(b"older")
            old = evidence.digest(latest)
            with self.assertRaisesRegex(ValueError, "stale"):
                evidence.sync_downloads(studio, "app.exe", checks, check=True)
            setup.write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "checksum"):
                evidence.sync_downloads(studio, "app.exe", checks, check=False)
            self.assertEqual(latest.read_bytes(), b"older")
            self.assertFalse(installer.exists())
            setup.write_bytes(b"installer")
            evidence.sync_downloads(studio, "app.exe", checks, check=False)
            self.assertEqual(latest.read_bytes(), b"current")
            self.assertEqual(installer.read_bytes(), b"installer")
            self.assertEqual((root / "previous-downloads" / old / latest.name).read_bytes(), b"older")
            evidence.sync_downloads(studio, "app.exe", checks, check=True)
            installer.write_bytes(b"bad")
            with self.assertRaisesRegex(ValueError, "stale"):
                evidence.sync_downloads(studio, "app.exe", checks, check=True)

    def test_second_download_failure_restores_first(self):
        from unittest.mock import patch
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            studio = root / "studio"
            studio.mkdir()
            for name in ("app.exe", "app-setup.exe"):
                (studio / name).write_bytes(b"new")
            checks = [f"{evidence.digest(p)}  {p.name}" for p in studio.iterdir()]
            latest = root / "vClothTool-latest.exe"
            latest.write_bytes(b"old")
            replace = Path.replace
            def locked(path, target):
                if target.name == "vClothTool-setup.exe":
                    raise PermissionError("locked")
                return replace(path, target)
            with patch.object(Path, "replace", locked), self.assertRaises(PermissionError):
                evidence.sync_downloads(studio, "app.exe", checks, check=False)
            self.assertEqual(latest.read_bytes(), b"old")
            self.assertFalse((root / "vClothTool-setup.exe").exists())


    def test_gpui_build_features_use_the_library_record(self):
        lib = {"reason": "compiler-artifact", "target": {"kind": ["lib"], "name": "gpui"},
               "features": ["windows-manifest"]}
        other = dict(lib, target={"kind": ["custom-build"], "name": "build-script-build"})
        self.assertEqual(evidence.gpui_features([lib, other]), ("windows-manifest",))
        for records in ([other], [lib, dict(lib, features=["x11"])]):
            with self.assertRaisesRegex(ValueError, "GPUI compilation"):
                evidence.gpui_features(records)

    def test_module_identity_and_bounds(self):
        # Minimal MSF directory, info stream and a DBI module with a Windows path.
        pdb = bytearray(512 * 5)
        pdb[:32] = b"Microsoft C/C++ MSF 7.00\r\n\x1aDS\0\0\0"
        identity = bytes(range(16))
        signature = b"RSDS" + identity + struct.pack("<I", 1)
        module = bytes(64) + b"app.obj\0C:\\build\\libexample-123456789abcdef0.rlib\0"
        module += bytes(-len(module) % 4)
        struct.pack_into("<6I", pdb, 32, 512, 0, 5, 28, 0, 1)
        struct.pack_into("<I", pdb, 512, 2)
        struct.pack_into("<7I", pdb, 1024, 4, 0xffffffff, 28, 0, 64+len(module), 3, 4)
        struct.pack_into("<I16s", pdb, 1536+8, 1, identity)
        struct.pack_into("<I", pdb, 2048+8, 1)
        struct.pack_into("<I", pdb, 2048+24, len(module))
        pdb[2112:2112+len(module)] = module
        self.assertEqual(evidence.pdb_libraries(bytes(pdb), signature),
                         {"libexample-123456789abcdef0.rlib"})
        for exe in (b"", signature + signature, signature[:-1]):
            with self.assertRaises(ValueError):
                evidence.pdb_libraries(bytes(pdb), exe)
        struct.pack_into("<I", pdb, 1024+24, 20)
        with self.assertRaisesRegex(ValueError, "Invalid PDB block"):
            evidence.pdb_libraries(bytes(pdb), signature)

    def test_partial_build_is_rejected(self):
        with self.assertRaisesRegex(ValueError, "Incomplete build"):
            evidence.classify({}, [], set())


if __name__ == "__main__":
    unittest.main()
