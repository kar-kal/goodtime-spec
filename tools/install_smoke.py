#!/usr/bin/env python3
"""Exercise the remote bootstrap branch of install.sh with a local fake release."""

from __future__ import annotations

import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[1]
VERSION = "9.9.9"
TARGET = "aarch64-apple-darwin" if sys.platform == "darwin" else "x86_64-unknown-linux-gnu"


def build_package(root: Path) -> Path:
    package = root / "package"
    (package / "bin").mkdir(parents=True)
    (package / "share/goodtime-spec").mkdir(parents=True)
    (package / "share/goodtime-spec-opencode").mkdir(parents=True)
    for name in ("gts", "gts-verify", "gts-identity", "gts-worker"):
        binary = package / "bin" / name
        binary.write_text(f'#!/bin/sh\necho "{name} {VERSION}"\n')
        binary.chmod(0o755)
    (package / "share/goodtime-spec/SKILL.md").write_text("skill\n")
    (package / "share/goodtime-spec-opencode/package.json").write_text("{}\n")
    shutil.copy(ROOT / "install.sh", package / "install.sh")

    asset_name = f"goodtime-spec-{VERSION}-{TARGET}.tar.gz"
    with tarfile.open(package / asset_name, "w:gz") as archive:
        for path in sorted(package.rglob("*")):
            if path.is_file() and path.name != asset_name:
                archive.add(path, arcname=path.relative_to(package).as_posix())
    digest = hashlib.sha256((package / asset_name).read_bytes()).hexdigest()
    (package / "SHA256SUMS").write_text(f"{digest}  {asset_name}\n")
    return package


def run_installer(package: Path, root: Path, *, checksum_only: bool = True) -> subprocess.CompletedProcess[str]:
    remote = root / "remote"
    remote.mkdir()
    shutil.copy(ROOT / "install.sh", remote / "install.sh")
    env = dict(os.environ)
    env.update(
        {
            "GTS_VERSION": f"v{VERSION}",
            "GTS_BASE_URL": package.as_uri(),
            "PREFIX": str(root / "prefix"),
            "AGENTS_SKILLS_DIR": str(root / "skill"),
            # Keep the test self-contained: no network and no ambient cosign.
            "PATH": "/usr/bin:/bin:/usr/sbin:/sbin",
            "GTS_NO_OPENCODE": "1",
        }
    )
    if checksum_only:
        env["GTS_ALLOW_CHECKSUM_ONLY"] = "1"
    return subprocess.run(
        ["sh", "install.sh"],
        cwd=remote,
        env=env,
        text=True,
        capture_output=True,
        check=False,
    )


def main() -> int:
    if os.name == "nt":
        print("install smoke: skipped on Windows (release workflow uses install.ps1)")
        return 0
    with tempfile.TemporaryDirectory(prefix="gts-install-smoke-", dir=os.environ.get("TMPDIR")) as temp:
        root = Path(temp)
        package = build_package(root)
        result = run_installer(package, root)
        if result.returncode != 0:
            print(result.stdout, result.stderr, sep="\n")
            raise SystemExit(f"install smoke failed: {result.returncode}")
        prefix = root / "prefix"
        skill = root / "skill"
        for name in ("gts", "gts-verify", "gts-identity", "gts-worker"):
            if not (prefix / "bin" / name).is_file():
                raise SystemExit(f"install smoke: missing {name}")
        if not (skill / "SKILL.md").is_file():
            raise SystemExit("install smoke: missing skill")
        adapter = prefix / "share" / "goodtime-spec" / "opencode"
        if not (adapter / "package.json").is_file():
            raise SystemExit("install smoke: missing adapter")
        if (skill / "opencode").exists():
            raise SystemExit("install smoke: adapter leaked into the skill directory")

        sums = package / "SHA256SUMS"
        sums.write_text(f"{'0' * 64}  goodtime-spec-{VERSION}-{TARGET}.tar.gz\n")
        broken = root / "broken"
        broken.mkdir()
        failed = run_installer(package, broken)
        if failed.returncode == 0 or "checksum mismatch" not in failed.stderr:
            raise SystemExit("install smoke: checksum mismatch did not fail closed")
        if (broken / "prefix" / "bin" / "gts").exists():
            raise SystemExit("install smoke: mismatched archive was installed")
    print("install smoke: ok")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
