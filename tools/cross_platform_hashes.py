#!/usr/bin/env python3
"""Record a release binary hash for cross-platform build evidence."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess


def discover() -> Path:
    for name in ("gts", "gts.exe"):
        path = Path("target") / "release" / name
        if path.is_file():
            return path
    raise SystemExit("no target/release/gts binary found")


def rustc_version() -> str:
    try:
        return subprocess.run(
            ["rustc", "--version"],
            check=True,
            capture_output=True,
            text=True,
        ).stdout.strip()
    except (OSError, subprocess.CalledProcessError):
        return "unknown"


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--target", default=os.environ.get("GTS_TARGET"))
    args = parser.parse_args()
    binary = args.binary or discover()
    data = binary.read_bytes()
    record = {
        "schema": "goodtime-spec/build-hash/v1",
        "binary": binary.name,
        "target": args.target or f"{platform.system().lower()}-{platform.machine()}",
        "rustc": rustc_version(),
        "sha256": hashlib.sha256(data).hexdigest(),
        "bytes": len(data),
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(record, indent=2, sort_keys=True) + "\n")
    print(json.dumps(record, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
