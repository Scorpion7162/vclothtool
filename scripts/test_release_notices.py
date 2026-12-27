"""Verify the additional locked credits with py -B scripts/test_release_notices.py."""
import json
from pathlib import Path
import subprocess
import tempfile
import unittest

import release_notices as inventory


class SourceCredits(unittest.TestCase):
    def test_package_and_test_credits_require_reviewed_paths(self):
        with tempfile.TemporaryDirectory() as root:
            folder = Path(root)
            for name in (".reuse/dep5", "tests/source.rs"):
                path = folder / name
                path.parent.mkdir()
                path.write_text("first\nsecond", encoding="utf-8")
                self.assertEqual(list(inventory.source_notices(folder, {"1-2": [name]})),
                                 [(name + ":1-2", "first\nsecond")])
            for name in (".reuse/other", "tests/source.txt", "tests/../tests/source.rs",
                         "tests/..\\tests/source.rs", "src//source.rs"):
                with self.subTest(name=name), self.assertRaises(ValueError):
                    list(inventory.source_notices(folder, {"1-2": [name]}))

    def test_credits_match_the_locked_registry_members(self):
        credits = json.loads((inventory.LICENCES / "credit-ranges.json").read_text("utf-8"))
        packages = inventory.dependencies(json.loads(subprocess.check_output([
            "cargo", "metadata", "--locked", "--offline", "--format-version", "1",
            "--filter-platform", inventory.TARGET], cwd=inventory.ROOT)))
        selected = [p for p in packages if Path(p["manifest_path"]).parent.name in credits]
        inventory.verify_registry(selected, credits)
        texts = {}
        for pkg in selected:
            root = Path(pkg["manifest_path"]).parent
            texts[root.name] = dict(inventory.source_notices(root, credits[root.name]))
        package = texts["half-2.7.1"][".reuse/dep5:1-7"]
        self.assertIn("Files: *\nCopyright: 2021 Kathryn Long", package)
        self.assertIn("License: MIT OR Apache-2.0", package)
        for name in ("serde_json-1.0.154", "serde_json_lenient-0.2.4"):
            self.assertIn("copyright Alexander Huszagh", texts[name]["src/lexical/mod.rs:1-9"])
        for excerpt in texts["siphasher-1.0.4"].values():
            self.assertIn("The Rust Project Developers", excerpt)
        self.assertIn("The Go Authors", texts["flume-0.11.1"]["tests/golang.rs:1-10"])
        self.assertIn("The Rust Project Developers", texts["flume-0.11.1"]["tests/mpsc.rs:1-21"])
        unicode_headers = texts["unicode-properties-0.1.5"]
        self.assertEqual(set(unicode_headers), {"src/lib.rs:1-9", "src/tables.rs:1-9"})
        self.assertEqual(len(set(unicode_headers.values())), 1)
        self.assertIn("Copyright 2012-2015 The Rust Project Developers", unicode_headers["src/lib.rs:1-9"])
        zip_credit = texts["itertools-0.14.0"]["src/zip_longest.rs:7-8"]
        self.assertIn("ZipLongest originally written by SimonSapin", zip_credit)
        self.assertIn("https://github.com/rust-lang/rust/pull/19283", zip_credit)
        llvm = texts["ar_archive_writer-0.5.5"]
        self.assertEqual(len(llvm), 8)
        self.assertEqual(len(set(llvm.values())), 1)
        self.assertIn("Part of the LLVM Project", llvm["src/archive_writer.rs:3-6"])
        self.assertTrue(llvm["src/archive_writer.rs:3-6"].endswith(
            "SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception"))
        zune = texts["zune-inflate-0.2.54"]
        self.assertEqual(set(zune), {
            "src/lib.rs:1-5", "src/encoder.rs:1-5", "src/encoder/fast_match_finder.rs:1-7"})
        for excerpt in zune.values():
            self.assertIn("Copyright (c) 2023.", excerpt)
            self.assertIn("MIT, Apache License or Zlib license", excerpt)
            self.assertTrue(excerpt.endswith("*/"))


if __name__ == "__main__":
    unittest.main()
