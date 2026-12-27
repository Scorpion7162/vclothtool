"""Verify offscreen test selection without starting the executable."""
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

if __package__:
    from . import test_release as release
else:
    import test_release as release


class PedFixtures(unittest.TestCase):
    def test_infer_root_and_report_missing_male_part(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        female = root / "mp_f_freemode_01"
        male = root / "mp_m_freemode_01"
        female.mkdir()
        male.mkdir()
        for name in ("head_000_r.ydd", "hair_004_u.ydd", "lowr_000_r.ydd", "uppr_000_r.ydd"):
            (female / name).touch()
        (male / "head_000_r.ydd").touch()
        missing = male / "lowr_000_r.ydd"
        with patch.dict(release.os.environ, {"VCLOTH_PED_DIR": str(female)}, clear=True):
            self.assertEqual(release.configure_ped_fixtures(), [str(missing)])
            missing.touch()
            self.assertEqual(release.configure_ped_fixtures(), [])
            self.assertEqual(release.os.environ["VCLOTH_PED_ROOT"], str(root))
            release.os.environ["VCLOTH_PED_ROOT"] = "relative"
            self.assertTrue(release.configure_ped_fixtures())


class OffscreenRunner(unittest.TestCase):
    def setUp(self):
        self.listing = self.enterContext(patch.object(release.subprocess, "check_output"))
        self.run_test = self.enterContext(patch.object(release.subprocess, "run"))
        self.enterContext(patch("builtins.print"))
        self.names = release.OFFSCREEN_TESTS
        self.listing.return_value = "".join(f"{name}: test\n" for name in self.names)
        self.run_test.return_value = subprocess.CompletedProcess(
            [], 0, b"test result: ok. 1 passed; 0 failed; 0 ignored;"
        )

    def run_offscreen(self):
        release.isolated_tests("test-binary", self.names, offscreen=True)

    def test_offscreen_samples_require_selection_and_outfit_files(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory())).resolve()
        sample = root / "jbib"
        sample.mkdir()
        for name in ("jbib_000_u.ydd", "jbib_diff_000_a_uni.ytd", "jbib_diff_000_b_uni.ytd"):
            (sample / ("pack^" + name)).touch()
        (sample / "JBIB_040_U.YDD").touch()
        lowr = root / "lowr"
        self.assertEqual(release.missing_offscreen_samples(sample), sorted([
            str(sample / "*jbib_040_u.ydd"), str(lowr / "*lowr_000_u.ydd"),
            str(lowr / "*lowr_diff_000_a_uni.ytd"),
        ]))
        lowr.mkdir()
        (sample / "pack^jbib_040_u.ydd").touch()
        (lowr / "lowr_000_u.ydd").touch()
        (lowr / "lowr_diff_000_a_uni.ytd").touch()
        self.assertEqual(release.missing_offscreen_samples(sample), [])

    def test_exact_and_serial(self):
        self.run_offscreen()
        self.assertIn("acceptance::gpu_garment_switch_framing", self.names)
        self.assertIn("headless_project::gpu_selection_after_orbit", self.names)
        self.assertIn("preview::rig::intersections::tests::hardware_orbit_preserves_crossings_in_inspection_modes",
                      self.names)
        self.assertFalse(any(name.startswith("desktop_test::") for name in self.names))
        self.assertIn("--exact", self.listing.call_args.args[0])
        self.assertEqual(len(self.names), self.run_test.call_count)
        for name, call in zip(self.names, self.run_test.call_args_list):
            self.assertEqual(call.args[0], [
                "test-binary", "--ignored", "--exact", name, "--test-threads=1", "--nocapture"
            ])
            self.assertGreater(call.kwargs["timeout"], 0)
            if release.os.name == "nt":
                self.assertTrue(call.kwargs["creationflags"] & subprocess.CREATE_NO_WINDOW)

    def test_missing_or_extra_test_stops_before_execution(self):
        inventory = self.listing.return_value
        for listing in (inventory.partition("\n")[2], inventory + "desktop_test::studio_workflow: test\n"):
            self.listing.return_value = listing
            with self.assertRaisesRegex(RuntimeError, "Unexpected test inventory"):
                self.run_offscreen()
            self.run_test.assert_not_called()

    def test_zero_tests_and_failed_exit_are_not_passes(self):
        for code, output in ((0, b"test result: ok. 0 passed;"), (1, b"test result: ok. 1 passed;")):
            self.run_test.return_value = subprocess.CompletedProcess([], code, output)
            with self.assertRaisesRegex(RuntimeError, "Failed integration tests"):
                self.run_offscreen()


if __name__ == "__main__":
    unittest.main()
