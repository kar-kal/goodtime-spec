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
            "--allow-source-override",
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

    def test_full_layout_includes_all_binaries_and_skill(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            binaries = root / "binaries"
            binaries.mkdir()
            for name in ("gts", "gts-verify", "gts-identity", "gts-worker"):
                (binaries / name).write_bytes(f"fake {name}\n".encode())
            output = root / "release"
            subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    "--output",
                    str(output),
                    "--full",
                    "--binaries-dir",
                    str(binaries),
                    "--version",
                    "1.2.3",
                    "--commit",
                    "a" * 40,
                    "--tree",
                    "b" * 40,
                    "--target",
                    "test-target",
                    "--format",
                    "tar.gz",
                    "--source-date-epoch",
                    "0",
                    "--allow-dirty",
                    "--allow-source-override",
                ],
                cwd=ROOT,
                check=True,
                capture_output=True,
                text=True,
            )
            package = output / "1.2.3" / "test-target"
            archive_path = next(package.glob("*.tar.gz"))
            with tarfile.open(archive_path, "r:gz") as archive:
                names = set(archive.getnames())
            for name in ("bin/gts", "bin/gts-verify", "bin/gts-identity", "bin/gts-worker"):
                self.assertIn(name, names)
            self.assertIn("share/goodtime-spec/SKILL.md", names)
            self.assertIn("share/goodtime-spec/references/commands.md", names)
            self.assertIn("install.sh", names)
            self.assertIn("install.ps1", names)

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

    @unittest.skipIf(os.name == "nt", "fake signer shell script is Unix-only")
    def test_manifest_signing_uses_declared_sidecar_name(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            signer = root / "fake-gts"
            signer.write_text(
                "#!/usr/bin/env python3\n"
                "import pathlib, sys\n"
                "args=sys.argv\n"
                "sig=pathlib.Path(args[args.index('--signature')+1])\n"
                "sig.write_text('fake')\n"
            )
            signer.chmod(0o755)
            key = root / "signing.pem"
            key.write_bytes(b"fake private key")
            result = subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    "--output",
                    str(root / "release"),
                    "--binary",
                    str(signer),
                    "--version",
                    "1.0.0",
                    "--commit",
                    "a" * 40,
                    "--tree",
                    "b" * 40,
                    "--target",
                    "test-target",
                    "--format",
                    "tar.gz",
                    "--source-date-epoch",
                    "0",
                    "--allow-dirty",
                    "--allow-source-override",
                    "--signing-key",
                    str(key),
                ],
                cwd=ROOT,
                capture_output=True,
                text=True,
            )
            self.assertEqual(result.returncode, 0, result.stderr)
            package = root / "release" / "1.0.0" / "test-target"
            manifest = json.loads((package / "release-manifest.json").read_text())
            self.assertEqual(
                manifest["manifest_signature"],
                "release-manifest.sig.json",
            )
            self.assertTrue((package / "release-manifest.sig.json").is_file())
            sums = (package / "SHA256SUMS").read_text()
            self.assertIn("release-manifest.sig.json", sums)

    def test_source_fields_require_explicit_override(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            binary = root / "gts"
            binary.write_bytes(b"fake")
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
                    "--allow-dirty",
                ],
                cwd=ROOT,
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("does not match", result.stderr)

    def test_default_epoch_uses_commit_timestamp(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            binary = root / "gts"
            binary.write_bytes(b"fake")
            subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    "--output",
                    str(root / "release"),
                    "--binary",
                    str(binary),
                    "--version",
                    "1.0.0",
                    "--allow-dirty",
                ],
                cwd=ROOT,
                check=True,
                capture_output=True,
                text=True,
            )
            package = next((root / "release" / "1.0.0").iterdir())
            manifest = json.loads((package / "release-manifest.json").read_text())
            self.assertGreater(manifest["source_date_epoch"], 0)
            self.assertFalse(manifest["source_overridden"])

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
                    "--allow-source-override",
                ],
                cwd=ROOT,
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(result.returncode, 0)

    @unittest.skipUnless(os.environ.get("GTS_BINARY"), "requires built gts binary")
    def test_built_binary_release_package_is_evidence_backed(self):
        binary = Path(os.environ["GTS_BINARY"])
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            subprocess.run(
                [
                    sys.executable,
                    str(SCRIPT),
                    "--output",
                    str(root / "release"),
                    "--binary",
                    str(binary),
                    "--version",
                    "0.0.0-acceptance",
                    "--commit",
                    "a" * 40,
                    "--tree",
                    "b" * 40,
                    "--target",
                    "acceptance",
                    "--format",
                    "tar.gz",
                    "--source-date-epoch",
                    "0",
                    "--allow-dirty",
                    "--allow-source-override",
                ],
                cwd=ROOT,
                check=True,
                capture_output=True,
                text=True,
            )
            package = root / "release" / "0.0.0-acceptance" / "acceptance"
            archive = next(package.glob("*.tar.gz"))
            manifest = json.loads((package / "release-manifest.json").read_text())
            self.assertEqual(
                manifest["archive"]["sha256"],
                hashlib.sha256(archive.read_bytes()).hexdigest(),
            )
            for item in manifest["files"]:
                data = (package / item["path"]).read_bytes()
                self.assertEqual(hashlib.sha256(data).hexdigest(), item["sha256"])
            sums = (package / "SHA256SUMS").read_text()
            self.assertIn(archive.name, sums)
            with tarfile.open(archive, "r:gz") as tar:
                names = tar.getnames()
                self.assertTrue("gts" in names or "gts.exe" in names, names)
                self.assertIn("sbom.json", names)


if __name__ == "__main__":
    unittest.main()
