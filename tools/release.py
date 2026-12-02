#!/usr/bin/env python3
"""Build deterministic, inspectable goodtime-spec release candidates."""

from __future__ import annotations

import argparse
import atexit
from datetime import datetime, timezone
import gzip
import hashlib
import io
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import uuid
import zipfile

ROOT = Path(__file__).resolve().parents[1]
SCHEMA = "goodtime-spec/release/v1"
MANIFEST_SIGNATURE_FILE = "release-manifest.sig.json"
RELEASE_REQUIREMENTS = ROOT / "tools/requirements-release.txt"
SCHEMA_DIR = ROOT / "tools/schemas/cyclonedx"


def ensure_jsonschema():
    try:
        import jsonschema
        return jsonschema
    except ImportError:
        venv = ROOT / ".release-venv"
        python = venv / ("Scripts/python.exe" if os.name == "nt" else "bin/python")
        if not python.exists():
            subprocess.run([sys.executable, "-m", "venv", str(venv)], check=True)
            subprocess.run(
                [str(python), "-m", "pip", "install", "-q", "-r", str(RELEASE_REQUIREMENTS)],
                check=True,
            )
        command = [str(python), str(Path(__file__).resolve()), *sys.argv[1:]]
        if os.name == "nt":
            raise SystemExit(subprocess.run(command).returncode)
        os.execv(str(python), command)


def validate_sbom(sbom: dict) -> None:
    import warnings

    jsonschema = ensure_jsonschema()
    with warnings.catch_warnings():
        warnings.simplefilter("ignore", DeprecationWarning)
        schema = json.loads((SCHEMA_DIR / "bom-1.5.schema.json").read_text())
        store = {schema["$id"]: schema}
        for name in ("spdx.schema.json", "jsf-0.82.schema.json"):
            document = json.loads((SCHEMA_DIR / name).read_text())
            store[document["$id"]] = document
        resolver = jsonschema.RefResolver.from_schema(schema, store=store)
        validator = jsonschema.Draft7Validator(schema, resolver=resolver)
        errors = sorted(validator.iter_errors(sbom), key=lambda error: list(error.path))
    if errors:
        detail = "; ".join(
            f"{'/'.join(str(part) for part in error.path)}: {error.message}"
            for error in errors[:10]
        )
        raise SystemExit(f"SBOM schema validation failed: {detail}")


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


def asset_text(path: Path) -> bytes:
    """Read a text asset with a platform-independent LF line ending."""
    return path.read_bytes().replace(b"\r\n", b"\n")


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


BINARY_NAMES = ("gts", "gts-verify", "gts-identity", "gts-worker")


def build_binaries() -> dict[str, Path]:
    run(
        [
            "cargo",
            "build",
            "--release",
            "-p",
            "goodtime-spec",
            "-p",
            "gts-verify",
            "-p",
            "gts-identity",
            "-p",
            "gts-runtime",
        ],
        capture=False,
    )
    suffix = ".exe" if os.name == "nt" else ""
    binaries = {}
    for name in BINARY_NAMES:
        path = ROOT / "target" / "release" / f"{name}{suffix}"
        if not path.is_file():
            raise SystemExit(f"binary not found: {path}")
        binaries[name] = path
    return binaries


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def license_choice(value: str) -> list[dict]:
    if " OR " in value or " AND " in value:
        return [{"expression": value}]
    return [{"license": {"name": value}}]


def npm_purl(name: str, version: str) -> str:
    if name.startswith("@") and "/" in name:
        scope, package = name.split("/", 1)
        return f"pkg:npm/%40{scope[1:]}/{package}@{version}"
    return f"pkg:npm/{name}@{version}"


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
                "licenses": license_choice(package.get("license") or "NOASSERTION"),
                "properties": [
                    {
                        "name": "goodtime-spec:source",
                        "value": package.get("source") or "workspace",
                    }
                ],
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
                "purl": npm_purl(name, version),
                "licenses": license_choice(package.get("license") or "NOASSERTION"),
                "properties": [
                    {"name": "goodtime-spec:source", "value": "npm-lock"}
                ],
            }
        )
    return components


