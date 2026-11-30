import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import unittest
import zipfile

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "tools" / "release.py"


class ReleasePackagingTests(unittest.TestCase):
    def run_release(self, output: Path, fmt: str = "tar.gz", bundle: bool = False) -> Path:
        target = "test-pc-windows-msvc" if fmt == "zip" else "test-target"
        binary = output / "input" / ("gts.exe" if fmt == "zip" else "gts")
        binary.parent.mkdir(parents=True)
        binary.write_bytes(b"fake gts binary\n")
        args = [
            sys.executable,
            str(SCRIPT),
            "--output",
            str(output / "release"),
            "--binary",
            str(binary),
            "--version",
            "1.2.3",
            "--commit",
            "a" * 40,
            "--tree",
            "b" * 40,
            "--target",
            target,
            "--format",
            fmt,
            "--source-date-epoch",
            "0",
            "--allow-dirty",
        ]
        if bundle:
            bundle_path = output / "evidence.tar.gz"
            public_path = output / "public.pem"
            bundle_path.write_bytes(b"signed bundle bytes")
            public_path.write_bytes(b"public key bytes")
            args.extend(["--bundle", str(bundle_path), "--public-key", str(public_path)])
        subprocess.run(args, cwd=ROOT, check=True, capture_output=True, text=True)
        return output / "release" / "1.2.3" / target

    def test_tar_is_deterministic_and_manifest_matches_bytes(self):
        with tempfile.TemporaryDirectory() as first, tempfile.TemporaryDirectory() as second:
            left = self.run_release(Path(first))
            right = self.run_release(Path(second))
            left_archive = next(left.glob("*.tar.gz"))
            right_archive = next(right.glob("*.tar.gz"))
            self.assertEqual(left_archive.read_bytes(), right_archive.read_bytes())
            manifest = json.loads((left / "release-manifest.json").read_text())
            self.assertEqual(manifest["schema"], "goodtime-spec/release/v1")
            self.assertEqual(manifest["version"], "1.2.3")
            self.assertEqual(manifest["commit"], "a" * 40)
            self.assertEqual(manifest["source_date_epoch"], 0)
            for item in manifest["files"]:
                data = (left / item["path"]).read_bytes()
                self.assertEqual(len(data), item["bytes"])
                self.assertEqual(hashlib.sha256(data).hexdigest(), item["sha256"])
            archive_hash = hashlib.sha256(left_archive.read_bytes()).hexdigest()
            self.assertEqual(manifest["archive"]["sha256"], archive_hash)
            sums = (left / "SHA256SUMS").read_text()
            self.assertIn(archive_hash, sums)
            self.assertIn(left_archive.name, sums)
            for line in sums.splitlines():
                digest, name = line.split("  ", 1)
                self.assertEqual(
                    hashlib.sha256((left / name).read_bytes()).hexdigest(),
                    digest,
                )
            with tarfile.open(left_archive, "r:gz") as archive:
                names = archive.getnames()
                self.assertIn("gts", names)
                self.assertIn("sbom.json", names)
                for member in archive.getmembers():
                    self.assertEqual(member.mtime, 0)
                    self.assertEqual(member.uid, 0)
                    self.assertEqual(member.gid, 0)

    def test_zip_is_deterministic(self):
        with tempfile.TemporaryDirectory() as first, tempfile.TemporaryDirectory() as second:
            left = self.run_release(Path(first), fmt="zip")
            right = self.run_release(Path(second), fmt="zip")
            left_archive = next(left.glob("*.zip"))
            right_archive = next(right.glob("*.zip"))
            self.assertEqual(left_archive.read_bytes(), right_archive.read_bytes())
            self.assertEqual(
                (left / "release-manifest.json").read_bytes(),
                (right / "release-manifest.json").read_bytes(),
            )

    def test_zip_metadata_and_sbom(self):
        with tempfile.TemporaryDirectory() as temp:
            package = self.run_release(Path(temp), fmt="zip", bundle=True)
            archive_path = next(package.glob("*.zip"))
            with zipfile.ZipFile(archive_path) as archive:
                self.assertIn("gts.exe", archive.namelist())
                for info in archive.infolist():
                    self.assertEqual(info.date_time, (1980, 1, 1, 0, 0, 0))
            manifest = json.loads((package / "release-manifest.json").read_text())
            sbom = json.loads((package / "sbom.json").read_text())
            self.assertEqual(sbom["bomFormat"], "CycloneDX")
            names = {component["name"] for component in sbom["components"]}
            self.assertIn("gts-model", names)
            self.assertIn("@opencode/plugin", names)
            self.assertTrue((package / "evidence/bundle.tar.gz").is_file())
            self.assertTrue((package / "evidence/public.pem").is_file())
            evidence_hash = hashlib.sha256(b"signed bundle bytes").hexdigest()
            self.assertIn(evidence_hash, json.dumps(manifest))

    def test_missing_bundle_public_key_is_rejected(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            binary = root / "gts"
            binary.write_bytes(b"fake")
            bundle = root / "bundle.tar.gz"
            bundle.write_bytes(b"bundle")
            result = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    "--output",
                    str(root / "out"),
                    "--binary",
                    str(binary),
                    "--version",
                    "1.0.0",
                    "--commit",
                    "a" * 40,
                    "--target",
                    "test",
                    "--bundle",
                    str(bundle),
                    "--allow-dirty",
                ],
                cwd=ROOT,
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(result.returncode, 0)


if __name__ == "__main__":
    unittest.main()
