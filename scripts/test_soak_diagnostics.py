"""Windows unit checks for soak failures. No editor or fixture files needed."""
import io
from pathlib import Path
import subprocess
import unittest
from unittest.mock import Mock, patch

import test_soak as soak


class SoakDiagnostics(unittest.TestCase):
    def test_failed_flush_survives_failed_close(self):
        proc = Mock(pid=40720)
        first = OSError(22, "original flush")
        proc.stdin.flush.side_effect = first
        proc.stdin.close.side_effect = OSError(22, "cleanup flush")
        proc.wait.return_value = 0xc0000005
        stderr = io.BytesIO(b"old message" + b"." * 8192 + b"final message")
        with self.assertLogs(level="WARNING") as logs, self.assertRaises(OSError) as error:
            soak.run_session(proc, stderr, {Path("sample.vcloth"): 1}, False)
        self.assertIs(error.exception, first)
        output = "\n".join(logs.output)
        for detail in ("pid=40720", "id=1", "preview_item", "sample.vcloth",
                       "0xC0000005", "final message", "cleanup flush"):
            self.assertIn(detail, output)
        self.assertNotIn("old message", output)
        proc.kill.assert_not_called()
        proc.stdout.close.assert_called_once()

    def test_eof_records_cleanup_kill(self):
        proc = Mock(pid=11)
        proc.stdout.readline.return_value = b""
        proc.wait.side_effect = [subprocess.TimeoutExpired("fixture", 1), 1]
        with self.assertLogs(level="ERROR") as logs, self.assertRaises(EOFError):
            soak.run_session(proc, io.BytesIO(), {Path("sample.vcloth"): 1}, True)
        self.assertIn("still running", "\n".join(logs.output))
        proc.kill.assert_called_once()

    def test_normal_shutdown(self):
        proc = Mock(pid=11)
        proc.wait.return_value = 0
        with patch.object(soak, "exercise"):
            soak.run_session(proc, io.BytesIO(), {}, True)
        proc.kill.assert_not_called()
        proc.stdin.close.assert_called_once()
        proc.stdout.close.assert_called_once()


if __name__ == "__main__":
    unittest.main()
