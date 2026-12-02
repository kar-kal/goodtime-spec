from pathlib import Path
import os
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "tools" / "sigstore_release.py"

FAKE = r'''import os
from pathlib import Path
import sys
args = sys.argv[1:]
Path(os.environ["COSIGN_LOG"]).write_text("\n".join(args))
if args and args[0] == "sign-blob":
    bundle = Path(args[args.index("--bundle") + 1])
    bundle.write_text("{}")
if args and args[0] == "verify-blob" and os.environ.get("COSIGN_FAIL") == "1":
    sys.exit(1)
'''


def fake_cosign(root: Path) -> Path:
    script = root / "cosign.py"
    script.write_text(FAKE)
    if os.name == "nt":
        launcher = root / "cosign.cmd"
        launcher.write_text(f'@echo off\r\n"{sys.executable}" "{script}" %*\r\n')
        return launcher
    launcher = root / "cosign"
    launcher.write_text("#!/usr/bin/env python3\n" + FAKE)
    launcher.chmod(0o755)
    return launcher


class SigstoreReleaseTests(unittest.TestCase):
    def run_script(self, *args: str, fail: bool = False) -> subprocess.CompletedProcess[str]:
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            fake = fake_cosign(root)
            log = root / "cosign.log"
            env = os.environ.copy()
            env["COSIGN_BIN"] = str(fake)
            env["COSIGN_LOG"] = str(log)
            if fail:
                env["COSIGN_FAIL"] = "1"
            return subprocess.run(
                [sys.executable, str(SCRIPT), *args],
                cwd=root,
                env=env,
                capture_output=True,
                text=True,
            )

    def test_sign_and_verify_construct_keyless_commands(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            artifact = root / "gts-1.0.0.tar.gz"
            artifact.write_bytes(b"artifact")
            fake = fake_cosign(root)
            log = root / "cosign.log"
            env = os.environ.copy()
            env["COSIGN_BIN"] = str(fake)
            env["COSIGN_LOG"] = str(log)
            signed = subprocess.run(
                [sys.executable, str(SCRIPT), "sign", "--dir", str(root)],
                env=env,
                capture_output=True,
                text=True,
            )
            self.assertEqual(signed.returncode, 0, signed.stderr)
            self.assertTrue((root / "gts-1.0.0.tar.gz.sigstore.json").is_file())
            self.assertIn("sign-blob", log.read_text())
            verified = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    "verify",
                    "--dir",
                    str(root),
                    "--identity",
                    "https://example.invalid/workflow",
                    "--issuer",
                    "https://token.actions.githubusercontent.com",
                ],
                env=env,
                capture_output=True,
                text=True,
            )
            self.assertEqual(verified.returncode, 0, verified.stderr)
            self.assertIn("verify-blob", log.read_text())

    def test_missing_bundle_fails_closed(self):
        result = self.run_script(
            "verify",
            "--dir",
            ".",
            "--identity",
            "x",
            "--issuer",
            "y",
        )
        self.assertNotEqual(result.returncode, 0)

    def test_verify_failure_propagates(self):
        result = self.run_script(
            "verify",
            "--dir",
            ".",
            "--identity",
            "x",
            "--issuer",
            "y",
            fail=True,
        )
        self.assertNotEqual(result.returncode, 0)


if __name__ == "__main__":
    unittest.main()
