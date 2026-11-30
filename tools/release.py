#!/usr/bin/env python3
"""Build deterministic, inspectable goodtime-spec release candidates."""

from __future__ import annotations

import argparse
from datetime import datetime, timezone
import gzip
import hashlib
import io
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import tarfile
import tomllib
import uuid
import zipfile

ROOT = Path(__file__).resolve().parents[1]
SCHEMA = "goodtime-spec/release/v1"


def run(command: list[str], *, capture: bool = True) -> str:
    result = subprocess.run(
        command,
        cwd=ROOT,
        check=True,
        text=True,
        stdout=subprocess.PIPE if capture else None,
    )
    return result.stdout if capture else ""


def git_value(args: list[str]) -> str:
    try:
        return run(["git", *args]).strip()
    except (OSError, subprocess.CalledProcessError):
        return "unknown"


def workspace_version() -> str:
    data = tomllib.loads((ROOT / "Cargo.toml").read_text())
    return data["workspace"]["package"]["version"]


def host_target() -> str:
    machine = platform.machine().lower()
    if machine in {"amd64", "x86_64"}:
        machine = "x86_64"
    elif machine in {"arm64", "aarch64"}:
        machine = "aarch64"
    if sys.platform == "darwin":
        return f"{machine}-apple-darwin"
    if sys.platform == "win32":
        return f"{machine}-pc-windows-msvc"
    return f"{machine}-unknown-linux-gnu"


def rustc_version() -> str:
    try:
        return run(["rustc", "-vV"]).splitlines()[0]
    except (OSError, subprocess.CalledProcessError, IndexError):
        return "unknown"


def build_binary() -> Path:
    run(["cargo", "build", "--release", "-p", "goodtime-spec"], capture=False)
    name = "gts.exe" if os.name == "nt" else "gts"
    return ROOT / "target" / "release" / name


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def cargo_components() -> list[dict]:
    metadata = json.loads(run(["cargo", "metadata", "--format-version", "1", "--locked"]))
    components = []
    for package in metadata.get("packages", []):
        components.append(
            {
                "type": "library",
                "name": package["name"],
                "version": package["version"],
                "purl": f"pkg:cargo/{package['name']}@{package['version']}",
                "licenses": package.get("license") or "NOASSERTION",
                "source": package.get("source") or "workspace",
            }
        )
    return components


def npm_components() -> list[dict]:
    lock_path = ROOT / "adapters/opencode/package-lock.json"
    if not lock_path.exists():
        return []
    lock = json.loads(lock_path.read_text())
    components = []
    for path, package in lock.get("packages", {}).items():
        if not path:
            continue
        name = package.get("name") or path.rsplit("node_modules/", 1)[-1]
        version = package.get("version", "unknown")
        components.append(
            {
                "type": "library",
                "name": name,
                "version": version,
                "purl": f"pkg:npm/{name}@{version}",
                "licenses": package.get("license") or "NOASSERTION",
                "source": "npm-lock",
            }
        )
    return components


def make_sbom(version: str, commit: str, target: str, epoch: int) -> dict:
    components = cargo_components() + npm_components()
    components.sort(key=lambda item: (item["name"], item["version"], item["purl"]))
    serial = uuid.uuid5(
        uuid.NAMESPACE_URL,
        f"goodtime-spec:{version}:{commit}:{target}",
    )
    return {
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "serialNumber": f"urn:uuid:{serial}",
        "version": 1,
        "metadata": {
            "timestamp": datetime.fromtimestamp(epoch, timezone.utc).isoformat(),
            "tools": [{"name": "goodtime-spec release.py", "version": "1"}],
            "properties": [
                {"name": "goodtime-spec:commit", "value": commit},
                {"name": "goodtime-spec:target", "value": target},
            ],
        },
        "components": components,
    }


def write_json(path: Path, value: object) -> None:
    path.write_text(json.dumps(value, indent=2, sort_keys=True) + "\n")


def normalized_info(name: str, size: int, executable: bool) -> tarfile.TarInfo:
    info = tarfile.TarInfo(name)
    info.size = size
    info.mode = 0o755 if executable else 0o644
    info.mtime = 0
    info.uid = 0
    info.gid = 0
    info.uname = ""
    info.gname = ""
    return info


