"""Offline coverage for the embedded Python installer."""
import hashlib
import io
import os
from pathlib import Path
import runpy
import subprocess
import tempfile
import unittest
from unittest.mock import patch

installer = runpy.run_path(str(Path(__file__).resolve().parents[1] / "src/installer.py"))
InstallerError = installer["InstallerError"]


class InstallerTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.path = self.root / "weights"
        self.part = self.root / "weights.part"

    @patch("shutil.which", return_value="/bin/uv")
    @patch("subprocess.run")
    @patch("subprocess.check_output", return_value="/managed/python3.12\n")
    def test_python_provisioning(self, find, run, which):
        found = subprocess.CompletedProcess([], 0, "/installed/python3.12\n")
        missing = subprocess.CompletedProcess([], 2)
        provision = installer["interpreter"]
        for replies in ([found], [missing, found]):
            run.side_effect = replies
            self.assertEqual(provision(self.root), "/installed/python3.12")
            find.assert_not_called()
        run.side_effect = [missing, missing, None]
        self.assertEqual(provision(self.root), "/managed/python3.12")
        self.assertEqual(run.call_args.args[0], ["uv", "python", "install", "--no-bin", "3.12"])
        self.assertEqual(run.call_args.kwargs["env"]["UV_PYTHON_INSTALL_DIR"], str(self.root / "python"))
        self.assertEqual(find.call_args.kwargs["env"], run.call_args.kwargs["env"])

    def transfer(self, data, status=200, content_range=None):
        response = io.BytesIO(data)
        response.status = status
        response.headers = {"Content-Range": content_range}
        with patch("urllib.request.urlopen", return_value=response) as fetch:
            installer["download"]("https://example.invalid/weights", self.path,
                                  6, hashlib.sha256(b"abcdef").hexdigest(), 0, 6)
            return fetch.call_args.args[0].get_header("Range")

    def test_resume_after_interruption(self):
        with self.assertRaisesRegex(InstallerError, "Incomplete"):
            self.transfer(b"abc")
        self.assertFalse(self.path.exists())
        self.assertEqual(self.transfer(b"def", 206, "bytes 3-5/6"), "bytes=3-")
        self.assertEqual(self.path.read_bytes(), b"abcdef")
        self.assertFalse(self.part.exists())

    def test_range_ignored(self):
        self.part.write_bytes(b"abc")
        self.assertEqual(self.transfer(b"abcdef"), "bytes=3-")
        self.assertEqual(self.path.read_bytes(), b"abcdef")

    def test_invalid_range_and_digest_never_published(self):
        self.part.write_bytes(b"abc")
        with self.assertRaisesRegex(InstallerError, "range"):
            self.transfer(b"cdef", 206, "bytes 2-5/6")
        self.assertEqual(self.part.read_bytes(), b"abc")
        with self.assertRaisesRegex(InstallerError, "Checksum"):
            self.transfer(b"xyz", 206, "bytes 3-5/6")
        self.assertFalse(self.path.exists())
        self.assertFalse(self.part.exists())

    def test_never_write_through_links(self):
        original = self.root / "original"
        original.write_bytes(b"keep")
        self.part.symlink_to(original)
        with self.assertRaises(OSError):
            self.transfer(b"abcdef")
        self.part.unlink()
        os.link(original, self.part)
        with self.assertRaises(InstallerError):
            self.transfer(b"abcdef")
        self.assertEqual(original.read_bytes(), b"keep")


if __name__ == "__main__":
    unittest.main()
