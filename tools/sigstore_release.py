#!/usr/bin/env python3
"""Sign or verify release artifacts with Sigstore keyless cosign."""

from __future__ import annotations

import argparse
import os
from pathlib import Path
import subprocess
import sys


def artifacts(directory: Path) -> list[Path]:
    return sorted(
        path
        for path in directory.rglob("*")
        if path.is_file()
        and (
            path.name.endswith(".tar.gz")
            or path.suffix == ".zip"
            or path.suffix == ".sh"
            or path.suffix == ".ps1"
        )
        and not path.name.endswith(".sigstore.json")
    )


def cosign() -> str:
    return os.environ.get("COSIGN_BIN", "cosign")


def sign(directory: Path) -> None:
    files = artifacts(directory)
    if not files:
        raise SystemExit(f"no release artifacts under {directory}")
    for artifact in files:
        bundle = artifact.with_name(artifact.name + ".sigstore.json")
        subprocess.run(
            [cosign(), "sign-blob", "--yes", "--bundle", str(bundle), str(artifact)],
            check=True,
        )
        print(f"signed {artifact.name}")


def verify(directory: Path, identity: str, issuer: str) -> None:
    files = artifacts(directory)
    if not files:
        raise SystemExit(f"no release artifacts under {directory}")
    for artifact in files:
        bundle = artifact.with_name(artifact.name + ".sigstore.json")
        if not bundle.is_file():
            raise SystemExit(f"missing signature bundle for {artifact.name}")
        subprocess.run(
            [
                cosign(),
                "verify-blob",
                "--bundle",
                str(bundle),
                "--certificate-identity",
                identity,
                "--certificate-oidc-issuer",
                issuer,
                str(artifact),
            ],
            check=True,
        )
        print(f"verified {artifact.name}")


def main() -> int:
    parser = argparse.ArgumentParser()
    sub = parser.add_subparsers(dest="command", required=True)
    sign_parser = sub.add_parser("sign")
    sign_parser.add_argument("--dir", required=True, type=Path)
    verify_parser = sub.add_parser("verify")
    verify_parser.add_argument("--dir", required=True, type=Path)
    verify_parser.add_argument("--identity", required=True)
    verify_parser.add_argument("--issuer", required=True)
    args = parser.parse_args()
    if args.command == "sign":
        sign(args.dir)
    else:
        verify(args.dir, args.identity, args.issuer)
    return 0


if __name__ == "__main__":
    sys.exit(main())
