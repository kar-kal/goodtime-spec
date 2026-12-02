from pathlib import Path
import hashlib
import json
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "tools" / "cross_platform_hashes.py"


class CrossPlatformHashTests(unittest.TestCase):
    def test_records_sha256_and_target(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            binary = root / "gts"
            binary.write_bytes(b"release binary")
            output = root / "hashes" / "macos.json"
            result = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    "--binary",
                    str(binary),
                    "--output",
                    str(output),
                    "--target",
                    "test-target",
                ],
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            record = json.loads(output.read_text())
            self.assertEqual(record["schema"], "goodtime-spec/build-hash/v1")
            self.assertEqual(record["target"], "test-target")
            self.assertEqual(record["bytes"], 14)
            self.assertEqual(
                record["sha256"],
                hashlib.sha256(b"release binary").hexdigest(),
            )

    def test_missing_binary_fails(self):
        with tempfile.TemporaryDirectory() as temp:
            result = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    "--binary",
                    str(Path(temp) / "missing"),
                    "--output",
                    str(Path(temp) / "out.json"),
                ],
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(result.returncode, 0)


if __name__ == "__main__":
    unittest.main()