def make_sbom(version: str, commit: str, target: str, epoch: int) -> dict:
    unique = {component["purl"]: component for component in cargo_components() + npm_components()}
    components = sorted(
        unique.values(),
        key=lambda item: (item["name"], item["version"], item["purl"]),
    )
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


def write_tar(path: Path, payload: dict[str, bytes], executables: set[str]) -> None:
    with path.open("wb") as raw:
        with gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=0) as compressed:
            with tarfile.open(fileobj=compressed, mode="w") as archive:
                for name in sorted(payload):
                    data = payload[name]
                    info = normalized_info(name, len(data), name in executables)
                    archive.addfile(info, io.BytesIO(data))


def write_zip(path: Path, payload: dict[str, bytes], executables: set[str]) -> None:
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as archive:
        for name in sorted(payload):
            info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            info.create_system = 3
            info.external_attr = (0o755 if name in executables else 0o644) << 16
            archive.writestr(info, payload[name])


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser()
    parser.add_argument("--output", type=Path, default=ROOT / "dist/release")
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--full", action="store_true")
    parser.add_argument("--binaries-dir", type=Path)
    parser.add_argument("--version")
    parser.add_argument("--commit")
    parser.add_argument("--tree")
    parser.add_argument("--target")
    parser.add_argument("--format", choices=["auto", "tar.gz", "zip"], default="auto")
    parser.add_argument("--source-date-epoch", type=int)
    parser.add_argument("--allow-source-override", action="store_true")
    parser.add_argument("--bundle", type=Path)
    parser.add_argument("--public-key", type=Path)
    parser.add_argument("--signing-key", type=Path)
    parser.add_argument("--allow-dirty", action="store_true")
    return parser.parse_args()