def write_tar(path: Path, payload: dict[str, bytes], executable: str) -> None:
    with path.open("wb") as raw:
        with gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=0) as compressed:
            with tarfile.open(fileobj=compressed, mode="w") as archive:
                for name in sorted(payload):
                    data = payload[name]
                    info = normalized_info(name, len(data), name == executable)
                    archive.addfile(info, io.BytesIO(data))


def write_zip(path: Path, payload: dict[str, bytes], executable: str) -> None:
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as archive:
        for name in sorted(payload):
            info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            info.create_system = 3
            info.external_attr = (0o755 if name == executable else 0o644) << 16
            archive.writestr(info, payload[name])


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, default=ROOT / "dist/release")
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--version")
    parser.add_argument("--commit")
    parser.add_argument("--tree")
    parser.add_argument("--target")
    parser.add_argument("--format", choices=["auto", "tar.gz", "zip"], default="auto")
    parser.add_argument("--source-date-epoch", type=int, default=int(os.environ.get("SOURCE_DATE_EPOCH", "0")))
    parser.add_argument("--bundle", type=Path)
    parser.add_argument("--public-key", type=Path)
    parser.add_argument("--allow-dirty", action="store_true")
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    if bool(args.bundle) != bool(args.public_key):
        raise SystemExit("--bundle and --public-key must be supplied together")
    if not args.allow_dirty and git_value(["status", "--porcelain"]):
        raise SystemExit("working tree is dirty; commit first or pass --allow-dirty")
    version = args.version or workspace_version()
    commit = args.commit or git_value(["rev-parse", "HEAD"])
    tree = args.tree or git_value(["rev-parse", "HEAD^{tree}"])
    target = args.target or host_target()
    archive_format = args.format
    if archive_format == "auto":
        archive_format = "zip" if "windows" in target else "tar.gz"
    executable = "gts.exe" if "windows" in target else "gts"
    binary = args.binary or build_binary()
    if not binary.is_file():
        raise SystemExit(f"binary not found: {binary}")
    package = args.output / version / target
    if package.exists():
        raise SystemExit(f"release package already exists: {package}")
    package.mkdir(parents=True)

    payload: dict[str, bytes] = {
        executable: binary.read_bytes(),
        "README.md": (ROOT / "README.md").read_bytes(),
        "LICENSE-MIT": (ROOT / "LICENSE-MIT").read_bytes(),
        "LICENSE-APACHE": (ROOT / "LICENSE-APACHE").read_bytes(),
    }
    if args.bundle:
        payload["evidence/bundle.tar.gz"] = args.bundle.read_bytes()
        payload["evidence/public.pem"] = args.public_key.read_bytes()
    sbom = make_sbom(version, commit, target, args.source_date_epoch)
    payload["sbom.json"] = (json.dumps(sbom, indent=2, sort_keys=True) + "\n").encode()
    for name, data in payload.items():
        destination = package / name
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_bytes(data)
        if name == executable and os.name != "nt":
            destination.chmod(0o755)

    archive_name = f"goodtime-spec-{version}-{target}.{archive_format}"
    archive_path = package / archive_name
    if archive_format == "zip":
        write_zip(archive_path, payload, executable)
    else:
        write_tar(archive_path, payload, executable)

    files = []
    for name in sorted(payload):
        data = payload[name]
        files.append({"path": name, "bytes": len(data), "sha256": sha256(data)})
    archive_bytes = archive_path.read_bytes()
    manifest = {
        "schema": SCHEMA,
        "name": "goodtime-spec",
        "version": version,
        "commit": commit,
        "tree": tree,
        "target": target,
        "rustc": rustc_version(),
        "source_date_epoch": args.source_date_epoch,
        "files": files,
        "sbom_sha256": sha256(payload["sbom.json"]),
        "archive": {
            "path": archive_name,
            "bytes": len(archive_bytes),
            "sha256": sha256(archive_bytes),
            "format": archive_format,
        },
    }
    manifest_path = package / "release-manifest.json"
    write_json(manifest_path, manifest)

    sums = []
    for name in [*sorted(payload), archive_name, manifest_path.name]:
        sums.append(f"{sha256((package / name).read_bytes())}  {name}")
    (package / "SHA256SUMS").write_text("\n".join(sums) + "\n")
    print(package)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