def main() -> int:
    ensure_jsonschema()
    args = parse_args()
    if bool(args.bundle) != bool(args.public_key):
        raise SystemExit("--bundle and --public-key must be supplied together")
    if not args.allow_dirty and git_value(["status", "--porcelain"]):
        raise SystemExit("working tree is dirty; commit first or pass --allow-dirty")
    actual_commit = git_value(["rev-parse", "HEAD"])
    actual_tree = git_value(["rev-parse", "HEAD^{tree}"])
    actual_target = host_target()
    if not args.allow_source_override:
        if args.commit and args.commit != actual_commit:
            raise SystemExit("--commit does not match HEAD; pass --allow-source-override")
        if args.tree and args.tree != actual_tree:
            raise SystemExit("--tree does not match HEAD tree; pass --allow-source-override")
        if args.target and args.target != actual_target:
            raise SystemExit("--target does not match host target; pass --allow-source-override")
    version = args.version or workspace_version()
    commit = args.commit or actual_commit
    tree = args.tree or actual_tree
    target = args.target or actual_target
    source_overridden = (
        commit != actual_commit
        or tree != actual_tree
        or target != actual_target
    )
    if args.source_date_epoch is not None:
        source_date_epoch = args.source_date_epoch
    elif os.environ.get("SOURCE_DATE_EPOCH"):
        source_date_epoch = int(os.environ["SOURCE_DATE_EPOCH"])
    else:
        source_date_epoch = int(git_value(["show", "-s", "--format=%ct", commit]))
    archive_format = args.format
    if archive_format == "auto":
        archive_format = "zip" if "windows" in target else "tar.gz"
    executable = "gts.exe" if "windows" in target else "gts"
    suffix = ".exe" if "windows" in target else ""
    if args.full and args.binary:
        raise SystemExit("--full and --binary are mutually exclusive")
    if args.full:
        binaries = build_binaries() if args.binaries_dir is None else {
            name: args.binaries_dir / f"{name}{suffix}" for name in BINARY_NAMES
        }
        for name, path in binaries.items():
            if not path.is_file():
                raise SystemExit(f"binary not found: {path}")
        binary = binaries["gts"]
    else:
        binary = args.binary or build_binary()
        if not binary.is_file():
            raise SystemExit(f"binary not found: {binary}")
    final_package = args.output / version / target
    if final_package.exists():
        raise SystemExit(f"release package already exists: {final_package}")
    final_package.parent.mkdir(parents=True, exist_ok=True)
    package = Path(tempfile.mkdtemp(prefix=".release-", dir=final_package.parent))
    atexit.register(lambda: shutil.rmtree(package, ignore_errors=True))

    if args.full:
        payload: dict[str, bytes] = {}
        executables: set[str] = set()
        for name, path in binaries.items():
            archive_name = f"bin/{name}{suffix}"
            payload[archive_name] = path.read_bytes()
            executables.add(archive_name)
        skill_root = ROOT / "skills" / "goodtime-spec"
        for path in sorted(skill_root.rglob("*")):
            if path.is_file():
                payload[f"share/goodtime-spec/{path.relative_to(skill_root).as_posix()}"] = asset_text(path)
        adapter_root = ROOT / "adapters" / "opencode"
        for name in ("package.json", "README.md"):
            payload[f"share/goodtime-spec/opencode/{name}"] = asset_text(adapter_root / name)
        for path in sorted((adapter_root / "src").glob("*.ts")):
            payload[f"share/goodtime-spec/opencode/src/{path.name}"] = asset_text(path)
        payload["install.sh"] = asset_text(ROOT / "install.sh")
        payload["install.ps1"] = asset_text(ROOT / "install.ps1")
        executables.add("install.sh")
    else:
        payload = {executable: binary.read_bytes()}
        executables = {executable}
    payload.update({
        "README.md": asset_text(ROOT / "README.md"),
        "LICENSE-MIT": asset_text(ROOT / "LICENSE-MIT"),
        "LICENSE-APACHE": asset_text(ROOT / "LICENSE-APACHE"),
    })
    if args.bundle:
        payload["evidence/bundle.tar.gz"] = args.bundle.read_bytes()
        payload["evidence/public.pem"] = args.public_key.read_bytes()
    sbom = make_sbom(version, commit, target, source_date_epoch)
    validate_sbom(sbom)
    payload["sbom.json"] = (json.dumps(sbom, indent=2, sort_keys=True) + "\n").encode()
    for name, data in payload.items():
        destination = package / name
        destination.parent.mkdir(parents=True, exist_ok=True)
        destination.write_bytes(data)
        if name in executables and os.name != "nt":
            destination.chmod(0o755)

    archive_name = f"goodtime-spec-{version}-{target}.{archive_format}"
    archive_path = package / archive_name
    if archive_format == "zip":
        write_zip(archive_path, payload, executables)
    else:
        write_tar(archive_path, payload, executables)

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
        "source_date_epoch": source_date_epoch,
        "source_overridden": source_overridden,
        "files": files,
        "sbom_sha256": sha256(payload["sbom.json"]),
        "archive": {
            "path": archive_name,
            "bytes": len(archive_bytes),
            "sha256": sha256(archive_bytes),
            "format": archive_format,
        },
        "manifest_signature": MANIFEST_SIGNATURE_FILE if args.signing_key else None,
    }
    manifest_path = package / "release-manifest.json"
    write_json(manifest_path, manifest)
    signature_name = None
    if args.signing_key:
        subprocess.run(
            [
                str(binary.resolve()),
                "--json",
                "sign-file",
                str(manifest_path.resolve()),
                "--signing-key",
                str(args.signing_key.resolve()),
                "--signature",
                str((manifest_path.parent / MANIFEST_SIGNATURE_FILE).resolve()),
            ],
            cwd=ROOT,
            check=True,
            capture_output=True,
            text=True,
        )
        signature_name = MANIFEST_SIGNATURE_FILE

    sums = []
    names = [*sorted(payload), archive_name, manifest_path.name]
    if signature_name:
        names.append(signature_name)
    for name in names:
        sums.append(f"{sha256((package / name).read_bytes())}  {name}")
    (package / "SHA256SUMS").write_text("\n".join(sums) + "\n")
    os.replace(package, final_package)
    print(final_package)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
